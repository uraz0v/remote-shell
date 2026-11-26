// === START: [2026-11-27] Обновлённый UI: единая верхняя панель, PureBlack тема, масштаб UI, настройки тем/шрифтов, без сетки в mc, Finder/DragDrop SFTP ===
// === START: [2026-11-27] Подключение chrono, HashSet и полей для улучшенного SFTP и UI-шрифта ===
use crate::profile::{resolve_from_ssh_config, uuid_simple, AuthType, Profile, ProfileStore, TerminalTheme};
use crate::session::{RemoteFileEntry, Session};
use crate::terminal::{get_theme_palette, vt_color_to_egui};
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
    Profiles,
}

pub struct SshApp {
    pub profile_store: ProfileStore,
    pub sessions: Vec<Session>,
    pub active_tab_index: usize,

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
// === END: [2026-11-27] Поля quick_connect_selected_idx и sftp_panel_gen ===

    // Окно Настроек и Профилей
    pub show_settings_modal: bool,
    pub settings_tab: SettingsTab,

    // Редактор профиля
    pub editing_profile: Option<Profile>,
    pub editing_key_path: String,
    pub editing_port_str: String,
    pub editing_delay_str: String,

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
// === END: [2026-11-27] Поле sftp_panel_gen для автоширины ===

    // Выделение текста мышью в терминале: (row, col)
    pub selection_start: Option<(usize, usize)>,
    pub selection_end: Option<(usize, usize)>,
    pub is_selecting: bool,
}

impl SshApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let store = ProfileStore::load();
        let default_user = store.default_username.clone();
        let font_family = store.font_family.clone();
        Self::setup_fonts(&cc.egui_ctx, &font_family);

        let mut app = Self {
            profile_store: store,
            sessions: Vec::new(),
            active_tab_index: 0,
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
            show_settings_modal: false,
            settings_tab: SettingsTab::Appearance,
            editing_profile: None,
            editing_key_path: String::new(),
            editing_port_str: "22".to_string(),
            editing_delay_str: "0".to_string(),
            suppress_terminal_input_frames: 0,
            checked_monitor_bounds: false,
            loaded_font_family: font_family,
            sftp_selected: HashSet::new(),
            sftp_filter: String::new(),
            show_sftp_mkdir: false,
            sftp_mkdir_name: String::new(),
            sftp_panel_gen: 0,
// === END: [2026-11-27] Инициализация quick_connect_selected_idx и sftp_panel_gen ===
            selection_start: None,
            selection_end: None,
            is_selecting: false,
        };
// === END: [2026-11-27] Поля для SFTP мультивыбора, фильтра, создания папок и Retina UI scale ===

// === START: [2026-11-27] Восстановление вкладок и части истории прошлой сессии при старте ===
        if app.profile_store.restore_tabs_on_startup && !app.profile_store.saved_tabs.is_empty() {
            let saved = app.profile_store.saved_tabs.clone();
            let saved_active = app.profile_store.saved_active_tab;
            for tab in saved {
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
                    app.sessions.push(sess);
                }
            }
            if !app.sessions.is_empty() {
                app.active_tab_index = saved_active.min(app.sessions.len() - 1);
            }
        }

        if app.sessions.is_empty() {
            if let Ok(sess) = Session::new_local(120, 36) {
                app.sessions.push(sess);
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
        self.editing_key_path = match &profile.auth_type {
            AuthType::KeyFile(p) => p.clone(),
            _ => String::new(),
        };
        self.editing_profile = Some(profile);
    }

    fn handle_global_shortcuts(&mut self, ctx: &egui::Context) {
        let input = ctx.input(|i| i.clone());
        let cmd_key = if cfg!(target_os = "macos") {
            input.modifiers.mac_cmd || input.modifiers.command
        } else {
            input.modifiers.ctrl
        };

        if cmd_key {
            let digit_keys = [
                Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5,
                Key::Num6, Key::Num7, Key::Num8, Key::Num9,
            ];
            for (idx, &k) in digit_keys.iter().enumerate() {
                if input.key_pressed(k) && idx < self.sessions.len() {
                    self.active_tab_index = idx;
                    self.clear_selection();
                }
            }

            if input.key_pressed(Key::T) {
                self.open_local_tab();
            }

// === START: [2026-11-27] Вызов open_quick_connect по Cmd+E ===
            if input.key_pressed(Key::E) {
                self.open_quick_connect();
            }
// === END: [2026-11-27] Вызов open_quick_connect по Cmd+E ===

// === START: [2026-11-27] Поддержка Event::Copy, Cmd+Shift+Arrows (порядок вкладок) и copy_text ===
            if input.key_pressed(Key::W) && !self.sessions.is_empty() {
                self.close_current_tab();
            }

            if input.key_pressed(Key::C) {
                self.copy_selection_to_clipboard(ctx);
            }

            if input.modifiers.shift && input.key_pressed(Key::ArrowLeft) && self.active_tab_index > 0 {
                self.sessions.swap(self.active_tab_index, self.active_tab_index - 1);
                self.active_tab_index -= 1;
                self.save_tabs_state();
            }
            if input.modifiers.shift
                && input.key_pressed(Key::ArrowRight)
                && self.active_tab_index + 1 < self.sessions.len()
            {
                self.sessions.swap(self.active_tab_index, self.active_tab_index + 1);
                self.active_tab_index += 1;
                self.save_tabs_state();
            }

            if input.key_pressed(Key::Equals) || input.key_pressed(Key::Plus) {
                self.profile_store.font_size = (self.profile_store.font_size + 1.0).min(28.0);
                let _ = self.profile_store.save();
            }
            if input.key_pressed(Key::Minus) {
                self.profile_store.font_size = (self.profile_store.font_size - 1.0).max(10.0);
                let _ = self.profile_store.save();
            }
        }

        if input.events.iter().any(|e| matches!(e, egui::Event::Copy)) {
            self.copy_selection_to_clipboard(ctx);
        }
    }
// === END: [2026-11-27] Поддержка Event::Copy, Cmd+Shift+Arrows (порядок вкладок) и copy_text ===

// === START: [2026-11-27] Автосохранение списка вкладок при открытии и закрытии ===
    fn open_local_tab(&mut self) {
        if let Ok(mut s) = Session::new_local(120, 36) {
            s.title = "local".to_string();
            self.sessions.push(s);
            self.active_tab_index = self.sessions.len().saturating_sub(1);
            self.clear_selection();
            self.save_tabs_state();
        }
    }

    fn close_current_tab(&mut self) {
        if self.sessions.is_empty() {
            return;
        }
        self.sessions.remove(self.active_tab_index);
        if self.active_tab_index >= self.sessions.len() && !self.sessions.is_empty() {
            self.active_tab_index = self.sessions.len() - 1;
        }
        self.clear_selection();
        self.save_tabs_state();
    }
// === END: [2026-11-27] Автосохранение списка вкладок при открытии и закрытии ===

    fn clear_selection(&mut self) {
        self.selection_start = None;
        self.selection_end = None;
        self.is_selecting = false;
    }

// === START: [2026-11-27] Надёжное копирование выделения через ctx.copy_text и arboard ===
    fn copy_selection_to_clipboard(&self, ctx: &egui::Context) {
        if let (Some(start), Some(end)) = (self.selection_start, self.selection_end) {
            if let Some(session) = self.sessions.get(self.active_tab_index) {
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
// === END: [2026-11-27] Надёжное копирование выделения через ctx.copy_text и arboard ===

    fn connect_with_profile(&mut self, mut profile: Profile) {
        if !self.quick_connect_password.is_empty() {
            profile.session_password = Some(self.quick_connect_password.clone());
        }
        if let Ok(s) = Session::new_ssh(profile, 120, 36) {
            self.sessions.push(s);
            self.active_tab_index = self.sessions.len().saturating_sub(1);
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
        self.quick_connect_port = "22".to_string();
    }

    fn connect_as_adhoc(&mut self, host_input: &str, is_cisco: bool) {
        let trimmed = host_input.trim();
        if trimmed.is_empty() {
            return;
        }
        let mut parts = trimmed.split('@');
        let (user, host_part) = if trimmed.contains('@') {
            (parts.next().unwrap_or("user"), parts.next().unwrap_or(trimmed))
        } else {
            (self.quick_connect_username.as_str(), trimmed)
        };

        let default_port = self.quick_connect_port.trim().parse::<u16>().unwrap_or(22);
        let (host_clean, port) = if host_part.contains(':') {
            let mut hp = host_part.split(':');
            (
                hp.next().unwrap_or(host_part),
                hp.next().and_then(|p| p.parse().ok()).unwrap_or(default_port),
            )
        } else {
            (host_part, default_port)
        };

        let mut profile = if is_cisco {
            Profile::new_cisco(host_clean, host_clean, user)
        } else {
            Profile {
                id: uuid_simple(),
                name: host_clean.to_string(),
                host: host_clean.to_string(),
                port,
                username: user.to_string(),
                auth_type: AuthType::Agent,
                cisco_mode: false,
                paste_line_delay_ms: 0,
                term_type: "xterm-256color".to_string(),
                hide_host_in_tab_title: false,
                session_password: None,
            }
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
            let mut parts = trimmed.split('@');
            let (user, host_part) = if trimmed.contains('@') {
                (parts.next().unwrap_or("user"), parts.next().unwrap_or(trimmed))
            } else {
                (self.quick_connect_username.as_str(), trimmed)
            };

            let default_port = self.quick_connect_port.trim().parse::<u16>().unwrap_or(22);
            let (host_clean, port) = if host_part.contains(':') {
                let mut hp = host_part.split(':');
                (
                    hp.next().unwrap_or(host_part),
                    hp.next().and_then(|p| p.parse().ok()).unwrap_or(default_port),
                )
            } else {
                (host_part, default_port)
            };

            if is_cisco {
                Profile::new_cisco(host_clean, host_clean, user)
            } else {
                Profile {
                    id: uuid_simple(),
                    name: host_clean.to_string(),
                    host: host_clean.to_string(),
                    port,
                    username: user.to_string(),
                    auth_type: AuthType::Agent,
                    cisco_mode: false,
                    paste_line_delay_ms: 0,
                    term_type: "xterm-256color".to_string(),
                    hide_host_in_tab_title: false,
                    session_password: None,
                }
            }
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
        self.profile_store.saved_tabs = self.sessions.iter().map(|s| s.to_saved_tab()).collect();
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
// === START: [2026-11-27] Опрос активности и уведомлений для всех вкладок ===
        for i in 0..self.sessions.len() {
            let is_active = i == self.active_tab_index;
            self.sessions[i].poll_activity_and_notify(is_active, self.profile_store.notify_output_lines);
        }
// === END: [2026-11-27] Опрос активности и уведомлений для всех вкладок ===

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

        if !modal_open && !wants_kb_elsewhere && !self.sessions.is_empty() {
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

        // ЕДИНАЯ ВЕРХНЯЯ ПАНЕЛЬ: вкладки слева, кнопки справа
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
                    let mut swap_tabs: Option<(usize, usize)> = None;
                    let mut start_rename: Option<usize> = None;
                    let mut save_after_rename = false;
                    let mut tab_rects: Vec<(usize, Rect)> = Vec::new();
                    let num_tabs = self.sessions.len();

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
                                    self.sessions[i].title = new_name;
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
                            let notify_icon = if self.sessions[i].notify_on_finish { "🔔 " } else { "" };
                            let label_text = format!("{}  {}{}", i + 1, notify_icon, self.sessions[i].title);
                            let rich = if is_active {
                                RichText::new(label_text).color(Color32::WHITE).strong()
                            } else if self.sessions[i].has_unread {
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
                            if let Some(pct) = self.sessions[i].terminal.current_progress() {
                                let p_rect = Rect::from_min_max(
                                    t_rect.min,
                                    Pos2::new(t_rect.min.x + t_rect.width() * pct.clamp(0.05, 1.0), t_rect.min.y + 2.5),
                                );
                                ui.painter().rect_filled(p_rect, 0.0, Color32::from_rgb(56, 189, 248));
                            }

                            // Подчёркивание снизу для новой активности в неактивной вкладке
                            if self.sessions[i].has_unread && !is_active {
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
                                let mut notify_val = self.sessions[i].notify_on_finish;
                                if ui
                                    .checkbox(&mut notify_val, "🔔 Уведомить о завершении команды")
                                    .changed()
                                {
                                    self.sessions[i].notify_on_finish = notify_val;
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
                        self.renaming_tab_buf = self.sessions[i].title.clone();
                        self.renaming_just_started = true;
                    }
                    if let Some((a, b)) = swap_tabs {
                        self.sessions.swap(a, b);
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

                        // Кнопка SFTP Файлы для текущей SSH-сессии
                        if let Some(sess) = self.sessions.get_mut(self.active_tab_index) {
                            if sess.is_ssh() {
                                let btn = if sess.sftp_open {
                                    RichText::new("📁 Файлы").color(Color32::from_rgb(96, 165, 250)).strong()
                                } else {
                                    RichText::new("📁 Файлы").color(Color32::from_rgb(226, 232, 240))
                                };
// === START: [2026-11-27] Обновление кнопок Файлы (sftp_panel_gen) и Подключиться (open_quick_connect) ===
                                if ui.button(btn).clicked() {
                                    sess.sftp_open = !sess.sftp_open;
                                    if sess.sftp_open {
                                        self.sftp_panel_gen = self.sftp_panel_gen.wrapping_add(1);
                                        sess.request_sftp_list("");
                                    }
                                }
                            }
                        }

                        if ui
                            .button(
                                RichText::new("🔌 Подключиться")
                                    .color(Color32::from_rgb(74, 222, 128)),
                            )
                            .on_hover_text("Быстрое подключение (Cmd+E)")
                            .clicked()
                        {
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

        // Модальное окно Quick Connect (Cmd+E)
        if self.show_quick_connect {
            egui::Window::new("🚀 Быстрое подключение (Cmd+E)")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::new(0.0, -80.0))
                .show(ctx, |ui| {
                    ui.set_min_width(420.0);
                    ui.label("Хост, IP или имя из профиля / ~/.ssh/config:");
                    let host_edit = ui.add(
                        egui::TextEdit::singleline(&mut self.quick_connect_query)
                            .desired_width(f32::INFINITY)
                            .hint_text("например: srv.my или admin@192.168.1.1"),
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
                    ui.checkbox(
                        &mut self.quick_connect_cisco,
                        "🛡 Режим Cisco ASA / Network Hardware (VT100 + Paste Delay)",
                    );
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
                                let label = format!(
                                    "{} {} ({}@{}:{})",
                                    if is_sel { "▶" } else { "🔌" },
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
                            });
                        }
                    }

                    if let Some(p) = connect_profile {
                        self.connect_with_profile(p);
                    } else if let Some(p) = edit_profile {
                        self.show_quick_connect = false;
                        self.open_profile_editor(p);
                    }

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
                            self.suppress_terminal_input_frames = 2;
                        }
                    });
// === END: [2026-11-27] Умный Quick Connect: сортировка по релевантности, стрелки вверх/вниз, Enter vs Shift+Enter vs Cmd+Enter ===
                });
        }

        // Окно Настроек и Профилей (закрывается по Esc)
        if self.show_settings_modal {
            let esc_pressed = ctx.input(|i| i.key_pressed(Key::Escape));
            if esc_pressed && self.editing_profile.is_none() {
                self.show_settings_modal = false;
                self.suppress_terminal_input_frames = 2;
            } else {
                let mut open_flag = self.show_settings_modal;
                let mut connect_prof: Option<Profile> = None;
                let mut edit_prof: Option<Profile> = None;
                let mut delete_id: Option<String> = None;

                egui::Window::new("⚙ Настройки и профили")
                    .open(&mut open_flag)
                    .resizable(true)
                    .default_width(540.0)
                    .show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .selectable_label(
                                    self.settings_tab == SettingsTab::Appearance,
                                    "🎨 Внешний вид, масштаб и шрифты",
                                )
                                .clicked()
                            {
                                self.settings_tab = SettingsTab::Appearance;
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

// === START: [2026-11-27] Настройка количества строк вывода в системном уведомлении ===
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
// === END: [2026-11-27] Настройка количества строк вывода в системном уведомлении ===
                                    });
// === END: [2026-11-27] Настройка восстановления вкладок при открытии программы ===
                            }
                            SettingsTab::Profiles => {
                                ui.horizontal(|ui| {
                                    ui.label("Пользователь по умолчанию:");
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(
                                                &mut self.profile_store.default_username,
                                            )
                                            .desired_width(150.0),
                                        )
                                        .changed()
                                    {
                                        let _ = self.profile_store.save();
                                    }
                                    if ui.button("➕ Новый профиль").clicked() {
                                        let mut np = Profile::default();
                                        np.username = self.profile_store.default_username.clone();
                                        edit_prof = Some(np);
                                    }
                                });
                                ui.separator();

                                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                                    for p in &self.profile_store.profiles {
                                        ui.horizontal(|ui| {
                                            let mode_badge =
                                                if p.cisco_mode { " [Cisco VT100]" } else { "" };
                                            ui.label(format!(
                                                "• {} — {}@{}:{}{}",
                                                p.name, p.username, p.host, p.port, mode_badge
                                            ));
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui.small_button("🗑").clicked() {
                                                        delete_id = Some(p.id.clone());
                                                    }
                                                    if ui.small_button("✏").clicked() {
                                                        edit_prof = Some(p.clone());
                                                    }
                                                    if ui.small_button("🔌").clicked() {
                                                        connect_prof = Some(p.clone());
                                                    }
                                                },
                                            );
                                        });
                                    }
                                });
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
                    ui.set_min_width(400.0);
                    egui::Grid::new("prof_edit_grid")
                        .num_columns(2)
                        .spacing([8.0, 6.0])
                        .show(ui, |ui| {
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
                        });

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
                prof.port = self.editing_port_str.trim().parse().unwrap_or(22);
                prof.paste_line_delay_ms = self.editing_delay_str.trim().parse().unwrap_or(0);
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
            if let Some(session) = self.sessions.get_mut(self.active_tab_index) {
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

        let font_size = self.profile_store.font_size;
        let mut sel_start = self.selection_start;
        let mut sel_end = self.selection_end;
        let mut is_selecting = self.is_selecting;
        let suppress_input = self.suppress_terminal_input_frames > 0;

        if let Some(session) = self.sessions.get_mut(self.active_tab_index) {
            // Боковая SFTP-панель в стиле Tabby (столбцы: чекбокс, иконка+имя, размер, время, права, скачивание)
// === START: [2026-11-27] Автоширина SFTP-панели по содержимому с разумным пределом и сбросом через sftp_panel_gen ===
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

                // Рассчитываем оптимальную ширину панели по самому длинному имени файла
                let max_name_chars = files
                    .iter()
                    .filter(|f| f.name != "." && f.name != "..")
                    .map(|f| f.name.chars().count())
                    .max()
                    .unwrap_or(18)
                    .min(34);
                let char_px = (self.profile_store.ui_font_size * 0.56).max(7.5);
                let screen_w = ctx.screen_rect().width();
                let max_allowed = (screen_w * 0.55).min(740.0).max(460.0);
                let ideal_width = (365.0 + (max_name_chars as f32) * char_px).clamp(450.0, max_allowed);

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
                                .num_columns(6)
                                .spacing([8.0, 5.0])
                                .striped(true)
                                .show(ui, |ui| {
                                    // Заголовки столбцов
                                    ui.label("");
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

// === START: [2026-11-27] Компактный Checkbox::without_text без лишнего отступа до кнопки ⬇ ===
                                        let mut checked = self.sftp_selected.contains(&f.name);
                                        if ui.add(egui::Checkbox::without_text(&mut checked)).changed() {
// === END: [2026-11-27] Компактный Checkbox::without_text без лишнего отступа до кнопки ⬇ ===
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
                    if download_items.len() == 1 && !download_items[0].2 {
                        let (remote, name, _) = &download_items[0];
                        if let Some(dest) = rfd::FileDialog::new().set_file_name(name).save_file() {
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
                    } else if let Some(target_dir) = rfd::FileDialog::new().pick_folder() {
                        session.request_sftp_download_items(download_items, target_dir);
                        self.sftp_selected.clear();
                    }
                }
            }
// === END: [2026-11-27] Обновлённый Drag & Drop (файлы и папки) и SFTP-менеджер в стиле Tabby с прогрессом и таблицей ===

            // Центральная область терминала
            let frame = egui::Frame::none().fill(palette.bg).inner_margin(6.0);

            egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
                let avail = ui.available_size();
                let font_id = FontId::monospace(font_size);

                let (char_w, line_h) = ui.fonts(|f| {
                    let glyph_w = f.glyph_width(&font_id, 'W');
                    let row_h = f.row_height(&font_id);
                    (glyph_w.max(6.0), (row_h * 1.15).max(12.0))
                });

                let cols = ((avail.x / char_w).floor() as u16).max(20);
                let rows = ((avail.y / line_h).floor() as u16).max(5);

                session.resize(cols, rows);

// === START: [2026-11-27] Контекстное меню копирования/вставки в терминале и безопасный сброс выделения ===
                let rect = ui.available_rect_before_wrap();
                let response = ui.interact(rect, term_id, Sense::click_and_drag());

                if !modal_open && response.clicked() {
                    response.request_focus();
                }

                if let Some(pointer_pos) = response.interact_pointer_pos() {
                    let rel_x = (pointer_pos.x - rect.min.x).max(0.0);
                    let rel_y = (pointer_pos.y - rect.min.y).max(0.0);
                    let c = ((rel_x / char_w).floor() as usize).min(cols as usize - 1);
                    let r = ((rel_y / line_h).floor() as usize).min(rows as usize - 1);

                    if response.drag_started() {
                        sel_start = Some((r, c));
                        sel_end = Some((r, c));
                        is_selecting = true;
                    } else if response.dragged() && is_selecting {
                        sel_end = Some((r, c));
                    } else if response.clicked() {
                        sel_start = None;
                        sel_end = None;
                        is_selecting = false;
                    }
                }
                if response.drag_stopped() {
                    is_selecting = false;
                }

                let mut ctx_copy = false;
                let mut ctx_paste = false;
                response.context_menu(|ui| {
                    if ui
                        .add_enabled(sel_start.is_some(), egui::Button::new("📋 Копировать (Cmd+C)"))
                        .clicked()
                    {
                        ctx_copy = true;
                        ui.close_menu();
                    }
                    if ui.button("📥 Вставить (Cmd+V)").clicked() {
                        ctx_paste = true;
                        ui.close_menu();
                    }
                });
                if ctx_copy {
                    if let (Some(s), Some(e)) = (sel_start, sel_end) {
                        let text = session.terminal.get_selected_text(s, e);
                        if !text.is_empty() {
                            ctx.copy_text(text.clone());
                            if let Ok(mut cb) = arboard::Clipboard::new() {
                                let _ = cb.set_text(text);
                            }
                        }
                    }
                }
                if ctx_paste {
                    if let Ok(mut cb) = arboard::Clipboard::new() {
                        if let Ok(text) = cb.get_text() {
                            session.send_paste_safe(&text);
                        }
                    }
                }
// === END: [2026-11-27] Контекстное меню копирования/вставки в терминале и безопасный сброс выделения ===

                let app_cursor = session
                    .terminal
                    .parser
                    .lock()
                    .map(|p| p.screen().application_cursor())
                    .unwrap_or(false);

// === START: [2026-11-27] Проверка wants_kb_elsewhere перед перехватом ввода терминала ===
                if !modal_open && !wants_kb_elsewhere && !suppress_input {
// === END: [2026-11-27] Проверка wants_kb_elsewhere перед перехватом ввода терминала ===
                    let mut input_bytes = Vec::new();
                    ctx.input(|i| {
                        for event in &i.events {
                            match event {
                                egui::Event::Paste(text) => {
                                    session.send_paste_safe(text);
                                }
                                egui::Event::Text(text) => {
                                    if !i.modifiers.command && !i.modifiers.ctrl && !i.modifiers.mac_cmd {
                                        input_bytes.extend_from_slice(text.as_bytes());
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
                                            input_bytes.push(ctrl_byte);
                                            continue;
                                        }
                                    }
                                    if modifiers.mac_cmd || modifiers.command {
                                        continue;
                                    }

                                    let is_alt = modifiers.alt;
                                    match key {
                                        Key::Enter => input_bytes.push(b'\r'),
                                        Key::Backspace => input_bytes.push(0x7f),
                                        Key::Tab => input_bytes.push(b'\t'),
                                        Key::Escape => input_bytes.push(0x1b),
                                        Key::ArrowUp => input_bytes.extend_from_slice(if app_cursor {
                                            b"\x1bOA"
                                        } else {
                                            b"\x1b[A"
                                        }),
                                        Key::ArrowDown => input_bytes.extend_from_slice(if app_cursor {
                                            b"\x1bOB"
                                        } else {
                                            b"\x1b[B"
                                        }),
                                        Key::ArrowRight => {
                                            if is_alt {
                                                input_bytes.extend_from_slice(b"\x1bf");
                                            } else {
                                                input_bytes.extend_from_slice(if app_cursor {
                                                    b"\x1bOC"
                                                } else {
                                                    b"\x1b[C"
                                                });
                                            }
                                        }
                                        Key::ArrowLeft => {
                                            if is_alt {
                                                input_bytes.extend_from_slice(b"\x1bb");
                                            } else {
                                                input_bytes.extend_from_slice(if app_cursor {
                                                    b"\x1bOD"
                                                } else {
                                                    b"\x1b[D"
                                                });
                                            }
                                        }
                                        Key::Home => input_bytes.extend_from_slice(b"\x1b[H"),
                                        Key::End => input_bytes.extend_from_slice(b"\x1b[F"),
                                        Key::PageUp => input_bytes.extend_from_slice(b"\x1b[5~"),
                                        Key::PageDown => input_bytes.extend_from_slice(b"\x1b[6~"),
                                        Key::Delete => input_bytes.extend_from_slice(b"\x1b[3~"),
                                        Key::F1 => input_bytes.extend_from_slice(b"\x1bOP"),
                                        Key::F2 => input_bytes.extend_from_slice(b"\x1bOQ"),
                                        Key::F3 => input_bytes.extend_from_slice(b"\x1bOR"),
                                        Key::F4 => input_bytes.extend_from_slice(b"\x1bOS"),
                                        Key::F5 => input_bytes.extend_from_slice(b"\x1b[15~"),
                                        Key::F6 => input_bytes.extend_from_slice(b"\x1b[17~"),
                                        Key::F7 => input_bytes.extend_from_slice(b"\x1b[18~"),
                                        Key::F8 => input_bytes.extend_from_slice(b"\x1b[19~"),
                                        Key::F9 => input_bytes.extend_from_slice(b"\x1b[20~"),
                                        Key::F10 => input_bytes.extend_from_slice(b"\x1b[21~"),
                                        Key::F11 => input_bytes.extend_from_slice(b"\x1b[23~"),
                                        Key::F12 => input_bytes.extend_from_slice(b"\x1b[24~"),
                                        _ => {}
                                    }
                                }
                                _ => {}
                            }
                        }
                    });

                    if !input_bytes.is_empty() {
                        session.send_input(&input_bytes);
                    }
                }

                // Отрисовка сетки терминала на Painter без субпиксельной сетки
                let painter = ui.painter_at(rect);
                if let Ok(parser) = session.terminal.parser.lock() {
                    let screen = parser.screen();
                    let (cur_row, cur_col) = screen.cursor_position();
                    let hide_cursor = screen.hide_cursor();

                    let sel_range = match (sel_start, sel_end) {
                        (Some(s), Some(e)) => Some(if s <= e { (s, e) } else { (e, s) }),
                        _ => None,
                    };

// === START: [2026-11-27] Сплошная отрисовка фона строками (run-length merging) для 100% устранения сетки ===
                    for r in 0..rows as usize {
                        let y = rect.min.y + (r as f32) * line_h;
                        let y_min = y.floor();
                        let y_max = (y + line_h).ceil();

                        // 1. Сначала рисуем сплошные полосы фона в строке (объединяя смежные ячейки одного цвета!)
                        let mut run_color: Option<Color32> = None;
                        let mut run_start_col: usize = 0;

                        for c in 0..=cols as usize {
                            let cell_bg = if c < cols as usize {
                                let is_cursor =
                                    !hide_cursor && r == cur_row as usize && c == cur_col as usize;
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
                                    let mut fg = vt_color_to_egui(cell.fgcolor(), true, cell.bold(), &palette);
                                    let mut bg = vt_color_to_egui(cell.bgcolor(), false, false, &palette);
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
                                    let x_min = (rect.min.x + (run_start_col as f32) * char_w).floor();
                                    let x_max = (rect.min.x + (c as f32) * char_w).ceil();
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

                        // 2. Затем рисуем текст и подчёркивание поверх сплошного фона
                        for c in 0..cols as usize {
                            let x = rect.min.x + (c as f32) * char_w;
                            if let Some(cell) = screen.cell(r as u16, c as u16) {
                                let mut fg = vt_color_to_egui(cell.fgcolor(), true, cell.bold(), &palette);
                                let mut bg = vt_color_to_egui(cell.bgcolor(), false, false, &palette);

                                if cell.inverse() {
                                    std::mem::swap(&mut fg, &mut bg);
                                }

                                let is_cursor =
                                    !hide_cursor && r == cur_row as usize && c == cur_col as usize;
                                if is_cursor {
                                    fg = palette.bg;
                                }

                                let text = cell.contents();
                                if !text.is_empty() && text != " " {
                                    painter.text(
                                        Pos2::new(x, y + line_h * 0.05),
                                        egui::Align2::LEFT_TOP,
                                        text,
                                        font_id.clone(),
                                        fg,
                                    );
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
                            }
                        }
                    }
// === END: [2026-11-27] Сплошная отрисовка фона строками (run-length merging) для 100% устранения сетки ===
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

        ctx.request_repaint_after(std::time::Duration::from_millis(25));
    }
}

// === START: [2026-11-27] Вспомогательные функции форматирования SFTP (размер, дата, права, иконки по расширению) ===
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
// === END: [2026-11-27] Обновлённый UI: единая верхняя панель, PureBlack тема, масштаб UI, настройки тем/шрифтов, без сетки в mc, Finder/DragDrop SFTP ===
