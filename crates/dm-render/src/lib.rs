//! Mosyn Studio: GPU compositor (`wgpu`) operating strictly in
//! **linear color space** with **premultiplied alpha** and **offscreen ping-pong render passes**
//! for all 29 [`dm_core::BlendingMode`]s.

pub mod compositor;
pub mod error;
pub mod pipeline;
pub mod tessellate;
pub mod text;

pub use compositor::{
    linear_premul_to_srgb_straight_rgba8, OffscreenRenderer, OffscreenTarget, PingPongTargets,
};
pub use error::RenderError;
pub use pipeline::{
    blend_mode_id, ColorPipeline, BASE_WGSL, BLEND_WGSL, EDGE_BLUR_WGSL, KAWASE_BLUR_WGSL,
    OUTPUT_TEXTURE_FORMAT, PRESENT_WGSL, WORK_TEXTURE_FORMAT,
};
pub use tessellate::{
    tessellate_drawing, tessellate_live_shape, tessellate_live_shape_scaled,
    tessellate_spline_fill, tessellate_spline_stroke, ALL_LIVE_SHAPES, Mesh2D, Vertex2D,
};
pub use text::{
    bucket_font_px, measure_text_metrics, recommended_atlas_size, FontAtlas, TextBoundsRect,
    TextMetrics,
};
