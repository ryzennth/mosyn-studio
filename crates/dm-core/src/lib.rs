//! Mosyn Studio: Core domain model, animation engine, math, and undo/redo stack.

pub mod blending;
pub mod command;
pub mod easing;
pub mod effects;
pub mod error;
pub mod keyframe;
pub mod math;
pub mod scene;
pub mod spline;
pub mod timemapping;
pub mod transform;

pub use blending::{BlendCategory, BlendingMode};
pub use command::{
    AddElementCommand, BatchAddCommand, BatchRemoveCommand, BatchReplaceCommand, Command,
    GroupElementsCommand, RemoveElementCommand, ReorderElementCommand, SetParentCommand,
    UndoStack, UngroupElementCommand,
};
pub use easing::{Easing, Smoothing};
pub use effects::{
    DataType, Drawing, DrawingStroke, DrawingTool, EffectCategory, EffectParamDef,
    EffectParamValue, EffectPreset, EffectRef, EffectRenderPassDef, EffectSchema, EffectType,
    LiveShapeKind, LiveShapeRef, ParamControl, PointType, SelectorStyle, SliderType, StrokePoint,
    TextureSrcType, XyzType,
};
pub use error::CoreError;
pub use keyframe::{Keyable, Keyframe};
pub use math::{Color, Lerp, Mat4, Quat, Rect, Vec2, Vec3, Vec4};
pub use scene::{
    clamp_keyframe_local_time_ms, echo_keyframe_samples, parenting_helper_weights,
    quantize_layer_time_ms, EditMode, EditorState, ElementId, ElementTag, GroupBoundsMode,
    GroupMode, MediaInfo, PrecomposeType, Scene, SceneBookmark, SceneElement, SceneElementType,
    SceneSelection, SceneType, StyledText, StyledTextAlign, TextBoxMode, TextCaseTransform,
    TextVerticalAlign, TypewriterUnit, SCHEMA_VERSION,
};
pub use spline::{
    CBKnot, CompoundCubicBSpline, CubicBSpline, EdgeDecoration, EdgeDecorationDirection,
    EdgeDecorationType, FillType, GradientFill, GradientStop, GradientType, StrokeCap, StrokeJoin,
    TextureCropMode,
};
pub use timemapping::{ReTimingMethod, TimeMapping};
pub use transform::{CameraProperties, CameraType, KeyableTransform, Transform};
