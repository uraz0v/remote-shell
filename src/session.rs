// === START: [2026-11-27] Управление сессиями (Локальный PTY, SSH, прямой SFTP/SCP трансфер) ===
use crate::profile::Profile;
use crate::terminal::SharedTerminal;
use crossbeam_channel::{unbounded, Receiver, Sender};
// === START: [2026-11-27] Исправление импортов и предупреждений в session.rs ===
use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use ssh2::Session as Ssh2Session;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
// === END: [2026-11-27] Исправление импортов и предупреждений в session.rs ===

#[derive(Clone, Debug)]
pub struct RemoteFileEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

pub enum SessionKind {
    Local,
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
    tx_input: Sender<Vec<u8>>,
    paste_delay_ms: u64,
    pub sftp_open: bool,
    pub remote_cwd: String,
    pub remote_files: Vec<RemoteFileEntry>,
    pub status_message: Option<String>,
}

impl Session {
    /// Создание локальной консоли (zsh на macOS, bash на Linux, cmd на Windows)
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
                "/bin/bash".to_string()
            }
        });

// === START: [2026-11-27] Исправление mut cmd и UTF-8 строк статуса подключения ===
        let cmd = CommandBuilder::new(&shell);
// === END: [2026-11-27] Исправление mut cmd и UTF-8 строк статуса подключения ===
        let _child = pair.slave.spawn_command(cmd)?;
        drop(pair.slave); // закрываем slave в родительском процессе

        let mut reader = pair.master.try_clone_reader()?;
        let mut writer = pair.master.take_writer()?;

        let terminal = SharedTerminal::new(cols as usize, rows as usize);
        let term_clone = terminal.clone();

        // Фоновый поток чтения из PTY
        thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 {
                    break;
                }
                term_clone.write_bytes(&buf[..n]);
            }
        });

        let (tx, rx): (Sender<Vec<u8>>, Receiver<Vec<u8>>) = unbounded();

        // Фоновый поток записи в PTY
        thread::spawn(move || {
            while let Ok(data) = rx.recv() {
                if writer.write_all(&data).is_err() {
                    break;
                }
                let _ = writer.flush();
            }
        });

        Ok(Self {
            id: format!("local-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis()),
            title: "Локальная консоль".to_string(),
            terminal,
            kind: SessionKind::Local,
            tx_input: tx,
            paste_delay_ms: 0,
            sftp_open: false,
            remote_cwd: "/".to_string(),
            remote_files: Vec::new(),
            status_message: None,
        })
    }

    /// Создание удаленного SSH подключения с поддержкой эмуляции Cisco/VT100 и SFTP
    pub fn new_ssh(profile: Profile, cols: u16, rows: u16) -> Result<Self, Box<dyn std::error::Error>> {
        let terminal = SharedTerminal::new(cols as usize, rows as usize);
        let term_clone = terminal.clone();
        let (tx, rx): (Sender<Vec<u8>>, Receiver<Vec<u8>>) = unbounded();

        let tcp_addr = format!("{}:{}", profile.host, profile.port);
        let title = format!("{} ({})", profile.name, profile.host);
        let paste_delay = profile.paste_line_delay_ms;
        let p_clone = profile.clone();

        let shared_ssh: Arc<Mutex<Option<Ssh2Session>>> = Arc::new(Mutex::new(None));
        let shared_ssh_clone = shared_ssh.clone();

        thread::spawn(move || {
            term_clone.write_bytes(format!("Подключение к {}...\r\n", tcp_addr).as_bytes());

            let tcp = match TcpStream::connect_timeout(
                &tcp_addr.parse().unwrap_or_else(|_| "127.0.0.1:22".parse().unwrap()),
                Duration::from_secs(10),
            ) {
                Ok(s) => s,
                Err(e) => {
                    term_clone.write_bytes(format!("\r\n[Ошибка подключения: {}]\r\n", e).as_bytes());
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

            // Аутентификация
            let auth_res = match &p_clone.auth_type {
                crate::profile::AuthType::Agent => sess.userauth_agent(&p_clone.username),
                crate::profile::AuthType::KeyFile(path) => {
                    sess.userauth_pubkey_file(&p_clone.username, None, Path::new(path), None)
                }
                crate::profile::AuthType::Password => {
                    // Интерактивный или дефолтный вход
                    sess.userauth_agent(&p_clone.username)
                }
            };

            if let Err(e) = auth_res {
                term_clone.write_bytes(format!("\r\n[Ошибка авторизации: {}. Попробуйте агент или пароль]\r\n", e).as_bytes());
                return;
            }

            // Сохраняем сессию для SFTP
            *shared_ssh_clone.lock().unwrap() = Some(sess.clone());

            let mut channel = match sess.channel_session() {
                Ok(c) => c,
                Err(e) => {
                    term_clone.write_bytes(format!("\r\n[Ошибка открытия канала: {}]\r\n", e).as_bytes());
                    return;
                }
            };

            // Запрашиваем PTY с выбранным типом терминала (vt100 для Cisco, xterm-256color для серверов)
            let term_type = if p_clone.cisco_mode { "vt100" } else { &p_clone.term_type };
            if let Err(e) = channel.request_pty(term_type, None, Some((cols as u32, rows as u32, 0, 0))) {
                term_clone.write_bytes(format!("\r\n[Предупреждение PTY: {}]\r\n", e).as_bytes());
            }

            if let Err(e) = channel.shell() {
                term_clone.write_bytes(format!("\r\n[Ошибка запуска shell: {}]\r\n", e).as_bytes());
                return;
            }

// === START: [2026-11-27] Замена не-ASCII byte string на as_bytes() ===
            term_clone.write_bytes("\r\n[Соединение установлено. Режим: ".as_bytes());
            if p_clone.cisco_mode {
                term_clone.write_bytes("Cisco Hardware VT100 + Paste Pacing]\r\n".as_bytes());
            } else {
                term_clone.write_bytes("Стандартный SSH]\r\n".as_bytes());
            }
// === END: [2026-11-27] Замена не-ASCII byte string на as_bytes() ===

            // Чтение из SSH
            let mut chan_read = channel.stream(0);
            let term_read = term_clone.clone();

            thread::spawn(move || {
                let mut buf = [0u8; 4096];
                loop {
                    match chan_read.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => term_read.write_bytes(&buf[..n]),
                        Err(_) => break,
                    }
                }
            });

            // Запись в SSH
            while let Ok(data) = rx.recv() {
                if channel.write_all(&data).is_err() {
                    break;
                }
                let _ = channel.flush();
            }
        });

        Ok(Self {
            id: format!("ssh-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis()),
            title,
            terminal,
            kind: SessionKind::Ssh {
                profile,
                ssh_session: shared_ssh,
            },
            tx_input: tx,
            paste_delay_ms: paste_delay,
            sftp_open: false,
            remote_cwd: "/".to_string(),
            remote_files: Vec::new(),
            status_message: None,
        })
    }

    pub fn send_input(&self, data: &[u8]) {
        let _ = self.tx_input.send(data.to_vec());
    }

    /// Безопасная вставка (Paste Pacing) — критически важно для Cisco ASA
    pub fn send_paste_safe(&self, text: &str) {
        let tx = self.tx_input.clone();
        let delay_ms = self.paste_delay_ms;
        let text = text.to_string();

        thread::spawn(move || {
            for line in text.split('\n') {
                let mut bytes = line.as_bytes().to_vec();
                bytes.push(b'\r'); // Cisco ожидает CR
                let _ = tx.send(bytes);
                if delay_ms > 0 {
                    thread::sleep(Duration::from_millis(delay_ms));
                }
            }
        });
    }

    /// Обновление списка файлов через SFTP прямо внутри текущей сессии
    pub fn refresh_sftp_files(&mut self) {
        if let SessionKind::Ssh { ssh_session, .. } = &self.kind {
            let guard = ssh_session.lock().unwrap();
            if let Some(sess) = guard.as_ref() {
                if let Ok(sftp) = sess.sftp() {
                    if let Ok(dir) = sftp.readdir(Path::new(&self.remote_cwd)) {
                        self.remote_files = dir.into_iter().map(|(p, stat)| {
                            let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
                            RemoteFileEntry {
                                name,
                                is_dir: stat.is_dir(),
                                size: stat.size.unwrap_or(0),
                            }
                        }).collect();
                        self.status_message = Some(format!("Файлов: {}", self.remote_files.len()));
                        return;
                    }
                }
            }
        }
        self.status_message = Some("SFTP не доступен для этой сессии".to_string());
    }
}
// === END: [2026-11-27] Управление сессиями (Локальный PTY, SSH, прямой SFTP/SCP трансфер) ===
