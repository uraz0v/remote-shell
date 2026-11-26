// === START: [2026-11-27] Обновлённый UI: единая верхняя панель, PureBlack тема, масштаб UI, настройки тем/шрифтов, без сетки в mc, Finder/DragDrop SFTP ===
use crate::profile::{resolve_from_ssh_config, uuid_simple, AuthType, Profile, ProfileStore, TerminalTheme};
use crate::session::Session;
use crate::terminal::{get_theme_palette, vt_color_to_egui};
use eframe::egui::{
    self,
    text::{CCursor, CCursorRange},
    Color32, EventFilter, FontData, FontDefinitions, FontFamily, FontId, Id, Key, Pos2, Rect,
    RichText, Sense, Stroke, Vec2,
};

#[derive(PartialEq, Eq)]
pub enum SettingsTab {
    Appearance,
    Profiles,
}

pub struct SshApp {
    pub profile_store: ProfileStore,
    pub sessions: Vec<Session>,
    pub active_tab_index: usize,

    // Переименование вкладки по двойному клику
    pub renaming_tab_index: Option<usize>,
    pub renaming_tab_buf: String,
    pub renaming_just_started: bool,

    // Quick Connect (Cmd+E)
    pub show_quick_connect: bool,
    pub quick_connect_just_opened: bool,
    pub quick_connect_query: String,
    pub quick_connect_username: String,
    pub quick_connect_port: String,
    pub quick_connect_password: String,
    pub quick_connect_cisco: bool,
    pub quick_connect_save: bool,

    // Окно Настроек и Профилей
    pub show_settings_modal: bool,
    pub settings_tab: SettingsTab,

    // Редактор профиля
    pub editing_profile: Option<Profile>,
    pub editing_key_path: String,
    pub editing_port_str: String,
    pub editing_delay_str: String,

    // Защита от утечки Enter/Esc после закрытия модалки
    pub suppress_terminal_input_frames: u8,
    pub checked_monitor_bounds: bool,
    pub loaded_font_family: String,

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
        cc.egui_ctx.set_pixels_per_point(store.ui_scale);

        let mut app = Self {
            profile_store: store,
            sessions: Vec::new(),
            active_tab_index: 0,
            renaming_tab_index: None,
            renaming_tab_buf: String::new(),
            renaming_just_started: false,
            show_quick_connect: false,
            quick_connect_just_opened: false,
            quick_connect_query: String::new(),
            quick_connect_username: default_user,
            quick_connect_port: "22".to_string(),
            quick_connect_password: String::new(),
            quick_connect_cisco: false,
            quick_connect_save: true,
            show_settings_modal: false,
            settings_tab: SettingsTab::Appearance,
            editing_profile: None,
            editing_key_path: String::new(),
            editing_port_str: "22".to_string(),
            editing_delay_str: "0".to_string(),
            suppress_terminal_input_frames: 0,
            checked_monitor_bounds: false,
            loaded_font_family: font_family,
            selection_start: None,
            selection_end: None,
            is_selecting: false,
        };

        if let Ok(sess) = Session::new_local(120, 36) {
            app.sessions.push(sess);
        }

        app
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

    fn apply_ui_visuals(&self, ctx: &egui::Context) {
        let palette = get_theme_palette(self.profile_store.theme);
        let mut visuals = egui::Visuals::dark();

        visuals.panel_fill = palette.ui_panel_bg;
        visuals.window_fill = palette.ui_bar_bg;
        visuals.extreme_bg_color = palette.bg;
        visuals.faint_bg_color = Color32::from_rgb(24, 27, 34);

        visuals.widgets.noninteractive.bg_fill = palette.ui_panel_bg;
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, Color32::from_rgb(241, 245, 249));
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(26, 29, 38);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, Color32::from_rgb(226, 232, 240));
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(42, 48, 62);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
        visuals.widgets.active.bg_fill = Color32::from_rgb(59, 130, 246);
        visuals.widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
        visuals.selection.bg_fill = Color32::from_rgb(37, 99, 235);
        visuals.selection.stroke = Stroke::new(1.0, Color32::from_rgb(96, 165, 250));
        visuals.window_stroke = Stroke::new(1.0, Color32::from_rgb(45, 52, 68));

        ctx.set_visuals(visuals);
    }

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

            if input.key_pressed(Key::E) {
                self.show_quick_connect = true;
                self.quick_connect_just_opened = true;
                self.quick_connect_username = self.profile_store.default_username.clone();
            }

            if input.key_pressed(Key::W) && !self.sessions.is_empty() {
                self.close_current_tab();
            }

            if input.key_pressed(Key::C) {
                self.copy_selection_to_clipboard();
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
    }

    fn open_local_tab(&mut self) {
        if let Ok(mut s) = Session::new_local(120, 36) {
            s.title = "local".to_string();
            self.sessions.push(s);
            self.active_tab_index = self.sessions.len().saturating_sub(1);
            self.clear_selection();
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
    }

    fn clear_selection(&mut self) {
        self.selection_start = None;
        self.selection_end = None;
        self.is_selecting = false;
    }

    fn copy_selection_to_clipboard(&self) {
        if let (Some(start), Some(end)) = (self.selection_start, self.selection_end) {
            if let Some(session) = self.sessions.get(self.active_tab_index) {
                let text = session.terminal.get_selected_text(start, end);
                if !text.is_empty() {
                    if let Ok(mut cb) = arboard::Clipboard::new() {
                        let _ = cb.set_text(text);
                    }
                }
            }
        }
    }

    fn connect_with_profile(&mut self, mut profile: Profile) {
        if !self.quick_connect_password.is_empty() {
            profile.session_password = Some(self.quick_connect_password.clone());
        }
        if let Ok(s) = Session::new_ssh(profile, 120, 36) {
            self.sessions.push(s);
            self.active_tab_index = self.sessions.len().saturating_sub(1);
            self.clear_selection();
        }
        self.show_quick_connect = false;
        self.quick_connect_query.clear();
        self.quick_connect_password.clear();
        self.suppress_terminal_input_frames = 3;
    }

    fn connect_to_host(&mut self, host_input: &str, is_cisco: bool) {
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
}

impl eframe::App for SshApp {
    fn on_exit(&mut self) {
        let _ = self.profile_store.save();
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.apply_ui_visuals(ctx);
        if (ctx.pixels_per_point() - self.profile_store.ui_scale).abs() > 0.01 {
            ctx.set_pixels_per_point(self.profile_store.ui_scale);
        }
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
        let modal_open = self.show_quick_connect
            || self.show_settings_modal
            || self.editing_profile.is_some()
            || self.renaming_tab_index.is_some();

        // Блокируем фокус-навигацию egui по кнопкам стрелками/Tab, когда открыт терминал!
        if !modal_open && !self.sessions.is_empty() {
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
                    // --- ЛЕВАЯ ЧАСТЬ: Вкладки (только цифра + имя, двойной клик для переименования) ---
                    let mut tab_to_close: Option<usize> = None;
                    for i in 0..self.sessions.len() {
                        let is_active = i == self.active_tab_index;

                        if self.renaming_tab_index == Some(i) {
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut self.renaming_tab_buf)
                                    .desired_width(110.0),
                            );
                            if self.renaming_just_started {
                                resp.request_focus();
                                self.renaming_just_started = false;
                            }
                            let enter = ui.input(|inp| inp.key_pressed(Key::Enter));
                            let esc = ui.input(|inp| inp.key_pressed(Key::Escape));
                            if enter || resp.lost_focus() {
                                let new_name = self.renaming_tab_buf.trim().to_string();
                                if !new_name.is_empty() {
                                    self.sessions[i].title = new_name;
                                }
                                self.renaming_tab_index = None;
                                self.suppress_terminal_input_frames = 2;
                            } else if esc {
                                self.renaming_tab_index = None;
                                self.suppress_terminal_input_frames = 2;
                            }
                        } else {
                            let label_text = format!("{}  {}", i + 1, self.sessions[i].title);
                            let rich = if is_active {
                                RichText::new(label_text).color(Color32::WHITE).strong()
                            } else {
                                RichText::new(label_text).color(Color32::from_rgb(155, 165, 180))
                            };

                            let tab_resp = ui.selectable_label(is_active, rich);
                            if tab_resp.clicked() {
                                self.active_tab_index = i;
                                self.clear_selection();
                            }
                            if tab_resp.double_clicked() {
                                self.renaming_tab_index = Some(i);
                                self.renaming_tab_buf = self.sessions[i].title.clone();
                                self.renaming_just_started = true;
                            }

                            if is_active && ui.small_button("×").clicked() {
                                tab_to_close = Some(i);
                            }
                        }
                    }

                    if let Some(idx) = tab_to_close {
                        self.active_tab_index = idx;
                        self.close_current_tab();
                    }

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
                                if ui.button(btn).clicked() {
                                    sess.sftp_open = !sess.sftp_open;
                                    if sess.sftp_open {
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
                            self.show_quick_connect = true;
                            self.quick_connect_just_opened = true;
                            self.quick_connect_username = self.profile_store.default_username.clone();
                        }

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
                    if self.quick_connect_just_opened {
                        host_edit.request_focus();
                        self.quick_connect_just_opened = false;
                    }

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

                    let query = self.quick_connect_query.trim().to_lowercase();
                    let matches: Vec<Profile> = self
                        .profile_store
                        .profiles
                        .iter()
                        .filter(|p| {
                            p.name.to_lowercase().contains(&query)
                                || p.host.to_lowercase().contains(&query)
                        })
                        .cloned()
                        .collect();

                    let mut connect_profile: Option<Profile> = None;
                    let mut edit_profile: Option<Profile> = None;

                    if !matches.is_empty() && !query.is_empty() {
                        ui.separator();
                        ui.label(
                            RichText::new("Найдено в профилях (Enter — вход, Cmd+Enter — ред.):")
                                .italics(),
                        );
                        for p in matches.iter().take(4) {
                            ui.horizontal(|ui| {
                                if ui
                                    .button(format!("🔌 {} ({}@{}:{})", p.name, p.username, p.host, p.port))
                                    .clicked()
                                {
                                    connect_profile = Some(p.clone());
                                }
                                if ui.button("✏ Ред.").clicked() {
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
                    let (enter_pressed, cmd_enter, esc_pressed) = ui.input(|i| {
                        let cmd = i.modifiers.mac_cmd || i.modifiers.command || i.modifiers.ctrl;
                        (
                            i.key_pressed(Key::Enter) && !cmd,
                            i.key_pressed(Key::Enter) && cmd,
                            i.key_pressed(Key::Escape),
                        )
                    });

                    ui.horizontal(|ui| {
                        if cmd_enter {
                            if let Some(p) = self.profile_store.find_first_matching(&self.quick_connect_query) {
                                self.show_quick_connect = false;
                                self.open_profile_editor(p);
                            }
                        }

                        if (ui.button(RichText::new("Подключиться (Enter)").strong()).clicked() || enter_pressed)
                            && !self.quick_connect_query.is_empty()
                        {
                            let host = self.quick_connect_query.clone();
                            let is_cisco = self.quick_connect_cisco;
                            self.connect_to_host(&host, is_cisco);
                        }

                        if ui.button("Отмена (Esc)").clicked() || esc_pressed {
                            self.show_quick_connect = false;
                            self.suppress_terminal_input_frames = 2;
                        }
                    });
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
                                        ui.label("Масштаб интерфейса:");
                                        ui.horizontal(|ui| {
                                            if ui
                                                .add(
                                                    egui::Slider::new(
                                                        &mut self.profile_store.ui_scale,
                                                        0.85..=2.0,
                                                    )
                                                    .step_by(0.05),
                                                )
                                                .changed()
                                            {
                                                let _ = self.profile_store.save();
                                            }
                                            if ui.button("Сброс").clicked() {
                                                self.profile_store.ui_scale = 1.15;
                                                let _ = self.profile_store.save();
                                            }
                                        });
                                        ui.end_row();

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
                                    });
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

                    ui.checkbox(&mut prof.cisco_mode, "🛡 Режим Cisco ASA / Hardware (VT100)");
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

        // Обработка Drag & Drop файлов из Finder прямо в окно SSH-сессии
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
                    for df in dropped_files {
                        if let Some(path) = df.path {
                            if let Some(fname) = path.file_name().and_then(|n| n.to_str()) {
                                let remote = if cwd.ends_with('/') {
                                    format!("{}{}", cwd, fname)
                                } else {
                                    format!("{}/{}", cwd, fname)
                                };
                                session.request_sftp_upload(path, remote);
                            }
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

        if let Some(session) = self.sessions.get_mut(self.active_tab_index) {
            // Боковая SFTP-панель
            if session.sftp_open {
                let mut navigate_to: Option<String> = None;
                let mut download_file: Option<(String, String)> = None;
                let mut trigger_upload_picker = false;

                egui::SidePanel::right("session_sftp_drawer")
                    .resizable(true)
                    .default_width(350.0)
                    .show(ctx, |ui| {
                        let (cwd, files, loading, status) = {
                            let st = session.sftp_state.lock().unwrap();
                            (st.cwd.clone(), st.files.clone(), st.loading, st.status.clone())
                        };

                        ui.horizontal(|ui| {
                            ui.heading("📁 SFTP Файлы");
                            if loading {
                                ui.spinner();
                            }
                        });
                        ui.label(RichText::new(&cwd).monospace().small());
                        if let Some(st_msg) = status {
                            ui.label(RichText::new(st_msg).small().color(Color32::from_rgb(250, 204, 21)));
                        }

                        ui.horizontal(|ui| {
                            if ui.button("⬆ Вверх").clicked() {
                                let parent = std::path::Path::new(&cwd)
                                    .parent()
                                    .map(|p| p.to_string_lossy().to_string())
                                    .unwrap_or_else(|| "/".to_string());
                                navigate_to = Some(parent);
                            }
                            if ui.button("🔄 Обновить").clicked() {
                                navigate_to = Some(cwd.clone());
                            }
                            if ui.button(RichText::new("⬆ Загрузить (Finder)").color(Color32::from_rgb(74, 222, 128))).clicked() {
                                trigger_upload_picker = true;
                            }
                        });

                        ui.label(RichText::new("Можно также перетащить файлы из Finder прямо в окно").weak().small());
                        ui.separator();

                        egui::ScrollArea::vertical().show(ui, |ui| {
                            for f in &files {
                                if f.name == "." || f.name == ".." {
                                    continue;
                                }
                                ui.horizontal(|ui| {
                                    if f.is_dir {
                                        if ui.button(format!("📁 {}", f.name)).clicked() {
                                            let next = if cwd.ends_with('/') {
                                                format!("{}{}", cwd, f.name)
                                            } else {
                                                format!("{}/{}", cwd, f.name)
                                            };
                                            navigate_to = Some(next);
                                        }
                                    } else {
                                        ui.label(format!("📄 {} ({} B)", f.name, f.size));
                                        if ui.small_button("⬇").on_hover_text("Скачать с сервера").clicked() {
                                            let remote = if cwd.ends_with('/') {
                                                format!("{}{}", cwd, f.name)
                                            } else {
                                                format!("{}/{}", cwd, f.name)
                                            };
                                            download_file = Some((remote, f.name.clone()));
                                        }
                                    }
                                });
                            }
                        });

                        if trigger_upload_picker {
                            if let Some(paths) = rfd::FileDialog::new().pick_files() {
                                for path in paths {
                                    if let Some(fname) = path.file_name().and_then(|n| n.to_str()) {
                                        let remote = if cwd.ends_with('/') {
                                            format!("{}{}", cwd, fname)
                                        } else {
                                            format!("{}/{}", cwd, fname)
                                        };
                                        session.request_sftp_upload(path, remote);
                                    }
                                }
                            }
                        }
                    });

                if let Some(path) = navigate_to {
                    session.request_sftp_list(&path);
                }
                if let Some((remote, name)) = download_file {
                    if let Some(dest) = rfd::FileDialog::new().set_file_name(&name).save_file() {
                        session.request_sftp_download(&remote, dest);
                    }
                }
            }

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

                let app_cursor = session
                    .terminal
                    .parser
                    .lock()
                    .map(|p| p.screen().application_cursor())
                    .unwrap_or(false);

                if !modal_open && !suppress_input {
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

                    for r in 0..rows as usize {
                        let y = rect.min.y + (r as f32) * line_h;
                        for c in 0..cols as usize {
                            let x = rect.min.x + (c as f32) * char_w;
                            // Перекрытие на 0.5px и округление убирает субпиксельную сетку в mc!
                            let bg_rect = Rect::from_min_max(
                                Pos2::new(x.floor(), y.floor()),
                                Pos2::new((x + char_w).ceil() + 0.5, (y + line_h).ceil() + 0.5),
                            );
                            let cell_rect =
                                Rect::from_min_size(Pos2::new(x, y), Vec2::new(char_w, line_h));

                            if let Some(cell) = screen.cell(r as u16, c as u16) {
                                let mut fg = vt_color_to_egui(cell.fgcolor(), true, cell.bold(), &palette);
                                let mut bg = vt_color_to_egui(cell.bgcolor(), false, false, &palette);

                                if cell.inverse() {
                                    std::mem::swap(&mut fg, &mut bg);
                                }

                                let is_cursor =
                                    !hide_cursor && r == cur_row as usize && c == cur_col as usize;
                                let is_selected = if let Some((s, e)) = sel_range {
                                    (r, c) >= s && (r, c) <= e
                                } else {
                                    false
                                };

                                if is_cursor {
                                    painter.rect_filled(cell_rect, 1.0, palette.cursor);
                                    fg = palette.bg;
                                } else if is_selected {
                                    painter.rect_filled(bg_rect, 0.0, palette.selection);
                                } else if bg != palette.bg {
                                    painter.rect_filled(bg_rect, 0.0, bg);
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

fn key_to_ctrl_byte(key: Key) -> Option<u8> {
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
