//! Stateful MCP server wrapping `dm-core`, `dm-storage`, `dm-render`, and `dm-media`.

use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use dm_core::{
    AddElementCommand, BatchAddCommand, BatchRemoveCommand, BlendingMode, Color, Easing,
    EffectCategory, EffectParamValue, EffectRef, ElementId, ElementTag, FillType,
    GroupElementsCommand, GroupMode, Keyable, Keyframe, LiveShapeKind, LiveShapeRef, MediaInfo,
    ReorderElementCommand, Scene, SceneElement, SceneElementType, StyledTextAlign, TextBoxMode,
    TextCaseTransform, TextVerticalAlign, TypewriterUnit, UndoStack, UngroupElementCommand, Vec2,
    Vec3, Vec4, Quat,
};
use dm_media::{
    collect_scene_audio_clips, preflight_ffmpeg, probe_media, start_export, ExportContainer,
    ExportEffectAsset, ExportSettings, SceneMediaLoader,
};
use dm_render::OffscreenRenderer;
use dm_storage::{
    collect_bundled_fonts, export_scene_to_xml, import_scene_from_xml, load_bundle,
    load_xml_template, restore_bundled_fonts, save_bundle, save_xml_template, AppPaths,
    EffectRegistry, FontManager,
};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

use crate::error::McpError;
use crate::protocol::tool_definitions;
use crate::security::PathPolicy;

pub const MCP_PROTOCOL_VERSION: &str = "2024-11-05";

/// Core MCP server instance (callable both over `stdio` and directly in integration tests).
pub struct McpServer {
    scene: Option<Scene>,
    active_bundle_path: Option<PathBuf>,
    assets: BTreeMap<String, Vec<u8>>,
    undo: UndoStack,
    effect_registry: EffectRegistry,
    font_manager: FontManager,
    renderer: Option<OffscreenRenderer>,
    media_loader: SceneMediaLoader,
    policy: PathPolicy,
    auto_save: bool,
}

impl McpServer {
    pub fn new(policy: PathPolicy) -> Self {
        let effect_registry = discover_effect_registry();
        let font_manager = discover_font_manager();
        let auto_save = read_auto_save_env();
        Self {
            scene: None,
            active_bundle_path: None,
            assets: BTreeMap::new(),
            undo: UndoStack::default(),
            effect_registry,
            font_manager,
            renderer: None,
            media_loader: SceneMediaLoader::default(),
            policy,
            auto_save,
        }
    }

    pub fn set_auto_save(&mut self, enabled: bool) {
        self.auto_save = enabled;
    }

    pub fn auto_save(&self) -> bool {
        self.auto_save
    }

    pub fn policy(&self) -> &PathPolicy {
        &self.policy
    }

    /// Runs the newline-delimited JSON-RPC 2.0 loop reading from `reader` and writing ONLY
    /// JSON-RPC responses to `writer`. Logs go strictly to `stderr`.
    pub fn serve_stdio<R: BufRead, W: Write>(&mut self, reader: R, mut writer: W) -> std::io::Result<()> {
        for line in reader.lines() {
            let line = line?;
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(resp) = self.handle_json_line(trimmed) {
                let mut out = serde_json::to_string(&resp).unwrap_or_else(|_| {
                    r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32603,"message":"serialization error"}}"#
                        .to_string()
                });
                out.push('\n');
                writer.write_all(out.as_bytes())?;
                writer.flush()?;
            }
        }
        Ok(())
    }

    /// Processes a single JSON-RPC 2.0 message line. Returns `None` for notifications.
    pub fn handle_json_line(&mut self, line: &str) -> Option<Value> {
        let msg: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(e) => {
                return Some(jsonrpc_error(Value::Null, -32700, format!("parse error: {e}")));
            }
        };

        let id = msg.get("id").cloned();
        let Some(method) = msg.get("method").and_then(Value::as_str) else {
            return id.map(|id| jsonrpc_error(id, -32600, "missing 'method' string".to_string()));
        };

        // Notifications have no `id` and expect no reply.
        let Some(id) = id else {
            if method == "notifications/initialized" {
                eprintln!("[mosyn-mcp] client initialized");
            }
            return None;
        };

        let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
        match method {
            "initialize" => Some(jsonrpc_ok(
                id,
                json!({
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "capabilities": { "tools": {} },
                    "serverInfo": {
                        "name": "mosyn-mcp",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }),
            )),
            "ping" => Some(jsonrpc_ok(id, json!({}))),
            "tools/list" => Some(jsonrpc_ok(id, json!({ "tools": tool_definitions() }))),
            "tools/call" => {
                let Some(tool_name) = params.get("name").and_then(Value::as_str) else {
                    return Some(jsonrpc_error(
                        id,
                        -32602,
                        "tools/call requires string parameter 'name'".to_string(),
                    ));
                };
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                match self.dispatch_tool(tool_name, &args) {
                    Ok(payload) => {
                        let text = serde_json::to_string_pretty(&payload)
                            .unwrap_or_else(|_| payload.to_string());
                        Some(jsonrpc_ok(
                            id,
                            json!({
                                "content": [{ "type": "text", "text": text }],
                                "isError": false
                            }),
                        ))
                    }
                    Err(err) => {
                        eprintln!("[mosyn-mcp] tool '{tool_name}' error: {err}");
                        Some(jsonrpc_ok(
                            id,
                            json!({
                                "content": [{ "type": "text", "text": format!("ERROR: {err}") }],
                                "isError": true
                            }),
                        ))
                    }
                }
            }
            other => Some(jsonrpc_error(
                id,
                -32601,
                format!("method not found: '{other}'"),
            )),
        }
    }

    pub fn dispatch_tool(&mut self, name: &str, args: &Value) -> Result<Value, McpError> {
        let is_mutation = matches!(
            name,
            "add_layer"
                | "update_layer"
                | "delete_layers"
                | "duplicate_layers"
                | "reorder_layer"
                | "group_layers"
                | "ungroup_layer"
                | "set_transform"
                | "set_keyframe"
                | "remove_keyframe"
                | "set_text"
                | "set_fill_or_blend"
                | "add_effect"
                | "update_effect_param"
                | "remove_effect"
        );

        let mut result = match name {
            // Project
            "create_project" => self.tool_create_project(args),
            "open_project" => self.tool_open_project(args),
            "save_project" => self.tool_save_project(args),
            "get_scene_info" => self.tool_get_scene_info(),
            "list_layers" => self.tool_list_layers(args),
            // XML Templates
            "import_xml_template" => self.tool_import_xml_template(args),
            "export_xml_template" => self.tool_export_xml_template(args),
            // Layers & Grouping
            "add_layer" => self.tool_add_layer(args),
            "update_layer" => self.tool_update_layer(args),
            "delete_layers" => self.tool_delete_layers(args),
            "duplicate_layers" => self.tool_duplicate_layers(args),
            "reorder_layer" => self.tool_reorder_layer(args),
            "group_layers" => self.tool_group_layers(args),
            "ungroup_layer" => self.tool_ungroup_layer(args),
            // Animation & Style
            "set_transform" => self.tool_set_transform(args),
            "set_keyframe" => self.tool_set_keyframe(args),
            "remove_keyframe" => self.tool_remove_keyframe(args),
            "set_text" => self.tool_set_text(args),
            "set_fill_or_blend" => self.tool_set_fill_or_blend(args),
            "list_fonts" => self.tool_list_fonts(args),
            // Effects
            "list_effects" => self.tool_list_effects(args),
            "add_effect" => self.tool_add_effect(args),
            "update_effect_param" => self.tool_update_effect_param(args),
            "remove_effect" => self.tool_remove_effect(args),
            // Render & Export
            "render_preview_frame" => self.tool_render_preview_frame(args),
            "export_media" => self.tool_export_media(args),
            other => Err(McpError::InvalidArg {
                field: "name".to_string(),
                reason: format!("unknown tool '{other}'"),
            }),
        }?;

        if is_mutation {
            let saved = self.maybe_auto_save()?;
            if saved {
                if let Some(obj) = result.as_object_mut() {
                    obj.insert("auto_saved".to_string(), Value::Bool(true));
                }
            }
        }
        Ok(result)
    }

    /// Atomically persists the active scene to `active_bundle_path` when `auto_save` is enabled.
    fn maybe_auto_save(&mut self) -> Result<bool, McpError> {
        if !self.auto_save {
            return Ok(false);
        }
        let Some(target) = self.active_bundle_path.clone() else {
            return Ok(false);
        };
        let Some(scene) = self.scene.as_mut() else {
            return Ok(false);
        };
        scene.modified_epoch_ms = now_epoch_ms();
        collect_bundled_fonts(scene, &self.font_manager, &mut self.assets);
        save_bundle(&target, scene, &self.assets)?;
        self.undo.mark_saved();
        eprintln!("[mosyn-mcp] auto-saved {}", target.display());
        Ok(true)
    }

    // ------------------------------------------------------------------------
    // Project tools
    // ------------------------------------------------------------------------

    fn tool_create_project(&mut self, args: &Value) -> Result<Value, McpError> {
        let title = req_str(args, "title")?;
        let width = opt_u64(args, "width").unwrap_or(1920).clamp(64, 7680) as u32;
        let height = opt_u64(args, "height").unwrap_or(1080).clamp(64, 4320) as u32;
        let fps = opt_f64(args, "fps").unwrap_or(30.0);
        if !fps.is_finite() || !(1.0..=240.0).contains(&fps) {
            return Err(bad_arg("fps", "must be finite and within [1, 240]"));
        }
        let fphs = (fps * 100.0).round() as u32;
        let duration_ms = opt_i64(args, "duration_ms").unwrap_or(10_000).clamp(100, 86_400_000) as i32;
        let auto_duration = opt_bool(args, "auto_duration").unwrap_or(true);
        let bg = match opt_str(args, "background") {
            Some(s) => parse_color(s)?,
            None => Color::BLACK,
        };

        let mut scene = Scene::new(title, width, height, fphs, duration_ms);
        scene.auto_duration = auto_duration;
        scene.background = bg;
        scene.modified_epoch_ms = now_epoch_ms();

        let overwrite = opt_bool(args, "overwrite").unwrap_or(false);
        let saved_path = if let Some(raw_path) = opt_str(args, "save_path") {
            let target = self
                .policy
                .validate_write_path(raw_path, &["dmproj"], overwrite, None)?;
            save_bundle(&target, &scene, &BTreeMap::new())?;
            Some(target)
        } else {
            None
        };

        if let Some(a) = opt_bool(args, "auto_save") {
            self.auto_save = a;
        }
        let id = scene.id;
        self.scene = Some(scene);
        self.active_bundle_path = saved_path.clone();
        self.assets.clear();
        self.undo.clear();

        Ok(json!({
            "id": id.to_string(),
            "title": title,
            "width": width,
            "height": height,
            "fps": f64::from(fphs) / 100.0,
            "duration_ms": duration_ms,
            "auto_save": self.auto_save,
            "saved_path": saved_path.map(|p| p.display().to_string())
        }))
    }

    fn tool_open_project(&mut self, args: &Value) -> Result<Value, McpError> {
        let raw_path = req_str(args, "path")?;
        let path = self.policy.validate_path(raw_path, &["dmproj"])?;
        let loaded = load_bundle(&path)?;
        let restored = restore_bundled_fonts(&loaded.assets, &mut self.font_manager);
        if let Some(a) = opt_bool(args, "auto_save") {
            self.auto_save = a;
        }
        let summary = scene_info_json(&loaded.scene);
        self.scene = Some(loaded.scene);
        self.active_bundle_path = Some(path.clone());
        self.assets = loaded.assets;
        self.undo.clear();
        Ok(json!({
            "path": path.display().to_string(),
            "restored_fonts": restored,
            "auto_save": self.auto_save,
            "scene": summary
        }))
    }

    fn tool_save_project(&mut self, args: &Value) -> Result<Value, McpError> {
        let overwrite = opt_bool(args, "overwrite").unwrap_or(false);
        let target = if let Some(raw_path) = opt_str(args, "path") {
            self.policy.validate_write_path(
                raw_path,
                &["dmproj"],
                overwrite,
                self.active_bundle_path.as_deref(),
            )?
        } else if let Some(active) = &self.active_bundle_path {
            active.clone()
        } else {
            return Err(bad_arg(
                "path",
                "no active bundle path; provide 'path' ending in .dmproj",
            ));
        };

        let Some(scene) = self.scene.as_mut() else {
            return Err(McpError::NoProjectLoaded);
        };
        scene.modified_epoch_ms = now_epoch_ms();
        let bundled = collect_bundled_fonts(scene, &self.font_manager, &mut self.assets);
        save_bundle(&target, scene, &self.assets)?;
        self.active_bundle_path = Some(target.clone());
        self.undo.mark_saved();

        Ok(json!({
            "saved_path": target.display().to_string(),
            "bundled_fonts": bundled
        }))
    }

    fn tool_get_scene_info(&self) -> Result<Value, McpError> {
        let scene = self.scene.as_ref().ok_or(McpError::NoProjectLoaded)?;
        let mut info = scene_info_json(scene);
        if let Some(obj) = info.as_object_mut() {
            obj.insert(
                "active_bundle_path".to_string(),
                self.active_bundle_path
                    .as_ref()
                    .map(|p| Value::String(p.display().to_string()))
                    .unwrap_or(Value::Null),
            );
            obj.insert("dirty".to_string(), Value::Bool(self.undo.is_dirty()));
            obj.insert("auto_save".to_string(), Value::Bool(self.auto_save));
        }
        Ok(info)
    }

    fn tool_list_layers(&self, args: &Value) -> Result<Value, McpError> {
        let scene = self.scene.as_ref().ok_or(McpError::NoProjectLoaded)?;
        let include_nested = opt_bool(args, "include_nested").unwrap_or(true);
        let layers: Vec<Value> = scene
            .elements
            .iter()
            .enumerate()
            .map(|(idx, el)| layer_summary_json(idx, el, include_nested))
            .collect();
        Ok(json!({
            "z_order": "top_is_frontmost (index 0 renders in front)",
            "count": layers.len(),
            "layers": layers
        }))
    }

    // ------------------------------------------------------------------------
    // Template XML tools
    // ------------------------------------------------------------------------

    fn tool_import_xml_template(&mut self, args: &Value) -> Result<Value, McpError> {
        let scene = if let Some(raw_path) = opt_str(args, "path") {
            let path = self.policy.validate_path(raw_path, &["xml"])?;
            load_xml_template(&path)?
        } else if let Some(xml) = opt_str(args, "xml") {
            import_scene_from_xml(xml)?
        } else {
            return Err(bad_arg("path", "provide either 'path' (.xml) or inline 'xml'"));
        };
        let info = scene_info_json(&scene);
        self.scene = Some(scene);
        self.active_bundle_path = None;
        self.assets.clear();
        self.undo.clear();
        Ok(json!({ "imported": true, "scene": info }))
    }

    fn tool_export_xml_template(&self, args: &Value) -> Result<Value, McpError> {
        let scene = self.scene.as_ref().ok_or(McpError::NoProjectLoaded)?;
        let overwrite = opt_bool(args, "overwrite").unwrap_or(false);
        if let Some(raw_path) = opt_str(args, "path") {
            let target = self
                .policy
                .validate_write_path(raw_path, &["xml"], overwrite, None)?;
            save_xml_template(&target, scene)?;
            Ok(json!({ "path": target.display().to_string(), "exported": true }))
        } else {
            let xml = export_scene_to_xml(scene)?;
            Ok(json!({ "xml": xml }))
        }
    }

    // ------------------------------------------------------------------------
    // Layers & Grouping tools
    // ------------------------------------------------------------------------

    fn tool_add_layer(&mut self, args: &Value) -> Result<Value, McpError> {
        let kind_str = req_str(args, "layer_type")?;
        let (el_type, default_label) = match kind_str {
            "shape" => (SceneElementType::Shape, "Shape Layer"),
            "text" => (SceneElementType::Text, "Text Layer"),
            "media" => (SceneElementType::Shape, "Media Layer"),
            "audio" => (SceneElementType::Audio, "Audio Layer"),
            "null" => (SceneElementType::NullObject, "Null Object"),
            "camera" => (SceneElementType::Camera, "Camera"),
            other => {
                return Err(bad_arg(
                    "layer_type",
                    format!("unsupported layer_type '{other}'"),
                ))
            }
        };

        let media_path_opt = opt_str(args, "media_path").map(str::to_string);
        let validated_media_path = if let Some(ref mp) = media_path_opt {
            Some(self.policy.validate_path(mp, &[])?)
        } else {
            None
        };

        let scene = self.scene.as_mut().ok_or(McpError::NoProjectLoaded)?;
        let id = scene.next_element_id();
        let label = opt_str(args, "label").unwrap_or(default_label);
        let mut el = SceneElement::new(id, label, el_type);

        let start_ms = opt_i64(args, "start_ms").unwrap_or(0).clamp(0, 86_400_000) as i32;
        let min_end = if scene.auto_duration {
            start_ms + 100
        } else {
            start_ms + 1
        };
        let end_ms = opt_i64(args, "end_ms")
            .unwrap_or(i64::from(scene.total_time_ms))
            .clamp(i64::from(min_end), 86_400_000) as i32;
        el.start_time_ms = start_ms;
        el.end_time_ms = end_ms;
        el.in_time_ms = 0;
        el.out_time_ms = end_ms - start_ms;

        if kind_str == "shape" {
            if let Some(sk) = opt_str(args, "shape_kind") {
                let live_kind: LiveShapeKind = parse_enum(sk, "shape_kind")?;
                el.live_shape = Some(LiveShapeRef {
                    kind: live_kind,
                    params: BTreeMap::new(),
                });
            }
        }
        if kind_str == "text" {
            if let Some(txt) = el.text.as_mut() {
                if let Some(content) = opt_str(args, "text") {
                    txt.content = content.to_string();
                }
            }
        }
        if kind_str == "media" {
            let Some(mp) = validated_media_path.as_ref() else {
                return Err(bad_arg("media_path", "required for media layers"));
            };
            let mp_str = mp.display().to_string();
            el.fill_type = FillType::Media;
            el.fill_media = Some(mp_str.clone());
            if let Ok(meta) = probe_media(mp) {
                scene.media_info.insert(
                    mp_str.clone(),
                    MediaInfo {
                        path: mp_str,
                        width: meta.width,
                        height: meta.height,
                        duration_ms: meta.duration_ms,
                        has_audio: meta.has_audio,
                        has_video: meta.has_video,
                    },
                );
            }
        }
        if kind_str == "audio" {
            let Some(mp) = validated_media_path.as_ref() else {
                return Err(bad_arg("media_path", "required for audio layers"));
            };
            el.audio_src = Some(mp.display().to_string());
        }

        let insert_idx = opt_u64(args, "index").unwrap_or(0) as usize;
        let clamped_idx = insert_idx.min(scene.elements.len());
        self.undo
            .execute(scene, Box::new(AddElementCommand::new(el.clone(), Some(clamped_idx))))?;
        scene.recompute_duration_to_fit_layers();

        Ok(layer_summary_json(clamped_idx, &el, false))
    }

    fn tool_update_layer(&mut self, args: &Value) -> Result<Value, McpError> {
        let layer_id = req_u64(args, "layer_id")?;
        let scene = self.scene.as_mut().ok_or(McpError::NoProjectLoaded)?;

        if let Some(parent_val) = args.get("parent_id") {
            let new_parent = if parent_val.is_null() {
                None
            } else {
                Some(
                    parent_val
                        .as_u64()
                        .ok_or_else(|| bad_arg("parent_id", "must be integer or null"))?,
                )
            };
            scene.set_parent(layer_id, new_parent)?;
        }

        let el = scene
            .element_mut(layer_id)
            .ok_or(McpError::LayerNotFound(layer_id))?;
        if let Some(lbl) = opt_str(args, "label") {
            el.label = lbl.to_string();
        }
        if let Some(hid) = opt_bool(args, "hidden") {
            el.hidden = hid;
        }
        if let Some(st) = opt_i64(args, "start_ms") {
            el.start_time_ms = st.clamp(0, 86_400_000) as i32;
        }
        if let Some(en) = opt_i64(args, "end_ms") {
            el.end_time_ms = en.clamp(i64::from(el.start_time_ms + 100), 86_400_000) as i32;
        }
        if let Some(im) = opt_i64(args, "in_ms") {
            el.in_time_ms = im.clamp(0, 86_400_000) as i32;
        }
        if let Some(om) = opt_i64(args, "out_ms") {
            el.out_time_ms = om.clamp(0, 86_400_000) as i32;
        }
        if let Some(lp) = opt_bool(args, "loop_media") {
            el.loop_media = lp;
        }
        if let Some(tag_s) = opt_str(args, "tag") {
            el.tag = parse_enum::<ElementTag>(tag_s, "tag")?;
        }
        let summary = layer_summary_json(0, el, false);
        scene.recompute_duration_to_fit_layers();
        Ok(summary)
    }

    fn tool_delete_layers(&mut self, args: &Value) -> Result<Value, McpError> {
        let ids = req_u64_array(args, "layer_ids")?;
        let scene = self.scene.as_mut().ok_or(McpError::NoProjectLoaded)?;
        self.undo
            .execute(scene, Box::new(BatchRemoveCommand::new("Delete Layers", ids.clone())))?;
        scene.recompute_duration_to_fit_layers();
        Ok(json!({ "deleted_ids": ids, "remaining_count": scene.elements.len() }))
    }

    fn tool_duplicate_layers(&mut self, args: &Value) -> Result<Value, McpError> {
        let ids = req_u64_array(args, "layer_ids")?;
        let scene = self.scene.as_mut().ok_or(McpError::NoProjectLoaded)?;
        let mut next_id = scene.next_element_id();
        let mut items = Vec::new();
        let mut new_ids = Vec::new();
        for id in ids {
            let idx = scene.index_of(id).ok_or(McpError::LayerNotFound(id))?;
            let mut copy = scene.elements[idx].clone();
            copy.id = next_id;
            copy.label = format!("{} Copy", copy.label);
            new_ids.push(next_id);
            next_id += 1;
            items.push((idx, copy));
        }
        self.undo
            .execute(scene, Box::new(BatchAddCommand::new("Duplicate Layers", items)))?;
        Ok(json!({ "duplicated_ids": new_ids }))
    }

    fn tool_reorder_layer(&mut self, args: &Value) -> Result<Value, McpError> {
        let layer_id = req_u64(args, "layer_id")?;
        let to_index = req_u64(args, "to_index")? as usize;
        let scene = self.scene.as_mut().ok_or(McpError::NoProjectLoaded)?;
        let from = scene
            .index_of(layer_id)
            .ok_or(McpError::LayerNotFound(layer_id))?;
        let to = to_index.min(scene.elements.len().saturating_sub(1));
        self.undo
            .execute(scene, Box::new(ReorderElementCommand::new(from, to)))?;
        Ok(json!({ "layer_id": layer_id, "from": from, "to": to }))
    }

    fn tool_group_layers(&mut self, args: &Value) -> Result<Value, McpError> {
        let ids = req_u64_array(args, "layer_ids")?;
        let mode_s = opt_str(args, "mode").unwrap_or("normal");
        let mode: GroupMode = parse_enum(mode_s, "mode")?;
        let default_label = match mode {
            GroupMode::Normal => "Group",
            GroupMode::Mask => "Mask Group",
            GroupMode::Exclude => "Exclude Group",
        };
        let label = opt_str(args, "label").unwrap_or(default_label);

        let scene = self.scene.as_mut().ok_or(McpError::NoProjectLoaded)?;
        for &id in &ids {
            if scene.element(id).is_none() {
                return Err(McpError::LayerNotFound(id));
            }
        }
        let group_id = scene.next_element_id();
        self.undo.execute(
            scene,
            Box::new(GroupElementsCommand::new(ids, group_id, mode, label)),
        )?;
        Ok(json!({ "group_id": group_id, "mode": mode_s, "label": label }))
    }

    fn tool_ungroup_layer(&mut self, args: &Value) -> Result<Value, McpError> {
        let group_id = req_u64(args, "group_id")?;
        let scene = self.scene.as_mut().ok_or(McpError::NoProjectLoaded)?;
        self.undo
            .execute(scene, Box::new(UngroupElementCommand::new(group_id)))?;
        Ok(json!({ "ungrouped_id": group_id, "layer_count": scene.elements.len() }))
    }

    // ------------------------------------------------------------------------
    // Animation & Style tools
    // ------------------------------------------------------------------------

    fn tool_set_transform(&mut self, args: &Value) -> Result<Value, McpError> {
        let layer_id = req_u64(args, "layer_id")?;
        let scene = self.scene.as_mut().ok_or(McpError::NoProjectLoaded)?;
        let el = scene
            .element_mut(layer_id)
            .ok_or(McpError::LayerNotFound(layer_id))?;

        if let Some(v) = args.get("location") {
            el.transform.location.value = parse_vec3(v, "location")?;
        }
        if let Some(v) = args.get("pivot") {
            el.transform.pivot.value = parse_vec2(v, "pivot")?;
        }
        if let Some(v) = args.get("scale") {
            el.transform.scale.value = parse_vec2(v, "scale")?;
        }
        if let Some(v) = opt_f64(args, "orientation") {
            el.transform.orientation.value = finite_f32(v, "orientation")?;
        }
        if let Some(v) = opt_f64(args, "size") {
            el.transform.size.value = finite_f32(v, "size")?;
        }
        if let Some(v) = opt_f64(args, "rotation") {
            el.transform.rotation.value = finite_f32(v, "rotation")?;
        }
        if let Some(v) = opt_f64(args, "opacity") {
            el.transform.opacity.value = finite_f32(v, "opacity")?.clamp(0.0, 1.0);
        }
        if let Some(v) = args.get("skew") {
            el.transform.skew.value = parse_vec2(v, "skew")?;
        }
        Ok(json!({
            "layer_id": layer_id,
            "transform": el.transform.evaluate(0.0)
        }))
    }

    fn tool_set_keyframe(&mut self, args: &Value) -> Result<Value, McpError> {
        let layer_id = req_u64(args, "layer_id")?;
        let prop = req_str(args, "property")?;
        let time_ms = req_f64(args, "time_ms")?;
        if !time_ms.is_finite() {
            return Err(bad_arg("time_ms", "must be finite"));
        }
        let val = args
            .get("value")
            .ok_or_else(|| bad_arg("value", "missing required field"))?;
        let easing = parse_easing_opt(args.get("easing"))?;

        let scene = self.scene.as_mut().ok_or(McpError::NoProjectLoaded)?;
        let el = scene
            .element_mut(layer_id)
            .ok_or(McpError::LayerNotFound(layer_id))?;

        match prop {
            "location" => el
                .transform
                .location
                .set_keyframe(Keyframe::new(parse_vec3(val, "value")?, time_ms).with_easing(easing), 0.5)?,
            "pivot" => el
                .transform
                .pivot
                .set_keyframe(Keyframe::new(parse_vec2(val, "value")?, time_ms).with_easing(easing), 0.5)?,
            "scale" => el
                .transform
                .scale
                .set_keyframe(Keyframe::new(parse_vec2(val, "value")?, time_ms).with_easing(easing), 0.5)?,
            "orientation" => el
                .transform
                .orientation
                .set_keyframe(Keyframe::new(parse_f32_val(val, "value")?, time_ms).with_easing(easing), 0.5)?,
            "size" => el
                .transform
                .size
                .set_keyframe(Keyframe::new(parse_f32_val(val, "value")?, time_ms).with_easing(easing), 0.5)?,
            "rotation" => el
                .transform
                .rotation
                .set_keyframe(Keyframe::new(parse_f32_val(val, "value")?, time_ms).with_easing(easing), 0.5)?,
            "opacity" => el
                .transform
                .opacity
                .set_keyframe(Keyframe::new(parse_f32_val(val, "value")?.clamp(0.0, 1.0), time_ms).with_easing(easing), 0.5)?,
            "skew" => el
                .transform
                .skew
                .set_keyframe(Keyframe::new(parse_vec2(val, "value")?, time_ms).with_easing(easing), 0.5)?,
            "fill_color" => el
                .fill_color
                .set_keyframe(Keyframe::new(parse_color_val(val)?, time_ms).with_easing(easing), 0.5)?,
            "text_size" | "text_color" | "text_line_height" | "text_tracking"
            | "typewriter_start" | "typewriter_end" => {
                let txt = el
                    .text
                    .as_mut()
                    .ok_or_else(|| bad_arg("property", "layer is not a text layer"))?;
                match prop {
                    "text_size" => txt
                        .size
                        .set_keyframe(Keyframe::new(parse_f32_val(val, "value")?, time_ms).with_easing(easing), 0.5)?,
                    "text_color" => txt
                        .color
                        .set_keyframe(Keyframe::new(parse_color_val(val)?, time_ms).with_easing(easing), 0.5)?,
                    "text_line_height" => txt
                        .line_height
                        .set_keyframe(Keyframe::new(parse_f32_val(val, "value")?, time_ms).with_easing(easing), 0.5)?,
                    "text_tracking" => txt
                        .tracking
                        .set_keyframe(Keyframe::new(parse_f32_val(val, "value")?, time_ms).with_easing(easing), 0.5)?,
                    "typewriter_start" => txt
                        .typewriter_start
                        .set_keyframe(Keyframe::new(parse_f32_val(val, "value")?, time_ms).with_easing(easing), 0.5)?,
                    "typewriter_end" => txt
                        .typewriter_end
                        .set_keyframe(Keyframe::new(parse_f32_val(val, "value")?, time_ms).with_easing(easing), 0.5)?,
                    _ => {}
                }
            }
            other => return Err(bad_arg("property", format!("unknown property '{other}'"))),
        }

        Ok(json!({ "layer_id": layer_id, "property": prop, "time_ms": time_ms }))
    }

    fn tool_remove_keyframe(&mut self, args: &Value) -> Result<Value, McpError> {
        let layer_id = req_u64(args, "layer_id")?;
        let prop = req_str(args, "property")?;
        let index_opt = opt_u64(args, "index").map(|i| i as usize);
        let time_opt = opt_f64(args, "time_ms");

        let scene = self.scene.as_mut().ok_or(McpError::NoProjectLoaded)?;
        let el = scene
            .element_mut(layer_id)
            .ok_or(McpError::LayerNotFound(layer_id))?;

        let removed = match prop {
            "location" => remove_kf(&mut el.transform.location, index_opt, time_opt)?,
            "pivot" => remove_kf(&mut el.transform.pivot, index_opt, time_opt)?,
            "scale" => remove_kf(&mut el.transform.scale, index_opt, time_opt)?,
            "orientation" => remove_kf(&mut el.transform.orientation, index_opt, time_opt)?,
            "size" => remove_kf(&mut el.transform.size, index_opt, time_opt)?,
            "rotation" => remove_kf(&mut el.transform.rotation, index_opt, time_opt)?,
            "opacity" => remove_kf(&mut el.transform.opacity, index_opt, time_opt)?,
            "skew" => remove_kf(&mut el.transform.skew, index_opt, time_opt)?,
            "fill_color" => remove_kf(&mut el.fill_color, index_opt, time_opt)?,
            "text_size" | "text_color" | "text_line_height" | "text_tracking"
            | "typewriter_start" | "typewriter_end" => {
                let txt = el
                    .text
                    .as_mut()
                    .ok_or_else(|| bad_arg("property", "layer is not a text layer"))?;
                match prop {
                    "text_size" => remove_kf(&mut txt.size, index_opt, time_opt)?,
                    "text_color" => remove_kf(&mut txt.color, index_opt, time_opt)?,
                    "text_line_height" => remove_kf(&mut txt.line_height, index_opt, time_opt)?,
                    "text_tracking" => remove_kf(&mut txt.tracking, index_opt, time_opt)?,
                    "typewriter_start" => remove_kf(&mut txt.typewriter_start, index_opt, time_opt)?,
                    "typewriter_end" => remove_kf(&mut txt.typewriter_end, index_opt, time_opt)?,
                    _ => false,
                }
            }
            other => return Err(bad_arg("property", format!("unknown property '{other}'"))),
        };
        Ok(json!({ "layer_id": layer_id, "property": prop, "removed": removed }))
    }

    fn tool_set_text(&mut self, args: &Value) -> Result<Value, McpError> {
        let layer_id = req_u64(args, "layer_id")?;
        let scene = self.scene.as_mut().ok_or(McpError::NoProjectLoaded)?;
        let el = scene
            .element_mut(layer_id)
            .ok_or(McpError::LayerNotFound(layer_id))?;
        let txt = el
            .text
            .as_mut()
            .ok_or_else(|| bad_arg("layer_id", "target layer is not a text layer"))?;

        if let Some(s) = opt_str(args, "content") {
            txt.content = s.to_string();
        }
        if let Some(s) = opt_str(args, "font_family") {
            txt.font_family = s.to_string();
        }
        if let Some(s) = opt_str(args, "font_style") {
            txt.font_style = s.to_string();
        }
        if let Some(v) = opt_f64(args, "size") {
            txt.size.value = finite_f32(v, "size")?.max(1.0);
        }
        if let Some(s) = opt_str(args, "color") {
            let col = parse_color(s)?;
            txt.color.value = col;
            // Keep solid fill color in sync so color changes appear immediately in preview & export.
            // Gradient/Media fills are intentionally preserved; use `set_fill_or_blend` to switch fill mode.
            if matches!(el.fill_type, FillType::Color | FillType::None) {
                el.fill_type = FillType::Color;
                el.fill_color.value = col;
            }
        }
        if let Some(s) = opt_str(args, "align") {
            txt.align = parse_enum::<StyledTextAlign>(s, "align")?;
        }
        if let Some(s) = opt_str(args, "v_align") {
            txt.v_align = parse_enum::<TextVerticalAlign>(s, "v_align")?;
        }
        if let Some(s) = opt_str(args, "box_mode") {
            txt.box_mode = parse_enum::<TextBoxMode>(s, "box_mode")?;
        }
        if let Some(v) = opt_f64(args, "box_width") {
            txt.box_width = finite_f32(v, "box_width")?.max(16.0);
        }
        if let Some(s) = opt_str(args, "case_transform") {
            txt.case_transform = parse_enum::<TextCaseTransform>(s, "case_transform")?;
        }
        if let Some(v) = opt_f64(args, "line_spacing") {
            txt.line_spacing = finite_f32(v, "line_spacing")?;
        }
        if let Some(v) = opt_f64(args, "letter_spacing") {
            txt.letter_spacing = finite_f32(v, "letter_spacing")?;
        }
        if let Some(v) = opt_f64(args, "word_spacing") {
            txt.word_spacing = finite_f32(v, "word_spacing")?;
        }
        if let Some(b) = opt_bool(args, "bg_highlight_enabled") {
            txt.bg_highlight_enabled = b;
        }
        if let Some(s) = opt_str(args, "bg_highlight_color") {
            txt.bg_highlight_color = parse_color(s)?;
        }
        if let Some(b) = opt_bool(args, "typewriter_enabled") {
            txt.typewriter_enabled = b;
        }
        if let Some(s) = opt_str(args, "typewriter_unit") {
            txt.typewriter_unit = parse_enum::<TypewriterUnit>(s, "typewriter_unit")?;
        }

        Ok(json!({
            "layer_id": layer_id,
            "content": txt.content,
            "font_family": txt.font_family,
            "font_style": txt.font_style,
            "size": txt.size.value
        }))
    }

    fn tool_set_fill_or_blend(&mut self, args: &Value) -> Result<Value, McpError> {
        let layer_id = req_u64(args, "layer_id")?;
        let scene = self.scene.as_mut().ok_or(McpError::NoProjectLoaded)?;
        let el = scene
            .element_mut(layer_id)
            .ok_or(McpError::LayerNotFound(layer_id))?;

        if let Some(s) = opt_str(args, "fill_type") {
            el.fill_type = parse_enum::<FillType>(s, "fill_type")?;
        }
        if let Some(s) = opt_str(args, "fill_color") {
            let col = parse_color(s)?;
            el.fill_color.value = col;
            if el.element_type == SceneElementType::Text && el.fill_type == FillType::Color {
                if let Some(txt) = el.text.as_mut() {
                    txt.color.value = col;
                }
            }
        }
        if let Some(s) = opt_str(args, "blending_mode") {
            let normalized = s.replace('_', "-");
            el.blending_mode = parse_enum::<BlendingMode>(&normalized, "blending_mode")?;
        }
        if let Some(cm) = opt_bool(args, "clipping_mask") {
            el.clipping_mask = cm;
        }
        Ok(json!({
            "layer_id": layer_id,
            "fill_type": el.fill_type,
            "fill_color": el.fill_color.value.to_hex(),
            "blending_mode": el.blending_mode,
            "clipping_mask": el.clipping_mask
        }))
    }

    fn tool_list_fonts(&self, args: &Value) -> Result<Value, McpError> {
        let cat_filter = opt_str(args, "category").map(|s| s.to_lowercase());
        let mut fonts = Vec::new();
        for f in self.font_manager.builtin.iter().chain(self.font_manager.imported.iter()) {
            let cat = f.category.dir_name();
            if let Some(ref filter) = cat_filter {
                if !cat.eq_ignore_ascii_case(filter) {
                    continue;
                }
            }
            fonts.push(json!({
                "id": f.id,
                "family": f.family,
                "style": f.style,
                "category": cat,
                "is_builtin": f.is_builtin
            }));
        }
        Ok(json!({ "count": fonts.len(), "fonts": fonts }))
    }

    // ------------------------------------------------------------------------
    // Effects tools
    // ------------------------------------------------------------------------

    fn tool_list_effects(&self, args: &Value) -> Result<Value, McpError> {
        let query = opt_str(args, "query").unwrap_or("");
        let category = match opt_str(args, "category") {
            Some(c) => Some(parse_enum::<EffectCategory>(c, "category")?),
            None => None,
        };
        let list: Vec<Value> = self
            .effect_registry
            .search(query, category)
            .into_iter()
            .map(|loaded| {
                let params: Vec<Value> = loaded
                    .schema
                    .params
                    .iter()
                    .map(|p| {
                        json!({
                            "id": p.id,
                            "label": p.label,
                            "data_type": p.data_type
                        })
                    })
                    .collect();
                json!({
                    "id": loaded.schema.id,
                    "name": loaded.schema.name,
                    "category": loaded.schema.category,
                    "description": loaded.schema.description,
                    "params": params
                })
            })
            .collect();
        Ok(json!({ "count": list.len(), "effects": list }))
    }

    fn tool_add_effect(&mut self, args: &Value) -> Result<Value, McpError> {
        let layer_id = req_u64(args, "layer_id")?;
        let effect_id = req_str(args, "effect_id")?;
        let enabled = opt_bool(args, "enabled").unwrap_or(true);
        let loaded = self
            .effect_registry
            .get(effect_id)
            .ok_or_else(|| McpError::EffectNotFound(effect_id.to_string()))?
            .clone();

        let mut params = BTreeMap::new();
        for pdef in &loaded.schema.params {
            params.insert(pdef.id.clone(), pdef.default_value.clone());
        }
        if let Some(overrides) = args.get("params").and_then(Value::as_object) {
            for (k, v) in overrides {
                if let Some(existing) = params.get_mut(k) {
                    apply_effect_param_value(existing, v, k)?;
                }
            }
        }

        let scene = self.scene.as_mut().ok_or(McpError::NoProjectLoaded)?;
        let el = scene
            .element_mut(layer_id)
            .ok_or(McpError::LayerNotFound(layer_id))?;
        let instance_id = el.effects.iter().map(|e| e.instance_id).max().unwrap_or(0) + 1;
        el.effects.push(EffectRef {
            instance_id,
            effect_id: loaded.schema.id,
            enabled,
            params,
        });
        Ok(json!({
            "layer_id": layer_id,
            "instance_id": instance_id,
            "effect_id": effect_id,
            "enabled": enabled
        }))
    }

    fn tool_update_effect_param(&mut self, args: &Value) -> Result<Value, McpError> {
        let layer_id = req_u64(args, "layer_id")?;
        let instance_id = req_u64(args, "instance_id")?;
        let scene = self.scene.as_mut().ok_or(McpError::NoProjectLoaded)?;
        let el = scene
            .element_mut(layer_id)
            .ok_or(McpError::LayerNotFound(layer_id))?;
        let fx = el
            .effects
            .iter_mut()
            .find(|e| e.instance_id == instance_id)
            .ok_or(McpError::EffectInstanceNotFound(instance_id, layer_id))?;

        if let Some(en) = opt_bool(args, "enabled") {
            fx.enabled = en;
        }
        if let Some(param_name) = opt_str(args, "param") {
            let val = args
                .get("value")
                .ok_or_else(|| bad_arg("value", "required when 'param' is provided"))?;
            let existing = fx.params.get_mut(param_name).ok_or_else(|| {
                bad_arg("param", format!("param '{param_name}' not found on effect '{}'", fx.effect_id))
            })?;
            apply_effect_param_value(existing, val, param_name)?;
        }
        Ok(json!({
            "layer_id": layer_id,
            "instance_id": instance_id,
            "effect_id": fx.effect_id,
            "enabled": fx.enabled
        }))
    }

    fn tool_remove_effect(&mut self, args: &Value) -> Result<Value, McpError> {
        let layer_id = req_u64(args, "layer_id")?;
        let instance_id = req_u64(args, "instance_id")?;
        let scene = self.scene.as_mut().ok_or(McpError::NoProjectLoaded)?;
        let el = scene
            .element_mut(layer_id)
            .ok_or(McpError::LayerNotFound(layer_id))?;
        let pos = el
            .effects
            .iter()
            .position(|e| e.instance_id == instance_id)
            .ok_or(McpError::EffectInstanceNotFound(instance_id, layer_id))?;
        let removed = el.effects.remove(pos);
        Ok(json!({
            "layer_id": layer_id,
            "removed_instance_id": removed.instance_id,
            "removed_effect_id": removed.effect_id
        }))
    }

    // ------------------------------------------------------------------------
    // Render & Export tools
    // ------------------------------------------------------------------------

    fn tool_render_preview_frame(&mut self, args: &Value) -> Result<Value, McpError> {
        let scene = self.scene.as_ref().ok_or(McpError::NoProjectLoaded)?.clone();
        let time_ms = opt_f64(args, "time_ms").unwrap_or(0.0);
        if !time_ms.is_finite() || time_ms < 0.0 {
            return Err(bad_arg("time_ms", "must be a finite non-negative number"));
        }
        let raw_out = req_str(args, "output_path")?;
        let overwrite = opt_bool(args, "overwrite").unwrap_or(false);
        let out_path = self
            .policy
            .validate_write_path(raw_out, &["png"], overwrite, None)?;
        let w = opt_u64(args, "width").unwrap_or(u64::from(scene.width)).clamp(16, 3840) as u32;
        let h = opt_u64(args, "height").unwrap_or(u64::from(scene.height)).clamp(16, 2160) as u32;

        if self.renderer.is_none() {
            let mut renderer = OffscreenRenderer::new_headless()?;
            for loaded in self.effect_registry.iter() {
                renderer.register_effect_lazy(loaded.schema.clone(), loaded.wgsl_source.clone());
            }
            self.renderer = Some(renderer);
        }
        let renderer = self
            .renderer
            .as_mut()
            .ok_or_else(|| McpError::InvalidArg {
                field: "renderer".to_string(),
                reason: "failed to initialize headless renderer".to_string(),
            })?;

        // Sync used fonts (recursively across nested groups) & media textures for preview/export parity.
        sync_scene_fonts(&scene, &self.font_manager, renderer);
        let project_dir = self
            .active_bundle_path
            .as_deref()
            .and_then(Path::parent);
        self.media_loader
            .sync_scene_media_textures(renderer, &scene, time_ms, project_dir);

        renderer.render_scene(&scene, time_ms, w, h)?;
        let rgba = renderer.readback_linear_srgb_straight_rgba8()?;
        write_png_rgba8(&out_path, w, h, &rgba)?;

        Ok(json!({
            "output_path": out_path.display().to_string(),
            "width": w,
            "height": h,
            "time_ms": time_ms
        }))
    }

    fn tool_export_media(&mut self, args: &Value) -> Result<Value, McpError> {
        let scene = self.scene.as_ref().ok_or(McpError::NoProjectLoaded)?.clone();
        let fmt_str = req_str(args, "format")?;
        let (format, exts): (ExportContainer, &[&str]) = match fmt_str {
            "mp4" => (ExportContainer::Mp4H264, &["mp4"]),
            "webm" => (ExportContainer::WebmVp9, &["webm"]),
            "gif" => (ExportContainer::Gif, &["gif"]),
            "png_sequence" => (ExportContainer::PngSequence, &["png"]),
            "m4a" => (ExportContainer::M4aAudio, &["m4a"]),
            other => {
                return Err(bad_arg(
                    "format",
                    format!("unsupported format '{other}' (expected mp4, webm, gif, png_sequence, m4a)"),
                ))
            }
        };

        let raw_out = req_str(args, "output_path")?;
        let overwrite = opt_bool(args, "overwrite").unwrap_or(false);
        let out_path = self
            .policy
            .validate_write_path(raw_out, exts, overwrite, None)?;

        let width = opt_u64(args, "width")
            .unwrap_or(u64::from(scene.export_width))
            .clamp(16, 3840) as u32;
        let height = opt_u64(args, "height")
            .unwrap_or(u64::from(scene.export_height))
            .clamp(16, 2160) as u32;
        let fps = opt_f64(args, "fps").unwrap_or_else(|| scene.fps()).clamp(1.0, 120.0);
        let crf = opt_u64(args, "crf").unwrap_or(23).clamp(12, 50) as u32;
        let bitrate_kbps = opt_u64(args, "bitrate_kbps").unwrap_or(192).clamp(64, 512) as u32;

        let preflight = preflight_ffmpeg(format).map_err(|e| {
            eprintln!("[mosyn-mcp] FFmpeg preflight failed for {fmt_str}: {e}");
            e
        })?;
        eprintln!(
            "[mosyn-mcp] FFmpeg preflight OK: {} (rawvideo={}, encoder={})",
            preflight.executable, preflight.supports_rawvideo, preflight.encoder_name
        );

        let project_dir = self
            .active_bundle_path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf);
        let audio_clips = collect_scene_audio_clips(&scene, project_dir.as_deref());
        let audio_path = audio_clips.first().map(|c| c.path.clone());
        let effects = self
            .effect_registry
            .iter()
            .map(|l| ExportEffectAsset {
                schema: l.schema.clone(),
                wgsl_source: l.wgsl_source.clone(),
            })
            .collect();
        let fonts = collect_font_bytes_for_scene(&scene, &self.font_manager);

        let settings = ExportSettings {
            format,
            output_path: out_path.clone(),
            width,
            height,
            fps,
            crf,
            bitrate_kbps,
            audio_path,
            audio_clips,
            project_dir,
            duration_ms: scene.total_time_ms,
            effects,
            fonts,
        };

        let handle = start_export(scene, settings);
        let mut last_error = None;
        let mut total_frames = 0_u32;
        while let Ok(prog) = handle.rx.recv() {
            total_frames = prog.total_frames;
            if let Some(err) = prog.error {
                last_error = Some(err);
            }
            if prog.done {
                break;
            }
        }
        handle.join();

        if let Some(err) = last_error {
            return Err(McpError::InvalidArg {
                field: "export".to_string(),
                reason: err,
            });
        }

        Ok(json!({
            "output_path": out_path.display().to_string(),
            "format": fmt_str,
            "width": width,
            "height": height,
            "fps": fps,
            "total_frames": total_frames
        }))
    }
}

// ============================================================================
// Asset discovery & PNG helper
// ============================================================================

fn discover_asset_subdir(subdir: &str) -> Option<PathBuf> {
    if let Ok(env_root) = std::env::var("MOSYN_ASSETS_DIR") {
        let p = PathBuf::from(env_root).join(subdir);
        if p.is_dir() {
            return Some(p);
        }
    }
    let mut candidates = vec![
        PathBuf::from("assets").join(subdir),
        PathBuf::from("..").join("..").join("assets").join(subdir),
    ];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("assets").join(subdir));
            candidates.push(dir.join("..").join("..").join("assets").join(subdir));
        }
    }
    candidates.into_iter().find(|p| p.is_dir())
}

fn discover_effect_registry() -> EffectRegistry {
    if let Some(dir) = discover_asset_subdir("effects") {
        if let Ok(reg) = EffectRegistry::load_from_dir(&dir) {
            return reg;
        }
    }
    EffectRegistry::default()
}

fn discover_font_manager() -> FontManager {
    let user_fonts_dir = AppPaths::resolve()
        .map(|p| p.fonts_dir)
        .unwrap_or_else(|_| std::env::temp_dir().join("mosyn_mcp_fonts"));
    let mut mgr = FontManager::load(&user_fonts_dir);
    if let Some(builtin_dir) = discover_asset_subdir("fonts") {
        let _ = mgr.load_builtin_from_dir(&builtin_dir);
    }
    mgr
}

fn collect_font_bytes_for_scene(scene: &Scene, mgr: &FontManager) -> Vec<(String, Vec<u8>)> {
    let mut fonts = Vec::new();
    let mut seen = HashSet::new();
    let mut default_bytes = None;
    collect_font_bytes_recursive(scene, mgr, &mut seen, &mut default_bytes, &mut fonts);
    if default_bytes.is_none() {
        if let Some(entry) = mgr.find_font("Inter", "Regular") {
            default_bytes = mgr.read_font_bytes(entry).ok();
        }
    }
    if let Some(db) = default_bytes {
        fonts.push(("__default__".to_string(), db));
    }
    fonts
}

fn collect_font_bytes_recursive(
    scene: &Scene,
    mgr: &FontManager,
    seen: &mut HashSet<String>,
    default_bytes: &mut Option<Vec<u8>>,
    fonts: &mut Vec<(String, Vec<u8>)>,
) {
    for el in &scene.elements {
        if let Some(nested) = el.nested_scene.as_deref() {
            collect_font_bytes_recursive(nested, mgr, seen, default_bytes, fonts);
        }
        if let Some(txt) = &el.text {
            let fk = format!(
                "{}::{}",
                txt.font_family.to_lowercase(),
                txt.font_style.to_lowercase()
            );
            if seen.insert(fk.clone()) {
                if let Some(entry) = mgr.find_font(&txt.font_family, &txt.font_style) {
                    if let Ok(bytes) = mgr.read_font_bytes(entry) {
                        if default_bytes.is_none() {
                            *default_bytes = Some(bytes.clone());
                        }
                        fonts.push((fk, bytes));
                    }
                }
            }
        }
    }
}

fn sync_scene_fonts(scene: &Scene, mgr: &FontManager, renderer: &mut OffscreenRenderer) {
    for (key, bytes) in collect_font_bytes_for_scene(scene, mgr) {
        if !renderer.has_font(&key) {
            renderer.register_font_bytes(key, bytes);
        }
    }
}

fn write_png_rgba8(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), McpError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let file = File::create(path)?;
    let w = BufWriter::new(file);
    let mut encoder = png::Encoder::new(w, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|e| McpError::InvalidArg {
            field: "png".to_string(),
            reason: e.to_string(),
        })?;
    writer
        .write_image_data(rgba)
        .map_err(|e| McpError::InvalidArg {
            field: "png".to_string(),
            reason: e.to_string(),
        })?;
    Ok(())
}

// ============================================================================
// JSON helpers & parsers
// ============================================================================

fn jsonrpc_ok(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn jsonrpc_error(id: Value, code: i32, message: String) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn bad_arg(field: &str, reason: impl Into<String>) -> McpError {
    McpError::InvalidArg {
        field: field.to_string(),
        reason: reason.into(),
    }
}

fn req_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, McpError> {
    args.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| bad_arg(key, "missing required string"))
}

fn opt_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

fn opt_bool(args: &Value, key: &str) -> Option<bool> {
    args.get(key).and_then(Value::as_bool)
}

fn opt_u64(args: &Value, key: &str) -> Option<u64> {
    args.get(key).and_then(Value::as_u64)
}

fn req_u64(args: &Value, key: &str) -> Result<u64, McpError> {
    opt_u64(args, key).ok_or_else(|| bad_arg(key, "missing required non-negative integer"))
}

fn opt_i64(args: &Value, key: &str) -> Option<i64> {
    args.get(key).and_then(Value::as_i64)
}

fn opt_f64(args: &Value, key: &str) -> Option<f64> {
    args.get(key).and_then(Value::as_f64)
}

fn req_f64(args: &Value, key: &str) -> Result<f64, McpError> {
    opt_f64(args, key).ok_or_else(|| bad_arg(key, "missing required number"))
}

fn req_u64_array(args: &Value, key: &str) -> Result<Vec<ElementId>, McpError> {
    let arr = args
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| bad_arg(key, "missing required integer array"))?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let id = item
            .as_u64()
            .ok_or_else(|| bad_arg(key, "all entries must be non-negative integers"))?;
        out.push(id);
    }
    if out.is_empty() {
        return Err(bad_arg(key, "array must not be empty"));
    }
    Ok(out)
}

fn finite_f32(v: f64, field: &str) -> Result<f32, McpError> {
    let f = v as f32;
    if !v.is_finite() || !f.is_finite() {
        return Err(bad_arg(field, "must be a finite number"));
    }
    Ok(f)
}

fn parse_f32_val(v: &Value, field: &str) -> Result<f32, McpError> {
    let n = v
        .as_f64()
        .ok_or_else(|| bad_arg(field, "expected number"))?;
    finite_f32(n, field)
}

fn parse_vec2(v: &Value, field: &str) -> Result<Vec2, McpError> {
    let arr = v
        .as_array()
        .ok_or_else(|| bad_arg(field, "expected [x, y] array"))?;
    if arr.len() < 2 {
        return Err(bad_arg(field, "expected at least 2 numbers"));
    }
    Ok(Vec2::new(
        parse_f32_val(&arr[0], field)?,
        parse_f32_val(&arr[1], field)?,
    ))
}

fn parse_vec3(v: &Value, field: &str) -> Result<Vec3, McpError> {
    let arr = v
        .as_array()
        .ok_or_else(|| bad_arg(field, "expected [x, y] or [x, y, z] array"))?;
    if arr.len() < 2 {
        return Err(bad_arg(field, "expected 2 or 3 numbers"));
    }
    let z = if arr.len() >= 3 {
        parse_f32_val(&arr[2], field)?
    } else {
        0.0
    };
    Ok(Vec3::new(
        parse_f32_val(&arr[0], field)?,
        parse_f32_val(&arr[1], field)?,
        z,
    ))
}

fn parse_vec4(v: &Value, field: &str) -> Result<Vec4, McpError> {
    let arr = v
        .as_array()
        .ok_or_else(|| bad_arg(field, "expected [x, y, z, w] array"))?;
    if arr.len() < 4 {
        return Err(bad_arg(field, "expected 4 numbers"));
    }
    Ok(Vec4::new(
        parse_f32_val(&arr[0], field)?,
        parse_f32_val(&arr[1], field)?,
        parse_f32_val(&arr[2], field)?,
        parse_f32_val(&arr[3], field)?,
    ))
}

fn parse_color(s: &str) -> Result<Color, McpError> {
    let trimmed = s.trim();
    if trimmed.starts_with('#') {
        return Ok(Color::from_hex(trimmed)?);
    }
    if let Some(inner) = trimmed
        .strip_prefix("rgba(")
        .and_then(|r| r.strip_suffix(')'))
    {
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() == 4 {
            let p = |idx: usize| -> Result<f32, McpError> {
                let n = parts[idx]
                    .trim()
                    .parse::<f32>()
                    .map_err(|_| bad_arg("color", format!("invalid component in '{trimmed}'")))?;
                if !n.is_finite() {
                    return Err(bad_arg("color", "non-finite color component"));
                }
                Ok(n)
            };
            return Ok(Color::rgba(p(0)?, p(1)?, p(2)?, p(3)?));
        }
    }
    Err(bad_arg(
        "color",
        format!("invalid color '{trimmed}' (use #RRGGBB, #RRGGBBAA, or rgba(r,g,b,a))"),
    ))
}

fn parse_color_val(v: &Value) -> Result<Color, McpError> {
    if let Some(s) = v.as_str() {
        return parse_color(s);
    }
    let vec = parse_vec4(v, "color")?;
    Ok(Color::rgba(vec.x, vec.y, vec.z, vec.w))
}

fn parse_enum<T: DeserializeOwned>(raw: &str, field: &str) -> Result<T, McpError> {
    serde_json::from_value(Value::String(raw.to_string()))
        .map_err(|_| bad_arg(field, format!("invalid enum value '{raw}'")))
}

fn parse_easing_opt(v: Option<&Value>) -> Result<Easing, McpError> {
    let Some(val) = v else {
        return Ok(Easing::Linear);
    };
    if let Some(name) = val.as_str() {
        return match name {
            "linear" => Ok(Easing::Linear),
            "ease_in" => Ok(Easing::EASE_IN),
            "ease_out" => Ok(Easing::EASE_OUT),
            "ease_in_out" => Ok(Easing::EASE_IN_OUT),
            other => Err(bad_arg("easing", format!("unknown easing preset '{other}'"))),
        };
    }
    serde_json::from_value(val.clone())
        .map_err(|e| bad_arg("easing", format!("invalid easing object: {e}")))
}

fn remove_kf<T>(
    keyable: &mut Keyable<T>,
    index_opt: Option<usize>,
    time_opt: Option<f64>,
) -> Result<bool, McpError> {
    if let Some(idx) = index_opt {
        keyable.remove_keyframe_at(idx)?;
        return Ok(true);
    }
    if let Some(t) = time_opt {
        if !t.is_finite() {
            return Err(bad_arg("time_ms", "must be finite"));
        }
        if let Some((idx, _)) = keyable
            .keyframes
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| (a.time_ms - t).abs().total_cmp(&(b.time_ms - t).abs()))
        {
            keyable.remove_keyframe_at(idx)?;
            return Ok(true);
        }
        return Ok(false);
    }
    Err(bad_arg("index", "provide either 'index' or 'time_ms'"))
}

fn apply_effect_param_value(
    slot: &mut EffectParamValue,
    val: &Value,
    field: &str,
) -> Result<(), McpError> {
    match slot {
        EffectParamValue::Float(k) => k.value = parse_f32_val(val, field)?,
        EffectParamValue::Int(i) => {
            *i = val
                .as_i64()
                .ok_or_else(|| bad_arg(field, "expected integer"))? as i32;
        }
        EffectParamValue::Bool(b) => {
            *b = val
                .as_bool()
                .ok_or_else(|| bad_arg(field, "expected boolean"))?;
        }
        EffectParamValue::Color(k) => k.value = parse_color_val(val)?,
        EffectParamValue::Vec2(k) => k.value = parse_vec2(val, field)?,
        EffectParamValue::Vec3(k) => k.value = parse_vec3(val, field)?,
        EffectParamValue::Vec4(k) => k.value = parse_vec4(val, field)?,
        EffectParamValue::Quat(k) => {
            let v = parse_vec4(val, field)?;
            k.value = Quat::new(v.x, v.y, v.z, v.w);
        }
        EffectParamValue::Texture(opt) => {
            *opt = if val.is_null() {
                None
            } else {
                Some(
                    val.as_str()
                        .ok_or_else(|| bad_arg(field, "expected string or null"))?
                        .to_string(),
                )
            };
        }
        EffectParamValue::Text(s) => {
            *s = val
                .as_str()
                .ok_or_else(|| bad_arg(field, "expected string"))?
                .to_string();
        }
    }
    Ok(())
}

fn scene_info_json(scene: &Scene) -> Value {
    json!({
        "id": scene.id.to_string(),
        "title": scene.title,
        "width": scene.width,
        "height": scene.height,
        "export_width": scene.export_width,
        "export_height": scene.export_height,
        "fps": scene.fps(),
        "duration_ms": scene.total_time_ms,
        "auto_duration": scene.auto_duration,
        "background": scene.background.to_hex(),
        "layer_count": scene.elements.len(),
        "bookmarks": scene.bookmarks.values().map(|b| json!({
            "time_ms": b.time_ms,
            "label": b.label
        })).collect::<Vec<_>>()
    })
}

fn layer_summary_json(index: usize, el: &SceneElement, include_nested: bool) -> Value {
    let mut obj = json!({
        "index": index,
        "id": el.id,
        "label": el.label,
        "type": el.element_type,
        "tag": el.tag,
        "hidden": el.hidden,
        "parent": el.parent,
        "start_ms": el.start_time_ms,
        "end_ms": el.end_time_ms,
        "blending_mode": el.blending_mode,
        "clipping_mask": el.clipping_mask,
        "fill_type": el.fill_type,
        "group_mode": el.group_mode,
        "effect_count": el.effects.len(),
        "effects": el.effects.iter().map(|e| json!({
            "instance_id": e.instance_id,
            "effect_id": e.effect_id,
            "enabled": e.enabled
        })).collect::<Vec<_>>()
    });
    if include_nested {
        if let Some(ns) = &el.nested_scene {
            let children: Vec<Value> = ns
                .elements
                .iter()
                .enumerate()
                .map(|(i, c)| layer_summary_json(i, c, true))
                .collect();
            if let Some(map) = obj.as_object_mut() {
                map.insert("children".to_string(), Value::Array(children));
            }
        }
    }
    obj
}

fn read_auto_save_env() -> bool {
    match std::env::var("MOSYN_AUTO_SAVE") {
        Ok(v) => !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "false" | "no" | "off"),
        Err(_) => true,
    }
}

fn now_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
