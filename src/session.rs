// === START: [2026-11-27] Обновлённый движок сессий: UTF-8 локаль, динамический ресайз PTY/SSH, DNS резолв и fallback ключи ===
use crate::profile::{AuthType, Profile};
use crate::terminal::SharedTerminal;
use crossbeam_channel::{unbounded, Receiver, Sender};
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};
use ssh2::Session as Ssh2Session;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct RemoteFileEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

pub enum SessionCommand {
    Input(Vec<u8>),
    Resize(u16, u16),
}

pub enum SessionKind {
    Local {
        master_pty: Arc<Mutex<Box<dyn MasterPty + Send>>>,
    },
    Ssh {
        profile: Profile,
        ssh_session: Arc<Mutex<Option<Ssh2Session>>>,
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
    pub remote_cwd: String,
    pub remote_files: Vec<RemoteFileEntry>,
    pub status_message: Option<String>,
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
        // Критично для корректной кириллицы, цветов и псевдографики в mc / vim / htop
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
            kind: SessionKind::Local { master_pty },
            tx_cmd: tx,
            paste_delay_ms: 0,
            sftp_open: false,
            remote_cwd: "/".to_string(),
            remote_files: Vec::new(),
            status_message: None,
        })
    }

    /// Создание удаленного SSH подключения с DNS-резолвом, перебором ключей и поддержкой пароля
    pub fn new_ssh(profile: Profile, cols: u16, rows: u16) -> Result<Self, Box<dyn std::error::Error>> {
        let terminal = SharedTerminal::new(cols, rows);
        let term_clone = terminal.clone();
        let (tx, rx): (Sender<SessionCommand>, Receiver<SessionCommand>) = unbounded();

        let tcp_addr = format!("{}:{}", profile.host, profile.port);
        let title = if profile.name == profile.host {
            profile.host.clone()
        } else {
            format!("{} ({})", profile.name, profile.host)
        };
        let paste_delay = profile.paste_line_delay_ms;
        let p_clone = profile.clone();

        let shared_ssh: Arc<Mutex<Option<Ssh2Session>>> = Arc::new(Mutex::new(None));
        let shared_ssh_clone = shared_ssh.clone();

        thread::spawn(move || {
            term_clone.write_bytes(
                format!("Подключение к {} ({})...\r\n", tcp_addr, p_clone.username).as_bytes(),
            );

            // Настоящий DNS резолв вместо парсинга IP
            let resolved_addr = match tcp_addr.to_socket_addrs() {
                Ok(mut addrs) => match addrs.next() {
                    Some(addr) => addr,
                    None => {
                        term_clone.write_bytes(
                            format!("\r\n[Не удалось разрешить адрес {}]\r\n", tcp_addr).as_bytes(),
                        );
                        return;
                    }
                },
                Err(e) => {
                    term_clone.write_bytes(
                        format!("\r\n[Ошибка DNS для {}: {}]\r\n", tcp_addr, e).as_bytes(),
                    );
                    return;
                }
            };

            let tcp = match TcpStream::connect_timeout(&resolved_addr, Duration::from_secs(10)) {
                Ok(s) => s,
                Err(e) => {
                    term_clone.write_bytes(
                        format!("\r\n[Ошибка подключения к {}: {}]\r\n", resolved_addr, e).as_bytes(),
                    );
                    return;
                }
            };

            let mut sess = match Ssh2Session::new() {
                Ok(s) => s,
                Err(e) => {
                    term_clone.write_bytes(format!("\r\n[Ошибка инициализации SSH: {}]\r\n", e).as_bytes());
                    return;
                }
            };

            sess.set_tcp_stream(tcp);
            if let Err(e) = sess.handshake() {
                term_clone.write_bytes(format!("\r\n[Ошибка SSH Handshake: {}]\r\n", e).as_bytes());
                return;
            }

            // Попытки аутентификации: пароль -> указанный ключ -> SSH агент -> стандартные ключи (~/.ssh/id_ed25519, id_rsa)
            let mut authed = false;

            if let Some(pwd) = &p_clone.session_password {
                if !pwd.is_empty() && sess.userauth_password(&p_clone.username, pwd).is_ok() {
                    authed = sess.authenticated();
                }
            }

            if !authed {
                if let AuthType::KeyFile(path) = &p_clone.auth_type {
                    let _ = sess.userauth_pubkey_file(&p_clone.username, None, Path::new(path), None);
                    authed = sess.authenticated();
                }
            }

            if !authed {
                let _ = sess.userauth_agent(&p_clone.username);
                authed = sess.authenticated();
            }

            if !authed {
                if let Some(home) = dirs::home_dir() {
                    for key_name in ["id_ed25519", "id_rsa", "id_ecdsa"] {
                        let key_path = home.join(".ssh").join(key_name);
                        if key_path.exists() {
                            let _ = sess.userauth_pubkey_file(&p_clone.username, None, &key_path, None);
                            if sess.authenticated() {
                                authed = true;
                                break;
                            }
                        }
                    }
                }
            }

            if !authed {
                term_clone.write_bytes(
                    format!(
                        "\r\n[Ошибка авторизации для пользователя '{}'. Укажите пароль в окне быстрого подключения или проверьте ключ]\r\n",
                        p_clone.username
                    )
                    .as_bytes(),
                );
                return;
            }

            *shared_ssh_clone.lock().unwrap() = Some(sess.clone());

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

            let mut chan_read = channel.stream(0);
            let term_read = term_clone.clone();

            thread::spawn(move || {
                let mut buf = [0u8; 8192];
                loop {
                    match chan_read.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => term_read.write_bytes(&buf[..n]),
                        Err(_) => break,
                    }
                }
            });

            while let Ok(cmd) = rx.recv() {
                match cmd {
                    SessionCommand::Input(data) => {
                        if channel.write_all(&data).is_err() {
                            break;
                        }
                        let _ = channel.flush();
                    }
                    SessionCommand::Resize(c, r) => {
                        let _ = channel.request_pty_size(c as u32, r as u32, None, None);
                    }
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
                ssh_session: shared_ssh,
            },
            tx_cmd: tx,
            paste_delay_ms: paste_delay,
            sftp_open: false,
            remote_cwd: "/".to_string(),
            remote_files: Vec::new(),
            status_message: None,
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

    pub fn refresh_sftp_files(&mut self) {
        if let SessionKind::Ssh { ssh_session, .. } = &self.kind {
            let guard = ssh_session.lock().unwrap();
            if let Some(sess) = guard.as_ref() {
                if let Ok(sftp) = sess.sftp() {
                    if let Ok(dir) = sftp.readdir(Path::new(&self.remote_cwd)) {
                        let mut entries: Vec<RemoteFileEntry> = dir
                            .into_iter()
                            .map(|(p, stat)| {
                                let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
                                RemoteFileEntry {
                                    name,
                                    is_dir: stat.is_dir(),
                                    size: stat.size.unwrap_or(0),
                                }
                            })
                            .collect();
                        entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.name.cmp(&b.name)));
                        self.remote_files = entries;
                        self.status_message = Some(format!("Файлов: {}", self.remote_files.len()));
                        return;
                    }
                }
            }
        }
        self.status_message = Some("SFTP не доступен для этой сессии".to_string());
    }
}
// === END: [2026-11-27] Обновлённый движок сессий: UTF-8 локаль, динамический ресайз PTY/SSH, DNS резолв и fallback ключи ===
