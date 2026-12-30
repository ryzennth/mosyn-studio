use std::sync::Arc;

use dm_core::{
    Drawing, DrawingStroke, DrawingTool, Keyframe, SceneElement, SceneElementType, StrokePoint,
    Vec2, Vec3,
};
use dm_media::SceneMediaLoader;
use dm_render::OffscreenRenderer;
use dm_storage::EffectRegistry;
use egui::{self, Color32, Pos2, Rect, Sense, Stroke, TextureId, Vec2 as EguiVec2};

use crate::icons::{self, code};
use crate::layer_menu::{
    apply_layer_menu_action, estimate_layer_half_size, show_layer_context_menu, LayerMenuAction,
};
use crate::state::{CanvasDragState, CanvasHandle, EditorController};
use crate::theme::Palette;

/// Owns the shared zero-copy GPU renderer (`egui-wgpu`) and registered preview `TextureId`.
pub struct GpuViewportBridge {
    renderer: OffscreenRenderer,
    media_loader: SceneMediaLoader,
    render_state: egui_wgpu::RenderState,
    tex_id: Option<TextureId>,
    tex_size: (u32, u32),
    last_sample: Option<((u32, u32), dm_core::Color)>,
}

impl GpuViewportBridge {
    pub fn new(render_state: &egui_wgpu::RenderState, registry: &EffectRegistry) -> Self {
        let mut renderer = OffscreenRenderer::from_device(
            Arc::new(render_state.device.clone()),
            Arc::new(render_state.queue.clone()),
        );
        for loaded in registry.iter() {
            // Lazy shader compilation: register metadata + WGSL source only; compile on first use.
            renderer.register_effect_lazy(loaded.schema.clone(), loaded.wgsl_source.clone());
        }
        Self {
            renderer,
            media_loader: SceneMediaLoader::default(),
            render_state: render_state.clone(),
            tex_id: None,
            tex_size: (0, 0),
            last_sample: None,
        }
    }

    /// Registers any newly loaded plugin effects lazily onto the shared GPU renderer.
    pub fn sync_effects(&mut self, registry: &EffectRegistry) {
        for loaded in registry.iter() {
            self.renderer
                .register_effect_lazy(loaded.schema.clone(), loaded.wgsl_source.clone());
        }
    }

    /// Samples exact linear->sRGB color from the rendered offscreen buffer at normalized UV `[0..1]`.
    pub fn sample_pixel_srgb(&mut self, u: f32, v: f32) -> Option<dm_core::Color> {
        let (w, h) = self.tex_size;
        if w == 0 || h == 0 {
            return None;
        }
        let px = ((u.clamp(0.0, 1.0) * (w - 1) as f32).round() as u32).min(w - 1);
        let py = ((v.clamp(0.0, 1.0) * (h - 1) as f32).round() as u32).min(h - 1);
        if let Some((coords, col)) = self.last_sample {
            if coords == (px, py) {
                return Some(col);
            }
        }
        let col = self.renderer.sample_pixel_srgb(u, v)?;
        self.last_sample = Some(((px, py), col));
        Some(col)
    }

    /// Renders `scene` into the offscreen ping-pong compositor and exposes a zero-copy [`TextureId`].
    pub fn render(&mut self, ctrl: &mut EditorController, target_w: u32, target_h: u32) -> Option<TextureId> {
        let w = target_w.clamp(64, 1920);
        let h = target_h.clamp(64, 1080);
        let reallocated = self.tex_size != (w, h) || self.tex_id.is_none();

        // Lazily register fonts (recursively across nested groups) and active media textures.
        sync_scene_fonts_recursive(
            &ctrl.scene,
            &ctrl.font_manager,
            &mut self.renderer,
        );
        if !self.renderer.has_font("__default__") {
            if let Some(def) = ctrl.font_manager.find_font("Segoe UI", "Regular") {
                if let Ok(bytes) = ctrl.font_manager.read_font_bytes(def) {
                    self.renderer.register_font_bytes("__default__".to_string(), bytes);
                }
            }
        }
        let project_dir = ctrl
            .active_bundle_path
            .as_deref()
            .and_then(std::path::Path::parent);
        self.media_loader.sync_scene_media_textures(
            &mut self.renderer,
            &ctrl.scene,
            ctrl.playhead_ms,
            project_dir,
        );

        if let Err(e) = self.renderer.render_scene(&ctrl.scene, ctrl.playhead_ms, w, h) {
            ctrl.status_message = format!("Render error: {e}");
            return self.tex_id;
        }
        self.last_sample = None;

        let Some(view) = self.renderer.present_srgb_view() else {
            return self.tex_id;
        };

        let mut egui_renderer = self.render_state.renderer.write();
        match self.tex_id {
            Some(id) if reallocated => {
                egui_renderer.update_egui_texture_from_wgpu_texture(
                    &self.render_state.device,
                    view,
                    wgpu::FilterMode::Linear,
                    id,
                );
                self.tex_size = (w, h);
            }
            None => {
                let id = egui_renderer.register_native_texture(
                    &self.render_state.device,
                    view,
                    wgpu::FilterMode::Linear,
                );
                self.tex_id = Some(id);
                self.tex_size = (w, h);
            }
            Some(_) => {} // Same texture handle, updated directly on GPU (zero-copy!).
        }
        self.tex_id
    }
}

impl Drop for GpuViewportBridge {
    fn drop(&mut self) {
        if let Some(id) = self.tex_id.take() {
            self.render_state.renderer.write().free_texture(&id);
        }
    }
}

/// Renders distraction-free Fullscreen Preview filling the entire viewport with a clean
/// floating transport bar (Play/Pause, scrubber, timecode, and Exit Fullscreen).
pub fn show_fullscreen_preview(
    ctrl: &mut EditorController,
    bridge: Option<&mut GpuViewportBridge>,
    ui: &mut egui::Ui,
) {
    let pal = Palette::for_theme(ctrl.config.theme);

    egui::Panel::bottom("fullscreen_transport")
        .resizable(false)
        .frame(
            egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(16, 18, 24, 240))
                .inner_margin(egui::Margin::symmetric(16, 9))
                .stroke(Stroke::new(0.75, pal.border)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                if icons::icon_button(ui, code::SKIP_BACK, 14.0, "Jump to Start").clicked() {
                    ctrl.playhead_ms = 0.0;
                    ctrl.audio_clock.seek_ms(0.0);
                }
                let play_icon = if ctrl.is_playing {
                    code::PAUSE
                } else {
                    code::PLAY
                };
                let play_btn = egui::Button::new(icons::glyph_colored(
                    play_icon,
                    15.0,
                    Color32::WHITE,
                ))
                .fill(pal.accent_fill)
                .stroke(Stroke::NONE)
                .min_size(EguiVec2::new(40.0, 28.0))
                .corner_radius(14.0);
                if ui
                    .add(play_btn)
                    .on_hover_text("Play / Pause (Space)")
                    .clicked()
                {
                    ctrl.is_playing = !ctrl.is_playing;
                    ctrl.playback_rate = 1.0;
                    ctrl.audio_clock.set_playing(ctrl.is_playing);
                    if ctrl.is_playing {
                        ctrl.audio_clock.seek_ms(ctrl.playhead_ms);
                    }
                }

                ui.monospace(
                    egui::RichText::new(EditorController::format_timecode(
                        ctrl.playhead_ms,
                        ctrl.scene.fps(),
                    ))
                    .size(12.5)
                    .color(pal.text_primary),
                );

                let total_ms = f64::from(ctrl.scene.total_time_ms.max(1));
                let mut t = ctrl.playhead_ms.clamp(0.0, total_ms);
                let slider_w = (ui.available_width() - 220.0).max(120.0);
                ui.spacing_mut().slider_width = slider_w;
                if ui
                    .add(egui::Slider::new(&mut t, 0.0..=total_ms).show_value(false))
                    .changed()
                {
                    ctrl.playhead_ms = t;
                    ctrl.timeline_reveal_playhead = true;
                    if ctrl.is_playing {
                        ctrl.audio_clock.seek_ms(t);
                    }
                }

                ui.monospace(
                    egui::RichText::new(EditorController::format_timecode(
                        total_ms,
                        ctrl.scene.fps(),
                    ))
                    .small()
                    .color(pal.text_muted),
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icons::icon_text_button(
                        ui,
                        code::CLOSE,
                        "Exit Fullscreen",
                        "Exit Fullscreen Preview (F11 / Esc)",
                    )
                    .clicked()
                    {
                        ctrl.set_fullscreen_preview(ui.ctx(), false);
                    }
                });
            });
        });

    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(Color32::from_rgb(8, 9, 12)))
        .show(ui, |ui| {
            let avail = ui.available_size();
            let (canvas_rect, resp) = ui.allocate_exact_size(avail, Sense::click());
            if resp.double_clicked() {
                ctrl.set_fullscreen_preview(ui.ctx(), false);
            } else if resp.clicked() {
                ctrl.is_playing = !ctrl.is_playing;
                ctrl.playback_rate = 1.0;
                ctrl.audio_clock.set_playing(ctrl.is_playing);
                if ctrl.is_playing {
                    ctrl.audio_clock.seek_ms(ctrl.playhead_ms);
                }
            }

            let scene_w = ctrl.scene.width.max(1) as f32;
            let scene_h = ctrl.scene.height.max(1) as f32;
            let fit_scale = ((canvas_rect.width() - 16.0) / scene_w)
                .min((canvas_rect.height() - 16.0) / scene_h)
                .max(0.05);
            let comp_size = EguiVec2::new(scene_w * fit_scale, scene_h * fit_scale);
            let comp_rect = Rect::from_center_size(canvas_rect.center(), comp_size);

            let render_w = (scene_w * fit_scale).clamp(160.0, scene_w.min(1920.0)) as u32;
            let render_h = (scene_h * fit_scale).clamp(90.0, scene_h.min(1080.0)) as u32;

            let painter = ui.painter_at(canvas_rect);
            painter.rect_filled(canvas_rect, 0.0, Color32::from_rgb(8, 9, 12));
            if let Some(b) = bridge {
                if let Some(tex_id) = b.render(ctrl, render_w, render_h) {
                    painter.image(
                        tex_id,
                        comp_rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
            } else {
                painter.rect_filled(comp_rect, 0.0, pal.bg_panel);
                painter.text(
                    comp_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "No GPU RenderState",
                    egui::FontId::proportional(14.0),
                    pal.text_secondary,
                );
            }
        });
}

/// Center GPU preview canvas with zoom (`Scroll`), pan (`Middle-Drag`), snap guides,
/// transform gizmo (`Drag` move, `Shift+Drag` shift all position keyframes), and playbar.
pub fn show_canvas(
    ctrl: &mut EditorController,
    bridge: Option<&mut GpuViewportBridge>,
    ui: &mut egui::Ui,
) {
    let pal = Palette::for_theme(ctrl.config.theme);

    // Balanced 3-zone Transport Bar anchored directly below the canvas.
    egui::Panel::bottom("canvas_playbar")
        .resizable(false)
        .frame(
            egui::Frame::new()
                .fill(pal.bg_panel)
                .inner_margin(egui::Margin::symmetric(12, 7))
                .stroke(Stroke::new(0.75, pal.border)),
        )
        .show(ui, |ui| {
            let total_w = ui.available_width();
            let row_h = 30.0;
            ui.allocate_ui_with_layout(
                EguiVec2::new(total_w, row_h),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    let center_w = 180.0;
                    let side_w = ((total_w - center_w) * 0.5).max(120.0);

                    // LEFT: Timecode MM:SS:FF / Total Duration
                    ui.allocate_ui_with_layout(
                        EguiVec2::new(side_w, row_h),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            egui::Frame::new()
                                .fill(pal.bg_deep)
                                .stroke(Stroke::new(0.75, pal.border))
                                .corner_radius(5.0)
                                .inner_margin(egui::Margin::symmetric(8, 3))
                                .show(ui, |ui| {
                                    ui.monospace(
                                        egui::RichText::new(EditorController::format_timecode(
                                            ctrl.playhead_ms,
                                            ctrl.scene.fps(),
                                        ))
                                        .strong()
                                        .size(12.5)
                                        .color(pal.text_primary),
                                    );
                                });
                            ui.label(
                                egui::RichText::new(format!(
                                    "/ {}",
                                    EditorController::format_timecode(
                                        f64::from(ctrl.scene.total_time_ms),
                                        ctrl.scene.fps()
                                    )
                                ))
                                .monospace()
                                .small()
                                .color(pal.text_muted),
                            );
                        },
                    );

                    // CENTER: Start · Prev KF · Play/Pause (Primary) · Next KF · Bookmark
                    ui.allocate_ui_with_layout(
                        EguiVec2::new(center_w, row_h),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 5.0;
                            if icons::icon_button(ui, code::SKIP_BACK, 13.5, "Jump to Start")
                                .clicked()
                            {
                                ctrl.playhead_ms = 0.0;
                                ctrl.is_playing = false;
                                ctrl.audio_clock.set_playing(false);
                            }
                            if icons::icon_button(
                                ui,
                                code::CHEVRON_LEFT,
                                14.0,
                                "Previous Keyframe (or frame step)",
                            )
                            .clicked()
                            {
                                ctrl.jump_to_prev_keyframe(None);
                            }

                            let play_icon = if ctrl.is_playing {
                                code::PAUSE
                            } else {
                                code::PLAY
                            };
                            let play_btn = egui::Button::new(icons::glyph_colored(
                                play_icon,
                                15.0,
                                Color32::WHITE,
                            ))
                            .fill(pal.accent_fill)
                            .stroke(Stroke::NONE)
                            .min_size(EguiVec2::new(38.0, 28.0))
                            .corner_radius(14.0);
                            if ui
                                .add(play_btn)
                                .on_hover_text("Play / Pause (Space, J/K/L)")
                                .clicked()
                            {
                                ctrl.is_playing = !ctrl.is_playing;
                                ctrl.playback_rate = 1.0;
                                ctrl.audio_clock.set_playing(ctrl.is_playing);
                                if ctrl.is_playing {
                                    ctrl.audio_clock.seek_ms(ctrl.playhead_ms);
                                }
                            }

                            if icons::icon_button(
                                ui,
                                code::CHEVRON_RIGHT,
                                14.0,
                                "Next Keyframe (or frame step)",
                            )
                            .clicked()
                            {
                                ctrl.jump_to_next_keyframe(None);
                            }

                            let has_bm = ctrl.has_bookmark_near_playhead().is_some();
                            let bm_icon = if has_bm {
                                code::BOOKMARK_CHECK
                            } else {
                                code::BOOKMARK_PLUS
                            };
                            if icons::icon_toggle(
                                ui,
                                bm_icon,
                                13.5,
                                has_bm,
                                pal.warning,
                                "Toggle Bookmark at Playhead",
                            )
                            .clicked()
                            {
                                ctrl.toggle_bookmark_at_playhead();
                            }
                        },
                    );

                    // RIGHT: Snap · Zoom Out · % · Zoom In · Fit · Fullscreen Preview
                    ui.allocate_ui_with_layout(
                        EguiVec2::new(side_w, row_h),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            if icons::icon_toggle(
                                ui,
                                code::EXPAND,
                                13.0,
                                ctrl.fullscreen_preview,
                                pal.accent_fill,
                                "Fullscreen Preview (F11 / Esc to exit)",
                            )
                            .clicked()
                            {
                                let next = !ctrl.fullscreen_preview;
                                ctrl.set_fullscreen_preview(ui.ctx(), next);
                            }
                            if icons::icon_button(
                                ui,
                                code::MAXIMIZE,
                                13.0,
                                "Fit Canvas (Reset Zoom & Pan)",
                            )
                            .clicked()
                            {
                                ctrl.viewport.zoom = 1.0;
                                ctrl.viewport.pan = Vec2::ZERO;
                            }
                            if icons::icon_button(ui, code::ZOOM_IN, 13.0, "Zoom In").clicked() {
                                ctrl.viewport.zoom = (ctrl.viewport.zoom * 1.2).clamp(0.15, 6.0);
                            }
                            ui.label(
                                egui::RichText::new(format!("{:.0}%", ctrl.viewport.zoom * 100.0))
                                    .monospace()
                                    .small()
                                    .color(pal.text_muted),
                            );
                            if icons::icon_button(ui, code::ZOOM_OUT, 13.0, "Zoom Out").clicked() {
                                ctrl.viewport.zoom = (ctrl.viewport.zoom / 1.2).clamp(0.15, 6.0);
                            }
                            if icons::icon_toggle(
                                ui,
                                code::MAGNET,
                                13.0,
                                ctrl.viewport.snap_enabled,
                                pal.accent_fill,
                                "Toggle Snap Guides",
                            )
                            .clicked()
                            {
                                ctrl.viewport.snap_enabled = !ctrl.viewport.snap_enabled;
                            }
                        },
                    );
                },
            );
        });

    // Optional Group Breadcrumb Bar when editing inside a nested Group scene
    if !ctrl.group_nav_stack.is_empty() {
        egui::Panel::top("group_breadcrumb")
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(pal.bg_elevated)
                    .inner_margin(egui::Margin::symmetric(10, 4))
                    .stroke(Stroke::new(0.75, pal.accent)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if icons::icon_text_button(
                        ui,
                        code::CHEVRON_LEFT,
                        "Back",
                        "Return to parent scene",
                    )
                    .clicked()
                    {
                        ctrl.exit_group();
                    }
                    ui.separator();
                    let trail: Vec<String> = ctrl
                        .group_nav_stack
                        .iter()
                        .map(|(_, s, _)| s.title.clone())
                        .collect();
                    for name in trail {
                        ui.label(egui::RichText::new(name).small().color(pal.text_muted));
                        ui.label(icons::glyph_colored(code::CHEVRON_RIGHT, 11.0, pal.text_muted));
                    }
                    ui.label(
                        egui::RichText::new(&ctrl.scene.title)
                            .small()
                            .strong()
                            .color(pal.accent_text),
                    );
                });
            });
    }

    let avail = ui.available_size();
    let (canvas_rect, resp) = ui.allocate_exact_size(avail, Sense::click_and_drag());

    // Handle scroll zoom & middle-drag pan.
    if resp.hovered() {
        let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll_y.abs() > 0.1 {
            let factor = (scroll_y * 0.002).exp();
            ctrl.viewport.zoom = (ctrl.viewport.zoom * factor).clamp(0.15, 6.0);
        }
    }
    if resp.dragged_by(egui::PointerButton::Middle) {
        let d = resp.drag_delta();
        ctrl.viewport.pan.x += d.x;
        ctrl.viewport.pan.y += d.y;
    }

    // Compute fitted composition rect inside viewport.
    let scene_w = ctrl.scene.width.max(1) as f32;
    let scene_h = ctrl.scene.height.max(1) as f32;
    let fit_scale = ((canvas_rect.width() - 32.0) / scene_w)
        .min((canvas_rect.height() - 32.0) / scene_h)
        .max(0.05);
    let draw_scale = fit_scale * ctrl.viewport.zoom;
    let comp_size = EguiVec2::new(scene_w * draw_scale, scene_h * draw_scale);
    let comp_center = canvas_rect.center() + EguiVec2::new(ctrl.viewport.pan.x, ctrl.viewport.pan.y);
    let comp_rect = Rect::from_center_size(comp_center, comp_size);

    let painter = ui.painter_at(canvas_rect);
    painter.rect_filled(canvas_rect, 0.0, pal.bg_deep);

    // Render scene via zero-copy GPU texture.
    let quality_scale = ctrl.config.preview_scale.factor();
    let render_w = (scene_w * fit_scale * quality_scale).clamp(160.0, 1280.0) as u32;
    let render_h = (scene_h * fit_scale * quality_scale).clamp(90.0, 720.0) as u32;

    let mut bridge_opt = bridge;
    if let Some(b) = bridge_opt.as_deref_mut() {
        if let Some(tex_id) = b.render(ctrl, render_w, render_h) {
            painter.image(
                tex_id,
                comp_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }
    } else {
        painter.rect_filled(comp_rect, 0.0, pal.bg_panel);
        painter.text(
            comp_rect.center(),
            egui::Align2::CENTER_CENTER,
            "No GPU RenderState",
            egui::FontId::proportional(14.0),
            pal.text_secondary,
        );
    }

    painter.rect_stroke(
        comp_rect,
        0.0,
        Stroke::new(1.0, pal.border_strong),
        egui::StrokeKind::Outside,
    );

    // Eyedropper mode intercepts hover & click on the preview canvas before gizmos/selection.
    if let Some(target) = ctrl.eyedropper_active {
        let ptr_pos = ui.input(|i| i.pointer.latest_pos());
        if let Some(pos) = ptr_pos {
            if comp_rect.contains(pos) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                let u = ((pos.x - comp_rect.left()) / comp_rect.width().max(1.0)).clamp(0.0, 1.0);
                let v = ((pos.y - comp_rect.top()) / comp_rect.height().max(1.0)).clamp(0.0, 1.0);
                if let Some(b) = bridge_opt.as_deref_mut() {
                    ctrl.eyedropper_hover_color = b.sample_pixel_srgb(u, v);
                }
                let sampled = ctrl.eyedropper_hover_color.unwrap_or(ctrl.scene.background);
                let col32 = Color32::from_rgb(
                    (sampled.r.clamp(0.0, 1.0) * 255.0).round() as u8,
                    (sampled.g.clamp(0.0, 1.0) * 255.0).round() as u8,
                    (sampled.b.clamp(0.0, 1.0) * 255.0).round() as u8,
                );
                let hex = sampled.to_hex();
                let fg = ui.ctx().layer_painter(egui::LayerId::new(
                    egui::Order::Tooltip,
                    egui::Id::unique("eyedropper_swatch_tip"),
                ));
                let chip_pos = Pos2::new(pos.x + 16.0, pos.y + 16.0);
                let chip_rect = Rect::from_min_size(chip_pos, EguiVec2::new(118.0, 32.0));
                fg.rect_filled(chip_rect, 6.0, pal.bg_elevated);
                fg.rect_stroke(chip_rect, 6.0, Stroke::new(1.0, pal.border_strong), egui::StrokeKind::Inside);
                let sw = Rect::from_min_size(chip_pos + EguiVec2::new(6.0, 6.0), EguiVec2::splat(20.0));
                fg.rect_filled(sw, 4.0, col32);
                fg.rect_stroke(sw, 4.0, Stroke::new(1.0, Color32::WHITE), egui::StrokeKind::Inside);
                fg.text(
                    Pos2::new(sw.right() + 7.0, chip_rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    hex,
                    egui::FontId::monospace(11.5),
                    pal.text_primary,
                );
                if resp.clicked_by(egui::PointerButton::Primary) {
                    ctrl.apply_eyedropper_color(target, sampled);
                    ctrl.eyedropper_active = None;
                    ctrl.eyedropper_hover_color = None;
                }
            }
        }
        return;
    }

    // Pre-compute active bounding box handles (if selected & not drawing) so handle clicks/drags
    // take priority over body move and empty-canvas deselect.
    let mut handle_hovered_or_active = ctrl.viewport.bbox_drag.is_some();
    let mut bbox_render_info: Option<(
        u64,
        [Pos2; 4],
        [Pos2; 4],
        Pos2,
        Pos2,
        Pos2,
        f32,
        f32,
        f32,
        dm_core::SceneElement,
    )> = None;

    if !ctrl.draw_mode && ctrl.selected_elements.len() == 1 {
        if let Some(sel_id) = ctrl.primary_selection() {
            if let Some(el) = ctrl.scene.element(sel_id).cloned() {
                if el.element_type != SceneElementType::Audio {
                    let local_t = el.local_time_ms(ctrl.playhead_ms);
                    let (base_hw, base_hh) = estimate_layer_half_size(&ctrl.scene, &el, local_t);
                    let world = ctrl
                        .scene
                        .resolve_world_matrix(sel_id, ctrl.playhead_ms)
                        .unwrap_or(dm_core::Mat4::IDENTITY);
                    let to_screen = |pt: Vec2| {
                        Pos2::new(
                            comp_rect.center().x + pt.x * draw_scale,
                            comp_rect.center().y + pt.y * draw_scale,
                        )
                    };
                    let corners = [
                        to_screen(world.transform_point_2d(Vec2::new(-base_hw, -base_hh))),
                        to_screen(world.transform_point_2d(Vec2::new(base_hw, -base_hh))),
                        to_screen(world.transform_point_2d(Vec2::new(base_hw, base_hh))),
                        to_screen(world.transform_point_2d(Vec2::new(-base_hw, base_hh))),
                    ];
                    let mid = |a: Pos2, b: Pos2| Pos2::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
                    let edges = [
                        mid(corners[0], corners[1]), // Top
                        mid(corners[1], corners[2]), // Right
                        mid(corners[2], corners[3]), // Bottom
                        mid(corners[3], corners[0]), // Left
                    ];
                    let center_scr = to_screen(world.transform_point_2d(Vec2::ZERO));
                    let top_dir = {
                        let v = edges[0] - center_scr;
                        let len = v.length();
                        if len > 1e-3 {
                            v / len
                        } else {
                            EguiVec2::new(0.0, -1.0)
                        }
                    };
                    let rot_handle = edges[0] + top_dir * 26.0;
                    // World X-axis rotation angle in radians
                    let p0 = world.transform_point_2d(Vec2::ZERO);
                    let px = world.transform_point_2d(Vec2::new(1.0, 0.0));
                    let world_rot_rad = (px.y - p0.y).atan2(px.x - p0.x);

                    let ptr_latest = ui.input(|i| i.pointer.latest_pos());
                    let handle_thresh = if ctrl.config.touch_friendly_targets { 22.0 } else { 10.0 };
                    if let Some(p) = ptr_latest {
                        if (p - rot_handle).length() <= handle_thresh + 1.0
                            || corners.iter().any(|c| (p - *c).length() <= handle_thresh)
                            || edges.iter().any(|e| (p - *e).length() <= handle_thresh)
                        {
                            handle_hovered_or_active = true;
                        }
                    }

                    bbox_render_info = Some((
                        sel_id,
                        corners,
                        edges,
                        center_scr,
                        edges[0],
                        rot_handle,
                        world_rot_rad,
                        base_hw,
                        base_hh,
                        el,
                    ));
                }
            }
        }
    }

    // Combined bounding box & synchronized highlight for multi-selection (>1 layer selected)
    let mut multi_drag_active = false;
    if !ctrl.draw_mode && ctrl.selected_elements.len() > 1 {
        let mut union_rect: Option<Rect> = None;
        for &sid in &ctrl.selected_elements {
            if let Some(el) = ctrl.scene.element(sid) {
                if el.hidden || el.element_type == SceneElementType::Audio {
                    continue;
                }
                let lt = el.local_time_ms(ctrl.playhead_ms);
                let (bhw, bhh) = estimate_layer_half_size(&ctrl.scene, el, lt);
                let world = ctrl
                    .scene
                    .resolve_world_matrix(sid, ctrl.playhead_ms)
                    .unwrap_or(dm_core::Mat4::IDENTITY);
                let to_scr = |pt: Vec2| {
                    Pos2::new(
                        comp_rect.center().x + pt.x * draw_scale,
                        comp_rect.center().y + pt.y * draw_scale,
                    )
                };
                let pts = [
                    to_scr(world.transform_point_2d(Vec2::new(-bhw, -bhh))),
                    to_scr(world.transform_point_2d(Vec2::new(bhw, -bhh))),
                    to_scr(world.transform_point_2d(Vec2::new(bhw, bhh))),
                    to_scr(world.transform_point_2d(Vec2::new(-bhw, bhh))),
                ];
                let r = Rect::from_points(&pts);
                painter.rect_stroke(
                    r,
                    0.0,
                    Stroke::new(1.0, Color32::from_rgba_unmultiplied(pal.accent.r(), pal.accent.g(), pal.accent.b(), 130)),
                    egui::StrokeKind::Outside,
                );
                union_rect = Some(match union_rect {
                    Some(u) => u.union(r),
                    None => r,
                });
            }
        }
        if let Some(ub) = union_rect {
            painter.rect_stroke(ub, 0.0, Stroke::new(1.75, pal.accent), egui::StrokeKind::Outside);
            if resp.dragged_by(egui::PointerButton::Primary) {
                let d = resp.drag_delta();
                if d.length() > 0.01 {
                    let dx = d.x / draw_scale.max(1e-4);
                    let dy = d.y / draw_scale.max(1e-4);
                    let mut edits = Vec::new();
                    for &sid in &ctrl.selected_elements {
                        if let Some(before) = ctrl.scene.element(sid).cloned() {
                            if before.element_type == SceneElementType::Audio {
                                continue;
                            }
                            let mut after = before.clone();
                            let lt = after.local_time_ms(ctrl.playhead_ms);
                            if after.transform.location.is_animated() {
                                let cur = after.transform.location.evaluate(lt);
                                let _ = after.transform.location.set_keyframe(
                                    Keyframe::new(Vec3::new(cur.x + dx, cur.y + dy, cur.z), lt),
                                    15.0,
                                );
                            } else {
                                after.transform.location.value.x += dx;
                                after.transform.location.value.y += dy;
                            }
                            edits.push((before, after));
                        }
                    }
                    if !edits.is_empty() {
                        ctrl.commit_batch_edit("Move Selection", edits);
                        multi_drag_active = true;
                    }
                }
            }
        }
    }

    // Right-click on canvas selects layer under cursor (preserving multi-selection if already selected)
    if resp.secondary_clicked() {
        if let Some(ptr) = resp.interact_pointer_pos() {
            let scene_pt = Vec2::new(
                (ptr.x - comp_rect.center().x) / draw_scale.max(1e-4),
                (ptr.y - comp_rect.center().y) / draw_scale.max(1e-4),
            );
            if let Some(hit_id) = hit_test_layer_at(&ctrl.scene, ctrl.playhead_ms, scene_pt) {
                if !ctrl.is_selected(hit_id) {
                    ctrl.select_only(hit_id);
                }
            } else {
                ctrl.deselect_layer();
            }
        }
    }
    let mut canvas_menu_action: Option<LayerMenuAction> = None;
    if let Some(sel_id) = ctrl.primary_selection() {
        let sel_cnt = ctrl.selected_elements.len().max(1);
        if let Some((layer_idx, el_snap)) = ctrl
            .scene
            .elements
            .iter()
            .enumerate()
            .find(|(_, e)| e.id == sel_id)
            .map(|(i, e)| (i, e.clone()))
        {
            resp.context_menu(|ui| {
                if let Some(act) = show_layer_context_menu(ui, &el_snap, layer_idx, ctrl.scene.elements.len(), sel_cnt, pal) {
                    canvas_menu_action = Some(act);
                }
            });
        }
    }
    if let Some(act) = canvas_menu_action {
        apply_layer_menu_action(ctrl, act);
    }

    // Hit-test layers for click-to-select (supports Ctrl/Shift multi-select) / empty-canvas deselect
    if !ctrl.draw_mode && !handle_hovered_or_active && resp.clicked_by(egui::PointerButton::Primary) {
        if let Some(ptr) = resp.interact_pointer_pos() {
            let scene_pt = Vec2::new(
                (ptr.x - comp_rect.center().x) / draw_scale.max(1e-4),
                (ptr.y - comp_rect.center().y) / draw_scale.max(1e-4),
            );
            if let Some(hit_id) = hit_test_layer_at(&ctrl.scene, ctrl.playhead_ms, scene_pt) {
                let (c_held, s_held) = ui.input(|i| (i.modifiers.ctrl || i.modifiers.command, i.modifiers.shift));
                ctrl.handle_layer_click(hit_id, c_held, s_held);
            } else {
                ctrl.deselect_layer();
            }
        }
    }

    // Gizmo: drag selected layer position (Shift+Drag shifts all position keyframes).
    ctrl.viewport.active_snap_x = None;
    ctrl.viewport.active_snap_y = None;

    if !multi_drag_active && ctrl.selected_elements.len() == 1 {
    if let Some(sel_id) = ctrl.primary_selection() {
        if let Some(el) = ctrl.scene.element(sel_id).cloned() {
            let local_t = el.local_time_ms(ctrl.playhead_ms);
            let loc = el.transform.location.evaluate(local_t);
            let gizmo_pos = Pos2::new(
                comp_rect.center().x + loc.x * draw_scale,
                comp_rect.center().y + loc.y * draw_scale,
            );
            let shift_held = ui.input(|i| i.modifiers.shift);

            if resp.double_clicked() {
                if el.element_type == SceneElementType::Text {
                    ctrl.inspector_tab = crate::state::InspectorTab::Text;
                } else if el.element_type == SceneElementType::Scene && el.nested_scene.is_some() {
                    ctrl.enter_group(el.id);
                }
            }

            if ctrl.draw_mode && el.element_type == SceneElementType::Drawing {
                if let Some(ptr) = resp.interact_pointer_pos() {
                    let scene_pt = Vec2::new(
                        (ptr.x - comp_rect.center().x) / draw_scale.max(1e-4),
                        (ptr.y - comp_rect.center().y) / draw_scale.max(1e-4),
                    );
                    if resp.drag_started_by(egui::PointerButton::Primary) {
                        ctrl.draw_before_el = Some(el.clone());
                        ctrl.active_stroke_pts.clear();
                        ctrl.active_stroke_pts.push(StrokePoint {
                            position: scene_pt,
                            pressure: 1.0,
                            time_ms: local_t as f32,
                        });
                    } else if resp.dragged_by(egui::PointerButton::Primary) {
                        let last = ctrl.active_stroke_pts.last().map(|p| p.position);
                        if last.is_none_or(|lp| lp.distance(scene_pt) >= 2.0) {
                            ctrl.active_stroke_pts.push(StrokePoint {
                                position: scene_pt,
                                pressure: 1.0,
                                time_ms: local_t as f32,
                            });
                        }
                    }
                }
                // Live stroke preview overlay while drawing.
                if ctrl.active_stroke_pts.len() >= 2 {
                    let pts: Vec<Pos2> = ctrl
                        .active_stroke_pts
                        .iter()
                        .map(|sp| {
                            Pos2::new(
                                comp_rect.center().x + sp.position.x * draw_scale,
                                comp_rect.center().y + sp.position.y * draw_scale,
                            )
                        })
                        .collect();
                    let col = if ctrl.drawing_tool == DrawingTool::Eraser {
                        pal.danger
                    } else {
                        Color32::from_rgb(
                            (ctrl.drawing_color.r * 255.0) as u8,
                            (ctrl.drawing_color.g * 255.0) as u8,
                            (ctrl.drawing_color.b * 255.0) as u8,
                        )
                    };
                    painter.add(egui::Shape::line(pts, Stroke::new(ctrl.drawing_width * draw_scale, col)));
                }
                if resp.drag_stopped() && !ctrl.active_stroke_pts.is_empty() {
                    if let Some(before) = ctrl.draw_before_el.take() {
                        let mut after = before.clone();
                        let drawing = after.drawing.get_or_insert_with(Drawing::default);
                        if ctrl.drawing_tool == DrawingTool::Eraser {
                            let eraser_pts = ctrl.active_stroke_pts.clone();
                            let radius = ctrl.drawing_width * 2.0;
                            drawing.strokes.retain(|st| {
                                !st.points.iter().any(|sp| {
                                    eraser_pts.iter().any(|ep| ep.position.distance(sp.position) <= radius)
                                })
                            });
                        } else {
                            drawing.strokes.push(DrawingStroke {
                                tool: ctrl.drawing_tool,
                                color: ctrl.drawing_color,
                                width: ctrl.drawing_width,
                                points: ctrl.active_stroke_pts.drain(..).collect(),
                            });
                        }
                        ctrl.active_stroke_pts.clear();
                        ctrl.commit_element_edit("Draw Stroke", before, after);
                    }
                }
            } else {
                if !handle_hovered_or_active && resp.drag_started_by(egui::PointerButton::Primary) {
                    if let Some(origin) = ui.input(|i| i.pointer.press_origin()) {
                        let scene_pt = Vec2::new(
                            (origin.x - comp_rect.center().x) / draw_scale.max(1e-4),
                            (origin.y - comp_rect.center().y) / draw_scale.max(1e-4),
                        );
                        if hit_test_layer_at(&ctrl.scene, ctrl.playhead_ms, scene_pt) == Some(sel_id)
                            || (origin - gizmo_pos).length() <= 24.0
                        {
                            ctrl.viewport.dragging_gizmo = true;
                            ctrl.viewport.drag_before_el = Some(el.clone());
                        }
                    }
                }

                if ctrl.viewport.dragging_gizmo && resp.dragged_by(egui::PointerButton::Primary) {
                    let d = resp.drag_delta();
                    let dx = d.x / draw_scale.max(1e-4);
                    let dy = d.y / draw_scale.max(1e-4);
                    if let Some(mut_el) = ctrl.scene.element_mut(sel_id) {
                        apply_gizmo_drag(
                            mut_el,
                            local_t,
                            dx,
                            dy,
                            shift_held,
                            scene_w,
                            scene_h,
                            ctrl.viewport.snap_enabled,
                            &mut ctrl.viewport.active_snap_x,
                            &mut ctrl.viewport.active_snap_y,
                        );
                    }
                }

                if ctrl.viewport.dragging_gizmo && resp.drag_stopped() {
                    ctrl.viewport.dragging_gizmo = false;
                    if let (Some(before), Some(after)) = (
                        ctrl.viewport.drag_before_el.take(),
                        ctrl.scene.element(sel_id).cloned(),
                    ) {
                        // Undo stack expects `before` -> `after`; restore `before` then execute command.
                        if let Some(slot) = ctrl.scene.element_mut(sel_id) {
                            *slot = before.clone();
                        }
                        ctrl.commit_element_edit("Move Layer", before, after);
                    }
                }
            }

            // Draw snap guide lines.
            if let Some(sx) = ctrl.viewport.active_snap_x {
                let px = comp_rect.center().x + sx * draw_scale;
                painter.line_segment(
                    [Pos2::new(px, comp_rect.top()), Pos2::new(px, comp_rect.bottom())],
                    Stroke::new(1.0, pal.snap_guide),
                );
            }
            if let Some(sy) = ctrl.viewport.active_snap_y {
                let py = comp_rect.center().y + sy * draw_scale;
                painter.line_segment(
                    [Pos2::new(comp_rect.left(), py), Pos2::new(comp_rect.right(), py)],
                    Stroke::new(1.0, pal.snap_guide),
                );
            }

            // Draw pivot/position crosshair gizmo.
            let accent = pal.accent;
            painter.circle_stroke(gizmo_pos, 6.0, Stroke::new(1.4, accent));
            painter.line_segment(
                [gizmo_pos + EguiVec2::new(-10.0, 0.0), gizmo_pos + EguiVec2::new(10.0, 0.0)],
                Stroke::new(1.1, accent),
            );
            painter.line_segment(
                [gizmo_pos + EguiVec2::new(0.0, -10.0), gizmo_pos + EguiVec2::new(0.0, 10.0)],
                Stroke::new(1.1, accent),
            );
        }
    }
    }

    // Interactive Bounding Box (8 Resize Handles + Rotate Handle) for active non-audio layer
    if let Some((
        sel_id,
        corners,
        edges,
        center_scr,
        top_mid,
        rot_handle,
        world_rot_rad,
        base_hw,
        base_hh,
        el_snap,
    )) = bbox_render_info
    {
        let accent = pal.accent;
        // Bounding box outline following exact parent + layer world matrix
        painter.add(egui::Shape::closed_line(
            corners.to_vec(),
            Stroke::new(1.5, accent),
        ));
        // Rotate handle stem
        painter.line_segment([top_mid, rot_handle], Stroke::new(1.25, accent));

        let handle_specs: [(CanvasHandle, Pos2, bool); 9] = [
            (CanvasHandle::TopLeft, corners[0], true),
            (CanvasHandle::Top, edges[0], false),
            (CanvasHandle::TopRight, corners[1], true),
            (CanvasHandle::Right, edges[1], false),
            (CanvasHandle::BottomRight, corners[2], true),
            (CanvasHandle::Bottom, edges[2], false),
            (CanvasHandle::BottomLeft, corners[3], true),
            (CanvasHandle::Left, edges[3], false),
            (CanvasHandle::Rotate, rot_handle, false),
        ];

        let local_t = el_snap.local_time_ms(ctrl.playhead_ms);
        let center_scene = Vec2::new(
            (center_scr.x - comp_rect.center().x) / draw_scale.max(1e-4),
            (center_scr.y - comp_rect.center().y) / draw_scale.max(1e-4),
        );

        for (kind, pos, is_corner) in handle_specs {
            let hit = Rect::from_center_size(pos, EguiVec2::splat(16.0));
            let h_resp = ui.interact(
                hit,
                ui.scope_id().with(("bbox_h", sel_id, kind as u8)),
                Sense::drag(),
            );
            let active = ctrl
                .viewport
                .bbox_drag
                .as_ref()
                .is_some_and(|d| d.handle == kind && d.element_id == sel_id);

            // Paint crisp studio handle
            if kind == CanvasHandle::Rotate {
                let r = if active || h_resp.hovered() { 6.5 } else { 5.2 };
                painter.circle_filled(
                    pos,
                    r,
                    if active || h_resp.hovered() {
                        accent
                    } else {
                        pal.bg_panel
                    },
                );
                painter.circle_stroke(pos, r, Stroke::new(1.6, accent));
            } else {
                let sz = if active || h_resp.hovered() {
                    9.5
                } else if is_corner {
                    8.0
                } else {
                    6.8
                };
                let hr = Rect::from_center_size(pos, EguiVec2::splat(sz));
                painter.rect_filled(
                    hr,
                    if is_corner { 1.5 } else { 3.0 },
                    if active || h_resp.hovered() {
                        accent
                    } else {
                        Color32::WHITE
                    },
                );
                painter.rect_stroke(
                    hr,
                    if is_corner { 1.5 } else { 3.0 },
                    Stroke::new(1.4, accent),
                    egui::StrokeKind::Inside,
                );
            }

            if h_resp.hovered() && ctrl.viewport.bbox_drag.is_none() {
                ui.ctx()
                    .set_cursor_icon(handle_cursor_icon(kind, world_rot_rad));
            }

            if ctrl.viewport.bbox_drag.is_none()
                && h_resp.drag_started_by(egui::PointerButton::Primary)
            {
                if let Some(origin) = ui
                    .input(|i| i.pointer.press_origin().or_else(|| i.pointer.latest_pos()))
                {
                    let anchor_scene = Vec2::new(
                        (origin.x - comp_rect.center().x) / draw_scale.max(1e-4),
                        (origin.y - comp_rect.center().y) / draw_scale.max(1e-4),
                    );
                    let init_angle =
                        (anchor_scene.y - center_scene.y).atan2(anchor_scene.x - center_scene.x);
                    ctrl.viewport.bbox_drag = Some(CanvasDragState {
                        element_id: sel_id,
                        handle: kind,
                        anchor_scene,
                        center_scene,
                        initial_angle_rad: init_angle,
                        initial_rot_deg: el_snap.transform.rotation.evaluate(local_t),
                        initial_scale: el_snap.transform.scale.evaluate(local_t),
                        initial_loc: el_snap.transform.location.evaluate(local_t),
                        base_half_w: base_hw,
                        base_half_h: base_hh,
                        rot_rad: world_rot_rad,
                        initial_el: el_snap.clone(),
                    });
                }
            }
        }
    }

    // Active bounding box resize / rotate drag tracking (smooth + 1 atomic Undo on release)
    if let Some(drag) = ctrl.viewport.bbox_drag.clone() {
        let (ptr_pos, ptr_down, shift_held, alt_held) = ui.input(|i| {
            (
                i.pointer.latest_pos(),
                i.pointer.primary_down(),
                i.modifiers.shift,
                i.modifiers.alt,
            )
        });
        if drag.handle == CanvasHandle::Rotate {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else {
            ui.ctx()
                .set_cursor_icon(handle_cursor_icon(drag.handle, drag.rot_rad));
        }

        if let Some(pos) = ptr_pos {
            let cur_scene = Vec2::new(
                (pos.x - comp_rect.center().x) / draw_scale.max(1e-4),
                (pos.y - comp_rect.center().y) / draw_scale.max(1e-4),
            );
            if let Some(el_mut) = ctrl.scene.element_mut(drag.element_id) {
                let lt = el_mut.local_time_ms(ctrl.playhead_ms);
                if drag.handle == CanvasHandle::Rotate {
                    let cur_ang =
                        (cur_scene.y - drag.center_scene.y).atan2(cur_scene.x - drag.center_scene.x);
                    let mut deg = drag.initial_rot_deg + (cur_ang - drag.initial_angle_rad).to_degrees();
                    if shift_held {
                        deg = (deg / 15.0).round() * 15.0;
                    }
                    if el_mut.transform.rotation.is_animated() {
                        let _ = el_mut
                            .transform
                            .rotation
                            .set_keyframe(Keyframe::new(deg, lt), 15.0);
                    } else {
                        el_mut.transform.rotation.value = deg;
                    }
                } else {
                    let (sx, sy) = match drag.handle {
                        CanvasHandle::TopLeft => (-1.0_f32, -1.0_f32),
                        CanvasHandle::Top => (0.0, -1.0),
                        CanvasHandle::TopRight => (1.0, -1.0),
                        CanvasHandle::Right => (1.0, 0.0),
                        CanvasHandle::BottomRight => (1.0, 1.0),
                        CanvasHandle::Bottom => (0.0, 1.0),
                        CanvasHandle::BottomLeft => (-1.0, 1.0),
                        CanvasHandle::Left => (-1.0, 0.0),
                        CanvasHandle::Rotate => (0.0, 0.0),
                    };
                    let d_scene = Vec2::new(
                        cur_scene.x - drag.anchor_scene.x,
                        cur_scene.y - drag.anchor_scene.y,
                    );
                    let cs = (-drag.rot_rad).cos();
                    let sn = (-drag.rot_rad).sin();
                    let local_dx = d_scene.x * cs - d_scene.y * sn;
                    let local_dy = d_scene.x * sn + d_scene.y * cs;

                    let init_hw = drag.base_half_w * drag.initial_scale.x.abs().max(0.01);
                    let init_hh = drag.base_half_h * drag.initial_scale.y.abs().max(0.01);
                    let factor = if alt_held { 1.0 } else { 0.5 };
                    let mut new_hw = (init_hw + sx * local_dx * factor).max(6.0);
                    let mut new_hh = (init_hh + sy * local_dy * factor).max(6.0);

                    let is_corner = sx != 0.0 && sy != 0.0;
                    if is_corner && !shift_held {
                        let rx = new_hw / init_hw.max(1.0);
                        let ry = new_hh / init_hh.max(1.0);
                        let uni = if (rx - 1.0).abs() >= (ry - 1.0).abs() { rx } else { ry };
                        new_hw = (init_hw * uni).max(6.0);
                        new_hh = (init_hh * uni).max(6.0);
                    }

                    let sign_x = if drag.initial_scale.x < 0.0 { -1.0 } else { 1.0 };
                    let sign_y = if drag.initial_scale.y < 0.0 { -1.0 } else { 1.0 };
                    let new_scale = Vec2::new(
                        sign_x * (new_hw / drag.base_half_w.max(1.0)),
                        sign_y * (new_hh / drag.base_half_h.max(1.0)),
                    );
                    if el_mut.transform.scale.is_animated() {
                        let _ = el_mut
                            .transform
                            .scale
                            .set_keyframe(Keyframe::new(new_scale, lt), 15.0);
                    } else {
                        el_mut.transform.scale.value = new_scale;
                    }

                    if !alt_held {
                        // Anchor opposite edge by shifting location half the size delta along local axes
                        let lsx = sx * (new_hw - init_hw);
                        let lsy = sy * (new_hh - init_hh);
                        let fc = drag.rot_rad.cos();
                        let fs = drag.rot_rad.sin();
                        let shift_world = Vec2::new(lsx * fc - lsy * fs, lsx * fs + lsy * fc);
                        let new_loc = Vec3::new(
                            drag.initial_loc.x + shift_world.x,
                            drag.initial_loc.y + shift_world.y,
                            drag.initial_loc.z,
                        );
                        if el_mut.transform.location.is_animated() {
                            let _ = el_mut
                                .transform
                                .location
                                .set_keyframe(Keyframe::new(new_loc, lt), 15.0);
                        } else {
                            el_mut.transform.location.value = new_loc;
                        }
                    }
                }
            }
        }

        if !ptr_down {
            if let Some(after) = ctrl.scene.element(drag.element_id).cloned() {
                if let Some(slot) = ctrl.scene.element_mut(drag.element_id) {
                    *slot = drag.initial_el.clone();
                }
                let label = if drag.handle == CanvasHandle::Rotate {
                    "Rotate Layer"
                } else {
                    "Resize Layer"
                };
                ctrl.commit_element_edit(label, drag.initial_el, after);
            }
            ctrl.viewport.bbox_drag = None;
        }
    }
}

fn handle_cursor_icon(kind: CanvasHandle, rot_rad: f32) -> egui::CursorIcon {
    if kind == CanvasHandle::Rotate {
        return egui::CursorIcon::Grab;
    }
    // Shift base angle index (0=E, 1=SE, 2=S, 3=SW) by world rotation rounded to 45 deg
    let base_idx = match kind {
        CanvasHandle::Right | CanvasHandle::Left => 0_i32,
        CanvasHandle::BottomRight | CanvasHandle::TopLeft => 1,
        CanvasHandle::Bottom | CanvasHandle::Top => 2,
        CanvasHandle::BottomLeft | CanvasHandle::TopRight => 3,
        CanvasHandle::Rotate => 0,
    };
    let steps = (rot_rad / std::f32::consts::FRAC_PI_4).round() as i32;
    match (base_idx + steps).rem_euclid(4) {
        0 => egui::CursorIcon::ResizeHorizontal,
        1 => egui::CursorIcon::ResizeNwSe,
        2 => egui::CursorIcon::ResizeVertical,
        _ => egui::CursorIcon::ResizeNeSw,
    }
}

/// Returns the topmost (frontmost) visible non-audio layer whose approximate scene bounds contain `scene_pt`.
/// Follows unified Z-order: `scene.elements[0]` is frontmost, so iterate front-to-back.
fn hit_test_layer_at(scene: &dm_core::Scene, playhead_ms: f64, scene_pt: Vec2) -> Option<u64> {
    for el in &scene.elements {
        if el.hidden || el.element_type == SceneElementType::Audio {
            continue;
        }
        if playhead_ms < f64::from(el.start_time_ms) || playhead_ms > f64::from(el.end_time_ms) {
            continue;
        }
        let local_t = el.local_time_ms(playhead_ms);
        let loc = el.transform.location.evaluate(local_t);
        let sc = el.transform.scale.evaluate(local_t);
        let (half_w, half_h) = estimate_layer_half_size(scene, el, local_t);
        let hw = (half_w * sc.x.abs().max(0.2)).max(18.0);
        let hh = (half_h * sc.y.abs().max(0.2)).max(18.0);
        if (scene_pt.x - loc.x).abs() <= hw && (scene_pt.y - loc.y).abs() <= hh {
            return Some(el.id);
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn apply_gizmo_drag(
    el: &mut SceneElement,
    local_t: f64,
    dx: f32,
    dy: f32,
    shift_all_keyframes: bool,
    scene_w: f32,
    scene_h: f32,
    snap_enabled: bool,
    snap_x: &mut Option<f32>,
    snap_y: &mut Option<f32>,
) {
    let mut cur = el.transform.location.evaluate(local_t);
    cur.x += dx;
    cur.y += dy;

    if snap_enabled {
        let thresh = 10.0;
        let targets_x = [0.0, -scene_w * 0.5, scene_w * 0.5];
        let targets_y = [0.0, -scene_h * 0.5, scene_h * 0.5];
        for tx in targets_x {
            if (cur.x - tx).abs() <= thresh {
                cur.x = tx;
                *snap_x = Some(tx);
                break;
            }
        }
        for ty in targets_y {
            if (cur.y - ty).abs() <= thresh {
                cur.y = ty;
                *snap_y = Some(ty);
                break;
            }
        }
    }

    if el.transform.location.is_animated() {
        if shift_all_keyframes {
            for kf in &mut el.transform.location.keyframes {
                kf.value.x += dx;
                kf.value.y += dy;
            }
        } else {
            let _ = el
                .transform
                .location
                .set_keyframe(Keyframe::new(Vec3::new(cur.x, cur.y, cur.z), local_t), 15.0);
        }
    } else {
        el.transform.location.value = cur;
    }
}

fn sync_scene_fonts_recursive(
    scene: &dm_core::Scene,
    font_manager: &dm_storage::FontManager,
    renderer: &mut OffscreenRenderer,
) {
    for el in &scene.elements {
        if let Some(nested) = el.nested_scene.as_deref() {
            sync_scene_fonts_recursive(nested, font_manager, renderer);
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
            if !renderer.has_font(&fk) {
                if let Some(entry) = font_manager.find_font(&txt.font_family, &txt.font_style) {
                    if let Ok(bytes) = font_manager.read_font_bytes(entry) {
                        renderer.register_font_bytes(fk, bytes.clone());
                        if !renderer.has_font("__default__") {
                            renderer.register_font_bytes("__default__".to_string(), bytes);
                        }
                    }
                }
            }
        }
    }
}
