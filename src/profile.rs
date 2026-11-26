// === START: [2026-11-27] Модуль управления профилями подключений и настройками ===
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
    /// Задержка между строками при вставке (в миллисекундах) для предотвращения переполнения буфера железа
    pub paste_line_delay_ms: u64,
    /// Тип терминала (vt100, vt102, xterm-256color)
    pub term_type: String,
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
            paste_line_delay_ms: 15, // 15 мс между строками при импорте сертификатов
            term_type: "vt100".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProfileStore {
    pub profiles: Vec<Profile>,
    pub recent_hosts: Vec<String>,
}

impl ProfileStore {
    pub fn config_path() -> PathBuf {
        let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
        base.join("antigravity-ssh-client").join("profiles.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(content) = fs::read_to_string(&path) {
            if let Ok(store) = serde_json::from_str(&content) {
                return store;
            }
        }

        // Базовые примеры
        let default_cisco = Profile::new_cisco("Cisco ASA (Пример)", "192.168.1.1", "admin");
        let store = Self {
            profiles: vec![default_cisco],
            recent_hosts: vec!["192.168.1.1".to_string()],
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
        self.profiles.iter().find(|p| {
            p.name.to_lowercase() == q || p.host.to_lowercase() == q
        }).cloned()
    }
}

fn whoami() -> String {
    std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_else(|_| "user".to_string())
}

fn uuid_simple() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    format!("{:x}", now)
}
// === END: [2026-11-27] Модуль управления профилями подключений и настройками ===
