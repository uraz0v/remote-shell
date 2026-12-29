// === START: [2026-11-27] Модуль профилей: сохранение состояния окна, дефолтный логин и CRUD профилей ===
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;
// === START: [2026-12-08] Каталог данных Remote Shell и однократная безопасная миграция с antigravity-ssh-client ===
static APP_DATA_DIR_OVERRIDE: OnceLock<PathBuf> = OnceLock::new();
static LEGACY_MIGRATION_DONE: OnceLock<()> = OnceLock::new();

pub fn set_app_data_dir(dir: PathBuf) {
    let _ = APP_DATA_DIR_OVERRIDE.set(dir);
}

pub fn app_data_dir() -> PathBuf {
    if let Some(dir) = APP_DATA_DIR_OVERRIDE.get() {
        return dir.clone();
    }
    let cfg = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    let new_dir = cfg.join("remote-shell");
    let old_dir = cfg.join("antigravity-ssh-client");
    LEGACY_MIGRATION_DONE.get_or_init(|| {
        migrate_legacy_desktop_data(&old_dir, &new_dir);
    });
    new_dir
}

fn migrate_legacy_desktop_data(old_dir: &std::path::Path, new_dir: &std::path::Path) {
    if new_dir.join("profiles.json").exists() || !old_dir.join("profiles.json").exists() {
        return;
    }
    if fs::create_dir_all(new_dir).is_err() {
        return;
    }
    if let Ok(raw) = fs::read_to_string(old_dir.join("profiles.json")) {
        let updated = raw.replace("antigravity-ssh-client/keys/", "remote-shell/keys/");
        let _ = fs::write(new_dir.join("profiles.json"), updated);
    }
    let old_tabs = old_dir.join("saved_tabs.json");
    if old_tabs.exists() {
        let _ = fs::copy(&old_tabs, new_dir.join("saved_tabs.json"));
    }
    let old_keys = old_dir.join("keys");
    if old_keys.is_dir() {
        let new_keys = new_dir.join("keys");
        if fs::create_dir_all(&new_keys).is_ok() {
            if let Ok(entries) = fs::read_dir(&old_keys) {
                for entry in entries.flatten() {
                    let src = entry.path();
                    if src.is_file() {
                        if let Some(name) = src.file_name() {
                            let dst = new_keys.join(name);
                            if fs::copy(&src, &dst).is_ok() {
                                set_private_permissions(&dst);
                            }
                        }
                    }
                }
            }
        }
    }
    let old_vault = old_dir.join("vault.dat");
    if old_vault.exists() {
        if let Some(map) = load_vault_map_from(old_dir, b"urazov-ssh-vault-v1:") {
            save_vault_map_to(new_dir, b"remote-shell-vault-v1:", &map);
        }
    }
}
// === END: [2026-12-08] Каталог данных Remote Shell и однократная безопасная миграция с antigravity-ssh-client ===

// === START: [2026-11-27] Поддержка протоколов SSH/RDP и настроек RDP в Profile ===
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ProtocolKind {
    #[default]
    Ssh,
    Rdp,
}

// === START: [2026-11-30] Режим качества и масштабирования RDP (Low / Balanced / Ultra) ===
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RdpQuality {
    /// Экономный (до 2560px / ~4.1 Мпикс, отключены обои/анимации)
    Low,
    /// Баланс (по умолчанию: до 4096px / ~8.85 Мпикс — 4K и 34" 4096×1544 @ 125%)
    #[default]
    Balanced,
    /// Максимум / Нативный HiDPI (до 8192px / ~20.5 Мпикс — полный 5K/6K Retina)
    Ultra,
}

impl RdpQuality {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Low => "⚡ Эконом (до 2.5K)",
            Self::Balanced => "⚖ Баланс (до 4K, реком.)",
            Self::Ultra => "💎 Максимум (HiDPI до 8K)",
        }
    }

    pub fn short_label(&self) -> &'static str {
        match self {
            Self::Low => "⚡ 2.5K",
            Self::Balanced => "⚖ 4K",
            Self::Ultra => "💎 HiDPI",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Low => Self::Balanced,
            Self::Balanced => Self::Ultra,
            Self::Ultra => Self::Low,
        }
    }

    pub fn all() -> &'static [Self] {
        &[Self::Low, Self::Balanced, Self::Ultra]
    }
}
// === END: [2026-11-30] Режим качества и масштабирования RDP (Low / Balanced / Ultra) ===

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RdpSharedFolder {
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedCredential {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub domain: String,
    pub username: String,
}

pub fn vault_key_for_credential(id: &str) -> String {
    format!("cred|{id}")
}
// === END: [2026-11-27] Поддержка протоколов SSH/RDP и настроек RDP в Profile ===

// === START: [2026-12-01] Режим приватного SSH-ключа по умолчанию и варианты AuthType::Default ===
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DefaultSshKeyMode {
    #[default]
    System,
    KeyFile,
}

impl DefaultSshKeyMode {
    pub fn label(&self) -> &'static str {
        match self {
            Self::System => "Системное хранилище (ssh-agent / ~/.ssh)",
            Self::KeyFile => "Файл приватного ключа",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AuthType {
    Default,
    Password,
    KeyFile(String),
    Agent,
}
// === END: [2026-12-01] Режим приватного SSH-ключа по умолчанию и варианты AuthType::Default ===

// === START: [2026-12-19] Модель правил SSH-проброса портов (Local -L, Remote -R, Dynamic SOCKS5 -D) ===
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PortForwardKind {
    #[default]
    Local,
    Remote,
    Dynamic,
}

impl PortForwardKind {
    pub fn short_flag(self) -> &'static str {
        match self {
            PortForwardKind::Local => "-L",
            PortForwardKind::Remote => "-R",
            PortForwardKind::Dynamic => "-D",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            PortForwardKind::Local => "Local (-L)",
            PortForwardKind::Remote => "Remote (-R)",
            PortForwardKind::Dynamic => "SOCKS5 (-D)",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PortForwardRule {
    pub id: String,
    pub label: String,
    pub kind: PortForwardKind,
    pub bind_addr: String,
    pub bind_port: u16,
    pub target_host: String,
    pub target_port: u16,
    pub auto_start: bool,
}

impl Default for PortForwardRule {
    fn default() -> Self {
        Self {
            id: uuid_simple(),
            label: String::new(),
            kind: PortForwardKind::Local,
            bind_addr: "127.0.0.1".to_string(),
            bind_port: 8080,
            target_host: "127.0.0.1".to_string(),
            target_port: 80,
            auto_start: false,
        }
    }
}

impl PortForwardRule {
    pub fn summary(&self) -> String {
        match self.kind {
            PortForwardKind::Dynamic => {
                format!("-D {}:{} (SOCKS5)", self.bind_addr, self.bind_port)
            }
            PortForwardKind::Local | PortForwardKind::Remote => format!(
                "{} {}:{} -> {}:{}",
                self.kind.short_flag(),
                self.bind_addr,
                self.bind_port,
                self.target_host,
                self.target_port
            ),
        }
    }
}
// === END: [2026-12-19] Модель правил SSH-проброса портов (Local -L, Remote -R, Dynamic SOCKS5 -D) ===

// === START: [2026-12-19] Стандартные редактируемые пресеты SSH-проброса портов ===
pub fn default_port_forward_presets() -> Vec<PortForwardRule> {
    [
        ("preset-socks5-1080", "SOCKS5 :1080", PortForwardKind::Dynamic, 1080u16),
        ("preset-pg-5432", "Postgres :5432", PortForwardKind::Local, 5432),
        ("preset-mysql-3306", "MySQL :3306", PortForwardKind::Local, 3306),
        ("preset-redis-6379", "Redis :6379", PortForwardKind::Local, 6379),
        ("preset-http-8080", "HTTP :8080", PortForwardKind::Local, 8080),
        ("preset-rdp-3389", "RDP :3389", PortForwardKind::Local, 3389),
    ]
    .into_iter()
    .map(|(id, label, kind, port)| PortForwardRule {
        id: id.to_string(),
        label: label.to_string(),
        kind,
        bind_addr: "127.0.0.1".to_string(),
        bind_port: port,
        target_host: "127.0.0.1".to_string(),
        target_port: if kind == PortForwardKind::Dynamic { 0 } else { port },
        auto_start: false,
    })
    .collect()
}
// === END: [2026-12-19] Стандартные редактируемые пресеты SSH-проброса портов ===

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
// === START: [2026-11-27] Опция профиля hide_host_in_tab_title (скрывать Хост/IP в заголовке вкладки) ===
    /// Не показывать Хост / IP в названии вкладки, если оно отличается от Названия
    #[serde(default)]
    pub hide_host_in_tab_title: bool,
// === END: [2026-11-27] Опция профиля hide_host_in_tab_title (скрывать Хост/IP в заголовке вкладки) ===
// === START: [2026-11-27] Поля RDP-профиля (протокол, домен, авторазмер, буфер обмена, папки, внешний клиент) ===
    #[serde(default)]
    pub protocol: ProtocolKind,
    #[serde(default)]
    pub rdp_open_external: bool,
    #[serde(default)]
    pub rdp_domain: String,
    #[serde(default = "default_true")]
    pub rdp_auto_resize: bool,
    #[serde(default = "default_rdp_width")]
    pub rdp_width: u16,
    #[serde(default = "default_rdp_height")]
    pub rdp_height: u16,
    #[serde(default = "default_true")]
    pub rdp_clipboard: bool,
    #[serde(default)]
    pub rdp_shared_folders: Vec<RdpSharedFolder>,
    #[serde(default)]
    pub rdp_redirect_devices: bool,
    #[serde(default = "default_true")]
    pub rdp_ignore_cert: bool,
    #[serde(default)]
    pub rdp_credential_id: Option<String>,
// === START: [2026-11-27] Растягивание RDP-картинки на всё окно без чёрных полей ===
    #[serde(default)]
    pub rdp_stretch_to_fit: bool,
// === END: [2026-11-27] Растягивание RDP-картинки на всё окно без чёрных полей ===
// === START: [2026-11-30] Качество изображения RDP в Profile ===
    #[serde(default)]
    pub rdp_quality: RdpQuality,
// === END: [2026-11-30] Качество изображения RDP в Profile ===
// === START: [2026-12-15] Режим чёткого текста (без H.264 4:2:0) и логического масштаба 1x для Linux RDP ===
    #[serde(default)]
    pub rdp_sharp_text: bool,
    #[serde(default)]
    pub rdp_logical_scale: bool,
// === END: [2026-12-15] Режим чёткого текста (без H.264 4:2:0) и логического масштаба 1x для Linux RDP ===
// === END: [2026-11-27] Поля RDP-профиля (протокол, домен, авторазмер, буфер обмена, папки, внешний клиент) ===
// === START: [2026-12-08] Метка обновления профиля для умного слияния при синхронизации ===
    #[serde(default)]
    pub updated_at: i64,
// === END: [2026-12-08] Метка обновления профиля для умного слияния при синхронизации ===
// === START: [2026-12-18] Путь папки профиля для иерархического дерева ===
    #[serde(default)]
    pub folder_path: String,
// === END: [2026-12-18] Путь папки профиля для иерархического дерева ===
// === START: [2026-12-19] Список правил SSH-проброса портов профиля ===
    #[serde(default)]
    pub port_forwards: Vec<PortForwardRule>,
// === END: [2026-12-19] Список правил SSH-проброса портов профиля ===
    /// Пароль для текущей сессии (не сериализуется в открытый файл)
    #[serde(skip)]
    pub session_password: Option<String>,
}

fn default_rdp_width() -> u16 {
    1280
}

fn default_rdp_height() -> u16 {
    800
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            id: uuid_simple(),
            name: "Новое подключение".to_string(),
            host: "127.0.0.1".to_string(),
            port: 22,
            username: whoami(),
            auth_type: AuthType::Default,
            cisco_mode: false,
            paste_line_delay_ms: 0,
            term_type: "xterm-256color".to_string(),
            hide_host_in_tab_title: false,
            protocol: ProtocolKind::Ssh,
            rdp_open_external: false,
            rdp_domain: String::new(),
            rdp_auto_resize: true,
            rdp_width: 1280,
            rdp_height: 800,
            rdp_clipboard: true,
            rdp_shared_folders: Vec::new(),
            rdp_redirect_devices: false,
            rdp_ignore_cert: true,
            rdp_credential_id: None,
            rdp_stretch_to_fit: false,
// === START: [2026-11-30] Значение по умолчанию rdp_quality ===
            rdp_quality: RdpQuality::Balanced,
// === END: [2026-11-30] Значение по умолчанию rdp_quality ===
// === START: [2026-12-15] Значения по умолчанию rdp_sharp_text и rdp_logical_scale ===
            rdp_sharp_text: false,
            rdp_logical_scale: false,
// === END: [2026-12-15] Значения по умолчанию rdp_sharp_text и rdp_logical_scale ===
            updated_at: chrono::Local::now().timestamp(),
            folder_path: String::new(),
            port_forwards: Vec::new(),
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
            ..Default::default()
        }
    }

// === START: [2026-11-27] Конструктор профиля RDP ===
    pub fn new_rdp(name: &str, host: &str, username: &str) -> Self {
        Self {
            id: uuid_simple(),
            name: name.to_string(),
            host: host.to_string(),
            port: 3389,
            username: username.to_string(),
            auth_type: AuthType::Password,
            protocol: ProtocolKind::Rdp,
            ..Default::default()
        }
    }
// === END: [2026-11-27] Конструктор профиля RDP ===
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowState {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
// === START: [2026-12-04] Сохранение нативного полноэкранного режима (fullscreen) ===
    #[serde(default)]
    pub fullscreen: bool,
// === END: [2026-12-04] Сохранение нативного полноэкранного режима (fullscreen) ===
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            x: 120.0,
            y: 80.0,
            width: 1180.0,
            height: 760.0,
            maximized: false,
            fullscreen: false,
        }
    }
}

impl WindowState {
    /// Защита от открытия окна за пределами экрана / в невидимой зоне
    pub fn sanitized(&self) -> Self {
        let mut s = self.clone();
// === START: [2026-11-30] Поддержка мультимониторных координат (отрицательные x/y слева/сверху) и HiDPI экранов ===
        if !s.width.is_finite() || s.width < 500.0 || s.width > 8000.0 {
            s.width = 1180.0;
        }
        if !s.height.is_finite() || s.height < 350.0 || s.height > 5000.0 {
            s.height = 760.0;
        }
        if !s.x.is_finite() || s.x < -6000.0 || s.x > 8000.0 {
            s.x = 120.0;
        }
        if !s.y.is_finite() || s.y < -4000.0 || s.y > 5000.0 {
            s.y = 80.0;
        }
// === END: [2026-11-30] Поддержка мультимониторных координат (отрицательные x/y слева/сверху) и HiDPI экранов ===
        s
    }
}

// === START: [2026-11-27] Добавление тем оформления, масштаба UI и выбора шрифта в ProfileStore ===
// === START: [2026-11-30] Derive Default для TerminalTheme (clippy) ===
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TerminalTheme {
    #[default]
    PureBlack,
    DarkPro,
    Dracula,
    SolarizedDark,
    GruvboxDark,
}
// === END: [2026-11-30] Derive Default для TerminalTheme (clippy) ===

impl TerminalTheme {
    pub fn label(&self) -> &'static str {
        match self {
            Self::PureBlack => "Pure Black (Чёрный контрастный)",
            Self::DarkPro => "Termius Pro (Тёмный графит)",
            Self::Dracula => "Dracula",
            Self::SolarizedDark => "Solarized Dark",
            Self::GruvboxDark => "Gruvbox Dark",
        }
    }

    pub fn all() -> &'static [Self] {
        &[
            Self::PureBlack,
            Self::DarkPro,
            Self::Dracula,
            Self::SolarizedDark,
            Self::GruvboxDark,
        ]
    }
}

// === START: [2026-11-30] Режим отображения меток времени в терминале (TimestampMode) ===
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TimestampMode {
    Off,
    #[default]
    CommandsAndHover,
    AllLines,
}

impl TimestampMode {
    pub fn label(&self) -> &'static str {
        match self {
            Self::CommandsAndHover => "Команды + наведение",
            Self::AllLines => "Все строки",
            Self::Off => "Выключено",
        }
    }

    pub fn all() -> &'static [Self] {
        &[Self::CommandsAndHover, Self::AllLines, Self::Off]
    }
}
// === END: [2026-11-30] Режим отображения меток времени в терминале (TimestampMode) ===

// === START: [2026-12-08] Режим автодополнения команд и структура SavedHistoryLine с метками времени и цветами ===
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AutocompleteMode {
    #[default]
    PopupAndGhost,
    GhostOnly,
    Off,
}

impl AutocompleteMode {
    pub fn label(&self) -> &'static str {
        match self {
            Self::PopupAndGhost => "Список + Ghost-подсказка",
            Self::GhostOnly => "Только Ghost-подсказка (→)",
            Self::Off => "Выключено",
        }
    }

    pub fn all() -> &'static [Self] {
        &[Self::PopupAndGhost, Self::GhostOnly, Self::Off]
    }
}

fn is_false(v: &bool) -> bool {
    !*v
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedHistoryLine {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fmt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ts: Option<i64>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub cmd: bool,
}
// === END: [2026-12-08] Режим автодополнения команд и структура SavedHistoryLine с метками времени и цветами ===

// === START: [2026-11-27] Добавление SavedTab и настройки restore_tabs_on_startup ===
// === START: [2026-11-27] Сохранение split-панелей и их макета в SavedTab ===
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedPane {
    pub title: String,
    pub profile: Option<Profile>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history_lines: Vec<String>,
    #[serde(default)]
    pub history: Vec<SavedHistoryLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum SavedSplitNode {
    Leaf(usize),
    Split {
        horizontal: bool,
        ratio: f32,
        first: Box<SavedSplitNode>,
        second: Box<SavedSplitNode>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedTab {
    pub title: String,
    pub profile: Option<Profile>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history_lines: Vec<String>,
    #[serde(default)]
    pub history: Vec<SavedHistoryLine>,
    #[serde(default)]
    pub panes: Vec<SavedPane>,
    #[serde(default)]
    pub layout: Option<SavedSplitNode>,
    #[serde(default)]
    pub active_pane: usize,
}
// === END: [2026-11-27] Сохранение split-панелей и их макета в SavedTab ===

fn default_true() -> bool {
    true
}

// === START: [2026-12-04] Отдельное хранилище сохранённых вкладок и истории (saved_tabs.json) ===
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SavedTabsStore {
    #[serde(default)]
    pub saved_tabs: Vec<SavedTab>,
    #[serde(default)]
    pub saved_active_tab: usize,
}

impl SavedTabsStore {
    pub fn path() -> PathBuf {
        app_data_dir().join("saved_tabs.json")
    }

    pub fn load_with_legacy(store: &mut ProfileStore) -> Self {
        let legacy_tabs = std::mem::take(&mut store.saved_tabs);
        let legacy_active = store.saved_active_tab;
        store.saved_active_tab = 0;

        if let Ok(bytes) = fs::read(Self::path()) {
            if let Ok(parsed) = serde_json::from_slice::<Self>(&bytes) {
                return parsed;
            }
        }
        if !legacy_tabs.is_empty() {
            let migrated = Self {
                saved_tabs: legacy_tabs,
                saved_active_tab: legacy_active,
            };
            let _ = migrated.save();
            let _ = store.save();
            return migrated;
        }
        Self::default()
    }

    pub fn save(&self) -> Result<(), std::io::Error> {
        let path = Self::path();
        let json = serde_json::to_vec(self)?;
        write_private_file_atomic(&path, &json)
    }
}
// === END: [2026-12-04] Отдельное хранилище сохранённых вкладок и истории (saved_tabs.json) ===

// === START: [2026-12-13] Выбор локальной оболочки для Windows (PowerShell / cmd / pwsh) ===
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum WindowsLocalShell {
    #[default]
    PowerShell,
    Cmd,
    Pwsh,
}

impl WindowsLocalShell {
    pub fn all() -> &'static [WindowsLocalShell] {
        &[Self::PowerShell, Self::Cmd, Self::Pwsh]
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::PowerShell => "Windows PowerShell",
            Self::Cmd => "Командная строка (cmd.exe)",
            Self::Pwsh => "PowerShell 7 (pwsh)",
        }
    }

    pub fn short_title(&self) -> &'static str {
        match self {
            Self::PowerShell => "powershell",
            Self::Cmd => "cmd",
            Self::Pwsh => "pwsh",
        }
    }
}
// === END: [2026-12-13] Выбор локальной оболочки для Windows (PowerShell / cmd / pwsh) ===

// === START: [2026-12-18] Режим отображения SFTP (Две панели Far/TC или боковая панель) и последний локальный каталог ===
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SftpViewMode {
    #[default]
    DualPane,
    SideDrawer,
}

// === START: [2026-12-18] Общие настройки столбцов и сортировки SFTP (для одно- и двухпанельного режимов) ===
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SftpSortField {
    #[default]
    Name,
    Size,
    Modified,
    Permissions,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SftpColumnsConfig {
    pub show_size: bool,
    pub show_modified: bool,
    pub show_permissions: bool,
    pub sort_field: SftpSortField,
    pub sort_ascending: bool,
}

impl Default for SftpColumnsConfig {
    fn default() -> Self {
        Self {
            show_size: true,
            show_modified: true,
            show_permissions: false,
            sort_field: SftpSortField::Name,
            sort_ascending: true,
        }
    }
}
// === END: [2026-12-18] Общие настройки столбцов и сортировки SFTP (для одно- и двухпанельного режимов) ===
// === END: [2026-12-18] Режим отображения SFTP (Две панели Far/TC или боковая панель) и последний локальный каталог ===

// === START: [2026-12-18] Модель настраиваемых групп доп. клавиш Android (Termius-style) ===
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExtraKeyAction {
    ModifierCtrl,
    ModifierAlt,
    ModifierShift,
    ModifierSuper,
    VirtualKey(String),
    SendSequence(String),
    SpecialAction(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtraKeyButton {
    pub label: String,
    pub action: ExtraKeyAction,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtraKeyGroup {
    pub id: String,
    pub buttons: Vec<ExtraKeyButton>,
}

pub fn default_extra_key_groups() -> Vec<ExtraKeyGroup> {
    let vk = |label: &str, key: &str| ExtraKeyButton {
        label: label.to_string(),
        action: ExtraKeyAction::VirtualKey(key.to_string()),
    };
    let seq = |label: &str, s: &str| ExtraKeyButton {
        label: label.to_string(),
        action: ExtraKeyAction::SendSequence(s.to_string()),
    };
    let sp = |label: &str, act: &str| ExtraKeyButton {
        label: label.to_string(),
        action: ExtraKeyAction::SpecialAction(act.to_string()),
    };
    vec![
        ExtraKeyGroup {
            id: "g_ctrl_esc_ud".to_string(),
            buttons: vec![
                ExtraKeyButton { label: "ctrl".to_string(), action: ExtraKeyAction::ModifierCtrl },
                vk("esc", "Escape"),
                vk("↑", "ArrowUp"),
                vk("↓", "ArrowDown"),
            ],
        },
        ExtraKeyGroup {
            id: "g_actions".to_string(),
            buttons: vec![
                sp("✨", "autocomplete"),
                sp("📋", "paste"),
                sp("📁", "sftp"),
                sp("🔌", "quick_connect"),
            ],
        },
        ExtraKeyGroup {
            id: "g_mods".to_string(),
            buttons: vec![
                seq("shift+tab", "\x1b[Z"),
                vk("tab", "Tab"),
                ExtraKeyButton { label: "alt".to_string(), action: ExtraKeyAction::ModifierAlt },
                ExtraKeyButton { label: "⌘".to_string(), action: ExtraKeyAction::ModifierSuper },
            ],
        },
        ExtraKeyGroup {
            id: "g_tmux_split".to_string(),
            buttons: vec![
                seq("ctrl+B, %", "\x02%"),
                seq("ctrl+B, \"", "\x02\""),
            ],
        },
        ExtraKeyGroup {
            id: "g_tmux_nav".to_string(),
            buttons: vec![
                seq("ctrl+B, O", "\x02o"),
                seq("ctrl+B, X", "\x02x"),
            ],
        },
        ExtraKeyGroup {
            id: "g_arrows".to_string(),
            buttons: vec![
                vk("←", "ArrowLeft"),
                vk("↑", "ArrowUp"),
                vk("↓", "ArrowDown"),
                vk("→", "ArrowRight"),
            ],
        },
        ExtraKeyGroup {
            id: "g_nav".to_string(),
            buttons: vec![
                vk("home", "Home"),
                vk("pgUp", "PageUp"),
                vk("pgDn", "PageDown"),
                vk("end", "End"),
            ],
        },
        ExtraKeyGroup {
            id: "g_symbols_1".to_string(),
            buttons: vec![
                seq("/", "/"),
                seq("|", "|"),
                seq("-", "-"),
                seq("~", "~"),
            ],
        },
        ExtraKeyGroup {
            id: "g_symbols_2".to_string(),
            buttons: vec![
                seq(":", ":"),
                seq(";", ";"),
                seq("$", "$"),
                seq("*", "*"),
            ],
        },
    ]
}
// === END: [2026-12-18] Модель настраиваемых групп доп. клавиш Android (Termius-style) ===

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileStore {
    pub profiles: Vec<Profile>,
    #[serde(default)]
    pub saved_credentials: Vec<SavedCredential>,
    #[serde(default)]
    pub default_rdp_credential_id: Option<String>,
    #[serde(default)]
    pub recent_hosts: Vec<String>,
    #[serde(default = "default_font_size")]
    pub font_size: f32,
    #[serde(default = "default_ui_font_size")]
    pub ui_font_size: f32,
    #[serde(default = "default_ui_scale")]
    pub ui_scale: f32,
    #[serde(default = "default_font_family")]
    pub font_family: String,
    #[serde(default)]
    pub theme: TerminalTheme,
    #[serde(default = "whoami")]
    pub default_username: String,
    #[serde(default)]
    pub window_state: WindowState,
// === START: [2026-11-27] Настройки уведомлений (длительность, пауза, исключения промпта, ключевые слова ошибок) ===
    #[serde(default = "default_true")]
    pub restore_tabs_on_startup: bool,
    #[serde(default = "default_notify_output_lines")]
    pub notify_output_lines: usize,
    #[serde(default = "default_notify_min_secs")]
    pub notify_min_duration_secs: u64,
    #[serde(default = "default_notify_idle_ms")]
    pub notify_idle_ms: u64,
    #[serde(default = "default_notify_prompt_exclude")]
    pub notify_prompt_exclude: String,
    #[serde(default = "default_notify_error_keywords")]
    pub notify_error_keywords: String,
    #[serde(default = "default_true")]
    pub highlight_terminal_syntax: bool,
    #[serde(default)]
    pub highlight_settings: HighlightSettings,
    #[serde(default)]
    pub hotkeys: HotkeySettings,
    #[serde(default = "default_scrollback_lines")]
    pub scrollback_lines: usize,
// === START: [2026-11-30] Поле timestamp_mode в ProfileStore ===
    #[serde(default)]
    pub timestamp_mode: TimestampMode,
// === END: [2026-11-30] Поле timestamp_mode в ProfileStore ===
// === START: [2026-11-30] Настройки SSH Keepalive и авто-реконнекта при обрыве (сон/VPN) ===
    #[serde(default = "default_ssh_keepalive_secs")]
    pub ssh_keepalive_secs: u32,
    #[serde(default = "default_true")]
    pub ssh_auto_reconnect: bool,
// === END: [2026-11-30] Настройки SSH Keepalive и авто-реконнекта при обрыве (сон/VPN) ===
// === START: [2026-12-01] Настройка скрытия системного статус-бара на Android ===
    #[serde(default = "default_true")]
    pub android_hide_status_bar: bool,
// === END: [2026-12-01] Настройка скрытия системного статус-бара на Android ===
// === START: [2026-12-01] Глобальный SSH-ключ по умолчанию (режим и путь к файлу) ===
    #[serde(default)]
    pub default_ssh_key_mode: DefaultSshKeyMode,
    #[serde(default)]
    pub default_ssh_key_path: String,
// === END: [2026-12-01] Глобальный SSH-ключ по умолчанию (режим и путь к файлу) ===
// === START: [2026-12-08] Поля автодополнения, синхронизации и удалённых профилей в ProfileStore ===
    #[serde(default)]
    pub autocomplete_mode: AutocompleteMode,
    #[serde(default)]
    pub deleted_profiles: HashMap<String, i64>,
    #[serde(default)]
    pub sync_config: crate::sync::SyncConfig,
// === END: [2026-12-08] Поля автодополнения, синхронизации и удалённых профилей в ProfileStore ===
// === START: [2026-12-13] Поле windows_local_shell в ProfileStore ===
    #[serde(default)]
    pub windows_local_shell: WindowsLocalShell,
// === END: [2026-12-13] Поле windows_local_shell в ProfileStore ===
// === START: [2026-12-04] Вынос сохранённых вкладок в saved_tabs.json (обратная совместимость с profiles.json) ===
    #[serde(default, skip_serializing)]
    pub saved_tabs: Vec<SavedTab>,
    #[serde(default, skip_serializing)]
    pub saved_active_tab: usize,
// === END: [2026-12-04] Вынос сохранённых вкладок в saved_tabs.json (обратная совместимость с profiles.json) ===
// === START: [2026-12-18] Настройки панели доп. клавиш Android ===
    #[serde(default = "default_extra_key_groups")]
    pub extra_key_groups: Vec<ExtraKeyGroup>,
    #[serde(default)]
    pub android_always_show_extra_keys: bool,
// === END: [2026-12-18] Настройки панели доп. клавиш Android ===
// === START: [2026-12-18] Иерархия папок и левая боковая панель профилей (mRemoteNG) ===
    #[serde(default)]
    pub profile_folders: Vec<String>,
    #[serde(default)]
    pub profiles_sidebar_open: bool,
    #[serde(default = "default_profiles_sidebar_width")]
    pub profiles_sidebar_width: f32,
    #[serde(default)]
    pub collapsed_profile_folders: Vec<String>,
// === END: [2026-12-18] Иерархия папок и левая боковая панель профилей (mRemoteNG) ===
// === START: [2026-12-18] Настройки режима SFTP и последнего локального каталога ===
    #[serde(default)]
    pub sftp_view_mode: SftpViewMode,
    #[serde(default)]
    pub last_local_file_dir: String,
    #[serde(default)]
    pub sftp_columns: SftpColumnsConfig,
// === END: [2026-12-18] Настройки режима SFTP и последнего локального каталога ===
// === START: [2026-12-19] Редактируемые пресеты SSH-пробросов портов в ProfileStore ===
    #[serde(default = "default_port_forward_presets")]
    pub port_forward_presets: Vec<PortForwardRule>,
// === END: [2026-12-19] Редактируемые пресеты SSH-пробросов портов в ProfileStore ===
}

fn default_profiles_sidebar_width() -> f32 {
    250.0
}

// === START: [2026-11-27] Подробные настройки семантической подсветки (HighlightSettings) ===
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct HighlightSettings {
    pub enabled: bool,
    pub ipv4_enabled: bool,
    pub ipv4_color: [u8; 3],
    pub ipv6_enabled: bool,
    pub ipv6_color: [u8; 3],
    pub mac_enabled: bool,
    pub mac_color: [u8; 3],
    pub url_enabled: bool,
    pub url_color: [u8; 3],
    pub time_enabled: bool,
    pub time_color: [u8; 3],
    pub paths_flags_enabled: bool,
    pub paths_flags_color: [u8; 3],
    pub numbers_units_enabled: bool,
    pub numbers_units_color: [u8; 3],
    pub errors_enabled: bool,
    pub errors_color: [u8; 3],
    pub errors_keywords: String,
    pub warnings_enabled: bool,
    pub warnings_color: [u8; 3],
    pub warnings_keywords: String,
    pub ok_enabled: bool,
    pub ok_color: [u8; 3],
    pub ok_keywords: String,
}

impl Default for HighlightSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            ipv4_enabled: true,
            ipv4_color: [56, 189, 248],
            ipv6_enabled: true,
            ipv6_color: [167, 139, 250],
            mac_enabled: true,
            mac_color: [244, 114, 182],
            url_enabled: true,
            url_color: [96, 165, 250],
            time_enabled: true,
            time_color: [216, 180, 120],
            paths_flags_enabled: true,
            paths_flags_color: [148, 163, 184],
            numbers_units_enabled: true,
            numbers_units_color: [45, 212, 191],
            errors_enabled: true,
            errors_color: [248, 113, 113],
            errors_keywords: "NO SPACE LEFT,100% PACKET LOSS,ERROR,ERR,FAILED,FAIL,FATAL,CRITICAL,PANIC,DENIED,REFUSED,UNREACHABLE,TIMEOUT,DOWN,LOST".to_string(),
            warnings_enabled: true,
            warnings_color: [251, 191, 36],
            warnings_keywords: "WARNING,WARN,RETRY,DEPRECATED,EXPIRED,UNKNOWN".to_string(),
            ok_enabled: true,
            ok_color: [74, 222, 128],
            ok_keywords: "0% PACKET LOSS,OK,UP,ACTIVE,RUNNING,CONNECTED,ESTABLISHED,SUCCESS,PASSED".to_string(),
        }
    }
}
// === END: [2026-11-27] Подробные настройки семантической подсветки (HighlightSettings) ===

// === START: [2026-11-27] Настраиваемые горячие клавиши (HotkeyBinding, HotkeySettings) ===
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyBinding {
    pub cmd: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: String,
}

impl Default for HotkeyBinding {
    fn default() -> Self {
        Self {
            cmd: true,
            shift: false,
            alt: false,
            key: String::new(),
        }
    }
}

// === START: [2026-12-01] Выбор основного модификатора горячих клавиш (Command / Ctrl / Alt) ===
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum PrimaryHotkeyModifier {
    Command,
    Ctrl,
    Alt,
}

// === START: [2026-12-14] По умолчанию Command на macOS, Ctrl на Android, Alt на Windows/Linux; скрытие Command на Windows/Linux ===
impl Default for PrimaryHotkeyModifier {
    fn default() -> Self {
        if cfg!(target_os = "macos") {
            Self::Command
        } else if cfg!(target_os = "android") {
            Self::Ctrl
        } else {
            Self::Alt
        }
    }
}

impl PrimaryHotkeyModifier {
    pub fn all() -> &'static [Self] {
        #[cfg(any(target_os = "macos", target_os = "android"))]
        {
            &[Self::Command, Self::Ctrl, Self::Alt]
        }
        #[cfg(not(any(target_os = "macos", target_os = "android")))]
        {
            &[Self::Alt, Self::Ctrl]
        }
    }
// === END: [2026-12-14] По умолчанию Command на macOS, Ctrl на Android, Alt на Windows/Linux; скрытие Command на Windows/Linux ===

    pub fn label(self) -> &'static str {
        match self {
            Self::Command => "⌘ Command",
            Self::Ctrl => "Ctrl",
            Self::Alt => "Alt",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Command => "Cmd",
            Self::Ctrl => "Ctrl",
            Self::Alt => "Alt",
        }
    }
}

// === START: [2026-12-01] Модификатор клавиш F1-F12 на Android (Правый Ctrl / ⌘ Command / Alt / Ctrl+Alt) ===
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum AndroidFKeyModifier {
    #[default]
    RightCtrl,
    Command,
    #[serde(alias = "RightAlt", alias = "AnyAlt")]
    Alt,
    CtrlAlt,
}

impl AndroidFKeyModifier {
    pub fn all() -> &'static [Self] {
        &[Self::RightCtrl, Self::Command, Self::Alt, Self::CtrlAlt]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Command => "⌘ Command",
            Self::Alt => "Alt",
            Self::CtrlAlt => "Ctrl + Alt",
            Self::RightCtrl => "Правый Ctrl",
        }
    }
}
// === END: [2026-12-01] Модификатор клавиш F1-F12 на Android (⌘ Command / Alt / Ctrl+Alt / Правый Ctrl) ===
// === END: [2026-12-01] Выбор основного модификатора горячих клавиш (Command / Ctrl / Alt) ===

impl HotkeyBinding {
    pub fn new(cmd: bool, shift: bool, alt: bool, key: &str) -> Self {
        Self {
            cmd,
            shift,
            alt,
            key: key.to_string(),
        }
    }

// === START: [2026-12-01] Форматирование подписи хоткея с учётом выбранного основного модификатора ===
    pub fn display_label_for(&self, primary: PrimaryHotkeyModifier) -> String {
        let mut parts = Vec::new();
        if self.cmd {
            parts.push(primary.short_label());
        }
        if self.alt {
            if primary == PrimaryHotkeyModifier::Alt {
                parts.push("Ctrl");
            } else {
                parts.push(if cfg!(target_os = "macos") { "Opt" } else { "Alt" });
            }
        }
        if self.shift {
            parts.push("Shift");
        }
        if !self.key.is_empty() {
            parts.push(&self.key);
        }
        parts.join("+")
    }

    pub fn display_label(&self) -> String {
        self.display_label_for(PrimaryHotkeyModifier::default())
    }
// === END: [2026-12-01] Форматирование подписи хоткея с учётом выбранного основного модификатора ===
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeySettings {
// === START: [2026-12-01] Поле primary_modifier и android_fkey_modifier в HotkeySettings ===
    #[serde(default)]
    pub primary_modifier: PrimaryHotkeyModifier,
    #[serde(default)]
    pub android_fkey_modifier: AndroidFKeyModifier,
// === END: [2026-12-01] Поле primary_modifier и android_fkey_modifier в HotkeySettings ===
    pub new_local_tab: HotkeyBinding,
    pub quick_connect: HotkeyBinding,
    pub split_right: HotkeyBinding,
    pub split_down: HotkeyBinding,
    pub next_pane: HotkeyBinding,
    pub prev_pane: HotkeyBinding,
    pub close_pane_or_tab: HotkeyBinding,
    pub copy_selection: HotkeyBinding,
    pub move_tab_left: HotkeyBinding,
    pub move_tab_right: HotkeyBinding,
    pub font_increase: HotkeyBinding,
    pub font_decrease: HotkeyBinding,
    pub reconnect_pane: HotkeyBinding,
    pub toggle_broadcast: HotkeyBinding,
    #[serde(default = "default_rdp_fullscreen")]
    pub rdp_fullscreen: HotkeyBinding,
    // === START: [2026-12-14] Флаг однократной миграции дефолта Alt на Windows/Linux ===
    #[serde(default)]
    pub desktop_alt_default_migrated: bool,
    // === END: [2026-12-14] Флаг однократной миграции дефолта Alt на Windows/Linux ===
// === START: [2026-12-18] Горячая клавиша боковой панели профилей ===
    #[serde(default = "default_hk_profiles_panel")]
    pub toggle_profiles_panel: HotkeyBinding,
    #[serde(default)]
    pub profiles_hotkey_shift_e_migrated: bool,
// === END: [2026-12-18] Горячая клавиша боковой панели профилей ===
}

fn default_hk_profiles_panel() -> HotkeyBinding {
    HotkeyBinding::new(true, true, false, "E")
}

impl HotkeySettings {
    pub const ALL_IDS: [(&'static str, &'static str); 16] = [
        ("new_local_tab", "Новая локальная вкладка"),
        ("quick_connect", "Быстрое подключение"),
        ("toggle_profiles_panel", "Боковая панель профилей"),
        ("split_right", "Разделить панель вправо"),
        ("split_down", "Разделить панель вниз"),
        ("next_pane", "Следующая панель"),
        ("prev_pane", "Предыдущая панель"),
        ("close_pane_or_tab", "Закрыть панель / вкладку"),
        ("copy_selection", "Копировать выделение"),
        ("move_tab_left", "Сдвинуть вкладку влево"),
        ("move_tab_right", "Сдвинуть вкладку вправо"),
        ("font_increase", "Увеличить шрифт"),
        ("font_decrease", "Уменьшить шрифт"),
        ("reconnect_pane", "Переподключить активное окно"),
        ("toggle_broadcast", "Вкл/Выкл Broadcast (Во все)"),
        ("rdp_fullscreen", "RDP: во весь экран / оконный"),
    ];

    pub fn get(&self, id: &str) -> Option<&HotkeyBinding> {
        match id {
            "new_local_tab" => Some(&self.new_local_tab),
            "quick_connect" => Some(&self.quick_connect),
            "toggle_profiles_panel" => Some(&self.toggle_profiles_panel),
            "split_right" => Some(&self.split_right),
            "split_down" => Some(&self.split_down),
            "next_pane" => Some(&self.next_pane),
            "prev_pane" => Some(&self.prev_pane),
            "close_pane_or_tab" => Some(&self.close_pane_or_tab),
            "copy_selection" => Some(&self.copy_selection),
            "move_tab_left" => Some(&self.move_tab_left),
            "move_tab_right" => Some(&self.move_tab_right),
            "font_increase" => Some(&self.font_increase),
            "font_decrease" => Some(&self.font_decrease),
            "reconnect_pane" => Some(&self.reconnect_pane),
            "toggle_broadcast" => Some(&self.toggle_broadcast),
            "rdp_fullscreen" => Some(&self.rdp_fullscreen),
            _ => None,
        }
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut HotkeyBinding> {
        match id {
            "new_local_tab" => Some(&mut self.new_local_tab),
            "quick_connect" => Some(&mut self.quick_connect),
            "toggle_profiles_panel" => Some(&mut self.toggle_profiles_panel),
            "split_right" => Some(&mut self.split_right),
            "split_down" => Some(&mut self.split_down),
            "next_pane" => Some(&mut self.next_pane),
            "prev_pane" => Some(&mut self.prev_pane),
            "close_pane_or_tab" => Some(&mut self.close_pane_or_tab),
            "copy_selection" => Some(&mut self.copy_selection),
            "move_tab_left" => Some(&mut self.move_tab_left),
            "move_tab_right" => Some(&mut self.move_tab_right),
            "font_increase" => Some(&mut self.font_increase),
            "font_decrease" => Some(&mut self.font_decrease),
            "reconnect_pane" => Some(&mut self.reconnect_pane),
            "toggle_broadcast" => Some(&mut self.toggle_broadcast),
            "rdp_fullscreen" => Some(&mut self.rdp_fullscreen),
            _ => None,
        }
    }
}

fn default_rdp_fullscreen() -> HotkeyBinding {
    HotkeyBinding::new(true, true, false, "F")
}

impl Default for HotkeySettings {
    fn default() -> Self {
        Self {
            primary_modifier: PrimaryHotkeyModifier::default(),
            android_fkey_modifier: AndroidFKeyModifier::default(),
            new_local_tab: HotkeyBinding::new(true, false, false, "T"),
            quick_connect: HotkeyBinding::new(true, false, false, "E"),
            split_right: HotkeyBinding::new(true, false, false, "D"),
            split_down: HotkeyBinding::new(true, true, false, "D"),
            next_pane: HotkeyBinding::new(true, false, false, "]"),
            prev_pane: HotkeyBinding::new(true, false, false, "["),
            close_pane_or_tab: HotkeyBinding::new(true, false, false, "W"),
            copy_selection: HotkeyBinding::new(true, false, false, "C"),
            move_tab_left: HotkeyBinding::new(true, true, false, "Left"),
            move_tab_right: HotkeyBinding::new(true, true, false, "Right"),
            font_increase: HotkeyBinding::new(true, false, false, "="),
            font_decrease: HotkeyBinding::new(true, false, false, "-"),
            reconnect_pane: HotkeyBinding::new(true, false, false, "R"),
            toggle_broadcast: HotkeyBinding::new(true, true, false, "B"),
            rdp_fullscreen: default_rdp_fullscreen(),
            desktop_alt_default_migrated: true,
            toggle_profiles_panel: default_hk_profiles_panel(),
            profiles_hotkey_shift_e_migrated: true,
        }
    }
}
// === END: [2026-11-27] Настраиваемые горячие клавиши (HotkeyBinding, HotkeySettings) ===

pub struct NotifyConfig<'a> {
    pub output_lines: usize,
    pub min_duration_secs: u64,
    pub idle_ms: u64,
    pub prompt_exclude: &'a str,
    pub error_keywords: &'a str,
}

fn default_notify_output_lines() -> usize {
    2
}

fn default_scrollback_lines() -> usize {
    2000
}

fn default_notify_min_secs() -> u64 {
    3
}

fn default_notify_idle_ms() -> u64 {
    2200
}

fn default_notify_prompt_exclude() -> String {
    "->,=>,>>".to_string()
}

fn default_notify_error_keywords() -> String {
    "ERROR:,FAILED,No space left,fatal:,command not found,Permission denied".to_string()
}
// === END: [2026-11-27] Настройки уведомлений (длительность, пауза, исключения промпта, ключевые слова ошибок) ===

fn default_font_size() -> f32 {
    15.0
}

fn default_ui_font_size() -> f32 {
    15.0
}

fn default_ui_scale() -> f32 {
    1.0
}

fn default_font_family() -> String {
    "Menlo".to_string()
}

// === START: [2026-11-30] Дефолтный интервал SSH Keepalive (15 сек) ===
fn default_ssh_keepalive_secs() -> u32 {
    15
}
// === END: [2026-11-30] Дефолтный интервал SSH Keepalive (15 сек) ===

impl Default for ProfileStore {
    fn default() -> Self {
        Self {
            profiles: Vec::new(),
            saved_credentials: Vec::new(),
            default_rdp_credential_id: None,
            recent_hosts: Vec::new(),
            font_size: default_font_size(),
            ui_font_size: default_ui_font_size(),
            ui_scale: default_ui_scale(),
            font_family: default_font_family(),
            theme: TerminalTheme::PureBlack,
            default_username: whoami(),
            window_state: WindowState::default(),
            restore_tabs_on_startup: true,
            notify_output_lines: default_notify_output_lines(),
            notify_min_duration_secs: default_notify_min_secs(),
            notify_idle_ms: default_notify_idle_ms(),
            notify_prompt_exclude: default_notify_prompt_exclude(),
            notify_error_keywords: default_notify_error_keywords(),
            highlight_terminal_syntax: true,
            highlight_settings: HighlightSettings::default(),
            hotkeys: HotkeySettings::default(),
            scrollback_lines: default_scrollback_lines(),
            extra_key_groups: default_extra_key_groups(),
            android_always_show_extra_keys: false,
            profile_folders: Vec::new(),
            profiles_sidebar_open: false,
            profiles_sidebar_width: default_profiles_sidebar_width(),
            collapsed_profile_folders: Vec::new(),
            sftp_view_mode: SftpViewMode::default(),
            last_local_file_dir: String::new(),
            sftp_columns: SftpColumnsConfig::default(),
// === START: [2026-12-19] Инициализация пресетов SSH-пробросов в ProfileStore ===
            port_forward_presets: default_port_forward_presets(),
// === END: [2026-12-19] Инициализация пресетов SSH-пробросов в ProfileStore ===
// === START: [2026-11-30] Значение по умолчанию timestamp_mode в ProfileStore ===
            timestamp_mode: TimestampMode::default(),
// === END: [2026-11-30] Значение по умолчанию timestamp_mode в ProfileStore ===
// === START: [2026-11-30] Значения по умолчанию ssh_keepalive_secs и ssh_auto_reconnect ===
            ssh_keepalive_secs: default_ssh_keepalive_secs(),
            ssh_auto_reconnect: true,
// === END: [2026-11-30] Значения по умолчанию ssh_keepalive_secs и ssh_auto_reconnect ===
// === START: [2026-12-01] Значение по умолчанию android_hide_status_bar ===
            android_hide_status_bar: true,
// === END: [2026-12-01] Значение по умолчанию android_hide_status_bar ===
// === START: [2026-12-01] Значения по умолчанию default_ssh_key_mode и default_ssh_key_path ===
            default_ssh_key_mode: DefaultSshKeyMode::System,
            default_ssh_key_path: String::new(),
// === END: [2026-12-01] Значения по умолчанию default_ssh_key_mode и default_ssh_key_path ===
            autocomplete_mode: AutocompleteMode::default(),
            deleted_profiles: HashMap::new(),
            sync_config: crate::sync::SyncConfig::default(),
            windows_local_shell: WindowsLocalShell::default(),
            saved_tabs: Vec::new(),
            saved_active_tab: 0,
        }
    }
}
// === END: [2026-11-27] Добавление SavedTab и настройки restore_tabs_on_startup ===
// === END: [2026-11-27] Добавление тем оформления, масштаба UI и выбора шрифта в ProfileStore ===

impl ProfileStore {
    pub fn notify_config(&self) -> NotifyConfig<'_> {
        NotifyConfig {
            output_lines: self.notify_output_lines,
            min_duration_secs: self.notify_min_duration_secs,
            idle_ms: self.notify_idle_ms,
            prompt_exclude: &self.notify_prompt_exclude,
            error_keywords: &self.notify_error_keywords,
        }
    }

    pub fn config_path() -> PathBuf {
        app_data_dir().join("profiles.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        let file_existed = path.exists();
        if file_existed {
            match fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|content| serde_json::from_str::<Self>(&content).map_err(|e| e.to_string()))
            {
                Ok(mut store) => {
                    if store.default_username.trim().is_empty() {
                        store.default_username = whoami();
                    }
                    if !store.font_size.is_finite() || !(8.0..=48.0).contains(&store.font_size) {
                        store.font_size = default_font_size();
                    }
                    if !store.ui_scale.is_finite() || !(0.7..=2.5).contains(&store.ui_scale) {
                        store.ui_scale = default_ui_scale();
                    }
                    if !store.ui_font_size.is_finite() || !(10.0..=28.0).contains(&store.ui_font_size) {
                        store.ui_font_size = default_ui_font_size();
                    }
                    if !store.profiles_sidebar_width.is_finite()
                        || !(140.0..=600.0).contains(&store.profiles_sidebar_width)
                    {
                        store.profiles_sidebar_width = default_profiles_sidebar_width();
                    }
                    if store.extra_key_groups.is_empty() {
                        store.extra_key_groups = default_extra_key_groups();
                    }
                    if store.notify_output_lines > 10 {
                        store.notify_output_lines = default_notify_output_lines();
                    }
                    if store.notify_min_duration_secs == 0 || store.notify_min_duration_secs > 120 {
                        store.notify_min_duration_secs = default_notify_min_secs();
                    }
                    if store.notify_idle_ms < 300 || store.notify_idle_ms > 30000 {
                        store.notify_idle_ms = default_notify_idle_ms();
                    }
                    if store.scrollback_lines < 200 || store.scrollback_lines > 10000 {
                        store.scrollback_lines = default_scrollback_lines();
                    }
                    store.window_state = store.window_state.sanitized();
                    #[cfg(not(any(target_os = "macos", target_os = "android")))]
                    if !store.hotkeys.desktop_alt_default_migrated
                        || store.hotkeys.primary_modifier == PrimaryHotkeyModifier::Command
                    {
                        store.hotkeys.primary_modifier = PrimaryHotkeyModifier::Alt;
                        store.hotkeys.desktop_alt_default_migrated = true;
                        let _ = store.save();
                    }
                    if !store.hotkeys.profiles_hotkey_shift_e_migrated {
                        if store.hotkeys.toggle_profiles_panel == HotkeyBinding::new(true, false, false, "B") {
                            store.hotkeys.toggle_profiles_panel = HotkeyBinding::new(true, true, false, "E");
                        }
                        store.hotkeys.profiles_hotkey_shift_e_migrated = true;
                    }
                    return store;
                }
                Err(_) => {
                    backup_corrupt_file(&path);
                }
            }
        }

        let default_cisco = Profile::new_cisco("Cisco ASA (Пример)", "192.168.1.1", "admin");
        let store = Self {
            profiles: vec![default_cisco],
            recent_hosts: vec!["192.168.1.1".to_string()],
            font_size: default_font_size(),
            ui_font_size: default_ui_font_size(),
            ui_scale: default_ui_scale(),
// === START: [2026-11-27] Обновление ProfileStore::load для restore_tabs_on_startup ===
            font_family: default_font_family(),
            theme: TerminalTheme::PureBlack,
            default_username: whoami(),
            window_state: WindowState::default(),
            restore_tabs_on_startup: true,
            notify_output_lines: default_notify_output_lines(),
            notify_min_duration_secs: default_notify_min_secs(),
            notify_idle_ms: default_notify_idle_ms(),
            notify_prompt_exclude: default_notify_prompt_exclude(),
            notify_error_keywords: default_notify_error_keywords(),
            highlight_terminal_syntax: true,
            highlight_settings: HighlightSettings::default(),
            hotkeys: HotkeySettings::default(),
            scrollback_lines: default_scrollback_lines(),
            extra_key_groups: default_extra_key_groups(),
            android_always_show_extra_keys: false,
            profile_folders: Vec::new(),
            profiles_sidebar_open: false,
            profiles_sidebar_width: default_profiles_sidebar_width(),
            collapsed_profile_folders: Vec::new(),
            sftp_view_mode: SftpViewMode::default(),
            last_local_file_dir: String::new(),
            sftp_columns: SftpColumnsConfig::default(),
// === START: [2026-12-19] Инициализация пресетов SSH-пробросов в ProfileStore ===
            port_forward_presets: default_port_forward_presets(),
// === END: [2026-12-19] Инициализация пресетов SSH-пробросов в ProfileStore ===
// === START: [2026-11-30] Значение по умолчанию timestamp_mode в ProfileStore ===
            timestamp_mode: TimestampMode::default(),
// === END: [2026-11-30] Значение по умолчанию timestamp_mode в ProfileStore ===
// === START: [2026-11-30] Значения по умолчанию ssh_keepalive_secs и ssh_auto_reconnect ===
            ssh_keepalive_secs: default_ssh_keepalive_secs(),
            ssh_auto_reconnect: true,
// === END: [2026-11-30] Значения по умолчанию ssh_keepalive_secs и ssh_auto_reconnect ===
// === START: [2026-12-01] Значение по умолчанию android_hide_status_bar ===
            android_hide_status_bar: true,
// === END: [2026-12-01] Значение по умолчанию android_hide_status_bar ===
// === START: [2026-12-01] Значения по умолчанию default_ssh_key_mode и default_ssh_key_path ===
            default_ssh_key_mode: DefaultSshKeyMode::System,
            default_ssh_key_path: String::new(),
// === END: [2026-12-01] Значения по умолчанию default_ssh_key_mode и default_ssh_key_path ===
            autocomplete_mode: AutocompleteMode::default(),
            deleted_profiles: HashMap::new(),
            sync_config: crate::sync::SyncConfig::default(),
            windows_local_shell: WindowsLocalShell::default(),
            saved_tabs: Vec::new(),
            saved_active_tab: 0,
            saved_credentials: Vec::new(),
            default_rdp_credential_id: None,
        };
// === END: [2026-11-27] Обновление ProfileStore::load для restore_tabs_on_startup ===
// === END: [2026-11-27] Обновление ProfileStore::load для ui_font_size ===
// === END: [2026-11-27] Обновление инициализации полей ProfileStore::load ===
        if !file_existed {
            let _ = store.save();
        }
        store
    }

    pub fn save(&self) -> Result<(), std::io::Error> {
        let path = Self::config_path();
        let json = serde_json::to_string_pretty(self)?;
        write_private_file_atomic(&path, json.as_bytes())
    }

    pub fn find_by_host_or_name(&self, query: &str) -> Option<Profile> {
        let q = query.trim().to_lowercase();
        self.profiles
            .iter()
            .find(|p| p.name.to_lowercase() == q || p.host.to_lowercase() == q)
            .cloned()
    }

// === START: [2026-12-08] Обновление updated_at и deleted_profiles в upsert_profile / delete_profile ===
    pub fn upsert_profile(&mut self, mut profile: Profile) {
        profile.updated_at = chrono::Local::now().timestamp();
        profile.folder_path = normalize_folder_path(&profile.folder_path);
        if !profile.folder_path.is_empty() && !self.profile_folders.contains(&profile.folder_path) {
            self.profile_folders.push(profile.folder_path.clone());
        }
        self.deleted_profiles.remove(&profile.id);
        if let Some(existing) = self.profiles.iter_mut().find(|p| p.id == profile.id) {
            *existing = profile;
        } else {
            self.profiles.push(profile);
        }
        let _ = self.save();
    }

    pub fn cleanup_orphan_vault_key(&self, old_vkey: &str) {
        if old_vkey.is_empty() {
            return;
        }
        let still_used = self
            .profiles
            .iter()
            .any(|p| vault_key_for_profile(p) == old_vkey);
        if !still_used {
            delete_vault_password(old_vkey);
        }
    }

    pub fn delete_profile(&mut self, id: &str) {
        let removed_keys: Vec<String> = self
            .profiles
            .iter()
            .filter(|p| p.id == id)
            .map(vault_key_for_profile)
            .collect();
        self.profiles.retain(|p| p.id != id);
        for key in removed_keys {
            self.cleanup_orphan_vault_key(&key);
        }
        self.deleted_profiles
            .insert(id.to_string(), chrono::Local::now().timestamp());
        let _ = self.save();
    }
// === END: [2026-12-08] Обновление updated_at и deleted_profiles в upsert_profile / delete_profile ===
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
                break;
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
// === START: [2026-11-30] Использование strip_prefix для ~/ в resolve_from_ssh_config (clippy) ===
                    let expanded = if let Some(stripped) = val.strip_prefix("~/") {
                        home.join(stripped).to_string_lossy().to_string()
                    } else {
                        val
                    };
// === END: [2026-11-30] Использование strip_prefix для ~/ в resolve_from_ssh_config (clippy) ===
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
        ..Default::default()
    })
}

pub fn whoami() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_else(|_| "user".to_string())
}

pub fn is_internal_sync_vault_key(k: &str) -> bool {
    k.starts_with("sync|") || k.starts_with("sync:")
}

pub(crate) fn write_private_file_atomic(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
            if !parent.exists() {
                std::fs::DirBuilder::new()
                    .recursive(true)
                    .mode(0o700)
                    .create(parent)?;
            } else {
                let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
            }
        }
        #[cfg(not(unix))]
        {
            fs::create_dir_all(parent)?;
        }
    }

    let tmp = path.with_extension(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| format!("{e}.tmp"))
            .unwrap_or_else(|| "tmp".to_string()),
    );
    {
        use std::io::Write;
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&tmp)?;
        file.write_all(data)?;
        let _ = file.sync_all();
    }
    fs::rename(&tmp, path)?;
    set_private_permissions(path);
    Ok(())
}

fn backup_corrupt_file(path: &std::path::Path) {
    if !path.exists() {
        return;
    }
    let ts = chrono::Local::now().timestamp();
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let backup = path.with_file_name(format!("{name}.corrupt_{ts}"));
    if !backup.exists() {
        let _ = fs::copy(path, backup);
    }
}

pub fn uuid_simple() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let rand_tail = {
        use aes_gcm::{
            aead::{Generate, Key},
            Aes256Gcm,
        };
        let bytes = Key::<Aes256Gcm>::generate();
        u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
    };
    format!("{:x}-{:x}-{:x}", now, seq, rand_tail)
}

// === START: [2026-11-27] Зашифрованное локальное хранилище паролей (vault.dat, AES-256-GCM) ===
pub fn vault_key_for_profile(profile: &Profile) -> String {
    format!(
        "{}|{}|{}",
        profile.host.trim().to_lowercase(),
        profile.port,
        profile.username.trim()
    )
}

fn vault_dir() -> PathBuf {
    ProfileStore::config_path()
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."))
}

// === START: [2026-11-30] Криптостойкая соль/nonce (OsRng), права 0600 и атомарная запись vault.dat ===
fn set_private_permissions(path: &std::path::Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

// === START: [2026-11-30] Адаптация генерации соли под aes-gcm 0.11 ===
fn generate_and_save_salt(salt_path: &std::path::Path) -> Vec<u8> {
    use aes_gcm::{
        aead::{Generate, Key},
        Aes256Gcm,
    };
    let new_salt = Key::<Aes256Gcm>::generate().to_vec();
    let _ = write_private_file_atomic(salt_path, &new_salt);
    new_salt
}
// === END: [2026-11-30] Адаптация генерации соли под aes-gcm 0.11 ===

// === START: [2026-12-08] Параметризованный derive_vault_key и хелперы миграции/синхронизации vault.dat ===
fn derive_vault_key_with_prefix(dir: &std::path::Path, prefix: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let salt_path = dir.join(".vault_salt");
    let salt = if let Ok(bytes) = fs::read(&salt_path) {
        if bytes.len() >= 16 {
            bytes
        } else {
            generate_and_save_salt(&salt_path)
        }
    } else {
        let _ = fs::create_dir_all(dir);
        generate_and_save_salt(&salt_path)
    };

    let mut hasher = Sha256::new();
    hasher.update(prefix);
    hasher.update(whoami().as_bytes());
    hasher.update(dir.to_string_lossy().as_bytes());
    hasher.update(&salt);
    let digest = hasher.finalize();
    let mut key = [0u8; 32];
    key.copy_from_slice(&digest);
    key
}

fn load_vault_map_from(dir: &std::path::Path, prefix: &[u8]) -> Option<HashMap<String, String>> {
    use aes_gcm::{aead::Aead, Aes256Gcm, KeyInit, Nonce};
    let path = dir.join("vault.dat");
    let data = fs::read(&path).ok()?;
    if data.len() <= 12 {
        return None;
    }
    let key = derive_vault_key_with_prefix(dir, prefix);
    let cipher = Aes256Gcm::new_from_slice(&key).ok()?;
    let nonce_arr: [u8; 12] = data[..12].try_into().ok()?;
    let nonce = Nonce::from(nonce_arr);
    let plain = cipher.decrypt(&nonce, &data[12..]).ok()?;
    serde_json::from_slice(&plain).ok()
}

fn save_vault_map_to(dir: &std::path::Path, prefix: &[u8], map: &HashMap<String, String>) {
    use aes_gcm::{
        aead::{Aead, Generate},
        Aes256Gcm, KeyInit, Nonce,
    };
    let _ = fs::create_dir_all(dir);
    let path = dir.join("vault.dat");
    let tmp = dir.join("vault.dat.tmp");
    let Ok(plain) = serde_json::to_vec(map) else {
        return;
    };
    let key = derive_vault_key_with_prefix(dir, prefix);
    let Ok(cipher) = Aes256Gcm::new_from_slice(&key) else {
        return;
    };
    let nonce = Nonce::generate();
    if let Ok(ct) = cipher.encrypt(&nonce, plain.as_ref()) {
        let mut out = Vec::with_capacity(nonce.len() + ct.len());
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&ct);
        if fs::write(&tmp, &out).is_ok() {
            set_private_permissions(&tmp);
            if fs::rename(&tmp, &path).is_ok() {
                set_private_permissions(&path);
            }
        }
    }
}

fn load_vault_map() -> HashMap<String, String> {
    let dir = vault_dir();
    if let Some(map) = load_vault_map_from(&dir, b"remote-shell-vault-v1:")
        .or_else(|| load_vault_map_from(&dir, b"urazov-ssh-vault-v1:"))
    {
        return map;
    }
    let vault_path = dir.join("vault.dat");
    if vault_path.exists() {
        backup_corrupt_file(&vault_path);
    }
    HashMap::new()
}

fn save_vault_map(map: &HashMap<String, String>) {
    let dir = vault_dir();
    save_vault_map_to(&dir, b"remote-shell-vault-v1:", map);
}

pub(crate) fn load_all_vault_entries() -> HashMap<String, String> {
    load_vault_map()
}

pub(crate) fn merge_vault_entries(updates: &HashMap<String, String>) {
    if updates.is_empty() {
        return;
    }
    let mut map = load_vault_map();
    for (k, v) in updates {
        if !is_internal_sync_vault_key(k) && !v.is_empty() {
            map.insert(k.clone(), v.clone());
        }
    }
    save_vault_map(&map);
}
// === END: [2026-12-08] Параметризованный derive_vault_key и хелперы миграции/синхронизации vault.dat ===
// === END: [2026-11-30] Криптостойкая соль/nonce (OsRng), права 0600 и атомарная запись vault.dat ===

pub fn load_vault_password(key: &str) -> Option<String> {
    load_vault_map().remove(key)
}

pub fn save_vault_password(key: &str, password: &str) {
    if password.is_empty() {
        return;
    }
    let mut map = load_vault_map();
    map.insert(key.to_string(), password.to_string());
    save_vault_map(&map);
}

pub fn delete_vault_password(key: &str) {
    let mut map = load_vault_map();
    if map.remove(key).is_some() {
        save_vault_map(&map);
    }
}

// === START: [2026-12-01] Раскрытие ~/, импорт приватного ключа (chmod 600) и поиск файлов ключей ===
pub fn expand_tilde_path(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed == "~" {
        return dirs::home_dir().unwrap_or_else(|| PathBuf::from(trimmed));
    }
    if let Some(rest) = trimmed.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest);
        }
    }
    PathBuf::from(trimmed)
}

pub fn ssh_keys_dir() -> PathBuf {
    app_data_dir().join("keys")
}

pub fn import_ssh_key_content(name: &str, content: &str) -> Result<PathBuf, String> {
// === START: [2026-12-01] Валидация, очистка и конвертация .ppk при импорте текста ключа ===
    let normalized = crate::ppk::prepare_private_key_pem(content)?;
// === END: [2026-12-01] Валидация, очистка и конвертация .ppk при импорте текста ключа ===
    let clean: String = name
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .collect();
    let clean = clean.trim_start_matches('.').to_string();
    let filename = if clean.is_empty() {
        "id_ed25519".to_string()
    } else {
        clean
    };

    let dir = ssh_keys_dir();
    let path = dir.join(filename);
    write_private_file_atomic(&path, normalized.as_bytes())
        .map_err(|e| format!("Не удалось сохранить ключ: {e}"))?;

    Ok(path)
}

fn is_candidate_key_file(path: &PathBuf, _in_ssh_dir: bool) -> bool {
    let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if fname.starts_with('.') {
        return false;
    }
    let lower = fname.to_ascii_lowercase();
    if lower.ends_with(".pub")
        || lower.ends_with(".tmp")
        || lower.starts_with("known_hosts")
        || lower == "config"
        || lower == "authorized_keys"
        || lower.ends_with(".apk")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".png")
        || lower.ends_with(".pdf")
        || lower.ends_with(".xlsx")
        || lower.ends_with(".docx")
        || lower.ends_with(".zip")
        || lower.ends_with(".mp4")
    {
        return false;
    }
    fs::metadata(path)
        .map(|m| m.is_file() && m.len() > 0 && m.len() <= 65_536)
        .unwrap_or(false)
}

pub fn discover_ssh_key_files() -> Vec<PathBuf> {
    let mut dirs_to_scan: Vec<(PathBuf, bool)> = vec![
        (ssh_keys_dir(), true),
        (app_data_dir().join("ssh"), true),
    ];
    #[cfg(not(target_os = "android"))]
    if let Some(home) = dirs::home_dir() {
        dirs_to_scan.push((home.join(".ssh"), true));
    }
    #[cfg(target_os = "android")]
    {
        dirs_to_scan.push((
            PathBuf::from("/sdcard/Android/data/com.remoteshell.app/files"),
            false,
        ));
        dirs_to_scan.push((PathBuf::from("/sdcard/Download/RemoteShell"), false));
        dirs_to_scan.push((PathBuf::from("/sdcard/Download"), false));
    }

    let mut result = Vec::new();
    for (dir, in_ssh_dir) in dirs_to_scan {
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if is_candidate_key_file(&p, in_ssh_dir) && !result.contains(&p) {
                    result.push(p);
                }
            }
        }
    }
    result
}
// === END: [2026-12-01] Раскрытие ~/, импорт приватного ключа (chmod 600) и поиск файлов ключей ===

// === START: [2026-11-30] Unit-тест совместимости формата vault.dat (sha2 0.11 + aes-gcm 0.11) ===
#[cfg(test)]
mod tests {
    #[test]
    fn vault_aes_gcm_roundtrip_and_format_compat() {
        use aes_gcm::{aead::Aead, Aes256Gcm, KeyInit, Nonce};
        use sha2::{Digest, Sha256};

        let mut hasher = Sha256::new();
        hasher.update(b"urazov-ssh-vault-v1:test-user:/tmp/vault:0123456789abcdef");
        let digest = hasher.finalize();
        let mut key = [0u8; 32];
        key.copy_from_slice(&digest);

        let cipher = Aes256Gcm::new_from_slice(&key).unwrap();
        let nonce_bytes = [7u8; 12];
        let nonce = Nonce::from(nonce_bytes);
        let plain = br#"{"host|22|user":"s3cr3t!"}"#;
        let ct = cipher.encrypt(&nonce, plain.as_ref()).unwrap();

        let mut stored = Vec::with_capacity(12 + ct.len());
        stored.extend_from_slice(&nonce_bytes);
        stored.extend_from_slice(&ct);

        let parsed_nonce: [u8; 12] = stored[..12].try_into().unwrap();
        let decrypted = cipher
            .decrypt(&Nonce::from(parsed_nonce), &stored[12..])
            .unwrap();
        assert_eq!(decrypted, plain);
    }

// === START: [2026-12-01] Unit-тесты для expand_tilde_path, import_ssh_key_content и AuthType::Default ===
    #[test]
    fn expand_tilde_and_default_key_serde() {
        let expanded = super::expand_tilde_path("~/.ssh/id_ed25519");
        if let Some(home) = dirs::home_dir() {
            assert_eq!(expanded, home.join(".ssh/id_ed25519"));
        }
        assert_eq!(
            super::expand_tilde_path("/data/user/0/key"),
            std::path::PathBuf::from("/data/user/0/key")
        );

        let err = super::import_ssh_key_content("test", "   ").unwrap_err();
        assert!(err.contains("пуст"));

        let json = serde_json::to_string(&super::AuthType::Default).unwrap();
        let back: super::AuthType = serde_json::from_str(&json).unwrap();
        assert_eq!(back, super::AuthType::Default);

        let mode_json = serde_json::to_string(&super::DefaultSshKeyMode::KeyFile).unwrap();
        let mode_back: super::DefaultSshKeyMode = serde_json::from_str(&mode_json).unwrap();
        assert_eq!(mode_back, super::DefaultSshKeyMode::KeyFile);
    }

// === START: [2026-12-01] Unit-тесты PrimaryHotkeyModifier и display_label_for ===
    #[test]
    fn primary_hotkey_modifier_labels_and_compat() {
        use super::{HotkeyBinding, HotkeySettings, PrimaryHotkeyModifier};
        let b = HotkeyBinding::new(true, false, false, "E");
        assert_eq!(b.display_label_for(PrimaryHotkeyModifier::Command), "Cmd+E");
        assert_eq!(b.display_label_for(PrimaryHotkeyModifier::Ctrl), "Ctrl+E");
        assert_eq!(b.display_label_for(PrimaryHotkeyModifier::Alt), "Alt+E");

        let b_alt = HotkeyBinding::new(true, false, true, "1");
        assert_eq!(b_alt.display_label_for(PrimaryHotkeyModifier::Alt), "Alt+Ctrl+1");

        let legacy: HotkeySettings = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.primary_modifier, PrimaryHotkeyModifier::default());
        assert_eq!(legacy.android_fkey_modifier, super::AndroidFKeyModifier::RightCtrl);
    }
// === END: [2026-12-01] Unit-тесты PrimaryHotkeyModifier и display_label_for ===
// === END: [2026-12-01] Unit-тесты для expand_tilde_path, import_ssh_key_content и AuthType::Default ===
// === START: [2026-12-08] Unit-тест миграции legacy vault.dat в каталог remote-shell ===
    #[test]
    fn legacy_vault_migration_reencrypts_for_new_dir() {
        let base = std::env::temp_dir().join(format!(
            "rshell_mig_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let old_dir = base.join("antigravity-ssh-client");
        let new_dir = base.join("remote-shell");
        std::fs::create_dir_all(&old_dir).unwrap();
        std::fs::write(old_dir.join("profiles.json"), r#"{"profiles":[]}"#).unwrap();

        let mut map = std::collections::HashMap::new();
        map.insert("srv|22|root".to_string(), "p@ssword!".to_string());
        super::save_vault_map_to(&old_dir, b"urazov-ssh-vault-v1:", &map);

        super::migrate_legacy_desktop_data(&old_dir, &new_dir);
        let migrated = super::load_vault_map_from(&new_dir, b"remote-shell-vault-v1:").unwrap();
        assert_eq!(migrated.get("srv|22|root").map(String::as_str), Some("p@ssword!"));
        let _ = std::fs::remove_dir_all(&base);
    }
// === END: [2026-12-08] Unit-тест миграции legacy vault.dat в каталог remote-shell ===
}
// === END: [2026-11-27] Зашифрованное локальное хранилище паролей (vault.dat, AES-256-GCM) ===
// === END: [2026-11-27] Модуль профилей: сохранение состояния окна, дефолтный логин и CRUD профилей ===

// === START: [2026-12-18] Тесты групп доп. клавиш Android ===
#[cfg(test)]
mod extra_keys_tests {
    use super::*;

    #[test]
    fn extra_key_groups_roundtrip_and_defaults() {
        let groups = default_extra_key_groups();
        assert!(!groups.is_empty());
        let json = serde_json::to_string(&groups).unwrap();
        let parsed: Vec<ExtraKeyGroup> = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, groups);
    }
}
// === END: [2026-12-18] Тесты групп доп. клавиш Android ===

// === START: [2026-12-18] Иерархия папок профилей и иерархический поиск Cmd+E ===
pub fn normalize_folder_path(raw: &str) -> String {
    raw.split(['/', '\\'])
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "." && *s != "..")
        .collect::<Vec<_>>()
        .join("/")
}

fn parent_folder_path(path: &str) -> String {
    match path.rsplit_once('/') {
        Some((parent, _)) => parent.to_string(),
        None => String::new(),
    }
}

fn path_matches_or_child(candidate: &str, prefix: &str) -> bool {
    candidate == prefix || candidate.starts_with(&format!("{prefix}/"))
}

impl ProfileStore {
    pub fn all_folder_paths(&self) -> Vec<String> {
        let mut set = std::collections::BTreeSet::new();
        for raw in self
            .profile_folders
            .iter()
            .chain(self.profiles.iter().map(|p| &p.folder_path))
        {
            let norm = normalize_folder_path(raw);
            if norm.is_empty() {
                continue;
            }
            let mut cur = String::new();
            for seg in norm.split('/') {
                if !cur.is_empty() {
                    cur.push('/');
                }
                cur.push_str(seg);
                set.insert(cur.clone());
            }
        }
        set.into_iter().collect()
    }

    pub fn create_folder(&mut self, path: &str) {
        let norm = normalize_folder_path(path);
        if norm.is_empty() {
            return;
        }
        if !self.profile_folders.contains(&norm) {
            self.profile_folders.push(norm);
        }
        let _ = self.save();
    }

    pub fn rename_folder(&mut self, old_path: &str, new_path: &str) {
        let old_norm = normalize_folder_path(old_path);
        let new_norm = normalize_folder_path(new_path);
        if old_norm.is_empty() || new_norm.is_empty() || old_norm == new_norm {
            return;
        }
        let now = chrono::Local::now().timestamp();
        let rewrite = |p: &str| -> Option<String> {
            let norm = normalize_folder_path(p);
            if norm == old_norm {
                Some(new_norm.clone())
            } else {
                norm.strip_prefix(&format!("{old_norm}/"))
                    .map(|rest| format!("{new_norm}/{rest}"))
            }
        };
        for f in &mut self.profile_folders {
            if let Some(updated) = rewrite(f) {
                *f = updated;
            }
        }
        if !self.profile_folders.contains(&new_norm) {
            self.profile_folders.push(new_norm.clone());
        }
        for f in &mut self.collapsed_profile_folders {
            if let Some(updated) = rewrite(f) {
                *f = updated;
            }
        }
        for prof in &mut self.profiles {
            if let Some(updated) = rewrite(&prof.folder_path) {
                prof.folder_path = updated;
                prof.updated_at = now;
            }
        }
        let _ = self.save();
    }

    pub fn delete_folder(&mut self, path: &str, delete_profiles: bool) {
        let norm = normalize_folder_path(path);
        if norm.is_empty() {
            return;
        }
        self.profile_folders
            .retain(|f| !path_matches_or_child(&normalize_folder_path(f), &norm));
        self.collapsed_profile_folders
            .retain(|f| !path_matches_or_child(&normalize_folder_path(f), &norm));

        let parent = parent_folder_path(&norm);
        let now = chrono::Local::now().timestamp();
        if delete_profiles {
            let mut removed_ids = Vec::new();
            self.profiles.retain(|p| {
                let pf = normalize_folder_path(&p.folder_path);
                if path_matches_or_child(&pf, &norm) {
                    removed_ids.push(p.id.clone());
                    false
                } else {
                    true
                }
            });
            for id in removed_ids {
                self.deleted_profiles.insert(id, now);
            }
        } else {
            for p in &mut self.profiles {
                let pf = normalize_folder_path(&p.folder_path);
                if path_matches_or_child(&pf, &norm) {
                    p.folder_path = parent.clone();
                    p.updated_at = now;
                }
            }
        }
        let _ = self.save();
    }
}

pub fn search_profiles_hierarchical<'a>(
    profiles: &'a [Profile],
    query: &str,
) -> Vec<(&'a Profile, i32)> {
    let tokens: Vec<String> = query
        .split(|c: char| c.is_whitespace() || c == '/')
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    if tokens.is_empty() {
        let mut all: Vec<(&'a Profile, i32)> = profiles.iter().map(|p| (p, 0)).collect();
        all.sort_by(|(a, _), (b, _)| {
            a.folder_path
                .to_lowercase()
                .cmp(&b.folder_path.to_lowercase())
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        return all;
    }

    let mut scored: Vec<(&'a Profile, i32)> = Vec::new();
    for p in profiles {
        let name_l = p.name.to_lowercase();
        let folder_l = p.folder_path.to_lowercase();
        let folder_segs: Vec<&str> = folder_l.split('/').filter(|s| !s.is_empty()).collect();
        let host_l = p.host.to_lowercase();
        let user_l = p.username.to_lowercase();
        let host_port_l = format!("{}:{}", host_l, p.port);

        let mut total_score: i32 = 0;
        let mut all_matched = true;
        let mut last_seg_pos: Option<usize> = None;
        let mut ordered_chain = tokens.len() >= 2;

        for tok in &tokens {
            let mut best_tok = 0i32;

            if name_l == *tok {
                best_tok = best_tok.max(1000);
            } else if name_l.starts_with(tok) {
                best_tok = best_tok.max(600);
            } else if name_l.contains(tok) {
                best_tok = best_tok.max(350);
            }

            let mut matched_seg_idx: Option<usize> = None;
            for (idx, seg) in folder_segs.iter().enumerate() {
                let s = if *seg == *tok {
                    450
                } else if seg.starts_with(tok) {
                    320
                } else if seg.contains(tok) {
                    250
                } else {
                    0
                };
                if s > 0 {
                    best_tok = best_tok.max(s);
                    if matched_seg_idx.is_none() {
                        matched_seg_idx = Some(idx);
                    }
                }
            }

            if let Some(idx) = matched_seg_idx {
                if let Some(prev) = last_seg_pos {
                    if idx < prev {
                        ordered_chain = false;
                    }
                }
                last_seg_pos = Some(idx);
            } else if name_l.contains(tok) {
                last_seg_pos = Some(folder_segs.len());
            } else {
                ordered_chain = false;
            }

            if host_l.contains(tok) || user_l.contains(tok) || host_port_l.contains(tok) {
                best_tok = best_tok.max(200);
            }

            if best_tok == 0 {
                all_matched = false;
                break;
            }
            total_score += best_tok;
        }

        if all_matched {
            if ordered_chain {
                total_score += 300;
            }
            scored.push((p, total_score));
        }
    }

    scored.sort_by(|(pa, sa), (pb, sb)| {
        sb.cmp(sa)
            .then_with(|| {
                pa.folder_path
                    .to_lowercase()
                    .cmp(&pb.folder_path.to_lowercase())
            })
            .then_with(|| pa.name.to_lowercase().cmp(&pb.name.to_lowercase()))
    });
    scored
}

#[cfg(test)]
mod folder_hierarchy_tests {
    use super::*;

    #[test]
    fn normalize_folder_path_strips_slashes_and_dots() {
        assert_eq!(normalize_folder_path(" /Клиент\\Продукт/ "), "Клиент/Продукт");
        assert_eq!(normalize_folder_path("./A/../B/"), "A/B");
        assert_eq!(normalize_folder_path("   "), "");
    }

    #[test]
    fn rename_folder_updates_nested_folders_and_profiles() {
        let mut store = ProfileStore::default();
        let mut p1 = Profile::new_cisco("srv1", "10.0.0.1", "root");
        p1.folder_path = "Клиент/Продукт/Prod".to_string();
        let mut p2 = Profile::new_cisco("srv2", "10.0.0.2", "root");
        p2.folder_path = "Другой".to_string();
        store.profiles = vec![p1, p2];
        store.profile_folders = vec!["Клиент/Продукт/Prod".to_string()];

        store.rename_folder("Клиент/Продукт", "Клиент/НовыйПродукт");
        assert_eq!(store.profiles[0].folder_path, "Клиент/НовыйПродукт/Prod");
        assert_eq!(store.profiles[1].folder_path, "Другой");
    }

    #[test]
    fn search_profiles_hierarchical_matches_parent_folders() {
        let mut p1 = Profile::new_cisco("billing-db", "10.0.0.1", "root");
        p1.folder_path = "Acme/Billing".to_string();
        let mut p2 = Profile::new_cisco("billing-api", "10.0.0.2", "root");
        p2.folder_path = "Acme/Billing".to_string();
        let mut p3 = Profile::new_cisco("web-01", "10.0.0.3", "root");
        p3.folder_path = "Beta/Portal".to_string();
        let all = vec![p1, p2, p3];

        let by_client = search_profiles_hierarchical(&all, "Acme");
        assert_eq!(by_client.len(), 2);

        let by_product = search_profiles_hierarchical(&all, "Billing");
        assert_eq!(by_product.len(), 2);

        let by_chain = search_profiles_hierarchical(&all, "Acme/Billing api");
        assert_eq!(by_chain.len(), 1);
        assert_eq!(by_chain[0].0.name, "billing-api");
    }

    #[test]
    fn hotkey_settings_all_ids_and_shift_e_default() {
        let hk = HotkeySettings::default();
        assert_eq!(hk.toggle_profiles_panel, HotkeyBinding::new(true, true, false, "E"));
        for &(id, _) in HotkeySettings::ALL_IDS.iter() {
            assert!(hk.get(id).is_some(), "missing hotkey getter for {id}");
        }
    }
}
// === END: [2026-12-18] Иерархия папок профилей и иерархический поиск Cmd+E ===
