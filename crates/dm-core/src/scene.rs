use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::blending::BlendingMode;
use crate::effects::{Drawing, EffectRef, LiveShapeRef};
use crate::error::CoreError;
use crate::keyframe::Keyable;
use crate::math::{Color, Mat4};
use crate::spline::{CompoundCubicBSpline, EdgeDecoration, FillType, GradientFill, TextureCropMode};
use crate::timemapping::ReTimingMethod;
use crate::transform::{CameraProperties, KeyableTransform};

/// Current schema version for `.dmproj` / `scene.json` files.
pub const SCHEMA_VERSION: u32 = 1;

pub type ElementId = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SceneType {
    #[default]
    Scene,
    Element,
    Preset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrecomposeType {
    #[default]
    Off,
    Dynamic,
    Fixed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupBoundsMode {
    WrapElements,
    MatchScene,
    UnionElementsScene,
    #[default]
    Auto,
}

/// Compositing mode for a nested `SceneElementType::Scene` group container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupMode {
    /// Standard group: composites all children back-to-front in an isolated buffer.
    #[default]
    Normal,
    /// Mask group: topmost child (`elements[0]`) masks the children below it (`elements[1..]`).
    Mask,
    /// Exclude group: topmost child (`elements[0]`) punches a hole out of the children below it (`elements[1..]`).
    Exclude,
}

/// All 12 color tags available for timeline organization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ElementTag {
    #[default]
    None,
    Ruby,
    Red,
    Orange,
    Yellow,
    Green,
    Blue,
    DarkBlue,
    Purple,
    Magenta,
    Gray,
    Black,
}

/// All 7 scene layer types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SceneElementType {
    Shape,
    Drawing,
    Scene,
    Text,
    Audio,
    Camera,
    NullObject,
}

impl SceneElementType {
    pub const fn is_renderable(self) -> bool {
        matches!(self, Self::Shape | Self::Drawing | Self::Scene | Self::Text)
    }

    pub const fn has_transform(self) -> bool {
        !matches!(self, Self::Audio)
    }

    pub const fn has_visual_effects(self) -> bool {
        matches!(self, Self::Shape | Self::Drawing | Self::Scene | Self::Text)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StyledTextAlign {
    #[default]
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextCaseTransform {
    #[default]
    None,
    Uppercase,
    Lowercase,
    TitleCase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextVerticalAlign {
    Top,
    #[default]
    Middle,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextBoxMode {
    #[default]
    AutoWidth,
    ParagraphBox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TypewriterUnit {
    #[default]
    Character,
    Word,
}

fn default_font_style() -> String {
    "Regular".to_string()
}

fn default_line_height() -> Keyable<f32> {
    Keyable::constant(1.2)
}

fn default_box_width() -> f32 {
    720.0
}

fn default_pad_x() -> f32 {
    24.0
}

fn default_pad_y() -> f32 {
    12.0
}

fn default_radius() -> f32 {
    10.0
}

fn default_unit_one() -> Keyable<f32> {
    Keyable::constant(1.0)
}

fn default_bg_highlight_color() -> Color {
    Color::rgba(0.10, 0.12, 0.18, 0.85)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StyledText {
    pub content: String,
    pub font_family: String,
    #[serde(default = "default_font_style")]
    pub font_style: String,
    pub size: Keyable<f32>,
    pub color: Keyable<Color>,
    pub align: StyledTextAlign,
    #[serde(default)]
    pub v_align: TextVerticalAlign,
    #[serde(default)]
    pub box_mode: TextBoxMode,
    #[serde(default = "default_box_width")]
    pub box_width: f32,
    #[serde(default)]
    pub case_transform: TextCaseTransform,
    pub line_spacing: f32,
    #[serde(default = "default_line_height")]
    pub line_height: Keyable<f32>,
    pub letter_spacing: f32,
    #[serde(default)]
    pub tracking: Keyable<f32>,
    #[serde(default)]
    pub word_spacing: f32,
    #[serde(default)]
    pub bg_highlight_enabled: bool,
    #[serde(default = "default_bg_highlight_color")]
    pub bg_highlight_color: Color,
    #[serde(default = "default_pad_x")]
    pub bg_highlight_pad_x: f32,
    #[serde(default = "default_pad_y")]
    pub bg_highlight_pad_y: f32,
    #[serde(default = "default_radius")]
    pub bg_highlight_radius: f32,
    #[serde(default)]
    pub typewriter_enabled: bool,
    #[serde(default)]
    pub typewriter_unit: TypewriterUnit,
    #[serde(default)]
    pub typewriter_start: Keyable<f32>,
    #[serde(default = "default_unit_one")]
    pub typewriter_end: Keyable<f32>,
}

impl Default for StyledText {
    fn default() -> Self {
        Self {
            content: "Editorial Title".to_string(),
            font_family: "sans-serif".to_string(),
            font_style: default_font_style(),
            size: Keyable::constant(72.0),
            color: Keyable::constant(Color::WHITE),
            align: StyledTextAlign::Center,
            v_align: TextVerticalAlign::Middle,
            box_mode: TextBoxMode::AutoWidth,
            box_width: default_box_width(),
            case_transform: TextCaseTransform::None,
            line_spacing: 1.2,
            line_height: default_line_height(),
            letter_spacing: 0.0,
            tracking: Keyable::constant(0.0),
            word_spacing: 0.0,
            bg_highlight_enabled: false,
            bg_highlight_color: default_bg_highlight_color(),
            bg_highlight_pad_x: default_pad_x(),
            bg_highlight_pad_y: default_pad_y(),
            bg_highlight_radius: default_radius(),
            typewriter_enabled: false,
            typewriter_unit: TypewriterUnit::Character,
            typewriter_start: Keyable::constant(0.0),
            typewriter_end: default_unit_one(),
        }
    }
}

impl StyledText {
    /// Applies case transformation safely for arbitrary Unicode strings.
    pub fn apply_case_transform(text: &str, mode: TextCaseTransform) -> String {
        match mode {
            TextCaseTransform::None => text.to_string(),
            TextCaseTransform::Uppercase => text.to_uppercase(),
            TextCaseTransform::Lowercase => text.to_lowercase(),
            TextCaseTransform::TitleCase => {
                let mut out = String::with_capacity(text.len());
                let mut cap_next = true;
                for ch in text.chars() {
                    if ch.is_whitespace() || ch == '-' || ch == '/' {
                        cap_next = true;
                        out.push(ch);
                    } else if cap_next {
                        for u in ch.to_uppercase() {
                            out.push(u);
                        }
                        cap_next = false;
                    } else {
                        for l in ch.to_lowercase() {
                            out.push(l);
                        }
                    }
                }
                out
            }
        }
    }

    /// Slices text cleanly according to a `[start, end]` range (0.0..=1.0) per character or word.
    pub fn apply_typewriter(text: &str, unit: TypewriterUnit, start: f32, end: f32) -> String {
        if text.is_empty() {
            return String::new();
        }
        let s = start.clamp(0.0, 1.0);
        let e = end.clamp(0.0, 1.0);
        if e <= s {
            return String::new();
        }
        match unit {
            TypewriterUnit::Character => {
                let chars: Vec<char> = text.chars().collect();
                let n = chars.len();
                let i0 = ((n as f32) * s).floor() as usize;
                let i1 = ((n as f32) * e).ceil() as usize;
                chars[i0.min(n)..i1.min(n)].iter().collect()
            }
            TypewriterUnit::Word => {
                // Preserve exact line breaks and whitespace runs while counting word tokens.
                let mut tokens: Vec<&str> = Vec::new();
                let mut word_indices: Vec<usize> = Vec::new();
                let mut start_byte = 0_usize;
                let mut in_ws = text.chars().next().is_some_and(|c| c.is_whitespace());
                for (bi, ch) in text.char_indices() {
                    let ws = ch.is_whitespace();
                    if ws != in_ws {
                        let tok = &text[start_byte..bi];
                        if !in_ws {
                            word_indices.push(tokens.len());
                        }
                        tokens.push(tok);
                        start_byte = bi;
                        in_ws = ws;
                    }
                }
                if start_byte < text.len() {
                    let tok = &text[start_byte..];
                    if !in_ws {
                        word_indices.push(tokens.len());
                    }
                    tokens.push(tok);
                }
                let nw = word_indices.len();
                if nw == 0 {
                    return String::new();
                }
                let w0 = ((nw as f32) * s).floor() as usize;
                let w1 = ((nw as f32) * e).ceil() as usize;
                if w0 >= w1 || w0 >= nw {
                    return String::new();
                }
                let first_tok = word_indices[w0.min(nw - 1)];
                let last_tok = word_indices[w1.saturating_sub(1).min(nw - 1)];
                tokens[first_tok..=last_tok].concat()
            }
        }
    }

    /// Word-wraps `text` into lines fitting within `max_width` using `measure_fn`.
    /// Always preserves explicit newlines and handles single words wider than `max_width` safely.
    pub fn wrap_lines(
        text: &str,
        max_width: f32,
        measure_fn: impl Fn(&str) -> f32,
    ) -> Vec<String> {
        if text.is_empty() {
            return vec![String::new()];
        }
        let limit = max_width.max(16.0);
        let mut out = Vec::new();
        for paragraph in text.split('\n') {
            if paragraph.is_empty() {
                out.push(String::new());
                continue;
            }
            let mut current = String::new();
            for word in paragraph.split_whitespace() {
                if current.is_empty() {
                    if measure_fn(word) <= limit {
                        current.push_str(word);
                    } else {
                        // Break oversized word character-by-character so nothing overflows or panics.
                        let mut chunk = String::new();
                        for ch in word.chars() {
                            let mut cand = chunk.clone();
                            cand.push(ch);
                            if !chunk.is_empty() && measure_fn(&cand) > limit {
                                out.push(std::mem::take(&mut chunk));
                            }
                            chunk.push(ch);
                        }
                        if !chunk.is_empty() {
                            current = chunk;
                        }
                    }
                } else {
                    let cand = format!("{current} {word}");
                    if measure_fn(&cand) <= limit {
                        current = cand;
                    } else {
                        out.push(std::mem::take(&mut current));
                        if measure_fn(word) <= limit {
                            current.push_str(word);
                        } else {
                            let mut chunk = String::new();
                            for ch in word.chars() {
                                let mut c2 = chunk.clone();
                                c2.push(ch);
                                if !chunk.is_empty() && measure_fn(&c2) > limit {
                                    out.push(std::mem::take(&mut chunk));
                                }
                                chunk.push(ch);
                            }
                            current = chunk;
                        }
                    }
                }
            }
            if !current.is_empty() {
                out.push(current);
            }
        }
        if out.is_empty() {
            out.push(String::new());
        }
        out
    }

    /// Evaluates the final display string at `local_t` (case transform + typewriter reveal).
    pub fn effective_text(&self, local_t: f64) -> String {
        let cased = Self::apply_case_transform(&self.content, self.case_transform);
        if self.typewriter_enabled {
            let s = self.typewriter_start.evaluate(local_t);
            let e = self.typewriter_end.evaluate(local_t);
            Self::apply_typewriter(&cased, self.typewriter_unit, s, e)
        } else {
            cased
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneBookmark {
    pub time_ms: i32,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaInfo {
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub duration_ms: i64,
    pub has_audio: bool,
    pub has_video: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneElement {
    pub id: ElementId,
    pub label: String,
    pub element_type: SceneElementType,
    pub tag: ElementTag,
    pub hidden: bool,
    pub parent: Option<ElementId>,
    pub start_time_ms: i32,
    pub end_time_ms: i32,
    pub in_time_ms: i32,
    pub out_time_ms: i32,
    pub loop_media: bool,
    pub speed_map: Keyable<f32>,
    pub transform: KeyableTransform,
    pub blending_mode: BlendingMode,
    pub clipping_mask: bool,
    pub fill_type: FillType,
    pub fill_color: Keyable<Color>,
    pub fill_gradient: Option<GradientFill>,
    pub fill_media: Option<String>,
    pub media_fill_mode: TextureCropMode,
    pub outline: Option<CompoundCubicBSpline>,
    pub live_shape: Option<LiveShapeRef>,
    pub drawing: Option<Drawing>,
    pub text: Option<StyledText>,
    pub stroke: Option<Keyable<EdgeDecoration>>,
    pub borders: Vec<Keyable<EdgeDecoration>>,
    pub drop_shadow: Option<Keyable<EdgeDecoration>>,
    pub gain: Keyable<f32>,
    #[serde(default)]
    pub fade_in_ms: i32,
    #[serde(default)]
    pub fade_out_ms: i32,
    pub audio_src: Option<String>,
    pub camera_properties: Option<CameraProperties>,
    pub nested_scene: Option<Box<Scene>>,
    pub linked_scene_uuid: Option<Uuid>,
    pub group_bounds_mode: GroupBoundsMode,
    #[serde(default)]
    pub group_mode: GroupMode,
    pub effects: Vec<EffectRef>,
}

impl SceneElement {
    pub fn new(id: ElementId, label: impl Into<String>, element_type: SceneElementType) -> Self {
        Self {
            id,
            label: label.into(),
            element_type,
            tag: ElementTag::None,
            hidden: false,
            parent: None,
            start_time_ms: 0,
            end_time_ms: 5000,
            in_time_ms: 0,
            out_time_ms: 5000,
            loop_media: false,
            speed_map: Keyable::constant(1.0),
            transform: KeyableTransform::default(),
            blending_mode: BlendingMode::Normal,
            clipping_mask: false,
            fill_type: if matches!(
                element_type,
                SceneElementType::Shape | SceneElementType::Text
            ) {
                FillType::Color
            } else {
                FillType::None
            },
            fill_color: Keyable::constant(if element_type == SceneElementType::Text {
                Color::WHITE
            } else {
                Color::rgb(0.25, 0.55, 0.95)
            }),
            fill_gradient: None,
            fill_media: None,
            media_fill_mode: TextureCropMode::Fill,
            outline: None,
            live_shape: None,
            drawing: (element_type == SceneElementType::Drawing).then(Drawing::default),
            text: (element_type == SceneElementType::Text).then(StyledText::default),
            stroke: None,
            borders: Vec::new(),
            drop_shadow: None,
            gain: Keyable::constant(1.0),
            fade_in_ms: 0,
            fade_out_ms: 0,
            audio_src: None,
            camera_properties: (element_type == SceneElementType::Camera)
                .then(CameraProperties::default),
            nested_scene: None,
            linked_scene_uuid: None,
            group_bounds_mode: GroupBoundsMode::Auto,
            group_mode: GroupMode::Normal,
            effects: Vec::new(),
        }
    }

    pub fn is_active_at(&self, scene_time_ms: f64) -> bool {
        !self.hidden
            && scene_time_ms >= f64::from(self.start_time_ms)
            && scene_time_ms <= f64::from(self.end_time_ms)
    }

    pub fn local_time_ms(&self, scene_time_ms: f64) -> f64 {
        scene_time_ms - f64::from(self.start_time_ms)
    }
}

/// Root composition / document model.
fn default_auto_duration() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub id: Uuid,
    pub format_version: u32,
    pub title: String,
    pub scene_type: SceneType,
    pub width: u32,
    pub height: u32,
    pub export_width: u32,
    pub export_height: u32,
    /// Frames per 100 seconds (e.g., `3000` = 30.00 fps, `2997` = 29.97 fps, `6000` = 60.00 fps).
    pub frames_per_hundred_seconds: u32,
    pub total_time_ms: i32,
    #[serde(default = "default_auto_duration")]
    pub auto_duration: bool,
    pub thumbnail_time_ms: i32,
    pub background: Color,
    pub precompose: PrecomposeType,
    pub re_timing_method: ReTimingMethod,
    pub re_timing_in_mark_ms: i32,
    pub re_timing_out_mark_ms: i32,
    pub re_timing_adapt_frame_rate: bool,
    pub bookmarks: BTreeMap<i32, SceneBookmark>,
    pub media_info: BTreeMap<String, MediaInfo>,
    pub elements: Vec<SceneElement>,
    pub modified_epoch_ms: i64,
}

impl Default for Scene {
    fn default() -> Self {
        Self::new("Untitled Project", 1920, 1080, 3000, 10_000)
    }
}

impl Scene {
    pub fn new(
        title: impl Into<String>,
        width: u32,
        height: u32,
        frames_per_hundred_seconds: u32,
        total_time_ms: i32,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            format_version: SCHEMA_VERSION,
            title: title.into(),
            scene_type: SceneType::Scene,
            width,
            height,
            export_width: width,
            export_height: height,
            frames_per_hundred_seconds: frames_per_hundred_seconds.max(100),
            total_time_ms: total_time_ms.max(100),
            auto_duration: true,
            thumbnail_time_ms: 0,
            background: Color::BLACK,
            precompose: PrecomposeType::Off,
            re_timing_method: ReTimingMethod::Off,
            re_timing_in_mark_ms: 0,
            re_timing_out_mark_ms: total_time_ms.max(100),
            re_timing_adapt_frame_rate: false,
            bookmarks: BTreeMap::new(),
            media_info: BTreeMap::new(),
            elements: Vec::new(),
            modified_epoch_ms: 0,
        }
    }

    pub fn fps(&self) -> f64 {
        f64::from(self.frames_per_hundred_seconds) / 100.0
    }

    pub fn next_element_id(&self) -> ElementId {
        self.elements.iter().map(|e| e.id).max().unwrap_or(0) + 1
    }

    pub fn element(&self, id: ElementId) -> Option<&SceneElement> {
        self.elements.iter().find(|e| e.id == id)
    }

    pub fn element_mut(&mut self, id: ElementId) -> Option<&mut SceneElement> {
        self.elements.iter_mut().find(|e| e.id == id)
    }

    /// Recursively locates an element by ID inside the root scene or any nested group.
    pub fn element_deep(&self, id: ElementId) -> Option<&SceneElement> {
        for el in &self.elements {
            if el.id == id {
                return Some(el);
            }
            if let Some(sub) = el.nested_scene.as_deref() {
                if let Some(found) = sub.element_deep(id) {
                    return Some(found);
                }
            }
        }
        None
    }

    /// Recursively locates a mutable element by ID inside the root scene or any nested group.
    pub fn element_deep_mut(&mut self, id: ElementId) -> Option<&mut SceneElement> {
        for el in &mut self.elements {
            if el.id == id {
                return Some(el);
            }
            if let Some(sub) = el.nested_scene.as_deref_mut() {
                if let Some(found) = sub.element_deep_mut(id) {
                    return Some(found);
                }
            }
        }
        None
    }

    /// Returns the ID of the direct root-level element that equals `id` or contains `id`
    /// inside its nested group hierarchy.
    pub fn root_element_id_of(&self, id: ElementId) -> Option<ElementId> {
        for el in &self.elements {
            if el.id == id {
                return Some(el.id);
            }
            if let Some(sub) = el.nested_scene.as_deref() {
                if sub.element_deep(id).is_some() {
                    return Some(el.id);
                }
            }
        }
        None
    }

    /// Returns the cumulative project-space start time (ms) of `id`, accounting for
    /// enclosing group `start_time_ms` offsets.
    pub fn element_global_start_ms(&self, id: ElementId) -> Option<i32> {
        for el in &self.elements {
            if el.id == id {
                return Some(el.start_time_ms);
            }
            if let Some(sub) = el.nested_scene.as_deref() {
                if let Some(inner) = sub.element_global_start_ms(id) {
                    return Some(el.start_time_ms.saturating_add(inner));
                }
            }
        }
        None
    }

    pub fn index_of(&self, id: ElementId) -> Option<usize> {
        self.elements.iter().position(|e| e.id == id)
    }

    /// Sets `child.parent = parent` while preventing self-parenting and cycles.
    ///
    /// Supports layers at the root level and layers inside nested groups (parenting
    /// inside a group is strictly scoped to that group's `nested_scene` so isolated
    /// group rendering and XML round-trips remain valid).
    pub fn set_parent(
        &mut self,
        child: ElementId,
        parent: Option<ElementId>,
    ) -> Result<(), CoreError> {
        if self.element(child).is_some() {
            if let Some(p) = parent {
                if self.element(p).is_none() {
                    return Err(CoreError::ElementNotFound(p));
                }
                if self.would_create_cycle(child, p) {
                    return Err(CoreError::ParentCycle { child, parent: p });
                }
            }
            if let Some(el) = self.element_mut(child) {
                el.parent = parent;
            }
            return Ok(());
        }
        for el in &mut self.elements {
            if let Some(sub) = el.nested_scene.as_deref_mut() {
                match sub.set_parent(child, parent) {
                    Ok(()) => return Ok(()),
                    Err(CoreError::ElementNotFound(missing)) if missing == child => continue,
                    Err(e) => return Err(e),
                }
            }
        }
        Err(CoreError::ElementNotFound(child))
    }

    pub fn would_create_cycle(&self, child: ElementId, candidate_parent: ElementId) -> bool {
        let mut cursor = Some(candidate_parent);
        let mut visited = HashSet::new();
        while let Some(id) = cursor {
            if id == child || !visited.insert(id) {
                return true;
            }
            cursor = self.element(id).and_then(|e| e.parent);
        }
        false
    }

    /// Resolves world-space transform matrix for an element including its parent hierarchy.
    ///
    /// When called on the root scene with an element inside a nested group, combines the
    /// enclosing group's world matrix with the child's local-group world matrix.
    pub fn resolve_world_matrix(
        &self,
        id: ElementId,
        scene_time_ms: f64,
    ) -> Result<Mat4, CoreError> {
        if self.element(id).is_some() {
            let mut chain = Vec::new();
            let mut visited = HashSet::new();
            let mut cursor = Some(id);
            while let Some(curr) = cursor {
                if !visited.insert(curr) {
                    return Err(CoreError::ParentCycle {
                        child: id,
                        parent: curr,
                    });
                }
                let el = self.element(curr).ok_or(CoreError::ElementNotFound(curr))?;
                chain.push(el);
                cursor = el.parent;
            }
            let mut world = Mat4::IDENTITY;
            for (depth, el) in chain.into_iter().rev().enumerate() {
                let eff_time = quantize_layer_time_ms(el, scene_time_ms);
                let local_t = el.local_time_ms(eff_time);
                let local = el.transform.evaluate(local_t).local_matrix();
                if depth > 0 {
                    if let Some((wx, wy, wr, ws)) = parenting_helper_weights(el, local_t) {
                        world = blend_parent_matrix(world, wx, wy, wr, ws);
                    }
                }
                world = world.mul(local);
            }
            return Ok(world);
        }
        for el in &self.elements {
            if let Some(sub) = el.nested_scene.as_deref() {
                if sub.element_deep(id).is_some() {
                    let group_world = self.resolve_world_matrix(el.id, scene_time_ms)?;
                    let eff_time = quantize_layer_time_ms(el, scene_time_ms);
                    let group_local_t = el.local_time_ms(eff_time);
                    let child_world = sub.resolve_world_matrix(id, group_local_t)?;
                    return Ok(group_world.mul(child_world));
                }
            }
        }
        Err(CoreError::ElementNotFound(id))
    }

    pub fn reorder_element(&mut self, from: usize, to: usize) -> Result<(), CoreError> {
        let len = self.elements.len();
        if from >= len {
            return Err(CoreError::IndexOutOfBounds { index: from, len });
        }
        if to >= len {
            return Err(CoreError::IndexOutOfBounds { index: to, len });
        }
        let item = self.elements.remove(from);
        self.elements.insert(to, item);
        Ok(())
    }

    /// Recomputes `total_time_ms` to fit all layers.
    /// When `auto_duration` is `true`, shrinks and expands to match the furthest layer end (minimum `1000 ms`).
    /// When `auto_duration` is `false`, respects the explicit composition duration without forcing a 1000 ms floor,
    /// only expanding if a layer extends past `total_time_ms`.
    pub fn recompute_duration_to_fit_layers(&mut self) {
        const MIN_AUTO_SCENE_MS: i32 = 1000;
        let max_end = self.elements.iter().map(|e| e.end_time_ms).max().unwrap_or(0);
        let new_total = if self.auto_duration {
            max_end.max(MIN_AUTO_SCENE_MS)
        } else {
            self.total_time_ms.max(max_end).max(1)
        };
        self.total_time_ms = new_total;
        self.re_timing_out_mark_ms = new_total;
    }
}

/// Clamps a keyframe's local timestamp (`ms` relative to `el.start_time_ms`) strictly inside
/// the layer's active duration (`0.0 ..= (end_time_ms - start_time_ms)`).
pub fn clamp_keyframe_local_time_ms(el: &SceneElement, local_t: f64) -> f64 {
    let dur = f64::from((el.end_time_ms - el.start_time_ms).max(0));
    local_t.clamp(0.0, dur)
}

fn effect_param_f32(
    fx: &crate::effects::EffectRef,
    param_id: &str,
    local_t: f64,
    default: f32,
) -> f32 {
    match fx.params.get(param_id) {
        Some(crate::effects::EffectParamValue::Float(k)) => k.evaluate(local_t),
        Some(crate::effects::EffectParamValue::Int(i)) => *i as f32,
        _ => default,
    }
}

/// Applies the `util_time_quantization` effect (posterize time / stop-motion) to `scene_time_ms`.
pub fn quantize_layer_time_ms(el: &SceneElement, scene_time_ms: f64) -> f64 {
    let Some(fx) = el
        .effects
        .iter()
        .find(|f| f.enabled && f.effect_id == "util_time_quantization")
    else {
        return scene_time_ms;
    };
    let lt = el.local_time_ms(scene_time_ms);
    let fps = f64::from(effect_param_f32(fx, "fps", lt, 12.0).clamp(1.0, 60.0));
    let phase = f64::from(effect_param_f32(fx, "phase_offset_ms", lt, 0.0));
    let step = 1000.0 / fps;
    let snapped = ((scene_time_ms + phase) / step).floor() * step - phase;
    snapped.clamp(f64::from(el.start_time_ms), f64::from(el.end_time_ms))
}

/// Computes `(behind_samples, front_samples)` of `(sample_time_ms, alpha_multiplier)`
/// for the `util_echo_keyframes` effect.
pub fn echo_keyframe_samples(
    el: &SceneElement,
    scene_time_ms: f64,
) -> (Vec<(f64, f32)>, Vec<(f64, f32)>) {
    let mut behind = Vec::new();
    let mut front = Vec::new();
    let Some(fx) = el
        .effects
        .iter()
        .find(|f| f.enabled && f.effect_id == "util_echo_keyframes")
    else {
        return (behind, front);
    };
    let lt = el.local_time_ms(scene_time_ms);
    let count = effect_param_f32(fx, "count", lt, 4.0).round().clamp(1.0, 12.0) as i32;
    let interval_ms = f64::from(effect_param_f32(fx, "interval_ms", lt, 100.0).clamp(16.0, 500.0));
    let alpha_start = effect_param_f32(fx, "alpha_start", lt, 0.7).clamp(0.0, 1.0);
    let alpha_decay = effect_param_f32(fx, "alpha_decay", lt, 0.7).clamp(0.0, 1.0);
    let order = effect_param_f32(fx, "order", lt, 0.0).round() as i32; // 0 = Behind, 1 = Front

    let start_ms = f64::from(el.start_time_ms);
    let mut samples = Vec::with_capacity(count as usize);
    for k in 1..=count {
        let t = (scene_time_ms - f64::from(k) * interval_ms).max(start_ms);
        let alpha = (alpha_start * alpha_decay.powi(k - 1)).clamp(0.0, 1.0);
        if alpha > 0.002 {
            samples.push((t, alpha));
        }
    }

    if order == 1 {
        // Front: newest -> oldest layered on top
        front = samples;
    } else {
        // Behind: oldest -> newest so newer trails draw above older trails
        samples.reverse();
        behind = samples;
    }
    (behind, front)
}

/// Returns `(pos_x_w, pos_y_w, rot_w, scale_w)` in `0.0..=1.0` when `util_parenting_helper` is enabled.
pub fn parenting_helper_weights(el: &SceneElement, local_t: f64) -> Option<(f32, f32, f32, f32)> {
    let fx = el
        .effects
        .iter()
        .find(|f| f.enabled && f.effect_id == "util_parenting_helper")?;
    let wx = (effect_param_f32(fx, "pos_x_pct", local_t, 100.0) * 0.01).clamp(0.0, 1.0);
    let wy = (effect_param_f32(fx, "pos_y_pct", local_t, 100.0) * 0.01).clamp(0.0, 1.0);
    let wr = (effect_param_f32(fx, "rot_pct", local_t, 100.0) * 0.01).clamp(0.0, 1.0);
    let ws = (effect_param_f32(fx, "scale_pct", local_t, 100.0) * 0.01).clamp(0.0, 1.0);
    Some((wx, wy, wr, ws))
}

fn blend_parent_matrix(parent: Mat4, wx: f32, wy: f32, wr: f32, ws: f32) -> Mat4 {
    let tx = parent.cols[3][0];
    let ty = parent.cols[3][1];
    let tz = parent.cols[3][2];
    let sx = (parent.cols[0][0].hypot(parent.cols[0][1])).max(1e-4);
    let sy = (parent.cols[1][0].hypot(parent.cols[1][1])).max(1e-4);
    let rot = parent.cols[0][1].atan2(parent.cols[0][0]);

    let btx = tx * wx;
    let bty = ty * wy;
    let btz = tz * ((wx + wy) * 0.5);
    let brot = rot * wr;
    let bsx = 1.0 + (sx - 1.0) * ws;
    let bsy = 1.0 + (sy - 1.0) * ws;

    Mat4::translation(btx, bty, btz)
        .mul(Mat4::rotation_z(brot))
        .mul(Mat4::scale(bsx, bsy, 1.0))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenderMode {
    Play,
    #[default]
    Pause,
    Export,
    Thumb,
    SceneThumb,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditMode {
    #[default]
    Select,
    Transform,
    BezierPath,
    Drawing,
    Camera,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SceneSelection {
    pub element_ids: Vec<ElementId>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EditorState {
    pub scene: Scene,
    pub selection: SceneSelection,
    pub edit_mode: EditMode,
    pub render_mode: RenderMode,
    pub low_quality_preview: bool,
    pub playhead_ms: f64,
    pub is_playing: bool,
}

impl EditorState {
    pub fn new(scene: Scene) -> Self {
        Self {
            scene,
            selection: SceneSelection::default(),
            edit_mode: EditMode::Select,
            render_mode: RenderMode::Pause,
            low_quality_preview: false,
            playhead_ms: 0.0,
            is_playing: false,
        }
    }
}
