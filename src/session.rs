// === START: [2026-11-27] Высокоскоростной SFTP (буфер 1 МБ, pipelining, tcp_nodelay), прогресс, папки и мультивыбор ===
// === START: [2026-11-27] Импорт SavedTab ===
// === START: [2026-12-01] Импорт DefaultSshKeyMode и хелперов путей ключей ===
#[cfg(target_os = "android")]
use crate::profile::app_data_dir;
use crate::profile::{
    expand_tilde_path, ssh_keys_dir, AuthType, DefaultSshKeyMode, Profile, SavedTab,
    WindowsLocalShell,
};
// === END: [2026-12-01] Импорт DefaultSshKeyMode и хелперов путей ключей ===
// === END: [2026-11-27] Импорт SavedTab ===
// === START: [2026-11-27] Импорт RdpSession ===
use crate::rdp::{RdpSession, RdpStatus};
// === END: [2026-11-27] Импорт RdpSession ===
use crate::terminal::SharedTerminal;
// === START: [2026-11-30] Импорт TryRecvError/RecvTimeoutError и атомиков для keepalive и авто-реконнекта SSH ===
#[cfg(not(target_os = "android"))]
use crossbeam_channel::RecvTimeoutError;
use crossbeam_channel::{unbounded, Receiver, Sender, TryRecvError};
// === END: [2026-11-30] Импорт TryRecvError/RecvTimeoutError и атомиков для keepalive и авто-реконнекта SSH ===
use portable_pty::{native_pty_system, CommandBuilder, PtySize};
// === START: [2026-11-27] Поддержка legacy KEX/HostKey/Ciphers/MAC и keyboard-interactive для Cisco ASA ===
use ssh2::{KeyboardInteractivePrompt, MethodType, Prompt, Session as Ssh2Session, Sftp};
// === END: [2026-11-27] Поддержка legacy KEX/HostKey/Ciphers/MAC и keyboard-interactive для Cisco ASA ===
use std::fs::{self, File};
use std::collections::VecDeque;
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

const SFTP_CHUNK_SIZE: usize = 1024 * 1024; // 1 МБ буфер для максимального pipelining в libssh2

// === START: [2026-11-30] Глобальный интервал SSH Keepalive и расписание пауз авто-реконнекта ===
static SSH_KEEPALIVE_SECS: AtomicU32 = AtomicU32::new(15);

// === START: [2026-12-01] Глобальный SSH-ключ по умолчанию (режим и путь к файлу) ===
static GLOBAL_DEFAULT_SSH_KEY: OnceLock<Mutex<(DefaultSshKeyMode, String)>> = OnceLock::new();

pub fn set_global_default_ssh_key(mode: DefaultSshKeyMode, path: String) {
    let lock = GLOBAL_DEFAULT_SSH_KEY
        .get_or_init(|| Mutex::new((DefaultSshKeyMode::System, String::new())));
    if let Ok(mut guard) = lock.lock() {
        *guard = (mode, path);
    }
}

fn global_default_ssh_key() -> (DefaultSshKeyMode, String) {
    let lock = GLOBAL_DEFAULT_SSH_KEY
        .get_or_init(|| Mutex::new((DefaultSshKeyMode::System, String::new())));
    lock.lock()
        .map(|g| g.clone())
        .unwrap_or((DefaultSshKeyMode::System, String::new()))
}
// === END: [2026-12-01] Глобальный SSH-ключ по умолчанию (режим и путь к файлу) ===

// === START: [2026-12-01] Лимит авто-попыток реконнекта и распознавание ошибок авторизации RDP ===
pub const MAX_AUTO_RECONNECT_ATTEMPTS: u32 = 8;

pub fn is_rdp_auth_error(err: &str) -> bool {
    let lower = err.to_lowercase();
    err.contains("CredSSP")
        || lower.contains("credssp")
        || lower.contains("авторизац")
        || lower.contains("парол")
        || lower.contains("logon_failure")
        || lower.contains("logon failure")
}
// === END: [2026-12-01] Лимит авто-попыток реконнекта и распознавание ошибок авторизации RDP ===

pub fn set_global_ssh_keepalive_secs(secs: u32) {
    SSH_KEEPALIVE_SECS.store(secs.min(120), Ordering::Relaxed);
}

pub fn global_ssh_keepalive_secs() -> u32 {
    SSH_KEEPALIVE_SECS.load(Ordering::Relaxed)
}

pub fn ssh_reconnect_backoff_secs(attempt: u32) -> u64 {
    const SCHEDULE: [u64; 5] = [3, 6, 12, 20, 30];
    let idx = (attempt as usize).min(SCHEDULE.len() - 1);
    SCHEDULE[idx]
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionConnState {
    Local,
    Connecting,
    Connected,
    Disconnected { reason: String, clean_exit: bool },
}
// === END: [2026-11-30] Глобальный интервал SSH Keepalive и расписание пауз авто-реконнекта ===

#[derive(Clone, Debug)]
pub struct RemoteFileEntry {
    pub name: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub size: u64,
    pub mtime: Option<u64>,
    pub perm: Option<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct SftpProgress {
    pub active: bool,
    pub label: String,
    pub done_bytes: u64,
    pub total_bytes: u64,
    pub speed_mb_s: f64,
}

#[derive(Default)]
pub struct SftpState {
    pub cwd: String,
// === START: [2026-11-30] Использование Arc<Vec<RemoteFileEntry>> чтобы не клонировать строки на каждом кадре UI ===
    pub files: Arc<Vec<RemoteFileEntry>>,
// === END: [2026-11-30] Использование Arc<Vec<RemoteFileEntry>> чтобы не клонировать строки на каждом кадре UI ===
    pub loading: bool,
    pub status: Option<String>,
    pub progress: SftpProgress,
// === START: [2026-12-18] Счётчик завершённых операций SFTP для автообновления локальной панели ===
    pub completed_ops_seq: u64,
// === END: [2026-12-18] Счётчик завершённых операций SFTP для автообновления локальной панели ===
}

pub enum SessionCommand {
    Input(Vec<u8>),
    Resize(u16, u16),
// === START: [2026-11-30] Внеочередная проверка keepalive после пробуждения macOS ===
    ProbeNow,
// === END: [2026-11-30] Внеочередная проверка keepalive после пробуждения macOS ===
}

pub enum SftpCommand {
    ListDir(String),
// === START: [2026-12-18] Команды синхронизации CWD терминала, переименования и удаления в SFTP ===
    OpenAtTerminalCwd {
        prompt_full_cwd: Option<String>,
        prompt_basename: Option<String>,
    },
    Rename {
        from: PathBuf,
        to: PathBuf,
    },
    Delete {
        items: Vec<(PathBuf, bool)>,
    },
// === END: [2026-12-18] Команды синхронизации CWD терминала, переименования и удаления в SFTP ===
    Mkdir(String),
    /// Скачивание одного или нескольких файлов/каталогов: (remote_full_path, item_name, is_dir)
    DownloadItems {
        items: Vec<(String, String, bool)>,
        local_dir: PathBuf,
    },
    /// Загрузка одного или нескольких локальных файлов/каталогов в remote_dir
    UploadItems {
        local_paths: Vec<PathBuf>,
        remote_dir: String,
    },
// === START: [2026-12-08] Фоновый тихий подхват .zsh_history/.bash_history с SSH-сервера для автодополнения ===
    FetchShellHistory {
        host_tag: String,
    },
// === END: [2026-12-08] Фоновый тихий подхват .zsh_history/.bash_history с SSH-сервера для автодополнения ===
}

// === START: [2026-11-30] Вынесение состояния RDP в Box<RdpPaneState> (large_enum_variant) и debounce ресайза в Session ===
pub struct RdpPaneState {
    pub profile: Profile,
    pub rdp: RdpSession,
    pub texture: Option<eframe::egui::TextureHandle>,
    pub user_buf: String,
    pub pass_buf: String,
    pub pressed_keys: std::collections::HashSet<eframe::egui::Key>,
    pub prev_mods: eframe::egui::Modifiers,
    pub last_caps_lock: Option<bool>,
}

pub enum SessionKind {
    Local,
    Ssh {
        profile: Box<Profile>,
        tx_sftp: Sender<SftpCommand>,
    },
    Rdp(Box<RdpPaneState>),
}

// === START: [2026-11-27] Поля активности, прогресса и уведомлений в Session ===
pub struct Session {
    #[allow(dead_code)]
    pub id: String,
    pub title: String,
    pub terminal: SharedTerminal,
    pub kind: SessionKind,
    tx_cmd: Sender<SessionCommand>,
    paste_delay_ms: u64,
    pub sftp_open: bool,
    pub sftp_state: Arc<Mutex<SftpState>>,
// === START: [2026-12-19] Состояние панели и движка SSH-пробросов портов ===
    pub tunnels_open: bool,
    pub tunnels: Option<crate::port_forward::SessionTunnels>,
// === END: [2026-12-19] Состояние панели и движка SSH-пробросов портов ===
    pub last_seen_seq: u64,
    pub has_unread: bool,
    pub notify_on_finish: bool,
    pub command_started_at: Option<Instant>,
    pub command_start_seq: u64,
    pub input_line_buf: String,
    pub last_command: Option<String>,
    pending_resize: Option<((u16, u16), Instant)>,
    has_resized_once: bool,
// === START: [2026-11-30] Состояние соединения, отмена старого потока и авто-реконнект SSH ===
    conn_state: Arc<Mutex<SessionConnState>>,
    worker_cancelled: Arc<AtomicBool>,
    paste_cancel_gen: Arc<std::sync::atomic::AtomicU64>,
    had_connected_once: bool,
    pub auto_reconnect_attempts: u32,
    pub next_reconnect_at: Option<Instant>,
    pub auto_reconnect_cancelled: bool,
// === END: [2026-11-30] Состояние соединения, отмена старого потока и авто-реконнект SSH ===
// === START: [2026-12-08] Флаг однократного фонового подхвата истории команд с SSH-сервера ===
    fetched_remote_history: bool,
// === END: [2026-12-08] Флаг однократного фонового подхвата истории команд с SSH-сервера ===
}

impl Drop for Session {
    fn drop(&mut self) {
        self.worker_cancelled.store(true, Ordering::Relaxed);
        self.paste_cancel_gen.fetch_add(1, Ordering::Relaxed);
    }
}
// === END: [2026-11-27] Поля активности, прогресса и уведомлений в Session ===
// === END: [2026-11-30] Вынесение состояния RDP в Box<RdpPaneState> (large_enum_variant) и debounce ресайза в Session ===

// === START: [2026-11-27] Настройка legacy-алгоритмов (Cisco ASA) и keyboard-interactive ===
struct PasswordPrompt(String);

impl KeyboardInteractivePrompt for PasswordPrompt {
    fn prompt<'a>(
        &mut self,
        _username: &str,
        _instructions: &str,
        prompts: &[Prompt<'a>],
    ) -> Vec<String> {
        prompts.iter().map(|_| self.0.clone()).collect()
    }
}

// === START: [2026-12-01] Общая настройка TCP_KEEPALIVE и TCP_RXT_CONNDROPTIME/TCP_USER_TIMEOUT для SSH и RDP ===
#[cfg(target_os = "macos")]
pub(crate) fn configure_tcp_keepalive_raw_fd(fd: i32, keepalive_secs: u32) {
    unsafe extern "C" {
        fn setsockopt(
            socket: i32,
            level: i32,
            option_name: i32,
            option_value: *const std::ffi::c_void,
            option_len: u32,
        ) -> i32;
    }
    const SOL_SOCKET: i32 = 0xFFFF;
    const SO_KEEPALIVE: i32 = 0x0008;
    const IPPROTO_TCP: i32 = 6;
    const TCP_KEEPALIVE: i32 = 0x10;
    const TCP_RXT_CONNDROPTIME: i32 = 0x80;
    const TCP_KEEPINTVL: i32 = 0x101;
    const TCP_KEEPCNT: i32 = 0x102;

    if keepalive_secs == 0 {
        return;
    }
    let enable: i32 = 1;
    let idle: i32 = keepalive_secs.max(10) as i32;
    let intvl: i32 = 5;
    let cnt: i32 = 3;
    let rxt_drop: i32 = 12;
    unsafe {
        let sz = std::mem::size_of::<i32>() as u32;
        setsockopt(fd, SOL_SOCKET, SO_KEEPALIVE, (&raw const enable).cast(), sz);
        setsockopt(fd, IPPROTO_TCP, TCP_KEEPALIVE, (&raw const idle).cast(), sz);
        setsockopt(fd, IPPROTO_TCP, TCP_KEEPINTVL, (&raw const intvl).cast(), sz);
        setsockopt(fd, IPPROTO_TCP, TCP_KEEPCNT, (&raw const cnt).cast(), sz);
        setsockopt(fd, IPPROTO_TCP, TCP_RXT_CONNDROPTIME, (&raw const rxt_drop).cast(), sz);
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
pub(crate) fn configure_tcp_keepalive_raw_fd(fd: i32, keepalive_secs: u32) {
    unsafe extern "C" {
        fn setsockopt(
            socket: i32,
            level: i32,
            option_name: i32,
            option_value: *const std::ffi::c_void,
            option_len: u32,
        ) -> i32;
    }
    const SOL_SOCKET: i32 = 1;
    const SO_KEEPALIVE: i32 = 9;
    const IPPROTO_TCP: i32 = 6;
    const TCP_KEEPIDLE: i32 = 4;
    const TCP_KEEPINTVL: i32 = 5;
    const TCP_KEEPCNT: i32 = 6;
    const TCP_USER_TIMEOUT: i32 = 18;

    if keepalive_secs == 0 {
        return;
    }
    let enable: i32 = 1;
    let idle: i32 = keepalive_secs.max(10) as i32;
    let intvl: i32 = 5;
    let cnt: i32 = 3;
    let user_timeout_ms: i32 = 12_000;
    unsafe {
        let sz = std::mem::size_of::<i32>() as u32;
        setsockopt(fd, SOL_SOCKET, SO_KEEPALIVE, (&raw const enable).cast(), sz);
        setsockopt(fd, IPPROTO_TCP, TCP_KEEPIDLE, (&raw const idle).cast(), sz);
        setsockopt(fd, IPPROTO_TCP, TCP_KEEPINTVL, (&raw const intvl).cast(), sz);
        setsockopt(fd, IPPROTO_TCP, TCP_KEEPCNT, (&raw const cnt).cast(), sz);
        setsockopt(fd, IPPROTO_TCP, TCP_USER_TIMEOUT, (&raw const user_timeout_ms).cast(), sz);
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "android")))]
pub(crate) fn configure_tcp_keepalive_raw_fd(_fd: i32, _keepalive_secs: u32) {}

fn configure_tcp_keepalive(tcp: &TcpStream, keepalive_secs: u32) {
    #[cfg(any(target_os = "macos", target_os = "linux", target_os = "android"))]
    {
        use std::os::unix::io::AsRawFd;
        configure_tcp_keepalive_raw_fd(tcp.as_raw_fd(), keepalive_secs);
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "android")))]
    {
        let _ = (tcp, keepalive_secs);
    }
}
// === END: [2026-12-01] Общая настройка TCP_KEEPALIVE и TCP_RXT_CONNDROPTIME/TCP_USER_TIMEOUT для SSH и RDP ===

fn set_conn_state(
    conn_state: &Arc<Mutex<SessionConnState>>,
    term: &SharedTerminal,
    cancelled: &Arc<AtomicBool>,
    new_state: SessionConnState,
) {
    if cancelled.load(Ordering::Relaxed) {
        return;
    }
    if let Ok(mut guard) = conn_state.lock() {
        *guard = new_state;
    }
    term.request_repaint();
}
// === END: [2026-11-30] Настройка TCP_KEEPALIVE и TCP_RXT_CONNDROPTIME/TCP_USER_TIMEOUT на сокете ===

// === START: [2026-12-09] Кроссплатформенная авторизация ключом (userauth_pubkey_memory на Unix/Android, userauth_pubkey_file на Windows WinCNG) ===
#[cfg(not(target_os = "windows"))]
fn auth_pubkey_with_pem(
    sess: &Ssh2Session,
    username: &str,
    _orig_path: &Path,
    _raw: &str,
    pem: &str,
    passphrase: Option<&str>,
) -> Result<(), ssh2::Error> {
    sess.userauth_pubkey_memory(username, None, pem, passphrase)
}

#[cfg(target_os = "windows")]
struct TempKeyGuard(PathBuf);

#[cfg(target_os = "windows")]
impl Drop for TempKeyGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(target_os = "windows")]
fn auth_pubkey_with_pem(
    sess: &Ssh2Session,
    username: &str,
    orig_path: &Path,
    raw: &str,
    pem: &str,
    passphrase: Option<&str>,
) -> Result<(), ssh2::Error> {
    if raw == pem {
        return sess.userauth_pubkey_file(username, None, orig_path, passphrase);
    }
    let tmp_path = crate::profile::ssh_keys_dir().join(format!(
        ".rshell_tmp_{}_{}.pem",
        std::process::id(),
        chrono::Local::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    if crate::profile::write_private_file_atomic(&tmp_path, pem.as_bytes()).is_ok() {
        let guard = TempKeyGuard(tmp_path);
        return sess.userauth_pubkey_file(username, None, &guard.0, passphrase);
    }
    sess.userauth_pubkey_file(username, None, orig_path, passphrase)
}
// === END: [2026-12-09] Кроссплатформенная авторизация ключом (userauth_pubkey_memory на Unix/Android, userauth_pubkey_file на Windows WinCNG) ===

// === START: [2026-12-01] Чтение ключа средствами Rust + конвертация .ppk + userauth_pubkey_memory (обход BIO_new_file) ===
fn try_pubkey_file(
    sess: &Ssh2Session,
    username: &str,
    raw_path: &str,
    passphrase: Option<&str>,
) -> Result<(), String> {
    let path = expand_tilde_path(raw_path);
    if !path.exists() {
        return Err(format!("Файл ключа не найден: {}", path.display()));
    }
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| format!("Не удалось прочитать ключ {}: {}", path.display(), e))?;
    let pem = crate::ppk::prepare_private_key_pem(&raw)
        .map_err(|e| format!("Ключ {}: {}", path.display(), e))?;

    if let Err(err) = auth_pubkey_with_pem(sess, username, &path, &raw, &pem, None) {
        if let Some(pw) = passphrase.filter(|s| !s.is_empty()) {
            match auth_pubkey_with_pem(sess, username, &path, &raw, &pem, Some(pw)) {
                Ok(()) if sess.authenticated() => return Ok(()),
                Ok(()) => return Err(format!("Ключ {} отклонён сервером", path.display())),
                Err(e2) => return Err(format!("Ключ {} не подошёл: {}", path.display(), e2)),
            }
        }
        return Err(format!("Ключ {} не подошёл: {}", path.display(), err));
    }
    if sess.authenticated() {
        Ok(())
    } else {
        Err(format!("Ключ {} отклонён сервером", path.display()))
    }
}
// === END: [2026-12-01] Чтение ключа средствами Rust + конвертация .ppk + userauth_pubkey_memory (обход BIO_new_file) ===

fn try_system_keys(
    sess: &Ssh2Session,
    username: &str,
    passphrase: Option<&str>,
    auth_notes: &mut Vec<String>,
) -> bool {
    let _ = sess.userauth_agent(username);
    if sess.authenticated() {
        return true;
    }

    let mut search_dirs: Vec<PathBuf> = Vec::new();
    if let Some(home) = dirs::home_dir() {
        search_dirs.push(home.join(".ssh"));
    }
    search_dirs.push(ssh_keys_dir());
    #[cfg(target_os = "android")]
    search_dirs.push(app_data_dir().join("ssh"));

    let mut tried_any = false;
    for dir in search_dirs {
        for key_name in ["id_ed25519", "id_rsa", "id_ecdsa"] {
            let key_path = dir.join(key_name);
            if key_path.exists() {
                tried_any = true;
                match try_pubkey_file(sess, username, &key_path.to_string_lossy(), passphrase) {
                    Ok(()) => return true,
                    Err(e) => auth_notes.push(e),
                }
            }
        }
    }
    if !tried_any {
        auth_notes.push("системные ключи (ssh-agent / ~/.ssh) не найдены".to_string());
    }
    false
}

fn try_password_auth(
    sess: &Ssh2Session,
    username: &str,
    pwd: &str,
    auth_notes: &mut Vec<String>,
) -> bool {
    if pwd.is_empty() {
        return false;
    }
    if let Err(e) = sess.userauth_password(username, pwd) {
        auth_notes.push(format!("пароль: {e}"));
    }
    if sess.authenticated() {
        return true;
    }
    let mut prompter = PasswordPrompt(pwd.to_string());
    if let Err(e) = sess.userauth_keyboard_interactive(username, &mut prompter) {
        auth_notes.push(format!("keyboard-interactive: {e}"));
    }
    sess.authenticated()
}

pub(crate) fn clean_host_for_socket(host: &str) -> &str {
    host.trim().trim_start_matches('[').trim_end_matches(']')
}

/// Установление и аутентификация SSH-сессии по профилю
pub(crate) fn establish_ssh_session(profile: &Profile) -> Result<Ssh2Session, String> {
    let clean_host = clean_host_for_socket(&profile.host);
    let tcp_addr = format!("{}:{}", clean_host, profile.port);
    let mut addrs: Vec<std::net::SocketAddr> = (clean_host, profile.port)
        .to_socket_addrs()
        .map_err(|e| format!("Ошибка DNS для {}: {}", tcp_addr, e))?
        .collect();
    if addrs.is_empty() {
        return Err(format!("Не удалось разрешить адрес {}", tcp_addr));
    }
    addrs.sort_by_key(|a| if a.is_ipv4() { 0 } else { 1 });

    let mut tcp_opt = None;
    let mut last_err = String::new();
    for addr in &addrs {
        match TcpStream::connect_timeout(addr, Duration::from_secs(10)) {
            Ok(stream) => {
                tcp_opt = Some(stream);
                break;
            }
            Err(e) => {
                last_err = format!("Ошибка подключения к {}: {}", addr, e);
            }
        }
    }
    let tcp = tcp_opt.ok_or(last_err)?;
    let _ = tcp.set_nodelay(true);
    configure_tcp_keepalive(&tcp, global_ssh_keepalive_secs());

    let mut sess = Ssh2Session::new().map_err(|e| format!("Ошибка инициализации SSH: {}", e))?;
    sess.set_tcp_stream(tcp);
    sess.set_timeout(15_000);

// === START: [2026-11-27] Фильтрация supported_algs и fallback на системный ssh с legacy-флагами для Cisco ASA ===
    for m_type in [
        MethodType::Kex,
        MethodType::HostKey,
        MethodType::CryptCs,
        MethodType::CryptSc,
        MethodType::MacCs,
        MethodType::MacSc,
    ] {
        if let Ok(algs) = sess.supported_algs(m_type) {
            if !algs.is_empty() {
                let joined = algs.join(",");
                let _ = sess.method_pref(m_type, &joined);
            }
        }
    }

    sess.handshake().map_err(|e| format!("Ошибка SSH Handshake: {}", e))?;
// === END: [2026-11-27] Фильтрация supported_algs и fallback на системный ssh с legacy-флагами для Cisco ASA ===

    let mut authed = false;
    let mut auth_notes: Vec<String> = Vec::new();
    let pwd_opt = profile.session_password.as_deref();

    match &profile.auth_type {
        AuthType::Password => {
            if let Some(pwd) = pwd_opt {
                authed = try_password_auth(&sess, &profile.username, pwd, &mut auth_notes);
            } else {
                auth_notes.push("пароль не указан".to_string());
            }
        }
        AuthType::KeyFile(path) => {
            if !path.trim().is_empty() {
                match try_pubkey_file(&sess, &profile.username, path, pwd_opt) {
                    Ok(()) => authed = true,
                    Err(e) => auth_notes.push(e),
                }
            } else {
                auth_notes.push("путь к файлу ключа пуст".to_string());
            }
            if !authed {
                if let Some(pwd) = pwd_opt {
                    authed = try_password_auth(&sess, &profile.username, pwd, &mut auth_notes);
                }
            }
        }
        AuthType::Default => {
            let (def_mode, def_path) = global_default_ssh_key();
            if def_mode == DefaultSshKeyMode::KeyFile && !def_path.trim().is_empty() {
                match try_pubkey_file(&sess, &profile.username, &def_path, pwd_opt) {
                    Ok(()) => authed = true,
                    Err(e) => auth_notes.push(e),
                }
            } else {
                authed = try_system_keys(&sess, &profile.username, pwd_opt, &mut auth_notes);
            }
            if !authed {
                if let Some(pwd) = pwd_opt {
                    authed = try_password_auth(&sess, &profile.username, pwd, &mut auth_notes);
                }
            }
        }
        AuthType::Agent => {
            authed = try_system_keys(&sess, &profile.username, pwd_opt, &mut auth_notes);
            if !authed {
                if let Some(pwd) = pwd_opt {
                    authed = try_password_auth(&sess, &profile.username, pwd, &mut auth_notes);
                }
            }
        }
    }

    if !authed {
        let details = if auth_notes.is_empty() {
            if cfg!(target_os = "android") {
                "Укажите приватный ключ в ⚙ Настройки → 🔑 Учётные записи или введите пароль".to_string()
            } else {
                "Проверьте ключ или пароль.".to_string()
            }
        } else {
            auth_notes.join("; ")
        };
        return Err(format!(
            "Ошибка авторизации для '{}': {}",
            profile.username, details
        ));
    }

    Ok(sess)
}
// === END: [2026-12-01] Авторизация по файлу ключа (раскрытие ~/, passphrase) и подробная диагностика ===

fn read_dir_entries(sftp: &Sftp, path: &Path) -> Result<Vec<RemoteFileEntry>, ssh2::Error> {
    let dir = sftp.readdir(path)?;
    let mut entries: Vec<RemoteFileEntry> = dir
        .into_iter()
        .map(|(p, stat)| {
            let name = p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            let is_symlink = stat.perm.map(|m| (m & 0o170000) == 0o120000).unwrap_or(false);
            RemoteFileEntry {
                name,
                is_dir: stat.is_dir(),
                is_symlink,
                size: stat.size.unwrap_or(0),
                mtime: stat.mtime,
                perm: stat.perm,
            }
        })
        .collect();
    entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.name.cmp(&b.name)));
    Ok(entries)
}

fn copy_with_progress<R: Read, W: Write>(
    reader: &mut R,
    writer: &mut W,
    total_bytes: u64,
    label: &str,
    sftp_state: &Arc<Mutex<SftpState>>,
) -> Result<u64, std::io::Error> {
    let mut buf = vec![0u8; SFTP_CHUNK_SIZE];
    let mut done: u64 = 0;
    let start = Instant::now();
    let mut last_ui_update = Instant::now();

    if let Ok(mut st) = sftp_state.lock() {
        st.progress = SftpProgress {
            active: true,
            label: label.to_string(),
            done_bytes: 0,
            total_bytes,
            speed_mb_s: 0.0,
        };
    }

    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        writer.write_all(&buf[..n])?;
        done += n as u64;

        if last_ui_update.elapsed() >= Duration::from_millis(80) {
            let secs = start.elapsed().as_secs_f64().max(0.001);
            let speed = (done as f64 / (1024.0 * 1024.0)) / secs;
            if let Ok(mut st) = sftp_state.lock() {
                st.progress.done_bytes = done;
                st.progress.speed_mb_s = speed;
            }
            last_ui_update = Instant::now();
        }
    }
    writer.flush()?;

    let secs = start.elapsed().as_secs_f64().max(0.001);
    let speed = (done as f64 / (1024.0 * 1024.0)) / secs;
    if let Ok(mut st) = sftp_state.lock() {
        st.progress.done_bytes = done;
        st.progress.speed_mb_s = speed;
    }

    Ok(done)
}

fn join_remote(base: &str, name: &str) -> String {
    if base.ends_with('/') {
        format!("{}{}", base, name)
    } else {
        format!("{}/{}", base, name)
    }
}

fn download_recursive(
    sftp: &Sftp,
    remote_path: &str,
    local_dest: &Path,
    is_dir: bool,
    sftp_state: &Arc<Mutex<SftpState>>,
) -> Result<(), String> {
    if is_dir {
        fs::create_dir_all(local_dest).map_err(|e| format!("Ошибка создания папки: {}", e))?;
        let entries = sftp
            .readdir(Path::new(remote_path))
            .map_err(|e| format!("Ошибка чтения папки {}: {}", remote_path, e))?;
        for (p, stat) in entries {
            let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
            if name.is_empty() || name == "." || name == ".." {
                continue;
            }
            let child_remote = join_remote(remote_path, &name);
            let child_local = local_dest.join(&name);
            download_recursive(sftp, &child_remote, &child_local, stat.is_dir(), sftp_state)?;
        }
        Ok(())
    } else {
        let total = sftp
            .stat(Path::new(remote_path))
            .ok()
            .and_then(|s| s.size)
            .unwrap_or(0);
        let mut rf = sftp
            .open(Path::new(remote_path))
            .map_err(|e| format!("Ошибка открытия {}: {}", remote_path, e))?;
        let mut lf =
            File::create(local_dest).map_err(|e| format!("Ошибка создания {}: {}", local_dest.display(), e))?;
        let fname = Path::new(remote_path)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        copy_with_progress(&mut rf, &mut lf, total, &format!("⬇ {}", fname), sftp_state)
            .map_err(|e| format!("Ошибка скачивания {}: {}", fname, e))?;
        Ok(())
    }
}

fn upload_recursive(
    sftp: &Sftp,
    local_src: &Path,
    remote_dest: &str,
    sftp_state: &Arc<Mutex<SftpState>>,
) -> Result<(), String> {
    let meta = fs::symlink_metadata(local_src)
        .map_err(|e| format!("Ошибка чтения метаданных {}: {}", local_src.display(), e))?;
    if meta.file_type().is_symlink() {
        return Ok(());
    }
    if meta.is_dir() {
        if let Err(e) = sftp.mkdir(Path::new(remote_dest), 0o755) {
            let already_dir = sftp
                .stat(Path::new(remote_dest))
                .map(|st| st.is_dir())
                .unwrap_or(false);
            if !already_dir {
                return Err(format!("Не удалось создать папку {}: {}", remote_dest, e));
            }
        }
        let entries = fs::read_dir(local_src).map_err(|e| format!("Ошибка чтения папки: {}", e))?;
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            let child_remote = join_remote(remote_dest, &name);
            upload_recursive(sftp, &path, &child_remote, sftp_state)?;
        }
        Ok(())
    } else {
        let total = fs::metadata(local_src).map(|m| m.len()).unwrap_or(0);
        let mut lf =
            File::open(local_src).map_err(|e| format!("Ошибка чтения {}: {}", local_src.display(), e))?;
        let mut rf = sftp
            .create(Path::new(remote_dest))
            .map_err(|e| format!("Ошибка создания {}: {}", remote_dest, e))?;
        let fname = local_src
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        copy_with_progress(&mut lf, &mut rf, total, &format!("⬆ {}", fname), sftp_state)
            .map_err(|e| format!("Ошибка загрузки {}: {}", fname, e))?;
        Ok(())
    }
}

// === START: [2026-11-27] Резервный PTY-транспорт через системный OpenSSH с legacy-алгоритмами для Cisco ASA ===
// === START: [2026-11-30] Keepalive и отслеживание обрыва для резервного OpenSSH PTY ===
#[cfg(not(target_os = "android"))]
fn run_legacy_openssh_pty(
    profile: &Profile,
    term: &SharedTerminal,
    rx: &Receiver<SessionCommand>,
    cols: u16,
    rows: u16,
    conn_state: &Arc<Mutex<SessionConnState>>,
    cancelled: &Arc<AtomicBool>,
) {
    let pty_system = native_pty_system();
    let pair = match pty_system.openpty(PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    }) {
        Ok(p) => p,
        Err(e) => {
            let msg = format!("Ошибка открытия PTY для legacy SSH: {}", e);
            term.write_bytes(format!("\r\n[{}]\r\n", msg).as_bytes());
            set_conn_state(
                conn_state,
                term,
                cancelled,
                SessionConnState::Disconnected {
                    reason: msg,
                    clean_exit: false,
                },
            );
            return;
        }
    };

    let mut cmd = CommandBuilder::new("ssh");
    let mut args: Vec<String> = vec![
        "-tt".to_string(),
        "-o".to_string(),
        "KexAlgorithms=+diffie-hellman-group14-sha1,diffie-hellman-group1-sha1,diffie-hellman-group-exchange-sha1".to_string(),
        "-o".to_string(),
        "HostKeyAlgorithms=+ssh-rsa".to_string(),
        "-o".to_string(),
        "PubkeyAcceptedAlgorithms=+ssh-rsa".to_string(),
        "-o".to_string(),
        "Ciphers=+aes128-cbc,aes256-cbc,3des-cbc".to_string(),
        "-o".to_string(),
        "StrictHostKeyChecking=accept-new".to_string(),
    ];
    let ka = global_ssh_keepalive_secs();
    if ka > 0 {
        args.push("-o".to_string());
        args.push(format!("ServerAliveInterval={}", ka));
        args.push("-o".to_string());
        args.push("ServerAliveCountMax=3".to_string());
        args.push("-o".to_string());
        args.push("TCPKeepAlive=yes".to_string());
    }
    match &profile.auth_type {
        AuthType::KeyFile(p) if !p.trim().is_empty() => {
            args.push("-i".to_string());
            args.push(expand_tilde_path(p).to_string_lossy().to_string());
        }
        AuthType::Default => {
            let (def_mode, def_path) = global_default_ssh_key();
            if def_mode == DefaultSshKeyMode::KeyFile && !def_path.trim().is_empty() {
                args.push("-i".to_string());
                args.push(expand_tilde_path(&def_path).to_string_lossy().to_string());
            }
        }
        _ => {}
    }
    args.push("-p".to_string());
    args.push(profile.port.to_string());
    args.push("--".to_string());
    args.push(format!(
        "{}@{}",
        profile.username,
        clean_host_for_socket(&profile.host)
    ));
    cmd.args(args);
    let term_type = if profile.cisco_mode { "vt100" } else { &profile.term_type };
    cmd.env("TERM", term_type);
    cmd.env("LANG", "en_US.UTF-8");

// === START: [2026-11-30] Завершение дочернего процесса legacy OpenSSH PTY при закрытии сессии ===
    let mut child = match pair.slave.spawn_command(cmd) {
        Ok(c) => c,
        Err(e) => {
            let msg = format!("Ошибка запуска ssh: {}", e);
            term.write_bytes(format!("\r\n[{}]\r\n", msg).as_bytes());
            set_conn_state(
                conn_state,
                term,
                cancelled,
                SessionConnState::Disconnected {
                    reason: msg,
                    clean_exit: false,
                },
            );
            return;
        }
    };
    drop(pair.slave);

    let mut reader = match pair.master.try_clone_reader() {
        Ok(r) => r,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            let msg = format!("Ошибка PTY reader: {}", e);
            term.write_bytes(format!("\r\n[{}]\r\n", msg).as_bytes());
            set_conn_state(
                conn_state,
                term,
                cancelled,
                SessionConnState::Disconnected {
                    reason: msg,
                    clean_exit: false,
                },
            );
            return;
        }
    };
    let mut writer = match pair.master.take_writer() {
        Ok(w) => w,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            let msg = format!("Ошибка PTY writer: {}", e);
            term.write_bytes(format!("\r\n[{}]\r\n", msg).as_bytes());
            set_conn_state(
                conn_state,
                term,
                cancelled,
                SessionConnState::Disconnected {
                    reason: msg,
                    clean_exit: false,
                },
            );
            return;
        }
    };
    let master_pty = Arc::new(Mutex::new(pair.master));
    let term_read = term.clone();
    let reader_eof = Arc::new(AtomicBool::new(false));
    let reader_eof_bg = reader_eof.clone();

    set_conn_state(conn_state, term, cancelled, SessionConnState::Connected);

    thread::spawn(move || {
        let mut buf = [0u8; 8192];
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 {
                break;
            }
            term_read.write_bytes(&buf[..n]);
        }
        reader_eof_bg.store(true, Ordering::Relaxed);
        term_read.request_repaint();
    });

    let mut disconnect_info: Option<(String, bool)> = None;
    loop {
        if cancelled.load(Ordering::Relaxed) {
            break;
        }
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(SessionCommand::Input(data)) => {
                if let Err(e) = writer.write_all(&data) {
                    disconnect_info = Some((format!("Ошибка записи: {}", e), false));
                    break;
                }
                let _ = writer.flush();
            }
            Ok(SessionCommand::Resize(nc, nr)) => {
                if let Ok(m) = master_pty.lock() {
                    let _ = m.resize(PtySize {
                        rows: nr,
                        cols: nc,
                        pixel_width: 0,
                        pixel_height: 0,
                    });
                }
            }
            Ok(SessionCommand::ProbeNow) => {}
            Err(RecvTimeoutError::Timeout) => {
                if let Ok(Some(status)) = child.try_wait() {
                    let ok = status.success();
                    let reason = if ok {
                        "Сессия завершена".to_string()
                    } else {
                        "Соединение разорвано".to_string()
                    };
                    disconnect_info = Some((reason, ok));
                    break;
                }
                if reader_eof.load(Ordering::Relaxed) {
                    let ok = child.try_wait().ok().flatten().map(|s| s.success()).unwrap_or(false);
                    let reason = if ok {
                        "Сессия завершена".to_string()
                    } else {
                        "Соединение разорвано".to_string()
                    };
                    disconnect_info = Some((reason, ok));
                    break;
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    if let Some((reason, clean_exit)) = disconnect_info {
        if !cancelled.load(Ordering::Relaxed) {
            term.write_bytes(format!("\r\n[{}]\r\n", reason).as_bytes());
            set_conn_state(
                conn_state,
                term,
                cancelled,
                SessionConnState::Disconnected { reason, clean_exit },
            );
        }
    }
// === END: [2026-11-30] Завершение дочернего процесса legacy OpenSSH PTY при закрытии сессии ===
}
// === END: [2026-11-30] Keepalive и отслеживание обрыва для резервного OpenSSH PTY ===
// === END: [2026-11-27] Резервный PTY-транспорт через системный OpenSSH с legacy-алгоритмами для Cisco ASA ===

// === START: [2026-12-13] Выбор локальной оболочки Windows, диагностика PTY и запуск от имени администратора ===
#[cfg(target_os = "windows")]
fn resolve_windows_shell(win_shell: WindowsLocalShell) -> (String, Vec<&'static str>, &'static str) {
    let ps_sys = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";
    let pwsh_pf = r"C:\Program Files\PowerShell\7\pwsh.exe";
    let cmd_sys = std::env::var("COMSPEC")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| r"C:\Windows\System32\cmd.exe".to_string());

    match win_shell {
        WindowsLocalShell::Cmd => (cmd_sys, Vec::new(), "cmd"),
        WindowsLocalShell::Pwsh => {
            if Path::new(pwsh_pf).exists() {
                (pwsh_pf.to_string(), vec!["-NoLogo"], "pwsh")
            } else {
                ("pwsh.exe".to_string(), vec!["-NoLogo"], "pwsh")
            }
        }
        WindowsLocalShell::PowerShell => {
            if Path::new(ps_sys).exists() {
                (ps_sys.to_string(), vec!["-NoLogo"], "powershell")
            } else {
                (cmd_sys, Vec::new(), "cmd")
            }
        }
    }
}

#[cfg(target_os = "windows")]
pub fn is_windows_admin() -> bool {
    use std::ffi::c_void;
    const TOKEN_QUERY: u32 = 0x0008;
    const TOKEN_ELEVATION: u32 = 20;

    #[repr(C)]
    struct TokenElevation {
        token_is_elevated: u32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn CloseHandle(h_object: *mut c_void) -> i32;
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn OpenProcessToken(
            process_handle: *mut c_void,
            desired_access: u32,
            token_handle: *mut *mut c_void,
        ) -> i32;
        fn GetTokenInformation(
            token_handle: *mut c_void,
            token_information_class: u32,
            token_information: *mut c_void,
            token_information_length: u32,
            return_length: *mut u32,
        ) -> i32;
    }

    unsafe {
        let mut token: *mut c_void = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevation = TokenElevation {
            token_is_elevated: 0,
        };
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TOKEN_ELEVATION,
            (&mut elevation as *mut TokenElevation).cast::<c_void>(),
            std::mem::size_of::<TokenElevation>() as u32,
            &mut ret_len,
        );
        CloseHandle(token);
        ok != 0 && elevation.token_is_elevated != 0
    }
}

#[cfg(not(target_os = "windows"))]
pub fn is_windows_admin() -> bool {
    false
}

#[cfg(target_os = "windows")]
fn windows_shell_execute_runas(exe: &str, args: Option<&str>) -> Result<(), String> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    fn to_wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: *mut c_void,
            lp_operation: *const u16,
            lp_file: *const u16,
            lp_parameters: *const u16,
            lp_directory: *const u16,
            n_show_cmd: i32,
        ) -> isize;
    }

    let op_w = to_wide("runas");
    let file_w = to_wide(exe);
    let args_w = args.map(to_wide);
    let args_ptr = args_w
        .as_ref()
        .map_or(std::ptr::null(), |v| v.as_ptr());

    let res = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op_w.as_ptr(),
            file_w.as_ptr(),
            args_ptr,
            std::ptr::null(),
            1, // SW_SHOWNORMAL
        )
    };
    if res > 32 {
        Ok(())
    } else {
        Err(format!("ShellExecuteW(runas) вернул код {res}"))
    }
}

pub fn relaunch_as_admin() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let exe = std::env::current_exe()
            .map_err(|e| format!("Не удалось определить путь к exe: {e}"))?;
        return windows_shell_execute_runas(&exe.to_string_lossy(), None);
    }
    #[cfg(not(target_os = "windows"))]
    Err("Доступно только на Windows".to_string())
}

pub fn launch_external_admin_shell(win_shell: WindowsLocalShell) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let (exe, args, _) = resolve_windows_shell(win_shell);
        let joined = if args.is_empty() {
            None
        } else {
            Some(args.join(" "))
        };
        return windows_shell_execute_runas(&exe, joined.as_deref());
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = win_shell;
        Err("Доступно только на Windows".to_string())
    }
}
// === END: [2026-12-13] Выбор локальной оболочки Windows, диагностика PTY и запуск от имени администратора ===

impl Session {
    pub fn new_local(cols: u16, rows: u16) -> Result<Self, Box<dyn std::error::Error>> {
        Self::new_local_with_shell(cols, rows, WindowsLocalShell::default())
    }

    pub fn new_local_with_shell(
        cols: u16,
        rows: u16,
        win_shell: WindowsLocalShell,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let terminal = SharedTerminal::new(cols, rows);
        let term_clone = terminal.clone();
        let (tx, rx): (Sender<SessionCommand>, Receiver<SessionCommand>) = unbounded();

        #[cfg(target_os = "windows")]
        {
            let (shell, shell_args, _short_title) = resolve_windows_shell(win_shell);
            let cwd = dirs::home_dir().unwrap_or_else(|| PathBuf::from(r"C:\"));
            let (win_pty, mut reader, writer) =
                crate::win_pty::WinConPty::spawn(&shell, &shell_args, &cwd, cols, rows)?;
            let writer_shared = Arc::new(Mutex::new(writer));
            let writer_for_reader = Arc::clone(&writer_shared);

            thread::spawn(move || {
                let mut buf = [0u8; 8192];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => {
                            term_clone.write_bytes(
                                "\r\n\x1b[33m[Локальная оболочка завершила работу]\x1b[0m\r\n"
                                    .as_bytes(),
                            );
                            break;
                        }
                        Ok(n) => {
                            let replies = term_clone.write_bytes_with_replies(&buf[..n]);
                            if !replies.is_empty() {
                                if let Ok(mut w) = writer_for_reader.lock() {
                                    let _ = w.write_all(&replies);
                                    let _ = w.flush();
                                }
                            }
                        }
                        Err(e) => {
                            let msg = format!(
                                "\r\n\x1b[31m[Ошибка чтения локального PTY: {}]\x1b[0m\r\n",
                                e
                            );
                            term_clone.write_bytes(msg.as_bytes());
                            break;
                        }
                    }
                }
            });

            thread::spawn(move || {
                while let Ok(cmd) = rx.recv() {
                    match cmd {
                        SessionCommand::Input(data) => {
                            if let Ok(mut w) = writer_shared.lock() {
                                if w.write_all(&data).is_err() {
                                    break;
                                }
                                let _ = w.flush();
                            } else {
                                break;
                            }
                        }
                        SessionCommand::Resize(c, r) => {
                            win_pty.resize(c, r);
                        }
                        SessionCommand::ProbeNow => {}
                    }
                }
                drop(win_pty);
            });
        }

        #[cfg(not(target_os = "windows"))]
        {
            let _ = win_shell;
            let pty_system = native_pty_system();
            let pair = pty_system.openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })?;

            let shell = std::env::var("SHELL").unwrap_or_else(|_| {
                if cfg!(target_os = "android") {
                    "/system/bin/sh".to_string()
                } else if std::path::Path::new("/bin/zsh").exists() {
                    "/bin/zsh".to_string()
                } else if std::path::Path::new("/bin/bash").exists() {
                    "/bin/bash".to_string()
                } else {
                    "/bin/sh".to_string()
                }
            });

            let mut cmd = CommandBuilder::new(&shell);
            #[cfg(target_os = "android")]
            {
                let data_dir = crate::profile::app_data_dir();
                let _ = fs::create_dir_all(&data_dir);
                cmd.cwd(&data_dir);
                cmd.env("HOME", data_dir.to_string_lossy().as_ref());
                cmd.env("PATH", "/system/bin:/system/xbin:/vendor/bin");
            }
            #[cfg(not(target_os = "android"))]
            {
                cmd.arg("-l");
                if let Some(home) = dirs::home_dir() {
                    cmd.cwd(home);
                }
            }
            cmd.env("TERM", "xterm-256color");
            cmd.env("COLORTERM", "truecolor");
            cmd.env("LANG", "en_US.UTF-8");
            cmd.env("LC_ALL", "en_US.UTF-8");

            let mut child = pair.slave.spawn_command(cmd)?;
            drop(pair.slave);

            let mut reader = pair.master.try_clone_reader()?;
            let writer = pair.master.take_writer()?;
            let writer_shared = Arc::new(Mutex::new(writer));
            let writer_for_reader = Arc::clone(&writer_shared);
            let master_pty = Arc::new(Mutex::new(pair.master));

            thread::spawn(move || {
                let mut buf = [0u8; 8192];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => {
                            term_clone.write_bytes(
                                "\r\n\x1b[33m[Локальная оболочка завершила работу]\x1b[0m\r\n"
                                    .as_bytes(),
                            );
                            break;
                        }
                        Ok(n) => {
                            let replies = term_clone.write_bytes_with_replies(&buf[..n]);
                            if !replies.is_empty() {
                                if let Ok(mut w) = writer_for_reader.lock() {
                                    let _ = w.write_all(&replies);
                                    let _ = w.flush();
                                }
                            }
                        }
                        Err(e) => {
                            let msg = format!(
                                "\r\n\x1b[31m[Ошибка чтения локального PTY: {}]\x1b[0m\r\n",
                                e
                            );
                            term_clone.write_bytes(msg.as_bytes());
                            break;
                        }
                    }
                }
            });

            let master_resize = master_pty.clone();
            thread::spawn(move || {
                while let Ok(cmd) = rx.recv() {
                    match cmd {
                        SessionCommand::Input(data) => {
                            if let Ok(mut w) = writer_shared.lock() {
                                if w.write_all(&data).is_err() {
                                    break;
                                }
                                let _ = w.flush();
                            } else {
                                break;
                            }
                        }
                        SessionCommand::Resize(c, r) => {
                            if let Ok(m) = master_resize.lock() {
                                let _ = m.resize(PtySize {
                                    rows: r,
                                    cols: c,
                                    pixel_width: 0,
                                    pixel_height: 0,
                                });
                            }
                        }
                        SessionCommand::ProbeNow => {}
                    }
                }
                let _ = child.kill();
                let _ = child.wait();
            });
        }
// === END: [2026-12-14] Прямой Win32 ConPTY (dwFlags=0) на Windows и write_bytes_with_replies для локального PTY ===
// === END: [2026-11-30] Управление дочерним процессом локального PTY (kill/wait при закрытии вкладки) ===

        Ok(Self {
            id: format!(
                "local-{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_millis()
            ),
            title: "local".to_string(),
            terminal,
            kind: SessionKind::Local,
            tx_cmd: tx,
            paste_delay_ms: 0,
            sftp_open: false,
            tunnels_open: false,
            tunnels: None,
            sftp_state: Arc::new(Mutex::new(SftpState::default())),
            last_seen_seq: 0,
            has_unread: false,
            notify_on_finish: false,
            command_started_at: None,
            command_start_seq: 0,
            input_line_buf: String::new(),
            last_command: None,
            pending_resize: None,
            has_resized_once: false,
            conn_state: Arc::new(Mutex::new(SessionConnState::Local)),
            worker_cancelled: Arc::new(AtomicBool::new(false)),
            paste_cancel_gen: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            had_connected_once: false,
            auto_reconnect_attempts: 0,
            next_reconnect_at: None,
            auto_reconnect_cancelled: false,
            fetched_remote_history: false,
        })
    }

// === START: [2026-11-30] Фоновый рабочий поток SSH с keepalive, ProbeNow и отслеживанием обрыва ===
    fn spawn_ssh_worker(
        p_clone: Profile,
        term_clone: SharedTerminal,
        rx: Receiver<SessionCommand>,
        cols: u16,
        rows: u16,
        conn_state: Arc<Mutex<SessionConnState>>,
        cancelled: Arc<AtomicBool>,
    ) {
        thread::spawn(move || {
            term_clone.write_bytes(
                format!(
                    "Подключение к {}:{} ({})...\r\n",
                    p_clone.host, p_clone.port, p_clone.username
                )
                .as_bytes(),
            );

            let sess = match establish_ssh_session(&p_clone) {
                Ok(s) => s,
                Err(err) => {
// === START: [2026-12-01] На Android не запускать OpenSSH fallback, показывать реальную ошибку libssh2 ===
                    #[cfg(not(target_os = "android"))]
                    if (err.contains("-5")
                        || err.contains("Unable to exchange encryption keys")
                        || err.contains("Ошибка авторизации"))
                        && !err.contains("Файл ключа не найден")
                        && !err.contains("Не удалось прочитать ключ")
                        && !err.contains("Вставлен публичный ключ")
                    {
                        term_clone.write_bytes(format!("\r\n[libssh2: {err}]\r\n[Режим совместимости SSH...]\r\n").as_bytes());
                        run_legacy_openssh_pty(
                            &p_clone,
                            &term_clone,
                            &rx,
                            cols,
                            rows,
                            &conn_state,
                            &cancelled,
                        );
                        return;
                    }
// === END: [2026-12-01] На Android не запускать OpenSSH fallback, показывать реальную ошибку libssh2 ===
                    term_clone.write_bytes(format!("\r\n[{}]\r\n", err).as_bytes());
                    set_conn_state(
                        &conn_state,
                        &term_clone,
                        &cancelled,
                        SessionConnState::Disconnected {
                            reason: err,
                            clean_exit: false,
                        },
                    );
                    return;
                }
            };

            let mut channel = match sess.channel_session() {
                Ok(c) => c,
                Err(e) => {
                    let msg = format!("Ошибка открытия канала: {}", e);
                    term_clone.write_bytes(format!("\r\n[{}]\r\n", msg).as_bytes());
                    set_conn_state(
                        &conn_state,
                        &term_clone,
                        &cancelled,
                        SessionConnState::Disconnected {
                            reason: msg,
                            clean_exit: false,
                        },
                    );
                    return;
                }
            };

            let term_type = if p_clone.cisco_mode {
                "vt100"
            } else {
                &p_clone.term_type
            };
            if let Err(e) = channel.request_pty(term_type, None, Some((cols as u32, rows as u32, 0, 0))) {
                term_clone.write_bytes(format!("\r\n[Предупреждение PTY: {}]\r\n", e).as_bytes());
            }

            if let Err(e) = channel.shell() {
                let msg = format!("Ошибка запуска shell: {}", e);
                term_clone.write_bytes(format!("\r\n[{}]\r\n", msg).as_bytes());
                set_conn_state(
                    &conn_state,
                    &term_clone,
                    &cancelled,
                    SessionConnState::Disconnected {
                        reason: msg,
                        clean_exit: false,
                    },
                );
                return;
            }

            set_conn_state(&conn_state, &term_clone, &cancelled, SessionConnState::Connected);
            sess.set_blocking(false);

            let mut active_ka = global_ssh_keepalive_secs();
            // want_reply=false: libssh2 не освобождает SSH_MSG_REQUEST_FAILURE, а TCP ACK всё равно проверяет канал
            sess.set_keepalive(false, active_ka);
            let mut last_keepalive = Instant::now();

            let mut buf = [0u8; 8192];
            let mut pending_out: VecDeque<u8> = VecDeque::new();
            let mut idle_polls: u32 = 0;
            'ssh_loop: loop {
                if cancelled.load(Ordering::Relaxed) {
                    let _ = channel.close();
                    break 'ssh_loop;
                }
                let mut did_work = false;
                let mut force_probe = false;

                match channel.read(&mut buf) {
                    Ok(0) => {
                        if channel.eof() {
                            if !cancelled.load(Ordering::Relaxed) {
                                term_clone.write_bytes("\r\n[Соединение закрыто сервером]\r\n".as_bytes());
                                set_conn_state(
                                    &conn_state,
                                    &term_clone,
                                    &cancelled,
                                    SessionConnState::Disconnected {
                                        reason: "Соединение закрыто сервером".to_string(),
                                        clean_exit: true,
                                    },
                                );
                            }
                            break;
                        }
                    }
                    Ok(n) => {
                        let replies = term_clone.write_bytes_with_replies(&buf[..n]);
                        if !replies.is_empty() {
                            pending_out.extend(replies);
                        }
                        did_work = true;
                    }
                    Err(ref e) if e.kind() == ErrorKind::WouldBlock => {}
                    Err(e) => {
                        if !cancelled.load(Ordering::Relaxed) {
                            let msg = format!("Соединение разорвано: {}", e);
                            term_clone.write_bytes(format!("\r\n\x1b[31m[{}]\x1b[0m\r\n", msg).as_bytes());
                            set_conn_state(
                                &conn_state,
                                &term_clone,
                                &cancelled,
                                SessionConnState::Disconnected {
                                    reason: msg,
                                    clean_exit: false,
                                },
                            );
                        }
                        break;
                    }
                }

                let mut latest_resize: Option<(u16, u16)> = None;
                while pending_out.len() < 256 * 1024 {
                    match rx.try_recv() {
                        Ok(SessionCommand::Input(data)) => {
                            did_work = true;
                            pending_out.extend(data);
                        }
                        Ok(SessionCommand::Resize(c, r)) => {
                            did_work = true;
                            latest_resize = Some((c, r));
                        }
                        Ok(SessionCommand::ProbeNow) => {
                            force_probe = true;
                        }
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => {
                            let _ = channel.close();
                            break 'ssh_loop;
                        }
                    }
                }
                while !pending_out.is_empty() {
                    let slice = pending_out.make_contiguous();
                    match channel.write(slice) {
                        Ok(0) => break,
                        Ok(wn) => {
                            pending_out.drain(..wn);
                            did_work = true;
                        }
                        Err(ref e) if e.kind() == ErrorKind::WouldBlock => break,
                        Err(e) => {
                            if !cancelled.load(Ordering::Relaxed) {
                                let msg = format!("Ошибка записи SSH: {}", e);
                                term_clone.write_bytes(format!("\r\n\x1b[31m[{}]\x1b[0m\r\n", msg).as_bytes());
                                set_conn_state(
                                    &conn_state,
                                    &term_clone,
                                    &cancelled,
                                    SessionConnState::Disconnected {
                                        reason: msg,
                                        clean_exit: false,
                                    },
                                );
                            }
                            break 'ssh_loop;
                        }
                    }
                }
                if let Some((c, r)) = latest_resize {
                    sess.set_blocking(true);
                    let _ = channel.request_pty_size(c as u32, r as u32, None, None);
                    sess.set_blocking(false);
                }

                let cur_ka = global_ssh_keepalive_secs();
                if cur_ka != active_ka {
                    sess.set_keepalive(false, cur_ka);
                    active_ka = cur_ka;
                }

                if force_probe {
                    sess.set_keepalive(false, 2);
                    let probe_res = sess.keepalive_send();
                    sess.set_keepalive(false, active_ka);
                    last_keepalive = Instant::now();
                    if let Err(e) = probe_res {
                        if !cancelled.load(Ordering::Relaxed) {
                            let msg = format!("Соединение потеряно после пробуждения: {}", e);
                            term_clone.write_bytes(format!("\r\n\x1b[31m[{}]\x1b[0m\r\n", msg).as_bytes());
                            set_conn_state(
                                &conn_state,
                                &term_clone,
                                &cancelled,
                                SessionConnState::Disconnected {
                                    reason: msg,
                                    clean_exit: false,
                                },
                            );
                        }
                        break 'ssh_loop;
                    }
                } else if active_ka > 0 && last_keepalive.elapsed() >= Duration::from_secs(active_ka as u64) {
                    last_keepalive = Instant::now();
                    if let Err(e) = sess.keepalive_send() {
                        if !cancelled.load(Ordering::Relaxed) {
                            let msg = format!("Соединение разорвано (keepalive): {}", e);
                            term_clone.write_bytes(format!("\r\n\x1b[31m[{}]\x1b[0m\r\n", msg).as_bytes());
                            set_conn_state(
                                &conn_state,
                                &term_clone,
                                &cancelled,
                                SessionConnState::Disconnected {
                                    reason: msg,
                                    clean_exit: false,
                                },
                            );
                        }
                        break 'ssh_loop;
                    }
                }

                if did_work {
                    idle_polls = 0;
                } else {
                    idle_polls = idle_polls.saturating_add(1);
                    let wait_ms = if idle_polls <= 3 {
                        1
                    } else if idle_polls <= 20 {
                        4
                    } else {
                        12
                    };
                    thread::sleep(Duration::from_millis(wait_ms));
                }
            }
        });
    }
// === END: [2026-11-30] Фоновый рабочий поток SSH с keepalive, ProbeNow и отслеживанием обрыва ===

    pub fn new_ssh(profile: Profile, cols: u16, rows: u16) -> Result<Self, Box<dyn std::error::Error>> {
        let terminal = SharedTerminal::new(cols, rows);
        let term_clone = terminal.clone();
        let (tx, rx): (Sender<SessionCommand>, Receiver<SessionCommand>) = unbounded();

// === START: [2026-11-27] Учёт опции hide_host_in_tab_title при формировании заголовка вкладки ===
        let title = if profile.hide_host_in_tab_title || profile.name == profile.host {
            profile.name.clone()
        } else {
            format!("{} ({})", profile.name, profile.host)
        };
// === END: [2026-11-27] Учёт опции hide_host_in_tab_title при формировании заголовка вкладки ===
        let paste_delay = profile.paste_line_delay_ms;
        let conn_state = Arc::new(Mutex::new(SessionConnState::Connecting));
        let worker_cancelled = Arc::new(AtomicBool::new(false));
        Self::spawn_ssh_worker(
            profile.clone(),
            term_clone,
            rx,
            cols,
            rows,
            conn_state.clone(),
            worker_cancelled.clone(),
        );

        // Фоновый высокоскоростной поток SFTP
        let (tx_sftp, rx_sftp): (Sender<SftpCommand>, Receiver<SftpCommand>) = unbounded();
        let sftp_state = Arc::new(Mutex::new(SftpState {
            cwd: "/".to_string(),
            files: Arc::new(Vec::new()),
            loading: false,
            status: None,
            progress: SftpProgress::default(),
            completed_ops_seq: 0,
        }));
        let sftp_state_bg = sftp_state.clone();
        let p_sftp = profile.clone();

// === START: [2026-11-27] Кеширование открытого SFTP-канала поверх SSH-сессии ===
        thread::spawn(move || {
            let mut cached_sess: Option<Ssh2Session> = None;
            let mut cached_sftp: Option<ssh2::Sftp> = None;

            while let Ok(cmd) = rx_sftp.recv() {
                if cached_sess.is_none() {
                    cached_sftp = None;
                    if let Ok(mut st) = sftp_state_bg.lock() {
                        st.loading = true;
                        st.status = Some("Подключение SFTP...".to_string());
                    }
                    match establish_ssh_session(&p_sftp) {
                        Ok(s) => {
// === START: [2026-11-30] Таймаут 15с для фонового SFTP-канала (защита от зависания после сна) ===
                            s.set_timeout(15_000);
// === END: [2026-11-30] Таймаут 15с для фонового SFTP-канала (защита от зависания после сна) ===
                            if let Ok(sftp) = s.sftp() {
                                if let Ok(home_path) = sftp.realpath(Path::new(".")) {
                                    if let Ok(mut st) = sftp_state_bg.lock() {
                                        st.cwd = home_path.to_string_lossy().to_string();
                                    }
                                }
                                cached_sftp = Some(sftp);
                            }
                            cached_sess = Some(s);
                        }
                        Err(e) => {
                            if let Ok(mut st) = sftp_state_bg.lock() {
                                st.loading = false;
                                st.status = Some(format!("Ошибка SFTP: {}", e));
                            }
                            continue;
                        }
                    }
                }

                let Some(sess) = cached_sess.as_ref() else {
                    continue;
                };
                if cached_sftp.is_none() {
                    match sess.sftp() {
                        Ok(sftp) => {
                            cached_sftp = Some(sftp);
                        }
                        Err(e) => {
                            cached_sess = None;
                            if let Ok(mut st) = sftp_state_bg.lock() {
                                st.loading = false;
                                st.progress.active = false;
                                st.status = Some(format!("SFTP отключён: {}", e));
                            }
                            continue;
                        }
                    }
                }
                let Some(sftp) = cached_sftp.as_ref() else {
                    continue;
                };

                match cmd {
// === START: [2026-12-18] Обработка OpenAtTerminalCwd, Rename и Delete в SFTP-воркере ===
                    SftpCommand::OpenAtTerminalCwd {
                        prompt_full_cwd,
                        prompt_basename,
                    } => {
                        let home = sftp
                            .realpath(Path::new("."))
                            .unwrap_or_else(|_| PathBuf::from("/"));
                        let resolve_dir = |cand: &str| -> Option<PathBuf> {
                            let c = cand.trim();
                            if c.is_empty() {
                                return None;
                            }
                            let p = if c == "~" {
                                home.clone()
                            } else if let Some(rest) = c.strip_prefix("~/") {
                                home.join(rest)
                            } else {
                                PathBuf::from(c)
                            };
                            let st = sftp.stat(&p).ok()?;
                            if st.is_dir() {
                                sftp.realpath(&p).ok().or(Some(p))
                            } else {
                                None
                            }
                        };

                        let chosen = prompt_full_cwd
                            .as_deref()
                            .and_then(&resolve_dir)
                            .or_else(|| {
                                prompt_basename.as_deref().and_then(|base| {
                                    let safe = !base.is_empty()
                                        && !base.contains('/')
                                        && !base.contains('\0');
                                    if !safe {
                                        return None;
                                    }
                                    probe_remote_shell_cwd(sess, Some(base))
                                        .as_deref()
                                        .and_then(&resolve_dir)
                                        .or_else(|| resolve_dir(&home.join(base).to_string_lossy()))
                                })
                            })
                            .or_else(|| {
                                probe_remote_shell_cwd(sess, None)
                                    .as_deref()
                                    .and_then(&resolve_dir)
                            })
                            .unwrap_or(home);

                        let resolved_str = chosen.to_string_lossy().to_string();
                        match read_dir_entries(sftp, &chosen) {
                            Ok(entries) => {
                                if let Ok(mut st) = sftp_state_bg.lock() {
                                    st.cwd = resolved_str;
                                    st.files = Arc::new(entries);
                                    st.loading = false;
                                    st.status = Some(format!("Элементов: {}", st.files.len()));
                                }
                            }
                            Err(e) => {
                                if sftp.realpath(Path::new(".")).is_err() {
                                    cached_sftp = None;
                                    cached_sess = None;
                                }
                                if let Ok(mut st) = sftp_state_bg.lock() {
                                    st.loading = false;
                                    st.status = Some(format!("Ошибка SFTP: {e}"));
                                }
                            }
                        }
                    }
                    SftpCommand::Rename { from, to } => {
                        let res = sftp.rename(&from, &to, None);
                        let cur_cwd = sftp_state_bg
                            .lock()
                            .map(|s| s.cwd.clone())
                            .unwrap_or_else(|_| "/".to_string());
                        let entries = read_dir_entries(sftp, Path::new(&cur_cwd)).ok();
                        let conn_dead = (res.is_err() || entries.is_none())
                            && sftp.realpath(Path::new(".")).is_err();
                        if conn_dead {
                            cached_sftp = None;
                            cached_sess = None;
                        }
                        if let Ok(mut st) = sftp_state_bg.lock() {
                            if let Some(e) = entries {
                                st.files = Arc::new(e);
                            }
                            st.loading = false;
                            st.completed_ops_seq = st.completed_ops_seq.wrapping_add(1);
                            st.status = Some(match res {
                                Ok(()) => "Переименовано".to_string(),
                                Err(e) => format!("Ошибка переименования: {e}"),
                            });
                        }
                    }
                    SftpCommand::Delete { items } => {
                        fn remove_sftp_dir_recursive(
                            sftp: &ssh2::Sftp,
                            dir: &Path,
                        ) -> Result<(), ssh2::Error> {
                            if let Ok(entries) = sftp.readdir(dir) {
                                for (path, stat) in entries {
                                    let name = path
                                        .file_name()
                                        .map(|n| n.to_string_lossy().to_string())
                                        .unwrap_or_default();
                                    if name.is_empty() || name == "." || name == ".." {
                                        continue;
                                    }
                                    if stat.is_dir() {
                                        remove_sftp_dir_recursive(sftp, &path)?;
                                    } else {
                                        sftp.unlink(&path)?;
                                    }
                                }
                            }
                            sftp.rmdir(dir)
                        }
                        let mut ok_cnt = 0usize;
                        let mut last_err: Option<String> = None;
                        for (path, is_dir) in items {
                            let res = if is_dir {
                                remove_sftp_dir_recursive(sftp, &path)
                            } else {
                                sftp.unlink(&path)
                            };
                            match res {
                                Ok(()) => ok_cnt += 1,
                                Err(e) => last_err = Some(e.to_string()),
                            }
                        }
                        let cur_cwd = sftp_state_bg
                            .lock()
                            .map(|s| s.cwd.clone())
                            .unwrap_or_else(|_| "/".to_string());
                        let entries = read_dir_entries(sftp, Path::new(&cur_cwd)).ok();
                        let conn_dead = (last_err.is_some() || entries.is_none())
                            && sftp.realpath(Path::new(".")).is_err();
                        if conn_dead {
                            cached_sftp = None;
                            cached_sess = None;
                        }
                        if let Ok(mut st) = sftp_state_bg.lock() {
                            if let Some(e) = entries {
                                st.files = Arc::new(e);
                            }
                            st.loading = false;
                            st.completed_ops_seq = st.completed_ops_seq.wrapping_add(1);
                            st.status = Some(if let Some(err) = last_err {
                                format!("Удалено: {ok_cnt}, ошибка: {err}")
                            } else {
                                format!("Удалено элементов: {ok_cnt}")
                            });
                        }
                    }
// === END: [2026-12-18] Обработка OpenAtTerminalCwd, Rename и Delete в SFTP-воркере ===
                    SftpCommand::ListDir(req_path) => {
                        let target_path = if req_path.is_empty() {
                            sftp_state_bg
                                .lock()
                                .map(|s| s.cwd.clone())
                                .unwrap_or_else(|_| "/".to_string())
                        } else {
                            req_path
                        };

                        let resolved = sftp
                            .realpath(Path::new(&target_path))
                            .map(|p| p.to_string_lossy().to_string())
                            .unwrap_or(target_path);

                        match read_dir_entries(sftp, Path::new(&resolved)) {
                            Ok(entries) => {
                                if let Ok(mut st) = sftp_state_bg.lock() {
                                    st.cwd = resolved;
                                    st.files = Arc::new(entries);
                                    st.loading = false;
                                    st.status = Some(format!("Элементов: {}", st.files.len()));
                                }
                            }
                            Err(e) => {
                                if sftp.realpath(Path::new(".")).is_err() {
                                    cached_sftp = None;
                                    cached_sess = None;
                                }
                                if let Ok(mut st) = sftp_state_bg.lock() {
                                    st.loading = false;
                                    st.status = Some(format!("Ошибка чтения: {}", e));
                                }
                            }
                        }
                    }
                    SftpCommand::Mkdir(dir_path) => {
                        match sftp.mkdir(Path::new(&dir_path), 0o755) {
                            Ok(_) => {
                                let cur_cwd = sftp_state_bg
                                    .lock()
                                    .map(|s| s.cwd.clone())
                                    .unwrap_or_else(|_| "/".to_string());
                                if let Ok(entries) = read_dir_entries(sftp, Path::new(&cur_cwd)) {
                                    if let Ok(mut st) = sftp_state_bg.lock() {
                                        st.files = Arc::new(entries);
                                        st.completed_ops_seq = st.completed_ops_seq.wrapping_add(1);
                                        st.status = Some(format!("Создана папка: {}", dir_path));
                                    }
                                }
                            }
                            Err(e) => {
                                if sftp.realpath(Path::new(".")).is_err() {
                                    cached_sftp = None;
                                    cached_sess = None;
                                }
                                if let Ok(mut st) = sftp_state_bg.lock() {
                                    st.status = Some(format!("Ошибка mkdir: {}", e));
                                }
                            }
                        }
                    }
                    SftpCommand::DownloadItems { items, local_dir } => {
                        let mut errors = Vec::new();
                        for (remote_path, name, is_dir) in &items {
                            let dest = local_dir.join(name);
                            if let Err(e) =
                                download_recursive(sftp, remote_path, &dest, *is_dir, &sftp_state_bg)
                            {
                                errors.push(e);
                            }
                        }
                        if !errors.is_empty() && sftp.realpath(Path::new(".")).is_err() {
                            cached_sftp = None;
                            cached_sess = None;
                        }
                        if let Ok(mut st) = sftp_state_bg.lock() {
                            st.loading = false;
                            st.progress.active = false;
                            st.completed_ops_seq = st.completed_ops_seq.wrapping_add(1);
                            if errors.is_empty() {
                                st.status = Some(format!(
                                    "Скачано ({} шт.) -> {}",
                                    items.len(),
                                    local_dir.display()
                                ));
                            } else {
                                st.status = Some(errors.join("; "));
                            }
                        }
                        if errors.is_empty() {
                            let desc = if items.len() == 1 {
                                items[0].1.clone()
                            } else {
                                format!("{} эл.", items.len())
                            };
                            send_system_notification(
                                "SFTP: скачивание завершено",
                                &format!("{desc} -> {}", local_dir.display()),
                            );
                        } else {
                            send_system_notification(
                                "SFTP: ошибка скачивания",
                                &errors.join("; "),
                            );
                        }
                    }
                    SftpCommand::UploadItems {
                        local_paths,
                        remote_dir,
                    } => {
                        let effective_remote_dir = if remote_dir.trim().is_empty() {
                            let cur = sftp_state_bg
                                .lock()
                                .map(|s| s.cwd.clone())
                                .unwrap_or_default();
                            if cur.is_empty() || cur == "/" {
                                sftp.realpath(Path::new("."))
                                    .map(|p| p.to_string_lossy().to_string())
                                    .unwrap_or_else(|_| "/".to_string())
                            } else {
                                cur
                            }
                        } else {
                            remote_dir
                        };
                        let mut errors = Vec::new();
                        for local_src in &local_paths {
                            let name = local_src
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_string();
                            let remote_dest = join_remote(&effective_remote_dir, &name);
                            if let Err(e) =
                                upload_recursive(sftp, local_src, &remote_dest, &sftp_state_bg)
                            {
                                errors.push(e);
                            }
                        }
                        if let Ok(entries) = read_dir_entries(sftp, Path::new(&effective_remote_dir)) {
                            if let Ok(mut st) = sftp_state_bg.lock() {
                                st.cwd = effective_remote_dir.clone();
                                st.files = Arc::new(entries);
                            }
                        }
                        if !errors.is_empty() && sftp.realpath(Path::new(".")).is_err() {
                            cached_sftp = None;
                            cached_sess = None;
                        }
                        if let Ok(mut st) = sftp_state_bg.lock() {
                            st.loading = false;
                            st.progress.active = false;
                            st.completed_ops_seq = st.completed_ops_seq.wrapping_add(1);
                            if errors.is_empty() {
                                st.status = Some(format!(
                                    "Загружено ({} шт.) в {}",
                                    local_paths.len(),
                                    effective_remote_dir
                                ));
                            } else {
                                st.status = Some(errors.join("; "));
                            }
                        }
                        if errors.is_empty() {
                            let desc = if local_paths.len() == 1 {
                                local_paths[0]
                                    .file_name()
                                    .map(|n| n.to_string_lossy().to_string())
                                    .unwrap_or_else(|| "1 файл".to_string())
                            } else {
                                format!("{} эл.", local_paths.len())
                            };
                            send_system_notification(
                                "SFTP: загрузка завершена",
                                &format!("{desc} -> {effective_remote_dir}"),
                            );
                        } else {
                            send_system_notification(
                                "SFTP: ошибка загрузки",
                                &errors.join("; "),
                            );
                        }
                    }
                    SftpCommand::FetchShellHistory { host_tag } => {
                        use std::io::Seek;
                        if let Ok(home_dir) = sftp.realpath(Path::new(".")) {
                            for fname in [".zsh_history", ".bash_history"] {
                                let rp = home_dir.join(fname);
                                if let Ok(mut rf) = sftp.open(&rp) {
                                    let size = sftp.stat(&rp).ok().and_then(|s| s.size).unwrap_or(0);
                                    let start = size.saturating_sub(65_536);
                                    if start > 0 {
                                        let _ = rf.seek(std::io::SeekFrom::Start(start));
                                    }
                                    let mut buf = Vec::new();
                                    let _ = rf.take(65_536).read_to_end(&mut buf);
                                    if !buf.is_empty() {
                                        let slice = if start > 0 {
                                            match buf.iter().position(|&b| b == b'\n') {
                                                Some(pos) => &buf[pos + 1..],
                                                None => continue,
                                            }
                                        } else {
                                            &buf[..]
                                        };
                                        crate::autocomplete::merge_remote_shell_history(&host_tag, slice);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        });
// === END: [2026-11-27] Кеширование открытого SFTP-канала поверх SSH-сессии ===

        let mut sess_out = Self {
            id: format!(
                "ssh-{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis()
            ),
            title,
            terminal,
            kind: SessionKind::Ssh {
                profile: Box::new(profile),
                tx_sftp,
            },
            tx_cmd: tx,
            paste_delay_ms: paste_delay,
            sftp_open: false,
            tunnels_open: false,
            tunnels: None,
            sftp_state,
            last_seen_seq: 0,
            has_unread: false,
            notify_on_finish: false,
            command_started_at: None,
            command_start_seq: 0,
            input_line_buf: String::new(),
            last_command: None,
            pending_resize: None,
            has_resized_once: false,
            conn_state,
            worker_cancelled,
            paste_cancel_gen: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            had_connected_once: false,
            auto_reconnect_attempts: 0,
            next_reconnect_at: None,
            auto_reconnect_cancelled: false,
            fetched_remote_history: false,
        };
        sess_out.ensure_auto_start_tunnels();
        Ok(sess_out)
    }

// === START: [2026-11-30] Использование empty_stub, RdpPaneState, scale_pct и ctx в new_rdp / reconnect_clone ===
    pub fn new_rdp(
        profile: Profile,
        width: u16,
        height: u16,
        scale_pct: u32,
        ctx: Option<eframe::egui::Context>,
    ) -> Self {
        let title = if profile.hide_host_in_tab_title
            || profile.name == profile.host
            || profile.name.is_empty()
        {
            if profile.name.is_empty() {
                format!("RDP: {}", profile.host)
            } else {
                profile.name.clone()
            }
        } else {
            format!("{} ({})", profile.name, profile.host)
        };
        let (tx, _rx) = unbounded();
        let has_password = profile
            .session_password
            .as_deref()
            .map(|s| !s.is_empty())
            .unwrap_or(false);
        let rdp = if !has_password {
            RdpSession::pending_password(profile.clone(), width, height, scale_pct, ctx)
        } else if width == 0 || height == 0 {
            RdpSession::deferred_connect(profile.clone(), ctx)
        } else {
            RdpSession::connect(profile.clone(), width, height, scale_pct, ctx)
        };
        let user_buf = profile.username.clone();
        Self {
            id: format!(
                "rdp_{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis()
            ),
            title,
            terminal: SharedTerminal::empty_stub(),
            kind: SessionKind::Rdp(Box::new(RdpPaneState {
                profile,
                rdp,
                texture: None,
                user_buf,
                pass_buf: String::new(),
                pressed_keys: std::collections::HashSet::new(),
                prev_mods: eframe::egui::Modifiers::NONE,
                last_caps_lock: None,
            })),
            tx_cmd: tx,
            paste_delay_ms: 0,
            sftp_open: false,
            tunnels_open: false,
            tunnels: None,
            sftp_state: Arc::new(Mutex::new(SftpState::default())),
            last_seen_seq: 0,
            has_unread: false,
            notify_on_finish: false,
            command_started_at: None,
            command_start_seq: 0,
            input_line_buf: String::new(),
            last_command: None,
            pending_resize: None,
            has_resized_once: true,
            conn_state: Arc::new(Mutex::new(SessionConnState::Local)),
            worker_cancelled: Arc::new(AtomicBool::new(false)),
            paste_cancel_gen: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            had_connected_once: false,
            auto_reconnect_attempts: 0,
            next_reconnect_at: None,
            auto_reconnect_cancelled: false,
            fetched_remote_history: false,
        }
    }

    pub fn is_rdp(&self) -> bool {
        matches!(self.kind, SessionKind::Rdp(_))
    }

    pub fn rdp_ref(&self) -> Option<&RdpSession> {
        if let SessionKind::Rdp(st) = &self.kind {
            Some(&st.rdp)
        } else {
            None
        }
    }

    pub fn rdp_mut(
        &mut self,
    ) -> Option<(
        &mut Profile,
        &mut RdpSession,
        &mut Option<eframe::egui::TextureHandle>,
        &mut String,
        &mut String,
    )> {
        if let SessionKind::Rdp(st) = &mut self.kind {
            Some((
                &mut st.profile,
                &mut st.rdp,
                &mut st.texture,
                &mut st.user_buf,
                &mut st.pass_buf,
            ))
        } else {
            None
        }
    }

    pub fn reconnect_clone(&self, ctx: Option<eframe::egui::Context>) -> Option<Session> {
        let (rows, cols) = self.terminal.size();
        let res = match &self.kind {
            SessionKind::Ssh { profile, .. } => Session::new_ssh((**profile).clone(), cols, rows),
            SessionKind::Local => Session::new_local(cols, rows),
            SessionKind::Rdp(st) => Ok(Session::new_rdp(st.profile.clone(), 0, 0, 100, ctx)),
        };
        if let Ok(mut new_s) = res {
            new_s.title = self.title.clone();
            new_s.notify_on_finish = self.notify_on_finish;
            Some(new_s)
        } else {
            None
        }
    }
// === END: [2026-11-30] Использование empty_stub, RdpPaneState, scale_pct и ctx в new_rdp / reconnect_clone ===

    pub fn active_tunnels_count(&self) -> usize {
        self.tunnels
            .as_ref()
            .map(|t| t.active_count())
            .unwrap_or(0)
    }

    pub fn is_ssh(&self) -> bool {
        matches!(self.kind, SessionKind::Ssh { .. })
    }

// === START: [2026-12-18] Объединённый прогресс терминала и SFTP для полосы над вкладкой ===
    pub fn active_progress(&self) -> Option<f32> {
        let term_p = self.terminal.current_progress();
        let sftp_p = self.sftp_state.lock().ok().and_then(|st| {
            if !st.progress.active {
                return None;
            }
            if st.progress.total_bytes > 0 {
                Some((st.progress.done_bytes as f32 / st.progress.total_bytes as f32).clamp(0.05, 1.0))
            } else {
                Some(0.15)
            }
        });
        match (term_p, sftp_p) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        }
    }
// === END: [2026-12-18] Объединённый прогресс терминала и SFTP для полосы над вкладкой ===

// === START: [2026-11-30] Методы статуса соединения, пробуждения (probe), отмены и in-place авто-реконнекта SSH ===
    pub fn conn_state(&self) -> SessionConnState {
        self.conn_state
            .lock()
            .map(|g| g.clone())
            .unwrap_or(SessionConnState::Local)
    }

// === START: [2026-12-01] Поддержка probe_keepalive и авто-реконнекта с лимитом попыток для SSH и RDP ===
    pub fn reset_auto_reconnect_state(&mut self) {
        self.auto_reconnect_attempts = 0;
        self.auto_reconnect_cancelled = false;
        self.next_reconnect_at = None;
    }

    pub fn probe_keepalive(&mut self, auto_enabled: bool) {
        match &self.kind {
            SessionKind::Ssh { .. } => match self.conn_state() {
                SessionConnState::Connected => {
                    let _ = self.tx_cmd.send(SessionCommand::ProbeNow);
                }
                SessionConnState::Disconnected { clean_exit: false, .. }
                    if auto_enabled && !self.auto_reconnect_cancelled && self.had_connected_once =>
                {
                    self.auto_reconnect_attempts = 0;
                    self.next_reconnect_at = Some(Instant::now() + Duration::from_secs(1));
                }
                _ => {}
            },
            SessionKind::Rdp(st) => match st.rdp.get_status() {
                RdpStatus::Connected => {
                    st.rdp.probe_alive();
                }
                RdpStatus::Error(ref e)
                    if !is_rdp_auth_error(e)
                        && auto_enabled
                        && !self.auto_reconnect_cancelled
                        && self.had_connected_once =>
                {
                    self.auto_reconnect_attempts = 0;
                    self.next_reconnect_at = Some(Instant::now() + Duration::from_secs(1));
                }
                _ => {}
            },
            SessionKind::Local => {}
        }
    }

    pub fn cancel_auto_reconnect(&mut self) {
        self.auto_reconnect_cancelled = true;
        self.next_reconnect_at = None;
    }

    pub fn reconnect_ssh_in_place(&mut self, is_auto: bool) {
        let profile = match &self.kind {
            SessionKind::Ssh { profile, .. } => (**profile).clone(),
            _ => return,
        };
        self.worker_cancelled.store(true, Ordering::Relaxed);
        self.paste_cancel_gen.fetch_add(1, Ordering::Relaxed);
        let (tx, rx): (Sender<SessionCommand>, Receiver<SessionCommand>) = unbounded();
        self.tx_cmd = tx;
        let new_state = Arc::new(Mutex::new(SessionConnState::Connecting));
        let new_cancelled = Arc::new(AtomicBool::new(false));
        self.conn_state = new_state.clone();
        self.worker_cancelled = new_cancelled.clone();
        self.next_reconnect_at = None;
        if !is_auto {
            self.auto_reconnect_attempts = 0;
            self.auto_reconnect_cancelled = false;
        }
        self.command_started_at = None;
        self.input_line_buf.clear();

        self.terminal.write_bytes(
            format!(
                "\r\n\x1b[33m--- [Переподключение к {}:{}...] ---\x1b[0m\r\n",
                profile.host, profile.port
            )
            .as_bytes(),
        );
        let (rows, cols) = self.terminal.size();
        Self::spawn_ssh_worker(
            profile,
            self.terminal.clone(),
            rx,
            cols,
            rows,
            new_state,
            new_cancelled,
        );
    }

    pub fn tick_auto_reconnect(&mut self, auto_enabled: bool) {
        if self.is_ssh() {
            match self.conn_state() {
                SessionConnState::Connected => {
                    self.had_connected_once = true;
                    self.auto_reconnect_attempts = 0;
                    self.next_reconnect_at = None;
                    self.auto_reconnect_cancelled = false;
                }
                SessionConnState::Disconnected { clean_exit: false, .. } => {
                    if !auto_enabled
                        || self.auto_reconnect_cancelled
                        || (!self.had_connected_once && self.auto_reconnect_attempts == 0)
                        || self.auto_reconnect_attempts >= MAX_AUTO_RECONNECT_ATTEMPTS
                    {
                        self.next_reconnect_at = None;
                        return;
                    }
                    if let Some(target) = self.next_reconnect_at {
                        if Instant::now() >= target {
                            self.auto_reconnect_attempts = self.auto_reconnect_attempts.saturating_add(1);
                            self.next_reconnect_at = None;
                            self.reconnect_ssh_in_place(true);
                        }
                    } else {
                        let delay = ssh_reconnect_backoff_secs(self.auto_reconnect_attempts);
                        self.next_reconnect_at = Some(Instant::now() + Duration::from_secs(delay));
                    }
                }
                SessionConnState::Disconnected { clean_exit: true, .. } | SessionConnState::Local => {
                    self.next_reconnect_at = None;
                }
                SessionConnState::Connecting => {}
            }
            return;
        }

        if let SessionKind::Rdp(st) = &mut self.kind {
            match st.rdp.get_status() {
                RdpStatus::Connected => {
                    self.had_connected_once = true;
                    self.auto_reconnect_attempts = 0;
                    self.next_reconnect_at = None;
                    self.auto_reconnect_cancelled = false;
                }
                RdpStatus::Error(ref err) if !is_rdp_auth_error(err) => {
                    if !auto_enabled
                        || self.auto_reconnect_cancelled
                        || (!self.had_connected_once && self.auto_reconnect_attempts == 0)
                        || self.auto_reconnect_attempts >= MAX_AUTO_RECONNECT_ATTEMPTS
                    {
                        self.next_reconnect_at = None;
                        return;
                    }
                    if let Some(target) = self.next_reconnect_at {
                        if Instant::now() >= target {
                            self.auto_reconnect_attempts = self.auto_reconnect_attempts.saturating_add(1);
                            self.next_reconnect_at = None;
                            st.rdp.reconnect_last_geom();
                        }
                    } else {
                        let delay = ssh_reconnect_backoff_secs(self.auto_reconnect_attempts);
                        self.next_reconnect_at = Some(Instant::now() + Duration::from_secs(delay));
                    }
                }
                RdpStatus::Closed | RdpStatus::NeedPassword | RdpStatus::Error(_) => {
                    self.next_reconnect_at = None;
                }
                RdpStatus::Connecting | RdpStatus::NeedReconnect => {}
            }
        }
    }
// === END: [2026-12-01] Поддержка probe_keepalive и авто-реконнекта с лимитом попыток для SSH и RDP ===
// === END: [2026-11-30] Методы статуса соединения, пробуждения (probe), отмены и in-place авто-реконнекта SSH ===

// === START: [2026-12-08] Идентификатор хоста для автодополнения и запись введённых команд ===
    pub fn host_tag(&self) -> String {
        match &self.kind {
            SessionKind::Local => "local".to_string(),
            SessionKind::Ssh { profile, .. } => {
                let h = profile.host.trim().to_lowercase();
                if h.is_empty() {
                    profile.name.trim().to_lowercase()
                } else {
                    h
                }
            }
            SessionKind::Rdp(_) => "rdp".to_string(),
        }
    }
// === END: [2026-12-08] Идентификатор хоста для автодополнения и запись введённых команд ===

// === START: [2026-11-27] Умный трекинг имени запущенной команды и краткого вывода для уведомления ===
// === START: [2026-11-27] Сброс scrollback в 0 при вводе с клавиатуры ===
    pub fn ensure_auto_start_tunnels(&mut self) {
        let SessionKind::Ssh { profile, .. } = &self.kind else {
            return;
        };
        let auto_rules: Vec<_> = profile
            .port_forwards
            .iter()
            .filter(|r| r.auto_start)
            .cloned()
            .collect();
        if auto_rules.is_empty() {
            return;
        }
        let tunnels = self
            .tunnels
            .get_or_insert_with(|| crate::port_forward::SessionTunnels::new((**profile).clone()));
        for rule in auto_rules {
            tunnels.start_rule(rule);
        }
    }

    pub fn send_input(&mut self, data: &[u8]) {
        if data.contains(&0x03) {
            self.paste_cancel_gen.fetch_add(1, Ordering::Relaxed);
        }
        if let Ok(mut p) = self.terminal.parser.lock() {
            let sb = p.screen().scrollback();
            let rows = p.screen().size().0.get() as usize;
            let cur_row = p.screen().cursor_position().0 as usize;
            if sb > 0 && cur_row + sb >= rows {
                p.screen_mut().set_scrollback(0);
            }
        }
// === END: [2026-11-27] Сброс scrollback в 0 при вводе с клавиатуры ===
        if data.contains(&b'\r') {
// === START: [2026-12-08] Запись команды с видимой строки промпта в базу автодополнения ===
            if let Some(active) = self.terminal.extract_active_prompt_input("") {
                let full_cmd = format!(
                    "{}{}",
                    active.typed_before_cursor,
                    active.tail_after_cursor.trim_end()
                );
                crate::autocomplete::record_command(&self.host_tag(), &active.prompt_prefix, &full_cmd);
            }
// === END: [2026-12-08] Запись команды с видимой строки промпта в базу автодополнения ===
// === START: [2026-11-30] Фиксация времени запуска команды (Enter) для меток времени терминала ===
            self.terminal.mark_command_timestamp();
// === END: [2026-11-30] Фиксация времени запуска команды (Enter) для меток времени терминала ===
// === START: [2026-11-27] Приоритет чтения итоговой команды из строки промпта терминала (учёт правок стрелками/истории) ===
            let prompt_cmd = self.terminal.last_non_empty_line().and_then(|line| {
                for sep in ["# ", "$ ", "> ", "% "] {
                    if let Some(pos) = line.find(sep) {
                        let after = line[pos + sep.len()..].trim().to_string();
                        if !after.is_empty() {
                            return Some(after);
                        }
                    }
                }
                if line.contains(":\\") {
                    if let Some(pos) = line.find('>') {
                        let after = line[pos + 1..].trim().to_string();
                        if !after.is_empty() {
                            return Some(after);
                        }
                    }
                }
                None
            });
            let typed = self.input_line_buf.trim().to_string();
// === START: [2026-11-30] Устранение unnecessary_lazy_evaluations (clippy) и лимит input_line_buf ===
            let cmd_name = prompt_cmd.or(if !typed.is_empty() { Some(typed) } else { None });
// === END: [2026-11-27] Приоритет чтения итоговой команды из строки промпта терминала (учёт правок стрелками/истории) ===
            self.last_command = cmd_name;
            self.input_line_buf.clear();
            self.command_started_at = Some(Instant::now());
            self.command_start_seq = self.terminal.output_seq();
            self.terminal.clear_progress();
        } else if data == [0x7f] || data == [0x08] {
            self.input_line_buf.pop();
        } else if data == [0x03] || data == [0x15] {
            self.input_line_buf.clear();
        } else if !data.starts_with(b"\x1b") {
            let in_alt = self
                .terminal
                .parser
                .lock()
                .map(|p| p.screen().alternate_screen())
                .unwrap_or(false);
            if !in_alt && self.input_line_buf.len() < 512 {
                if let Ok(s) = std::str::from_utf8(data) {
                    for ch in s.chars() {
                        if !ch.is_control() && self.input_line_buf.len() < 512 {
                            self.input_line_buf.push(ch);
                        }
                    }
                }
            }
        }
// === END: [2026-11-30] Устранение unnecessary_lazy_evaluations (clippy) и лимит input_line_buf ===
        let _ = self.tx_cmd.send(SessionCommand::Input(data.to_vec()));
    }

// === START: [2026-11-27] Умное распознавание промпта (с исключениями из настроек) и ошибок в выводе ===
fn is_shell_prompt(line: &str, exclude_csv: &str) -> bool {
    let t = line.trim_end();
    if t.is_empty() || t.chars().count() > 80 {
        return false;
    }
    for ex in exclude_csv.split(',') {
        let ex = ex.trim();
        if !ex.is_empty() && t.ends_with(ex) {
            return false;
        }
    }
    let last_char = match t.chars().last() {
        Some(c) if matches!(c, '#' | '$' | '>' | '%') => c,
        _ => return false,
    };
    if last_char == '%' {
        let prev = t[..t.len() - 1].chars().last();
        if prev.map(|c| c.is_ascii_digit()).unwrap_or(false) {
            return false;
        }
    }
    t.contains('@')
        || t.contains(']')
        || t.contains('~')
        || t.contains(":/")
        || t.contains(":\\")
        || t.starts_with("PS ")
        || t.starts_with("bash-")
        || (t.chars().count() <= 40 && !t.contains(' '))
}

fn has_error_keyword(text: &str, keywords_csv: &str) -> bool {
    let lower = text.to_lowercase();
    keywords_csv
        .split(',')
        .map(|k| k.trim().to_lowercase())
        .any(|k| !k.is_empty() && lower.contains(&k))
}

    pub fn poll_activity_and_notify(
        &mut self,
        is_active: bool,
        suppress_notify: bool,
        cfg: &crate::profile::NotifyConfig<'_>,
    ) {
        let seq = self.terminal.output_seq();
        if is_active {
            self.last_seen_seq = seq;
            self.has_unread = false;
        } else if seq > self.last_seen_seq {
            self.has_unread = true;
        }

// === START: [2026-12-08] Однократный фоновый подхват .zsh_history/.bash_history при подключении SSH ===
        if !self.fetched_remote_history && self.conn_state() == SessionConnState::Connected {
            if let SessionKind::Ssh { profile, tx_sftp } = &self.kind {
                self.fetched_remote_history = true;
                if !profile.cisco_mode {
                    let host_tag = self.host_tag();
                    let _ = tx_sftp.send(SftpCommand::FetchShellHistory { host_tag });
                }
            } else {
                self.fetched_remote_history = true;
            }
        }
// === END: [2026-12-08] Однократный фоновый подхват .zsh_history/.bash_history при подключении SSH ===

        if self.notify_on_finish {
            if let Some(started) = self.command_started_at {
                if seq > self.command_start_seq
                    && started.elapsed().as_secs() >= cfg.min_duration_secs
                    && self.terminal.last_output_elapsed_ms() >= cfg.idle_ms
                {
                    let fetch_count = cfg.output_lines.saturating_add(3).max(5);
                    let recent = self.terminal.get_recent_lines(fetch_count);
                    if let Some(last_line) = recent.last() {
                        let t = last_line.trim_end();
                        let is_closed = t.contains("[Соединение закрыто")
                            || (t.contains("Connection to ") && t.contains("closed"));
                        let is_prompt = Self::is_shell_prompt(t, cfg.prompt_exclude);

                        if is_prompt || is_closed {
                            self.command_started_at = None;
                            self.terminal.clear_progress();

                            if !suppress_notify {
                                let cmd_label = self
                                    .last_command
                                    .take()
                                    .unwrap_or_else(|| "Команда".to_string());

                                let full_tail = if recent.len() >= 2 {
                                    recent[..recent.len() - 1].join("\n")
                                } else {
                                    String::new()
                                };
                                let is_error = !is_closed
                                    && Self::has_error_keyword(&full_tail, cfg.error_keywords);

                                let notif_title = if is_closed {
                                    format!("⚠️ {}: {}", self.title, truncate_str(&cmd_label, 50))
                                } else if is_error {
                                    format!("❌ {}: {}", self.title, truncate_str(&cmd_label, 50))
                                } else {
                                    format!("✅ {}: {}", self.title, truncate_str(&cmd_label, 50))
                                };

                                let notif_body = if is_closed {
                                    "Соединение завершено / оборвалось".to_string()
                                } else if cfg.output_lines == 0 {
                                    if is_error {
                                        "Завершено с ошибкой".to_string()
                                    } else {
                                        "Завершено успешно".to_string()
                                    }
                                } else if recent.len() >= 2 {
                                    let preview_lines: Vec<String> = recent[..recent.len() - 1]
                                        .iter()
                                        .rev()
                                        .take(cfg.output_lines)
                                        .rev()
                                        .map(|l| truncate_str(l.trim(), 90))
                                        .collect();
                                    preview_lines.join("\n")
                                } else {
                                    "Завершено успешно".to_string()
                                };

                                send_system_notification(&notif_title, &notif_body);
                            } else {
                                self.last_command = None;
                            }
                        }
                    }
                }
            }
        }
    }
// === END: [2026-11-27] Умное распознавание промпта (с исключениями из настроек) и ошибок в выводе ===
// === END: [2026-11-27] Умный трекинг имени запущенной команды и краткого вывода для уведомления ===

// === START: [2026-11-30] Debounce ресайза PTY/SSH и Reflow (60 мс) ===
    pub fn resize(&mut self, cols: u16, rows: u16) {
        let (cur_rows, cur_cols) = self.terminal.size();
        if cur_cols == cols && cur_rows == rows {
            self.pending_resize = None;
            return;
        }
        match self.pending_resize {
            Some((prev, _)) if prev == (cols, rows) => {}
            _ => {
                self.pending_resize = Some(((cols, rows), Instant::now()));
            }
        }
    }

    pub fn flush_pending_resize(&mut self) {
        if let Some(((cols, rows), since)) = self.pending_resize {
            if !self.has_resized_once || since.elapsed() >= Duration::from_millis(60) {
                self.pending_resize = None;
                self.has_resized_once = true;
                let (cur_rows, cur_cols) = self.terminal.size();
                if cur_cols != cols || cur_rows != rows {
                    self.terminal.resize(rows, cols);
                    let _ = self.tx_cmd.send(SessionCommand::Resize(cols, rows));
                    // === START: [2026-12-18] Немедленный repaint после отложенного resize ===
                    self.terminal.request_repaint();
                    // === END: [2026-12-18] Немедленный repaint после отложенного resize ===
                }
            }
        }
    }

    // === START: [2026-12-18] Оставшееся время debounce ресайза для пробуждения UI ===
    pub fn pending_resize_wait_ms(&self) -> Option<u64> {
        self.pending_resize.map(|(_, since)| {
            Duration::from_millis(60)
                .saturating_sub(since.elapsed())
                .as_millis()
                .max(1) as u64
        })
    }
    // === END: [2026-12-18] Оставшееся время debounce ресайза для пробуждения UI ===
// === END: [2026-11-30] Debounce ресайза PTY/SSH и Reflow (60 мс) ===

    pub fn send_paste_safe(&self, text: &str) {
        if let Ok(mut p) = self.terminal.parser.lock() {
            let sb = p.screen().scrollback();
            let rows = p.screen().size().0.get() as usize;
            let cur_row = p.screen().cursor_position().0 as usize;
            if sb > 0 && cur_row + sb >= rows {
                p.screen_mut().set_scrollback(0);
            }
        }
        let tx = self.tx_cmd.clone();
        let delay_ms = self.paste_delay_ms;
        let text = text.to_string();
        let my_gen = self.paste_cancel_gen.fetch_add(1, Ordering::Relaxed) + 1;
        let cancel_gen = Arc::clone(&self.paste_cancel_gen);
        let worker_cancelled = Arc::clone(&self.worker_cancelled);

        thread::spawn(move || {
            for (idx, line) in text.split('\n').enumerate() {
                if worker_cancelled.load(Ordering::Relaxed)
                    || cancel_gen.load(Ordering::Relaxed) != my_gen
                {
                    break;
                }
                if idx > 0 {
                    if tx.send(SessionCommand::Input(vec![b'\r'])).is_err() {
                        break;
                    }
                    let mut remaining = delay_ms;
                    while remaining > 0 {
                        if worker_cancelled.load(Ordering::Relaxed)
                            || cancel_gen.load(Ordering::Relaxed) != my_gen
                        {
                            return;
                        }
                        let step = remaining.min(25);
                        thread::sleep(Duration::from_millis(step));
                        remaining -= step;
                    }
                }
                let bytes = line.trim_end_matches('\r').as_bytes().to_vec();
                if !bytes.is_empty() && tx.send(SessionCommand::Input(bytes)).is_err() {
                    break;
                }
            }
        });
    }

    pub fn request_sftp_list(&self, path: &str) {
        if let SessionKind::Ssh { tx_sftp, .. } = &self.kind {
            if let Ok(mut st) = self.sftp_state.lock() {
                st.loading = true;
            }
            let _ = tx_sftp.send(SftpCommand::ListDir(path.to_string()));
        }
    }

// === START: [2026-12-18] Открытие SFTP в текущем CWD терминала и команды Rename/Delete ===
    pub fn open_sftp_at_terminal_cwd(&self) {
        if let SessionKind::Ssh { tx_sftp, .. } = &self.kind {
            let (prompt_full_cwd, prompt_basename) = self.terminal.detect_terminal_cwd_hints();
            if let Ok(mut st) = self.sftp_state.lock() {
                st.loading = true;
            }
            let _ = tx_sftp.send(SftpCommand::OpenAtTerminalCwd {
                prompt_full_cwd,
                prompt_basename,
            });
        }
    }

    pub fn request_sftp_rename(&self, from: PathBuf, to: PathBuf) {
        if let SessionKind::Ssh { tx_sftp, .. } = &self.kind {
            if let Ok(mut st) = self.sftp_state.lock() {
                st.loading = true;
            }
            let _ = tx_sftp.send(SftpCommand::Rename { from, to });
        }
    }

    pub fn request_sftp_delete(&self, items: Vec<(PathBuf, bool)>) {
        if let SessionKind::Ssh { tx_sftp, .. } = &self.kind {
            if let Ok(mut st) = self.sftp_state.lock() {
                st.loading = true;
            }
            let _ = tx_sftp.send(SftpCommand::Delete { items });
        }
    }
// === END: [2026-12-18] Открытие SFTP в текущем CWD терминала и команды Rename/Delete ===

    pub fn request_sftp_mkdir(&self, dir_path: &str) {
        if let SessionKind::Ssh { tx_sftp, .. } = &self.kind {
            let _ = tx_sftp.send(SftpCommand::Mkdir(dir_path.to_string()));
        }
    }

    pub fn request_sftp_download_items(&self, items: Vec<(String, String, bool)>, local_dir: PathBuf) {
        if let SessionKind::Ssh { tx_sftp, .. } = &self.kind {
            if let Ok(mut st) = self.sftp_state.lock() {
                st.loading = true;
            }
            let _ = tx_sftp.send(SftpCommand::DownloadItems { items, local_dir });
        }
    }

// === START: [2026-11-30] Адаптация to_saved_pane/to_saved_tab под Box<RdpPaneState> ===
    pub fn saved_profile(&self) -> Option<Profile> {
        match &self.kind {
            SessionKind::Local => None,
            SessionKind::Ssh { profile, .. } => Some((**profile).clone()),
            SessionKind::Rdp(st) => Some(st.profile.clone()),
        }
    }

// === START: [2026-12-08] Сохранение истории с точными метками времени, флагом команды и цветами ===
    pub fn to_saved_pane(&self, max_lines: usize) -> crate::profile::SavedPane {
        crate::profile::SavedPane {
            title: self.title.clone(),
            profile: self.saved_profile(),
            history_lines: Vec::new(),
            history: if self.is_rdp() {
                Vec::new()
            } else {
                self.terminal.get_history_entries(max_lines)
            },
        }
    }

    pub fn to_saved_tab(&self, max_lines: usize) -> SavedTab {
        SavedTab {
            title: self.title.clone(),
            profile: self.saved_profile(),
            history_lines: Vec::new(),
            history: if self.is_rdp() {
                Vec::new()
            } else {
                self.terminal.get_history_entries(max_lines)
            },
            panes: Vec::new(),
            layout: None,
            active_pane: 0,
        }
    }
// === END: [2026-12-08] Сохранение истории с точными метками времени, флагом команды и цветами ===
// === END: [2026-11-30] Адаптация to_saved_pane/to_saved_tab под Box<RdpPaneState> ===

    pub fn request_sftp_upload_items(&self, local_paths: Vec<PathBuf>, remote_dir: String) {
// === END: [2026-11-27] Метод to_saved_tab для сохранения вкладок и части истории ===
        if let SessionKind::Ssh { tx_sftp, .. } = &self.kind {
            if let Ok(mut st) = self.sftp_state.lock() {
                st.loading = true;
            }
            let _ = tx_sftp.send(SftpCommand::UploadItems {
                local_paths,
                remote_dir,
            });
        }
    }
}
// === START: [2026-11-27] Системное уведомление с подзаголовком команды и кратким выводом ===
fn truncate_str(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}...", collected)
    } else {
        collected
    }
}

// === START: [2026-11-27] Нативная отправка уведомлений macOS из .app-бандла (с иконкой приложения) и fallback на osascript ===
#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn urazov_has_bundle_id() -> std::os::raw::c_int;
    fn urazov_send_notification(
        title_utf8: *const std::os::raw::c_char,
        body_utf8: *const std::os::raw::c_char,
    );
}

fn send_system_notification(title: &str, body: &str) {
    let _title_owned = title.to_string();
    let _body_owned = body.to_string();
    thread::spawn(move || {
        #[cfg(target_os = "macos")]
        {
            let has_bundle = unsafe { urazov_has_bundle_id() != 0 };
            if has_bundle {
                if let (Ok(c_title), Ok(c_body)) = (
                    std::ffi::CString::new(_title_owned.as_str()),
                    std::ffi::CString::new(_body_owned.as_str()),
                ) {
                    unsafe {
                        urazov_send_notification(c_title.as_ptr(), c_body.as_ptr());
                    }
                    return;
                }
            }
            let title_esc = _title_owned.replace('\\', "\\\\").replace('"', "\\\"");
            let body_esc = _body_owned.replace('\\', "\\\\").replace('"', "\\\"");
            let script = format!(
                "display notification \"{}\" with title \"{}\" sound name \"Glass\"",
                body_esc, title_esc
            );
            let _ = std::process::Command::new("osascript")
                .args(["-e", &script])
                .output();
        }
        #[cfg(all(target_os = "linux", not(target_os = "android")))]
        {
            let _ = std::process::Command::new("notify-send")
                .args([&_title_owned, &_body_owned])
                .output();
        }
// === START: [2026-12-01] Нативные уведомления Android о завершении команды ===
        #[cfg(target_os = "android")]
        {
            crate::android_show_notification(&_title_owned, &_body_owned);
        }
// === END: [2026-12-01] Нативные уведомления Android о завершении команды ===
// === START: [2026-12-14] Нативные уведомления Windows (Shell_NotifyIconW NIF_INFO) о завершении команды ===
        #[cfg(target_os = "windows")]
        {
            send_windows_balloon_notification(&_title_owned, &_body_owned);
        }
// === END: [2026-12-14] Нативные уведомления Windows (Shell_NotifyIconW NIF_INFO) о завершении команды ===
    });
}

#[cfg(target_os = "windows")]
fn send_windows_balloon_notification(title: &str, body: &str) {
    use std::ffi::{c_void, OsStr};
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;

    #[repr(C)]
    struct GUID {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    #[repr(C)]
    struct NOTIFYICONDATAW {
        cb_size: u32,
        h_wnd: *mut c_void,
        u_id: u32,
        u_flags: u32,
        u_callback_message: u32,
        h_icon: *mut c_void,
        sz_tip: [u16; 128],
        dw_state: u32,
        dw_state_mask: u32,
        sz_info: [u16; 256],
        u_timeout_or_version: u32,
        sz_info_title: [u16; 64],
        dw_info_flags: u32,
        guid_item: GUID,
        h_balloon_icon: *mut c_void,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(lp_module_name: *const u16) -> *mut c_void;
    }

    #[link(name = "user32")]
    extern "system" {
        fn LoadIconW(h_instance: *mut c_void, lp_icon_name: *const u16) -> *mut c_void;
        fn CreateWindowExW(
            dw_ex_style: u32,
            lp_class_name: *const u16,
            lp_window_name: *const u16,
            dw_style: u32,
            x: i32,
            y: i32,
            n_width: i32,
            n_height: i32,
            h_wnd_parent: *mut c_void,
            h_menu: *mut c_void,
            h_instance: *mut c_void,
            lp_param: *mut c_void,
        ) -> *mut c_void;
        fn DestroyWindow(h_wnd: *mut c_void) -> i32;
    }

    #[link(name = "shell32")]
    extern "system" {
        fn Shell_NotifyIconW(dw_message: u32, lp_data: *mut NOTIFYICONDATAW) -> i32;
    }

    fn write_utf16_buf(dst: &mut [u16], text: &str) {
        let mut i = 0usize;
        for u in OsStr::new(text).encode_wide() {
            if i + 1 >= dst.len() {
                break;
            }
            dst[i] = u;
            i += 1;
        }
        dst[i] = 0;
    }

    fn to_wide_null(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    unsafe {
        let h_inst = GetModuleHandleW(ptr::null());
        let app_icon = LoadIconW(h_inst, 1usize as *const u16);
        let custom_icon = !app_icon.is_null();
        let h_icon = if custom_icon {
            app_icon
        } else {
            LoadIconW(ptr::null_mut(), 32516usize as *const u16)
        };

        let cls = to_wide_null("STATIC");
        let name = to_wide_null("RemoteShellNotify");
        let hwnd = CreateWindowExW(
            0,
            cls.as_ptr(),
            name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            (-3isize) as *mut c_void,
            ptr::null_mut(),
            h_inst,
            ptr::null_mut(),
        );
        if hwnd.is_null() {
            return;
        }

        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cb_size = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.h_wnd = hwnd;
        nid.u_id = 1;
        nid.u_flags = 0x01 | 0x04 | 0x10; // NIF_ICON | NIF_TIP | NIF_INFO
        nid.h_icon = h_icon;
        nid.h_balloon_icon = h_icon;
        nid.dw_info_flags = if custom_icon { 0x04 | 0x20 } else { 0x01 };
        write_utf16_buf(&mut nid.sz_tip, "Remote Shell");
        write_utf16_buf(&mut nid.sz_info_title, title);
        let msg = if body.trim().is_empty() {
            "Команда завершена"
        } else {
            body
        };
        write_utf16_buf(&mut nid.sz_info, msg);

        if Shell_NotifyIconW(0 /* NIM_ADD */, &mut nid) != 0 {
            thread::sleep(Duration::from_secs(6));
            let _ = Shell_NotifyIconW(2 /* NIM_DELETE */, &mut nid);
        }
        let _ = DestroyWindow(hwnd);
    }
}
// === END: [2026-11-27] Нативная отправка уведомлений macOS из .app-бандла (с иконкой приложения) и fallback на osascript ===
// === END: [2026-11-27] Системное уведомление с подзаголовком команды и кратким выводом ===

// === START: [2026-11-30] Unit-тесты распознавания промпта, ключевых слов ошибок и расписания авто-реконнекта ===
#[cfg(test)]
mod tests {
    use super::{is_rdp_auth_error, ssh_reconnect_backoff_secs, Session};

    #[test]
    fn rdp_auth_error_detection() {
        assert!(is_rdp_auth_error("Ошибка авторизации CredSSP"));
        assert!(is_rdp_auth_error("STATUS_LOGON_FAILURE"));
        assert!(is_rdp_auth_error("Неверный пароль"));
        assert!(!is_rdp_auth_error("Разрыв соединения: Operation timed out (os error 60)"));
        assert!(!is_rdp_auth_error("Соединение разорвано при отправке"));
    }

    #[test]
    fn windows_powershell_and_cmd_prompts_detected() {
        assert!(Session::is_shell_prompt("PS C:\\Users\\Administrator>", "->,=>,>>"));
        assert!(Session::is_shell_prompt("C:\\Program Files\\App>", "->,=>,>>"));
    }

    #[test]
    fn ssh_reconnect_backoff_schedule() {
        assert_eq!(ssh_reconnect_backoff_secs(0), 3);
        assert_eq!(ssh_reconnect_backoff_secs(1), 6);
        assert_eq!(ssh_reconnect_backoff_secs(2), 12);
        assert_eq!(ssh_reconnect_backoff_secs(3), 20);
        assert_eq!(ssh_reconnect_backoff_secs(4), 30);
        assert_eq!(ssh_reconnect_backoff_secs(10), 30);
    }

    #[test]
    fn prompt_detection_accepts_shells_and_rejects_noise() {
        let excl = "->,=>,>>";
        assert!(Session::is_shell_prompt("uragan@macbook ~ %", excl));
        assert!(Session::is_shell_prompt("[root@srv ~]#", excl));
        assert!(Session::is_shell_prompt("admin@host:/var/log$", excl));
        assert!(Session::is_shell_prompt("bash-5.2$", excl));
        assert!(Session::is_shell_prompt("router>", excl));

        assert!(!Session::is_shell_prompt("step ->", excl));
        assert!(!Session::is_shell_prompt("value =>", excl));
        assert!(!Session::is_shell_prompt("Downloading 100%", excl));
        assert!(!Session::is_shell_prompt(&"a".repeat(85), excl));
        assert!(!Session::is_shell_prompt("some random text without prompt", excl));
    }

    #[test]
    fn error_keyword_matching_is_case_insensitive() {
        let kws = "ERROR:,FAILED,No space left,command not found";
        assert!(Session::has_error_keyword("fatal error: connection reset", kws));
        assert!(Session::has_error_keyword("Job FAILED with code 1", kws));
        assert!(Session::has_error_keyword("write: No space left on device", kws));
        assert!(!Session::has_error_keyword("Everything completed cleanly", kws));
    }

// === START: [2026-12-18] Тест расчёта оставшегося времени debounce ресайза ===
    #[test]
    fn pending_resize_wait_ms_reports_remaining_debounce() {
        let mut sess = Session::new_local(80, 24).expect("local session");
        assert!(sess.pending_resize_wait_ms().is_none());
        sess.resize(120, 40);
        let wait = sess.pending_resize_wait_ms().expect("pending resize");
        assert!((1..=60).contains(&wait));
    }
// === END: [2026-12-18] Тест расчёта оставшегося времени debounce ресайза ===
}
// === END: [2026-11-30] Unit-тесты распознавания промпта и ключевых слов ошибок ===
// === END: [2026-11-27] Высокоскоростной SFTP (буфер 1 МБ, pipelining, tcp_nodelay), прогресс, папки и мультивыбор ===

// === START: [2026-12-18] Определение CWD активного shell на удалённом Linux-сервере через /proc ===
#[allow(clippy::items_after_test_module)]
fn probe_remote_shell_cwd(sess: &ssh2::Session, basename_filter: Option<&str>) -> Option<String> {
    use std::io::Read;
    let cmd = match basename_filter {
        Some(base) => {
            if base.is_empty()
                || !base
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'))
            {
                return None;
            }
            format!(
                "sh -c 'for p in $(ls -1dt /proc/[0-9]* 2>/dev/null); do [ -O \"$p\" ] || continue; comm=$(cat \"$p/comm\" 2>/dev/null); case \"$comm\" in bash|zsh|ash|sh|fish|ksh|dash) d=$(readlink \"$p/cwd\" 2>/dev/null); case \"$d\" in */{base}) printf \"%s\\n\" \"$d\"; exit 0;; esac;; esac; done'"
            )
        }
        None => {
            "sh -c 'for p in $(ls -1dt /proc/[0-9]* 2>/dev/null); do [ -O \"$p\" ] || continue; comm=$(cat \"$p/comm\" 2>/dev/null); case \"$comm\" in bash|zsh|ash|sh|fish|ksh|dash) tty=$(readlink \"$p/fd/0\" 2>/dev/null); case \"$tty\" in /dev/pts/*) d=$(readlink \"$p/cwd\" 2>/dev/null); [ -n \"$d\" ] && printf \"%s\\n\" \"$d\" && exit 0;; esac;; esac; done'".to_string()
        }
    };
    sess.set_timeout(2_500);
    let res = (|| {
        let mut ch = sess.channel_session().ok()?;
        ch.exec(&cmd).ok()?;
        let mut buf = [0u8; 1024];
        let n = ch.read(&mut buf).ok()?;
        let _ = ch.close();
        let text = String::from_utf8_lossy(&buf[..n]);
        text.lines()
            .map(str::trim)
            .find(|l| l.starts_with('/'))
            .map(|s| s.to_string())
    })();
    sess.set_timeout(15_000);
    res
}
// === END: [2026-12-18] Определение CWD активного shell на удалённом Linux-сервере через /proc ===
