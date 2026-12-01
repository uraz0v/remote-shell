// === START: [2026-12-01] Общая библиотека Urazov SSH с точками входа для Desktop и Android (NativeActivity) ===
pub mod app;
pub mod profile;
pub mod rdp;
pub mod session;
pub mod terminal;

use app::SshApp;
#[cfg(not(target_os = "android"))]
use eframe::egui::{IconData, Pos2, Vec2};
#[cfg(target_os = "android")]
use eframe::egui::IconData;
#[cfg(not(target_os = "android"))]
use profile::ProfileStore;
use std::sync::Arc;

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn urazov_request_notification_auth();
    fn urazov_set_dock_icon_rgba(rgba: *const u8, width: i32, height: i32);
    fn urazov_register_wake_observer();
}

fn sdf_rounded_box(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let dx = (px - cx).abs() - hw + r;
    let dy = (py - cy).abs() - hh + r;
    dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r
}

fn sdf_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let (pax, pay) = (px - ax, py - ay);
    let (bax, bay) = (bx - ax, by - ay);
    let denom = bax * bax + bay * bay;
    let h = if denom > 1e-9 {
        ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (pax - bax * h).hypot(pay - bay * h)
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn sample_icon_pixel(u: f32, v: f32) -> (f32, f32, f32, f32) {
    let d_outer = sdf_rounded_box(u, v, 0.5, 0.5, 0.44, 0.44, 0.19);
    if d_outer > 0.02 {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let alpha = 1.0 - smoothstep(-0.008, 0.008, d_outer);

    let mut r = 12.0 + (1.0 - v) * 14.0;
    let mut g = 18.0 + (1.0 - v) * 20.0;
    let mut b = 30.0 + (1.0 - v) * 32.0;

    if v < 0.27 {
        let t_bar = 1.0 - smoothstep(0.255, 0.27, v);
        r = r * (1.0 - t_bar) + 30.0 * t_bar;
        g = g * (1.0 - t_bar) + 41.0 * t_bar;
        b = b * (1.0 - t_bar) + 59.0 * t_bar;
    }

    let d_div = (v - 0.27).abs();
    if d_div < 0.008 {
        let t_div = (1.0 - smoothstep(0.0, 0.008, d_div)) * 0.4;
        r = r * (1.0 - t_div) + 56.0 * t_div;
        g = g * (1.0 - t_div) + 189.0 * t_div;
        b = b * (1.0 - t_div) + 248.0 * t_div;
    }

    let dots = [
        (0.22f32, 0.175f32, 239.0f32, 68.0f32, 68.0f32),
        (0.295, 0.175, 245.0, 158.0, 11.0),
        (0.37, 0.175, 34.0, 197.0, 94.0),
    ];
    for (dx, dy, dr, dg, db) in dots {
        let dd = (u - dx).hypot(v - dy) - 0.024;
        if dd < 0.008 {
            let t_dot = 1.0 - smoothstep(-0.006, 0.006, dd);
            r = r * (1.0 - t_dot) + dr * t_dot;
            g = g * (1.0 - t_dot) + dg * t_dot;
            b = b * (1.0 - t_dot) + db * t_dot;
        }
    }

    if d_outer > -0.026 {
        let t_rim = smoothstep(-0.026, -0.012, d_outer) * 0.65;
        r = r * (1.0 - t_rim) + 56.0 * t_rim;
        g = g * (1.0 - t_rim) + 189.0 * t_rim;
        b = b * (1.0 - t_rim) + 248.0 * t_rim;
    }

    let d_chev = sdf_segment(u, v, 0.18, 0.46, 0.29, 0.56)
        .min(sdf_segment(u, v, 0.29, 0.56, 0.18, 0.66))
        - 0.030;
    if d_chev < 0.01 {
        let t_c = 1.0 - smoothstep(-0.006, 0.006, d_chev);
        r = r * (1.0 - t_c) + 56.0 * t_c;
        g = g * (1.0 - t_c) + 189.0 * t_c;
        b = b * (1.0 - t_c) + 248.0 * t_c;
    }

    let (cx, top_y, arc_cy, radius, thickness) = (0.53f32, 0.42f32, 0.62f32, 0.125f32, 0.042f32);
    let d_left = sdf_segment(u, v, cx - radius, top_y, cx - radius, arc_cy) - thickness;
    let d_right = sdf_segment(u, v, cx + radius, top_y, cx + radius, arc_cy) - thickness;
    let d_arc = if v >= arc_cy {
        ((u - cx).hypot(v - arc_cy) - radius).abs() - thickness
    } else {
        1.0
    };
    let d_u = d_left.min(d_right).min(d_arc);
    if d_u < 0.01 {
        let t_u = 1.0 - smoothstep(-0.006, 0.006, d_u);
        r = r * (1.0 - t_u) + 244.0 * t_u;
        g = g * (1.0 - t_u) + 248.0 * t_u;
        b = b * (1.0 - t_u) + 255.0 * t_u;
    }

    let d_cur = sdf_rounded_box(u, v, 0.79, 0.73, 0.065, 0.032, 0.012);
    if d_cur < 0.04 {
        let glow = (-d_cur.max(0.0) * 45.0).exp() * 0.35;
        r = (r + 74.0 * glow).min(255.0);
        g = (g + 222.0 * glow).min(255.0);
        b = (b + 128.0 * glow).min(255.0);
    }
    if d_cur < 0.01 {
        let t_cur = 1.0 - smoothstep(-0.006, 0.006, d_cur);
        r = r * (1.0 - t_cur) + 74.0 * t_cur;
        g = g * (1.0 - t_cur) + 222.0 * t_cur;
        b = b * (1.0 - t_cur) + 128.0 * t_cur;
    }

    (r, g, b, alpha)
}

pub fn create_app_icon() -> IconData {
    let size = 128usize;
    let mut rgba = vec![0u8; size * size * 4];
    let ss = 2usize;
    let inv_ss2 = 1.0 / ((ss * ss) as f32);

    for y in 0..size {
        for x in 0..size {
            let (mut sr, mut sg, mut sb, mut sa) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for sy in 0..ss {
                for sx in 0..ss {
                    let u = (x as f32 + (sx as f32 + 0.5) / ss as f32) / size as f32;
                    let v = (y as f32 + (sy as f32 + 0.5) / ss as f32) / size as f32;
                    let (r, g, b, a) = sample_icon_pixel(u, v);
                    sr += r * a;
                    sg += g * a;
                    sb += b * a;
                    sa += a;
                }
            }
            sa *= inv_ss2;
            let idx = (y * size + x) * 4;
            if sa > 1e-4 {
                rgba[idx] = ((sr * inv_ss2) / sa).clamp(0.0, 255.0) as u8;
                rgba[idx + 1] = ((sg * inv_ss2) / sa).clamp(0.0, 255.0) as u8;
                rgba[idx + 2] = ((sb * inv_ss2) / sa).clamp(0.0, 255.0) as u8;
            }
            rgba[idx + 3] = (sa * 255.0).clamp(0.0, 255.0) as u8;
        }
    }

    IconData {
        rgba,
        width: size as u32,
        height: size as u32,
    }
}

#[cfg(not(target_os = "android"))]
pub fn run_desktop() -> Result<(), eframe::Error> {
    let store = ProfileStore::load();
    let ws = store.window_state.sanitized();
    let icon = create_app_icon();

    #[cfg(target_os = "macos")]
    unsafe {
        urazov_set_dock_icon_rgba(icon.rgba.as_ptr(), icon.width as i32, icon.height as i32);
        urazov_request_notification_auth();
        urazov_register_wake_observer();
    }

    let viewport = eframe::egui::ViewportBuilder::default()
        .with_position(Pos2::new(ws.x, ws.y))
        .with_inner_size(Vec2::new(ws.width, ws.height))
        .with_min_inner_size(Vec2::new(600.0, 400.0))
        .with_maximized(ws.maximized)
        .with_icon(Arc::new(icon))
        .with_title("Urazov SSH");

    #[cfg(target_os = "macos")]
    let native_options = {
        let mut create_new =
            eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
        create_new.instance_descriptor.backends = eframe::wgpu::Backends::METAL;
        create_new.power_preference = eframe::wgpu::PowerPreference::LowPower;
        create_new.device_descriptor = Arc::new(|_adapter| eframe::wgpu::DeviceDescriptor {
            label: Some("urazov-ssh-metal"),
            required_features: eframe::wgpu::Features::default(),
            required_limits: eframe::wgpu::Limits {
                max_texture_dimension_2d: 8192,
                ..eframe::wgpu::Limits::default()
            },
            memory_hints: eframe::wgpu::MemoryHints::MemoryUsage,
            experimental_features: eframe::wgpu::ExperimentalFeatures::default(),
            trace: eframe::wgpu::Trace::default(),
        });

        eframe::NativeOptions {
            viewport,
            wgpu_options: eframe::egui_wgpu::WgpuConfiguration {
                surface: eframe::egui_wgpu::SurfaceConfig {
                    present_mode: eframe::wgpu::PresentMode::AutoVsync,
                    desired_maximum_frame_latency: Some(1),
                },
                wgpu_setup: eframe::egui_wgpu::WgpuSetup::CreateNew(create_new),
                ..Default::default()
            },
            ..Default::default()
        }
    };

    #[cfg(not(target_os = "macos"))]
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

// === START: [2026-12-01] Управление статус-баром и верхним отступом Android (NativeActivity) ===
// === START: [2026-12-01] Управление статус-баром без self-deadlock на RwLock AndroidApp ===
#[cfg(target_os = "android")]
static ANDROID_APP: std::sync::OnceLock<winit::platform::android::activity::AndroidApp> =
    std::sync::OnceLock::new();

#[cfg(target_os = "android")]
fn set_android_window_flags_direct(
    app: &winit::platform::android::activity::AndroidApp,
    hide: bool,
) {
    use winit::platform::android::activity::WindowManagerFlags;
    if hide {
        app.set_window_flags(
            WindowManagerFlags::FULLSCREEN,
            WindowManagerFlags::FORCE_NOT_FULLSCREEN,
        );
    } else {
        app.set_window_flags(
            WindowManagerFlags::FORCE_NOT_FULLSCREEN,
            WindowManagerFlags::FULLSCREEN,
        );
    }
}

#[cfg(target_os = "android")]
pub fn apply_android_status_bar(hide: bool) {
    if let Some(app) = ANDROID_APP.get().cloned() {
        let waker = app.create_waker();
        let waker_after = app.create_waker();
        std::thread::spawn(move || {
            set_android_window_flags_direct(&app, hide);
            waker_after.wake();
        });
        waker.wake();
    }
}
// === END: [2026-12-01] Управление статус-баром без self-deadlock на RwLock AndroidApp ===

#[cfg(target_os = "android")]
pub fn android_top_inset_px() -> i32 {
    ANDROID_APP
        .get()
        .map(|a| a.content_rect().top.max(0))
        .unwrap_or(0)
}
// === END: [2026-12-01] Управление статус-баром и верхним отступом Android (NativeActivity) ===

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub fn android_main(app: winit::platform::android::activity::AndroidApp) {
// === START: [2026-12-01] Сохранение AndroidApp и установка флагов окна до запуска poll_events ===
    let _ = ANDROID_APP.set(app.clone());
    if let Some(dir) = app.internal_data_path() {
        profile::set_app_data_dir(dir);
    }
    let hide_status_bar = profile::ProfileStore::load().android_hide_status_bar;
    set_android_window_flags_direct(&app, hide_status_bar);
// === END: [2026-12-01] Сохранение AndroidApp и установка флагов окна до запуска poll_events ===
    let mut create_new = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    create_new.instance_descriptor.backends =
        eframe::wgpu::Backends::VULKAN | eframe::wgpu::Backends::GL;
    create_new.power_preference = eframe::wgpu::PowerPreference::LowPower;
    create_new.device_descriptor = Arc::new(|_adapter| eframe::wgpu::DeviceDescriptor {
        label: Some("urazov-ssh-android"),
        required_features: eframe::wgpu::Features::default(),
        required_limits: eframe::wgpu::Limits::downlevel_webgl2_defaults()
            .using_resolution(eframe::wgpu::Limits::default()),
        memory_hints: eframe::wgpu::MemoryHints::MemoryUsage,
        experimental_features: eframe::wgpu::ExperimentalFeatures::default(),
        trace: eframe::wgpu::Trace::default(),
    });
    let native_options = eframe::NativeOptions {
        android_app: Some(app),
        wgpu_options: eframe::egui_wgpu::WgpuConfiguration {
            surface: eframe::egui_wgpu::SurfaceConfig {
                present_mode: eframe::wgpu::PresentMode::AutoVsync,
                desired_maximum_frame_latency: Some(1),
            },
            wgpu_setup: eframe::egui_wgpu::WgpuSetup::CreateNew(create_new),
            ..Default::default()
        },
        ..Default::default()
    };
    let _ = eframe::run_native(
        "Urazov SSH",
        native_options,
        Box::new(|cc| Ok(Box::new(SshApp::new(cc)))),
    );
}
// === END: [2026-12-01] Общая библиотека Urazov SSH с точками входа для Desktop и Android (NativeActivity) ===
