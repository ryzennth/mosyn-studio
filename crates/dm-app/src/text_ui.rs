//! Editorial Typography panel & searchable Font Browser (Imported vs System fonts)
//! with live font preview, `.ttf`/`.otf` import, and delete support.

use std::sync::Arc;

use dm_core::{
    Color, Keyable, Keyframe, SceneElement, StyledTextAlign, TextBoxMode, TextCaseTransform,
    TextVerticalAlign, TypewriterUnit,
};
use dm_storage::{FontCategory, FontEntry};
use egui::{self, Color32, FontData, FontDefinitions, FontFamily, RichText, Stroke, Vec2};

use crate::icons::{self, code};
use crate::state::{AnimProp, EditorController, EyedropperTarget, FontBrowserTab, InspectorTab};
use crate::theme::{radius, Palette};

/// Renders the Editorial Typography panel when a `Text` layer is selected.
/// Returns an undo command label if any property changed.
pub fn show_text_editor_panel(
    ctrl: &mut EditorController,
    after: &mut SceneElement,
    local_t: f64,
    pal: Palette,
    ui: &mut egui::Ui,
    jump_req: &mut Option<(AnimProp, bool)>,
) -> Option<&'static str> {
    let mut edit_label: Option<&'static str> = None;
    let Some(txt) = after.text.as_mut() else {
        return None;
    };

    // 1. Multiline text content (Space, J/K/L, Del automatically disabled while focused)
    ui.label(RichText::new("Content").small().color(pal.text_muted));
    if ui
        .add(
            egui::TextEdit::multiline(&mut txt.content)
                .desired_rows(3)
                .desired_width(ui.available_width())
                .hint_text("Type editorial headline or paragraph..."),
        )
        .changed()
    {
        edit_label = Some("Edit Text Content");
    }

    ui.add_space(8.0);

    // 2. Font Family (via Font Browser) & Style / Weight
    // Strictly bounded proportional row so long font/style names (e.g. "Angsana New" / "Gras Italique")
    // never push Panel::right wider or squeeze the center GPU canvas.
    ui.horizontal(|ui| {
        ui.label(RichText::new("Font").small().color(pal.text_muted));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icons::icon_text_button(
                ui,
                code::FOLDER_OPEN,
                "Browse",
                "Open Font Browser (Built-in OFL, Imported & System fonts)",
            )
            .clicked()
            {
                ctrl.font_browser_open = true;
                ctrl.font_browser_just_opened = true;
            }
        });
    });

    let row_w = ui.available_width().max(160.0);
    let gap = 6.0;
    let family_w = ((row_w - gap) * 0.60).max(80.0);
    let style_w = (row_w - gap - family_w).max(60.0);
    let cur_family = if txt.font_family.is_empty() {
        "Default"
    } else {
        &txt.font_family
    };
    let full_style = txt.font_style.clone();
    let family_short = truncate_ellipsis(cur_family, 18);
    let style_short = truncate_ellipsis(&full_style, 13);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        let btn = egui::Button::new(RichText::new(&family_short).strong().size(12.5))
            .truncate()
            .corner_radius(6.0);
        if ui
            .add_sized(Vec2::new(family_w, 28.0), btn)
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("{cur_family} (click to change font)"))
            .clicked()
        {
            ctrl.font_browser_open = true;
            ctrl.font_browser_just_opened = true;
        }

        let styles = ctrl.font_manager.styles_for_family(&txt.font_family);
        let combo_resp = egui::ComboBox::from_id_salt("txt_font_style")
            .width(style_w)
            .truncate()
            .selected_text(style_short)
            .show_ui(ui, |ui| {
                for st in &styles {
                    if ui.selectable_value(&mut txt.font_style, st.clone(), st).clicked() {
                        edit_label = Some("Change Font Style");
                    }
                }
            });
        combo_resp
            .response
            .on_hover_text(format!("Style: {full_style}"));
    });

    ui.add_space(8.0);
    ui.separator();

    // 3. Keyframeable metrics: Size · Line Height · Tracking · Word Spacing
    let mut size_val = txt.size.evaluate(local_t);
    if metric_kf_row(
        ui,
        "Font Size",
        has_kf_at(&txt.size, local_t),
        AnimProp::TextSize,
        pal,
        jump_req,
        ctrl,
    ) {
        toggle_kf(&mut txt.size, size_val, local_t);
        edit_label = Some("Toggle Font Size Keyframe");
    }
    if ui
        .add(egui::Slider::new(&mut size_val, 8.0..=280.0).suffix(" px"))
        .changed()
    {
        set_val(&mut txt.size, size_val, local_t);
        edit_label = Some("Edit Font Size");
    }

    let mut lh_val = txt.line_height.evaluate(local_t);
    if metric_kf_row(
        ui,
        "Line Height",
        has_kf_at(&txt.line_height, local_t),
        AnimProp::TextLineHeight,
        pal,
        jump_req,
        ctrl,
    ) {
        toggle_kf(&mut txt.line_height, lh_val, local_t);
        edit_label = Some("Toggle Line Height Keyframe");
    }
    if ui
        .add(egui::Slider::new(&mut lh_val, 0.6..=3.0).step_by(0.02))
        .changed()
    {
        set_val(&mut txt.line_height, lh_val, local_t);
        txt.line_spacing = lh_val;
        edit_label = Some("Edit Line Height");
    }

    let mut trk_val = txt.tracking.evaluate(local_t);
    if metric_kf_row(
        ui,
        "Tracking",
        has_kf_at(&txt.tracking, local_t),
        AnimProp::TextTracking,
        pal,
        jump_req,
        ctrl,
    ) {
        toggle_kf(&mut txt.tracking, trk_val, local_t);
        edit_label = Some("Toggle Tracking Keyframe");
    }
    if ui
        .add(egui::Slider::new(&mut trk_val, -20.0..=60.0).suffix(" px"))
        .changed()
    {
        set_val(&mut txt.tracking, trk_val, local_t);
        txt.letter_spacing = trk_val;
        edit_label = Some("Edit Tracking");
    }

    ui.horizontal(|ui| {
        ui.label(RichText::new("Word Spacing").small().color(pal.text_muted));
        if ui
            .add(
                egui::DragValue::new(&mut txt.word_spacing)
                    .range(-30.0..=100.0)
                    .speed(0.5)
                    .suffix(" px"),
            )
            .changed()
        {
            edit_label = Some("Edit Word Spacing");
        }
    });

    ui.add_space(6.0);

    // 4. Case Transform
    ui.label(RichText::new("Case Transform").small().color(pal.text_muted));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (lbl, mode, tip) in [
            ("None", TextCaseTransform::None, "Original casing"),
            ("AA", TextCaseTransform::Uppercase, "UPPERCASE"),
            ("aa", TextCaseTransform::Lowercase, "lowercase"),
            ("Aa", TextCaseTransform::TitleCase, "Title Case"),
        ] {
            let active = txt.case_transform == mode;
            let mut btn = egui::Button::new(
                RichText::new(lbl).color(if active { Color32::WHITE } else { pal.text_primary }),
            )
            .min_size(Vec2::new(50.0, 24.0))
            .corner_radius(5.0);
            if active {
                btn = btn.fill(pal.accent_fill).stroke(Stroke::NONE);
            }
            if ui.add(btn).on_hover_text(tip).clicked() {
                txt.case_transform = mode;
                edit_label = Some("Change Text Case");
            }
        }
    });

    ui.add_space(6.0);

    // 5. Alignment (Horizontal + Vertical) & Text Box Mode
    ui.horizontal(|ui| {
        ui.label(RichText::new("H-Align").small().color(pal.text_muted));
        for (lbl, a) in [
            ("Left", StyledTextAlign::Left),
            ("Center", StyledTextAlign::Center),
            ("Right", StyledTextAlign::Right),
        ] {
            if ui.selectable_label(txt.align == a, lbl).clicked() {
                txt.align = a;
                edit_label = Some("Change Text Alignment");
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new("V-Align").small().color(pal.text_muted));
        for (lbl, va) in [
            ("Top", TextVerticalAlign::Top),
            ("Middle", TextVerticalAlign::Middle),
            ("Bottom", TextVerticalAlign::Bottom),
        ] {
            if ui.selectable_label(txt.v_align == va, lbl).clicked() {
                txt.v_align = va;
                edit_label = Some("Change Vertical Alignment");
            }
        }
    });

    ui.horizontal(|ui| {
        ui.label(RichText::new("Box").small().color(pal.text_muted));
        if ui
            .selectable_label(txt.box_mode == TextBoxMode::AutoWidth, "Auto Width")
            .clicked()
        {
            txt.box_mode = TextBoxMode::AutoWidth;
            edit_label = Some("Change Text Box Mode");
        }
        if ui
            .selectable_label(txt.box_mode == TextBoxMode::ParagraphBox, "Paragraph Box")
            .clicked()
        {
            txt.box_mode = TextBoxMode::ParagraphBox;
            edit_label = Some("Change Text Box Mode");
        }
    });
    if txt.box_mode == TextBoxMode::ParagraphBox
        && ui
            .add(egui::Slider::new(&mut txt.box_width, 120.0..=1800.0).text("Width").suffix(" px"))
            .changed()
    {
        edit_label = Some("Edit Text Box Width");
    }

    ui.add_space(6.0);
    ui.separator();

    // 6. Background Highlight / Pill
    egui::CollapsingHeader::new(RichText::new("Background Highlight / Pill").strong())
        .default_open(txt.bg_highlight_enabled)
        .show(ui, |ui| {
            if ui.checkbox(&mut txt.bg_highlight_enabled, "Enable Pill").changed() {
                edit_label = Some("Toggle Text Pill");
            }
            if txt.bg_highlight_enabled {
                ui.horizontal(|ui| {
                    ui.label("Color");
                    let mut rgba = [
                        (txt.bg_highlight_color.r.clamp(0.0, 1.0) * 255.0).round() as u8,
                        (txt.bg_highlight_color.g.clamp(0.0, 1.0) * 255.0).round() as u8,
                        (txt.bg_highlight_color.b.clamp(0.0, 1.0) * 255.0).round() as u8,
                        (txt.bg_highlight_color.a.clamp(0.0, 1.0) * 255.0).round() as u8,
                    ];
                    if ui.color_edit_button_srgba_unmultiplied(&mut rgba).changed() {
                        txt.bg_highlight_color = Color::rgba(
                            f32::from(rgba[0]) / 255.0,
                            f32::from(rgba[1]) / 255.0,
                            f32::from(rgba[2]) / 255.0,
                            f32::from(rgba[3]) / 255.0,
                        );
                        edit_label = Some("Edit Pill Color");
                    }
                    let active = ctrl.eyedropper_active == Some(EyedropperTarget::TextBgPillColor);
                    if icons::icon_toggle(
                        ui,
                        code::PIPETTE,
                        13.0,
                        active,
                        pal.accent_fill,
                        "Eyedropper: pick text pill color from canvas",
                    )
                    .clicked()
                    {
                        ctrl.eyedropper_active = if active {
                            None
                        } else {
                            Some(EyedropperTarget::TextBgPillColor)
                        };
                    }
                });
                if ui
                    .add(egui::Slider::new(&mut txt.bg_highlight_pad_x, 0.0..=120.0).text("Pad X"))
                    .changed()
                {
                    edit_label = Some("Edit Pill Padding");
                }
                if ui
                    .add(egui::Slider::new(&mut txt.bg_highlight_pad_y, 0.0..=80.0).text("Pad Y"))
                    .changed()
                {
                    edit_label = Some("Edit Pill Padding");
                }
                if ui
                    .add(egui::Slider::new(&mut txt.bg_highlight_radius, 0.0..=80.0).text("Radius"))
                    .changed()
                {
                    edit_label = Some("Edit Pill Radius");
                }
            }
        });

    // 7. Typewriter / Range Reveal
    egui::CollapsingHeader::new(RichText::new("Typewriter / Reveal").strong())
        .default_open(txt.typewriter_enabled)
        .show(ui, |ui| {
            if ui
                .checkbox(&mut txt.typewriter_enabled, "Enable Reveal")
                .changed()
            {
                edit_label = Some("Toggle Typewriter");
            }
            if txt.typewriter_enabled {
                ui.horizontal(|ui| {
                    ui.label("Unit");
                    if ui
                        .selectable_label(txt.typewriter_unit == TypewriterUnit::Character, "Character")
                        .clicked()
                    {
                        txt.typewriter_unit = TypewriterUnit::Character;
                        edit_label = Some("Change Typewriter Unit");
                    }
                    if ui
                        .selectable_label(txt.typewriter_unit == TypewriterUnit::Word, "Word")
                        .clicked()
                    {
                        txt.typewriter_unit = TypewriterUnit::Word;
                        edit_label = Some("Change Typewriter Unit");
                    }
                });
                let mut s = txt.typewriter_start.evaluate(local_t);
                if ui
                    .add(egui::Slider::new(&mut s, 0.0..=1.0).text("Start"))
                    .changed()
                {
                    set_val(&mut txt.typewriter_start, s, local_t);
                    edit_label = Some("Edit Typewriter Start");
                }
                let mut e = txt.typewriter_end.evaluate(local_t);
                if ui
                    .add(egui::Slider::new(&mut e, 0.0..=1.0).text("End"))
                    .changed()
                {
                    set_val(&mut txt.typewriter_end, e, local_t);
                    edit_label = Some("Edit Typewriter End");
                }
            }
        });

    ui.add_space(8.0);
    ui.separator();
    ui.label(RichText::new("Editorial Accents").small().color(pal.text_muted));
    ui.horizontal(|ui| {
        if ui.small_button("Fill Color / Gradient").clicked() {
            ctrl.inspector_tab = InspectorTab::ColorFill;
        }
        if ui.small_button("Stroke / Shadow / Glow").clicked() {
            ctrl.inspector_tab = InspectorTab::BorderShadow;
        }
    });

    edit_label
}

/// Spacious 2-column floating modal Font Browser with curated OFL categories,
/// `All Built-in` default (clean, no OS font clutter), dedicated `Imported` tab,
/// `System` tab, live font preview, Favorites/Recent, and multi-file `.ttf`/`.otf` import.
pub fn show_font_browser(ctrl: &mut EditorController, ctx: &egui::Context) {
    if !ctrl.font_browser_open {
        return;
    }
    let pal = Palette::for_theme(ctrl.config.theme);
    let screen = ctx.content_rect();
    let modal_w = (screen.width() - 64.0).clamp(620.0, 820.0);
    let modal_h = (screen.height() - 64.0).clamp(440.0, 560.0);
    let just_opened = std::mem::take(&mut ctrl.font_browser_just_opened);

    let mut close_now = false;
    let mut pick_entry: Option<FontEntry> = None;
    let mut delete_id: Option<String> = None;
    let mut fav_toggle_id: Option<String> = None;
    let mut import_clicked = false;

    // Scrim backdrop; clicking outside closes modal
    egui::Area::new(egui::Id::unique("font_browser_backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let resp = ui.allocate_response(screen.size(), egui::Sense::click());
            ui.painter()
                .rect_filled(screen, 0.0, Color32::from_rgba_unmultiplied(6, 9, 12, 168));
            if resp.clicked() && !just_opened {
                close_now = true;
            }
        });

    let tabs: [(&str, FontBrowserTab, char, bool); 10] = [
        ("All Built-in", FontBrowserTab::AllBuiltin, code::LAYERS, false),
        ("Favorites", FontBrowserTab::Favorites, code::STAR, false),
        ("Recent", FontBrowserTab::Recent, code::ROTATE_CCW, false),
        ("Sans", FontBrowserTab::Sans, code::TYPE_ICON, true),
        ("Display", FontBrowserTab::Display, code::SPARKLES, false),
        ("Serif", FontBrowserTab::Serif, code::ITALIC, false),
        ("Script", FontBrowserTab::Script, code::PEN_TOOL, false),
        ("Mono", FontBrowserTab::Mono, code::KEYBOARD, false),
        ("Imported", FontBrowserTab::Imported, code::UPLOAD, true),
        ("System", FontBrowserTab::System, code::HARD_DRIVE, false),
    ];

    let tab_pool = |tab: FontBrowserTab| -> Vec<FontEntry> {
        match tab {
            FontBrowserTab::AllBuiltin => ctrl
                .font_manager
                .builtin
                .iter()
                .chain(ctrl.font_manager.imported.iter())
                .cloned()
                .collect(),
            FontBrowserTab::Favorites => ctrl
                .font_manager
                .imported
                .iter()
                .chain(ctrl.font_manager.builtin.iter())
                .chain(ctrl.font_manager.system.iter())
                .filter(|f| ctrl.config.favorite_fonts.iter().any(|id| id == &f.id))
                .cloned()
                .collect(),
            FontBrowserTab::Recent => {
                let mut out = Vec::new();
                for rid in &ctrl.config.recent_fonts {
                    if let Some(f) = ctrl.font_manager.find_by_id(rid) {
                        out.push(f.clone());
                    }
                }
                out
            }
            FontBrowserTab::Sans => ctrl
                .font_manager
                .builtin
                .iter()
                .filter(|f| f.category == FontCategory::Sans)
                .cloned()
                .collect(),
            FontBrowserTab::Display => ctrl
                .font_manager
                .builtin
                .iter()
                .filter(|f| f.category == FontCategory::Display)
                .cloned()
                .collect(),
            FontBrowserTab::Serif => ctrl
                .font_manager
                .builtin
                .iter()
                .filter(|f| f.category == FontCategory::Serif)
                .cloned()
                .collect(),
            FontBrowserTab::Script => ctrl
                .font_manager
                .builtin
                .iter()
                .filter(|f| f.category == FontCategory::Script)
                .cloned()
                .collect(),
            FontBrowserTab::Mono => ctrl
                .font_manager
                .builtin
                .iter()
                .filter(|f| f.category == FontCategory::Mono)
                .cloned()
                .collect(),
            FontBrowserTab::Imported => ctrl.font_manager.imported.clone(),
            FontBrowserTab::System => ctrl.font_manager.system.clone(),
        }
    };

    let q = ctrl.font_search.trim().to_lowercase();
    let entries: Vec<FontEntry> = tab_pool(ctrl.font_browser_tab)
        .into_iter()
        .filter(|f| {
            q.is_empty()
                || f.family.to_lowercase().contains(&q)
                || f.style.to_lowercase().contains(&q)
                || f.category.label().to_lowercase().contains(&q)
                || f.file_name.to_lowercase().contains(&q)
        })
        .collect();
    let tab_counts: [usize; 10] = [
        tab_pool(tabs[0].1).len(),
        tab_pool(tabs[1].1).len(),
        tab_pool(tabs[2].1).len(),
        tab_pool(tabs[3].1).len(),
        tab_pool(tabs[4].1).len(),
        tab_pool(tabs[5].1).len(),
        tab_pool(tabs[6].1).len(),
        tab_pool(tabs[7].1).len(),
        tab_pool(tabs[8].1).len(),
        tab_pool(tabs[9].1).len(),
    ];

    let active_label = tabs
        .iter()
        .find(|&&(_, t, _, _)| t == ctrl.font_browser_tab)
        .map(|&(l, _, _, _)| l)
        .unwrap_or("All Built-in");

    let sample_text = ctrl
        .primary_selection()
        .and_then(|id| ctrl.scene.element(id))
        .and_then(|el| el.text.as_ref())
        .map(|t| {
            let first = t.content.lines().next().unwrap_or("AaBbCc 123");
            if first.trim().is_empty() {
                "The quick brown fox 123".to_string()
            } else {
                first.chars().take(28).collect()
            }
        })
        .unwrap_or_else(|| "The quick brown fox 123".to_string());

    egui::Window::new("font_browser_modal")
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
                .corner_radius(radius::MODAL)
                .inner_margin(0.0),
        )
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;

            // 1. Header Bar
            let header_h = 54.0;
            let (hdr_rect, _) =
                ui.allocate_exact_size(Vec2::new(modal_w, header_h), egui::Sense::hover());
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

            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(hdr_rect.shrink2(Vec2::new(16.0, 11.0)))
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    ui.label(icons::glyph_colored(code::TYPE_ICON, 15.0, pal.accent_text));
                    ui.label(
                        RichText::new("Font Browser")
                            .strong()
                            .size(14.5)
                            .color(pal.text_primary),
                    );
                    let search_w = (modal_w - 390.0).clamp(160.0, 320.0);
                    let search_id = egui::Id::unique("font_browser_search_input");
                    let search_resp = ui.add(
                        egui::TextEdit::singleline(&mut ctrl.font_search)
                            .id(search_id)
                            .hint_text("Search font family or style...")
                            .desired_width(search_w),
                    );
                    if just_opened {
                        search_resp.request_focus();
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if icons::icon_button(ui, code::CLOSE, 14.5, "Close (Esc)").clicked() {
                            close_now = true;
                        }
                        if icons::primary_icon_button(
                            ui,
                            code::UPLOAD,
                            "Import Font",
                            pal.accent_fill,
                            "Import one or more .ttf / .otf font files (or drag & drop)",
                        )
                        .clicked()
                        {
                            import_clicked = true;
                        }
                    });
                },
            );

            // 2. Two-Column Body
            let body_h = modal_h - header_h;
            let sidebar_w = 178.0;
            let (body_rect, _) =
                ui.allocate_exact_size(Vec2::new(modal_w, body_h), egui::Sense::hover());
            let side_rect = egui::Rect::from_min_size(body_rect.min, Vec2::new(sidebar_w, body_h));
            let main_rect = egui::Rect::from_min_size(
                egui::Pos2::new(body_rect.left() + sidebar_w, body_rect.top()),
                Vec2::new(modal_w - sidebar_w, body_h),
            );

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

            // Left Sidebar categories with live counts
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(side_rect.shrink2(Vec2::new(8.0, 10.0)))
                    .layout(egui::Layout::top_down(egui::Align::Min)),
                |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (tab_idx, &(lbl, tab, ico, divider_before)) in tabs.iter().enumerate() {
                        if divider_before {
                            ui.add_space(5.0);
                            let (d, _) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 1.0),
                                egui::Sense::hover(),
                            );
                            ui.painter().line_segment(
                                [d.left_center(), d.right_center()],
                                Stroke::new(1.0, pal.border),
                            );
                            ui.add_space(5.0);
                        }
                        let active = ctrl.font_browser_tab == tab;
                        let count = tab_counts[tab_idx];
                        let (r, resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 29.0),
                            egui::Sense::click(),
                        );
                        let rp = ui.painter_at(r);
                        let fill = if active {
                            pal.accent_soft
                        } else if resp.hovered() {
                            pal.bg_hover
                        } else {
                            Color32::TRANSPARENT
                        };
                        rp.rect_filled(r, radius::CONTROL, fill);
                        if active {
                            rp.rect_filled(
                                egui::Rect::from_min_size(
                                    egui::Pos2::new(r.left(), r.top() + 6.0),
                                    Vec2::new(3.0, r.height() - 12.0),
                                ),
                                1.5,
                                pal.accent,
                            );
                        }
                        rp.text(
                            egui::Pos2::new(r.left() + 16.0, r.center().y),
                            egui::Align2::CENTER_CENTER,
                            ico.to_string(),
                            egui::FontId::new(12.5, icons::lucide_family()),
                            if active { pal.accent_text } else { pal.text_muted },
                        );
                        rp.text(
                            egui::Pos2::new(r.left() + 31.0, r.center().y),
                            egui::Align2::LEFT_CENTER,
                            lbl,
                            egui::FontId::proportional(12.2),
                            if active {
                                pal.accent_text
                            } else if resp.hovered() {
                                pal.text_primary
                            } else {
                                pal.text_secondary
                            },
                        );
                        let btxt = count.to_string();
                        let bgal = rp.layout_no_wrap(
                            btxt,
                            egui::FontId::monospace(10.5),
                            if active { pal.accent_text } else { pal.text_muted },
                        );
                        let bw = (bgal.size().x + 10.0).max(22.0);
                        let br = egui::Rect::from_min_size(
                            egui::Pos2::new(r.right() - bw - 6.0, r.center().y - 9.0),
                            Vec2::new(bw, 18.0),
                        );
                        rp.rect_filled(
                            br,
                            4.0,
                            if active {
                                Color32::from_rgba_unmultiplied(16, 185, 129, 36)
                            } else {
                                pal.bg_elevated
                            },
                        );
                        rp.galley(
                            egui::Pos2::new(
                                br.center().x - bgal.size().x * 0.5,
                                br.center().y - bgal.size().y * 0.5,
                            ),
                            bgal,
                            if active { pal.accent_text } else { pal.text_muted },
                        );
                        if resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            ctrl.font_browser_tab = tab;
                        }
                    }
                },
            );

            // Right scrollable font list
            let main_inner = main_rect.shrink2(Vec2::new(14.0, 12.0));
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(main_inner)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
                |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{active_label} ({})", entries.len()))
                                .strong()
                                .size(13.0)
                                .color(pal.text_primary),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new("Drop .ttf / .otf files onto window to import")
                                    .small()
                                    .color(pal.text_muted),
                            );
                        });
                    });
                    ui.add_space(8.0);

                    if entries.is_empty() {
                        ui.add_space(36.0);
                        ui.vertical_centered(|ui| {
                            let msg = match ctrl.font_browser_tab {
                                FontBrowserTab::Imported => {
                                    "No imported fonts yet. Click Import Font or drop a .ttf/.otf file."
                                }
                                FontBrowserTab::Favorites => {
                                    "No favorite fonts yet. Click the star on any font to pin it here."
                                }
                                FontBrowserTab::Recent => "No recently used fonts yet.",
                                FontBrowserTab::AllBuiltin if ctrl.font_manager.builtin.is_empty() => {
                                    "No built-in fonts found in assets/fonts/."
                                }
                                _ => "No fonts match your search.",
                            };
                            ui.label(RichText::new(msg).color(pal.text_muted));
                            if ctrl.font_browser_tab == FontBrowserTab::Imported {
                                ui.add_space(10.0);
                                if icons::primary_icon_button(
                                    ui,
                                    code::UPLOAD,
                                    "Import Font",
                                    pal.accent_fill,
                                    "Select .ttf or .otf fonts",
                                )
                                .clicked()
                                {
                                    import_clicked = true;
                                }
                            }
                        });
                        return;
                    }

                    egui::ScrollArea::vertical()
                        .id_salt("font_browser_list_scroll")
                        .auto_shrink([false, false])
                        .max_height(ui.available_height())
                        .show(ui, |ui| {
                            for entry in &entries {
                                let is_fav =
                                    ctrl.config.favorite_fonts.iter().any(|f| f == &entry.id);
                                if let Some(action) = font_row(
                                    ui,
                                    ctrl,
                                    ctx,
                                    entry,
                                    &sample_text,
                                    pal,
                                    entry.is_imported,
                                    is_fav,
                                ) {
                                    match action {
                                        FontRowAction::Select => pick_entry = Some(entry.clone()),
                                        FontRowAction::Delete => delete_id = Some(entry.id.clone()),
                                        FontRowAction::ToggleFav => {
                                            fav_toggle_id = Some(entry.id.clone());
                                        }
                                    }
                                }
                            }
                        });
                },
            );
        });

    if import_clicked {
        if let Some(paths) = rfd::FileDialog::new()
            .add_filter("Fonts", &["ttf", "otf"])
            .pick_files()
        {
            let mut ok_count = 0_usize;
            for p in paths {
                match ctrl.font_manager.import_font(&p) {
                    Ok(_) => ok_count += 1,
                    Err(e) => ctrl.status_message = format!("Font import rejected: {e}"),
                }
            }
            if ok_count > 0 {
                ctrl.font_browser_tab = FontBrowserTab::Imported;
                ctrl.status_message = format!("Imported {ok_count} font(s) into local library");
            }
        }
    }

    if let Some(fid) = fav_toggle_id {
        ctrl.config.toggle_favorite_font(&fid);
        ctrl.save_config();
    }

    if let Some(id) = delete_id {
        if let Err(e) = ctrl.font_manager.delete_imported(&id) {
            ctrl.status_message = format!("Font delete error: {e}");
        } else {
            ctrl.status_message = "Deleted imported font".to_string();
        }
    }

    if let Some(entry) = pick_entry {
        if let Some(sel_id) = ctrl.primary_selection() {
            if let Some(before) = ctrl.scene.element(sel_id).cloned() {
                let mut after = before.clone();
                if let Some(txt) = after.text.as_mut() {
                    txt.font_family = entry.family.clone();
                    txt.font_style = entry.style.clone();
                    ctrl.commit_element_edit("Change Font", before, after);
                    ctrl.config.push_recent_font(&entry.id);
                    ctrl.save_config();
                    ctrl.status_message = format!("Font set to {}", entry.display_label());
                }
            }
        }
        close_now = true;
    }

    if close_now {
        ctrl.font_browser_open = false;
    }
}

enum FontRowAction {
    Select,
    Delete,
    ToggleFav,
}

#[allow(clippy::too_many_arguments)]
fn font_row(
    ui: &mut egui::Ui,
    ctrl: &mut EditorController,
    ctx: &egui::Context,
    entry: &FontEntry,
    sample: &str,
    pal: Palette,
    allow_delete: bool,
    is_fav: bool,
) -> Option<FontRowAction> {
    let mut action = None;
    let preview_family = ensure_preview_font(ctrl, ctx, entry);

    egui::Frame::new()
        .fill(pal.bg_input)
        .stroke(Stroke::new(0.75, pal.border))
        .corner_radius(7.0)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let actions_w = if allow_delete { 126.0 } else { 94.0 };
                let text_w = (ui.available_width() - actions_w).max(120.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(text_w, 44.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.add(
                                egui::Label::new(
                                    RichText::new(entry.display_label()).strong().size(12.2),
                                )
                                .truncate(),
                            );
                            ui.label(
                                RichText::new(entry.category.label())
                                    .small()
                                    .color(pal.text_muted),
                            );
                        });
                        let mut preview = RichText::new(sample).size(18.0).color(pal.text_primary);
                        if let Some(fam) = preview_family {
                            preview = preview.family(fam);
                        }
                        ui.add(egui::Label::new(preview).truncate());
                    },
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if allow_delete
                        && icons::icon_button(ui, code::TRASH, 12.5, "Delete imported font").clicked()
                    {
                        action = Some(FontRowAction::Delete);
                    }
                    if ui
                        .add(
                            egui::Button::new("Use")
                                .fill(pal.accent_soft)
                                .stroke(Stroke::new(0.75, pal.accent))
                                .corner_radius(5.0),
                        )
                        .clicked()
                    {
                        action = Some(FontRowAction::Select);
                    }
                    if ui
                        .add(
                            egui::Button::new(icons::glyph_colored(
                                code::STAR,
                                12.5,
                                if is_fav {
                                    pal.keyframe_selected
                                } else {
                                    pal.text_disabled
                                },
                            ))
                            .frame(false),
                        )
                        .on_hover_text(if is_fav {
                            "Remove from Favorites"
                        } else {
                            "Add to Favorites"
                        })
                        .clicked()
                    {
                        action = Some(FontRowAction::ToggleFav);
                    }
                });
            });
        });
    ui.add_space(5.0);
    action
}

/// Lazily registers a small set of browsed fonts into `egui`'s font atlas for live preview.
fn ensure_preview_font(
    ctrl: &mut EditorController,
    ctx: &egui::Context,
    entry: &FontEntry,
) -> Option<FontFamily> {
    let fam_name = format!("preview:{}", entry.id);
    if ctrl.egui_preview_fonts.contains(&fam_name) {
        return Some(FontFamily::Name(fam_name.into()));
    }
    // Cap preview font atlas count so RAM stays low even when browsing 180 system fonts.
    if ctrl.egui_preview_fonts.len() >= 24 {
        return None;
    }
    let bytes = ctrl.font_manager.read_font_bytes(entry).ok()?;
    let mut defs = ctx.fonts(|_| FontDefinitions::default());
    // Re-use base fonts + Lucide + previously registered preview fonts cleanly via snapshot.
    if ctrl.preview_font_defs.is_none() {
        let mut base = FontDefinitions::default();
        icons::append_lucide_into(&mut base);
        ctrl.preview_font_defs = Some(base);
    }
    if let Some(stored) = ctrl.preview_font_defs.as_mut() {
        stored
            .font_data
            .insert(fam_name.clone(), Arc::new(FontData::from_owned(bytes)));
        stored.families.insert(
            FontFamily::Name(fam_name.clone().into()),
            vec![fam_name.clone()],
        );
        defs = stored.clone();
    }
    ctx.set_fonts(defs);
    ctrl.egui_preview_fonts.push(fam_name.clone());
    Some(FontFamily::Name(fam_name.into()))
}

fn metric_kf_row(
    ui: &mut egui::Ui,
    title: &str,
    is_keyed: bool,
    prop: AnimProp,
    pal: Palette,
    jump_req: &mut Option<(AnimProp, bool)>,
    ctrl: &mut EditorController,
) -> bool {
    let mut toggle = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).small().color(pal.text_muted));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if ui
                .add(
                    egui::Button::new(icons::glyph(code::CHEVRON_RIGHT, 11.0))
                        .min_size(Vec2::new(19.0, 18.0)),
                )
                .clicked()
            {
                *jump_req = Some((prop, true));
            }
            let kf_icon = if is_keyed {
                code::DIAMOND_MINUS
            } else {
                code::DIAMOND_PLUS
            };
            if ui
                .add(
                    egui::Button::new(icons::glyph_colored(
                        kf_icon,
                        11.5,
                        if is_keyed {
                            pal.bg_deep
                        } else {
                            pal.keyframe_idle
                        },
                    ))
                    .fill(if is_keyed {
                        pal.keyframe_selected
                    } else {
                        pal.bg_deep
                    })
                    .min_size(Vec2::new(22.0, 18.0)),
                )
                .clicked()
            {
                toggle = true;
            }
            if ui
                .add(
                    egui::Button::new(icons::glyph(code::CHEVRON_LEFT, 11.0))
                        .min_size(Vec2::new(19.0, 18.0)),
                )
                .clicked()
            {
                *jump_req = Some((prop, false));
            }
            let _ = ctrl;
        });
    });
    toggle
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

fn truncate_ellipsis(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        let trimmed: String = collected.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{trimmed}…")
    } else {
        collected
    }
}
