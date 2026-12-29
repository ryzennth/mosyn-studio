use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlendCategory {
    Normal,
    Mask,
    Darken,
    Lighten,
    Contrast,
    Difference,
    Color,
}

/// Complete set of 29 compositing blend modes.
///
/// In `dm-render`, all modes are composited via **offscreen ping-pong render passes**
/// in linear color space with premultiplied alpha (no reliance on fixed-function blending).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BlendingMode {
    #[default]
    Normal,
    Multiply,
    Screen,
    Mask,
    ClippingMask,
    Exclude,
    Diff,
    Exclusion,
    Lighten,
    Darken,
    LighterColor,
    DarkerColor,
    ColorBurn,
    LinearBurn,
    ColorDodge,
    LinearDodge,
    Overlay,
    SoftLight,
    HardLight,
    SoftOverlay,
    VividLight,
    LinearLight,
    PinLight,
    Hue,
    Saturation,
    Color,
    Luminance,
    Subtract,
    Divide,
}

impl BlendingMode {
    pub const ALL: [Self; 29] = [
        Self::Normal,
        Self::Multiply,
        Self::Screen,
        Self::Mask,
        Self::ClippingMask,
        Self::Exclude,
        Self::Diff,
        Self::Exclusion,
        Self::Lighten,
        Self::Darken,
        Self::LighterColor,
        Self::DarkerColor,
        Self::ColorBurn,
        Self::LinearBurn,
        Self::ColorDodge,
        Self::LinearDodge,
        Self::Overlay,
        Self::SoftLight,
        Self::HardLight,
        Self::SoftOverlay,
        Self::VividLight,
        Self::LinearLight,
        Self::PinLight,
        Self::Hue,
        Self::Saturation,
        Self::Color,
        Self::Luminance,
        Self::Subtract,
        Self::Divide,
    ];

    pub const fn category(self) -> BlendCategory {
        match self {
            Self::Normal => BlendCategory::Normal,
            Self::Mask | Self::ClippingMask | Self::Exclude => BlendCategory::Mask,
            Self::Darken
            | Self::Multiply
            | Self::ColorBurn
            | Self::LinearBurn
            | Self::DarkerColor => BlendCategory::Darken,
            Self::Lighten
            | Self::Screen
            | Self::ColorDodge
            | Self::LinearDodge
            | Self::LighterColor => BlendCategory::Lighten,
            Self::Overlay
            | Self::SoftLight
            | Self::HardLight
            | Self::SoftOverlay
            | Self::VividLight
            | Self::LinearLight
            | Self::PinLight => BlendCategory::Contrast,
            Self::Diff | Self::Exclusion | Self::Subtract | Self::Divide => {
                BlendCategory::Difference
            }
            Self::Hue | Self::Saturation | Self::Color | Self::Luminance => BlendCategory::Color,
        }
    }

    /// True when the mode requires reading the accumulated destination texture in a ping-pong pass.
    pub const fn requires_backing_store(self) -> bool {
        !matches!(self, Self::Normal)
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Multiply => "Multiply",
            Self::Screen => "Screen",
            Self::Mask => "Mask",
            Self::ClippingMask => "Clipping Mask",
            Self::Exclude => "Exclude",
            Self::Diff => "Difference",
            Self::Exclusion => "Exclusion",
            Self::Lighten => "Lighten",
            Self::Darken => "Darken",
            Self::LighterColor => "Lighter Color",
            Self::DarkerColor => "Darker Color",
            Self::ColorBurn => "Color Burn",
            Self::LinearBurn => "Linear Burn",
            Self::ColorDodge => "Color Dodge",
            Self::LinearDodge => "Linear Dodge",
            Self::Overlay => "Overlay",
            Self::SoftLight => "Soft Light",
            Self::HardLight => "Hard Light",
            Self::SoftOverlay => "Soft Overlay",
            Self::VividLight => "Vivid Light",
            Self::LinearLight => "Linear Light",
            Self::PinLight => "Pin Light",
            Self::Hue => "Hue",
            Self::Saturation => "Saturation",
            Self::Color => "Color",
            Self::Luminance => "Luminance",
            Self::Subtract => "Subtract",
            Self::Divide => "Divide",
        }
    }
}
