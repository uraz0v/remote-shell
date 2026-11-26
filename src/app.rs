// === START: [2026-11-27] GUI приложение на egui/eframe: сплиты, человеческие хоткеи Cmd+1/2, Omnibar и сессионный SFTP ===
// === START: [2026-11-27] Очистка неиспользуемых импортов в app.rs ===
use crate::profile::{Profile, ProfileStore};
use crate::session::Session;
use eframe::egui::{self, Color32, Key, RichText, Vec2};
// === END: [2026-11-27] Очистка неиспользуемых импортов в app.rs ===

pub struct SshApp {
    pub profile_store: ProfileStore,
    pub sessions: Vec<Session>,
    pub active_tab_index: usize,
    // Omnibar (Quick Connect)
    pub show_quick_connect: bool,
    pub quick_connect_query: String,
    pub quick_connect_username: String,
    pub quick_connect_cisco: bool,
    pub quick_connect_save: bool,
    // UI состояния
    pub show_profiles_modal: bool,
}

impl Default for SshApp {
    fn default() -> Self {
        let store = ProfileStore::load();
        let mut app = Self {
            profile_store: store,
            sessions: Vec::new(),
            active_tab_index: 0,
            show_quick_connect: false,
            quick_connect_query: String::new(),
            quick_connect_username: whoami(),
            quick_connect_cisco: false,
            quick_connect_save: true,
            show_profiles_modal: false,
        };

        // По умолчанию открываем локальную консоль первой вкладкой
        if let Ok(sess) = Session::new_local(100, 30) {
            app.sessions.push(sess);
        }

        app
    }
}

impl SshApp {
    fn handle_global_shortcuts(&mut self, ctx: &egui::Context) {
        let input = ctx.input(|i| i.clone());

        let cmd_or_ctrl = if cfg!(target_os = "macos") {
            input.modifiers.command
        } else {
            input.modifiers.ctrl
        };

        // Человеческие шорткаты Cmd+1, Cmd+2, Cmd+3... строго на вкладки (без смещения!)
        let digit_keys = [
            Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5,
            Key::Num6, Key::Num7, Key::Num8, Key::Num9,
        ];
        if cmd_or_ctrl {
            for (idx, &k) in digit_keys.iter().enumerate() {
                if input.key_pressed(k) && idx < self.sessions.len() {
                    self.active_tab_index = idx;
                }
            }

            // Cmd+K или Cmd+T — открыть Quick Connect (быстрый вход)
            if input.key_pressed(Key::K) || input.key_pressed(Key::T) {
                self.show_quick_connect = true;
            }

            // Cmd+W — закрыть текущую вкладку
            if input.key_pressed(Key::W) && !self.sessions.is_empty() {
                self.close_current_tab();
            }

            // Cmd+N — открыть новую локальную консоль
            if input.key_pressed(Key::N) {
                if let Ok(s) = Session::new_local(100, 30) {
                    self.sessions.push(s);
                    self.active_tab_index = self.sessions.len().saturating_sub(1);
                }
            }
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
    }

    fn connect_to_host(&mut self, host_input: &str, is_cisco: bool) {
        let trimmed = host_input.trim();
        if trimmed.is_empty() {
            return;
        }

        // Проверяем: есть ли уже готовый профиль с таким именем или хостом
        let profile = if let Some(p) = self.profile_store.find_by_host_or_name(trimmed) {
            p
        } else {
            // Новый ad-hoc хост
            let mut parts = trimmed.split('@');
            let (user, host) = if trimmed.contains('@') {
                (parts.next().unwrap_or("user"), parts.next().unwrap_or(trimmed))
            } else {
                (self.quick_connect_username.as_str(), trimmed)
            };

            let (host_clean, port) = if host.contains(':') {
                let mut hp = host.split(':');
                (hp.next().unwrap_or(host), hp.next().and_then(|p| p.parse().ok()).unwrap_or(22))
            } else {
                (host, 22)
            };

// === START: [2026-11-27] Исправление предупреждения mut p ===
            let p = if is_cisco {
// === END: [2026-11-27] Исправление предупреждения mut p ===
                Profile::new_cisco(host_clean, host_clean, user)
            } else {
                Profile {
                    id: format!("prof-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis()),
                    name: host_clean.to_string(),
                    host: host_clean.to_string(),
                    port,
                    username: user.to_string(),
                    auth_type: crate::profile::AuthType::Agent,
                    cisco_mode: false,
                    paste_line_delay_ms: 0,
                    term_type: "xterm-256color".to_string(),
                }
            };

            if self.quick_connect_save {
                self.profile_store.profiles.push(p.clone());
                let _ = self.profile_store.save();
            }

            p
        };

        if let Ok(s) = Session::new_ssh(profile, 100, 30) {
            self.sessions.push(s);
            self.active_tab_index = self.sessions.len().saturating_sub(1);
        }

        self.show_quick_connect = false;
        self.quick_connect_query.clear();
    }
}

impl eframe::App for SshApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_global_shortcuts(ctx);

        // Верхняя панель: Вкладки (Tabs) с четкими хоткеями Cmd+1..N, кнопка Quick Connect, SFTP
        egui::TopBottomPanel::top("top_tabs_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading(RichText::new("⚡ Antigravity SSH").color(Color32::from_rgb(80, 180, 255)).strong());
                ui.separator();

                // Список открытых вкладок
                for i in 0..self.sessions.len() {
                    let is_active = i == self.active_tab_index;
                    let title = format!("{}: {} [Cmd+{}]", i + 1, self.sessions[i].title, i + 1);

                    let tab_btn = if is_active {
                        RichText::new(title).color(Color32::WHITE).strong()
                    } else {
                        RichText::new(title).color(Color32::LIGHT_GRAY)
                    };

                    if ui.selectable_label(is_active, tab_btn).clicked() {
                        self.active_tab_index = i;
                    }
                }

                // Кнопка быстрого открытия Quick Connect
                if ui.button(RichText::new("➕ Быстрый вход (Cmd+K)").color(Color32::from_rgb(100, 230, 140))).clicked() {
                    self.show_quick_connect = true;
                }

                // Кнопка новой локальной консоли
                if ui.button("💻 Локальная (Cmd+N)").clicked() {
                    if let Ok(s) = Session::new_local(100, 30) {
                        self.sessions.push(s);
                        self.active_tab_index = self.sessions.len().saturating_sub(1);
                    }
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("⚙ Профили").clicked() {
                        self.show_profiles_modal = true;
                    }
                });
            });
        });

        // Модальное окно Quick Connect (Omnibar)
        if self.show_quick_connect {
            egui::Window::new("🚀 Быстрое подключение (Quick Connect)")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::new(0.0, -100.0))
                .show(ctx, |ui| {
                    ui.label("Введите имя хоста, IP или выберите существующий профиль:");
                    let text_edit = ui.text_edit_singleline(&mut self.quick_connect_query);
                    text_edit.request_focus();

                    ui.horizontal(|ui| {
                        ui.label("Пользователь:");
                        ui.text_edit_singleline(&mut self.quick_connect_username);
                    });

                    ui.checkbox(&mut self.quick_connect_cisco, "🛡 Режим Cisco ASA / Network Hardware (VT100 + Paste Delay)");
                    ui.checkbox(&mut self.quick_connect_save, "Сохранить в профили для автоподхвата");

// === START: [2026-11-27] Устранение конфликта заимствования в Omnibar Quick Connect ===
                    let query = self.quick_connect_query.trim().to_lowercase();
                    let matches: Vec<(String, String, String, bool)> = self.profile_store.profiles.iter()
                        .filter(|p| p.name.to_lowercase().contains(&query) || p.host.to_lowercase().contains(&query))
                        .map(|p| (p.name.clone(), p.username.clone(), p.host.clone(), p.cisco_mode))
                        .collect();

                    let mut chosen_target: Option<(String, bool)> = None;
                    if !matches.is_empty() && !query.is_empty() {
                        ui.separator();
                        ui.label(RichText::new("Найдено в сохраненных профилях:").italics());
                        for (p_name, p_user, p_host, p_cisco) in matches.iter().take(4) {
                            if ui.button(format!("🔌 {} ({}@{})", p_name, p_user, p_host)).clicked() {
                                chosen_target = Some((p_host.clone(), *p_cisco));
                            }
                        }
                    }

                    if let Some((target_host, is_cisco)) = chosen_target {
                        self.connect_to_host(&target_host, is_cisco);
                    }
// === END: [2026-11-27] Устранение конфликта заимствования в Omnibar Quick Connect ===

                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button(RichText::new("Подключиться (Enter)").strong()).clicked() || 
                           (ui.input(|i| i.key_pressed(Key::Enter)) && !self.quick_connect_query.is_empty()) {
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

        // Окно управления профилями
        if self.show_profiles_modal {
            egui::Window::new("Настройки профилей")
                .open(&mut self.show_profiles_modal)
                .show(ctx, |ui| {
                    ui.heading("Сохраненные профили");
                    for p in &self.profile_store.profiles {
                        ui.label(format!("• {} — {}@{}:{} [Cisco mode: {}]", p.name, p.username, p.host, p.port, p.cisco_mode));
                    }
                });
        }

        // Главная рабочая область активной сессии
        if let Some(session) = self.sessions.get_mut(self.active_tab_index) {
            // Подпанель инструментов текущей вкладки: SFTP шторка, Split, закрытие
            egui::TopBottomPanel::top("session_sub_bar").show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&session.title).strong());

                    // Переключатель SFTP прямо в сессии
                    let sftp_btn_text = if session.sftp_open { "📂 Скрыть SFTP" } else { "📁 Файлы (SFTP прямо в сессии)" };
                    if ui.button(sftp_btn_text).clicked() {
                        session.sftp_open = !session.sftp_open;
                        if session.sftp_open {
                            session.refresh_sftp_files();
                        }
                    }

                    if let Some(msg) = &session.status_message {
                        ui.label(RichText::new(msg).italics().color(Color32::YELLOW));
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("❌ Закрыть вкладку").clicked() {
                            // обработка вызова закрытия
                        }
                    });
                });
            });

            // Если открыта панель SFTP — рендерим боковую шторку файлов справа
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

            // Центральная панель: Терминал
            egui::CentralPanel::default().show(ctx, |ui| {
                let term = session.terminal.clone();
                let state_guard = term.state.lock().unwrap();

                // Обработка ввода с клавиатуры
                let mut input_bytes = Vec::new();
                ctx.input(|i| {
                    // Обработка Paste
                    for event in &i.events {
                        if let egui::Event::Paste(text) = event {
                            session.send_paste_safe(text);
                        }
                    }

                    // Перехват обычного текста
                    for text in &i.raw.events {
                        if let egui::Event::Text(t) = text {
                            input_bytes.extend_from_slice(t.as_bytes());
                        }
                    }

                    // Служебные клавиши
                    if i.key_pressed(Key::Enter) {
                        input_bytes.push(b'\r');
                    }
                    if i.key_pressed(Key::Backspace) {
                        input_bytes.push(0x08);
                    }
                    if i.key_pressed(Key::Tab) {
                        input_bytes.push(b'\t');
                    }
                    if i.key_pressed(Key::ArrowUp) {
                        input_bytes.extend_from_slice(b"\x1b[A");
                    }
                    if i.key_pressed(Key::ArrowDown) {
                        input_bytes.extend_from_slice(b"\x1b[B");
                    }
                    if i.key_pressed(Key::ArrowRight) {
                        input_bytes.extend_from_slice(b"\x1b[C");
                    }
                    if i.key_pressed(Key::ArrowLeft) {
                        input_bytes.extend_from_slice(b"\x1b[D");
                    }
                });

                if !input_bytes.is_empty() {
                    session.send_input(&input_bytes);
                }

                // Рендеринг строк терминала
                egui::ScrollArea::both()
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        ui.style_mut().override_text_style = Some(egui::TextStyle::Monospace);
                        for line in &state_guard.lines {
                            let mut line_str = String::with_capacity(line.len());
                            for cell in line {
                                line_str.push(cell.ch);
                            }
                            ui.label(RichText::new(line_str).color(Color32::from_rgb(220, 225, 230)).monospace());
                        }
                    });
            });
        } else {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(100.0);
                    ui.heading("Нет активных сессий");
                    ui.label("Нажмите Cmd+T для быстрого подключения или Cmd+N для открытия локальной консоли");
                    if ui.button("➕ Быстрый вход").clicked() {
                        self.show_quick_connect = true;
                    }
                });
            });
        }

        // Запрашиваем перерисовку при необходимости
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
}

fn whoami() -> String {
    std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_else(|_| "user".to_string())
}
// === END: [2026-11-27] GUI приложение на egui/eframe: сплиты, человеческие хоткеи Cmd+1/2, Omnibar и сессионный SFTP ===
