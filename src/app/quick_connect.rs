// === START: [2026-11-30] Модуль окна быстрого подключения Quick Connect (выделен из app.rs) ===
use super::hotkeys::escape_pressed;
use super::{KeyPickerTarget, SshApp};
use crate::profile::{resolve_from_ssh_config, uuid_simple, AuthType, Profile, ProtocolKind};
use eframe::egui::{
    self,
    text::{CCursor, CCursorRange},
    Color32, EventFilter, Key, RichText, Vec2,
};

pub(crate) fn split_host_and_port(host_part: &str, default_port: u16) -> (&str, u16) {
    let trimmed = host_part.trim();
    if let Some(rest) = trimmed.strip_prefix('[') {
        if let Some((host, port_str)) = rest.split_once("]:") {
            return (host, port_str.parse().unwrap_or(default_port));
        }
        if let Some(host) = rest.strip_suffix(']') {
            return (host, default_port);
        }
    }
    if trimmed.matches(':').count() == 1 {
        if let Some((host, port_str)) = trimmed.split_once(':') {
            if let Ok(port) = port_str.parse::<u16>() {
                return (host, port);
            }
        }
    }
    (trimmed, default_port)
}

impl SshApp {
    pub(super) fn open_quick_connect(&mut self) {
        self.show_quick_connect = true;
        self.quick_connect_just_opened = true;
        self.quick_connect_query.clear();
        self.quick_connect_password.clear();
        self.quick_connect_key_path.clear();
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
        let (host_clean, port) = split_host_and_port(host_part, default_port);

        if is_rdp {
            let mut p = Profile::new_rdp(host_clean, host_clean, user);
            p.port = port;
            p.rdp_open_external = self.quick_connect_rdp_external;
            p.rdp_credential_id = self.quick_connect_rdp_cred_id.clone();
            p
        } else if is_cisco {
            let mut p = Profile::new_cisco(host_clean, host_clean, user);
            p.port = port;
            p
        } else {
            let key_trimmed = self.quick_connect_key_path.trim();
            let auth_type = if key_trimmed.is_empty() {
                AuthType::Default
            } else {
                AuthType::KeyFile(key_trimmed.to_string())
            };
            Profile {
                id: uuid_simple(),
                name: host_clean.to_string(),
                host: host_clean.to_string(),
                port,
                username: user.to_string(),
                auth_type,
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
            self.save_config_now();
        }

        profile.session_password = if self.quick_connect_password.is_empty() {
            None
        } else {
            Some(self.quick_connect_password.clone())
        };
        if !self.quick_connect_key_path.trim().is_empty() && profile.protocol == ProtocolKind::Ssh {
            profile.auth_type = AuthType::KeyFile(self.quick_connect_key_path.trim().to_string());
        }

        self.connect_with_profile(profile);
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
            self.build_adhoc_profile(trimmed, is_cisco)
        };

        if self.quick_connect_save
            && self.profile_store.find_by_host_or_name(&profile.name).is_none()
        {
            self.profile_store.profiles.push(profile.clone());
            self.save_config_now();
        }

        profile.session_password = if self.quick_connect_password.is_empty() {
            None
        } else {
            Some(self.quick_connect_password.clone())
        };
        if !self.quick_connect_key_path.trim().is_empty() && profile.protocol == ProtocolKind::Ssh {
            profile.auth_type = AuthType::KeyFile(self.quick_connect_key_path.trim().to_string());
        }

        self.connect_with_profile(profile);
    }

    pub(super) fn render_quick_connect_modal(&mut self, ctx: &egui::Context) {
// === START: [2026-12-01] Динамический заголовок окна Quick Connect с текущим модификатором ===
        let qc_hotkey = self
            .profile_store
            .hotkeys
            .quick_connect
            .display_label_for(self.profile_store.hotkeys.primary_modifier);
        egui::Window::new(format!("🚀 Быстрое подключение ({qc_hotkey})"))
// === END: [2026-12-01] Динамический заголовок окна Quick Connect с текущим модификатором ===
            .collapsible(false)
            .resizable(false)
// === START: [2026-12-18] Адаптивная ширина и позиция Quick Connect для узких портретных экранов ===
            .anchor(
                egui::Align2::CENTER_TOP,
                Vec2::new(0.0, self.top_bar_bottom_y.max(36.0) + 12.0),
            )
            .show(ctx, |ui| {
                let win_w = (ctx.content_rect().width() - 24.0).clamp(260.0, 460.0);
                ui.set_width(win_w);
// === END: [2026-12-18] Адаптивная ширина и позиция Quick Connect для узких портретных экранов ===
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

                ui.label("Хост, IP или имя из профиля / ~/.ssh/config:");
                let hint = if self.quick_connect_protocol == ProtocolKind::Rdp {
                    "например: 192.168.1.50 или Administrator@192.168.1.50"
                } else {
                    "например: srv.my или admin@192.168.1.1 (или rdp://хост)"
                };
                let host_edit = ui.add(
                    egui::TextEdit::singleline(&mut self.quick_connect_query)
                        .id(egui::Id::unique("quick_connect_host_input"))
                        .desired_width(f32::INFINITY)
                        .hint_text(hint),
                );
                if self.quick_connect_just_opened {
                    host_edit.request_focus();
                    ui.ctx().request_repaint();
                    #[cfg(target_os = "android")]
                    crate::android_show_soft_keyboard();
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
// === START: [2026-12-01] Выбор/вставка файла SSH-ключа прямо в Quick Connect ===
                    ui.horizontal(|ui| {
                        ui.label("Ключ SSH (опц.):");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.quick_connect_key_path)
                                .desired_width(180.0)
                                .hint_text("по умолчанию из настроек"),
                        );
                        if ui.button("📂").on_hover_text("Выбрать файл ключа").clicked() {
                            self.trigger_key_file_picker(KeyPickerTarget::QuickConnect);
                        }
                        if ui.button("📋").on_hover_text("Вставить текст ключа (PEM)").clicked() {
                            self.open_key_paste_modal(KeyPickerTarget::QuickConnect);
                        }
                    });
// === END: [2026-12-01] Выбор/вставка файла SSH-ключа прямо в Quick Connect ===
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

                let query = self.quick_connect_query.trim().to_lowercase();
                if host_edit.changed() {
                    self.quick_connect_selected_idx = 0;
                }

// === START: [2026-12-18] Иерархический поиск профилей по папкам и имени в Quick Connect ===
                let matches: Vec<Profile> = if query.is_empty() {
                    Vec::new()
                } else {
                    crate::profile::search_profiles_hierarchical(
                        &self.profile_store.profiles,
                        &query,
                    )
                    .into_iter()
                    .map(|(p, _)| p.clone())
                    .collect()
                };
// === END: [2026-12-18] Иерархический поиск профилей по папкам и имени в Quick Connect ===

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
                    egui::ScrollArea::vertical()
                        .id_salt("qc_profiles_scroll")
                        .max_height(300.0)
                        .show(ui, |ui| {
                    for (idx, p) in matches.iter().enumerate() {
                        let is_sel = idx == self.quick_connect_selected_idx;
                        ui.horizontal(|ui| {
                            let proto_tag = if p.protocol == ProtocolKind::Rdp {
                                "🖥 [RDP] "
                            } else {
                                ""
                            };
                            let folder_prefix = if p.folder_path.is_empty() {
                                String::new()
                            } else {
                                format!("📁 {} › ", p.folder_path.replace('/', " › "))
                            };
                            let label = format!(
                                "{} {}{}{} ({}@{}:{})",
                                if is_sel { "▶" } else if p.protocol == ProtocolKind::Rdp { "🖥" } else { "🔌" },
                                proto_tag,
                                folder_prefix,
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
                            let resp = ui.selectable_label(is_sel, rich);
                            if is_sel {
                                resp.scroll_to_me(Some(egui::Align::Center));
                            }
                            if resp.clicked() {
                                connect_profile = Some(p.clone());
                            }
                            if ui.small_button("✏").on_hover_text("Редактировать профиль").clicked() {
                                edit_profile = Some(p.clone());
                            }
                            if ui.small_button("🗑").on_hover_text("Удалить профиль").clicked() {
                                self.confirm_delete_profile = Some((p.id.clone(), p.name.clone()));
                            }
                        });
                    }
                    });
                }

                if let Some(p) = connect_profile {
                    self.connect_with_profile(p);
                } else if let Some(p) = edit_profile {
                    self.show_quick_connect = false;
                    self.open_profile_editor(p);
                }

                let confirm_was_open = self.confirm_delete_profile.is_some();
                if let Some((del_id, del_name)) = self.confirm_delete_profile.clone() {
                    let del_esc = ui.input(escape_pressed);
                    if del_esc {
                        ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
                        #[cfg(target_os = "android")]
                        crate::consume_android_escape_frame();
                        self.confirm_delete_profile = None;
                    } else {
                        egui::Window::new("Подтверждение удаления")
                            .collapsible(false)
                            .resizable(false)
                            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                            .show(ctx, |ui| {
                                ui.label(format!("Удалить профиль «{}»?", del_name));
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    if ui.button("🗑 Удалить").clicked() {
                                        self.profile_store.delete_profile(&del_id);
                                        self.save_synced_config_now();
                                        self.confirm_delete_profile = None;
                                    }
                                    if ui.button("Отмена").clicked() {
                                        self.confirm_delete_profile = None;
                                    }
                                });
                            });
                    }
                }

                ui.separator();
                let key_modal_open = self.key_picker_target.is_some()
                    || self.key_paste_target.is_some()
                    || confirm_was_open;
                let (enter_plain, shift_enter, cmd_enter, esc_pressed) = ui.input(|i| {
                    let eff = super::hotkeys::effective_modifiers(i);
                    let cmd = eff.mac_cmd || eff.command || eff.ctrl;
                    let shift = eff.shift;
                    (
                        i.key_pressed(Key::Enter) && !cmd && !shift && !key_modal_open,
                        i.key_pressed(Key::Enter) && shift && !cmd && !key_modal_open,
                        i.key_pressed(Key::Enter) && cmd && !key_modal_open,
                        escape_pressed(i) && !key_modal_open,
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
                        #[cfg(target_os = "android")]
                        if esc_pressed {
                            crate::consume_android_escape_frame();
                        }
                        self.show_quick_connect = false;
                        self.pending_split = None;
                        self.suppress_terminal_input_frames = 2;
                    }
                });
            });
    }
}
// === END: [2026-11-30] Модуль окна быстрого подключения Quick Connect (выделен из app.rs) ===
