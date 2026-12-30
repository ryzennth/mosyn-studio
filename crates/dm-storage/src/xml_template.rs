//! Safe, self-contained Open XML Template (`<mosyn-template version="1">`) import/export.
//!
//! Security guarantees:
//! - File & payload size cap ([`MAX_XML_BYTES`]) checked before parsing (and before reading disk files).
//! - Element nesting depth cap ([`MAX_XML_DEPTH`]) and total element count cap ([`MAX_XML_ELEMENTS`])
//!   prevent XML bombs and stack/memory exhaustion.
//! - XXE-safe: `<!DOCTYPE ...>` / `<!ENTITY ...>` declarations and custom general entity references
//!   are rejected explicitly; no external resource resolution is ever performed.
//! - All floating-point attributes and coordinates are checked with `.is_finite()` (`NaN`/`Inf` rejected).
//! - Zero `unwrap()` / `expect()` calls in library code.

use std::collections::BTreeMap;
use std::fs;
use std::io::Cursor;
use std::path::Path;

use dm_core::{
    BlendingMode, CBKnot, CameraProperties, CameraType, Color, CompoundCubicBSpline, CubicBSpline,
    Drawing, DrawingStroke, DrawingTool, Easing, EdgeDecoration, EdgeDecorationDirection,
    EdgeDecorationType, EffectParamValue, EffectRef, ElementTag, FillType, GradientFill,
    GradientStop, GradientType, GroupBoundsMode, GroupMode, Keyable, KeyableTransform, Keyframe,
    LiveShapeKind, LiveShapeRef, MediaInfo, PrecomposeType, Quat, ReTimingMethod, Scene,
    SceneBookmark, SceneElement, SceneElementType, SceneType, Smoothing, StrokeCap, StrokeJoin,
    StrokePoint, StyledText, StyledTextAlign, TextBoxMode, TextCaseTransform, TextVerticalAlign,
    TextureCropMode, TypewriterUnit, Vec2, Vec3, Vec4, SCHEMA_VERSION,
};
use quick_xml::events::{BytesDecl, BytesEnd, BytesStart, BytesText, Event};
use quick_xml::{Reader, Writer};
use serde::de::DeserializeOwned;
use serde::Serialize;
use uuid::Uuid;

use crate::atomic::atomic_write_bytes;
use crate::error::StorageError;

/// Current Open XML template schema version.
pub const XML_TEMPLATE_VERSION: u32 = 1;

/// Maximum accepted XML template size (16 MiB).
pub const MAX_XML_BYTES: usize = 16 * 1024 * 1024;

/// Maximum allowed XML element nesting depth (guards against deeply nested DoS / stack overflow).
pub const MAX_XML_DEPTH: usize = 64;

/// Maximum allowed XML element count in a single template (guards against entity/billion-laughs style bloat).
pub const MAX_XML_ELEMENTS: usize = 50_000;

/// Maximum allowed easing recursion depth for nested `<easing type="reversed">`.
const MAX_EASING_DEPTH: usize = 8;

/// Maximum allowed scene width/height in pixels.
const MAX_DIMENSION: u32 = 16_384;

/// Maximum allowed scene duration in milliseconds (24 hours).
const MAX_DURATION_MS: i32 = 86_400_000;

/// Exports a [`Scene`] to an indented UTF-8 Open XML template string.
pub fn export_scene_to_xml(scene: &Scene) -> Result<String, StorageError> {
    let mut writer = Writer::new_with_indent(Cursor::new(Vec::new()), ' ', 2);
    writer
        .write_event(Event::Decl(BytesDecl::new("1.0", Some("UTF-8"), None)))
        .map_err(xml_err)?;

    let mut root = BytesStart::new("mosyn-template");
    let ver_str = XML_TEMPLATE_VERSION.to_string();
    root.push_attribute(("version", ver_str.as_str()));
    writer.write_event(Event::Start(root)).map_err(xml_err)?;

    write_scene(&mut writer, "scene", scene)?;

    writer
        .write_event(Event::End(BytesEnd::new("mosyn-template")))
        .map_err(xml_err)?;

    let bytes = writer.into_inner().into_inner();
    if bytes.len() > MAX_XML_BYTES {
        return Err(StorageError::XmlLimitExceeded(format!(
            "serialized XML size {} exceeds limit {} bytes",
            bytes.len(),
            MAX_XML_BYTES
        )));
    }
    String::from_utf8(bytes).map_err(|e| StorageError::XmlParse(e.to_string()))
}

/// Atomically writes a [`Scene`] as a `.xml` template file.
pub fn save_xml_template(path: &Path, scene: &Scene) -> Result<(), StorageError> {
    let xml = export_scene_to_xml(scene)?;
    atomic_write_bytes(path, xml.as_bytes())
}

/// Reads and safely parses a `.xml` template file into a [`Scene`].
/// Checks file size before reading the payload into memory.
pub fn load_xml_template(path: &Path) -> Result<Scene, StorageError> {
    let meta = fs::metadata(path).map_err(|source| StorageError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    if meta.len() > MAX_XML_BYTES as u64 {
        return Err(StorageError::XmlLimitExceeded(format!(
            "file '{}' is {} bytes (limit: {} bytes)",
            path.display(),
            meta.len(),
            MAX_XML_BYTES
        )));
    }
    let content = fs::read_to_string(path).map_err(|source| StorageError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    import_scene_from_xml(&content)
}

/// Safely parses an Open XML template string (`<mosyn-template version="1">`) into a [`Scene`].
pub fn import_scene_from_xml(xml: &str) -> Result<Scene, StorageError> {
    if xml.len() > MAX_XML_BYTES {
        return Err(StorageError::XmlLimitExceeded(format!(
            "XML payload size {} exceeds limit {} bytes",
            xml.len(),
            MAX_XML_BYTES
        )));
    }

    let root = parse_xml_tree(xml)?;
    if root.tag != "mosyn-template" {
        return Err(StorageError::XmlParse(format!(
            "expected root element <mosyn-template>, found <{}>",
            root.tag
        )));
    }

    let ver = parse_u32_attr(&root, "version", "mosyn-template.version")?;
    if ver != XML_TEMPLATE_VERSION {
        return Err(StorageError::UnsupportedSchemaVersion {
            found: ver,
            max_supported: XML_TEMPLATE_VERSION,
        });
    }

    let scene_node = root
        .child("scene")
        .ok_or_else(|| StorageError::XmlParse("missing required <scene> element".to_string()))?;

    read_scene(scene_node)
}

// ============================================================================
// Safe bounded XML DOM (XXE-safe, depth-limited, element-count-limited)
// ============================================================================

struct XmlNode {
    tag: String,
    attrs: BTreeMap<String, String>,
    text: String,
    children: Vec<XmlNode>,
}

impl XmlNode {
    fn new(tag: String) -> Self {
        Self {
            tag,
            attrs: BTreeMap::new(),
            text: String::new(),
            children: Vec::new(),
        }
    }

    fn attr(&self, key: &str) -> Option<&str> {
        self.attrs.get(key).map(String::as_str)
    }

    fn req_attr(&self, key: &str) -> Result<&str, StorageError> {
        self.attr(key).ok_or_else(|| {
            StorageError::XmlParse(format!("missing required attribute '{key}' on <{}>", self.tag))
        })
    }

    fn child(&self, tag: &str) -> Option<&XmlNode> {
        self.children.iter().find(|c| c.tag == tag)
    }

    fn children_by_tag<'a>(&'a self, tag: &'a str) -> impl Iterator<Item = &'a XmlNode> {
        self.children.iter().filter(move |c| c.tag == tag)
    }
}

fn xml_err(e: impl std::fmt::Display) -> StorageError {
    StorageError::XmlParse(e.to_string())
}

fn parse_xml_tree(xml: &str) -> Result<XmlNode, StorageError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);

    let mut stack: Vec<XmlNode> = Vec::new();
    let mut root: Option<XmlNode> = None;
    let mut total_elements: usize = 0;

    loop {
        match reader.read_event().map_err(xml_err)? {
            Event::Decl(_) | Event::Comment(_) => {}
            Event::DocType(_) => {
                return Err(StorageError::XmlParse(
                    "DOCTYPE declarations are forbidden for security (XXE protection)".to_string(),
                ));
            }
            Event::PI(_) => {
                return Err(StorageError::XmlParse(
                    "processing instructions are not allowed in XML templates".to_string(),
                ));
            }
            Event::Start(e) => {
                total_elements += 1;
                if total_elements > MAX_XML_ELEMENTS {
                    return Err(StorageError::XmlLimitExceeded(format!(
                        "XML element count exceeded {MAX_XML_ELEMENTS}"
                    )));
                }
                if stack.len() + 1 > MAX_XML_DEPTH {
                    return Err(StorageError::XmlLimitExceeded(format!(
                        "XML nesting depth exceeded {MAX_XML_DEPTH}"
                    )));
                }
                let node = build_node_from_start(&e)?;
                stack.push(node);
            }
            Event::Empty(e) => {
                total_elements += 1;
                if total_elements > MAX_XML_ELEMENTS {
                    return Err(StorageError::XmlLimitExceeded(format!(
                        "XML element count exceeded {MAX_XML_ELEMENTS}"
                    )));
                }
                if stack.len() + 1 > MAX_XML_DEPTH {
                    return Err(StorageError::XmlLimitExceeded(format!(
                        "XML nesting depth exceeded {MAX_XML_DEPTH}"
                    )));
                }
                let node = build_node_from_start(&e)?;
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(node);
                } else if root.is_none() {
                    root = Some(node);
                } else {
                    return Err(StorageError::XmlParse(
                        "multiple root elements found in XML template".to_string(),
                    ));
                }
            }
            Event::End(e) => {
                let end_tag = e.name().as_ref().to_string();
                let node = stack.pop().ok_or_else(|| {
                    StorageError::XmlParse(format!("unexpected closing tag </{end_tag}>"))
                })?;
                if node.tag != end_tag {
                    return Err(StorageError::XmlParse(format!(
                        "mismatched closing tag: expected </{}>, found </{end_tag}>",
                        node.tag
                    )));
                }
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(node);
                } else if root.is_none() {
                    root = Some(node);
                } else {
                    return Err(StorageError::XmlParse(
                        "multiple root elements found in XML template".to_string(),
                    ));
                }
            }
            Event::Text(t) => {
                if let Some(curr) = stack.last_mut() {
                    curr.text.push_str(t.as_ref());
                }
            }
            Event::CData(c) => {
                if let Some(curr) = stack.last_mut() {
                    curr.text.push_str(c.as_ref());
                }
            }
            Event::GeneralRef(g) => {
                let resolved = resolve_safe_entity(&g)?;
                if let Some(curr) = stack.last_mut() {
                    curr.text.push_str(&resolved);
                }
            }
            Event::Eof => break,
        }
    }

    if let Some(unclosed) = stack.last() {
        return Err(StorageError::XmlParse(format!(
            "unclosed element <{}>",
            unclosed.tag
        )));
    }

    root.ok_or_else(|| StorageError::XmlParse("empty XML template".to_string()))
}

fn build_node_from_start(e: &BytesStart<'_>) -> Result<XmlNode, StorageError> {
    let tag = e.name().as_ref().to_string();
    let mut node = XmlNode::new(tag);
    for attr in e.attributes() {
        let attr = attr.map_err(xml_err)?;
        let key = attr.key.as_ref().to_string();
        let raw_val = attr
            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
            .map_err(xml_err)?;
        node.attrs.insert(key, raw_val.into_owned());
    }
    Ok(node)
}

/// Only resolves standard XML predefined entities and numeric character references.
/// Custom entities (XXE / billion laughs) are rejected immediately.
fn resolve_safe_entity(g: &quick_xml::events::BytesRef<'_>) -> Result<String, StorageError> {
    if let Some(ch) = g.resolve_char_ref().map_err(xml_err)? {
        return Ok(ch.to_string());
    }
    let name: &str = g.as_ref();
    match name {
        "amp" => Ok("&".to_string()),
        "lt" => Ok("<".to_string()),
        "gt" => Ok(">".to_string()),
        "quot" => Ok("\"".to_string()),
        "apos" => Ok("'".to_string()),
        other => Err(StorageError::XmlParse(format!(
            "forbidden or unknown XML entity '&{other};' (external/custom entities disabled)"
        ))),
    }
}

// ============================================================================
// Typed formatting & validation helpers
// ============================================================================

fn enum_to_str<T: Serialize>(value: &T) -> Result<String, StorageError> {
    let v = serde_json::to_value(value)?;
    v.as_str()
        .map(str::to_string)
        .ok_or_else(|| StorageError::XmlParse(format!("expected enum string, got {v}")))
}

fn enum_from_str<T: DeserializeOwned>(raw: &str, field: &str) -> Result<T, StorageError> {
    serde_json::from_value(serde_json::Value::String(raw.to_string())).map_err(|_| {
        StorageError::XmlInvalidValue {
            field: field.to_string(),
            value: raw.to_string(),
        }
    })
}

fn invalid(field: impl Into<String>, value: impl Into<String>) -> StorageError {
    StorageError::XmlInvalidValue {
        field: field.into(),
        value: value.into(),
    }
}

fn check_f32(v: f32, field: &str) -> Result<f32, StorageError> {
    if !v.is_finite() {
        return Err(invalid(field, v.to_string()));
    }
    Ok(v)
}

fn check_f64(v: f64, field: &str) -> Result<f64, StorageError> {
    if !v.is_finite() {
        return Err(invalid(field, v.to_string()));
    }
    Ok(v)
}

fn parse_f32_str(s: &str, field: &str) -> Result<f32, StorageError> {
    let v = s
        .trim()
        .parse::<f32>()
        .map_err(|_| invalid(field, s.to_string()))?;
    check_f32(v, field)
}

fn parse_f64_str(s: &str, field: &str) -> Result<f64, StorageError> {
    let v = s
        .trim()
        .parse::<f64>()
        .map_err(|_| invalid(field, s.to_string()))?;
    check_f64(v, field)
}

fn parse_bool_str(s: &str, field: &str) -> Result<bool, StorageError> {
    match s.trim() {
        "true" | "1" => Ok(true),
        "false" | "0" => Ok(false),
        other => Err(invalid(field, other.to_string())),
    }
}

fn parse_u32_attr(node: &XmlNode, key: &str, field: &str) -> Result<u32, StorageError> {
    let s = node.req_attr(key)?;
    s.trim()
        .parse::<u32>()
        .map_err(|_| invalid(field, s.to_string()))
}

fn parse_u32_opt(node: &XmlNode, key: &str, default: u32, field: &str) -> Result<u32, StorageError> {
    match node.attr(key) {
        Some(s) => s
            .trim()
            .parse::<u32>()
            .map_err(|_| invalid(field, s.to_string())),
        None => Ok(default),
    }
}

fn parse_u64_attr(node: &XmlNode, key: &str, field: &str) -> Result<u64, StorageError> {
    let s = node.req_attr(key)?;
    s.trim()
        .parse::<u64>()
        .map_err(|_| invalid(field, s.to_string()))
}

fn parse_u64_opt(node: &XmlNode, key: &str, default: u64, field: &str) -> Result<u64, StorageError> {
    match node.attr(key) {
        Some(s) => s
            .trim()
            .parse::<u64>()
            .map_err(|_| invalid(field, s.to_string())),
        None => Ok(default),
    }
}

fn parse_i32_opt(node: &XmlNode, key: &str, default: i32, field: &str) -> Result<i32, StorageError> {
    match node.attr(key) {
        Some(s) => s
            .trim()
            .parse::<i32>()
            .map_err(|_| invalid(field, s.to_string())),
        None => Ok(default),
    }
}

fn parse_i64_opt(node: &XmlNode, key: &str, default: i64, field: &str) -> Result<i64, StorageError> {
    match node.attr(key) {
        Some(s) => s
            .trim()
            .parse::<i64>()
            .map_err(|_| invalid(field, s.to_string())),
        None => Ok(default),
    }
}

fn parse_f32_opt(node: &XmlNode, key: &str, default: f32, field: &str) -> Result<f32, StorageError> {
    match node.attr(key) {
        Some(s) => parse_f32_str(s, field),
        None => Ok(default),
    }
}

fn parse_f64_opt(node: &XmlNode, key: &str, default: f64, field: &str) -> Result<f64, StorageError> {
    match node.attr(key) {
        Some(s) => parse_f64_str(s, field),
        None => Ok(default),
    }
}

fn parse_bool_opt(
    node: &XmlNode,
    key: &str,
    default: bool,
    field: &str,
) -> Result<bool, StorageError> {
    match node.attr(key) {
        Some(s) => parse_bool_str(s, field),
        None => Ok(default),
    }
}

fn format_color_exact(c: Color) -> String {
    format!("rgba({},{},{},{})", c.r, c.g, c.b, c.a)
}

/// Parses either lossless `rgba(r,g,b,a)` or human-friendly `#RRGGBB` / `#RRGGBBAA`.
fn parse_color_str(s: &str, field: &str) -> Result<Color, StorageError> {
    let trimmed = s.trim();
    if trimmed.starts_with('#') {
        return Color::from_hex(trimmed).map_err(|_| invalid(field, trimmed.to_string()));
    }
    if let Some(inner) = trimmed
        .strip_prefix("rgba(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() != 4 {
            return Err(invalid(field, trimmed.to_string()));
        }
        return Ok(Color::rgba(
            parse_f32_str(parts[0], field)?,
            parse_f32_str(parts[1], field)?,
            parse_f32_str(parts[2], field)?,
            parse_f32_str(parts[3], field)?,
        ));
    }
    let parts: Vec<&str> = trimmed.split(',').collect();
    if parts.len() == 4 {
        return Ok(Color::rgba(
            parse_f32_str(parts[0], field)?,
            parse_f32_str(parts[1], field)?,
            parse_f32_str(parts[2], field)?,
            parse_f32_str(parts[3], field)?,
        ));
    }
    Err(invalid(field, trimmed.to_string()))
}

fn format_vec2(v: Vec2) -> String {
    format!("{},{}", v.x, v.y)
}

fn parse_vec2_str(s: &str, field: &str) -> Result<Vec2, StorageError> {
    let parts: Vec<&str> = s.split(',').collect();
    if parts.len() != 2 {
        return Err(invalid(field, s.to_string()));
    }
    Ok(Vec2::new(
        parse_f32_str(parts[0], field)?,
        parse_f32_str(parts[1], field)?,
    ))
}

fn format_vec3(v: Vec3) -> String {
    format!("{},{},{}", v.x, v.y, v.z)
}

fn parse_vec3_str(s: &str, field: &str) -> Result<Vec3, StorageError> {
    let parts: Vec<&str> = s.split(',').collect();
    if parts.len() != 3 {
        return Err(invalid(field, s.to_string()));
    }
    Ok(Vec3::new(
        parse_f32_str(parts[0], field)?,
        parse_f32_str(parts[1], field)?,
        parse_f32_str(parts[2], field)?,
    ))
}

fn format_vec4(v: Vec4) -> String {
    format!("{},{},{},{}", v.x, v.y, v.z, v.w)
}

fn parse_vec4_str(s: &str, field: &str) -> Result<Vec4, StorageError> {
    let parts: Vec<&str> = s.split(',').collect();
    if parts.len() != 4 {
        return Err(invalid(field, s.to_string()));
    }
    Ok(Vec4::new(
        parse_f32_str(parts[0], field)?,
        parse_f32_str(parts[1], field)?,
        parse_f32_str(parts[2], field)?,
        parse_f32_str(parts[3], field)?,
    ))
}

fn format_quat(q: Quat) -> String {
    format!("{},{},{},{}", q.x, q.y, q.z, q.w)
}

fn parse_quat_str(s: &str, field: &str) -> Result<Quat, StorageError> {
    let parts: Vec<&str> = s.split(',').collect();
    if parts.len() != 4 {
        return Err(invalid(field, s.to_string()));
    }
    Ok(Quat::new(
        parse_f32_str(parts[0], field)?,
        parse_f32_str(parts[1], field)?,
        parse_f32_str(parts[2], field)?,
        parse_f32_str(parts[3], field)?,
    ))
}

// ============================================================================
// XML Writer helpers
// ============================================================================

type XmlWriter = Writer<Cursor<Vec<u8>>>;

fn write_scene(w: &mut XmlWriter, tag: &str, scene: &Scene) -> Result<(), StorageError> {
    let mut el = BytesStart::new(tag);
    let id_s = scene.id.to_string();
    let fv_s = scene.format_version.to_string();
    let st_s = enum_to_str(&scene.scene_type)?;
    let w_s = scene.width.to_string();
    let h_s = scene.height.to_string();
    let ew_s = scene.export_width.to_string();
    let eh_s = scene.export_height.to_string();
    let fps_s = scene.frames_per_hundred_seconds.to_string();
    let dur_s = scene.total_time_ms.to_string();
    let auto_s = scene.auto_duration.to_string();
    let thumb_s = scene.thumbnail_time_ms.to_string();
    let bg_s = format_color_exact(scene.background);
    let pre_s = enum_to_str(&scene.precompose)?;
    let rt_s = enum_to_str(&scene.re_timing_method)?;
    let rti_s = scene.re_timing_in_mark_ms.to_string();
    let rto_s = scene.re_timing_out_mark_ms.to_string();
    let rta_s = scene.re_timing_adapt_frame_rate.to_string();
    let mod_s = scene.modified_epoch_ms.to_string();

    el.push_attribute(("id", id_s.as_str()));
    el.push_attribute(("format_version", fv_s.as_str()));
    el.push_attribute(("title", scene.title.as_str()));
    el.push_attribute(("scene_type", st_s.as_str()));
    el.push_attribute(("width", w_s.as_str()));
    el.push_attribute(("height", h_s.as_str()));
    el.push_attribute(("export_width", ew_s.as_str()));
    el.push_attribute(("export_height", eh_s.as_str()));
    el.push_attribute(("fps_num", fps_s.as_str()));
    el.push_attribute(("duration_ms", dur_s.as_str()));
    el.push_attribute(("auto_duration", auto_s.as_str()));
    el.push_attribute(("thumbnail_time_ms", thumb_s.as_str()));
    el.push_attribute(("background", bg_s.as_str()));
    el.push_attribute(("precompose", pre_s.as_str()));
    el.push_attribute(("re_timing_method", rt_s.as_str()));
    el.push_attribute(("re_timing_in_mark_ms", rti_s.as_str()));
    el.push_attribute(("re_timing_out_mark_ms", rto_s.as_str()));
    el.push_attribute(("re_timing_adapt_frame_rate", rta_s.as_str()));
    el.push_attribute(("modified_epoch_ms", mod_s.as_str()));

    w.write_event(Event::Start(el)).map_err(xml_err)?;

    if !scene.bookmarks.is_empty() {
        w.write_event(Event::Start(BytesStart::new("bookmarks")))
            .map_err(xml_err)?;
        for bm in scene.bookmarks.values() {
            let mut b = BytesStart::new("bookmark");
            let t = bm.time_ms.to_string();
            b.push_attribute(("time_ms", t.as_str()));
            b.push_attribute(("label", bm.label.as_str()));
            w.write_event(Event::Empty(b)).map_err(xml_err)?;
        }
        w.write_event(Event::End(BytesEnd::new("bookmarks")))
            .map_err(xml_err)?;
    }

    if !scene.media_info.is_empty() {
        w.write_event(Event::Start(BytesStart::new("media-info")))
            .map_err(xml_err)?;
        for (key, mi) in &scene.media_info {
            let mut m = BytesStart::new("media");
            let mw = mi.width.to_string();
            let mh = mi.height.to_string();
            let md = mi.duration_ms.to_string();
            let ha = mi.has_audio.to_string();
            let hv = mi.has_video.to_string();
            m.push_attribute(("key", key.as_str()));
            m.push_attribute(("path", mi.path.as_str()));
            m.push_attribute(("width", mw.as_str()));
            m.push_attribute(("height", mh.as_str()));
            m.push_attribute(("duration_ms", md.as_str()));
            m.push_attribute(("has_audio", ha.as_str()));
            m.push_attribute(("has_video", hv.as_str()));
            w.write_event(Event::Empty(m)).map_err(xml_err)?;
        }
        w.write_event(Event::End(BytesEnd::new("media-info")))
            .map_err(xml_err)?;
    }

    // Layers stored strictly top = frontmost (scene.elements[0] first).
    w.write_event(Event::Start(BytesStart::new("layers")))
        .map_err(xml_err)?;
    for layer in &scene.elements {
        write_layer(w, layer)?;
    }
    w.write_event(Event::End(BytesEnd::new("layers")))
        .map_err(xml_err)?;

    w.write_event(Event::End(BytesEnd::new(tag)))
        .map_err(xml_err)?;
    Ok(())
}

fn write_layer(w: &mut XmlWriter, el: &SceneElement) -> Result<(), StorageError> {
    let mut node = BytesStart::new("layer");
    let id_s = el.id.to_string();
    let ty_s = enum_to_str(&el.element_type)?;
    let tag_s = enum_to_str(&el.tag)?;
    let hid_s = el.hidden.to_string();
    let st_s = el.start_time_ms.to_string();
    let en_s = el.end_time_ms.to_string();
    let in_s = el.in_time_ms.to_string();
    let out_s = el.out_time_ms.to_string();
    let lp_s = el.loop_media.to_string();
    let bl_s = enum_to_str(&el.blending_mode)?;
    let cm_s = el.clipping_mask.to_string();
    let ft_s = enum_to_str(&el.fill_type)?;
    let mfm_s = enum_to_str(&el.media_fill_mode)?;
    let gbm_s = enum_to_str(&el.group_bounds_mode)?;
    let gm_s = enum_to_str(&el.group_mode)?;

    node.push_attribute(("id", id_s.as_str()));
    node.push_attribute(("label", el.label.as_str()));
    node.push_attribute(("type", ty_s.as_str()));
    node.push_attribute(("tag", tag_s.as_str()));
    node.push_attribute(("hidden", hid_s.as_str()));
    if let Some(p) = el.parent {
        let ps = p.to_string();
        node.push_attribute(("parent", ps.as_str()));
    }
    node.push_attribute(("start_ms", st_s.as_str()));
    node.push_attribute(("end_ms", en_s.as_str()));
    node.push_attribute(("in_ms", in_s.as_str()));
    node.push_attribute(("out_ms", out_s.as_str()));
    node.push_attribute(("loop_media", lp_s.as_str()));
    node.push_attribute(("blend", bl_s.as_str()));
    node.push_attribute(("clipping_mask", cm_s.as_str()));
    node.push_attribute(("fill_type", ft_s.as_str()));
    node.push_attribute(("media_fill_mode", mfm_s.as_str()));
    if let Some(fm) = &el.fill_media {
        node.push_attribute(("fill_media", fm.as_str()));
    }
    if let Some(asrc) = &el.audio_src {
        node.push_attribute(("audio_src", asrc.as_str()));
    }
    if let Some(uid) = el.linked_scene_uuid {
        let us = uid.to_string();
        node.push_attribute(("linked_scene_uuid", us.as_str()));
    }
    node.push_attribute(("group_bounds_mode", gbm_s.as_str()));
    node.push_attribute(("group_mode", gm_s.as_str()));

    w.write_event(Event::Start(node)).map_err(xml_err)?;

    write_keyable(w, "speed-map", &el.speed_map, |v| v.to_string())?;
    write_transform(w, &el.transform)?;
    write_keyable(w, "fill-color", &el.fill_color, |c| format_color_exact(*c))?;

    if let Some(grad) = &el.fill_gradient {
        write_gradient(w, grad)?;
    }
    if let Some(outline) = &el.outline {
        write_outline(w, outline)?;
    }
    if let Some(ls) = &el.live_shape {
        write_live_shape(w, ls)?;
    }
    if let Some(drawing) = &el.drawing {
        write_drawing(w, drawing)?;
    }
    if let Some(txt) = &el.text {
        write_styled_text(w, txt)?;
    }
    if let Some(stroke) = &el.stroke {
        write_keyable_edge_decoration(w, "stroke", stroke)?;
    }
    if !el.borders.is_empty() {
        w.write_event(Event::Start(BytesStart::new("borders")))
            .map_err(xml_err)?;
        for border in &el.borders {
            write_keyable_edge_decoration(w, "border", border)?;
        }
        w.write_event(Event::End(BytesEnd::new("borders")))
            .map_err(xml_err)?;
    }
    if let Some(shadow) = &el.drop_shadow {
        write_keyable_edge_decoration(w, "drop-shadow", shadow)?;
    }
    write_keyable(w, "gain", &el.gain, |v| v.to_string())?;
    if let Some(cam) = &el.camera_properties {
        write_camera(w, cam)?;
    }
    if !el.effects.is_empty() {
        w.write_event(Event::Start(BytesStart::new("effects")))
            .map_err(xml_err)?;
        for fx in &el.effects {
            write_effect(w, fx)?;
        }
        w.write_event(Event::End(BytesEnd::new("effects")))
            .map_err(xml_err)?;
    }
    if let Some(nested) = &el.nested_scene {
        write_scene(w, "nested-scene", nested)?;
    }

    w.write_event(Event::End(BytesEnd::new("layer")))
        .map_err(xml_err)?;
    Ok(())
}

fn write_transform(w: &mut XmlWriter, tr: &KeyableTransform) -> Result<(), StorageError> {
    w.write_event(Event::Start(BytesStart::new("transform")))
        .map_err(xml_err)?;
    write_keyable(w, "location", &tr.location, |v| format_vec3(*v))?;
    write_keyable(w, "pivot", &tr.pivot, |v| format_vec2(*v))?;
    write_keyable(w, "scale", &tr.scale, |v| format_vec2(*v))?;
    write_keyable(w, "orientation", &tr.orientation, |v| v.to_string())?;
    write_keyable(w, "size", &tr.size, |v| v.to_string())?;
    write_keyable(w, "rotation", &tr.rotation, |v| v.to_string())?;
    write_keyable(w, "opacity", &tr.opacity, |v| v.to_string())?;
    write_keyable(w, "skew", &tr.skew, |v| format_vec2(*v))?;
    w.write_event(Event::End(BytesEnd::new("transform")))
        .map_err(xml_err)?;
    Ok(())
}

fn write_easing(w: &mut XmlWriter, easing: &Easing) -> Result<(), StorageError> {
    let mut el = BytesStart::new("easing");
    match easing {
        Easing::Linear => {
            el.push_attribute(("type", "linear"));
            w.write_event(Event::Empty(el)).map_err(xml_err)?;
        }
        Easing::CubicBezier { x1, y1, x2, y2 } => {
            el.push_attribute(("type", "cubic_bezier"));
            let (s1, s2, s3, s4) = (x1.to_string(), y1.to_string(), x2.to_string(), y2.to_string());
            el.push_attribute(("x1", s1.as_str()));
            el.push_attribute(("y1", s2.as_str()));
            el.push_attribute(("x2", s3.as_str()));
            el.push_attribute(("y2", s4.as_str()));
            w.write_event(Event::Empty(el)).map_err(xml_err)?;
        }
        Easing::Step { steps, hold_start } => {
            el.push_attribute(("type", "step"));
            let (ss, hs) = (steps.to_string(), hold_start.to_string());
            el.push_attribute(("steps", ss.as_str()));
            el.push_attribute(("hold_start", hs.as_str()));
            w.write_event(Event::Empty(el)).map_err(xml_err)?;
        }
        Easing::Bounce { bounces, damping } => {
            el.push_attribute(("type", "bounce"));
            let (bs, ds) = (bounces.to_string(), damping.to_string());
            el.push_attribute(("bounces", bs.as_str()));
            el.push_attribute(("damping", ds.as_str()));
            w.write_event(Event::Empty(el)).map_err(xml_err)?;
        }
        Easing::Elastic { amplitude, period } => {
            el.push_attribute(("type", "elastic"));
            let (a, p) = (amplitude.to_string(), period.to_string());
            el.push_attribute(("amplitude", a.as_str()));
            el.push_attribute(("period", p.as_str()));
            w.write_event(Event::Empty(el)).map_err(xml_err)?;
        }
        Easing::ElasticStep {
            amplitude,
            period,
            steps,
        } => {
            el.push_attribute(("type", "elastic_step"));
            let (a, p, s) = (amplitude.to_string(), period.to_string(), steps.to_string());
            el.push_attribute(("amplitude", a.as_str()));
            el.push_attribute(("period", p.as_str()));
            el.push_attribute(("steps", s.as_str()));
            w.write_event(Event::Empty(el)).map_err(xml_err)?;
        }
        Easing::Cyclic { cycles, phase } => {
            el.push_attribute(("type", "cyclic"));
            let (c, p) = (cycles.to_string(), phase.to_string());
            el.push_attribute(("cycles", c.as_str()));
            el.push_attribute(("phase", p.as_str()));
            w.write_event(Event::Empty(el)).map_err(xml_err)?;
        }
        Easing::Random { seed, smoothness } => {
            el.push_attribute(("type", "random"));
            let (sd, sm) = (seed.to_string(), smoothness.to_string());
            el.push_attribute(("seed", sd.as_str()));
            el.push_attribute(("smoothness", sm.as_str()));
            w.write_event(Event::Empty(el)).map_err(xml_err)?;
        }
        Easing::Reversed { inner } => {
            el.push_attribute(("type", "reversed"));
            w.write_event(Event::Start(el)).map_err(xml_err)?;
            write_easing(w, inner)?;
            w.write_event(Event::End(BytesEnd::new("easing")))
                .map_err(xml_err)?;
        }
    }
    Ok(())
}

fn write_keyable<T, F>(
    w: &mut XmlWriter,
    tag: &str,
    k: &Keyable<T>,
    fmt: F,
) -> Result<(), StorageError>
where
    F: Fn(&T) -> String,
{
    let mut el = BytesStart::new(tag);
    let val_s = fmt(&k.value);
    el.push_attribute(("value", val_s.as_str()));
    if k.keyframes.is_empty() {
        w.write_event(Event::Empty(el)).map_err(xml_err)?;
        return Ok(());
    }
    w.write_event(Event::Start(el)).map_err(xml_err)?;
    for kf in &k.keyframes {
        let mut kn = BytesStart::new("keyframe");
        let ts = kf.time_ms.to_string();
        let vs = fmt(&kf.value);
        let sm = enum_to_str(&kf.smoothing)?;
        kn.push_attribute(("time_ms", ts.as_str()));
        kn.push_attribute(("value", vs.as_str()));
        kn.push_attribute(("smoothing", sm.as_str()));
        if kf.easing == Easing::Linear {
            w.write_event(Event::Empty(kn)).map_err(xml_err)?;
        } else {
            w.write_event(Event::Start(kn)).map_err(xml_err)?;
            write_easing(w, &kf.easing)?;
            w.write_event(Event::End(BytesEnd::new("keyframe")))
                .map_err(xml_err)?;
        }
    }
    w.write_event(Event::End(BytesEnd::new(tag)))
        .map_err(xml_err)?;
    Ok(())
}

fn write_edge_decoration_attrs(el: &mut BytesStart<'_>, d: &EdgeDecoration) -> Result<(), StorageError> {
    let dt = enum_to_str(&d.decoration_type)?;
    let dir = enum_to_str(&d.direction)?;
    let en = d.enabled.to_string();
    let col = format_color_exact(d.color);
    let al = d.alpha.to_string();
    let sz = d.size.to_string();
    let hd = d.hardness.to_string();
    let off = format_vec2(d.offset);
    let cap = enum_to_str(&d.cap)?;
    let join = enum_to_str(&d.join)?;
    el.push_attribute(("decoration_type", dt.as_str()));
    el.push_attribute(("direction", dir.as_str()));
    el.push_attribute(("enabled", en.as_str()));
    el.push_attribute(("color", col.as_str()));
    el.push_attribute(("alpha", al.as_str()));
    el.push_attribute(("size", sz.as_str()));
    el.push_attribute(("hardness", hd.as_str()));
    el.push_attribute(("offset", off.as_str()));
    el.push_attribute(("cap", cap.as_str()));
    el.push_attribute(("join", join.as_str()));
    Ok(())
}

fn write_keyable_edge_decoration(
    w: &mut XmlWriter,
    tag: &str,
    k: &Keyable<EdgeDecoration>,
) -> Result<(), StorageError> {
    let mut el = BytesStart::new(tag);
    write_edge_decoration_attrs(&mut el, &k.value)?;
    if k.keyframes.is_empty() {
        w.write_event(Event::Empty(el)).map_err(xml_err)?;
        return Ok(());
    }
    w.write_event(Event::Start(el)).map_err(xml_err)?;
    for kf in &k.keyframes {
        let mut kn = BytesStart::new("keyframe");
        let ts = kf.time_ms.to_string();
        let sm = enum_to_str(&kf.smoothing)?;
        kn.push_attribute(("time_ms", ts.as_str()));
        kn.push_attribute(("smoothing", sm.as_str()));
        write_edge_decoration_attrs(&mut kn, &kf.value)?;
        if kf.easing == Easing::Linear {
            w.write_event(Event::Empty(kn)).map_err(xml_err)?;
        } else {
            w.write_event(Event::Start(kn)).map_err(xml_err)?;
            write_easing(w, &kf.easing)?;
            w.write_event(Event::End(BytesEnd::new("keyframe")))
                .map_err(xml_err)?;
        }
    }
    w.write_event(Event::End(BytesEnd::new(tag)))
        .map_err(xml_err)?;
    Ok(())
}

fn write_gradient(w: &mut XmlWriter, g: &GradientFill) -> Result<(), StorageError> {
    let mut el = BytesStart::new("gradient");
    let gt = enum_to_str(&g.gradient_type)?;
    el.push_attribute(("type", gt.as_str()));
    w.write_event(Event::Start(el)).map_err(xml_err)?;
    write_keyable(w, "start", &g.start, |v| format_vec2(*v))?;
    write_keyable(w, "end", &g.end, |v| format_vec2(*v))?;
    w.write_event(Event::Start(BytesStart::new("stops")))
        .map_err(xml_err)?;
    for s in &g.stops {
        let mut st = BytesStart::new("stop");
        let off = s.offset.to_string();
        let col = format_color_exact(s.color);
        st.push_attribute(("offset", off.as_str()));
        st.push_attribute(("color", col.as_str()));
        w.write_event(Event::Empty(st)).map_err(xml_err)?;
    }
    w.write_event(Event::End(BytesEnd::new("stops")))
        .map_err(xml_err)?;
    w.write_event(Event::End(BytesEnd::new("gradient")))
        .map_err(xml_err)?;
    Ok(())
}

fn write_outline(w: &mut XmlWriter, outline: &CompoundCubicBSpline) -> Result<(), StorageError> {
    w.write_event(Event::Start(BytesStart::new("outline")))
        .map_err(xml_err)?;
    for sub in &outline.subpaths {
        let mut sp = BytesStart::new("subpath");
        let cl = sub.closed.to_string();
        sp.push_attribute(("closed", cl.as_str()));
        w.write_event(Event::Start(sp)).map_err(xml_err)?;
        for knot in &sub.knots {
            let mut kn = BytesStart::new("knot");
            let pos = format_vec2(knot.position);
            let hi = format_vec2(knot.handle_in);
            let ho = format_vec2(knot.handle_out);
            kn.push_attribute(("position", pos.as_str()));
            kn.push_attribute(("handle_in", hi.as_str()));
            kn.push_attribute(("handle_out", ho.as_str()));
            w.write_event(Event::Empty(kn)).map_err(xml_err)?;
        }
        w.write_event(Event::End(BytesEnd::new("subpath")))
            .map_err(xml_err)?;
    }
    w.write_event(Event::End(BytesEnd::new("outline")))
        .map_err(xml_err)?;
    Ok(())
}

fn write_live_shape(w: &mut XmlWriter, ls: &LiveShapeRef) -> Result<(), StorageError> {
    let mut el = BytesStart::new("live-shape");
    let kind_s = enum_to_str(&ls.kind)?;
    el.push_attribute(("kind", kind_s.as_str()));
    if ls.params.is_empty() {
        w.write_event(Event::Empty(el)).map_err(xml_err)?;
        return Ok(());
    }
    w.write_event(Event::Start(el)).map_err(xml_err)?;
    for (name, val) in &ls.params {
        let mut p = BytesStart::new("param");
        let vs = val.value.to_string();
        p.push_attribute(("name", name.as_str()));
        p.push_attribute(("value", vs.as_str()));
        if val.keyframes.is_empty() {
            w.write_event(Event::Empty(p)).map_err(xml_err)?;
        } else {
            w.write_event(Event::Start(p)).map_err(xml_err)?;
            for kf in &val.keyframes {
                let mut kn = BytesStart::new("keyframe");
                let ts = kf.time_ms.to_string();
                let kvs = kf.value.to_string();
                let sm = enum_to_str(&kf.smoothing)?;
                kn.push_attribute(("time_ms", ts.as_str()));
                kn.push_attribute(("value", kvs.as_str()));
                kn.push_attribute(("smoothing", sm.as_str()));
                if kf.easing == Easing::Linear {
                    w.write_event(Event::Empty(kn)).map_err(xml_err)?;
                } else {
                    w.write_event(Event::Start(kn)).map_err(xml_err)?;
                    write_easing(w, &kf.easing)?;
                    w.write_event(Event::End(BytesEnd::new("keyframe")))
                        .map_err(xml_err)?;
                }
            }
            w.write_event(Event::End(BytesEnd::new("param")))
                .map_err(xml_err)?;
        }
    }
    w.write_event(Event::End(BytesEnd::new("live-shape")))
        .map_err(xml_err)?;
    Ok(())
}

fn write_drawing(w: &mut XmlWriter, d: &Drawing) -> Result<(), StorageError> {
    if d.strokes.is_empty() {
        w.write_event(Event::Empty(BytesStart::new("drawing")))
            .map_err(xml_err)?;
        return Ok(());
    }
    w.write_event(Event::Start(BytesStart::new("drawing")))
        .map_err(xml_err)?;
    for stroke in &d.strokes {
        let mut s = BytesStart::new("stroke");
        let tool = enum_to_str(&stroke.tool)?;
        let col = format_color_exact(stroke.color);
        let wd = stroke.width.to_string();
        s.push_attribute(("tool", tool.as_str()));
        s.push_attribute(("color", col.as_str()));
        s.push_attribute(("width", wd.as_str()));
        w.write_event(Event::Start(s)).map_err(xml_err)?;
        for pt in &stroke.points {
            let mut p = BytesStart::new("point");
            let x = pt.position.x.to_string();
            let y = pt.position.y.to_string();
            let pr = pt.pressure.to_string();
            let tm = pt.time_ms.to_string();
            p.push_attribute(("x", x.as_str()));
            p.push_attribute(("y", y.as_str()));
            p.push_attribute(("pressure", pr.as_str()));
            p.push_attribute(("time_ms", tm.as_str()));
            w.write_event(Event::Empty(p)).map_err(xml_err)?;
        }
        w.write_event(Event::End(BytesEnd::new("stroke")))
            .map_err(xml_err)?;
    }
    w.write_event(Event::End(BytesEnd::new("drawing")))
        .map_err(xml_err)?;
    Ok(())
}

fn write_styled_text(w: &mut XmlWriter, t: &StyledText) -> Result<(), StorageError> {
    let mut el = BytesStart::new("text");
    let align_s = enum_to_str(&t.align)?;
    let valign_s = enum_to_str(&t.v_align)?;
    let bm_s = enum_to_str(&t.box_mode)?;
    let bw_s = t.box_width.to_string();
    let case_s = enum_to_str(&t.case_transform)?;
    let ls_s = t.line_spacing.to_string();
    let lts_s = t.letter_spacing.to_string();
    let ws_s = t.word_spacing.to_string();
    let bhe_s = t.bg_highlight_enabled.to_string();
    let bhc_s = format_color_exact(t.bg_highlight_color);
    let bpx_s = t.bg_highlight_pad_x.to_string();
    let bpy_s = t.bg_highlight_pad_y.to_string();
    let bhr_s = t.bg_highlight_radius.to_string();
    let twe_s = t.typewriter_enabled.to_string();
    let twu_s = enum_to_str(&t.typewriter_unit)?;

    el.push_attribute(("font_family", t.font_family.as_str()));
    el.push_attribute(("font_style", t.font_style.as_str()));
    el.push_attribute(("align", align_s.as_str()));
    el.push_attribute(("v_align", valign_s.as_str()));
    el.push_attribute(("box_mode", bm_s.as_str()));
    el.push_attribute(("box_width", bw_s.as_str()));
    el.push_attribute(("case_transform", case_s.as_str()));
    el.push_attribute(("line_spacing", ls_s.as_str()));
    el.push_attribute(("letter_spacing", lts_s.as_str()));
    el.push_attribute(("word_spacing", ws_s.as_str()));
    el.push_attribute(("bg_highlight_enabled", bhe_s.as_str()));
    el.push_attribute(("bg_highlight_color", bhc_s.as_str()));
    el.push_attribute(("bg_highlight_pad_x", bpx_s.as_str()));
    el.push_attribute(("bg_highlight_pad_y", bpy_s.as_str()));
    el.push_attribute(("bg_highlight_radius", bhr_s.as_str()));
    el.push_attribute(("typewriter_enabled", twe_s.as_str()));
    el.push_attribute(("typewriter_unit", twu_s.as_str()));

    w.write_event(Event::Start(el)).map_err(xml_err)?;

    w.write_event(Event::Start(BytesStart::new("content")))
        .map_err(xml_err)?;
    w.write_event(Event::Text(BytesText::new(&t.content)))
        .map_err(xml_err)?;
    w.write_event(Event::End(BytesEnd::new("content")))
        .map_err(xml_err)?;

    write_keyable(w, "size", &t.size, |v| v.to_string())?;
    write_keyable(w, "color", &t.color, |c| format_color_exact(*c))?;
    write_keyable(w, "line-height", &t.line_height, |v| v.to_string())?;
    write_keyable(w, "tracking", &t.tracking, |v| v.to_string())?;
    write_keyable(w, "typewriter-start", &t.typewriter_start, |v| v.to_string())?;
    write_keyable(w, "typewriter-end", &t.typewriter_end, |v| v.to_string())?;

    w.write_event(Event::End(BytesEnd::new("text")))
        .map_err(xml_err)?;
    Ok(())
}

fn write_camera(w: &mut XmlWriter, c: &CameraProperties) -> Result<(), StorageError> {
    let mut el = BytesStart::new("camera");
    let ct = enum_to_str(&c.camera_type)?;
    let fb = c.focus_blur_enabled.to_string();
    let fg = c.fog_enabled.to_string();
    el.push_attribute(("type", ct.as_str()));
    el.push_attribute(("focus_blur_enabled", fb.as_str()));
    el.push_attribute(("fog_enabled", fg.as_str()));
    w.write_event(Event::Start(el)).map_err(xml_err)?;
    write_keyable(w, "fov", &c.fov, |v| v.to_string())?;
    write_keyable(w, "focus-blur-strength", &c.focus_blur_strength, |v| v.to_string())?;
    write_keyable(w, "focus-depth-of-field", &c.focus_depth_of_field, |v| v.to_string())?;
    write_keyable(w, "focus-distance", &c.focus_distance, |v| v.to_string())?;
    write_keyable(w, "fog-color", &c.fog_color, |v| format_color_exact(*v))?;
    write_keyable(w, "fog-near-z", &c.fog_near_z, |v| v.to_string())?;
    write_keyable(w, "fog-far-z", &c.fog_far_z, |v| v.to_string())?;
    w.write_event(Event::End(BytesEnd::new("camera")))
        .map_err(xml_err)?;
    Ok(())
}

fn write_effect(w: &mut XmlWriter, fx: &EffectRef) -> Result<(), StorageError> {
    let mut el = BytesStart::new("effect");
    let iid = fx.instance_id.to_string();
    let en = fx.enabled.to_string();
    el.push_attribute(("instance_id", iid.as_str()));
    el.push_attribute(("effect_id", fx.effect_id.as_str()));
    el.push_attribute(("enabled", en.as_str()));
    if fx.params.is_empty() {
        w.write_event(Event::Empty(el)).map_err(xml_err)?;
        return Ok(());
    }
    w.write_event(Event::Start(el)).map_err(xml_err)?;
    for (name, val) in &fx.params {
        write_effect_param(w, name, val)?;
    }
    w.write_event(Event::End(BytesEnd::new("effect")))
        .map_err(xml_err)?;
    Ok(())
}

fn write_effect_param(
    w: &mut XmlWriter,
    name: &str,
    val: &EffectParamValue,
) -> Result<(), StorageError> {
    match val {
        EffectParamValue::Float(k) => write_param_keyable(w, name, "float", k, |v| v.to_string()),
        EffectParamValue::Color(k) => {
            write_param_keyable(w, name, "color", k, |c| format_color_exact(*c))
        }
        EffectParamValue::Vec2(k) => write_param_keyable(w, name, "vec2", k, |v| format_vec2(*v)),
        EffectParamValue::Vec3(k) => write_param_keyable(w, name, "vec3", k, |v| format_vec3(*v)),
        EffectParamValue::Vec4(k) => write_param_keyable(w, name, "vec4", k, |v| format_vec4(*v)),
        EffectParamValue::Quat(k) => write_param_keyable(w, name, "quat", k, |q| format_quat(*q)),
        EffectParamValue::Int(i) => {
            let mut p = BytesStart::new("param");
            let vs = i.to_string();
            p.push_attribute(("name", name));
            p.push_attribute(("kind", "int"));
            p.push_attribute(("value", vs.as_str()));
            w.write_event(Event::Empty(p)).map_err(xml_err)?;
            Ok(())
        }
        EffectParamValue::Bool(b) => {
            let mut p = BytesStart::new("param");
            let vs = b.to_string();
            p.push_attribute(("name", name));
            p.push_attribute(("kind", "bool"));
            p.push_attribute(("value", vs.as_str()));
            w.write_event(Event::Empty(p)).map_err(xml_err)?;
            Ok(())
        }
        EffectParamValue::Texture(opt) => {
            let mut p = BytesStart::new("param");
            p.push_attribute(("name", name));
            p.push_attribute(("kind", "texture"));
            if let Some(s) = opt {
                p.push_attribute(("value", s.as_str()));
            }
            w.write_event(Event::Empty(p)).map_err(xml_err)?;
            Ok(())
        }
        EffectParamValue::Text(s) => {
            let mut p = BytesStart::new("param");
            p.push_attribute(("name", name));
            p.push_attribute(("kind", "text"));
            p.push_attribute(("value", s.as_str()));
            w.write_event(Event::Empty(p)).map_err(xml_err)?;
            Ok(())
        }
    }
}

fn write_param_keyable<T, F>(
    w: &mut XmlWriter,
    name: &str,
    kind: &str,
    k: &Keyable<T>,
    fmt: F,
) -> Result<(), StorageError>
where
    F: Fn(&T) -> String,
{
    let mut p = BytesStart::new("param");
    let vs = fmt(&k.value);
    p.push_attribute(("name", name));
    p.push_attribute(("kind", kind));
    p.push_attribute(("value", vs.as_str()));
    if k.keyframes.is_empty() {
        w.write_event(Event::Empty(p)).map_err(xml_err)?;
        return Ok(());
    }
    w.write_event(Event::Start(p)).map_err(xml_err)?;
    for kf in &k.keyframes {
        let mut kn = BytesStart::new("keyframe");
        let ts = kf.time_ms.to_string();
        let kvs = fmt(&kf.value);
        let sm = enum_to_str(&kf.smoothing)?;
        kn.push_attribute(("time_ms", ts.as_str()));
        kn.push_attribute(("value", kvs.as_str()));
        kn.push_attribute(("smoothing", sm.as_str()));
        if kf.easing == Easing::Linear {
            w.write_event(Event::Empty(kn)).map_err(xml_err)?;
        } else {
            w.write_event(Event::Start(kn)).map_err(xml_err)?;
            write_easing(w, &kf.easing)?;
            w.write_event(Event::End(BytesEnd::new("keyframe")))
                .map_err(xml_err)?;
        }
    }
    w.write_event(Event::End(BytesEnd::new("param")))
        .map_err(xml_err)?;
    Ok(())
}

// ============================================================================
// XML Reader helpers
// ============================================================================

fn read_scene(node: &XmlNode) -> Result<Scene, StorageError> {
    let id = match node.attr("id") {
        Some(s) => Uuid::parse_str(s.trim()).map_err(|_| invalid("scene.id", s.to_string()))?,
        None => Uuid::new_v4(),
    };
    let format_version = parse_u32_opt(node, "format_version", SCHEMA_VERSION, "scene.format_version")?;
    if format_version > SCHEMA_VERSION {
        return Err(StorageError::UnsupportedSchemaVersion {
            found: format_version,
            max_supported: SCHEMA_VERSION,
        });
    }
    let title = node.attr("title").unwrap_or("Imported Template").to_string();
    let scene_type: SceneType = match node.attr("scene_type") {
        Some(s) => enum_from_str(s, "scene.scene_type")?,
        None => SceneType::Scene,
    };
    let width = parse_u32_opt(node, "width", 1920, "scene.width")?;
    let height = parse_u32_opt(node, "height", 1080, "scene.height")?;
    if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(invalid("scene.dimensions", format!("{width}x{height}")));
    }
    let export_width = parse_u32_opt(node, "export_width", width, "scene.export_width")?;
    let export_height = parse_u32_opt(node, "export_height", height, "scene.export_height")?;
    if export_width == 0
        || export_height == 0
        || export_width > MAX_DIMENSION
        || export_height > MAX_DIMENSION
    {
        return Err(invalid(
            "scene.export_dimensions",
            format!("{export_width}x{export_height}"),
        ));
    }

    let frames_per_hundred_seconds = if let Some(s) = node.attr("fps_num") {
        s.trim()
            .parse::<u32>()
            .map_err(|_| invalid("scene.fps_num", s.to_string()))?
    } else if let Some(fps_s) = node.attr("fps") {
        let fps = parse_f64_str(fps_s, "scene.fps")?;
        if fps <= 0.0 || fps > 240.0 {
            return Err(invalid("scene.fps", fps_s.to_string()));
        }
        (fps * 100.0).round() as u32
    } else {
        3000
    };
    if frames_per_hundred_seconds < 100 || frames_per_hundred_seconds > 24_000 {
        return Err(invalid(
            "scene.fps_num",
            frames_per_hundred_seconds.to_string(),
        ));
    }

    let total_time_ms = parse_i32_opt(node, "duration_ms", 10_000, "scene.duration_ms")?;
    if total_time_ms < 100 || total_time_ms > MAX_DURATION_MS {
        return Err(invalid("scene.duration_ms", total_time_ms.to_string()));
    }
    let auto_duration = parse_bool_opt(node, "auto_duration", true, "scene.auto_duration")?;
    let thumbnail_time_ms =
        parse_i32_opt(node, "thumbnail_time_ms", 0, "scene.thumbnail_time_ms")?;
    let background = match node.attr("background") {
        Some(s) => parse_color_str(s, "scene.background")?,
        None => Color::BLACK,
    };
    let precompose: PrecomposeType = match node.attr("precompose") {
        Some(s) => enum_from_str(s, "scene.precompose")?,
        None => PrecomposeType::Off,
    };
    let re_timing_method: ReTimingMethod = match node.attr("re_timing_method") {
        Some(s) => enum_from_str(s, "scene.re_timing_method")?,
        None => ReTimingMethod::Off,
    };
    let re_timing_in_mark_ms =
        parse_i32_opt(node, "re_timing_in_mark_ms", 0, "scene.re_timing_in_mark_ms")?;
    let re_timing_out_mark_ms = parse_i32_opt(
        node,
        "re_timing_out_mark_ms",
        total_time_ms,
        "scene.re_timing_out_mark_ms",
    )?;
    let re_timing_adapt_frame_rate = parse_bool_opt(
        node,
        "re_timing_adapt_frame_rate",
        false,
        "scene.re_timing_adapt_frame_rate",
    )?;
    let modified_epoch_ms =
        parse_i64_opt(node, "modified_epoch_ms", 0, "scene.modified_epoch_ms")?;

    let mut bookmarks = BTreeMap::new();
    if let Some(bms) = node.child("bookmarks") {
        for bm in bms.children_by_tag("bookmark") {
            let time_ms = parse_i32_opt(bm, "time_ms", 0, "bookmark.time_ms")?;
            let label = bm.attr("label").unwrap_or("").to_string();
            bookmarks.insert(time_ms, SceneBookmark { time_ms, label });
        }
    }

    let mut media_info = BTreeMap::new();
    if let Some(mis) = node.child("media-info") {
        for m in mis.children_by_tag("media") {
            let path = m.req_attr("path")?.to_string();
            let key = m.attr("key").unwrap_or(&path).to_string();
            let info = MediaInfo {
                path,
                width: parse_u32_opt(m, "width", 0, "media.width")?,
                height: parse_u32_opt(m, "height", 0, "media.height")?,
                duration_ms: parse_i64_opt(m, "duration_ms", 0, "media.duration_ms")?,
                has_audio: parse_bool_opt(m, "has_audio", false, "media.has_audio")?,
                has_video: parse_bool_opt(m, "has_video", false, "media.has_video")?,
            };
            media_info.insert(key, info);
        }
    }

    let mut elements = Vec::new();
    if let Some(layers) = node.child("layers") {
        for ln in layers.children_by_tag("layer") {
            elements.push(read_layer(ln)?);
        }
    }

    Ok(Scene {
        id,
        format_version,
        title,
        scene_type,
        width,
        height,
        export_width,
        export_height,
        frames_per_hundred_seconds,
        total_time_ms,
        auto_duration,
        thumbnail_time_ms,
        background,
        precompose,
        re_timing_method,
        re_timing_in_mark_ms,
        re_timing_out_mark_ms,
        re_timing_adapt_frame_rate,
        bookmarks,
        media_info,
        elements,
        modified_epoch_ms,
    })
}

fn read_layer(node: &XmlNode) -> Result<SceneElement, StorageError> {
    let id = parse_u64_attr(node, "id", "layer.id")?;
    let label = node.attr("label").unwrap_or("Layer").to_string();
    let element_type: SceneElementType = enum_from_str(node.req_attr("type")?, "layer.type")?;
    let mut el = SceneElement::new(id, label, element_type);

    if let Some(s) = node.attr("tag") {
        el.tag = enum_from_str::<ElementTag>(s, "layer.tag")?;
    }
    el.hidden = parse_bool_opt(node, "hidden", false, "layer.hidden")?;
    if let Some(s) = node.attr("parent") {
        el.parent = Some(
            s.trim()
                .parse::<u64>()
                .map_err(|_| invalid("layer.parent", s.to_string()))?,
        );
    }
    el.start_time_ms = parse_i32_opt(node, "start_ms", 0, "layer.start_ms")?;
    el.end_time_ms = parse_i32_opt(node, "end_ms", 5000, "layer.end_ms")?;
    el.in_time_ms = parse_i32_opt(node, "in_ms", 0, "layer.in_ms")?;
    el.out_time_ms = parse_i32_opt(node, "out_ms", el.end_time_ms, "layer.out_ms")?;
    el.loop_media = parse_bool_opt(node, "loop_media", false, "layer.loop_media")?;
    if let Some(s) = node.attr("blend") {
        el.blending_mode = enum_from_str::<BlendingMode>(s, "layer.blend")?;
    }
    el.clipping_mask = parse_bool_opt(node, "clipping_mask", false, "layer.clipping_mask")?;
    if let Some(s) = node.attr("fill_type") {
        el.fill_type = enum_from_str::<FillType>(s, "layer.fill_type")?;
    }
    if let Some(s) = node.attr("media_fill_mode") {
        el.media_fill_mode = enum_from_str::<TextureCropMode>(s, "layer.media_fill_mode")?;
    }
    el.fill_media = node.attr("fill_media").map(str::to_string);
    el.audio_src = node.attr("audio_src").map(str::to_string);
    if let Some(s) = node.attr("linked_scene_uuid") {
        el.linked_scene_uuid = Some(
            Uuid::parse_str(s.trim()).map_err(|_| invalid("layer.linked_scene_uuid", s.to_string()))?,
        );
    }
    if let Some(s) = node.attr("group_bounds_mode") {
        el.group_bounds_mode = enum_from_str::<GroupBoundsMode>(s, "layer.group_bounds_mode")?;
    }
    if let Some(s) = node.attr("group_mode") {
        el.group_mode = enum_from_str::<GroupMode>(s, "layer.group_mode")?;
    }

    if let Some(n) = node.child("speed-map") {
        el.speed_map = read_keyable(n, "speed-map", parse_f32_str)?;
    }
    if let Some(n) = node.child("transform") {
        el.transform = read_transform(n)?;
    }
    if let Some(n) = node.child("fill-color") {
        el.fill_color = read_keyable(n, "fill-color", parse_color_str)?;
    }
    if let Some(n) = node.child("gradient") {
        el.fill_gradient = Some(read_gradient(n)?);
    }
    if let Some(n) = node.child("outline") {
        el.outline = Some(read_outline(n)?);
    }
    if let Some(n) = node.child("live-shape") {
        el.live_shape = Some(read_live_shape(n)?);
    }
    if let Some(n) = node.child("drawing") {
        el.drawing = Some(read_drawing(n)?);
    }
    if let Some(n) = node.child("text") {
        el.text = Some(read_styled_text(n)?);
    }
    if let Some(n) = node.child("stroke") {
        el.stroke = Some(read_keyable_edge_decoration(n, "stroke")?);
    }
    if let Some(bs) = node.child("borders") {
        el.borders.clear();
        for b in bs.children_by_tag("border") {
            el.borders.push(read_keyable_edge_decoration(b, "border")?);
        }
    }
    if let Some(n) = node.child("drop-shadow") {
        el.drop_shadow = Some(read_keyable_edge_decoration(n, "drop-shadow")?);
    }
    if let Some(n) = node.child("gain") {
        el.gain = read_keyable(n, "gain", parse_f32_str)?;
    }
    if let Some(n) = node.child("camera") {
        el.camera_properties = Some(read_camera(n)?);
    }
    if let Some(fxs) = node.child("effects") {
        el.effects.clear();
        for fx in fxs.children_by_tag("effect") {
            el.effects.push(read_effect(fx)?);
        }
    }
    if let Some(ns) = node.child("nested-scene") {
        el.nested_scene = Some(Box::new(read_scene(ns)?));
    }

    Ok(el)
}

fn read_transform(node: &XmlNode) -> Result<KeyableTransform, StorageError> {
    let mut tr = KeyableTransform::default();
    if let Some(n) = node.child("location") {
        tr.location = read_keyable(n, "transform.location", parse_vec3_str)?;
    }
    if let Some(n) = node.child("pivot") {
        tr.pivot = read_keyable(n, "transform.pivot", parse_vec2_str)?;
    }
    if let Some(n) = node.child("scale") {
        tr.scale = read_keyable(n, "transform.scale", parse_vec2_str)?;
    }
    if let Some(n) = node.child("orientation") {
        tr.orientation = read_keyable(n, "transform.orientation", parse_f32_str)?;
    }
    if let Some(n) = node.child("size") {
        tr.size = read_keyable(n, "transform.size", parse_f32_str)?;
    }
    if let Some(n) = node.child("rotation") {
        tr.rotation = read_keyable(n, "transform.rotation", parse_f32_str)?;
    }
    if let Some(n) = node.child("opacity") {
        tr.opacity = read_keyable(n, "transform.opacity", parse_f32_str)?;
    }
    if let Some(n) = node.child("skew") {
        tr.skew = read_keyable(n, "transform.skew", parse_vec2_str)?;
    }
    Ok(tr)
}

fn read_easing(node: &XmlNode, depth: usize) -> Result<Easing, StorageError> {
    if depth > MAX_EASING_DEPTH {
        return Err(StorageError::XmlLimitExceeded(format!(
            "easing recursion depth exceeded {MAX_EASING_DEPTH}"
        )));
    }
    let ty = node.req_attr("type")?;
    match ty {
        "linear" => Ok(Easing::Linear),
        "cubic_bezier" => Ok(Easing::CubicBezier {
            x1: parse_f32_opt(node, "x1", 0.42, "easing.x1")?,
            y1: parse_f32_opt(node, "y1", 0.0, "easing.y1")?,
            x2: parse_f32_opt(node, "x2", 0.58, "easing.x2")?,
            y2: parse_f32_opt(node, "y2", 1.0, "easing.y2")?,
        }),
        "step" => Ok(Easing::Step {
            steps: parse_u32_opt(node, "steps", 2, "easing.steps")?,
            hold_start: parse_bool_opt(node, "hold_start", true, "easing.hold_start")?,
        }),
        "bounce" => Ok(Easing::Bounce {
            bounces: parse_u32_opt(node, "bounces", 3, "easing.bounces")?,
            damping: parse_f32_opt(node, "damping", 0.6, "easing.damping")?,
        }),
        "elastic" => Ok(Easing::Elastic {
            amplitude: parse_f32_opt(node, "amplitude", 1.0, "easing.amplitude")?,
            period: parse_f32_opt(node, "period", 0.3, "easing.period")?,
        }),
        "elastic_step" => Ok(Easing::ElasticStep {
            amplitude: parse_f32_opt(node, "amplitude", 1.0, "easing.amplitude")?,
            period: parse_f32_opt(node, "period", 0.3, "easing.period")?,
            steps: parse_u32_opt(node, "steps", 4, "easing.steps")?,
        }),
        "cyclic" => Ok(Easing::Cyclic {
            cycles: parse_f32_opt(node, "cycles", 1.0, "easing.cycles")?,
            phase: parse_f32_opt(node, "phase", 0.0, "easing.phase")?,
        }),
        "random" => Ok(Easing::Random {
            seed: parse_u64_opt(node, "seed", 1, "easing.seed")?,
            smoothness: parse_f32_opt(node, "smoothness", 0.5, "easing.smoothness")?,
        }),
        "reversed" => {
            let inner_node = node.child("easing").ok_or_else(|| {
                StorageError::XmlParse("reversed <easing> missing inner <easing>".to_string())
            })?;
            Ok(Easing::Reversed {
                inner: Box::new(read_easing(inner_node, depth + 1)?),
            })
        }
        other => Err(invalid("easing.type", other.to_string())),
    }
}

fn read_keyable<T, F>(node: &XmlNode, field: &str, parse_val: F) -> Result<Keyable<T>, StorageError>
where
    F: Fn(&str, &str) -> Result<T, StorageError>,
{
    let value = parse_val(node.req_attr("value")?, field)?;
    let mut k = Keyable::constant(value);
    for kn in node.children_by_tag("keyframe") {
        let time_ms = parse_f64_opt(kn, "time_ms", 0.0, "keyframe.time_ms")?;
        let val = parse_val(kn.req_attr("value")?, field)?;
        let smoothing = match kn.attr("smoothing") {
            Some(s) => enum_from_str::<Smoothing>(s, "keyframe.smoothing")?,
            None => Smoothing::None,
        };
        let easing = match kn.child("easing") {
            Some(en) => read_easing(en, 0)?,
            None => Easing::Linear,
        };
        k.keyframes.push(Keyframe {
            value: val,
            time_ms,
            easing,
            smoothing,
        });
    }
    k.keyframes.sort_by(|a, b| a.time_ms.total_cmp(&b.time_ms));
    Ok(k)
}

fn read_edge_decoration(node: &XmlNode, field: &str) -> Result<EdgeDecoration, StorageError> {
    let mut d = EdgeDecoration::default();
    if let Some(s) = node.attr("decoration_type") {
        d.decoration_type = enum_from_str::<EdgeDecorationType>(s, field)?;
    }
    if let Some(s) = node.attr("direction") {
        d.direction = enum_from_str::<EdgeDecorationDirection>(s, field)?;
    }
    d.enabled = parse_bool_opt(node, "enabled", false, field)?;
    if let Some(s) = node.attr("color") {
        d.color = parse_color_str(s, field)?;
    }
    d.alpha = parse_f32_opt(node, "alpha", 1.0, field)?;
    d.size = parse_f32_opt(node, "size", 4.0, field)?;
    d.hardness = parse_f32_opt(node, "hardness", 1.0, field)?;
    if let Some(s) = node.attr("offset") {
        d.offset = parse_vec2_str(s, field)?;
    }
    if let Some(s) = node.attr("cap") {
        d.cap = enum_from_str::<StrokeCap>(s, field)?;
    }
    if let Some(s) = node.attr("join") {
        d.join = enum_from_str::<StrokeJoin>(s, field)?;
    }
    Ok(d)
}

fn read_keyable_edge_decoration(
    node: &XmlNode,
    field: &str,
) -> Result<Keyable<EdgeDecoration>, StorageError> {
    let value = read_edge_decoration(node, field)?;
    let mut k = Keyable::constant(value);
    for kn in node.children_by_tag("keyframe") {
        let time_ms = parse_f64_opt(kn, "time_ms", 0.0, "keyframe.time_ms")?;
        let val = read_edge_decoration(kn, field)?;
        let smoothing = match kn.attr("smoothing") {
            Some(s) => enum_from_str::<Smoothing>(s, "keyframe.smoothing")?,
            None => Smoothing::None,
        };
        let easing = match kn.child("easing") {
            Some(en) => read_easing(en, 0)?,
            None => Easing::Linear,
        };
        k.keyframes.push(Keyframe {
            value: val,
            time_ms,
            easing,
            smoothing,
        });
    }
    k.keyframes.sort_by(|a, b| a.time_ms.total_cmp(&b.time_ms));
    Ok(k)
}

fn read_gradient(node: &XmlNode) -> Result<GradientFill, StorageError> {
    let mut g = GradientFill::default();
    if let Some(s) = node.attr("type") {
        g.gradient_type = enum_from_str::<GradientType>(s, "gradient.type")?;
    }
    if let Some(n) = node.child("start") {
        g.start = read_keyable(n, "gradient.start", parse_vec2_str)?;
    }
    if let Some(n) = node.child("end") {
        g.end = read_keyable(n, "gradient.end", parse_vec2_str)?;
    }
    if let Some(sn) = node.child("stops") {
        g.stops.clear();
        for s in sn.children_by_tag("stop") {
            let offset = parse_f32_opt(s, "offset", 0.0, "gradient.stop.offset")?;
            let color = parse_color_str(s.req_attr("color")?, "gradient.stop.color")?;
            g.stops.push(GradientStop { offset, color });
        }
    }
    Ok(g)
}

fn read_outline(node: &XmlNode) -> Result<CompoundCubicBSpline, StorageError> {
    let mut subpaths = Vec::new();
    for sp in node.children_by_tag("subpath") {
        let closed = parse_bool_opt(sp, "closed", false, "subpath.closed")?;
        let mut knots = Vec::new();
        for kn in sp.children_by_tag("knot") {
            knots.push(CBKnot {
                position: parse_vec2_str(kn.req_attr("position")?, "knot.position")?,
                handle_in: match kn.attr("handle_in") {
                    Some(s) => parse_vec2_str(s, "knot.handle_in")?,
                    None => Vec2::ZERO,
                },
                handle_out: match kn.attr("handle_out") {
                    Some(s) => parse_vec2_str(s, "knot.handle_out")?,
                    None => Vec2::ZERO,
                },
            });
        }
        subpaths.push(CubicBSpline { knots, closed });
    }
    Ok(CompoundCubicBSpline { subpaths })
}

fn read_live_shape(node: &XmlNode) -> Result<LiveShapeRef, StorageError> {
    let kind: LiveShapeKind = enum_from_str(node.req_attr("kind")?, "live_shape.kind")?;
    let mut params = BTreeMap::new();
    for p in node.children_by_tag("param") {
        let name = p.req_attr("name")?.to_string();
        let val = read_keyable(p, &format!("live_shape.{name}"), parse_f32_str)?;
        params.insert(name, val);
    }
    Ok(LiveShapeRef { kind, params })
}

fn read_drawing(node: &XmlNode) -> Result<Drawing, StorageError> {
    let mut strokes = Vec::new();
    for s in node.children_by_tag("stroke") {
        let tool = match s.attr("tool") {
            Some(t) => enum_from_str::<DrawingTool>(t, "stroke.tool")?,
            None => DrawingTool::Pen,
        };
        let color = match s.attr("color") {
            Some(c) => parse_color_str(c, "stroke.color")?,
            None => Color::WHITE,
        };
        let width = parse_f32_opt(s, "width", 4.0, "stroke.width")?;
        let mut points = Vec::new();
        for p in s.children_by_tag("point") {
            points.push(StrokePoint {
                position: Vec2::new(
                    parse_f32_opt(p, "x", 0.0, "point.x")?,
                    parse_f32_opt(p, "y", 0.0, "point.y")?,
                ),
                pressure: parse_f32_opt(p, "pressure", 1.0, "point.pressure")?,
                time_ms: parse_f32_opt(p, "time_ms", 0.0, "point.time_ms")?,
            });
        }
        strokes.push(DrawingStroke {
            tool,
            color,
            width,
            points,
        });
    }
    Ok(Drawing { strokes })
}

fn read_styled_text(node: &XmlNode) -> Result<StyledText, StorageError> {
    let mut t = StyledText::default();
    if let Some(s) = node.attr("font_family") {
        t.font_family = s.to_string();
    }
    if let Some(s) = node.attr("font_style") {
        t.font_style = s.to_string();
    }
    if let Some(s) = node.attr("align") {
        t.align = enum_from_str::<StyledTextAlign>(s, "text.align")?;
    }
    if let Some(s) = node.attr("v_align") {
        t.v_align = enum_from_str::<TextVerticalAlign>(s, "text.v_align")?;
    }
    if let Some(s) = node.attr("box_mode") {
        t.box_mode = enum_from_str::<TextBoxMode>(s, "text.box_mode")?;
    }
    t.box_width = parse_f32_opt(node, "box_width", t.box_width, "text.box_width")?;
    if let Some(s) = node.attr("case_transform") {
        t.case_transform = enum_from_str::<TextCaseTransform>(s, "text.case_transform")?;
    }
    t.line_spacing = parse_f32_opt(node, "line_spacing", t.line_spacing, "text.line_spacing")?;
    t.letter_spacing =
        parse_f32_opt(node, "letter_spacing", t.letter_spacing, "text.letter_spacing")?;
    t.word_spacing = parse_f32_opt(node, "word_spacing", t.word_spacing, "text.word_spacing")?;
    t.bg_highlight_enabled =
        parse_bool_opt(node, "bg_highlight_enabled", false, "text.bg_highlight_enabled")?;
    if let Some(s) = node.attr("bg_highlight_color") {
        t.bg_highlight_color = parse_color_str(s, "text.bg_highlight_color")?;
    }
    t.bg_highlight_pad_x = parse_f32_opt(
        node,
        "bg_highlight_pad_x",
        t.bg_highlight_pad_x,
        "text.bg_highlight_pad_x",
    )?;
    t.bg_highlight_pad_y = parse_f32_opt(
        node,
        "bg_highlight_pad_y",
        t.bg_highlight_pad_y,
        "text.bg_highlight_pad_y",
    )?;
    t.bg_highlight_radius = parse_f32_opt(
        node,
        "bg_highlight_radius",
        t.bg_highlight_radius,
        "text.bg_highlight_radius",
    )?;
    t.typewriter_enabled =
        parse_bool_opt(node, "typewriter_enabled", false, "text.typewriter_enabled")?;
    if let Some(s) = node.attr("typewriter_unit") {
        t.typewriter_unit = enum_from_str::<TypewriterUnit>(s, "text.typewriter_unit")?;
    }

    if let Some(c) = node.child("content") {
        t.content = c.text.clone();
    }
    if let Some(n) = node.child("size") {
        t.size = read_keyable(n, "text.size", parse_f32_str)?;
    }
    if let Some(n) = node.child("color") {
        t.color = read_keyable(n, "text.color", parse_color_str)?;
    }
    if let Some(n) = node.child("line-height") {
        t.line_height = read_keyable(n, "text.line_height", parse_f32_str)?;
    }
    if let Some(n) = node.child("tracking") {
        t.tracking = read_keyable(n, "text.tracking", parse_f32_str)?;
    }
    if let Some(n) = node.child("typewriter-start") {
        t.typewriter_start = read_keyable(n, "text.typewriter_start", parse_f32_str)?;
    }
    if let Some(n) = node.child("typewriter-end") {
        t.typewriter_end = read_keyable(n, "text.typewriter_end", parse_f32_str)?;
    }
    Ok(t)
}

fn read_camera(node: &XmlNode) -> Result<CameraProperties, StorageError> {
    let mut c = CameraProperties::default();
    if let Some(s) = node.attr("type") {
        c.camera_type = enum_from_str::<CameraType>(s, "camera.type")?;
    }
    c.focus_blur_enabled =
        parse_bool_opt(node, "focus_blur_enabled", false, "camera.focus_blur_enabled")?;
    c.fog_enabled = parse_bool_opt(node, "fog_enabled", false, "camera.fog_enabled")?;
    if let Some(n) = node.child("fov") {
        c.fov = read_keyable(n, "camera.fov", parse_f32_str)?;
    }
    if let Some(n) = node.child("focus-blur-strength") {
        c.focus_blur_strength = read_keyable(n, "camera.focus_blur_strength", parse_f32_str)?;
    }
    if let Some(n) = node.child("focus-depth-of-field") {
        c.focus_depth_of_field = read_keyable(n, "camera.focus_depth_of_field", parse_f32_str)?;
    }
    if let Some(n) = node.child("focus-distance") {
        c.focus_distance = read_keyable(n, "camera.focus_distance", parse_f32_str)?;
    }
    if let Some(n) = node.child("fog-color") {
        c.fog_color = read_keyable(n, "camera.fog_color", parse_color_str)?;
    }
    if let Some(n) = node.child("fog-near-z") {
        c.fog_near_z = read_keyable(n, "camera.fog_near_z", parse_f32_str)?;
    }
    if let Some(n) = node.child("fog-far-z") {
        c.fog_far_z = read_keyable(n, "camera.fog_far_z", parse_f32_str)?;
    }
    Ok(c)
}

fn read_effect(node: &XmlNode) -> Result<EffectRef, StorageError> {
    let instance_id = parse_u64_attr(node, "instance_id", "effect.instance_id")?;
    let effect_id = node.req_attr("effect_id")?.to_string();
    let enabled = parse_bool_opt(node, "enabled", true, "effect.enabled")?;
    let mut params = BTreeMap::new();
    for p in node.children_by_tag("param") {
        let name = p.req_attr("name")?.to_string();
        let kind = p.req_attr("kind")?;
        let field = format!("effect.{effect_id}.{name}");
        let val = match kind {
            "float" => EffectParamValue::Float(read_keyable(p, &field, parse_f32_str)?),
            "color" => EffectParamValue::Color(read_keyable(p, &field, parse_color_str)?),
            "vec2" => EffectParamValue::Vec2(read_keyable(p, &field, parse_vec2_str)?),
            "vec3" => EffectParamValue::Vec3(read_keyable(p, &field, parse_vec3_str)?),
            "vec4" => EffectParamValue::Vec4(read_keyable(p, &field, parse_vec4_str)?),
            "quat" => EffectParamValue::Quat(read_keyable(p, &field, parse_quat_str)?),
            "int" => {
                let s = p.req_attr("value")?;
                EffectParamValue::Int(s.trim().parse::<i32>().map_err(|_| invalid(&field, s))?)
            }
            "bool" => EffectParamValue::Bool(parse_bool_str(p.req_attr("value")?, &field)?),
            "texture" => EffectParamValue::Texture(p.attr("value").map(str::to_string)),
            "text" => EffectParamValue::Text(p.attr("value").unwrap_or("").to_string()),
            other => return Err(invalid(format!("{field}.kind"), other)),
        };
        params.insert(name, val);
    }
    Ok(EffectRef {
        instance_id,
        effect_id,
        enabled,
        params,
    })
}
