// === START: [2026-11-27] Модуль профилей с парсингом ~/.ssh/config и настройками шрифта ===
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum AuthType {
    Password,
    KeyFile(String),
    Agent,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub auth_type: AuthType,
    /// Режим совместимости для Cisco ASA и другого сетевого оборудования
    pub cisco_mode: bool,
    /// Задержка между строками при вставке (в мс) для предотвращения переполнения буфера железа
    pub paste_line_delay_ms: u64,
    /// Тип терминала (vt100, vt102, xterm-256color)
    pub term_type: String,
    /// Пароль для текущей сессии (не сериализуется в открытый файл)
    #[serde(skip)]
    pub session_password: Option<String>,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            id: uuid_simple(),
            name: "Новое подключение".to_string(),
            host: "127.0.0.1".to_string(),
            port: 22,
            username: whoami(),
            auth_type: AuthType::Agent,
            cisco_mode: false,
            paste_line_delay_ms: 0,
            term_type: "xterm-256color".to_string(),
            session_password: None,
        }
    }
}

impl Profile {
    pub fn new_cisco(name: &str, host: &str, username: &str) -> Self {
        Self {
            id: uuid_simple(),
            name: name.to_string(),
            host: host.to_string(),
            port: 22,
            username: username.to_string(),
            auth_type: AuthType::Password,
            cisco_mode: true,
            paste_line_delay_ms: 15,
            term_type: "vt100".to_string(),
            session_password: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileStore {
    pub profiles: Vec<Profile>,
    pub recent_hosts: Vec<String>,
    #[serde(default = "default_font_size")]
    pub font_size: f32,
}

fn default_font_size() -> f32 {
    14.5
}

impl Default for ProfileStore {
    fn default() -> Self {
        Self {
            profiles: Vec::new(),
            recent_hosts: Vec::new(),
            font_size: default_font_size(),
        }
    }
}

impl ProfileStore {
    pub fn config_path() -> PathBuf {
        let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
        base.join("antigravity-ssh-client").join("profiles.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(content) = fs::read_to_string(&path) {
            if let Ok(store) = serde_json::from_str::<Self>(&content) {
                return store;
            }
        }

        let default_cisco = Profile::new_cisco("Cisco ASA (Пример)", "192.168.1.1", "admin");
        let store = Self {
            profiles: vec![default_cisco],
            recent_hosts: vec!["192.168.1.1".to_string()],
            font_size: default_font_size(),
        };
        let _ = store.save();
        store
    }

    pub fn save(&self) -> Result<(), std::io::Error> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        fs::write(path, json)?;
        Ok(())
    }

    pub fn find_by_host_or_name(&self, query: &str) -> Option<Profile> {
        let q = query.trim().to_lowercase();
        self.profiles
            .iter()
            .find(|p| p.name.to_lowercase() == q || p.host.to_lowercase() == q)
            .cloned()
    }
}

/// Чтение параметров хоста из ~/.ssh/config (HostName, User, Port, IdentityFile)
pub fn resolve_from_ssh_config(host_alias: &str) -> Option<Profile> {
    let home = dirs::home_dir()?;
    let ssh_config = home.join(".ssh").join("config");
    let content = fs::read_to_string(ssh_config).ok()?;

    let target = host_alias.trim().to_lowercase();
    let mut in_matching_block = false;
    let mut found_match = false;

    let mut hostname: Option<String> = None;
    let mut user: Option<String> = None;
    let mut port: Option<u16> = None;
    let mut identity_file: Option<String> = None;

    for raw_line in content.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }

        let mut parts = line.split_whitespace();
        let key = parts.next()?.to_lowercase();
        let rest: Vec<&str> = parts.collect();
        if rest.is_empty() {
            continue;
        }

        if key == "host" {
            if found_match {
                break; // уже прочитали нужный блок
            }
            in_matching_block = rest.iter().any(|pattern| pattern.to_lowercase() == target);
            if in_matching_block {
                found_match = true;
            }
            continue;
        }

        if in_matching_block {
            let val = rest[0].to_string();
            match key.as_str() {
                "hostname" => hostname = Some(val),
                "user" => user = Some(val),
                "port" => port = val.parse().ok(),
                "identityfile" => {
                    let expanded = if val.starts_with("~/") {
                        home.join(&val[2..]).to_string_lossy().to_string()
                    } else {
                        val
                    };
                    identity_file = Some(expanded);
                }
                _ => {}
            }
        }
    }

    if !found_match {
        return None;
    }

    Some(Profile {
        id: uuid_simple(),
        name: host_alias.to_string(),
        host: hostname.unwrap_or_else(|| host_alias.to_string()),
        port: port.unwrap_or(22),
        username: user.unwrap_or_else(whoami),
        auth_type: match identity_file {
            Some(path) => AuthType::KeyFile(path),
            None => AuthType::Agent,
        },
        cisco_mode: false,
        paste_line_delay_ms: 0,
        term_type: "xterm-256color".to_string(),
        session_password: None,
    })
}

pub fn whoami() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_else(|_| "user".to_string())
}

pub fn uuid_simple() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    format!("{:x}", now)
}
// === END: [2026-11-27] Модуль профилей с парсингом ~/.ssh/config и настройками шрифта ===
