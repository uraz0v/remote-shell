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
}
// === END: [2026-11-27] Сборка нативного Obj-C модуля уведомлений и Dock-иконки для macOS ===
