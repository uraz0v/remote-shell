// === START: [2026-12-18] Общий UI-кит: векторные иконки, кнопки, скролл Настроек и адресная строка SFTP ===
// === START: [2026-12-19] Правило проверки иконок: перед сдачей новой иконки проверять её наличие и рендер на всех платформах (macOS, Windows, Linux, Android) и проходить тест portable_ui_glyphs_all_exist_in_builtin_fonts ===
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum UiIcon {
    ProfilesSidebar,
    SshTerminal,
    RdpMonitor,
    FolderClosed,
    FolderOpen,
    FolderPlus,
    Plus,
    ExpandAll,
    CollapseAll,
    Close,
    SplitRight,
    SplitDown,
    ArrowUp,
    Refresh,
    ArrowGo,
    Columns,
    MoreVertical,
    PortForward,
    DualPane,
    SideDrawer,
    DragGrip,
// === START: [2026-12-19] Отдельная векторная иконка корневого узла дерева профилей ===
    TreeRoot,
// === END: [2026-12-19] Отдельная векторная иконка корневого узла дерева профилей ===
}

// === START: [2026-12-19] Полный список вариантов UiIcon для автотеста векторного рендера ===
impl UiIcon {
    #[allow(dead_code)]
    pub const ALL: &'static [Self] = &[
        Self::ProfilesSidebar,
        Self::SshTerminal,
        Self::RdpMonitor,
        Self::FolderClosed,
        Self::FolderOpen,
        Self::FolderPlus,
        Self::Plus,
        Self::ExpandAll,
        Self::CollapseAll,
        Self::Close,
        Self::SplitRight,
        Self::SplitDown,
        Self::ArrowUp,
        Self::Refresh,
        Self::ArrowGo,
        Self::Columns,
        Self::MoreVertical,
        Self::PortForward,
        Self::DualPane,
        Self::SideDrawer,
        Self::DragGrip,
        Self::TreeRoot,
    ];
}
// === END: [2026-12-19] Полный список вариантов UiIcon для автотеста векторного рендера ===

pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: UiIcon, color: Color32) {
    let r = Rect::from_center_size(rect.center(), Vec2::splat(rect.width().min(rect.height()).min(13.0)));
    let stroke = Stroke::new(1.35, color);
    let thin = Stroke::new(1.15, color);
    let cx = r.center().x;
    let cy = r.center().y;

    match icon {
        UiIcon::ProfilesSidebar => {
            painter.rect_stroke(r, 1.5, stroke, egui::StrokeKind::Inside);
            let div_x = r.min.x + r.width() * 0.42;
            painter.line_segment([Pos2::new(div_x, r.min.y + 1.0), Pos2::new(div_x, r.max.y - 1.0)], thin);
            let y1 = r.min.y + r.height() * 0.35;
            let y2 = r.min.y + r.height() * 0.65;
            painter.line_segment([Pos2::new(r.min.x + 2.0, y1), Pos2::new(div_x - 1.5, y1)], thin);
            painter.line_segment([Pos2::new(r.min.x + 2.0, y2), Pos2::new(div_x - 1.5, y2)], thin);
        }
        UiIcon::SshTerminal => {
            painter.rect_stroke(r, 1.5, stroke, egui::StrokeKind::Inside);
            // Символ ">_" внутри консоли
            let x0 = r.min.x + 2.5;
            let xm = cx - 0.5;
            painter.line_segment([Pos2::new(x0, cy - 2.5), Pos2::new(xm, cy)], stroke);
            painter.line_segment([Pos2::new(xm, cy), Pos2::new(x0, cy + 2.5)], stroke);
            painter.line_segment(
                [Pos2::new(cx + 1.0, cy + 2.5), Pos2::new(r.max.x - 2.5, cy + 2.5)],
                stroke,
            );
        }
        UiIcon::RdpMonitor => {
            let screen = Rect::from_min_max(r.min, Pos2::new(r.max.x, r.max.y - 3.0));
            painter.rect_stroke(screen, 1.2, stroke, egui::StrokeKind::Inside);
            painter.line_segment([Pos2::new(cx, screen.max.y), Pos2::new(cx, r.max.y)], thin);
            painter.line_segment([Pos2::new(cx - 3.5, r.max.y), Pos2::new(cx + 3.5, r.max.y)], stroke);
        }
        UiIcon::FolderClosed | UiIcon::FolderOpen => {
            let tab = Rect::from_min_max(
                Pos2::new(r.min.x, r.min.y + 1.0),
                Pos2::new(cx + 0.5, r.min.y + 3.5),
            );
            let body = Rect::from_min_max(
                Pos2::new(r.min.x, r.min.y + 3.0),
                Pos2::new(r.max.x, r.max.y - 1.0),
            );
            painter.rect_stroke(tab, 0.8, thin, egui::StrokeKind::Inside);
            painter.rect_stroke(body, 1.2, stroke, egui::StrokeKind::Inside);
            if matches!(icon, UiIcon::FolderOpen) {
                painter.line_segment(
                    [Pos2::new(r.min.x + 2.0, cy + 1.0), Pos2::new(r.max.x - 2.0, cy + 1.0)],
                    thin,
                );
            }
        }
        UiIcon::FolderPlus => {
            let body = Rect::from_min_max(
                Pos2::new(r.min.x, r.min.y + 3.0),
                Pos2::new(r.max.x, r.max.y - 1.0),
            );
            painter.rect_stroke(body, 1.2, stroke, egui::StrokeKind::Inside);
            painter.line_segment(
                [Pos2::new(r.min.x, r.min.y + 1.5), Pos2::new(cx, r.min.y + 1.5)],
                thin,
            );
            let py = body.center().y;
            painter.line_segment([Pos2::new(cx - 2.5, py), Pos2::new(cx + 2.5, py)], stroke);
            painter.line_segment([Pos2::new(cx, py - 2.5), Pos2::new(cx, py + 2.5)], stroke);
        }
        UiIcon::Plus => {
            painter.line_segment([Pos2::new(cx - 4.5, cy), Pos2::new(cx + 4.5, cy)], stroke);
            painter.line_segment([Pos2::new(cx, cy - 4.5), Pos2::new(cx, cy + 4.5)], stroke);
        }
        UiIcon::ExpandAll => {
            painter.rect_stroke(r, 1.5, thin, egui::StrokeKind::Inside);
            painter.line_segment([Pos2::new(cx - 3.0, cy), Pos2::new(cx + 3.0, cy)], stroke);
            painter.line_segment([Pos2::new(cx, cy - 3.0), Pos2::new(cx, cy + 3.0)], stroke);
        }
        UiIcon::CollapseAll => {
            painter.rect_stroke(r, 1.5, thin, egui::StrokeKind::Inside);
            painter.line_segment([Pos2::new(cx - 3.0, cy), Pos2::new(cx + 3.0, cy)], stroke);
        }
        UiIcon::Close => {
            let d = 4.0;
            painter.line_segment([Pos2::new(cx - d, cy - d), Pos2::new(cx + d, cy + d)], stroke);
            painter.line_segment([Pos2::new(cx + d, cy - d), Pos2::new(cx - d, cy + d)], stroke);
        }
        UiIcon::SplitRight => {
            painter.rect_stroke(r, 1.5, stroke, egui::StrokeKind::Inside);
            painter.line_segment([Pos2::new(cx, r.min.y + 1.0), Pos2::new(cx, r.max.y - 1.0)], stroke);
        }
        UiIcon::SplitDown => {
            painter.rect_stroke(r, 1.5, stroke, egui::StrokeKind::Inside);
            painter.line_segment([Pos2::new(r.min.x + 1.0, cy), Pos2::new(r.max.x - 1.0, cy)], stroke);
        }
        UiIcon::ArrowUp => {
            painter.line_segment([Pos2::new(cx, r.max.y - 1.5), Pos2::new(cx, r.min.y + 1.5)], stroke);
            painter.line_segment([Pos2::new(cx - 3.5, r.min.y + 5.0), Pos2::new(cx, r.min.y + 1.5)], stroke);
            painter.line_segment([Pos2::new(cx + 3.5, r.min.y + 5.0), Pos2::new(cx, r.min.y + 1.5)], stroke);
        }
        UiIcon::Refresh => {
            let rr = r.shrink(1.0);
            painter.rect_stroke(rr, rr.width() * 0.45, thin, egui::StrokeKind::Inside);
            painter.line_segment([Pos2::new(rr.max.x - 3.0, rr.min.y), Pos2::new(rr.max.x, rr.min.y + 3.0)], stroke);
        }
        UiIcon::ArrowGo => {
            painter.line_segment([Pos2::new(r.min.x + 1.5, cy), Pos2::new(r.max.x - 1.5, cy)], stroke);
            painter.line_segment([Pos2::new(r.max.x - 5.0, cy - 3.5), Pos2::new(r.max.x - 1.5, cy)], stroke);
            painter.line_segment([Pos2::new(r.max.x - 5.0, cy + 3.5), Pos2::new(r.max.x - 1.5, cy)], stroke);
        }
        UiIcon::Columns => {
            painter.rect_stroke(r, 1.2, thin, egui::StrokeKind::Inside);
            let x1 = r.min.x + r.width() * 0.34;
            let x2 = r.min.x + r.width() * 0.67;
            painter.line_segment([Pos2::new(x1, r.min.y + 1.0), Pos2::new(x1, r.max.y - 1.0)], thin);
            painter.line_segment([Pos2::new(x2, r.min.y + 1.0), Pos2::new(x2, r.max.y - 1.0)], thin);
        }
        UiIcon::MoreVertical => {
            for dy in [-3.6f32, 0.0, 3.6] {
                painter.circle_filled(Pos2::new(cx, cy + dy), 1.35, color);
            }
        }
        UiIcon::PortForward => {
            let y_top = cy - 2.6;
            let y_bot = cy + 2.6;
            painter.line_segment([Pos2::new(r.min.x + 1.5, y_top), Pos2::new(r.max.x - 1.5, y_top)], stroke);
            painter.line_segment([Pos2::new(r.max.x - 4.5, y_top - 2.2), Pos2::new(r.max.x - 1.5, y_top)], thin);
            painter.line_segment([Pos2::new(r.max.x - 4.5, y_top + 2.2), Pos2::new(r.max.x - 1.5, y_top)], thin);
            painter.line_segment([Pos2::new(r.min.x + 1.5, y_bot), Pos2::new(r.max.x - 1.5, y_bot)], stroke);
            painter.line_segment([Pos2::new(r.min.x + 4.5, y_bot - 2.2), Pos2::new(r.min.x + 1.5, y_bot)], thin);
            painter.line_segment([Pos2::new(r.min.x + 4.5, y_bot + 2.2), Pos2::new(r.min.x + 1.5, y_bot)], thin);
        }
        UiIcon::DualPane => {
            painter.rect_stroke(r, 1.3, stroke, egui::StrokeKind::Inside);
            painter.line_segment([Pos2::new(cx, r.min.y + 1.0), Pos2::new(cx, r.max.y - 1.0)], stroke);
        }
        UiIcon::SideDrawer => {
            painter.rect_stroke(r, 1.3, stroke, egui::StrokeKind::Inside);
            let x = r.min.x + r.width() * 0.65;
            painter.line_segment([Pos2::new(x, r.min.y + 1.0), Pos2::new(x, r.max.y - 1.0)], stroke);
        }
        UiIcon::DragGrip => {
            for dx in [-2.2f32, 2.2] {
                for dy in [-3.4f32, 0.0, 3.4] {
                    painter.circle_filled(Pos2::new(cx + dx, cy + dy), 1.0, color);
                }
            }
        }
// === START: [2026-12-19] Векторная иконка корневого узла дерева профилей (UiIcon::TreeRoot) ===
        UiIcon::TreeRoot => {
            let root = Rect::from_center_size(Pos2::new(cx, r.min.y + 2.4), Vec2::new(4.6, 3.2));
            painter.rect_stroke(root, 0.8, stroke, egui::StrokeKind::Inside);
            let branch_y = cy + 0.4;
            painter.line_segment([Pos2::new(cx, root.max.y), Pos2::new(cx, branch_y)], thin);
            painter.line_segment([Pos2::new(cx - 3.8, branch_y), Pos2::new(cx + 3.8, branch_y)], thin);
            let left_child = Rect::from_center_size(Pos2::new(cx - 3.8, r.max.y - 2.2), Vec2::new(3.6, 2.8));
            let right_child = Rect::from_center_size(Pos2::new(cx + 3.8, r.max.y - 2.2), Vec2::new(3.6, 2.8));
            painter.line_segment([Pos2::new(cx - 3.8, branch_y), Pos2::new(cx - 3.8, left_child.min.y)], thin);
            painter.line_segment([Pos2::new(cx + 3.8, branch_y), Pos2::new(cx + 3.8, right_child.min.y)], thin);
            painter.rect_stroke(left_child, 0.7, thin, egui::StrokeKind::Inside);
            painter.rect_stroke(right_child, 0.7, thin, egui::StrokeKind::Inside);
        }
// === END: [2026-12-19] Векторная иконка корневого узла дерева профилей (UiIcon::TreeRoot) ===
    }
}

pub fn toolbar_icon_button(
    ui: &mut egui::Ui,
    icon: UiIcon,
    size: Vec2,
    active: bool,
    tooltip: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact(&resp);
        let fill = if active {
            Color32::from_rgb(37, 99, 235)
        } else {
            visuals.weak_bg_fill
        };
        let fg = if active {
            Color32::WHITE
        } else {
            visuals.fg_stroke.color
        };
        ui.painter().rect(
            rect,
            visuals.corner_radius,
            fill,
            visuals.bg_stroke,
            egui::StrokeKind::Inside,
        );
        paint_icon(ui.painter(), rect.shrink(4.0), icon, fg);
    }
    resp.on_hover_text(tooltip)
}

pub fn icon_label_button(
    ui: &mut egui::Ui,
    icon: UiIcon,
    icon_color: Color32,
    text: &str,
    selected: bool,
    text_color: Color32,
    sense: Sense,
) -> egui::Response {
    let font_id = ui
        .style()
        .text_styles
        .get(&egui::TextStyle::Button)
        .cloned()
        .unwrap_or_else(|| egui::FontId::proportional(14.0));
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), font_id, text_color);
    let pad_x = 8.0;
    let icon_w = 14.0;
    let gap = if text.is_empty() { 0.0 } else { 6.0 };
    let w = pad_x * 2.0 + icon_w + gap + galley.size().x;
    let h = ui.spacing().interact_size.y.max(galley.size().y + 6.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), sense);
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact(&resp);
        let fill = if selected {
            Color32::from_rgb(37, 99, 235)
        } else if resp.hovered() {
            visuals.bg_fill
        } else {
            Color32::TRANSPARENT
        };
        if fill != Color32::TRANSPARENT {
            ui.painter().rect(
                rect,
                visuals.corner_radius,
                fill,
                if selected {
                    Stroke::NONE
                } else {
                    visuals.bg_stroke
                },
                egui::StrokeKind::Inside,
            );
        }
        let icon_rect = Rect::from_min_size(
            Pos2::new(rect.min.x + pad_x, rect.center().y - icon_w * 0.5),
            Vec2::splat(icon_w),
        );
        paint_icon(
            ui.painter(),
            icon_rect,
            icon,
            if selected { Color32::WHITE } else { icon_color },
        );
        if !text.is_empty() {
            let text_pos = Pos2::new(
                icon_rect.max.x + gap,
                rect.center().y - galley.size().y * 0.5,
            );
            ui.painter().galley(
                text_pos,
                galley,
                if selected { Color32::WHITE } else { text_color },
            );
        }
    }
    resp
}

pub fn settings_tab_scroll(
    ui: &mut egui::Ui,
    id_salt: &str,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let avail_h = ui.available_height().max(120.0);
    egui::ScrollArea::vertical()
        .id_salt(id_salt)
        .max_height(avail_h)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add_contents(ui);
        });
}

pub struct AddressBarOutcome {
    pub go_up: bool,
    pub refresh: bool,
    pub submitted_path: Option<String>,
    #[allow(dead_code)]
    pub text_edit_id: egui::Id,
}

pub fn compact_address_bar(
    ui: &mut egui::Ui,
    id_salt: &str,
    path_input: &mut String,
) -> AddressBarOutcome {
    let mut go_up = false;
    let mut refresh = false;
    let mut submitted_path = None;
    let mut text_edit_id = egui::Id::NULL;
    let btn_sz = Vec2::splat(24.0);

    ui.horizontal(|ui| {
        if toolbar_icon_button(ui, UiIcon::ArrowUp, btn_sz, false, "Вверх (..)").clicked() {
            go_up = true;
        }
        if toolbar_icon_button(ui, UiIcon::Refresh, btn_sz, false, "Обновить").clicked() {
            refresh = true;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let go_clicked =
                toolbar_icon_button(ui, UiIcon::ArrowGo, btn_sz, false, "Перейти (Enter)")
                    .clicked();
            let input_w = (ui.available_width() - 4.0).max(40.0);
            let ed = ui.add(
                egui::TextEdit::singleline(path_input)
                    .id_salt(id_salt)
                    .clip_text(true)
                    .desired_width(input_w),
            );
            text_edit_id = ed.id;
            if go_clicked || (ed.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                submitted_path = Some(path_input.trim().to_string());
            }
        });
    });

    AddressBarOutcome {
        go_up,
        refresh,
        submitted_path,
        text_edit_id,
    }
}
// === END: [2026-12-18] Общий UI-кит: векторные иконки, кнопки, скролл Настроек и адресная строка SFTP ===

// === START: [2026-12-19] Адаптивная строка формы Настроек и автотест портативных глифов UI ===
#[allow(dead_code)]
pub fn responsive_form_row(
    ui: &mut egui::Ui,
    is_narrow: bool,
    label: &str,
    add_control: impl FnOnce(&mut egui::Ui),
) {
    if is_narrow {
        ui.vertical(|ui| {
            ui.label(
                egui::RichText::new(label)
                    .small()
                    .color(Color32::from_rgb(160, 170, 188)),
            );
            ui.horizontal_wrapped(|ui| {
                add_control(ui);
            });
            ui.add_space(4.0);
        });
    } else {
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(200.0, 22.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.label(label);
                },
            );
            ui.horizontal_wrapped(|ui| {
                add_control(ui);
            });
        });
        ui.add_space(2.0);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn portable_ui_glyphs_all_exist_in_builtin_fonts() {
        use eframe::egui;
        let ctx = egui::Context::default();
        ctx.set_fonts(super::super::SshApp::build_portable_font_definitions());
        let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
        out.textures_delta.clear();

        let mut missing = Vec::new();
        let mut files = Vec::new();
        if let Ok(entries) = std::fs::read_dir("src/app") {
            for e in entries.flatten() {
                let p = e.path();
                if p.extension().and_then(|s| s.to_str()) == Some("rs") {
                    files.push(p);
                }
            }
        }
        files.push(std::path::PathBuf::from("src/profile.rs"));

        let font_id = egui::FontId::proportional(14.0);
        for path in files {
            let Ok(content) = std::fs::read_to_string(&path) else {
                continue;
            };
            for (ln, line) in content.lines().enumerate() {
                if line.trim_start().starts_with("//") {
                    continue;
                }
                for ch in line.chars() {
                    let cp = ch as u32;
                    if cp > 0x2000 && !(0x0400..=0x04FF).contains(&cp) && cp != 0xFE0F {
                        let ok = ctx.fonts_mut(|f| f.has_glyph(&font_id, ch));
                        if !ok {
                            missing.push(format!("{}:{} U+{:04X} ({ch})", path.display(), ln + 1, cp));
                        }
                    }
                }
            }
        }
        assert!(
            missing.is_empty(),
            "Обнаружены UI-глифы, отсутствующие во встроенных шрифтах egui:\n{}",
            missing.join("\n")
        );
    }

// === START: [2026-12-19] Автотест чисто векторного рендера всех иконок UiIcon ===
    #[test]
    fn all_ui_icons_render_pure_vector_shapes_without_missing_glyphs() {
        use eframe::egui;
        for icon in super::UiIcon::ALL {
            let ctx = egui::Context::default();
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                super::paint_icon(
                    ui.painter(),
                    egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::splat(16.0)),
                    *icon,
                    egui::Color32::WHITE,
                );
            });
            out.textures_delta.clear();
            assert!(
                !out.shapes.is_empty(),
                "Иконка UiIcon::{icon:?} не добавила ни одной векторной фигуры"
            );
        }
    }
// === END: [2026-12-19] Автотест чисто векторного рендера всех иконок UiIcon ===
}
// === END: [2026-12-19] Адаптивная строка формы Настроек и автотест портативных глифов UI ===
