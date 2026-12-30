use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

use dm_core::{
    EffectCategory, EffectParamValue, EffectPreset, EffectRef, ParamControl, SceneElement,
};
use dm_storage::{save_effect_preset, EffectRegistry};
use egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2};

use crate::color_picker::show_color_picker;
use crate::icons::{self, code};
use crate::state::EditorController;
use crate::theme::{radius, Palette};

/// Clean Inspector `Effects` tab: primary `+ Add Effect` button, applied effect stack, and presets.
/// The full Effect Browser opens in a centered floating modal via [`show_effect_browser_modal`].
pub fn show_effects_tab(
    ctrl: &mut EditorController,
    after: &mut SceneElement,
    local_t: f64,
    ui: &mut egui::Ui,
) -> Option<&'static str> {
    let pal = Palette::for_theme(ctrl.config.theme);
    let mut edit_label: Option<&'static str> = None;

    // 1. Primary "+ Add Effect" button opening the centered modal browser
    let total_fx = ctrl.effect_registry.len();
    ui.horizontal(|ui| {
        let btn_w = (ui.available_width() - 56.0).max(120.0);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(btn_w, 30.0), Sense::click());
        let fill = if resp.hovered() {
            pal.accent_fill.gamma_multiply(1.12)
        } else {
            pal.accent_fill
        };
        let p = ui.painter_at(rect);
        p.rect_filled(rect, radius::CONTROL, fill);
        if resp.has_focus() {
            p.rect_stroke(
                rect.expand(1.5),
                radius::CONTROL + 1,
                Stroke::new(1.5, pal.accent),
                egui::StrokeKind::Outside,
            );
        }
        let icon_w = 14.0;
        let gap = 6.0;
        let galley = p.layout_no_wrap(
            "Add Effect".to_string(),
            FontId::proportional(12.5),
            Color32::WHITE,
        );
        let total_w = icon_w + gap + galley.size().x;
        let start_x = rect.center().x - total_w * 0.5;
        p.text(
            Pos2::new(start_x + icon_w * 0.5, rect.center().y),
            Align2::CENTER_CENTER,
            code::PLUS.to_string(),
            FontId::new(13.5, icons::lucide_family()),
            Color32::WHITE,
        );
        p.galley(
            Pos2::new(start_x + icon_w + gap, rect.center().y - galley.size().y * 0.5),
            galley,
            Color32::WHITE,
        );
        if resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Open Effect Browser modal")
            .clicked()
        {
            ctrl.effect_browser_open = true;
            ctrl.effect_browser_just_opened = true;
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{total_fx} fx"))
                    .small()
                    .color(pal.text_muted),
            );
        });
    });

    ui.add_space(10.0);

    // 2. Applied Effects Stack
    ui.horizontal(|ui| {
        ui.label(icons::glyph_colored(code::SPARKLES, 13.5, pal.accent_text));
        ui.strong(format!("Applied Effects ({})", after.effects.len()));
    });
    ui.add_space(4.0);

    if after.effects.is_empty() {
        egui::Frame::new()
            .fill(pal.bg_input)
            .stroke(Stroke::new(1.0, pal.border))
            .corner_radius(radius::CARD)
            .inner_margin(12.0)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("No effects on this layer.")
                            .small()
                            .color(pal.text_muted),
                    );
                    ui.label(
                        RichText::new("Click Add Effect to browse categories.")
                            .small()
                            .color(pal.text_muted),
                    );
                });
            });
    }

    let mut remove_idx = None;
    let mut reset_idx = None;
    let mut swap_op: Option<(usize, usize)> = None;
    let fx_count = after.effects.len();

    for i in 0..fx_count {
        let fx_id = after.effects[i].effect_id.clone();
        let fx_inst_id = after.effects[i].instance_id;
        let is_fx_focused = ctrl.selected_effect_instance == Some(fx_inst_id);
        let display_name = ctrl
            .effect_registry
            .get(&fx_id)
            .map(|e| e.schema.name.clone())
            .unwrap_or_else(|| fx_id.clone());

        let frame_stroke = if is_fx_focused {
            Stroke::new(1.4, pal.accent)
        } else {
            Stroke::new(1.0, pal.border)
        };
        let card_resp = egui::Frame::new()
            .fill(pal.bg_input)
            .stroke(frame_stroke)
            .corner_radius(radius::CARD)
            .inner_margin(8.0)
            .show(ui, |ui| {
                let header_resp = ui.horizontal(|ui| {
                    if ui.checkbox(&mut after.effects[i].enabled, "").changed() {
                        edit_label = Some("Toggle Effect");
                    }
                    let title_resp = ui.add(
                        egui::Label::new(
                            RichText::new(&display_name)
                                .strong()
                                .color(if is_fx_focused { pal.accent_text } else { pal.text_primary }),
                        )
                        .sense(Sense::click())
                        .truncate(),
                    );
                    if title_resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Focus effect keyframes on timeline")
                        .clicked()
                    {
                        ctrl.selected_effect_instance = Some(fx_inst_id);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if ui
                            .add(egui::Button::new(icons::glyph(code::CLOSE, 12.0)).frame(false))
                            .on_hover_text("Remove effect")
                            .clicked()
                        {
                            remove_idx = Some(i);
                        }
                        if ui
                            .add(
                                egui::Button::new(icons::glyph(code::ROTATE_CCW, 11.5))
                                    .frame(false),
                            )
                            .on_hover_text("Reset parameters to default")
                            .clicked()
                        {
                            reset_idx = Some(i);
                        }
                        if i + 1 < fx_count
                            && ui
                                .add(
                                    egui::Button::new(icons::glyph(code::ARROW_DOWN, 11.5))
                                        .frame(false),
                                )
                                .on_hover_text("Move down")
                                .clicked()
                        {
                            swap_op = Some((i, i + 1));
                        }
                        if i > 0
                            && ui
                                .add(
                                    egui::Button::new(icons::glyph(code::ARROW_UP, 11.5))
                                        .frame(false),
                                )
                                .on_hover_text("Move up")
                                .clicked()
                        {
                            swap_op = Some((i, i - 1));
                        }
                    });
                });
                let _ = header_resp;

                if let Some(loaded) = ctrl.effect_registry.get(&fx_id) {
                    for param in &loaded.schema.params {
                        let entry = after.effects[i]
                            .params
                            .entry(param.id.clone())
                            .or_insert_with(|| param.default_value.clone());

                        match (&param.control, entry) {
                            (
                                ParamControl::Slider { min, max, step, .. },
                                EffectParamValue::Float(k),
                            ) => {
                                let mut v = k.evaluate(local_t);
                                let mut sl = egui::Slider::new(&mut v, *min..=*max).text(&param.label);
                                if *step > 0.0 {
                                    sl = sl.step_by(f64::from(*step));
                                }
                                if ui.add(sl).changed() {
                                    k.value = v;
                                    edit_label = Some("Edit Effect Param");
                                }
                            }
                            (
                                ParamControl::Spinner { min, max, step },
                                EffectParamValue::Float(k),
                            ) => {
                                let mut v = k.evaluate(local_t);
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut v)
                                            .range(*min..=*max)
                                            .speed(*step)
                                            .prefix(format!("{}: ", param.label)),
                                    )
                                    .changed()
                                {
                                    k.value = v;
                                    edit_label = Some("Edit Effect Param");
                                }
                            }
                            (ParamControl::Switch, EffectParamValue::Bool(b)) => {
                                if ui.checkbox(b, &param.label).changed() {
                                    edit_label = Some("Edit Effect Param");
                                }
                            }
                            (
                                ParamControl::Color | ParamControl::HueDisc,
                                EffectParamValue::Color(k),
                            ) => {
                                ui.collapsing(&param.label, |ui| {
                                    let mut c = k.evaluate(local_t);
                                    if show_color_picker(ui, &format!("fx_{i}_{}", param.id), &mut c)
                                    {
                                        k.value = c;
                                        edit_label = Some("Edit Effect Color");
                                    }
                                });
                            }
                            (ParamControl::Selector { choices, .. }, EffectParamValue::Int(sel)) => {
                                let cur = choices
                                    .iter()
                                    .find(|(v, _)| v == sel)
                                    .map(|(_, l)| l.as_str())
                                    .unwrap_or("Select");
                                egui::ComboBox::from_id_salt(("fx_sel", i, &param.id))
                                    .width(ui.available_width())
                                    .truncate()
                                    .selected_text(cur)
                                    .show_ui(ui, |ui| {
                                        for (val, lbl) in choices {
                                            if ui.selectable_value(sel, *val, lbl).clicked() {
                                                edit_label = Some("Edit Effect Param");
                                            }
                                        }
                                    });
                            }
                            (ParamControl::Point { .. }, EffectParamValue::Vec2(k)) => {
                                ui.horizontal(|ui| {
                                    ui.label(&param.label);
                                    if ui
                                        .add(
                                            egui::DragValue::new(&mut k.value.x)
                                                .speed(0.01)
                                                .prefix("X "),
                                        )
                                        .changed()
                                        || ui
                                            .add(
                                                egui::DragValue::new(&mut k.value.y)
                                                    .speed(0.01)
                                                    .prefix("Y "),
                                            )
                                            .changed()
                                    {
                                        edit_label = Some("Edit Effect Point");
                                    }
                                });
                            }
                            (ParamControl::Section, _) => {
                                ui.separator();
                                ui.strong(&param.label);
                            }
                            (ParamControl::Tip, _) => {
                                ui.label(RichText::new(&param.label).small().color(pal.text_muted));
                            }
                            _ => {}
                        }
                    }
                }
            });
        if card_resp.response.interact(Sense::click()).clicked() {
            ctrl.selected_effect_instance = Some(fx_inst_id);
        }
        ui.add_space(4.0);
    }

    if let Some(idx) = reset_idx {
        let fx_id = after.effects[idx].effect_id.clone();
        if let Some(loaded) = ctrl.effect_registry.get(&fx_id) {
            let mut defaults = BTreeMap::new();
            for p in &loaded.schema.params {
                defaults.insert(p.id.clone(), p.default_value.clone());
            }
            after.effects[idx].params = defaults;
            edit_label = Some("Reset Effect Params");
        }
    }
    if let Some(idx) = remove_idx {
        let removed_inst = after.effects.remove(idx).instance_id;
        if ctrl.selected_effect_instance == Some(removed_inst) {
            ctrl.selected_effect_instance = after.effects.first().map(|f| f.instance_id);
        }
        edit_label = Some("Remove Effect");
    }
    if let Some((a, b)) = swap_op {
        after.effects.swap(a, b);
        edit_label = Some("Reorder Effect");
    }

    // 3. Effect Presets
    ui.add_space(6.0);
    ui.separator();
    ui.strong("Presets");
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut ctrl.preset_name_draft)
                .hint_text("Preset name...")
                .desired_width((ui.available_width() - 62.0).max(100.0)),
        );
        if ui
            .add_enabled(!after.effects.is_empty(), egui::Button::new("Save"))
            .clicked()
        {
            let name = ctrl.preset_name_draft.trim().to_string();
            let final_name = if name.is_empty() {
                "Effect Preset".to_string()
            } else {
                name
            };
            let id = uuid::Uuid::new_v4().simple().to_string();
            let preset = EffectPreset {
                id: id.clone(),
                name: final_name.clone(),
                effects: after.effects.clone(),
            };
            let path = ctrl.presets_dir.join(format!("{id}.json"));
            match save_effect_preset(&path, &preset) {
                Ok(()) => {
                    ctrl.saved_presets.push(preset);
                    ctrl.preset_name_draft.clear();
                    ctrl.status_message = format!("Saved preset '{final_name}'");
                }
                Err(e) => ctrl.status_message = format!("Preset save error: {e}"),
            }
        }
    });

    if !ctrl.saved_presets.is_empty() {
        let mut apply_preset = None;
        ui.horizontal_wrapped(|ui| {
            for (i, p) in ctrl.saved_presets.iter().enumerate() {
                if ui.small_button(&p.name).clicked() {
                    apply_preset = Some(i);
                }
            }
        });
        if let Some(idx) = apply_preset {
            after.effects = ctrl.saved_presets[idx].effects.clone();
            edit_label = Some("Apply Effect Preset");
        }
    }

    edit_label
}

/// Centered, spacious 2-column floating modal for browsing all 72 original effects.
/// - Header: auto-focused search bar, live result count, close `×` button.
/// - Left sidebar (~186px): vertical category list with Lucide icon & count badges.
/// - Right grid (3-4 cards/row): distinct procedural preview thumbnails, full 2-line titles,
///   favorite star toggle, click to apply & close (or `Shift+Click` to stack multiple).
pub fn show_effect_browser_modal(ctrl: &mut EditorController, ctx: &egui::Context) {
    if !ctrl.effect_browser_open {
        return;
    }

    let pal = Palette::for_theme(ctrl.config.theme);
    let screen = ctx.content_rect();
    let modal_w = (screen.width() - 64.0).clamp(620.0, 840.0);
    let modal_h = (screen.height() - 64.0).clamp(440.0, 580.0);
    let just_opened = std::mem::take(&mut ctrl.effect_browser_just_opened);

    // Subtle modal scrim backdrop; clicking outside closes modal
    egui::Area::new(egui::Id::unique("fx_browser_backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let resp = ui.allocate_response(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(screen, 0.0, Color32::from_rgba_unmultiplied(6, 9, 12, 168));
            if resp.clicked() && !just_opened {
                ctrl.effect_browser_open = false;
            }
        });

    let cats: [(&str, Option<EffectCategory>, bool, bool, char); 12] = [
        ("All", None, false, false, code::LAYERS),
        ("Favorites", None, true, false, code::STAR),
        ("Recent", None, false, true, code::ROTATE_CCW),
        ("Color", Some(EffectCategory::Color), false, false, code::PALETTE),
        ("Blur", Some(EffectCategory::Blur), false, false, code::DROPLET),
        ("Distort", Some(EffectCategory::Distort), false, false, code::SPLINE),
        ("Transform", Some(EffectCategory::Transform), false, false, code::MOVE),
        ("Stylize", Some(EffectCategory::Stylize), false, false, code::SPARKLES),
        ("Procedural", Some(EffectCategory::Procedural), false, false, code::SHAPES),
        ("Matte", Some(EffectCategory::Matte), false, false, code::BLEND),
        ("Repeat", Some(EffectCategory::Repeat), false, false, code::COPY),
        ("Other / Utility", Some(EffectCategory::Other), false, false, code::SLIDERS),
    ];

    let all_effects = ctrl.effect_registry.search("", None);
    let total_count = all_effects.len();

    let count_for = |cat: Option<EffectCategory>, is_fav: bool, is_rec: bool| -> usize {
        if is_fav {
            all_effects
                .iter()
                .filter(|e| ctrl.config.favorite_effects.iter().any(|f| f == &e.schema.id))
                .count()
        } else if is_rec {
            all_effects
                .iter()
                .filter(|e| ctrl.config.recent_effects.iter().any(|r| r == &e.schema.id))
                .count()
        } else if let Some(c) = cat {
            all_effects.iter().filter(|e| e.schema.category == c).count()
        } else {
            total_count
        }
    };

    let mut matches: Vec<_> = ctrl
        .effect_registry
        .search(&ctrl.effect_search, ctrl.effect_category)
        .into_iter()
        .filter(|e| {
            if ctrl.effect_only_favorites {
                ctrl.config.favorite_effects.iter().any(|f| f == &e.schema.id)
            } else if ctrl.effect_only_recent {
                ctrl.config.recent_effects.iter().any(|r| r == &e.schema.id)
            } else {
                true
            }
        })
        .map(|e| {
            (
                e.schema.id.clone(),
                e.schema.name.clone(),
                e.schema.description.clone(),
                e.schema.category,
            )
        })
        .collect();

    if ctrl.effect_only_recent {
        matches.sort_by_key(|(id, _, _, _)| {
            ctrl.config
                .recent_effects
                .iter()
                .position(|r| r == id)
                .unwrap_or(usize::MAX)
        });
    }

    let active_cat_label = cats
        .iter()
        .find(|&&(_, c, f, r, _)| {
            ctrl.effect_category == c
                && ctrl.effect_only_favorites == f
                && ctrl.effect_only_recent == r
        })
        .map(|&(lbl, _, _, _, _)| lbl)
        .unwrap_or("All");

    let has_selection = ctrl.primary_selection().is_some();
    let shift_held = ctx.input(|i| i.modifiers.shift);
    let mut fav_toggle_id: Option<String> = None;
    let mut add_id: Option<String> = None;
    let mut close_clicked = false;

    egui::Window::new("fx_browser_modal")
        .order(egui::Order::Foreground)
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .fixed_size(Vec2::new(modal_w, modal_h))
        .frame(
            egui::Frame::new()
                .fill(pal.bg_panel)
                .stroke(Stroke::new(1.0, pal.border_strong))
                .corner_radius(radius::MODAL)
                .inner_margin(0.0),
        )
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;

            // ─── 1. Modal Header Bar ─────────────────────────────────────────
            let header_h = 54.0;
            let (hdr_rect, _) =
                ui.allocate_exact_size(Vec2::new(modal_w, header_h), Sense::hover());
            let hp = ui.painter_at(hdr_rect);
            hp.rect_filled(
                hdr_rect,
                egui::CornerRadius {
                    nw: radius::MODAL,
                    ne: radius::MODAL,
                    sw: 0,
                    se: 0,
                },
                pal.bg_elevated,
            );
            hp.line_segment(
                [hdr_rect.left_bottom(), hdr_rect.right_bottom()],
                Stroke::new(1.0, pal.border),
            );

            let hdr_inner = hdr_rect.shrink2(Vec2::new(16.0, 11.0));
            ui.scope_builder(
                egui::UiBuilder::new().max_rect(hdr_inner).layout(
                    egui::Layout::left_to_right(egui::Align::Center),
                ),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    // Title cluster
                    ui.label(icons::glyph_colored(code::SPARKLES, 15.0, pal.accent_text));
                    ui.label(
                        RichText::new("Effect Browser")
                            .strong()
                            .size(14.5)
                            .color(pal.text_primary),
                    );

                    ui.add_space(6.0);

                    // Large auto-focused search input with icon + clear button
                    let search_w = (modal_w - 360.0).clamp(180.0, 380.0);
                    let search_h = 30.0;
                    let (s_rect, _) =
                        ui.allocate_exact_size(Vec2::new(search_w, search_h), Sense::hover());
                    let sp = ui.painter_at(s_rect);
                    sp.rect_filled(s_rect, radius::CONTROL, pal.bg_input);
                    let search_id = egui::Id::unique("fx_browser_search_input");
                    let is_focused = ctx.memory(|m| m.has_focus(search_id));
                    sp.rect_stroke(
                        s_rect,
                        radius::CONTROL,
                        Stroke::new(
                            if is_focused { 1.4 } else { 1.0 },
                            if is_focused {
                                pal.accent
                            } else {
                                pal.border_strong
                            },
                        ),
                        egui::StrokeKind::Inside,
                    );
                    sp.text(
                        Pos2::new(s_rect.left() + 13.0, s_rect.center().y),
                        Align2::CENTER_CENTER,
                        code::SEARCH.to_string(),
                        FontId::new(13.0, icons::lucide_family()),
                        if is_focused {
                            pal.accent_text
                        } else {
                            pal.text_muted
                        },
                    );
                    let clear_space = if ctrl.effect_search.is_empty() {
                        8.0
                    } else {
                        26.0
                    };
                    let edit_rect = Rect::from_min_max(
                        Pos2::new(s_rect.left() + 26.0, s_rect.top() + 3.0),
                        Pos2::new(s_rect.right() - clear_space, s_rect.bottom() - 3.0),
                    );
                    let search_resp = ui.put(
                        edit_rect,
                        egui::TextEdit::singleline(&mut ctrl.effect_search)
                            .id(search_id)
                            .frame(egui::Frame::NONE)
                            .align(egui::Align2::LEFT_CENTER)
                            .hint_text(
                                RichText::new("Search effects, category, or tag...")
                                    .color(pal.text_muted),
                            ),
                    );
                    if just_opened {
                        search_resp.request_focus();
                    }
                    if !ctrl.effect_search.is_empty() {
                        let c_rect = Rect::from_center_size(
                            Pos2::new(s_rect.right() - 13.0, s_rect.center().y),
                            Vec2::splat(20.0),
                        );
                        let c_resp = ui.interact(
                            c_rect,
                            egui::Id::unique("fx_browser_search_clear"),
                            Sense::click(),
                        );
                        sp.text(
                            c_rect.center(),
                            Align2::CENTER_CENTER,
                            code::CLOSE.to_string(),
                            FontId::new(11.5, icons::lucide_family()),
                            if c_resp.hovered() {
                                pal.text_primary
                            } else {
                                pal.text_muted
                            },
                        );
                        if c_resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Clear search")
                            .clicked()
                        {
                            ctrl.effect_search.clear();
                            search_resp.request_focus();
                        }
                    }

                    // Right-aligned result count badge + close button
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        let (x_rect, x_resp) =
                            ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
                        let xp = ui.painter_at(x_rect);
                        if x_resp.hovered() {
                            xp.rect_filled(x_rect, radius::CONTROL, pal.bg_hover);
                        }
                        xp.text(
                            x_rect.center(),
                            Align2::CENTER_CENTER,
                            code::CLOSE.to_string(),
                            FontId::new(14.5, icons::lucide_family()),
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
                            close_clicked = true;
                        }

                        // Result count badge
                        egui::Frame::new()
                            .fill(pal.bg_input)
                            .stroke(Stroke::new(1.0, pal.border))
                            .corner_radius(radius::CONTROL)
                            .inner_margin(egui::Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "{} / {} effects",
                                        matches.len(),
                                        total_count
                                    ))
                                    .monospace()
                                    .size(11.0)
                                    .color(pal.text_secondary),
                                );
                            });
                    });
                },
            );

            // ─── 2. Two-Column Body ──────────────────────────────────────────
            let body_h = modal_h - header_h;
            let sidebar_w = 186.0;
            let grid_panel_w = modal_w - sidebar_w;
            let (body_rect, _) =
                ui.allocate_exact_size(Vec2::new(modal_w, body_h), Sense::hover());

            let side_rect = Rect::from_min_size(body_rect.min, Vec2::new(sidebar_w, body_h));
            let main_rect = Rect::from_min_size(
                Pos2::new(body_rect.left() + sidebar_w, body_rect.top()),
                Vec2::new(grid_panel_w, body_h),
            );

            // Paint sidebar surface + crisp 1px divider
            let bp = ui.painter_at(body_rect);
            bp.rect_filled(
                side_rect,
                egui::CornerRadius {
                    nw: 0,
                    ne: 0,
                    sw: radius::MODAL,
                    se: 0,
                },
                pal.bg_deep,
            );
            bp.line_segment(
                [side_rect.right_top(), side_rect.right_bottom()],
                Stroke::new(1.0, pal.border),
            );

            // Left Sidebar: vertical category list with icon + count badge
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(side_rect.shrink2(Vec2::new(8.0, 10.0)))
                    .layout(egui::Layout::top_down(egui::Align::Min)),
                |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (idx, &(lbl, cat, is_fav, is_rec, ico)) in cats.iter().enumerate() {
                        if idx == 3 {
                            ui.add_space(6.0);
                            let (div_rect, _) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 1.0),
                                Sense::hover(),
                            );
                            ui.painter().line_segment(
                                [div_rect.left_center(), div_rect.right_center()],
                                Stroke::new(1.0, pal.border),
                            );
                            ui.add_space(6.0);
                        }

                        let active = ctrl.effect_category == cat
                            && ctrl.effect_only_favorites == is_fav
                            && ctrl.effect_only_recent == is_rec;
                        let count = count_for(cat, is_fav, is_rec);
                        let (row_rect, resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 30.0),
                            Sense::click(),
                        );
                        let fill = if active {
                            pal.accent_soft
                        } else if resp.hovered() {
                            pal.bg_hover
                        } else {
                            Color32::TRANSPARENT
                        };
                        let rp = ui.painter_at(row_rect);
                        rp.rect_filled(row_rect, radius::CONTROL, fill);
                        if active {
                            rp.rect_filled(
                                Rect::from_min_size(
                                    Pos2::new(row_rect.left(), row_rect.top() + 6.0),
                                    Vec2::new(3.0, row_rect.height() - 12.0),
                                ),
                                1.5,
                                pal.accent,
                            );
                        }

                        rp.text(
                            Pos2::new(row_rect.left() + 18.0, row_rect.center().y),
                            Align2::CENTER_CENTER,
                            ico.to_string(),
                            FontId::new(13.0, icons::lucide_family()),
                            if active {
                                pal.accent_text
                            } else {
                                pal.text_muted
                            },
                        );
                        rp.text(
                            Pos2::new(row_rect.left() + 34.0, row_rect.center().y),
                            Align2::LEFT_CENTER,
                            lbl,
                            FontId::proportional(12.5),
                            if active {
                                pal.accent_text
                            } else if resp.hovered() {
                                pal.text_primary
                            } else {
                                pal.text_secondary
                            },
                        );

                        // Right-aligned live count badge
                        let badge_txt = count.to_string();
                        let bgal = rp.layout_no_wrap(
                            badge_txt,
                            FontId::monospace(10.5),
                            if active {
                                pal.accent_text
                            } else {
                                pal.text_muted
                            },
                        );
                        let bw = (bgal.size().x + 10.0).max(22.0);
                        let b_rect = Rect::from_min_size(
                            Pos2::new(row_rect.right() - bw - 8.0, row_rect.center().y - 9.0),
                            Vec2::new(bw, 18.0),
                        );
                        rp.rect_filled(
                            b_rect,
                            4.0,
                            if active {
                                Color32::from_rgba_unmultiplied(16, 185, 129, 36)
                            } else {
                                pal.bg_elevated
                            },
                        );
                        rp.galley(
                            Pos2::new(
                                b_rect.center().x - bgal.size().x * 0.5,
                                b_rect.center().y - bgal.size().y * 0.5,
                            ),
                            bgal,
                            if active {
                                pal.accent_text
                            } else {
                                pal.text_muted
                            },
                        );

                        if resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            ctrl.effect_category = cat;
                            ctrl.effect_only_favorites = is_fav;
                            ctrl.effect_only_recent = is_rec;
                        }
                    }
                },
            );

            // Right Area: sub-header hint + scrollable 3-4 column visual card grid
            let inner_main = main_rect.shrink2(Vec2::new(14.0, 12.0));
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(inner_main)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
                |ui| {
                    // Sub-header row
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(active_cat_label)
                                .strong()
                                .size(13.0)
                                .color(pal.text_primary),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if !has_selection {
                                ui.label(
                                    RichText::new("Select a layer to apply effects.")
                                        .small()
                                        .color(pal.warning),
                                );
                            } else {
                                ui.label(
                                    RichText::new("Click to apply · Shift+Click to keep open")
                                        .small()
                                        .color(pal.text_muted),
                                );
                            }
                        });
                    });
                    ui.add_space(10.0);

                    if matches.is_empty() {
                        let empty_msg = if ctrl.effect_only_favorites {
                            "No favorite effects yet. Click the star on any card to pin it here."
                        } else if ctrl.effect_only_recent {
                            "No recently used effects yet."
                        } else {
                            "No effects match your search."
                        };
                        ui.add_space(40.0);
                        ui.vertical_centered(|ui| {
                            ui.label(icons::glyph_colored(code::SEARCH, 26.0, pal.text_disabled));
                            ui.add_space(8.0);
                            ui.label(RichText::new(empty_msg).color(pal.text_muted));
                        });
                        return;
                    }

                    // Reserve scrollbar clearance so cards never clip horizontally
                    let scroll_w = (ui.available_width() - 10.0).max(260.0);
                    let cols = if scroll_w >= 540.0 { 4_usize } else { 3_usize };
                    let gap = 10.0;
                    let card_w = ((scroll_w - gap * (cols as f32 - 1.0)) / cols as f32).floor();
                    let card_h = 142.0;

                    egui::ScrollArea::vertical()
                        .id_salt("fx_browser_grid_scroll")
                        .auto_shrink([false, false])
                        .max_height(ui.available_height())
                        .show(ui, |ui| {
                            for chunk in matches.chunks(cols) {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = gap;
                                    for (id, name, desc, cat) in chunk {
                                        let is_fav =
                                            ctrl.config.favorite_effects.iter().any(|f| f == id);
                                        let (card_rect, resp) = ui.allocate_exact_size(
                                            Vec2::new(card_w, card_h),
                                            Sense::click(),
                                        );

                                        let hovered = resp.hovered();
                                        let cp = ui.painter_at(card_rect);
                                        cp.rect_filled(
                                            card_rect,
                                            radius::CARD,
                                            if hovered && has_selection {
                                                pal.bg_hover
                                            } else {
                                                pal.bg_input
                                            },
                                        );
                                        cp.rect_stroke(
                                            card_rect,
                                            radius::CARD,
                                            Stroke::new(
                                                if hovered && has_selection { 1.3 } else { 1.0 },
                                                if hovered && has_selection {
                                                    pal.accent
                                                } else {
                                                    pal.border
                                                },
                                            ),
                                            egui::StrokeKind::Inside,
                                        );

                                        // Procedural preview thumbnail (clipped tightly)
                                        let thumb = Rect::from_min_max(
                                            Pos2::new(card_rect.left() + 6.0, card_rect.top() + 6.0),
                                            Pos2::new(
                                                card_rect.right() - 6.0,
                                                card_rect.top() + 80.0,
                                            ),
                                        );
                                        let tp = cp.with_clip_rect(thumb);
                                        paint_distinct_effect_preview(&tp, thumb, *cat, id, pal);
                                        // Crisp subtle border around preview box
                                        cp.rect_stroke(
                                            thumb,
                                            5.0,
                                            Stroke::new(0.75, Color32::from_white_alpha(18)),
                                            egui::StrokeKind::Inside,
                                        );

                                        // Favorite star toggle (top-right inside thumbnail with dark pill)
                                        let star_rect = Rect::from_center_size(
                                            Pos2::new(thumb.right() - 13.0, thumb.top() + 13.0),
                                            Vec2::splat(20.0),
                                        );
                                        let star_resp = ui.interact(
                                            star_rect,
                                            ui.scope_id().with(("fx_modal_fav", id)),
                                            Sense::click(),
                                        );
                                        cp.rect_filled(
                                            star_rect,
                                            10.0,
                                            if is_fav || star_resp.hovered() {
                                                Color32::from_rgba_unmultiplied(11, 15, 18, 220)
                                            } else {
                                                Color32::from_rgba_unmultiplied(11, 15, 18, 150)
                                            },
                                        );
                                        cp.text(
                                            star_rect.center(),
                                            Align2::CENTER_CENTER,
                                            code::STAR.to_string(),
                                            FontId::new(11.5, icons::lucide_family()),
                                            if is_fav {
                                                pal.keyframe_selected
                                            } else if star_resp.hovered() {
                                                pal.text_primary
                                            } else {
                                                pal.text_muted
                                            },
                                        );
                                        let star_clicked = star_resp
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text(if is_fav {
                                                "Remove from Favorites"
                                            } else {
                                                "Add to Favorites"
                                            })
                                            .clicked();
                                        if star_clicked {
                                            fav_toggle_id = Some(id.clone());
                                        }

                                        // Readable 2-line wrapped effect title (no aggressive truncation)
                                        let mut job = egui::text::LayoutJob::simple(
                                            name.clone(),
                                            FontId::proportional(11.8),
                                            if has_selection {
                                                pal.text_primary
                                            } else {
                                                pal.text_muted
                                            },
                                            (card_w - 16.0).max(60.0),
                                        );
                                        job.wrap.max_rows = 2;
                                        job.wrap.break_anywhere = false;
                                        let title_gal = cp.layout_job(job);
                                        cp.galley(
                                            Pos2::new(card_rect.left() + 8.0, thumb.bottom() + 7.0),
                                            title_gal,
                                            if has_selection {
                                                pal.text_primary
                                            } else {
                                                pal.text_muted
                                            },
                                        );

                                        // Tiny category label anchored bottom-left
                                        cp.text(
                                            Pos2::new(card_rect.left() + 8.0, card_rect.bottom() - 12.0),
                                            Align2::LEFT_CENTER,
                                            category_display(*cat),
                                            FontId::proportional(10.0),
                                            pal.text_muted,
                                        );

                                        let hover_tip = if desc.is_empty() {
                                            name.clone()
                                        } else {
                                            format!("{name}\n{desc}")
                                        };
                                        if resp
                                            .on_hover_cursor(if has_selection {
                                                egui::CursorIcon::PointingHand
                                            } else {
                                                egui::CursorIcon::Default
                                            })
                                            .on_hover_text(hover_tip)
                                            .clicked()
                                            && !star_clicked
                                            && has_selection
                                        {
                                            add_id = Some(id.clone());
                                        }
                                    }
                                });
                                ui.add_space(gap);
                            }
                        });
                },
            );
        });

    if close_clicked {
        ctrl.effect_browser_open = false;
    }
    if let Some(fid) = fav_toggle_id {
        ctrl.config.toggle_favorite_effect(&fid);
        ctrl.save_config();
    }
    if let Some(id) = add_id {
        if let Some(sel_id) = ctrl.primary_selection() {
            if let Some(before) = ctrl.scene.element(sel_id).cloned() {
                let mut after = before.clone();
                let next_inst = after
                    .effects
                    .iter()
                    .map(|f| f.instance_id)
                    .max()
                    .unwrap_or(0)
                    + 1;
                let mut params = BTreeMap::new();
                let fx_name = if let Some(sch) = ctrl.effect_registry.get(&id) {
                    for p in &sch.schema.params {
                        params.insert(p.id.clone(), p.default_value.clone());
                    }
                    sch.schema.name.clone()
                } else {
                    id.clone()
                };
                after.effects.push(EffectRef {
                    instance_id: next_inst,
                    effect_id: id.clone(),
                    enabled: true,
                    params,
                });
                ctrl.commit_element_edit("Add Effect", before, after);
                ctrl.selected_effect_instance = Some(next_inst);
                ctrl.config.push_recent_effect(id);
                ctrl.save_config();
                ctrl.status_message = if shift_held {
                    format!("Added '{fx_name}' (Shift held: browser open)")
                } else {
                    format!("Added '{fx_name}'")
                };
                if !shift_held {
                    ctrl.effect_browser_open = false;
                }
            }
        }
    }
}

fn category_display(cat: EffectCategory) -> &'static str {
    match cat {
        EffectCategory::Color => "Color",
        EffectCategory::Blur => "Blur",
        EffectCategory::Distort => "Distort",
        EffectCategory::Transform => "Transform",
        EffectCategory::Stylize => "Stylize",
        EffectCategory::Procedural => "Procedural",
        EffectCategory::Matte => "Matte",
        EffectCategory::Repeat => "Repeat",
        EffectCategory::Opacity => "Opacity",
        EffectCategory::Drawing => "Drawing",
        EffectCategory::Text => "Text",
        EffectCategory::ThreeD => "3D",
        EffectCategory::Other => "Utility",
    }
}

/// Paints a small checkerboard backdrop used for transparency/matte previews.
fn paint_mini_checker(p: &egui::Painter, rect: Rect, cell: f32, dark: Color32, light: Color32) {
    p.rect_filled(rect, 0.0, dark);
    let cols = (rect.width() / cell).ceil() as i32;
    let rows = (rect.height() / cell).ceil() as i32;
    for ix in 0..cols {
        for iy in 0..rows {
            if (ix + iy) % 2 == 0 {
                p.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(rect.left() + ix as f32 * cell, rect.top() + iy as f32 * cell),
                        Vec2::splat(cell),
                    ),
                    0.0,
                    light,
                );
            }
        }
    }
}

/// Draws a distinct, original procedural preview thumbnail for each of the 72 effects
/// so every card in the Effect Browser is visually recognizable at a glance.
fn paint_distinct_effect_preview(
    p: &egui::Painter,
    rect: Rect,
    cat: EffectCategory,
    id: &str,
    pal: Palette,
) {
    let base_bg = Color32::from_rgb(0x10, 0x16, 0x1B);
    p.rect_filled(rect, 5.0, base_bg);
    let c = rect.center();
    let w = rect.width();
    let h = rect.height();
    let s = h.min(w);

    let emerald = pal.accent;
    let mint = pal.accent_text;
    let amber = Color32::from_rgb(0xF5, 0x9E, 0x0B);
    let coral = Color32::from_rgb(0xEF, 0x44, 0x44);
    let sky = Color32::from_rgb(0x38, 0xBD, 0xF8);
    let violet = Color32::from_rgb(0xA7, 0x8B, 0xFA);
    let white = Color32::from_rgb(0xF0, 0xF5, 0xF4);

    match id {
        // ─── COLOR (15) ──────────────────────────────────────────────────
        "color_exposure" => {
            // Left dim, right bright sun-lit split
            p.rect_filled(Rect::from_min_size(rect.min, Vec2::new(w * 0.5, h)), 0.0, Color32::from_rgb(0x17, 0x22, 0x26));
            p.rect_filled(
                Rect::from_min_size(Pos2::new(c.x, rect.top()), Vec2::new(w * 0.5, h)),
                0.0,
                Color32::from_rgb(0x6D, 0xD5, 0xB4),
            );
            p.circle_filled(c, s * 0.24, Color32::from_rgb(0xF4, 0xFF, 0xFA));
            for i in 0..8 {
                let a = i as f32 * TAU / 8.0;
                p.line_segment(
                    [c + Vec2::angled(a) * (s * 0.29), c + Vec2::angled(a) * (s * 0.39)],
                    Stroke::new(1.8, amber),
                );
            }
        }
        "color_brightness_contrast" => {
            p.rect_filled(Rect::from_min_size(rect.min, Vec2::new(w * 0.5, h)), 0.0, Color32::from_rgb(0x09, 0x0C, 0x0F));
            p.rect_filled(Rect::from_min_size(Pos2::new(c.x, rect.top()), Vec2::new(w * 0.5, h)), 0.0, white);
            let r = s * 0.30;
            p.circle_stroke(c, r, Stroke::new(2.0, emerald));
            let pts: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let a = -PI * 0.5 + (i as f32 / 16.0) * PI;
                    c + Vec2::new(a.cos() * r, a.sin() * r)
                })
                .collect();
            p.add(egui::Shape::convex_polygon(pts, Color32::from_rgb(0x11, 0x16, 0x1A), Stroke::NONE));
        }
        "color_hue_sat" => {
            let cols = [coral, amber, emerald, sky, violet, Color32::from_rgb(0xEC, 0x48, 0x99)];
            let bw = w / cols.len() as f32;
            for (i, &col) in cols.iter().enumerate() {
                p.rect_filled(
                    Rect::from_min_size(Pos2::new(rect.left() + i as f32 * bw, rect.top()), Vec2::new(bw + 0.5, h)),
                    0.0,
                    col,
                );
            }
            p.rect_filled(
                Rect::from_min_size(Pos2::new(rect.left(), rect.top() + h * 0.62), Vec2::new(w, h * 0.38)),
                0.0,
                Color32::from_rgba_unmultiplied(12, 16, 20, 120),
            );
        }
        "color_invert" => {
            p.rect_filled(Rect::from_min_size(rect.min, Vec2::new(w * 0.5, h)), 0.0, white);
            p.rect_filled(Rect::from_min_size(Pos2::new(c.x, rect.top()), Vec2::new(w * 0.5, h)), 0.0, Color32::from_rgb(0x12, 0x18, 0x1E));
            p.rect_filled(Rect::from_center_size(Pos2::new(c.x - w * 0.17, c.y), Vec2::splat(s * 0.36)), 4.0, Color32::from_rgb(0x12, 0x18, 0x1E));
            p.rect_filled(Rect::from_center_size(Pos2::new(c.x + w * 0.17, c.y), Vec2::splat(s * 0.36)), 4.0, white);
        }
        "color_grayscale_sepia" => {
            let strip = w / 4.0;
            let mono = [
                Color32::from_rgb(0x2E, 0x26, 0x1F),
                Color32::from_rgb(0x6E, 0x5B, 0x47),
                Color32::from_rgb(0xB4, 0x9B, 0x7B),
                Color32::from_rgb(0xE0, 0xD2, 0xBE),
            ];
            for (i, &col) in mono.iter().enumerate() {
                p.rect_filled(
                    Rect::from_min_size(Pos2::new(rect.left() + i as f32 * strip, rect.top()), Vec2::new(strip + 0.5, h)),
                    0.0,
                    col,
                );
            }
            p.circle_filled(c, s * 0.24, Color32::from_rgb(0x5B, 0x4B, 0x39));
            p.circle_stroke(c, s * 0.24, Stroke::new(1.5, Color32::from_rgb(0xED, 0xDF, 0xCB)));
        }
        "color_temperature" => {
            let steps = 12;
            let sw = w / steps as f32;
            for i in 0..steps {
                let t = i as f32 / (steps - 1) as f32;
                let r = (56.0 + (245.0 - 56.0) * t) as u8;
                let g = (189.0 + (158.0 - 189.0) * t) as u8;
                let b = (248.0 + (11.0 - 248.0) * t) as u8;
                p.rect_filled(
                    Rect::from_min_size(Pos2::new(rect.left() + i as f32 * sw, rect.top()), Vec2::new(sw + 0.6, h)),
                    0.0,
                    Color32::from_rgb(r, g, b),
                );
            }
            p.line_segment([Pos2::new(c.x, rect.top() + 8.0), Pos2::new(c.x, rect.bottom() - 8.0)], Stroke::new(2.0, white));
        }
        "color_tint" => {
            p.circle_filled(Pos2::new(c.x - w * 0.14, c.y), s * 0.34, Color32::from_rgba_unmultiplied(16, 185, 129, 200));
            p.circle_filled(Pos2::new(c.x + w * 0.14, c.y), s * 0.34, Color32::from_rgba_unmultiplied(236, 72, 153, 190));
        }
        "color_vibrance" => {
            p.rect_filled(Rect::from_min_size(rect.min, Vec2::new(w * 0.5, h)), 0.0, Color32::from_rgb(0x4B, 0x55, 0x63));
            p.rect_filled(Rect::from_min_size(Pos2::new(c.x, rect.top()), Vec2::new(w * 0.5, h)), 0.0, Color32::from_rgb(0x0E, 0x8F, 0x6E));
            p.circle_filled(Pos2::new(c.x - w * 0.18, c.y), s * 0.20, Color32::from_rgb(0x88, 0x8E, 0x94));
            p.circle_filled(Pos2::new(c.x + w * 0.18, c.y), s * 0.20, Color32::from_rgb(0xFF, 0x9F, 0x1C));
            p.line_segment([Pos2::new(c.x, rect.top()), Pos2::new(c.x, rect.bottom())], Stroke::new(1.5, white));
        }
        "color_balance" => {
            let bars = [
                (0.22, Color32::from_rgb(0x3B, 0x82, 0xF6), 0.55),
                (0.50, emerald, 0.78),
                (0.78, amber, 0.65),
            ];
            for (fx, col, fh) in bars {
                let x = rect.left() + w * fx;
                let bh = h * fh;
                p.rect_filled(
                    Rect::from_min_max(Pos2::new(x - 11.0, rect.bottom() - bh), Pos2::new(x + 11.0, rect.bottom() - 8.0)),
                    3.0,
                    col,
                );
                p.circle_filled(Pos2::new(x, rect.bottom() - bh), 4.5, white);
            }
        }
        "color_channel_remap" => {
            let r_rect = Rect::from_center_size(Pos2::new(c.x - 14.0, c.y - 6.0), Vec2::splat(s * 0.42));
            let g_rect = Rect::from_center_size(Pos2::new(c.x, c.y + 7.0), Vec2::splat(s * 0.42));
            let b_rect = Rect::from_center_size(Pos2::new(c.x + 14.0, c.y - 6.0), Vec2::splat(s * 0.42));
            p.rect_filled(r_rect, 4.0, Color32::from_rgba_unmultiplied(239, 68, 68, 190));
            p.rect_filled(g_rect, 4.0, Color32::from_rgba_unmultiplied(16, 185, 129, 190));
            p.rect_filled(b_rect, 4.0, Color32::from_rgba_unmultiplied(56, 189, 248, 190));
        }
        "color_levels" => {
            // Histogram curve + 3 level marker triangles
            let base_y = rect.bottom() - 14.0;
            let pts: Vec<Pos2> = (0..=20)
                .map(|i| {
                    let t = i as f32 / 20.0;
                    let x = rect.left() + 8.0 + t * (w - 16.0);
                    let peak = (-(t - 0.45).powi(2) * 18.0).exp() * 0.72
                        + (-(t - 0.78).powi(2) * 32.0).exp() * 0.42;
                    Pos2::new(x, base_y - peak * (h - 24.0))
                })
                .collect();
            let mut poly = pts.clone();
            poly.push(Pos2::new(rect.right() - 8.0, base_y));
            poly.push(Pos2::new(rect.left() + 8.0, base_y));
            p.add(egui::Shape::convex_polygon(poly, Color32::from_rgba_unmultiplied(16, 185, 129, 65), Stroke::NONE));
            p.add(egui::Shape::line(pts, Stroke::new(1.6, mint)));
            p.line_segment([Pos2::new(rect.left() + 8.0, base_y), Pos2::new(rect.right() - 8.0, base_y)], Stroke::new(1.0, pal.border_strong));
            for (fx, col) in [(0.16, Color32::from_rgb(0x1E, 0x29, 0x3B)), (0.50, pal.text_secondary), (0.84, white)] {
                let x = rect.left() + w * fx;
                p.add(egui::Shape::convex_polygon(
                    vec![Pos2::new(x, base_y + 1.0), Pos2::new(x - 4.5, base_y + 8.5), Pos2::new(x + 4.5, base_y + 8.5)],
                    col,
                    Stroke::new(0.8, pal.border_strong),
                ));
            }
        }
        "color_posterize" => {
            let bands = [
                Color32::from_rgb(0x1E, 0x29, 0x3B),
                Color32::from_rgb(0x04, 0x78, 0x57),
                emerald,
                Color32::from_rgb(0xA7, 0xF3, 0xD0),
            ];
            let bh = h / bands.len() as f32;
            for (i, &col) in bands.iter().enumerate() {
                p.rect_filled(
                    Rect::from_min_size(Pos2::new(rect.left(), rect.top() + i as f32 * bh), Vec2::new(w, bh + 0.5)),
                    0.0,
                    col,
                );
            }
        }
        "color_replace_color" => {
            p.circle_filled(Pos2::new(c.x - w * 0.22, c.y), s * 0.24, coral);
            p.line_segment([Pos2::new(c.x - 6.0, c.y), Pos2::new(c.x + 6.0, c.y)], Stroke::new(2.0, white));
            p.line_segment([Pos2::new(c.x + 2.0, c.y - 4.0), Pos2::new(c.x + 6.0, c.y)], Stroke::new(2.0, white));
            p.line_segment([Pos2::new(c.x + 2.0, c.y + 4.0), Pos2::new(c.x + 6.0, c.y)], Stroke::new(2.0, white));
            p.circle_filled(Pos2::new(c.x + w * 0.22, c.y), s * 0.24, emerald);
        }
        "color_threshold" => {
            p.rect_filled(rect, 0.0, white);
            let mtn = vec![
                Pos2::new(rect.left(), rect.bottom()),
                Pos2::new(rect.left(), rect.top() + h * 0.58),
                Pos2::new(rect.left() + w * 0.28, rect.top() + h * 0.26),
                Pos2::new(rect.left() + w * 0.52, rect.top() + h * 0.56),
                Pos2::new(rect.left() + w * 0.74, rect.top() + h * 0.20),
                Pos2::new(rect.right(), rect.top() + h * 0.48),
                Pos2::new(rect.right(), rect.bottom()),
            ];
            p.add(egui::Shape::convex_polygon(mtn, Color32::from_rgb(0x0B, 0x0F, 0x12), Stroke::NONE));
        }
        "color_vignette" => {
            p.rect_filled(rect, 0.0, Color32::from_rgb(0x06, 0x08, 0x0B));
            for (r, a) in [(0.82, 40), (0.64, 80), (0.48, 130), (0.34, 210)] {
                p.rect_filled(
                    Rect::from_center_size(c, Vec2::new(w * r, h * r)),
                    h * r * 0.45,
                    Color32::from_rgba_unmultiplied(110, 231, 183, a),
                );
            }
        }

        // ─── BLUR (8) ────────────────────────────────────────────────────
        "blur_box" => {
            for (r, a) in [(0.80, 38), (0.62, 75), (0.46, 125), (0.30, 220)] {
                p.rect_filled(
                    Rect::from_center_size(c, Vec2::splat(s * r)),
                    2.0,
                    Color32::from_rgba_unmultiplied(16, 185, 129, a),
                );
            }
        }
        "blur_directional" => {
            for row in -2_i32..=2_i32 {
                let y = c.y + row as f32 * 8.5;
                let span = w * (0.72 - (row.abs() as f32) * 0.14);
                let a = (220 - row.abs() * 35) as u8;
                p.line_segment(
                    [Pos2::new(c.x - span * 0.5, y), Pos2::new(c.x + span * 0.5, y)],
                    Stroke::new(3.6, Color32::from_rgba_unmultiplied(52, 211, 153, a)),
                );
            }
        }
        "blur_gaussian" => {
            for (r, a) in [(0.44, 28), (0.36, 56), (0.28, 98), (0.20, 150), (0.12, 235)] {
                p.circle_filled(c, s * r, Color32::from_rgba_unmultiplied(52, 211, 153, a));
            }
        }
        "blur_lens_bokeh" => {
            let discs = [
                (Pos2::new(c.x - 18.0, c.y - 8.0), 14.0, Color32::from_rgba_unmultiplied(16, 185, 129, 130)),
                (Pos2::new(c.x + 12.0, c.y - 11.0), 11.0, Color32::from_rgba_unmultiplied(56, 189, 248, 120)),
                (Pos2::new(c.x + 4.0, c.y + 8.0), 16.0, Color32::from_rgba_unmultiplied(245, 158, 11, 110)),
                (Pos2::new(c.x - 8.0, c.y + 10.0), 9.0, Color32::from_rgba_unmultiplied(167, 139, 250, 130)),
            ];
            for (pos, rad, col) in discs {
                let hex: Vec<Pos2> = (0..6)
                    .map(|i| pos + Vec2::angled(i as f32 * TAU / 6.0) * rad)
                    .collect();
                p.add(egui::Shape::convex_polygon(hex, col, Stroke::new(1.0, Color32::from_white_alpha(60))));
            }
        }
        "blur_motion" => {
            for i in -3_i32..=3_i32 {
                let off = i as f32 * 6.5;
                let a = (230 - i.abs() * 30) as u8;
                p.line_segment(
                    [Pos2::new(c.x - 24.0 + off, c.y + 16.0), Pos2::new(c.x + 16.0 + off, c.y - 16.0)],
                    Stroke::new(3.0, Color32::from_rgba_unmultiplied(56, 189, 248, a)),
                );
            }
        }
        "blur_radial" => {
            for ring in 0..3 {
                let r = s * (0.16 + ring as f32 * 0.12);
                for seg in 0..4 {
                    let a0 = seg as f32 * PI * 0.5 + ring as f32 * 0.35;
                    let pts: Vec<Pos2> = (0..=8)
                        .map(|i| c + Vec2::angled(a0 + (i as f32 / 8.0) * 0.95) * r)
                        .collect();
                    p.add(egui::Shape::line(pts, Stroke::new(2.2, Color32::from_rgba_unmultiplied(52, 211, 153, 210 - ring * 50))));
                }
            }
        }
        "blur_sharpen" => {
            // Crisp four-point star diamond
            let pts = vec![
                Pos2::new(c.x, c.y - s * 0.38),
                Pos2::new(c.x + s * 0.11, c.y - s * 0.11),
                Pos2::new(c.x + s * 0.38, c.y),
                Pos2::new(c.x + s * 0.11, c.y + s * 0.11),
                Pos2::new(c.x, c.y + s * 0.38),
                Pos2::new(c.x - s * 0.11, c.y + s * 0.11),
                Pos2::new(c.x - s * 0.38, c.y),
                Pos2::new(c.x - s * 0.11, c.y - s * 0.11),
            ];
            p.add(egui::Shape::convex_polygon(pts, mint, Stroke::new(1.2, white)));
            p.circle_filled(c, 3.0, white);
        }
        "blur_zoom" => {
            for i in 0..14 {
                let a = i as f32 * TAU / 14.0;
                p.line_segment(
                    [c + Vec2::angled(a) * (s * 0.10), c + Vec2::angled(a) * (w * 0.56)],
                    Stroke::new(1.8, Color32::from_rgba_unmultiplied(52, 211, 153, 185)),
                );
            }
            p.circle_filled(c, 4.5, white);
        }

        // ─── DISTORT (12) ────────────────────────────────────────────────
        "distort_bend" => {
            for row in -2..=2 {
                let pts: Vec<Pos2> = (0..=16)
                    .map(|i| {
                        let t = i as f32 / 16.0;
                        let x = rect.left() + 8.0 + t * (w - 16.0);
                        let arch = -((t - 0.5) * 2.0).powi(2) * 14.0 + 7.0;
                        Pos2::new(x, c.y + row as f32 * 9.0 + arch)
                    })
                    .collect();
                p.add(egui::Shape::line(pts, Stroke::new(1.4, if row == 0 { mint } else { pal.border_strong })));
            }
        }
        "distort_kaleidoscope" => {
            let cols = [emerald, sky, violet, amber, emerald, sky];
            for i in 0..6 {
                let a0 = i as f32 * TAU / 6.0;
                let a1 = a0 + TAU / 6.0;
                let tri = vec![
                    c,
                    c + Vec2::angled(a0) * (s * 0.44),
                    c + Vec2::angled(a0 + 0.52) * (s * 0.28),
                    c + Vec2::angled(a1) * (s * 0.44),
                ];
                p.add(egui::Shape::convex_polygon(tri, cols[i].gamma_multiply(0.8), Stroke::new(0.8, base_bg)));
            }
        }
        "distort_pinch_swirl" => {
            for r in -2..=2 {
                let pts: Vec<Pos2> = (0..=16)
                    .map(|i| {
                        let t = i as f32 / 16.0;
                        let u = t * 2.0 - 1.0;
                        let x = c.x + u * (w * 0.44);
                        let pull = 1.0 - (1.0 - u * u) * 0.55;
                        Pos2::new(x, c.y + r as f32 * 10.5 * pull)
                    })
                    .collect();
                p.add(egui::Shape::line(pts, Stroke::new(1.3, mint)));
            }
            for k in -2..=2 {
                let pts: Vec<Pos2> = (0..=16)
                    .map(|i| {
                        let v = (i as f32 / 16.0) * 2.0 - 1.0;
                        let pull = 1.0 - (1.0 - v * v) * 0.45;
                        Pos2::new(c.x + k as f32 * 14.0 * pull, c.y + v * h * 0.42)
                    })
                    .collect();
                p.add(egui::Shape::line(pts, Stroke::new(1.1, pal.border_strong)));
            }
        }
        "distort_pixelate" => {
            let cs = 11.0;
            let cols = (w / cs).ceil() as i32;
            let rows = (h / cs).ceil() as i32;
            for ix in 0..cols {
                for iy in 0..rows {
                    let seed = ((ix * 73 + iy * 137) % 11) as f32 / 10.0;
                    let col = if seed > 0.72 {
                        mint
                    } else if seed > 0.44 {
                        emerald
                    } else if seed > 0.22 {
                        Color32::from_rgb(0x1E, 0x3A, 0x34)
                    } else {
                        Color32::from_rgb(0x16, 0x20, 0x26)
                    };
                    p.rect_filled(
                        Rect::from_min_size(Pos2::new(rect.left() + ix as f32 * cs + 1.0, rect.top() + iy as f32 * cs + 1.0), Vec2::splat(cs - 2.0)),
                        1.0,
                        col,
                    );
                }
            }
        }
        "distort_polar" => {
            for r in [0.16, 0.29, 0.42] {
                p.circle_stroke(c, s * r, Stroke::new(1.3, mint));
            }
            for i in 0..8 {
                let a = i as f32 * TAU / 8.0;
                p.line_segment([c, c + Vec2::angled(a) * (s * 0.44)], Stroke::new(1.0, pal.border_strong));
            }
        }
        "distort_ripple" => {
            for i in 0..4 {
                let r = s * (0.12 + i as f32 * 0.105);
                let a = (230 - i * 45) as u8;
                p.circle_stroke(c, r, Stroke::new(2.0, Color32::from_rgba_unmultiplied(56, 189, 248, a)));
            }
        }
        "distort_spherize" => {
            let r = s * 0.39;
            p.circle_filled(c, r, Color32::from_rgb(0x14, 0x28, 0x24));
            p.circle_stroke(c, r, Stroke::new(1.6, mint));
            for k in [-0.55_f32, 0.0, 0.55] {
                let pts: Vec<Pos2> = (0..=16)
                    .map(|i| {
                        let a = -PI * 0.5 + (i as f32 / 16.0) * PI;
                        Pos2::new(c.x + a.cos() * r * k, c.y + a.sin() * r)
                    })
                    .collect();
                p.add(egui::Shape::line(pts, Stroke::new(1.1, emerald)));
                let hpts: Vec<Pos2> = (0..=16)
                    .map(|i| {
                        let a = (i as f32 / 16.0) * PI;
                        Pos2::new(c.x - a.cos() * r, c.y + k * r * (0.7 + 0.3 * a.sin()))
                    })
                    .collect();
                p.add(egui::Shape::line(hpts, Stroke::new(1.0, Color32::from_rgba_unmultiplied(52, 211, 153, 140))));
            }
        }
        "distort_squeeze" => {
            for i in 0..5 {
                let y = rect.top() + 10.0 + i as f32 * ((h - 20.0) / 4.0);
                let dist = ((i as f32 - 2.0).abs()) / 2.0;
                let bw = w * (0.34 + 0.52 * dist);
                p.rect_filled(Rect::from_center_size(Pos2::new(c.x, y), Vec2::new(bw, 5.5)), 2.5, mint);
            }
        }
        "distort_swirl" => {
            for arm in 0..3 {
                let base_a = arm as f32 * TAU / 3.0;
                let pts: Vec<Pos2> = (0..=24)
                    .map(|i| {
                        let t = i as f32 / 24.0;
                        let r = t * s * 0.44;
                        let a = base_a + t * 3.8;
                        c + Vec2::angled(a) * r
                    })
                    .collect();
                p.add(egui::Shape::line(pts, Stroke::new(2.0, if arm == 0 { mint } else { sky })));
            }
        }
        "distort_tiles" => {
            let tw = (w - 14.0) / 3.0;
            let th = (h - 12.0) / 2.0;
            for ix in 0..3 {
                for iy in 0..2 {
                    let ox = if iy == 1 { tw * 0.2 } else { 0.0 };
                    let tr = Rect::from_min_size(
                        Pos2::new(rect.left() + 5.0 + ix as f32 * (tw + 2.0) - ox, rect.top() + 5.0 + iy as f32 * (th + 2.0)),
                        Vec2::new(tw, th),
                    );
                    p.rect_filled(tr, 2.0, Color32::from_rgb(0x18, 0x26, 0x29));
                    p.rect_stroke(tr, 2.0, Stroke::new(1.0, emerald), egui::StrokeKind::Inside);
                    p.circle_filled(tr.center(), 4.5, mint);
                }
            }
        }
        "distort_turbulent" => {
            for row in -2..=2 {
                let pts: Vec<Pos2> = (0..=24)
                    .map(|i| {
                        let t = i as f32 / 24.0;
                        let x = rect.left() + 4.0 + t * (w - 8.0);
                        let dy = (t * 9.0 + row as f32 * 1.4).sin() * 5.0
                            + (t * 17.0 - row as f32).cos() * 2.5;
                        Pos2::new(x, c.y + row as f32 * 10.0 + dy)
                    })
                    .collect();
                p.add(egui::Shape::line(pts, Stroke::new(1.4, if row == 0 { amber } else { mint })));
            }
        }
        "distort_wave_warp" => {
            for (phase, col) in [(0.0_f32, mint), (1.1, sky)] {
                let pts: Vec<Pos2> = (0..=24)
                    .map(|i| {
                        let t = i as f32 / 24.0;
                        let x = rect.left() + 4.0 + t * (w - 8.0);
                        let y = c.y + (t * TAU * 1.8 + phase).sin() * h * 0.28;
                        Pos2::new(x, y)
                    })
                    .collect();
                p.add(egui::Shape::line(pts, Stroke::new(2.2, col)));
            }
        }

        // ─── TRANSFORM (8) ───────────────────────────────────────────────
        "transform_auto_shake" => {
            let offs = [(-7.0, -4.0, 70), (6.0, 4.0, 110), (-2.0, 1.0, 235)];
            for (ox, oy, a) in offs {
                p.rect_stroke(
                    Rect::from_center_size(Pos2::new(c.x + ox, c.y + oy), Vec2::splat(s * 0.48)),
                    3.0,
                    Stroke::new(1.7, Color32::from_rgba_unmultiplied(52, 211, 153, a)),
                    egui::StrokeKind::Inside,
                );
            }
        }
        "transform_flip" => {
            p.line_segment([Pos2::new(c.x, rect.top() + 8.0), Pos2::new(c.x, rect.bottom() - 8.0)], Stroke::new(1.2, pal.text_muted));
            let lt = vec![Pos2::new(c.x - 6.0, c.y - 16.0), Pos2::new(c.x - 6.0, c.y + 16.0), Pos2::new(c.x - 30.0, c.y)];
            let rt = vec![Pos2::new(c.x + 6.0, c.y - 16.0), Pos2::new(c.x + 6.0, c.y + 16.0), Pos2::new(c.x + 30.0, c.y)];
            p.add(egui::Shape::convex_polygon(lt, emerald, Stroke::NONE));
            p.add(egui::Shape::convex_polygon(rt, Color32::from_rgba_unmultiplied(52, 211, 153, 95), Stroke::new(1.2, mint)));
        }
        "transform_offset_wrap" => {
            // Left wrapped half + right wrapped half
            p.rect_filled(Rect::from_min_size(Pos2::new(rect.left(), c.y - 14.0), Vec2::new(22.0, 28.0)), 2.0, emerald);
            p.rect_filled(Rect::from_min_size(Pos2::new(rect.right() - 22.0, c.y - 14.0), Vec2::new(22.0, 28.0)), 2.0, emerald);
            p.line_segment([Pos2::new(rect.left() + 28.0, c.y), Pos2::new(rect.right() - 28.0, c.y)], Stroke::new(1.4, pal.text_muted));
        }
        "transform_oscillate" => {
            let pts: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let t = i as f32 / 16.0;
                    Pos2::new(rect.left() + 10.0 + t * (w - 20.0), c.y + (t * TAU).sin() * 12.0)
                })
                .collect();
            p.add(egui::Shape::line(pts, Stroke::new(1.4, pal.text_muted)));
            p.circle_filled(Pos2::new(c.x, c.y), 9.0, mint);
        }
        "transform_random_jitter" => {
            let dots = [
                (-22.0, -10.0), (14.0, -14.0), (-6.0, 12.0), (24.0, 8.0), (0.0, -2.0), (-16.0, 14.0),
            ];
            for (i, (dx, dy)) in dots.iter().enumerate() {
                let col = if i == 4 { mint } else { pal.border_strong };
                p.rect_filled(Rect::from_center_size(Pos2::new(c.x + dx, c.y + dy), Vec2::splat(9.0)), 2.0, col);
            }
        }
        "transform_repeat" => {
            for i in 0..3 {
                let off = (i as f32 - 1.0) * 16.0;
                p.rect_filled(
                    Rect::from_center_size(Pos2::new(c.x + off, c.y), Vec2::new(11.0, s * 0.56)),
                    2.0,
                    Color32::from_rgba_unmultiplied(16, 185, 129, 90 + i * 75),
                );
            }
        }
        "transform_spin" => {
            p.circle_stroke(c, s * 0.34, Stroke::new(1.5, emerald));
            let rot = 0.45_f32;
            let hs = s * 0.20;
            let sq: Vec<Pos2> = [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)]
                .iter()
                .map(|&(x, y)| {
                    let rx = x * rot.cos() - y * rot.sin();
                    let ry = x * rot.sin() + y * rot.cos();
                    Pos2::new(c.x + rx * hs, c.y + ry * hs)
                })
                .collect();
            p.add(egui::Shape::convex_polygon(sq, mint, Stroke::NONE));
        }
        "transform_swing" => {
            let pivot = Pos2::new(c.x, rect.top() + 10.0);
            let arc: Vec<Pos2> = (0..=14)
                .map(|i| {
                    let a = PI * 0.5 + ((i as f32 / 14.0) - 0.5) * 1.4;
                    pivot + Vec2::angled(a) * (h - 24.0)
                })
                .collect();
            p.add(egui::Shape::line(arc, Stroke::new(1.2, pal.border_strong)));
            let bob = pivot + Vec2::angled(PI * 0.5 + 0.45) * (h - 24.0);
            p.line_segment([pivot, bob], Stroke::new(1.8, mint));
            p.circle_filled(pivot, 3.0, white);
            p.circle_filled(bob, 7.0, emerald);
        }

        // ─── STYLIZE (10) ────────────────────────────────────────────────
        "stylize_edge_detect" => {
            p.rect_filled(rect, 0.0, Color32::from_rgb(0x05, 0x07, 0x09));
            let tri = vec![Pos2::new(c.x, c.y - 18.0), Pos2::new(c.x + 22.0, c.y + 16.0), Pos2::new(c.x - 22.0, c.y + 16.0)];
            p.add(egui::Shape::closed_line(tri, Stroke::new(1.8, mint)));
            p.circle_stroke(Pos2::new(c.x - 16.0, c.y - 6.0), 10.0, Stroke::new(1.4, sky));
        }
        "stylize_emboss" => {
            let d = s * 0.36;
            let pts = vec![Pos2::new(c.x, c.y - d), Pos2::new(c.x + d, c.y), Pos2::new(c.x, c.y + d), Pos2::new(c.x - d, c.y)];
            p.add(egui::Shape::convex_polygon(pts.clone(), Color32::from_rgb(0x52, 0x5D, 0x67), Stroke::NONE));
            p.line_segment([pts[3], pts[0]], Stroke::new(2.4, white));
            p.line_segment([pts[0], pts[1]], Stroke::new(1.8, Color32::from_rgb(0xCB, 0xD5, 0xE1)));
            p.line_segment([pts[1], pts[2]], Stroke::new(2.4, Color32::from_rgb(0x18, 0x1D, 0x22)));
            p.line_segment([pts[2], pts[3]], Stroke::new(2.4, Color32::from_rgb(0x18, 0x1D, 0x22)));
        }
        "stylize_film_grain" => {
            for i in 0..95 {
                let fx = ((i * 37 + 13) % 97) as f32 / 97.0;
                let fy = ((i * 61 + 29) % 89) as f32 / 89.0;
                let bright = (i * 19 % 170 + 60) as u8;
                p.circle_filled(
                    Pos2::new(rect.left() + fx * w, rect.top() + fy * h),
                    if i % 5 == 0 { 1.4 } else { 0.9 },
                    Color32::from_rgba_unmultiplied(bright, bright, bright, 175),
                );
            }
        }
        "stylize_flicker" => {
            let heights = [0.25, 0.78, 0.35, 0.88, 0.22, 0.65, 0.42, 0.80];
            let bw = (w - 20.0) / heights.len() as f32;
            for (i, &fh) in heights.iter().enumerate() {
                let col = if fh > 0.6 { mint } else { pal.border_strong };
                p.rect_filled(
                    Rect::from_center_size(Pos2::new(rect.left() + 10.0 + (i as f32 + 0.5) * bw, c.y), Vec2::new(bw - 3.0, h * fh * 0.78)),
                    2.0,
                    col,
                );
            }
        }
        "stylize_glow" => {
            for (r, a) in [(0.48, 32), (0.36, 68), (0.24, 130)] {
                p.circle_filled(c, s * r, Color32::from_rgba_unmultiplied(52, 211, 153, a));
            }
            p.circle_filled(c, s * 0.14, white);
        }
        "stylize_halftone" => {
            let cols = 7;
            let rows = 4;
            for ix in 0..cols {
                for iy in 0..rows {
                    let fx = (ix as f32 + 0.5) / cols as f32;
                    let fy = (iy as f32 + 0.5) / rows as f32;
                    let r = 1.6 + fx * 3.8;
                    p.circle_filled(Pos2::new(rect.left() + fx * w, rect.top() + fy * h), r, mint);
                }
            }
        }
        "stylize_inner_glow" => {
            let box_r = Rect::from_center_size(c, Vec2::new(w * 0.68, h * 0.68));
            p.rect_filled(box_r, 6.0, emerald);
            p.rect_filled(box_r.shrink(3.5), 4.0, Color32::from_rgb(0x13, 0x3D, 0x32));
            p.rect_filled(box_r.shrink(8.0), 3.0, base_bg);
        }
        "stylize_long_shadow" => {
            let box_r = Rect::from_center_size(Pos2::new(c.x - 10.0, c.y - 8.0), Vec2::splat(24.0));
            let sh = vec![
                box_r.right_top(),
                box_r.right_bottom(),
                box_r.left_bottom(),
                Pos2::new(rect.right(), rect.bottom()),
                Pos2::new(rect.right(), rect.bottom() - 26.0),
            ];
            p.add(egui::Shape::convex_polygon(sh, Color32::from_rgb(0x06, 0x38, 0x2A), Stroke::NONE));
            p.rect_filled(box_r, 3.0, mint);
        }
        "stylize_rgb_split" => {
            p.circle_filled(Pos2::new(c.x - 10.0, c.y), s * 0.25, Color32::from_rgba_unmultiplied(239, 68, 68, 210));
            p.circle_filled(c, s * 0.25, Color32::from_rgba_unmultiplied(16, 185, 129, 210));
            p.circle_filled(Pos2::new(c.x + 10.0, c.y), s * 0.25, Color32::from_rgba_unmultiplied(56, 189, 248, 210));
        }
        "stylize_scanlines" => {
            p.circle_filled(c, s * 0.34, emerald);
            let mut y = rect.top() + 2.0;
            while y < rect.bottom() {
                p.line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)], Stroke::new(2.0, Color32::from_black_alpha(170)));
                y += 5.0;
            }
        }

        // ─── PROCEDURAL (8) ──────────────────────────────────────────────
        "proc_checkerboard" => {
            paint_mini_checker(p, rect, 11.0, Color32::from_rgb(0x16, 0x1D, 0x23), Color32::from_rgb(0x3B, 0x4A, 0x56));
        }
        "proc_fbm" => {
            let blobs = [
                (-18.0, -6.0, 26.0, 55), (10.0, -10.0, 24.0, 75), (-2.0, 12.0, 28.0, 60),
                (22.0, 8.0, 22.0, 50), (0.0, 0.0, 18.0, 110),
            ];
            for (dx, dy, r, a) in blobs {
                p.circle_filled(Pos2::new(c.x + dx, c.y + dy), r, Color32::from_rgba_unmultiplied(148, 210, 195, a));
            }
        }
        "proc_gradient_overlay" => {
            let steps = 14;
            let sw = w / steps as f32;
            for i in 0..steps {
                let t = i as f32 / (steps - 1) as f32;
                let col = Color32::from_rgb(
                    (16.0 + (167.0 - 16.0) * t) as u8,
                    (185.0 + (139.0 - 185.0) * t) as u8,
                    (129.0 + (250.0 - 129.0) * t) as u8,
                );
                p.rect_filled(Rect::from_min_size(Pos2::new(rect.left() + i as f32 * sw, rect.top()), Vec2::new(sw + 0.6, h)), 0.0, col);
            }
        }
        "proc_grid" => {
            let step = 14.0;
            let mut x = rect.left() + step;
            while x < rect.right() {
                p.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], Stroke::new(1.0, emerald));
                x += step;
            }
            let mut y = rect.top() + step;
            while y < rect.bottom() {
                p.line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)], Stroke::new(1.0, emerald));
                y += step;
            }
        }
        "proc_noise" => {
            let cs = 4.0;
            let cols = (w / cs).ceil() as i32;
            let rows = (h / cs).ceil() as i32;
            for ix in 0..cols {
                for iy in 0..rows {
                    let v = ((ix * 97 + iy * 53 + ix * iy * 7) % 180 + 30) as u8;
                    p.rect_filled(
                        Rect::from_min_size(Pos2::new(rect.left() + ix as f32 * cs, rect.top() + iy as f32 * cs), Vec2::splat(cs)),
                        0.0,
                        Color32::from_gray(v),
                    );
                }
            }
        }
        "proc_radial_rays" => {
            for i in 0..10 {
                let a0 = i as f32 * TAU / 10.0;
                let a1 = a0 + TAU / 20.0;
                let tri = vec![c, c + Vec2::angled(a0) * w, c + Vec2::angled(a1) * w];
                p.add(egui::Shape::convex_polygon(tri, emerald.gamma_multiply(0.85), Stroke::NONE));
            }
            p.circle_filled(c, 5.0, white);
        }
        "proc_starfield" => {
            p.rect_filled(rect, 0.0, Color32::from_rgb(0x07, 0x0A, 0x10));
            for i in 0..24 {
                let fx = ((i * 43 + 11) % 97) as f32 / 97.0;
                let fy = ((i * 71 + 7) % 89) as f32 / 89.0;
                let pt = Pos2::new(rect.left() + fx * w, rect.top() + fy * h);
                let r = if i % 6 == 0 { 2.0 } else { 1.0 };
                p.circle_filled(pt, r, white);
                if i % 9 == 0 {
                    p.line_segment([Pos2::new(pt.x - 4.0, pt.y), Pos2::new(pt.x + 4.0, pt.y)], Stroke::new(0.8, mint));
                    p.line_segment([Pos2::new(pt.x, pt.y - 4.0), Pos2::new(pt.x, pt.y + 4.0)], Stroke::new(0.8, mint));
                }
            }
        }
        "proc_stripes" => {
            let mut x = rect.left() - h;
            let sw = 12.0;
            while x < rect.right() + h {
                let poly = vec![
                    Pos2::new(x, rect.bottom()),
                    Pos2::new(x + sw, rect.bottom()),
                    Pos2::new(x + sw + h * 0.7, rect.top()),
                    Pos2::new(x + h * 0.7, rect.top()),
                ];
                p.add(egui::Shape::convex_polygon(poly, emerald, Stroke::NONE));
                x += sw * 2.0;
            }
        }

        // ─── MATTE (7) ───────────────────────────────────────────────────
        "matte_chroma_key" => {
            paint_mini_checker(p, rect, 8.0, Color32::from_rgb(0x1E, 0x25, 0x2B), Color32::from_rgb(0x34, 0x3E, 0x47));
            p.circle_filled(c, s * 0.30, Color32::from_rgb(0x16, 0xA3, 0x4A));
            p.circle_stroke(c, s * 0.30, Stroke::new(1.5, white));
        }
        "matte_feather" => {
            paint_mini_checker(p, rect, 8.0, Color32::from_rgb(0x1E, 0x25, 0x2B), Color32::from_rgb(0x34, 0x3E, 0x47));
            for i in 0..8 {
                let fx = i as f32 / 8.0;
                let a = (255.0 * (1.0 - fx)) as u8;
                p.rect_filled(
                    Rect::from_min_size(Pos2::new(rect.left() + w * (0.28 + fx * 0.44), rect.top()), Vec2::new(w * 0.06, h)),
                    0.0,
                    Color32::from_rgba_unmultiplied(16, 185, 129, a),
                );
            }
            p.rect_filled(Rect::from_min_size(rect.min, Vec2::new(w * 0.29, h)), 0.0, emerald);
        }
        "matte_invert_alpha" => {
            paint_mini_checker(p, rect, 8.0, Color32::from_rgb(0x1E, 0x25, 0x2B), Color32::from_rgb(0x34, 0x3E, 0x47));
            p.rect_stroke(Rect::from_center_size(c, Vec2::new(w * 0.62, h * 0.64)), 6.0, Stroke::new(10.0, emerald), egui::StrokeKind::Outside);
        }
        "matte_linear_wipe" => {
            paint_mini_checker(p, rect, 8.0, Color32::from_rgb(0x1E, 0x25, 0x2B), Color32::from_rgb(0x34, 0x3E, 0x47));
            let poly = vec![
                rect.min,
                Pos2::new(rect.left() + w * 0.60, rect.top()),
                Pos2::new(rect.left() + w * 0.40, rect.bottom()),
                rect.left_bottom(),
            ];
            p.add(egui::Shape::convex_polygon(poly, emerald, Stroke::NONE));
            p.line_segment(
                [Pos2::new(rect.left() + w * 0.60, rect.top()), Pos2::new(rect.left() + w * 0.40, rect.bottom())],
                Stroke::new(2.0, white),
            );
        }
        "matte_luma_key" => {
            paint_mini_checker(p, rect, 8.0, Color32::from_rgb(0x1E, 0x25, 0x2B), Color32::from_rgb(0x34, 0x3E, 0x47));
            p.circle_filled(c, s * 0.30, white);
            p.circle_filled(Pos2::new(c.x + 8.0, c.y - 4.0), s * 0.24, Color32::from_rgb(0x18, 0x1E, 0x24));
        }
        "matte_radial_wipe" => {
            paint_mini_checker(p, rect, 8.0, Color32::from_rgb(0x1E, 0x25, 0x2B), Color32::from_rgb(0x34, 0x3E, 0x47));
            let mut wedge = vec![c];
            let r = s * 0.42;
            for i in 0..=18 {
                let a = -PI * 0.5 + (i as f32 / 18.0) * TAU * 0.65;
                wedge.push(c + Vec2::angled(a) * r);
            }
            p.add(egui::Shape::convex_polygon(wedge, emerald, Stroke::new(1.5, white)));
        }
        "matte_star_wipe" => {
            paint_mini_checker(p, rect, 8.0, Color32::from_rgb(0x1E, 0x25, 0x2B), Color32::from_rgb(0x34, 0x3E, 0x47));
            let star: Vec<Pos2> = (0..10)
                .map(|i| {
                    let a = -PI * 0.5 + i as f32 * TAU / 10.0;
                    let r = if i % 2 == 0 { s * 0.36 } else { s * 0.16 };
                    c + Vec2::angled(a) * r
                })
                .collect();
            p.add(egui::Shape::convex_polygon(star, emerald, Stroke::new(1.2, white)));
        }

        // ─── REPEAT (4) ──────────────────────────────────────────────────
        "repeat_echo" => {
            for i in 0..4 {
                let t = i as f32 / 3.0;
                let off = (t - 0.5) * 34.0;
                let a = (60.0 + t * 195.0) as u8;
                p.circle_filled(
                    Pos2::new(c.x + off, c.y - off * 0.32),
                    s * 0.22,
                    Color32::from_rgba_unmultiplied(52, 211, 153, a),
                );
            }
        }
        "repeat_linear" => {
            for i in 0..4 {
                let x = rect.left() + 14.0 + i as f32 * ((w - 28.0) / 3.0);
                p.rect_filled(Rect::from_center_size(Pos2::new(x, c.y), Vec2::new(13.0, s * 0.48)), 3.0, mint);
            }
        }
        "repeat_mirror" => {
            p.line_segment([Pos2::new(c.x, rect.top() + 4.0), Pos2::new(c.x, rect.bottom() - 4.0)], Stroke::new(1.5, white));
            let l_chev = vec![Pos2::new(c.x - 28.0, c.y), Pos2::new(c.x - 6.0, c.y - 18.0), Pos2::new(c.x - 6.0, c.y + 18.0)];
            let r_chev = vec![Pos2::new(c.x + 28.0, c.y), Pos2::new(c.x + 6.0, c.y - 18.0), Pos2::new(c.x + 6.0, c.y + 18.0)];
            p.add(egui::Shape::convex_polygon(l_chev, emerald, Stroke::NONE));
            p.add(egui::Shape::convex_polygon(r_chev, mint, Stroke::NONE));
        }
        "repeat_radial" => {
            p.circle_stroke(c, s * 0.28, Stroke::new(1.0, pal.border_strong));
            for i in 0..8 {
                let a = i as f32 * TAU / 8.0;
                p.circle_filled(c + Vec2::angled(a) * (s * 0.28), 4.2, mint);
            }
        }

        // ─── UTILITY / OTHER (8) ─────────────────────────────────────────
        "util_channel_remap_rgb" => {
            p.rect_filled(Rect::from_center_size(Pos2::new(c.x - 15.0, c.y - 6.0), Vec2::splat(22.0)), 4.0, coral);
            p.rect_filled(Rect::from_center_size(Pos2::new(c.x, c.y + 7.0), Vec2::splat(22.0)), 4.0, emerald);
            p.rect_filled(Rect::from_center_size(Pos2::new(c.x + 15.0, c.y - 6.0), Vec2::splat(22.0)), 4.0, sky);
            p.line_segment([Pos2::new(c.x - 10.0, c.y - 6.0), Pos2::new(c.x + 10.0, c.y - 6.0)], Stroke::new(1.5, white));
        }
        "util_channel_remap_hsv" => {
            let cols = [coral, amber, emerald, sky, violet];
            let bw = (w - 16.0) / cols.len() as f32;
            for (i, &col) in cols.iter().enumerate() {
                p.rect_filled(
                    Rect::from_min_size(Pos2::new(rect.left() + 8.0 + i as f32 * bw, rect.top() + 14.0), Vec2::new(bw - 2.0, h - 28.0)),
                    3.0,
                    col,
                );
            }
            p.line_segment([Pos2::new(rect.left() + 8.0, c.y), Pos2::new(rect.right() - 8.0, c.y)], Stroke::new(1.4, white));
        }
        "util_copy_background" => {
            paint_mini_checker(p, rect, 9.0, Color32::from_rgb(0x16, 0x1E, 0x24), Color32::from_rgb(0x28, 0x35, 0x40));
            let glass = Rect::from_center_size(c, Vec2::new(w * 0.56, h * 0.64));
            p.rect_filled(glass, 7.0, Color32::from_rgba_unmultiplied(16, 185, 129, 72));
            p.rect_stroke(glass, 7.0, Stroke::new(1.6, mint), egui::StrokeKind::Inside);
        }
        "util_magnify_background" => {
            let step = 10.0;
            let mut x = rect.left();
            while x <= rect.right() {
                p.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], Stroke::new(0.8, pal.border_strong));
                x += step;
            }
            let mut y = rect.top();
            while y <= rect.bottom() {
                p.line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)], Stroke::new(0.8, pal.border_strong));
                y += step;
            }
            p.circle_filled(Pos2::new(c.x - 4.0, c.y - 2.0), s * 0.30, Color32::from_rgb(0x10, 0x2B, 0x24));
            p.circle_stroke(Pos2::new(c.x - 4.0, c.y - 2.0), s * 0.30, Stroke::new(2.0, mint));
            p.line_segment([Pos2::new(c.x + 11.0, c.y + 13.0), Pos2::new(c.x + 22.0, c.y + 24.0)], Stroke::new(3.0, white));
        }
        "util_fill_behind" => {
            p.rect_filled(rect, 0.0, Color32::from_rgb(0x0D, 0x35, 0x2B));
            p.rect_filled(rect.shrink2(Vec2::new(8.0, 0.0)), 0.0, Color32::from_rgba_unmultiplied(16, 185, 129, 65));
            let fg = Rect::from_center_size(c, Vec2::new(w * 0.42, h * 0.86));
            p.rect_filled(fg, 3.0, mint);
            p.rect_stroke(fg, 3.0, Stroke::new(1.4, white), egui::StrokeKind::Inside);
        }
        "util_echo_keyframes" => {
            for i in 0..4 {
                let t = i as f32 / 3.0;
                let x = rect.left() + 24.0 + t * (w - 48.0);
                let y = c.y + ((t - 0.5) * PI).sin() * -12.0;
                let a = (55.0 + t * 200.0) as u8;
                p.add(egui::Shape::convex_polygon(
                    vec![Pos2::new(x, y - 9.0), Pos2::new(x + 9.0, y), Pos2::new(x, y + 9.0), Pos2::new(x - 9.0, y)],
                    Color32::from_rgba_unmultiplied(52, 211, 153, a),
                    Stroke::new(1.0, Color32::from_rgba_unmultiplied(240, 245, 244, a)),
                ));
            }
        }
        "util_time_quantization" => {
            let mut pts = Vec::new();
            for i in 0..4 {
                let x0 = rect.left() + 12.0 + i as f32 * ((w - 24.0) / 4.0);
                let x1 = rect.left() + 12.0 + (i + 1) as f32 * ((w - 24.0) / 4.0);
                let y = rect.bottom() - 14.0 - i as f32 * 13.0;
                pts.push(Pos2::new(x0, y));
                pts.push(Pos2::new(x1, y));
            }
            p.add(egui::Shape::line(pts, Stroke::new(2.4, mint)));
        }
        "util_parenting_helper" => {
            let parent = Pos2::new(c.x - 20.0, c.y);
            let child = Pos2::new(c.x + 20.0, c.y);
            p.line_segment([parent, child], Stroke::new(1.8, pal.text_muted));
            p.rect_filled(Rect::from_center_size(parent, Vec2::splat(20.0)), 4.0, emerald);
            p.rect_stroke(Rect::from_center_size(child, Vec2::splat(16.0)), 3.0, Stroke::new(2.0, sky), egui::StrokeKind::Inside);
        }

        // Fallback grouped by category if custom effects are added later
        _ => match cat {
            EffectCategory::Color => {
                let third = w / 3.0;
                p.rect_filled(Rect::from_min_size(rect.min, Vec2::new(third, h)), 0.0, emerald);
                p.rect_filled(Rect::from_min_size(Pos2::new(rect.left() + third, rect.top()), Vec2::new(third, h)), 0.0, amber);
                p.rect_filled(Rect::from_min_size(Pos2::new(rect.left() + third * 2.0, rect.top()), Vec2::new(third, h)), 0.0, coral);
            }
            EffectCategory::Blur => {
                for (r, a) in [(0.42, 45), (0.30, 105), (0.18, 220)] {
                    p.circle_filled(c, s * r, Color32::from_rgba_unmultiplied(16, 185, 129, a));
                }
            }
            EffectCategory::Distort => {
                let pts: Vec<Pos2> = (0..=16)
                    .map(|i| {
                        let t = i as f32 / 16.0;
                        Pos2::new(rect.left() + 6.0 + t * (w - 12.0), c.y + (t * TAU * 1.5).sin() * h * 0.26)
                    })
                    .collect();
                p.add(egui::Shape::line(pts, Stroke::new(2.0, mint)));
            }
            EffectCategory::Transform => {
                p.rect_stroke(Rect::from_center_size(c, Vec2::splat(s * 0.48)), 2.0, Stroke::new(1.5, pal.text_muted), egui::StrokeKind::Inside);
                p.rect_stroke(Rect::from_center_size(Pos2::new(c.x + 8.0, c.y - 4.0), Vec2::splat(s * 0.48)), 2.0, Stroke::new(1.5, mint), egui::StrokeKind::Inside);
            }
            EffectCategory::Stylize => {
                p.circle_filled(Pos2::new(c.x - 6.0, c.y), s * 0.24, coral);
                p.circle_filled(Pos2::new(c.x + 6.0, c.y), s * 0.24, mint);
            }
            EffectCategory::Procedural => {
                paint_mini_checker(p, rect, 10.0, pal.bg_panel, pal.border_strong);
            }
            EffectCategory::Matte => {
                paint_mini_checker(p, rect, 8.0, pal.checker_dark, pal.checker_light);
                p.rect_filled(Rect::from_min_size(rect.min, Vec2::new(w * 0.5, h)), 0.0, emerald);
            }
            _ => {
                for i in 0..3 {
                    let off = (i as f32 - 1.0) * 14.0;
                    p.rect_filled(
                        Rect::from_center_size(Pos2::new(c.x + off, c.y), Vec2::new(11.0, s * 0.52)),
                        2.0,
                        Color32::from_rgba_unmultiplied(16, 185, 129, 90 + i * 75),
                    );
                }
            }
        },
    }
}

/// Locates `assets/effects` relative to the executable or workspace directory.
pub fn discover_effect_registry() -> EffectRegistry {
    let candidates = [
        std::path::PathBuf::from("assets/effects"),
        std::path::PathBuf::from("../../assets/effects"),
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("assets/effects")))
            .unwrap_or_default(),
    ];
    for dir in candidates {
        if dir.is_dir() {
            if let Ok(reg) = EffectRegistry::load_from_dir(&dir) {
                if !reg.is_empty() {
                    return reg;
                }
            }
        }
    }
    EffectRegistry::default()
}
