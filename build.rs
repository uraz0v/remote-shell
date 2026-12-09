// === START: [2026-11-27] Сборка нативного Obj-C модуля уведомлений и Dock-иконки для macOS ===
fn main() {
    println!("cargo:rerun-if-changed=src/macos_notify.m");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR not set");
        let obj_path = std::path::Path::new(&out_dir).join("macos_notify.o");
        let lib_path = std::path::Path::new(&out_dir).join("libmacos_notify.a");

        let status = std::process::Command::new("clang")
            .args(["-fobjc-arc", "-O2", "-c", "src/macos_notify.m", "-o"])
            .arg(&obj_path)
            .status()
            .expect("failed to invoke clang");
        assert!(status.success(), "clang failed compiling src/macos_notify.m");

        let ar_status = std::process::Command::new("ar")
            .args(["rcs"])
            .arg(&lib_path)
            .arg(&obj_path)
            .status()
            .expect("failed to invoke ar");
        assert!(ar_status.success(), "ar failed creating libmacos_notify.a");

        println!("cargo:rustc-link-search=native={}", out_dir);
        println!("cargo:rustc-link-lib=static=macos_notify");
        println!("cargo:rustc-link-lib=framework=AppKit");
        println!("cargo:rustc-link-lib=framework=Foundation");
        println!("cargo:rustc-link-lib=framework=UserNotifications");
    }

    // === START: [2026-12-09] Встраивание AppIcon.ico в Windows-бинарник через rc.exe ===
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let ico_path = std::path::Path::new("assets/AppIcon.ico");
        if ico_path.exists() {
            println!("cargo:rerun-if-changed=assets/AppIcon.ico");
            let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR not set");
            let rc_path = std::path::Path::new(&out_dir).join("app_icon.rc");
            let res_path = std::path::Path::new(&out_dir).join("app_icon.res");
            let abs_ico = std::fs::canonicalize(ico_path).unwrap_or_else(|_| ico_path.to_path_buf());
            let ico_escaped = abs_ico.to_string_lossy().replace('\\', "/");
            std::fs::write(&rc_path, format!("1 ICON \"{}\"\n", ico_escaped))
                .expect("Failed to write app_icon.rc");
            if let Ok(status) = std::process::Command::new("rc.exe")
                .args(["/fo"])
                .arg(&res_path)
                .arg(&rc_path)
                .status()
            {
                if status.success() {
                    println!("cargo:rustc-link-arg={}", res_path.display());
                }
            }
        }
    }
    // === END: [2026-12-09] Встраивание AppIcon.ico в Windows-бинарник через rc.exe ===
}
// === END: [2026-11-27] Сборка нативного Obj-C модуля уведомлений и Dock-иконки для macOS ===
