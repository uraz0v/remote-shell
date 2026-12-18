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

    // === START: [2026-12-14] Прямая генерация Win32 .res из assets/AppIcon.ico (без внешнего rc.exe) ===
    fn push_res_entry(out: &mut Vec<u8>, type_id: u16, name_id: u16, mem_flags: u16, lang_id: u16, data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&32u32.to_le_bytes()); // header_size
        out.extend_from_slice(&0xFFFFu16.to_le_bytes());
        out.extend_from_slice(&type_id.to_le_bytes());
        out.extend_from_slice(&0xFFFFu16.to_le_bytes());
        out.extend_from_slice(&name_id.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes()); // data_version
        out.extend_from_slice(&mem_flags.to_le_bytes());
        out.extend_from_slice(&lang_id.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes()); // version
        out.extend_from_slice(&0u32.to_le_bytes()); // characteristics
        out.extend_from_slice(data);
        let pad = (4 - (data.len() % 4)) % 4;
        out.extend(std::iter::repeat_n(0u8, pad));
    }

    fn compile_ico_to_win32_res(ico: &[u8]) -> Vec<u8> {
        assert!(ico.len() >= 6, "Invalid .ico: too short");
        let reserved = u16::from_le_bytes([ico[0], ico[1]]);
        let ico_type = u16::from_le_bytes([ico[2], ico[3]]);
        let count = u16::from_le_bytes([ico[4], ico[5]]);
        assert!(reserved == 0 && ico_type == 1 && count >= 1, "Invalid .ico header");

        let mut res = Vec::new();
        // Обязательный 32-байтный маркер 32-битного .res файла
        push_res_entry(&mut res, 0, 0, 0, 0, &[]);

        let mut grp_data = Vec::with_capacity(6 + (count as usize) * 14);
        grp_data.extend_from_slice(&0u16.to_le_bytes());
        grp_data.extend_from_slice(&1u16.to_le_bytes());
        grp_data.extend_from_slice(&count.to_le_bytes());

        for i in 0..(count as usize) {
            let e_off = 6 + i * 16;
            let entry = &ico[e_off..e_off + 16];
            let planes_raw = u16::from_le_bytes([entry[4], entry[5]]);
            let bpp_raw = u16::from_le_bytes([entry[6], entry[7]]);
            let planes = if planes_raw == 0 { 1 } else { planes_raw };
            let bpp = if bpp_raw == 0 { 32 } else { bpp_raw };
            let img_size = u32::from_le_bytes([entry[8], entry[9], entry[10], entry[11]]) as usize;
            let img_off = u32::from_le_bytes([entry[12], entry[13], entry[14], entry[15]]) as usize;

            let icon_id = (i + 1) as u16;
            let img_slice = &ico[img_off..img_off + img_size];
            push_res_entry(&mut res, 3 /* RT_ICON */, icon_id, 0x1010, 0x0409, img_slice);

            grp_data.extend_from_slice(&entry[0..4]);
            grp_data.extend_from_slice(&planes.to_le_bytes());
            grp_data.extend_from_slice(&bpp.to_le_bytes());
            grp_data.extend_from_slice(&(img_size as u32).to_le_bytes());
            grp_data.extend_from_slice(&icon_id.to_le_bytes());
        }

        push_res_entry(&mut res, 14 /* RT_GROUP_ICON */, 1, 0x1030, 0x0409, &grp_data);
        res
    }

    let ico_path = std::path::Path::new("assets/AppIcon.ico");
    if ico_path.exists() {
        println!("cargo:rerun-if-changed=assets/AppIcon.ico");
        let ico_bytes = std::fs::read(ico_path).expect("Failed to read assets/AppIcon.ico");
        let res_bytes = compile_ico_to_win32_res(&ico_bytes);
        assert!(res_bytes.len() > 1024, "Generated .res icon is unexpectedly small");
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
            let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR not set");
            let res_path = std::path::Path::new(&out_dir).join("app_icon.res");
            std::fs::write(&res_path, &res_bytes).expect("Failed to write app_icon.res");
            println!("cargo:rustc-link-arg-bins={}", res_path.display());
        }
    }
    // === END: [2026-12-14] Прямая генерация Win32 .res из assets/AppIcon.ico (без внешнего rc.exe) ===

    // === START: [2026-12-18] Встраивание PerMonitorV2 DPI-манифеста для MSVC на Windows ===
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR not set");
        let manifest_path = std::path::Path::new(&out_dir).join("app_dpi.manifest");
        let manifest_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0" xmlns:asmv3="urn:schemas-microsoft-com:asm.v3">
  <asmv3:application>
    <asmv3:windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2, PerMonitor</dpiAwareness>
    </asmv3:windowsSettings>
  </asmv3:application>
</assembly>
"#;
        std::fs::write(&manifest_path, manifest_xml).expect("Failed to write app_dpi.manifest");
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
            manifest_path.display()
        );
    }
    // === END: [2026-12-18] Встраивание PerMonitorV2 DPI-манифеста для MSVC на Windows ===
}
// === END: [2026-11-27] Сборка нативного Obj-C модуля уведомлений и Dock-иконки для macOS ===
