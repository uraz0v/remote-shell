// === START: [2026-11-27] Точка входа SSH клиента с инициализацией шрифтов через CreationContext ===
mod app;
mod profile;
mod session;
mod terminal;

use app::SshApp;
use eframe::egui::Vec2;

fn main() -> Result<(), eframe::Error> {
    let native_options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size(Vec2::new(1180.0, 760.0))
            .with_min_inner_size(Vec2::new(600.0, 400.0))
            .with_title("Antigravity SSH Client"),
        ..Default::default()
    };

    eframe::run_native(
        "Antigravity SSH Client",
        native_options,
        Box::new(|cc| Ok(Box::new(SshApp::new(cc)))),
    )
}
// === END: [2026-11-27] Точка входа SSH клиента с инициализацией шрифтов через CreationContext ===
