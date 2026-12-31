use dm_core::{ElementId, LiveShapeKind, SceneBookmark, SceneElement, SceneElementType};
use dm_render::ALL_LIVE_SHAPES;
use egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};

use crate::icons::{self, code};
use crate::layer_menu::{apply_layer_menu_action, show_layer_context_menu, LayerMenuAction};
use crate::state::{
    resolve_drop_index, AddLayerCategory, AnimProp, EditorController, LayerDragSource,
    LayerDragState, SelectedKeyframe, TimelineDragMode, TimelineDragState,
};
use crate::theme::Palette;

const LABEL_COL_W: f32 = 222.0;
const RULER_H: f32 = 28.0;
const ROW_H: f32 = 34.0;
const SCROLLBAR_H: f32 = 12.0;
const VSCROLLBAR_W: f32 = 12.0;
/// Extra visual breathing room appended after the actual composition end so the right
/// trim handle of the last clip is never stuck against the right edge of the timeline.
const TIMELINE_TAIL_PAD_MS: f64 = 1000.0;

/// Bottom multi-track timeline with `+ Add Layer` trigger, readable ruler, bookmarks,
/// playhead scrubber, track headers (type icon + visibility eye + tag stripe),
/// comfortable drag trim handles, and crisp keyframe diamonds above each clip bar.
pub fn show_timeline(ctrl: &mut EditorController, ui: &mut egui::Ui) {
    let pal = Palette::for_theme(ctrl.config.theme);

    // Timeline header bar
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if icons::primary_icon_button(
            ui,
            code::PLUS,
            "Add Layer",
            pal.accent_fill,
            "Open categorized Add Layer menu",
        )
        .clicked()
        {
            ctrl.add_layer_open = !ctrl.add_layer_open;
        }
        ui.separator();
        ui.label(icons::glyph_colored(code::SLIDERS, 13.0, pal.text_muted));
        ui.label(RichText::new("Timeline").strong().size(13.0));
        ui.separator();
        ui.label(icons::glyph_colored(code::ZOOM_OUT, 12.5, pal.text_muted));
        let est_content_ms = f64::from(ctrl.scene.total_time_ms.max(100));
        let est_total_ms = est_content_ms + TIMELINE_TAIL_PAD_MS;
        let est_track_w = (ui.ctx().content_rect().width() - LABEL_COL_W - VSCROLLBAR_W - 24.0).max(200.0);
        let slider_min_zoom = (est_track_w / est_total_ms as f32).clamp(0.005, 0.4);
        let slider_max_zoom = (20.0 * ctrl.scene.fps() as f32 / 1000.0).max(0.8);
        let old_slider_zoom = ctrl.timeline_zoom.clamp(slider_min_zoom, slider_max_zoom);
        ctrl.timeline_zoom = old_slider_zoom;
        let zoom_resp = ui.add(
            egui::Slider::new(&mut ctrl.timeline_zoom, slider_min_zoom..=slider_max_zoom)
                .logarithmic(true)
                .show_value(false),
        );
        if zoom_resp.changed() && (ctrl.timeline_zoom - old_slider_zoom).abs() > 1e-6 {
            let old_vis = f64::from(est_track_w / old_slider_zoom);
            let new_vis = f64::from(est_track_w / ctrl.timeline_zoom);
            let ph_visible = ctrl.playhead_ms >= ctrl.timeline_scroll_ms
                && ctrl.playhead_ms <= ctrl.timeline_scroll_ms + old_vis;
            let anchor_t = if ph_visible {
                ctrl.playhead_ms
            } else {
                ctrl.timeline_scroll_ms + old_vis * 0.5
            };
            let rel = ((anchor_t - ctrl.timeline_scroll_ms) / old_vis.max(1.0)).clamp(0.0, 1.0);
            let max_s = (est_total_ms - new_vis).max(0.0);
            ctrl.timeline_scroll_ms = (anchor_t - rel * new_vis).clamp(0.0, max_s);
        }
        ui.label(icons::glyph_colored(code::ZOOM_IN, 12.5, pal.text_muted));
        if icons::icon_button(
            ui,
            code::CROSSHAIR,
            13.0,
            "Go to Playhead (center timeline on playhead)",
        )
        .clicked()
        {
            ctrl.timeline_center_playhead = true;
        }
        if icons::icon_toggle(
            ui,
            code::MAGNET,
            13.0,
            ctrl.viewport.snap_enabled,
            pal.accent_fill,
            "Toggle Magnetic Snap on Timeline (hold Alt while dragging to bypass)",
        )
        .clicked()
        {
            ctrl.viewport.snap_enabled = !ctrl.viewport.snap_enabled;
        }
        ui.separator();
        if icons::icon_text_button(
            ui,
            code::BOOKMARK_PLUS,
            "Marker",
            "Add timeline bookmark at playhead",
        )
        .clicked()
        {
            let t = ctrl.playhead_ms.round() as i32;
            ctrl.scene.bookmarks.insert(
                t,
                SceneBookmark {
                    time_ms: t,
                    label: format!("M {:.1}s", f64::from(t) / 1000.0),
                },
            );
            ctrl.status_message = format!("Added bookmark at {t} ms");
        }

        // Quick-Edit Clip Bar (Trim Left · Split · Trim Right · Mute) when a layer is selected
        if let Some(sel_id) = ctrl.primary_selection() {
            let is_muted = ctrl
                .scene
                .element(sel_id)
                .is_some_and(|e| e.gain.value <= 0.001);
            ui.separator();
            if icons::icon_button(
                ui,
                code::ARROW_LEFT_TO_LINE,
                13.0,
                "Trim Left to Playhead",
            )
            .clicked()
            {
                ctrl.trim_selected_left();
            }
            if icons::icon_button(ui, code::SCISSORS, 13.0, "Split Layer at Playhead").clicked() {
                ctrl.split_selected_at_playhead();
            }
            if icons::icon_button(
                ui,
                code::ARROW_RIGHT_TO_LINE,
                13.0,
                "Trim Right to Playhead",
            )
            .clicked()
            {
                ctrl.trim_selected_right();
            }
            let mute_icon = if is_muted {
                code::VOLUME_X
            } else {
                code::VOLUME_2
            };
            if icons::icon_toggle(
                ui,
                mute_icon,
                13.0,
                is_muted,
                pal.danger_fill,
                if is_muted {
                    "Unmute Layer Audio"
                } else {
                    "Mute Layer Audio"
                },
            )
            .clicked()
            {
                ctrl.toggle_mute_selected();
            }
            if icons::icon_button(ui, code::COPY, 13.0, "Duplicate Selected (Ctrl+D)").clicked() {
                ctrl.duplicate_selected_layer();
            }
            if icons::icon_button(ui, code::TRASH, 13.0, "Delete Selected (Del)").clicked() {
                ctrl.remove_selected_layer();
            }
            if ctrl.selected_elements.len() >= 2 {
                ui.separator();
                if icons::icon_button(ui, code::GROUP, 13.0, "Group Selected (Ctrl+G)").clicked() {
                    ctrl.group_selected(dm_core::GroupMode::Normal);
                }
                if icons::icon_button(ui, code::SQUARES_INTERSECT, 13.0, "Mask Group").clicked() {
                    ctrl.group_selected(dm_core::GroupMode::Mask);
                }
                if icons::icon_button(ui, code::SQUARES_EXCLUDE, 13.0, "Exclude Group").clicked() {
                    ctrl.group_selected(dm_core::GroupMode::Exclude);
                }
            } else if ctrl.selected_group_id().is_some() {
                ui.separator();
                if icons::icon_button(ui, code::UNGROUP, 13.0, "Ungroup (Ctrl+Shift+G)").clicked() {
                    ctrl.ungroup_selected();
                }
            }
        }
        if let Some(sk) = ctrl.selected_keyframe {
            if ctrl.is_keyframe_context_active(sk.element_id, sk.prop) {
                ui.separator();
                ui.label(icons::glyph_colored(
                    code::DIAMOND,
                    12.0,
                    pal.keyframe_selected,
                ));
                ui.label(
                    RichText::new(format!("{} KF#{}", sk.prop.label(), sk.index + 1))
                        .small()
                        .strong(),
                );
                if icons::icon_toggle(
                    ui,
                    code::SPLINE,
                    12.5,
                    ctrl.graph_editor_open,
                    pal.accent,
                    "Edit Easing Curve for selected keyframe",
                )
                .clicked()
                {
                    ctrl.active_prop = sk.prop;
                    ctrl.graph_editor_open = true;
                }
                if icons::icon_button(ui, code::TRASH, 12.5, "Delete selected keyframe (Del)")
                    .clicked()
                {
                    delete_selected_keyframe(ctrl, sk);
                }
            }
        }
    });

    ui.separator();

    let content_ms = f64::from(ctrl.scene.total_time_ms.max(100));
    let view_total_ms = content_ms + TIMELINE_TAIL_PAD_MS;
    let avail = ui.available_size();
    let height = avail.y.max(115.0);
    let (full_rect, _) = ui.allocate_exact_size(Vec2::new(avail.x, height), Sense::hover());

    let content_bottom = (full_rect.bottom() - SCROLLBAR_H).max(full_rect.top() + RULER_H + 4.0);
    let rows_top = full_rect.top() + RULER_H;
    let row_area_h = (content_bottom - rows_top).max(ROW_H);
    let element_count = ctrl.scene.elements.len();
    let total_rows_h = (element_count as f32) * ROW_H;
    let max_scroll_y = (total_rows_h - row_area_h).max(0.0);
    let needs_vscroll = max_scroll_y > 0.5;
    let vsb_w = if needs_vscroll { VSCROLLBAR_W } else { 0.0 };

    let track_left = full_rect.left() + LABEL_COL_W;
    let track_w = (full_rect.width() - LABEL_COL_W - vsb_w).max(100.0);
    let track_right = track_left + track_w;
    let fit_zoom = (track_w / view_total_ms as f32).clamp(0.005, 0.6);
    let max_zoom = (20.0 * ctrl.scene.fps() as f32 / 1000.0).max(0.8);
    ctrl.timeline_zoom = ctrl.timeline_zoom.clamp(fit_zoom, max_zoom);

    // Unified wheel handling over headers + lanes:
    // - Ctrl/Cmd + Wheel: cursor-anchored horizontal zoom (playhead fallback)
    // - Shift + Wheel: horizontal pan
    // - Plain Wheel: vertical track scrolling (plus trackpad horizontal swipe)
    let timeline_body_rect = Rect::from_min_max(
        Pos2::new(full_rect.left(), full_rect.top()),
        Pos2::new(full_rect.right(), content_bottom),
    );
    if ui.rect_contains_pointer(timeline_body_rect) {
        let mut wheel_steps_y = 0.0_f32;
        let mut wheel_px_y = 0.0_f32;
        let mut wheel_px_x = 0.0_f32;
        let (ctrl_held, shift_held) = ui
            .ctx()
            .input(|i| (i.modifiers.ctrl || i.modifiers.command, i.modifiers.shift));
        let ptr_pos = ui.ctx().input(|i| i.pointer.latest_pos());

        ui.ctx().input_mut(|i| {
            i.events.retain(|ev| {
                if let egui::Event::MouseWheel { unit, delta, .. } = ev {
                    let (sy, py, px) = match unit {
                        egui::MouseWheelUnit::Point => (delta.y / 50.0, delta.y, delta.x),
                        egui::MouseWheelUnit::Line => (delta.y, delta.y * 36.0, delta.x * 36.0),
                        egui::MouseWheelUnit::Page => {
                            (delta.y * 3.0, delta.y * row_area_h * 0.85, delta.x * 160.0)
                        }
                    };
                    if sy.abs() > f32::EPSILON || px.abs() > f32::EPSILON {
                        wheel_steps_y += sy;
                        wheel_px_y += py;
                        wheel_px_x += px;
                        return false;
                    }
                }
                true
            });
            if wheel_steps_y.abs() > f32::EPSILON || wheel_px_x.abs() > f32::EPSILON {
                i.smooth_scroll_delta = Vec2::ZERO;
            }
        });

        if ctrl_held && wheel_steps_y.abs() > f32::EPSILON {
            let old_zoom = ctrl.timeline_zoom;
            let old_vis_ms = f64::from(track_w / old_zoom);
            let ph_was_visible = ctrl.playhead_ms >= ctrl.timeline_scroll_ms
                && ctrl.playhead_ms <= ctrl.timeline_scroll_ms + old_vis_ms;
            let anchor_x = ptr_pos
                .map(|p| p.x.clamp(track_left, track_right))
                .unwrap_or(track_left + track_w * 0.5);
            let anchor_time = ((f64::from(anchor_x - track_left)) / f64::from(old_zoom)
                + ctrl.timeline_scroll_ms)
                .clamp(0.0, view_total_ms);
            let factor = 1.15_f32.powf(wheel_steps_y);
            let new_zoom = (old_zoom * factor).clamp(fit_zoom, max_zoom);
            let new_vis_ms = f64::from(track_w / new_zoom);
            let max_scroll = (view_total_ms - new_vis_ms).max(0.0);
            let mut new_scroll =
                anchor_time - f64::from(anchor_x - track_left) / f64::from(new_zoom);
            // Fallback: if playhead was visible before zoom, keep it inside the viewport
            if ph_was_visible
                && (ctrl.playhead_ms < new_scroll
                    || ctrl.playhead_ms > new_scroll + new_vis_ms)
            {
                let ph_rel =
                    ((ctrl.playhead_ms - ctrl.timeline_scroll_ms) / old_vis_ms.max(1.0))
                        .clamp(0.05, 0.95);
                new_scroll = ctrl.playhead_ms - ph_rel * new_vis_ms;
            }
            ctrl.timeline_zoom = new_zoom;
            ctrl.timeline_scroll_ms = new_scroll.clamp(0.0, max_scroll);
        } else if shift_held && wheel_steps_y.abs() > f32::EPSILON {
            // Shift + Mouse Wheel: horizontal pan
            let max_scroll = (view_total_ms - f64::from(track_w / ctrl.timeline_zoom)).max(0.0);
            let pan_px = wheel_steps_y * 64.0;
            ctrl.timeline_scroll_ms = (ctrl.timeline_scroll_ms
                - f64::from(pan_px / ctrl.timeline_zoom))
            .clamp(0.0, max_scroll);
        } else {
            // Plain Mouse Wheel: vertical scroll across synchronized headers + clip lanes
            if wheel_px_y.abs() > f32::EPSILON {
                ctrl.timeline_scroll_y = (ctrl.timeline_scroll_y - wheel_px_y).clamp(0.0, max_scroll_y);
            }
            if wheel_px_x.abs() > f32::EPSILON {
                let max_scroll = (view_total_ms - f64::from(track_w / ctrl.timeline_zoom)).max(0.0);
                ctrl.timeline_scroll_ms = (ctrl.timeline_scroll_ms
                    - f64::from(wheel_px_x / ctrl.timeline_zoom))
                .clamp(0.0, max_scroll);
            }
        }

        // Middle-Drag horizontal pan over timeline tracks
        if ui.input(|i| i.pointer.middle_down()) {
            let dx = ui.input(|i| i.pointer.delta().x);
            if dx.abs() > 0.01 {
                let max_scroll = (view_total_ms - f64::from(track_w / ctrl.timeline_zoom)).max(0.0);
                ctrl.timeline_scroll_ms =
                    (ctrl.timeline_scroll_ms - f64::from(dx / ctrl.timeline_zoom))
                        .clamp(0.0, max_scroll);
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
    }

    // Auto-scroll vertically whenever the selected layer changes or a layer is added/duplicated
    let primary_sel = ctrl.primary_selection();
    if primary_sel != ctrl.timeline_last_selected {
        ctrl.timeline_last_selected = primary_sel;
        if primary_sel.is_some() {
            ctrl.timeline_reveal_selected = true;
        }
    }
    if ctrl.timeline_reveal_selected {
        ctrl.timeline_reveal_selected = false;
        if let Some(sel_id) = primary_sel {
            if let Some(sel_idx) = ctrl.scene.index_of(sel_id) {
                let row_top = (sel_idx as f32) * ROW_H;
                let row_bot = row_top + ROW_H;
                if row_top < ctrl.timeline_scroll_y {
                    ctrl.timeline_scroll_y = row_top;
                } else if row_bot > ctrl.timeline_scroll_y + row_area_h {
                    ctrl.timeline_scroll_y = row_bot - row_area_h;
                }
            }
        }
    }
    ctrl.timeline_scroll_y = ctrl.timeline_scroll_y.clamp(0.0, max_scroll_y);

    let px_per_ms = ctrl.timeline_zoom;
    let visible_ms = f64::from(track_w / px_per_ms);
    let max_scroll_now = (view_total_ms - visible_ms).max(0.0);

    // Go to Playhead button (center), smooth page-follow during playback, or reveal after step/jump
    if ctrl.timeline_center_playhead {
        ctrl.timeline_center_playhead = false;
        ctrl.timeline_reveal_playhead = false;
        ctrl.timeline_scroll_ms = (ctrl.playhead_ms - visible_ms * 0.5).clamp(0.0, max_scroll_now);
    } else if ctrl.timeline_reveal_playhead {
        ctrl.timeline_reveal_playhead = false;
        let margin = (visible_ms * 0.10).min(240.0);
        if ctrl.playhead_ms < ctrl.timeline_scroll_ms || ctrl.playhead_ms > ctrl.timeline_scroll_ms + visible_ms {
            ctrl.timeline_scroll_ms = (ctrl.playhead_ms - visible_ms * 0.5).clamp(0.0, max_scroll_now);
        } else if ctrl.playhead_ms < ctrl.timeline_scroll_ms + margin {
            ctrl.timeline_scroll_ms = (ctrl.playhead_ms - margin).clamp(0.0, max_scroll_now);
        } else if ctrl.playhead_ms > ctrl.timeline_scroll_ms + visible_ms - margin {
            ctrl.timeline_scroll_ms =
                (ctrl.playhead_ms - visible_ms + margin).clamp(0.0, max_scroll_now);
        }
    } else if ctrl.is_playing && ctrl.timeline_scroll_drag.is_none() && ctrl.timeline_drag.is_none() {
        // Keep the playhead progressing smoothly across the visible timeline window with lookahead.
        if ctrl.playhead_ms < ctrl.timeline_scroll_ms {
            ctrl.timeline_scroll_ms = (ctrl.playhead_ms - visible_ms * 0.10).clamp(0.0, max_scroll_now);
        } else if ctrl.playhead_ms > ctrl.timeline_scroll_ms + visible_ms * 0.85 {
            ctrl.timeline_scroll_ms = (ctrl.playhead_ms - visible_ms * 0.15).clamp(0.0, max_scroll_now);
        }
    }

    ctrl.timeline_scroll_ms = ctrl.timeline_scroll_ms.clamp(0.0, max_scroll_now);
    let scroll_ms = ctrl.timeline_scroll_ms;
    let scroll_y = ctrl.timeline_scroll_y;
    let time_to_x = |t_ms: f64| track_left + ((t_ms - scroll_ms) as f32) * px_per_ms;
    // Playhead scrubbing stays strictly within actual composition duration `0..=content_ms`
    let x_to_time = |x: f32| {
        ((f64::from(x - track_left)) / f64::from(px_per_ms) + scroll_ms).clamp(0.0, content_ms)
    };

    let painter = ui.painter_at(full_rect);
    painter.rect_filled(full_rect, 4.0, pal.bg_deep);

    // 1. Time Ruler & Playhead scrub interaction
    let header_corner = Rect::from_min_size(full_rect.min, Vec2::new(LABEL_COL_W, RULER_H));
    painter.rect_filled(header_corner, 0.0, pal.bg_elevated);
    painter.text(
        header_corner.left_center() + Vec2::new(10.0, 0.0),
        egui::Align2::LEFT_CENTER,
        "Tracks",
        egui::FontId::proportional(11.5),
        pal.text_secondary,
    );

    let ruler_rect =
        Rect::from_min_size(Pos2::new(track_left, full_rect.top()), Vec2::new(track_w, RULER_H));
    painter.rect_filled(ruler_rect, 0.0, pal.bg_elevated);
    painter.line_segment(
        [
            Pos2::new(full_rect.left(), ruler_rect.bottom()),
            Pos2::new(full_rect.right(), ruler_rect.bottom()),
        ],
        Stroke::new(1.0, pal.border),
    );
    let ruler_resp = ui.interact(
        ruler_rect,
        ui.scope_id().with("tl_ruler"),
        Sense::click_and_drag(),
    );
    if ruler_resp.clicked() || ruler_resp.dragged() {
        if let Some(pos) = ruler_resp.interact_pointer_pos() {
            ctrl.playhead_ms = x_to_time(pos.x);
            ctrl.is_playing = false;
            ctrl.audio_clock.set_playing(false);
        }
    }

    // Adaptive ruler ticks (prevents crowding when zoomed out and sparseness when zoomed in)
    let candidates_ms = [
        20.0_f64, 50.0, 100.0, 200.0, 250.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0, 30_000.0,
        60_000.0,
    ];
    let min_label_px = 72.0_f64;
    let step_ms = candidates_ms
        .iter()
        .copied()
        .find(|&s| s * f64::from(px_per_ms) >= min_label_px)
        .unwrap_or(60_000.0);
    let sub_divs = if step_ms >= 1000.0 { 4 } else { 2 };
    let minor_ms = step_ms / f64::from(sub_divs);
    let fps = ctrl.scene.fps().max(1.0);

    let mut tick_label_rects: Vec<Rect> = Vec::new();
    let mut mt = (scroll_ms / minor_ms).floor() * minor_ms;
    while mt <= view_total_ms {
        let x = time_to_x(mt);
        if x > track_right {
            break;
        }
        if x >= track_left {
            let is_major = ((mt / step_ms).round() * step_ms - mt).abs() < 0.5;
            let in_tail = mt > content_ms + 0.5;
            if is_major {
                painter.line_segment(
                    [
                        Pos2::new(x, ruler_rect.bottom() - 9.0),
                        Pos2::new(x, ruler_rect.bottom()),
                    ],
                    Stroke::new(1.0, if in_tail { pal.border } else { pal.border_strong }),
                );
                let total_sec = mt / 1000.0;
                let mins = (total_sec / 60.0).floor() as i32;
                let secs = (total_sec % 60.0).floor() as i32;
                let label = if step_ms < 1000.0 {
                    let frame = (((total_sec % 1.0) * fps).round() as i32).min(fps.ceil() as i32 - 1);
                    format!("{mins:02}:{secs:02}:{frame:02}")
                } else {
                    format!("{mins:02}:{secs:02}")
                };
                let tr = painter.text(
                    Pos2::new(x + 4.0, ruler_rect.top() + 5.0),
                    egui::Align2::LEFT_TOP,
                    label,
                    egui::FontId::monospace(10.8),
                    if in_tail { pal.text_muted } else { pal.text_secondary },
                );
                tick_label_rects.push(tr);
            } else {
                painter.line_segment(
                    [
                        Pos2::new(x, ruler_rect.bottom() - 4.5),
                        Pos2::new(x, ruler_rect.bottom()),
                    ],
                    Stroke::new(0.75, pal.border),
                );
            }
        }
        mt += minor_ms;
    }

    // Clip rect strictly covering scrollable header + lane rows (prevents bleed into ruler/scrollbars)
    let rows_clip = Rect::from_min_max(
        Pos2::new(full_rect.left(), rows_top),
        Pos2::new(track_right, content_bottom),
    );
    let header_rows_clip = Rect::from_min_max(
        Pos2::new(full_rect.left(), rows_top),
        Pos2::new(track_left, content_bottom),
    );
    let lane_rows_clip = Rect::from_min_max(
        Pos2::new(track_left, rows_top),
        Pos2::new(track_right, content_bottom),
    );
    let playhead_clip = Rect::from_min_max(
        Pos2::new(track_left, ruler_rect.top()),
        Pos2::new(track_right, content_bottom),
    );
    let rows_painter = ui.painter_at(rows_clip);
    let lane_painter = ui.painter_at(lane_rows_clip);
    let ph_painter = ui.painter_at(playhead_clip);

    // Bookmarks
    for (&bm_t, bm) in &ctrl.scene.bookmarks {
        let bx = time_to_x(f64::from(bm_t));
        if bx >= track_left && bx <= track_right {
            ph_painter.line_segment(
                [Pos2::new(bx, ruler_rect.top()), Pos2::new(bx, content_bottom)],
                Stroke::new(
                    1.0,
                    Color32::from_rgba_unmultiplied(pal.warning.r(), pal.warning.g(), pal.warning.b(), 110),
                ),
            );
            ph_painter.text(
                Pos2::new(bx + 3.0, ruler_rect.bottom() - 14.0),
                egui::Align2::LEFT_BOTTOM,
                &bm.label,
                egui::FontId::proportional(11.0),
                pal.warning,
            );
        }
    }

    // Background click-to-deselect over empty track lanes (registered BEFORE clips & keyframes)
    let bg_resp = ui.interact(
        lane_rows_clip,
        ui.scope_id().with("tl_empty_bg"),
        Sense::click(),
    );
    if bg_resp.clicked_by(egui::PointerButton::Primary)
        && ctrl.timeline_drag.is_none()
        && ctrl.layer_drag.is_none()
    {
        ctrl.deselect_layer();
    }

    // 2. Synchronized Layer rows (headers + lanes scrolled together by `scroll_y`)
    let mut pending_commit: Option<(&'static str, SceneElement, SceneElement)> = None;
    let mut pending_reorder: Option<(usize, usize)> = None;
    let mut started_tl_drag: Option<LayerDragState> = None;
    let mut started_clip_drag: Option<TimelineDragState> = None;
    let mut pending_menu_action: Option<LayerMenuAction> = None;
    let mut kf_snap_guide_ms: Option<f64> = None;
    let mut visible_rows: Vec<(usize, Rect)> = Vec::new();
    let active_tl_drag = ctrl
        .layer_drag
        .filter(|d| d.source == LayerDragSource::TimelineHeader && d.from_idx < element_count);

    for idx in 0..element_count {
        let row_y = rows_top + (idx as f32) * ROW_H - scroll_y;
        if row_y + ROW_H <= rows_top || row_y >= content_bottom {
            continue;
        }
        let el_snapshot = ctrl.scene.elements[idx].clone();
        let is_selected = ctrl.is_selected(el_snapshot.id);
        let is_dragging_this = active_tl_drag.is_some_and(|d| d.from_idx == idx);
        let tag_col = EditorController::tag_color(el_snapshot.tag);

        // Track header cell: [Tag Bar] [GripVertical] [Type Icon] [Label] [Eye Button]
        let label_rect =
            Rect::from_min_size(Pos2::new(full_rect.left(), row_y), Vec2::new(LABEL_COL_W, ROW_H));
        let clipped_label = label_rect.intersect(header_rows_clip);
        visible_rows.push((idx, clipped_label));

        let mut bg_col = if is_selected {
            pal.accent_soft
        } else if idx % 2 == 0 {
            pal.bg_panel
        } else {
            pal.bg_deep
        };
        if is_dragging_this {
            bg_col = Color32::from_rgba_unmultiplied(pal.accent.r(), pal.accent.g(), pal.accent.b(), 36);
        }
        rows_painter.rect_filled(label_rect, 0.0, bg_col);
        rows_painter.line_segment(
            [
                Pos2::new(label_rect.right(), row_y),
                Pos2::new(label_rect.right(), row_y + ROW_H),
            ],
            Stroke::new(0.75, pal.border),
        );
        // Tag stripe
        rows_painter.rect_filled(
            Rect::from_min_size(label_rect.min, Vec2::new(4.0, ROW_H - 1.0)),
            0.0,
            if is_dragging_this {
                Color32::from_rgba_unmultiplied(tag_col.r(), tag_col.g(), tag_col.b(), 120)
            } else {
                tag_col
            },
        );

        // GripVertical drag handle hit rect
        let grip_rect = Rect::from_center_size(
            Pos2::new(label_rect.left() + 13.0, label_rect.center().y),
            Vec2::new(16.0, ROW_H - 2.0),
        );
        let grip_hit = grip_rect.intersect(header_rows_clip);
        let grip_resp = if grip_hit.is_positive() {
            Some(ui.interact(
                grip_hit,
                ui.scope_id().with(("tl_grip", el_snapshot.id)),
                Sense::click_and_drag(),
            ))
        } else {
            None
        };
        let grip_hovered = grip_resp.as_ref().is_some_and(|r| r.hovered());
        rows_painter.text(
            grip_rect.center(),
            egui::Align2::CENTER_CENTER,
            code::GRIP_VERTICAL.to_string(),
            egui::FontId::new(12.5, icons::lucide_family()),
            if is_dragging_this || grip_hovered {
                pal.accent
            } else {
                pal.text_muted
            },
        );
        if grip_hovered && active_tl_drag.is_none() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        if grip_resp
            .as_ref()
            .is_some_and(|r| r.drag_started_by(egui::PointerButton::Primary))
        {
            started_tl_drag = Some(LayerDragState {
                source: LayerDragSource::TimelineHeader,
                from_idx: idx,
                element_id: el_snapshot.id,
            });
        }

        // Type icon (Lucide)
        let type_icon = match el_snapshot.element_type {
            SceneElementType::Shape => code::SHAPES,
            SceneElementType::Drawing => code::PEN_TOOL,
            SceneElementType::Text => code::TYPE_ICON,
            SceneElementType::Audio => code::MUSIC,
            SceneElementType::Camera => code::CAMERA,
            SceneElementType::NullObject => code::CROSSHAIR,
            SceneElementType::Scene => code::BOX,
        };
        rows_painter.text(
            Pos2::new(label_rect.left() + 31.0, label_rect.center().y),
            egui::Align2::CENTER_CENTER,
            type_icon.to_string(),
            egui::FontId::new(12.5, icons::lucide_family()),
            if el_snapshot.hidden || is_dragging_this {
                Color32::from_rgba_unmultiplied(
                    pal.text_muted.r(),
                    pal.text_muted.g(),
                    pal.text_muted.b(),
                    if is_dragging_this { 120 } else { 255 },
                )
            } else {
                tag_col
            },
        );

        // Eye visibility hit rect on right side of track header
        let eye_rect = Rect::from_center_size(
            Pos2::new(label_rect.right() - 16.0, label_rect.center().y),
            Vec2::splat(22.0),
        );
        let eye_hit = eye_rect.intersect(header_rows_clip);
        let eye_resp = if eye_hit.is_positive() {
            Some(ui.interact(
                eye_hit,
                ui.scope_id().with(("tl_eye", el_snapshot.id)),
                Sense::click(),
            ))
        } else {
            None
        };
        let eye_hovered = eye_resp.as_ref().is_some_and(|r| r.hovered());
        let eye_glyph = if el_snapshot.hidden {
            code::EYE_OFF
        } else {
            code::EYE
        };
        rows_painter.text(
            eye_rect.center(),
            egui::Align2::CENTER_CENTER,
            eye_glyph.to_string(),
            egui::FontId::new(12.5, icons::lucide_family()),
            if el_snapshot.hidden {
                pal.text_muted
            } else if eye_hovered {
                Color32::WHITE
            } else {
                pal.text_primary
            },
        );
        if let Some(er) = eye_resp {
            if er
                .on_hover_text(if el_snapshot.hidden {
                    "Show layer"
                } else {
                    "Hide layer"
                })
                .clicked()
            {
                let mut after = el_snapshot.clone();
                after.hidden = !after.hidden;
                pending_commit = Some(("Toggle Visibility", el_snapshot.clone(), after));
            }
        }

        // Clickable & draggable label area (excludes grip & eye button)
        let name_hit = Rect::from_min_max(
            Pos2::new(grip_rect.right() + 2.0, label_rect.top()),
            Pos2::new(eye_rect.left() - 2.0, label_rect.bottom()),
        )
        .intersect(header_rows_clip);
        if name_hit.is_positive() {
            let label_resp = ui.interact(
                name_hit,
                ui.scope_id().with(("tl_lbl", el_snapshot.id)),
                Sense::click_and_drag(),
            );
            if label_resp.clicked() {
                let (c_held, s_held) = ui.input(|i| (i.modifiers.ctrl || i.modifiers.command, i.modifiers.shift));
                ctrl.handle_layer_click(el_snapshot.id, c_held, s_held);
            }
            if label_resp.double_clicked() {
                if el_snapshot.element_type == SceneElementType::Text {
                    ctrl.select_only(el_snapshot.id);
                    ctrl.inspector_tab = crate::state::InspectorTab::Text;
                } else if el_snapshot.element_type == SceneElementType::Scene && el_snapshot.nested_scene.is_some() {
                    ctrl.enter_group(el_snapshot.id);
                }
            }
            if label_resp.drag_started_by(egui::PointerButton::Primary) {
                started_tl_drag = Some(LayerDragState {
                    source: LayerDragSource::TimelineHeader,
                    from_idx: idx,
                    element_id: el_snapshot.id,
                });
            }
            if label_resp.secondary_clicked() && !ctrl.is_selected(el_snapshot.id) {
                ctrl.select_only(el_snapshot.id);
            }
            let sel_cnt = ctrl.selected_elements.len().max(1);
            label_resp.context_menu(|ui| {
                if !ctrl.is_selected(el_snapshot.id) {
                    ctrl.select_only(el_snapshot.id);
                }
                if let Some(act) = show_layer_context_menu(ui, &el_snapshot, idx, element_count, sel_cnt, pal) {
                    pending_menu_action = Some(act);
                }
            });
        }

        let max_label_chars = 18;
        let display_name = if el_snapshot.label.chars().count() > max_label_chars {
            let short: String = el_snapshot.label.chars().take(max_label_chars - 1).collect();
            format!("{short}…")
        } else {
            el_snapshot.label.clone()
        };
        rows_painter.text(
            Pos2::new(label_rect.left() + 45.0, label_rect.center().y),
            egui::Align2::LEFT_CENTER,
            display_name,
            egui::FontId::proportional(11.8),
            if is_dragging_this {
                Color32::from_rgba_unmultiplied(
                    pal.text_primary.r(),
                    pal.text_primary.g(),
                    pal.text_primary.b(),
                    130,
                )
            } else if el_snapshot.hidden {
                pal.text_muted
            } else {
                pal.text_primary
            },
        );

        // Track background stripe
        let row_track_rect =
            Rect::from_min_size(Pos2::new(track_left, row_y), Vec2::new(track_w, ROW_H));
        lane_painter.rect_filled(row_track_rect, 0.0, bg_col);
        rows_painter.line_segment(
            [
                Pos2::new(full_rect.left(), row_y + ROW_H),
                Pos2::new(track_right, row_y + ROW_H),
            ],
            Stroke::new(0.5, pal.border),
        );
        // First click anywhere on an unselected layer's track row (including over dimmed keyframes)
        // focuses that layer cleanly without dragging or mutating any keyframe.
        if !is_selected && ctrl.timeline_drag.is_none() && ctrl.layer_drag.is_none() {
            let row_hit = row_track_rect.intersect(lane_rows_clip);
            if row_hit.is_positive() {
                let row_resp = ui.interact(
                    row_hit,
                    ui.scope_id().with(("tl_row_sel", el_snapshot.id)),
                    Sense::click(),
                );
                if row_resp.clicked_by(egui::PointerButton::Primary) {
                    let (c_held, s_held) =
                        ui.input(|i| (i.modifiers.ctrl || i.modifiers.command, i.modifiers.shift));
                    ctrl.handle_layer_click(el_snapshot.id, c_held, s_held);
                }
            }
        }

        // Clip bar positioned slightly lower so keyframe diamonds sit crisply above/on top edge
        let raw_x0 = time_to_x(f64::from(el_snapshot.start_time_ms));
        let raw_x1 = time_to_x(f64::from(el_snapshot.end_time_ms));
        let x0 = raw_x0.max(track_left);
        let x1 = raw_x1.min(track_right);
        let left_edge_visible = raw_x0 >= track_left - 2.0;
        let right_edge_visible = raw_x1 <= track_right + 2.0;
        if x1 > x0 + 4.0 {
            let bar_rect =
                Rect::from_min_max(Pos2::new(x0, row_y + 10.0), Pos2::new(x1, row_y + ROW_H - 4.0));
            let bar_fill = Color32::from_rgba_unmultiplied(
                tag_col.r(),
                tag_col.g(),
                tag_col.b(),
                if is_selected { 205 } else { 150 },
            );
            lane_painter.rect_filled(bar_rect, 4.0, bar_fill);
            // Distinct ElementTag accent strip on left edge of clip
            if left_edge_visible {
                lane_painter.rect_filled(
                    Rect::from_min_size(bar_rect.min, Vec2::new(5.0, bar_rect.height())),
                    2.0,
                    tag_col,
                );
            }
            if is_selected {
                lane_painter.rect_stroke(
                    bar_rect,
                    4.0,
                    Stroke::new(1.25, Color32::WHITE),
                    egui::StrokeKind::Inside,
                );
            }
            if ctrl.is_media_missing(el_snapshot.id) {
                lane_painter.rect_stroke(
                    bar_rect,
                    4.0,
                    Stroke::new(1.5, pal.danger),
                    egui::StrokeKind::Inside,
                );
                if bar_rect.width() >= 54.0 {
                    lane_painter.text(
                        bar_rect.left_center() + Vec2::new(8.0, 0.0),
                        egui::Align2::LEFT_CENTER,
                        "Missing",
                        egui::FontId::proportional(10.0),
                        pal.danger,
                    );
                }
            }

            // Audio waveform peaks
            if let Some(peaks) = ctrl.waveforms.get(&el_snapshot.id) {
                if !peaks.is_empty() {
                    let mid_y = bar_rect.center().y;
                    let half_h = bar_rect.height() * 0.42;
                    let step_x = bar_rect.width() / peaks.len() as f32;
                    let wave_col = Color32::from_rgba_unmultiplied(235, 255, 235, 195);
                    for (pi, &(mn, mx)) in peaks.iter().enumerate() {
                        let wx = bar_rect.left() + pi as f32 * step_x;
                        let y0 = mid_y - mx.clamp(0.0, 1.0) * half_h;
                        let y1 = mid_y - mn.clamp(-1.0, 0.0) * half_h;
                        lane_painter.line_segment(
                            [Pos2::new(wx, y0), Pos2::new(wx, y1.max(y0 + 1.0))],
                            Stroke::new(1.0, wave_col),
                        );
                    }
                }
            }

            // Non-overlapping left/right trim handles (wider in Touch-Friendly mode) + inner clip body
            let max_trim_w = if ctrl.config.touch_friendly_targets { 20.0 } else { 10.0 };
            let handle_w = (bar_rect.width() * 0.35).clamp(4.0, max_trim_w);
            let left_h = if left_edge_visible {
                Rect::from_min_size(bar_rect.min, Vec2::new(handle_w, bar_rect.height()))
                    .intersect(lane_rows_clip)
            } else {
                Rect::NOTHING
            };
            let right_h = if right_edge_visible {
                Rect::from_min_size(
                    Pos2::new(bar_rect.right() - handle_w, bar_rect.top()),
                    Vec2::new(handle_w, bar_rect.height()),
                )
                .intersect(lane_rows_clip)
            } else {
                Rect::NOTHING
            };
            let body_left = if left_edge_visible && left_h.is_positive() {
                left_h.right()
            } else {
                bar_rect.left()
            };
            let body_right = if right_edge_visible && right_h.is_positive() {
                right_h.left()
            } else {
                bar_rect.right()
            };
            let body_rect = Rect::from_min_max(
                Pos2::new(body_left, bar_rect.top()),
                Pos2::new(body_right.max(body_left), bar_rect.bottom()),
            )
            .intersect(lane_rows_clip);

            let l_resp = if left_edge_visible && left_h.is_positive() {
                Some(ui.interact(
                    left_h,
                    ui.scope_id().with(("tl_in", el_snapshot.id)),
                    Sense::click_and_drag(),
                ))
            } else {
                None
            };
            let r_resp = if right_edge_visible && right_h.is_positive() {
                Some(ui.interact(
                    right_h,
                    ui.scope_id().with(("tl_out", el_snapshot.id)),
                    Sense::click_and_drag(),
                ))
            } else {
                None
            };
            let b_resp = if body_rect.is_positive() {
                Some(ui.interact(
                    body_rect,
                    ui.scope_id().with(("tl_bar", el_snapshot.id)),
                    Sense::click_and_drag(),
                ))
            } else {
                None
            };

            let l_hovered = l_resp.as_ref().is_some_and(|r| r.hovered());
            let r_hovered = r_resp.as_ref().is_some_and(|r| r.hovered());
            if is_selected || l_hovered || r_hovered {
                let grip_col = Color32::from_rgba_unmultiplied(255, 255, 255, 220);
                if left_edge_visible {
                    lane_painter.rect_filled(
                        Rect::from_center_size(
                            Pos2::new(bar_rect.left() + 4.0, bar_rect.center().y),
                            Vec2::new(2.2, bar_rect.height() * 0.55),
                        ),
                        1.0,
                        if l_hovered { Color32::WHITE } else { grip_col },
                    );
                }
                if right_edge_visible {
                    lane_painter.rect_filled(
                        Rect::from_center_size(
                            Pos2::new(bar_rect.right() - 4.0, bar_rect.center().y),
                            Vec2::new(2.2, bar_rect.height() * 0.55),
                        ),
                        1.0,
                        if r_hovered { Color32::WHITE } else { grip_col },
                    );
                }
            }
            if ctrl.timeline_drag.is_none() && (l_hovered || r_hovered) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }

            if b_resp.as_ref().is_some_and(|r| r.clicked())
                || l_resp.as_ref().is_some_and(|r| r.clicked())
                || r_resp.as_ref().is_some_and(|r| r.clicked())
            {
                let (c_held, s_held) = ui.input(|i| (i.modifiers.ctrl || i.modifiers.command, i.modifiers.shift));
                ctrl.handle_layer_click(el_snapshot.id, c_held, s_held);
            }
            if let Some(br) = b_resp.as_ref() {
                if br.secondary_clicked() && !ctrl.is_selected(el_snapshot.id) {
                    ctrl.select_only(el_snapshot.id);
                }
                let sel_cnt = ctrl.selected_elements.len().max(1);
                br.context_menu(|ui| {
                    if !ctrl.is_selected(el_snapshot.id) {
                        ctrl.select_only(el_snapshot.id);
                    }
                    if let Some(act) = show_layer_context_menu(ui, &el_snapshot, idx, element_count, sel_cnt, pal) {
                        pending_menu_action = Some(act);
                    }
                });
            }

            // Capture anchor-based drag session on pointer-down so fast drags never drop frames or spam UndoStack
            if ctrl.timeline_drag.is_none() {
                let press_x = ui
                    .input(|i| i.pointer.press_origin().or_else(|| i.pointer.latest_pos()))
                    .map(|p| p.x);
                if let Some(ax) = press_x {
                    if l_resp
                        .as_ref()
                        .is_some_and(|r| r.drag_started_by(egui::PointerButton::Primary))
                    {
                        if !ctrl.is_selected(el_snapshot.id) {
                            ctrl.select_only(el_snapshot.id);
                        }
                        started_clip_drag = Some(TimelineDragState {
                            element_id: el_snapshot.id,
                            mode: TimelineDragMode::TrimLeft,
                            anchor_x: ax,
                            initial_start_ms: el_snapshot.start_time_ms,
                            initial_end_ms: el_snapshot.end_time_ms,
                            initial_el: el_snapshot.clone(),
                        });
                    } else if r_resp
                        .as_ref()
                        .is_some_and(|r| r.drag_started_by(egui::PointerButton::Primary))
                    {
                        if !ctrl.is_selected(el_snapshot.id) {
                            ctrl.select_only(el_snapshot.id);
                        }
                        started_clip_drag = Some(TimelineDragState {
                            element_id: el_snapshot.id,
                            mode: TimelineDragMode::TrimRight,
                            anchor_x: ax,
                            initial_start_ms: el_snapshot.start_time_ms,
                            initial_end_ms: el_snapshot.end_time_ms,
                            initial_el: el_snapshot.clone(),
                        });
                    } else if b_resp
                        .as_ref()
                        .is_some_and(|r| r.drag_started_by(egui::PointerButton::Primary))
                    {
                        if !ctrl.is_selected(el_snapshot.id) {
                            ctrl.select_only(el_snapshot.id);
                        }
                        started_clip_drag = Some(TimelineDragState {
                            element_id: el_snapshot.id,
                            mode: TimelineDragMode::MoveClip,
                            anchor_x: ax,
                            initial_start_ms: el_snapshot.start_time_ms,
                            initial_end_ms: el_snapshot.end_time_ms,
                            initial_el: el_snapshot.clone(),
                        });
                    }
                }
            }
        }

        // Keyframe diamonds positioned cleanly above the clip bar.
        // Layer focus gate + active Move / Text / Effect context gate:
        // - Active (layer selected AND matching Inspector context): crisp, interactive, draggable with snap.
        // - Inactive (unselected layer OR wrong tab / unfocused effect): dimmed read-only indicator.
        let alt_held_kf = ui.input(|i| i.modifiers.alt);
        let kf_times = collect_keyframe_refs(&el_snapshot);
        for (prop, kf_idx, local_t) in kf_times {
            let abs_t = f64::from(el_snapshot.start_time_ms) + local_t;
            let kx = time_to_x(abs_t);
            if kx < track_left || kx > track_right {
                continue;
            }
            let center = Pos2::new(kx, row_y + 7.5);
            let interactive = is_selected && ctrl.is_keyframe_context_active(el_snapshot.id, prop);
            let kf_token = SelectedKeyframe {
                element_id: el_snapshot.id,
                prop,
                index: kf_idx,
            };
            let selected = interactive && ctrl.is_keyframe_selected(kf_token);
            let d = if selected {
                5.4
            } else if interactive {
                4.2
            } else {
                3.4
            };
            let diamond = vec![
                Pos2::new(center.x, center.y - d),
                Pos2::new(center.x + d, center.y),
                Pos2::new(center.x, center.y + d),
                Pos2::new(center.x - d, center.y),
            ];
            let fill = if selected {
                pal.keyframe_selected
            } else if interactive {
                pal.keyframe_idle
            } else {
                Color32::from_rgba_unmultiplied(
                    pal.keyframe_idle.r(),
                    pal.keyframe_idle.g(),
                    pal.keyframe_idle.b(),
                    75,
                )
            };
            let stroke_col = if selected {
                Color32::WHITE
            } else if interactive {
                pal.bg_deep
            } else {
                Color32::from_rgba_unmultiplied(pal.bg_deep.r(), pal.bg_deep.g(), pal.bg_deep.b(), 95)
            };
            lane_painter.add(egui::Shape::convex_polygon(
                diamond,
                fill,
                Stroke::new(if interactive { 1.2 } else { 0.9 }, stroke_col),
            ));

            if !interactive || ctrl.timeline_drag.is_some() || ctrl.layer_drag.is_some() {
                continue;
            }

            let kf_hit_sz = if ctrl.config.touch_friendly_targets { 22.0 } else { 13.0 };
            let kf_hit = Rect::from_center_size(center, Vec2::splat(kf_hit_sz)).intersect(lane_rows_clip);
            if !kf_hit.is_positive() {
                continue;
            }
            let kf_resp = ui.interact(
                kf_hit,
                ui.scope_id().with(("kf", el_snapshot.id, prop as u8, kf_idx)),
                Sense::click_and_drag(),
            );
            if kf_resp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            } else if kf_resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }

            if kf_resp.clicked() {
                let shift_held = ui.input(|i| i.modifiers.shift);
                ctrl.active_prop = prop;
                ctrl.playhead_ms = abs_t.clamp(0.0, content_ms);
                if shift_held {
                    ctrl.toggle_keyframe_selection(kf_token);
                } else {
                    ctrl.select_single_keyframe(kf_token);
                }
            }
            if kf_resp.secondary_clicked() {
                delete_selected_keyframe(ctrl, kf_token);
            }
            if kf_resp.dragged() {
                let dt = f64::from(kf_resp.drag_delta().x / px_per_ms);
                if dt.abs() > 0.25 {
                    let min_t = 0.0;
                    let max_t = dm_core::clamp_keyframe_local_time_ms(&el_snapshot, f64::INFINITY);
                    let mut target_local = (local_t + dt).clamp(min_t, max_t);
                    if ctrl.viewport.snap_enabled && !alt_held_kf {
                        let snap_tol_ms = f64::from(8.0 / px_per_ms.max(1e-4));
                        let targets = collect_snap_targets(&ctrl.scene, ctrl.playhead_ms, el_snapshot.id);
                        let raw_abs = f64::from(el_snapshot.start_time_ms) + target_local;
                        if let Some(snapped_abs) = find_snap_target(raw_abs, &targets, snap_tol_ms) {
                            target_local = (snapped_abs - f64::from(el_snapshot.start_time_ms)).clamp(min_t, max_t);
                            kf_snap_guide_ms = Some(f64::from(el_snapshot.start_time_ms) + target_local);
                        }
                    }
                    let applied_dt = target_local - local_t;
                    if applied_dt.abs() > 0.01 {
                        let mut after = el_snapshot.clone();
                        let group_selected = ctrl.selected_keyframes.contains(&kf_token)
                            && ctrl.selected_keyframes.len() > 1;
                        if group_selected {
                            let same_layer: Vec<SelectedKeyframe> = ctrl
                                .selected_keyframes
                                .iter()
                                .copied()
                                .filter(|k| k.element_id == el_snapshot.id)
                                .collect();
                            for item in same_layer {
                                move_keyframe(&mut after, item.prop, item.index, applied_dt);
                            }
                            pending_commit = Some(("Move Keyframes", el_snapshot.clone(), after));
                        } else {
                            move_keyframe(&mut after, prop, kf_idx, applied_dt);
                            pending_commit = Some(("Move Keyframe", el_snapshot.clone(), after));
                        }
                    }
                }
            }
        }

        // Effect parameter keyframe diamonds (active only when layer selected + Effects tab + matching effect focused)
        let fx_kfs = collect_effect_keyframe_refs(&el_snapshot);
        for (inst_id, param_name, kf_idx, local_t) in fx_kfs {
            let abs_t = f64::from(el_snapshot.start_time_ms) + local_t;
            let kx = time_to_x(abs_t);
            if kx < track_left || kx > track_right {
                continue;
            }
            let center = Pos2::new(kx, row_y + 7.5);
            let interactive = is_selected && ctrl.is_effect_keyframe_context_active(el_snapshot.id, inst_id);
            let d = if interactive { 4.2 } else { 3.2 };
            let diamond = vec![
                Pos2::new(center.x, center.y - d),
                Pos2::new(center.x + d, center.y),
                Pos2::new(center.x, center.y + d),
                Pos2::new(center.x - d, center.y),
            ];
            let fill = if interactive {
                pal.accent
            } else {
                Color32::from_rgba_unmultiplied(pal.accent.r(), pal.accent.g(), pal.accent.b(), 65)
            };
            let stroke_col = if interactive {
                Color32::WHITE
            } else {
                Color32::from_rgba_unmultiplied(pal.bg_deep.r(), pal.bg_deep.g(), pal.bg_deep.b(), 90)
            };
            lane_painter.add(egui::Shape::convex_polygon(
                diamond,
                fill,
                Stroke::new(if interactive { 1.1 } else { 0.85 }, stroke_col),
            ));

            if !interactive || ctrl.timeline_drag.is_some() || ctrl.layer_drag.is_some() {
                continue;
            }
            let kf_hit_sz = if ctrl.config.touch_friendly_targets { 22.0 } else { 13.0 };
            let kf_hit = Rect::from_center_size(center, Vec2::splat(kf_hit_sz)).intersect(lane_rows_clip);
            if !kf_hit.is_positive() {
                continue;
            }
            let kf_resp = ui.interact(
                kf_hit,
                ui.scope_id().with(("fx_kf", el_snapshot.id, inst_id, param_name.as_str(), kf_idx)),
                Sense::click_and_drag(),
            );
            if kf_resp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            } else if kf_resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
            if kf_resp.clicked() {
                ctrl.playhead_ms = abs_t.clamp(0.0, content_ms);
            }
            if kf_resp.dragged() {
                let dt = f64::from(kf_resp.drag_delta().x / px_per_ms);
                if dt.abs() > 0.25 {
                    let min_t = 0.0;
                    let max_t = dm_core::clamp_keyframe_local_time_ms(&el_snapshot, f64::INFINITY);
                    let mut target_local = (local_t + dt).clamp(min_t, max_t);
                    if ctrl.viewport.snap_enabled && !alt_held_kf {
                        let snap_tol_ms = f64::from(8.0 / px_per_ms.max(1e-4));
                        let targets = collect_snap_targets(&ctrl.scene, ctrl.playhead_ms, el_snapshot.id);
                        let raw_abs = f64::from(el_snapshot.start_time_ms) + target_local;
                        if let Some(snapped_abs) = find_snap_target(raw_abs, &targets, snap_tol_ms) {
                            target_local = (snapped_abs - f64::from(el_snapshot.start_time_ms)).clamp(min_t, max_t);
                            kf_snap_guide_ms = Some(f64::from(el_snapshot.start_time_ms) + target_local);
                        }
                    }
                    let applied_dt = target_local - local_t;
                    if applied_dt.abs() > 0.01 {
                        let mut after = el_snapshot.clone();
                        move_effect_keyframe(&mut after, inst_id, &param_name, kf_idx, applied_dt);
                        pending_commit = Some(("Move Effect Keyframe", el_snapshot.clone(), after));
                    }
                }
            }
        }
    }

    // Visual distinction for the extra `+1.0s` workspace tail padding past actual composition end
    let comp_end_x = time_to_x(content_ms);
    if comp_end_x < track_right {
        let tail_left = comp_end_x.max(track_left);
        let tail_rect = Rect::from_min_max(
            Pos2::new(tail_left, rows_top),
            Pos2::new(track_right, content_bottom),
        );
        lane_painter.rect_filled(
            tail_rect,
            0.0,
            Color32::from_rgba_unmultiplied(6, 9, 12, 82),
        );
        if comp_end_x >= track_left {
            ph_painter.line_segment(
                [Pos2::new(comp_end_x, ruler_rect.top()), Pos2::new(comp_end_x, content_bottom)],
                Stroke::new(
                    1.2,
                    Color32::from_rgba_unmultiplied(
                        pal.border_strong.r(),
                        pal.border_strong.g(),
                        pal.border_strong.b(),
                        200,
                    ),
                ),
            );
            if track_right - comp_end_x >= 44.0 {
                // Place `+1.0s` pill cleanly at right end of tail area without colliding with timecode ticks
                let badge_w = 36.0;
                let badge_h = 13.0;
                let right_candidate = Rect::from_min_size(
                    Pos2::new(track_right - badge_w - 4.0, ruler_rect.bottom() - badge_h - 3.0),
                    Vec2::new(badge_w, badge_h),
                );
                let left_candidate = Rect::from_min_size(
                    Pos2::new(comp_end_x + 6.0, ruler_rect.bottom() - badge_h - 3.0),
                    Vec2::new(badge_w, badge_h),
                );
                let chosen = if tick_label_rects
                    .iter()
                    .all(|r| !r.intersects(right_candidate.expand(3.0)))
                {
                    Some(right_candidate)
                } else if tick_label_rects
                    .iter()
                    .all(|r| !r.intersects(left_candidate.expand(3.0)))
                {
                    Some(left_candidate)
                } else {
                    None
                };
                if let Some(badge) = chosen {
                    ph_painter.rect_filled(
                        badge,
                        3.0,
                        Color32::from_rgba_unmultiplied(
                            pal.bg_elevated.r(),
                            pal.bg_elevated.g(),
                            pal.bg_elevated.b(),
                            220,
                        ),
                    );
                    ph_painter.text(
                        badge.center(),
                        egui::Align2::CENTER_CENTER,
                        "+1.0s",
                        egui::FontId::monospace(9.0),
                        pal.text_muted,
                    );
                }
            }
        }
    }

    if let Some(drag) = started_tl_drag {
        ctrl.layer_drag = Some(drag);
        if !ctrl.is_selected(drag.element_id) {
            ctrl.select_only(drag.element_id);
        }
    }
    if let Some(clip_drag) = started_clip_drag {
        ctrl.timeline_drag = Some(clip_drag);
    }

    // Active anchor-based trim / move drag session with magnetic snapping & dynamic duration extend
    let mut active_snap_ms: Option<f64> = kf_snap_guide_ms;
    if let Some(drag) = ctrl.timeline_drag.clone() {
        let (ptr_pos, ptr_down, alt_held) = ui.input(|i| {
            (
                i.pointer.latest_pos(),
                i.pointer.primary_down(),
                i.modifiers.alt,
            )
        });
        match drag.mode {
            TimelineDragMode::TrimLeft | TimelineDragMode::TrimRight => {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            TimelineDragMode::MoveClip => {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
        }
        let max_project_ms: i32 = 600_000; // 10 min safety cap while dynamically extending
        let min_dur = 100.min(ctrl.scene.total_time_ms.max(100));
        let snap_enabled = ctrl.viewport.snap_enabled && !alt_held;
        let snap_tol_ms = f64::from(8.0 / px_per_ms.max(1e-4));
        let snap_targets = if snap_enabled {
            collect_snap_targets(&ctrl.scene, ctrl.playhead_ms, drag.element_id)
        } else {
            Vec::new()
        };

        if let Some(pos) = ptr_pos {
            let total_dt = ((pos.x - drag.anchor_x) / px_per_ms).round() as i32;
            let mut extended_end: Option<i32> = None;

            if let Some(el) = ctrl.scene.element_mut(drag.element_id) {
                match drag.mode {
                    TimelineDragMode::TrimLeft => {
                        let raw_start = (drag.initial_start_ms + total_dt)
                            .clamp(0, (drag.initial_end_ms - min_dur).max(0));
                        let snapped = if snap_enabled {
                            find_snap_target(f64::from(raw_start), &snap_targets, snap_tol_ms)
                        } else {
                            None
                        };
                        let new_start = if let Some(s) = snapped {
                            let v = (s.round() as i32).clamp(0, (drag.initial_end_ms - min_dur).max(0));
                            active_snap_ms = Some(f64::from(v));
                            v
                        } else {
                            raw_start
                        };
                        el.start_time_ms = new_start;
                    }
                    TimelineDragMode::TrimRight => {
                        let raw_end = (drag.initial_end_ms + total_dt)
                            .clamp(drag.initial_start_ms + min_dur, max_project_ms);
                        let snapped = if snap_enabled {
                            find_snap_target(f64::from(raw_end), &snap_targets, snap_tol_ms)
                        } else {
                            None
                        };
                        let new_end = if let Some(s) = snapped {
                            let v = (s.round() as i32)
                                .clamp(drag.initial_start_ms + min_dur, max_project_ms);
                            active_snap_ms = Some(f64::from(v));
                            v
                        } else {
                            raw_end
                        };
                        el.end_time_ms = new_end;
                        if el.element_type != SceneElementType::Audio {
                            el.out_time_ms = new_end;
                        }
                        extended_end = Some(new_end);
                    }
                    TimelineDragMode::MoveClip => {
                        let dur = drag.initial_end_ms - drag.initial_start_ms;
                        let max_start = (max_project_ms - dur).max(0);
                        let raw_start = (drag.initial_start_ms + total_dt).clamp(0, max_start);
                        let raw_end = raw_start + dur;
                        let mut new_start = raw_start;
                        if snap_enabled {
                            let s_start = find_snap_target(f64::from(raw_start), &snap_targets, snap_tol_ms);
                            let s_end = find_snap_target(f64::from(raw_end), &snap_targets, snap_tol_ms);
                            let d_start = s_start.map(|s| (s - f64::from(raw_start)).abs()).unwrap_or(f64::INFINITY);
                            let d_end = s_end.map(|s| (s - f64::from(raw_end)).abs()).unwrap_or(f64::INFINITY);
                            if d_start <= d_end {
                                if let Some(s) = s_start {
                                    new_start = (s.round() as i32).clamp(0, max_start);
                                    active_snap_ms = Some(f64::from(new_start));
                                }
                            } else if let Some(s) = s_end {
                                let target_end = (s.round() as i32).clamp(dur, max_project_ms);
                                new_start = target_end - dur;
                                active_snap_ms = Some(f64::from(target_end));
                            }
                        }
                        el.start_time_ms = new_start;
                        el.end_time_ms = new_start + dur;
                        if el.element_type != SceneElementType::Audio {
                            el.out_time_ms = new_start + dur;
                        }
                        extended_end = Some(new_start + dur);
                    }
                }
            }
            // Dynamically extend timeline ceiling while dragging past current end
            if let Some(end_ms) = extended_end {
                if end_ms > ctrl.scene.total_time_ms {
                    ctrl.scene.total_time_ms = end_ms;
                    ctrl.scene.re_timing_out_mark_ms = end_ms;
                }
            }
        }
        if !ptr_down {
            if let Some(after) = ctrl.scene.element(drag.element_id).cloned() {
                if after.start_time_ms != drag.initial_start_ms
                    || after.end_time_ms != drag.initial_end_ms
                {
                    let label = match drag.mode {
                        TimelineDragMode::TrimLeft => "Trim Left",
                        TimelineDragMode::TrimRight => "Trim Right",
                        TimelineDragMode::MoveClip => "Move Clip",
                    };
                    // Restore initial state briefly so UndoStack records exact before -> after once
                    if let Some(el_mut) = ctrl.scene.element_mut(drag.element_id) {
                        *el_mut = drag.initial_el.clone();
                    }
                    ctrl.commit_element_edit(label, drag.initial_el, after);
                }
            }
            ctrl.timeline_drag = None;
            ctrl.sync_scene_duration();
        }
    }

    // Active drag insertion indicator & drop commit for Timeline track headers
    if let Some(drag) = ctrl
        .layer_drag
        .filter(|d| d.source == LayerDragSource::TimelineHeader && d.from_idx < element_count)
    {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        let ptr_pos = ui.input(|i| i.pointer.latest_pos());
        let ptr_down = ui.input(|i| i.pointer.primary_down());

        let mut target_gap = drag.from_idx;
        if let (Some(pos), false) = (ptr_pos, visible_rows.is_empty()) {
            // Auto-scroll vertically when dragging near top/bottom edge of visible tracks
            if needs_vscroll {
                if pos.y < rows_top + 16.0 {
                    ctrl.timeline_scroll_y = (ctrl.timeline_scroll_y - 4.0).clamp(0.0, max_scroll_y);
                    ui.ctx().request_repaint();
                } else if pos.y > content_bottom - 16.0 {
                    ctrl.timeline_scroll_y = (ctrl.timeline_scroll_y + 4.0).clamp(0.0, max_scroll_y);
                    ui.ctx().request_repaint();
                }
            }
            target_gap = visible_rows.last().map(|(i, _)| i + 1).unwrap_or(element_count);
            for &(row_idx, rect) in &visible_rows {
                if pos.y < rect.center().y {
                    target_gap = row_idx;
                    break;
                }
            }
            let line_y = if target_gap <= visible_rows[0].0 {
                visible_rows[0].1.top()
            } else if let Some(&(_, r)) = visible_rows.iter().find(|&&(i, _)| i == target_gap) {
                r.top()
            } else {
                visible_rows[visible_rows.len() - 1].1.bottom()
            };

            let fg = ui.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("timeline_drop_indicator"),
            ));
            // Bold accent insertion line over track header
            fg.line_segment(
                [Pos2::new(full_rect.left(), line_y), Pos2::new(track_left, line_y)],
                Stroke::new(2.5, pal.accent),
            );
            fg.circle_filled(Pos2::new(full_rect.left() + 3.0, line_y), 3.8, pal.accent);
            fg.circle_filled(Pos2::new(track_left - 2.0, line_y), 3.8, pal.accent);
            // Soft guide line echoing across timeline track region
            fg.line_segment(
                [Pos2::new(track_left, line_y), Pos2::new(track_right, line_y)],
                Stroke::new(
                    1.2,
                    Color32::from_rgba_unmultiplied(pal.accent.r(), pal.accent.g(), pal.accent.b(), 150),
                ),
            );
        }

        if !ptr_down {
            if let Some(to) = resolve_drop_index(drag.from_idx, target_gap, element_count) {
                pending_reorder = Some((drag.from_idx, to));
            }
            ctrl.layer_drag = None;
        }
    }

    if let Some((lbl, before, after)) = pending_commit {
        ctrl.commit_element_edit(lbl, before, after);
    }
    if let Some((from, to)) = pending_reorder {
        ctrl.reorder_layer(from, to);
    }
    if let Some(act) = pending_menu_action {
        apply_layer_menu_action(ctrl, act);
    }

    // 3. Dedicated Vertical Scrollbar (synchronized headers + clip lanes)
    if needs_vscroll {
        let vsb_header = Rect::from_min_max(
            Pos2::new(track_right, full_rect.top()),
            Pos2::new(full_rect.right(), rows_top),
        );
        painter.rect_filled(vsb_header, 0.0, pal.bg_elevated);
        painter.line_segment(
            [vsb_header.left_bottom(), vsb_header.right_bottom()],
            Stroke::new(1.0, pal.border),
        );

        let vsb_rect = Rect::from_min_max(
            Pos2::new(track_right, rows_top),
            Pos2::new(full_rect.right(), content_bottom),
        );
        painter.rect_filled(vsb_rect, 0.0, pal.bg_elevated);
        painter.line_segment(
            [vsb_rect.left_top(), vsb_rect.left_bottom()],
            Stroke::new(0.75, pal.border),
        );

        let v_ratio = (row_area_h / total_rows_h).clamp(0.08, 1.0);
        let vthumb_h = (row_area_h * v_ratio).clamp(24.0, row_area_h);
        let v_travel = (row_area_h - vthumb_h).max(1.0);
        let v_frac = (ctrl.timeline_scroll_y / max_scroll_y).clamp(0.0, 1.0);
        let vthumb_y = rows_top + v_frac * v_travel;
        let vthumb_rect = Rect::from_min_size(
            Pos2::new(track_right + 2.0, vthumb_y),
            Vec2::new((vsb_w - 4.0).max(4.0), vthumb_h),
        );
        let vsb_resp = ui.interact(
            vsb_rect,
            ui.scope_id().with("tl_vscroll_bar"),
            Sense::click_and_drag(),
        );
        let v_thumb_fill = if ctrl.timeline_vscroll_drag.is_some() {
            pal.accent
        } else if vsb_resp.hovered() {
            pal.text_secondary
        } else {
            pal.border_strong
        };
        painter.rect_filled(vthumb_rect, 4.0, v_thumb_fill);

        if vsb_resp.drag_started_by(egui::PointerButton::Primary) {
            if let Some(ay) = ui
                .input(|i| i.pointer.press_origin().or_else(|| i.pointer.latest_pos()))
                .map(|p| p.y)
            {
                if vthumb_rect.contains(Pos2::new(vthumb_rect.center().x, ay)) {
                    ctrl.timeline_vscroll_drag = Some((ay, ctrl.timeline_scroll_y));
                } else {
                    let jump_frac = ((ay - rows_top - vthumb_h * 0.5) / v_travel).clamp(0.0, 1.0);
                    ctrl.timeline_scroll_y = jump_frac * max_scroll_y;
                    ctrl.timeline_vscroll_drag = Some((ay, ctrl.timeline_scroll_y));
                }
            }
        } else if vsb_resp.clicked_by(egui::PointerButton::Primary) {
            if let Some(pos) = vsb_resp.interact_pointer_pos() {
                let jump_frac = ((pos.y - rows_top - vthumb_h * 0.5) / v_travel).clamp(0.0, 1.0);
                ctrl.timeline_scroll_y = jump_frac * max_scroll_y;
            }
        }
        if let Some((anchor_y, init_scroll_y)) = ctrl.timeline_vscroll_drag {
            let (ptr_pos, ptr_down) =
                ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down()));
            if let Some(pos) = ptr_pos {
                let df = (pos.y - anchor_y) / v_travel;
                ctrl.timeline_scroll_y = (init_scroll_y + df * max_scroll_y).clamp(0.0, max_scroll_y);
            }
            if !ptr_down {
                ctrl.timeline_vscroll_drag = None;
            }
        }
    } else {
        ctrl.timeline_vscroll_drag = None;
    }

    // 4. Dedicated Horizontal Scrollbar along bottom of Timeline tracks
    let sb_corner = Rect::from_min_max(
        Pos2::new(full_rect.left(), content_bottom),
        Pos2::new(track_left, full_rect.bottom()),
    );
    painter.rect_filled(sb_corner, 0.0, pal.bg_panel);
    painter.line_segment(
        [
            Pos2::new(full_rect.left(), content_bottom),
            Pos2::new(full_rect.right(), content_bottom),
        ],
        Stroke::new(0.75, pal.border),
    );
    let sb_rect = Rect::from_min_max(
        Pos2::new(track_left, content_bottom),
        Pos2::new(track_right, full_rect.bottom()),
    );
    painter.rect_filled(sb_rect, 0.0, pal.bg_elevated);
    if needs_vscroll {
        let br_cap = Rect::from_min_max(
            Pos2::new(track_right, content_bottom),
            Pos2::new(full_rect.right(), full_rect.bottom()),
        );
        painter.rect_filled(br_cap, 0.0, pal.bg_panel);
    }
    if max_scroll_now > 1.0 {
        let ratio = (visible_ms / view_total_ms).clamp(0.05, 1.0) as f32;
        let thumb_w = (track_w * ratio).clamp(28.0, track_w);
        let travel = (track_w - thumb_w).max(1.0);
        let frac = (ctrl.timeline_scroll_ms / max_scroll_now).clamp(0.0, 1.0) as f32;
        let thumb_x = track_left + frac * travel;
        let thumb_rect = Rect::from_min_size(
            Pos2::new(thumb_x, content_bottom + 2.0),
            Vec2::new(thumb_w, SCROLLBAR_H - 4.0),
        );
        let sb_resp = ui.interact(
            sb_rect,
            ui.scope_id().with("tl_hscroll_bar"),
            Sense::click_and_drag(),
        );
        let hovered = sb_resp.hovered();
        let active_sb = ctrl.timeline_scroll_drag.is_some();
        let thumb_fill = if active_sb {
            pal.accent
        } else if hovered {
            pal.text_secondary
        } else {
            pal.border_strong
        };
        painter.rect_filled(thumb_rect, 4.0, thumb_fill);

        if sb_resp.drag_started_by(egui::PointerButton::Primary) {
            if let Some(ax) = ui.input(|i| i.pointer.press_origin().or_else(|| i.pointer.latest_pos())).map(|p| p.x) {
                if thumb_rect.contains(Pos2::new(ax, thumb_rect.center().y)) {
                    ctrl.timeline_scroll_drag = Some((ax, ctrl.timeline_scroll_ms));
                } else {
                    let jump_frac = ((ax - track_left - thumb_w * 0.5) / travel).clamp(0.0, 1.0);
                    ctrl.timeline_scroll_ms = f64::from(jump_frac) * max_scroll_now;
                    ctrl.timeline_scroll_drag = Some((ax, ctrl.timeline_scroll_ms));
                }
            }
        } else if sb_resp.clicked_by(egui::PointerButton::Primary) {
            if let Some(pos) = sb_resp.interact_pointer_pos() {
                let jump_frac = ((pos.x - track_left - thumb_w * 0.5) / travel).clamp(0.0, 1.0);
                ctrl.timeline_scroll_ms = f64::from(jump_frac) * max_scroll_now;
            }
        }
        if let Some((anchor_x, init_scroll)) = ctrl.timeline_scroll_drag {
            let (ptr_pos, ptr_down) =
                ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down()));
            if let Some(pos) = ptr_pos {
                let df = (pos.x - anchor_x) / travel;
                ctrl.timeline_scroll_ms =
                    (init_scroll + f64::from(df) * max_scroll_now).clamp(0.0, max_scroll_now);
            }
            if !ptr_down {
                ctrl.timeline_scroll_drag = None;
            }
        }
    }

    // Active magnetic snap guide line (ruler top to bottom of tracks)
    if let Some(snap_t) = active_snap_ms {
        let sx = time_to_x(snap_t);
        if sx >= track_left && sx <= track_right {
            ph_painter.line_segment(
                [Pos2::new(sx, ruler_rect.top()), Pos2::new(sx, content_bottom)],
                Stroke::new(1.5, pal.snap_guide),
            );
        }
    }

    // 5. High-contrast Playhead line rendered full-height from ruler to bottom of tracks
    let px = time_to_x(ctrl.playhead_ms);
    if px >= track_left && px <= track_right {
        // Subtle dark casing so playhead remains readable over bright clip bars
        ph_painter.line_segment(
            [Pos2::new(px, ruler_rect.top()), Pos2::new(px, content_bottom)],
            Stroke::new(3.6, Color32::from_rgba_unmultiplied(6, 9, 12, 190)),
        );
        ph_painter.line_segment(
            [Pos2::new(px, ruler_rect.top()), Pos2::new(px, content_bottom)],
            Stroke::new(2.0, pal.playhead),
        );
        let tri = vec![
            Pos2::new(px - 6.5, ruler_rect.top()),
            Pos2::new(px + 6.5, ruler_rect.top()),
            Pos2::new(px, ruler_rect.top() + 10.0),
        ];
        ph_painter.add(egui::Shape::convex_polygon(
            tri,
            pal.playhead,
            Stroke::new(1.0, Color32::from_rgb(6, 9, 12)),
        ));
    }
}

/// Centered, fixed-size visual `+` Add Layer modal with category tabs (`Shape`, `Media`, `Audio`, `Object`),
/// strict `5x4` grid for all 20 Live Shapes, and a dedicated right-hand `Quick Add` column.
pub fn show_add_layer_popover(ctrl: &mut EditorController, ctx: &egui::Context) {
    if !ctrl.add_layer_open {
        return;
    }
    let pal = Palette::for_theme(ctrl.config.theme);
    let screen = ctx.content_rect();
    let modal_w = (screen.width() - 64.0).clamp(560.0, 640.0);
    let modal_h = (screen.height() - 64.0).clamp(380.0, 420.0);
    let mut close_after = false;

    // Subtle modal scrim backdrop; clicking outside closes modal
    egui::Area::new(egui::Id::unique("add_layer_backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let resp = ui.allocate_response(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(screen, 0.0, Color32::from_rgba_unmultiplied(6, 9, 12, 168));
            if resp.clicked() {
                close_after = true;
            }
        });

    egui::Window::new("add_layer_modal")
        .order(egui::Order::Foreground)
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .fixed_size(Vec2::new(modal_w, modal_h))
        .frame(
            egui::Frame::new()
                .fill(pal.bg_panel)
                .stroke(Stroke::new(1.0, pal.border_strong))
                .corner_radius(12.0)
                .inner_margin(0.0),
        )
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;

            // 1. Header bar: Title + Horizontal Category Tabs + Close button
            let header_h = 52.0;
            let (hdr_rect, _) =
                ui.allocate_exact_size(Vec2::new(modal_w, header_h), Sense::hover());
            let hp = ui.painter_at(hdr_rect);
            hp.rect_filled(
                hdr_rect,
                egui::CornerRadius {
                    nw: 12,
                    ne: 12,
                    sw: 0,
                    se: 0,
                },
                pal.bg_elevated,
            );
            hp.line_segment(
                [hdr_rect.left_bottom(), hdr_rect.right_bottom()],
                Stroke::new(1.0, pal.border),
            );

            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(hdr_rect.shrink2(Vec2::new(16.0, 10.0)))
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(icons::glyph_colored(code::PLUS, 15.0, pal.accent_text));
                    ui.label(
                        RichText::new("Add Layer")
                            .strong()
                            .size(14.0)
                            .color(pal.text_primary),
                    );
                    ui.add_space(12.0);

                    for (cat, icon, lbl) in [
                        (AddLayerCategory::Shape, code::SHAPES, "Shape"),
                        (AddLayerCategory::Media, code::IMAGE, "Media"),
                        (AddLayerCategory::Audio, code::MUSIC, "Audio"),
                        (AddLayerCategory::Object, code::BOX, "Object"),
                    ] {
                        let active = ctrl.add_layer_category == cat;
                        let mut job = egui::text::LayoutJob::default();
                        job.append(
                            &icon.to_string(),
                            0.0,
                            egui::TextFormat {
                                font_id: egui::FontId::new(13.0, icons::lucide_family()),
                                color: if active { Color32::WHITE } else { pal.text_secondary },
                                ..Default::default()
                            },
                        );
                        job.append(
                            &format!("  {lbl}"),
                            0.0,
                            egui::TextFormat {
                                font_id: egui::FontId::proportional(12.0),
                                color: if active { Color32::WHITE } else { pal.text_primary },
                                ..Default::default()
                            },
                        );
                        let mut btn = egui::Button::new(job)
                            .min_size(Vec2::new(82.0, 28.0))
                            .corner_radius(6.0);
                        if active {
                            btn = btn.fill(pal.accent_fill).stroke(Stroke::NONE);
                        }
                        if ui
                            .add(btn)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            ctrl.add_layer_category = cat;
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (x_rect, x_resp) =
                            ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
                        let xp = ui.painter_at(x_rect);
                        if x_resp.hovered() {
                            xp.rect_filled(x_rect, 6.0, pal.bg_hover);
                        }
                        xp.text(
                            x_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            code::CLOSE.to_string(),
                            egui::FontId::new(14.5, icons::lucide_family()),
                            if x_resp.hovered() {
                                pal.text_primary
                            } else {
                                pal.text_secondary
                            },
                        );
                        if x_resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Close (Esc)")
                            .clicked()
                        {
                            close_after = true;
                        }
                    });
                },
            );

            // 2. Explicit 2-column body (Left category area + Right fixed Quick Add column)
            let body_h = modal_h - header_h;
            let right_w = 172.0;
            let left_w = modal_w - right_w;
            let (body_rect, _) =
                ui.allocate_exact_size(Vec2::new(modal_w, body_h), Sense::hover());

            let left_rect = Rect::from_min_size(body_rect.min, Vec2::new(left_w, body_h));
            let right_rect = Rect::from_min_size(
                Pos2::new(body_rect.left() + left_w, body_rect.top()),
                Vec2::new(right_w, body_h),
            );

            let bp = ui.painter_at(body_rect);
            bp.rect_filled(
                right_rect,
                egui::CornerRadius {
                    nw: 0,
                    ne: 0,
                    sw: 0,
                    se: 12,
                },
                pal.bg_deep,
            );
            bp.line_segment(
                [right_rect.left_top(), right_rect.left_bottom()],
                Stroke::new(1.0, pal.border),
            );

            // LEFT COLUMN: top-down layout so rows NEVER collapse into one horizontal line
            let left_inner = left_rect.shrink2(Vec2::new(16.0, 14.0));
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(left_inner)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
                |ui| match ctrl.add_layer_category {
                    AddLayerCategory::Shape => {
                        ui.label(
                            RichText::new("20 Live Shapes")
                                .small()
                                .color(pal.text_secondary),
                        );
                        ui.add_space(8.0);
                        let cols = 5_usize;
                        let gap = 8.0;
                        let grid_w = left_inner.width();
                        let tile_w = ((grid_w - gap * (cols as f32 - 1.0)) / cols as f32).floor();
                        let tile_h = ((left_inner.height() - 28.0 - gap * 3.0) / 4.0)
                            .floor()
                            .clamp(54.0, 68.0);

                        egui::ScrollArea::vertical()
                            .id_salt("add_layer_shapes_scroll")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                egui::Grid::new("add_layer_shapes_grid")
                                    .num_columns(cols)
                                    .spacing(Vec2::splat(gap))
                                    .show(ui, |ui| {
                                        for (idx, &kind) in ALL_LIVE_SHAPES.iter().enumerate() {
                                            let name = format!("{kind:?}")
                                                .replace("CalloutRoundRect", "Callout")
                                                .replace("RoundRect", "Round")
                                                .replace("WideLine", "Wide");
                                            let (rect, resp) = ui.allocate_exact_size(
                                                Vec2::new(tile_w, tile_h),
                                                Sense::click(),
                                            );
                                            let fill = if resp.hovered() {
                                                pal.bg_hover
                                            } else {
                                                pal.bg_input
                                            };
                                            let stroke = if resp.hovered() {
                                                Stroke::new(1.2, pal.accent)
                                            } else {
                                                Stroke::new(1.0, pal.border)
                                            };
                                            let p = ui.painter_at(rect);
                                            p.rect_filled(rect, 7.0, fill);
                                            p.rect_stroke(
                                                rect,
                                                7.0,
                                                stroke,
                                                egui::StrokeKind::Inside,
                                            );

                                            paint_shape_icon(
                                                &p,
                                                Pos2::new(rect.center().x, rect.top() + tile_h * 0.39),
                                                12.5,
                                                kind,
                                                if resp.hovered() {
                                                    pal.accent_text
                                                } else {
                                                    pal.text_primary
                                                },
                                                fill,
                                            );
                                            p.text(
                                                Pos2::new(rect.center().x, rect.bottom() - 11.0),
                                                egui::Align2::CENTER_CENTER,
                                                name,
                                                egui::FontId::proportional(11.0),
                                                pal.text_secondary,
                                            );
                                            if resp
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .on_hover_text(format!("Add {kind:?} layer"))
                                                .clicked()
                                            {
                                                ctrl.add_live_shape(kind);
                                                close_after = true;
                                            }

                                            if (idx + 1) % cols == 0 {
                                                ui.end_row();
                                            }
                                        }
                                    });
                            });
                    }
                    AddLayerCategory::Media => {
                        ui.label(
                            RichText::new("Import Media")
                                .small()
                                .color(pal.text_secondary),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(
                                "Import video or image onto the timeline (drag and drop is also supported).",
                            )
                            .color(pal.text_muted),
                        );
                        ui.add_space(14.0);
                        if icons::primary_icon_button(
                            ui,
                            code::FILE_VIDEO,
                            "Browse Video / Image...",
                            pal.accent_fill,
                            "Open native file dialog",
                        )
                        .clicked()
                        {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter(
                                    "Media",
                                    &["mp4", "mov", "mkv", "webm", "png", "jpg", "jpeg", "webp"],
                                )
                                .pick_file()
                            {
                                ctrl.import_media_path(&path);
                                close_after = true;
                            }
                        }
                    }
                    AddLayerCategory::Audio => {
                        ui.label(
                            RichText::new("Import Audio")
                                .small()
                                .color(pal.text_secondary),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(
                                "Import audio with waveform display and real-time audio clock sync.",
                            )
                            .color(pal.text_muted),
                        );
                        ui.add_space(14.0);
                        if icons::primary_icon_button(
                            ui,
                            code::FILE_AUDIO,
                            "Browse Audio File...",
                            pal.accent_fill,
                            "Open native file dialog",
                        )
                        .clicked()
                        {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("Audio", &["wav", "mp3", "m4a", "ogg", "flac", "aac"])
                                .pick_file()
                            {
                                ctrl.import_audio_path(&path);
                                close_after = true;
                            }
                        }
                    }
                    AddLayerCategory::Object => {
                        ui.label(
                            RichText::new("Scene Objects & Rigs")
                                .small()
                                .color(pal.text_secondary),
                        );
                        ui.add_space(10.0);
                        let card_w = left_inner.width();
                        for (icon, ty, label, desc) in [
                            (code::CROSSHAIR, SceneElementType::NullObject, "Null Object", "Parenting rig transform controller"),
                            (code::CAMERA, SceneElementType::Camera, "Camera 2.5D / 3D", "Perspective or Ortho camera with Fog & DoF"),
                            (code::BOX, SceneElementType::Scene, "Group / Precomp", "Container for nested layers"),
                        ] {
                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::new(card_w, 54.0), Sense::click());
                            let fill = if resp.hovered() {
                                pal.bg_hover
                            } else {
                                pal.bg_input
                            };
                            let p = ui.painter_at(rect);
                            p.rect_filled(rect, 8.0, fill);
                            p.rect_stroke(
                                rect,
                                8.0,
                                Stroke::new(1.0, if resp.hovered() { pal.accent } else { pal.border }),
                                egui::StrokeKind::Inside,
                            );
                            p.text(
                                Pos2::new(rect.left() + 22.0, rect.center().y),
                                egui::Align2::CENTER_CENTER,
                                icon.to_string(),
                                egui::FontId::new(16.0, icons::lucide_family()),
                                pal.accent_text,
                            );
                            p.text(
                                Pos2::new(rect.left() + 44.0, rect.top() + 17.0),
                                egui::Align2::LEFT_CENTER,
                                label,
                                egui::FontId::proportional(13.0),
                                pal.text_primary,
                            );
                            p.text(
                                Pos2::new(rect.left() + 44.0, rect.bottom() - 16.0),
                                egui::Align2::LEFT_CENTER,
                                desc,
                                egui::FontId::proportional(11.0),
                                pal.text_muted,
                            );
                            if resp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                ctrl.add_layer(ty);
                                close_after = true;
                            }
                            ui.add_space(8.0);
                        }
                    }
                },
            );

            // RIGHT COLUMN: Dedicated fixed-width vertical Quick Add rail
            let right_inner = right_rect.shrink2(Vec2::new(12.0, 14.0));
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(right_inner)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
                |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    ui.label(
                        RichText::new("Quick Add")
                            .strong()
                            .small()
                            .color(pal.text_secondary),
                    );
                    let btn_w = right_inner.width();
                    for (icon, ty, label) in [
                        (code::PEN_TOOL, SceneElementType::Drawing, "Freehand Draw"),
                        (code::TYPE_ICON, SceneElementType::Text, "Text"),
                        (code::CROSSHAIR, SceneElementType::NullObject, "Null Object"),
                        (code::CAMERA, SceneElementType::Camera, "Camera"),
                        (code::BOX, SceneElementType::Scene, "Group"),
                    ] {
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(btn_w, 40.0), Sense::click());
                        let fill = if resp.hovered() {
                            pal.accent_soft
                        } else {
                            pal.bg_input
                        };
                        let stroke = if resp.hovered() {
                            Stroke::new(1.2, pal.accent)
                        } else {
                            Stroke::new(1.0, pal.border)
                        };
                        let p = ui.painter_at(rect);
                        p.rect_filled(rect, 7.0, fill);
                        p.rect_stroke(rect, 7.0, stroke, egui::StrokeKind::Inside);
                        p.text(
                            Pos2::new(rect.left() + 18.0, rect.center().y),
                            egui::Align2::CENTER_CENTER,
                            icon.to_string(),
                            egui::FontId::new(14.0, icons::lucide_family()),
                            if resp.hovered() {
                                pal.accent_text
                            } else {
                                pal.text_primary
                            },
                        );
                        p.text(
                            Pos2::new(rect.left() + 34.0, rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            label,
                            egui::FontId::proportional(12.0),
                            pal.text_primary,
                        );
                        if resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            ctrl.add_layer(ty);
                            close_after = true;
                        }
                    }
                },
            );
        });

    if close_after {
        ctrl.add_layer_open = false;
    }
}

/// Paints a crisp procedural vector icon for each of the 20 Live Shapes.
fn paint_shape_icon(p: &egui::Painter, c: Pos2, r: f32, kind: LiveShapeKind, col: Color32, bg: Color32) {
    let st = Stroke::new(1.5, col);
    match kind {
        LiveShapeKind::Rect => {
            p.rect_filled(Rect::from_center_size(c, Vec2::splat(r * 1.65)), 1.0, col);
        }
        LiveShapeKind::RoundRect => {
            p.rect_filled(Rect::from_center_size(c, Vec2::splat(r * 1.65)), 4.0, col);
        }
        LiveShapeKind::Circle => {
            p.circle_filled(c, r * 0.85, col);
        }
        LiveShapeKind::Ellipse => {
            let pts: Vec<Pos2> = (0..20)
                .map(|i| {
                    let a = (i as f32 / 20.0) * std::f32::consts::TAU;
                    Pos2::new(c.x + a.cos() * r, c.y + a.sin() * r * 0.62)
                })
                .collect();
            p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
        }
        LiveShapeKind::Triangle => {
            let pts = vec![
                Pos2::new(c.x, c.y - r * 0.9),
                Pos2::new(c.x + r * 0.95, c.y + r * 0.78),
                Pos2::new(c.x - r * 0.95, c.y + r * 0.78),
            ];
            p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
        }
        LiveShapeKind::Quad => {
            let pts = vec![
                Pos2::new(c.x - r * 0.55, c.y - r * 0.7),
                Pos2::new(c.x + r * 0.95, c.y - r * 0.7),
                Pos2::new(c.x + r * 0.55, c.y + r * 0.7),
                Pos2::new(c.x - r * 0.95, c.y + r * 0.7),
            ];
            p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
        }
        LiveShapeKind::Penta => draw_ngon(p, c, r * 0.9, 5, col),
        LiveShapeKind::Poly => draw_ngon(p, c, r * 0.9, 6, col),
        LiveShapeKind::Star => {
            let pts: Vec<Pos2> = (0..10)
                .map(|i| {
                    let rad = if i % 2 == 0 { r * 0.95 } else { r * 0.42 };
                    let a = -std::f32::consts::FRAC_PI_2 + (i as f32 / 10.0) * std::f32::consts::TAU;
                    Pos2::new(c.x + a.cos() * rad, c.y + a.sin() * rad)
                })
                .collect();
            p.add(egui::Shape::line(pts.iter().copied().chain(std::iter::once(pts[0])).collect(), st));
        }
        LiveShapeKind::Arc => {
            let pts: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let a = -std::f32::consts::PI * 0.8 + (i as f32 / 16.0) * std::f32::consts::PI * 1.3;
                    Pos2::new(c.x + a.cos() * r * 0.82, c.y + a.sin() * r * 0.82)
                })
                .collect();
            p.add(egui::Shape::line(pts, Stroke::new(2.8, col)));
        }
        LiveShapeKind::Pie => {
            let mut pts = vec![c];
            for i in 0..=14 {
                let a = -std::f32::consts::FRAC_PI_2 + (i as f32 / 14.0) * std::f32::consts::TAU * 0.72;
                pts.push(Pos2::new(c.x + a.cos() * r * 0.85, c.y + a.sin() * r * 0.85));
            }
            p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
        }
        LiveShapeKind::Arrow => {
            p.line_segment([Pos2::new(c.x - r * 0.85, c.y), Pos2::new(c.x + r * 0.75, c.y)], Stroke::new(2.2, col));
            p.line_segment([Pos2::new(c.x + r * 0.2, c.y - r * 0.55), Pos2::new(c.x + r * 0.8, c.y)], Stroke::new(2.2, col));
            p.line_segment([Pos2::new(c.x + r * 0.2, c.y + r * 0.55), Pos2::new(c.x + r * 0.8, c.y)], Stroke::new(2.2, col));
        }
        LiveShapeKind::Line => {
            p.line_segment([Pos2::new(c.x - r * 0.85, c.y + r * 0.55), Pos2::new(c.x + r * 0.85, c.y - r * 0.55)], Stroke::new(1.8, col));
        }
        LiveShapeKind::WideLine => {
            p.line_segment([Pos2::new(c.x - r * 0.85, c.y + r * 0.45), Pos2::new(c.x + r * 0.85, c.y - r * 0.45)], Stroke::new(4.5, col));
        }
        LiveShapeKind::Plus => {
            p.rect_filled(Rect::from_center_size(c, Vec2::new(r * 1.6, r * 0.5)), 1.0, col);
            p.rect_filled(Rect::from_center_size(c, Vec2::new(r * 0.5, r * 1.6)), 1.0, col);
        }
        LiveShapeKind::Moon => {
            p.circle_filled(Pos2::new(c.x - 1.5, c.y), r * 0.8, col);
            p.circle_filled(Pos2::new(c.x + r * 0.35, c.y - r * 0.15), r * 0.65, bg);
        }
        LiveShapeKind::Multifoil => {
            for i in 0..6 {
                let a = (i as f32 / 6.0) * std::f32::consts::TAU;
                p.circle_filled(Pos2::new(c.x + a.cos() * r * 0.42, c.y + a.sin() * r * 0.42), r * 0.38, col);
            }
        }
        LiveShapeKind::Stamp => {
            p.rect_stroke(Rect::from_center_size(c, Vec2::splat(r * 1.45)), 2.0, Stroke::new(2.0, col), egui::StrokeKind::Inside);
            p.circle_filled(c, r * 0.35, col);
        }
        LiveShapeKind::Teardrop => {
            p.circle_filled(Pos2::new(c.x, c.y + r * 0.22), r * 0.58, col);
            let pts = vec![
                Pos2::new(c.x, c.y - r * 0.9),
                Pos2::new(c.x + r * 0.52, c.y + r * 0.15),
                Pos2::new(c.x - r * 0.52, c.y + r * 0.15),
            ];
            p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
        }
        LiveShapeKind::CalloutRoundRect => {
            p.rect_filled(Rect::from_center_size(Pos2::new(c.x, c.y - r * 0.15), Vec2::new(r * 1.7, r * 1.1)), 3.0, col);
            let tail = vec![
                Pos2::new(c.x - r * 0.35, c.y + r * 0.35),
                Pos2::new(c.x - r * 0.05, c.y + r * 0.35),
                Pos2::new(c.x - r * 0.45, c.y + r * 0.85),
            ];
            p.add(egui::Shape::convex_polygon(tail, col, Stroke::NONE));
        }
    }
}

fn draw_ngon(p: &egui::Painter, c: Pos2, r: f32, sides: usize, col: Color32) {
    let pts: Vec<Pos2> = (0..sides)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + (i as f32 / sides as f32) * std::f32::consts::TAU;
            Pos2::new(c.x + a.cos() * r, c.y + a.sin() * r)
        })
        .collect();
    p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
}

fn collect_keyframe_refs(el: &SceneElement) -> Vec<(AnimProp, usize, f64)> {
    let mut out = Vec::new();
    for (i, kf) in el.transform.location.keyframes.iter().enumerate() {
        out.push((AnimProp::Location, i, kf.time_ms));
    }
    for (i, kf) in el.transform.pivot.keyframes.iter().enumerate() {
        out.push((AnimProp::Pivot, i, kf.time_ms));
    }
    for (i, kf) in el.transform.scale.keyframes.iter().enumerate() {
        out.push((AnimProp::Scale, i, kf.time_ms));
    }
    for (i, kf) in el.transform.rotation.keyframes.iter().enumerate() {
        out.push((AnimProp::Rotation, i, kf.time_ms));
    }
    for (i, kf) in el.transform.opacity.keyframes.iter().enumerate() {
        out.push((AnimProp::Opacity, i, kf.time_ms));
    }
    for (i, kf) in el.transform.skew.keyframes.iter().enumerate() {
        out.push((AnimProp::Skew, i, kf.time_ms));
    }
    if let Some(txt) = &el.text {
        for (i, kf) in txt.size.keyframes.iter().enumerate() {
            out.push((AnimProp::TextSize, i, kf.time_ms));
        }
        for (i, kf) in txt.line_height.keyframes.iter().enumerate() {
            out.push((AnimProp::TextLineHeight, i, kf.time_ms));
        }
        for (i, kf) in txt.tracking.keyframes.iter().enumerate() {
            out.push((AnimProp::TextTracking, i, kf.time_ms));
        }
    }
    out
}

fn collect_effect_keyframe_refs(el: &SceneElement) -> Vec<(u64, String, usize, f64)> {
    let mut out = Vec::new();
    for fx in &el.effects {
        for (name, val) in &fx.params {
            match val {
                dm_core::EffectParamValue::Float(k) => {
                    for (i, kf) in k.keyframes.iter().enumerate() {
                        out.push((fx.instance_id, name.clone(), i, kf.time_ms));
                    }
                }
                dm_core::EffectParamValue::Color(k) => {
                    for (i, kf) in k.keyframes.iter().enumerate() {
                        out.push((fx.instance_id, name.clone(), i, kf.time_ms));
                    }
                }
                dm_core::EffectParamValue::Vec2(k) => {
                    for (i, kf) in k.keyframes.iter().enumerate() {
                        out.push((fx.instance_id, name.clone(), i, kf.time_ms));
                    }
                }
                dm_core::EffectParamValue::Vec3(k) => {
                    for (i, kf) in k.keyframes.iter().enumerate() {
                        out.push((fx.instance_id, name.clone(), i, kf.time_ms));
                    }
                }
                dm_core::EffectParamValue::Vec4(k) => {
                    for (i, kf) in k.keyframes.iter().enumerate() {
                        out.push((fx.instance_id, name.clone(), i, kf.time_ms));
                    }
                }
                dm_core::EffectParamValue::Quat(k) => {
                    for (i, kf) in k.keyframes.iter().enumerate() {
                        out.push((fx.instance_id, name.clone(), i, kf.time_ms));
                    }
                }
                _ => {}
            }
        }
    }
    out
}

fn move_effect_keyframe(
    el: &mut SceneElement,
    instance_id: u64,
    param_name: &str,
    idx: usize,
    dt: f64,
) {
    let min_t = 0.0;
    let max_t = dm_core::clamp_keyframe_local_time_ms(el, f64::INFINITY);
    let clamp_t = |t: f64| t.clamp(min_t, max_t);
    let Some(fx) = el.effects.iter_mut().find(|f| f.instance_id == instance_id) else {
        return;
    };
    let Some(val) = fx.params.get_mut(param_name) else {
        return;
    };
    match val {
        dm_core::EffectParamValue::Float(k) => {
            if let Some(kf) = k.keyframes.get_mut(idx) {
                kf.time_ms = clamp_t(kf.time_ms + dt);
            }
        }
        dm_core::EffectParamValue::Color(k) => {
            if let Some(kf) = k.keyframes.get_mut(idx) {
                kf.time_ms = clamp_t(kf.time_ms + dt);
            }
        }
        dm_core::EffectParamValue::Vec2(k) => {
            if let Some(kf) = k.keyframes.get_mut(idx) {
                kf.time_ms = clamp_t(kf.time_ms + dt);
            }
        }
        dm_core::EffectParamValue::Vec3(k) => {
            if let Some(kf) = k.keyframes.get_mut(idx) {
                kf.time_ms = clamp_t(kf.time_ms + dt);
            }
        }
        dm_core::EffectParamValue::Vec4(k) => {
            if let Some(kf) = k.keyframes.get_mut(idx) {
                kf.time_ms = clamp_t(kf.time_ms + dt);
            }
        }
        dm_core::EffectParamValue::Quat(k) => {
            if let Some(kf) = k.keyframes.get_mut(idx) {
                kf.time_ms = clamp_t(kf.time_ms + dt);
            }
        }
        _ => {}
    }
}

fn collect_snap_targets(scene: &dm_core::Scene, playhead_ms: f64, exclude_id: ElementId) -> Vec<f64> {
    let mut targets = Vec::with_capacity(2 + scene.bookmarks.len() + scene.elements.len() * 2);
    targets.push(0.0);
    targets.push(playhead_ms);
    for &bm in scene.bookmarks.keys() {
        targets.push(f64::from(bm));
    }
    for el in &scene.elements {
        if el.id == exclude_id {
            continue;
        }
        targets.push(f64::from(el.start_time_ms));
        targets.push(f64::from(el.end_time_ms));
    }
    targets
}

fn find_snap_target(candidate_ms: f64, targets: &[f64], tol_ms: f64) -> Option<f64> {
    let mut best: Option<(f64, f64)> = None;
    for &t in targets {
        let dist = (candidate_ms - t).abs();
        if dist <= tol_ms && best.is_none_or(|(_, bd)| dist < bd) {
            best = Some((t, dist));
        }
    }
    best.map(|(t, _)| t)
}

fn move_keyframe(el: &mut SceneElement, prop: AnimProp, idx: usize, dt: f64) {
    let min_t = 0.0;
    let max_t = dm_core::clamp_keyframe_local_time_ms(el, f64::INFINITY);
    let clamp_t = |t: f64| t.clamp(min_t, max_t);
    match prop {
        AnimProp::Location => {
            if let Some(kf) = el.transform.location.keyframes.get_mut(idx) {
                kf.time_ms = clamp_t(kf.time_ms + dt);
            }
        }
        AnimProp::Pivot => {
            if let Some(kf) = el.transform.pivot.keyframes.get_mut(idx) {
                kf.time_ms = clamp_t(kf.time_ms + dt);
            }
        }
        AnimProp::Scale => {
            if let Some(kf) = el.transform.scale.keyframes.get_mut(idx) {
                kf.time_ms = clamp_t(kf.time_ms + dt);
            }
        }
        AnimProp::Rotation => {
            if let Some(kf) = el.transform.rotation.keyframes.get_mut(idx) {
                kf.time_ms = clamp_t(kf.time_ms + dt);
            }
        }
        AnimProp::Opacity => {
            if let Some(kf) = el.transform.opacity.keyframes.get_mut(idx) {
                kf.time_ms = clamp_t(kf.time_ms + dt);
            }
        }
        AnimProp::Skew => {
            if let Some(kf) = el.transform.skew.keyframes.get_mut(idx) {
                kf.time_ms = clamp_t(kf.time_ms + dt);
            }
        }
        AnimProp::TextSize => {
            if let Some(kf) = el.text.as_mut().and_then(|t| t.size.keyframes.get_mut(idx)) {
                kf.time_ms = clamp_t(kf.time_ms + dt);
            }
        }
        AnimProp::TextLineHeight => {
            if let Some(kf) = el.text.as_mut().and_then(|t| t.line_height.keyframes.get_mut(idx)) {
                kf.time_ms = clamp_t(kf.time_ms + dt);
            }
        }
        AnimProp::TextTracking => {
            if let Some(kf) = el.text.as_mut().and_then(|t| t.tracking.keyframes.get_mut(idx)) {
                kf.time_ms = clamp_t(kf.time_ms + dt);
            }
        }
    }
}

pub fn delete_selected_keyframe(ctrl: &mut EditorController, sk: SelectedKeyframe) {
    let Some(before) = ctrl.scene.element(sk.element_id).cloned() else {
        return;
    };
    let mut after = before.clone();
    let mut targets: Vec<SelectedKeyframe> = if ctrl.selected_keyframes.contains(&sk)
        && ctrl.selected_keyframes.len() > 1
    {
        ctrl.selected_keyframes
            .iter()
            .copied()
            .filter(|k| k.element_id == sk.element_id)
            .collect()
    } else {
        vec![sk]
    };
    // Delete highest index first per property so earlier indices remain valid.
    targets.sort_by(|a, b| b.index.cmp(&a.index));
    for item in &targets {
        let _ = match item.prop {
            AnimProp::Location => after.transform.location.remove_keyframe_at(item.index).map(|_| ()),
            AnimProp::Pivot => after.transform.pivot.remove_keyframe_at(item.index).map(|_| ()),
            AnimProp::Scale => after.transform.scale.remove_keyframe_at(item.index).map(|_| ()),
            AnimProp::Rotation => after.transform.rotation.remove_keyframe_at(item.index).map(|_| ()),
            AnimProp::Opacity => after.transform.opacity.remove_keyframe_at(item.index).map(|_| ()),
            AnimProp::Skew => after.transform.skew.remove_keyframe_at(item.index).map(|_| ()),
            AnimProp::TextSize => after
                .text
                .as_mut()
                .ok_or(dm_core::CoreError::IndexOutOfBounds { index: item.index, len: 0 })
                .and_then(|t| t.size.remove_keyframe_at(item.index).map(|_| ())),
            AnimProp::TextLineHeight => after
                .text
                .as_mut()
                .ok_or(dm_core::CoreError::IndexOutOfBounds { index: item.index, len: 0 })
                .and_then(|t| t.line_height.remove_keyframe_at(item.index).map(|_| ())),
            AnimProp::TextTracking => after
                .text
                .as_mut()
                .ok_or(dm_core::CoreError::IndexOutOfBounds { index: item.index, len: 0 })
                .and_then(|t| t.tracking.remove_keyframe_at(item.index).map(|_| ())),
        };
    }
    let label = if targets.len() > 1 {
        "Delete Keyframes"
    } else {
        "Delete Keyframe"
    };
    ctrl.commit_element_edit(label, before, after);
    ctrl.clear_keyframe_selection();
}

#[allow(dead_code)]
fn _unused_id_import(_: ElementId) {}
