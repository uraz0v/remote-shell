// === START: [2026-12-19] Выдвижная панель управления SSH-пробросами портов (Вариант В: карточки + пресеты + CLI) ===
use super::SshApp;
use crate::port_forward::{parse_cli_port_forward, SessionTunnels, TunnelRuleStatus};
use crate::profile::{PortForwardKind, PortForwardRule};
use crate::session::SessionKind;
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

    fn apply_preset(&mut self, label: &str, kind: PortForwardKind, port: u16) {
        self.kind = kind;
        self.label = label.to_string();
        self.bind_addr = "127.0.0.1".to_string();
        self.bind_port = port.to_string();
        self.target_host = "127.0.0.1".to_string();
        self.target_port = port.to_string();
        self.cli_error = None;
    }
}

impl SshApp {
    pub(super) fn render_port_forward_panel(&mut self, ui: &mut egui::Ui) {
        self.port_forward_ui.ensure_defaults();
        let ctx = ui.ctx().clone();
        let screen_w = ctx.content_rect().width();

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

        let panel_w = if screen_w < 620.0 {
            (screen_w * 0.92).clamp(250.0, 400.0)
        } else {
            390.0
        };

        let mut close_panel = false;
        let mut sync_profile_to_store: Option<crate::profile::Profile> = None;

        egui::Panel::right("session_port_forwards_drawer")
            .resizable(screen_w >= 620.0)
            .default_size(panel_w)
            .min_size(250.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    super::ui_kit::paint_icon(
                        ui.painter(),
                        egui::Rect::from_min_size(
                            ui.cursor().min + Vec2::new(2.0, 2.0),
                            Vec2::splat(14.0),
                        ),
                        super::ui_kit::UiIcon::PortForward,
                        Color32::from_rgb(96, 165, 250),
                    );
                    ui.add_space(18.0);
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
                });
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

                // Быстрые пресеты
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Пресеты:").small().weak());
                    for (lbl, k, p) in [
                        ("SOCKS5 :1080", PortForwardKind::Dynamic, 1080u16),
                        ("Postgres :5432", PortForwardKind::Local, 5432),
                        ("MySQL :3306", PortForwardKind::Local, 3306),
                        ("Redis :6379", PortForwardKind::Local, 6379),
                        ("HTTP :8080", PortForwardKind::Local, 8080),
                        ("RDP :3389", PortForwardKind::Local, 3389),
                    ] {
                        if ui.small_button(lbl).clicked() {
                            self.port_forward_ui.apply_preset(lbl, k, p);
                        }
                    }
                });

                // Быстрая вставка CLI-строки (-L / -R / -D)
                ui.horizontal(|ui| {
                    let cli_w = (ui.available_width() - 82.0).max(90.0);
                    let ed = ui.add(
                        egui::TextEdit::singleline(&mut self.port_forward_ui.cli_input)
                            .desired_width(cli_w)
                            .hint_text("CLI: -L 8080:localhost:80 или -D 1080"),
                    );
                    let enter = ed.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.button("Разобрать").clicked() || enter {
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
                });
                if let Some(err) = &self.port_forward_ui.cli_error {
                    ui.label(
                        RichText::new(format!("⚠ {err}"))
                            .small()
                            .color(Color32::from_rgb(248, 113, 113)),
                    );
                }

                // Поля нового правила
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.label("Имя:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.port_forward_ui.label)
                            .desired_width(ui.available_width().max(80.0))
                            .hint_text("например: Prod DB"),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("Лок.:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.port_forward_ui.bind_addr)
                            .desired_width(96.0),
                    );
                    ui.label(":");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.port_forward_ui.bind_port)
                            .desired_width(56.0),
                    );
                });
                if self.port_forward_ui.kind != PortForwardKind::Dynamic {
                    ui.horizontal(|ui| {
                        ui.label("Цель:");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.port_forward_ui.target_host)
                                .desired_width(96.0),
                        );
                        ui.label(":");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.port_forward_ui.target_port)
                                .desired_width(56.0),
                        );
                    });
                }
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.port_forward_ui.auto_start, "Автозапуск");
                    if ui.button("+ Добавить и запустить").clicked() {
                        if let Ok(bp) = self.port_forward_ui.bind_port.trim().parse::<u16>() {
                            let tp = if self.port_forward_ui.kind == PortForwardKind::Dynamic {
                                0
                            } else {
                                self.port_forward_ui
                                    .target_port
                                    .trim()
                                    .parse::<u16>()
                                    .unwrap_or(80)
                            };
                            if bp > 0
                                && (self.port_forward_ui.kind == PortForwardKind::Dynamic
                                    || tp > 0)
                            {
                                let rule = PortForwardRule {
                                    label: self.port_forward_ui.label.trim().to_string(),
                                    kind: self.port_forward_ui.kind,
                                    bind_addr: self.port_forward_ui.bind_addr.trim().to_string(),
                                    bind_port: bp,
                                    target_host: self
                                        .port_forward_ui
                                        .target_host
                                        .trim()
                                        .to_string(),
                                    target_port: tp,
                                    auto_start: self.port_forward_ui.auto_start,
                                    ..Default::default()
                                };
                                if let Some(t) = &session.tunnels {
                                    t.start_rule(rule.clone());
                                }
                                profile.port_forwards.push(rule);
                                sync_profile_to_store = Some((**profile).clone());
                                self.port_forward_ui.cli_error = None;
                            }
                        } else {
                            self.port_forward_ui.cli_error =
                                Some("Укажите корректный порт 1..=65535".to_string());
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
                    changed_profile = true;
                }
                if changed_profile {
                    sync_profile_to_store = Some((**profile).clone());
                }
            });

        if close_panel {
            session.tunnels_open = false;
        }
        if let Some(updated_prof) = sync_profile_to_store {
            if self
                .profile_store
                .profiles
                .iter()
                .any(|p| p.id == updated_prof.id)
            {
                self.profile_store.upsert_profile(updated_prof);
            }
        }
    }
}
// === END: [2026-12-19] Выдвижная панель управления SSH-пробросами портов (Вариант В: карточки + пресеты + CLI) ===
