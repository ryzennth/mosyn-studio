use serde::{Deserialize, Serialize};

use crate::keyframe::Keyable;
use crate::math::{Color, Lerp, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FillType {
    None,
    #[default]
    Color,
    Media,
    Gradient,
    Intrinsic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GradientType {
    #[default]
    Linear,
    Radial,
    Sweep,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GradientStop {
    pub offset: f32,
    pub color: Color,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GradientFill {
    pub gradient_type: GradientType,
    pub start: Keyable<Vec2>,
    pub end: Keyable<Vec2>,
    pub stops: Vec<GradientStop>,
}

impl Default for GradientFill {
    fn default() -> Self {
        Self {
            gradient_type: GradientType::Linear,
            start: Keyable::constant(Vec2::new(0.0, -0.5)),
            end: Keyable::constant(Vec2::new(0.0, 0.5)),
            stops: vec![
                GradientStop {
                    offset: 0.0,
                    color: Color::WHITE,
                },
                GradientStop {
                    offset: 1.0,
                    color: Color::rgb(0.2, 0.5, 1.0),
                },
            ],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureCropMode {
    Stretch,
    Fit,
    #[default]
    Fill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StrokeCap {
    Butt,
    #[default]
    Round,
    Square,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StrokeJoin {
    Miter,
    #[default]
    Round,
    Bevel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeDecorationType {
    Border,
    Shadow,
    Glow,
    Stroke,
    #[default]
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeDecorationDirection {
    Inner,
    #[default]
    Center,
    Outer,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EdgeDecoration {
    pub decoration_type: EdgeDecorationType,
    pub direction: EdgeDecorationDirection,
    pub enabled: bool,
    pub color: Color,
    pub alpha: f32,
    pub size: f32,
    pub hardness: f32,
    pub offset: Vec2,
    pub cap: StrokeCap,
    pub join: StrokeJoin,
}

impl Default for EdgeDecoration {
    fn default() -> Self {
        Self {
            decoration_type: EdgeDecorationType::None,
            direction: EdgeDecorationDirection::Center,
            enabled: false,
            color: Color::BLACK,
            alpha: 1.0,
            size: 4.0,
            hardness: 1.0,
            offset: Vec2::ZERO,
            cap: StrokeCap::Round,
            join: StrokeJoin::Round,
        }
    }
}

impl Lerp for EdgeDecoration {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        Self {
            decoration_type: other.decoration_type,
            direction: other.direction,
            enabled: if t < 0.5 { self.enabled } else { other.enabled },
            color: self.color.lerp(&other.color, t),
            alpha: self.alpha.lerp(&other.alpha, t),
            size: self.size.lerp(&other.size, t),
            hardness: self.hardness.lerp(&other.hardness, t),
            offset: self.offset.lerp(&other.offset, t),
            cap: other.cap,
            join: other.join,
        }
    }
}

/// Bezier knot in a cubic B-spline path.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct CBKnot {
    pub position: Vec2,
    pub handle_in: Vec2,
    pub handle_out: Vec2,
}

impl Lerp for CBKnot {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        Self {
            position: self.position.lerp(&other.position, t),
            handle_in: self.handle_in.lerp(&other.handle_in, t),
            handle_out: self.handle_out.lerp(&other.handle_out, t),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CubicBSpline {
    pub knots: Vec<CBKnot>,
    pub closed: bool,
}

impl Lerp for CubicBSpline {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        if self.knots.len() != other.knots.len() {
            return if t < 0.5 { self.clone() } else { other.clone() };
        }
        let knots = self
            .knots
            .iter()
            .zip(other.knots.iter())
            .map(|(a, b)| a.lerp(b, t))
            .collect();
        Self {
            knots,
            closed: other.closed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CompoundCubicBSpline {
    pub subpaths: Vec<CubicBSpline>,
}

impl Lerp for CompoundCubicBSpline {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        if self.subpaths.len() != other.subpaths.len() {
            return if t < 0.5 { self.clone() } else { other.clone() };
        }
        let subpaths = self
            .subpaths
            .iter()
            .zip(other.subpaths.iter())
            .map(|(a, b)| a.lerp(b, t))
            .collect();
        Self { subpaths }
    }
}
