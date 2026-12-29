//! Shared right-click Layer Context Menu & Layer / Media Info Modal.
//! Used identically across Canvas, Layers Panel, and Timeline (headers & clip bars).
//! Every mutating action commits atomically through `UndoStack`.

use dm_core::{
    BlendingMode, Color, EdgeDecoration, EdgeDecorationDirection, EdgeDecorationType, ElementId,
    ElementTag, FillType, Keyable, Scene, SceneElement, SceneElementType, Vec3,
};
use dm_storage::save_local_element;
use egui::{self, Align2, Color32, FontId, Pos2, RichText, Sense, Stroke, Vec2};

use crate::icons::{self, code};
use crate::state::EditorController;
use crate::theme::{radius, Palette};

/// Deferred action returned by [`show_layer_context_menu`] so callers never hold
/// conflicting mutable borrows on `ctrl.scene` during iteration.
#[derive(Debug, Clone, Copy)]
pub enum LayerMenuAction {
    FlipHorizontal(ElementId),
    FlipVertical(ElementId),
    FitToComp(ElementId),
    FillComp(ElementId),
    StretchToComp(ElementId),
    ToggleClippingMask(ElementId),
    ConvertToOutline(ElementId),
    GroupSelected(dm_core::GroupMode),
    UngroupSelected,
    EnterGroup(ElementId),
    SaveToLocalElements(ElementId),
    ShowInfo(ElementId),
    Duplicate(ElementId),
    Delete(ElementId),
    SetTag(ElementId, ElementTag),
}

const ALL_TAGS: [ElementTag; 12] = [
    ElementTag::None,
    ElementTag::Ruby,
    ElementTag::Red,
    ElementTag::Orange,
    ElementTag::Yellow,
    ElementTag::Green,
    ElementTag::Blue,
    ElementTag::DarkBlue,
    ElementTag::Purple,
    ElementTag::Magenta,
    ElementTag::Gray,
    ElementTag::Black,
];

/// Renders the shared right-click layer context menu using Lucide icons and `DESIGN.md` tokens.
pub fn show_layer_context_menu(
    ui: &mut egui::Ui,
    el: &SceneElement,
    layer_idx: usize,
    layer_count: usize,
    selected_count: usize,
    pal: Palette,
) -> Option<LayerMenuAction> {
    let mut action: Option<LayerMenuAction> = None;
    let id = el.id;
    let is_group = el.element_type == SceneElementType::Scene && el.nested_scene.is_some();
    // Unified Z-order: row 0 is frontmost, so a layer below has index `layer_idx + 1 < layer_count`.
    let has_layer_below = layer_idx + 1 < layer_count;
    let is_clip_mask = el.clipping_mask || el.blending_mode == BlendingMode::ClippingMask;

    ui.set_min_width(228.0);
    ui.spacing_mut().item_spacing.y = 2.0;

    // 1. Quick Transform actions
    if menu_item(ui, code::FLIP_HORIZONTAL, "Flip Horizontal", None, pal, false, true).clicked() {
        action = Some(LayerMenuAction::FlipHorizontal(id));
        ui.close();
    }
    if menu_item(ui, code::MOVE_DIAGONAL, "Flip Vertical", None, pal, false, true).clicked() {
        action = Some(LayerMenuAction::FlipVertical(id));
        ui.close();
    }
    if menu_item(ui, code::MAXIMIZE, "Fit to Composition", None, pal, false, true).clicked() {
        action = Some(LayerMenuAction::FitToComp(id));
        ui.close();
    }
    if menu_item(ui, code::EXPAND, "Fill Composition", None, pal, false, true).clicked() {
        action = Some(LayerMenuAction::FillComp(id));
        ui.close();
    }
    if menu_item(ui, code::FRAME, "Stretch to Composition", None, pal, false, true).clicked() {
        action = Some(LayerMenuAction::StretchToComp(id));
        ui.close();
    }

    ui.separator();

    // 2. Layer Actions
    let mask_label = if is_clip_mask {
        "Release Clipping Mask"
    } else {
        "Create Clipping Mask"
    };
    let mask_resp = menu_item(
        ui,
        code::BLEND,
        mask_label,
        None,
        pal,
        false,
        has_layer_below || is_clip_mask,
    );
    if !(has_layer_below || is_clip_mask) {
        mask_resp.on_disabled_hover_text("Requires a layer below to clip against.");
    } else if mask_resp.clicked() {
        action = Some(LayerMenuAction::ToggleClippingMask(id));
        ui.close();
    }

    if menu_item(ui, code::PEN_TOOL, "Convert to Outline", None, pal, false, true).clicked() {
        action = Some(LayerMenuAction::ConvertToOutline(id));
        ui.close();
    }
    if menu_item(ui, code::SAVE, "Save to Local Elements", None, pal, false, true).clicked() {
        action = Some(LayerMenuAction::SaveToLocalElements(id));
        ui.close();
    }
    if menu_item(ui, code::INFO, "Layer / Media Info", None, pal, false, true).clicked() {
        action = Some(LayerMenuAction::ShowInfo(id));
        ui.close();
    }

    // Grouping / Ungroup actions
    if selected_count >= 2 {
        ui.separator();
        if menu_item(ui, code::GROUP, "Group", Some("Ctrl+G"), pal, false, true).clicked() {
            action = Some(LayerMenuAction::GroupSelected(dm_core::GroupMode::Normal));
            ui.close();
        }
        if menu_item(ui, code::SQUARES_INTERSECT, "Mask Group", None, pal, false, true).clicked() {
            action = Some(LayerMenuAction::GroupSelected(dm_core::GroupMode::Mask));
            ui.close();
        }
        if menu_item(ui, code::SQUARES_EXCLUDE, "Exclude Group", None, pal, false, true).clicked() {
            action = Some(LayerMenuAction::GroupSelected(dm_core::GroupMode::Exclude));
            ui.close();
        }
    } else if is_group {
        ui.separator();
        if menu_item(ui, code::FOLDER_INPUT, "Enter Group", None, pal, false, true).clicked() {
            action = Some(LayerMenuAction::EnterGroup(id));
            ui.close();
        }
        if menu_item(ui, code::UNGROUP, "Ungroup", Some("Ctrl+Shift+G"), pal, false, true).clicked() {
            action = Some(LayerMenuAction::UngroupSelected);
            ui.close();
        }
    }

    ui.separator();

    // 3. Duplicate & Delete
    if menu_item(ui, code::COPY, "Duplicate", Some("Ctrl+D"), pal, false, true).clicked() {
        action = Some(LayerMenuAction::Duplicate(id));
        ui.close();
    }
    if menu_item(ui, code::TRASH, "Delete", Some("Del"), pal, true, true).clicked() {
        action = Some(LayerMenuAction::Delete(id));
        ui.close();
    }

    ui.separator();

    // 4. Compact ElementTag Color Swatch Row
    ui.label(RichText::new("Color Tag").small().color(pal.text_muted));
    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(4.0);
        for tag in ALL_TAGS {
            let active = el.tag == tag;
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
            let p = ui.painter_at(rect);
            let col = if tag == ElementTag::None {
                pal.bg_input
            } else {
                EditorController::tag_color(tag)
            };
            p.rect_filled(rect, 4.0, col);
            if tag == ElementTag::None {
                p.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    code::CLOSE.to_string(),
                    FontId::new(10.0, icons::lucide_family()),
                    pal.text_muted,
                );
            }
            if active {
                p.rect_stroke(
                    rect,
                    4.0,
                    Stroke::new(2.0, Color32::WHITE),
                    egui::StrokeKind::Inside,
                );
            } else if resp.hovered() {
                p.rect_stroke(
                    rect,
                    4.0,
                    Stroke::new(1.2, pal.accent),
                    egui::StrokeKind::Inside,
                );
            } else {
                p.rect_stroke(
                    rect,
                    4.0,
                    Stroke::new(0.75, Color32::from_white_alpha(30)),
                    egui::StrokeKind::Inside,
                );
            }
            if resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(format!("Tag: {tag:?}"))
                .clicked()
            {
                action = Some(LayerMenuAction::SetTag(id, tag));
                ui.close();
            }
        }
    });

    action
}

fn menu_item(
    ui: &mut egui::Ui,
    icon: char,
    label: &str,
    shortcut: Option<&str>,
    pal: Palette,
    danger: bool,
    enabled: bool,
) -> egui::Response {
    let w = ui.available_width().max(216.0);
    let h = 26.0;
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(w, h),
        if enabled { Sense::click() } else { Sense::hover() },
    );
    let hovered = enabled && resp.hovered();
    let p = ui.painter_at(rect);
    if hovered {
        p.rect_filled(
            rect,
            radius::CONTROL,
            if danger {
                Color32::from_rgba_unmultiplied(220, 38, 38, 52)
            } else {
                pal.bg_hover
            },
        );
    }
    let fg = if !enabled {
        pal.text_disabled
    } else if danger {
        pal.danger
    } else if hovered {
        pal.text_primary
    } else {
        pal.text_secondary
    };
    let text_fg = if !enabled {
        pal.text_disabled
    } else if danger {
        pal.danger
    } else {
        pal.text_primary
    };
    p.text(
        Pos2::new(rect.left() + 14.0, rect.center().y),
        Align2::CENTER_CENTER,
        icon.to_string(),
        FontId::new(13.0, icons::lucide_family()),
        fg,
    );
    p.text(
        Pos2::new(rect.left() + 30.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.2),
        text_fg,
    );
    if let Some(sc) = shortcut {
        p.text(
            Pos2::new(rect.right() - 8.0, rect.center().y),
            Align2::RIGHT_CENTER,
            sc,
            FontId::monospace(10.5),
            pal.text_muted,
        );
    }
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Executes a [`LayerMenuAction`] atomically via `UndoStack` (or opens info modal / saves template).
pub fn apply_layer_menu_action(ctrl: &mut EditorController, action: LayerMenuAction) {
    match action {
        LayerMenuAction::FlipHorizontal(id) => {
            if let Some(before) = ctrl.scene.element(id).cloned() {
                let mut after = before.clone();
                after.transform.scale.value.x = negate_nonzero(after.transform.scale.value.x);
                for kf in &mut after.transform.scale.keyframes {
                    kf.value.x = negate_nonzero(kf.value.x);
                }
                ctrl.commit_element_edit("Flip Horizontal", before, after);
            }
        }
        LayerMenuAction::FlipVertical(id) => {
            if let Some(before) = ctrl.scene.element(id).cloned() {
                let mut after = before.clone();
                after.transform.scale.value.y = negate_nonzero(after.transform.scale.value.y);
                for kf in &mut after.transform.scale.keyframes {
                    kf.value.y = negate_nonzero(kf.value.y);
                }
                ctrl.commit_element_edit("Flip Vertical", before, after);
            }
        }
        LayerMenuAction::FitToComp(id) => {
            apply_comp_fit(ctrl, id, CompFitMode::Fit);
        }
        LayerMenuAction::FillComp(id) => {
            apply_comp_fit(ctrl, id, CompFitMode::Fill);
        }
        LayerMenuAction::StretchToComp(id) => {
            apply_comp_fit(ctrl, id, CompFitMode::Stretch);
        }
        LayerMenuAction::ToggleClippingMask(id) => {
            if let Some(before) = ctrl.scene.element(id).cloned() {
                let mut after = before.clone();
                let turn_off =
                    before.clipping_mask || before.blending_mode == BlendingMode::ClippingMask;
                if turn_off {
                    after.clipping_mask = false;
                    if after.blending_mode == BlendingMode::ClippingMask {
                        after.blending_mode = BlendingMode::Normal;
                    }
                    ctrl.commit_element_edit("Release Clipping Mask", before, after);
                } else {
                    after.clipping_mask = true;
                    after.blending_mode = BlendingMode::ClippingMask;
                    ctrl.commit_element_edit("Create Clipping Mask", before, after);
                }
            }
        }
        LayerMenuAction::ConvertToOutline(id) => {
            if let Some(before) = ctrl.scene.element(id).cloned() {
                let mut after = before.clone();
                let local_t = after.local_time_ms(ctrl.playhead_ms);
                let fill_col = after.fill_color.evaluate(local_t);
                let stroke_col = if fill_col.a > 0.1 {
                    fill_col
                } else {
                    Color::rgba(0.2, 0.83, 0.6, 1.0)
                };
                after.fill_type = FillType::None;
                after.stroke = Some(Keyable::constant(EdgeDecoration {
                    decoration_type: EdgeDecorationType::Border,
                    direction: EdgeDecorationDirection::Center,
                    enabled: true,
                    color: stroke_col,
                    alpha: 1.0,
                    size: 4.0,
                    hardness: 1.0,
                    ..EdgeDecoration::default()
                }));
                ctrl.commit_element_edit("Convert to Outline", before, after);
                ctrl.status_message = "Converted layer to outline".to_string();
            }
        }
        LayerMenuAction::SaveToLocalElements(id) => {
            if let Some(el) = ctrl.scene.element(id).cloned() {
                match save_local_element(&ctrl.elements_dir, &el.label, &el) {
                    Ok(path) => {
                        ctrl.status_message = format!(
                            "Saved '{}' to Local Elements ({})",
                            el.label,
                            path.file_name().and_then(|n| n.to_str()).unwrap_or("element.json")
                        );
                    }
                    Err(e) => {
                        ctrl.status_message = format!("Save local element failed: {e}");
                    }
                }
            }
        }
        LayerMenuAction::ShowInfo(id) => {
            ctrl.layer_info_target = Some(id);
        }
        LayerMenuAction::GroupSelected(mode) => {
            ctrl.group_selected(mode);
        }
        LayerMenuAction::UngroupSelected => {
            ctrl.ungroup_selected();
        }
        LayerMenuAction::EnterGroup(id) => {
            ctrl.enter_group(id);
        }
        LayerMenuAction::Duplicate(id) => {
            if !ctrl.is_selected(id) {
                ctrl.select_only(id);
            }
            ctrl.duplicate_selected_layer();
        }
        LayerMenuAction::Delete(id) => {
            if !ctrl.is_selected(id) {
                ctrl.select_only(id);
            }
            ctrl.remove_selected_layer();
        }
        LayerMenuAction::SetTag(id, tag) => {
            if let Some(before) = ctrl.scene.element(id).cloned() {
                if before.tag != tag {
                    let mut after = before.clone();
                    after.tag = tag;
                    ctrl.commit_element_edit("Set Layer Tag", before, after);
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
enum CompFitMode {
    Fit,
    Fill,
    Stretch,
}

fn negate_nonzero(v: f32) -> f32 {
    if v.abs() < 1e-4 { -1.0 } else { -v }
}

fn apply_comp_fit(ctrl: &mut EditorController, id: ElementId, mode: CompFitMode) {
    let Some(before) = ctrl.scene.element(id).cloned() else {
        return;
    };
    let local_t = before.local_time_ms(ctrl.playhead_ms);
    let (half_w, half_h) = estimate_layer_half_size(&ctrl.scene, &before, local_t);
    let el_w = (half_w * 2.0).max(1.0);
    let el_h = (half_h * 2.0).max(1.0);
    let scene_w = ctrl.scene.width.max(1) as f32;
    let scene_h = ctrl.scene.height.max(1) as f32;

    let rx = scene_w / el_w;
    let ry = scene_h / el_h;
    let (sx, sy, label) = match mode {
        CompFitMode::Fit => {
            let s = rx.min(ry);
            (s, s, "Fit to Composition")
        }
        CompFitMode::Fill => {
            let s = rx.max(ry);
            (s, s, "Fill Composition")
        }
        CompFitMode::Stretch => (rx, ry, "Stretch to Composition"),
    };

    let mut after = before.clone();
    let sign_x = if before.transform.scale.value.x < 0.0 { -1.0 } else { 1.0 };
    let sign_y = if before.transform.scale.value.y < 0.0 { -1.0 } else { 1.0 };
    let z = before.transform.location.value.z;
    after.transform.location.value = Vec3::new(0.0, 0.0, z);
    after.transform.scale.value = dm_core::Vec2::new(sx * sign_x, sy * sign_y);
    ctrl.commit_element_edit(label, before, after);
    ctrl.status_message = label.to_string();
}

/// Estimates unscaled half-width and half-height (in scene px) for hit-testing & Fit/Fill/Stretch.
pub fn estimate_layer_half_size(scene: &Scene, el: &SceneElement, local_t: f64) -> (f32, f32) {
    if let Some(media_path) = &el.fill_media {
        if let Some(info) = scene.media_info.get(media_path) {
            if info.width > 0 && info.height > 0 {
                return (info.width as f32 * 0.5, info.height as f32 * 0.5);
            }
        }
    }
    match el.element_type {
        SceneElementType::Text => {
            if let Some(txt) = &el.text {
                let font_px = txt.size.evaluate(local_t).max(12.0);
                let max_chars = txt.content.lines().map(|l| l.chars().count()).max().unwrap_or(4);
                let lines = txt.content.lines().count().max(1) as f32;
                (
                    (max_chars as f32 * font_px * 0.34).max(40.0),
                    (lines * font_px * 0.72).max(24.0),
                )
            } else {
                (80.0, 32.0)
            }
        }
        SceneElementType::Shape => {
            let base_sz = el.transform.size.evaluate(local_t).abs().max(80.0);
            if let Some(ls) = &el.live_shape {
                let p = |k: &str| ls.params.get(k).map(|v| v.evaluate(local_t).abs());
                let hw = p("width")
                    .map(|v| v * 0.5)
                    .or_else(|| p("radius"))
                    .or_else(|| p("size").map(|v| v * 0.5))
                    .unwrap_or(base_sz * 0.5);
                let hh = p("height")
                    .map(|v| v * 0.5)
                    .or_else(|| p("radius"))
                    .or_else(|| p("size").map(|v| v * 0.5))
                    .unwrap_or(base_sz * 0.5);
                (hw.max(36.0), hh.max(36.0))
            } else {
                ((base_sz * 0.5).max(36.0), (base_sz * 0.5).max(36.0))
            }
        }
        SceneElementType::Drawing => (160.0, 120.0),
        SceneElementType::NullObject | SceneElementType::Camera | SceneElementType::Scene => {
            (36.0, 36.0)
        }
        SceneElementType::Audio => (0.0, 0.0),
    }
}

/// Compact floating modal showing layer type, dimensions, timing, effects, and media/audio info.
pub fn show_layer_info_modal(ctrl: &mut EditorController, ctx: &egui::Context) {
    let Some(target_id) = ctrl.layer_info_target else {
        return;
    };
    let Some(el) = ctrl.scene.element(target_id).cloned() else {
        ctrl.layer_info_target = None;
        return;
    };

    let pal = Palette::for_theme(ctrl.config.theme);
    let screen = ctx.content_rect();
    let mut close_modal = false;

    egui::Area::new(egui::Id::unique("layer_info_backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let resp = ui.allocate_response(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(screen, 0.0, Color32::from_rgba_unmultiplied(6, 9, 12, 160));
            if resp.clicked() {
                close_modal = true;
            }
        });

    let fps = ctrl.scene.fps();
    let local_t = el.local_time_ms(ctrl.playhead_ms);
    let (hw, hh) = estimate_layer_half_size(&ctrl.scene, &el, local_t);
    let dur_ms = (el.end_time_ms - el.start_time_ms).max(0);
    let parent_name = el
        .parent
        .and_then(|pid| ctrl.scene.element(pid))
        .map(|p| p.label.clone())
        .unwrap_or_else(|| "None".to_string());

    egui::Window::new("layer_info_modal")
        .order(egui::Order::Foreground)
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .fixed_size(Vec2::new(420.0, 320.0))
        .frame(
            egui::Frame::new()
                .fill(pal.bg_panel)
                .stroke(Stroke::new(1.0, pal.border_strong))
                .corner_radius(radius::MODAL)
                .inner_margin(16.0),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(icons::glyph_colored(code::INFO, 15.0, pal.accent_text));
                ui.label(
                    RichText::new("Layer / Media Info")
                        .strong()
                        .size(14.0)
                        .color(pal.text_primary),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(egui::Button::new(icons::glyph(code::CLOSE, 13.0)).frame(false))
                        .on_hover_text("Close (Esc)")
                        .clicked()
                    {
                        close_modal = true;
                    }
                });
            });
            ui.separator();
            ui.add_space(6.0);

            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .max_height(210.0)
                .show(ui, |ui| {
                    egui::Grid::new("layer_info_grid")
                        .num_columns(2)
                        .spacing([14.0, 6.0])
                        .show(ui, |ui| {
                            info_row(ui, "Name", &el.label, false, pal);
                            info_row(ui, "Type", &format!("{:?}", el.element_type), false, pal);
                            info_row(
                                ui,
                                "Dimensions",
                                &format!("{:.0} x {:.0} px", hw * 2.0, hh * 2.0),
                                true,
                                pal,
                            );
                            info_row(
                                ui,
                                "Timing",
                                &format!(
                                    "{} -> {}",
                                    EditorController::format_timecode(f64::from(el.start_time_ms), fps),
                                    EditorController::format_timecode(f64::from(el.end_time_ms), fps),
                                ),
                                true,
                                pal,
                            );
                            info_row(
                                ui,
                                "Duration",
                                &format!(
                                    "{} ({dur_ms} ms)",
                                    EditorController::format_timecode(f64::from(dur_ms), fps)
                                ),
                                true,
                                pal,
                            );
                            info_row(
                                ui,
                                "In / Out",
                                &format!("{} ms / {} ms", el.in_time_ms, el.out_time_ms),
                                true,
                                pal,
                            );
                            info_row(ui, "Blend Mode", &format!("{:?}", el.blending_mode), false, pal);
                            info_row(ui, "Parent", &parent_name, false, pal);
                            info_row(ui, "Effects", &format!("{}", el.effects.len()), true, pal);

                            let src = el.fill_media.as_deref().or(el.audio_src.as_deref());
                            if let Some(path) = src {
                                info_row(ui, "Source Path", path, true, pal);
                                if let Some(mi) = ctrl.scene.media_info.get(path) {
                                    info_row(
                                        ui,
                                        "Media Stream",
                                        &format!(
                                            "{}x{} | video={} | audio={}",
                                            mi.width, mi.height, mi.has_video, mi.has_audio
                                        ),
                                        true,
                                        pal,
                                    );
                                }
                            }
                        });
                });

            ui.add_space(10.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Close").clicked() {
                    close_modal = true;
                }
            });
        });

    if close_modal {
        ctrl.layer_info_target = None;
    }
}

fn info_row(ui: &mut egui::Ui, key: &str, val: &str, mono: bool, pal: Palette) {
    ui.label(RichText::new(key).small().color(pal.text_muted));
    let txt = RichText::new(val).small().color(pal.text_primary);
    if mono {
        ui.add(egui::Label::new(txt.monospace()).wrap());
    } else {
        ui.add(egui::Label::new(txt).wrap());
    }
    ui.end_row();
}
