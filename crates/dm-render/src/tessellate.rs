use bytemuck::{Pod, Zeroable};
use dm_core::{
    CompoundCubicBSpline, Drawing, DrawingTool, LiveShapeKind, LiveShapeRef, StrokeCap,
    StrokeJoin, Vec2,
};
use lyon_tessellation::geom::point;
use lyon_tessellation::path::Path;
use lyon_tessellation::{
    BuffersBuilder, FillOptions, FillTessellator, FillVertex, LineCap, LineJoin, StrokeOptions,
    StrokeTessellator, StrokeVertex, VertexBuffers,
};

use crate::error::RenderError;

/// GPU vertex format shared by all vector meshes and textured quads.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct Vertex2D {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    /// Linear RGBA multiplier (defaults to opaque white `[1, 1, 1, 1]`).
    pub color: [f32; 4],
}

impl Vertex2D {
    pub fn layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    offset: 8,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    offset: 16,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32x4,
                },
            ],
        }
    }
}

/// CPU-side indexed triangle mesh produced by vector tessellation.
#[derive(Debug, Clone, Default)]
pub struct Mesh2D {
    pub vertices: Vec<Vertex2D>,
    pub indices: Vec<u32>,
}

impl Mesh2D {
    /// Generates a centered quad spanning `[-half_w..half_w, -half_h..half_h]` with `[0..1]` UVs.
    pub fn quad(width: f32, height: f32) -> Self {
        let hw = width * 0.5;
        let hh = height * 0.5;
        Self {
            vertices: vec![
                Vertex2D {
                    pos: [-hw, -hh],
                    uv: [0.0, 0.0],
                    color: [1.0; 4],
                },
                Vertex2D {
                    pos: [hw, -hh],
                    uv: [1.0, 0.0],
                    color: [1.0; 4],
                },
                Vertex2D {
                    pos: [hw, hh],
                    uv: [1.0, 1.0],
                    color: [1.0; 4],
                },
                Vertex2D {
                    pos: [-hw, hh],
                    uv: [0.0, 1.0],
                    color: [1.0; 4],
                },
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
        }
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    pub fn append(&mut self, other: &Mesh2D) {
        let base = self.vertices.len() as u32;
        self.vertices.extend_from_slice(&other.vertices);
        self.indices.extend(other.indices.iter().map(|i| base + *i));
    }
}

/// Builds a `lyon` vector path from our core [`CompoundCubicBSpline`].
fn build_lyon_path(spline: &CompoundCubicBSpline) -> Path {
    let mut builder = Path::builder();
    for subpath in &spline.subpaths {
        let Some(first) = subpath.knots.first() else {
            continue;
        };
        builder.begin(point(first.position.x, first.position.y));
        let count = subpath.knots.len();
        let segs = if subpath.closed { count } else { count.saturating_sub(1) };
        for i in 0..segs {
            let a = &subpath.knots[i];
            let b = &subpath.knots[(i + 1) % count];
            let c1 = point(a.position.x + a.handle_out.x, a.position.y + a.handle_out.y);
            let c2 = point(b.position.x + b.handle_in.x, b.position.y + b.handle_in.y);
            let end = point(b.position.x, b.position.y);
            builder.cubic_bezier_to(c1, c2, end);
        }
        builder.end(subpath.closed);
    }
    builder.build()
}

fn normalize_uvs(vertices: &mut [Vertex2D]) {
    if vertices.is_empty() {
        return;
    }
    let mut min_x = f32::MAX;
    let mut min_y = f32::MAX;
    let mut max_x = f32::MIN;
    let mut max_y = f32::MIN;
    for v in vertices.iter() {
        min_x = min_x.min(v.pos[0]);
        min_y = min_y.min(v.pos[1]);
        max_x = max_x.max(v.pos[0]);
        max_y = max_y.max(v.pos[1]);
    }
    let w = (max_x - min_x).max(1e-4);
    let h = (max_y - min_y).max(1e-4);
    for v in vertices.iter_mut() {
        v.uv = [(v.pos[0] - min_x) / w, (v.pos[1] - min_y) / h];
    }
}

/// Tessellates the filled interior of a [`CompoundCubicBSpline`].
pub fn tessellate_spline_fill(spline: &CompoundCubicBSpline) -> Result<Mesh2D, RenderError> {
    let path = build_lyon_path(spline);
    fill_path(&path)
}

/// Tessellates the stroke outline of a [`CompoundCubicBSpline`].
pub fn tessellate_spline_stroke(
    spline: &CompoundCubicBSpline,
    width: f32,
    cap: StrokeCap,
    join: StrokeJoin,
) -> Result<Mesh2D, RenderError> {
    let path = build_lyon_path(spline);
    stroke_path(&path, width, cap, join)
}

/// Tessellates all non-eraser strokes in a [`Drawing`] layer into a colored mesh.
pub fn tessellate_drawing(drawing: &Drawing) -> Result<Mesh2D, RenderError> {
    let mut combined = Mesh2D::default();
    for stroke in &drawing.strokes {
        if stroke.tool == DrawingTool::Eraser || stroke.points.len() < 2 {
            continue;
        }
        let mut builder = Path::builder();
        let first = stroke.points[0].position;
        builder.begin(point(first.x, first.y));
        for pt in &stroke.points[1..] {
            builder.line_to(point(pt.position.x, pt.position.y));
        }
        builder.end(false);
        let path = builder.build();
        let width_mult = if stroke.tool == DrawingTool::Brush { 1.6 } else { 1.0 };
        let mut mesh = stroke_path(
            &path,
            stroke.width.max(1.0) * width_mult,
            StrokeCap::Round,
            StrokeJoin::Round,
        )?;
        let lin_premul = stroke.color.to_linear_premultiplied();
        for v in &mut mesh.vertices {
            v.color = lin_premul;
        }
        combined.append(&mesh);
    }
    Ok(combined)
}

fn fill_path(path: &Path) -> Result<Mesh2D, RenderError> {
    let mut geometry: VertexBuffers<Vertex2D, u32> = VertexBuffers::new();
    let mut tess = FillTessellator::new();
    tess.tessellate_path(
        path,
        &FillOptions::default().with_tolerance(0.10),
        &mut BuffersBuilder::new(&mut geometry, |v: FillVertex| Vertex2D {
            pos: [v.position().x, v.position().y],
            uv: [0.0, 0.0],
            color: [1.0; 4],
        }),
    )
    .map_err(|e| RenderError::Tessellation(e.to_string()))?;
    normalize_uvs(&mut geometry.vertices);
    Ok(Mesh2D {
        vertices: geometry.vertices,
        indices: geometry.indices,
    })
}

fn stroke_path(
    path: &Path,
    width: f32,
    cap: StrokeCap,
    join: StrokeJoin,
) -> Result<Mesh2D, RenderError> {
    let mut geometry: VertexBuffers<Vertex2D, u32> = VertexBuffers::new();
    let mut tess = StrokeTessellator::new();
    let lcap = match cap {
        StrokeCap::Butt => LineCap::Butt,
        StrokeCap::Round => LineCap::Round,
        StrokeCap::Square => LineCap::Square,
    };
    let ljoin = match join {
        StrokeJoin::Miter => LineJoin::Miter,
        StrokeJoin::Round => LineJoin::Round,
        StrokeJoin::Bevel => LineJoin::Bevel,
    };
    let opts = StrokeOptions::default()
        .with_line_width(width.max(0.5))
        .with_line_cap(lcap)
        .with_line_join(ljoin)
        .with_tolerance(0.10);

    tess.tessellate_path(
        path,
        &opts,
        &mut BuffersBuilder::new(&mut geometry, |v: StrokeVertex| Vertex2D {
            pos: [v.position().x, v.position().y],
            uv: [0.0, 0.0],
            color: [1.0; 4],
        }),
    )
    .map_err(|e| RenderError::Tessellation(e.to_string()))?;
    normalize_uvs(&mut geometry.vertices);
    Ok(Mesh2D {
        vertices: geometry.vertices,
        indices: geometry.indices,
    })
}

fn param(shape: &LiveShapeRef, key: &str, default: f32, min: f32, max: f32) -> f32 {
    shape
        .params
        .get(key)
        .map(|k| k.value.clamp(min, max))
        .unwrap_or(default)
        .clamp(min, max)
}

/// All 20 parametric [`LiveShapeKind`] variants.
pub const ALL_LIVE_SHAPES: [LiveShapeKind; 20] = [
    LiveShapeKind::Rect,
    LiveShapeKind::RoundRect,
    LiveShapeKind::Circle,
    LiveShapeKind::Ellipse,
    LiveShapeKind::Triangle,
    LiveShapeKind::Quad,
    LiveShapeKind::Penta,
    LiveShapeKind::Poly,
    LiveShapeKind::Star,
    LiveShapeKind::Arc,
    LiveShapeKind::Pie,
    LiveShapeKind::Arrow,
    LiveShapeKind::Line,
    LiveShapeKind::WideLine,
    LiveShapeKind::Plus,
    LiveShapeKind::Moon,
    LiveShapeKind::Multifoil,
    LiveShapeKind::Stamp,
    LiveShapeKind::Teardrop,
    LiveShapeKind::CalloutRoundRect,
];

/// Tessellates any of the 20 parametric [`LiveShapeRef`] primitives centered at origin.
pub fn tessellate_live_shape(
    shape: &LiveShapeRef,
    width: f32,
    height: f32,
) -> Result<Mesh2D, RenderError> {
    tessellate_live_shape_scaled(shape, width, height, 1.0, 1.0)
}

/// Scale-aware tessellation for parametric [`LiveShapeRef`] primitives.
///
/// For `RoundRect` (and curved shapes), computes arc radii & adaptive segment counts from real
/// world dimensions (`width * |scale_x|`, `height * |scale_y|`) and inverse-scales positions back
/// to local space so flattened pills and large circles remain perfectly circular and smooth.
pub fn tessellate_live_shape_scaled(
    shape: &LiveShapeRef,
    width: f32,
    height: f32,
    scale_x: f32,
    scale_y: f32,
) -> Result<Mesh2D, RenderError> {
    let sx = scale_x.abs().max(0.01);
    let sy = scale_y.abs().max(0.01);
    let eff_w = (width.max(2.0) * sx).max(2.0);
    let eff_h = (height.max(2.0) * sy).max(2.0);
    let hw = width.max(2.0) * 0.5;
    let hh = height.max(2.0) * 0.5;
    let mut builder = Path::builder();

    match shape.kind {
        LiveShapeKind::Rect => return Ok(Mesh2D::quad(width.max(2.0), height.max(2.0))),
        LiveShapeKind::RoundRect => {
            // Compute rounded corners in REAL world dimensions (`eff_w x eff_h`), then
            // inverse-scale back to local space so flattened pills never distort or pinch.
            let ehw = eff_w * 0.5;
            let ehh = eff_h * 0.5;
            let max_r = ehw.min(ehh);
            let r_param = shape.params.get("radius").map(|k| k.value);
            let r = match r_param {
                Some(raw) => raw.clamp(0.0, max_r),
                None => max_r * 0.28,
            };
            add_rounded_rect(&mut builder, ehw, ehh, r);
            let mut mesh = fill_path(&builder.build())?;
            let inv_x = 1.0 / sx;
            let inv_y = 1.0 / sy;
            for v in &mut mesh.vertices {
                v.pos[0] *= inv_x;
                v.pos[1] *= inv_y;
            }
            return Ok(mesh);
        }
        LiveShapeKind::Circle => {
            let er = (eff_w.min(eff_h)) * 0.5;
            let steps = adaptive_curve_steps(er, std::f32::consts::TAU);
            let r = hw.min(hh);
            add_ellipse(&mut builder, r, r, steps);
        }
        LiveShapeKind::Ellipse => {
            let max_er = (eff_w.max(eff_h * 0.72)) * 0.5;
            let steps = adaptive_curve_steps(max_er, std::f32::consts::TAU);
            add_ellipse(&mut builder, hw, hh * 0.72, steps);
        }
        LiveShapeKind::Triangle => {
            add_poly_pts(
                &mut builder,
                &[Vec2::new(0.0, -hh), Vec2::new(hw, hh), Vec2::new(-hw, hh)],
            );
        }
        LiveShapeKind::Quad => {
            let skew = param(shape, "skew", 0.22, -0.45, 0.45) * width;
            add_poly_pts(
                &mut builder,
                &[
                    Vec2::new(-hw + skew, -hh),
                    Vec2::new(hw + skew, -hh),
                    Vec2::new(hw - skew, hh),
                    Vec2::new(-hw - skew, hh),
                ],
            );
        }
        LiveShapeKind::Penta => {
            add_regular_polygon(&mut builder, 5, hw, hh, 1.0);
        }
        LiveShapeKind::Poly => {
            let sides = param(shape, "sides", 6.0, 3.0, 32.0).round() as usize;
            add_regular_polygon(&mut builder, sides, hw, hh, 1.0);
        }
        LiveShapeKind::Star => {
            let points = param(shape, "points", 5.0, 3.0, 24.0).round() as usize;
            let inner = param(shape, "inner_radius", 0.45, 0.1, 0.95);
            add_regular_polygon(&mut builder, points * 2, hw, hh, inner);
        }
        LiveShapeKind::Arc => {
            let start = param(shape, "start_angle", 0.0, -360.0, 360.0).to_radians();
            let sweep = param(shape, "sweep_angle", 220.0, 10.0, 355.0).to_radians();
            let thick = param(shape, "thickness", hw.min(hh) * 0.28, 2.0, hw.min(hh) * 0.9);
            let outer_r = hw.min(hh);
            let inner_r = (outer_r - thick).max(1.0);
            let steps = 40_usize;
            for i in 0..=steps {
                let a = start + sweep * (i as f32 / steps as f32);
                let p = point(a.cos() * outer_r, a.sin() * outer_r);
                if i == 0 {
                    builder.begin(p);
                } else {
                    builder.line_to(p);
                }
            }
            for i in (0..=steps).rev() {
                let a = start + sweep * (i as f32 / steps as f32);
                builder.line_to(point(a.cos() * inner_r, a.sin() * inner_r));
            }
            builder.end(true);
        }
        LiveShapeKind::Pie => {
            let start = param(shape, "start_angle", -90.0, -360.0, 360.0).to_radians();
            let sweep = param(shape, "sweep_angle", 270.0, 10.0, 359.0).to_radians();
            let steps = 40_usize;
            builder.begin(point(0.0, 0.0));
            for i in 0..=steps {
                let a = start + sweep * (i as f32 / steps as f32);
                builder.line_to(point(a.cos() * hw, a.sin() * hh));
            }
            builder.end(true);
        }
        LiveShapeKind::Arrow => {
            let shaft_h = param(shape, "shaft_height", 0.34, 0.1, 0.85) * hh;
            let head_len = param(shape, "head_len", 0.42, 0.15, 0.85) * width;
            let neck_x = hw - head_len;
            add_poly_pts(
                &mut builder,
                &[
                    Vec2::new(-hw, -shaft_h),
                    Vec2::new(neck_x, -shaft_h),
                    Vec2::new(neck_x, -hh),
                    Vec2::new(hw, 0.0),
                    Vec2::new(neck_x, hh),
                    Vec2::new(neck_x, shaft_h),
                    Vec2::new(-hw, shaft_h),
                ],
            );
        }
        LiveShapeKind::Line => {
            let thick = param(shape, "thickness", 6.0, 1.0, 80.0);
            builder.begin(point(-hw, 0.0));
            builder.line_to(point(hw, 0.0));
            builder.end(false);
            return stroke_path(&builder.build(), thick, StrokeCap::Round, StrokeJoin::Round);
        }
        LiveShapeKind::WideLine => {
            let thick = param(shape, "thickness", 28.0, 4.0, 160.0);
            builder.begin(point(-hw, 0.0));
            builder.line_to(point(hw, 0.0));
            builder.end(false);
            return stroke_path(&builder.build(), thick, StrokeCap::Butt, StrokeJoin::Miter);
        }
        LiveShapeKind::Plus => {
            let t = param(shape, "arm_width", 0.34, 0.1, 0.85);
            add_poly_pts(
                &mut builder,
                &[
                    Vec2::new(-t * hw, -hh),
                    Vec2::new(t * hw, -hh),
                    Vec2::new(t * hw, -t * hh),
                    Vec2::new(hw, -t * hh),
                    Vec2::new(hw, t * hh),
                    Vec2::new(t * hw, t * hh),
                    Vec2::new(t * hw, hh),
                    Vec2::new(-t * hw, hh),
                    Vec2::new(-t * hw, t * hh),
                    Vec2::new(-hw, t * hh),
                    Vec2::new(-hw, -t * hh),
                    Vec2::new(-t * hw, -t * hh),
                ],
            );
        }
        LiveShapeKind::Moon => {
            let phase = param(shape, "phase", 0.45, -0.8, 0.85);
            let r = hw.min(hh);
            let steps = 40_usize;
            for i in 0..=steps {
                let a = -std::f32::consts::FRAC_PI_2 + (i as f32 / steps as f32) * std::f32::consts::PI;
                let p = point(a.cos() * r, a.sin() * r);
                if i == 0 {
                    builder.begin(p);
                } else {
                    builder.line_to(p);
                }
            }
            for i in (0..=steps).rev() {
                let a = -std::f32::consts::FRAC_PI_2 + (i as f32 / steps as f32) * std::f32::consts::PI;
                builder.line_to(point(-a.cos() * r * phase, a.sin() * r));
            }
            builder.end(true);
        }
        LiveShapeKind::Multifoil => {
            let lobes = param(shape, "lobes", 8.0, 3.0, 20.0).round() as usize;
            let depth = param(shape, "depth", 0.2, 0.05, 0.5);
            let steps = 96_usize;
            for i in 0..steps {
                let a = (i as f32 / steps as f32) * std::f32::consts::TAU;
                let wave = 1.0 - depth * (1.0 - (a * lobes as f32).cos().abs());
                let p = point(a.cos() * hw * wave, a.sin() * hh * wave);
                if i == 0 {
                    builder.begin(p);
                } else {
                    builder.line_to(p);
                }
            }
            builder.end(true);
        }
        LiveShapeKind::Stamp => {
            let teeth = param(shape, "teeth", 12.0, 4.0, 40.0).round() as usize;
            let depth = param(shape, "depth", 0.86, 0.5, 0.98);
            add_regular_polygon(&mut builder, teeth * 2, hw, hh, depth);
        }
        LiveShapeKind::Teardrop => {
            let steps = 48_usize;
            let r = hw.min(hh) * 0.65;
            for i in 0..steps {
                let t = i as f32 / steps as f32;
                let a = t * std::f32::consts::TAU;
                // Classic teardrop curve pointing upward.
                let x = a.sin() * r * (1.0 - a.cos()) * 0.72;
                let y = -a.cos() * hh * 0.92;
                let p = point(x, y);
                if i == 0 {
                    builder.begin(p);
                } else {
                    builder.line_to(p);
                }
            }
            builder.end(true);
        }
        LiveShapeKind::CalloutRoundRect => {
            let r = param(shape, "radius", hw.min(hh) * 0.2, 0.0, hw.min(hh) * 0.45);
            let body_bottom = hh * 0.62;
            let tail_h = hh - body_bottom;
            let tail_x = param(shape, "tail_offset", -0.25, -0.65, 0.65) * hw;
            let pts = [
                Vec2::new(-hw + r, -hh),
                Vec2::new(hw - r, -hh),
                Vec2::new(hw, -hh + r),
                Vec2::new(hw, body_bottom - r),
                Vec2::new(hw - r, body_bottom),
                Vec2::new(tail_x + tail_h * 0.65, body_bottom),
                Vec2::new(tail_x, hh),
                Vec2::new(tail_x - tail_h * 0.55, body_bottom),
                Vec2::new(-hw + r, body_bottom),
                Vec2::new(-hw, body_bottom - r),
                Vec2::new(-hw, -hh + r),
            ];
            add_poly_pts(&mut builder, &pts);
        }
    }

    fill_path(&builder.build())
}

fn add_ellipse(builder: &mut lyon_tessellation::path::path::Builder, rx: f32, ry: f32, steps: usize) {
    for i in 0..steps {
        let a = (i as f32 / steps as f32) * std::f32::consts::TAU;
        let p = point(a.cos() * rx, a.sin() * ry);
        if i == 0 {
            builder.begin(p);
        } else {
            builder.line_to(p);
        }
    }
    builder.end(true);
}

fn add_poly_pts(builder: &mut lyon_tessellation::path::path::Builder, pts: &[Vec2]) {
    for (i, v) in pts.iter().enumerate() {
        if i == 0 {
            builder.begin(point(v.x, v.y));
        } else {
            builder.line_to(point(v.x, v.y));
        }
    }
    builder.end(true);
}

fn add_regular_polygon(
    builder: &mut lyon_tessellation::path::path::Builder,
    vertices: usize,
    hw: f32,
    hh: f32,
    inner_ratio: f32,
) {
    for i in 0..vertices {
        let angle = -std::f32::consts::FRAC_PI_2 + (i as f32 / vertices as f32) * std::f32::consts::TAU;
        let r_scale = if inner_ratio < 0.999 && i % 2 == 1 {
            inner_ratio
        } else {
            1.0
        };
        let p = point(angle.cos() * hw * r_scale, angle.sin() * hh * r_scale);
        if i == 0 {
            builder.begin(p);
        } else {
            builder.line_to(p);
        }
    }
    builder.end(true);
}

fn adaptive_curve_steps(radius: f32, arc_rad: f32) -> usize {
    let arc_len = (radius.max(1.0) * arc_rad.abs()).max(1.0);
    // Target ~2.0 px per chord segment for smooth anti-aliased curves at any scale.
    ((arc_len / 2.0).ceil() as usize).clamp(16, 256)
}

fn add_rounded_rect(
    builder: &mut lyon_tessellation::path::path::Builder,
    hw: f32,
    hh: f32,
    r: f32,
) {
    let r = r.clamp(0.0, hw.min(hh));
    if r <= 0.05 {
        add_poly_pts(
            builder,
            &[
                Vec2::new(-hw, -hh),
                Vec2::new(hw, -hh),
                Vec2::new(hw, hh),
                Vec2::new(-hw, hh),
            ],
        );
        return;
    }
    let corners = [
        (Vec2::new(hw - r, -hh + r), -std::f32::consts::FRAC_PI_2, 0.0),
        (Vec2::new(hw - r, hh - r), 0.0, std::f32::consts::FRAC_PI_2),
        (Vec2::new(-hw + r, hh - r), std::f32::consts::FRAC_PI_2, std::f32::consts::PI),
        (
            Vec2::new(-hw + r, -hh + r),
            std::f32::consts::PI,
            3.0 * std::f32::consts::FRAC_PI_2,
        ),
    ];
    let arc_steps = adaptive_curve_steps(r, std::f32::consts::FRAC_PI_2).clamp(16, 48);
    let mut started = false;
    for (center, a0, a1) in corners {
        for s in 0..=arc_steps {
            let t = s as f32 / arc_steps as f32;
            let a = a0 + (a1 - a0) * t;
            let p = point(center.x + a.cos() * r, center.y + a.sin() * r);
            if !started {
                builder.begin(p);
                started = true;
            } else {
                builder.line_to(p);
            }
        }
    }
    builder.end(true);
}
