use dm_core::{Color, GradientFill, GradientStop, GradientType};
use egui::{self, Color32, Painter, Pos2, Rect, Sense, Stroke, Vec2};

/// Interactive HSV Color Picker with Hue Ring, Saturation/Value Square, Alpha Slider,
/// Hex input, and RGB/HSV numeric controls. Returns `true` when `color` changed.
pub fn show_color_picker(ui: &mut egui::Ui, id_salt: &str, color: &mut Color) -> bool {
    let mut changed = false;
    let (mut h, mut s, mut v, mut a) = color.to_hsv();

    // 1. Hue Ring + SV Square
    let size = 180.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let center = rect.center();
    let outer_r = size * 0.48;
    let inner_r = size * 0.37;

    let ring_resp = ui.interact(rect, ui.scope_id().with((id_salt, "hue_ring")), Sense::drag());
    let sv_half = inner_r * 0.68;
    let sv_rect = Rect::from_center_size(center, Vec2::splat(sv_half * 2.0));
    let sv_resp = ui.interact(sv_rect, ui.scope_id().with((id_salt, "sv_box")), Sense::click_and_drag());

    if sv_resp.dragged() || sv_resp.clicked() {
        if let Some(pos) = sv_resp.interact_pointer_pos() {
            s = ((pos.x - sv_rect.left()) / sv_rect.width()).clamp(0.0, 1.0);
            v = (1.0 - (pos.y - sv_rect.top()) / sv_rect.height()).clamp(0.0, 1.0);
            *color = Color::from_hsv(h, s, v, a);
            changed = true;
        }
    } else if ring_resp.dragged() {
        if let Some(pos) = ring_resp.interact_pointer_pos() {
            let d = pos - center;
            let dist = d.length();
            if dist >= inner_r - 8.0 && dist <= outer_r + 8.0 {
                h = d.y.atan2(d.x).to_degrees().rem_euclid(360.0);
                *color = Color::from_hsv(h, s, v, a);
                changed = true;
            }
        }
    }

    let painter = ui.painter_at(rect);
    paint_hue_ring(&painter, center, inner_r, outer_r);
    paint_sv_square(&painter, sv_rect, h);

    // Hue marker
    let hr = (inner_r + outer_r) * 0.5;
    let ha = h.to_radians();
    let h_pos = center + Vec2::new(ha.cos() * hr, ha.sin() * hr);
    painter.circle_stroke(h_pos, 6.0, Stroke::new(2.0, Color32::WHITE));

    // SV marker
    let sv_pos = Pos2::new(
        sv_rect.left() + s * sv_rect.width(),
        sv_rect.top() + (1.0 - v) * sv_rect.height(),
    );
    painter.circle_stroke(sv_pos, 5.0, Stroke::new(2.0, Color32::WHITE));
    painter.circle_stroke(sv_pos, 6.5, Stroke::new(1.0, Color32::BLACK));

    // 2. Alpha slider
    ui.add_space(6.0);
    if ui
        .add(egui::Slider::new(&mut a, 0.0..=1.0).text("Alpha"))
        .changed()
    {
        *color = Color::from_hsv(h, s, v, a);
        changed = true;
    }

    // 3. Swatch + Hex input
    ui.horizontal(|ui| {
        let preview = Color32::from_rgba_unmultiplied(
            (color.r.clamp(0.0, 1.0) * 255.0).round() as u8,
            (color.g.clamp(0.0, 1.0) * 255.0).round() as u8,
            (color.b.clamp(0.0, 1.0) * 255.0).round() as u8,
            (color.a.clamp(0.0, 1.0) * 255.0).round() as u8,
        );
        let (sw, _) = ui.allocate_exact_size(Vec2::new(36.0, 22.0), Sense::hover());
        ui.painter().rect_filled(sw, 4.0, preview);
        ui.painter().rect_stroke(sw, 4.0, Stroke::new(1.0, Color32::GRAY), egui::StrokeKind::Inside);

        let mut hex = color.to_hex();
        if ui
            .add(egui::TextEdit::singleline(&mut hex).desired_width(92.0))
            .lost_focus()
        {
            if let Ok(parsed) = Color::from_hex(&hex) {
                *color = parsed;
                changed = true;
            }
        }
    });

    // 4. Numeric RGB / HSV sliders
    ui.add_space(4.0);
    let mut r = color.r;
    let mut g = color.g;
    let mut b = color.b;
    ui.horizontal(|ui| {
        changed |= ui.add(egui::DragValue::new(&mut r).range(0.0..=1.0).speed(0.01).prefix("R:")).changed();
        changed |= ui.add(egui::DragValue::new(&mut g).range(0.0..=1.0).speed(0.01).prefix("G:")).changed();
        changed |= ui.add(egui::DragValue::new(&mut b).range(0.0..=1.0).speed(0.01).prefix("B:")).changed();
    });
    if changed {
        // Keep whichever model triggered last.
        let candidate = Color::rgba(r, g, b, a);
        if (candidate.r - color.r).abs() > 1e-5
            || (candidate.g - color.g).abs() > 1e-5
            || (candidate.b - color.b).abs() > 1e-5
        {
            *color = candidate;
        }
    }

    let mut hv_changed = false;
    ui.horizontal(|ui| {
        hv_changed |= ui.add(egui::DragValue::new(&mut h).range(0.0..=360.0).speed(1.0).prefix("H:")).changed();
        hv_changed |= ui.add(egui::DragValue::new(&mut s).range(0.0..=1.0).speed(0.01).prefix("S:")).changed();
        hv_changed |= ui.add(egui::DragValue::new(&mut v).range(0.0..=1.0).speed(0.01).prefix("V:")).changed();
    });
    if hv_changed {
        *color = Color::from_hsv(h, s, v, a);
        changed = true;
    }

    // 5. Quick color palette swatches
    ui.add_space(6.0);
    ui.label(egui::RichText::new("Palette").small().weak());
    const SWATCHES: [[u8; 3]; 10] = [
        [255, 255, 255],
        [17, 19, 25],
        [99, 102, 241],
        [56, 189, 248],
        [16, 185, 129],
        [245, 158, 11],
        [244, 63, 94],
        [168, 85, 247],
        [236, 72, 153],
        [148, 163, 184],
    ];
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(5.0);
        for rgb in SWATCHES {
            let col32 = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
            let (sr, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
            ui.painter().rect_filled(sr, 4.0, col32);
            ui.painter().rect_stroke(
                sr,
                4.0,
                Stroke::new(
                    if resp.hovered() { 1.5 } else { 0.75 },
                    if resp.hovered() {
                        Color32::WHITE
                    } else {
                        Color32::from_rgb(70, 76, 92)
                    },
                ),
                egui::StrokeKind::Inside,
            );
            if resp.clicked() {
                *color = Color::rgba(
                    f32::from(rgb[0]) / 255.0,
                    f32::from(rgb[1]) / 255.0,
                    f32::from(rgb[2]) / 255.0,
                    a,
                );
                changed = true;
            }
        }
    });

    changed
}

/// Interactive editor for Linear / Radial / Sweep gradients (up to 8 stops).
pub fn show_gradient_editor(ui: &mut egui::Ui, grad: &mut GradientFill) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label("Type");
        for (lbl, ty) in [
            ("Linear", GradientType::Linear),
            ("Radial", GradientType::Radial),
            ("Sweep", GradientType::Sweep),
        ] {
            if ui.selectable_label(grad.gradient_type == ty, lbl).clicked() && grad.gradient_type != ty {
                grad.gradient_type = ty;
                changed = true;
            }
        }
    });

    ui.horizontal(|ui| {
        ui.label("Start");
        changed |= ui.add(egui::DragValue::new(&mut grad.start.value.x).speed(0.02).prefix("x:")).changed();
        changed |= ui.add(egui::DragValue::new(&mut grad.start.value.y).speed(0.02).prefix("y:")).changed();
    });
    ui.horizontal(|ui| {
        ui.label("End  ");
        changed |= ui.add(egui::DragValue::new(&mut grad.end.value.x).speed(0.02).prefix("x:")).changed();
        changed |= ui.add(egui::DragValue::new(&mut grad.end.value.y).speed(0.02).prefix("y:")).changed();
    });

    ui.separator();
    let stop_count = grad.stops.len();
    let mut remove_idx = None;
    for (i, stop) in grad.stops.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            let mut rgb = [stop.color.r, stop.color.g, stop.color.b];
            if ui.color_edit_button_rgb(&mut rgb).changed() {
                stop.color = Color::rgba(rgb[0], rgb[1], rgb[2], stop.color.a);
                changed = true;
            }
            changed |= ui
                .add(egui::DragValue::new(&mut stop.offset).range(0.0..=1.0).speed(0.01))
                .changed();
            if stop_count > 2 && ui.small_button("×").clicked() {
                remove_idx = Some(i);
            }
        });
    }
    if let Some(idx) = remove_idx {
        grad.stops.remove(idx);
        changed = true;
    }
    if grad.stops.len() < 8 && ui.button("+ Add Stop").clicked() {
        grad.stops.push(GradientStop {
            offset: 0.5,
            color: Color::WHITE,
        });
        changed = true;
    }
    if changed {
        grad.stops.sort_by(|a, b| a.offset.total_cmp(&b.offset));
    }
    changed
}

fn paint_hue_ring(painter: &Painter, center: Pos2, inner_r: f32, outer_r: f32) {
    let segs = 72_usize;
    let width = outer_r - inner_r;
    let mid_r = (inner_r + outer_r) * 0.5;
    for i in 0..segs {
        let a0 = (i as f32 / segs as f32) * std::f32::consts::TAU;
        let a1 = ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
        let c = Color::from_hsv((i as f32 / segs as f32) * 360.0, 1.0, 1.0, 1.0);
        let col = Color32::from_rgb(
            (c.r * 255.0) as u8,
            (c.g * 255.0) as u8,
            (c.b * 255.0) as u8,
        );
        let p0 = center + Vec2::new(a0.cos() * mid_r, a0.sin() * mid_r);
        let p1 = center + Vec2::new(a1.cos() * mid_r, a1.sin() * mid_r);
        painter.line_segment([p0, p1], Stroke::new(width, col));
    }
}

fn paint_sv_square(painter: &Painter, rect: Rect, hue_deg: f32) {
    let steps = 16_usize;
    let cw = rect.width() / steps as f32;
    let ch = rect.height() / steps as f32;
    for iy in 0..steps {
        let v = 1.0 - (iy as f32 + 0.5) / steps as f32;
        for ix in 0..steps {
            let s = (ix as f32 + 0.5) / steps as f32;
            let c = Color::from_hsv(hue_deg, s, v, 1.0);
            let cell = Rect::from_min_size(
                Pos2::new(rect.left() + ix as f32 * cw, rect.top() + iy as f32 * ch),
                Vec2::new(cw + 0.5, ch + 0.5),
            );
            painter.rect_filled(
                cell,
                0.0,
                Color32::from_rgb((c.r * 255.0) as u8, (c.g * 255.0) as u8, (c.b * 255.0) as u8),
            );
        }
    }
}
