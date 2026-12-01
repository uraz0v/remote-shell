// === START: [2026-11-30] Модуль боковой SFTP-панели с кешированием ширины (выделен из app.rs) ===
use super::SshApp;
use crate::session::RemoteFileEntry;
use chrono::{DateTime, Local};
use eframe::egui::{self, Color32, FontId, Key, RichText, Sense};

impl SshApp {
    pub(super) fn render_sftp_panel(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx();
        let Some(tab) = self.tabs.get_mut(self.active_tab_index) else {
            return;
        };
        let Some(session) = tab.active_session_mut() else {
            return;
        };
        if !session.sftp_open {
            return;
        }

        let mut navigate_to: Option<String> = None;
        let mut download_items: Vec<(String, String, bool)> = Vec::new();
        let mut trigger_upload_files = false;
        let mut trigger_upload_folder = false;

        let (cwd, files, loading, status, progress) = {
            let st = session.sftp_state.lock().unwrap();
            (
                st.cwd.clone(),
                std::sync::Arc::clone(&st.files),
                st.loading,
                st.status.clone(),
                st.progress.clone(),
            )
        };

        if !loading && !files.is_empty() {
            let sig = (cwd.clone(), files.len());
            if sig != self.sftp_last_sig {
                self.sftp_last_sig = sig;
                self.sftp_panel_gen = self.sftp_panel_gen.wrapping_add(1);
            }
        }

        let ui_font_bits = self.profile_store.ui_font_size.to_bits();
        let width_sig = (cwd.clone(), files.len(), ui_font_bits);
        if width_sig != self.sftp_cached_width_sig || self.sftp_cached_width <= 0.0 {
            let ui_font = FontId::proportional(self.profile_store.ui_font_size);
            let (max_name_px, fixed_cols_px) = ctx.fonts_mut(|f| {
                let name_w = files
                    .iter()
                    .filter(|e| e.name != "." && e.name != "..")
                    .map(|e| {
                        let (icon, _) = file_icon_and_color(e);
                        let txt = format!("{}  {}", icon, e.name);
                        f.layout_no_wrap(txt, ui_font.clone(), Color32::WHITE)
                            .size()
                            .x
                    })
                    .fold(60.0f32, f32::max);
                let size_w = f
                    .layout_no_wrap("999.99 MB".to_string(), ui_font.clone(), Color32::WHITE)
                    .size()
                    .x;
                let date_w = f
                    .layout_no_wrap(
                        "2026-11-27 05:58".to_string(),
                        ui_font.clone(),
                        Color32::WHITE,
                    )
                    .size()
                    .x;
                let perm_w = f
                    .layout_no_wrap("drwxrwxrwx".to_string(), ui_font.clone(), Color32::WHITE)
                    .size()
                    .x;
                (name_w, 48.0 + size_w + date_w + perm_w + 32.0 + 34.0)
            });
            let screen_w = ctx.content_rect().width();
            let max_allowed = (screen_w * 0.65).clamp(460.0, 860.0);
            self.sftp_cached_width = (max_name_px + fixed_cols_px).clamp(420.0, max_allowed);
            self.sftp_cached_width_sig = width_sig;
        }
        let ideal_width = self.sftp_cached_width;

        let panel_id = format!("session_sftp_drawer_{}", self.sftp_panel_gen);
        egui::Panel::right(panel_id)
            .resizable(true)
            .default_size(ideal_width)
            .min_size(380.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("SFTP").color(Color32::from_rgb(59, 130, 246)).strong());
                    ui.label(RichText::new(&cwd).monospace().color(Color32::WHITE));
                    if loading {
                        ui.spinner();
                    }
                });

                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button("⬆ Вверх").clicked() {
                        let parent = std::path::Path::new(&cwd)
                            .parent()
                            .map(|p| p.to_string_lossy().to_string())
                            .unwrap_or_else(|| "/".to_string());
                        self.sftp_selected.clear();
                        navigate_to = Some(parent);
                    }
                    if ui.button("🔄").on_hover_text("Обновить").clicked() {
                        navigate_to = Some(cwd.clone());
                    }
                    if ui.button("➕ Папка").on_hover_text("Создать каталог на сервере").clicked() {
                        self.show_sftp_mkdir = true;
                        self.sftp_mkdir_name.clear();
                    }
                    if ui
                        .button(
                            RichText::new("⬆ Файлы")
                                .color(Color32::from_rgb(74, 222, 128)),
                        )
                        .on_hover_text("Загрузить файлы (Finder)")
                        .clicked()
                    {
                        trigger_upload_files = true;
                    }
                    if ui
                        .button(
                            RichText::new("⬆ Папку")
                                .color(Color32::from_rgb(74, 222, 128)),
                        )
                        .on_hover_text("Загрузить папку (Finder)")
                        .clicked()
                    {
                        trigger_upload_folder = true;
                    }

                    let selected_count = self.sftp_selected.len();
                    let dl_btn_text = if selected_count > 0 {
                        format!("⬇ Скачать выбранное ({})", selected_count)
                    } else {
                        "⬇ Скачать выбранное".to_string()
                    };
                    let dl_btn = egui::Button::new(
                        RichText::new(dl_btn_text).color(if selected_count > 0 {
                            Color32::from_rgb(96, 165, 250)
                        } else {
                            Color32::from_rgb(120, 130, 145)
                        }),
                    );
                    if ui.add_enabled(selected_count > 0, dl_btn).clicked() {
                        for f in files.iter() {
                            if self.sftp_selected.contains(&f.name) {
                                let remote = join_remote_path(&cwd, &f.name);
                                download_items.push((remote, f.name.clone(), f.is_dir));
                            }
                        }
                    }
                });

                ui.horizontal(|ui| {
                    ui.label("Фильтр:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.sftp_filter)
                            .desired_width(180.0)
                            .hint_text("поиск файла..."),
                    );
                    if !self.sftp_filter.is_empty() && ui.small_button("×").clicked() {
                        self.sftp_filter.clear();
                    }
                    if let Some(st_msg) = status {
                        ui.label(
                            RichText::new(st_msg).color(Color32::from_rgb(250, 204, 21)),
                        );
                    }
                });

                if progress.active {
                    let frac = if progress.total_bytes > 0 {
                        (progress.done_bytes as f32 / progress.total_bytes as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let text = format!(
                        "{}  {:.1}%  ({} / {})  {:.2} MB/s",
                        progress.label,
                        frac * 100.0,
                        format_size(progress.done_bytes),
                        format_size(progress.total_bytes),
                        progress.speed_mb_s
                    );
                    ui.add(egui::ProgressBar::new(frac).text(text).animate(true));
                }

                if self.show_sftp_mkdir {
                    ui.horizontal(|ui| {
                        ui.label("Имя папки:");
                        let ed = ui.add(
                            egui::TextEdit::singleline(&mut self.sftp_mkdir_name)
                                .desired_width(160.0),
                        );
                        ed.request_focus();
                        if ui.button("Создать").clicked()
                            || (ui.input(|i| i.key_pressed(Key::Enter))
                                && !self.sftp_mkdir_name.trim().is_empty())
                        {
                            let target = join_remote_path(&cwd, self.sftp_mkdir_name.trim());
                            session.request_sftp_mkdir(&target);
                            self.show_sftp_mkdir = false;
                        }
                        if ui.button("Отмена").clicked()
                            || ui.input(super::hotkeys::escape_pressed)
                        {
                            self.show_sftp_mkdir = false;
                        }
                    });
                }

                ui.separator();

                let filter_q = self.sftp_filter.trim().to_lowercase();
                egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                    egui::Grid::new("sftp_files_grid")
                        .num_columns(5)
                        .min_col_width(18.0)
                        .spacing([8.0, 4.0])
                        .striped(true)
                        .show(ui, |ui| {
                            ui.label("");
                            ui.label(RichText::new("Имя").strong().color(Color32::from_rgb(160, 170, 185)));
                            ui.label(RichText::new("Размер").strong().color(Color32::from_rgb(160, 170, 185)));
                            ui.label(RichText::new("Изменён").strong().color(Color32::from_rgb(160, 170, 185)));
                            ui.label(RichText::new("Права").strong().color(Color32::from_rgb(160, 170, 185)));
                            ui.end_row();

                            for f in files.iter() {
                                if f.name == "." || f.name == ".." {
                                    continue;
                                }
                                if !filter_q.is_empty()
                                    && !f.name.to_lowercase().contains(&filter_q)
                                {
                                    continue;
                                }

                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    let mut checked = self.sftp_selected.contains(&f.name);
                                    if ui.add(egui::Checkbox::without_text(&mut checked)).changed() {
                                        if checked {
                                            self.sftp_selected.insert(f.name.clone());
                                        } else {
                                            self.sftp_selected.remove(&f.name);
                                        }
                                    }
                                    let dl_tip = if f.is_dir {
                                        "Скачать папку (рекурсивно)"
                                    } else {
                                        "Скачать файл"
                                    };
                                    if ui.small_button("⬇").on_hover_text(dl_tip).clicked() {
                                        download_items.push((
                                            join_remote_path(&cwd, &f.name),
                                            f.name.clone(),
                                            f.is_dir,
                                        ));
                                    }
                                });

                                let (icon, name_color) = file_icon_and_color(f);
                                let label_text = format!("{}  {}", icon, f.name);
                                let item_resp = ui.add(
                                    egui::Label::new(RichText::new(label_text).color(name_color))
                                        .sense(Sense::click()),
                                );
                                if item_resp.hovered() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                if item_resp.clicked() && f.is_dir {
                                    self.sftp_selected.clear();
                                    navigate_to = Some(join_remote_path(&cwd, &f.name));
                                }

                                let size_str = if f.is_dir {
                                    "—".to_string()
                                } else {
                                    format_size(f.size)
                                };
                                ui.label(
                                    RichText::new(size_str)
                                        .color(Color32::from_rgb(185, 195, 210)),
                                );

                                ui.label(
                                    RichText::new(format_mtime(f.mtime))
                                        .color(Color32::from_rgb(160, 170, 185)),
                                );

                                ui.label(
                                    RichText::new(format_perm(f.perm, f.is_dir, f.is_symlink))
                                        .monospace()
                                        .color(Color32::from_rgb(140, 150, 165)),
                                );
                                ui.end_row();
                            }
                        });
                });

                #[cfg(not(target_os = "android"))]
                {
                    if trigger_upload_files {
                        if let Some(paths) = rfd::FileDialog::new().pick_files() {
                            session.request_sftp_upload_items(paths, cwd.clone());
                        }
                    }
                    if trigger_upload_folder {
                        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                            session.request_sftp_upload_items(vec![folder], cwd.clone());
                        }
                    }
                }
                #[cfg(target_os = "android")]
                {
                    if trigger_upload_files {
                        crate::android_open_sftp_files_picker();
                    }
                    if trigger_upload_folder {
                        crate::android_open_sftp_folder_picker();
                    }
                }
            });

        if let Some(path) = navigate_to {
            session.request_sftp_list(&path);
        }
        if !download_items.is_empty() {
            #[cfg(target_os = "android")]
            {
                let target_dir = crate::android_downloads_dir();
                let _ = std::fs::create_dir_all(&target_dir);
                session.request_sftp_download_items(download_items, target_dir);
                self.sftp_selected.clear();
            }
            #[cfg(not(target_os = "android"))]
            {
            let dl_dir = dirs::download_dir().or_else(dirs::home_dir);
            if download_items.len() == 1 && !download_items[0].2 {
                let (remote, name, _) = &download_items[0];
                let mut dlg = rfd::FileDialog::new().set_file_name(name);
                if let Some(dir) = &dl_dir {
                    dlg = dlg.set_directory(dir);
                }
                if let Some(dest) = dlg.save_file() {
                    if let Some(parent) = dest.parent() {
                        let dest_name = dest
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| name.clone());
                        session.request_sftp_download_items(
                            vec![(remote.clone(), dest_name, false)],
                            parent.to_path_buf(),
                        );
                    }
                }
            } else {
                let mut dlg = rfd::FileDialog::new();
                if let Some(dir) = &dl_dir {
                    dlg = dlg.set_directory(dir);
                }
                if let Some(target_dir) = dlg.pick_folder() {
                    session.request_sftp_download_items(download_items, target_dir);
                    self.sftp_selected.clear();
                }
            }
            }
        }
    }
}

fn join_remote_path(base: &str, name: &str) -> String {
    if base.ends_with('/') {
        format!("{}{}", base, name)
    } else {
        format!("{}/{}", base, name)
    }
}

fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if bytes < 1024 * 1024 {
        format!("{:.2} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

fn format_mtime(mtime: Option<u64>) -> String {
    match mtime {
        Some(ts) => {
            if let Some(dt) = DateTime::from_timestamp(ts as i64, 0) {
                let local: DateTime<Local> = dt.with_timezone(&Local);
                local.format("%Y-%m-%d %H:%M").to_string()
            } else {
                "—".to_string()
            }
        }
        None => "—".to_string(),
    }
}

fn format_perm(perm: Option<u32>, is_dir: bool, is_symlink: bool) -> String {
    let Some(m) = perm else {
        return "---------".to_string();
    };
    let kind = if is_symlink {
        'l'
    } else if is_dir {
        'd'
    } else {
        '-'
    };
    let bits = [
        (0o400, 'r'), (0o200, 'w'), (0o100, 'x'),
        (0o040, 'r'), (0o020, 'w'), (0o010, 'x'),
        (0o004, 'r'), (0o002, 'w'), (0o001, 'x'),
    ];
    let mut s = String::with_capacity(10);
    s.push(kind);
    for (mask, ch) in bits {
        s.push(if (m & mask) != 0 { ch } else { '-' });
    }
    s
}

fn file_icon_and_color(entry: &RemoteFileEntry) -> (&'static str, Color32) {
    if entry.is_symlink {
        return ("🔗", Color32::from_rgb(250, 204, 21));
    }
    if entry.is_dir {
        return ("📁", Color32::from_rgb(96, 165, 250));
    }
    let ext = std::path::Path::new(&entry.name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    match ext.as_str() {
        "sh" | "bash" | "zsh" | "py" | "rs" | "go" | "js" | "ts" | "rb" | "pl" => {
            ("📜", Color32::from_rgb(74, 222, 128))
        }
        "conf" | "cfg" | "ini" | "yaml" | "yml" | "json" | "toml" | "xml" => {
            ("⚙", Color32::from_rgb(56, 189, 248))
        }
        "log" | "txt" | "md" | "csv" => ("📝", Color32::from_rgb(203, 213, 225)),
        "zip" | "tar" | "gz" | "bz2" | "xz" | "7z" | "rar" | "tgz" => {
            ("📦", Color32::from_rgb(251, 146, 60))
        }
        "pem" | "crt" | "cer" | "key" | "p12" | "pfx" | "pub" => {
            ("🔑", Color32::from_rgb(244, 114, 182))
        }
        "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp" => {
            ("🖼", Color32::from_rgb(192, 132, 252))
        }
        "iso" | "dmg" | "exe" | "bin" | "deb" | "rpm" => {
            ("💿", Color32::from_rgb(248, 113, 113))
        }
        _ => ("📄", Color32::from_rgb(241, 245, 249)),
    }
}
// === END: [2026-11-30] Модуль боковой SFTP-панели с кешированием ширины (выделен из app.rs) ===
