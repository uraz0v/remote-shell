// === START: [2026-12-09] Скрытие консольного окна на Windows в release-сборке ===
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// === END: [2026-12-09] Скрытие консольного окна на Windows в release-сборке ===

#[cfg(not(target_os = "android"))]
fn main() {
    let _ = ssh_client::run_desktop();
}

#[cfg(target_os = "android")]
fn main() {}
