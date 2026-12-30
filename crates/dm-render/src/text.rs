use std::collections::HashMap;

use ab_glyph::{Font, FontArc, GlyphId, PxScale, ScaleFont};
use dm_core::{StyledText, StyledTextAlign, TextBoxMode, TextVerticalAlign};

use crate::error::RenderError;
use crate::tessellate::{Mesh2D, Vertex2D};

#[derive(Debug, Clone, Copy)]
struct AtlasEntry {
    uv_min: [f32; 2],
    uv_max: [f32; 2],
    offset_x: f32,
    offset_y: f32,
    width: f32,
    height: f32,
}

/// Output of laying out an editorial [`StyledText`] block: positioned glyph mesh + tight bounds.
#[derive(Debug, Clone, Default)]
pub struct TextLayoutResult {
    pub mesh: Mesh2D,
    pub min: [f32; 2],
    pub max: [f32; 2],
    pub has_content: bool,
}

/// Axis-aligned rectangle in layer-local pixel coordinates (origin at layer pivot/anchor).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TextBoundsRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Detailed typographic and real glyph-ink bounds for accurate visual centering.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TextMetrics {
    /// Standard typographic line box covering ascent - descent + line_gap across all lines.
    pub line_box: TextBoundsRect,
    /// Tight ink bounding box derived from outlined glyph vector contours.
    pub glyph_bounds: TextBoundsRect,
    /// First-line baseline Y offset relative to layer local origin (0, 0).
    pub baseline_offset: f32,
    /// `[dx, dy]` offset from layer local origin (0, 0) to the visual center of `glyph_bounds`.
    pub visual_center_offset: [f32; 2],
    /// `[dx, dy]` offset from layer local origin (0, 0) to the center of `line_box`.
    pub line_box_center_offset: [f32; 2],
    pub ascent: f32,
    pub descent: f32,
    pub line_gap: f32,
    pub font_size: f32,
    pub line_count: usize,
    pub has_content: bool,
}

/// Measures a [`StyledText`] block directly from font bytes without requiring a GPU device.
///
/// Uses the exact same wrapping, alignment, tracking, leading, and baseline rules as
/// [`FontAtlas::layout_text_at`] so `visual_center_offset` aligns with rendered pixels.
pub fn measure_text_metrics(
    font_bytes: &[u8],
    text: &StyledText,
    local_t: f64,
) -> Result<TextMetrics, RenderError> {
    let font =
        FontArc::try_from_vec(font_bytes.to_vec()).map_err(|e| RenderError::FontLoad(e.to_string()))?;
    let font_size = text.size.evaluate(local_t).clamp(8.0, 512.0);
    let scaled = font.as_scaled(PxScale::from(font_size));
    let ascent = scaled.ascent();
    let descent = scaled.descent();
    let line_gap = scaled.line_gap();
    let lh_mul = text.line_height.evaluate(local_t).clamp(0.5, 4.0);
    let tracking = text.tracking.evaluate(local_t);
    let word_sp = text.word_spacing;
    let line_height = (ascent - descent + line_gap) * lh_mul;

    let display = text.effective_text(local_t);
    if display.is_empty() {
        return Ok(TextMetrics {
            ascent,
            descent,
            line_gap,
            font_size,
            line_count: 0,
            has_content: false,
            ..TextMetrics::default()
        });
    }

    let measure_line = |s: &str| -> f32 {
        s.chars()
            .map(|ch| {
                let gid = font.glyph_id(ch);
                let extra_ws = if ch == ' ' { word_sp } else { 0.0 };
                scaled.h_advance(gid) + tracking + extra_ws
            })
            .sum()
    };

    let lines: Vec<String> = match text.box_mode {
        TextBoxMode::AutoWidth => display.split('\n').map(str::to_string).collect(),
        TextBoxMode::ParagraphBox => {
            StyledText::wrap_lines(&display, text.box_width.max(48.0), measure_line)
        }
    };

    let line_count = lines.len().max(1);
    let total_height = line_count as f32 * line_height;
    let first_pen_y = match text.v_align {
        TextVerticalAlign::Top => ascent,
        TextVerticalAlign::Middle => -total_height * 0.5 + ascent,
        TextVerticalAlign::Bottom => -total_height + ascent,
    };

    let box_w = if text.box_mode == TextBoxMode::ParagraphBox {
        text.box_width.max(48.0)
    } else {
        lines
            .iter()
            .map(|l| measure_line(l))
            .fold(0.0_f32, f32::max)
    };

    let mut lb_min_x = f32::INFINITY;
    let mut lb_max_x = f32::NEG_INFINITY;
    let lb_min_y = first_pen_y - ascent;
    let lb_max_y = lb_min_y + total_height;

    let mut g_min_x = f32::INFINITY;
    let mut g_min_y = f32::INFINITY;
    let mut g_max_x = f32::NEG_INFINITY;
    let mut g_max_y = f32::NEG_INFINITY;

    let mut pen_y = first_pen_y;
    for line in &lines {
        let line_width = measure_line(line);
        let mut pen_x = match text.align {
            StyledTextAlign::Left | StyledTextAlign::Justify => -box_w * 0.5,
            StyledTextAlign::Center => -line_width * 0.5,
            StyledTextAlign::Right => box_w * 0.5 - line_width,
        };
        if !line.is_empty() {
            lb_min_x = lb_min_x.min(pen_x);
            lb_max_x = lb_max_x.max(pen_x + line_width);
        }
        for ch in line.chars() {
            let gid = font.glyph_id(ch);
            let glyph = gid.with_scale_and_position(
                PxScale::from(font_size),
                ab_glyph::point(pen_x, pen_y),
            );
            if let Some(outlined) = font.outline_glyph(glyph) {
                let b = outlined.px_bounds();
                if b.max.x > b.min.x && b.max.y > b.min.y {
                    g_min_x = g_min_x.min(b.min.x);
                    g_min_y = g_min_y.min(b.min.y);
                    g_max_x = g_max_x.max(b.max.x);
                    g_max_y = g_max_y.max(b.max.y);
                }
            }
            let extra_ws = if ch == ' ' { word_sp } else { 0.0 };
            pen_x += scaled.h_advance(gid) + tracking + extra_ws;
        }
        pen_y += line_height;
    }

    let line_box = if lb_min_x.is_finite() && lb_max_x.is_finite() {
        TextBoundsRect {
            x: lb_min_x,
            y: lb_min_y,
            width: (lb_max_x - lb_min_x).max(0.0),
            height: (lb_max_y - lb_min_y).max(0.0),
        }
    } else {
        TextBoundsRect {
            x: -box_w * 0.5,
            y: lb_min_y,
            width: box_w.max(0.0),
            height: total_height.max(0.0),
        }
    };

    let has_glyphs = g_min_x.is_finite() && g_max_x.is_finite();
    let glyph_bounds = if has_glyphs {
        TextBoundsRect {
            x: g_min_x,
            y: g_min_y,
            width: (g_max_x - g_min_x).max(0.0),
            height: (g_max_y - g_min_y).max(0.0),
        }
    } else {
        line_box
    };

    let line_box_center_offset = [
        line_box.x + line_box.width * 0.5,
        line_box.y + line_box.height * 0.5,
    ];
    let visual_center_offset = [
        glyph_bounds.x + glyph_bounds.width * 0.5,
        glyph_bounds.y + glyph_bounds.height * 0.5,
    ];

    Ok(TextMetrics {
        line_box,
        glyph_bounds,
        baseline_offset: first_pen_y,
        visual_center_offset,
        line_box_center_offset,
        ascent,
        descent,
        line_gap,
        font_size,
        line_count,
        has_content: has_glyphs,
    })
}

/// Zero-alpha padding between packed atlas glyph cells so bilinear filtering never bleeds.
const ATLAS_CELL_PAD: u32 = 2;

/// Maps an arbitrary effective pixel height to a cached rasterization bucket.
pub fn bucket_font_px(effective_px: f32) -> u32 {
    const BUCKETS: [u32; 11] = [24, 36, 48, 64, 96, 128, 160, 192, 256, 320, 384];
    let target = effective_px.clamp(16.0, 384.0).ceil() as u32;
    BUCKETS
        .iter()
        .copied()
        .find(|&b| b >= target)
        .unwrap_or(384)
}

/// Picks an atlas texture size large enough to keep high-resolution glyphs from overflowing.
pub fn recommended_atlas_size(bucket_px: u32) -> u32 {
    if bucket_px <= 64 {
        512
    } else if bucket_px <= 160 {
        1024
    } else {
        2048
    }
}

/// Lightweight pure-Rust font glyph atlas (`ab_glyph`) rasterized into a single-channel alpha buffer.
///
/// The fragment shader tints glyphs directly in linear color space with premultiplied alpha.
pub struct FontAtlas {
    font: FontArc,
    px_size: f32,
    width: u32,
    height: u32,
    pixels: Vec<u8>,
    cursor_x: u32,
    cursor_y: u32,
    row_height: u32,
    entries: HashMap<GlyphId, AtlasEntry>,
    dirty: bool,
}

impl FontAtlas {
    pub fn from_font_bytes(
        bytes: Vec<u8>,
        px_size: f32,
        atlas_size: u32,
    ) -> Result<Self, RenderError> {
        let font =
            FontArc::try_from_vec(bytes).map_err(|e| RenderError::FontLoad(e.to_string()))?;
        let size = atlas_size.clamp(64, 4096);
        Ok(Self {
            font,
            px_size: px_size.max(8.0),
            width: size,
            height: size,
            pixels: vec![0; (size * size) as usize],
            cursor_x: ATLAS_CELL_PAD,
            cursor_y: ATLAS_CELL_PAD,
            row_height: 0,
            entries: HashMap::new(),
            dirty: true,
        })
    }

    pub fn px_size(&self) -> f32 {
        self.px_size
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// Returns atlas coverage bytes (single-channel `R8Unorm`).
    pub fn r8_pixels(&self) -> &[u8] {
        &self.pixels
    }

    pub fn take_dirty(&mut self) -> bool {
        let d = self.dirty;
        self.dirty = false;
        d
    }

    /// Backwards-compatible layout helper evaluated at `local_t = 0.0`.
    pub fn layout_text(&mut self, text: &StyledText) -> Mesh2D {
        self.layout_text_at(text, 0.0).mesh
    }

    /// Full editorial text layout at `local_t`:
    /// supports case transform, typewriter reveal, keyable size/leading/tracking,
    /// word spacing, H/V alignment, and `AutoWidth` vs `ParagraphBox` word wrap.
    pub fn layout_text_at(&mut self, text: &StyledText, local_t: f64) -> TextLayoutResult {
        let display = text.effective_text(local_t);
        if display.is_empty() {
            return TextLayoutResult::default();
        }

        let font = self.font.clone();
        let font_size = text.size.evaluate(local_t).clamp(8.0, 512.0);
        let scale_factor = font_size / self.px_size;
        let scaled = font.as_scaled(PxScale::from(self.px_size));

        let lh_mul = text.line_height.evaluate(local_t).clamp(0.5, 4.0);
        let tracking = text.tracking.evaluate(local_t);
        let word_sp = text.word_spacing;
        let line_height = (scaled.ascent() - scaled.descent() + scaled.line_gap()) * lh_mul;

        let measure_line = |s: &str| -> f32 {
            s.chars()
                .map(|ch| {
                    let gid = font.glyph_id(ch);
                    let extra_ws = if ch == ' ' { word_sp } else { 0.0 };
                    (scaled.h_advance(gid) + tracking + extra_ws) * scale_factor
                })
                .sum()
        };

        let lines: Vec<String> = match text.box_mode {
            TextBoxMode::AutoWidth => display.split('\n').map(str::to_string).collect(),
            TextBoxMode::ParagraphBox => {
                StyledText::wrap_lines(&display, text.box_width.max(48.0), measure_line)
            }
        };

        let total_height = lines.len().max(1) as f32 * line_height * scale_factor;
        let mut pen_y = match text.v_align {
            TextVerticalAlign::Top => scaled.ascent() * scale_factor,
            TextVerticalAlign::Middle => -total_height * 0.5 + scaled.ascent() * scale_factor,
            TextVerticalAlign::Bottom => -total_height + scaled.ascent() * scale_factor,
        };

        let box_w = if text.box_mode == TextBoxMode::ParagraphBox {
            text.box_width.max(48.0)
        } else {
            lines
                .iter()
                .map(|l| measure_line(l))
                .fold(0.0_f32, f32::max)
        };

        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;

        for line in &lines {
            let line_width = measure_line(line);
            let mut pen_x = match text.align {
                StyledTextAlign::Left | StyledTextAlign::Justify => -box_w * 0.5,
                StyledTextAlign::Center => -line_width * 0.5,
                StyledTextAlign::Right => box_w * 0.5 - line_width,
            };

            let line_top = pen_y - scaled.ascent() * scale_factor;
            let line_bot = pen_y - scaled.descent() * scale_factor;
            if !line.is_empty() {
                min_x = min_x.min(pen_x);
                max_x = max_x.max(pen_x + line_width);
                min_y = min_y.min(line_top);
                max_y = max_y.max(line_bot);
            }

            for ch in line.chars() {
                let gid = font.glyph_id(ch);
                if let Some(entry) = self.ensure_glyph(gid) {
                    let x0 = pen_x + entry.offset_x * scale_factor;
                    let y0 = pen_y + entry.offset_y * scale_factor;
                    let x1 = x0 + entry.width * scale_factor;
                    let y1 = y0 + entry.height * scale_factor;
                    min_x = min_x.min(x0);
                    min_y = min_y.min(y0);
                    max_x = max_x.max(x1);
                    max_y = max_y.max(y1);
                    let base = vertices.len() as u32;
                    vertices.extend_from_slice(&[
                        Vertex2D {
                            pos: [x0, y0],
                            uv: [entry.uv_min[0], entry.uv_min[1]],
                            color: [1.0; 4],
                        },
                        Vertex2D {
                            pos: [x1, y0],
                            uv: [entry.uv_max[0], entry.uv_min[1]],
                            color: [1.0; 4],
                        },
                        Vertex2D {
                            pos: [x1, y1],
                            uv: [entry.uv_max[0], entry.uv_max[1]],
                            color: [1.0; 4],
                        },
                        Vertex2D {
                            pos: [x0, y1],
                            uv: [entry.uv_min[0], entry.uv_max[1]],
                            color: [1.0; 4],
                        },
                    ]);
                    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
                }
                let extra_ws = if ch == ' ' { word_sp } else { 0.0 };
                pen_x += (scaled.h_advance(gid) + tracking + extra_ws) * scale_factor;
            }
            pen_y += line_height * scale_factor;
        }

        let has_content = min_x.is_finite() && max_x.is_finite() && max_x >= min_x;
        TextLayoutResult {
            mesh: Mesh2D { vertices, indices },
            min: if has_content { [min_x, min_y] } else { [0.0, 0.0] },
            max: if has_content { [max_x, max_y] } else { [0.0, 0.0] },
            has_content,
        }
    }

    fn ensure_glyph(&mut self, gid: GlyphId) -> Option<AtlasEntry> {
        if let Some(&entry) = self.entries.get(&gid) {
            return Some(entry);
        }
        let glyph = gid.with_scale(self.px_size);
        let outlined = self.font.outline_glyph(glyph)?;
        let bounds = outlined.px_bounds();
        let gw = bounds.width().ceil().max(1.0) as u32;
        let gh = bounds.height().ceil().max(1.0) as u32;

        if self.cursor_x + gw + ATLAS_CELL_PAD >= self.width {
            self.cursor_x = ATLAS_CELL_PAD;
            self.cursor_y += self.row_height + ATLAS_CELL_PAD;
            self.row_height = 0;
        }
        if self.cursor_y + gh + ATLAS_CELL_PAD >= self.height {
            return None; // Atlas full; gracefully skip without panicking.
        }

        let ox = self.cursor_x;
        let oy = self.cursor_y;
        let atlas_w = self.width as usize;
        let pixels = &mut self.pixels;
        outlined.draw(|x, y, cov| {
            let px = (ox + x) as usize;
            let py = (oy + y) as usize;
            if let Some(cell) = pixels.get_mut(py * atlas_w + px) {
                *cell = (cov.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        });

        self.cursor_x += gw + ATLAS_CELL_PAD;
        self.row_height = self.row_height.max(gh);
        self.dirty = true;

        let wf = self.width as f32;
        let hf = self.height as f32;
        let entry = AtlasEntry {
            uv_min: [ox as f32 / wf, oy as f32 / hf],
            uv_max: [(ox + gw) as f32 / wf, (oy + gh) as f32 / hf],
            offset_x: bounds.min.x,
            offset_y: bounds.min.y,
            width: gw as f32,
            height: gh as f32,
        };
        self.entries.insert(gid, entry);
        Some(entry)
    }
}
