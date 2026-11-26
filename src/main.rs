// === START: [2026-11-27] Точка входа Urazov SSH с собственной иконкой приложения и восстановлением геометрии окна ===
mod app;
mod profile;
mod session;
mod terminal;

use app::SshApp;
use eframe::egui::{IconData, Pos2, Vec2};
use profile::ProfileStore;
use std::sync::Arc;

fn create_app_icon() -> IconData {
    let size = 64usize;
    let mut rgba = vec![0u8; size * size * 4];

    for y in 0..size {
        for x in 0..size {
            let idx = (y * size + x) * 4;
            // Скруглённый квадрат
            let fx = (x as f32) - 31.5;
            let fy = (y as f32) - 31.5;
            let ax = fx.abs() - 20.0;
            let ay = fy.abs() - 20.0;
            let dist = (ax.max(0.0).powi(2) + ay.max(0.0).powi(2)).sqrt() + ax.max(ay).min(0.0) - 10.0;

            if dist <= 0.0 {
                // Внутри иконки: тёмный фон или синяя окантовка
                let (mut r, mut g, mut b, a) = if dist > -2.5 {
                    (59u8, 130u8, 246u8, 255u8) // Голубая рамка
                } else {
                    (13u8, 17u8, 23u8, 255u8) // Глубокий тёмный фон
                };

                // Буква "U" (Urazov SSH) по центру
                let in_left_bar = (16..=22).contains(&x) && (16..=42).contains(&y);
                let in_right_bar = (36..=42).contains(&x) && (16..=42).contains(&y);
                let in_bottom_bar = (18..=40).contains(&x) && (40..=46).contains(&y);
                if in_left_bar || in_right_bar || in_bottom_bar {
                    r = 240;
                    g = 248;
                    b = 255;
                }

                // Зелёный терминальный курсор "_" справа внизу
                let in_cursor = (45..=53).contains(&x) && (42..=46).contains(&y);
                if in_cursor {
                    r = 74;
                    g = 222;
                    b = 128;
                }

                rgba[idx] = r;
                rgba[idx + 1] = g;
                rgba[idx + 2] = b;
                rgba[idx + 3] = a;
            }
        }
    }

    IconData {
        rgba,
        width: size as u32,
        height: size as u32,
    }
}

fn main() -> Result<(), eframe::Error> {
    let store = ProfileStore::load();
    let ws = store.window_state.sanitized();

    let viewport = eframe::egui::ViewportBuilder::default()
        .with_position(Pos2::new(ws.x, ws.y))
        .with_inner_size(Vec2::new(ws.width, ws.height))
        .with_min_inner_size(Vec2::new(600.0, 400.0))
        .with_maximized(ws.maximized)
        .with_icon(Arc::new(create_app_icon()))
        .with_title("Urazov SSH");

    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Urazov SSH",
        native_options,
        Box::new(|cc| Ok(Box::new(SshApp::new(cc)))),
    )
}
// === END: [2026-11-27] Точка входа Urazov SSH с собственной иконкой приложения и восстановлением геометрии окна ===
