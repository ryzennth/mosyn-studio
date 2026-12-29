//! Single source of truth for **Mosyn Studio** design tokens:
//! Cool Deep Slate neutrals + single Mint/Emerald accent, aligned with `DESIGN.md`
//! and verified against WCAG AA (>= 4.5:1 text, >= 3.0:1 UI indicators & focus rings).

use dm_storage::UiTheme;
use egui::{self, Color32, CornerRadius, Stroke, Style, Visuals};

/// Strict 4px spacing scale from `DESIGN.md`.
#[allow(dead_code)]
pub mod space {
    pub const XS: f32 = 4.0;
    pub const SM: f32 = 8.0;
    pub const MD: f32 = 12.0;
    pub const LG: f32 = 16.0;
    pub const XL: f32 = 20.0;
    pub const XXL: f32 = 24.0;
}

/// Consistent corner-radius hierarchy from `DESIGN.md`.
#[allow(dead_code)]
pub mod radius {
    pub const CONTROL: u8 = 6;
    pub const CARD: u8 = 8;
    pub const PANEL: u8 = 10;
    pub const MODAL: u8 = 12;
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub struct Palette {
    // Surface hierarchy (quiet cool deep slate chrome, vivid canvas content)
    pub bg_deep: Color32,     // --bg-canvas
    pub bg_panel: Color32,    // --bg-surface
    pub bg_elevated: Color32, // --bg-elevated
    pub bg_input: Color32,    // --bg-input
    pub bg_hover: Color32,

    // Borders
    pub border: Color32,        // --border-subtle (1px dividers)
    pub border_strong: Color32, // --border-strong (hover / active control edges)

    // Primary Accent (one sharp mint/emerald accent across the app)
    pub accent: Color32,      // #10B981 (7.11:1 on surface: Bezier curve, active rings, scrubber line)
    pub accent_fill: Color32, // #047857 (5.48:1 with #FFFFFF: solid primary CTA buttons)
    pub accent_text: Color32, // #34D399 (9.38:1 on surface: active numbers & text accents)
    pub accent_soft: Color32, // #102B24 (subtle selection tint)
    pub on_accent: Color32,   // #061A14 (7.10:1 on #10B981)

    // Semantic state tokens
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub danger_fill: Color32,

    // Motion-editor specific cues
    pub playhead: Color32,
    pub keyframe_selected: Color32,
    pub keyframe_idle: Color32,
    pub snap_guide: Color32,

    // Checkerboard swatch colors (transparent background preview)
    pub checker_dark: Color32,
    pub checker_light: Color32,

    // Text hierarchy (AA-verified on surface, elevated, and input)
    pub text_primary: Color32,   // 15.78:1 on surface
    pub text_secondary: Color32, //  7.53:1 on surface
    pub text_muted: Color32,     //  6.04:1 on surface (AA PASS for readable hints/meta)
    pub text_disabled: Color32,  //  strictly disabled labels & decorative ticks
}

impl Palette {
    pub fn for_theme(theme: UiTheme) -> Self {
        match theme {
            UiTheme::Dark => Self {
                bg_deep: Color32::from_rgb(0x0B, 0x0F, 0x12),     // #0B0F12 cool deep slate
                bg_panel: Color32::from_rgb(0x12, 0x17, 0x1B),    // #12171B surface
                bg_elevated: Color32::from_rgb(0x19, 0x20, 0x26), // #192026 elevated
                bg_input: Color32::from_rgb(0x0E, 0x13, 0x17),    // #0E1317 input well
                bg_hover: Color32::from_rgb(0x21, 0x2A, 0x32),

                border: Color32::from_rgb(0x23, 0x2C, 0x34),
                border_strong: Color32::from_rgb(0x34, 0x40, 0x4A),

                accent: Color32::from_rgb(0x10, 0xB9, 0x81),      // #10B981 Emerald
                accent_fill: Color32::from_rgb(0x04, 0x78, 0x57), // #047857 (5.48:1 with white)
                accent_text: Color32::from_rgb(0x34, 0xD3, 0x99), // #34D399 (9.38:1 on surface)
                accent_soft: Color32::from_rgb(0x10, 0x2B, 0x24),
                on_accent: Color32::from_rgb(0x06, 0x1A, 0x14),

                success: Color32::from_rgb(0x22, 0xC5, 0x5E),
                warning: Color32::from_rgb(0xF5, 0x9E, 0x0B),
                danger: Color32::from_rgb(0xF8, 0x71, 0x71),
                danger_fill: Color32::from_rgb(0xDC, 0x26, 0x26),

                playhead: Color32::from_rgb(0x10, 0xB9, 0x81),
                keyframe_selected: Color32::from_rgb(0xF5, 0x9E, 0x0B),
                keyframe_idle: Color32::from_rgb(0xD3, 0xDD, 0xE2),
                snap_guide: Color32::from_rgb(0x34, 0xD3, 0x99),

                checker_dark: Color32::from_rgb(0x2C, 0x34, 0x3C),
                checker_light: Color32::from_rgb(0x5E, 0x6A, 0x74),

                text_primary: Color32::from_rgb(0xEB, 0xF1, 0xF0),
                text_secondary: Color32::from_rgb(0x9A, 0xAA, 0xB2),
                text_muted: Color32::from_rgb(0x87, 0x98, 0xA1),
                text_disabled: Color32::from_rgb(0x5D, 0x6B, 0x73),
            },
            UiTheme::Desaturated => Self {
                bg_deep: Color32::from_rgb(0x12, 0x12, 0x14),
                bg_panel: Color32::from_rgb(0x1A, 0x1A, 0x1D),
                bg_elevated: Color32::from_rgb(0x22, 0x23, 0x27),
                bg_input: Color32::from_rgb(0x14, 0x15, 0x18),
                bg_hover: Color32::from_rgb(0x2D, 0x2E, 0x34),

                border: Color32::from_rgb(0x2E, 0x30, 0x36),
                border_strong: Color32::from_rgb(0x46, 0x49, 0x52),

                accent: Color32::from_rgb(0xA6, 0xAA, 0xB3),
                accent_fill: Color32::from_rgb(0x59, 0x60, 0x70),
                accent_text: Color32::from_rgb(0xC6, 0xCA, 0xD2),
                accent_soft: Color32::from_rgb(0x30, 0x32, 0x3A),
                on_accent: Color32::from_rgb(0x14, 0x15, 0x18),

                success: Color32::from_rgb(0x68, 0xB8, 0x83),
                warning: Color32::from_rgb(0xD6, 0xA6, 0x54),
                danger: Color32::from_rgb(0xE0, 0x7A, 0x7A),
                danger_fill: Color32::from_rgb(0xB8, 0x3A, 0x3A),

                playhead: Color32::from_rgb(0xC6, 0xCA, 0xD2),
                keyframe_selected: Color32::from_rgb(0xE2, 0xB4, 0x5A),
                keyframe_idle: Color32::from_rgb(0xD2, 0xD4, 0xD8),
                snap_guide: Color32::from_rgb(0x9E, 0xC4, 0xCF),

                checker_dark: Color32::from_rgb(0x38, 0x38, 0x3C),
                checker_light: Color32::from_rgb(0x6A, 0x6A, 0x70),

                text_primary: Color32::from_rgb(0xEC, 0xEE, 0xF0),
                text_secondary: Color32::from_rgb(0xA6, 0xAA, 0xB3),
                text_muted: Color32::from_rgb(0x8E, 0x93, 0x9E),
                text_disabled: Color32::from_rgb(0x69, 0x6D, 0x76),
            },
        }
    }
}

pub fn apply_theme(ctx: &egui::Context, theme: UiTheme) {
    let pal = Palette::for_theme(theme);
    let mut visuals = Visuals::dark();

    visuals.panel_fill = pal.bg_panel;
    visuals.window_fill = pal.bg_elevated;
    visuals.extreme_bg_color = pal.bg_input;
    visuals.faint_bg_color = pal.bg_elevated;
    visuals.override_text_color = Some(pal.text_primary);
    visuals.window_stroke = Stroke::new(1.0, pal.border_strong);
    visuals.window_corner_radius = CornerRadius::same(radius::MODAL);
    visuals.menu_corner_radius = CornerRadius::same(radius::CARD);

    visuals.window_shadow = egui::epaint::Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(115),
    };
    visuals.popup_shadow = egui::epaint::Shadow {
        offset: [0, 4],
        blur: 14,
        spread: 0,
        color: Color32::from_black_alpha(96),
    };

    visuals.selection.bg_fill = pal.accent_soft;
    visuals.selection.stroke = Stroke::new(1.5, pal.accent);

    visuals.widgets.noninteractive.bg_fill = pal.bg_panel;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, pal.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, pal.text_secondary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(radius::CONTROL);

    visuals.widgets.inactive.bg_fill = pal.bg_elevated;
    visuals.widgets.inactive.weak_bg_fill = pal.bg_elevated;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, pal.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, pal.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(radius::CONTROL);

    visuals.widgets.hovered.bg_fill = pal.bg_hover;
    visuals.widgets.hovered.weak_bg_fill = pal.bg_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, pal.border_strong);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(radius::CONTROL);

    visuals.widgets.active.bg_fill = pal.accent_soft;
    visuals.widgets.active.weak_bg_fill = pal.accent_soft;
    visuals.widgets.active.bg_stroke = Stroke::new(1.5, pal.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.active.corner_radius = CornerRadius::same(radius::CONTROL);

    visuals.widgets.open.bg_fill = pal.bg_hover;
    visuals.widgets.open.bg_stroke = Stroke::new(1.5, pal.accent);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.open.corner_radius = CornerRadius::same(radius::CONTROL);

    visuals.hyperlink_color = pal.accent_text;
    visuals.error_fg_color = pal.danger;
    visuals.warn_fg_color = pal.warning;

    let mut style = Style {
        visuals,
        ..(*ctx.style_of(egui::Theme::Dark)).clone()
    };
    style.spacing.item_spacing = egui::vec2(space::SM, space::SM);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.window_margin = egui::Margin::same(16);
    style.spacing.menu_margin = egui::Margin::same(8);
    style.spacing.indent = 16.0;
    style.spacing.interact_size.y = 26.0;
    style.animation_time = 0.14;
    ctx.set_style_of(egui::Theme::Dark, style);
    ctx.set_theme(egui::Theme::Dark);
}
