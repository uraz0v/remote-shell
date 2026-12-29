// === START: [2026-12-19] Выдвижная панель управления SSH-пробросами портов (Вариант В: карточки + редактируемые пресеты + CLI) ===
use super::SshApp;
use crate::port_forward::{parse_cli_port_forward, SessionTunnels, TunnelRuleStatus};
use crate::profile::{default_port_forward_presets, PortForwardKind, PortForwardRule};
use crate::session::SessionKind;
use crate::terminal::ThemePalette;
use eframe::egui::{self, Color32, RichText, Vec2};

#[derive(Default)]
pub struct PortForwardPanelState {
    pub kind: PortForwardKind,
    pub label: String,
    pub bind_addr: String,
    pub bind_port: String,
    pub target_host: String,
    pub target_port: String,
    pub auto_start: bool,
    pub cli_input: String,
    pub cli_error: Option<String>,
    pub manage_presets_mode: bool,
    pub editing_preset_idx: Option<usize>,
    pub editing_rule_id: Option<String>,
}

impl PortForwardPanelState {
    pub fn ensure_defaults(&mut self) {
        if self.bind_addr.is_empty() {
            self.bind_addr = "127.0.0.1".to_string();
        }
        if self.bind_port.is_empty() {
            self.bind_port = "8080".to_string();
        }
        if self.target_host.is_empty() {
            self.target_host = "127.0.0.1".to_string();
        }
        if self.target_port.is_empty() {
            self.target_port = "80".to_string();
        }
    }

    fn load_from_rule(&mut self, rule: &PortForwardRule) {
        self.kind = rule.kind;
        self.label = rule.label.clone();
        self.bind_addr = if rule.bind_addr.trim().is_empty() {
            "127.0.0.1".to_string()
        } else {
            rule.bind_addr.clone()
        };
        self.bind_port = rule.bind_port.to_string();
        self.target_host = if rule.target_host.trim().is_empty() {
            "127.0.0.1".to_string()
        } else {
            rule.target_host.clone()
        };
        self.target_port = if rule.kind == PortForwardKind::Dynamic {
            rule.bind_port.to_string()
        } else {
            rule.target_port.to_string()
        };
        self.auto_start = rule.auto_start;
        self.cli_error = None;
    }

    fn build_rule(&self, keep_id: Option<&str>) -> Result<PortForwardRule, String> {
        let bp = self
            .bind_port
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|&p| p > 0)
            .ok_or_else(|| "Укажите корректный локальный порт 1..=65535".to_string())?;
        let tp = if self.kind == PortForwardKind::Dynamic {
            0
        } else {
            self.target_port
                .trim()
                .parse::<u16>()
                .ok()
                .filter(|&p| p > 0)
                .ok_or_else(|| "Укажите корректный целевой порт 1..=65535".to_string())?
        };
        let bind_addr = {
            let s = self.bind_addr.trim();
            if s.is_empty() { "127.0.0.1" } else { s }.to_string()
        };
        let target_host = {
            let s = self.target_host.trim();
            if s.is_empty() { "127.0.0.1" } else { s }.to_string()
        };
        let mut rule = PortForwardRule {
            label: self.label.trim().to_string(),
            kind: self.kind,
            bind_addr,
            bind_port: bp,
            target_host,
            target_port: tp,
            auto_start: self.auto_start,
            ..Default::default()
        };
        if let Some(id) = keep_id {
            rule.id = id.to_string();
        }
        Ok(rule)
    }
}

impl SshApp {
    pub(super) fn render_port_forward_panel(&mut self, ui: &mut egui::Ui, palette: &ThemePalette) {
        self.port_forward_ui.ensure_defaults();
        let ctx = ui.ctx().clone();
        let screen_w = ctx.content_rect().width();

        let mut presets = self.profile_store.port_forward_presets.clone();
        if presets.is_empty() {
            presets = default_port_forward_presets();
        }

        let Some(tab) = self.tabs.get_mut(self.active_tab_index) else {
            return;
        };
        let Some(session) = tab.active_session_mut() else {
            return;
        };
        if !session.is_ssh() || !session.tunnels_open {
            return;
        }

        let SessionKind::Ssh { profile, .. } = &mut session.kind else {
            return;
        };
        if session.tunnels.is_none() {
            session.tunnels = Some(SessionTunnels::new((**profile).clone()));
        }

        let is_narrow_screen = screen_w < 620.0;
        let (min_w, default_w, max_w) = if is_narrow_screen {
            let mw = (screen_w - 12.0).clamp(230.0, 400.0);
            let minw = 230.0_f32.min(mw);
            let defw = (screen_w * 0.92).clamp(minw, mw);
            (minw, defw, mw)
        } else {
            let mw = (screen_w * 0.48).clamp(340.0, 460.0);
            (300.0_f32.min(mw), 372.0_f32.min(mw), mw)
        };

        let mut close_panel = false;
        let mut sync_profile_to_store: Option<crate::profile::Profile> = None;
        let mut presets_dirty = false;

        egui::Panel::right("session_port_forwards_drawer_v2")
            .resizable(!is_narrow_screen)
            .default_size(default_w)
            .min_size(min_w)
            .max_size(max_w)
            .frame(
                egui::Frame::NONE
                    .fill(palette.ui_bar_bg)
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(32, 36, 46))),
            )
            .show(ui, |ui| {
                let panel_inner_w = ui.available_width().max(200.0);
                ui.set_max_width(panel_inner_w);

                // Шапка панели (строго выровнена по вертикальному центру)
                ui.allocate_ui_with_layout(
                    Vec2::new(panel_inner_w, 26.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        let (icon_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
                        super::ui_kit::paint_icon(
                            ui.painter(),
                            icon_rect,
                            super::ui_kit::UiIcon::PortForward,
                            Color32::from_rgb(96, 165, 250),
                        );
                        ui.label(
                            RichText::new("SSH-пробросы портов")
                                .strong()
                                .color(Color32::from_rgb(226, 232, 240)),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if super::ui_kit::toolbar_icon_button(
                                ui,
                                super::ui_kit::UiIcon::Close,
                                Vec2::splat(24.0),
                                false,
                                "Закрыть панель",
                            )
                            .clicked()
                            {
                                close_panel = true;
                            }
                        });
                    },
                );
                ui.separator();

                // Переключатель типа проброса
                ui.horizontal_wrapped(|ui| {
                    for kind in [
                        PortForwardKind::Local,
                        PortForwardKind::Remote,
                        PortForwardKind::Dynamic,
                    ] {
                        if ui
                            .selectable_label(self.port_forward_ui.kind == kind, kind.label())
                            .clicked()
                        {
                            self.port_forward_ui.kind = kind;
                        }
                    }
                });

                // Редактируемые пресеты
                let mut remove_preset_idx: Option<usize> = None;
                let mut quick_add_preset: Option<PortForwardRule> = None;
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Пресеты:").small().weak());
                    if ui
                        .selectable_label(self.port_forward_ui.manage_presets_mode, "✏")
                        .on_hover_text("Режим редактирования пресетов")
                        .clicked()
                    {
                        self.port_forward_ui.manage_presets_mode =
                            !self.port_forward_ui.manage_presets_mode;
                        if !self.port_forward_ui.manage_presets_mode {
                            self.port_forward_ui.editing_preset_idx = None;
                        }
                    }
                    for (p_idx, preset) in presets.iter().enumerate() {
                        let title = if preset.label.trim().is_empty() {
                            preset.summary()
                        } else {
                            preset.label.clone()
                        };
                        let is_editing = self.port_forward_ui.editing_preset_idx == Some(p_idx);
                        let resp = ui.selectable_label(is_editing, &title);
                        if resp.clicked() {
                            self.port_forward_ui.load_from_rule(preset);
                            self.port_forward_ui.editing_rule_id = None;
                            if self.port_forward_ui.manage_presets_mode {
                                self.port_forward_ui.editing_preset_idx = Some(p_idx);
                            }
                        }
                        resp.context_menu(|ui| {
                            if ui.button("✏ Изменить пресет").clicked() {
                                self.port_forward_ui.load_from_rule(preset);
                                self.port_forward_ui.editing_preset_idx = Some(p_idx);
                                self.port_forward_ui.editing_rule_id = None;
                                self.port_forward_ui.manage_presets_mode = true;
                                ui.close();
                            }
                            if ui.button("▶ Добавить в профиль и запустить").clicked() {
                                quick_add_preset = Some(preset.clone());
                                ui.close();
                            }
                            if ui.button("× Удалить пресет").clicked() {
                                remove_preset_idx = Some(p_idx);
                                ui.close();
                            }
                        });
                    }
                });

                if let Some(mut rule) = quick_add_preset {
                    rule.id = format!(
                        "pf-{}",
                        chrono::Local::now().timestamp_nanos_opt().unwrap_or(0)
                    );
                    if let Some(t) = &session.tunnels {
                        t.start_rule(rule.clone());
                    }
                    profile.port_forwards.push(rule);
                    sync_profile_to_store = Some((**profile).clone());
                }
                if let Some(idx) = remove_preset_idx {
                    if idx < presets.len() {
                        presets.remove(idx);
                        presets_dirty = true;
                        if self.port_forward_ui.editing_preset_idx == Some(idx) {
                            self.port_forward_ui.editing_preset_idx = None;
                        }
                    }
                }

                if self.port_forward_ui.manage_presets_mode {
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .small_button("+ Из формы в пресеты")
                            .on_hover_text("Сохранить текущие поля формы как новый пресет")
                            .clicked()
                        {
                            match self.port_forward_ui.build_rule(None) {
                                Ok(mut rule) => {
                                    if rule.label.is_empty() {
                                        rule.label = format!(
                                            "{} :{}",
                                            rule.kind.short_flag(),
                                            rule.bind_port
                                        );
                                    }
                                    presets.push(rule);
                                    presets_dirty = true;
                                    self.port_forward_ui.cli_error = None;
                                }
                                Err(e) => {
                                    self.port_forward_ui.cli_error = Some(e);
                                }
                            }
                        }
                        if let Some(idx) = self.port_forward_ui.editing_preset_idx {
                            if idx < presets.len() && ui.small_button("× Удалить выбр.").clicked() {
                                presets.remove(idx);
                                presets_dirty = true;
                                self.port_forward_ui.editing_preset_idx = None;
                            }
                        }
                        if ui
                            .small_button("↺ Сброс")
                            .on_hover_text("Восстановить стандартные пресеты")
                            .clicked()
                        {
                            presets = default_port_forward_presets();
                            presets_dirty = true;
                            self.port_forward_ui.editing_preset_idx = None;
                        }
                    });
                }

                // Компактная сбалансированная форма (единая ширина, без переполнения)
                let form_w = panel_inner_w.min(340.0);
                let lbl_w = 42.0;
                let pad_x = ui.spacing().button_padding.x * 2.0 + 2.0;

                ui.add_space(2.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(form_w, 26.0),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        let parse_clicked = ui.button("Разобрать").clicked();
                        let cli_w = (ui.available_width() - pad_x).max(40.0);
                        let ed = ui.add(
                            egui::TextEdit::singleline(&mut self.port_forward_ui.cli_input)
                                .clip_text(true)
                                .desired_width(cli_w)
                                .hint_text("-L 8080:localhost:80 / -D 1080"),
                        );
                        let enter = ed.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if parse_clicked || enter {
                            match parse_cli_port_forward(&self.port_forward_ui.cli_input) {
                                Ok(parsed) => {
                                    self.port_forward_ui.kind = parsed.kind;
                                    self.port_forward_ui.bind_addr = parsed.bind_addr;
                                    self.port_forward_ui.bind_port = parsed.bind_port.to_string();
                                    self.port_forward_ui.target_host = parsed.target_host;
                                    self.port_forward_ui.target_port = parsed.target_port.to_string();
                                    self.port_forward_ui.cli_error = None;
                                }
                                Err(e) => {
                                    self.port_forward_ui.cli_error = Some(e);
                                }
                            }
                        }
                    },
                );
                if let Some(err) = &self.port_forward_ui.cli_error {
                    ui.label(
                        RichText::new(format!("⚠ {err}"))
                            .small()
                            .color(Color32::from_rgb(248, 113, 113)),
                    );
                }

                ui.add_space(2.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(form_w, 24.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.allocate_ui_with_layout(
                            Vec2::new(lbl_w, 22.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.label("Имя:");
                            },
                        );
                        let w = (ui.available_width() - pad_x).max(50.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.port_forward_ui.label)
                                .clip_text(true)
                                .desired_width(w)
                                .hint_text("например: Prod DB"),
                        );
                    },
                );

                ui.allocate_ui_with_layout(
                    Vec2::new(form_w, 24.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.allocate_ui_with_layout(
                            Vec2::new(lbl_w, 22.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.label("Лок.:");
                            },
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.port_forward_ui.bind_port)
                                    .desired_width(52.0),
                            );
                            ui.label(":");
                            let host_w = (ui.available_width() - pad_x).max(54.0);
                            ui.add(
                                egui::TextEdit::singleline(&mut self.port_forward_ui.bind_addr)
                                    .clip_text(true)
                                    .desired_width(host_w),
                            );
                        });
                    },
                );

                if self.port_forward_ui.kind != PortForwardKind::Dynamic {
                    ui.allocate_ui_with_layout(
                        Vec2::new(form_w, 24.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.allocate_ui_with_layout(
                                Vec2::new(lbl_w, 22.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.label("Цель:");
                                },
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.add(
                                    egui::TextEdit::singleline(
                                        &mut self.port_forward_ui.target_port,
                                    )
                                    .desired_width(52.0),
                                );
                                ui.label(":");
                                let host_w = (ui.available_width() - pad_x).max(54.0);
                                ui.add(
                                    egui::TextEdit::singleline(
                                        &mut self.port_forward_ui.target_host,
                                    )
                                    .clip_text(true)
                                    .desired_width(host_w),
                                );
                            });
                        },
                    );
                }

                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut self.port_forward_ui.auto_start, "Автозапуск");
                    if let Some(p_idx) = self.port_forward_ui.editing_preset_idx {
                        if ui.button("✔ Сохранить пресет").clicked() {
                            if let Some(existing_id) = presets.get(p_idx).map(|p| p.id.clone()) {
                                match self.port_forward_ui.build_rule(Some(&existing_id)) {
                                    Ok(updated) => {
                                        presets[p_idx] = updated;
                                        presets_dirty = true;
                                        self.port_forward_ui.editing_preset_idx = None;
                                        self.port_forward_ui.cli_error = None;
                                    }
                                    Err(e) => {
                                        self.port_forward_ui.cli_error = Some(e);
                                    }
                                }
                            }
                        }
                        if ui.button("В профиль").clicked() {
                            match self.port_forward_ui.build_rule(None) {
                                Ok(rule) => {
                                    if let Some(t) = &session.tunnels {
                                        t.start_rule(rule.clone());
                                    }
                                    profile.port_forwards.push(rule);
                                    sync_profile_to_store = Some((**profile).clone());
                                    self.port_forward_ui.cli_error = None;
                                }
                                Err(e) => {
                                    self.port_forward_ui.cli_error = Some(e);
                                }
                            }
                        }
                        if ui.button("Отмена").clicked() {
                            self.port_forward_ui.editing_preset_idx = None;
                        }
                    } else if let Some(rule_id) = self.port_forward_ui.editing_rule_id.clone() {
                        if ui.button("✔ Сохранить правило").clicked() {
                            match self.port_forward_ui.build_rule(Some(&rule_id)) {
                                Ok(updated) => {
                                    if let Some(slot) =
                                        profile.port_forwards.iter_mut().find(|r| r.id == rule_id)
                                    {
                                        *slot = updated.clone();
                                        if let Some(t) = &session.tunnels {
                                            let was_running = matches!(
                                                t.status_of(&rule_id),
                                                TunnelRuleStatus::Active { .. }
                                                    | TunnelRuleStatus::Starting
                                            );
                                            if was_running {
                                                t.stop_rule(&rule_id);
                                            }
                                            if was_running || updated.auto_start {
                                                t.start_rule(updated);
                                            }
                                        }
                                        sync_profile_to_store = Some((**profile).clone());
                                    }
                                    self.port_forward_ui.editing_rule_id = None;
                                    self.port_forward_ui.cli_error = None;
                                }
                                Err(e) => {
                                    self.port_forward_ui.cli_error = Some(e);
                                }
                            }
                        }
                        if ui.button("Отмена").clicked() {
                            self.port_forward_ui.editing_rule_id = None;
                        }
                    } else if ui.button("+ Добавить и запустить").clicked() {
                        match self.port_forward_ui.build_rule(None) {
                            Ok(rule) => {
                                if let Some(t) = &session.tunnels {
                                    t.start_rule(rule.clone());
                                }
                                profile.port_forwards.push(rule);
                                sync_profile_to_store = Some((**profile).clone());
                                self.port_forward_ui.cli_error = None;
                            }
                            Err(e) => {
                                self.port_forward_ui.cli_error = Some(e);
                            }
                        }
                    }
                });

                ui.separator();

                // Карточки правил
                let mut remove_idx: Option<usize> = None;
                let mut changed_profile = false;
                egui::ScrollArea::vertical()
                    .id_salt("port_forwards_cards_scroll")
                    .auto_shrink([false, false])
                    .max_height(ui.available_height().max(80.0))
                    .show(ui, |ui| {
                        for (idx, rule) in profile.port_forwards.iter_mut().enumerate() {
                            let status = session
                                .tunnels
                                .as_ref()
                                .map(|t| t.status_of(&rule.id))
                                .unwrap_or(TunnelRuleStatus::Stopped);

                            egui::Frame::NONE
                                .fill(Color32::from_rgb(20, 24, 33))
                                .corner_radius(6.0)
                                .inner_margin(egui::Margin::same(8))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        let title = if rule.label.is_empty() {
                                            rule.kind.short_flag().to_string()
                                        } else {
                                            format!("[{}] {}", rule.kind.short_flag(), rule.label)
                                        };
                                        ui.label(RichText::new(title).strong().color(Color32::WHITE));
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui
                                                    .small_button("×")
                                                    .on_hover_text("Удалить правило")
                                                    .clicked()
                                                {
                                                    remove_idx = Some(idx);
                                                }
                                                if ui
                                                    .small_button("✏")
                                                    .on_hover_text("Изменить правило")
                                                    .clicked()
                                                {
                                                    self.port_forward_ui.load_from_rule(rule);
                                                    self.port_forward_ui.editing_rule_id =
                                                        Some(rule.id.clone());
                                                    self.port_forward_ui.editing_preset_idx = None;
                                                }
                                                let copy_addr =
                                                    format!("{}:{}", rule.bind_addr, rule.bind_port);
                                                if ui
                                                    .small_button("📋")
                                                    .on_hover_text("Скопировать адрес")
                                                    .clicked()
                                                {
                                                    ctx.copy_text(copy_addr);
                                                }
                                            },
                                        );
                                    });
                                    ui.label(
                                        RichText::new(rule.summary())
                                            .monospace()
                                            .small()
                                            .color(Color32::from_rgb(125, 211, 252)),
                                    );
                                    let (st_text, st_col) = match &status {
                                        TunnelRuleStatus::Stopped => (
                                            "○ Выключен".to_string(),
                                            Color32::from_rgb(148, 163, 184),
                                        ),
                                        TunnelRuleStatus::Starting => (
                                            "⏳ Запуск…".to_string(),
                                            Color32::from_rgb(250, 204, 21),
                                        ),
                                        TunnelRuleStatus::Active {
                                            active_conns,
                                            bytes_transferred,
                                        } => (
                                            format!(
                                                "● Активен • соед: {} • {} KB",
                                                active_conns,
                                                bytes_transferred / 1024
                                            ),
                                            Color32::from_rgb(74, 222, 128),
                                        ),
                                        TunnelRuleStatus::Error(e) => (
                                            format!("⚠ {e}"),
                                            Color32::from_rgb(248, 113, 113),
                                        ),
                                    };
                                    ui.label(RichText::new(st_text).small().color(st_col));
                                    ui.horizontal(|ui| {
                                        let is_running = matches!(
                                            status,
                                            TunnelRuleStatus::Active { .. }
                                                | TunnelRuleStatus::Starting
                                        );
                                        if is_running {
                                            if ui.small_button("Стоп").clicked() {
                                                if let Some(t) = &session.tunnels {
                                                    t.stop_rule(&rule.id);
                                                }
                                            }
                                        } else if ui.small_button("Запустить").clicked() {
                                            if let Some(t) = &session.tunnels {
                                                t.start_rule(rule.clone());
                                            }
                                        }
                                        if ui.checkbox(&mut rule.auto_start, "Авто").changed() {
                                            changed_profile = true;
                                        }
                                    });
                                });
                            ui.add_space(4.0);
                        }
                    });

                if let Some(idx) = remove_idx {
                    let removed = profile.port_forwards.remove(idx);
                    if let Some(t) = &session.tunnels {
                        t.stop_rule(&removed.id);
                    }
                    if self.port_forward_ui.editing_rule_id.as_deref() == Some(removed.id.as_str()) {
                        self.port_forward_ui.editing_rule_id = None;
                    }
                    changed_profile = true;
                }
                if changed_profile {
                    sync_profile_to_store = Some((**profile).clone());
                }
            });

        if close_panel {
            session.tunnels_open = false;
        }
        let mut need_save = false;
        if presets_dirty {
            self.profile_store.port_forward_presets = presets;
            need_save = true;
        }
        if let Some(updated_prof) = sync_profile_to_store {
            if self
                .profile_store
                .profiles
                .iter()
                .any(|p| p.id == updated_prof.id)
            {
                self.profile_store.upsert_profile(updated_prof);
                need_save = true;
            }
        }
        if need_save {
            self.save_synced_config_now();
        }
    }
}
// === END: [2026-12-19] Выдвижная панель управления SSH-пробросами портов (Вариант В: карточки + редактируемые пресеты + CLI) ===
