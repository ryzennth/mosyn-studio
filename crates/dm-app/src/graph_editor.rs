use dm_core::Easing;
use egui::{self, Pos2, Rect, Sense, Stroke, Vec2};

use crate::icons::{self, code};
use crate::theme::Palette;

/// Interactive Bezier easing curve editor featuring dashed reference axes,
/// bold emerald curve, large draggable handles, `<`/`>` preset cycling, flip/reverse,
/// and a vertical column of mini-curve preset icon buttons on the right.
pub fn show_graph_editor(
    ui: &mut egui::Ui,
    easing: &mut Easing,
    clipboard: &mut Option<Easing>,
    paste_all_requested: &mut bool,
    pal: Palette,
) -> bool {
    let mut changed = false;

    let presets: [(&str, Easing); 6] = [
        ("Linear", Easing::Linear),
        ("Ease In", Easing::EASE_IN),
        ("Ease Out", Easing::EASE_OUT),
        ("In-Out", Easing::EASE_IN_OUT),
        (
            "Bounce",
            Easing::Bounce {
                bounces: 3,
                damping: 0.6,
            },
        ),
        (
            "Step",
            Easing::Step {
                steps: 4,
                hold_start: true,
            },
        ),
    ];

    let cur_preset_idx = presets.iter().position(|(_, p)| p == easing).unwrap_or(0);

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;

        // LEFT: Main interactive Bezier curve plot
        let plot_size = Vec2::new(260.0, 198.0);
        let (rect, _) = ui.allocate_exact_size(plot_size, Sense::hover());
        let plot = rect.shrink(18.0);
        let painter = ui.painter_at(rect);

        painter.rect_filled(rect, 8.0, pal.bg_input);
        painter.rect_stroke(rect, 8.0, Stroke::new(1.0, pal.border), egui::StrokeKind::Inside);

        // Subtle grid + dashed center axes
        for i in 1..4 {
            let f = i as f32 / 4.0;
            let gx = plot.left() + f * plot.width();
            let gy = plot.top() + f * plot.height();
            let col = if i == 2 { pal.border_strong } else { pal.border };
            if i == 2 {
                draw_dashed_line(&painter, Pos2::new(gx, plot.top()), Pos2::new(gx, plot.bottom()), 4.0, 4.0, Stroke::new(1.0, col));
                draw_dashed_line(&painter, Pos2::new(plot.left(), gy), Pos2::new(plot.right(), gy), 4.0, 4.0, Stroke::new(1.0, col));
            } else {
                painter.line_segment([Pos2::new(gx, plot.top()), Pos2::new(gx, plot.bottom())], Stroke::new(0.75, col));
                painter.line_segment([Pos2::new(plot.left(), gy), Pos2::new(plot.right(), gy)], Stroke::new(0.75, col));
            }
        }
        // Dashed linear diagonal baseline
        draw_dashed_line(
            &painter,
            Pos2::new(plot.left(), plot.bottom()),
            Pos2::new(plot.right(), plot.top()),
            4.0,
            5.0,
            Stroke::new(1.0, pal.border_strong),
        );

        let to_screen = |x: f32, y: f32| {
            Pos2::new(
                plot.left() + x * plot.width(),
                plot.bottom() - y * plot.height(),
            )
        };
        let to_norm = |p: Pos2| {
            (
                ((p.x - plot.left()) / plot.width().max(1.0)).clamp(0.0, 1.0),
                ((plot.bottom() - p.y) / plot.height().max(1.0)).clamp(-0.6, 1.6),
            )
        };

        // Bold emerald curve
        let samples = 64_usize;
        let pts: Vec<Pos2> = (0..=samples)
            .map(|i| {
                let t = i as f32 / samples as f32;
                to_screen(t, easing.evaluate(t))
            })
            .collect();
        painter.add(egui::Shape::line(pts, Stroke::new(2.5, pal.accent)));

        // Large draggable round handles for CubicBezier
        if let Easing::CubicBezier { x1, y1, x2, y2 } = easing {
            let p0 = to_screen(0.0, 0.0);
            let p3 = to_screen(1.0, 1.0);
            let mut h1 = to_screen(*x1, *y1);
            let mut h2 = to_screen(*x2, *y2);

            let h1_rect = Rect::from_center_size(h1, Vec2::splat(22.0));
            let h2_rect = Rect::from_center_size(h2, Vec2::splat(22.0));
            let r1 = ui.interact(h1_rect, ui.scope_id().with("bez_h1"), Sense::drag());
            let r2 = ui.interact(h2_rect, ui.scope_id().with("bez_h2"), Sense::drag());
            if r1.hovered() || r2.hovered() || r1.dragged() || r2.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            if r1.dragged() {
                if let Some(pos) = r1.interact_pointer_pos() {
                    let (nx, ny) = to_norm(pos);
                    *x1 = nx;
                    *y1 = ny;
                    h1 = to_screen(*x1, *y1);
                    changed = true;
                }
            }
            if r2.dragged() {
                if let Some(pos) = r2.interact_pointer_pos() {
                    let (nx, ny) = to_norm(pos);
                    *x2 = nx;
                    *y2 = ny;
                    h2 = to_screen(*x2, *y2);
                    changed = true;
                }
            }

            painter.line_segment([p0, h1], Stroke::new(1.5, pal.accent_text));
            painter.line_segment([p3, h2], Stroke::new(1.5, pal.accent_text));
            painter.circle_filled(h1, 8.0, pal.accent);
            painter.circle_stroke(h1, 8.0, Stroke::new(2.0, pal.on_accent));
            painter.circle_filled(h2, 8.0, pal.accent);
            painter.circle_stroke(h2, 8.0, Stroke::new(2.0, pal.on_accent));
        }

        // RIGHT: Vertical column of curve preset icon tiles
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            for (label, preset) in &presets {
                let active = easing == preset;
                let (pre_rect, resp) =
                    ui.allocate_exact_size(Vec2::new(42.0, 29.5), Sense::click());
                let fill = if active {
                    pal.accent_soft
                } else if resp.hovered() {
                    pal.bg_hover
                } else {
                    pal.bg_input
                };
                let stroke = if active {
                    Stroke::new(1.5, pal.accent)
                } else {
                    Stroke::new(1.0, pal.border)
                };
                let pp = ui.painter_at(pre_rect);
                pp.rect_filled(pre_rect, 6.0, fill);
                pp.rect_stroke(pre_rect, 6.0, stroke, egui::StrokeKind::Inside);

                let inner = pre_rect.shrink(6.0);
                let mini_pts: Vec<Pos2> = (0..=16)
                    .map(|i| {
                        let t = i as f32 / 16.0;
                        let y = preset.evaluate(t).clamp(-0.15, 1.15);
                        Pos2::new(
                            inner.left() + t * inner.width(),
                            inner.bottom() - y * inner.height(),
                        )
                    })
                    .collect();
                pp.add(egui::Shape::line(
                    mini_pts,
                    Stroke::new(1.6, if active { pal.accent_text } else { pal.text_secondary }),
                ));
                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(*label)
                    .clicked()
                {
                    *easing = preset.clone();
                    changed = true;
                }
            }
        });
    });

    ui.add_space(6.0);

    // Preset cycle (< >) + Flip/Reverse + Copy/Paste
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if icons::icon_button(ui, code::CHEVRON_LEFT, 13.0, "Previous curve preset").clicked() {
            let prev = (cur_preset_idx + presets.len() - 1) % presets.len();
            *easing = presets[prev].1.clone();
            changed = true;
        }
        if icons::icon_button(ui, code::CHEVRON_RIGHT, 13.0, "Next curve preset").clicked() {
            let next = (cur_preset_idx + 1) % presets.len();
            *easing = presets[next].1.clone();
            changed = true;
        }
        if icons::icon_button(ui, code::FLIP_HORIZONTAL, 13.0, "Flip / Reverse Curve").clicked() {
            *easing = Easing::Reversed {
                inner: Box::new(easing.clone()),
            };
            changed = true;
        }
        ui.separator();
        if ui.small_button("Copy").clicked() {
            *clipboard = Some(easing.clone());
        }
        if ui
            .add_enabled(clipboard.is_some(), egui::Button::new("Paste").small())
            .clicked()
        {
            if let Some(copied) = clipboard {
                *easing = copied.clone();
                changed = true;
            }
        }
        if ui.small_button("Paste All").clicked() {
            *paste_all_requested = true;
        }
    });

    changed
}

fn draw_dashed_line(
    painter: &egui::Painter,
    start: Pos2,
    end: Pos2,
    dash: f32,
    gap: f32,
    stroke: Stroke,
) {
    let delta = end - start;
    let total = delta.length();
    if total <= 1.0 {
        return;
    }
    let dir = delta / total;
    let mut dist = 0.0;
    while dist < total {
        let a = start + dir * dist;
        let b = start + dir * (dist + dash).min(total);
        painter.line_segment([a, b], stroke);
        dist += dash + gap;
    }
}
