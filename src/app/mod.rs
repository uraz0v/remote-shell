// === START: [2026-11-30] Модульная структура SshApp (выделение подмодулей, кеш UI/SFTP и debounce сохранения) ===
mod hotkeys;
// === START: [2026-12-18] Подключение модуля панели доп. клавиш Android ===
mod extra_keys;
// === END: [2026-12-18] Подключение модуля панели доп. клавиш Android ===
// === START: [2026-12-18] Подключение модуля левой боковой панели профилей ===
mod profiles_panel;
// === END: [2026-12-18] Подключение модуля левой боковой панели профилей ===
// === START: [2026-12-19] Подключение модуля панели SSH-пробросов портов ===
mod port_forward_panel;
// === END: [2026-12-19] Подключение модуля панели SSH-пробросов портов ===
pub(super) mod ui_kit;
// === END: [2026-12-18] Подключение общего UI-кита ===
mod quick_connect;
mod rdp_pane;
mod settings;
mod sftp_panel;
mod tabs;
mod terminal_pane;

use self::rdp_pane::apply_rdp_credential;
use self::tabs::{BroadcastMode, SplitNode, Tab};
use self::terminal_pane::{render_split_node, PaneRenderCtx};
use crate::profile::{
    load_vault_password, save_vault_password, vault_key_for_profile, Profile, ProfileStore,
    ProtocolKind, RdpQuality, SavedTab, SavedTabsStore, TerminalTheme, WindowsLocalShell,
};
use crate::rdp::{launch_external_rdp, RdpStatus};
use crate::session::Session;
use crate::terminal::{get_theme_palette, set_global_scrollback};
use eframe::egui::{
    self, Color32, EventFilter, FontData, FontDefinitions, FontFamily, FontId, Id, Pos2,
    RichText, Stroke, TextStyle, Vec2,
};
use std::collections::HashSet;
use std::time::{Duration, Instant, SystemTime};

// === START: [2026-11-30] Чтение счётчика пробуждений macOS ===
#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn urazov_wake_count() -> u64;
}

fn macos_wake_count() -> u64 {
    #[cfg(target_os = "macos")]
    {
        unsafe { urazov_wake_count() }
    }
    #[cfg(not(target_os = "macos"))]
    {
        0
    }
}
// === END: [2026-11-30] Чтение счётчика пробуждений macOS ===

#[derive(PartialEq, Eq)]
pub enum SettingsTab {
    Appearance,
    Highlight,
    Hotkeys,
    Credentials,
// === START: [2026-12-08] Вкладка синхронизации настроек между устройствами ===
    Sync,
// === END: [2026-12-08] Вкладка синхронизации настроек между устройствами ===
}

// === START: [2026-12-09] Фоновые события синхронизации, ревизий Gist и проверки релизов ===
pub enum SyncBgEvent {
    LoadedBundle {
        bundle: Box<crate::sync::SyncBundle>,
        write_back: bool,
        remote_hash: Option<String>,
    },
    UploadedOk {
        msg: String,
        new_hash: String,
        new_gist_id: Option<String>,
    },
    NoRemoteFile(String),
    GistRevisions(Vec<crate::sync::GistRevision>),
    ReleaseChecked(crate::sync::ReleaseInfo),
    UpdateFinished(crate::sync::SelfUpdateOutcome),
    Error(String),
}
// === END: [2026-12-09] Фоновые события синхронизации, ревизий Gist и проверки релизов ===

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ProfileFilter {
    All,
    Ssh,
    Rdp,
}

// === START: [2026-12-01] Целевой объект выбора/импорта файла приватного SSH-ключа ===
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum KeyPickerTarget {
    DefaultKey,
    EditingProfile,
    QuickConnect,
}
// === END: [2026-12-01] Целевой объект выбора/импорта файла приватного SSH-ключа ===

pub struct SshApp {
    pub profile_store: ProfileStore,
    pub tabs: Vec<Tab>,
    pub active_tab_index: usize,
    pub pending_split: Option<bool>,

    // Переименование и перетаскивание вкладок
    pub renaming_tab_index: Option<usize>,
    pub renaming_tab_buf: String,
    pub renaming_just_started: bool,
    pub dragging_tab_index: Option<usize>,

    // Quick Connect (Cmd+E)
    pub show_quick_connect: bool,
    pub quick_connect_just_opened: bool,
    pub quick_connect_query: String,
    pub quick_connect_username: String,
    pub quick_connect_port: String,
    pub quick_connect_password: String,
    pub quick_connect_cisco: bool,
    pub quick_connect_save: bool,
    pub quick_connect_selected_idx: usize,
    pub quick_connect_protocol: ProtocolKind,
    pub quick_connect_rdp_external: bool,
// === START: [2026-12-01] Поля для выбора и импорта приватных SSH-ключей ===
    pub quick_connect_key_path: String,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub key_picker_target: Option<KeyPickerTarget>,
    pub key_paste_target: Option<KeyPickerTarget>,
    pub key_paste_name: String,
    pub key_paste_content: String,
    pub key_paste_error: Option<String>,
// === END: [2026-12-01] Поля для выбора и импорта приватных SSH-ключей ===

    // Окно Настроек и Профилей
    pub show_settings_modal: bool,
    pub settings_tab: SettingsTab,
    pub capturing_hotkey: Option<&'static str>,

    // Редактор профиля
    pub editing_profile: Option<Profile>,
    pub editing_key_path: String,
    pub editing_port_str: String,
    pub editing_delay_str: String,
    pub editing_rdp_width_str: String,
    pub editing_rdp_height_str: String,
    pub editing_password_str: String,
    pub rdp_notice: Option<(String, Instant)>,
    pub rdp_fullscreen: bool,
    pub rdp_prev_mods: egui::Modifiers,
    pub profiles_filter: ProfileFilter,
    pub new_cred_label: String,
    pub new_cred_domain: String,
    pub new_cred_user: String,
    pub new_cred_pass: String,
    pub quick_connect_rdp_cred_id: Option<String>,
    pub confirm_delete_profile: Option<(String, String)>,
    pub egui_ctx: egui::Context,

    // Защита от утечки Enter/Esc после закрытия модалки
    pub suppress_terminal_input_frames: u8,
    pub checked_monitor_bounds: bool,
    pub loaded_font_family: String,

    // Кеши визуалов/ширины SFTP и debounce сохранения профиля
    pub applied_visuals_sig: Option<(TerminalTheme, u32)>,
    pub config_dirty_since: Option<Instant>,
    pub sftp_cached_width: f32,
    pub sftp_cached_width_sig: (String, usize, u32, bool, bool, bool),

    // SFTP панель
    pub sftp_selected: HashSet<String>,
    pub sftp_filter: String,
    pub show_sftp_mkdir: bool,
    pub sftp_mkdir_name: String,
    pub sftp_panel_gen: u64,
    pub sftp_last_sig: (String, usize),

// === START: [2026-12-04] Абсолютные координаты выделения (abs_row: i64, col) и поля восстановления окна ===
    // Выделение текста мышью в терминале: (abs_row, col)
    pub selection_start: Option<(i64, usize)>,
    pub selection_end: Option<(i64, usize)>,
    pub is_selecting: bool,
    pub startup_time: Instant,
    pub restored_initial_window: bool,
    pub top_bar_bottom_y: f32,
// === START: [2026-12-04] Аккумулятор и скорость тач-скролла для Android ===
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub touch_scroll_accum_y: f32,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub touch_scroll_vel_y: f32,
// === START: [2026-12-04] Состояние панели быстрых клавиш (Extra Keys) и залипающих модификаторов Android ===
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub android_extra_fn_row: bool,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub vmod_ctrl: bool,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub vmod_alt: bool,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub vmod_cmd: bool,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub vmod_shift: bool,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub pending_virtual_events: Vec<egui::Event>,
// === END: [2026-12-04] Состояние панели быстрых клавиш (Extra Keys) и залипающих модификаторов Android ===
// === END: [2026-12-04] Аккумулятор и скорость тач-скролла для Android ===
// === END: [2026-12-04] Абсолютные координаты выделения (abs_row: i64, col) и поля восстановления окна ===

// === START: [2026-11-30] Отслеживание пробуждения macOS и нажатых клавиш RDP ===
    pub last_wake_count: u64,
    pub last_wall_time: SystemTime,
    pub last_mono_time: Instant,
    pub pending_wake_probe_at: Option<Instant>,
    pub rdp_pressed_keys: HashSet<egui::Key>,
// === START: [2026-12-15] Отслеживание состояния CapsLock для RDP ===
    pub rdp_last_caps_lock: Option<bool>,
// === END: [2026-12-15] Отслеживание состояния CapsLock для RDP ===
// === END: [2026-11-30] Отслеживание пробуждения macOS и нажатых клавиш RDP ===

// === START: [2026-12-01] Состояние раскладки EN/RU и зажатых модификаторов для Android raw_input_hook ===
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub android_ru_layout: bool,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub android_super_down: bool,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub android_ctrl_left_down: bool,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub android_ctrl_right_down: bool,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub android_alt_down: bool,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub android_shift_down: bool,
// === END: [2026-12-01] Состояние раскладки EN/RU и зажатых модификаторов для Android raw_input_hook ===

// === START: [2026-12-08] Состояние автодополнения команд и синхронизации в SshApp ===
    autocomplete_ui: terminal_pane::AutocompleteUiState,
    pub sync_master_password: String,
    pub sync_sftp_password: String,
    pub sync_busy: bool,
    pub sync_status: Option<(String, bool)>,
    pub sync_rx: Option<std::sync::mpsc::Receiver<SyncBgEvent>>,
    pub sync_merge_plan: Option<crate::sync::SyncMergePlan>,
    pub sync_confirm_overwrite: bool,
    pub sync_startup_checked: bool,
    // === START: [2026-12-09] Поля авто-синхронизации, GitHub Gist и проверки релизов ===
    pub sync_github_token: String,
    pub sync_auto_dirty_since: Option<Instant>,
    pub sync_show_backups_modal: bool,
    pub sync_gist_revisions: Vec<crate::sync::GistRevision>,
    pub update_release_info: Option<crate::sync::ReleaseInfo>,
    // === START: [2026-12-15] Разделение статуса обновления от синхронизации и флаг быстрого рестарта ===
    pub update_busy: bool,
    pub update_status: Option<(String, bool)>,
    pub update_rx: Option<std::sync::mpsc::Receiver<SyncBgEvent>>,
    pub restarting_immediately: bool,
    // === END: [2026-12-15] Разделение статуса обновления от синхронизации и флаг быстрого рестарта ===
    // === END: [2026-12-09] Поля авто-синхронизации, GitHub Gist и проверки релизов ===
// === END: [2026-12-08] Состояние автодополнения команд и синхронизации в SshApp ===
// === START: [2026-12-18] Отслеживание фокуса текстовых полей для открытия клавиатуры на Android ===
    #[cfg(target_os = "android")]
    android_text_edit_was_focused: bool,
// === END: [2026-12-18] Отслеживание фокуса текстовых полей для открытия клавиатуры на Android ===
// === START: [2026-12-18] Состояние развёрнутой сетки и кастомайзера доп. клавиш Android ===
    pub android_extra_keys_expanded: bool,
    pub show_extra_keys_customizer: bool,
    pub extra_keys_new_btn_label: String,
    pub extra_keys_new_btn_text: String,
// === END: [2026-12-18] Состояние развёрнутой сетки и кастомайзера доп. клавиш Android ===
// === START: [2026-12-18] Состояние левой боковой панели профилей ===
    pub profiles_sidebar_filter: String,
    pub selected_sidebar_profile_id: Option<String>,
    pub folder_modal_mode: Option<profiles_panel::FolderModalMode>,
    pub folder_modal_input: String,
// === END: [2026-12-18] Состояние левой боковой панели профилей ===
// === START: [2026-12-18] Состояние локальной панели двухпанельного SFTP-менеджера ===
    pub sftp_local_pane: sftp_panel::LocalSftpPaneState,
// === END: [2026-12-18] Состояние локальной панели двухпанельного SFTP-менеджера ===
// === START: [2026-12-19] Состояние панели SSH-пробросов портов ===
    pub last_downloaded_update_path: Option<String>,
    pub port_forward_ui: port_forward_panel::PortForwardPanelState,
// === END: [2026-12-19] Состояние панели SSH-пробросов портов ===
}

impl SshApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
// === START: [2026-12-18] Сохранение egui::Context для пробуждения Android UI ===
        #[cfg(target_os = "android")]
        crate::set_android_egui_ctx(&cc.egui_ctx);
// === END: [2026-12-18] Сохранение egui::Context для пробуждения Android UI ===
        crate::sync::cleanup_old_update_artifacts();
        let store = ProfileStore::load();
        set_global_scrollback(store.scrollback_lines);
// === START: [2026-11-30] Инициализация глобального интервала SSH Keepalive из настроек ===
        crate::session::set_global_ssh_keepalive_secs(store.ssh_keepalive_secs);
// === END: [2026-11-30] Инициализация глобального интервала SSH Keepalive из настроек ===
// === START: [2026-12-01] Инициализация глобального SSH-ключа по умолчанию ===
        crate::session::set_global_default_ssh_key(
            store.default_ssh_key_mode,
            store.default_ssh_key_path.clone(),
        );
// === END: [2026-12-01] Инициализация глобального SSH-ключа по умолчанию ===
        let default_user = store.default_username.clone();
        let store_default_cred = store.default_rdp_credential_id.clone();
        let font_family = store.font_family.clone();
// === START: [2026-12-08] Загрузка мастер-пароля синхронизации и SFTP-пароля из vault.dat ===
        let sync_master_pw = load_vault_password("sync|master_password").unwrap_or_default();
        let sync_sftp_pw = load_vault_password("sync|sftp_password").unwrap_or_default();
// === END: [2026-12-08] Загрузка мастер-пароля синхронизации и SFTP-пароля из vault.dat ===
        Self::setup_fonts(&cc.egui_ctx, &font_family);
// === START: [2026-12-01] Настройка тач-допуска клика на Android (без синхронного set_window_flags в poll_events) ===
        #[cfg(target_os = "android")]
        {
            cc.egui_ctx.options_mut(|o| {
                o.input_options.max_click_dist = 18.0;
            });
        }
// === END: [2026-12-01] Настройка тач-допуска клика на Android (без синхронного set_window_flags в poll_events) ===

        let mut app = Self {
            profile_store: store,
            tabs: Vec::new(),
            active_tab_index: 0,
            pending_split: None,
            renaming_tab_index: None,
            renaming_tab_buf: String::new(),
            renaming_just_started: false,
            dragging_tab_index: None,
            show_quick_connect: false,
            quick_connect_just_opened: false,
            quick_connect_query: String::new(),
            quick_connect_username: default_user,
            quick_connect_port: "22".to_string(),
            quick_connect_password: String::new(),
            quick_connect_cisco: false,
            quick_connect_save: true,
            quick_connect_selected_idx: 0,
            quick_connect_protocol: ProtocolKind::Ssh,
            quick_connect_rdp_external: false,
            quick_connect_key_path: String::new(),
            key_picker_target: None,
            key_paste_target: None,
            key_paste_name: "id_ed25519".to_string(),
            key_paste_content: String::new(),
            key_paste_error: None,
            show_settings_modal: false,
            settings_tab: SettingsTab::Appearance,
            capturing_hotkey: None,
            editing_profile: None,
            editing_key_path: String::new(),
            editing_port_str: "22".to_string(),
            editing_delay_str: "0".to_string(),
            editing_rdp_width_str: "1280".to_string(),
            editing_rdp_height_str: "800".to_string(),
            editing_password_str: String::new(),
            rdp_notice: None,
            rdp_fullscreen: false,
            rdp_prev_mods: egui::Modifiers::NONE,
            profiles_filter: ProfileFilter::All,
            new_cred_label: String::new(),
            new_cred_domain: String::new(),
            new_cred_user: String::new(),
            new_cred_pass: String::new(),
            quick_connect_rdp_cred_id: store_default_cred,
            confirm_delete_profile: None,
            egui_ctx: cc.egui_ctx.clone(),
            suppress_terminal_input_frames: 0,
            checked_monitor_bounds: false,
            loaded_font_family: font_family,
            applied_visuals_sig: None,
            config_dirty_since: None,
            sftp_cached_width: 660.0,
            sftp_cached_width_sig: (String::new(), 0, 0, true, true, false),
            sftp_selected: HashSet::new(),
            sftp_filter: String::new(),
            show_sftp_mkdir: false,
            sftp_mkdir_name: String::new(),
            sftp_panel_gen: 0,
            sftp_last_sig: (String::new(), 0),
            selection_start: None,
            selection_end: None,
            is_selecting: false,
            startup_time: Instant::now(),
            restored_initial_window: false,
            top_bar_bottom_y: 42.0,
            touch_scroll_accum_y: 0.0,
            touch_scroll_vel_y: 0.0,
            android_extra_fn_row: false,
            vmod_ctrl: false,
            vmod_alt: false,
            vmod_cmd: false,
            vmod_shift: false,
            pending_virtual_events: Vec::new(),
            last_wake_count: macos_wake_count(),
            last_wall_time: SystemTime::now(),
            last_mono_time: Instant::now(),
            pending_wake_probe_at: None,
            rdp_pressed_keys: HashSet::new(),
            rdp_last_caps_lock: crate::rdp::local_caps_lock_state(),
            android_ru_layout: false,
            android_super_down: false,
            android_ctrl_left_down: false,
            android_ctrl_right_down: false,
            android_alt_down: false,
            android_shift_down: false,
            autocomplete_ui: terminal_pane::AutocompleteUiState::default(),
            sync_master_password: sync_master_pw,
            sync_sftp_password: sync_sftp_pw,
            sync_busy: false,
            sync_status: None,
            sync_rx: None,
            sync_merge_plan: None,
            sync_confirm_overwrite: false,
            sync_startup_checked: false,
            sync_github_token: crate::profile::load_vault_password("sync|github_token")
                .or_else(|| crate::profile::load_vault_password("sync:github_token"))
                .unwrap_or_default(),
            sync_auto_dirty_since: None,
            sync_show_backups_modal: false,
            sync_gist_revisions: Vec::new(),
            update_release_info: None,
            update_busy: false,
            update_status: None,
            update_rx: None,
            restarting_immediately: false,
// === START: [2026-12-18] Инициализация флага фокуса текстового поля для Android ===
            #[cfg(target_os = "android")]
            android_text_edit_was_focused: false,
// === END: [2026-12-18] Инициализация флага фокуса текстового поля для Android ===
// === START: [2026-12-18] Инициализация состояния кастомайзера доп. клавиш Android ===
            android_extra_keys_expanded: false,
            show_extra_keys_customizer: false,
            extra_keys_new_btn_label: String::new(),
            extra_keys_new_btn_text: String::new(),
// === END: [2026-12-18] Инициализация состояния кастомайзера доп. клавиш Android ===
// === START: [2026-12-18] Инициализация состояния левой боковой панели профилей ===
            profiles_sidebar_filter: String::new(),
            selected_sidebar_profile_id: None,
            folder_modal_mode: None,
            folder_modal_input: String::new(),
// === END: [2026-12-18] Инициализация состояния левой боковой панели профилей ===
            sftp_local_pane: sftp_panel::LocalSftpPaneState::default(),
            last_downloaded_update_path: None,
            port_forward_ui: port_forward_panel::PortForwardPanelState::default(),
        };

        let tabs_store = SavedTabsStore::load_with_legacy(&mut app.profile_store);
        if app.profile_store.restore_tabs_on_startup && !tabs_store.saved_tabs.is_empty() {
            let saved = tabs_store.saved_tabs;
            let saved_active = tabs_store.saved_active_tab;
            for tab in saved {
                if !tab.panes.is_empty() {
                    let mut panes = Vec::new();
                    for sp in &tab.panes {
                        let res = if let Some(prof) = &sp.profile {
                            let mut p = prof.clone();
                            apply_rdp_credential(&mut p, &app.profile_store);
                            if p.session_password.is_none() {
                                p.session_password = load_vault_password(&vault_key_for_profile(&p));
                            }
                            if p.protocol == ProtocolKind::Rdp {
                                Ok(Session::new_rdp(
                                    p,
                                    0,
                                    0,
                                    100,
                                    Some(cc.egui_ctx.clone()),
                                ))
                            } else {
                                Session::new_ssh(p, 120, 36)
                            }
                        } else {
                            Session::new_local_with_shell(120, 36, app.profile_store.windows_local_shell)
                        };
                        if let Ok(mut sess) = res {
                            sess.title = sp.title.clone();
// === START: [2026-12-08] Восстановление истории с точными метками времени (и миграция старого history_lines) ===
                            if !sp.history.is_empty() {
                                sess.terminal.load_saved_history(&sp.history);
                                crate::autocomplete::import_from_saved_history(&sess.host_tag(), &sp.history);
                            } else if !sp.history_lines.is_empty() {
                                let legacy: Vec<crate::profile::SavedHistoryLine> = sp
                                    .history_lines
                                    .iter()
                                    .map(|s| crate::profile::SavedHistoryLine {
                                        text: s.clone(),
                                        fmt: None,
                                        ts: None,
                                        cmd: false,
                                    })
                                    .collect();
                                sess.terminal.load_saved_history(&legacy);
                            }
// === END: [2026-12-08] Восстановление истории с точными метками времени (и миграция старого history_lines) ===
                            panes.push(sess);
                        }
                    }
                    if !panes.is_empty() {
                        let layout = tab
                            .layout
                            .as_ref()
                            .map(SplitNode::from_saved)
                            .unwrap_or(SplitNode::Leaf(0));
                        let active_pane = tab.active_pane.min(panes.len() - 1);
                        app.tabs.push(Tab {
                            title: tab.title,
                            panes,
                            layout,
                            active_pane,
                            broadcast_mode: BroadcastMode::Off,
                            broadcast_targets: HashSet::new(),
                        });
                    }
                } else {
                    let res = if let Some(mut prof) = tab.profile {
                        apply_rdp_credential(&mut prof, &app.profile_store);
                        if prof.session_password.is_none() {
                            prof.session_password = load_vault_password(&vault_key_for_profile(&prof));
                        }
                        if prof.protocol == ProtocolKind::Rdp {
                            Ok(Session::new_rdp(
                                prof,
                                0,
                                0,
                                100,
                                Some(cc.egui_ctx.clone()),
                            ))
                        } else {
                            Session::new_ssh(prof, 120, 36)
                        }
                    } else {
                        Session::new_local_with_shell(120, 36, app.profile_store.windows_local_shell)
                    };
                    if let Ok(mut sess) = res {
                        sess.title = tab.title;
// === START: [2026-12-08] Восстановление истории вкладки с точными метками времени ===
                        if !tab.history.is_empty() {
                            sess.terminal.load_saved_history(&tab.history);
                            crate::autocomplete::import_from_saved_history(&sess.host_tag(), &tab.history);
                        } else if !tab.history_lines.is_empty() {
                            let legacy: Vec<crate::profile::SavedHistoryLine> = tab
                                .history_lines
                                .iter()
                                .map(|s| crate::profile::SavedHistoryLine {
                                    text: s.clone(),
                                    fmt: None,
                                    ts: None,
                                    cmd: false,
                                })
                                .collect();
                            sess.terminal.load_saved_history(&legacy);
                        }
// === END: [2026-12-08] Восстановление истории вкладки с точными метками времени ===
                        app.tabs.push(Tab::from_session(sess));
                    }
                }
            }
            if !app.tabs.is_empty() {
                app.active_tab_index = saved_active.min(app.tabs.len() - 1);
            }
        }

        if app.tabs.is_empty() {
            if let Ok(mut sess) = Session::new_local_with_shell(120, 36, app.profile_store.windows_local_shell) {
                if cfg!(target_os = "windows") {
                    sess.title = app.profile_store.windows_local_shell.short_title().to_string();
                }
                app.tabs.push(Tab::from_session(sess));
            }
        }

        app
    }

    pub(super) fn mark_config_dirty(&mut self) {
        self.config_dirty_since = Some(Instant::now());
    }

    pub(super) fn save_config_now(&mut self) {
        self.config_dirty_since = None;
        let _ = self.profile_store.save();
    }

    // === START: [2026-12-09] Отметка изменений для авто-синхронизации и сброс при выходе ===
    pub(super) fn mark_sync_dirty(&mut self) {
        if self.profile_store.sync_config.auto_sync
            && !self.profile_store.sync_config.linked_file_readonly
        {
            self.sync_auto_dirty_since = Some(Instant::now());
        }
    }

    pub(super) fn save_synced_config_now(&mut self) {
        self.save_config_now();
        self.mark_sync_dirty();
    }

    pub(super) fn flush_auto_sync_on_exit(&mut self) {
        if self.sync_auto_dirty_since.take().is_none() {
            return;
        }
        let cfg = self.profile_store.sync_config.clone();
        if !cfg.auto_sync
            || cfg.linked_file_readonly
            || cfg.backend != crate::sync::SyncBackend::CloudOrFile
            || cfg.linked_file_path.trim().is_empty()
            || self.sync_master_password.chars().count() < crate::sync::MIN_MASTER_PASSWORD_LEN
        {
            return;
        }
        let bundle = crate::sync::build_local_bundle(&self.profile_store, cfg.include_secrets);
        let Ok(bytes) = crate::sync::encrypt_and_verify_bundle(&bundle, &self.sync_master_password) else {
            return;
        };
        let _ = crate::sync::save_local_sync_snapshot(&bytes, "exit");
        let res = if cfg.linked_file_path.starts_with("content://") {
            #[cfg(target_os = "android")]
            {
                match crate::android_read_sync_uri_bytes(&cfg.linked_file_path) {
                    Some(ex) => crate::sync::check_safe_auto_overwrite(
                        (!ex.is_empty()).then_some(ex.as_slice()),
                        &self.sync_master_password,
                        cfg.last_synced_hash.as_deref(),
                        self.profile_store.profiles.len(),
                    )
                    .and_then(|_| crate::android_write_sync_uri_bytes(&cfg.linked_file_path, &bytes)),
                    None => Err("Не удалось прочитать SAF-файл перед авто-записью".to_string()),
                }
            }
            #[cfg(not(target_os = "android"))]
            {
                Err("content:// URI поддерживается только на Android".to_string())
            }
        } else {
            let p = std::path::Path::new(&cfg.linked_file_path);
            let existing = if p.exists() {
                match std::fs::read(p) {
                    Ok(b) => Some(b),
                    Err(_) => return,
                }
            } else {
                None
            };
            crate::sync::check_safe_auto_overwrite(
                existing.as_deref(),
                &self.sync_master_password,
                cfg.last_synced_hash.as_deref(),
                self.profile_store.profiles.len(),
            )
            .and_then(|_| crate::sync::write_file_atomic_with_backups(p, &bytes))
        };
        if res.is_ok() {
            self.profile_store.sync_config.last_synced_at =
                Some(chrono::Local::now().timestamp());
            self.profile_store.sync_config.last_synced_hash =
                Some(crate::sync::bytes_sha256_hex(&bytes));
            self.save_config_now();
        }
    }
    // === END: [2026-12-09] Отметка изменений для авто-синхронизации и сброс при выходе ===

    pub(super) fn flush_pending_config_save(&mut self, force: bool) {
        if let Some(since) = self.config_dirty_since {
            if force || since.elapsed() >= Duration::from_millis(450) {
                self.config_dirty_since = None;
                let _ = self.profile_store.save();
            }
        }
    }

// === START: [2026-12-19] Портативная конфигурация шрифтов egui с Hack в Proportional для стрелок/шевронов на Android ===
    pub(super) fn build_portable_font_definitions() -> FontDefinitions {
        let mut fonts = FontDefinitions::default();
        if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
            let hack = "Hack".to_owned();
            if fonts.font_data.contains_key(&hack) && !family.contains(&hack) {
                family.push(hack);
            }
        }
        fonts
    }

    fn setup_fonts(ctx: &egui::Context, preferred: &str) {
        let mut fonts = Self::build_portable_font_definitions();
        let mut candidates: Vec<&str> = Vec::new();
        match preferred {
            "SF Mono" => candidates.push("/System/Library/Fonts/SFNSMono.ttf"),
            "Monaco" => candidates.push("/System/Library/Fonts/Monaco.ttf"),
            _ => candidates.push("/System/Library/Fonts/Menlo.ttc"),
        }
        candidates.extend_from_slice(&[
            "/System/Library/Fonts/Menlo.ttc",
            "/System/Library/Fonts/SFNSMono.ttf",
            "/System/Library/Fonts/Monaco.ttf",
            "/system/fonts/DroidSansMono.ttf",
            "/system/fonts/RobotoMono-Regular.ttf",
            "/system/fonts/CutiveMono.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
            "C:\\Windows\\Fonts\\consola.ttf",
        ]);

        for path in candidates {
            if let Ok(bytes) = std::fs::read(path) {
                fonts.font_data.insert(
                    "system_mono".to_owned(),
                    std::sync::Arc::new(FontData::from_owned(bytes)),
                );
                if let Some(family) = fonts.families.get_mut(&FontFamily::Monospace) {
                    family.insert(0, "system_mono".to_owned());
                }
                if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
                    family.push("system_mono".to_owned());
                }
                break;
            }
        }

// === START: [2026-12-13] Fallback-шрифты для редких Unicode-символов (Braille, символы UI) ===
        let fallback_candidates = [
            "/System/Library/Fonts/Apple Braille.ttf",
            "/System/Library/Fonts/Apple Symbols.ttf",
            "/system/fonts/NotoSansSymbols-Regular-Subsetted.ttf",
            "/system/fonts/NotoSansSymbols-Regular-Subsetted2.ttf",
            "C:\\Windows\\Fonts\\seguisym.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ];
        for (idx, path) in fallback_candidates.iter().enumerate() {
            if let Ok(bytes) = std::fs::read(path) {
                let name = format!("system_fallback_{idx}");
                fonts.font_data.insert(
                    name.clone(),
                    std::sync::Arc::new(FontData::from_owned(bytes)),
                );
                if let Some(family) = fonts.families.get_mut(&FontFamily::Monospace) {
                    family.push(name.clone());
                }
                if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
                    family.push(name);
                }
            }
        }
// === END: [2026-12-13] Fallback-шрифты для редких Unicode-символов (Braille, символы UI) ===
        ctx.set_fonts(fonts);
    }

    fn apply_ui_visuals(&mut self, ctx: &egui::Context) {
        let sig = (
            self.profile_store.theme,
            self.profile_store.ui_font_size.to_bits(),
        );
        if self.applied_visuals_sig == Some(sig) {
            return;
        }
        self.applied_visuals_sig = Some(sig);

        let palette = get_theme_palette(self.profile_store.theme);
        let mut visuals = egui::Visuals::dark();

        visuals.panel_fill = palette.ui_panel_bg;
        visuals.window_fill = palette.ui_bar_bg;
        visuals.extreme_bg_color = palette.bg;
        visuals.faint_bg_color = Color32::from_rgb(24, 27, 34);

        visuals.widgets.noninteractive.bg_fill = palette.ui_panel_bg;
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(241, 245, 249));
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(26, 29, 38);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(226, 232, 240));
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(42, 48, 62);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
        visuals.widgets.active.bg_fill = Color32::from_rgb(59, 130, 246);
        visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
        visuals.selection.bg_fill = Color32::from_rgb(37, 99, 235);
        visuals.selection.stroke = Stroke::new(1.0_f32, Color32::from_rgb(96, 165, 250));
        visuals.window_stroke = Stroke::new(1.0_f32, Color32::from_rgb(45, 52, 68));

        ctx.set_visuals(visuals);

        let ui_sz = self.profile_store.ui_font_size;
        let mut style = (*ctx.global_style()).clone();
        style.text_styles = [
            (TextStyle::Small, FontId::new((ui_sz - 2.0).max(10.0), FontFamily::Proportional)),
            (TextStyle::Body, FontId::new(ui_sz, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(ui_sz, FontFamily::Proportional)),
            (TextStyle::Heading, FontId::new(ui_sz + 3.0, FontFamily::Proportional)),
            (TextStyle::Monospace, FontId::new(ui_sz, FontFamily::Monospace)),
        ]
        .into();
// === START: [2026-12-01] Комфортные размеры и радиус нажатия виджетов для сенсорного экрана Android ===
        #[cfg(target_os = "android")]
        {
            style.interaction.interact_radius = 8.0;
            style.spacing.button_padding = Vec2::new(10.0, 6.0);
            style.spacing.interact_size.y = 32.0;
            style.spacing.item_spacing = Vec2::new(8.0, 6.0);
        }
// === END: [2026-12-01] Комфортные размеры и радиус нажатия виджетов для сенсорного экрана Android ===
        ctx.set_global_style(style);
    }

// === START: [2026-12-04] Точное восстановление и сохранение размера, позиции, maximized и fullscreen окна macOS ===
    fn sync_window_state(&mut self, ctx: &egui::Context) {
        #[cfg(not(target_os = "android"))]
        {
            if !self.restored_initial_window {
                self.restored_initial_window = true;
                // === START: [2026-12-18] Повторный стартовый ViewportCommand только для macOS (на Windows не сбиваем WS_MAXIMIZE/WGL) ===
                #[cfg(target_os = "macos")]
                {
                    let ws = self.profile_store.window_state.sanitized();
                    let zoom = ctx.zoom_factor().max(0.5);
                    if ws.fullscreen {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
                    } else if ws.maximized {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
                    } else {
                        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(
                            ws.width / zoom,
                            ws.height / zoom,
                        )));
                        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(Pos2::new(
                            ws.x / zoom,
                            ws.y / zoom,
                        )));
                    }
                }
                // === END: [2026-12-18] Повторный стартовый ViewportCommand только для macOS (на Windows не сбиваем WS_MAXIMIZE/WGL) ===
                return;
            }
            let grace_ms = if self.profile_store.window_state.fullscreen {
                1500
            } else {
                700
            };
            if self.startup_time.elapsed() < Duration::from_millis(grace_ms) {
                return;
            }
        }

        let (outer_rect, inner_rect, maximized_opt, fullscreen_opt, minimized_opt, monitor_size) =
            ctx.input(|i| {
                let vp = i.viewport();
                (
                    vp.outer_rect,
                    vp.inner_rect,
                    vp.maximized,
                    vp.fullscreen,
                    vp.minimized,
                    vp.monitor_size,
                )
            });

        if minimized_opt == Some(true) {
            return;
        }

        if !self.checked_monitor_bounds {
            if let (Some(mon), Some(rect)) = (monitor_size, outer_rect) {
                self.checked_monitor_bounds = true;
                let invalid = !rect.min.x.is_finite()
                    || !rect.min.y.is_finite()
                    || rect.min.x < -6000.0
                    || rect.min.y < -4000.0
                    || rect.min.x > 8000.0
                    || rect.min.y > 5000.0;
                if invalid {
                    let safe_x = (mon.x - rect.width()).max(40.0) * 0.5;
                    let safe_y = (mon.y - rect.height()).max(40.0) * 0.5;
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(Pos2::new(
                        safe_x, safe_y,
                    )));
                }
            }
        }

        let mut changed = false;
        if !self.rdp_fullscreen {
            if let Some(fs) = fullscreen_opt {
                if self.profile_store.window_state.fullscreen != fs {
                    self.profile_store.window_state.fullscreen = fs;
                    changed = true;
                }
            }
        }
        let is_fullscreen = self.profile_store.window_state.fullscreen || self.rdp_fullscreen;
        if !is_fullscreen {
            if let Some(max) = maximized_opt {
                if self.profile_store.window_state.maximized != max {
                    self.profile_store.window_state.maximized = max;
                    changed = true;
                }
            }
        }
        let is_maximized = self.profile_store.window_state.maximized;

        if !is_fullscreen && !is_maximized {
            let zoom = ctx.zoom_factor().max(0.5);
            if let Some(rect) = outer_rect {
                let x = rect.min.x * zoom;
                let y = rect.min.y * zoom;
                if x.is_finite()
                    && y.is_finite()
                    && x > -16000.0
                    && y > -16000.0
                    && ((self.profile_store.window_state.x - x).abs() > 2.0
                        || (self.profile_store.window_state.y - y).abs() > 2.0)
                {
                    self.profile_store.window_state.x = x;
                    self.profile_store.window_state.y = y;
                    changed = true;
                }
            }
            if let Some(rect) = inner_rect {
                let w = rect.width() * zoom;
                let h = rect.height() * zoom;
                if w >= 300.0
                    && h >= 300.0
                    && ((self.profile_store.window_state.width - w).abs() > 2.0
                        || (self.profile_store.window_state.height - h).abs() > 2.0)
                {
                    self.profile_store.window_state.width = w;
                    self.profile_store.window_state.height = h;
                    changed = true;
                }
            }
        }

        if changed {
            self.mark_config_dirty();
        }
    }
// === END: [2026-12-04] Точное восстановление и сохранение размера, позиции, maximized и fullscreen окна macOS ===

    pub(super) fn open_local_tab(&mut self) {
        self.open_local_tab_with_shell(self.profile_store.windows_local_shell);
    }

// === START: [2026-12-13] Открытие локальной вкладки с выбранной оболочкой Windows ===
    pub(super) fn open_local_tab_with_shell(&mut self, win_shell: WindowsLocalShell) {
        if let Ok(mut s) = Session::new_local_with_shell(120, 36, win_shell) {
            s.title = if cfg!(target_os = "windows") {
                win_shell.short_title().to_string()
            } else {
                "local".to_string()
            };
            self.tabs.push(Tab::from_session(s));
            self.active_tab_index = self.tabs.len().saturating_sub(1);
            self.clear_selection();
            self.save_tabs_state();
        }
    }
// === END: [2026-12-13] Открытие локальной вкладки с выбранной оболочкой Windows ===

    fn split_active_with_local(&mut self, horizontal: bool) {
        let win_shell = self.profile_store.windows_local_shell;
        if let Some(tab) = self.tabs.get_mut(self.active_tab_index) {
            if let Ok(mut s) = Session::new_local_with_shell(120, 36, win_shell) {
                s.title = if cfg!(target_os = "windows") {
                    win_shell.short_title().to_string()
                } else {
                    "local".to_string()
                };
                tab.split_active(horizontal, s);
                self.clear_selection();
                self.save_tabs_state();
            }
        }
    }

    pub(super) fn close_active_pane_or_tab(&mut self) {
        if self.tabs.is_empty() {
            return;
        }
        let close_tab = if let Some(tab) = self.tabs.get_mut(self.active_tab_index) {
            let idx = tab.active_pane;
            tab.close_pane(idx)
        } else {
            false
        };
        if close_tab {
            self.close_current_tab();
        } else {
            self.clear_selection();
            self.save_tabs_state();
        }
    }

    pub(super) fn close_current_tab(&mut self) {
        if self.tabs.is_empty() {
            return;
        }
        self.tabs.remove(self.active_tab_index);
        if self.active_tab_index >= self.tabs.len() && !self.tabs.is_empty() {
            self.active_tab_index = self.tabs.len() - 1;
        }
        self.clear_selection();
        self.save_tabs_state();
    }

    pub(super) fn clear_selection(&mut self) {
        self.selection_start = None;
        self.selection_end = None;
        self.is_selecting = false;
        self.touch_scroll_accum_y = 0.0;
        self.touch_scroll_vel_y = 0.0;
    }

    pub(super) fn copy_selection_to_clipboard(&self, ctx: &egui::Context) {
        if let (Some(start), Some(end)) = (self.selection_start, self.selection_end) {
            if let Some(tab) = self.tabs.get(self.active_tab_index) {
                if let Some(session) = tab.active_session() {
                    let text = session.terminal.get_selected_text(start, end);
                    if !text.is_empty() {
                        ctx.copy_text(text.clone());
// === START: [2026-12-01] Запись выделения в системный буфер обмена Android ===
                        #[cfg(target_os = "android")]
                        crate::android_clipboard_set(&text);
// === END: [2026-12-01] Запись выделения в системный буфер обмена Android ===
                        #[cfg(not(target_os = "android"))]
                        if let Ok(mut cb) = arboard::Clipboard::new() {
                            let _ = cb.set_text(text);
                        }
                    }
                }
            }
        }
    }

    fn insert_new_session(&mut self, session: Session, split_dir: Option<bool>) {
        if let Some(horizontal) = split_dir {
            if let Some(tab) = self.tabs.get_mut(self.active_tab_index) {
                tab.split_active(horizontal, session);
            } else {
                self.tabs.push(Tab::from_session(session));
                self.active_tab_index = self.tabs.len().saturating_sub(1);
            }
        } else {
            self.tabs.push(Tab::from_session(session));
            self.active_tab_index = self.tabs.len().saturating_sub(1);
        }
        self.clear_selection();
    }

    pub(super) fn create_session_for_profile(&mut self, mut profile: Profile) -> Option<Session> {
        if profile.protocol == ProtocolKind::Rdp {
            apply_rdp_credential(&mut profile, &self.profile_store);
        }
        if !self.quick_connect_password.is_empty() {
            profile.session_password = Some(self.quick_connect_password.clone());
            if self.quick_connect_save || profile.protocol == ProtocolKind::Rdp {
                save_vault_password(
                    &vault_key_for_profile(&profile),
                    &self.quick_connect_password,
                );
            }
        } else if profile.session_password.is_none() {
            profile.session_password = load_vault_password(&vault_key_for_profile(&profile));
        }

        if profile.protocol == ProtocolKind::Rdp {
            if profile.rdp_open_external {
                match launch_external_rdp(&profile) {
                    Ok(()) => {
                        self.rdp_notice = Some((
                            format!("🖥 RDP запущен во внешнем клиенте: {}", profile.host),
                            Instant::now(),
                        ));
                    }
                    Err(err) => {
                        self.rdp_notice = Some((format!("⚠ {err}"), Instant::now()));
                    }
                }
                None
            } else {
                let (init_w, init_h, init_scale) = if profile.rdp_auto_resize {
                    let sr = self.egui_ctx.content_rect();
                    let ppp = self.egui_ctx.pixels_per_point();
                    let g = crate::rdp::compute_rdp_target_geometry_with_mode(
                        (sr.width() - 6.0).max(320.0),
                        (sr.height() - 66.0).max(240.0),
                        ppp,
                        profile.rdp_quality,
                        profile.rdp_logical_scale,
                    );
                    (g.width, g.height, g.scale_pct)
                } else {
                    (profile.rdp_width, profile.rdp_height, 100)
                };
                Some(Session::new_rdp(
                    profile,
                    init_w,
                    init_h,
                    init_scale,
                    Some(self.egui_ctx.clone()),
                ))
            }
        } else {
            Session::new_ssh(profile, 120, 36).ok()
        }
    }

    pub(super) fn connect_with_profile(&mut self, profile: Profile) {
        let split_dir = self.pending_split.take();
        if let Some(s) = self.create_session_for_profile(profile) {
            self.insert_new_session(s, split_dir);
        }
        self.show_quick_connect = false;
        self.quick_connect_query.clear();
        self.quick_connect_password.clear();
        self.suppress_terminal_input_frames = 3;
        self.save_tabs_state();
    }

// === START: [2026-12-18] Пакетное открытие всех профилей каталога в пропорциональной сплит-вкладке ===
    pub(super) fn connect_profiles_in_split_tab(
        &mut self,
        tab_title: &str,
        profiles: Vec<Profile>,
    ) {
        const MAX_SPLIT_PANES_PER_FOLDER: usize = 16;
        let total = profiles.len();
        if total == 0 {
            return;
        }
        if total > MAX_SPLIT_PANES_PER_FOLDER {
            self.rdp_notice = Some((
                format!(
                    "⚠ В папке {total} профилей: в сплит-вкладке открыты первые {MAX_SPLIT_PANES_PER_FOLDER}"
                ),
                Instant::now(),
            ));
        }
        let mut sessions = Vec::new();
        for p in profiles.into_iter().take(MAX_SPLIT_PANES_PER_FOLDER) {
            if let Some(s) = self.create_session_for_profile(p) {
                sessions.push(s);
            }
        }
        if sessions.is_empty() {
            return;
        }
        let layout = tabs::SplitNode::balanced_grid(sessions.len());
        let tab = Tab {
            title: tab_title.to_string(),
            panes: sessions,
            layout,
            active_pane: 0,
            broadcast_mode: tabs::BroadcastMode::Off,
            broadcast_targets: std::collections::HashSet::new(),
        };
        self.tabs.push(tab);
        self.active_tab_index = self.tabs.len() - 1;
        self.suppress_terminal_input_frames = 3;
        self.save_tabs_state();
    }
// === END: [2026-12-18] Пакетное открытие всех профилей каталога в пропорциональной сплит-вкладке ===

// === START: [2026-12-04] Сохранение вкладок и истории по scrollback_lines в saved_tabs.json ===
    pub(super) fn save_tabs_state(&mut self) {
        let max_lines = self.profile_store.scrollback_lines;
        let tabs_store = SavedTabsStore {
            saved_tabs: self
                .tabs
                .iter()
                .map(|t| SavedTab {
                    title: t.title.clone(),
                    profile: None,
                    history_lines: Vec::new(),
                    history: Vec::new(),
                    panes: t.panes.iter().map(|p| p.to_saved_pane(max_lines)).collect(),
                    layout: Some(t.layout.to_saved()),
                    active_pane: t.active_pane,
                })
                .collect(),
            saved_active_tab: self.active_tab_index,
        };
        let _ = tabs_store.save();
    }
// === END: [2026-12-04] Сохранение вкладок и истории по scrollback_lines в saved_tabs.json ===
}

impl eframe::App for SshApp {
// === START: [2026-12-01] Перехват и нормализация ввода Android (IME, Cmd+Space EN/RU, Esc в полях, F1-F12) ===
    #[cfg(target_os = "android")]
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        use crate::profile::{AndroidFKeyModifier, PrimaryHotkeyModifier};
        use eframe::egui::{Event, Key, Modifiers};

        // === START: [2026-12-04] Синхронизация системной раскладки EN/RU из JNI ===
        if let Some(is_ru) = crate::take_android_layout_change() {
            self.android_ru_layout = is_ru;
        }
        // === END: [2026-12-04] Синхронизация системной раскладки EN/RU из JNI ===

        if !raw_input.focused {
            self.android_super_down = false;
            self.android_ctrl_left_down = false;
            self.android_ctrl_right_down = false;
            self.android_alt_down = false;
            self.android_shift_down = false;
        }

        let is_text_modal = self.show_quick_connect
            || self.show_settings_modal
            || self.editing_profile.is_some()
            || self.renaming_tab_index.is_some()
            || self.show_sftp_mkdir
            || self.sftp_local_pane.modal.is_some()
            || self.key_paste_target.is_some()
            || self.sync_merge_plan.is_some()
            || self.sync_show_backups_modal
// === START: [2026-12-15] Удержание фокуса терминала/RDP при нажатии ↑/Tab и отказ от egui_wants_keyboard_input для кнопок ===
            || ctx.text_edit_focused();
// === END: [2026-12-15] Удержание фокуса терминала/RDP при нажатии ↑/Tab и отказ от egui_wants_keyboard_input для кнопок ===
        let primary_mod = self.profile_store.hotkeys.primary_modifier;
        let fkey_mod = self.profile_store.hotkeys.android_fkey_modifier;

        let orig = std::mem::take(&mut raw_input.events);
        let mut out = Vec::with_capacity(orig.len() + 8);
        let mut suppress_next_text = false;
        let mut replace_next_text: Option<String> = None;

        for ev in orig {
            if !matches!(ev, Event::Text(_)) {
                if let Some(rep) = replace_next_text.take() {
                    out.push(Event::Text(rep));
                }
            }
            match ev {
                Event::Key {
                    mut key,
                    mut physical_key,
                    pressed,
                    repeat,
                    mut modifiers,
                } => {
                    suppress_next_text = false;
                    replace_next_text = None;

                    let phys = physical_key.unwrap_or(key);
                    match phys {
                        Key::SuperLeft | Key::SuperRight => self.android_super_down = pressed,
                        Key::ControlLeft => self.android_ctrl_left_down = pressed,
                        Key::ControlRight => self.android_ctrl_right_down = pressed,
                        Key::AltLeft | Key::AltRight => self.android_alt_down = pressed,
                        Key::ShiftLeft | Key::ShiftRight => self.android_shift_down = pressed,
                        _ => {}
                    }

                    let super_now = self.android_super_down || modifiers.mac_cmd;
                    let ctrl_now =
                        self.android_ctrl_left_down || self.android_ctrl_right_down || modifiers.ctrl;
                    let ctrl_right_now = self.android_ctrl_right_down;
                    let alt_now = self.android_alt_down || modifiers.alt;
                    let shift_now = self.android_shift_down || modifiers.shift;

                    // 1. Command (Super) + Пробел -> переключение раскладки EN <-> RU
                    if phys == Key::Space && super_now && !ctrl_now && !alt_now {
                        if pressed && !repeat {
                            self.android_ru_layout = !self.android_ru_layout;
                        }
                        suppress_next_text = pressed;
                        continue;
                    }

                    // 2. Клавиша esc/Backquote без Shift/Ctrl/Alt/Super в текстовых полях/модалках -> Esc без символа ` / ё
                    if (phys == Key::Backtick || key == Key::Backtick)
                        && is_text_modal
                        && !shift_now
                        && !ctrl_now
                        && !alt_now
                        && !super_now
                    {
                        key = Key::Escape;
                        physical_key = Some(Key::Escape);
                        suppress_next_text = pressed;
                        out.push(Event::Key {
                            key,
                            physical_key,
                            pressed,
                            repeat,
                            modifiers: Modifiers::NONE,
                        });
                        continue;
                    }

                    // 3. F1-F12 по выбранному модификатору (по умолчанию Правый Ctrl + 1..0/-/=)
                    let fkey_trigger = match fkey_mod {
                        AndroidFKeyModifier::Command => super_now && !ctrl_now && !alt_now,
                        AndroidFKeyModifier::Alt => {
                            primary_mod != PrimaryHotkeyModifier::Alt
                                && alt_now
                                && !ctrl_now
                                && !super_now
                        }
                        AndroidFKeyModifier::CtrlAlt => alt_now && ctrl_now && !super_now,
                        AndroidFKeyModifier::RightCtrl => {
                            ctrl_right_now && !alt_now && !super_now
                        }
                    };
                    if fkey_trigger {
                        if let Some(fk) = hotkeys::alt_key_to_fkey(phys) {
                            key = fk;
                            physical_key = Some(fk);
                            modifiers = Modifiers {
                                shift: shift_now,
                                ..Modifiers::NONE
                            };
                            suppress_next_text = pressed;
                            out.push(Event::Key {
                                key,
                                physical_key,
                                pressed,
                                repeat,
                                modifiers,
                            });
                            continue;
                        }
                    }

                    // 3b. Command + стрелки и Alt + стрелки (без Shift) -> PageUp/PageDown/Home/End (+ Alt+Backspace -> Delete)
                    if super_now && !ctrl_now && !alt_now {
                        let mapped_nav = match phys {
                            Key::ArrowUp => Some(Key::PageUp),
                            Key::ArrowDown => Some(Key::PageDown),
                            Key::ArrowLeft => Some(Key::Home),
                            Key::ArrowRight => Some(Key::End),
                            Key::PageUp | Key::PageDown | Key::Home | Key::End => Some(phys),
                            _ => None,
                        };
                        if let Some(nav_key) = mapped_nav {
                            suppress_next_text = pressed;
                            out.push(Event::Key {
                                key: nav_key,
                                physical_key: Some(nav_key),
                                pressed,
                                repeat,
                                modifiers: Modifiers {
                                    shift: shift_now,
                                    ..Modifiers::NONE
                                },
                            });
                            continue;
                        }
                    }
                    // === START: [2026-12-04] Alt+стрелки и Alt+Backspace работают даже при primary_modifier = Alt ===
                    if alt_now && !ctrl_now && !super_now && !shift_now {
                        let mapped_nav = match phys {
                            Key::ArrowUp => Some(Key::PageUp),
                            Key::ArrowDown => Some(Key::PageDown),
                            Key::ArrowLeft => Some(Key::Home),
                            Key::ArrowRight => Some(Key::End),
                            Key::Backspace => Some(Key::Delete),
                            _ => None,
                        };
                        if let Some(nav_key) = mapped_nav {
                            suppress_next_text = pressed;
                            out.push(Event::Key {
                                key: nav_key,
                                physical_key: Some(nav_key),
                                pressed,
                                repeat,
                                modifiers: Modifiers::NONE,
                            });
                            continue;
                        }
                    }
                    // === END: [2026-12-04] Alt+стрелки и Alt+Backspace работают даже при primary_modifier = Alt ===

                    // 4. Подавляем паразитный Text от Ctrl/Alt/Command-сочетаний, иначе перекодируем EN/RU по physical_key
                    if super_now || ctrl_now || alt_now {
                        suppress_next_text = pressed;
                    } else if pressed {
                        if let Some(ch) = hotkeys::map_physical_key_char(phys, shift_now, self.android_ru_layout) {
                            replace_next_text = Some(ch.to_string());
                        }
                    }

                    // Подставляем физическую клавишу вместо устаревшего key от кэша KeyCharacterMap
                    if matches!(
                        phys,
                        Key::A | Key::B | Key::C | Key::D | Key::E | Key::F | Key::G | Key::H
                            | Key::I | Key::J | Key::K | Key::L | Key::M | Key::N | Key::O | Key::P
                            | Key::Q | Key::R | Key::S | Key::T | Key::U | Key::V | Key::W | Key::X
                            | Key::Y | Key::Z | Key::Num0 | Key::Num1 | Key::Num2 | Key::Num3
                            | Key::Num4 | Key::Num5 | Key::Num6 | Key::Num7 | Key::Num8 | Key::Num9
                            | Key::Minus | Key::Equals | Key::OpenBracket | Key::CloseBracket
                            | Key::Semicolon | Key::Quote | Key::Comma | Key::Period | Key::Slash
                            | Key::Backslash | Key::Backtick
                    ) {
                        key = phys;
                    }

                    out.push(Event::Key {
                        key,
                        physical_key,
                        pressed,
                        repeat,
                        modifiers,
                    });
                }
                Event::Text(text) => {
                    if suppress_next_text {
                        suppress_next_text = false;
                        replace_next_text = None;
                        continue;
                    }
                    if let Some(rep) = replace_next_text.take() {
                        out.push(Event::Text(rep));
                    } else {
                        out.push(Event::Text(text));
                    }
                }
                other => {
                    suppress_next_text = false;
                    replace_next_text = None;
                    out.push(other);
                }
            }
        }
        if let Some(rep) = replace_next_text.take() {
            out.push(Event::Text(rep));
        }

        // 5. Мгновенные события от экранной клавиатуры Android (ImeBridgeView)
        for ime_ev in crate::take_android_ime_events() {
            match ime_ev {
                crate::AndroidImeEvent::CommitText(txt) => {
                    if txt == "\n" {
                        out.push(Event::Key {
                            key: Key::Enter,
                            physical_key: Some(Key::Enter),
                            pressed: true,
                            repeat: false,
                            modifiers: Modifiers::NONE,
                        });
                        out.push(Event::Key {
                            key: Key::Enter,
                            physical_key: Some(Key::Enter),
                            pressed: false,
                            repeat: false,
                            modifiers: Modifiers::NONE,
                        });
                    } else {
                        if (self.vmod_ctrl || self.vmod_alt || self.vmod_cmd)
                            && txt.chars().count() == 1
                        {
                            if let Some(ch) = txt.chars().next() {
                                if let Some(k) = hotkeys::ascii_char_to_key(ch) {
                                    let mods = Modifiers {
                                        ctrl: self.vmod_ctrl,
                                        alt: self.vmod_alt,
                                        mac_cmd: self.vmod_cmd,
                                        command: self.vmod_cmd,
                                        shift: self.vmod_shift || ch.is_ascii_uppercase(),
                                    };
                                    out.push(Event::Key {
                                        key: k,
                                        physical_key: Some(k),
                                        pressed: true,
                                        repeat: false,
                                        modifiers: mods,
                                    });
                                    out.push(Event::Key {
                                        key: k,
                                        physical_key: Some(k),
                                        pressed: false,
                                        repeat: false,
                                        modifiers: mods,
                                    });
                                    self.vmod_ctrl = false;
                                    self.vmod_alt = false;
                                    self.vmod_cmd = false;
                                    self.vmod_shift = false;
                                    continue;
                                }
                            }
                        }
                        out.push(Event::Text(txt));
                    }
                }
                crate::AndroidImeEvent::Backspace(count) => {
                    for _ in 0..count.min(32) {
                        out.push(Event::Key {
                            key: Key::Backspace,
                            physical_key: Some(Key::Backspace),
                            pressed: true,
                            repeat: false,
                            modifiers: Modifiers::NONE,
                        });
                        out.push(Event::Key {
                            key: Key::Backspace,
                            physical_key: Some(Key::Backspace),
                            pressed: false,
                            repeat: false,
                            modifiers: Modifiers::NONE,
                        });
                    }
                }
            }
        }

        // 6. Спецклавиши из JNI (Home/End/PageUp/PageDown от KeyMapper/dispatchKeyEvent)
        for sk in crate::take_android_special_keys() {
            let mapped = match sk.key_code {
                122 => Some(Key::Home),
                123 => Some(Key::End),
                92 => Some(Key::PageUp),
                93 => Some(Key::PageDown),
                112 => Some(Key::Delete),
                124 => Some(Key::Insert),
                61 => Some(Key::Tab),
                111 => Some(Key::Escape),
                19 => Some(Key::ArrowUp),
                20 => Some(Key::ArrowDown),
                21 => Some(Key::ArrowLeft),
                22 => Some(Key::ArrowRight),
                131 => Some(Key::F1),
                132 => Some(Key::F2),
                133 => Some(Key::F3),
                134 => Some(Key::F4),
                135 => Some(Key::F5),
                136 => Some(Key::F6),
                137 => Some(Key::F7),
                138 => Some(Key::F8),
                139 => Some(Key::F9),
                140 => Some(Key::F10),
                141 => Some(Key::F11),
                142 => Some(Key::F12),
                _ => None,
            };
            if let Some(k) = mapped {
                let mods = Modifiers {
                    shift: sk.shift,
                    ..Modifiers::NONE
                };
                out.push(Event::Key {
                    key: k,
                    physical_key: Some(k),
                    pressed: true,
                    repeat: false,
                    modifiers: mods,
                });
                out.push(Event::Key {
                    key: k,
                    physical_key: Some(k),
                    pressed: false,
                    repeat: false,
                    modifiers: mods,
                });
            }
        }

        // 7. Виртуальные события от экранной панели быстрых клавиш (Extra Keys Bar)
        if !self.pending_virtual_events.is_empty() {
            out.append(&mut self.pending_virtual_events);
        }

        raw_input.events = out;
    }
// === END: [2026-12-01] Перехват и нормализация ввода Android (IME, Cmd+Space EN/RU, Esc в полях, F1-F12) ===

// === START: [2026-12-15] Адаптация App::on_exit под wgpu на macOS/Android и glow на Windows/Linux ===
    #[cfg(any(target_os = "macos", target_os = "android"))]
    fn on_exit(&mut self) {
        self.save_tabs_state();
        self.flush_pending_config_save(true);
        if !self.restarting_immediately {
            self.flush_auto_sync_on_exit();
        }
    }

    #[cfg(not(any(target_os = "macos", target_os = "android")))]
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_tabs_state();
        self.flush_pending_config_save(true);
        if !self.restarting_immediately {
            self.flush_auto_sync_on_exit();
        }
    }
// === END: [2026-12-15] Адаптация App::on_exit под wgpu на macOS/Android и glow на Windows/Linux ===

// === START: [2026-11-30] Адаптация eframe::App::ui под egui/eframe 0.37 ===
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = &ui.ctx().clone();
        // === START: [2026-12-15] Прозрачный рестарт Windows OpenGL (glow) при реконнекте RDP ===
        #[cfg(target_os = "windows")]
        if crate::take_windows_gl_restart_req() {
            self.save_tabs_state();
            self.flush_pending_config_save(true);
            crate::mark_windows_gl_restarting();
            self.restarting_immediately = true;
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).spawn();
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        // === END: [2026-12-15] Прозрачный рестарт Windows OpenGL (glow) при реконнекте RDP ===
// === START: [2026-12-01] Приём Esc и результата системного выбора ключа Android в начале кадра ===
        #[cfg(target_os = "android")]
        {
            if crate::take_android_save_tabs_req() {
                self.save_tabs_state();
                self.flush_pending_config_save(true);
                self.flush_auto_sync_on_exit();
            }
            crate::latch_android_escape_frame();
            if let Some(path) = crate::take_android_picked_key_path() {
                if let Some(target) = self.key_picker_target.take() {
                    self.apply_picked_key_path(target, path);
                }
            }
            let sftp_uploads = crate::take_android_sftp_uploads();
            if !sftp_uploads.is_empty() {
                if let Some(tab) = self.tabs.get_mut(self.active_tab_index) {
                    if let Some(session) = tab.active_session_mut() {
                        if session.is_ssh() {
                            let was_open = session.sftp_open;
                            if !was_open {
                                session.sftp_open = true;
                                session.open_sftp_at_terminal_cwd();
                            }
                            let cwd = if was_open {
                                session
                                    .sftp_state
                                    .lock()
                                    .map(|s| s.cwd.clone())
                                    .unwrap_or_default()
                            } else {
                                String::new()
                            };
                            session.request_sftp_upload_items(sftp_uploads, cwd);
                        }
                    }
                }
            }
        }
// === END: [2026-12-01] Приём Esc и результата системного выбора ключа Android в начале кадра ===
        self.apply_ui_visuals(ctx);

// === START: [2026-11-30] Детект пробуждения после сна и внеочередная проверка SSH-сессий ===
        let wake_cnt = macos_wake_count();
        let now_wall = SystemTime::now();
        let now_mono = Instant::now();
        let wall_jump = now_wall.duration_since(self.last_wall_time).unwrap_or_default();
        let mono_jump = now_mono.saturating_duration_since(self.last_mono_time);
        if wake_cnt != self.last_wake_count || wall_jump > mono_jump + Duration::from_secs(15) {
            self.pending_wake_probe_at = Some(now_mono + Duration::from_secs(2));
        }
        self.last_wake_count = wake_cnt;
        self.last_wall_time = now_wall;
        self.last_mono_time = now_mono;

        if let Some(at) = self.pending_wake_probe_at {
            if now_mono >= at {
                self.pending_wake_probe_at = None;
                let auto_enabled = self.profile_store.ssh_auto_reconnect;
                for tab in &mut self.tabs {
                    for pane in &mut tab.panes {
                        pane.probe_keepalive(auto_enabled);
                    }
                }
            }
        }
// === END: [2026-11-30] Детект пробуждения после сна и внеочередная проверка SSH-сессий ===

        let app_focused = ctx.input(|i| i.focused);
        let notify_cfg = self.profile_store.notify_config();
        let ssh_auto_reconnect = self.profile_store.ssh_auto_reconnect;
        for i in 0..self.tabs.len() {
            let is_active = i == self.active_tab_index;
            self.tabs[i].poll_all(is_active, app_focused, &notify_cfg, ssh_auto_reconnect);
            for pane in &self.tabs[i].panes {
                if let Some(rdp) = pane.rdp_ref() {
                    rdp.set_visible(is_active);
                }
            }
        }

        if (ctx.zoom_factor() - self.profile_store.ui_scale).abs() > 0.005 {
            ctx.set_zoom_factor(self.profile_store.ui_scale);
        }

        if self.loaded_font_family != self.profile_store.font_family {
            self.loaded_font_family = self.profile_store.font_family.clone();
            Self::setup_fonts(ctx, &self.loaded_font_family);
        }

        self.sync_window_state(ctx);

        if self.suppress_terminal_input_frames > 0 {
            self.suppress_terminal_input_frames -= 1;
        }

        let palette = get_theme_palette(self.profile_store.theme);
        let term_id = Id::unique("terminal_canvas");
        let modal_open = self.show_quick_connect
            || self.confirm_delete_profile.is_some()
            || self.show_settings_modal
            || self.editing_profile.is_some()
            || self.renaming_tab_index.is_some()
            || self.show_sftp_mkdir
            || self.sftp_local_pane.modal.is_some()
            || (cfg!(not(target_os = "android")) && self.key_picker_target.is_some())
            || self.key_paste_target.is_some()
            || self.sync_merge_plan.is_some()
            || self.sync_show_backups_modal
            || self.show_extra_keys_customizer
            || self.folder_modal_mode.is_some();

// === START: [2026-12-15] Удержание фокуса терминала/RDP при нажатии ↑/Tab и отказ от egui_wants_keyboard_input для кнопок ===
        let wants_kb_elsewhere = ctx.text_edit_focused()
            && ctx.memory(|m| m.focused()) != Some(term_id);

        self.handle_global_shortcuts(ctx, modal_open, wants_kb_elsewhere);

// === START: [2026-12-19] Глобальное отслеживание фокуса текстовых полей для открытия клавиатуры на Android ===
        #[cfg(target_os = "android")]
        {
            let text_focused =
                ctx.text_edit_focused() && ctx.memory(|m| m.focused()) != Some(term_id);
            if text_focused && !self.android_text_edit_was_focused {
                crate::android_show_soft_keyboard();
            }
            self.android_text_edit_was_focused = text_focused;
        }
// === END: [2026-12-19] Глобальное отслеживание фокуса текстовых полей для открытия клавиатуры на Android ===

        let active_rdp_auth = self
            .tabs
            .get(self.active_tab_index)
            .and_then(|t| t.active_session())
            .and_then(|s| s.rdp_ref())
            .map(|r| {
                let st = r.get_status();
                matches!(st, RdpStatus::NeedPassword)
                    || matches!(st, RdpStatus::Error(e) if crate::session::is_rdp_auth_error(&e))
            })
            .unwrap_or(false);

        if !modal_open && self.is_dual_pane_sftp_active() {
            let sftp_focus_id = Id::unique("sftp_dual_pane_focus");
            if !wants_kb_elsewhere {
                ctx.memory_mut(|m| lock_terminal_focus(m, sftp_focus_id));
            } else {
                let tab_in_sftp_edit = ctx.input_mut(|i| {
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Tab)
                        || i.consume_key(egui::Modifiers::SHIFT, egui::Key::Tab)
                });
                if tab_in_sftp_edit {
                    self.sftp_local_pane.active_is_remote =
                        !self.sftp_local_pane.active_is_remote;
                    self.sftp_local_pane.mobile_show_remote =
                        self.sftp_local_pane.active_is_remote;
                    ctx.memory_mut(|m| lock_terminal_focus(m, sftp_focus_id));
                } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
                {
                    #[cfg(target_os = "android")]
                    crate::consume_android_escape_frame();
                    ctx.memory_mut(|m| lock_terminal_focus(m, sftp_focus_id));
                }
            }
        }

        if !modal_open
            && !wants_kb_elsewhere
            && !active_rdp_auth
            && !self.is_dual_pane_sftp_active()
            && !self.tabs.is_empty()
        {
            ctx.memory_mut(|m| lock_terminal_focus(m, term_id));
        }
// === END: [2026-12-15] Удержание фокуса терминала/RDP при нажатии ↑/Tab и отказ от egui_wants_keyboard_input для кнопок ===

        let active_is_rdp = self
            .tabs
            .get(self.active_tab_index)
            .and_then(|t| t.active_session())
            .map(|s| s.is_rdp())
            .unwrap_or(false);
        if self.rdp_fullscreen && !active_is_rdp {
            self.rdp_fullscreen = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }

        if !self.rdp_fullscreen {
            self.render_top_bar(ui, &palette);
// === START: [2026-12-18] Отрисовка левой боковой панели профилей (mRemoteNG-style) ===
            self.render_profiles_sidebar(ui, &palette);
// === END: [2026-12-18] Отрисовка левой боковой панели профилей (mRemoteNG-style) ===
        }

        if self.show_quick_connect {
            self.render_quick_connect_modal(ctx);
        }
        if self.show_settings_modal {
            self.render_settings_modal(ctx);
        }
// === START: [2026-12-18] Рендер модалки кастомайзера доп. клавиш Android ===
        extra_keys::render_extra_keys_customizer_modal(self, ctx);
// === END: [2026-12-18] Рендер модалки кастомайзера доп. клавиш Android ===
// === START: [2026-12-18] Рендер модалки создания/переименования папки профилей ===
        self.render_folder_modal(ctx);
// === END: [2026-12-18] Рендер модалки создания/переименования папки профилей ===
        if self.editing_profile.is_some() {
            self.render_profile_editor_modal(ctx);
        }
// === START: [2026-12-01] Модальные окна выбора и импорта приватного SSH-ключа ===
        if self.key_picker_target.is_some() || self.key_paste_target.is_some() {
            self.render_key_modals(ctx);
        }
// === END: [2026-12-01] Модальные окна выбора и импорта приватного SSH-ключа ===

// === START: [2026-12-08] Обработка фоновых событий синхронизации, SAF-пикера и окна Diff & Merge ===
        #[cfg(target_os = "android")]
        if let Some((uri, name, writable)) = crate::take_android_sync_uri_picked() {
            self.profile_store.sync_config.linked_file_path = uri;
            self.profile_store.sync_config.linked_file_label = name;
            self.profile_store.sync_config.linked_file_readonly = !writable;
            self.save_config_now();
            self.sync_status = Some((
                if writable {
                    "✔ Файл синхронизации привязан".to_string()
                } else {
                    "⚠ Файл привязан только для чтения (SAF). Для записи используйте «Создать новый»".to_string()
                },
                !writable,
            ));
        }

        if let Some(dirty_at) = self.sync_auto_dirty_since {
            if dirty_at.elapsed() >= Duration::from_secs(3)
                && !self.sync_busy
                && self.profile_store.sync_config.auto_sync
                && !self.profile_store.sync_config.linked_file_readonly
                && self.sync_master_password.chars().count() >= crate::sync::MIN_MASTER_PASSWORD_LEN
            {
                self.sync_auto_dirty_since = None;
                self.start_sync_push_ex(true);
            }
        }

        if !self.sync_startup_checked && self.startup_time.elapsed() >= Duration::from_secs(2) {
            self.sync_startup_checked = true;
            if self.profile_store.sync_config.check_on_startup
                && self.sync_master_password.chars().count() >= crate::sync::MIN_MASTER_PASSWORD_LEN
            {
                self.start_sync_pull_and_diff(true);
            }
        }

        // === START: [2026-12-15] Опрос отдельного канала update_rx для проверки/установки обновлений ===
        if let Some(rx) = &self.update_rx {
            if let Ok(ev) = rx.try_recv() {
                self.update_busy = false;
                self.update_rx = None;
                match ev {
                    SyncBgEvent::ReleaseChecked(info) => {
                        self.update_release_info = Some(info);
                    }
                    SyncBgEvent::UpdateFinished(outcome) => match outcome {
                        crate::sync::SelfUpdateOutcome::RestartRequired => {
                            self.restarting_immediately = true;
                            self.save_config_now();
                            self.save_tabs_state();
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        crate::sync::SelfUpdateOutcome::DownloadedTo(path) => {
                            self.last_downloaded_update_path = Some(path.clone());
                            self.update_status =
                                Some((format!("✔ Пакет обновления сохранён: {path}"), false));
                        }
                    },
                    SyncBgEvent::Error(err) => {
                        self.update_status = Some((format!("⚠ {err}"), true));
                    }
                    _ => {}
                }
            }
        }
        // === END: [2026-12-15] Опрос отдельного канала update_rx для проверки/установки обновлений ===

        if let Some(rx) = &self.sync_rx {
            if let Ok(ev) = rx.try_recv() {
                self.sync_busy = false;
                self.sync_rx = None;
                match ev {
                    SyncBgEvent::LoadedBundle {
                        bundle,
                        write_back,
                        remote_hash,
                    } => {
                        if let Some(h) = remote_hash {
                            self.profile_store.sync_config.last_synced_hash = Some(h);
                            self.save_config_now();
                        }
                        let plan = crate::sync::build_merge_plan(
                            &self.profile_store,
                            *bundle,
                            write_back,
                        );
                        if plan.is_empty() {
                            // === START: [2026-12-14] Обратная выгрузка локальных удалений команд при пустом входящем diff ===
                            if plan.needs_write_back()
                                && !self.profile_store.sync_config.linked_file_readonly
                            {
                                self.start_sync_push();
                            } else {
                                self.sync_status = Some((
                                    "✔ Все данные идентичны, изменений не требуется".to_string(),
                                    false,
                                ));
                            }
                            // === END: [2026-12-14] Обратная выгрузка локальных удалений команд при пустом входящем diff ===
                        } else {
                            self.sync_merge_plan = Some(plan);
                        }
                    }
                    SyncBgEvent::UploadedOk {
                        msg,
                        new_hash,
                        new_gist_id,
                    } => {
                        self.profile_store.sync_config.last_synced_at =
                            Some(chrono::Local::now().timestamp());
                        self.profile_store.sync_config.last_synced_hash = Some(new_hash);
                        if let Some(gid) = new_gist_id {
                            if !gid.is_empty() {
                                self.profile_store.sync_config.gist_id = gid;
                            }
                        }
                        self.save_config_now();
                        self.sync_status = Some((msg, false));
                    }
                    SyncBgEvent::NoRemoteFile(msg) => {
                        self.sync_status = Some((msg, false));
                    }
                    SyncBgEvent::GistRevisions(revs) => {
                        self.sync_gist_revisions = revs;
                        self.sync_status = Some((
                            "✔ История ревизий Gist загружена".to_string(),
                            false,
                        ));
                    }
                    SyncBgEvent::ReleaseChecked(info) => {
                        self.update_release_info = Some(info);
                    }
                    SyncBgEvent::UpdateFinished(outcome) => match outcome {
                        crate::sync::SelfUpdateOutcome::RestartRequired => {
                            self.save_config_now();
                            self.save_tabs_state();
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        crate::sync::SelfUpdateOutcome::DownloadedTo(path) => {
                            self.sync_status = Some((format!("✔ Пакет обновления сохранён: {path}"), false));
                        }
                    },
                    SyncBgEvent::Error(err) => {
                        self.sync_status = Some((format!("⚠ {err}"), true));
                    }
                }
            }
        }

        if self.sync_merge_plan.is_some() {
            self.render_sync_merge_modal(ctx);
        }
        if self.sync_show_backups_modal {
            self.render_sync_backups_modal(ctx);
        }
// === END: [2026-12-08] Обработка фоновых событий синхронизации, SAF-пикера и окна Diff & Merge ===

        let dropped_files = ctx.input(|i| i.raw.dropped_files.clone());
        if !dropped_files.is_empty() {
            if let Some(tab) = self.tabs.get_mut(self.active_tab_index) {
                if let Some(session) = tab.active_session_mut() {
                    if session.is_ssh() {
                        let was_open = session.sftp_open;
                        if !was_open {
                            session.sftp_open = true;
                            session.open_sftp_at_terminal_cwd();
                        }
                        let cwd = if was_open {
                            session
                                .sftp_state
                                .lock()
                                .map(|s| s.cwd.clone())
                                .unwrap_or_default()
                        } else {
                            String::new()
                        };
                        let paths: Vec<_> = dropped_files
                            .into_iter()
                            .map(|df| df.path().to_path_buf())
                            .collect();
                        if !paths.is_empty() {
                            session.request_sftp_upload_items(paths, cwd);
                        }
                    }
                }
            }
        }

        self.render_sftp_panel(ui);
// === START: [2026-12-19] Передача палитры в панель SSH-пробросов портов ===
        self.render_port_forward_panel(ui, &palette);
// === END: [2026-12-19] Передача палитры в панель SSH-пробросов портов ===

        #[cfg(target_os = "android")]
        self.render_android_extra_keys_bar(ui, &palette);

        let font_size = self.profile_store.font_size;
        let mut sel_start = self.selection_start;
        let mut sel_end = self.selection_end;
        let mut is_selecting = self.is_selecting;
        let suppress_input = self.suppress_terminal_input_frames > 0;
        let primary_mod = self.profile_store.hotkeys.primary_modifier;
        let rdp_fs_hotkey_label = self
            .profile_store
            .hotkeys
            .rdp_fullscreen
            .display_label_for(primary_mod);

        let mut close_tab_after = false;
        let mut save_tabs_after = false;
        let mut split_local_after: Option<bool> = None;
        let mut split_ssh_after: Option<bool> = None;
        let mut dup_ssh_after: Option<(Profile, bool)> = None;
        let mut save_rdp_stretch_after: Option<(String, bool)> = None;
        let mut save_rdp_quality_after: Option<(String, RdpQuality)> = None;
// === START: [2026-12-15] Запросы сохранения rdp_sharp_text и rdp_logical_scale ===
        let mut save_rdp_sharp_after: Option<(String, bool)> = None;
        let mut save_rdp_logical_scale_after: Option<(String, bool)> = None;
// === END: [2026-12-15] Запросы сохранения rdp_sharp_text и rdp_logical_scale ===
        let mut sync_dirty_after = false;

        let total_tabs = self.tabs.len();
// === START: [2026-12-18] Отрисовка двухпанельного SFTP-менеджера вместо терминала при активном режиме Far/TC ===
        if self.is_dual_pane_sftp_active() {
            let frame = egui::Frame::NONE.fill(palette.bg).inner_margin(egui::Margin::same(6));
            egui::CentralPanel::default().frame(frame).show(ui, |ui| {
                self.render_dual_pane_sftp(ui, &palette);
            });
        } else if let Some(tab) = self.tabs.get_mut(self.active_tab_index) {
// === END: [2026-12-18] Отрисовка двухпанельного SFTP-менеджера вместо терминала при активном режиме Far/TC ===
            let frame = egui::Frame::NONE.fill(palette.bg).inner_margin(4);
            egui::CentralPanel::default().frame(frame).show(ui, |ui| {
                let full_rect = ui.available_rect_before_wrap();
                let mut focus_pane: Option<usize> = None;
                let mut close_pane_idx: Option<usize> = None;
                let mut reconnect_pane_idx: Option<usize> = None;
                let mut cancel_auto_reconnect_idx: Option<usize> = None;
                let mut toggle_bcast_idx: Option<usize> = None;
                let mut toggle_notify_idx: Option<usize> = None;
                let mut pending_input: Vec<u8> = Vec::new();
                let mut pending_paste: Option<String> = None;
// === START: [2026-12-18] Запрос открытия экранной клавиатуры при тапе по терминалу ===
                let mut request_soft_kb = false;
// === END: [2026-12-18] Запрос открытия экранной клавиатуры при тапе по терминалу ===

                let total_panes = tab.panes.len();
                let mut ctx_bundle = PaneRenderCtx {
                    ctx,
                    font_size,
                    palette: &palette,
                    modal_open,
                    wants_kb_elsewhere,
                    suppress_input,
                    request_soft_kb: &mut request_soft_kb,
                    highlight_settings: &self.profile_store.highlight_settings,
// === START: [2026-11-30] Передача timestamp_mode в PaneRenderCtx ===
                    timestamp_mode: self.profile_store.timestamp_mode,
// === END: [2026-11-30] Передача timestamp_mode в PaneRenderCtx ===
// === START: [2026-12-08] Передача параметров автодополнения в PaneRenderCtx ===
                    autocomplete_mode: self.profile_store.autocomplete_mode,
                    notify_prompt_exclude: &self.profile_store.notify_prompt_exclude,
                    autocomplete_ui: &mut self.autocomplete_ui,
                    tab_idx: self.active_tab_index,
// === END: [2026-12-08] Передача параметров автодополнения в PaneRenderCtx ===
                    term_id,
                    active_pane: tab.active_pane,
                    total_panes,
                    broadcast_mode: tab.broadcast_mode,
                    broadcast_targets: &tab.broadcast_targets,
                    rdp_fs_hotkey_label: &rdp_fs_hotkey_label,
                    hotkeys: &self.profile_store.hotkeys,
                    total_tabs,
                    sel_start: &mut sel_start,
                    sel_end: &mut sel_end,
                    is_selecting: &mut is_selecting,
                    focus_pane: &mut focus_pane,
                    close_pane_idx: &mut close_pane_idx,
                    reconnect_pane_idx: &mut reconnect_pane_idx,
                    cancel_auto_reconnect_idx: &mut cancel_auto_reconnect_idx,
                    toggle_bcast_idx: &mut toggle_bcast_idx,
                    toggle_notify_idx: &mut toggle_notify_idx,
                    split_local_req: &mut split_local_after,
                    split_ssh_req: &mut split_ssh_after,
                    dup_ssh_req: &mut dup_ssh_after,
                    save_rdp_stretch_req: &mut save_rdp_stretch_after,
                    save_rdp_quality_req: &mut save_rdp_quality_after,
                    save_rdp_sharp_req: &mut save_rdp_sharp_after,
                    save_rdp_logical_scale_req: &mut save_rdp_logical_scale_after,
                    rdp_last_caps_lock: &mut self.rdp_last_caps_lock,
                    pending_input: &mut pending_input,
                    pending_paste: &mut pending_paste,
                    rdp_fullscreen: &mut self.rdp_fullscreen,
                    rdp_prev_mods: &mut self.rdp_prev_mods,
                    rdp_pressed_keys: &mut self.rdp_pressed_keys,
                    touch_scroll_accum_y: &mut self.touch_scroll_accum_y,
                    touch_scroll_vel_y: &mut self.touch_scroll_vel_y,
                    sync_dirty_req: &mut sync_dirty_after,
                };

                render_split_node(
                    ui,
                    &mut tab.layout,
                    &mut tab.panes,
                    full_rect,
                    "split_root",
                    &mut ctx_bundle,
                );

// === START: [2026-12-18] Открытие экранной клавиатуры при тапе по терминалу или фокусе поля ввода ===
                #[cfg(target_os = "android")]
                {
                    let text_focused = ctx.text_edit_focused()
                        && ctx.memory(|m| m.focused()) != Some(term_id);
                    if request_soft_kb || (text_focused && !self.android_text_edit_was_focused) {
                        crate::android_show_soft_keyboard();
                    }
                    self.android_text_edit_was_focused = text_focused;
                }
                #[cfg(not(target_os = "android"))]
                let _ = request_soft_kb;
// === END: [2026-12-18] Открытие экранной клавиатуры при тапе по терминалу или фокусе поля ввода ===

                if !pending_input.is_empty() {
                    tab.send_input_targets(&pending_input);
                }
                if let Some(text) = pending_paste {
                    tab.send_paste_targets(&text);
                }
                if let Some(idx) = focus_pane {
                    if idx != tab.active_pane && idx < tab.panes.len() {
                        tab.active_pane = idx;
                        sel_start = None;
                        sel_end = None;
                        is_selecting = false;
                    }
                }
                if let Some(idx) = toggle_bcast_idx {
                    match tab.broadcast_mode {
                        BroadcastMode::Off => {
                            tab.broadcast_mode = BroadcastMode::Selected;
                            tab.broadcast_targets.insert(idx);
                        }
                        BroadcastMode::All => {
                            tab.broadcast_mode = BroadcastMode::Selected;
                            tab.broadcast_targets.clear();
                            for i in 0..tab.panes.len() {
                                if i != idx {
                                    tab.broadcast_targets.insert(i);
                                }
                            }
                        }
                        BroadcastMode::Selected => {
                            if tab.broadcast_targets.contains(&idx) {
                                tab.broadcast_targets.remove(&idx);
                            } else {
                                tab.broadcast_targets.insert(idx);
                            }
                        }
                    }
                }
                if let Some(idx) = reconnect_pane_idx {
                    tab.reconnect_pane(idx, Some(ctx.clone()));
                }
                if let Some(idx) = cancel_auto_reconnect_idx {
                    if let Some(p) = tab.panes.get_mut(idx) {
                        p.cancel_auto_reconnect();
                    }
                }
                if let Some(idx) = toggle_notify_idx {
                    if let Some(p) = tab.panes.get_mut(idx) {
                        p.notify_on_finish = !p.notify_on_finish;
                    }
                }
                if let Some(idx) = close_pane_idx {
                    if tab.close_pane(idx) {
                        close_tab_after = true;
                    } else {
                        sel_start = None;
                        sel_end = None;
                        is_selecting = false;
                        save_tabs_after = true;
                    }
                }
            });
            self.selection_start = sel_start;
            self.selection_end = sel_end;
            self.is_selecting = is_selecting;
        } else {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(palette.bg))
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(120.0);
                        ui.heading(RichText::new("Нет активных сессий").color(Color32::WHITE));
                        let primary_mod = self.profile_store.hotkeys.primary_modifier;
                        ui.label(format!(
                            "{} — новая вкладка | {} — быстрое подключение к серверу",
                            self.profile_store
                                .hotkeys
                                .new_local_tab
                                .display_label_for(primary_mod),
                            self.profile_store
                                .hotkeys
                                .quick_connect
                                .display_label_for(primary_mod)
                        ));
                    });
                });
        }

        if close_tab_after {
            self.close_current_tab();
        } else if save_tabs_after {
            self.save_tabs_state();
        }
        if sync_dirty_after {
            self.save_tabs_state();
            self.mark_sync_dirty();
        }
        if let Some(horiz) = split_local_after {
            self.split_active_with_local(horiz);
        }
        if let Some(horiz) = split_ssh_after {
            self.pending_split = Some(horiz);
            self.open_quick_connect();
        }
        if let Some((prof, horiz)) = dup_ssh_after {
            self.pending_split = Some(horiz);
            self.connect_with_profile(prof);
        }
        if let Some((prof_id, stretch)) = save_rdp_stretch_after {
            if let Some(p) = self.profile_store.profiles.iter_mut().find(|p| p.id == prof_id) {
                p.rdp_stretch_to_fit = stretch;
                self.save_config_now();
            }
        }
        if let Some((prof_id, quality)) = save_rdp_quality_after {
            if let Some(p) = self.profile_store.profiles.iter_mut().find(|p| p.id == prof_id) {
                p.rdp_quality = quality;
                self.save_config_now();
            }
        }
// === START: [2026-12-15] Сохранение rdp_sharp_text и rdp_logical_scale в профиль ===
        if let Some((prof_id, sharp)) = save_rdp_sharp_after {
            if let Some(p) = self.profile_store.profiles.iter_mut().find(|p| p.id == prof_id) {
                p.rdp_sharp_text = sharp;
                self.save_config_now();
            }
        }
        if let Some((prof_id, logical_scale)) = save_rdp_logical_scale_after {
            if let Some(p) = self.profile_store.profiles.iter_mut().find(|p| p.id == prof_id) {
                p.rdp_logical_scale = logical_scale;
                self.save_config_now();
            }
        }
// === END: [2026-12-15] Сохранение rdp_sharp_text и rdp_logical_scale в профиль ===

        self.flush_pending_config_save(false);

        if let Some((msg, at)) = &self.rdp_notice {
            if at.elapsed() < Duration::from_secs(5) {
                egui::Area::new(Id::unique("rdp_notice_toast"))
                    .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-16.0, -16.0))
                    .show(ctx, |ui| {
                        egui::Frame::popup(ui.style())
                            .fill(Color32::from_rgb(24, 32, 46))
                            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(56, 189, 248)))
                            .show(ui, |ui| {
                                ui.label(RichText::new(msg).color(Color32::WHITE));
                            });
                    });
            } else {
                self.rdp_notice = None;
            }
        }

        // === START: [2026-12-15] Убран холостой 25мс таймер при простое и модалках (снижение нагрузки CPU в RDP) ===
        let has_input_events = ctx.input(|i| !i.events.is_empty());
        let mut repaint_ms = if has_input_events { 25 } else { 2500 };
        if self.config_dirty_since.is_some() || self.rdp_notice.is_some() {
            repaint_ms = repaint_ms.min(250);
        }
        if self.sync_auto_dirty_since.is_some()
            || self.pending_wake_probe_at.is_some()
            || !self.sync_startup_checked
        {
            repaint_ms = repaint_ms.min(500);
        }
        // === START: [2026-12-18] Пробуждение UI по таймеру при активном debounce ресайза ===
        if let Some(tab) = self.tabs.get(self.active_tab_index) {
            for pane in &tab.panes {
                if let Some(wait_ms) = pane.pending_resize_wait_ms() {
                    repaint_ms = repaint_ms.min(wait_ms.saturating_add(5));
                }
            }
        }
        // === END: [2026-12-18] Пробуждение UI по таймеру при активном debounce ресайза ===
        // === END: [2026-12-15] Убран холостой 25мс таймер при простое и модалках (снижение нагрузки CPU в RDP) ===
        ctx.request_repaint_after(Duration::from_millis(repaint_ms));
    }
}

// === START: [2026-12-15] Хелпер удержания фокуса терминала/RDP и unit-тест на блокировку ↑/Tab ===
pub(super) fn lock_terminal_focus(m: &mut egui::Memory, term_id: Id) {
    if m.focused() != Some(term_id) {
        m.request_focus(term_id);
    }
    m.set_focus_lock_filter(
        term_id,
        EventFilter {
            tab: true,
            horizontal_arrows: true,
            vertical_arrows: true,
            escape: true,
        },
    );
}

#[cfg(test)]
mod focus_tests {
    use super::lock_terminal_focus;
    use eframe::egui::{self, Event, Id, Key, Modifiers, Pos2, Rect, Sense};

    #[test]
    fn lock_terminal_focus_blocks_arrow_up_and_tab() {
        let ctx = egui::Context::default();
        let term_id = Id::unique("test_terminal_canvas");
        let run_frame = |events: Vec<Event>| {
            let mut raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw.take(), |ui| {
                ui.horizontal(|ui| {
                    let _ = ui.button("ToolbarBtn");
                });
                let term_rect = Rect::from_min_size(Pos2::new(0.0, 40.0), egui::vec2(800.0, 560.0));
                let _ = ui.interact(term_rect, term_id, Sense::click_and_drag());
                ui.ctx().memory_mut(|m| lock_terminal_focus(m, term_id));
            });
            out.textures_delta.clear();
        };

        // Кадр 1: первичный запрос фокуса; Кадр 2: had_focus_last_frame == true -> фильтр фиксируется
        run_frame(Vec::new());
        run_frame(Vec::new());
        assert_eq!(ctx.memory(|m| m.focused()), Some(term_id));

        // Кадр 3: нажатие ArrowUp и Tab не должно уводить фокус на ToolbarBtn
        run_frame(vec![
            Event::Key {
                key: Key::ArrowUp,
                physical_key: Some(Key::ArrowUp),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            },
            Event::Key {
                key: Key::Tab,
                physical_key: Some(Key::Tab),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            },
        ]);
        assert_eq!(ctx.memory(|m| m.focused()), Some(term_id));
    }
}
// === END: [2026-12-15] Хелпер удержания фокуса терминала/RDP и unit-тест на блокировку ↑/Tab ===
// === END: [2026-11-30] Модульная структура SshApp (выделение подмодулей, кеш UI/SFTP и debounce сохранения) ===
