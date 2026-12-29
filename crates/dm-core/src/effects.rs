use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::keyframe::Keyable;
use crate::math::{Color, Quat, Vec2, Vec3, Vec4};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectType {
    #[default]
    Shader,
    Drawing,
    Text,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectCategory {
    Color,
    Blur,
    Distort,
    Transform,
    Stylize,
    Procedural,
    Matte,
    Opacity,
    Repeat,
    Drawing,
    Text,
    ThreeD,
    #[default]
    Other,
}

/// Parameter value types mapped directly to WGSL shader uniform types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataType {
    Float,
    Int,
    SolidColor,
    Vec2,
    Vec3,
    Vec4,
    Quat,
    Bool,
    Texture,
    String,
    None,
}

impl DataType {
    pub const fn wgsl_type(self) -> &'static str {
        match self {
            Self::Float => "f32",
            Self::Int => "i32",
            Self::SolidColor | Self::Vec4 => "vec4<f32>",
            Self::Vec2 => "vec2<f32>",
            Self::Vec3 => "vec3<f32>",
            Self::Quat => "mat4x4<f32>",
            Self::Bool => "bool",
            Self::Texture => "texture_2d<f32>",
            Self::String | Self::None => "",
        }
    }

    pub const fn is_keyable(self) -> bool {
        matches!(
            self,
            Self::Float
                | Self::SolidColor
                | Self::Vec2
                | Self::Vec3
                | Self::Vec4
                | Self::Quat
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SliderType {
    Float,
    Integer,
    Percent,
    RelativePercent,
    RelativeFloat,
    Angle,
    AngleRange,
    Seconds,
    Frames,
    Hz,
    Rpm,
    Kelvin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointType {
    Screen,
    Layer,
    Offset,
    Size,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectorStyle {
    Dropdown,
    Radio,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum XyzType {
    Rotate3D,
    Translate3D,
    Scale3D,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureSrcType {
    Content,
    Composition,
    User,
    Image,
    Buffer,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "control", rename_all = "snake_case")]
pub enum ParamControl {
    Slider {
        slider_type: SliderType,
        min: f32,
        max: f32,
        step: f32,
    },
    Spinner {
        min: f32,
        max: f32,
        step: f32,
    },
    Switch,
    Color,
    HueDisc,
    Selector {
        style: SelectorStyle,
        choices: Vec<(i32, String)>,
    },
    Point {
        point_type: PointType,
    },
    Xyz {
        xyz_type: XyzType,
    },
    Orient,
    Texture {
        src_type: TextureSrcType,
    },
    Section,
    Tip,
}

/// Declarative parameter definition that auto-generates Inspector UI & shader bindings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectParamDef {
    pub id: String,
    pub label: String,
    pub data_type: DataType,
    pub control: ParamControl,
    pub default_value: EffectParamValue,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum EffectParamValue {
    Float(Keyable<f32>),
    Int(i32),
    Color(Keyable<Color>),
    Vec2(Keyable<Vec2>),
    Vec3(Keyable<Vec3>),
    Vec4(Keyable<Vec4>),
    Quat(Keyable<Quat>),
    Bool(bool),
    Texture(Option<String>),
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectRenderPassDef {
    pub name: String,
    pub shader_id: String,
    pub reads_previous: bool,
    #[serde(default)]
    pub reads_backdrop: bool,
}

/// Data-driven schema describing a visual effect (loaded from TOML/JSON + original WGSL).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectSchema {
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: EffectCategory,
    #[serde(default)]
    pub tags: Vec<String>,
    pub effect_type: EffectType,
    #[serde(default)]
    pub params: Vec<EffectParamDef>,
    #[serde(default)]
    pub passes: Vec<EffectRenderPassDef>,
}

/// Applied effect instance attached to a scene element.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectRef {
    pub instance_id: u64,
    pub effect_id: String,
    pub enabled: bool,
    #[serde(default)]
    pub params: BTreeMap<String, EffectParamValue>,
}

/// Saved stack of effect instances.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectPreset {
    pub id: String,
    pub name: String,
    pub effects: Vec<EffectRef>,
}

/// All 20 parametric Live Shape primitives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveShapeKind {
    Rect,
    RoundRect,
    Circle,
    Ellipse,
    Triangle,
    Quad,
    Penta,
    Poly,
    Star,
    Arc,
    Pie,
    Arrow,
    Line,
    WideLine,
    Plus,
    Moon,
    Multifoil,
    Stamp,
    Teardrop,
    CalloutRoundRect,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveShapeRef {
    pub kind: LiveShapeKind,
    #[serde(default)]
    pub params: BTreeMap<String, Keyable<f32>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DrawingTool {
    #[default]
    Pen,
    Brush,
    Fill,
    Eraser,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StrokePoint {
    pub position: Vec2,
    pub pressure: f32,
    pub time_ms: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DrawingStroke {
    pub tool: DrawingTool,
    pub color: Color,
    pub width: f32,
    pub points: Vec<StrokePoint>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Drawing {
    pub strokes: Vec<DrawingStroke>,
}
