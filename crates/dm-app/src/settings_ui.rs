use dm_storage::{AudioResampler, ThumbBoundsMode, UiTheme};
use egui::{self, RichText};

use crate::icons::{self, code};
use crate::state::EditorController;
use crate::theme::Palette;

/// Full Settings modal persisting changes automatically to `config.toml`.
pub fn show_settings_dialog(ctrl: &mut EditorController, ctx: &egui::Context) {
    if !ctrl.settings_open {
        return;
    }
    let pal = Palette::for_theme(ctrl.config.theme);

    let mut close_now = false;
    let mut dirty = false;

    egui::Window::new("Settings & Preferences")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_min_width(400.0);
            egui::Grid::new("settings_grid")
                .num_columns(2)
                .spacing([14.0, 8.0])
                .show(ui, |ui| {
                    ui.label("UI Theme");
                    ui.horizontal(|ui| {
                        dirty |= ui.selectable_value(&mut ctrl.config.theme, UiTheme::Dark, "Dark").changed();
                        dirty |= ui
                            .selectable_value(&mut ctrl.config.theme, UiTheme::Desaturated, "Desaturated")
                            .changed();
                    });
                    ui.end_row();

                    ui.label("Default Preview");
                    egui::ComboBox::from_id_salt("set_preview_scale")
                        .selected_text(ctrl.config.preview_scale.label())
                        .show_ui(ui, |ui| {
                            for sc in dm_storage::PreviewScale::ALL {
                                if ui
                                    .selectable_value(&mut ctrl.config.preview_scale, sc, sc.label())
                                    .changed()
                                {
                                    ctrl.config.low_quality_preview = sc != dm_storage::PreviewScale::Full;
                                    dirty = true;
                                }
                            }
                        });
                    ui.end_row();

                    ui.label("Touch-Friendly Targets");
                    dirty |= ui
                        .checkbox(
                            &mut ctrl.config.touch_friendly_targets,
                            "Enlarge buttons, canvas handles & timeline hitboxes (~40-44px)",
                        )
                        .changed();
                    ui.end_row();

                    ui.label("Control Precision");
                    dirty |= ui
                        .checkbox(&mut ctrl.config.controlpad_accel, "Enhanced pointer acceleration")
                        .changed();
                    ui.end_row();

                    ui.label("Timeline Thumbnails");
                    egui::ComboBox::from_id_salt("set_thumb_bounds")
                        .selected_text(format!("{:?}", ctrl.config.thumb_bounds))
                        .show_ui(ui, |ui| {
                            dirty |= ui.selectable_value(&mut ctrl.config.thumb_bounds, ThumbBoundsMode::Element, "Element").changed();
                            dirty |= ui.selectable_value(&mut ctrl.config.thumb_bounds, ThumbBoundsMode::Scene, "Scene").changed();
                            dirty |= ui.selectable_value(&mut ctrl.config.thumb_bounds, ThumbBoundsMode::Custom, "Custom").changed();
                        });
                    ui.end_row();

                    ui.label("Recent Media Limit");
                    dirty |= ui
                        .add(egui::DragValue::new(&mut ctrl.config.recent_media_size).range(0..=100))
                        .changed();
                    ui.end_row();

                    ui.label("Audio Resampler");
                    egui::ComboBox::from_id_salt("set_resampler")
                        .selected_text(format!("{:?}", ctrl.config.audio_resampler))
                        .show_ui(ui, |ui| {
                            for r in [
                                AudioResampler::Neighbor,
                                AudioResampler::Linear,
                                AudioResampler::SincLow,
                                AudioResampler::SincMid,
                                AudioResampler::SincHigh,
                            ] {
                                dirty |= ui
                                    .selectable_value(&mut ctrl.config.audio_resampler, r, format!("{r:?}"))
                                    .changed();
                            }
                        });
                    ui.end_row();

                    ui.label("Undo History Depth");
                    dirty |= ui
                        .add(egui::DragValue::new(&mut ctrl.config.max_undo_depth).range(20..=1000))
                        .changed();
                    ui.end_row();
                });

            ui.separator();
            let mut projects_dir_changed = false;
            let default_dir_hint = dm_storage::default_projects_dir().display().to_string();
            ui.horizontal(|ui| {
                ui.label(icons::glyph_colored(code::FOLDER_OPEN, 13.5, pal.accent));
                ui.strong("Default Projects Folder");
            });
            ui.horizontal(|ui| {
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut ctrl.config.default_projects_dir)
                        .hint_text(&default_dir_hint)
                        .desired_width(250.0),
                );
                if resp.changed() {
                    dirty = true;
                    projects_dir_changed = true;
                }
                if ui.button("Browse…").clicked() {
                    if let Some(folder) = rfd::FileDialog::new()
                        .set_directory(ctrl.effective_projects_dir())
                        .pick_folder()
                    {
                        ctrl.config.default_projects_dir = folder.display().to_string();
                        dirty = true;
                        projects_dir_changed = true;
                    }
                }
                if !ctrl.config.default_projects_dir.is_empty() && ui.button("Reset").clicked() {
                    ctrl.config.default_projects_dir.clear();
                    dirty = true;
                    projects_dir_changed = true;
                }
            });
            ui.label(
                RichText::new(format!(
                    "Shared by Mosyn Studio and MosynMCP. Empty uses: {default_dir_hint}"
                ))
                .small()
                .color(pal.text_muted),
            );
            if projects_dir_changed {
                ctrl.refresh_projects_from_disk(false);
            }

            ui.separator();
            ui.horizontal(|ui| {
                ui.label(icons::glyph_colored(code::IMAGE, 13.5, pal.accent));
                ui.strong("Stock Media (Pexels API Key)");
            });
            ui.horizontal(|ui| {
                let show_plain = ctrl.stock_media.show_api_key;
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut ctrl.config.pexels_api_key)
                        .password(!show_plain)
                        .hint_text("Paste your Pexels API key...")
                        .desired_width(250.0),
                );
                if resp.changed() {
                    dirty = true;
                    ctrl.stock_media.api_key_just_saved = true;
                }
                let eye_icon = if show_plain { code::EYE_OFF } else { code::EYE };
                if icons::icon_button(
                    ui,
                    eye_icon,
                    13.5,
                    if show_plain { "Hide API key" } else { "Show API key" },
                )
                .clicked()
                {
                    ctrl.stock_media.show_api_key = !show_plain;
                }
                if !ctrl.config.pexels_api_key.is_empty() && ui.button("Clear").clicked() {
                    ctrl.config.pexels_api_key.clear();
                    dirty = true;
                }
            });
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Stored locally in config.toml. Get a key at")
                        .small()
                        .color(pal.text_muted),
                );
                ui.hyperlink_to(
                    RichText::new("https://www.pexels.com/api/").small(),
                    "https://www.pexels.com/api/",
                );
            });

            ui.separator();
            ui.horizontal(|ui| {
                ui.label(icons::glyph_colored(code::HARD_DRIVE, 13.5, pal.accent));
                ui.strong("Local Cache");
            });
            let thumb_bytes = ctrl.cache.thumbnails_size_bytes().unwrap_or(0);
            let export_bytes = ctrl.cache.export_cache_size_bytes().unwrap_or(0);
            let total_bytes = thumb_bytes + export_bytes;
            ui.label(format!(
                "Thumbnails: {:.2} MB · Exports: {:.2} MB · Total: {:.2} MB",
                thumb_bytes as f64 / (1024.0 * 1024.0),
                export_bytes as f64 / (1024.0 * 1024.0),
                total_bytes as f64 / (1024.0 * 1024.0)
            ));
            ui.horizontal(|ui| {
                if ui.button("Clear Thumbnails").clicked() {
                    match ctrl.cache.clear_thumbnails() {
                        Ok(freed) => {
                            ctrl.status_message = format!("Cleared {:.2} MB thumbnails", freed as f64 / (1024.0 * 1024.0));
                        }
                        Err(e) => ctrl.status_message = format!("Cache clear error: {e}"),
                    }
                }
                if ui.button("Clear Export Cache").clicked() {
                    match ctrl.cache.clear_export_cache() {
                        Ok(freed) => {
                            ctrl.status_message = format!("Cleared {:.2} MB export cache", freed as f64 / (1024.0 * 1024.0));
                        }
                        Err(e) => ctrl.status_message = format!("Cache clear error: {e}"),
                    }
                }
                if ui
                    .add(
                        egui::Button::new(RichText::new("Clear All").color(egui::Color32::WHITE))
                            .fill(pal.danger_fill)
                            .stroke(egui::Stroke::NONE)
                            .corner_radius(6.0),
                    )
                    .clicked()
                {
                    match ctrl.cache.clear_all() {
                        Ok(freed) => {
                            ctrl.status_message = format!("Cleared {:.2} MB total cache", freed as f64 / (1024.0 * 1024.0));
                        }
                        Err(e) => ctrl.status_message = format!("Cache clear error: {e}"),
                    }
                }
            });

            ui.separator();
            ui.label(
                RichText::new(format!("Config file: {}", ctrl.paths.config_file.display()))
                    .small()
                    .weak(),
            );
            ui.add_space(6.0);
            if ui.button("Close").clicked() {
                close_now = true;
            }
        });

    if dirty {
        ctrl.save_config();
    }
    if close_now {
        ctrl.settings_open = false;
    }
}

/// Concise About & Open Source Licenses modal.
pub fn show_about_dialog(
    ctrl: &mut EditorController,
    app_icon: Option<&egui::TextureHandle>,
    ctx: &egui::Context,
) {
    if !ctrl.about_open {
        return;
    }
    let pal = Palette::for_theme(ctrl.config.theme);
    let mut close_now = false;
    egui::Window::new("About Mosyn Studio")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_min_width(390.0);
            ui.horizontal(|ui| {
                if let Some(tex) = app_icon {
                    ui.add(
                        egui::Image::new((tex.id(), egui::vec2(52.0, 52.0)))
                            .corner_radius(10.0),
                    );
                    ui.add_space(6.0);
                }
                ui.vertical(|ui| {
                    ui.heading(format!("Mosyn Studio v{}", env!("CARGO_PKG_VERSION")));
                    ui.label("Clean-room motion graphics desktop editor written in pure Rust.");
                });
            });
            ui.label(
                RichText::new("Linear Color Space | Premultiplied Alpha | 29 Blend Modes | Zero-Copy wgpu")
                    .size(11.5)
                    .color(pal.text_secondary),
            );
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(icons::glyph_colored(code::KEYBOARD, 13.5, pal.accent));
                ui.strong("Keyboard Shortcuts");
            });
            ui.monospace("Space        Play / Pause");
            ui.monospace("J / K / L    Reverse / Pause / Forward");
            ui.monospace("Left / Right Step 1 frame");
            ui.monospace("Up / Down    Jump to layer end / start");
            ui.monospace("F11          Fullscreen preview (Esc exits)");
            ui.monospace("Ctrl+Z / Y   Undo / Redo");
            ui.monospace("Ctrl+O       Open .dmproj project");
            ui.monospace("Ctrl+S       Save .dmproj bundle");
            ui.monospace("Ctrl+C / V   Copy / Paste selected keyframe");
            ui.monospace("Ctrl+D       Duplicate layer");
            ui.monospace("Delete       Delete selected KF / layer");
            ui.separator();
            ui.strong("Open Source Dependencies");
            egui::ScrollArea::vertical().max_height(130.0).show(ui, |ui| {
                for line in [
                    "eframe / egui / egui-wgpu (MIT / Apache-2.0)",
                    "wgpu / naga (MIT / Apache-2.0)",
                    "lyon_tessellation (MIT / Apache-2.0)",
                    "ab_glyph (Apache-2.0)",
                    "cpal (Apache-2.0)",
                    "serde / serde_json / toml (MIT / Apache-2.0)",
                    "zip (MIT)",
                    "directories (MIT / Apache-2.0)",
                    "rfd (MIT)",
                    "uuid / thiserror / bytemuck / pollster (MIT / Apache-2.0)",
                    "FFmpeg CLI (external user-installed tool)",
                    "Curated Fonts (SIL OFL 1.1): Inter, Plus Jakarta Sans, DM Sans, Outfit, Bebas Neue, Oswald, Space Grotesk, Syne, Playfair Display, DM Serif Display, Caveat, Dancing Script, JetBrains Mono, Space Mono",
                ] {
                    ui.label(RichText::new(format!("• {line}")).small());
                }
            });
            ui.add_space(8.0);
            if ui.button("Close").clicked() {
                close_now = true;
            }
        });

    if close_now {
        ctrl.about_open = false;
    }
}
