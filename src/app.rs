// === START: [2026-11-27] Обновлённый UI: единая верхняя панель, PureBlack тема, масштаб UI, настройки тем/шрифтов, без сетки в mc, Finder/DragDrop SFTP ===
// === START: [2026-11-27] Подключение chrono, HashSet и полей для улучшенного SFTP и UI-шрифта ===
use crate::profile::{
    delete_vault_password, load_vault_password, resolve_from_ssh_config, save_vault_password,
    uuid_simple, vault_key_for_credential, vault_key_for_profile, AuthType, HighlightSettings,
    HotkeyBinding, HotkeySettings, Profile, ProfileStore, ProtocolKind, RdpSharedFolder,
    SavedCredential, SavedSplitNode, SavedTab, TerminalTheme,
};
use crate::rdp::{egui_key_to_scancode, launch_external_rdp, RdpStatus};
use crate::session::{RemoteFileEntry, Session};
use crate::terminal::{get_theme_palette, set_global_scrollback, vt_color_to_egui};
use chrono::{DateTime, Local};
use eframe::egui::{
    self,
    text::{CCursor, CCursorRange},
    Color32, EventFilter, FontData, FontDefinitions, FontFamily, FontId, Id, Key, Pos2, Rect,
    RichText, Sense, Stroke, TextStyle, Vec2,
};
use std::collections::HashSet;
// === END: [2026-11-27] Подключение chrono, HashSet и полей для улучшенного SFTP и UI-шрифта ===

#[derive(PartialEq, Eq)]
pub enum SettingsTab {
    Appearance,
    Highlight,
    Hotkeys,
    Profiles,
    Credentials,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ProfileFilter {
    All,
    Ssh,
    Rdp,
}

// === START: [2026-11-27] Поддержка Split Panes (SplitNode, Tab) и рассылки команд (BroadcastMode) ===
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BroadcastMode {
    Off,
    All,
    Selected,
}

#[derive(Clone)]
pub enum SplitNode {
    Leaf(usize),
    Split {
        horizontal: bool,
        ratio: f32,
        first: Box<SplitNode>,
        second: Box<SplitNode>,
    },
}

impl SplitNode {
    fn split_leaf(&mut self, target: usize, new_idx: usize, horizontal: bool) -> bool {
        match self {
            SplitNode::Leaf(idx) if *idx == target => {
                *self = SplitNode::Split {
                    horizontal,
                    ratio: 0.5,
                    first: Box::new(SplitNode::Leaf(target)),
                    second: Box::new(SplitNode::Leaf(new_idx)),
                };
                true
            }
            SplitNode::Leaf(_) => false,
            SplitNode::Split { first, second, .. } => {
                first.split_leaf(target, new_idx, horizontal)
                    || second.split_leaf(target, new_idx, horizontal)
            }
        }
    }

    fn remove_leaf(self, target: usize) -> Option<SplitNode> {
        match self {
            SplitNode::Leaf(idx) => {
                if idx == target {
                    None
                } else if idx > target {
                    Some(SplitNode::Leaf(idx - 1))
                } else {
                    Some(SplitNode::Leaf(idx))
                }
            }
            SplitNode::Split {
                horizontal,
                ratio,
                first,
                second,
            } => {
                let f = first.remove_leaf(target);
                let s = second.remove_leaf(target);
                match (f, s) {
                    (None, None) => None,
                    (Some(node), None) | (None, Some(node)) => Some(node),
                    (Some(nf), Some(ns)) => Some(SplitNode::Split {
                        horizontal,
                        ratio,
                        first: Box::new(nf),
                        second: Box::new(ns),
                    }),
                }
            }
        }
    }

    fn to_saved(&self) -> SavedSplitNode {
        match self {
            SplitNode::Leaf(idx) => SavedSplitNode::Leaf(*idx),
            SplitNode::Split {
                horizontal,
                ratio,
                first,
                second,
            } => SavedSplitNode::Split {
                horizontal: *horizontal,
                ratio: *ratio,
                first: Box::new(first.to_saved()),
                second: Box::new(second.to_saved()),
            },
        }
    }

    fn from_saved(s: &SavedSplitNode) -> Self {
        match s {
            SavedSplitNode::Leaf(idx) => SplitNode::Leaf(*idx),
            SavedSplitNode::Split {
                horizontal,
                ratio,
                first,
                second,
            } => SplitNode::Split {
                horizontal: *horizontal,
                ratio: *ratio,
                first: Box::new(SplitNode::from_saved(first)),
                second: Box::new(SplitNode::from_saved(second)),
            },
        }
    }
}

pub struct Tab {
    pub title: String,
    pub panes: Vec<Session>,
    pub layout: SplitNode,
    pub active_pane: usize,
    pub broadcast_mode: BroadcastMode,
    pub broadcast_targets: HashSet<usize>,
}

impl Tab {
    pub fn from_session(s: Session) -> Self {
        let title = s.title.clone();
        Self {
            title,
            panes: vec![s],
            layout: SplitNode::Leaf(0),
            active_pane: 0,
            broadcast_mode: BroadcastMode::Off,
            broadcast_targets: HashSet::new(),
        }
    }

    pub fn active_session(&self) -> Option<&Session> {
        self.panes.get(self.active_pane)
    }

    pub fn active_session_mut(&mut self) -> Option<&mut Session> {
        self.panes.get_mut(self.active_pane)
    }

    pub fn split_active(&mut self, horizontal: bool, new_s: Session) {
        let new_idx = self.panes.len();
        self.panes.push(new_s);
        if !self.layout.split_leaf(self.active_pane, new_idx, horizontal) {
            self.layout = SplitNode::Leaf(0);
        }
        self.active_pane = new_idx;
    }

    pub fn close_pane(&mut self, idx: usize) -> bool {
        if idx >= self.panes.len() {
            return self.panes.is_empty();
        }
        self.panes.remove(idx);
        if self.panes.is_empty() {
            return true;
        }
        let old_layout = std::mem::replace(&mut self.layout, SplitNode::Leaf(0));
        self.layout = old_layout.remove_leaf(idx).unwrap_or(SplitNode::Leaf(0));

        let mut new_targets = HashSet::new();
        for &t in &self.broadcast_targets {
            if t < idx {
                new_targets.insert(t);
            } else if t > idx {
                new_targets.insert(t - 1);
            }
        }
        self.broadcast_targets = new_targets;

        if self.active_pane >= self.panes.len() {
            self.active_pane = self.panes.len() - 1;
        } else if self.active_pane > idx {
            self.active_pane -= 1;
        }
        false
    }

    pub fn target_pane_indices(&self) -> Vec<usize> {
        match self.broadcast_mode {
            BroadcastMode::Off => vec![self.active_pane],
            BroadcastMode::All => (0..self.panes.len()).collect(),
            BroadcastMode::Selected => {
                // Если у активного окна кнопка 📡 выключена — ввод идёт ТОЛЬКО в это активное окно.
                // Если включена — ввод рассылается во все окна, у которых включена 📡.
                if !self.broadcast_targets.contains(&self.active_pane) {
                    return vec![self.active_pane];
                }
                let mut v: Vec<usize> = self
                    .broadcast_targets
                    .iter()
                    .copied()
                    .filter(|&i| i < self.panes.len())
                    .collect();
                v.sort_unstable();
                if v.is_empty() && self.active_pane < self.panes.len() {
                    v.push(self.active_pane);
                }
                v
            }
        }
    }

    pub fn send_input_targets(&mut self, data: &[u8]) {
        for idx in self.target_pane_indices() {
            if let Some(p) = self.panes.get_mut(idx) {
                p.send_input(data);
            }
        }
    }

    pub fn send_paste_targets(&mut self, text: &str) {
        for idx in self.target_pane_indices() {
            if let Some(p) = self.panes.get(idx) {
                p.send_paste_safe(text);
            }
        }
    }

    pub fn has_unread(&self) -> bool {
        self.panes.iter().any(|p| p.has_unread)
    }

    pub fn max_progress(&self) -> Option<f32> {
        self.panes
            .iter()
            .filter_map(|p| p.terminal.current_progress())
            .reduce(f32::max)
    }

    pub fn any_notify(&self) -> bool {
        self.panes.iter().any(|p| p.notify_on_finish)
    }

    pub fn set_all_notify(&mut self, val: bool) {
        for p in &mut self.panes {
            p.notify_on_finish = val;
        }
    }

    pub fn poll_all(
        &mut self,
        is_tab_active: bool,
        app_focused: bool,
        cfg: &crate::profile::NotifyConfig<'_>,
    ) {
        let suppress = is_tab_active && app_focused;
        for p in &mut self.panes {
            p.poll_activity_and_notify(is_tab_active, suppress, cfg);
        }
    }

    pub fn reconnect_pane(&mut self, idx: usize) {
        if let Some(old_s) = self.panes.get(idx) {
            if let Some(new_s) = old_s.reconnect_clone() {
                self.panes[idx] = new_s;
            }
        }
    }

    pub fn reconnect_all(&mut self) {
        for idx in 0..self.panes.len() {
            self.reconnect_pane(idx);
        }
    }
}
// === END: [2026-11-27] Поддержка Split Panes (SplitNode, Tab) и рассылки команд (BroadcastMode) ===

pub struct SshApp {
    pub profile_store: ProfileStore,
    pub tabs: Vec<Tab>,
    pub active_tab_index: usize,
    pub pending_split: Option<bool>,

// === START: [2026-11-27] Поле dragging_tab_index для плавного перетаскивания вкладок ===
    // Переименование и перетаскивание вкладок
    pub renaming_tab_index: Option<usize>,
    pub renaming_tab_buf: String,
    pub renaming_just_started: bool,
    pub dragging_tab_index: Option<usize>,
// === END: [2026-11-27] Поле dragging_tab_index для плавного перетаскивания вкладок ===

// === START: [2026-11-27] Поля quick_connect_selected_idx и sftp_panel_gen ===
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
// === START: [2026-11-27] Поля выбора протокола SSH/RDP в Quick Connect ===
    pub quick_connect_protocol: ProtocolKind,
    pub quick_connect_rdp_external: bool,
// === END: [2026-11-27] Поля выбора протокола SSH/RDP в Quick Connect ===
// === END: [2026-11-27] Поля quick_connect_selected_idx и sftp_panel_gen ===

    // Окно Настроек и Профилей
    pub show_settings_modal: bool,
    pub settings_tab: SettingsTab,
    pub capturing_hotkey: Option<&'static str>,

    // Редактор профиля
    pub editing_profile: Option<Profile>,
    pub editing_key_path: String,
    pub editing_port_str: String,
    pub editing_delay_str: String,
// === START: [2026-11-27] Поля редактирования RDP-разрешения и уведомления внешнего запуска ===
    pub editing_rdp_width_str: String,
    pub editing_rdp_height_str: String,
    pub editing_password_str: String,
    pub rdp_notice: Option<(String, std::time::Instant)>,
    pub rdp_fullscreen: bool,
    pub rdp_prev_mods: egui::Modifiers,
    pub profiles_filter: ProfileFilter,
    pub new_cred_label: String,
    pub new_cred_domain: String,
    pub new_cred_user: String,
    pub new_cred_pass: String,
    pub quick_connect_rdp_cred_id: Option<String>,
// === START: [2026-11-27] Подтверждение удаления профиля из быстрого подключения ===
    pub confirm_delete_profile: Option<(String, String)>,
// === END: [2026-11-27] Подтверждение удаления профиля из быстрого подключения ===
    pub egui_ctx: egui::Context,
// === END: [2026-11-27] Поля редактирования RDP-разрешения и уведомления внешнего запуска ===

// === START: [2026-11-27] Поля для SFTP мультивыбора, фильтра, создания папок и Retina UI scale ===
    // Защита от утечки Enter/Esc после закрытия модалки
    pub suppress_terminal_input_frames: u8,
    pub checked_monitor_bounds: bool,
    pub loaded_font_family: String,

// === START: [2026-11-27] Поле sftp_panel_gen для автоширины ===
    // SFTP панель
    pub sftp_selected: HashSet<String>,
    pub sftp_filter: String,
    pub show_sftp_mkdir: bool,
    pub sftp_mkdir_name: String,
    pub sftp_panel_gen: u64,
    pub sftp_last_sig: (String, usize),
// === END: [2026-11-27] Поле sftp_panel_gen для автоширины ===

    // Выделение текста мышью в терминале: (row, col)
    pub selection_start: Option<(usize, usize)>,
    pub selection_end: Option<(usize, usize)>,
    pub is_selecting: bool,
}

impl SshApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let store = ProfileStore::load();
        set_global_scrollback(store.scrollback_lines);
        let default_user = store.default_username.clone();
        let store_default_cred = store.default_rdp_credential_id.clone();
        let font_family = store.font_family.clone();
        Self::setup_fonts(&cc.egui_ctx, &font_family);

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
// === START: [2026-11-27] Инициализация quick_connect_selected_idx и sftp_panel_gen ===
            quick_connect_cisco: false,
            quick_connect_save: true,
            quick_connect_selected_idx: 0,
            quick_connect_protocol: ProtocolKind::Ssh,
            quick_connect_rdp_external: false,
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
            quick_connect_rdp_cred_id: store_default_cred.clone(),
            confirm_delete_profile: None,
            egui_ctx: cc.egui_ctx.clone(),
            suppress_terminal_input_frames: 0,
            checked_monitor_bounds: false,
            loaded_font_family: font_family,
            sftp_selected: HashSet::new(),
            sftp_filter: String::new(),
            show_sftp_mkdir: false,
            sftp_mkdir_name: String::new(),
            sftp_panel_gen: 0,
            sftp_last_sig: (String::new(), 0),
// === END: [2026-11-27] Инициализация quick_connect_selected_idx и sftp_panel_gen ===
            selection_start: None,
            selection_end: None,
            is_selecting: false,
        };
// === END: [2026-11-27] Поля для SFTP мультивыбора, фильтра, создания папок и Retina UI scale ===

// === START: [2026-11-27] Восстановление вкладок и части истории прошлой сессии при старте ===
// === START: [2026-11-27] Восстановление многооконных split-вкладок и их истории при старте ===
        if app.profile_store.restore_tabs_on_startup && !app.profile_store.saved_tabs.is_empty() {
            let saved = app.profile_store.saved_tabs.clone();
            let saved_active = app.profile_store.saved_active_tab;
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
                                    p.clone(),
                                    0,
                                    0,
                                    Some(cc.egui_ctx.clone()),
                                ))
                            } else {
                                Session::new_ssh(p, 120, 36)
                            }
                        } else {
                            Session::new_local(120, 36)
                        };
                        if let Ok(mut sess) = res {
                            sess.title = sp.title.clone();
                            if !sp.history_lines.is_empty() {
                                let mut preview = String::from("\x1b[90m--- [История прошлой сессии] ---\r\n");
                                for line in &sp.history_lines {
                                    preview.push_str(line);
                                    preview.push_str("\r\n");
                                }
                                preview.push_str("--- [Новая сессия] ---\x1b[0m\r\n");
                                sess.terminal.write_bytes(preview.as_bytes());
                            }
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
                    let res = if let Some(prof) = tab.profile {
                        Session::new_ssh(prof, 120, 36)
                    } else {
                        Session::new_local(120, 36)
                    };
                    if let Ok(mut sess) = res {
                        sess.title = tab.title;
                        if !tab.history_lines.is_empty() {
                            let mut preview = String::from("\x1b[90m--- [История прошлой сессии] ---\r\n");
                            for line in &tab.history_lines {
                                preview.push_str(line);
                                preview.push_str("\r\n");
                            }
                            preview.push_str("--- [Новая сессия] ---\x1b[0m\r\n");
                            sess.terminal.write_bytes(preview.as_bytes());
                        }
                        app.tabs.push(Tab::from_session(sess));
                    }
                }
            }
            if !app.tabs.is_empty() {
                app.active_tab_index = saved_active.min(app.tabs.len() - 1);
            }
        }
// === END: [2026-11-27] Восстановление многооконных split-вкладок и их истории при старте ===

        if app.tabs.is_empty() {
            if let Ok(sess) = Session::new_local(120, 36) {
                app.tabs.push(Tab::from_session(sess));
            }
        }

        app
// === END: [2026-11-27] Восстановление вкладок и части истории прошлой сессии при старте ===
    }

    fn setup_fonts(ctx: &egui::Context, preferred: &str) {
        let mut fonts = FontDefinitions::default();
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
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
            "C:\\Windows\\Fonts\\consola.ttf",
        ]);

        for path in candidates {
            if let Ok(bytes) = std::fs::read(path) {
                fonts
                    .font_data
                    .insert("system_mono".to_owned(), FontData::from_owned(bytes).into());
                if let Some(family) = fonts.families.get_mut(&FontFamily::Monospace) {
                    family.insert(0, "system_mono".to_owned());
                }
                if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
                    family.push("system_mono".to_owned());
                }
                break;
            }
        }
        ctx.set_fonts(fonts);
    }

// === START: [2026-11-27] Настройка контрастных цветов и размеров шрифтов всего интерфейса ===
    fn apply_ui_visuals(&self, ctx: &egui::Context) {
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
        let mut style = (*ctx.style()).clone();
        style.text_styles = [
            (TextStyle::Small, FontId::new((ui_sz - 2.0).max(10.0), FontFamily::Proportional)),
            (TextStyle::Body, FontId::new(ui_sz, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(ui_sz, FontFamily::Proportional)),
            (TextStyle::Heading, FontId::new(ui_sz + 3.0, FontFamily::Proportional)),
            (TextStyle::Monospace, FontId::new(ui_sz, FontFamily::Monospace)),
        ]
        .into();
        ctx.set_style(style);
    }
// === END: [2026-11-27] Настройка контрастных цветов и размеров шрифтов всего интерфейса ===

    fn sync_window_state(&mut self, ctx: &egui::Context) {
        let (outer_rect, inner_rect, maximized, monitor_size) = ctx.input(|i| {
            let vp = i.viewport();
            (vp.outer_rect, vp.inner_rect, vp.maximized.unwrap_or(false), vp.monitor_size)
        });

        if !self.checked_monitor_bounds {
            if let (Some(mon), Some(rect)) = (monitor_size, outer_rect) {
                self.checked_monitor_bounds = true;
                if rect.min.x < 0.0
                    || rect.min.y < 0.0
                    || rect.min.x > mon.x - 100.0
                    || rect.min.y > mon.y - 100.0
                {
                    let safe_x = (mon.x - rect.width()).max(40.0) * 0.5;
                    let safe_y = (mon.y - rect.height()).max(40.0) * 0.5;
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(Pos2::new(
                        safe_x, safe_y,
                    )));
                }
            }
        }

        let mut changed = false;
        if self.profile_store.window_state.maximized != maximized {
            self.profile_store.window_state.maximized = maximized;
            changed = true;
        }
        if !maximized {
            if let Some(rect) = outer_rect {
                if (self.profile_store.window_state.x - rect.min.x).abs() > 2.0
                    || (self.profile_store.window_state.y - rect.min.y).abs() > 2.0
                {
                    self.profile_store.window_state.x = rect.min.x;
                    self.profile_store.window_state.y = rect.min.y;
                    changed = true;
                }
            }
            if let Some(rect) = inner_rect {
                if (self.profile_store.window_state.width - rect.width()).abs() > 2.0
                    || (self.profile_store.window_state.height - rect.height()).abs() > 2.0
                {
                    self.profile_store.window_state.width = rect.width();
                    self.profile_store.window_state.height = rect.height();
                    changed = true;
                }
            }
        }

        if changed {
            let _ = self.profile_store.save();
        }
    }

    fn open_profile_editor(&mut self, profile: Profile) {
        self.editing_port_str = profile.port.to_string();
        self.editing_delay_str = profile.paste_line_delay_ms.to_string();
        self.editing_rdp_width_str = profile.rdp_width.to_string();
        self.editing_rdp_height_str = profile.rdp_height.to_string();
        self.editing_password_str =
            load_vault_password(&vault_key_for_profile(&profile)).unwrap_or_default();
        self.editing_key_path = match &profile.auth_type {
            AuthType::KeyFile(p) => p.clone(),
            _ => String::new(),
        };
        self.editing_profile = Some(profile);
    }

    fn handle_global_shortcuts(&mut self, ctx: &egui::Context) {
        if self.capturing_hotkey.is_some() {
            return;
        }
        let input = ctx.input(|i| i.clone());
        let cmd_key = if cfg!(target_os = "macos") {
            input.modifiers.mac_cmd || input.modifiers.command
        } else {
            input.modifiers.ctrl
        };

        if cmd_key && !input.modifiers.shift && !input.modifiers.alt {
            let digit_keys = [
                Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5,
                Key::Num6, Key::Num7, Key::Num8, Key::Num9,
            ];
            for (idx, &k) in digit_keys.iter().enumerate() {
                if input.key_pressed(k) && idx < self.tabs.len() {
                    self.active_tab_index = idx;
                    self.clear_selection();
                }
            }
        }

        let hk = self.profile_store.hotkeys.clone();
        if hotkey_matches(&input, &hk.new_local_tab) {
            self.open_local_tab();
        }
        if hotkey_matches(&input, &hk.quick_connect) {
            self.pending_split = None;
            self.open_quick_connect();
        }
        if hotkey_matches(&input, &hk.split_right) {
            self.pending_split = if self.tabs.is_empty() { None } else { Some(true) };
            self.open_quick_connect();
        }
        if hotkey_matches(&input, &hk.split_down) {
            self.pending_split = if self.tabs.is_empty() { None } else { Some(false) };
            self.open_quick_connect();
        }
        if hotkey_matches(&input, &hk.next_pane) {
            if let Some(tab) = self.tabs.get_mut(self.active_tab_index) {
                if tab.panes.len() > 1 {
                    tab.active_pane = (tab.active_pane + 1) % tab.panes.len();
                    self.clear_selection();
                }
            }
        }
        if hotkey_matches(&input, &hk.prev_pane) {
            if let Some(tab) = self.tabs.get_mut(self.active_tab_index) {
                if tab.panes.len() > 1 {
                    tab.active_pane = if tab.active_pane == 0 {
                        tab.panes.len() - 1
                    } else {
                        tab.active_pane - 1
                    };
                    self.clear_selection();
                }
            }
        }
        if hotkey_matches(&input, &hk.close_pane_or_tab) && !self.tabs.is_empty() {
            self.close_active_pane_or_tab();
        }
        if hotkey_matches(&input, &hk.copy_selection) {
            self.copy_selection_to_clipboard(ctx);
        }
        if hotkey_matches(&input, &hk.move_tab_left) && self.active_tab_index > 0 {
            self.tabs.swap(self.active_tab_index, self.active_tab_index - 1);
            self.active_tab_index -= 1;
            self.save_tabs_state();
        }
        if hotkey_matches(&input, &hk.move_tab_right) && self.active_tab_index + 1 < self.tabs.len() {
            self.tabs.swap(self.active_tab_index, self.active_tab_index + 1);
            self.active_tab_index += 1;
            self.save_tabs_state();
        }
        if hotkey_matches(&input, &hk.font_increase)
            || (hk.font_increase.key == "="
                && hotkey_matches(
                    &input,
                    &HotkeyBinding::new(hk.font_increase.cmd, hk.font_increase.shift, hk.font_increase.alt, "+"),
                ))
        {
            self.profile_store.font_size = (self.profile_store.font_size + 1.0).min(28.0);
            let _ = self.profile_store.save();
        }
        if hotkey_matches(&input, &hk.font_decrease) {
            self.profile_store.font_size = (self.profile_store.font_size - 1.0).max(10.0);
            let _ = self.profile_store.save();
        }
        if hotkey_matches(&input, &hk.reconnect_pane) {
            if let Some(tab) = self.tabs.get_mut(self.active_tab_index) {
                let idx = tab.active_pane;
                tab.reconnect_pane(idx);
            }
        }
        if hotkey_matches(&input, &hk.rdp_fullscreen) {
            let is_rdp = self
                .tabs
                .get(self.active_tab_index)
                .and_then(|t| t.active_session())
                .map(|s| s.is_rdp())
                .unwrap_or(false);
            if is_rdp {
                self.rdp_fullscreen = !self.rdp_fullscreen;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.rdp_fullscreen));
            }
        }
        if hotkey_matches(&input, &hk.toggle_broadcast) {
            if let Some(tab) = self.tabs.get_mut(self.active_tab_index) {
                if tab.panes.len() > 1 {
                    if tab.broadcast_mode == BroadcastMode::Off {
                        tab.broadcast_mode = BroadcastMode::All;
                        tab.broadcast_targets = (0..tab.panes.len()).collect();
                    } else {
                        tab.broadcast_mode = BroadcastMode::Off;
                    }
                }
            }
        }

        if input.events.iter().any(|e| matches!(e, egui::Event::Copy)) {
            self.copy_selection_to_clipboard(ctx);
        }
    }
// === END: [2026-11-27] Поддержка Event::Copy, Cmd+Shift+Arrows (порядок вкладок) и copy_text ===

// === START: [2026-11-27] Автосохранение списка вкладок и операции сплита/закрытия панелей ===
    fn open_local_tab(&mut self) {
        if let Ok(mut s) = Session::new_local(120, 36) {
            s.title = "local".to_string();
            self.tabs.push(Tab::from_session(s));
            self.active_tab_index = self.tabs.len().saturating_sub(1);
            self.clear_selection();
            self.save_tabs_state();
        }
    }

    fn split_active_with_local(&mut self, horizontal: bool) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab_index) {
            if let Ok(mut s) = Session::new_local(120, 36) {
                s.title = "local".to_string();
                tab.split_active(horizontal, s);
                self.clear_selection();
                self.save_tabs_state();
            }
        }
    }

    fn close_active_pane_or_tab(&mut self) {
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

    fn close_current_tab(&mut self) {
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
// === END: [2026-11-27] Автосохранение списка вкладок и операции сплита/закрытия панелей ===

    fn clear_selection(&mut self) {
        self.selection_start = None;
        self.selection_end = None;
        self.is_selecting = false;
    }

// === START: [2026-11-27] Надёжное копирование выделения через ctx.copy_text и arboard ===
    fn copy_selection_to_clipboard(&self, ctx: &egui::Context) {
        if let (Some(start), Some(end)) = (self.selection_start, self.selection_end) {
            if let Some(tab) = self.tabs.get(self.active_tab_index) {
                if let Some(session) = tab.active_session() {
                    let text = session.terminal.get_selected_text(start, end);
                    if !text.is_empty() {
                        ctx.copy_text(text.clone());
                        if let Ok(mut cb) = arboard::Clipboard::new() {
                            let _ = cb.set_text(text);
                        }
                    }
                }
            }
        }
    }
// === END: [2026-11-27] Надёжное копирование выделения через ctx.copy_text и arboard ===

    fn connect_with_profile(&mut self, mut profile: Profile) {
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
        let split_dir = self.pending_split.take();

        if profile.protocol == ProtocolKind::Rdp {
            if profile.rdp_open_external {
                match launch_external_rdp(&profile) {
                    Ok(()) => {
                        self.rdp_notice = Some((
                            format!("🖥 RDP запущен во внешнем клиенте: {}", profile.host),
                            std::time::Instant::now(),
                        ));
                    }
                    Err(err) => {
                        self.rdp_notice = Some((format!("⚠ {err}"), std::time::Instant::now()));
                    }
                }
            } else {
                let (init_w, init_h) = if profile.rdp_auto_resize {
                    let sr = self.egui_ctx.screen_rect();
                    let ppp = self.egui_ctx.pixels_per_point();
                    (
                        ((sr.width() - 6.0) * ppp).round().clamp(640.0, 3840.0) as u16,
                        ((sr.height() - 66.0) * ppp).round().clamp(400.0, 2400.0) as u16,
                    )
                } else {
                    (profile.rdp_width, profile.rdp_height)
                };
                let s = Session::new_rdp(
                    profile.clone(),
                    init_w,
                    init_h,
                    Some(self.egui_ctx.clone()),
                );
                if let Some(horizontal) = split_dir {
                    if let Some(tab) = self.tabs.get_mut(self.active_tab_index) {
                        tab.split_active(horizontal, s);
                    } else {
                        self.tabs.push(Tab::from_session(s));
                        self.active_tab_index = self.tabs.len().saturating_sub(1);
                    }
                } else {
                    self.tabs.push(Tab::from_session(s));
                    self.active_tab_index = self.tabs.len().saturating_sub(1);
                }
                self.clear_selection();
            }
        } else if let Ok(s) = Session::new_ssh(profile, 120, 36) {
            if let Some(horizontal) = split_dir {
                if let Some(tab) = self.tabs.get_mut(self.active_tab_index) {
                    tab.split_active(horizontal, s);
                } else {
                    self.tabs.push(Tab::from_session(s));
                    self.active_tab_index = self.tabs.len().saturating_sub(1);
                }
            } else {
                self.tabs.push(Tab::from_session(s));
                self.active_tab_index = self.tabs.len().saturating_sub(1);
            }
            self.clear_selection();
        }
// === START: [2026-11-27] Автосохранение списка вкладок при SSH подключении ===
        self.show_quick_connect = false;
        self.quick_connect_query.clear();
        self.quick_connect_password.clear();
        self.suppress_terminal_input_frames = 3;
        self.save_tabs_state();
// === END: [2026-11-27] Автосохранение списка вкладок при SSH подключении ===
    }

// === START: [2026-11-27] Методы open_quick_connect и connect_as_adhoc (для Shift+Enter) ===
    fn open_quick_connect(&mut self) {
        self.show_quick_connect = true;
        self.quick_connect_just_opened = true;
        self.quick_connect_query.clear();
        self.quick_connect_password.clear();
        self.quick_connect_selected_idx = 0;
        self.quick_connect_username = self.profile_store.default_username.clone();
        self.quick_connect_protocol = ProtocolKind::Ssh;
        self.quick_connect_rdp_external = false;
        self.quick_connect_rdp_cred_id = self.profile_store.default_rdp_credential_id.clone();
        self.quick_connect_port = "22".to_string();
    }

    fn build_adhoc_profile(&self, host_input: &str, is_cisco: bool) -> Profile {
        let trimmed = host_input.trim();
        let (has_rdp_prefix, body) = if let Some(rest) = trimmed.strip_prefix("rdp://") {
            (true, rest)
        } else if let Some(rest) = trimmed.strip_prefix("RDP://") {
            (true, rest)
        } else {
            (false, trimmed)
        };
        let is_rdp = has_rdp_prefix || self.quick_connect_protocol == ProtocolKind::Rdp;

        let mut parts = body.split('@');
        let (user, host_part) = if body.contains('@') {
            (parts.next().unwrap_or("user"), parts.next().unwrap_or(body))
        } else {
            (self.quick_connect_username.as_str(), body)
        };

        let default_port = if is_rdp {
            3389
        } else {
            self.quick_connect_port.trim().parse::<u16>().unwrap_or(22)
        };
        let (host_clean, port) = if host_part.contains(':') {
            let mut hp = host_part.split(':');
            (
                hp.next().unwrap_or(host_part),
                hp.next().and_then(|p| p.parse().ok()).unwrap_or(default_port),
            )
        } else {
            (host_part, default_port)
        };

        if is_rdp {
            let mut p = Profile::new_rdp(host_clean, host_clean, user);
            p.port = port;
            p.rdp_open_external = self.quick_connect_rdp_external;
            p.rdp_credential_id = self.quick_connect_rdp_cred_id.clone();
            p
        } else if is_cisco {
            Profile::new_cisco(host_clean, host_clean, user)
        } else {
            Profile {
                id: uuid_simple(),
                name: host_clean.to_string(),
                host: host_clean.to_string(),
                port,
                username: user.to_string(),
                auth_type: AuthType::Agent,
                ..Default::default()
            }
        }
    }

    fn connect_as_adhoc(&mut self, host_input: &str, is_cisco: bool) {
        let trimmed = host_input.trim();
        if trimmed.is_empty() {
            return;
        }
        let mut profile = self.build_adhoc_profile(trimmed, is_cisco);

        if self.quick_connect_save
            && self.profile_store.find_by_host_or_name(&profile.name).is_none()
        {
            self.profile_store.profiles.push(profile.clone());
            let _ = self.profile_store.save();
        }

        profile.session_password = if self.quick_connect_password.is_empty() {
            None
        } else {
            Some(self.quick_connect_password.clone())
        };

        self.connect_with_profile(profile);
    }

    fn connect_to_host(&mut self, host_input: &str, is_cisco: bool) {
// === END: [2026-11-27] Методы open_quick_connect и connect_as_adhoc (для Shift+Enter) ===
        let trimmed = host_input.trim();
        if trimmed.is_empty() {
            return;
        }

        let mut profile = if let Some(p) = self.profile_store.find_by_host_or_name(trimmed) {
            p
        } else if let Some(ssh_cfg_prof) = resolve_from_ssh_config(trimmed) {
            let mut p = ssh_cfg_prof;
            if is_cisco {
                p.cisco_mode = true;
                p.paste_line_delay_ms = 15;
                p.term_type = "vt100".to_string();
            }
            p
        } else {
            self.build_adhoc_profile(trimmed, is_cisco)
        };

        if self.quick_connect_save
            && self.profile_store.find_by_host_or_name(&profile.name).is_none()
        {
            self.profile_store.profiles.push(profile.clone());
            let _ = self.profile_store.save();
        }

        profile.session_password = if self.quick_connect_password.is_empty() {
            None
        } else {
            Some(self.quick_connect_password.clone())
        };

        self.connect_with_profile(profile);
    }
// === START: [2026-11-27] Сохранение открытых вкладок и их истории при выходе и в работе ===
    fn save_tabs_state(&mut self) {
        self.profile_store.saved_tabs = self
            .tabs
            .iter()
            .map(|t| {
                let first_saved = t.active_session().map(|s| s.to_saved_tab());
                SavedTab {
                    title: t.title.clone(),
                    profile: first_saved.as_ref().and_then(|s| s.profile.clone()),
                    history_lines: first_saved.map(|s| s.history_lines).unwrap_or_default(),
                    panes: t.panes.iter().map(|p| p.to_saved_pane()).collect(),
                    layout: Some(t.layout.to_saved()),
                    active_pane: t.active_pane,
                }
            })
            .collect();
        self.profile_store.saved_active_tab = self.active_tab_index;
        let _ = self.profile_store.save();
    }
}

impl eframe::App for SshApp {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_tabs_state();
    }
// === END: [2026-11-27] Сохранение открытых вкладок и их истории при выходе и в работе ===

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.apply_ui_visuals(ctx);
// === START: [2026-11-27] Масштаб интерфейса относительно нативного Retina DPI ===
// === START: [2026-11-27] Опрос активности и уведомлений для всех вкладок и панелей ===
        let app_focused = ctx.input(|i| i.focused);
        let notify_cfg = self.profile_store.notify_config();
        for i in 0..self.tabs.len() {
            let is_active = i == self.active_tab_index;
            self.tabs[i].poll_all(is_active, app_focused, &notify_cfg);
        }
// === END: [2026-11-27] Опрос активности и уведомлений для всех вкладок и панелей ===

        let native_ppp = ctx.native_pixels_per_point().unwrap_or(1.0);
        let target_ppp = native_ppp * self.profile_store.ui_scale;
        if (ctx.pixels_per_point() - target_ppp).abs() > 0.01 {
            ctx.set_pixels_per_point(target_ppp);
        }
// === END: [2026-11-27] Масштаб интерфейса относительно нативного Retina DPI ===
        if self.loaded_font_family != self.profile_store.font_family {
            self.loaded_font_family = self.profile_store.font_family.clone();
            Self::setup_fonts(ctx, &self.loaded_font_family);
        }

        self.sync_window_state(ctx);
        self.handle_global_shortcuts(ctx);

        if self.suppress_terminal_input_frames > 0 {
            self.suppress_terminal_input_frames -= 1;
        }

        let palette = get_theme_palette(self.profile_store.theme);
        let term_id = Id::new("terminal_canvas");
// === START: [2026-11-27] Учёт SFTP фильтра и mkdir в focus_lock_filter ===
        let modal_open = self.show_quick_connect
            || self.show_settings_modal
            || self.editing_profile.is_some()
            || self.renaming_tab_index.is_some()
            || self.show_sftp_mkdir;

        let wants_kb_elsewhere = ctx.wants_keyboard_input()
            && ctx.memory(|m| m.focused()) != Some(term_id);

        if !modal_open && !wants_kb_elsewhere && !self.tabs.is_empty() {
            ctx.memory_mut(|m| {
                m.request_focus(term_id);
                m.set_focus_lock_filter(
                    term_id,
                    EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                );
            });
        }
// === END: [2026-11-27] Учёт SFTP фильтра и mkdir в focus_lock_filter ===

        // Если активная панель не RDP, автоматически выходим из полноэкранного режима RDP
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

        // ЕДИНАЯ ВЕРХНЯЯ ПАНЕЛЬ: вкладки слева, кнопки справа (скрывается в полноэкранном режиме RDP)
        if !self.rdp_fullscreen {
        egui::TopBottomPanel::top("top_unified_bar")
            .frame(
                egui::Frame::none()
                    .fill(palette.ui_bar_bg)
                    .inner_margin(egui::Margin::symmetric(8.0, 5.0))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(32, 36, 46))),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
// === START: [2026-11-27] Плавное перетаскивание вкладок мышью по центрам прямоугольников ===
                    let mut tab_to_close: Option<usize> = None;
                    let mut tab_to_reconnect: Option<usize> = None;
                    let mut swap_tabs: Option<(usize, usize)> = None;
                    let mut start_rename: Option<usize> = None;
                    let mut save_after_rename = false;
                    let mut tab_rects: Vec<(usize, Rect)> = Vec::new();
                    let num_tabs = self.tabs.len();

                    for i in 0..num_tabs {
                        let is_active = i == self.active_tab_index;

                        if self.renaming_tab_index == Some(i) {
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut self.renaming_tab_buf)
                                    .desired_width(120.0),
                            );
                            if self.renaming_just_started {
                                resp.request_focus();
                                if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), resp.id) {
                                    let len = self.renaming_tab_buf.chars().count();
                                    state.cursor.set_char_range(Some(CCursorRange::two(
                                        CCursor::new(0),
                                        CCursor::new(len),
                                    )));
                                    state.store(ui.ctx(), resp.id);
                                }
                                self.renaming_just_started = false;
                            }
                            let enter = ui.input(|inp| inp.key_pressed(Key::Enter));
                            let esc = ui.input(|inp| inp.key_pressed(Key::Escape));
                            if enter || resp.lost_focus() {
                                let new_name = self.renaming_tab_buf.trim().to_string();
                                if !new_name.is_empty() {
                                    self.tabs[i].title = new_name;
                                    save_after_rename = true;
                                }
                                self.renaming_tab_index = None;
                                self.suppress_terminal_input_frames = 2;
                            } else if esc {
                                self.renaming_tab_index = None;
                                self.suppress_terminal_input_frames = 2;
                            }
                        } else {
// === START: [2026-11-27] Полоса прогресса сверху, подчёркивание активности снизу и настройка 🔔 в контекстном меню вкладки ===
                            let notify_icon = if self.tabs[i].any_notify() { "🔔 " } else { "" };
                            let pane_badge = if self.tabs[i].panes.len() > 1 {
                                format!(" [{}]", self.tabs[i].panes.len())
                            } else {
                                String::new()
                            };
                            let label_text = format!("{}  {}{}{}", i + 1, notify_icon, self.tabs[i].title, pane_badge);
                            let unread = self.tabs[i].has_unread();
                            let rich = if is_active {
                                RichText::new(label_text).color(Color32::WHITE).strong()
                            } else if unread {
                                RichText::new(label_text).color(Color32::from_rgb(226, 232, 240))
                            } else {
                                RichText::new(label_text).color(Color32::from_rgb(155, 165, 180))
                            };

                            let tab_resp = ui
                                .add(egui::SelectableLabel::new(is_active, rich))
                                .interact(Sense::click_and_drag());
                            let t_rect = tab_resp.rect;
                            tab_rects.push((i, t_rect));

                            // Полоса прогресса сверху над заголовком вкладки (как в Tabby)
                            if let Some(pct) = self.tabs[i].max_progress() {
                                let p_rect = Rect::from_min_max(
                                    t_rect.min,
                                    Pos2::new(t_rect.min.x + t_rect.width() * pct.clamp(0.05, 1.0), t_rect.min.y + 2.5),
                                );
                                ui.painter().rect_filled(p_rect, 0.0, Color32::from_rgb(56, 189, 248));
                            }

                            // Подчёркивание снизу для новой активности в неактивной вкладке
                            if unread && !is_active {
                                let u_rect = Rect::from_min_max(
                                    Pos2::new(t_rect.min.x, t_rect.max.y - 2.0),
                                    t_rect.max,
                                );
                                ui.painter().rect_filled(u_rect, 0.0, Color32::from_rgb(59, 130, 246));
                            }

                            if tab_resp.clicked() {
                                self.active_tab_index = i;
                                self.clear_selection();
                            }
                            if tab_resp.double_clicked() {
                                start_rename = Some(i);
                            }
                            if tab_resp.drag_started() {
                                self.dragging_tab_index = Some(i);
                                self.active_tab_index = i;
                            }

                            tab_resp.context_menu(|ui| {
                                if ui.button("✏ Переименовать").clicked() {
                                    start_rename = Some(i);
                                    ui.close_menu();
                                }
                                if ui.button("🔄 Переподключить вкладку").clicked() {
                                    tab_to_reconnect = Some(i);
                                    ui.close_menu();
                                }
                                let mut notify_val = self.tabs[i].any_notify();
                                if ui
                                    .checkbox(&mut notify_val, "🔔 Уведомить о завершении команды")
                                    .changed()
                                {
                                    self.tabs[i].set_all_notify(notify_val);
                                }
                                ui.separator();
                                if i > 0 && ui.button("◀ Сдвинуть влево (Cmd+Shift+←)").clicked() {
                                    swap_tabs = Some((i, i - 1));
                                    ui.close_menu();
                                }
                                if i + 1 < num_tabs && ui.button("▶ Сдвинуть вправо (Cmd+Shift+→)").clicked() {
                                    swap_tabs = Some((i, i + 1));
                                    ui.close_menu();
                                }
                                ui.separator();
                                if ui.button("❌ Закрыть вкладку").clicked() {
                                    tab_to_close = Some(i);
                                    ui.close_menu();
                                }
                            });
// === END: [2026-11-27] Полоса прогресса сверху, подчёркивание активности снизу и настройка 🔔 в контекстном меню вкладки ===

                            if is_active && ui.small_button("×").clicked() {
                                tab_to_close = Some(i);
                            }
                        }
                    }

                    // Плавная перестановка по координате курсора относительно центров соседних вкладок
                    if let Some(drag_idx) = self.dragging_tab_index {
                        let primary_down = ctx.input(|inp| inp.pointer.primary_down());
                        if primary_down {
                            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                            if let Some(pos) = ctx.input(|inp| inp.pointer.hover_pos()) {
                                if drag_idx > 0 {
                                    if let Some((_, left_r)) = tab_rects.iter().find(|(idx, _)| *idx == drag_idx - 1) {
                                        if pos.x < left_r.center().x {
                                            swap_tabs = Some((drag_idx, drag_idx - 1));
                                            self.dragging_tab_index = Some(drag_idx - 1);
                                        }
                                    }
                                }
                                if swap_tabs.is_none() && drag_idx + 1 < num_tabs {
                                    if let Some((_, right_r)) = tab_rects.iter().find(|(idx, _)| *idx == drag_idx + 1) {
                                        if pos.x > right_r.center().x {
                                            swap_tabs = Some((drag_idx, drag_idx + 1));
                                            self.dragging_tab_index = Some(drag_idx + 1);
                                        }
                                    }
                                }
                            }
                        } else {
                            self.dragging_tab_index = None;
                            self.save_tabs_state();
                        }
                    }
// === END: [2026-11-27] Плавное перетаскивание вкладок мышью по центрам прямоугольников ===

                    if let Some(i) = start_rename {
                        self.renaming_tab_index = Some(i);
                        self.renaming_tab_buf = self.tabs[i].title.clone();
                        self.renaming_just_started = true;
                    }
                    if let Some((a, b)) = swap_tabs {
                        self.tabs.swap(a, b);
                        if self.active_tab_index == a {
                            self.active_tab_index = b;
                        } else if self.active_tab_index == b {
                            self.active_tab_index = a;
                        }
                        self.save_tabs_state();
                    }
                    if save_after_rename {
                        self.save_tabs_state();
                    }

                    if let Some(idx) = tab_to_reconnect {
                        if let Some(t) = self.tabs.get_mut(idx) {
                            t.reconnect_all();
                        }
                    }
                    if let Some(idx) = tab_to_close {
                        self.active_tab_index = idx;
                        self.close_current_tab();
                    }
// === END: [2026-11-27] Переименование всех вкладок, перетаскивание мышью и контекстное меню ===

                    // --- ПРАВАЯ ЧАСТЬ: Все управляющие кнопки в одну строку справа ---
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("⚙").on_hover_text("Настройки и профили").clicked() {
                            self.show_settings_modal = true;
                        }

                        if ui.button("A+").on_hover_text("Увеличить шрифт").clicked() {
                            self.profile_store.font_size = (self.profile_store.font_size + 1.0).min(28.0);
                            let _ = self.profile_store.save();
                        }
                        ui.label(
                            RichText::new(format!("{:.0}px", self.profile_store.font_size))
                                .color(Color32::from_rgb(180, 190, 205)),
                        );
                        if ui.button("A-").on_hover_text("Уменьшить шрифт").clicked() {
                            self.profile_store.font_size = (self.profile_store.font_size - 1.0).max(10.0);
                            let _ = self.profile_store.save();
                        }

                        ui.separator();

                        // Кнопка SFTP Файлы для текущей активной панели
                        if let Some(tab) = self.tabs.get_mut(self.active_tab_index) {
                            if let Some(sess) = tab.active_session_mut() {
                                if sess.is_ssh() {
                                    let btn = if sess.sftp_open {
                                        RichText::new("📁 Файлы").color(Color32::from_rgb(96, 165, 250)).strong()
                                    } else {
                                        RichText::new("📁 Файлы").color(Color32::from_rgb(226, 232, 240))
                                    };
                                    if ui.button(btn).clicked() {
                                        sess.sftp_open = !sess.sftp_open;
                                        if sess.sftp_open {
                                            self.sftp_panel_gen = self.sftp_panel_gen.wrapping_add(1);
                                        self.sftp_last_sig = (String::new(), 0);
                                            sess.request_sftp_list("");
                                        }
                                    }
                                }
                            }
                        }

// === START: [2026-11-27] Кнопки Broadcast и Split в верхней панели ===
                        if let Some(tab) = self.tabs.get_mut(self.active_tab_index) {
                            if tab.panes.len() > 1 {
                                let b_text = match tab.broadcast_mode {
                                    BroadcastMode::Off => RichText::new("📡 Выкл")
                                        .color(Color32::from_rgb(155, 165, 180)),
                                    BroadcastMode::All => RichText::new(format!("📡 Все ({})", tab.panes.len()))
                                        .color(Color32::from_rgb(251, 146, 60))
                                        .strong(),
                                    BroadcastMode::Selected => {
                                        let cnt = tab.target_pane_indices().len();
                                        RichText::new(format!("📡 Выбр ({}/{})", cnt, tab.panes.len()))
                                            .color(Color32::from_rgb(250, 204, 21))
                                            .strong()
                                    }
                                };
                                ui.menu_button(b_text, |ui| {
                                    if ui
                                        .selectable_label(tab.broadcast_mode == BroadcastMode::Off, "Выкл (только активная)")
                                        .clicked()
                                    {
                                        tab.broadcast_mode = BroadcastMode::Off;
                                        ui.close_menu();
                                    }
                                    if ui
                                        .selectable_label(tab.broadcast_mode == BroadcastMode::All, "📡 Во все панели вкладки")
                                        .clicked()
                                    {
                                        tab.broadcast_mode = BroadcastMode::All;
                                        tab.broadcast_targets = (0..tab.panes.len()).collect();
                                        ui.close_menu();
                                    }
                                    if ui
                                        .selectable_label(tab.broadcast_mode == BroadcastMode::Selected, "📡 В выбранные панели:")
                                        .clicked()
                                    {
                                        tab.broadcast_mode = BroadcastMode::Selected;
                                    }
                                    ui.separator();
                                    for idx in 0..tab.panes.len() {
                                        let mut checked = tab.broadcast_mode == BroadcastMode::All
                                            || (tab.broadcast_mode == BroadcastMode::Selected
                                                && tab.broadcast_targets.contains(&idx));
                                        let label = format!("[{}] {}", idx + 1, tab.panes[idx].title);
                                        if ui.checkbox(&mut checked, label).changed() {
                                            if tab.broadcast_mode == BroadcastMode::All {
                                                tab.broadcast_targets = (0..tab.panes.len()).collect();
                                            }
                                            tab.broadcast_mode = BroadcastMode::Selected;
                                            if checked {
                                                tab.broadcast_targets.insert(idx);
                                            } else {
                                                tab.broadcast_targets.remove(&idx);
                                            }
                                        }
                                    }
                                });
                            }
                        }

                        if !self.tabs.is_empty() {
                            if ui
                                .button("🔄")
                                .on_hover_text("Переподключить все панели вкладки")
                                .clicked()
                            {
                                if let Some(tab) = self.tabs.get_mut(self.active_tab_index) {
                                    tab.reconnect_all();
                                }
                            }
                            if ui
                                .button("⬓")
                                .on_hover_text("Разделить вниз (Cmd+Shift+D)")
                                .clicked()
                            {
                                self.pending_split = Some(false);
                                self.open_quick_connect();
                            }
                            if ui
                                .button("◫")
                                .on_hover_text("Разделить вправо (Cmd+D)")
                                .clicked()
                            {
                                self.pending_split = Some(true);
                                self.open_quick_connect();
                            }
                        }
// === END: [2026-11-27] Кнопки Broadcast и Split в верхней панели ===

                        if ui
                            .button(
                                RichText::new("🔌 Подключиться")
                                    .color(Color32::from_rgb(74, 222, 128)),
                            )
                            .on_hover_text("Быстрое подключение (Cmd+E)")
                            .clicked()
                        {
                            self.pending_split = None;
                            self.open_quick_connect();
                        }
// === END: [2026-11-27] Обновление кнопок Файлы (sftp_panel_gen) и Подключиться (open_quick_connect) ===

                        if ui
                            .button("➕ Вкладка")
                            .on_hover_text("Новая локальная консоль (Cmd+T)")
                            .clicked()
                        {
                            self.open_local_tab();
                        }
                    });
                });
            });
        } // end if !self.rdp_fullscreen

        // Модальное окно Quick Connect (Cmd+E)
        if self.show_quick_connect {
            egui::Window::new("🚀 Быстрое подключение (Cmd+E)")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::new(0.0, -80.0))
                .show(ctx, |ui| {
                    ui.set_min_width(420.0);
// === START: [2026-11-27] Переключатель протокола SSH / RDP в окне быстрого подключения ===
                    ui.horizontal(|ui| {
                        ui.label("Протокол:");
                        if ui
                            .selectable_label(
                                self.quick_connect_protocol == ProtocolKind::Ssh,
                                "🔌 SSH",
                            )
                            .clicked()
                        {
                            self.quick_connect_protocol = ProtocolKind::Ssh;
                            if self.quick_connect_port.trim() == "3389" {
                                self.quick_connect_port = "22".to_string();
                            }
                        }
                        if ui
                            .selectable_label(
                                self.quick_connect_protocol == ProtocolKind::Rdp,
                                "🖥 RDP",
                            )
                            .clicked()
                        {
                            self.quick_connect_protocol = ProtocolKind::Rdp;
                            if self.quick_connect_port.trim() == "22" {
                                self.quick_connect_port = "3389".to_string();
                            }
                        }
                    });
                    ui.add_space(4.0);
// === END: [2026-11-27] Переключатель протокола SSH / RDP в окне быстрого подключения ===
                    ui.label("Хост, IP или имя из профиля / ~/.ssh/config:");
                    let hint = if self.quick_connect_protocol == ProtocolKind::Rdp {
                        "например: 192.168.1.50 или Administrator@192.168.1.50"
                    } else {
                        "например: srv.my или admin@192.168.1.1 (или rdp://хост)"
                    };
                    let host_edit = ui.add(
                        egui::TextEdit::singleline(&mut self.quick_connect_query)
                            .desired_width(f32::INFINITY)
                            .hint_text(hint),
                    );
// === START: [2026-11-27] Блокировка vertical_arrows в host_edit (чтобы стрелки не прыгали в начало/конец текста) ===
                    if self.quick_connect_just_opened {
                        host_edit.request_focus();
                        self.quick_connect_just_opened = false;
                    }
                    if host_edit.has_focus() {
                        ui.memory_mut(|m| {
                            m.set_focus_lock_filter(
                                host_edit.id,
                                EventFilter {
                                    vertical_arrows: true,
                                    ..Default::default()
                                },
                            );
                        });
                    }
// === END: [2026-11-27] Блокировка vertical_arrows в host_edit (чтобы стрелки не прыгали в начало/конец текста) ===

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Пользователь:");
                        let user_edit = ui.add(
                            egui::TextEdit::singleline(&mut self.quick_connect_username)
                                .desired_width(140.0),
                        );
                        if user_edit.gained_focus() {
                            if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), user_edit.id) {
                                let len = self.quick_connect_username.chars().count();
                                state.cursor.set_char_range(Some(CCursorRange::two(
                                    CCursor::new(0),
                                    CCursor::new(len),
                                )));
                                state.store(ui.ctx(), user_edit.id);
                            }
                        }

                        ui.label("Порт:");
                        let port_edit = ui.add(
                            egui::TextEdit::singleline(&mut self.quick_connect_port)
                                .desired_width(50.0),
                        );
                        if port_edit.gained_focus() {
                            if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), port_edit.id) {
                                let len = self.quick_connect_port.chars().count();
                                state.cursor.set_char_range(Some(CCursorRange::two(
                                    CCursor::new(0),
                                    CCursor::new(len),
                                )));
                                state.store(ui.ctx(), port_edit.id);
                            }
                        }
                    });

                    ui.horizontal(|ui| {
                        ui.label("Пароль (опц.):");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.quick_connect_password)
                                .password(true)
                                .desired_width(240.0)
                                .hint_text("если не используется ключ/агент"),
                        );
                    });

                    ui.add_space(4.0);
                    if self.quick_connect_protocol == ProtocolKind::Ssh {
                        ui.checkbox(
                            &mut self.quick_connect_cisco,
                            "🛡 Режим Cisco ASA / Network Hardware (VT100 + Paste Delay)",
                        );
                    } else {
                        ui.checkbox(
                            &mut self.quick_connect_rdp_external,
                            "🖥 Открыть во внешнем клиенте (Windows App / mstsc / xfreerdp)",
                        );
                        if !self.profile_store.saved_credentials.is_empty() {
                            ui.horizontal(|ui| {
                                ui.label("Учётная запись:");
                                let sel_label = self
                                    .quick_connect_rdp_cred_id
                                    .as_deref()
                                    .and_then(|id| self.profile_store.saved_credentials.iter().find(|c| c.id == id))
                                    .map(|c| c.label.as_str())
                                    .unwrap_or("Своя (из полей выше)");
                                egui::ComboBox::from_id_salt("qc_rdp_cred")
                                    .selected_text(sel_label)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(
                                            &mut self.quick_connect_rdp_cred_id,
                                            None,
                                            "Своя (из полей выше)",
                                        );
                                        for c in &self.profile_store.saved_credentials {
                                            ui.selectable_value(
                                                &mut self.quick_connect_rdp_cred_id,
                                                Some(c.id.clone()),
                                                &c.label,
                                            );
                                        }
                                    });
                            });
                        }
                    }
                    ui.checkbox(&mut self.quick_connect_save, "Сохранить в профили");

// === START: [2026-11-27] Умный Quick Connect: сортировка по релевантности, стрелки вверх/вниз, Enter vs Shift+Enter vs Cmd+Enter ===
                    let query = self.quick_connect_query.trim().to_lowercase();
                    if host_edit.changed() {
                        self.quick_connect_selected_idx = 0;
                    }

                    let mut scored_matches: Vec<(u8, usize, Profile)> = if query.is_empty() {
                        Vec::new()
                    } else {
                        self.profile_store
                            .profiles
                            .iter()
                            .filter_map(|p| {
                                let name_l = p.name.to_lowercase();
                                let host_l = p.host.to_lowercase();
                                let score = if name_l == query || host_l == query {
                                    0
                                } else if name_l.starts_with(&query) || host_l.starts_with(&query) {
                                    1
                                } else if name_l.contains(&query) || host_l.contains(&query) {
                                    2
                                } else {
                                    return None;
                                };
                                Some((score, name_l.len().min(host_l.len()), p.clone()))
                            })
                            .collect()
                    };
                    scored_matches.sort_by(|a, b| {
                        a.0.cmp(&b.0)
                            .then(a.1.cmp(&b.1))
                            .then(a.2.name.to_lowercase().cmp(&b.2.name.to_lowercase()))
                    });
                    let matches: Vec<Profile> =
                        scored_matches.into_iter().take(6).map(|x| x.2).collect();

                    if !matches.is_empty() {
                        if self.quick_connect_selected_idx >= matches.len() {
                            self.quick_connect_selected_idx = 0;
                        }
                        if ui.input(|i| i.key_pressed(Key::ArrowDown)) {
                            self.quick_connect_selected_idx =
                                (self.quick_connect_selected_idx + 1) % matches.len();
                        }
                        if ui.input(|i| i.key_pressed(Key::ArrowUp)) {
                            self.quick_connect_selected_idx = if self.quick_connect_selected_idx == 0 {
                                matches.len() - 1
                            } else {
                                self.quick_connect_selected_idx - 1
                            };
                        }
                    }

                    let mut connect_profile: Option<Profile> = None;
                    let mut edit_profile: Option<Profile> = None;

                    if !matches.is_empty() {
                        ui.separator();
                        ui.label(
                            RichText::new(
                                "Подходящие профили (↑↓ выбор, Enter — профиль, Shift+Enter — как новый, Cmd+Enter — ред.):",
                            )
                            .italics(),
                        );
                        for (idx, p) in matches.iter().enumerate() {
                            let is_sel = idx == self.quick_connect_selected_idx;
                            ui.horizontal(|ui| {
                                let proto_tag = if p.protocol == ProtocolKind::Rdp {
                                    "🖥 [RDP] "
                                } else {
                                    ""
                                };
                                let label = format!(
                                    "{} {}{} ({}@{}:{})",
                                    if is_sel { "▶" } else if p.protocol == ProtocolKind::Rdp { "🖥" } else { "🔌" },
                                    proto_tag,
                                    p.name,
                                    p.username,
                                    p.host,
                                    p.port
                                );
                                let rich = if is_sel {
                                    RichText::new(label).color(Color32::WHITE).strong()
                                } else {
                                    RichText::new(label).color(Color32::from_rgb(185, 195, 210))
                                };
                                if ui.selectable_label(is_sel, rich).clicked() {
                                    connect_profile = Some(p.clone());
                                }
                                if ui.small_button("✏").on_hover_text("Редактировать профиль").clicked() {
                                    edit_profile = Some(p.clone());
                                }
// === START: [2026-11-27] Кнопка удаления профиля с подтверждением в быстром подключении ===
                                if ui.small_button("🗑").on_hover_text("Удалить профиль").clicked() {
                                    self.confirm_delete_profile = Some((p.id.clone(), p.name.clone()));
                                }
// === END: [2026-11-27] Кнопка удаления профиля с подтверждением в быстром подключении ===
                            });
                        }
                    }

                    if let Some(p) = connect_profile {
                        self.connect_with_profile(p);
                    } else if let Some(p) = edit_profile {
                        self.show_quick_connect = false;
                        self.open_profile_editor(p);
                    }

// === START: [2026-11-27] Диалог подтверждения удаления профиля ===
                    if let Some((del_id, del_name)) = self.confirm_delete_profile.clone() {
                        egui::Window::new("Подтверждение удаления")
                            .collapsible(false)
                            .resizable(false)
                            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                            .show(ctx, |ui| {
                                ui.label(format!("Удалить профиль «{}»?", del_name));
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    if ui.button("🗑 Удалить").clicked() {
                                        self.profile_store.profiles.retain(|pr| pr.id != del_id);
                                        let _ = self.profile_store.save();
                                        self.confirm_delete_profile = None;
                                    }
                                    if ui.button("Отмена").clicked() {
                                        self.confirm_delete_profile = None;
                                    }
                                });
                            });
                    }
// === END: [2026-11-27] Диалог подтверждения удаления профиля ===

                    ui.separator();
                    let (enter_plain, shift_enter, cmd_enter, esc_pressed) = ui.input(|i| {
                        let cmd = i.modifiers.mac_cmd || i.modifiers.command || i.modifiers.ctrl;
                        let shift = i.modifiers.shift;
                        (
                            i.key_pressed(Key::Enter) && !cmd && !shift,
                            i.key_pressed(Key::Enter) && shift && !cmd,
                            i.key_pressed(Key::Enter) && cmd,
                            i.key_pressed(Key::Escape),
                        )
                    });

                    ui.horizontal(|ui| {
                        if cmd_enter && !matches.is_empty() {
                            let chosen = matches[self.quick_connect_selected_idx].clone();
                            self.show_quick_connect = false;
                            self.open_profile_editor(chosen);
                        }

                        let has_query = !self.quick_connect_query.trim().is_empty();
                        if (ui.button(RichText::new("Подключиться (Enter)").strong()).clicked()
                            || enter_plain)
                            && has_query
                        {
                            if let Some(chosen) = matches.get(self.quick_connect_selected_idx).cloned() {
                                self.connect_with_profile(chosen);
                            } else {
                                let host = self.quick_connect_query.clone();
                                let is_cisco = self.quick_connect_cisco;
                                self.connect_to_host(&host, is_cisco);
                            }
                        }

                        if (ui
                            .button("Как новый (Shift+Enter)")
                            .on_hover_text("Подключиться строго по введённому имени/IP с настройками по умолчанию")
                            .clicked()
                            || shift_enter)
                            && has_query
                        {
                            let host = self.quick_connect_query.clone();
                            let is_cisco = self.quick_connect_cisco;
                            self.connect_as_adhoc(&host, is_cisco);
                        }

                        if ui.button("Отмена (Esc)").clicked() || esc_pressed {
                            self.show_quick_connect = false;
                            self.pending_split = None;
                            self.suppress_terminal_input_frames = 2;
                        }
                    });
// === END: [2026-11-27] Умный Quick Connect: сортировка по релевантности, стрелки вверх/вниз, Enter vs Shift+Enter vs Cmd+Enter ===
                });
        }

        // Окно Настроек и Профилей (закрывается по Esc)
        if self.show_settings_modal {
            let esc_pressed = ctx.input(|i| i.key_pressed(Key::Escape));
            if esc_pressed && self.editing_profile.is_none() && self.capturing_hotkey.is_none() {
                self.show_settings_modal = false;
                self.suppress_terminal_input_frames = 2;
            } else {
                let mut open_flag = self.show_settings_modal;
                let mut connect_prof: Option<Profile> = None;
                let mut edit_prof: Option<Profile> = None;
                let mut delete_id: Option<String> = None;

// === START: [2026-11-27] Предсказуемый размер окна настроек ===
                let max_scroll_h = (ctx.screen_rect().height() - 180.0).max(240.0);
                egui::Window::new("⚙ Настройки и профили")
                    .open(&mut open_flag)
                    .resizable(true)
                    .default_size([660.0, 560.0])
                    .min_width(500.0)
                    .max_width(820.0)
// === END: [2026-11-27] Предсказуемый размер окна настроек ===
                    .show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .selectable_label(
                                    self.settings_tab == SettingsTab::Appearance,
                                    "🎨 Внешний вид и уведомления",
                                )
                                .clicked()
                            {
                                self.settings_tab = SettingsTab::Appearance;
                            }
                            if ui
                                .selectable_label(
                                    self.settings_tab == SettingsTab::Highlight,
                                    "🖍 Подсветка",
                                )
                                .clicked()
                            {
                                self.settings_tab = SettingsTab::Highlight;
                            }
                            if ui
                                .selectable_label(
                                    self.settings_tab == SettingsTab::Hotkeys,
                                    "⌨ Хоткеи",
                                )
                                .clicked()
                            {
                                self.settings_tab = SettingsTab::Hotkeys;
                            }
                            if ui
                                .selectable_label(
                                    self.settings_tab == SettingsTab::Profiles,
                                    "🌐 Профили подключений",
                                )
                                .clicked()
                            {
                                self.settings_tab = SettingsTab::Profiles;
                            }
                            if ui
                                .selectable_label(
                                    self.settings_tab == SettingsTab::Credentials,
                                    "🔑 Учётные записи",
                                )
                                .clicked()
                            {
                                self.settings_tab = SettingsTab::Credentials;
                            }
                        });
                        ui.separator();

                        match self.settings_tab {
                            SettingsTab::Appearance => {
                                egui::Grid::new("appearance_grid")
                                    .num_columns(2)
                                    .spacing([12.0, 10.0])
                                    .show(ui, |ui| {
// === START: [2026-11-27] Добавление настройки размера шрифта интерфейса (ui_font_size) ===
                                        ui.label("Масштаб интерфейса:");
                                        ui.horizontal(|ui| {
                                            if ui
                                                .add(
                                                    egui::Slider::new(
                                                        &mut self.profile_store.ui_scale,
                                                        0.80..=2.0,
                                                    )
                                                    .step_by(0.05),
                                                )
                                                .changed()
                                            {
                                                let _ = self.profile_store.save();
                                            }
                                            if ui.button("Сброс").clicked() {
                                                self.profile_store.ui_scale = 1.0;
                                                let _ = self.profile_store.save();
                                            }
                                        });
                                        ui.end_row();

                                        ui.label("Шрифт интерфейса (кнопки, SFTP):");
                                        if ui
                                            .add(
                                                egui::Slider::new(
                                                    &mut self.profile_store.ui_font_size,
                                                    11.0..=24.0,
                                                )
                                                .step_by(0.5)
                                                .suffix(" px"),
                                            )
                                            .changed()
                                        {
                                            let _ = self.profile_store.save();
                                        }
                                        ui.end_row();
// === END: [2026-11-27] Добавление настройки размера шрифта интерфейса (ui_font_size) ===

                                        ui.label("Размер шрифта терминала:");
                                        if ui
                                            .add(
                                                egui::Slider::new(
                                                    &mut self.profile_store.font_size,
                                                    10.0..=28.0,
                                                )
                                                .step_by(0.5)
                                                .suffix(" px"),
                                            )
                                            .changed()
                                        {
                                            let _ = self.profile_store.save();
                                        }
                                        ui.end_row();

                                        ui.label("Шрифт терминала:");
                                        ui.horizontal(|ui| {
                                            for fam in ["Menlo", "SF Mono", "Monaco"] {
                                                if ui
                                                    .selectable_label(
                                                        self.profile_store.font_family == fam,
                                                        fam,
                                                    )
                                                    .clicked()
                                                {
                                                    self.profile_store.font_family = fam.to_string();
                                                    let _ = self.profile_store.save();
                                                }
                                            }
                                        });
                                        ui.end_row();

                                        ui.label("Цветовая тема:");
                                        ui.vertical(|ui| {
                                            for &th in TerminalTheme::all() {
                                                if ui
                                                    .selectable_label(
                                                        self.profile_store.theme == th,
                                                        th.label(),
                                                    )
                                                    .clicked()
                                                {
                                                    self.profile_store.theme = th;
                                                    let _ = self.profile_store.save();
                                                }
                                            }
                                        });
                                        ui.end_row();
// === START: [2026-11-27] Настройка восстановления вкладок при открытии программы ===
                                        ui.label("Запуск:");
                                        if ui
                                            .checkbox(
                                                &mut self.profile_store.restore_tabs_on_startup,
                                                "Восстанавливать открытые вкладки и историю прошлой сессии",
                                            )
                                            .changed()
                                        {
                                            let _ = self.profile_store.save();
                                        }
                                        ui.end_row();

// === START: [2026-11-27] Настройка глубины истории терминала (scrollback_lines) для экономии ОЗУ ===
                                        ui.label("Строк истории (scrollback):");
                                        if ui
                                            .add(
                                                egui::DragValue::new(
                                                    &mut self.profile_store.scrollback_lines,
                                                )
                                                .range(200..=10000)
                                                .speed(50.0),
                                            )
                                            .on_hover_text("Влияет на потребление ОЗУ (меньше строк = меньше памяти)")
                                            .changed()
                                        {
                                            set_global_scrollback(self.profile_store.scrollback_lines);
                                            let _ = self.profile_store.save();
                                        }
                                        ui.end_row();
// === END: [2026-11-27] Настройка глубины истории терминала (scrollback_lines) для экономии ОЗУ ===

// === START: [2026-11-27] Расширенные настройки уведомлений (строки, длительность, пауза, исключения, ошибки) ===
                                        ui.label("Строк вывода в уведомлении:");
                                        if ui
                                            .add(
                                                egui::DragValue::new(
                                                    &mut self.profile_store.notify_output_lines,
                                                )
                                                .range(0..=10)
                                                .speed(0.1),
                                            )
                                            .changed()
                                        {
                                            let _ = self.profile_store.save();
                                        }
                                        ui.end_row();

                                        ui.label("Мин. длительность команды (сек):");
                                        if ui
                                            .add(
                                                egui::DragValue::new(
                                                    &mut self.profile_store.notify_min_duration_secs,
                                                )
                                                .range(1..=120)
                                                .speed(0.2),
                                            )
                                            .changed()
                                        {
                                            let _ = self.profile_store.save();
                                        }
                                        ui.end_row();

                                        ui.label("Пауза тишины перед проверкой (мс):");
                                        if ui
                                            .add(
                                                egui::DragValue::new(
                                                    &mut self.profile_store.notify_idle_ms,
                                                )
                                                .range(300..=30000)
                                                .speed(50.0),
                                            )
                                            .changed()
                                        {
                                            let _ = self.profile_store.save();
                                        }
                                        ui.end_row();

                                        ui.label("Исключения промпта (через запятую):");
                                        if ui
                                            .add(
                                                egui::TextEdit::singleline(
                                                    &mut self.profile_store.notify_prompt_exclude,
                                                )
                                                .desired_width(220.0),
                                            )
                                            .changed()
                                        {
                                            let _ = self.profile_store.save();
                                        }
                                        ui.end_row();

                                        ui.label("Ключевые слова ошибок (для ❌):");
                                        if ui
                                            .add(
                                                egui::TextEdit::singleline(
                                                    &mut self.profile_store.notify_error_keywords,
                                                )
                                                .desired_width(220.0),
                                            )
                                            .changed()
                                        {
                                            let _ = self.profile_store.save();
                                        }
                                        ui.end_row();
                                    });
// === END: [2026-11-27] Настройка восстановления вкладок при открытии программы ===
                            }
// === START: [2026-11-27] Вкладка настроек семантической подсветки ===
                            SettingsTab::Highlight => {
                                let hs = &mut self.profile_store.highlight_settings;
                                let mut changed = false;
                                ui.horizontal(|ui| {
                                    if ui
                                        .checkbox(&mut hs.enabled, "Включить семантическую подсветку (вне mc/vim)")
                                        .changed()
                                    {
                                        changed = true;
                                    }
                                    if ui.button("↺ Сбросить по умолчанию").clicked() {
                                        *hs = HighlightSettings::default();
                                        changed = true;
                                    }
                                });
                                ui.separator();

                                ui.add_enabled_ui(hs.enabled, |ui| {
                                    egui::Grid::new("highlight_settings_grid")
                                        .num_columns(3)
                                        .spacing([10.0, 6.0])
                                        .show(ui, |ui| {
                                            fn row_toggle(
                                                ui: &mut egui::Ui,
                                                changed: &mut bool,
                                                label: &str,
                                                en: &mut bool,
                                                col: &mut [u8; 3],
                                            ) {
                                                if ui.checkbox(en, label).changed() {
                                                    *changed = true;
                                                }
                                                if ui.color_edit_button_srgb(col).changed() {
                                                    *changed = true;
                                                }
                                            }

                                            row_toggle(ui, &mut changed, "IPv4 / CIDR:", &mut hs.ipv4_enabled, &mut hs.ipv4_color);
                                            ui.label("192.168.1.1, 10.0.0.0/24");
                                            ui.end_row();

                                            row_toggle(ui, &mut changed, "IPv6:", &mut hs.ipv6_enabled, &mut hs.ipv6_color);
                                            ui.label("2a01:540::1, fe80::1/64");
                                            ui.end_row();

                                            row_toggle(ui, &mut changed, "MAC-адреса:", &mut hs.mac_enabled, &mut hs.mac_color);
                                            ui.label("aa:bb:cc:dd:ee:ff, aabb.ccdd.eeff");
                                            ui.end_row();

                                            row_toggle(ui, &mut changed, "URL:", &mut hs.url_enabled, &mut hs.url_color);
                                            ui.label("http://..., https://...");
                                            ui.end_row();

                                            row_toggle(ui, &mut changed, "Время:", &mut hs.time_enabled, &mut hs.time_color);
                                            ui.label("05:28:03, 12:30:45.123");
                                            ui.end_row();

                                            row_toggle(ui, &mut changed, "Пути и флаги:", &mut hs.paths_flags_enabled, &mut hs.paths_flags_color);
                                            ui.label("/etc/..., --flag, -rf");
                                            ui.end_row();

                                            row_toggle(ui, &mut changed, "Числа / единицы:", &mut hs.numbers_units_enabled, &mut hs.numbers_units_color);
                                            ui.label("72ms, 19.9 MiB, 45%");
                                            ui.end_row();

                                            row_toggle(ui, &mut changed, "Ошибки:", &mut hs.errors_enabled, &mut hs.errors_color);
                                            if ui.add(egui::TextEdit::singleline(&mut hs.errors_keywords).desired_width(240.0)).changed() {
                                                changed = true;
                                            }
                                            ui.end_row();

                                            row_toggle(ui, &mut changed, "Предупреждения:", &mut hs.warnings_enabled, &mut hs.warnings_color);
                                            if ui.add(egui::TextEdit::singleline(&mut hs.warnings_keywords).desired_width(240.0)).changed() {
                                                changed = true;
                                            }
                                            ui.end_row();

                                            row_toggle(ui, &mut changed, "Успех / статусы:", &mut hs.ok_enabled, &mut hs.ok_color);
                                            if ui.add(egui::TextEdit::singleline(&mut hs.ok_keywords).desired_width(240.0)).changed() {
                                                changed = true;
                                            }
                                            ui.end_row();
                                        });
                                });

                                if changed {
                                    self.profile_store.highlight_terminal_syntax = hs.enabled;
                                    let _ = self.profile_store.save();
                                }
                            }
// === END: [2026-11-27] Вкладка настроек семантической подсветки ===
// === START: [2026-11-27] Вкладка настроек горячих клавиш (переназначение и сброс) ===
                            SettingsTab::Hotkeys => {
                                if let Some(target_id) = self.capturing_hotkey {
                                    let captured = ctx.input(|i| {
                                        for ev in &i.events {
                                            if let egui::Event::Key {
                                                key,
                                                pressed: true,
                                                modifiers,
                                                ..
                                            } = ev
                                            {
                                                if *key == Key::Escape {
                                                    return Some(None);
                                                }
                                                if let Some(kname) = key_to_str(*key) {
                                                    let cmd = if cfg!(target_os = "macos") {
                                                        modifiers.mac_cmd || modifiers.command
                                                    } else {
                                                        modifiers.ctrl
                                                    };
                                                    return Some(Some(HotkeyBinding::new(
                                                        cmd,
                                                        modifiers.shift,
                                                        modifiers.alt,
                                                        kname,
                                                    )));
                                                }
                                            }
                                        }
                                        None
                                    });
                                    if let Some(res) = captured {
                                        if let Some(new_hb) = res {
                                            let hk = &mut self.profile_store.hotkeys;
                                            match target_id {
                                                "new_local_tab" => hk.new_local_tab = new_hb,
                                                "quick_connect" => hk.quick_connect = new_hb,
                                                "split_right" => hk.split_right = new_hb,
                                                "split_down" => hk.split_down = new_hb,
                                                "next_pane" => hk.next_pane = new_hb,
                                                "prev_pane" => hk.prev_pane = new_hb,
                                                "close_pane_or_tab" => hk.close_pane_or_tab = new_hb,
                                                "copy_selection" => hk.copy_selection = new_hb,
                                                "move_tab_left" => hk.move_tab_left = new_hb,
                                                "move_tab_right" => hk.move_tab_right = new_hb,
                                                "font_increase" => hk.font_increase = new_hb,
                                                "font_decrease" => hk.font_decrease = new_hb,
                                                "reconnect_pane" => hk.reconnect_pane = new_hb,
                                                "toggle_broadcast" => hk.toggle_broadcast = new_hb,
                                                "rdp_fullscreen" => hk.rdp_fullscreen = new_hb,
                                                _ => {}
                                            }
                                            let _ = self.profile_store.save();
                                        }
                                        self.capturing_hotkey = None;
                                    }
                                }

                                ui.horizontal(|ui| {
                                    ui.label("Нажмите на комбинацию, затем нажмите новое сочетание клавиш (Cmd+1..9 всегда переключают вкладки):");
                                    if ui.button("↺ Сбросить по умолчанию").clicked() {
                                        self.profile_store.hotkeys = HotkeySettings::default();
                                        self.capturing_hotkey = None;
                                        let _ = self.profile_store.save();
                                    }
                                });
                                ui.separator();

// === START: [2026-11-27] Динамическая высота списка хоткеев ===
                                egui::ScrollArea::vertical().auto_shrink([true, true]).max_height(max_scroll_h).show(ui, |ui| {
// === END: [2026-11-27] Динамическая высота списка хоткеев ===
                                    let hk = &self.profile_store.hotkeys;
                                    let items: [(&'static str, &str, String); 15] = [
                                        ("new_local_tab", "Новая локальная вкладка", hk.new_local_tab.display_label()),
                                        ("quick_connect", "Быстрое подключение", hk.quick_connect.display_label()),
                                        ("split_right", "Разделить панель вправо", hk.split_right.display_label()),
                                        ("split_down", "Разделить панель вниз", hk.split_down.display_label()),
                                        ("next_pane", "Следующая панель", hk.next_pane.display_label()),
                                        ("prev_pane", "Предыдущая панель", hk.prev_pane.display_label()),
                                        ("close_pane_or_tab", "Закрыть панель / вкладку", hk.close_pane_or_tab.display_label()),
                                        ("copy_selection", "Копировать выделение", hk.copy_selection.display_label()),
                                        ("move_tab_left", "Сдвинуть вкладку влево", hk.move_tab_left.display_label()),
                                        ("move_tab_right", "Сдвинуть вкладку вправо", hk.move_tab_right.display_label()),
                                        ("font_increase", "Увеличить шрифт", hk.font_increase.display_label()),
                                        ("font_decrease", "Уменьшить шрифт", hk.font_decrease.display_label()),
                                        ("reconnect_pane", "Переподключить активное окно", hk.reconnect_pane.display_label()),
                                        ("toggle_broadcast", "Вкл/Выкл Broadcast (Во все)", hk.toggle_broadcast.display_label()),
                                        ("rdp_fullscreen", "RDP: во весь экран / оконный", hk.rdp_fullscreen.display_label()),
                                    ];
                                    egui::Grid::new("hotkeys_grid")
                                        .num_columns(2)
                                        .spacing([16.0, 6.0])
                                        .show(ui, |ui| {
                                            for (id, label, cur_lbl) in items {
                                                ui.label(label);
                                                let is_cap = self.capturing_hotkey == Some(id);
                                                let btn_txt = if is_cap {
                                                    RichText::new("Нажмите клавиши (Esc — отмена)...")
                                                        .color(Color32::from_rgb(251, 191, 36))
                                                        .strong()
                                                } else {
                                                    RichText::new(cur_lbl).strong()
                                                };
                                                if ui.button(btn_txt).clicked() {
                                                    self.capturing_hotkey = if is_cap { None } else { Some(id) };
                                                }
                                                ui.end_row();
                                            }
                                        });
                                });
                            }
// === END: [2026-11-27] Вкладка настроек горячих клавиш (переназначение и сброс) ===
                            SettingsTab::Profiles => {
// === START: [2026-11-27] Перенос default_username во вкладку УЗ ===
                                ui.horizontal(|ui| {
                                    if ui.button("➕ Новый профиль").clicked() {
                                        let mut np = Profile::default();
                                        np.username = self.profile_store.default_username.clone();
                                        edit_prof = Some(np);
                                    }
                                    ui.separator();
                                    ui.label("Фильтр:");
                                    ui.selectable_value(&mut self.profiles_filter, ProfileFilter::All, "Все");
                                    ui.selectable_value(&mut self.profiles_filter, ProfileFilter::Ssh, "🔌 SSH");
                                    ui.selectable_value(&mut self.profiles_filter, ProfileFilter::Rdp, "🖥 RDP");
                                });
// === END: [2026-11-27] Перенос default_username во вкладку УЗ ===
                                ui.separator();

                                let mut sorted: Vec<Profile> = self
                                    .profile_store
                                    .profiles
                                    .iter()
                                    .filter(|p| match self.profiles_filter {
                                        ProfileFilter::All => true,
                                        ProfileFilter::Ssh => p.protocol == ProtocolKind::Ssh,
                                        ProfileFilter::Rdp => p.protocol == ProtocolKind::Rdp,
                                    })
                                    .cloned()
                                    .collect();
                                sorted.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

// === START: [2026-11-27] Сетка профилей и динамическая высота ===
                                egui::ScrollArea::vertical().auto_shrink([true, true]).max_height(max_scroll_h).show(ui, |ui| {
                                    egui::Grid::new("profiles_grid")
                                        .striped(true)
                                        .min_col_width(0.0)
                                        .spacing([12.0, 4.0])
                                        .show(ui, |ui| {
                                            for p in &sorted {
                                                if p.protocol == ProtocolKind::Rdp {
                                                    ui.label(
                                                        RichText::new("🖥 RDP")
                                                            .small()
                                                            .strong()
                                                            .color(Color32::from_rgb(56, 189, 248)),
                                                    );
                                                } else {
                                                    ui.label(
                                                        RichText::new("🔌 SSH")
                                                            .small()
                                                            .strong()
                                                            .color(Color32::from_rgb(74, 222, 128)),
                                                    );
                                                }
                                                ui.label(RichText::new(&p.name).strong());
                                                let eff_user = if p.protocol == ProtocolKind::Rdp {
                                                    let cid = p.rdp_credential_id.as_deref().or_else(|| {
                                                        if p.username.trim().is_empty() {
                                                            self.profile_store.default_rdp_credential_id.as_deref()
                                                        } else {
                                                            None
                                                        }
                                                    });
                                                    cid.and_then(|id| {
                                                        self.profile_store
                                                            .saved_credentials
                                                            .iter()
                                                            .find(|c| c.id == id)
                                                    })
                                                    .map(|c| {
                                                        if c.domain.is_empty() {
                                                            c.username.clone()
                                                        } else {
                                                            format!("{}\\{}", c.domain, c.username)
                                                        }
                                                    })
                                                    .unwrap_or_else(|| p.username.clone())
                                                } else {
                                                    p.username.clone()
                                                };
                                                let mode_badge = if p.cisco_mode { " [Cisco]" } else { "" };
                                                ui.label(format!(
                                                    "{}@{}:{}{}",
                                                    eff_user, p.host, p.port, mode_badge
                                                ));
                                                ui.horizontal(|ui| {
                                                    if ui.small_button("🔌").on_hover_text("Подключиться").clicked() {
                                                        connect_prof = Some(p.clone());
                                                    }
                                                    if ui.small_button("✏").on_hover_text("Редактировать").clicked() {
                                                        edit_prof = Some(p.clone());
                                                    }
                                                    if ui.small_button("🗑").on_hover_text("Удалить").clicked() {
                                                        delete_id = Some(p.id.clone());
                                                    }
                                                });
                                                ui.end_row();
                                            }
                                        });
                                });
// === END: [2026-11-27] Сетка профилей и динамическая высота ===
                            }
                            SettingsTab::Credentials => {
// === START: [2026-11-27] Пользователь по умолчанию для SSH во вкладке УЗ ===
                                ui.horizontal(|ui| {
                                    ui.label("Пользователь по умолчанию (SSH):");
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(
                                                &mut self.profile_store.default_username,
                                            )
                                            .desired_width(160.0),
                                        )
                                        .changed()
                                    {
                                        let _ = self.profile_store.save();
                                    }
                                });
                                ui.separator();
// === END: [2026-11-27] Пользователь по умолчанию для SSH во вкладке УЗ ===
                                ui.label(
                                    RichText::new("Сохранённые учётные записи (пароли хранятся в зашифрованном vault.dat):")
                                        .small()
                                        .weak(),
                                );
                                ui.add_space(4.0);
                                let mut del_cred_id: Option<String> = None;
                                let mut set_default_id: Option<Option<String>> = None;

// === START: [2026-11-27] Сетка УЗ без right_to_left и понятная кнопка по умолчанию ===
                                egui::ScrollArea::vertical().auto_shrink([true, true]).max_height(max_scroll_h).show(ui, |ui| {
                                    egui::Grid::new("creds_grid")
                                        .striped(true)
                                        .min_col_width(0.0)
                                        .spacing([12.0, 4.0])
                                        .show(ui, |ui| {
                                            for c in &self.profile_store.saved_credentials {
                                                let is_def = self.profile_store.default_rdp_credential_id.as_deref() == Some(&c.id);
                                                let star_label = if is_def {
                                                    "★ По умолчанию (RDP)"
                                                } else {
                                                    "☆ Сделать по умолчанию (RDP)"
                                                };
                                                if ui.small_button(star_label).clicked() {
                                                    set_default_id = Some(if is_def { None } else { Some(c.id.clone()) });
                                                }
                                                let dom = if c.domain.is_empty() {
                                                    c.username.clone()
                                                } else {
                                                    format!("{}\\{}", c.domain, c.username)
                                                };
                                                ui.label(format!("{} ({})", c.label, dom));
                                                if ui.small_button("🗑").on_hover_text("Удалить УЗ").clicked() {
                                                    del_cred_id = Some(c.id.clone());
                                                }
                                                ui.end_row();
                                            }
                                        });
                                });
// === END: [2026-11-27] Сетка УЗ без right_to_left и понятная кнопка по умолчанию ===

                                if let Some(def_opt) = set_default_id {
                                    self.profile_store.default_rdp_credential_id = def_opt;
                                    let _ = self.profile_store.save();
                                }
                                if let Some(cid) = del_cred_id {
                                    self.profile_store.saved_credentials.retain(|c| c.id != cid);
                                    if self.profile_store.default_rdp_credential_id.as_deref() == Some(&cid) {
                                        self.profile_store.default_rdp_credential_id = None;
                                    }
                                    delete_vault_password(&vault_key_for_credential(&cid));
                                    let _ = self.profile_store.save();
                                }

                                ui.separator();
                                ui.label(RichText::new("Добавить учётную запись:").strong());
                                egui::Grid::new("new_cred_grid").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                                    ui.label("Название:");
                                    ui.add(egui::TextEdit::singleline(&mut self.new_cred_label).hint_text("например: Доменный админ"));
                                    ui.end_row();
                                    ui.label("Домен (опц.):");
                                    ui.add(egui::TextEdit::singleline(&mut self.new_cred_domain).hint_text("например: CORP"));
                                    ui.end_row();
                                    ui.label("Логин:");
                                    ui.text_edit_singleline(&mut self.new_cred_user);
                                    ui.end_row();
                                    ui.label("Пароль:");
                                    ui.add(egui::TextEdit::singleline(&mut self.new_cred_pass).password(true));
                                    ui.end_row();
                                });
                                if ui.button("➕ Добавить УЗ").clicked() && !self.new_cred_user.trim().is_empty() {
                                    let id = uuid_simple();
                                    let label = if self.new_cred_label.trim().is_empty() {
                                        self.new_cred_user.trim().to_string()
                                    } else {
                                        self.new_cred_label.trim().to_string()
                                    };
                                    let cred = SavedCredential {
                                        id: id.clone(),
                                        label,
                                        domain: self.new_cred_domain.trim().to_string(),
                                        username: self.new_cred_user.trim().to_string(),
                                    };
                                    if !self.new_cred_pass.is_empty() {
                                        save_vault_password(&vault_key_for_credential(&id), &self.new_cred_pass);
                                    }
                                    self.profile_store.saved_credentials.push(cred);
                                    if self.profile_store.default_rdp_credential_id.is_none() {
                                        self.profile_store.default_rdp_credential_id = Some(id);
                                    }
                                    let _ = self.profile_store.save();
                                    self.new_cred_label.clear();
                                    self.new_cred_domain.clear();
                                    self.new_cred_user.clear();
                                    self.new_cred_pass.clear();
                                }
                            }
                        }

                        ui.separator();
                        ui.label(RichText::new("Нажмите Esc чтобы закрыть").italics().weak());
                    });

                self.show_settings_modal = open_flag;
                if let Some(id) = delete_id {
                    self.profile_store.delete_profile(&id);
                }
                if let Some(p) = edit_prof {
                    self.open_profile_editor(p);
                }
                if let Some(p) = connect_prof {
                    self.show_settings_modal = false;
                    self.connect_with_profile(p);
                }
            }
        }

        // Редактор профиля
        if let Some(mut prof) = self.editing_profile.take() {
            let esc_pressed = ctx.input(|i| i.key_pressed(Key::Escape));
            let mut keep_open = !esc_pressed;
            let mut save_clicked = false;

            egui::Window::new("✏ Редактирование профиля")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.set_min_width(430.0);
                    egui::Grid::new("prof_edit_grid")
                        .num_columns(2)
                        .spacing([8.0, 6.0])
                        .show(ui, |ui| {
// === START: [2026-11-27] Переключатель протокола SSH / RDP в редакторе профиля ===
                            ui.label("Протокол:");
                            ui.horizontal(|ui| {
                                if ui
                                    .selectable_label(
                                        prof.protocol == ProtocolKind::Ssh,
                                        "🔌 SSH",
                                    )
                                    .clicked()
                                {
                                    prof.protocol = ProtocolKind::Ssh;
                                    if self.editing_port_str.trim() == "3389" {
                                        self.editing_port_str = "22".to_string();
                                    }
                                }
                                if ui
                                    .selectable_label(
                                        prof.protocol == ProtocolKind::Rdp,
                                        "🖥 RDP",
                                    )
                                    .clicked()
                                {
                                    prof.protocol = ProtocolKind::Rdp;
                                    if self.editing_port_str.trim() == "22" {
                                        self.editing_port_str = "3389".to_string();
                                    }
                                }
                            });
                            ui.end_row();
// === END: [2026-11-27] Переключатель протокола SSH / RDP в редакторе профиля ===

                            ui.label("Название:");
                            ui.text_edit_singleline(&mut prof.name);
                            ui.end_row();

                            ui.label("Хост / IP:");
                            ui.text_edit_singleline(&mut prof.host);
                            ui.end_row();

// === START: [2026-11-27] Галочка в профиле «Не показывать Хост / IP в названии вкладки» ===
                            ui.label("");
                            ui.checkbox(
                                &mut prof.hide_host_in_tab_title,
                                "Не показывать Хост / IP в названии вкладки",
                            );
                            ui.end_row();
// === END: [2026-11-27] Галочка в профиле «Не показывать Хост / IP в названии вкладки» ===

                            ui.label("Порт:");
                            ui.text_edit_singleline(&mut self.editing_port_str);
                            ui.end_row();

                            ui.label("Пользователь:");
                            ui.text_edit_singleline(&mut prof.username);
                            ui.end_row();

                            ui.label("Пароль (в сейф):");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.editing_password_str)
                                    .password(true)
                                    .hint_text("оставьте пустым, чтобы не сохранять"),
                            );
                            ui.end_row();

                            if prof.protocol == ProtocolKind::Ssh {
                                ui.label("Авторизация:");
                                ui.horizontal(|ui| {
                                    if ui
                                        .selectable_label(
                                            matches!(prof.auth_type, AuthType::Agent),
                                            "SSH Agent",
                                        )
                                        .clicked()
                                    {
                                        prof.auth_type = AuthType::Agent;
                                    }
                                    if ui
                                        .selectable_label(
                                            matches!(prof.auth_type, AuthType::Password),
                                            "Пароль",
                                        )
                                        .clicked()
                                    {
                                        prof.auth_type = AuthType::Password;
                                    }
                                    if ui
                                        .selectable_label(
                                            matches!(prof.auth_type, AuthType::KeyFile(_)),
                                            "Ключ",
                                        )
                                        .clicked()
                                    {
                                        prof.auth_type = AuthType::KeyFile(self.editing_key_path.clone());
                                    }
                                });
                                ui.end_row();

                                if matches!(prof.auth_type, AuthType::KeyFile(_)) {
                                    ui.label("Путь к ключу:");
                                    ui.text_edit_singleline(&mut self.editing_key_path);
                                    ui.end_row();
                                }

                                ui.label("Тип терминала:");
                                ui.text_edit_singleline(&mut prof.term_type);
                                ui.end_row();

                                ui.label("Задержка вставки (мс):");
                                ui.text_edit_singleline(&mut self.editing_delay_str);
                                ui.end_row();
                            } else {
                                if !self.profile_store.saved_credentials.is_empty() {
                                    ui.label("Учётная запись:");
                                    let sel_label = prof
                                        .rdp_credential_id
                                        .as_deref()
                                        .and_then(|id| self.profile_store.saved_credentials.iter().find(|c| c.id == id))
                                        .map(|c| c.label.as_str())
                                        .unwrap_or("Своя (из полей выше)");
                                    egui::ComboBox::from_id_salt("prof_rdp_cred")
                                        .selected_text(sel_label)
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(
                                                &mut prof.rdp_credential_id,
                                                None,
                                                "Своя (из полей выше)",
                                            );
                                            for c in &self.profile_store.saved_credentials {
                                                ui.selectable_value(
                                                    &mut prof.rdp_credential_id,
                                                    Some(c.id.clone()),
                                                    &c.label,
                                                );
                                            }
                                        });
                                    ui.end_row();
                                }

                                ui.label("Домен (опц.):");
                                ui.text_edit_singleline(&mut prof.rdp_domain);
                                ui.end_row();

                                if !prof.rdp_auto_resize {
                                    ui.label("Разрешение:");
                                    ui.horizontal(|ui| {
                                        ui.add(egui::TextEdit::singleline(&mut self.editing_rdp_width_str).desired_width(55.0));
                                        ui.label("×");
                                        ui.add(egui::TextEdit::singleline(&mut self.editing_rdp_height_str).desired_width(55.0));
                                    });
                                    ui.end_row();
                                }
                            }
                        });

                    if prof.protocol == ProtocolKind::Ssh {
// === START: [2026-11-27] Автопереключение term_type и задержки при установке/снятии cisco_mode ===
                        if ui
                            .checkbox(&mut prof.cisco_mode, "🛡 Режим Cisco ASA / Hardware (VT100)")
                            .changed()
                        {
                            if prof.cisco_mode {
                                prof.term_type = "vt100".to_string();
                                self.editing_delay_str = "15".to_string();
                            } else {
                                prof.term_type = "xterm-256color".to_string();
                                self.editing_delay_str = "0".to_string();
                            }
                        }
// === END: [2026-11-27] Автопереключение term_type и задержки при установке/снятии cisco_mode ===
                    } else {
// === START: [2026-11-27] Настройки RDP и проброса папок в редакторе профиля ===
                        ui.checkbox(&mut prof.rdp_open_external, "🖥 Открывать во внешнем клиенте (Windows App / mstsc / xfreerdp)");
                        ui.checkbox(&mut prof.rdp_auto_resize, "📐 Авторазмер экрана под размер вкладки");
                        ui.checkbox(&mut prof.rdp_stretch_to_fit, "↔ Растягивать изображение на всё окно (без чёрных полей)");
                        ui.checkbox(&mut prof.rdp_clipboard, "📋 Синхронизировать буфер обмена");
                        ui.checkbox(&mut prof.rdp_redirect_devices, "🔌 Проброс дисков и устройств");
                        ui.checkbox(&mut prof.rdp_ignore_cert, "🔓 Принимать самоподписанные сертификаты");

                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("📁 Пробрасываемые папки:").strong());
                            if ui.small_button("➕ Добавить папку").clicked() {
                                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                    let name = dir
                                        .file_name()
                                        .map(|n| n.to_string_lossy().to_string())
                                        .filter(|s| !s.is_empty())
                                        .unwrap_or_else(|| "Shared".to_string());
                                    prof.rdp_shared_folders.push(RdpSharedFolder {
                                        name,
                                        path: dir.to_string_lossy().to_string(),
                                    });
                                }
                            }
                        });
                        let mut remove_idx = None;
                        for (idx, f) in prof.rdp_shared_folders.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(format!("  • {} ({})", f.name, f.path));
                                if ui.small_button("✕").clicked() {
                                    remove_idx = Some(idx);
                                }
                            });
                        }
                        if let Some(idx) = remove_idx {
                            prof.rdp_shared_folders.remove(idx);
                        }
// === END: [2026-11-27] Настройки RDP и проброса папок в редакторе профиля ===
                    }
                    ui.separator();

                    ui.horizontal(|ui| {
                        if ui.button(RichText::new("💾 Сохранить").strong()).clicked() {
                            save_clicked = true;
                            keep_open = false;
                        }
                        if ui.button("Отмена (Esc)").clicked() {
                            keep_open = false;
                        }
                    });
                });

            if save_clicked {
                let default_port = if prof.protocol == ProtocolKind::Rdp { 3389 } else { 22 };
                prof.port = self.editing_port_str.trim().parse().unwrap_or(default_port);
                prof.paste_line_delay_ms = self.editing_delay_str.trim().parse().unwrap_or(0);
                prof.rdp_width = self.editing_rdp_width_str.trim().parse().unwrap_or(1280).clamp(320, 4096);
                prof.rdp_height = self.editing_rdp_height_str.trim().parse().unwrap_or(800).clamp(240, 4096);
                let vkey = vault_key_for_profile(&prof);
                if self.editing_password_str.is_empty() {
                    delete_vault_password(&vkey);
                } else {
                    save_vault_password(&vkey, &self.editing_password_str);
                }
                if matches!(prof.auth_type, AuthType::KeyFile(_)) {
                    prof.auth_type = AuthType::KeyFile(self.editing_key_path.clone());
                }
                if prof.cisco_mode && prof.paste_line_delay_ms == 0 {
                    prof.paste_line_delay_ms = 15;
                    prof.term_type = "vt100".to_string();
                }
                self.profile_store.upsert_profile(prof);
                self.suppress_terminal_input_frames = 2;
            } else if keep_open {
                self.editing_profile = Some(prof);
            } else {
                self.suppress_terminal_input_frames = 2;
            }
        }

// === START: [2026-11-27] Обновлённый Drag & Drop (файлы и папки) и SFTP-менеджер в стиле Tabby с прогрессом и таблицей ===
        // Обработка Drag & Drop файлов и папок из Finder прямо в окно SSH-сессии
        let dropped_files = ctx.input(|i| i.raw.dropped_files.clone());
        if !dropped_files.is_empty() {
            if let Some(tab) = self.tabs.get_mut(self.active_tab_index) {
                if let Some(session) = tab.active_session_mut() {
                    if session.is_ssh() {
                        if !session.sftp_open {
                            session.sftp_open = true;
                            session.request_sftp_list("");
                        }
                        let cwd = session
                            .sftp_state
                            .lock()
                            .map(|s| s.cwd.clone())
                            .unwrap_or_else(|_| "/".to_string());
                        let paths: Vec<_> = dropped_files.into_iter().filter_map(|df| df.path).collect();
                        if !paths.is_empty() {
                            session.request_sftp_upload_items(paths, cwd);
                        }
                    }
                }
            }
        }

        let font_size = self.profile_store.font_size;
        let mut sel_start = self.selection_start;
        let mut sel_end = self.selection_end;
        let mut is_selecting = self.is_selecting;
        let suppress_input = self.suppress_terminal_input_frames > 0;

        let mut close_tab_after = false;
        let mut save_tabs_after = false;
        let mut split_local_after: Option<bool> = None;
        let mut split_ssh_after: Option<bool> = None;
        let mut dup_ssh_after: Option<(Profile, bool)> = None;
        let mut save_rdp_stretch_after: Option<(String, bool)> = None;

        if let Some(tab) = self.tabs.get_mut(self.active_tab_index) {
            // Боковая SFTP-панель для активной панели вкладки
            if let Some(session) = tab.active_session_mut() {
            if session.sftp_open {
                let mut navigate_to: Option<String> = None;
                let mut download_items: Vec<(String, String, bool)> = Vec::new();
                let mut trigger_upload_files = false;
                let mut trigger_upload_folder = false;

                let (cwd, files, loading, status, progress) = {
                    let st = session.sftp_state.lock().unwrap();
                    (
                        st.cwd.clone(),
                        st.files.clone(),
                        st.loading,
                        st.status.clone(),
                        st.progress.clone(),
                    )
                };

                // Пересчитываем ширину панели после загрузки списка файлов для текущей папки
                if !loading && !files.is_empty() {
                    let sig = (cwd.clone(), files.len());
                    if sig != self.sftp_last_sig {
                        self.sftp_last_sig = sig;
                        self.sftp_panel_gen = self.sftp_panel_gen.wrapping_add(1);
                    }
                }
                let ui_font = FontId::proportional(self.profile_store.ui_font_size);
                let (max_name_px, fixed_cols_px) = ctx.fonts(|f| {
                    let name_w = files
                        .iter()
                        .filter(|e| e.name != "." && e.name != "..")
                        .map(|e| {
                            let (icon, _) = file_icon_and_color(e);
                            let txt = format!("{}  {}", icon, e.name);
                            f.layout_no_wrap(txt, ui_font.clone(), Color32::WHITE)
                                .size()
                                .x
                        })
                        .fold(60.0f32, f32::max);
                    let size_w = f
                        .layout_no_wrap("999.99 MB".to_string(), ui_font.clone(), Color32::WHITE)
                        .size()
                        .x;
                    let date_w = f
                        .layout_no_wrap(
                            "2026-11-27 05:58".to_string(),
                            ui_font.clone(),
                            Color32::WHITE,
                        )
                        .size()
                        .x;
                    let perm_w = f
                        .layout_no_wrap("drwxrwxrwx".to_string(), ui_font.clone(), Color32::WHITE)
                        .size()
                        .x;
                    // Чекбокс + кнопка ⬇ (~48px) + 4 интервала между 5 столбцами (32px) + поля и скроллбар (~34px)
                    (name_w, 48.0 + size_w + date_w + perm_w + 32.0 + 34.0)
                });
                let screen_w = ctx.screen_rect().width();
                let max_allowed = (screen_w * 0.65).min(860.0).max(460.0);
                let ideal_width = (max_name_px + fixed_cols_px).clamp(420.0, max_allowed);

                let panel_id = format!("session_sftp_drawer_{}", self.sftp_panel_gen);
                egui::SidePanel::right(panel_id)
                    .resizable(true)
                    .default_width(ideal_width)
                    .min_width(380.0)
                    .show(ctx, |ui| {
// === END: [2026-11-27] Автоширина SFTP-панели по содержимому с разумным пределом и сбросом через sftp_panel_gen ===

                        // Верхняя строка SFTP панели: путь + спиннер
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("SFTP").color(Color32::from_rgb(59, 130, 246)).strong());
                            ui.label(RichText::new(&cwd).monospace().color(Color32::WHITE));
                            if loading {
                                ui.spinner();
                            }
                        });

                        ui.add_space(4.0);
                        // Кнопки управления (фиксированный набор, кнопка "Скачать выбранное" всегда на месте!)
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("⬆ Вверх").clicked() {
                                let parent = std::path::Path::new(&cwd)
                                    .parent()
                                    .map(|p| p.to_string_lossy().to_string())
                                    .unwrap_or_else(|| "/".to_string());
                                self.sftp_selected.clear();
                                navigate_to = Some(parent);
                            }
                            if ui.button("🔄").on_hover_text("Обновить").clicked() {
                                navigate_to = Some(cwd.clone());
                            }
                            if ui.button("➕ Папка").on_hover_text("Создать каталог на сервере").clicked() {
                                self.show_sftp_mkdir = true;
                                self.sftp_mkdir_name.clear();
                            }
                            if ui
                                .button(
                                    RichText::new("⬆ Файлы")
                                        .color(Color32::from_rgb(74, 222, 128)),
                                )
                                .on_hover_text("Загрузить файлы (Finder)")
                                .clicked()
                            {
                                trigger_upload_files = true;
                            }
                            if ui
                                .button(
                                    RichText::new("⬆ Папку")
                                        .color(Color32::from_rgb(74, 222, 128)),
                                )
                                .on_hover_text("Загрузить папку (Finder)")
                                .clicked()
                            {
                                trigger_upload_folder = true;
                            }

                            let selected_count = self.sftp_selected.len();
                            let dl_btn_text = if selected_count > 0 {
                                format!("⬇ Скачать выбранное ({})", selected_count)
                            } else {
                                "⬇ Скачать выбранное".to_string()
                            };
                            let dl_btn = egui::Button::new(
                                RichText::new(dl_btn_text).color(if selected_count > 0 {
                                    Color32::from_rgb(96, 165, 250)
                                } else {
                                    Color32::from_rgb(120, 130, 145)
                                }),
                            );
                            if ui.add_enabled(selected_count > 0, dl_btn).clicked() {
                                for f in &files {
                                    if self.sftp_selected.contains(&f.name) {
                                        let remote = join_remote_path(&cwd, &f.name);
                                        download_items.push((remote, f.name.clone(), f.is_dir));
                                    }
                                }
                            }
                        });
// === END: [2026-11-27] Исправление вёрстки SFTP: постоянная кнопка Скачать выбранное, кнопка ⬇ рядом с чекбоксом, левое выравнивание имён ===

                        // Фильтр и статус
                        ui.horizontal(|ui| {
                            ui.label("Фильтр:");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.sftp_filter)
                                    .desired_width(180.0)
                                    .hint_text("поиск файла..."),
                            );
                            if !self.sftp_filter.is_empty() && ui.small_button("×").clicked() {
                                self.sftp_filter.clear();
                            }
                            if let Some(st_msg) = status {
                                ui.label(
                                    RichText::new(st_msg).color(Color32::from_rgb(250, 204, 21)),
                                );
                            }
                        });

                        // Реальный ProgressBar со скоростью MB/s
                        if progress.active {
                            let frac = if progress.total_bytes > 0 {
                                (progress.done_bytes as f32 / progress.total_bytes as f32).clamp(0.0, 1.0)
                            } else {
                                0.0
                            };
                            let text = format!(
                                "{}  {:.1}%  ({} / {})  {:.2} MB/s",
                                progress.label,
                                frac * 100.0,
                                format_size(progress.done_bytes),
                                format_size(progress.total_bytes),
                                progress.speed_mb_s
                            );
                            ui.add(egui::ProgressBar::new(frac).text(text).animate(true));
                        }

                        // Модальный мини-блок создания каталога
                        if self.show_sftp_mkdir {
                            ui.horizontal(|ui| {
                                ui.label("Имя папки:");
                                let ed = ui.add(
                                    egui::TextEdit::singleline(&mut self.sftp_mkdir_name)
                                        .desired_width(160.0),
                                );
                                ed.request_focus();
                                if ui.button("Создать").clicked()
                                    || (ui.input(|i| i.key_pressed(Key::Enter))
                                        && !self.sftp_mkdir_name.trim().is_empty())
                                {
                                    let target = join_remote_path(&cwd, self.sftp_mkdir_name.trim());
                                    session.request_sftp_mkdir(&target);
                                    self.show_sftp_mkdir = false;
                                }
                                if ui.button("Отмена").clicked()
                                    || ui.input(|i| i.key_pressed(Key::Escape))
                                {
                                    self.show_sftp_mkdir = false;
                                }
                            });
                        }

                        ui.separator();

// === START: [2026-11-27] Таблица SFTP с кнопкой ⬇ в начале строки и левым выравниванием столбца Имя ===
                        // Таблица файлов (чекбокс + ⬇ в начале, затем Имя по левому краю, Размер, Изменён, Права)
                        let filter_q = self.sftp_filter.trim().to_lowercase();
                        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                            egui::Grid::new("sftp_files_grid")
                                .num_columns(5)
                                .min_col_width(18.0)
                                .spacing([8.0, 4.0])
                                .striped(true)
                                .show(ui, |ui| {
                                    // Заголовки столбцов
                                    ui.label("");
                                    ui.label(RichText::new("Имя").strong().color(Color32::from_rgb(160, 170, 185)));
                                    ui.label(RichText::new("Размер").strong().color(Color32::from_rgb(160, 170, 185)));
                                    ui.label(RichText::new("Изменён").strong().color(Color32::from_rgb(160, 170, 185)));
                                    ui.label(RichText::new("Права").strong().color(Color32::from_rgb(160, 170, 185)));
                                    ui.end_row();

                                    for f in &files {
                                        if f.name == "." || f.name == ".." {
                                            continue;
                                        }
                                        if !filter_q.is_empty()
                                            && !f.name.to_lowercase().contains(&filter_q)
                                        {
                                            continue;
                                        }

                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 4.0;
                                            let mut checked = self.sftp_selected.contains(&f.name);
                                            if ui.add(egui::Checkbox::without_text(&mut checked)).changed() {
                                                if checked {
                                                    self.sftp_selected.insert(f.name.clone());
                                                } else {
                                                    self.sftp_selected.remove(&f.name);
                                                }
                                            }
                                            let dl_tip = if f.is_dir {
                                                "Скачать папку (рекурсивно)"
                                            } else {
                                                "Скачать файл"
                                            };
                                            if ui.small_button("⬇").on_hover_text(dl_tip).clicked() {
                                                download_items.push((
                                                    join_remote_path(&cwd, &f.name),
                                                    f.name.clone(),
                                                    f.is_dir,
                                                ));
                                            }
                                        });

                                        let (icon, name_color) = file_icon_and_color(f);
                                        let label_text = format!("{}  {}", icon, f.name);
                                        let item_resp = ui.add(
                                            egui::Label::new(RichText::new(label_text).color(name_color))
                                                .sense(Sense::click()),
                                        );
                                        if item_resp.hovered() {
                                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                        }
                                        if item_resp.clicked() && f.is_dir {
                                            self.sftp_selected.clear();
                                            navigate_to = Some(join_remote_path(&cwd, &f.name));
                                        }

                                        let size_str = if f.is_dir {
                                            "—".to_string()
                                        } else {
                                            format_size(f.size)
                                        };
                                        ui.label(
                                            RichText::new(size_str)
                                                .color(Color32::from_rgb(185, 195, 210)),
                                        );

                                        ui.label(
                                            RichText::new(format_mtime(f.mtime))
                                                .color(Color32::from_rgb(160, 170, 185)),
                                        );

                                        ui.label(
                                            RichText::new(format_perm(f.perm, f.is_dir, f.is_symlink))
                                                .monospace()
                                                .color(Color32::from_rgb(140, 150, 165)),
                                        );
                                        ui.end_row();
                                    }
                                });
                        });
// === END: [2026-11-27] Таблица SFTP с кнопкой ⬇ в начале строки и левым выравниванием столбца Имя ===

                        if trigger_upload_files {
                            if let Some(paths) = rfd::FileDialog::new().pick_files() {
                                session.request_sftp_upload_items(paths, cwd.clone());
                            }
                        }
                        if trigger_upload_folder {
                            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                session.request_sftp_upload_items(vec![folder], cwd.clone());
                            }
                        }
                    });

                if let Some(path) = navigate_to {
                    session.request_sftp_list(&path);
                }
                if !download_items.is_empty() {
// === START: [2026-11-27] Каталог «Загрузки» по умолчанию при скачивании по SFTP ===
                    let dl_dir = dirs::download_dir().or_else(dirs::home_dir);
                    if download_items.len() == 1 && !download_items[0].2 {
                        let (remote, name, _) = &download_items[0];
                        let mut dlg = rfd::FileDialog::new().set_file_name(name);
                        if let Some(dir) = &dl_dir {
                            dlg = dlg.set_directory(dir);
                        }
                        if let Some(dest) = dlg.save_file() {
                            if let Some(parent) = dest.parent() {
                                let dest_name = dest
                                    .file_name()
                                    .map(|n| n.to_string_lossy().to_string())
                                    .unwrap_or_else(|| name.clone());
                                session.request_sftp_download_items(
                                    vec![(remote.clone(), dest_name, false)],
                                    parent.to_path_buf(),
                                );
                            }
                        }
                    } else {
                        let mut dlg = rfd::FileDialog::new();
                        if let Some(dir) = &dl_dir {
                            dlg = dlg.set_directory(dir);
                        }
                        if let Some(target_dir) = dlg.pick_folder() {
                            session.request_sftp_download_items(download_items, target_dir);
                            self.sftp_selected.clear();
                        }
                    }
// === END: [2026-11-27] Каталог «Загрузки» по умолчанию при скачивании по SFTP ===
                }
            }
            } // end active_session_mut (SFTP)
// === END: [2026-11-27] Обновлённый Drag & Drop (файлы и папки) и SFTP-менеджер в стиле Tabby с прогрессом и таблицей ===

// === START: [2026-11-27] Отрисовка Split-дерева панелей терминала и рассылка ввода (Broadcast) ===
            let frame = egui::Frame::none().fill(palette.bg).inner_margin(4.0);
            egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
                let full_rect = ui.available_rect_before_wrap();
                let mut focus_pane: Option<usize> = None;
                let mut close_pane_idx: Option<usize> = None;
                let mut reconnect_pane_idx: Option<usize> = None;
                let mut toggle_bcast_idx: Option<usize> = None;
                let mut toggle_notify_idx: Option<usize> = None;
                let mut pending_input: Vec<u8> = Vec::new();
                let mut pending_paste: Option<String> = None;

                let mut ctx_bundle = PaneRenderCtx {
                    ctx,
                    font_size,
                    palette: &palette,
                    modal_open,
                    wants_kb_elsewhere,
                    suppress_input,
                    highlight_settings: &self.profile_store.highlight_settings,
                    term_id,
                    sel_start: &mut sel_start,
                    sel_end: &mut sel_end,
                    is_selecting: &mut is_selecting,
                    focus_pane: &mut focus_pane,
                    close_pane_idx: &mut close_pane_idx,
                    reconnect_pane_idx: &mut reconnect_pane_idx,
                    toggle_bcast_idx: &mut toggle_bcast_idx,
                    toggle_notify_idx: &mut toggle_notify_idx,
                    split_local_req: &mut split_local_after,
                    split_ssh_req: &mut split_ssh_after,
                    dup_ssh_req: &mut dup_ssh_after,
                    save_rdp_stretch_req: &mut save_rdp_stretch_after,
                    pending_input: &mut pending_input,
                    pending_paste: &mut pending_paste,
                    rdp_fullscreen: &mut self.rdp_fullscreen,
                    rdp_prev_mods: &mut self.rdp_prev_mods,
                };

                render_split_node(
                    ui,
                    &mut tab.layout,
                    &mut tab.panes,
                    tab.active_pane,
                    tab.broadcast_mode,
                    &tab.broadcast_targets,
                    full_rect,
                    "split_root",
                    &mut ctx_bundle,
                );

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
                    tab.reconnect_pane(idx);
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
                .frame(egui::Frame::none().fill(palette.bg))
                .show(ctx, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(120.0);
                        ui.heading(RichText::new("Нет активных сессий").color(Color32::WHITE));
                        ui.label("Cmd+T — новая вкладка | Cmd+E — быстрое подключение к серверу");
                    });
                });
        }

        if close_tab_after {
            self.close_current_tab();
        } else if save_tabs_after {
            self.save_tabs_state();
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
                let _ = self.profile_store.save();
            }
        }
// === END: [2026-11-27] Отрисовка Split-дерева панелей терминала и рассылка ввода (Broadcast) ===

// === START: [2026-11-27] Всплывающее уведомление запуска внешнего RDP-клиента ===
        if let Some((msg, at)) = &self.rdp_notice {
            if at.elapsed() < std::time::Duration::from_secs(5) {
                egui::Area::new(Id::new("rdp_notice_toast"))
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
// === END: [2026-11-27] Всплывающее уведомление запуска внешнего RDP-клиента ===

// === START: [2026-11-27] Адаптивный repaint (25 мс при активности, 350 мс в простое) для экономии CPU и ОЗУ ===
        let recently_active_output = self.tabs.iter().any(|t| {
            t.panes
                .iter()
                .any(|p| p.terminal.last_output_elapsed_ms() < 1500)
        });
        let has_input_events = ctx.input(|i| !i.events.is_empty());
        let repaint_ms = if recently_active_output || has_input_events || modal_open {
            25
        } else {
            1000
        };
        ctx.request_repaint_after(std::time::Duration::from_millis(repaint_ms));
// === END: [2026-11-27] Адаптивный repaint (25 мс при активности, 350 мс в простое) для экономии CPU и ОЗУ ===
    }
}

// === START: [2026-11-27] Рекурсивный рендер SplitNode и отдельной панели терминала ===
struct PaneRenderCtx<'a> {
    ctx: &'a egui::Context,
    font_size: f32,
    palette: &'a crate::terminal::ThemePalette,
    modal_open: bool,
    wants_kb_elsewhere: bool,
    suppress_input: bool,
    highlight_settings: &'a HighlightSettings,
    term_id: Id,
    sel_start: &'a mut Option<(usize, usize)>,
    sel_end: &'a mut Option<(usize, usize)>,
    is_selecting: &'a mut bool,
    focus_pane: &'a mut Option<usize>,
    close_pane_idx: &'a mut Option<usize>,
    reconnect_pane_idx: &'a mut Option<usize>,
    toggle_bcast_idx: &'a mut Option<usize>,
    toggle_notify_idx: &'a mut Option<usize>,
    split_local_req: &'a mut Option<bool>,
    split_ssh_req: &'a mut Option<bool>,
    dup_ssh_req: &'a mut Option<(Profile, bool)>,
    save_rdp_stretch_req: &'a mut Option<(String, bool)>,
    pending_input: &'a mut Vec<u8>,
    pending_paste: &'a mut Option<String>,
    rdp_fullscreen: &'a mut bool,
    rdp_prev_mods: &'a mut egui::Modifiers,
}

fn render_split_node(
    ui: &mut egui::Ui,
    node: &mut SplitNode,
    panes: &mut [Session],
    active_pane: usize,
    broadcast_mode: BroadcastMode,
    broadcast_targets: &HashSet<usize>,
    rect: Rect,
    id_prefix: &str,
    rcx: &mut PaneRenderCtx<'_>,
) {
    match node {
        SplitNode::Leaf(idx) => {
            let pane_idx = *idx;
            let total_panes = panes.len();
            if pane_idx < total_panes {
                render_single_pane(
                    ui,
                    &mut panes[pane_idx],
                    pane_idx,
                    total_panes,
                    active_pane,
                    broadcast_mode,
                    broadcast_targets,
                    rect,
                    rcx,
                );
            }
        }
        SplitNode::Split {
            horizontal,
            ratio,
            first,
            second,
        } => {
            let splitter_thickness = 4.0f32;
            let (first_rect, splitter_rect, second_rect) = if *horizontal {
                let w = (rect.width() - splitter_thickness).max(40.0);
                let w1 = (w * *ratio).floor().clamp(80.0, (w - 80.0).max(80.0));
                let r1 = Rect::from_min_max(rect.min, Pos2::new(rect.min.x + w1, rect.max.y));
                let sr = Rect::from_min_max(
                    Pos2::new(rect.min.x + w1, rect.min.y),
                    Pos2::new(rect.min.x + w1 + splitter_thickness, rect.max.y),
                );
                let r2 = Rect::from_min_max(Pos2::new(sr.max.x, rect.min.y), rect.max);
                (r1, sr, r2)
            } else {
                let h = (rect.height() - splitter_thickness).max(40.0);
                let h1 = (h * *ratio).floor().clamp(60.0, (h - 60.0).max(60.0));
                let r1 = Rect::from_min_max(rect.min, Pos2::new(rect.max.x, rect.min.y + h1));
                let sr = Rect::from_min_max(
                    Pos2::new(rect.min.x, rect.min.y + h1),
                    Pos2::new(rect.max.x, rect.min.y + h1 + splitter_thickness),
                );
                let r2 = Rect::from_min_max(Pos2::new(rect.min.x, sr.max.y), rect.max);
                (r1, sr, r2)
            };

            let split_id = Id::new(format!("{}_split", id_prefix));
            let resp = ui.interact(splitter_rect, split_id, Sense::drag());
            if resp.hovered() || resp.dragged() {
                rcx.ctx.set_cursor_icon(if *horizontal {
                    egui::CursorIcon::ResizeHorizontal
                } else {
                    egui::CursorIcon::ResizeVertical
                });
            }
            if resp.dragged() {
                let delta = resp.drag_delta();
                if *horizontal && rect.width() > 40.0 {
                    *ratio = (*ratio + delta.x / rect.width()).clamp(0.15, 0.85);
                } else if !*horizontal && rect.height() > 40.0 {
                    *ratio = (*ratio + delta.y / rect.height()).clamp(0.15, 0.85);
                }
            }

            let split_color = if resp.hovered() || resp.dragged() {
                Color32::from_rgb(56, 189, 248)
            } else {
                Color32::from_rgb(42, 48, 60)
            };
            ui.painter().rect_filled(splitter_rect, 0.0, split_color);

            let id1 = format!("{}_0", id_prefix);
            let id2 = format!("{}_1", id_prefix);
            render_split_node(
                ui,
                first,
                panes,
                active_pane,
                broadcast_mode,
                broadcast_targets,
                first_rect,
                &id1,
                rcx,
            );
            render_split_node(
                ui,
                second,
                panes,
                active_pane,
                broadcast_mode,
                broadcast_targets,
                second_rect,
                &id2,
                rcx,
            );
        }
    }
}

fn render_single_pane(
    ui: &mut egui::Ui,
    session: &mut Session,
    pane_idx: usize,
    total_panes: usize,
    active_pane: usize,
    broadcast_mode: BroadcastMode,
    broadcast_targets: &HashSet<usize>,
    pane_rect: Rect,
    rcx: &mut PaneRenderCtx<'_>,
) {
    let is_active = pane_idx == active_pane;
    let is_bcast_target = match broadcast_mode {
        BroadcastMode::Off => false,
        BroadcastMode::All => true,
        BroadcastMode::Selected => broadcast_targets.contains(&pane_idx),
    };
    let active_sends_broadcast = match broadcast_mode {
        BroadcastMode::Off => false,
        BroadcastMode::All => true,
        BroadcastMode::Selected => broadcast_targets.contains(&active_pane),
    };

    let term_rect;
    if total_panes > 1 {
        let header_h = 22.0f32;
        let header_rect = Rect::from_min_max(
            pane_rect.min,
            Pos2::new(pane_rect.max.x, (pane_rect.min.y + header_h).min(pane_rect.max.y)),
        );
        term_rect = Rect::from_min_max(
            Pos2::new(pane_rect.min.x + 2.0, header_rect.max.y + 1.0),
            Pos2::new(pane_rect.max.x - 2.0, pane_rect.max.y - 2.0),
        );

        let header_bg = if is_active {
            Color32::from_rgb(24, 34, 48)
        } else {
            Color32::from_rgb(16, 20, 28)
        };
        ui.painter().rect_filled(header_rect, 0.0, header_bg);

        let border_col = if is_bcast_target && active_sends_broadcast {
            if is_active {
                Color32::from_rgb(251, 146, 60)
            } else {
                Color32::from_rgb(217, 119, 6)
            }
        } else if is_active {
            Color32::from_rgb(56, 189, 248)
        } else if is_bcast_target {
            Color32::from_rgb(140, 90, 40)
        } else {
            Color32::from_rgb(38, 44, 56)
        };
        ui.painter()
            .rect_stroke(pane_rect, 0.0, Stroke::new(1.2_f32, border_col));

        ui.allocate_new_ui(
            egui::UiBuilder::new().max_rect(header_rect.shrink2(Vec2::new(6.0, 2.0))),
            |ui| {
                ui.horizontal(|ui| {
                    let title_col = if is_active {
                        Color32::WHITE
                    } else {
                        Color32::from_rgb(160, 170, 185)
                    };
                    let lbl = ui.add(
                        egui::Label::new(
                            RichText::new(format!("[{}] {}", pane_idx + 1, session.title))
                                .size(12.0)
                                .color(title_col)
                                .strong(),
                        )
                        .sense(Sense::click()),
                    );
                    if lbl.clicked() {
                        *rcx.focus_pane = Some(pane_idx);
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("×").on_hover_text("Закрыть панель").clicked() {
                            *rcx.close_pane_idx = Some(pane_idx);
                        }
                        if ui
                            .small_button("🔄")
                            .on_hover_text("Переподключить панель")
                            .clicked()
                        {
                            *rcx.reconnect_pane_idx = Some(pane_idx);
                        }
                        let bcast_btn = if is_bcast_target {
                            RichText::new("📡").color(Color32::from_rgb(251, 146, 60))
                        } else {
                            RichText::new("📡").color(Color32::from_rgb(110, 120, 135))
                        };
                        if ui
                            .small_button(bcast_btn)
                            .on_hover_text("Включить/выключить участие окна в рассылке (если выключено — ввод остаётся только в этом окне)")
                            .clicked()
                        {
                            *rcx.toggle_bcast_idx = Some(pane_idx);
                        }
                        let notify_btn = if session.notify_on_finish {
                            RichText::new("🔔").color(Color32::from_rgb(250, 204, 21))
                        } else {
                            RichText::new("🔔").color(Color32::from_rgb(110, 120, 135))
                        };
                        if ui
                            .small_button(notify_btn)
                            .on_hover_text("Уведомить о завершении команды в этом окне")
                            .clicked()
                        {
                            *rcx.toggle_notify_idx = Some(pane_idx);
                        }
                    });
                });
            },
        );
    } else {
        term_rect = pane_rect.shrink(2.0);
    }

// === START: [2026-11-27] Рендер встроенной RDP-панели ===
    if session.is_rdp() {
        render_rdp_pane(ui, session, pane_idx, is_active, term_rect, rcx);
        return;
    }
    session.terminal.set_repaint_ctx(rcx.ctx);
// === END: [2026-11-27] Рендер встроенной RDP-панели ===

    let font_id = FontId::monospace(rcx.font_size);
    let (char_w, line_h) = ui.fonts(|f| {
        let glyph_w = f.glyph_width(&font_id, 'W');
        let row_h = f.row_height(&font_id);
        (glyph_w.max(6.0), (row_h * 1.15).max(12.0))
    });

    let cols = ((term_rect.width() / char_w).floor() as u16).max(20);
    let rows = ((term_rect.height() / line_h).floor() as u16).max(5);
    session.resize(cols, rows);

    let interact_id = if is_active {
        rcx.term_id
    } else {
        Id::new(("pane_canvas", pane_idx))
    };
    let response = ui.interact(term_rect, interact_id, Sense::click_and_drag());

    if !rcx.modal_open && (response.clicked() || response.drag_started()) {
        *rcx.focus_pane = Some(pane_idx);
        rcx.ctx.memory_mut(|m| m.request_focus(rcx.term_id));
    }

    if is_active {
        if let Some(pointer_pos) = response.interact_pointer_pos() {
            let rel_x = (pointer_pos.x - term_rect.min.x).max(0.0);
            let rel_y = (pointer_pos.y - term_rect.min.y).max(0.0);
            let c = ((rel_x / char_w).floor() as usize).min(cols as usize - 1);
            let r = ((rel_y / line_h).floor() as usize).min(rows as usize - 1);

            if response.drag_started() {
                *rcx.sel_start = Some((r, c));
                *rcx.sel_end = Some((r, c));
                *rcx.is_selecting = true;
            } else if response.dragged() && *rcx.is_selecting {
                *rcx.sel_end = Some((r, c));
            } else if response.clicked() {
                *rcx.sel_start = None;
                *rcx.sel_end = None;
                *rcx.is_selecting = false;
            }
        }
        if response.drag_stopped() {
            *rcx.is_selecting = false;
        }
    }

    let mut ctx_copy = false;
    let mut ctx_paste = false;
    let mut ctx_reconnect = false;
    let mut ctx_split_ssh_h = false;
    let mut ctx_split_ssh_v = false;
    let mut ctx_split_loc_h = false;
    let mut ctx_split_loc_v = false;
    let mut ctx_dup_h = false;
    let mut ctx_close = false;
    let has_prof = session.is_ssh();

    response.context_menu(|ui| {
        if ui
            .add_enabled(
                is_active && rcx.sel_start.is_some(),
                egui::Button::new("📋 Копировать (Cmd+C)"),
            )
            .clicked()
        {
            ctx_copy = true;
            ui.close_menu();
        }
        if ui.button("📥 Вставить (Cmd+V)").clicked() {
            ctx_paste = true;
            ui.close_menu();
        }
        if ui.button("🔄 Переподключить это окно").clicked() {
            ctx_reconnect = true;
            ui.close_menu();
        }
        let mut notify_pane_val = session.notify_on_finish;
        if ui
            .checkbox(&mut notify_pane_val, "🔔 Уведомить о завершении команды")
            .changed()
        {
            *rcx.toggle_notify_idx = Some(pane_idx);
        }
        ui.separator();
        if ui.button("◫ Разделить вправо (SSH / Quick Connect)").clicked() {
            ctx_split_ssh_h = true;
            ui.close_menu();
        }
        if ui.button("⬓ Разделить вниз (SSH / Quick Connect)").clicked() {
            ctx_split_ssh_v = true;
            ui.close_menu();
        }
        if ui.button("◫ Локальный терминал вправо").clicked() {
            ctx_split_loc_h = true;
            ui.close_menu();
        }
        if ui.button("⬓ Локальный терминал вниз").clicked() {
            ctx_split_loc_v = true;
            ui.close_menu();
        }
        if has_prof && ui.button("📄 Дублировать SSH вправо").clicked() {
            ctx_dup_h = true;
            ui.close_menu();
        }
        if total_panes > 1 {
            ui.separator();
            if ui.button("❌ Закрыть панель").clicked() {
                ctx_close = true;
                ui.close_menu();
            }
        }
    });

    if ctx_copy {
        if let (Some(s), Some(e)) = (*rcx.sel_start, *rcx.sel_end) {
            let text = session.terminal.get_selected_text(s, e);
            if !text.is_empty() {
                rcx.ctx.copy_text(text.clone());
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    let _ = cb.set_text(text);
                }
            }
        }
    }
    if ctx_paste {
        *rcx.focus_pane = Some(pane_idx);
        if let Ok(mut cb) = arboard::Clipboard::new() {
            if let Ok(text) = cb.get_text() {
                *rcx.pending_paste = Some(text);
            }
        }
    }
    if ctx_reconnect {
        *rcx.reconnect_pane_idx = Some(pane_idx);
    }
    if ctx_split_ssh_h {
        *rcx.focus_pane = Some(pane_idx);
        *rcx.split_ssh_req = Some(true);
    }
    if ctx_split_ssh_v {
        *rcx.focus_pane = Some(pane_idx);
        *rcx.split_ssh_req = Some(false);
    }
    if ctx_split_loc_h {
        *rcx.focus_pane = Some(pane_idx);
        *rcx.split_local_req = Some(true);
    }
    if ctx_split_loc_v {
        *rcx.focus_pane = Some(pane_idx);
        *rcx.split_local_req = Some(false);
    }
    if ctx_dup_h {
        if let Some(p) = session.to_saved_tab().profile {
            *rcx.focus_pane = Some(pane_idx);
            *rcx.dup_ssh_req = Some((p, true));
        }
    }
    if ctx_close {
        *rcx.close_pane_idx = Some(pane_idx);
    }

    if is_active && !rcx.modal_open && !rcx.wants_kb_elsewhere && !rcx.suppress_input {
        let app_cursor = session
            .terminal
            .parser
            .lock()
            .map(|p| p.screen().application_cursor())
            .unwrap_or(false);

        rcx.ctx.input(|i| {
            for event in &i.events {
                match event {
                    egui::Event::Paste(text) => {
                        *rcx.pending_paste = Some(text.clone());
                    }
                    egui::Event::Text(text) => {
                        if !i.modifiers.command && !i.modifiers.ctrl && !i.modifiers.mac_cmd {
                            rcx.pending_input.extend_from_slice(text.as_bytes());
                        }
                    }
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => {
                        if modifiers.ctrl && !modifiers.mac_cmd {
                            if let Some(ctrl_byte) = key_to_ctrl_byte(*key) {
                                rcx.pending_input.push(ctrl_byte);
                                continue;
                            }
                        }
                        if modifiers.mac_cmd || modifiers.command {
                            continue;
                        }

                        let is_alt = modifiers.alt;
                        match key {
                            Key::Enter => rcx.pending_input.push(b'\r'),
                            Key::Backspace => rcx.pending_input.push(0x7f),
                            Key::Tab => rcx.pending_input.push(b'\t'),
                            Key::Escape => rcx.pending_input.push(0x1b),
                            Key::ArrowUp => rcx.pending_input.extend_from_slice(if app_cursor {
                                b"\x1bOA"
                            } else {
                                b"\x1b[A"
                            }),
                            Key::ArrowDown => rcx.pending_input.extend_from_slice(if app_cursor {
                                b"\x1bOB"
                            } else {
                                b"\x1b[B"
                            }),
                            Key::ArrowRight => {
                                if is_alt {
                                    rcx.pending_input.extend_from_slice(b"\x1bf");
                                } else {
                                    rcx.pending_input.extend_from_slice(if app_cursor {
                                        b"\x1bOC"
                                    } else {
                                        b"\x1b[C"
                                    });
                                }
                            }
                            Key::ArrowLeft => {
                                if is_alt {
                                    rcx.pending_input.extend_from_slice(b"\x1bb");
                                } else {
                                    rcx.pending_input.extend_from_slice(if app_cursor {
                                        b"\x1bOD"
                                    } else {
                                        b"\x1b[D"
                                    });
                                }
                            }
                            Key::Home => rcx.pending_input.extend_from_slice(b"\x1b[H"),
                            Key::End => rcx.pending_input.extend_from_slice(b"\x1b[F"),
                            Key::PageUp => rcx.pending_input.extend_from_slice(b"\x1b[5~"),
                            Key::PageDown => rcx.pending_input.extend_from_slice(b"\x1b[6~"),
                            Key::Delete => rcx.pending_input.extend_from_slice(b"\x1b[3~"),
                            Key::F1 => rcx.pending_input.extend_from_slice(b"\x1bOP"),
                            Key::F2 => rcx.pending_input.extend_from_slice(b"\x1bOQ"),
                            Key::F3 => rcx.pending_input.extend_from_slice(b"\x1bOR"),
                            Key::F4 => rcx.pending_input.extend_from_slice(b"\x1bOS"),
                            Key::F5 => rcx.pending_input.extend_from_slice(b"\x1b[15~"),
                            Key::F6 => rcx.pending_input.extend_from_slice(b"\x1b[17~"),
                            Key::F7 => rcx.pending_input.extend_from_slice(b"\x1b[18~"),
                            Key::F8 => rcx.pending_input.extend_from_slice(b"\x1b[19~"),
                            Key::F9 => rcx.pending_input.extend_from_slice(b"\x1b[20~"),
                            Key::F10 => rcx.pending_input.extend_from_slice(b"\x1b[21~"),
                            Key::F11 => rcx.pending_input.extend_from_slice(b"\x1b[23~"),
                            Key::F12 => rcx.pending_input.extend_from_slice(b"\x1b[24~"),
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
        });
    }

// === START: [2026-11-27] Прокрутка истории терминала колесом мыши / тачпадом ===
    if response.hovered() && !rcx.modal_open {
        let scroll_y = rcx.ctx.input(|i| i.smooth_scroll_delta.y);
        if scroll_y.abs() > 0.5 {
            if let Ok(mut parser) = session.terminal.parser.lock() {
                if !parser.screen().alternate_screen() {
                    let cur_sb = parser.screen().scrollback();
                    let lines_delta = ((scroll_y.abs() / line_h).round() as usize).max(1);
                    let new_sb = if scroll_y > 0.0 {
                        cur_sb.saturating_add(lines_delta)
                    } else {
                        cur_sb.saturating_sub(lines_delta)
                    };
                    parser.set_scrollback(new_sb);
                }
            }
        }
    }
// === END: [2026-11-27] Прокрутка истории терминала колесом мыши / тачпадом ===

    let palette = rcx.palette;
    let painter = ui.painter_at(term_rect);
    let mut sb_info: Option<(usize, usize)> = None; // (scrollback_offset, max_scrollback)
    if let Ok(mut parser) = session.terminal.parser.lock() {
        let is_alt_screen = parser.screen().alternate_screen();
        let scrollback_offset = parser.screen().scrollback();
        if !is_alt_screen {
            parser.set_scrollback(usize::MAX);
            let max_sb = parser.screen().scrollback();
            parser.set_scrollback(scrollback_offset);
            if max_sb > 0 {
                sb_info = Some((scrollback_offset, max_sb));
            }
        }
        let screen = parser.screen();
        let (cur_row, cur_col) = screen.cursor_position();
        let hide_cursor = screen.hide_cursor() || scrollback_offset > 0;

        let sel_range = if is_active {
            match (*rcx.sel_start, *rcx.sel_end) {
                (Some(s), Some(e)) => Some(if s <= e { (s, e) } else { (e, s) }),
                _ => None,
            }
        } else {
            None
        };

        let cached_hl = if rcx.highlight_settings.enabled && !is_alt_screen {
            Some(session.terminal.get_or_compute_highlights(
                screen,
                rows,
                cols,
                scrollback_offset,
                rcx.highlight_settings,
            ))
        } else {
            None
        };
        let mut run_text = String::with_capacity(cols as usize);

        for r in 0..rows as usize {
            let y = term_rect.min.y + (r as f32) * line_h;
            let y_min = y.floor();
            let y_max = (y + line_h).ceil();

            let mut run_color: Option<Color32> = None;
            let mut run_start_col: usize = 0;

            for c in 0..=cols as usize {
                let cell_bg = if c < cols as usize {
                    let is_cursor =
                        is_active && !hide_cursor && r == cur_row as usize && c == cur_col as usize;
                    let is_selected = if let Some((s, e)) = sel_range {
                        (r, c) >= s && (r, c) <= e
                    } else {
                        false
                    };
                    if is_cursor {
                        Some(palette.cursor)
                    } else if is_selected {
                        Some(palette.selection)
                    } else if let Some(cell) = screen.cell(r as u16, c as u16) {
                        let mut fg = vt_color_to_egui(cell.fgcolor(), true, cell.bold(), palette);
                        let mut bg = vt_color_to_egui(cell.bgcolor(), false, false, palette);
                        if cell.inverse() {
                            std::mem::swap(&mut fg, &mut bg);
                        }
                        if bg != palette.bg {
                            Some(bg)
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    None
                };

                if cell_bg != run_color {
                    if let Some(col_val) = run_color {
                        let x_min = (term_rect.min.x + (run_start_col as f32) * char_w).floor();
                        let x_max = (term_rect.min.x + (c as f32) * char_w).ceil();
                        painter.rect_filled(
                            Rect::from_min_max(Pos2::new(x_min, y_min), Pos2::new(x_max, y_max)),
                            0.0,
                            col_val,
                        );
                    }
                    run_color = cell_bg;
                    run_start_col = c;
                }
            }

// === START: [2026-11-27] Пакетный (run-length) рендер текста терминала и чтение из кеша подсветки ===
            let row_hl = cached_hl
                .as_ref()
                .and_then(|v| v.get(r))
                .and_then(|o| o.as_ref());

            run_text.clear();
            let mut run_text_start_col: usize = 0;
            let mut run_text_fg = palette.fg;

            for c in 0..cols as usize {
                let x = term_rect.min.x + (c as f32) * char_w;
                if let Some(cell) = screen.cell(r as u16, c as u16) {
                    let mut fg = vt_color_to_egui(cell.fgcolor(), true, cell.bold(), palette);
                    let mut bg = vt_color_to_egui(cell.bgcolor(), false, false, palette);

                    if cell.inverse() {
                        std::mem::swap(&mut fg, &mut bg);
                    } else if matches!(cell.fgcolor(), vt100::Color::Default) {
                        if let Some(hl_vec) = row_hl {
                            if let Some(hl_col) = hl_vec.get(c).and_then(|v| *v) {
                                fg = hl_col;
                            }
                        }
                    }

                    let is_cursor =
                        is_active && !hide_cursor && r == cur_row as usize && c == cur_col as usize;
                    if is_cursor {
                        fg = palette.bg;
                    }

                    let text = cell.contents();
                    let is_ascii_run = !is_cursor
                        && text.len() == 1
                        && text.as_bytes()[0].is_ascii_graphic();

                    if is_ascii_run {
                        if !run_text.is_empty() && run_text_fg == fg {
                            run_text.push(text.as_bytes()[0] as char);
                        } else {
                            if !run_text.is_empty() {
                                let rx = term_rect.min.x + (run_text_start_col as f32) * char_w;
                                painter.text(
                                    Pos2::new(rx, y + line_h * 0.05),
                                    egui::Align2::LEFT_TOP,
                                    &run_text,
                                    font_id.clone(),
                                    run_text_fg,
                                );
                                run_text.clear();
                            }
                            run_text_start_col = c;
                            run_text_fg = fg;
                            run_text.push(text.as_bytes()[0] as char);
                        }
                    } else {
                        if !run_text.is_empty() {
                            let rx = term_rect.min.x + (run_text_start_col as f32) * char_w;
                            painter.text(
                                Pos2::new(rx, y + line_h * 0.05),
                                egui::Align2::LEFT_TOP,
                                &run_text,
                                font_id.clone(),
                                run_text_fg,
                            );
                            run_text.clear();
                        }
                        if !text.is_empty() && text != " " {
                            painter.text(
                                Pos2::new(x, y + line_h * 0.05),
                                egui::Align2::LEFT_TOP,
                                text,
                                font_id.clone(),
                                fg,
                            );
                        }
                    }

                    if cell.underline() {
                        painter.line_segment(
                            [
                                Pos2::new(x, y + line_h - 1.5),
                                Pos2::new(x + char_w, y + line_h - 1.5),
                            ],
                            Stroke::new(1.0_f32, fg),
                        );
                    }
                } else if !run_text.is_empty() {
                    let rx = term_rect.min.x + (run_text_start_col as f32) * char_w;
                    painter.text(
                        Pos2::new(rx, y + line_h * 0.05),
                        egui::Align2::LEFT_TOP,
                        &run_text,
                        font_id.clone(),
                        run_text_fg,
                    );
                    run_text.clear();
                }
            }
            if !run_text.is_empty() {
                let rx = term_rect.min.x + (run_text_start_col as f32) * char_w;
                painter.text(
                    Pos2::new(rx, y + line_h * 0.05),
                    egui::Align2::LEFT_TOP,
                    &run_text,
                    font_id.clone(),
                    run_text_fg,
                );
                run_text.clear();
            }
// === END: [2026-11-27] Пакетный (run-length) рендер текста терминала и чтение из кеша подсветки ===
        }
        if scrollback_offset > 0 {
            let badge_text = format!("↑ {}", scrollback_offset);
            let badge_pos = Pos2::new(term_rect.max.x - 16.0, term_rect.max.y - 8.0);
            let badge_rect = Rect::from_min_max(
                Pos2::new(badge_pos.x - 56.0, badge_pos.y - 18.0),
                badge_pos,
            );
            painter.rect_filled(badge_rect, 4.0, Color32::from_rgba_unmultiplied(30, 41, 59, 220));
            painter.text(
                badge_rect.center(),
                egui::Align2::CENTER_CENTER,
                badge_text,
                FontId::proportional(11.0),
                Color32::from_rgb(56, 189, 248),
            );
        }
    }

// === START: [2026-11-27] Ползунок прокрутки (Scrollbar) по правому краю окна терминала ===
    if let Some((sb_offset, max_sb)) = sb_info {
        let track_w = 8.0f32;
        let track_rect = Rect::from_min_max(
            Pos2::new((term_rect.max.x - track_w).max(term_rect.min.x), term_rect.min.y + 2.0),
            Pos2::new(term_rect.max.x, term_rect.max.y - 2.0),
        );
        let track_h = track_rect.height().max(24.0);
        let total_lines = (rows as f32) + (max_sb as f32);
        let thumb_h = ((rows as f32 / total_lines) * track_h).clamp(22.0, track_h);
        let frac = 1.0 - (sb_offset as f32 / max_sb as f32).clamp(0.0, 1.0);
        let thumb_y = track_rect.min.y + frac * (track_h - thumb_h);
        let thumb_rect = Rect::from_min_max(
            Pos2::new(track_rect.min.x + 1.0, thumb_y),
            Pos2::new(track_rect.max.x - 1.0, thumb_y + thumb_h),
        );

        let sb_resp = ui.interact(track_rect, Id::new(("pane_sb", pane_idx)), Sense::click_and_drag());
        if (sb_resp.clicked() || sb_resp.dragged()) && !rcx.modal_open {
            if let Some(pos) = sb_resp.interact_pointer_pos() {
                let travel = (track_h - thumb_h).max(1.0);
                let new_frac = ((pos.y - track_rect.min.y - thumb_h * 0.5) / travel).clamp(0.0, 1.0);
                let new_sb = ((1.0 - new_frac) * (max_sb as f32)).round() as usize;
                if let Ok(mut parser) = session.terminal.parser.lock() {
                    parser.set_scrollback(new_sb);
                }
            }
        }

        painter.rect_filled(
            track_rect,
            3.0,
            Color32::from_rgba_unmultiplied(30, 36, 48, 85),
        );
        let thumb_col = if sb_resp.hovered() || sb_resp.dragged() {
            Color32::from_rgb(96, 165, 250)
        } else {
            Color32::from_rgba_unmultiplied(130, 145, 170, 160)
        };
        painter.rect_filled(thumb_rect, 3.0, thumb_col);
    }
// === END: [2026-11-27] Ползунок прокрутки (Scrollbar) по правому краю окна терминала ===
}
// === END: [2026-11-27] Рекурсивный рендер SplitNode и отдельной панели терминала ===

// === START: [2026-11-27] Вспомогательные функции форматирования SFTP (размер, дата, права, иконки по расширению) ===
// === START: [2026-11-27] Функция render_rdp_pane: полотно экрана RDP, тулбар, мышь, клавиатура и авторесайз ===
fn render_rdp_pane(
    ui: &mut egui::Ui,
    session: &mut Session,
    pane_idx: usize,
    is_active: bool,
    pane_rect: Rect,
    rcx: &mut PaneRenderCtx<'_>,
) {
    let toolbar_h = 26.0_f32;
    let is_fs = *rcx.rdp_fullscreen;
    let hover_top = rcx
        .ctx
        .input(|i| i.pointer.hover_pos())
        .map(|p| p.y <= pane_rect.min.y + 40.0)
        .unwrap_or(false);
    let show_toolbar = !is_fs || hover_top;

    if is_fs && rcx.ctx.input(|i| i.modifiers.mac_cmd && i.modifiers.ctrl && i.key_pressed(Key::F)) {
        *rcx.rdp_fullscreen = false;
        rcx.ctx
            .send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
    }

    let toolbar_rect = Rect::from_min_max(
        pane_rect.min,
        Pos2::new(pane_rect.max.x, (pane_rect.min.y + toolbar_h).min(pane_rect.max.y)),
    );
    let canvas_rect = if is_fs {
        pane_rect
    } else {
        Rect::from_min_max(
            Pos2::new(pane_rect.min.x, toolbar_rect.max.y),
            pane_rect.max,
        )
    };

    let mut trigger_cad = false;
    let mut trigger_cse = false;
    let mut trigger_external = false;
    let mut trigger_reconnect = false;
    let mut toggle_fullscreen = false;
    let mut toggle_stretch = false;
    let mut ext_err: Option<String> = None;

    if let Some((profile, rdp, texture, user_buf, pass_buf)) = session.rdp_mut() {
        let status = rdp.get_status();
        let prof_clone = profile.clone();
        let ppp = rcx.ctx.pixels_per_point();
        let target_w = (canvas_rect.width() * ppp).round().clamp(320.0, 3840.0) as u16;
        let target_h = (canvas_rect.height() * ppp).round().clamp(240.0, 2400.0) as u16;

        if status == RdpStatus::NeedReconnect {
            rdp.reconnect(target_w, target_h);
        }

        if show_toolbar && !is_fs {
            ui.painter()
                .rect_filled(toolbar_rect, 0.0, Color32::from_rgb(16, 20, 28));
            ui.allocate_new_ui(
                egui::UiBuilder::new().max_rect(toolbar_rect.shrink2(Vec2::new(6.0, 2.0))),
                |ui| {
                ui.horizontal(|ui| {
                    let (dot, st_text, st_col) = match &status {
                        RdpStatus::NeedPassword => (
                            "🔑",
                            format!("Требуется пароль для {}@{}:{}", prof_clone.username, prof_clone.host, prof_clone.port),
                            Color32::from_rgb(250, 204, 21),
                        ),
                        RdpStatus::NeedReconnect | RdpStatus::Connecting => (
                            "🟡",
                            format!("Подключение к {}:{}...", prof_clone.host, prof_clone.port),
                            Color32::from_rgb(250, 204, 21),
                        ),
                        RdpStatus::Connected => (
                            "🟢",
                            format!("RDP: {}:{}", prof_clone.host, prof_clone.port),
                            Color32::from_rgb(74, 222, 128),
                        ),
                        RdpStatus::Error(e) => (
                            "🔴",
                            format!("Ошибка: {e}"),
                            Color32::from_rgb(248, 113, 113),
                        ),
                        RdpStatus::Closed => (
                            "⚪",
                            "Соединение закрыто".to_string(),
                            Color32::from_rgb(150, 160, 175),
                        ),
                    };
                    ui.label(RichText::new(format!("{dot} {st_text}")).color(st_col).small());

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let fs_label = if is_fs { "⛶ Выйти" } else { "⛶ Весь экран" };
                        if ui
                            .small_button(fs_label)
                            .on_hover_text("Развернуть/свернуть RDP-сессию на весь экран")
                            .clicked()
                        {
                            toggle_fullscreen = true;
                        }
                        if ui
                            .small_button("🔄 Переподкл.")
                            .on_hover_text("Переподключить RDP-сессию")
                            .clicked()
                        {
                            trigger_reconnect = true;
                        }
// === START: [2026-11-27] Кнопка режима масштабирования (Пропорции/Заполнить) и Ctrl+Shift+Esc ===
                        let stretch_label = if prof_clone.rdp_stretch_to_fit {
                            "↔ Заполнить"
                        } else {
                            "📐 Пропорции"
                        };
                        if ui
                            .small_button(stretch_label)
                            .on_hover_text("Переключить: сохранять пропорции или растянуть изображение на всё окно")
                            .clicked()
                        {
                            toggle_stretch = true;
                        }
                        if ui
                            .small_button("🖥 Внешний клиент")
                            .on_hover_text("Открыть во внешнем RDP-клиенте (Windows App / mstsc / xfreerdp)")
                            .clicked()
                        {
                            trigger_external = true;
                        }
                        if ui
                            .small_button("⌨ Ctrl+Shift+Esc")
                            .on_hover_text("Отправить Ctrl+Shift+Esc (Диспетчер задач Windows)")
                            .clicked()
                        {
                            trigger_cse = true;
                        }
// === END: [2026-11-27] Кнопка режима масштабирования (Пропорции/Заполнить) и Ctrl+Shift+Esc ===
                        if ui
                            .small_button("⌨ Ctrl+Alt+Del")
                            .on_hover_text("Отправить Ctrl+Alt+Del на удалённый стол")
                            .clicked()
                        {
                            trigger_cad = true;
                        }
                    });
                });
            });
        }

        if toggle_stretch {
            profile.rdp_stretch_to_fit = !profile.rdp_stretch_to_fit;
            rdp.profile.rdp_stretch_to_fit = profile.rdp_stretch_to_fit;
            *rcx.save_rdp_stretch_req = Some((profile.id.clone(), profile.rdp_stretch_to_fit));
        }
        let stretch_to_fit = profile.rdp_stretch_to_fit;
        if toggle_fullscreen {
            *rcx.rdp_fullscreen = !*rcx.rdp_fullscreen;
            rcx.ctx
                .send_viewport_cmd(egui::ViewportCommand::Fullscreen(*rcx.rdp_fullscreen));
        }
        if trigger_cad {
            rdp.send_ctrl_alt_del();
        }
        if trigger_cse {
            rdp.send_ctrl_shift_esc();
        }
        if trigger_external {
            if let Err(e) = launch_external_rdp(&prof_clone) {
                ext_err = Some(e);
            }
        }
        if trigger_reconnect {
            *texture = None;
            rdp.reconnect(target_w, target_h);
        }

        if status == RdpStatus::Connected {
            rdp.request_resize(target_w, target_h);
        }
        rdp.tick(is_active && !rcx.modal_open);

// === START: [2026-11-27] Zero-buffer обновление OpenGL-текстуры (full_frame + patches) ===
        let (fb_w, fb_h, full_frame, patches) = {
            let mut fb = rdp.frame.lock().unwrap();
            let ff = fb.full_frame.take();
            let ps = std::mem::take(&mut fb.patches);
            (fb.width, fb.height, ff, ps)
        };

        // Вычисляем область отрисовки: либо растягиваем на всё окно, либо сохраняем пропорции (aspect-fit)
        let draw_rect = if stretch_to_fit {
            canvas_rect
        } else if fb_w > 0 && fb_h > 0 {
            let cw = canvas_rect.width().max(1.0);
            let ch = canvas_rect.height().max(1.0);
            let fw = fb_w as f32;
            let fh = fb_h as f32;
            let scale = (cw / fw).min(ch / fh);
            let dw = (fw * scale).round();
            let dh = (fh * scale).round();
            Rect::from_center_size(canvas_rect.center(), Vec2::new(dw, dh))
        } else {
            canvas_rect
        };

        let tex_opts = if (draw_rect.width().round() as i32 - fb_w as i32).abs() <= 2
            && (draw_rect.height().round() as i32 - fb_h as i32).abs() <= 2
        {
            egui::TextureOptions::NEAREST
        } else {
            egui::TextureOptions::LINEAR
        };

        if let Some((_, _, full_img)) = full_frame {
            if let Some(tex) = texture.as_mut() {
                tex.set(full_img, tex_opts);
            } else {
                *texture = Some(ui.ctx().load_texture(
                    format!("rdp_tex_{pane_idx}"),
                    full_img,
                    tex_opts,
                ));
            }
        }
        if !patches.is_empty() {
            if let Some(tex) = texture.as_mut() {
                let ts = tex.size();
                if ts == [fb_w as usize, fb_h as usize] {
                    for (pos, patch) in patches {
                        if pos[0] + patch.width() <= ts[0] && pos[1] + patch.height() <= ts[1] {
                            tex.set_partial(pos, patch, tex_opts);
                        }
                    }
                }
            }
        }
// === END: [2026-11-27] Zero-buffer обновление OpenGL-текстуры (full_frame + patches) ===

        ui.painter().rect_filled(canvas_rect, 0.0, Color32::BLACK);

        if let Some(tex) = texture.as_ref() {
            let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            ui.painter().image(tex.id(), draw_rect, uv, Color32::WHITE);
        }

        let show_overlay = status != RdpStatus::Connected && status != RdpStatus::NeedReconnect;
        if show_overlay {
            ui.painter().rect_filled(
                canvas_rect,
                0.0,
                Color32::from_rgba_unmultiplied(0, 0, 0, 175),
            );
            let needs_auth_form = match &status {
                RdpStatus::NeedPassword => true,
                RdpStatus::Error(e) => e.contains("CredSSP") || e.contains("авторизац"),
                _ => false,
            };
            if needs_auth_form {
                let mut submit_auth = false;
                let form_rect = Rect::from_center_size(canvas_rect.center(), Vec2::new(340.0, 190.0));
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(form_rect), |ui| {
                    egui::Frame::window(ui.style())
                        .fill(Color32::from_rgb(20, 25, 34))
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(56, 189, 248)))
                        .show(ui, |ui| {
                            ui.set_min_width(310.0);
                            ui.label(
                                RichText::new(format!("🔑 Вход на RDP {}:{}", prof_clone.host, prof_clone.port))
                                    .strong()
                                    .color(Color32::WHITE),
                            );
                            if let RdpStatus::Error(err) = &status {
                                ui.label(
                                    RichText::new(err)
                                        .small()
                                        .color(Color32::from_rgb(248, 113, 113)),
                                );
                            }
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label("Логин:  ");
                                ui.add(egui::TextEdit::singleline(user_buf).desired_width(210.0));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Пароль:");
                                let pw_edit = ui.add(
                                    egui::TextEdit::singleline(pass_buf)
                                        .password(true)
                                        .desired_width(210.0)
                                        .hint_text("введите пароль..."),
                                );
                                if pw_edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                    submit_auth = true;
                                }
                            });
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                if ui.button(RichText::new("🔌 Подключиться").strong()).clicked() {
                                    submit_auth = true;
                                }
                                if ui.button("🖥 Внешний клиент").clicked() {
                                    if let Err(e) = launch_external_rdp(&prof_clone) {
                                        ext_err = Some(e);
                                    }
                                }
                            });
                        });
                });
                if submit_auth {
                    let mut updated_prof = prof_clone.clone();
                    updated_prof.username = user_buf.clone();
                    if !pass_buf.is_empty() {
                        save_vault_password(&vault_key_for_profile(&updated_prof), pass_buf);
                    }
                    let w = canvas_rect.width().round().max(320.0) as u16;
                    let h = canvas_rect.height().round().max(240.0) as u16;
                    rdp.connect_with_password(user_buf.clone(), pass_buf.clone(), w, h);
                }
            } else {
                let msg = match &status {
                    RdpStatus::NeedReconnect | RdpStatus::Connecting => format!("Подключение к RDP {}:{}...", prof_clone.host, prof_clone.port),
                    RdpStatus::Error(e) => format!("Ошибка RDP:\n{e}"),
                    RdpStatus::Closed => "RDP-сессия завершена".to_string(),
                    RdpStatus::Connected | RdpStatus::NeedPassword => String::new(),
                };
                ui.painter().text(
                    canvas_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    msg,
                    FontId::proportional(15.0),
                    Color32::WHITE,
                );
            }
        }

        if let Some(err) = ext_err {
            ui.painter().text(
                Pos2::new(canvas_rect.center().x, canvas_rect.min.y + 24.0),
                egui::Align2::CENTER_TOP,
                format!("⚠ {err}"),
                FontId::proportional(13.0),
                Color32::from_rgb(248, 113, 113),
            );
        }

        // Взаимодействие с RDP-полотном (мышь и клавиатура) — только при активной сессии,
        // чтобы не перехватывать фокус у формы ввода логина/пароля
        if !rcx.modal_open && status == RdpStatus::Connected && fb_w > 0 && fb_h > 0 {
            let interact_id = if is_active {
                rcx.term_id
            } else {
                Id::new(("rdp_canvas", pane_idx))
            };
            let response = ui.interact(canvas_rect, interact_id, Sense::click_and_drag());

            if response.clicked() || response.drag_started() || response.secondary_clicked() {
                *rcx.focus_pane = Some(pane_idx);
                rcx.ctx.memory_mut(|m| m.request_focus(rcx.term_id));
            }
            let map_pos = |pos: Pos2| -> (u16, u16) {
                let nx = ((pos.x - draw_rect.min.x) / draw_rect.width().max(1.0)).clamp(0.0, 1.0);
                let ny = ((pos.y - draw_rect.min.y) / draw_rect.height().max(1.0)).clamp(0.0, 1.0);
                let rx = (nx * (fb_w as f32)).round().clamp(0.0, (fb_w - 1) as f32) as u16;
                let ry = (ny * (fb_h as f32)).round().clamp(0.0, (fb_h - 1) as f32) as u16;
                (rx, ry)
            };

            if response.hovered() {
                if let Some(pos) = rcx.ctx.input(|i| i.pointer.hover_pos()) {
                    if canvas_rect.contains(pos) {
                        let (rx, ry) = map_pos(pos);
                        if rcx.ctx.input(|i| i.pointer.delta() != Vec2::ZERO) {
                            rdp.send_mouse_move(rx, ry);
                        }
                        let (scroll_x, scroll_y) = rcx.ctx.input(|i| (i.smooth_scroll_delta.x, i.smooth_scroll_delta.y));
                        if scroll_y.abs() > 0.5 {
                            rdp.send_wheel(true, scroll_y, rx, ry);
                        }
                        if scroll_x.abs() > 0.5 {
                            rdp.send_wheel(false, scroll_x, rx, ry);
                        }
                    }
                }
            }

            if let Some(pos) = rcx.ctx.input(|i| i.pointer.interact_pos()) {
                if canvas_rect.contains(pos) {
                    let (rx, ry) = map_pos(pos);
                    for (egui_btn, rdp_btn) in [
                        (egui::PointerButton::Primary, ironrdp_input::MouseButton::Left),
                        (egui::PointerButton::Secondary, ironrdp_input::MouseButton::Right),
                        (egui::PointerButton::Middle, ironrdp_input::MouseButton::Middle),
                    ] {
                        if rcx.ctx.input(|i| i.pointer.button_pressed(egui_btn)) {
                            rdp.send_mouse_button(rdp_btn, true, rx, ry);
                        }
                        if rcx.ctx.input(|i| i.pointer.button_released(egui_btn)) {
                            rdp.send_mouse_button(rdp_btn, false, rx, ry);
                        }
                    }
                }
            }

            if is_active && !rcx.wants_kb_elsewhere && !rcx.suppress_input {
                rcx.ctx.memory_mut(|m| {
                    m.set_focus_lock_filter(
                        rcx.term_id,
                        EventFilter {
                            tab: true,
                            ..Default::default()
                        },
                    );
                });
                let cur_mods = rcx.ctx.input(|i| i.modifiers);
                if cur_mods.ctrl != rcx.rdp_prev_mods.ctrl {
                    rdp.send_key_scancode(ironrdp_input::Scancode::from_u16(0x1D), cur_mods.ctrl);
                }
                if cur_mods.shift != rcx.rdp_prev_mods.shift {
                    rdp.send_key_scancode(ironrdp_input::Scancode::from_u16(0x2A), cur_mods.shift);
                }
                if cur_mods.alt != rcx.rdp_prev_mods.alt {
                    rdp.send_key_scancode(ironrdp_input::Scancode::from_u16(0x38), cur_mods.alt);
                }
                *rcx.rdp_prev_mods = cur_mods;

// === START: [2026-11-27] Блокировка отправки клавиш/текста в RDP при зажатом macOS Cmd ===
                let events = rcx.ctx.input(|i| i.events.clone());
                for ev in events {
                    match ev {
                        egui::Event::Key {
                            key,
                            pressed,
                            modifiers,
                            ..
                        } => {
                            if modifiers.mac_cmd || cur_mods.mac_cmd {
                                continue;
                            }
                            if let Some(sc) = egui_key_to_scancode(key) {
                                rdp.send_key_scancode(sc, pressed);
                            }
                        }
                        egui::Event::Text(txt) => {
                            if cur_mods.mac_cmd {
                                continue;
                            }
                            for ch in txt.chars() {
                                if !ch.is_control() {
                                    rdp.send_unicode_char(ch);
                                }
                            }
                        }
                        _ => {}
                    }
                }
// === END: [2026-11-27] Блокировка отправки клавиш/текста в RDP при зажатом macOS Cmd ===
            }
        }

        // Плавающий тулбар в полноэкранном режиме (появляется поверх экрана при наведении на верхние 40px)
        if is_fs && show_toolbar {
            egui::Area::new(Id::new("rdp_fs_toolbar"))
                .order(egui::Order::Foreground)
                .fixed_pos(Pos2::new(pane_rect.min.x, pane_rect.min.y))
                .show(rcx.ctx, |ui| {
                    egui::Frame::none()
                        .fill(Color32::from_rgba_unmultiplied(16, 20, 28, 235))
                        .inner_margin(egui::Margin::symmetric(8.0, 4.0))
                        .show(ui, |ui| {
                            ui.set_min_width(pane_rect.width());
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("🟢 RDP: {}:{} (Cmd+Ctrl+F — выход)", prof_clone.host, prof_clone.port))
                                        .color(Color32::from_rgb(74, 222, 128))
                                        .small(),
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.small_button("⛶ Выйти").clicked() {
                                        *rcx.rdp_fullscreen = false;
                                        rcx.ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                                    }
                                    if ui.small_button("🔄 Переподкл.").clicked() {
                                        rdp.reconnect(target_w, target_h);
                                    }
                                    if ui.small_button("⌨ Ctrl+Shift+Esc").clicked() {
                                        rdp.send_ctrl_shift_esc();
                                    }
                                    if ui.small_button("⌨ Ctrl+Alt+Del").clicked() {
                                        rdp.send_ctrl_alt_del();
                                    }
                                });
                            });
                        });
                });
        }
    }
}
// === END: [2026-11-27] Функция render_rdp_pane: полотно экрана RDP, тулбар, мышь, клавиатура и авторесайз ===

// === START: [2026-11-27] Применение сохранённой УЗ только для RDP ===
fn apply_rdp_credential(profile: &mut Profile, store: &ProfileStore) {
    if profile.protocol != ProtocolKind::Rdp {
        return;
    }
// === END: [2026-11-27] Применение сохранённой УЗ только для RDP ===
    let cred_id = profile.rdp_credential_id.as_deref().or_else(|| {
        if profile.username.trim().is_empty() {
            store.default_rdp_credential_id.as_deref()
        } else {
            None
        }
    });
    if let Some(cid) = cred_id {
        if let Some(cred) = store.saved_credentials.iter().find(|c| c.id == cid) {
            profile.username = cred.username.clone();
            profile.rdp_domain = cred.domain.clone();
            if let Some(pw) = load_vault_password(&vault_key_for_credential(cid)) {
                profile.session_password = Some(pw);
            }
        }
    }
}

fn join_remote_path(base: &str, name: &str) -> String {
    if base.ends_with('/') {
        format!("{}{}", base, name)
    } else {
        format!("{}/{}", base, name)
    }
}

fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if bytes < 1024 * 1024 {
        format!("{:.2} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

fn format_mtime(mtime: Option<u64>) -> String {
    match mtime {
        Some(ts) => {
            if let Some(dt) = DateTime::from_timestamp(ts as i64, 0) {
                let local: DateTime<Local> = dt.with_timezone(&Local);
                local.format("%Y-%m-%d %H:%M").to_string()
            } else {
                "—".to_string()
            }
        }
        None => "—".to_string(),
    }
}

fn format_perm(perm: Option<u32>, is_dir: bool, is_symlink: bool) -> String {
    let Some(m) = perm else {
        return "---------".to_string();
    };
    let kind = if is_symlink {
        'l'
    } else if is_dir {
        'd'
    } else {
        '-'
    };
    let bits = [
        (0o400, 'r'), (0o200, 'w'), (0o100, 'x'),
        (0o040, 'r'), (0o020, 'w'), (0o010, 'x'),
        (0o004, 'r'), (0o002, 'w'), (0o001, 'x'),
    ];
    let mut s = String::with_capacity(10);
    s.push(kind);
    for (mask, ch) in bits {
        s.push(if (m & mask) != 0 { ch } else { '-' });
    }
    s
}

fn file_icon_and_color(entry: &RemoteFileEntry) -> (&'static str, Color32) {
    if entry.is_symlink {
        return ("🔗", Color32::from_rgb(250, 204, 21));
    }
    if entry.is_dir {
        return ("📁", Color32::from_rgb(96, 165, 250));
    }
    let ext = std::path::Path::new(&entry.name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    match ext.as_str() {
        "sh" | "bash" | "zsh" | "py" | "rs" | "go" | "js" | "ts" | "rb" | "pl" => {
            ("📜", Color32::from_rgb(74, 222, 128))
        }
        "conf" | "cfg" | "ini" | "yaml" | "yml" | "json" | "toml" | "xml" => {
            ("⚙", Color32::from_rgb(56, 189, 248))
        }
        "log" | "txt" | "md" | "csv" => ("📝", Color32::from_rgb(203, 213, 225)),
        "zip" | "tar" | "gz" | "bz2" | "xz" | "7z" | "rar" | "tgz" => {
            ("📦", Color32::from_rgb(251, 146, 60))
        }
        "pem" | "crt" | "cer" | "key" | "p12" | "pfx" | "pub" => {
            ("🔑", Color32::from_rgb(244, 114, 182))
        }
        "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp" => {
            ("🖼", Color32::from_rgb(192, 132, 252))
        }
        "iso" | "dmg" | "exe" | "bin" | "deb" | "rpm" => {
            ("💿", Color32::from_rgb(248, 113, 113))
        }
        _ => ("📄", Color32::from_rgb(241, 245, 249)),
    }
}

fn key_to_ctrl_byte(key: Key) -> Option<u8> {
// === END: [2026-11-27] Вспомогательные функции форматирования SFTP (размер, дата, права, иконки по расширению) ===
    match key {
        Key::A => Some(0x01),
        Key::B => Some(0x02),
        Key::C => Some(0x03),
        Key::D => Some(0x04),
        Key::E => Some(0x05),
        Key::F => Some(0x06),
        Key::G => Some(0x07),
        Key::H => Some(0x08),
        Key::I => Some(0x09),
        Key::J => Some(0x0A),
        Key::K => Some(0x0B),
        Key::L => Some(0x0C),
        Key::M => Some(0x0D),
        Key::N => Some(0x0E),
        Key::O => Some(0x0F),
        Key::P => Some(0x10),
        Key::Q => Some(0x11),
        Key::R => Some(0x12),
        Key::S => Some(0x13),
        Key::T => Some(0x14),
        Key::U => Some(0x15),
        Key::V => Some(0x16),
        Key::W => Some(0x17),
        Key::X => Some(0x18),
        Key::Y => Some(0x19),
        Key::Z => Some(0x1A),
        _ => None,
    }
}

// === START: [2026-11-27] Маппинг и проверка настраиваемых горячих клавиш ===
fn key_to_str(key: Key) -> Option<&'static str> {
    Some(match key {
        Key::A => "A",
        Key::B => "B",
        Key::C => "C",
        Key::D => "D",
        Key::E => "E",
        Key::F => "F",
        Key::G => "G",
        Key::H => "H",
        Key::I => "I",
        Key::J => "J",
        Key::K => "K",
        Key::L => "L",
        Key::M => "M",
        Key::N => "N",
        Key::O => "O",
        Key::P => "P",
        Key::Q => "Q",
        Key::R => "R",
        Key::S => "S",
        Key::T => "T",
        Key::U => "U",
        Key::V => "V",
        Key::W => "W",
        Key::X => "X",
        Key::Y => "Y",
        Key::Z => "Z",
        Key::Num0 => "0",
        Key::Num1 => "1",
        Key::Num2 => "2",
        Key::Num3 => "3",
        Key::Num4 => "4",
        Key::Num5 => "5",
        Key::Num6 => "6",
        Key::Num7 => "7",
        Key::Num8 => "8",
        Key::Num9 => "9",
        Key::ArrowLeft => "Left",
        Key::ArrowRight => "Right",
        Key::ArrowUp => "Up",
        Key::ArrowDown => "Down",
        Key::OpenBracket => "[",
        Key::CloseBracket => "]",
        Key::Equals => "=",
        Key::Plus => "+",
        Key::Minus => "-",
        Key::Slash => "/",
        Key::Backslash => "\\",
        Key::Comma => ",",
        Key::Period => ".",
        Key::Semicolon => ";",
        Key::Enter => "Enter",
        Key::Space => "Space",
        Key::Tab => "Tab",
        Key::Backspace => "Backspace",
        Key::F1 => "F1",
        Key::F2 => "F2",
        Key::F3 => "F3",
        Key::F4 => "F4",
        Key::F5 => "F5",
        Key::F6 => "F6",
        Key::F7 => "F7",
        Key::F8 => "F8",
        Key::F9 => "F9",
        Key::F10 => "F10",
        Key::F11 => "F11",
        Key::F12 => "F12",
        _ => return None,
    })
}

fn str_to_key(s: &str) -> Option<Key> {
    Some(match s {
        "A" => Key::A,
        "B" => Key::B,
        "C" => Key::C,
        "D" => Key::D,
        "E" => Key::E,
        "F" => Key::F,
        "G" => Key::G,
        "H" => Key::H,
        "I" => Key::I,
        "J" => Key::J,
        "K" => Key::K,
        "L" => Key::L,
        "M" => Key::M,
        "N" => Key::N,
        "O" => Key::O,
        "P" => Key::P,
        "Q" => Key::Q,
        "R" => Key::R,
        "S" => Key::S,
        "T" => Key::T,
        "U" => Key::U,
        "V" => Key::V,
        "W" => Key::W,
        "X" => Key::X,
        "Y" => Key::Y,
        "Z" => Key::Z,
        "0" => Key::Num0,
        "1" => Key::Num1,
        "2" => Key::Num2,
        "3" => Key::Num3,
        "4" => Key::Num4,
        "5" => Key::Num5,
        "6" => Key::Num6,
        "7" => Key::Num7,
        "8" => Key::Num8,
        "9" => Key::Num9,
        "Left" => Key::ArrowLeft,
        "Right" => Key::ArrowRight,
        "Up" => Key::ArrowUp,
        "Down" => Key::ArrowDown,
        "[" => Key::OpenBracket,
        "]" => Key::CloseBracket,
        "=" => Key::Equals,
        "+" => Key::Plus,
        "-" => Key::Minus,
        "/" => Key::Slash,
        "\\" => Key::Backslash,
        "," => Key::Comma,
        "." => Key::Period,
        ";" => Key::Semicolon,
        "Enter" => Key::Enter,
        "Space" => Key::Space,
        "Tab" => Key::Tab,
        "Backspace" => Key::Backspace,
        "F1" => Key::F1,
        "F2" => Key::F2,
        "F3" => Key::F3,
        "F4" => Key::F4,
        "F5" => Key::F5,
        "F6" => Key::F6,
        "F7" => Key::F7,
        "F8" => Key::F8,
        "F9" => Key::F9,
        "F10" => Key::F10,
        "F11" => Key::F11,
        "F12" => Key::F12,
        _ => return None,
    })
}

fn hotkey_matches(input: &egui::InputState, hb: &HotkeyBinding) -> bool {
    let Some(k) = str_to_key(&hb.key) else {
        return false;
    };
    let cmd_held = if cfg!(target_os = "macos") {
        input.modifiers.mac_cmd || input.modifiers.command
    } else {
        input.modifiers.ctrl
    };
    cmd_held == hb.cmd
        && input.modifiers.shift == hb.shift
        && input.modifiers.alt == hb.alt
        && input.key_pressed(k)
}
// === END: [2026-11-27] Маппинг и проверка настраиваемых горячих клавиш ===
// === END: [2026-11-27] Обновлённый UI: единая верхняя панель, PureBlack тема, масштаб UI, настройки тем/шрифтов, без сетки в mc, Finder/DragDrop SFTP ===
