use std::collections::HashSet;
use std::io::Cursor;
use std::path::Path;

use dm_core::{Color, SceneElementType};
use dm_media::{
    collect_scene_audio_clips, start_export, ExportContainer, ExportEffectAsset, ExportSettings,
    SceneMediaLoader,
};
use dm_render::OffscreenRenderer;
use dm_storage::atomic_write_bytes;
use egui::{self, RichText};

use crate::icons::{self, code};
use crate::state::EditorController;
use crate::theme::Palette;

/// Collects the exact same effect registry entries and font payloads used by live preview
/// so both video export and single-frame PNG export preserve full visual parity.
fn collect_export_assets(ctrl: &EditorController) -> (Vec<ExportEffectAsset>, Vec<(String, Vec<u8>)>) {
    let effects = ctrl
        .effect_registry
        .iter()
        .map(|loaded| ExportEffectAsset {
            schema: loaded.schema.clone(),
            wgsl_source: loaded.wgsl_source.clone(),
        })
        .collect();
    let mut fonts: Vec<(String, Vec<u8>)> = Vec::new();
    let mut seen_keys = HashSet::new();
    let mut default_bytes: Option<Vec<u8>> = None;
    collect_fonts_recursive(
        &ctrl.scene,
        &ctrl.font_manager,
        &mut seen_keys,
        &mut default_bytes,
        &mut fonts,
    );
    if default_bytes.is_none() {
        if let Some(def) = ctrl.font_manager.find_font("Segoe UI", "Regular") {
            default_bytes = ctrl.font_manager.read_font_bytes(def).ok();
        }
    }
    if let Some(db) = default_bytes {
        fonts.push(("__default__".to_string(), db));
    }
    (effects, fonts)
}

fn collect_fonts_recursive(
    scene: &dm_core::Scene,
    font_manager: &dm_storage::FontManager,
    seen_keys: &mut HashSet<String>,
    default_bytes: &mut Option<Vec<u8>>,
    fonts: &mut Vec<(String, Vec<u8>)>,
) {
    for el in &scene.elements {
        if let Some(nested) = el.nested_scene.as_deref() {
            collect_fonts_recursive(nested, font_manager, seen_keys, default_bytes, fonts);
        }
        if el.element_type != SceneElementType::Text {
            continue;
        }
        if let Some(txt) = &el.text {
            let fk = format!(
                "{}::{}",
                txt.font_family.to_lowercase(),
                txt.font_style.to_lowercase()
            );
            if seen_keys.insert(fk.clone()) {
                if let Some(entry) = font_manager.find_font(&txt.font_family, &txt.font_style) {
                    if let Ok(bytes) = font_manager.read_font_bytes(entry) {
                        if default_bytes.is_none() {
                            *default_bytes = Some(bytes.clone());
                        }
                        fonts.push((fk, bytes));
                    }
                }
            }
        }
    }
}

/// Builds a tidy default PNG filename for the current playhead frame.
pub fn default_frame_png_filename(title: &str, playhead_ms: f64, fps: f64) -> String {
    let slug: String = title
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let clean_slug = slug.trim_matches('_');
    let stem = if clean_slug.is_empty() {
        "mosyn_frame"
    } else {
        clean_slug
    };
    let frame_num = ((playhead_ms.max(0.0) / 1000.0) * fps.max(1.0)).round() as i64;
    format!("{stem}_frame_{frame_num:04}.png")
}

/// Renders a lightweight aspect-correct thumbnail PNG (max side 360px) for the Dashboard
/// card using the same offscreen renderer, effects, fonts, and media textures as live preview.
pub fn render_project_thumbnail(ctrl: &EditorController, out_path: &Path) -> Result<(), String> {
    let scene = &ctrl.scene;
    let src_w = scene.width.max(1) as f32;
    let src_h = scene.height.max(1) as f32;
    let max_side = 360.0_f32;
    let scale = (max_side / src_w.max(src_h)).min(1.0);
    let w = (((src_w * scale).round() as u32).max(64) / 2) * 2;
    let h = (((src_h * scale).round() as u32).max(64) / 2) * 2;

    let (effects, fonts) = collect_export_assets(ctrl);
    let mut renderer = OffscreenRenderer::new_headless().map_err(|e| e.to_string())?;
    for fx in &effects {
        renderer.register_effect_lazy(fx.schema.clone(), fx.wgsl_source.clone());
    }
    for (k, bytes) in &fonts {
        renderer.register_font_bytes(k.clone(), bytes.clone());
    }

    let mut media_loader = SceneMediaLoader::default();
    let project_dir = ctrl.active_bundle_path.as_deref().and_then(Path::parent);
    media_loader.sync_scene_media_textures(&mut renderer, scene, ctrl.playhead_ms, project_dir);

    renderer
        .render_scene(scene, ctrl.playhead_ms, w, h)
        .map_err(|e| e.to_string())?;
    let rgba = renderer
        .readback_linear_srgb_straight_rgba8()
        .map_err(|e| e.to_string())?;

    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(Cursor::new(&mut png_bytes), w, h);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&rgba).map_err(|e| e.to_string())?;
    }
    atomic_write_bytes(out_path, &png_bytes).map_err(|e| e.to_string())
}

/// Renders the current playhead frame via the headless offscreen compositor,
/// converts `Rgba16Float` linear premultiplied to straight sRGB `RGBA8`, and saves atomically as PNG.
pub fn export_current_frame_png(
    ctrl: &mut EditorController,
    out_path: &Path,
    transparent_bg: bool,
) -> Result<(), String> {
    let mut scene = ctrl.scene.clone();
    if transparent_bg {
        scene.background = Color::TRANSPARENT;
    }
    let width = scene.width.max(1);
    let height = scene.height.max(1);
    let (effects, fonts) = collect_export_assets(ctrl);

    let mut renderer =
        OffscreenRenderer::new_headless().map_err(|e| format!("Headless GPU init failed: {e}"))?;
    for fx in effects {
        renderer.register_effect_lazy(fx.schema, fx.wgsl_source);
    }
    for (key, bytes) in fonts {
        renderer.register_font_bytes(key, bytes);
    }

    let mut media_loader = SceneMediaLoader::default();
    let project_dir = ctrl.active_bundle_path.as_deref().and_then(Path::parent);
    media_loader.sync_scene_media_textures(&mut renderer, &scene, ctrl.playhead_ms, project_dir);

    renderer
        .render_scene(&scene, ctrl.playhead_ms, width, height)
        .map_err(|e| format!("Frame render failed: {e}"))?;
    let rgba = renderer
        .readback_linear_srgb_straight_rgba8()
        .map_err(|e| format!("Frame readback failed: {e}"))?;

    let mut png_bytes = Vec::new();
    {
        let cursor = Cursor::new(&mut png_bytes);
        let mut encoder = png::Encoder::new(cursor, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("PNG header error: {e}"))?;
        writer
            .write_image_data(&rgba)
            .map_err(|e| format!("PNG encode error: {e}"))?;
    }

    atomic_write_bytes(out_path, &png_bytes)
        .map_err(|e| format!("Failed to write PNG file: {e}"))?;
    Ok(())
}

/// Opens a Save File dialog (`*.png`) and exports the current playhead frame as PNG.
pub fn prompt_and_export_current_frame_png(ctrl: &mut EditorController) {
    let default_name = default_frame_png_filename(
        &ctrl.scene.title,
        ctrl.playhead_ms,
        ctrl.scene.fps(),
    );
    let Some(out_path) = rfd::FileDialog::new()
        .set_file_name(default_name)
        .add_filter("PNG Image", &["png"])
        .save_file()
    else {
        return;
    };

    let transparent = ctrl.export_png_transparent;
    let file_label = out_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| out_path.display().to_string());
    match export_current_frame_png(ctrl, &out_path, transparent) {
        Ok(()) => {
            let mode = if transparent { "transparent alpha" } else { "solid background" };
            let msg = format!("Exported frame to '{file_label}' ({mode})");
            ctrl.status_message = msg.clone();
            ctrl.export_frame_status = Some((true, msg));
        }
        Err(err) => {
            let msg = format!("PNG export failed: {err}");
            ctrl.status_message = msg.clone();
            ctrl.export_frame_status = Some((false, msg));
        }
    }
}

/// Export dialog with format/resolution/FPS/quality options, progress bar, cancel, and open-folder.
pub fn show_export_dialog(ctrl: &mut EditorController, ctx: &egui::Context) {
    if !ctrl.export_open {
        return;
    }
    let pal = Palette::for_theme(ctrl.config.theme);

    // Poll background export progress non-blockingly.
    if let Some(handle) = &ctrl.export_handle {
        while let Ok(prog) = handle.rx.try_recv() {
            let finished = prog.done;
            ctrl.export_progress = Some(prog);
            if finished {
                ctrl.export_handle = None;
                break;
            }
        }
        ctx.request_repaint();
    }

    let mut close_now = false;
    let is_running = ctrl.export_handle.is_some();

    egui::Window::new("Export Project")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_min_width(380.0);
            egui::Grid::new("export_grid")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Format");
                    egui::ComboBox::from_id_salt("exp_fmt")
                        .selected_text(ctrl.export_format.label())
                        .show_ui(ui, |ui| {
                            for fmt in ExportContainer::ALL {
                                ui.selectable_value(&mut ctrl.export_format, fmt, fmt.label());
                            }
                        });
                    ui.end_row();

                    if ctrl.export_format != ExportContainer::M4aAudio {
                        ui.label("Resolution");
                        ui.horizontal(|ui| {
                            ui.add(egui::DragValue::new(&mut ctrl.export_width).range(64..=3840).suffix("w"));
                            ui.add(egui::DragValue::new(&mut ctrl.export_height).range(64..=2160).suffix("h"));
                        });
                        ui.end_row();

                        ui.label("FPS");
                        ui.add(egui::DragValue::new(&mut ctrl.export_fps).range(1.0..=120.0).speed(1.0));
                        ui.end_row();

                        if matches!(ctrl.export_format, ExportContainer::Mp4H264 | ExportContainer::WebmVp9) {
                            ui.label("Quality (CRF)");
                            ui.add(egui::Slider::new(&mut ctrl.export_crf, 15..=40));
                            ui.end_row();
                        }
                    } else {
                        ui.label("Audio Bitrate");
                        ui.add(egui::Slider::new(&mut ctrl.export_bitrate_kbps, 96..=320).suffix(" kbps"));
                        ui.end_row();
                    }

                    ui.label("Output");
                    ui.horizontal(|ui| {
                        let display = ctrl
                            .export_path
                            .as_ref()
                            .map(|p| p.display().to_string())
                            .unwrap_or_else(|| "(Choose file...)".to_string());
                        ui.label(egui::RichText::new(display).small());
                        if !is_running
                            && icons::icon_text_button(
                                ui,
                                code::FOLDER_OPEN,
                                "Browse...",
                                "Choose export path",
                            )
                            .clicked()
                        {
                            let ext = ctrl.export_format.extension();
                            if let Some(p) = rfd::FileDialog::new()
                                .set_file_name(format!("export.{ext}"))
                                .add_filter(ctrl.export_format.label(), &[ext])
                                .save_file()
                            {
                                ctrl.export_path = Some(p);
                            }
                        }
                    });
                    ui.end_row();
                });

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.checkbox(
                    &mut ctrl.export_png_transparent,
                    "Transparent background (PNG alpha)",
                );
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if !is_running
                    && icons::icon_text_button(
                        ui,
                        code::IMAGE,
                        "Export Current Frame (PNG)",
                        "Save the frame at the current playhead as straight-alpha sRGB PNG (Ctrl+Shift+E)",
                    )
                    .clicked()
                {
                    prompt_and_export_current_frame_png(ctrl);
                }
                ui.label(RichText::new("Ctrl+Shift+E").small().monospace().color(pal.text_muted));
            });
            if let Some((ok, msg)) = &ctrl.export_frame_status {
                ui.colored_label(if *ok { pal.success } else { pal.danger }, msg);
            }

            if let Some(prog) = &ctrl.export_progress {
                ui.add_space(10.0);
                let frac = if prog.total_frames > 0 {
                    prog.frame as f32 / prog.total_frames as f32
                } else {
                    0.0
                };
                ui.add(egui::ProgressBar::new(frac).show_percentage());
                if let Some(err) = &prog.error {
                    ui.colored_label(pal.danger, err);
                } else if prog.cancelled {
                    ui.colored_label(pal.warning, "Export cancelled.");
                } else if prog.done {
                    ui.colored_label(pal.success, "Export completed.");
                } else {
                    ui.label(format!("Rendering frame {} / {}", prog.frame, prog.total_frames));
                }
            }

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if is_running {
                    if ui.button("Cancel Export").clicked() {
                        if let Some(h) = &ctrl.export_handle {
                            h.cancel();
                        }
                    }
                } else {
                    let can_start = ctrl.export_path.is_some();
                    if ui
                        .add_enabled(
                            can_start,
                            egui::Button::new(
                                RichText::new("Export Video")
                                    .strong()
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(pal.accent_fill)
                            .stroke(egui::Stroke::NONE)
                            .min_size(egui::vec2(104.0, 28.0))
                            .corner_radius(6.0),
                        )
                        .clicked()
                    {
                        if let Some(out_path) = ctrl.export_path.clone() {
                            let project_dir = ctrl
                                .active_bundle_path
                                .as_deref()
                                .and_then(Path::parent)
                                .map(Path::to_path_buf);
                            let audio_clips =
                                collect_scene_audio_clips(&ctrl.scene, project_dir.as_deref());
                            let audio_path = audio_clips.first().map(|c| c.path.clone());
                            let (effects, fonts) = collect_export_assets(ctrl);
                            let settings = ExportSettings {
                                format: ctrl.export_format,
                                output_path: out_path,
                                width: ctrl.export_width,
                                height: ctrl.export_height,
                                fps: ctrl.export_fps,
                                crf: ctrl.export_crf,
                                bitrate_kbps: ctrl.export_bitrate_kbps,
                                audio_path,
                                audio_clips,
                                project_dir,
                                duration_ms: ctrl.scene.total_time_ms,
                                effects,
                                fonts,
                            };
                            ctrl.export_progress = None;
                            ctrl.export_handle = Some(start_export(ctrl.scene.clone(), settings));
                        }
                    }
                    if let Some(out_path) = &ctrl.export_path {
                        if ui.button("Open Folder").clicked() {
                            if let Some(parent) = out_path.parent() {
                                #[cfg(windows)]
                                {
                                    let _ = dm_media::hidden_command("explorer").arg(parent).spawn();
                                }
                            }
                        }
                    }
                    if ui.button("Export XML Template").clicked() {
                        let slug = ctrl.scene.title.replace(' ', "_").to_lowercase();
                        if let Some(p) = rfd::FileDialog::new()
                            .set_file_name(format!("{slug}.xml"))
                            .add_filter("Mosyn XML Template", &["xml"])
                            .save_file()
                        {
                            ctrl.export_xml_template_path(&p);
                        }
                    }
                    if ui.button("Close").clicked() {
                        close_now = true;
                    }
                }
            });
        });

    if close_now {
        ctrl.export_open = false;
    }
}
