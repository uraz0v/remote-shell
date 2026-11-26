// === START: [2026-11-27] Обновлённый GUI: память окна, фокус и Application Cursor для mc, редактор профилей по Cmd+Enter, выделение при Tab и асинхронный SFTP ===
use crate::profile::{resolve_from_ssh_config, uuid_simple, AuthType, Profile, ProfileStore};
use crate::session::Session;
use crate::terminal::{
    vt_color_to_egui, TERM_BG_COLOR, TERM_CURSOR_COLOR, TERM_SELECTION_BG,
};
use eframe::egui::{
    self,
    text::{CCursor, CCursorRange},
    Color32, FontData, FontDefinitions, FontFamily, FontId, Key, Pos2, Rect, RichText, Sense,
    Stroke, Vec2,
};

pub struct SshApp {
    pub profile_store: ProfileStore,
    pub sessions: Vec<Session>,
    pub active_tab_index: usize,

    // Quick Connect (Cmd+E)
    pub show_quick_connect: bool,
    pub quick_connect_just_opened: bool,
    pub quick_connect_query: String,
    pub quick_connect_username: String,
    pub quick_connect_port: String,
    pub quick_connect_password: String,
    pub quick_connect_cisco: bool,
    pub quick_connect_save: bool,

    // Профили и редактор профилей
    pub show_profiles_modal: bool,
    pub editing_profile: Option<Profile>,
    pub editing_key_path: String,
    pub editing_port_str: String,
    pub editing_delay_str: String,

    // Защита от утечки Enter/Esc после закрытия модалки
    pub suppress_terminal_input_frames: u8,
    pub checked_monitor_bounds: bool,

    // Выделение текста мышью в терминале: (row, col)
    pub selection_start: Option<(usize, usize)>,
    pub selection_end: Option<(usize, usize)>,
    pub is_selecting: bool,
}

impl SshApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self::setup_fonts(&cc.egui_ctx);
        let store = ProfileStore::load();
        let default_user = store.default_username.clone();

        let mut app = Self {
            profile_store: store,
            sessions: Vec::new(),
            active_tab_index: 0,
            show_quick_connect: false,
            quick_connect_just_opened: false,
            quick_connect_query: String::new(),
            quick_connect_username: default_user,
            quick_connect_port: "22".to_string(),
            quick_connect_password: String::new(),
            quick_connect_cisco: false,
            quick_connect_save: true,
            show_profiles_modal: false,
            editing_profile: None,
            editing_key_path: String::new(),
            editing_port_str: "22".to_string(),
            editing_delay_str: "0".to_string(),
            suppress_terminal_input_frames: 0,
            checked_monitor_bounds: false,
            selection_start: None,
            selection_end: None,
            is_selecting: false,
        };

        if let Ok(sess) = Session::new_local(120, 36) {
            app.sessions.push(sess);
        }

        app
    }

    fn setup_fonts(ctx: &egui::Context) {
        let mut fonts = FontDefinitions::default();
        let font_candidates = [
            "/System/Library/Fonts/Menlo.ttc",
            "/System/Library/Fonts/SFNSMono.ttf",
            "/System/Library/Fonts/Monaco.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
            "C:\\Windows\\Fonts\\consola.ttf",
        ];

        for path in font_candidates {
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

    /// Отслеживание и сохранение позиции/размера окна + защита от невидимой зоны
    fn sync_window_state(&mut self, ctx: &egui::Context) {
        let (outer_rect, inner_rect, maximized, monitor_size) = ctx.input(|i| {
            let vp = i.viewport();
            (vp.outer_rect, vp.inner_rect, vp.maximized.unwrap_or(false), vp.monitor_size)
        });

        // При старте проверяем, не вылезло ли окно за пределы текущего монитора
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

            // Cmd+T — новая вкладка
            if input.key_pressed(Key::T) {
                self.open_local_tab();
            }

            // Cmd+E — быстрое подключение
            if input.key_pressed(Key::E) {
                self.show_quick_connect = true;
                self.quick_connect_just_opened = true;
                self.quick_connect_username = self.profile_store.default_username.clone();
            }

            // Cmd+W — закрыть текущую вкладку
            if input.key_pressed(Key::W) && !self.sessions.is_empty() {
                self.close_current_tab();
            }

            // Cmd+C — копировать выделенный текст
            if input.key_pressed(Key::C) {
                self.copy_selection_to_clipboard();
            }

            // Cmd++ / Cmd+- — шрифт
            if input.key_pressed(Key::Equals) || input.key_pressed(Key::Plus) {
                self.profile_store.font_size = (self.profile_store.font_size + 1.0).min(26.0);
                let _ = self.profile_store.save();
            }
            if input.key_pressed(Key::Minus) {
                self.profile_store.font_size = (self.profile_store.font_size - 1.0).max(10.0);
                let _ = self.profile_store.save();
            }
        }
    }

    fn open_local_tab(&mut self) {
        if let Ok(s) = Session::new_local(120, 36) {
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
// === START: [2026-11-27] Исправление сигнатуры on_exit для wgpu ===
    fn on_exit(&mut self) {
// === END: [2026-11-27] Исправление сигнатуры on_exit для wgpu ===
        let _ = self.profile_store.save();
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.sync_window_state(ctx);
        self.handle_global_shortcuts(ctx);

        if self.suppress_terminal_input_frames > 0 {
            self.suppress_terminal_input_frames -= 1;
        }

        // Верхняя панель вкладок
        egui::TopBottomPanel::top("top_tabs_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading(
                    RichText::new("⚡ Antigravity SSH")
                        .color(Color32::from_rgb(59, 130, 246))
                        .strong(),
                );
                ui.separator();

                let mut tab_to_close: Option<usize> = None;
                for i in 0..self.sessions.len() {
                    let is_active = i == self.active_tab_index;
                    let title = format!("{}: {} [Cmd+{}]", i + 1, self.sessions[i].title, i + 1);
                    let tab_btn = if is_active {
                        RichText::new(title).color(Color32::WHITE).strong()
                    } else {
                        RichText::new(title).color(Color32::from_rgb(160, 170, 185))
                    };

                    if ui.selectable_label(is_active, tab_btn).clicked() {
                        self.active_tab_index = i;
                        self.clear_selection();
                    }
                    if is_active && ui.small_button("×").clicked() {
                        tab_to_close = Some(i);
                    }
                }
                if let Some(idx) = tab_to_close {
                    self.active_tab_index = idx;
                    self.close_current_tab();
                }

                ui.separator();
                if ui.button("➕ Вкладка (Cmd+T)").clicked() {
                    self.open_local_tab();
                }
                if ui
                    .button(
                        RichText::new("🔌 Подключиться (Cmd+E)")
                            .color(Color32::from_rgb(74, 222, 128)),
                    )
                    .clicked()
                {
                    self.show_quick_connect = true;
                    self.quick_connect_just_opened = true;
                    self.quick_connect_username = self.profile_store.default_username.clone();
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("⚙ Профили").clicked() {
                        self.show_profiles_modal = true;
                    }
                    if ui.button("A+").clicked() {
                        self.profile_store.font_size = (self.profile_store.font_size + 1.0).min(26.0);
                        let _ = self.profile_store.save();
                    }
                    ui.label(format!("{:.0}px", self.profile_store.font_size));
                    if ui.button("A-").clicked() {
                        self.profile_store.font_size = (self.profile_store.font_size - 1.0).max(10.0);
                        let _ = self.profile_store.save();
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
                        // При переходе в поле Пользователь по Tab сразу выделяем текст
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

        // Окно управления профилями (закрывается по Esc!)
        if self.show_profiles_modal {
            let esc_pressed = ctx.input(|i| i.key_pressed(Key::Escape));
            if esc_pressed && self.editing_profile.is_none() {
                self.show_profiles_modal = false;
                self.suppress_terminal_input_frames = 2;
            } else {
                let mut open_flag = self.show_profiles_modal;
                let mut connect_prof: Option<Profile> = None;
                let mut edit_prof: Option<Profile> = None;
                let mut delete_id: Option<String> = None;

                egui::Window::new("⚙ Профили и настройки по умолчанию")
                    .open(&mut open_flag)
                    .resizable(true)
                    .default_width(520.0)
                    .show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Пользователь по умолчанию:");
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut self.profile_store.default_username)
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

                        egui::ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
                            for p in &self.profile_store.profiles {
                                ui.horizontal(|ui| {
                                    let mode_badge = if p.cisco_mode { " [Cisco VT100]" } else { "" };
                                    ui.label(format!(
                                        "• {} — {}@{}:{}{}",
                                        p.name, p.username, p.host, p.port, mode_badge
                                    ));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if ui.small_button("🗑").clicked() {
                                            delete_id = Some(p.id.clone());
                                        }
                                        if ui.small_button("✏").clicked() {
                                            edit_prof = Some(p.clone());
                                        }
                                        if ui.small_button("🔌").clicked() {
                                            connect_prof = Some(p.clone());
                                        }
                                    });
                                });
                            }
                        });
                        ui.separator();
                        ui.label(RichText::new("Нажмите Esc чтобы закрыть окно").italics().weak());
                    });

                self.show_profiles_modal = open_flag;
                if let Some(id) = delete_id {
                    self.profile_store.delete_profile(&id);
                }
                if let Some(p) = edit_prof {
                    self.open_profile_editor(p);
                }
                if let Some(p) = connect_prof {
                    self.show_profiles_modal = false;
                    self.connect_with_profile(p);
                }
            }
        }

        // Модальное окно редактирования конкретного профиля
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
                    egui::Grid::new("prof_edit_grid").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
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
                            if ui.selectable_label(matches!(prof.auth_type, AuthType::Agent), "SSH Agent").clicked() {
                                prof.auth_type = AuthType::Agent;
                            }
                            if ui.selectable_label(matches!(prof.auth_type, AuthType::Password), "Пароль").clicked() {
                                prof.auth_type = AuthType::Password;
                            }
                            if ui.selectable_label(matches!(prof.auth_type, AuthType::KeyFile(_)), "Ключ").clicked() {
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

        let modal_open =
            self.show_quick_connect || self.show_profiles_modal || self.editing_profile.is_some();
        let font_size = self.profile_store.font_size;
        let mut sel_start = self.selection_start;
        let mut sel_end = self.selection_end;
        let mut is_selecting = self.is_selecting;
        let suppress_input = self.suppress_terminal_input_frames > 0;

        if let Some(session) = self.sessions.get_mut(self.active_tab_index) {
            // Панель инструментов активной вкладки
            egui::TopBottomPanel::top("session_sub_bar").show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&session.title).strong());
                    let sftp_btn_text = if session.sftp_open {
                        "📂 Скрыть SFTP"
                    } else {
                        "📁 Файлы (SFTP прямо в сессии)"
                    };
                    if ui.button(sftp_btn_text).clicked() {
                        session.sftp_open = !session.sftp_open;
                        if session.sftp_open {
                            session.request_sftp_list("");
                        }
                    }

                    if let Ok(st) = session.sftp_state.lock() {
                        if let Some(msg) = &st.status {
                            ui.label(RichText::new(msg).italics().color(Color32::YELLOW));
                        }
                    }
                });
            });

            // Асинхронная боковая SFTP-панель
            if session.sftp_open {
                let mut navigate_to: Option<String> = None;
                let mut download_file: Option<(String, String)> = None;

                egui::SidePanel::right("session_sftp_drawer")
                    .resizable(true)
                    .default_width(340.0)
                    .show(ctx, |ui| {
                        let (cwd, files, loading) = {
                            let st = session.sftp_state.lock().unwrap();
                            (st.cwd.clone(), st.files.clone(), st.loading)
                        };

                        ui.horizontal(|ui| {
                            ui.heading("📁 SFTP Файлы");
                            if loading {
                                ui.spinner();
                            }
                        });
                        ui.label(RichText::new(&cwd).monospace().small());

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
                        });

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
                                        if ui.small_button("⬇").clicked() {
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
                    });

                if let Some(path) = navigate_to {
                    session.request_sftp_list(&path);
                }
                if let Some((remote, name)) = download_file {
                    let dl_dir = dirs::download_dir().unwrap_or_else(|| std::path::PathBuf::from("."));
                    session.request_sftp_download(&remote, dl_dir.join(name));
                }
            }

            // Центральная область терминала
            let frame = egui::Frame::none().fill(TERM_BG_COLOR).inner_margin(6.0);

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

                let term_id = ui.make_persistent_id("terminal_canvas");
                let rect = ui.available_rect_before_wrap();
                let response = ui.interact(rect, term_id, Sense::click_and_drag());

                // Удерживаем фокус на терминале, чтобы egui не уводил стрелки и Enter на кнопки тулбара!
                if !modal_open {
                    if response.clicked() || !response.has_focus() {
                        response.request_focus();
                    }
                    // Сбрасываем фокус с любых других виджетов, если модалки закрыты
                    ui.memory_mut(|m| m.request_focus(term_id));
                }

                // Выделение мышью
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

                // Читаем флаг Application Cursor (критично для работы стрелок в mc/vim!)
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

                // Отрисовка сетки терминала на Painter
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
                            let cell_rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(char_w, line_h));

                            if let Some(cell) = screen.cell(r as u16, c as u16) {
                                let mut fg = vt_color_to_egui(cell.fgcolor(), true, cell.bold());
                                let mut bg = vt_color_to_egui(cell.bgcolor(), false, false);

                                if cell.inverse() {
                                    std::mem::swap(&mut fg, &mut bg);
                                }

                                let is_cursor = !hide_cursor && r == cur_row as usize && c == cur_col as usize;
                                let is_selected = if let Some((s, e)) = sel_range {
                                    (r, c) >= s && (r, c) <= e
                                } else {
                                    false
                                };

                                if is_cursor {
                                    painter.rect_filled(cell_rect, 1.0, TERM_CURSOR_COLOR);
                                    fg = TERM_BG_COLOR;
                                } else if is_selected {
                                    painter.rect_filled(cell_rect, 0.0, TERM_SELECTION_BG);
                                } else if bg != TERM_BG_COLOR {
                                    painter.rect_filled(cell_rect, 0.0, bg);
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
                .frame(egui::Frame::none().fill(TERM_BG_COLOR))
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
// === END: [2026-11-27] Обновлённый GUI: память окна, фокус и Application Cursor для mc, редактор профилей по Cmd+Enter, выделение при Tab и асинхронный SFTP ===
