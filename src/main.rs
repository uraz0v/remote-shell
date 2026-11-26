// === START: [2026-11-27] Точка входа SSH клиента на Rust / eframe ===
mod app;
mod profile;
mod session;
mod terminal;

use app::SshApp;
use eframe::egui::Vec2;

fn main() -> Result<(), eframe::Error> {
    let native_options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size(Vec2::new(1100.0, 720.0))
            .with_min_inner_size(Vec2::new(600.0, 400.0))
            .with_title("Antigravity SSH Client"),
        ..Default::default()
    };

    eframe::run_native(
        "Antigravity SSH Client",
        native_options,
        Box::new(|_cc| Ok(Box::new(SshApp::default()))),
    )
}
// === END: [2026-11-27] Точка входа SSH клиента на Rust / eframe ===
