// === START: [2026-11-27] Модуль профилей: сохранение состояния окна, дефолтный логин и CRUD профилей ===
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
// === START: [2026-12-01] Переопределение каталога данных приложения для Android (internal_data_path) ===
use std::sync::OnceLock;

static APP_DATA_DIR_OVERRIDE: OnceLock<PathBuf> = OnceLock::new();

pub fn set_app_data_dir(dir: PathBuf) {
    let _ = APP_DATA_DIR_OVERRIDE.set(dir);
}

pub fn app_data_dir() -> PathBuf {
    if let Some(dir) = APP_DATA_DIR_OVERRIDE.get() {
        return dir.clone();
    }
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("antigravity-ssh-client")
}
// === END: [2026-12-01] Переопределение каталога данных приложения для Android (internal_data_path) ===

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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
// === END: [2026-11-27] Поля RDP-профиля (протокол, домен, авторазмер, буфер обмена, папки, внешний клиент) ===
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
            auth_type: AuthType::Agent,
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
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            x: 120.0,
            y: 80.0,
            width: 1180.0,
            height: 760.0,
            maximized: false,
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

// === START: [2026-11-27] Добавление SavedTab и настройки restore_tabs_on_startup ===
// === START: [2026-11-27] Сохранение split-панелей и их макета в SavedTab ===
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedPane {
    pub title: String,
    pub profile: Option<Profile>,
    #[serde(default)]
    pub history_lines: Vec<String>,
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
    #[serde(default)]
    pub history_lines: Vec<String>,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileStore {
    pub profiles: Vec<Profile>,
    #[serde(default)]
    pub saved_credentials: Vec<SavedCredential>,
    #[serde(default)]
    pub default_rdp_credential_id: Option<String>,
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
    #[serde(default)]
    pub saved_tabs: Vec<SavedTab>,
    #[serde(default)]
    pub saved_active_tab: usize,
}

// === START: [2026-11-27] Подробные настройки семантической подсветки (HighlightSettings) ===
#[derive(Debug, Clone, Hash, Serialize, Deserialize)]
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

impl HotkeyBinding {
    pub fn new(cmd: bool, shift: bool, alt: bool, key: &str) -> Self {
        Self {
            cmd,
            shift,
            alt,
            key: key.to_string(),
        }
    }

    pub fn display_label(&self) -> String {
        let mut parts = Vec::new();
        if self.cmd {
            parts.push(if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" });
        }
        if self.alt {
            parts.push(if cfg!(target_os = "macos") { "Opt" } else { "Alt" });
        }
        if self.shift {
            parts.push("Shift");
        }
        if !self.key.is_empty() {
            parts.push(&self.key);
        }
        parts.join("+")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeySettings {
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
}

fn default_rdp_fullscreen() -> HotkeyBinding {
    HotkeyBinding::new(true, true, false, "F")
}

impl Default for HotkeySettings {
    fn default() -> Self {
        Self {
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
        if let Ok(content) = fs::read_to_string(&path) {
            if let Ok(mut store) = serde_json::from_str::<Self>(&content) {
                if store.default_username.trim().is_empty() {
                    store.default_username = whoami();
                }
// === START: [2026-11-27] Обновление инициализации полей ProfileStore::load ===
// === START: [2026-11-27] Обновление ProfileStore::load для ui_font_size ===
                if store.ui_scale < 0.7 || store.ui_scale > 2.5 {
                    store.ui_scale = default_ui_scale();
                }
                if store.ui_font_size < 10.0 || store.ui_font_size > 28.0 {
                    store.ui_font_size = default_ui_font_size();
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
                return store;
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
            saved_tabs: Vec::new(),
            saved_active_tab: 0,
            saved_credentials: Vec::new(),
            default_rdp_credential_id: None,
        };
// === END: [2026-11-27] Обновление ProfileStore::load для restore_tabs_on_startup ===
// === END: [2026-11-27] Обновление ProfileStore::load для ui_font_size ===
// === END: [2026-11-27] Обновление инициализации полей ProfileStore::load ===
        let _ = store.save();
        store
    }

    pub fn save(&self) -> Result<(), std::io::Error> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
// === START: [2026-11-30] Атомарная запись profiles.json через временный файл ===
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        fs::rename(&tmp, &path)?;
// === END: [2026-11-30] Атомарная запись profiles.json через временный файл ===
        Ok(())
    }

    pub fn find_by_host_or_name(&self, query: &str) -> Option<Profile> {
        let q = query.trim().to_lowercase();
        self.profiles
            .iter()
            .find(|p| p.name.to_lowercase() == q || p.host.to_lowercase() == q)
            .cloned()
    }

    pub fn upsert_profile(&mut self, profile: Profile) {
        if let Some(existing) = self.profiles.iter_mut().find(|p| p.id == profile.id) {
            *existing = profile;
        } else {
            self.profiles.push(profile);
        }
        let _ = self.save();
    }

    pub fn delete_profile(&mut self, id: &str) {
        self.profiles.retain(|p| p.id != id);
        let _ = self.save();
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

pub fn uuid_simple() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    format!("{:x}", now)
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
    if fs::write(salt_path, &new_salt).is_ok() {
        set_private_permissions(salt_path);
    }
    new_salt
}
// === END: [2026-11-30] Адаптация генерации соли под aes-gcm 0.11 ===

fn derive_vault_key(dir: &std::path::Path) -> [u8; 32] {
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
    hasher.update(b"urazov-ssh-vault-v1:");
    hasher.update(whoami().as_bytes());
    hasher.update(dir.to_string_lossy().as_bytes());
    hasher.update(&salt);
    let digest = hasher.finalize();
    let mut key = [0u8; 32];
    key.copy_from_slice(&digest);
    key
}

// === START: [2026-11-30] Адаптация AES-256-GCM vault.dat под aes-gcm 0.11 (с сохранением формата) ===
fn load_vault_map() -> std::collections::HashMap<String, String> {
    use aes_gcm::{aead::Aead, Aes256Gcm, KeyInit, Nonce};
    let dir = vault_dir();
    let path = dir.join("vault.dat");
    let Ok(data) = fs::read(&path) else {
        return std::collections::HashMap::new();
    };
    if data.len() <= 12 {
        return std::collections::HashMap::new();
    }
    let key = derive_vault_key(&dir);
    let Ok(cipher) = Aes256Gcm::new_from_slice(&key) else {
        return std::collections::HashMap::new();
    };
    let Ok(nonce_arr): Result<[u8; 12], _> = data[..12].try_into() else {
        return std::collections::HashMap::new();
    };
    let nonce = Nonce::from(nonce_arr);
    let Ok(plain) = cipher.decrypt(&nonce, &data[12..]) else {
        return std::collections::HashMap::new();
    };
    serde_json::from_slice(&plain).unwrap_or_default()
}

fn save_vault_map(map: &std::collections::HashMap<String, String>) {
    use aes_gcm::{
        aead::{Aead, Generate},
        Aes256Gcm, KeyInit, Nonce,
    };
    let dir = vault_dir();
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("vault.dat");
    let tmp = dir.join("vault.dat.tmp");
    let Ok(plain) = serde_json::to_vec(map) else {
        return;
    };
    let key = derive_vault_key(&dir);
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
// === END: [2026-11-30] Адаптация AES-256-GCM vault.dat под aes-gcm 0.11 (с сохранением формата) ===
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
}
// === END: [2026-11-30] Unit-тест совместимости формата vault.dat (sha2 0.11 + aes-gcm 0.11) ===
// === END: [2026-11-27] Зашифрованное локальное хранилище паролей (vault.dat, AES-256-GCM) ===
// === END: [2026-11-27] Модуль профилей: сохранение состояния окна, дефолтный логин и CRUD профилей ===
