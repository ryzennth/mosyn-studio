//! Embedded Lucide icon font (`lucide.ttf` v1.96.0) with verified Unicode codepoints.
//!
//! Renders sharp HiDPI vector glyphs directly through `egui`'s font atlas with zero SVG runtime overhead.

use egui::{self, Color32, FontData, FontDefinitions, FontFamily, RichText};
use std::sync::Arc;

const LUCIDE_TTF: &[u8] = include_bytes!("../../../assets/fonts/lucide.ttf");
const LUCIDE_FAMILY: &str = "lucide";

pub fn append_lucide_into(fonts: &mut FontDefinitions) {
    fonts.font_data.insert(
        LUCIDE_FAMILY.to_owned(),
        Arc::new(FontData::from_static(LUCIDE_TTF)),
    );
    fonts.families.insert(
        FontFamily::Name(LUCIDE_FAMILY.into()),
        vec![LUCIDE_FAMILY.to_owned()],
    );
}

pub fn install_lucide_font(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    append_lucide_into(&mut fonts);
    ctx.set_fonts(fonts);
}

#[inline]
pub fn lucide_family() -> FontFamily {
    FontFamily::Name(LUCIDE_FAMILY.into())
}

#[inline]
pub fn glyph(ch: char, size: f32) -> RichText {
    RichText::new(ch.to_string())
        .family(lucide_family())
        .size(size)
}

#[inline]
pub fn glyph_colored(ch: char, size: f32, color: Color32) -> RichText {
    glyph(ch, size).color(color)
}

/// Icon-only compact toolbar button with tooltip and pointer cursor affordance.
pub fn icon_button(ui: &mut egui::Ui, ch: char, size: f32, tooltip: &str) -> egui::Response {
    let btn = egui::Button::new(glyph(ch, size))
        .min_size(egui::vec2(28.0, 26.0))
        .corner_radius(6.0);
    ui.add(btn)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
}

/// Icon-only button highlighted when `active` is true (toggles, active tool).
pub fn icon_toggle(
    ui: &mut egui::Ui,
    ch: char,
    size: f32,
    active: bool,
    accent: Color32,
    tooltip: &str,
) -> egui::Response {
    let text = if active {
        glyph_colored(ch, size, Color32::WHITE)
    } else {
        glyph(ch, size)
    };
    let mut btn = egui::Button::new(text)
        .min_size(egui::vec2(28.0, 26.0))
        .corner_radius(6.0);
    if active {
        btn = btn.fill(accent).stroke(egui::Stroke::NONE);
    }
    ui.add(btn)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
}

/// Button displaying a crisp Lucide icon alongside a concise label.
pub fn icon_text_button(
    ui: &mut egui::Ui,
    ch: char,
    label: &str,
    tooltip: &str,
) -> egui::Response {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        &ch.to_string(),
        0.0,
        egui::TextFormat {
            font_id: egui::FontId::new(14.0, lucide_family()),
            color: ui.visuals().text_color(),
            ..Default::default()
        },
    );
    job.append(
        &format!("  {label}"),
        0.0,
        egui::TextFormat {
            font_id: egui::FontId::proportional(13.0),
            color: ui.visuals().text_color(),
            ..Default::default()
        },
    );
    ui.add(
        egui::Button::new(job)
            .min_size(egui::vec2(0.0, 28.0))
            .corner_radius(6.0),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .on_hover_text(tooltip)
}

/// Accent primary button (e.g., New Project, Export, Create Project).
/// Caller passes `pal.accent_fill` (#4F46E5 dark / #596070 desaturated) for WCAG AA >= 6.2:1 contrast.
pub fn primary_icon_button(
    ui: &mut egui::Ui,
    ch: char,
    label: &str,
    accent_fill: Color32,
    tooltip: &str,
) -> egui::Response {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        &ch.to_string(),
        0.0,
        egui::TextFormat {
            font_id: egui::FontId::new(14.0, lucide_family()),
            color: Color32::WHITE,
            ..Default::default()
        },
    );
    job.append(
        &format!("  {label}"),
        0.0,
        egui::TextFormat {
            font_id: egui::FontId::proportional(13.0),
            color: Color32::WHITE,
            ..Default::default()
        },
    );
    ui.add(
        egui::Button::new(job)
            .fill(accent_fill)
            .stroke(egui::Stroke::NONE)
            .min_size(egui::vec2(0.0, 28.0))
            .corner_radius(6.0),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .on_hover_text(tooltip)
}

/// Verified Lucide v1.96.0 codepoints from `info.json`.
#[allow(dead_code)]
pub mod code {
    pub const PLAY: char = '\u{E13C}';
    pub const PAUSE: char = '\u{E12E}';
    pub const SKIP_BACK: char = '\u{E15F}';
    pub const SKIP_FORWARD: char = '\u{E160}';
    pub const CHEVRON_LEFT: char = '\u{E06E}';
    pub const CHEVRON_RIGHT: char = '\u{E06F}';
    pub const ARROW_LEFT: char = '\u{E048}';
    pub const ARROW_UP: char = '\u{E04A}';
    pub const ARROW_DOWN: char = '\u{E042}';
    pub const UNDO: char = '\u{E2A1}';
    pub const REDO: char = '\u{E2A0}';
    pub const SAVE: char = '\u{E14D}';
    pub const DOWNLOAD: char = '\u{E0B2}';
    pub const UPLOAD: char = '\u{E19E}';
    pub const FOLDER_OPEN: char = '\u{E247}';
    pub const SETTINGS: char = '\u{E154}';
    pub const INFO: char = '\u{E0F9}';
    pub const PLUS: char = '\u{E13D}';
    pub const MINUS: char = '\u{E11C}';
    pub const TRASH: char = '\u{E18E}';
    pub const COPY: char = '\u{E09E}';
    pub const CLOSE: char = '\u{E1B2}';
    pub const SEARCH: char = '\u{E151}';
    pub const EYE: char = '\u{E0BA}';
    pub const EYE_OFF: char = '\u{E0BB}';
    pub const DIAMOND: char = '\u{E2D2}';
    pub const BOOKMARK: char = '\u{E060}';
    pub const MAGNET: char = '\u{E2B5}';
    pub const ROTATE_CCW: char = '\u{E148}';
    pub const RADIO: char = '\u{E142}';
    pub const REFRESH_CW: char = '\u{E145}';
    pub const SQUARE: char = '\u{E167}';
    pub const TYPE_ICON: char = '\u{E198}';
    pub const CROSSHAIR: char = '\u{E0AC}';
    pub const VIDEO: char = '\u{E1A5}';
    pub const LAYERS: char = '\u{E529}';
    pub const PEN_TOOL: char = '\u{E131}';
    pub const PAINTBRUSH: char = '\u{E2E7}';
    pub const ERASER: char = '\u{E28F}';
    pub const SPARKLES: char = '\u{E412}';
    pub const SLIDERS: char = '\u{E29A}';
    pub const PALETTE: char = '\u{E1DD}';
    pub const MUSIC: char = '\u{E122}';
    pub const FILM: char = '\u{E0D0}';
    pub const IMAGE: char = '\u{E0F6}';
    pub const CAMERA: char = '\u{E064}';
    pub const CHECK: char = '\u{E06C}';
    pub const PENCIL: char = '\u{E1F9}';
    pub const MOVE: char = '\u{E121}';
    pub const ZOOM_IN: char = '\u{E1B6}';
    pub const ZOOM_OUT: char = '\u{E1B7}';
    pub const BOX: char = '\u{E061}';
    pub const SHAPES: char = '\u{E4B3}';
    pub const SPLINE: char = '\u{E38B}';
    pub const FILE_VIDEO: char = '\u{E321}';
    pub const FILE_AUDIO: char = '\u{E31A}';
    pub const BLEND: char = '\u{E59C}';
    pub const HARD_DRIVE: char = '\u{E0ED}';
    pub const KEYBOARD: char = '\u{E284}';
    pub const LINK: char = '\u{E102}';
    pub const LINK_OFF: char = '\u{E104}';
    pub const ROTATE_CW: char = '\u{E149}';
    pub const MAXIMIZE: char = '\u{E112}';
    pub const EXPAND: char = '\u{E21A}';
    pub const MOVE_DIAGONAL: char = '\u{E1C4}';
    pub const CHEVRON_UP: char = '\u{E070}';
    pub const CHEVRON_DOWN: char = '\u{E06D}';
    pub const BOOKMARK_PLUS: char = '\u{E23D}';
    pub const BOOKMARK_CHECK: char = '\u{E51F}';
    pub const DIAMOND_PLUS: char = '\u{E5E2}';
    pub const DIAMOND_MINUS: char = '\u{E5E1}';
    pub const SQUARE_STACK: char = '\u{E4A2}';
    pub const PAINT_BUCKET: char = '\u{E2E6}';
    pub const ZAP: char = '\u{E1B4}';
    pub const GAUGE: char = '\u{E1BF}';
    pub const FRAME: char = '\u{E291}';
    pub const SUN: char = '\u{E178}';
    pub const SUN_DIM: char = '\u{E299}';
    pub const DROPLET: char = '\u{E0B4}';
    pub const PIPETTE: char = '\u{E13B}';
    pub const GROUP: char = '\u{E464}';
    pub const UNGROUP: char = '\u{E467}';
    pub const SQUARES_INTERSECT: char = '\u{E658}';
    pub const SQUARES_EXCLUDE: char = '\u{E657}';
    pub const FOLDER_INPUT: char = '\u{E334}';
    pub const ITALIC: char = '\u{E0FB}';
    pub const CIRCLE: char = '\u{E076}';
    pub const TRIANGLE: char = '\u{E192}';
    pub const HEXAGON: char = '\u{E0F3}';
    pub const PENTAGON: char = '\u{E52B}';
    pub const STAR: char = '\u{E176}';
    pub const MOON: char = '\u{E11E}';
    pub const SQUARE_ROUND_CORNER: char = '\u{E648}';
    pub const ARROW_RIGHT: char = '\u{E049}';
    pub const GRIP_VERTICAL: char = '\u{E0EB}';
    pub const SCISSORS: char = '\u{E14E}';
    pub const VOLUME_2: char = '\u{E1AB}';
    pub const VOLUME_X: char = '\u{E1AC}';
    pub const ARROW_LEFT_TO_LINE: char = '\u{E457}';
    pub const ARROW_RIGHT_TO_LINE: char = '\u{E459}';
    pub const FLIP_HORIZONTAL: char = '\u{E6C5}';
}
