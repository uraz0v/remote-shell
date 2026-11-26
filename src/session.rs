// === START: [2026-11-27] Потокобезопасный SSH (non-blocking single-thread loop) и фоновый SFTP без зависаний ===
use crate::profile::{AuthType, Profile};
use crate::terminal::SharedTerminal;
use crossbeam_channel::{unbounded, Receiver, Sender};
use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use ssh2::Session as Ssh2Session;
use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct RemoteFileEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

#[derive(Default)]
pub struct SftpState {
    pub cwd: String,
    pub files: Vec<RemoteFileEntry>,
    pub loading: bool,
    pub status: Option<String>,
}

pub enum SessionCommand {
    Input(Vec<u8>),
    Resize(u16, u16),
}

pub enum SftpCommand {
    ListDir(String),
    Download(String, PathBuf),
    Upload(PathBuf, String),
}

pub enum SessionKind {
    Local,
    Ssh {
        profile: Profile,
        tx_sftp: Sender<SftpCommand>,
    },
}

pub struct Session {
    pub id: String,
    pub title: String,
    pub terminal: SharedTerminal,
    pub kind: SessionKind,
    tx_cmd: Sender<SessionCommand>,
    paste_delay_ms: u64,
    pub sftp_open: bool,
    pub sftp_state: Arc<Mutex<SftpState>>,
}

/// Установление и аутентификация SSH-сессии по профилю
fn establish_ssh_session(profile: &Profile) -> Result<Ssh2Session, String> {
    let tcp_addr = format!("{}:{}", profile.host, profile.port);
    let resolved_addr = tcp_addr
        .to_socket_addrs()
        .map_err(|e| format!("Ошибка DNS для {}: {}", tcp_addr, e))?
        .next()
        .ok_or_else(|| format!("Не удалось разрешить адрес {}", tcp_addr))?;

    let tcp = TcpStream::connect_timeout(&resolved_addr, Duration::from_secs(10))
        .map_err(|e| format!("Ошибка подключения к {}: {}", resolved_addr, e))?;

    let mut sess = Ssh2Session::new().map_err(|e| format!("Ошибка инициализации SSH: {}", e))?;
    sess.set_tcp_stream(tcp);
    sess.handshake().map_err(|e| format!("Ошибка SSH Handshake: {}", e))?;

    let mut authed = false;

    if let Some(pwd) = &profile.session_password {
        if !pwd.is_empty() && sess.userauth_password(&profile.username, pwd).is_ok() {
            authed = sess.authenticated();
        }
    }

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

impl Session {
    /// Создание локальной консоли с UTF-8 локалью и полноценным ресайзом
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
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env("LANG", "en_US.UTF-8");
        cmd.env("LC_ALL", "en_US.UTF-8");

        let _child = pair.slave.spawn_command(cmd)?;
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
        });

        Ok(Self {
            id: format!(
                "local-{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_millis()
            ),
            title: "Локальная консоль".to_string(),
            terminal,
            kind: SessionKind::Local,
            tx_cmd: tx,
            paste_delay_ms: 0,
            sftp_open: false,
            sftp_state: Arc::new(Mutex::new(SftpState::default())),
        })
    }

    /// Создание удаленного SSH подключения: неблокирующий цикл в одном потоке + отдельный фоновый поток SFTP
    pub fn new_ssh(profile: Profile, cols: u16, rows: u16) -> Result<Self, Box<dyn std::error::Error>> {
        let terminal = SharedTerminal::new(cols, rows);
        let term_clone = terminal.clone();
        let (tx, rx): (Sender<SessionCommand>, Receiver<SessionCommand>) = unbounded();

        let title = if profile.name == profile.host {
            profile.host.clone()
        } else {
            format!("{} ({})", profile.name, profile.host)
        };
        let paste_delay = profile.paste_line_delay_ms;
        let p_clone = profile.clone();

        // Поток интерактивного SSH shell (неблокирующий, без deadlock!)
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
                    term_clone.write_bytes(format!("\r\n[{}]\r\n", err).as_bytes());
                    return;
                }
            };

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

            // Переключаем в неблокирующий режим: один поток управляет и чтением, и записью!
            sess.set_blocking(false);

            let mut buf = [0u8; 8192];
            loop {
                let mut did_work = false;

                // 1. Чтение данных с сервера (stdout + stderr)
                match channel.read(&mut buf) {
                    Ok(0) => {
                        if channel.eof() {
// === START: [2026-11-27] Замена b"..." на .as_bytes() для UTF-8 строки закрытия ===
                            term_clone.write_bytes("\r\n[Соединение закрыто сервером]\r\n".as_bytes());
// === END: [2026-11-27] Замена b"..." на .as_bytes() для UTF-8 строки закрытия ===
                            break;
                        }
                    }
                    Ok(n) => {
                        term_clone.write_bytes(&buf[..n]);
                        did_work = true;
                    }
                    Err(ref e) if e.kind() == ErrorKind::WouldBlock => {}
                    Err(_) => break,
                }

                // 2. Обработка исходящего ввода и ресайза
                while let Ok(cmd) = rx.try_recv() {
                    did_work = true;
                    match cmd {
                        SessionCommand::Input(data) => {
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
                        SessionCommand::Resize(c, r) => {
                            // Временный blocking для корректного request_pty_size
                            sess.set_blocking(true);
                            let _ = channel.request_pty_size(c as u32, r as u32, None, None);
                            sess.set_blocking(false);
                        }
                    }
                }

                if !did_work {
                    thread::sleep(Duration::from_millis(5));
                }
            }
        });

        // Фоновый поток SFTP (независимая сессия, чтобы никогда не вешать UI и консоль)
        let (tx_sftp, rx_sftp): (Sender<SftpCommand>, Receiver<SftpCommand>) = unbounded();
        let sftp_state = Arc::new(Mutex::new(SftpState {
            cwd: "/".to_string(),
            files: Vec::new(),
            loading: false,
            status: None,
        }));
        let sftp_state_bg = sftp_state.clone();
        let p_sftp = profile.clone();

        thread::spawn(move || {
            let mut cached_sess: Option<Ssh2Session> = None;

            while let Ok(cmd) = rx_sftp.recv() {
                if cached_sess.is_none() {
                    if let Ok(mut st) = sftp_state_bg.lock() {
                        st.loading = true;
                        st.status = Some("Подключение SFTP...".to_string());
                    }
                    match establish_ssh_session(&p_sftp) {
                        Ok(s) => {
                            // Устанавливаем стартовую директорию как домашнюю папку пользователя
                            if let Ok(sftp) = s.sftp() {
                                if let Ok(home_path) = sftp.realpath(Path::new(".")) {
                                    if let Ok(mut st) = sftp_state_bg.lock() {
                                        st.cwd = home_path.to_string_lossy().to_string();
                                    }
                                }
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

                match cmd {
                    SftpCommand::ListDir(req_path) => {
                        let target_path = if req_path.is_empty() {
                            sftp_state_bg.lock().map(|s| s.cwd.clone()).unwrap_or_else(|_| "/".to_string())
                        } else {
                            req_path
                        };

                        match sess.sftp() {
                            Ok(sftp) => {
                                let resolved = sftp
                                    .realpath(Path::new(&target_path))
                                    .map(|p| p.to_string_lossy().to_string())
                                    .unwrap_or(target_path);

                                match sftp.readdir(Path::new(&resolved)) {
                                    Ok(dir) => {
                                        let mut entries: Vec<RemoteFileEntry> = dir
                                            .into_iter()
                                            .map(|(p, stat)| {
                                                let name = p
                                                    .file_name()
                                                    .unwrap_or_default()
                                                    .to_string_lossy()
                                                    .to_string();
                                                RemoteFileEntry {
                                                    name,
                                                    is_dir: stat.is_dir(),
                                                    size: stat.size.unwrap_or(0),
                                                }
                                            })
                                            .collect();
                                        entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.name.cmp(&b.name)));

                                        if let Ok(mut st) = sftp_state_bg.lock() {
                                            st.cwd = resolved;
                                            st.files = entries;
                                            st.loading = false;
                                            st.status = Some(format!("Файлов: {}", st.files.len()));
                                        }
                                    }
                                    Err(e) => {
                                        if let Ok(mut st) = sftp_state_bg.lock() {
                                            st.loading = false;
                                            st.status = Some(format!("Ошибка чтения каталога: {}", e));
                                        }
                                    }
                                }
                            }
                            Err(e) => {
                                cached_sess = None;
                                if let Ok(mut st) = sftp_state_bg.lock() {
                                    st.loading = false;
                                    st.status = Some(format!("SFTP отключён: {}", e));
                                }
                            }
                        }
                    }
// === START: [2026-11-27] Улучшение SFTP Download/Upload с обработкой ошибок и автообновлением ===
                    SftpCommand::Download(remote_file, local_dest) => {
                        if let Ok(mut st) = sftp_state_bg.lock() {
                            st.loading = true;
                            st.status = Some(format!("Скачивание {}...", remote_file));
                        }
                        match sess.sftp() {
                            Ok(sftp) => match sftp.open(Path::new(&remote_file)) {
                                Ok(mut rf) => match File::create(&local_dest) {
                                    Ok(mut lf) => match std::io::copy(&mut rf, &mut lf) {
                                        Ok(bytes) => {
                                            let _ = lf.flush();
                                            if let Ok(mut st) = sftp_state_bg.lock() {
                                                st.loading = false;
                                                st.status = Some(format!(
                                                    "Скачано ({} B) -> {}",
                                                    bytes,
                                                    local_dest.display()
                                                ));
                                            }
                                        }
                                        Err(e) => {
                                            if let Ok(mut st) = sftp_state_bg.lock() {
                                                st.loading = false;
                                                st.status = Some(format!("Ошибка чтения/записи: {}", e));
                                            }
                                        }
                                    },
                                    Err(e) => {
                                        if let Ok(mut st) = sftp_state_bg.lock() {
                                            st.loading = false;
                                            st.status = Some(format!("Ошибка создания файла: {}", e));
                                        }
                                    }
                                },
                                Err(e) => {
                                    if let Ok(mut st) = sftp_state_bg.lock() {
                                        st.loading = false;
                                        st.status = Some(format!("Ошибка открытия на сервере: {}", e));
                                    }
                                }
                            },
                            Err(e) => {
                                cached_sess = None;
                                if let Ok(mut st) = sftp_state_bg.lock() {
                                    st.loading = false;
                                    st.status = Some(format!("SFTP ошибка: {}", e));
                                }
                            }
                        }
                    }
                    SftpCommand::Upload(local_src, remote_dest) => {
                        if let Ok(mut st) = sftp_state_bg.lock() {
                            st.loading = true;
                            st.status = Some(format!("Загрузка {}...", local_src.display()));
                        }
                        match sess.sftp() {
                            Ok(sftp) => match (File::open(&local_src), sftp.create(Path::new(&remote_dest))) {
                                (Ok(mut lf), Ok(mut rf)) => match std::io::copy(&mut lf, &mut rf) {
                                    Ok(bytes) => {
                                        let _ = rf.flush();
                                        // Обновляем список файлов в текущей директории после загрузки
                                        let cur_cwd = sftp_state_bg
                                            .lock()
                                            .map(|s| s.cwd.clone())
                                            .unwrap_or_else(|_| "/".to_string());
                                        if let Ok(dir) = sftp.readdir(Path::new(&cur_cwd)) {
                                            let mut entries: Vec<RemoteFileEntry> = dir
                                                .into_iter()
                                                .map(|(p, stat)| {
                                                    let name = p
                                                        .file_name()
                                                        .unwrap_or_default()
                                                        .to_string_lossy()
                                                        .to_string();
                                                    RemoteFileEntry {
                                                        name,
                                                        is_dir: stat.is_dir(),
                                                        size: stat.size.unwrap_or(0),
                                                    }
                                                })
                                                .collect();
                                            entries.sort_by(|a, b| {
                                                b.is_dir.cmp(&a.is_dir).then(a.name.cmp(&b.name))
                                            });
                                            if let Ok(mut st) = sftp_state_bg.lock() {
                                                st.files = entries;
                                            }
                                        }
                                        if let Ok(mut st) = sftp_state_bg.lock() {
                                            st.loading = false;
                                            st.status = Some(format!("Загружено ({} B): {}", bytes, remote_dest));
                                        }
                                    }
                                    Err(e) => {
                                        if let Ok(mut st) = sftp_state_bg.lock() {
                                            st.loading = false;
                                            st.status = Some(format!("Ошибка передачи: {}", e));
                                        }
                                    }
                                },
                                (Err(e), _) => {
                                    if let Ok(mut st) = sftp_state_bg.lock() {
                                        st.loading = false;
                                        st.status = Some(format!("Ошибка чтения локального файла: {}", e));
                                    }
                                }
                                (_, Err(e)) => {
                                    if let Ok(mut st) = sftp_state_bg.lock() {
                                        st.loading = false;
                                        st.status = Some(format!("Ошибка создания на сервере: {}", e));
                                    }
                                }
                            },
                            Err(e) => {
                                cached_sess = None;
                                if let Ok(mut st) = sftp_state_bg.lock() {
                                    st.loading = false;
                                    st.status = Some(format!("SFTP ошибка: {}", e));
                                }
                            }
                        }
                    }
// === END: [2026-11-27] Улучшение SFTP Download/Upload с обработкой ошибок и автообновлением ===
                }
            }
        });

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
                profile,
                tx_sftp,
            },
            tx_cmd: tx,
            paste_delay_ms: paste_delay,
            sftp_open: false,
            sftp_state,
        })
    }

    pub fn send_input(&self, data: &[u8]) {
        let _ = self.tx_cmd.send(SessionCommand::Input(data.to_vec()));
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        let (cur_rows, cur_cols) = self.terminal.size();
        if cur_cols != cols || cur_rows != rows {
            self.terminal.resize(rows, cols);
            let _ = self.tx_cmd.send(SessionCommand::Resize(cols, rows));
        }
    }

    /// Безопасная вставка (Paste Pacing) — предотвращает зависание Cisco ASA при импорте сертификатов
    pub fn send_paste_safe(&self, text: &str) {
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
        } else if let Ok(mut st) = self.sftp_state.lock() {
            st.status = Some("SFTP доступен только для SSH-сессий".to_string());
        }
    }

// === START: [2026-11-27] Добавление request_sftp_upload и is_ssh ===
    pub fn is_ssh(&self) -> bool {
        matches!(self.kind, SessionKind::Ssh { .. })
    }

    pub fn request_sftp_download(&self, remote_path: &str, local_dest: PathBuf) {
        if let SessionKind::Ssh { tx_sftp, .. } = &self.kind {
            let _ = tx_sftp.send(SftpCommand::Download(remote_path.to_string(), local_dest));
        }
    }

    pub fn request_sftp_upload(&self, local_src: PathBuf, remote_dest: String) {
        if let SessionKind::Ssh { tx_sftp, .. } = &self.kind {
            let _ = tx_sftp.send(SftpCommand::Upload(local_src, remote_dest));
        }
    }
// === END: [2026-11-27] Добавление request_sftp_upload и is_ssh ===
}
// === END: [2026-11-27] Потокобезопасный SSH (non-blocking single-thread loop) и фоновый SFTP без зависаний ===
