// === START: [2026-11-27] Точка входа с восстановлением позиции, размера и состояния окна (с защитой от невидимой зоны) ===
mod app;
mod profile;
mod session;
mod terminal;

use app::SshApp;
use eframe::egui::{Pos2, Vec2};
use profile::ProfileStore;

fn main() -> Result<(), eframe::Error> {
    let store = ProfileStore::load();
    let ws = store.window_state.sanitized();

    let viewport = eframe::egui::ViewportBuilder::default()
        .with_position(Pos2::new(ws.x, ws.y))
        .with_inner_size(Vec2::new(ws.width, ws.height))
        .with_min_inner_size(Vec2::new(600.0, 400.0))
        .with_maximized(ws.maximized)
        .with_title("Antigravity SSH Client");

    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Antigravity SSH Client",
        native_options,
        Box::new(|cc| Ok(Box::new(SshApp::new(cc)))),
    )
}
// === END: [2026-11-27] Точка входа с восстановлением позиции, размера и состояния окна (с защитой от невидимой зоны) ===
