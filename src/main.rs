// === START: [2026-12-01] Десктопная точка входа Urazov SSH (делегирует в ssh_client::run_desktop) ===
#[cfg(not(target_os = "android"))]
fn main() -> Result<(), eframe::Error> {
    ssh_client::run_desktop()
}

#[cfg(target_os = "android")]
fn main() {}
// === END: [2026-12-01] Десктопная точка входа Urazov SSH (делегирует в ssh_client::run_desktop) ===
