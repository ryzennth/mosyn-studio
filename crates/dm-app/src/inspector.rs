use dm_core::{
    BlendingMode, CameraType, Color, DrawingTool, Easing, EdgeDecoration, EdgeDecorationDirection,
    EdgeDecorationType, FillType, GradientFill, Keyable, Keyframe, LiveShapeKind, LiveShapeRef,
    SceneElement, SceneElementType, StrokeCap, StrokeJoin, TextureCropMode, Vec2, Vec3,
};
use dm_render::ALL_LIVE_SHAPES;
use egui::{self, Color32, Pos2, RichText, Sense, Stroke, Vec2 as EguiVec2};

use crate::color_picker::{show_color_picker, show_gradient_editor};
use crate::effects_ui::show_effects_tab;
use crate::graph_editor::show_graph_editor;
use crate::icons::{self, code};
use crate::state::{AnimProp, EditorController, EyedropperTarget, InspectorTab, TransformSubTab};
use crate::text_ui::show_text_editor_panel;
use crate::theme::Palette;

/// Right-hand Inspector organized into clean-room, tactile desktop tabs with strict width clamping.
pub fn show_inspector(ctrl: &mut EditorController, ui: &mut egui::Ui) {
    let pal = Palette::for_theme(ctrl.config.theme);
    let is_text_selected = ctrl
        .primary_selection()
        .and_then(|id| ctrl.scene.element(id))
        .is_some_and(|el| el.element_type == SceneElementType::Text);

    if !is_text_selected && ctrl.inspector_tab == InspectorTab::Text {
        ctrl.inspector_tab = InspectorTab::MoveTransform;
    }

    let mut tabs: Vec<(InspectorTab, char, &'static str, &'static str)> = Vec::with_capacity(6);
    if is_text_selected {
        tabs.push((
            InspectorTab::Text,
            code::TYPE_ICON,
            "Text",
            "Editorial Typography, Fonts, Case, Wrap, Highlight Pill & Typewriter",
        ));
    }
    tabs.extend([
        (
            InspectorTab::MoveTransform,
            code::MOVE,
            "Move",
            "Move & Transform (Move, Rotate, Scale, Skew, Expressions)",
        ),
        (
            InspectorTab::ColorFill,
            code::PALETTE,
            "Color",
            "Color & Fill (Solid, Gradient, Media Crop)",
        ),
        (
            InspectorTab::BorderShadow,
            code::SQUARE_STACK,
            "Border",
            "Border / Stroke, Shadow & Glow",
        ),
        (
            InspectorTab::BlendingOpacity,
            code::BLEND,
            "Blend",
            "Blending Mode (29 modes) & Opacity",
        ),
        (
            InspectorTab::Effects,
            code::SPARKLES,
            "Effects",
            "Effects Stack, Presets & Effect Browser",
        ),
    ]);

    let panel_w = ui.available_width().max(260.0);
    ui.set_max_width(panel_w);

    let tab_gap = 4.0;
    let tab_count = tabs.len() as f32;
    let tab_w = ((panel_w - tab_gap * (tab_count - 1.0)) / tab_count).clamp(40.0, 74.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = tab_gap;
        for (tab, icon, short_lbl, tip) in tabs {
            let active = ctrl.inspector_tab == tab;
            let (rect, resp) = ui.allocate_exact_size(EguiVec2::new(tab_w, 44.0), Sense::click());
            let fill = if active {
                pal.accent_soft
            } else if resp.hovered() {
                pal.bg_hover
            } else {
                pal.bg_deep
            };
            let stroke = if active {
                Stroke::new(1.5, pal.accent)
            } else {
                Stroke::new(1.0, pal.border)
            };
            let p = ui.painter().with_clip_rect(rect);
            p.rect_filled(rect, 6.0, fill);
            p.rect_stroke(rect, 6.0, stroke, egui::StrokeKind::Inside);
            let fg = if active {
                pal.text_primary
            } else if resp.hovered() {
                pal.text_primary
            } else {
                pal.text_secondary
            };
            p.text(
                Pos2::new(rect.center().x, rect.top() + 14.0),
                egui::Align2::CENTER_CENTER,
                icon.to_string(),
                egui::FontId::new(14.5, icons::lucide_family()),
                if active { pal.accent_text } else { fg },
            );
            p.text(
                Pos2::new(rect.center().x, rect.bottom() - 10.0),
                egui::Align2::CENTER_CENTER,
                short_lbl,
                egui::FontId::proportional(if tab_w < 48.0 { 10.0 } else { 11.0 }),
                if active { pal.accent_text } else { fg },
            );
            if resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(tip)
                .clicked()
            {
                ctrl.inspector_tab = tab;
            }
        }
    });

    ui.add_space(6.0);
    let tab_title = match ctrl.inspector_tab {
        InspectorTab::Text => "Editorial Typography",
        InspectorTab::MoveTransform => "Move & Transform",
        InspectorTab::ColorFill => "Color & Fill",
        InspectorTab::BorderShadow => "Border & Shadow",
        InspectorTab::BlendingOpacity => "Blending & Opacity",
        InspectorTab::Effects => "Effects",
    };
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(tab_title)
                .strong()
                .size(13.5)
                .color(pal.text_primary),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icons::icon_toggle(
                ui,
                code::SPLINE,
                13.5,
                ctrl.graph_editor_open,
                pal.accent_fill,
                "Toggle Graph / Easing Curve Editor",
            )
            .clicked()
            {
                ctrl.graph_editor_open = !ctrl.graph_editor_open;
            }
        });
    });
    ui.separator();

    let Some(sel_id) = ctrl.primary_selection() else {
        ui.add_space(10.0);
        egui::Frame::new()
            .fill(pal.bg_input)
            .stroke(Stroke::new(1.0, pal.border))
            .corner_radius(8.0)
            .inner_margin(14.0)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new("No layer selected")
                        .strong()
                        .size(13.5)
                        .color(pal.text_primary),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Click a layer, or add one to begin editing.")
                        .small()
                        .color(pal.text_muted),
                );
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(8.0);
                ui.label(
                    RichText::new(&ctrl.scene.title)
                        .strong()
                        .color(pal.text_primary),
                );
                ui.add_space(4.0);
                egui::Grid::new("empty_insp_meta")
                    .num_columns(2)
                    .spacing([14.0, 4.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new("Resolution").small().color(pal.text_muted));
                        ui.monospace(
                            RichText::new(format!("{}x{}", ctrl.scene.width, ctrl.scene.height))
                                .small()
                                .color(pal.text_primary),
                        );
                        ui.end_row();
                        ui.label(RichText::new("Frame Rate").small().color(pal.text_muted));
                        ui.monospace(
                            RichText::new(format!("{:.2} fps", ctrl.scene.fps()))
                                .small()
                                .color(pal.text_primary),
                        );
                        ui.end_row();
                        ui.label(RichText::new("Duration").small().color(pal.text_muted));
                        ui.monospace(
                            RichText::new(EditorController::format_timecode(
                                f64::from(ctrl.scene.total_time_ms),
                                ctrl.scene.fps(),
                            ))
                            .small()
                            .color(pal.text_primary),
                        );
                        ui.end_row();
                        ui.label(RichText::new("Layers").small().color(pal.text_muted));
                        ui.monospace(
                            RichText::new(format!("{}", ctrl.scene.elements.len()))
                                .small()
                                .color(pal.text_primary),
                        );
                        ui.end_row();
                    });
                ui.add_space(12.0);
                if icons::primary_icon_button(
                    ui,
                    code::PLUS,
                    "Add Layer",
                    pal.accent_fill,
                    "Open categorized Add Layer menu",
                )
                .clicked()
                {
                    ctrl.add_layer_open = true;
                }
            });

        if ctrl.inspector_tab == InspectorTab::ColorFill {
            ui.add_space(10.0);
            ui.separator();
            ui.horizontal(|ui| {
                ui.strong("Scene Background Color");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let active = ctrl.eyedropper_active == Some(EyedropperTarget::SceneBackground);
                    if icons::icon_toggle(
                        ui,
                        code::PIPETTE,
                        14.0,
                        active,
                        pal.accent_fill,
                        "Pick background color from canvas (Esc to cancel)",
                    )
                    .clicked()
                    {
                        ctrl.eyedropper_active = if active {
                            None
                        } else {
                            Some(EyedropperTarget::SceneBackground)
                        };
                    }
                });
            });
            let mut bg = ctrl.scene.background;
            if show_color_picker(ui, "scene_bg", &mut bg) {
                ctrl.scene.background = bg;
            }
        }
        return;
    };

    let Some(before) = ctrl.scene.element(sel_id).cloned() else {
        return;
    };
    let mut after = before.clone();
    let local_t = after.local_time_ms(ctrl.playhead_ms);
    let mut edit_label: Option<&'static str> = None;
    let mut jump_req: Option<(AnimProp, bool)> = None;

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_max_width(ui.available_width());
            match ctrl.inspector_tab {
                InspectorTab::Text => {
                    if let Some(lbl) =
                        show_text_editor_panel(ctrl, &mut after, local_t, pal, ui, &mut jump_req)
                    {
                        edit_label = Some(lbl);
                    }
                }
                InspectorTab::MoveTransform => {
                    show_move_transform_tab(
                        ctrl,
                        &mut after,
                        local_t,
                        pal,
                        ui,
                        &mut edit_label,
                        &mut jump_req,
                    );
                }
                InspectorTab::ColorFill => {
                    show_color_fill_tab(ctrl, &mut after, local_t, pal, ui, &mut edit_label);
                }
                InspectorTab::BorderShadow => {
                    show_border_shadow_tab(ctrl, &mut after, pal, ui, &mut edit_label);
                }
                InspectorTab::BlendingOpacity => {
                    show_blending_opacity_tab(
                        ctrl,
                        &mut after,
                        local_t,
                        pal,
                        ui,
                        &mut edit_label,
                        &mut jump_req,
                    );
                }
                InspectorTab::Effects => {
                    if let Some(lbl) = show_effects_tab(ctrl, &mut after, local_t, ui) {
                        edit_label = Some(lbl);
                    }
                }
            }
        });

    if let Some(lbl) = edit_label {
        ctrl.commit_element_edit(lbl, before, after);
    }
    if let Some((prop, is_next)) = jump_req {
        ctrl.active_prop = prop;
        if is_next {
            ctrl.jump_to_next_keyframe(Some(prop));
        } else {
            ctrl.jump_to_prev_keyframe(Some(prop));
        }
    }
}

/// Tactile 3-Column `Move & Transform` Layout:
/// Left Rail (Keyframe · Graph · Reset) | Center Interactive Area | Right Rail (Move · Rotate · Scale · Skew).
#[allow(clippy::too_many_arguments)]
fn show_move_transform_tab(
    ctrl: &mut EditorController,
    after: &mut SceneElement,
    local_t: f64,
    pal: Palette,
    ui: &mut egui::Ui,
    edit_label: &mut Option<&'static str>,
    jump_req: &mut Option<(AnimProp, bool)>,
) {
    // Compact layer name row
    ui.horizontal(|ui| {
        ui.label(RichText::new("Layer").small().color(pal.text_muted));
        if ui
            .add(egui::TextEdit::singleline(&mut after.label).desired_width(ui.available_width()))
            .changed()
        {
            *edit_label = Some("Rename Layer");
        }
    });
    if after.element_type == SceneElementType::Audio || after.audio_src.is_some() {
        ui.add_space(6.0);
        egui::Frame::new()
            .fill(pal.bg_deep)
            .stroke(egui::Stroke::new(0.75, pal.border))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(icons::glyph_colored(code::VOLUME_2, 13.0, pal.accent));
                    ui.strong("Audio");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let is_muted = after.gain.value <= 0.001;
                        let icon = if is_muted { code::VOLUME_X } else { code::VOLUME_2 };
                        if icons::icon_toggle(
                            ui,
                            icon,
                            13.0,
                            is_muted,
                            pal.danger_fill,
                            if is_muted { "Unmute audio" } else { "Mute audio" },
                        )
                        .clicked()
                        {
                            after.gain.value = if is_muted { 1.0 } else { 0.0 };
                            *edit_label = Some("Toggle Audio Mute");
                        }
                    });
                });
                ui.add_space(4.0);
                let mut pct = (after.gain.value * 100.0).clamp(0.0, 200.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Volume").small().color(pal.text_muted));
                    if ui
                        .add(egui::Slider::new(&mut pct, 0.0..=200.0).suffix("%"))
                        .changed()
                    {
                        after.gain.value = (pct / 100.0).clamp(0.0, 2.0);
                        *edit_label = Some("Adjust Audio Volume");
                    }
                });
                let clip_dur = (after.end_time_ms - after.start_time_ms).max(0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Fade In").small().color(pal.text_muted));
                    if ui
                        .add(
                            egui::DragValue::new(&mut after.fade_in_ms)
                                .range(0..=clip_dur)
                                .speed(20.0)
                                .suffix(" ms"),
                        )
                        .changed()
                    {
                        *edit_label = Some("Adjust Audio Fade In");
                    }
                    ui.add_space(6.0);
                    ui.label(RichText::new("Out").small().color(pal.text_muted));
                    if ui
                        .add(
                            egui::DragValue::new(&mut after.fade_out_ms)
                                .range(0..=clip_dur)
                                .speed(20.0)
                                .suffix(" ms"),
                        )
                        .changed()
                    {
                        *edit_label = Some("Adjust Audio Fade Out");
                    }
                });
            });
    }
    ui.add_space(8.0);

    let active_prop = match ctrl.transform_subtab {
        TransformSubTab::Move => {
            if ctrl.move_pad_targets_pivot {
                AnimProp::Pivot
            } else {
                AnimProp::Location
            }
        }
        TransformSubTab::Rotate => AnimProp::Rotation,
        TransformSubTab::Scale => AnimProp::Scale,
        TransformSubTab::Skew => AnimProp::Skew,
    };

    let active_keyed = match active_prop {
        AnimProp::Location => has_kf_at(&after.transform.location, local_t),
        AnimProp::Pivot => has_kf_at(&after.transform.pivot, local_t),
        AnimProp::Scale => has_kf_at(&after.transform.scale, local_t),
        AnimProp::Rotation => has_kf_at(&after.transform.rotation, local_t),
        AnimProp::Skew => has_kf_at(&after.transform.skew, local_t),
        _ => false,
    };

    let total_w = (ui.available_width() - 4.0).max(240.0);
    let rail_l_w = 34.0;
    let rail_r_w = 40.0;
    let col_gap = 6.0;
    let center_w = (total_w - rail_l_w - rail_r_w - col_gap * 2.0).max(120.0);

    ui.scope(|ui| {
        ui.set_max_width(total_w);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = col_gap;

        // 1. LEFT RAIL: Keyframe (◇/◆) · Graph Curve · Reset Transform
        ui.allocate_ui(EguiVec2::new(rail_l_w, 224.0), |ui| {
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing.y = 8.0;

                // Keyframe toggle button
                let kf_icon = if active_keyed {
                    code::DIAMOND_MINUS
                } else {
                    code::DIAMOND_PLUS
                };
                let kf_btn = egui::Button::new(icons::glyph_colored(
                    kf_icon,
                    15.0,
                    if active_keyed {
                        pal.on_accent
                    } else {
                        pal.text_primary
                    },
                ))
                .fill(if active_keyed {
                    pal.keyframe_selected
                } else {
                    pal.bg_elevated
                })
                .stroke(Stroke::new(
                    1.0,
                    if active_keyed {
                        pal.keyframe_selected
                    } else {
                        pal.border_strong
                    },
                ))
                .min_size(EguiVec2::new(34.0, 34.0))
                .corner_radius(8.0);
                if ui
                    .add(kf_btn)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(if active_keyed {
                        "Remove keyframe at playhead"
                    } else {
                        "Add keyframe at playhead"
                    })
                    .clicked()
                {
                    ctrl.active_prop = active_prop;
                    match active_prop {
                        AnimProp::Location => {
                            let v = after.transform.location.evaluate(local_t);
                            toggle_kf(&mut after.transform.location, v, local_t);
                        }
                        AnimProp::Pivot => {
                            let v = after.transform.pivot.evaluate(local_t);
                            toggle_kf(&mut after.transform.pivot, v, local_t);
                        }
                        AnimProp::Scale => {
                            let v = after.transform.scale.evaluate(local_t);
                            toggle_kf(&mut after.transform.scale, v, local_t);
                        }
                        AnimProp::Rotation => {
                            let v = after.transform.rotation.evaluate(local_t);
                            toggle_kf(&mut after.transform.rotation, v, local_t);
                        }
                        AnimProp::Skew => {
                            let v = after.transform.skew.evaluate(local_t);
                            toggle_kf(&mut after.transform.skew, v, local_t);
                        }
                        _ => {}
                    }
                    *edit_label = Some("Toggle Keyframe");
                }

                // Graph / Easing Curve toggle
                let g_active = ctrl.graph_editor_open;
                let g_btn = egui::Button::new(icons::glyph_colored(
                    code::SPLINE,
                    15.0,
                    if g_active {
                        Color32::WHITE
                    } else {
                        pal.text_secondary
                    },
                ))
                .fill(if g_active {
                    pal.accent_fill
                } else {
                    pal.bg_elevated
                })
                .stroke(Stroke::new(
                    1.0,
                    if g_active { pal.accent } else { pal.border },
                ))
                .min_size(EguiVec2::new(34.0, 34.0))
                .corner_radius(8.0);
                if ui
                    .add(g_btn)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Toggle Easing Curve Editor")
                    .clicked()
                {
                    ctrl.active_prop = active_prop;
                    ctrl.graph_editor_open = !ctrl.graph_editor_open;
                }

                // Reset active transform property
                let r_btn = egui::Button::new(icons::glyph_colored(
                    code::ROTATE_CCW,
                    14.0,
                    pal.text_secondary,
                ))
                .fill(pal.bg_elevated)
                .stroke(Stroke::new(1.0, pal.border))
                .min_size(EguiVec2::new(34.0, 34.0))
                .corner_radius(8.0);
                if ui
                    .add(r_btn)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Reset active transform property")
                    .clicked()
                {
                    match ctrl.transform_subtab {
                        TransformSubTab::Move => {
                            if ctrl.move_pad_targets_pivot {
                                set_val(&mut after.transform.pivot, Vec2::ZERO, local_t);
                            } else {
                                set_val(&mut after.transform.location, Vec3::ZERO, local_t);
                            }
                        }
                        TransformSubTab::Rotate => {
                            set_val(&mut after.transform.rotation, 0.0, local_t);
                        }
                        TransformSubTab::Scale => {
                            set_val(&mut after.transform.scale, Vec2::new(1.0, 1.0), local_t);
                        }
                        TransformSubTab::Skew => {
                            set_val(&mut after.transform.skew, Vec2::ZERO, local_t);
                        }
                    }
                    *edit_label = Some("Reset Transform");
                }

                ui.add_space(4.0);
                // Previous / Next keyframe steppers tucked neatly in left rail
                if ui
                    .add(
                        egui::Button::new(icons::glyph(code::CHEVRON_LEFT, 13.0))
                            .min_size(EguiVec2::new(34.0, 26.0))
                            .corner_radius(6.0),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Previous keyframe")
                    .clicked()
                {
                    *jump_req = Some((active_prop, false));
                }
                if ui
                    .add(
                        egui::Button::new(icons::glyph(code::CHEVRON_RIGHT, 13.0))
                            .min_size(EguiVec2::new(34.0, 26.0))
                            .corner_radius(6.0),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Next keyframe")
                    .clicked()
                {
                    *jump_req = Some((active_prop, true));
                }
            });
        });

        // 2. CENTER INTERACTIVE AREA
        ui.allocate_ui(EguiVec2::new(center_w, 224.0), |ui| {
            ui.set_max_width(center_w);
            ui.vertical(|ui| match ctrl.transform_subtab {
                TransformSubTab::Move => {
                    let mut loc = after.transform.location.evaluate(local_t);
                    let mut piv = after.transform.pivot.evaluate(local_t);

                    // Target pill toggle: Position vs Pivot
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if ui
                            .selectable_label(!ctrl.move_pad_targets_pivot, "Position")
                            .clicked()
                        {
                            ctrl.move_pad_targets_pivot = false;
                            ctrl.active_prop = AnimProp::Location;
                        }
                        if ui
                            .selectable_label(ctrl.move_pad_targets_pivot, "Pivot")
                            .clicked()
                        {
                            ctrl.move_pad_targets_pivot = true;
                            ctrl.active_prop = AnimProp::Pivot;
                        }
                    });

                    // 3 tabular-mono value pills (X / Y / Z)
                    let pill_gap = 4.0;
                    let pill_w = if ctrl.move_pad_targets_pivot {
                        ((center_w - pill_gap) / 2.0).floor()
                    } else {
                        ((center_w - pill_gap * 2.0) / 3.0).floor()
                    }
                    .max(38.0);
                    let mut val_changed = false;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = pill_gap;
                        if ctrl.move_pad_targets_pivot {
                            val_changed |= mono_value_pill(ui, "X", &mut piv.x, 1.0, "", pill_w, pal);
                            val_changed |= mono_value_pill(ui, "Y", &mut piv.y, 1.0, "", pill_w, pal);
                        } else {
                            val_changed |= mono_value_pill(ui, "X", &mut loc.x, 1.0, "", pill_w, pal);
                            val_changed |= mono_value_pill(ui, "Y", &mut loc.y, 1.0, "", pill_w, pal);
                            val_changed |= mono_value_pill(ui, "Z", &mut loc.z, 1.0, "", pill_w, pal);
                        }
                    });
                    if val_changed {
                        if ctrl.move_pad_targets_pivot {
                            set_val(&mut after.transform.pivot, piv, local_t);
                            *edit_label = Some("Edit Pivot");
                        } else {
                            set_val(&mut after.transform.location, loc, local_t);
                            *edit_label = Some("Edit Position");
                        }
                    }

                    ui.add_space(6.0);
                    let readout = if ctrl.move_pad_targets_pivot {
                        format!("Pivot  X:{:.0}  Y:{:.0}", piv.x, piv.y)
                    } else {
                        format!("X:{:.0}  Y:{:.0}", loc.x, loc.y)
                    };
                    let delta = interactive_xy_pad(ui, &readout, center_w, 134.0, pal, 1.6);
                    if delta != EguiVec2::ZERO {
                        if ctrl.move_pad_targets_pivot {
                            piv.x += delta.x;
                            piv.y += delta.y;
                            set_val(&mut after.transform.pivot, piv, local_t);
                            *edit_label = Some("Edit Pivot");
                        } else {
                            loc.x += delta.x;
                            loc.y += delta.y;
                            set_val(&mut after.transform.location, loc, local_t);
                            *edit_label = Some("Edit Position");
                        }
                    }
                }
                TransformSubTab::Rotate => {
                    let mut rot = after.transform.rotation.evaluate(local_t);
                    if let Some(new_rot) = interactive_angle_dial(ui, rot, center_w, 146.0, pal) {
                        rot = new_rot;
                        set_val(&mut after.transform.rotation, rot, local_t);
                        *edit_label = Some("Edit Rotation");
                    }
                    ui.add_space(6.0);
                    if mono_value_pill(ui, "Angle", &mut rot, 0.5, "°", center_w, pal) {
                        set_val(&mut after.transform.rotation, rot, local_t);
                        *edit_label = Some("Edit Rotation");
                    }
                    ui.add_space(4.0);
                    let btn_gap = 4.0;
                    let btn_w = ((center_w - btn_gap * 2.0) / 3.0).floor().max(32.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = btn_gap;
                        for preset in [-90.0_f32, 0.0, 90.0] {
                            let active = (rot - preset).abs() < 0.05;
                            let mut btn = egui::Button::new(
                                RichText::new(format!("{preset:.0}°"))
                                    .monospace()
                                    .small()
                                    .color(if active { pal.accent_text } else { pal.text_primary }),
                            )
                            .corner_radius(5.0);
                            if active {
                                btn = btn.fill(pal.accent_soft).stroke(Stroke::new(1.0, pal.accent));
                            }
                            if ui.add_sized(EguiVec2::new(btn_w, 24.0), btn).clicked() {
                                set_val(&mut after.transform.rotation, preset, local_t);
                                *edit_label = Some("Preset Rotation");
                            }
                        }
                    });
                }
                TransformSubTab::Scale => {
                    let mut sc = after.transform.scale.evaluate(local_t);
                    let prev_sc = sc;
                    let pill_w = ((center_w - 36.0) * 0.5).floor().max(42.0);
                    let mut x_ch = false;
                    let mut y_ch = false;

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        x_ch = mono_value_pill(ui, "W", &mut sc.x, 0.02, "×", pill_w, pal);
                        let link_icon = if ctrl.scale_link_aspect {
                            code::LINK
                        } else {
                            code::LINK_OFF
                        };
                        if icons::icon_toggle(
                            ui,
                            link_icon,
                            13.0,
                            ctrl.scale_link_aspect,
                            pal.accent_fill,
                            if ctrl.scale_link_aspect {
                                "Unlink X/Y Aspect"
                            } else {
                                "Link X/Y Aspect"
                            },
                        )
                        .clicked()
                        {
                            ctrl.scale_link_aspect = !ctrl.scale_link_aspect;
                        }
                        y_ch = mono_value_pill(ui, "H", &mut sc.y, 0.02, "×", pill_w, pal);
                    });

                    if x_ch || y_ch {
                        sc.x = sc.x.clamp(0.01, 20.0);
                        sc.y = sc.y.clamp(0.01, 20.0);
                        if ctrl.scale_link_aspect {
                            if x_ch && prev_sc.x.abs() > 1e-4 {
                                sc.y = (prev_sc.y * (sc.x / prev_sc.x)).clamp(0.01, 20.0);
                            } else if y_ch && prev_sc.y.abs() > 1e-4 {
                                sc.x = (prev_sc.x * (sc.y / prev_sc.y)).clamp(0.01, 20.0);
                            }
                        }
                        set_val(&mut after.transform.scale, sc, local_t);
                        *edit_label = Some("Edit Scale");
                    }

                    ui.add_space(10.0);
                    ui.label(
                        RichText::new("Horizontal Scrubber Ruler (drag left / right)")
                            .small()
                            .color(pal.text_muted),
                    );
                    let dx = striped_scrubber_ruler(
                        ui,
                        "scale_ruler",
                        sc.x * 100.0,
                        &format!("{:.0}%", sc.x * 100.0),
                        center_w,
                        56.0,
                        pal,
                    );
                    if dx.abs() > 0.01 {
                        let d = dx * 0.008;
                        if ctrl.scale_link_aspect {
                            sc.x = (sc.x + d).clamp(0.01, 20.0);
                            sc.y = (sc.y + d).clamp(0.01, 20.0);
                        } else {
                            sc.x = (sc.x + d).clamp(0.01, 20.0);
                        }
                        set_val(&mut after.transform.scale, sc, local_t);
                        *edit_label = Some("Edit Scale");
                    }

                    ui.add_space(6.0);
                    if !ctrl.scale_link_aspect {
                        let dy = striped_scrubber_ruler(
                            ui,
                            "scale_ruler_y",
                            sc.y * 100.0,
                            &format!("H {:.0}%", sc.y * 100.0),
                            center_w,
                            46.0,
                            pal,
                        );
                        if dy.abs() > 0.01 {
                            sc.y = (sc.y + dy * 0.008).clamp(0.01, 20.0);
                            set_val(&mut after.transform.scale, sc, local_t);
                            *edit_label = Some("Edit Scale");
                        }
                    } else if ui.small_button("Reset 100%").clicked() {
                        set_val(&mut after.transform.scale, Vec2::new(1.0, 1.0), local_t);
                        *edit_label = Some("Reset Scale");
                    }
                }
                TransformSubTab::Skew => {
                    let mut sk = after.transform.skew.evaluate(local_t);
                    let pill_w = ((center_w - 6.0) * 0.5).floor().max(42.0);
                    let mut ch = false;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ch |= mono_value_pill(ui, "X", &mut sk.x, 0.5, "°", pill_w, pal);
                        ch |= mono_value_pill(ui, "Y", &mut sk.y, 0.5, "°", pill_w, pal);
                    });

                    ui.add_space(8.0);
                    let dx = striped_scrubber_ruler(
                        ui,
                        "skew_ruler_x",
                        sk.x,
                        &format!("X Skew  {:.1}°", sk.x),
                        center_w,
                        48.0,
                        pal,
                    );
                    if dx.abs() > 0.01 {
                        sk.x = (sk.x + dx * 0.35).clamp(-80.0, 80.0);
                        ch = true;
                    }

                    ui.add_space(8.0);
                    let dy = striped_scrubber_ruler(
                        ui,
                        "skew_ruler_y",
                        sk.y,
                        &format!("Y Skew  {:.1}°", sk.y),
                        center_w,
                        48.0,
                        pal,
                    );
                    if dy.abs() > 0.01 {
                        sk.y = (sk.y + dy * 0.35).clamp(-80.0, 80.0);
                        ch = true;
                    }

                    if ch {
                        sk.x = sk.x.clamp(-80.0, 80.0);
                        sk.y = sk.y.clamp(-80.0, 80.0);
                        set_val(&mut after.transform.skew, sk, local_t);
                        *edit_label = Some("Edit Skew");
                    }
                }
            });
        });

        // 3. RIGHT RAIL: 4 Vertical Mode Icons (Move · Rotate · Scale · Skew)
        ui.allocate_ui(EguiVec2::new(rail_r_w, 224.0), |ui| {
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                for (sub, icon, tip, prop) in [
                    (TransformSubTab::Move, code::MOVE, "Move / Position", AnimProp::Location),
                    (TransformSubTab::Rotate, code::ROTATE_CW, "Rotate", AnimProp::Rotation),
                    (TransformSubTab::Scale, code::EXPAND, "Scale", AnimProp::Scale),
                    (TransformSubTab::Skew, code::ITALIC, "Skew", AnimProp::Skew),
                ] {
                    let active = ctrl.transform_subtab == sub;
                    let btn = egui::Button::new(icons::glyph_colored(
                        icon,
                        15.0,
                        if active {
                            Color32::WHITE
                        } else {
                            pal.text_secondary
                        },
                    ))
                    .fill(if active {
                        pal.accent_fill
                    } else {
                        pal.bg_elevated
                    })
                    .stroke(Stroke::new(
                        1.0,
                        if active { pal.accent } else { pal.border },
                    ))
                    .min_size(EguiVec2::new(36.0, 42.0))
                    .corner_radius(8.0);
                    if ui
                        .add(btn)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(tip)
                        .clicked()
                    {
                        ctrl.transform_subtab = sub;
                        ctrl.active_prop = prop;
                    }
                }
            });
        });
    });
    });

    // Live Shape parameters when Shape layer is selected
    if after.element_type == SceneElementType::Shape {
        ui.add_space(10.0);
        ui.separator();
        ui.collapsing(RichText::new("Live Shape Parameters").strong(), |ui| {
            let cur_kind = after
                .live_shape
                .as_ref()
                .map(|l| l.kind)
                .unwrap_or(LiveShapeKind::Rect);
            egui::ComboBox::from_id_salt("live_shape_sel")
                .width(ui.available_width())
                .truncate()
                .selected_text(format!("{cur_kind:?}"))
                .show_ui(ui, |ui| {
                    for kind in ALL_LIVE_SHAPES {
                        if ui.selectable_label(cur_kind == kind, format!("{kind:?}")).clicked() {
                            after.live_shape = Some(LiveShapeRef {
                                kind,
                                params: Default::default(),
                            });
                            *edit_label = Some("Change Live Shape");
                        }
                    }
                });
            if let Some(live) = after.live_shape.as_mut() {
                for &(pkey, label, min, max, default_v) in live_shape_params(live.kind) {
                    let entry = live
                        .params
                        .entry(pkey.to_string())
                        .or_insert_with(|| Keyable::constant(default_v));
                    if ui
                        .add(egui::Slider::new(&mut entry.value, min..=max).text(label))
                        .changed()
                    {
                        *edit_label = Some("Edit Shape Param");
                    }
                }
            }
        });
    }

    // Drawing tool controls
    if after.element_type == SceneElementType::Drawing {
        ui.add_space(10.0);
        ui.separator();
        ui.strong("Drawing Tool");
        ui.checkbox(&mut ctrl.draw_mode, "Draw on Canvas");
        ui.horizontal(|ui| {
            for (icon, tip, t) in [
                (code::PEN_TOOL, "Pen", DrawingTool::Pen),
                (code::PAINTBRUSH, "Brush", DrawingTool::Brush),
                (code::ERASER, "Eraser", DrawingTool::Eraser),
            ] {
                if icons::icon_toggle(ui, icon, 14.0, ctrl.drawing_tool == t, pal.accent_fill, tip)
                    .clicked()
                {
                    ctrl.drawing_tool = t;
                }
            }
        });
        ui.add(egui::Slider::new(&mut ctrl.drawing_width, 1.0..=64.0).text("Width"));
        let mut rgb = [ctrl.drawing_color.r, ctrl.drawing_color.g, ctrl.drawing_color.b];
        if ui.color_edit_button_rgb(&mut rgb).changed() {
            ctrl.drawing_color = Color::rgb(rgb[0], rgb[1], rgb[2]);
        }
    }

    // Camera properties
    if after.element_type == SceneElementType::Camera {
        if let Some(cam) = after.camera_properties.as_mut() {
            ui.add_space(10.0);
            ui.separator();
            ui.strong("Camera 2.5D / 3D");
            egui::ComboBox::from_id_salt("cam_proj")
                .width(ui.available_width())
                .selected_text(format!("{:?}", cam.camera_type))
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_value(&mut cam.camera_type, CameraType::Perspective, "Perspective")
                        .clicked()
                    {
                        *edit_label = Some("Camera Type");
                    }
                    if ui
                        .selectable_value(&mut cam.camera_type, CameraType::Orthographic, "Orthographic")
                        .clicked()
                    {
                        *edit_label = Some("Camera Type");
                    }
                });
            if ui.add(egui::Slider::new(&mut cam.fov.value, 10.0..=120.0).text("FOV")).changed() {
                *edit_label = Some("Camera FOV");
            }
            if ui.checkbox(&mut cam.fog_enabled, "Fog").changed() {
                *edit_label = Some("Camera Fog");
            }
            if ui.checkbox(&mut cam.focus_blur_enabled, "Depth of Field").changed() {
                *edit_label = Some("Camera DoF");
            }
        }
    }

    #[cfg(feature = "scripting")]
    {
        ui.add_space(10.0);
        ui.separator();
        let loc_x = after.transform.location.evaluate(local_t).x;
        ui.collapsing(RichText::new("Expression Sandbox").strong(), |ui| {
            let mut expr = ctrl.expr_draft.clone();
            if ui
                .add(
                    egui::TextEdit::singleline(&mut expr)
                        .desired_width(ui.available_width())
                        .hint_text("e.g. sin(time * pi) * 120"),
                )
                .changed()
            {
                ctrl.expr_draft = expr;
            }
            let ctx = dm_script::ScriptContext {
                time: ctrl.playhead_ms / 1000.0,
                duration: f64::from(ctrl.scene.total_time_ms) / 1000.0,
                index: after.id as f64,
                value: f64::from(loc_x),
                fps: ctrl.scene.fps(),
                ..Default::default()
            };
            match dm_script::eval_expression(&ctrl.expr_draft, &ctx) {
                Ok(val) => {
                    ui.label(
                        RichText::new(format!("Result: {val:.3}"))
                            .monospace()
                            .color(pal.accent_text),
                    );
                }
                Err(e) => {
                    ui.colored_label(pal.danger, e.to_string());
                }
            }
        });
    }
}

fn show_color_fill_tab(
    ctrl: &mut EditorController,
    after: &mut SceneElement,
    local_t: f64,
    pal: Palette,
    ui: &mut egui::Ui,
    edit_label: &mut Option<&'static str>,
) {
    ui.horizontal(|ui| {
        ui.selectable_value(&mut ctrl.color_target_is_bg, false, "Layer Fill");
        ui.selectable_value(&mut ctrl.color_target_is_bg, true, "Scene Background");
    });
    ui.separator();

    if ctrl.color_target_is_bg {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Pick from canvas").small().color(pal.text_muted));
            let active = ctrl.eyedropper_active == Some(EyedropperTarget::SceneBackground);
            if icons::icon_toggle(
                ui,
                code::PIPETTE,
                14.0,
                active,
                pal.accent_fill,
                "Eyedropper: sample background color from canvas (Esc to cancel)",
            )
            .clicked()
            {
                ctrl.eyedropper_active = if active {
                    None
                } else {
                    Some(EyedropperTarget::SceneBackground)
                };
            }
        });
        let mut bg = ctrl.scene.background;
        if show_color_picker(ui, "color_bg", &mut bg) {
            ctrl.scene.background = bg;
        }
        return;
    }

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (lbl, ft) in [
            ("None", FillType::None),
            ("Solid", FillType::Color),
            ("Gradient", FillType::Gradient),
            ("Media", FillType::Media),
        ] {
            let active = after.fill_type == ft;
            let mut btn = egui::Button::new(
                RichText::new(lbl).color(if active {
                    Color32::WHITE
                } else {
                    pal.text_primary
                }),
            )
            .corner_radius(6.0);
            if active {
                btn = btn.fill(pal.accent_fill).stroke(Stroke::NONE);
            }
            if ui.add(btn).clicked() {
                after.fill_type = ft;
                if ft == FillType::Gradient && after.fill_gradient.is_none() {
                    after.fill_gradient = Some(GradientFill::default());
                }
                *edit_label = Some("Change Fill Type");
            }
        }
    });
    ui.add_space(8.0);

    match after.fill_type {
        FillType::None | FillType::Intrinsic => {
            ui.label(RichText::new("Fill is disabled for this layer.").color(pal.text_muted));
        }
        FillType::Color => {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Pick from canvas").small().color(pal.text_muted));
                let active = ctrl.eyedropper_active == Some(EyedropperTarget::LayerFill);
                if icons::icon_toggle(
                    ui,
                    code::PIPETTE,
                    14.0,
                    active,
                    pal.accent_fill,
                    "Eyedropper: sample fill color from canvas (Esc to cancel)",
                )
                .clicked()
                {
                    ctrl.eyedropper_active = if active {
                        None
                    } else {
                        Some(EyedropperTarget::LayerFill)
                    };
                }
            });
            let mut c = after.fill_color.evaluate(local_t);
            if show_color_picker(ui, "color_fill", &mut c) {
                set_val(&mut after.fill_color, c, local_t);
                *edit_label = Some("Edit Fill Color");
            }
        }
        FillType::Gradient => {
            if let Some(grad) = after.fill_gradient.as_mut() {
                if show_gradient_editor(ui, grad) {
                    *edit_label = Some("Edit Gradient");
                }
            }
        }
        FillType::Media => {
            let media_name = after
                .fill_media
                .as_deref()
                .and_then(|p| std::path::Path::new(p).file_name().and_then(|n| n.to_str()))
                .unwrap_or("No media selected");
            ui.add(egui::Label::new(RichText::new(media_name).strong()).truncate());
            if icons::icon_text_button(
                ui,
                code::FILE_VIDEO,
                "Choose Media File...",
                "Pick an image or video file for this layer fill",
            )
            .clicked()
            {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter(
                        "Media",
                        &["png", "jpg", "jpeg", "webp", "mp4", "mov", "mkv", "webm"],
                    )
                    .pick_file()
                {
                    after.fill_media = Some(path.to_string_lossy().to_string());
                    *edit_label = Some("Set Media Fill");
                }
            }
            ui.add_space(8.0);
            ui.label(RichText::new("Crop Mode").small().color(pal.text_muted));
            ui.horizontal(|ui| {
                for (lbl, mode) in [
                    ("Fill", TextureCropMode::Fill),
                    ("Fit", TextureCropMode::Fit),
                    ("Stretch", TextureCropMode::Stretch),
                ] {
                    if ui.selectable_label(after.media_fill_mode == mode, lbl).clicked() {
                        after.media_fill_mode = mode;
                        *edit_label = Some("Edit Media Crop");
                    }
                }
            });
        }
    }
}

fn show_border_shadow_tab(
    ctrl: &mut EditorController,
    after: &mut SceneElement,
    pal: Palette,
    ui: &mut egui::Ui,
    edit_label: &mut Option<&'static str>,
) {
    // 1. Border / Stroke
    egui::Frame::new()
        .fill(pal.bg_input)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(8.0)
        .inner_margin(10.0)
        .show(ui, |ui| {
            let mut has_stroke = after.stroke.as_ref().is_some_and(|s| s.value.enabled);
            ui.horizontal(|ui| {
                ui.strong("Border / Stroke");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.checkbox(&mut has_stroke, "Enable").changed() {
                        let slot = after.stroke.get_or_insert_with(|| {
                            let mut dec = EdgeDecoration::default();
                            dec.decoration_type = EdgeDecorationType::Border;
                            dec.color = Color::WHITE;
                            dec.size = 4.0;
                            dec.alpha = 1.0;
                            Keyable::constant(dec)
                        });
                        slot.value.enabled = has_stroke;
                        *edit_label = Some("Toggle Border");
                    }
                });
            });
            if let Some(st) = after.stroke.as_mut() {
                if st.value.enabled {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Placement").small().color(pal.text_muted));
                        for (lbl, dir) in [
                            ("Inner", EdgeDecorationDirection::Inner),
                            ("Center", EdgeDecorationDirection::Center),
                            ("Outer", EdgeDecorationDirection::Outer),
                        ] {
                            if ui.selectable_label(st.value.direction == dir, lbl).clicked() {
                                st.value.direction = dir;
                                *edit_label = Some("Edit Border Direction");
                            }
                        }
                    });
                    if ui.add(egui::Slider::new(&mut st.value.size, 0.5..=80.0).text("Size")).changed() {
                        *edit_label = Some("Edit Border Size");
                    }
                    if ui.add(egui::Slider::new(&mut st.value.alpha, 0.0..=1.0).text("Alpha")).changed() {
                        *edit_label = Some("Edit Border Alpha");
                    }
                    ui.horizontal(|ui| {
                        ui.label("Color");
                        let mut rgb = [st.value.color.r, st.value.color.g, st.value.color.b];
                        if ui.color_edit_button_rgb(&mut rgb).changed() {
                            st.value.color = Color::rgb(rgb[0], rgb[1], rgb[2]);
                            *edit_label = Some("Edit Border Color");
                        }
                        let active = ctrl.eyedropper_active == Some(EyedropperTarget::BorderColor);
                        if icons::icon_toggle(
                            ui,
                            code::PIPETTE,
                            13.0,
                            active,
                            pal.accent_fill,
                            "Eyedropper: pick border color from canvas",
                        )
                        .clicked()
                        {
                            ctrl.eyedropper_active = if active {
                                None
                            } else {
                                Some(EyedropperTarget::BorderColor)
                            };
                        }
                        egui::ComboBox::from_id_salt("stroke_cap")
                            .width(74.0)
                            .selected_text(format!("{:?}", st.value.cap))
                            .show_ui(ui, |ui| {
                                for c in [StrokeCap::Butt, StrokeCap::Round, StrokeCap::Square] {
                                    if ui.selectable_value(&mut st.value.cap, c, format!("{c:?}")).clicked() {
                                        *edit_label = Some("Edit Stroke Cap");
                                    }
                                }
                            });
                        egui::ComboBox::from_id_salt("stroke_join")
                            .width(74.0)
                            .selected_text(format!("{:?}", st.value.join))
                            .show_ui(ui, |ui| {
                                for j in [StrokeJoin::Miter, StrokeJoin::Round, StrokeJoin::Bevel] {
                                    if ui.selectable_value(&mut st.value.join, j, format!("{j:?}")).clicked() {
                                        *edit_label = Some("Edit Stroke Join");
                                    }
                                }
                            });
                    });
                }
            }
        });

    ui.add_space(8.0);

    // 2. Shadow
    egui::Frame::new()
        .fill(pal.bg_input)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(8.0)
        .inner_margin(10.0)
        .show(ui, |ui| {
            let mut has_shadow = after.drop_shadow.as_ref().is_some_and(|s| s.value.enabled);
            ui.horizontal(|ui| {
                ui.strong("Shadow");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.checkbox(&mut has_shadow, "Enable").changed() {
                        if has_shadow {
                            let mut dec = EdgeDecoration::default();
                            dec.decoration_type = EdgeDecorationType::Shadow;
                            dec.enabled = true;
                            dec.color = Color::BLACK;
                            dec.alpha = 0.65;
                            dec.size = 18.0;
                            dec.offset = Vec2::new(8.0, 10.0);
                            after.drop_shadow = Some(Keyable::constant(dec));
                        } else if let Some(sh) = after.drop_shadow.as_mut() {
                            sh.value.enabled = false;
                        }
                        *edit_label = Some("Toggle Shadow");
                    }
                });
            });
            if let Some(sh) = after.drop_shadow.as_mut() {
                if sh.value.enabled {
                    ui.add_space(4.0);
                    if ui.add(egui::Slider::new(&mut sh.value.size, 1.0..=64.0).text("Blur")).changed() {
                        *edit_label = Some("Edit Shadow Blur");
                    }
                    if ui.add(egui::Slider::new(&mut sh.value.alpha, 0.0..=1.0).text("Alpha")).changed() {
                        *edit_label = Some("Edit Shadow Alpha");
                    }
                    ui.horizontal(|ui| {
                        let mut rgb = [sh.value.color.r, sh.value.color.g, sh.value.color.b];
                        if ui.color_edit_button_rgb(&mut rgb).changed() {
                            sh.value.color = Color::rgb(rgb[0], rgb[1], rgb[2]);
                            *edit_label = Some("Edit Shadow Color");
                        }
                        let active = ctrl.eyedropper_active == Some(EyedropperTarget::ShadowColor);
                        if icons::icon_toggle(
                            ui,
                            code::PIPETTE,
                            13.0,
                            active,
                            pal.accent_fill,
                            "Eyedropper: pick shadow color from canvas",
                        )
                        .clicked()
                        {
                            ctrl.eyedropper_active = if active {
                                None
                            } else {
                                Some(EyedropperTarget::ShadowColor)
                            };
                        }
                        if ui.add(egui::DragValue::new(&mut sh.value.offset.x).speed(1.0).prefix("X ")).changed()
                            || ui.add(egui::DragValue::new(&mut sh.value.offset.y).speed(1.0).prefix("Y ")).changed()
                        {
                            *edit_label = Some("Edit Shadow Offset");
                        }
                    });
                }
            }
        });

    ui.add_space(8.0);

    // 3. Glow
    egui::Frame::new()
        .fill(pal.bg_input)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(8.0)
        .inner_margin(10.0)
        .show(ui, |ui| {
            let glow_pos = after
                .borders
                .iter()
                .position(|b| b.value.decoration_type == EdgeDecorationType::Glow);
            let mut has_glow = glow_pos.is_some_and(|i| after.borders[i].value.enabled);
            ui.horizontal(|ui| {
                ui.strong("Glow");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.checkbox(&mut has_glow, "Enable").changed() {
                        if let Some(i) = glow_pos {
                            after.borders[i].value.enabled = has_glow;
                        } else if has_glow {
                            let mut dec = EdgeDecoration::default();
                            dec.decoration_type = EdgeDecorationType::Glow;
                            dec.enabled = true;
                            dec.color = Color::rgba(0.06, 0.73, 0.51, 1.0);
                            dec.alpha = 0.85;
                            dec.size = 24.0;
                            dec.hardness = 0.35;
                            after.borders.push(Keyable::constant(dec));
                        }
                        *edit_label = Some("Toggle Glow");
                    }
                });
            });
            if let Some(i) = glow_pos {
                let gl = &mut after.borders[i];
                if gl.value.enabled {
                    ui.add_space(4.0);
                    if ui.add(egui::Slider::new(&mut gl.value.size, 1.0..=96.0).text("Radius")).changed() {
                        *edit_label = Some("Edit Glow Radius");
                    }
                    if ui.add(egui::Slider::new(&mut gl.value.alpha, 0.0..=1.0).text("Intensity")).changed() {
                        *edit_label = Some("Edit Glow Intensity");
                    }
                    if ui.add(egui::Slider::new(&mut gl.value.hardness, 0.0..=1.0).text("Hardness")).changed() {
                        *edit_label = Some("Edit Glow Hardness");
                    }
                    ui.horizontal(|ui| {
                        ui.label("Color");
                        let mut rgb = [gl.value.color.r, gl.value.color.g, gl.value.color.b];
                        if ui.color_edit_button_rgb(&mut rgb).changed() {
                            gl.value.color = Color::rgb(rgb[0], rgb[1], rgb[2]);
                            *edit_label = Some("Edit Glow Color");
                        }
                        let active = ctrl.eyedropper_active == Some(EyedropperTarget::GlowColor);
                        if icons::icon_toggle(
                            ui,
                            code::PIPETTE,
                            13.0,
                            active,
                            pal.accent_fill,
                            "Eyedropper: pick glow color from canvas",
                        )
                        .clicked()
                        {
                            ctrl.eyedropper_active = if active {
                                None
                            } else {
                                Some(EyedropperTarget::GlowColor)
                            };
                        }
                    });
                }
            }
        });
}

fn show_blending_opacity_tab(
    ctrl: &mut EditorController,
    after: &mut SceneElement,
    local_t: f64,
    pal: Palette,
    ui: &mut egui::Ui,
    edit_label: &mut Option<&'static str>,
    jump_req: &mut Option<(AnimProp, bool)>,
) {
    // Opacity slider + right-aligned tabular percentage pill
    let mut op = after.transform.opacity.evaluate(local_t);
    let op_keyed = has_kf_at(&after.transform.opacity, local_t);
    if keyable_header(ui, "Opacity", op_keyed, AnimProp::Opacity, ctrl, pal, jump_req) {
        toggle_kf(&mut after.transform.opacity, op, local_t);
        ctrl.active_prop = AnimProp::Opacity;
        *edit_label = Some("Toggle Opacity Keyframe");
    }

    let mut pct = op * 100.0;
    ui.horizontal(|ui| {
        let sl_w = (ui.available_width() - 62.0).max(100.0);
        ui.spacing_mut().slider_width = sl_w;
        if ui
            .add(egui::Slider::new(&mut pct, 0.0..=100.0).show_value(false))
            .changed()
        {
            op = pct / 100.0;
            set_val(&mut after.transform.opacity, op, local_t);
            ctrl.active_prop = AnimProp::Opacity;
            *edit_label = Some("Edit Opacity");
        }
        egui::Frame::new()
            .fill(pal.bg_input)
            .stroke(Stroke::new(1.0, pal.border))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(8, 3))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!("{pct:.0}%"))
                        .monospace()
                        .strong()
                        .color(pal.accent_text),
                );
            });
    });

    ui.add_space(12.0);
    ui.separator();
    ui.horizontal(|ui| {
        ui.strong("Blending Mode");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            egui::Frame::new()
                .fill(pal.accent_soft)
                .stroke(Stroke::new(1.0, pal.accent))
                .corner_radius(999.0)
                .inner_margin(egui::Margin::symmetric(8, 2))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(after.blending_mode.display_name())
                            .size(11.0)
                            .color(pal.accent_text),
                    );
                });
        });
    });
    ui.add_space(6.0);

    let groups: [(&str, &[BlendingMode]); 6] = [
        (
            "Normal / Mask",
            &[
                BlendingMode::Normal,
                BlendingMode::Mask,
                BlendingMode::ClippingMask,
                BlendingMode::Exclude,
            ],
        ),
        (
            "Darken",
            &[
                BlendingMode::Darken,
                BlendingMode::Multiply,
                BlendingMode::ColorBurn,
                BlendingMode::LinearBurn,
                BlendingMode::DarkerColor,
            ],
        ),
        (
            "Lighten",
            &[
                BlendingMode::Lighten,
                BlendingMode::Screen,
                BlendingMode::ColorDodge,
                BlendingMode::LinearDodge,
                BlendingMode::LighterColor,
            ],
        ),
        (
            "Contrast",
            &[
                BlendingMode::Overlay,
                BlendingMode::SoftLight,
                BlendingMode::HardLight,
                BlendingMode::SoftOverlay,
                BlendingMode::VividLight,
                BlendingMode::LinearLight,
                BlendingMode::PinLight,
            ],
        ),
        (
            "Difference",
            &[
                BlendingMode::Diff,
                BlendingMode::Exclusion,
                BlendingMode::Subtract,
                BlendingMode::Divide,
            ],
        ),
        (
            "Color",
            &[
                BlendingMode::Hue,
                BlendingMode::Saturation,
                BlendingMode::Color,
                BlendingMode::Luminance,
            ],
        ),
    ];

    for (cat_name, modes) in groups {
        let has_active = modes.contains(&after.blending_mode);
        let header_text = if has_active {
            RichText::new(cat_name).strong().color(pal.accent_text)
        } else {
            RichText::new(cat_name).strong().color(pal.text_primary)
        };
        egui::CollapsingHeader::new(header_text)
            .default_open(has_active || cat_name == "Normal / Mask")
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                for &mode in modes {
                    let active = after.blending_mode == mode;
                    let row_w = ui.available_width();
                    let (rect, resp) = ui.allocate_exact_size(EguiVec2::new(row_w, 26.0), Sense::click());
                    let fill = if active {
                        pal.accent_soft
                    } else if resp.hovered() {
                        pal.bg_hover
                    } else {
                        pal.bg_input
                    };
                    let stroke = if active {
                        Stroke::new(1.0, pal.accent)
                    } else {
                        Stroke::new(0.75, pal.border)
                    };
                    let p = ui.painter();
                    p.rect_filled(rect, 6.0, fill);
                    p.rect_stroke(rect, 6.0, stroke, egui::StrokeKind::Inside);
                    p.text(
                        Pos2::new(rect.left() + 10.0, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        mode.display_name(),
                        egui::FontId::proportional(12.5),
                        if active { pal.accent_text } else { pal.text_primary },
                    );
                    if active {
                        p.text(
                            Pos2::new(rect.right() - 12.0, rect.center().y),
                            egui::Align2::CENTER_CENTER,
                            code::CHECK.to_string(),
                            egui::FontId::new(13.5, icons::lucide_family()),
                            pal.accent_text,
                        );
                    }
                    if resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        after.blending_mode = mode;
                        *edit_label = Some("Change Blend Mode");
                    }
                }
            });
    }
}

/// Floating Graph / Easing Curve Editor window synced to the active keyframe segment.
pub fn show_graph_editor_window(ctrl: &mut EditorController, ctx: &egui::Context) {
    if !ctrl.graph_editor_open {
        return;
    }
    let Some(sel_id) = ctrl.primary_selection() else {
        return;
    };
    let Some(before) = ctrl.scene.element(sel_id).cloned() else {
        return;
    };
    let mut after = before.clone();
    let local_t = after.local_time_ms(ctrl.playhead_ms);
    let mut open = ctrl.graph_editor_open;
    let mut edit_label: Option<&'static str> = None;

    let pal = Palette::for_theme(ctrl.config.theme);
    egui::Window::new("Easing Curve Editor")
        .open(&mut open)
        .resizable(false)
        .default_width(356.0)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Property");
                egui::ComboBox::from_id_salt("graph_win_prop")
                    .selected_text(ctrl.active_prop.label())
                    .show_ui(ui, |ui| {
                        for prop in AnimProp::ALL {
                            ui.selectable_value(&mut ctrl.active_prop, prop, prop.label());
                        }
                    });
            });

            let kf_idx = ctrl
                .selected_keyframe
                .filter(|sk| sk.element_id == after.id && sk.prop == ctrl.active_prop)
                .map(|sk| sk.index)
                .unwrap_or_else(|| active_segment_index(&after, ctrl.active_prop, local_t));

            if let Some(easing_slot) = get_easing_mut(&mut after, ctrl.active_prop, kf_idx) {
                ui.label(
                    RichText::new(format!("Segment KF #{}", kf_idx + 1))
                        .small()
                        .color(pal.text_muted),
                );
                let mut paste_all = false;
                if show_graph_editor(ui, easing_slot, &mut ctrl.easing_clipboard, &mut paste_all, pal)
                {
                    edit_label = Some("Edit Easing Curve");
                }
                if paste_all {
                    if let Some(copied) = ctrl
                        .easing_clipboard
                        .clone()
                        .or_else(|| Some(easing_slot.clone()))
                    {
                        paste_easing_all(&mut after, ctrl.active_prop, copied);
                        edit_label = Some("Paste Curve to All");
                    }
                }
            } else {
                ui.add_space(8.0);
                ui.label("Add at least 1 keyframe on this property to shape its easing curve.");
            }
        });

    ctrl.graph_editor_open = open;
    if let Some(lbl) = edit_label {
        ctrl.commit_element_edit(lbl, before, after);
    }
}

/// Compact tabular-mono draggable value pill (`X`, `Y`, `Z`, `W`, `H`, `°`).
fn mono_value_pill(
    ui: &mut egui::Ui,
    prefix: &str,
    val: &mut f32,
    speed: f32,
    suffix: &str,
    width: f32,
    pal: Palette,
) -> bool {
    let mut changed = false;
    egui::Frame::new()
        .fill(pal.bg_input)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(6, 4))
        .show(ui, |ui| {
            let inner_w = (width - 12.0).max(28.0);
            ui.set_min_width(inner_w);
            ui.set_max_width(inner_w);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let lbl_resp = ui.label(
                    RichText::new(prefix)
                        .monospace()
                        .small()
                        .color(pal.accent_text),
                );
                let dv_w = (inner_w - lbl_resp.rect.width() - 4.0).max(22.0);
                let dv = egui::DragValue::new(val)
                    .speed(speed)
                    .suffix(suffix)
                    .max_decimals(1);
                if ui.add_sized(EguiVec2::new(dv_w, 18.0), dv).changed() {
                    changed = true;
                }
            });
        });
    changed
}

/// Horizontal striped scrubber ruler with emerald center indicator line.
/// Returns pixel drag delta when dragged left/right.
fn striped_scrubber_ruler(
    ui: &mut egui::Ui,
    _salt: &str,
    value: f32,
    label: &str,
    width: f32,
    height: f32,
    pal: Palette,
) -> f32 {
    let (rect, resp) = ui.allocate_exact_size(EguiVec2::new(width, height), Sense::drag());
    let p = ui.painter_at(rect);

    p.rect_filled(rect, 8.0, pal.bg_input);
    p.rect_stroke(
        rect,
        8.0,
        Stroke::new(
            if resp.dragged() { 1.5 } else { 1.0 },
            if resp.dragged() { pal.accent } else { pal.border },
        ),
        egui::StrokeKind::Inside,
    );

    // Scrolling striped tick marks keyed by current value
    let spacing = 10.0_f32;
    let offset = (value * 1.4).rem_euclid(spacing);
    let mut x = rect.left() + offset;
    let mut tick_idx = 0_i32;
    while x < rect.right() {
        let major = tick_idx % 5 == 0;
        let th = if major { height * 0.42 } else { height * 0.24 };
        let col = if major {
            pal.text_secondary
        } else {
            pal.border_strong
        };
        p.line_segment(
            [
                Pos2::new(x, rect.bottom() - 4.0 - th),
                Pos2::new(x, rect.bottom() - 4.0),
            ],
            Stroke::new(if major { 1.4 } else { 1.0 }, col),
        );
        x += spacing;
        tick_idx += 1;
    }

    // Sharp emerald center needle
    let cx = rect.center().x;
    p.line_segment(
        [Pos2::new(cx, rect.top() + 2.0), Pos2::new(cx, rect.bottom() - 2.0)],
        Stroke::new(2.0, pal.accent),
    );
    p.text(
        Pos2::new(rect.left() + 8.0, rect.top() + 6.0),
        egui::Align2::LEFT_TOP,
        label,
        egui::FontId::monospace(11.0),
        pal.accent_text,
    );

    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    if resp.dragged() {
        resp.drag_delta().x
    } else {
        0.0
    }
}

fn keyable_header(
    ui: &mut egui::Ui,
    title: &str,
    is_keyed: bool,
    prop: AnimProp,
    ctrl: &mut EditorController,
    pal: Palette,
    jump_req: &mut Option<(AnimProp, bool)>,
) -> bool {
    let mut toggle_clicked = false;
    ui.horizontal(|ui| {
        ui.strong(title);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if ui
                .add(
                    egui::Button::new(icons::glyph_colored(
                        code::SPLINE,
                        12.0,
                        if ctrl.graph_editor_open && ctrl.active_prop == prop {
                            pal.accent_text
                        } else {
                            pal.text_muted
                        },
                    ))
                    .min_size(EguiVec2::new(22.0, 20.0))
                    .corner_radius(4.0),
                )
                .on_hover_text("Open Graph / Easing Curve Editor")
                .clicked()
            {
                ctrl.active_prop = prop;
                ctrl.graph_editor_open = true;
            }
            if ui
                .add(
                    egui::Button::new(icons::glyph(code::CHEVRON_RIGHT, 11.5))
                        .min_size(EguiVec2::new(20.0, 20.0))
                        .corner_radius(4.0),
                )
                .on_hover_text("Next keyframe")
                .clicked()
            {
                *jump_req = Some((prop, true));
            }
            let kf_icon = if is_keyed {
                code::DIAMOND_MINUS
            } else {
                code::DIAMOND_PLUS
            };
            let kf_btn = egui::Button::new(icons::glyph_colored(
                kf_icon,
                12.5,
                if is_keyed {
                    pal.on_accent
                } else {
                    pal.keyframe_idle
                },
            ))
            .fill(if is_keyed {
                pal.keyframe_selected
            } else {
                pal.bg_input
            })
            .min_size(EguiVec2::new(24.0, 20.0))
            .corner_radius(4.0);
            if ui
                .add(kf_btn)
                .on_hover_text(if is_keyed {
                    "Remove keyframe at playhead"
                } else {
                    "Add keyframe at playhead"
                })
                .clicked()
            {
                toggle_clicked = true;
            }
            if ui
                .add(
                    egui::Button::new(icons::glyph(code::CHEVRON_LEFT, 11.5))
                        .min_size(EguiVec2::new(20.0, 20.0))
                        .corner_radius(4.0),
                )
                .on_hover_text("Previous keyframe")
                .clicked()
            {
                *jump_req = Some((prop, false));
            }
        });
    });
    toggle_clicked
}

fn interactive_xy_pad(
    ui: &mut egui::Ui,
    readout: &str,
    width: f32,
    height: f32,
    pal: Palette,
    sensitivity: f32,
) -> EguiVec2 {
    let (rect, resp) = ui.allocate_exact_size(EguiVec2::new(width, height), Sense::drag());
    let p = ui.painter_at(rect);

    p.rect_filled(rect, 8.0, pal.bg_input);
    p.rect_stroke(
        rect,
        8.0,
        Stroke::new(
            if resp.dragged() { 1.5 } else { 1.0 },
            if resp.dragged() { pal.accent } else { pal.border },
        ),
        egui::StrokeKind::Inside,
    );

    let c = rect.center();
    p.line_segment(
        [Pos2::new(rect.left() + 12.0, c.y), Pos2::new(rect.right() - 12.0, c.y)],
        Stroke::new(1.0, pal.border),
    );
    p.line_segment(
        [Pos2::new(c.x, rect.top() + 12.0), Pos2::new(c.x, rect.bottom() - 12.0)],
        Stroke::new(1.0, pal.border),
    );

    let puck_pos = if resp.dragged() {
        resp.interact_pointer_pos()
            .map(|pt| {
                Pos2::new(
                    pt.x.clamp(rect.left() + 10.0, rect.right() - 10.0),
                    pt.y.clamp(rect.top() + 10.0, rect.bottom() - 10.0),
                )
            })
            .unwrap_or(c)
    } else {
        c
    };
    if resp.dragged() {
        p.line_segment([c, puck_pos], Stroke::new(1.5, pal.accent));
    }
    p.circle_filled(puck_pos, 7.5, pal.accent);
    p.circle_stroke(puck_pos, 7.5, Stroke::new(1.5, pal.on_accent));

    p.text(
        Pos2::new(rect.left() + 8.0, rect.top() + 7.0),
        egui::Align2::LEFT_TOP,
        readout,
        egui::FontId::monospace(11.0),
        pal.accent_text,
    );
    p.text(
        Pos2::new(rect.right() - 8.0, rect.bottom() - 6.0),
        egui::Align2::RIGHT_BOTTOM,
        "Drag pad",
        egui::FontId::proportional(11.0),
        pal.text_muted,
    );

    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Move);
    }
    if resp.dragged() {
        let d = resp.drag_delta();
        EguiVec2::new(d.x * sensitivity, d.y * sensitivity)
    } else {
        EguiVec2::ZERO
    }
}

fn interactive_angle_dial(
    ui: &mut egui::Ui,
    angle_deg: f32,
    width: f32,
    height: f32,
    pal: Palette,
) -> Option<f32> {
    let (rect, resp) = ui.allocate_exact_size(EguiVec2::new(width, height), Sense::click_and_drag());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 8.0, pal.bg_input);
    p.rect_stroke(
        rect,
        8.0,
        Stroke::new(
            if resp.dragged() { 1.5 } else { 1.0 },
            if resp.dragged() { pal.accent } else { pal.border },
        ),
        egui::StrokeKind::Inside,
    );

    let center = rect.center();
    let r = (width.min(height) * 0.36).clamp(38.0, 56.0);
    p.circle_stroke(center, r, Stroke::new(2.0, pal.border_strong));

    // 12 radial tick marks around dial
    for i in 0..12 {
        let a = (i as f32 / 12.0) * std::f32::consts::TAU;
        let inner = r - if i % 3 == 0 { 7.0 } else { 4.0 };
        p.line_segment(
            [
                Pos2::new(center.x + a.cos() * inner, center.y + a.sin() * inner),
                Pos2::new(center.x + a.cos() * r, center.y + a.sin() * r),
            ],
            Stroke::new(1.0, pal.border_strong),
        );
    }

    let rad = (angle_deg - 90.0).to_radians();
    let inner_r = r * 0.58;
    let tick_start = Pos2::new(center.x + rad.cos() * inner_r, center.y + rad.sin() * inner_r);
    let knob = Pos2::new(center.x + rad.cos() * r, center.y + rad.sin() * r);
    // Faint inner guide ring keeping center degree readout completely unobstructed
    p.circle_stroke(center, inner_r, Stroke::new(0.75, pal.border));
    // Short radial indicator from inner edge to outer knob (never crosses center text)
    p.line_segment([tick_start, knob], Stroke::new(2.2, pal.accent));
    p.circle_filled(knob, 7.0, pal.accent);
    p.circle_stroke(knob, 7.0, Stroke::new(1.5, pal.on_accent));

    // Large centered tabular degree readout
    p.text(
        center,
        egui::Align2::CENTER_CENTER,
        format!("{angle_deg:.0}°"),
        egui::FontId::monospace(20.0),
        pal.text_primary,
    );

    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.dragged() || resp.clicked() {
        if let Some(pt) = resp.interact_pointer_pos() {
            let d = pt - center;
            if d.length() > 4.0 {
                return Some(d.y.atan2(d.x).to_degrees() + 90.0);
            }
        }
    }
    None
}

fn has_kf_at<T: dm_core::Lerp + PartialEq>(k: &Keyable<T>, local_t: f64) -> bool {
    k.keyframes
        .iter()
        .any(|kf| (kf.time_ms - local_t).abs() <= 15.0)
}

fn toggle_kf<T: dm_core::Lerp + PartialEq>(k: &mut Keyable<T>, current_val: T, local_t: f64) {
    if let Some(pos) = k
        .keyframes
        .iter()
        .position(|kf| (kf.time_ms - local_t).abs() <= 15.0)
    {
        let _ = k.remove_keyframe_at(pos);
    } else {
        let _ = k.set_keyframe(Keyframe::new(current_val, local_t), 15.0);
    }
}

fn set_val<T: dm_core::Lerp + PartialEq>(k: &mut Keyable<T>, val: T, local_t: f64) {
    if k.is_animated() {
        let _ = k.set_keyframe(Keyframe::new(val, local_t), 15.0);
    } else {
        k.value = val;
    }
}

fn active_segment_index(el: &SceneElement, prop: AnimProp, local_t: f64) -> usize {
    let kfs: Vec<f64> = match prop {
        AnimProp::Location => el.transform.location.keyframes.iter().map(|k| k.time_ms).collect(),
        AnimProp::Pivot => el.transform.pivot.keyframes.iter().map(|k| k.time_ms).collect(),
        AnimProp::Scale => el.transform.scale.keyframes.iter().map(|k| k.time_ms).collect(),
        AnimProp::Rotation => el.transform.rotation.keyframes.iter().map(|k| k.time_ms).collect(),
        AnimProp::Opacity => el.transform.opacity.keyframes.iter().map(|k| k.time_ms).collect(),
        AnimProp::Skew => el.transform.skew.keyframes.iter().map(|k| k.time_ms).collect(),
        AnimProp::TextSize => el
            .text
            .as_ref()
            .map(|t| t.size.keyframes.iter().map(|k| k.time_ms).collect())
            .unwrap_or_default(),
        AnimProp::TextLineHeight => el
            .text
            .as_ref()
            .map(|t| t.line_height.keyframes.iter().map(|k| k.time_ms).collect())
            .unwrap_or_default(),
        AnimProp::TextTracking => el
            .text
            .as_ref()
            .map(|t| t.tracking.keyframes.iter().map(|k| k.time_ms).collect())
            .unwrap_or_default(),
    };
    kfs.iter().rposition(|&t| t <= local_t + 1.0).unwrap_or(0)
}

fn get_easing_mut(el: &mut SceneElement, prop: AnimProp, idx: usize) -> Option<&mut Easing> {
    match prop {
        AnimProp::Location => el.transform.location.keyframes.get_mut(idx).map(|kf| &mut kf.easing),
        AnimProp::Pivot => el.transform.pivot.keyframes.get_mut(idx).map(|kf| &mut kf.easing),
        AnimProp::Scale => el.transform.scale.keyframes.get_mut(idx).map(|kf| &mut kf.easing),
        AnimProp::Rotation => el.transform.rotation.keyframes.get_mut(idx).map(|kf| &mut kf.easing),
        AnimProp::Opacity => el.transform.opacity.keyframes.get_mut(idx).map(|kf| &mut kf.easing),
        AnimProp::Skew => el.transform.skew.keyframes.get_mut(idx).map(|kf| &mut kf.easing),
        AnimProp::TextSize => el
            .text
            .as_mut()
            .and_then(|t| t.size.keyframes.get_mut(idx).map(|kf| &mut kf.easing)),
        AnimProp::TextLineHeight => el
            .text
            .as_mut()
            .and_then(|t| t.line_height.keyframes.get_mut(idx).map(|kf| &mut kf.easing)),
        AnimProp::TextTracking => el
            .text
            .as_mut()
            .and_then(|t| t.tracking.keyframes.get_mut(idx).map(|kf| &mut kf.easing)),
    }
}

fn paste_easing_all(el: &mut SceneElement, prop: AnimProp, easing: Easing) {
    match prop {
        AnimProp::Location => el.transform.location.paste_easing_to_all(easing),
        AnimProp::Pivot => el.transform.pivot.paste_easing_to_all(easing),
        AnimProp::Scale => el.transform.scale.paste_easing_to_all(easing),
        AnimProp::Rotation => el.transform.rotation.paste_easing_to_all(easing),
        AnimProp::Opacity => el.transform.opacity.paste_easing_to_all(easing),
        AnimProp::Skew => el.transform.skew.paste_easing_to_all(easing),
        AnimProp::TextSize => {
            if let Some(t) = el.text.as_mut() {
                t.size.paste_easing_to_all(easing);
            }
        }
        AnimProp::TextLineHeight => {
            if let Some(t) = el.text.as_mut() {
                t.line_height.paste_easing_to_all(easing);
            }
        }
        AnimProp::TextTracking => {
            if let Some(t) = el.text.as_mut() {
                t.tracking.paste_easing_to_all(easing);
            }
        }
    }
}

fn live_shape_params(kind: LiveShapeKind) -> &'static [(&'static str, &'static str, f32, f32, f32)] {
    match kind {
        LiveShapeKind::RoundRect => &[("radius", "Corner Radius", 0.0, 100.0, 28.0)],
        LiveShapeKind::Quad => &[("skew", "Skew", -0.45, 0.45, 0.22)],
        LiveShapeKind::Poly => &[("sides", "Sides", 3.0, 32.0, 6.0)],
        LiveShapeKind::Star => &[
            ("points", "Points", 3.0, 24.0, 5.0),
            ("inner_radius", "Inner Radius", 0.1, 0.95, 0.45),
        ],
        LiveShapeKind::Arc => &[
            ("start_angle", "Start Angle", -360.0, 360.0, 0.0),
            ("sweep_angle", "Sweep Angle", 10.0, 355.0, 220.0),
            ("thickness", "Thickness", 2.0, 90.0, 28.0),
        ],
        LiveShapeKind::Pie => &[
            ("start_angle", "Start Angle", -360.0, 360.0, -90.0),
            ("sweep_angle", "Sweep Angle", 10.0, 359.0, 270.0),
        ],
        LiveShapeKind::Arrow => &[
            ("shaft_height", "Shaft Height", 0.1, 0.85, 0.34),
            ("head_len", "Head Length", 0.15, 0.85, 0.42),
        ],
        LiveShapeKind::Line => &[("thickness", "Thickness", 1.0, 80.0, 6.0)],
        LiveShapeKind::WideLine => &[("thickness", "Thickness", 4.0, 160.0, 28.0)],
        LiveShapeKind::Plus => &[("arm_width", "Arm Width", 0.1, 0.85, 0.34)],
        LiveShapeKind::Moon => &[("phase", "Phase", -0.8, 0.85, 0.45)],
        LiveShapeKind::Multifoil => &[
            ("lobes", "Lobes", 3.0, 20.0, 8.0),
            ("depth", "Depth", 0.05, 0.5, 0.2),
        ],
        LiveShapeKind::Stamp => &[
            ("teeth", "Teeth", 4.0, 40.0, 12.0),
            ("depth", "Depth", 0.5, 0.98, 0.86),
        ],
        LiveShapeKind::CalloutRoundRect => &[
            ("radius", "Corner Radius", 0.0, 45.0, 20.0),
            ("tail_offset", "Tail Offset", -0.65, 0.65, -0.25),
        ],
        _ => &[],
    }
}
