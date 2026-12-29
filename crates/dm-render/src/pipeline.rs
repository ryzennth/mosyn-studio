use dm_core::BlendingMode;

/// Embedded original WGSL shaders.
pub const BASE_WGSL: &str = include_str!("shaders/base.wgsl");
pub const BLEND_WGSL: &str = include_str!("shaders/blend.wgsl");
pub const EDGE_BLUR_WGSL: &str = include_str!("shaders/edge_blur.wgsl");
pub const KAWASE_BLUR_WGSL: &str = include_str!("shaders/kawase_blur.wgsl");
pub const PRESENT_WGSL: &str = include_str!("shaders/present.wgsl");

/// Working format for all offscreen ping-pong passes:
/// **HDR linear color space with premultiplied alpha** (`Rgba16Float`).
pub const WORK_TEXTURE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// Output boundary format for viewport presentation and 8-bit export/thumbnails.
pub const OUTPUT_TEXTURE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// Color & alpha contract enforced across every pass in `dm-render`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorPipeline {
    LinearPremultiplied,
}

impl ColorPipeline {
    pub const DEFAULT: Self = Self::LinearPremultiplied;
}

/// Maps all 29 [`BlendingMode`] variants to their WGSL switch IDs in `blend.wgsl`.
pub const fn blend_mode_id(mode: BlendingMode) -> u32 {
    match mode {
        BlendingMode::Normal => 0,
        BlendingMode::Multiply => 1,
        BlendingMode::Screen => 2,
        BlendingMode::Mask => 3,
        BlendingMode::ClippingMask => 4,
        BlendingMode::Exclude => 5,
        BlendingMode::Diff => 6,
        BlendingMode::Exclusion => 7,
        BlendingMode::Lighten => 8,
        BlendingMode::Darken => 9,
        BlendingMode::LighterColor => 10,
        BlendingMode::DarkerColor => 11,
        BlendingMode::ColorBurn => 12,
        BlendingMode::LinearBurn => 13,
        BlendingMode::ColorDodge => 14,
        BlendingMode::LinearDodge => 15,
        BlendingMode::Overlay => 16,
        BlendingMode::SoftLight => 17,
        BlendingMode::HardLight => 18,
        BlendingMode::SoftOverlay => 19,
        BlendingMode::VividLight => 20,
        BlendingMode::LinearLight => 21,
        BlendingMode::PinLight => 22,
        BlendingMode::Hue => 23,
        BlendingMode::Saturation => 24,
        BlendingMode::Color => 25,
        BlendingMode::Luminance => 26,
        BlendingMode::Subtract => 27,
        BlendingMode::Divide => 28,
    }
}
