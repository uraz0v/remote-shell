// === START: [2026-11-27] Высокоскоростной SFTP (буфер 1 МБ, pipelining, tcp_nodelay), прогресс, папки и мультивыбор ===
// === START: [2026-11-27] Импорт SavedTab ===
use crate::profile::{AuthType, Profile, SavedTab};
// === END: [2026-11-27] Импорт SavedTab ===
// === START: [2026-11-27] Импорт RdpSession ===
use crate::rdp::RdpSession;
// === END: [2026-11-27] Импорт RdpSession ===
use crate::terminal::SharedTerminal;
// === START: [2026-11-30] Импорт TryRecvError для корректного завершения SSH-потоков ===
use crossbeam_channel::{unbounded, Receiver, Sender, TryRecvError};
// === END: [2026-11-30] Импорт TryRecvError для корректного завершения SSH-потоков ===
use portable_pty::{native_pty_system, CommandBuilder, PtySize};
// === START: [2026-11-27] Поддержка legacy KEX/HostKey/Ciphers/MAC и keyboard-interactive для Cisco ASA ===
use ssh2::{KeyboardInteractivePrompt, MethodType, Prompt, Session as Ssh2Session, Sftp};
// === END: [2026-11-27] Поддержка legacy KEX/HostKey/Ciphers/MAC и keyboard-interactive для Cisco ASA ===
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const SFTP_CHUNK_SIZE: usize = 1024 * 1024; // 1 МБ буфер для максимального pipelining в libssh2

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
}

pub enum SessionCommand {
    Input(Vec<u8>),
    Resize(u16, u16),
}

pub enum SftpCommand {
    ListDir(String),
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
}

// === START: [2026-11-30] Вынесение состояния RDP в Box<RdpPaneState> (large_enum_variant) и debounce ресайза в Session ===
pub struct RdpPaneState {
    pub profile: Profile,
    pub rdp: RdpSession,
    pub texture: Option<eframe::egui::TextureHandle>,
    pub user_buf: String,
    pub pass_buf: String,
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
    pub last_seen_seq: u64,
    pub has_unread: bool,
    pub notify_on_finish: bool,
    pub command_started_at: Option<Instant>,
    pub command_start_seq: u64,
    pub input_line_buf: String,
    pub last_command: Option<String>,
    pending_resize: Option<((u16, u16), Instant)>,
    has_resized_once: bool,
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

/// Установление и аутентификация SSH-сессии по профилю
fn establish_ssh_session(profile: &Profile) -> Result<Ssh2Session, String> {
    let tcp_addr = format!("{}:{}", profile.host, profile.port);
// === START: [2026-11-27] Перебор всех DNS-адресов с приоритетом IPv4 (fallback с IPv6 при No route to host) ===
    let mut addrs: Vec<std::net::SocketAddr> = tcp_addr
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
// === END: [2026-11-27] Перебор всех DNS-адресов с приоритетом IPv4 (fallback с IPv6 при No route to host) ===
    let _ = tcp.set_nodelay(true);

    let mut sess = Ssh2Session::new().map_err(|e| format!("Ошибка инициализации SSH: {}", e))?;
    sess.set_tcp_stream(tcp);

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

    if let Some(pwd) = &profile.session_password {
        if !pwd.is_empty() {
            if sess.userauth_password(&profile.username, pwd).is_ok() {
                authed = sess.authenticated();
            }
            if !authed {
                let mut prompter = PasswordPrompt(pwd.clone());
                let _ = sess.userauth_keyboard_interactive(&profile.username, &mut prompter);
                authed = sess.authenticated();
            }
        }
    }
// === END: [2026-11-27] Настройка legacy-алгоритмов (Cisco ASA) и keyboard-interactive ===

    if !authed {
        if let AuthType::KeyFile(path) = &profile.auth_type {
            let _ = sess.userauth_pubkey_file(&profile.username, None, Path::new(path), None);
            authed = sess.authenticated();
        }
    }

    if !authed {
        let _ = sess.userauth_agent(&profile.username);
        authed = sess.authenticated();
    }

    if !authed {
        if let Some(home) = dirs::home_dir() {
            for key_name in ["id_ed25519", "id_rsa", "id_ecdsa"] {
                let key_path = home.join(".ssh").join(key_name);
                if key_path.exists() {
                    let _ = sess.userauth_pubkey_file(&profile.username, None, &key_path, None);
                    if sess.authenticated() {
                        authed = true;
                        break;
                    }
                }
            }
        }
    }

    if !authed {
        return Err(format!(
            "Ошибка авторизации для пользователя '{}'. Проверьте ключ или пароль.",
            profile.username
        ));
    }

    Ok(sess)
}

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
            if name == "." || name == ".." {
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
    if local_src.is_dir() {
        let _ = sftp.mkdir(Path::new(remote_dest), 0o755);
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
fn run_legacy_openssh_pty(
    profile: &Profile,
    term: &SharedTerminal,
    rx: &Receiver<SessionCommand>,
    cols: u16,
    rows: u16,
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
            term.write_bytes(format!("\r\n[Ошибка открытия PTY для legacy SSH: {}]\r\n", e).as_bytes());
            return;
        }
    };

    let mut cmd = CommandBuilder::new("ssh");
    cmd.args([
        "-tt",
        "-o",
        "KexAlgorithms=+diffie-hellman-group14-sha1,diffie-hellman-group1-sha1,diffie-hellman-group-exchange-sha1",
        "-o",
        "HostKeyAlgorithms=+ssh-rsa",
        "-o",
        "PubkeyAcceptedAlgorithms=+ssh-rsa",
        "-o",
        "Ciphers=+aes128-cbc,aes256-cbc,3des-cbc",
        "-o",
        "StrictHostKeyChecking=accept-new",
        "-p",
        &profile.port.to_string(),
        &format!("{}@{}", profile.username, profile.host),
    ]);
    let term_type = if profile.cisco_mode { "vt100" } else { &profile.term_type };
    cmd.env("TERM", term_type);
    cmd.env("LANG", "en_US.UTF-8");

// === START: [2026-11-30] Завершение дочернего процесса legacy OpenSSH PTY при закрытии сессии ===
    let mut child = match pair.slave.spawn_command(cmd) {
        Ok(c) => c,
        Err(e) => {
            term.write_bytes(format!("\r\n[Ошибка запуска ssh: {}]\r\n", e).as_bytes());
            return;
        }
    };
    drop(pair.slave);

    let mut reader = match pair.master.try_clone_reader() {
        Ok(r) => r,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            term.write_bytes(format!("\r\n[Ошибка PTY reader: {}]\r\n", e).as_bytes());
            return;
        }
    };
    let mut writer = match pair.master.take_writer() {
        Ok(w) => w,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            term.write_bytes(format!("\r\n[Ошибка PTY writer: {}]\r\n", e).as_bytes());
            return;
        }
    };
    let master_pty = Arc::new(Mutex::new(pair.master));
    let term_read = term.clone();

    thread::spawn(move || {
        let mut buf = [0u8; 8192];
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 {
                break;
            }
            term_read.write_bytes(&buf[..n]);
        }
    });

    while let Ok(c) = rx.recv() {
        match c {
            SessionCommand::Input(data) => {
                if writer.write_all(&data).is_err() {
                    break;
                }
                let _ = writer.flush();
            }
            SessionCommand::Resize(nc, nr) => {
                if let Ok(m) = master_pty.lock() {
                    let _ = m.resize(PtySize {
                        rows: nr,
                        cols: nc,
                        pixel_width: 0,
                        pixel_height: 0,
                    });
                }
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
// === END: [2026-11-30] Завершение дочернего процесса legacy OpenSSH PTY при закрытии сессии ===
}
// === END: [2026-11-27] Резервный PTY-транспорт через системный OpenSSH с legacy-алгоритмами для Cisco ASA ===

impl Session {
    pub fn new_local(cols: u16, rows: u16) -> Result<Self, Box<dyn std::error::Error>> {
        let pty_system = native_pty_system();
        let pair = pty_system.openpty(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })?;

        let shell = std::env::var("SHELL").unwrap_or_else(|_| {
            if cfg!(target_os = "windows") {
                "cmd.exe".to_string()
            } else {
                "/bin/zsh".to_string()
            }
        });

        let mut cmd = CommandBuilder::new(&shell);
// === START: [2026-11-27] Запуск локального шелла как login shell (-l) с рабочей папкой $HOME ===
        #[cfg(not(target_os = "windows"))]
        {
            cmd.arg("-l");
            if let Some(home) = dirs::home_dir() {
                cmd.cwd(home);
            }
        }
// === END: [2026-11-27] Запуск локального шелла как login shell (-l) с рабочей папкой $HOME ===
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env("LANG", "en_US.UTF-8");
        cmd.env("LC_ALL", "en_US.UTF-8");

// === START: [2026-11-30] Управление дочерним процессом локального PTY (kill/wait при закрытии вкладки) ===
        let mut child = pair.slave.spawn_command(cmd)?;
        drop(pair.slave);

        let mut reader = pair.master.try_clone_reader()?;
        let mut writer = pair.master.take_writer()?;
        let master_pty = Arc::new(Mutex::new(pair.master));

        let terminal = SharedTerminal::new(cols, rows);
        let term_clone = terminal.clone();

        thread::spawn(move || {
            let mut buf = [0u8; 8192];
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 {
                    break;
                }
                term_clone.write_bytes(&buf[..n]);
            }
        });

        let (tx, rx): (Sender<SessionCommand>, Receiver<SessionCommand>) = unbounded();
        let master_resize = master_pty.clone();

        thread::spawn(move || {
            while let Ok(cmd) = rx.recv() {
                match cmd {
                    SessionCommand::Input(data) => {
                        if writer.write_all(&data).is_err() {
                            break;
                        }
                        let _ = writer.flush();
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
                }
            }
            let _ = child.kill();
            let _ = child.wait();
        });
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
        })
    }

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
        let p_clone = profile.clone();

        // Интерактивный SSH shell
        thread::spawn(move || {
            term_clone.write_bytes(
                format!(
                    "Подключение к {}:{} ({})...\r\n",
                    p_clone.host, p_clone.port, p_clone.username
                )
                .as_bytes(),
            );

// === START: [2026-11-27] Переключение на интерактивный OpenSSH PTY при -5 и при необходимости интерактивного ввода пароля/ключа ===
            let sess = match establish_ssh_session(&p_clone) {
                Ok(s) => s,
                Err(err) => {
                    if err.contains("-5")
                        || err.contains("Unable to exchange encryption keys")
                        || err.contains("Ошибка авторизации")
                    {
                        term_clone.write_bytes("[Режим совместимости SSH...]\r\n".as_bytes());
                        run_legacy_openssh_pty(&p_clone, &term_clone, &rx, cols, rows);
                        return;
                    }
// === END: [2026-11-27] Переключение на интерактивный OpenSSH PTY при -5 и при необходимости интерактивного ввода пароля/ключа ===
                    term_clone.write_bytes(format!("\r\n[{}]\r\n", err).as_bytes());
                    return;
                }
            };
// === END: [2026-11-27] Вызов резервного PTY-транспорта при ошибке обмена ключами -5 ===

            let mut channel = match sess.channel_session() {
                Ok(c) => c,
                Err(e) => {
                    term_clone.write_bytes(format!("\r\n[Ошибка открытия канала: {}]\r\n", e).as_bytes());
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
                term_clone.write_bytes(format!("\r\n[Ошибка запуска shell: {}]\r\n", e).as_bytes());
                return;
            }

            sess.set_blocking(false);

            let mut buf = [0u8; 8192];
            let mut idle_polls: u32 = 0;
// === START: [2026-11-30] Корректное завершение SSH-потока при закрытии вкладки и объединение Resize ===
            'ssh_loop: loop {
                let mut did_work = false;

                match channel.read(&mut buf) {
                    Ok(0) => {
                        if channel.eof() {
                            term_clone.write_bytes("\r\n[Соединение закрыто сервером]\r\n".as_bytes());
                            break;
                        }
                    }
                    Ok(n) => {
// === START: [2026-11-27] Отправка ответов терминала (ESC[6n / ESC[c) обратно в SSH-канал ===
                        let replies = term_clone.write_bytes_with_replies(&buf[..n]);
                        if !replies.is_empty() {
                            let mut offset = 0;
                            while offset < replies.len() {
                                match channel.write(&replies[offset..]) {
                                    Ok(0) => break,
                                    Ok(wn) => offset += wn,
                                    Err(ref e) if e.kind() == ErrorKind::WouldBlock => {
                                        thread::sleep(Duration::from_millis(1));
                                    }
                                    Err(_) => break,
                                }
                            }
                            let _ = channel.flush();
                        }
// === END: [2026-11-27] Отправка ответов терминала (ESC[6n / ESC[c) обратно в SSH-канал ===
                        did_work = true;
                    }
                    Err(ref e) if e.kind() == ErrorKind::WouldBlock => {}
                    Err(_) => break,
                }

                let mut latest_resize: Option<(u16, u16)> = None;
                loop {
                    match rx.try_recv() {
                        Ok(SessionCommand::Input(data)) => {
                            did_work = true;
                            let mut offset = 0;
                            while offset < data.len() {
                                match channel.write(&data[offset..]) {
                                    Ok(0) => break,
                                    Ok(n) => offset += n,
                                    Err(ref e) if e.kind() == ErrorKind::WouldBlock => {
                                        thread::sleep(Duration::from_millis(1));
                                    }
                                    Err(_) => break,
                                }
                            }
                            let _ = channel.flush();
                        }
                        Ok(SessionCommand::Resize(c, r)) => {
                            did_work = true;
                            latest_resize = Some((c, r));
                        }
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => {
                            let _ = channel.close();
                            break 'ssh_loop;
                        }
                    }
                }
                if let Some((c, r)) = latest_resize {
                    sess.set_blocking(true);
                    let _ = channel.request_pty_size(c as u32, r as u32, None, None);
                    sess.set_blocking(false);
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
// === END: [2026-11-30] Корректное завершение SSH-потока при закрытии вкладки и объединение Resize ===
        });

        // Фоновый высокоскоростной поток SFTP
        let (tx_sftp, rx_sftp): (Sender<SftpCommand>, Receiver<SftpCommand>) = unbounded();
        let sftp_state = Arc::new(Mutex::new(SftpState {
            cwd: "/".to_string(),
            files: Arc::new(Vec::new()),
            loading: false,
            status: None,
            progress: SftpProgress::default(),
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
                    }
                    SftpCommand::UploadItems {
                        local_paths,
                        remote_dir,
                    } => {
                        let mut errors = Vec::new();
                        for local_src in &local_paths {
                            let name = local_src
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_string();
                            let remote_dest = join_remote(&remote_dir, &name);
                            if let Err(e) =
                                upload_recursive(sftp, local_src, &remote_dest, &sftp_state_bg)
                            {
                                errors.push(e);
                            }
                        }
                        if let Ok(entries) = read_dir_entries(sftp, Path::new(&remote_dir)) {
                            if let Ok(mut st) = sftp_state_bg.lock() {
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
                            if errors.is_empty() {
                                st.status = Some(format!(
                                    "Загружено ({} шт.) в {}",
                                    local_paths.len(),
                                    remote_dir
                                ));
                            } else {
                                st.status = Some(errors.join("; "));
                            }
                        }
                    }
                }
            }
        });
// === END: [2026-11-27] Кеширование открытого SFTP-канала поверх SSH-сессии ===

        Ok(Self {
            id: format!(
                "ssh-{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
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
        })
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
            })),
            tx_cmd: tx,
            paste_delay_ms: 0,
            sftp_open: false,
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

    pub fn is_ssh(&self) -> bool {
        matches!(self.kind, SessionKind::Ssh { .. })
    }

// === START: [2026-11-27] Умный трекинг имени запущенной команды и краткого вывода для уведомления ===
// === START: [2026-11-27] Сброс scrollback в 0 при вводе с клавиатуры ===
    pub fn send_input(&mut self, data: &[u8]) {
        if let Ok(mut p) = self.terminal.parser.lock() {
            if p.screen().scrollback() > 0 {
                p.screen_mut().set_scrollback(0);
            }
        }
// === END: [2026-11-27] Сброс scrollback в 0 при вводе с клавиатуры ===
        if data.contains(&b'\r') {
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
                }
            }
        }
    }
// === END: [2026-11-30] Debounce ресайза PTY/SSH и Reflow (60 мс) ===

    pub fn send_paste_safe(&self, text: &str) {
        if let Ok(mut p) = self.terminal.parser.lock() {
            if p.screen().scrollback() > 0 {
                p.screen_mut().set_scrollback(0);
            }
        }
        let tx = self.tx_cmd.clone();
        let delay_ms = self.paste_delay_ms;
        let text = text.to_string();

        thread::spawn(move || {
            for (idx, line) in text.split('\n').enumerate() {
                if idx > 0 {
                    let _ = tx.send(SessionCommand::Input(vec![b'\r']));
                    if delay_ms > 0 {
                        thread::sleep(Duration::from_millis(delay_ms));
                    }
                }
                let bytes = line.trim_end_matches('\r').as_bytes().to_vec();
                if !bytes.is_empty() {
                    let _ = tx.send(SessionCommand::Input(bytes));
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
    fn saved_profile(&self) -> Option<Profile> {
        match &self.kind {
            SessionKind::Local => None,
            SessionKind::Ssh { profile, .. } => Some((**profile).clone()),
            SessionKind::Rdp(st) => Some(st.profile.clone()),
        }
    }

    pub fn to_saved_pane(&self) -> crate::profile::SavedPane {
        crate::profile::SavedPane {
            title: self.title.clone(),
            profile: self.saved_profile(),
            history_lines: if self.is_rdp() {
                Vec::new()
            } else {
                self.terminal.get_recent_lines(60)
            },
        }
    }

    pub fn to_saved_tab(&self) -> SavedTab {
        SavedTab {
            title: self.title.clone(),
            profile: self.saved_profile(),
            history_lines: if self.is_rdp() {
                Vec::new()
            } else {
                self.terminal.get_recent_lines(60)
            },
            panes: Vec::new(),
            layout: None,
            active_pane: 0,
        }
    }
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
    let title_owned = title.to_string();
    let body_owned = body.to_string();
    thread::spawn(move || {
        #[cfg(target_os = "macos")]
        {
            let has_bundle = unsafe { urazov_has_bundle_id() != 0 };
            if has_bundle {
                if let (Ok(c_title), Ok(c_body)) = (
                    std::ffi::CString::new(title_owned.as_str()),
                    std::ffi::CString::new(body_owned.as_str()),
                ) {
                    unsafe {
                        urazov_send_notification(c_title.as_ptr(), c_body.as_ptr());
                    }
                    return;
                }
            }
            let title_esc = title_owned.replace('\\', "\\\\").replace('"', "\\\"");
            let body_esc = body_owned.replace('\\', "\\\\").replace('"', "\\\"");
            let script = format!(
                "display notification \"{}\" with title \"{}\" sound name \"Glass\"",
                body_esc, title_esc
            );
            let _ = std::process::Command::new("osascript")
                .args(["-e", &script])
                .output();
        }
        #[cfg(target_os = "linux")]
        {
            let _ = std::process::Command::new("notify-send")
                .args([&title_owned, &body_owned])
                .output();
        }
    });
}
// === END: [2026-11-27] Нативная отправка уведомлений macOS из .app-бандла (с иконкой приложения) и fallback на osascript ===
// === END: [2026-11-27] Системное уведомление с подзаголовком команды и кратким выводом ===

// === START: [2026-11-30] Unit-тесты распознавания промпта и ключевых слов ошибок ===
#[cfg(test)]
mod tests {
    use super::Session;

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
}
// === END: [2026-11-30] Unit-тесты распознавания промпта и ключевых слов ошибок ===
// === END: [2026-11-27] Высокоскоростной SFTP (буфер 1 МБ, pipelining, tcp_nodelay), прогресс, папки и мультивыбор ===
