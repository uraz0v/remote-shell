// === START: [2026-11-27] GUI приложение на egui/eframe с Painter-рендерингом терминала, выделением, Ctrl+C и Termius-палитрой ===
use crate::profile::{resolve_from_ssh_config, whoami, AuthType, Profile, ProfileStore};
use crate::session::Session;
use crate::terminal::{
    vt_color_to_egui, TERM_BG_COLOR, TERM_CURSOR_COLOR, TERM_SELECTION_BG,
};
use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Key, Pos2, Rect, RichText,
    Sense, Stroke, Vec2,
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

    // Настройки и профили
    pub show_profiles_modal: bool,

    // Выделение текста мышью в терминале: (row, col)
    pub selection_start: Option<(usize, usize)>,
    pub selection_end: Option<(usize, usize)>,
    pub is_selecting: bool,
}

impl SshApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self::setup_fonts(&cc.egui_ctx);
        let store = ProfileStore::load();

        let mut app = Self {
            profile_store: store,
            sessions: Vec::new(),
            active_tab_index: 0,
            show_quick_connect: false,
            quick_connect_just_opened: false,
            quick_connect_query: String::new(),
            quick_connect_username: whoami(),
            quick_connect_port: "22".to_string(),
            quick_connect_password: String::new(),
            quick_connect_cisco: false,
            quick_connect_save: true,
            show_profiles_modal: false,
            selection_start: None,
            selection_end: None,
            is_selecting: false,
        };

        if let Ok(sess) = Session::new_local(120, 36) {
            app.sessions.push(sess);
        }

        app
    }

    /// Подключение системного моноширинного шрифта с идеальной кириллицей и псевдографикой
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
                fonts.font_data.insert(
                    "system_mono".to_owned(),
                    FontData::from_owned(bytes).into(),
                );
                if let Some(family) = fonts.families.get_mut(&FontFamily::Monospace) {
                    family.insert(0, "system_mono".to_owned());
                }
                if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
                    // В качестве запасного для спецсимволов и кириллицы
                    family.push("system_mono".to_owned());
                }
                break;
            }
        }
        ctx.set_fonts(fonts);
    }

    fn handle_global_shortcuts(&mut self, ctx: &egui::Context) {
        let input = ctx.input(|i| i.clone());

        let cmd_key = if cfg!(target_os = "macos") {
            input.modifiers.mac_cmd || input.modifiers.command
        } else {
            input.modifiers.ctrl
        };

        if cmd_key {
            // Cmd+1..9 — переключение строго по рабочим вкладкам без сдвигов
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

            // Cmd+T — открыть новую вкладку (локальная консоль)
            if input.key_pressed(Key::T) {
                self.open_local_tab();
            }

            // Cmd+E — открыть окно быстрого подключения (Quick Connect)
            if input.key_pressed(Key::E) {
                self.show_quick_connect = true;
                self.quick_connect_just_opened = true;
            }

            // Cmd+W — закрыть текущую вкладку
            if input.key_pressed(Key::W) && !self.sessions.is_empty() {
                self.close_current_tab();
            }

            // Cmd+C — копировать выделенный текст в буфер обмена
            if input.key_pressed(Key::C) {
                self.copy_selection_to_clipboard();
            }

            // Cmd+Plus / Cmd+Minus — изменение размера шрифта на лету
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

    fn connect_to_host(&mut self, host_input: &str, is_cisco: bool) {
        let trimmed = host_input.trim();
        if trimmed.is_empty() {
            return;
        }

        // 1. Сначала ищем в сохранённых профилях приложения
        let mut profile = if let Some(p) = self.profile_store.find_by_host_or_name(trimmed) {
            p
        } else if let Some(ssh_cfg_prof) = resolve_from_ssh_config(trimmed) {
            // 2. Если нет в профилях — пробуем подтянуть из ~/.ssh/config
            let mut p = ssh_cfg_prof;
            if is_cisco {
                p.cisco_mode = true;
                p.paste_line_delay_ms = 15;
                p.term_type = "vt100".to_string();
            }
            p
        } else {
            // 3. Новый ad-hoc хост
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
                    id: format!(
                        "prof-{}",
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .unwrap()
                            .as_millis()
                    ),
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

        // Если пользователь ввёл пароль или переопределил юзера в окне быстрого подключения
        if !self.quick_connect_password.is_empty() {
            profile.session_password = Some(self.quick_connect_password.clone());
        }

        if self.quick_connect_save && self.profile_store.find_by_host_or_name(&profile.name).is_none() {
            self.profile_store.profiles.push(profile.clone());
            let _ = self.profile_store.save();
        }

        if let Ok(s) = Session::new_ssh(profile, 120, 36) {
            self.sessions.push(s);
            self.active_tab_index = self.sessions.len().saturating_sub(1);
            self.clear_selection();
        }

        self.show_quick_connect = false;
        self.quick_connect_query.clear();
        self.quick_connect_password.clear();
    }
}

impl eframe::App for SshApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_global_shortcuts(ctx);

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
                    ui.set_min_width(380.0);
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
                        ui.add(
                            egui::TextEdit::singleline(&mut self.quick_connect_username)
                                .desired_width(140.0),
                        );
                        ui.label("Порт:");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.quick_connect_port)
                                .desired_width(50.0),
                        );
                    });

                    ui.horizontal(|ui| {
                        ui.label("Пароль (опц.):");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.quick_connect_password)
                                .password(true)
                                .desired_width(220.0)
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
                    let matches: Vec<(String, String, String, bool)> = self
                        .profile_store
                        .profiles
                        .iter()
                        .filter(|p| {
                            p.name.to_lowercase().contains(&query)
                                || p.host.to_lowercase().contains(&query)
                        })
                        .map(|p| (p.name.clone(), p.username.clone(), p.host.clone(), p.cisco_mode))
                        .collect();

                    let mut chosen_target: Option<(String, bool)> = None;
                    if !matches.is_empty() && !query.is_empty() {
                        ui.separator();
                        ui.label(RichText::new("Найдено в профилях:").italics());
                        for (p_name, p_user, p_host, p_cisco) in matches.iter().take(4) {
                            if ui
                                .button(format!("🔌 {} ({}@{})", p_name, p_user, p_host))
                                .clicked()
                            {
                                chosen_target = Some((p_host.clone(), *p_cisco));
                            }
                        }
                    }

                    if let Some((target_host, is_cisco)) = chosen_target {
                        self.connect_to_host(&target_host, is_cisco);
                    }

                    ui.separator();
                    ui.horizontal(|ui| {
                        let enter_pressed =
                            ui.input(|i| i.key_pressed(Key::Enter)) && !self.quick_connect_query.is_empty();
                        if ui.button(RichText::new("Подключиться (Enter)").strong()).clicked()
                            || enter_pressed
                        {
                            let host = self.quick_connect_query.clone();
                            let is_cisco = self.quick_connect_cisco;
                            self.connect_to_host(&host, is_cisco);
                        }

                        if ui.button("Отмена (Esc)").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                            self.show_quick_connect = false;
                        }
                    });
                });
        }

        // Окно профилей
        if self.show_profiles_modal {
            egui::Window::new("Сохраненные профили")
                .open(&mut self.show_profiles_modal)
                .show(ctx, |ui| {
                    for p in &self.profile_store.profiles {
                        ui.label(format!(
                            "• {} — {}@{}:{} [Cisco mode: {}]",
                            p.name, p.username, p.host, p.port, p.cisco_mode
                        ));
                    }
                });
        }

// === START: [2026-11-27] Развязка заимствований selection и session в update ===
        let modal_open = self.show_quick_connect || self.show_profiles_modal;
        let font_size = self.profile_store.font_size;
        let mut sel_start = self.selection_start;
        let mut sel_end = self.selection_end;
        let mut is_selecting = self.is_selecting;

        if let Some(session) = self.sessions.get_mut(self.active_tab_index) {
// === END: [2026-11-27] Развязка заимствований selection и session в update ===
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
                            session.refresh_sftp_files();
                        }
                    }
                    if let Some(msg) = &session.status_message {
                        ui.label(RichText::new(msg).italics().color(Color32::YELLOW));
                    }
                });
            });

            // Боковая SFTP панель внутри текущей сессии
            if session.sftp_open {
                egui::SidePanel::right("session_sftp_drawer")
                    .resizable(true)
                    .default_width(320.0)
                    .show(ctx, |ui| {
                        ui.heading("📁 Передача файлов (SFTP)");
                        ui.label(format!("Путь: {}", session.remote_cwd));
                        if ui.button("🔄 Обновить").clicked() {
                            session.refresh_sftp_files();
                        }
                        ui.separator();
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            for f in &session.remote_files {
                                let icon = if f.is_dir { "📁" } else { "📄" };
                                ui.label(format!("{} {} ({} b)", icon, f.name, f.size));
                            }
                        });
                    });
            }

// === START: [2026-11-27] Использование локальных переменных выделения внутри замыкания ===
            let frame = egui::Frame::none().fill(TERM_BG_COLOR).inner_margin(6.0);

            egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
                let avail = ui.available_size();
                let font_id = FontId::monospace(font_size);

                // Точный расчёт метрик моноширинного шрифта
                let (char_w, line_h) = ui.fonts(|f| {
                    let glyph_w = f.glyph_width(&font_id, 'W');
                    let row_h = f.row_height(&font_id);
                    (glyph_w.max(6.0), (row_h * 1.15).max(12.0))
                });

                let cols = ((avail.x / char_w).floor() as u16).max(20);
                let rows = ((avail.y / line_h).floor() as u16).max(5);

                // Динамически подгоняем PTY / SSH под реальный размер окна!
                session.resize(cols, rows);

                let (rect, response) = ui.allocate_exact_size(avail, Sense::click_and_drag());

                // Обработка выделения мышью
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
// === END: [2026-11-27] Использование локальных переменных выделения внутри замыкания ===

                // Обработка клавиатуры ТОЛЬКО если не открыто модальное окно!
                if !modal_open {
                    let mut input_bytes = Vec::new();
                    ctx.input(|i| {
                        for event in &i.events {
                            match event {
                                egui::Event::Paste(text) => {
                                    session.send_paste_safe(text);
                                }
                                egui::Event::Text(text) => {
                                    // Игнорируем ввод текста, если зажаты Cmd или Ctrl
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
                                    // Поддержка физических комбинаций Control + A..Z (включая Ctrl+C = 0x03!)
                                    if modifiers.ctrl && !modifiers.mac_cmd {
                                        if let Some(ctrl_byte) = key_to_ctrl_byte(*key) {
                                            input_bytes.push(ctrl_byte);
                                            continue;
                                        }
                                    }

                                    // Alt/Option как Meta для mc / zsh
                                    let is_alt = modifiers.alt;

                                    match key {
                                        Key::Enter => input_bytes.push(b'\r'),
                                        Key::Backspace => input_bytes.push(0x7f),
                                        Key::Tab => input_bytes.push(b'\t'),
                                        Key::Escape => input_bytes.push(0x1b),
                                        Key::ArrowUp => input_bytes.extend_from_slice(b"\x1b[A"),
                                        Key::ArrowDown => input_bytes.extend_from_slice(b"\x1b[B"),
                                        Key::ArrowRight => {
                                            if is_alt {
                                                input_bytes.extend_from_slice(b"\x1bf");
                                            } else {
                                                input_bytes.extend_from_slice(b"\x1b[C");
                                            }
                                        }
                                        Key::ArrowLeft => {
                                            if is_alt {
                                                input_bytes.extend_from_slice(b"\x1bb");
                                            } else {
                                                input_bytes.extend_from_slice(b"\x1b[D");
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

// === START: [2026-11-27] Обновление sel_range, Stroke::new и сохранение состояния выделения ===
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

                                // Отрисовка фона ячейки (или подсветки выделения / курсора)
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
// === END: [2026-11-27] Обновление sel_range, Stroke::new и сохранение состояния выделения ===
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

        ctx.request_repaint_after(std::time::Duration::from_millis(33));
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
// === END: [2026-11-27] GUI приложение на egui/eframe с Painter-рендерингом терминала, выделением, Ctrl+C и Termius-палитрой ===
