//! Stateful MCP server wrapping `dm-core`, `dm-storage`, `dm-render`, and `dm-media`.

use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use dm_core::{
    AddElementCommand, BatchAddCommand, BatchRemoveCommand, BatchReplaceCommand, BlendingMode,
    CameraProperties, CameraType, Color, Command, CoreError, Easing, EffectCategory,
    EffectParamValue, EffectRef, ElementId, ElementTag, FillType, GroupElementsCommand, GroupMode,
    Keyable, Keyframe, LiveShapeKind, LiveShapeRef, MediaInfo, ParamControl, Quat,
    ReorderElementCommand, Scene, SceneElement, SceneElementType, SliderType, StyledText,
    StyledTextAlign, TextBoxMode, TextCaseTransform, TextVerticalAlign, TypewriterUnit, UndoStack,
    UngroupElementCommand, Vec2, Vec3, Vec4,
};
use dm_media::{
    collect_scene_audio_clips, preflight_ffmpeg, probe_media, start_export, ExportContainer,
    ExportEffectAsset, ExportSettings, SceneMediaLoader,
};
use dm_render::{measure_text_metrics, OffscreenRenderer};
use dm_storage::{
    collect_assets_into_dir, collect_bundled_fonts, default_projects_dir, export_scene_to_xml,
    import_scene_from_xml, list_effect_presets, load_bundle, load_effect_preset, load_xml_template,
    restore_bundled_fonts, save_bundle, save_xml_template, AppConfig, AppPaths, EffectRegistry,
    FontManager, BUNDLED_FONTS_PREFIX,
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
    default_projects_dir_override: Option<PathBuf>,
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
            default_projects_dir_override: None,
        }
    }

    pub fn set_default_projects_dir(&mut self, dir: PathBuf) {
        self.default_projects_dir_override = Some(dir);
    }

    fn resolved_default_projects_dir(&self) -> Result<PathBuf, McpError> {
        let dir = if let Some(ref custom) = self.default_projects_dir_override {
            custom.clone()
        } else {
            load_shared_default_projects_dir()
        };
        std::fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    fn resolve_project_write_path(
        &self,
        raw_path: Option<&str>,
        fallback_title: &str,
        overwrite: bool,
        same_as_active: Option<&Path>,
    ) -> Result<Option<PathBuf>, McpError> {
        match raw_path {
            Some(raw) => {
                let candidate = Path::new(raw);
                if self.policy.allowed_root().is_none() && !candidate.is_absolute() {
                    let default_dir = self.resolved_default_projects_dir()?;
                    let rel_policy = PathPolicy::confined_to(&default_dir)?;
                    let target = rel_policy.validate_write_path(
                        raw,
                        &["dmproj"],
                        overwrite,
                        same_as_active,
                    )?;
                    Ok(Some(target))
                } else {
                    let target = self.policy.validate_write_path(
                        raw,
                        &["dmproj"],
                        overwrite,
                        same_as_active,
                    )?;
                    Ok(Some(target))
                }
            }
            None => {
                if self.policy.allowed_root().is_none() {
                    let default_dir = self.resolved_default_projects_dir()?;
                    let target = unique_project_bundle_path(&default_dir, fallback_title);
                    Ok(Some(target))
                } else {
                    Ok(None)
                }
            }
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
                | "set_camera"
                | "set_keyframe"
                | "keyframe_effect_param"
                | "batch_keyframes"
                | "remove_keyframe"
                | "set_text"
                | "set_fill_or_blend"
                | "add_effect"
                | "update_effect_param"
                | "remove_effect"
                | "split_layer"
                | "apply_effect_preset"
                | "undo"
                | "redo"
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
            "set_camera" => self.tool_set_camera(args),
            "set_keyframe" => self.tool_set_keyframe(args),
            "keyframe_effect_param" => self.tool_keyframe_effect_param(args),
            "batch_keyframes" => self.tool_batch_keyframes(args),
            "get_keyframes" => self.tool_get_keyframes(args),
            "remove_keyframe" => self.tool_remove_keyframe(args),
            "measure_text" => self.tool_measure_text(args),
            "set_text" => self.tool_set_text(args),
            "set_fill_or_blend" => self.tool_set_fill_or_blend(args),
            "list_fonts" => self.tool_list_fonts(args),
            // Effects
            "list_effects" => self.tool_list_effects(args),
            "add_effect" => self.tool_add_effect(args),
            "update_effect_param" => self.tool_update_effect_param(args),
            "remove_effect" => self.tool_remove_effect(args),
            // History & Portable Assets
            "undo" => self.tool_undo(args),
            "redo" => self.tool_redo(args),
            "collect_project_assets" => self.tool_collect_project_assets(args),
            // Render & Export & Stage 2 tools
            "render_preview_frame" => self.tool_render_preview_frame(args),
            "export_frame_png" => self.tool_export_frame_png(args),
            "split_layer" => self.tool_split_layer(args),
            "list_presets" => self.tool_list_presets(args),
            "apply_effect_preset" => self.tool_apply_effect_preset(args),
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
        let saved_path = self.resolve_project_write_path(
            opt_str(args, "save_path"),
            title,
            overwrite,
            None,
        )?;
        if let Some(ref target) = saved_path {
            save_bundle(target, &scene, &BTreeMap::new())?;
        }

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
        let path = if self.policy.allowed_root().is_none() && !Path::new(raw_path).is_absolute() {
            let default_dir = self.resolved_default_projects_dir()?;
            let rel_policy = PathPolicy::confined_to(&default_dir)?;
            let in_default = rel_policy.validate_path(raw_path, &["dmproj"])?;
            if in_default.exists() {
                in_default
            } else {
                self.policy.validate_path(raw_path, &["dmproj"])?
            }
        } else {
            self.policy.validate_path(raw_path, &["dmproj"])?
        };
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
        let fallback_title = self
            .scene
            .as_ref()
            .map(|s| s.title.clone())
            .ok_or(McpError::NoProjectLoaded)?;
        let target = if let Some(raw_path) = opt_str(args, "path") {
            self.resolve_project_write_path(
                Some(raw_path),
                &fallback_title,
                overwrite,
                self.active_bundle_path.as_deref(),
            )?
            .ok_or_else(|| bad_arg("path", "failed to resolve output path"))?
        } else if let Some(active) = &self.active_bundle_path {
            active.clone()
        } else if let Some(auto_target) =
            self.resolve_project_write_path(None, &fallback_title, overwrite, None)?
        {
            auto_target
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
            obj.insert("can_undo".to_string(), Value::Bool(self.undo.can_undo()));
            obj.insert("can_redo".to_string(), Value::Bool(self.undo.can_redo()));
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

        let (root_id, before_root) = snapshot_root_of(scene, layer_id)?;
        let mut after_root = before_root.clone();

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
            if root_id == layer_id {
                if let Some(p) = new_parent {
                    if scene.element(p).is_none() {
                        return Err(McpError::LayerNotFound(p));
                    }
                    if scene.would_create_cycle(layer_id, p) {
                        return Err(McpError::Core(dm_core::CoreError::ParentCycle {
                            child: layer_id,
                            parent: p,
                        }));
                    }
                }
                after_root.parent = new_parent;
            } else if let Some(sub) = after_root.nested_scene.as_deref_mut() {
                sub.set_parent(layer_id, new_parent)?;
            } else {
                return Err(McpError::LayerNotFound(layer_id));
            }
        }

        let el = find_in_root_mut(&mut after_root, layer_id)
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
            let min_end = if scene.auto_duration {
                el.start_time_ms + 100
            } else {
                el.start_time_ms + 1
            };
            el.end_time_ms = en.clamp(i64::from(min_end), 86_400_000) as i32;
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
        self.undo.execute(
            scene,
            Box::new(BatchReplaceCommand::new(
                "Update Layer",
                vec![(before_root, after_root)],
            )),
        )?;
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

    fn tool_set_camera(&mut self, args: &Value) -> Result<Value, McpError> {
        let layer_id = req_u64(args, "layer_id")?;
        let scene = self.scene.as_mut().ok_or(McpError::NoProjectLoaded)?;
        let (_, before_root) = snapshot_root_of(scene, layer_id)?;
        let mut after_root = before_root.clone();
        let el = find_in_root_mut(&mut after_root, layer_id)
            .ok_or(McpError::LayerNotFound(layer_id))?;

        if el.element_type != SceneElementType::Camera {
            return Err(bad_arg(
                "layer_id",
                format!(
                    "layer {layer_id} is {:?}, expected a camera layer",
                    el.element_type
                ),
            ));
        }

        let cam = el
            .camera_properties
            .get_or_insert_with(CameraProperties::default);

        if let Some(ct_str) = opt_str(args, "camera_type") {
            cam.camera_type = parse_enum::<CameraType>(ct_str, "camera_type")?;
        }
        if let Some(fov) = opt_f64(args, "fov") {
            let f = finite_f32(fov, "fov")?;
            if !(10.0..=140.0).contains(&f) {
                return Err(bad_arg("fov", "must be within [10.0, 140.0] degrees"));
            }
            cam.fov.value = f;
        }
        if let Some(b) = opt_bool(args, "focus_blur_enabled") {
            cam.focus_blur_enabled = b;
        }
        if let Some(v) = opt_f64(args, "focus_blur_strength") {
            let f = finite_f32(v, "focus_blur_strength")?;
            if f < 0.0 {
                return Err(bad_arg("focus_blur_strength", "must be >= 0.0"));
            }
            cam.focus_blur_strength.value = f;
        }
        if let Some(v) = opt_f64(args, "focus_depth_of_field") {
            let f = finite_f32(v, "focus_depth_of_field")?;
            if f < 1.0 {
                return Err(bad_arg("focus_depth_of_field", "must be >= 1.0"));
            }
            cam.focus_depth_of_field.value = f;
        }
        if let Some(v) = opt_f64(args, "focus_distance") {
            let f = finite_f32(v, "focus_distance")?;
            if f < 0.0 {
                return Err(bad_arg("focus_distance", "must be >= 0.0"));
            }
            cam.focus_distance.value = f;
        }
        if let Some(b) = opt_bool(args, "fog_enabled") {
            cam.fog_enabled = b;
        }
        if let Some(c_str) = opt_str(args, "fog_color") {
            cam.fog_color.value = parse_color(c_str)?;
        }
        let fog_range_touched = args.get("fog_near_z").is_some() || args.get("fog_far_z").is_some();
        if let Some(v) = opt_f64(args, "fog_near_z") {
            cam.fog_near_z.value = finite_f32(v, "fog_near_z")?;
        }
        if let Some(v) = opt_f64(args, "fog_far_z") {
            cam.fog_far_z.value = finite_f32(v, "fog_far_z")?;
        }
        if fog_range_touched && cam.fog_far_z.value <= cam.fog_near_z.value {
            return Err(bad_arg(
                "fog_far_z",
                format!(
                    "must be greater than fog_near_z ({})",
                    cam.fog_near_z.value
                ),
            ));
        }

        let resp = json!({
            "layer_id": layer_id,
            "camera_properties": {
                "camera_type": cam.camera_type,
                "fov": cam.fov.value,
                "focus_blur_enabled": cam.focus_blur_enabled,
                "focus_blur_strength": cam.focus_blur_strength.value,
                "focus_depth_of_field": cam.focus_depth_of_field.value,
                "focus_distance": cam.focus_distance.value,
                "fog_enabled": cam.fog_enabled,
                "fog_color": cam.fog_color.value.to_hex(),
                "fog_near_z": cam.fog_near_z.value,
                "fog_far_z": cam.fog_far_z.value
            }
        });

        self.undo.execute(
            scene,
            Box::new(BatchReplaceCommand::new(
                "Set Camera",
                vec![(before_root, after_root)],
            )),
        )?;
        Ok(resp)
    }

    fn tool_set_transform(&mut self, args: &Value) -> Result<Value, McpError> {
        let layer_id = req_u64(args, "layer_id")?;
        let scene = self.scene.as_mut().ok_or(McpError::NoProjectLoaded)?;
        let (_, before_root) = snapshot_root_of(scene, layer_id)?;
        let mut after_root = before_root.clone();
        let el = find_in_root_mut(&mut after_root, layer_id)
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
        let evaluated = el.transform.evaluate(0.0);
        self.undo.execute(
            scene,
            Box::new(BatchReplaceCommand::new(
                "Set Transform",
                vec![(before_root, after_root)],
            )),
        )?;
        Ok(json!({
            "layer_id": layer_id,
            "transform": evaluated
        }))
    }

    fn tool_set_keyframe(&mut self, args: &Value) -> Result<Value, McpError> {
        let layer_id = req_u64(args, "layer_id")?;
        let target = parse_keyframe_target(args)?;
        let time_space = parse_time_space_opt(args.get("time_space"))?;
        let time_ms = req_f64(args, "time_ms")?;
        if !time_ms.is_finite() {
            return Err(bad_arg("time_ms", "must be finite"));
        }
        let val = args
            .get("value")
            .ok_or_else(|| bad_arg("value", "missing required field"))?;
        let easing = parse_easing_opt(args.get("easing"))?;

        self.apply_single_keyframe(layer_id, &target, time_ms, time_space, val, easing)
    }

    fn tool_keyframe_effect_param(&mut self, args: &Value) -> Result<Value, McpError> {
        let layer_id = req_u64(args, "layer_id")?;
        let instance_id = req_u64(args, "instance_id")?;
        let param = req_str(args, "param")?.to_string();
        if param.trim().is_empty() {
            return Err(bad_arg("param", "must be a non-empty parameter name"));
        }
        let target = KeyframeTarget::EffectParam { instance_id, param };
        let time_space = parse_time_space_opt(args.get("time_space"))?;
        let time_ms = req_f64(args, "time_ms")?;
        if !time_ms.is_finite() {
            return Err(bad_arg("time_ms", "must be finite"));
        }
        let val = args
            .get("value")
            .ok_or_else(|| bad_arg("value", "missing required field"))?;
        let easing = parse_easing_opt(args.get("easing"))?;

        self.apply_single_keyframe(layer_id, &target, time_ms, time_space, val, easing)
    }

    fn apply_single_keyframe(
        &mut self,
        layer_id: ElementId,
        target: &KeyframeTarget,
        time_ms: f64,
        time_space: TimeSpace,
        val: &Value,
        easing: Easing,
    ) -> Result<Value, McpError> {
        let scene = self.scene.as_mut().ok_or(McpError::NoProjectLoaded)?;
        let global_start = scene
            .element_global_start_ms(layer_id)
            .ok_or(McpError::LayerNotFound(layer_id))?;
        let el_ref = scene
            .element_deep(layer_id)
            .ok_or(McpError::LayerNotFound(layer_id))?;
        let local_t = resolve_local_time(el_ref, global_start, time_ms, time_space, false)?;
        let parsed_val = validate_keyframe_value(el_ref, target, val, true)?;

        let (_, before_root) = snapshot_root_of(scene, layer_id)?;
        let mut after_root = before_root.clone();
        let el_mut = find_in_root_mut(&mut after_root, layer_id)
            .ok_or(McpError::LayerNotFound(layer_id))?;
        apply_validated_keyframe(el_mut, target, local_t, easing, &parsed_val)?;

        self.undo.execute(
            scene,
            Box::new(BatchReplaceCommand::new(
                "Set Keyframe",
                vec![(before_root, after_root)],
            )),
        )?;

        let mut resp = json!({
            "layer_id": layer_id,
            "time_ms": local_t,
            "project_ms": local_t + f64::from(global_start),
            "time_space": time_space.as_str()
        });
        if let Some(map) = resp.as_object_mut() {
            match target {
                KeyframeTarget::Property(p) => {
                    map.insert("property".to_string(), json!(p));
                }
                KeyframeTarget::EffectParam { instance_id, param } => {
                    map.insert("property".to_string(), json!(format!("effect:{instance_id}:{param}")));
                    map.insert("instance_id".to_string(), json!(instance_id));
                    map.insert("param".to_string(), json!(param));
                }
                KeyframeTarget::EffectInstanceOnly(_) => {}
            }
        }
        Ok(resp)
    }

    fn tool_batch_keyframes(&mut self, args: &Value) -> Result<Value, McpError> {
        let time_space_raw = req_str(args, "time_space")?;
        let time_space = parse_time_space_str(time_space_raw)?;
        let entries = args
            .get("keyframes")
            .and_then(Value::as_array)
            .ok_or_else(|| bad_arg("keyframes", "missing required array"))?;
        if entries.is_empty() {
            return Err(bad_arg("keyframes", "array must not be empty"));
        }

        let scene = self.scene.as_mut().ok_or(McpError::NoProjectLoaded)?;

        // Phase 1: atomic validation of every entry before touching scene state.
        let mut validated_entries = Vec::with_capacity(entries.len());
        let mut touched_roots: Vec<ElementId> = Vec::new();

        for (idx, entry) in entries.iter().enumerate() {
            let err_field = format!("keyframes[{idx}]");
            let obj = entry
                .as_object()
                .ok_or_else(|| bad_arg(&err_field, "expected object"))?;
            let _ = obj;

            let layer_id = entry
                .get("layer_id")
                .and_then(Value::as_u64)
                .ok_or_else(|| bad_arg(&err_field, "missing required non-negative integer 'layer_id'"))?;
            let target = parse_keyframe_target(entry)
                .map_err(|e| bad_arg(&err_field, e.to_string()))?;
            let raw_t = entry
                .get("time_ms")
                .and_then(Value::as_f64)
                .ok_or_else(|| bad_arg(&err_field, "missing required finite number 'time_ms'"))?;
            let val = entry
                .get("value")
                .ok_or_else(|| bad_arg(&err_field, "missing required field 'value'"))?;
            let easing = parse_easing_opt(entry.get("easing"))
                .map_err(|e| bad_arg(&err_field, e.to_string()))?;

            let el_ref = scene
                .element_deep(layer_id)
                .ok_or_else(|| bad_arg(&err_field, format!("layer not found: {layer_id}")))?;
            let global_start = scene
                .element_global_start_ms(layer_id)
                .ok_or_else(|| bad_arg(&err_field, format!("layer not found: {layer_id}")))?;
            let root_id = scene
                .root_element_id_of(layer_id)
                .ok_or_else(|| bad_arg(&err_field, format!("layer not found: {layer_id}")))?;
            let local_t = resolve_local_time(el_ref, global_start, raw_t, time_space, true)
                .map_err(|e| bad_arg(&err_field, e.to_string()))?;
            let parsed_val = validate_keyframe_value(el_ref, &target, val, false)
                .map_err(|e| bad_arg(&err_field, e.to_string()))?;

            if !touched_roots.contains(&root_id) {
                touched_roots.push(root_id);
            }
            validated_entries.push((root_id, layer_id, target, local_t, easing, parsed_val));
        }

        // Phase 2: clone before/after snapshots for every touched root and apply atomically.
        let mut root_snapshots: BTreeMap<ElementId, (SceneElement, SceneElement)> = BTreeMap::new();
        for root_id in &touched_roots {
            let orig = scene
                .element(*root_id)
                .ok_or(McpError::LayerNotFound(*root_id))?
                .clone();
            root_snapshots.insert(*root_id, (orig.clone(), orig));
        }

        let mut layers_touched: Vec<ElementId> = Vec::new();
        for (root_id, layer_id, target, local_t, easing, parsed_val) in validated_entries {
            if !layers_touched.contains(&layer_id) {
                layers_touched.push(layer_id);
            }
            let Some((_, after_root)) = root_snapshots.get_mut(&root_id) else {
                return Err(McpError::LayerNotFound(root_id));
            };
            let el_mut = find_in_root_mut(after_root, layer_id)
                .ok_or(McpError::LayerNotFound(layer_id))?;
            apply_validated_keyframe(el_mut, &target, local_t, easing, &parsed_val)?;
        }

        let applied_count = entries.len();
        let edits: Vec<(SceneElement, SceneElement)> = root_snapshots.into_values().collect();
        self.undo
            .execute(scene, Box::new(BatchReplaceCommand::new("Batch Keyframes", edits)))?;

        Ok(json!({
            "time_space": time_space.as_str(),
            "applied_count": applied_count,
            "layers_touched": layers_touched,
            "can_undo": self.undo.can_undo(),
            "can_redo": self.undo.can_redo()
        }))
    }

    fn tool_get_keyframes(&self, args: &Value) -> Result<Value, McpError> {
        let scene = self.scene.as_ref().ok_or(McpError::NoProjectLoaded)?;
        let layer_filter = opt_u64(args, "layer_id");
        let prop_filter = opt_str(args, "property");
        let inst_filter = opt_u64(args, "instance_id");
        let param_filter = opt_str(args, "param");

        let parsed_filter = if inst_filter.is_some() || param_filter.is_some() || prop_filter.is_some() {
            match (prop_filter, inst_filter, param_filter) {
                (Some(p), None, None) if p.starts_with("effect:") => {
                    Some(parse_effect_property_str(p)?)
                }
                (Some(p), None, None) => Some(KeyframeTarget::Property(p.to_string())),
                (_, Some(iid), Some(pm)) => Some(KeyframeTarget::EffectParam {
                    instance_id: iid,
                    param: pm.to_string(),
                }),
                (_, Some(iid), None) => Some(KeyframeTarget::EffectInstanceOnly(iid)),
                (_, None, Some(_)) => {
                    return Err(bad_arg("instance_id", "required when filtering by 'param'"));
                }
                (None, None, None) => None,
            }
        } else {
            None
        };

        let mut layers_out = Vec::new();
        collect_keyframes_recursive(
            scene,
            0,
            layer_filter,
            parsed_filter.as_ref(),
            &mut layers_out,
        );

        if let Some(target_id) = layer_filter {
            if layers_out.is_empty() {
                return Err(McpError::LayerNotFound(target_id));
            }
        }

        Ok(json!({
            "layer_count": layers_out.len(),
            "layers": layers_out
        }))
    }

    fn tool_remove_keyframe(&mut self, args: &Value) -> Result<Value, McpError> {
        let layer_id = req_u64(args, "layer_id")?;
        let target = parse_keyframe_target(args)?;
        let time_space = parse_time_space_opt(args.get("time_space"))?;
        let index_opt = opt_u64(args, "index").map(|i| i as usize);
        let time_opt = opt_f64(args, "time_ms");

        let scene = self.scene.as_mut().ok_or(McpError::NoProjectLoaded)?;
        let global_start = scene
            .element_global_start_ms(layer_id)
            .ok_or(McpError::LayerNotFound(layer_id))?;
        let local_time_opt = match time_opt {
            Some(t) => {
                if !t.is_finite() {
                    return Err(bad_arg("time_ms", "must be finite"));
                }
                Some(match time_space {
                    TimeSpace::LocalMs => t,
                    TimeSpace::ProjectMs => t - f64::from(global_start),
                })
            }
            None => None,
        };

        let (_, before_root) = snapshot_root_of(scene, layer_id)?;
        let mut after_root = before_root.clone();
        let el = find_in_root_mut(&mut after_root, layer_id)
            .ok_or(McpError::LayerNotFound(layer_id))?;

        let removed = match &target {
            KeyframeTarget::Property(prop) => match prop.as_str() {
                "location" => remove_kf(&mut el.transform.location, index_opt, local_time_opt)?,
                "pivot" => remove_kf(&mut el.transform.pivot, index_opt, local_time_opt)?,
                "scale" => remove_kf(&mut el.transform.scale, index_opt, local_time_opt)?,
                "orientation" => remove_kf(&mut el.transform.orientation, index_opt, local_time_opt)?,
                "size" => remove_kf(&mut el.transform.size, index_opt, local_time_opt)?,
                "rotation" => remove_kf(&mut el.transform.rotation, index_opt, local_time_opt)?,
                "opacity" => remove_kf(&mut el.transform.opacity, index_opt, local_time_opt)?,
                "skew" => remove_kf(&mut el.transform.skew, index_opt, local_time_opt)?,
                "fill_color" => remove_kf(&mut el.fill_color, index_opt, local_time_opt)?,
                "text_size" | "text_color" | "text_line_height" | "text_tracking"
                | "typewriter_start" | "typewriter_end" => {
                    let txt = el
                        .text
                        .as_mut()
                        .ok_or_else(|| bad_arg("property", "layer is not a text layer"))?;
                    match prop.as_str() {
                        "text_size" => remove_kf(&mut txt.size, index_opt, local_time_opt)?,
                        "text_color" => remove_kf(&mut txt.color, index_opt, local_time_opt)?,
                        "text_line_height" => remove_kf(&mut txt.line_height, index_opt, local_time_opt)?,
                        "text_tracking" => remove_kf(&mut txt.tracking, index_opt, local_time_opt)?,
                        "typewriter_start" => remove_kf(&mut txt.typewriter_start, index_opt, local_time_opt)?,
                        "typewriter_end" => remove_kf(&mut txt.typewriter_end, index_opt, local_time_opt)?,
                        _ => false,
                    }
                }
                other => return Err(bad_arg("property", format!("unknown property '{other}'"))),
            },
            KeyframeTarget::EffectParam { instance_id, param } => {
                let fx = el
                    .effects
                    .iter_mut()
                    .find(|e| e.instance_id == *instance_id)
                    .ok_or(McpError::EffectInstanceNotFound(*instance_id, layer_id))?;
                let slot = fx.params.get_mut(param).ok_or_else(|| {
                    bad_arg(
                        "param",
                        format!("param '{param}' not found on effect '{}'", fx.effect_id),
                    )
                })?;
                match slot {
                    EffectParamValue::Float(k) => remove_kf(k, index_opt, local_time_opt)?,
                    EffectParamValue::Color(k) => remove_kf(k, index_opt, local_time_opt)?,
                    EffectParamValue::Vec2(k) => remove_kf(k, index_opt, local_time_opt)?,
                    EffectParamValue::Vec3(k) => remove_kf(k, index_opt, local_time_opt)?,
                    EffectParamValue::Vec4(k) => remove_kf(k, index_opt, local_time_opt)?,
                    EffectParamValue::Quat(k) => remove_kf(k, index_opt, local_time_opt)?,
                    _ => {
                        return Err(bad_arg(
                            "param",
                            format!("param '{param}' is not animatable"),
                        ))
                    }
                }
            }
            KeyframeTarget::EffectInstanceOnly(_) => {
                return Err(bad_arg("param", "missing required parameter name"));
            }
        };

        if removed {
            self.undo.execute(
                scene,
                Box::new(BatchReplaceCommand::new(
                    "Remove Keyframe",
                    vec![(before_root, after_root)],
                )),
            )?;
        }

        let mut resp = json!({ "layer_id": layer_id, "removed": removed });
        if let Some(map) = resp.as_object_mut() {
            match target {
                KeyframeTarget::Property(p) => {
                    map.insert("property".to_string(), json!(p));
                }
                KeyframeTarget::EffectParam { instance_id, param } => {
                    map.insert("property".to_string(), json!(format!("effect:{instance_id}:{param}")));
                    map.insert("instance_id".to_string(), json!(instance_id));
                    map.insert("param".to_string(), json!(param));
                }
                KeyframeTarget::EffectInstanceOnly(_) => {}
            }
        }
        Ok(resp)
    }

    fn tool_measure_text(&self, args: &Value) -> Result<Value, McpError> {
        let local_t = opt_f64(args, "time_ms").unwrap_or(0.0);
        if !local_t.is_finite() {
            return Err(bad_arg("time_ms", "must be finite"));
        }

        let mut styled = if let Some(layer_id) = opt_u64(args, "layer_id") {
            let scene = self.scene.as_ref().ok_or(McpError::NoProjectLoaded)?;
            let el = scene
                .element_deep(layer_id)
                .ok_or(McpError::LayerNotFound(layer_id))?;
            el.text
                .clone()
                .ok_or_else(|| bad_arg("layer_id", format!("layer {layer_id} is not a text layer")))?
        } else {
            let mut s = StyledText::default();
            s.content = req_str(args, "text")?.to_string();
            s
        };

        if let Some(t) = opt_str(args, "text") {
            styled.content = t.to_string();
        }
        if let Some(fam) = opt_str(args, "font_family") {
            styled.font_family = fam.to_string();
        }
        if let Some(st) = opt_str(args, "font_style") {
            styled.font_style = st.to_string();
        }
        if let Some(sz) = opt_f64(args, "size") {
            styled.size.value = finite_f32(sz, "size")?.max(1.0);
        }

        let (font_bytes, resolved_family, resolved_style, used_fallback) =
            resolve_font_bytes_for_measure(
                &styled.font_family,
                &styled.font_style,
                &self.font_manager,
                &self.assets,
            )?;

        let metrics = measure_text_metrics(&font_bytes, &styled, local_t)?;
        Ok(json!({
            "layer_id": opt_u64(args, "layer_id"),
            "text": styled.effective_text(local_t),
            "font_family": resolved_family,
            "font_style": resolved_style,
            "font_fallback": used_fallback,
            "font_size": metrics.font_size,
            "line_count": metrics.line_count,
            "has_content": metrics.has_content,
            "ascent": metrics.ascent,
            "descent": metrics.descent,
            "line_gap": metrics.line_gap,
            "line_box": {
                "x": metrics.line_box.x,
                "y": metrics.line_box.y,
                "width": metrics.line_box.width,
                "height": metrics.line_box.height
            },
            "glyph_bounds": {
                "x": metrics.glyph_bounds.x,
                "y": metrics.glyph_bounds.y,
                "width": metrics.glyph_bounds.width,
                "height": metrics.glyph_bounds.height
            },
            "baseline_offset": metrics.baseline_offset,
            "visual_center_offset": metrics.visual_center_offset,
            "line_box_center_offset": metrics.line_box_center_offset
        }))
    }

    fn tool_set_text(&mut self, args: &Value) -> Result<Value, McpError> {
        let layer_id = req_u64(args, "layer_id")?;
        let scene = self.scene.as_mut().ok_or(McpError::NoProjectLoaded)?;
        let (_, before_root) = snapshot_root_of(scene, layer_id)?;
        let mut after_root = before_root.clone();
        let el = find_in_root_mut(&mut after_root, layer_id)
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

        let resp = json!({
            "layer_id": layer_id,
            "content": txt.content,
            "font_family": txt.font_family,
            "font_style": txt.font_style,
            "size": txt.size.value
        });
        self.undo.execute(
            scene,
            Box::new(BatchReplaceCommand::new(
                "Set Text",
                vec![(before_root, after_root)],
            )),
        )?;
        Ok(resp)
    }

    fn tool_set_fill_or_blend(&mut self, args: &Value) -> Result<Value, McpError> {
        let layer_id = req_u64(args, "layer_id")?;
        let scene = self.scene.as_mut().ok_or(McpError::NoProjectLoaded)?;
        let (_, before_root) = snapshot_root_of(scene, layer_id)?;
        let mut after_root = before_root.clone();
        let el = find_in_root_mut(&mut after_root, layer_id)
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
        let resp = json!({
            "layer_id": layer_id,
            "fill_type": el.fill_type,
            "fill_color": el.fill_color.value.to_hex(),
            "blending_mode": el.blending_mode,
            "clipping_mask": el.clipping_mask
        });
        self.undo.execute(
            scene,
            Box::new(BatchReplaceCommand::new(
                "Set Fill or Blend",
                vec![(before_root, after_root)],
            )),
        )?;
        Ok(resp)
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
                        let (min_v, max_v, unit_opt) = param_control_meta(&p.control);
                        let mut obj = json!({
                            "id": p.id,
                            "name": p.id,
                            "label": p.label,
                            "data_type": p.data_type,
                            "min": min_v,
                            "max": max_v,
                            "default": effect_param_default_json(&p.default_value),
                            "animatable": p.data_type.is_keyable()
                        });
                        if let Some(unit) = unit_opt {
                            if let Some(map) = obj.as_object_mut() {
                                map.insert("unit".to_string(), json!(unit));
                            }
                        }
                        obj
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
        let (_, before_root) = snapshot_root_of(scene, layer_id)?;
        let mut after_root = before_root.clone();
        let el = find_in_root_mut(&mut after_root, layer_id)
            .ok_or(McpError::LayerNotFound(layer_id))?;
        let instance_id = el.effects.iter().map(|e| e.instance_id).max().unwrap_or(0) + 1;
        el.effects.push(EffectRef {
            instance_id,
            effect_id: loaded.schema.id,
            enabled,
            params,
        });
        self.undo.execute(
            scene,
            Box::new(BatchReplaceCommand::new(
                "Add Effect",
                vec![(before_root, after_root)],
            )),
        )?;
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
        let (_, before_root) = snapshot_root_of(scene, layer_id)?;
        let mut after_root = before_root.clone();
        let el = find_in_root_mut(&mut after_root, layer_id)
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
        let resp = json!({
            "layer_id": layer_id,
            "instance_id": instance_id,
            "effect_id": fx.effect_id,
            "enabled": fx.enabled
        });
        self.undo.execute(
            scene,
            Box::new(BatchReplaceCommand::new(
                "Update Effect Param",
                vec![(before_root, after_root)],
            )),
        )?;
        Ok(resp)
    }

    fn tool_remove_effect(&mut self, args: &Value) -> Result<Value, McpError> {
        let layer_id = req_u64(args, "layer_id")?;
        let instance_id = req_u64(args, "instance_id")?;
        let scene = self.scene.as_mut().ok_or(McpError::NoProjectLoaded)?;
        let (_, before_root) = snapshot_root_of(scene, layer_id)?;
        let mut after_root = before_root.clone();
        let el = find_in_root_mut(&mut after_root, layer_id)
            .ok_or(McpError::LayerNotFound(layer_id))?;
        let pos = el
            .effects
            .iter()
            .position(|e| e.instance_id == instance_id)
            .ok_or(McpError::EffectInstanceNotFound(instance_id, layer_id))?;
        let removed = el.effects.remove(pos);
        self.undo.execute(
            scene,
            Box::new(BatchReplaceCommand::new(
                "Remove Effect",
                vec![(before_root, after_root)],
            )),
        )?;
        Ok(json!({
            "layer_id": layer_id,
            "removed_instance_id": removed.instance_id,
            "removed_effect_id": removed.effect_id
        }))
    }

    // ------------------------------------------------------------------------
    // History & Portable Asset tools
    // ------------------------------------------------------------------------

    fn tool_undo(&mut self, args: &Value) -> Result<Value, McpError> {
        let steps = opt_u64(args, "steps").unwrap_or(1).clamp(1, 200) as usize;
        let scene = self.scene.as_mut().ok_or(McpError::NoProjectLoaded)?;
        let mut undone_steps = 0_usize;
        for _ in 0..steps {
            if self.undo.undo(scene)? {
                undone_steps += 1;
            } else {
                break;
            }
        }
        scene.recompute_duration_to_fit_layers();
        Ok(json!({
            "undone_steps": undone_steps,
            "can_undo": self.undo.can_undo(),
            "can_redo": self.undo.can_redo(),
            "dirty": self.undo.is_dirty()
        }))
    }

    fn tool_redo(&mut self, args: &Value) -> Result<Value, McpError> {
        let steps = opt_u64(args, "steps").unwrap_or(1).clamp(1, 200) as usize;
        let scene = self.scene.as_mut().ok_or(McpError::NoProjectLoaded)?;
        let mut redone_steps = 0_usize;
        for _ in 0..steps {
            if self.undo.redo(scene)? {
                redone_steps += 1;
            } else {
                break;
            }
        }
        scene.recompute_duration_to_fit_layers();
        Ok(json!({
            "redone_steps": redone_steps,
            "can_undo": self.undo.can_undo(),
            "can_redo": self.undo.can_redo(),
            "dirty": self.undo.is_dirty()
        }))
    }

    fn tool_collect_project_assets(&mut self, args: &Value) -> Result<Value, McpError> {
        let bundle_fonts = opt_bool(args, "bundle_fonts").unwrap_or(true);
        let save = opt_bool(args, "save").unwrap_or(true);

        let project_dir = if let Some(raw_dir) = opt_str(args, "project_dir") {
            self.policy.validate_path(raw_dir, &[])?
        } else if let Some(active) = &self.active_bundle_path {
            active
                .parent()
                .ok_or_else(|| bad_arg("project_dir", "active bundle has no parent directory"))?
                .to_path_buf()
        } else {
            return Err(bad_arg(
                "project_dir",
                "no active bundle path; provide 'project_dir'",
            ));
        };

        let scene = self.scene.as_mut().ok_or(McpError::NoProjectLoaded)?;
        let font_paths = if bundle_fonts {
            collect_font_file_paths_for_scene(scene, &self.font_manager)
        } else {
            Vec::new()
        };

        let report = collect_assets_into_dir(scene, &project_dir, &font_paths)?;
        let bundled_fonts = if bundle_fonts {
            collect_bundled_fonts(scene, &self.font_manager, &mut self.assets)
        } else {
            0
        };

        let saved_path = if save {
            if let Some(target) = self.active_bundle_path.clone() {
                scene.modified_epoch_ms = now_epoch_ms();
                save_bundle(&target, scene, &self.assets)?;
                self.undo.mark_saved();
                Some(target.display().to_string())
            } else {
                None
            }
        } else {
            None
        };

        Ok(json!({
            "project_dir": project_dir.display().to_string(),
            "copied_media": report.copied_media,
            "copied_fonts": report.copied_fonts,
            "bundled_fonts": bundled_fonts,
            "rewritten_refs": report.rewritten_refs,
            "skipped_missing": report.skipped_missing,
            "saved_path": saved_path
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

    fn tool_export_frame_png(&mut self, args: &Value) -> Result<Value, McpError> {
        let mut scene = self.scene.as_ref().ok_or(McpError::NoProjectLoaded)?.clone();
        let time_ms = opt_f64(args, "time_ms").unwrap_or(0.0);
        if !time_ms.is_finite() || time_ms < 0.0 {
            return Err(bad_arg("time_ms", "must be a finite non-negative number"));
        }
        let transparent = opt_bool(args, "transparent").unwrap_or(false);
        if transparent {
            scene.background = Color::TRANSPARENT;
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
            .ok_or_else(|| bad_arg("renderer", "failed to initialize headless renderer"))?;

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
            "time_ms": time_ms,
            "transparent": transparent
        }))
    }

    fn tool_split_layer(&mut self, args: &Value) -> Result<Value, McpError> {
        let layer_id = req_u64(args, "layer_id")?;
        let raw_time = req_f64(args, "time_ms")?;
        if !raw_time.is_finite() {
            return Err(bad_arg("time_ms", "must be a finite number"));
        }
        let time_space = match opt_str(args, "time_space") {
            Some(s) => parse_time_space_str(s)?,
            None => TimeSpace::ProjectMs,
        };

        let scene = self.scene.as_mut().ok_or(McpError::NoProjectLoaded)?;
        let global_start_ms = find_global_start_ms(scene, layer_id, 0)
            .ok_or(McpError::LayerNotFound(layer_id))?;
        let (root_id, before_root) = snapshot_root_of(scene, layer_id)?;
        let new_id = scene.next_element_id();

        let (left_info, right_info, split_abs_ms) = if root_id == layer_id {
            let before = before_root;
            let split_local = match time_space {
                TimeSpace::ProjectMs => raw_time.round() as i32 - before.start_time_ms,
                TimeSpace::LocalMs => raw_time.round() as i32,
            };
            let split_abs = before.start_time_ms.saturating_add(split_local);
            if split_abs <= before.start_time_ms + 1 || split_abs >= before.end_time_ms - 1 {
                return Err(bad_arg(
                    "time_ms",
                    format!(
                        "split time {split_abs} ms must lie strictly inside layer {} range ({}, {}) ms",
                        layer_id,
                        before.start_time_ms + 1,
                        before.end_time_ms - 1
                    ),
                ));
            }
            let (left, right) = build_split_halves(&before, new_id, split_abs, split_local);
            let l_summary = json!({
                "id": left.id, "label": left.label, "start_ms": left.start_time_ms,
                "end_ms": left.end_time_ms, "in_ms": left.in_time_ms, "out_ms": left.out_time_ms
            });
            let r_summary = json!({
                "id": right.id, "label": right.label, "start_ms": right.start_time_ms,
                "end_ms": right.end_time_ms, "in_ms": right.in_time_ms, "out_ms": right.out_time_ms
            });
            self.undo.execute(
                scene,
                Box::new(SplitRootLayerCommand { before, left, right }),
            )?;
            (l_summary, r_summary, split_abs)
        } else {
            let mut after_root = before_root.clone();
            let (l_summary, r_summary, split_abs) = split_nested_layer(
                &mut after_root,
                layer_id,
                global_start_ms,
                raw_time,
                time_space,
                new_id,
            )?;
            self.undo.execute(
                scene,
                Box::new(BatchReplaceCommand::new(
                    "Split Layer",
                    vec![(before_root, after_root)],
                )),
            )?;
            (l_summary, r_summary, split_abs)
        };

        Ok(json!({
            "original_id": layer_id,
            "right_id": new_id,
            "split_ms": split_abs_ms,
            "time_space": time_space.as_str(),
            "left": left_info,
            "right": right_info
        }))
    }

    fn tool_list_presets(&self, args: &Value) -> Result<Value, McpError> {
        let dir = self.resolve_presets_dir(opt_str(args, "dir"))?;
        let presets = list_effect_presets(&dir)?;
        let list: Vec<Value> = presets
            .iter()
            .map(|p| {
                json!({
                    "id": p.id,
                    "name": p.name,
                    "effect_count": p.effects.len(),
                    "effect_ids": p.effects.iter().map(|e| e.effect_id.clone()).collect::<Vec<_>>()
                })
            })
            .collect();
        Ok(json!({
            "dir": dir.display().to_string(),
            "count": list.len(),
            "presets": list
        }))
    }

    fn tool_apply_effect_preset(&mut self, args: &Value) -> Result<Value, McpError> {
        let layer_id = req_u64(args, "layer_id")?;
        let preset = if let Some(raw_path) = opt_str(args, "path") {
            let path = self.policy.validate_path(raw_path, &["json"])?;
            load_effect_preset(&path)?
        } else {
            let preset_id = opt_str(args, "preset_id");
            let name = opt_str(args, "name");
            if preset_id.is_none() && name.is_none() {
                return Err(bad_arg(
                    "preset_id",
                    "provide 'path', 'preset_id', or 'name'",
                ));
            }
            let dir = self.resolve_presets_dir(opt_str(args, "dir"))?;
            let presets = list_effect_presets(&dir)?;
            presets
                .into_iter()
                .find(|p| {
                    preset_id.is_some_and(|id| p.id == id)
                        || name.is_some_and(|n| p.name.eq_ignore_ascii_case(n))
                })
                .ok_or_else(|| {
                    bad_arg(
                        "preset_id",
                        format!(
                            "preset not found in '{}'",
                            dir.display()
                        ),
                    )
                })?
        };

        let scene = self.scene.as_mut().ok_or(McpError::NoProjectLoaded)?;
        let (_, before_root) = snapshot_root_of(scene, layer_id)?;
        let mut after_root = before_root.clone();
        let el = find_in_root_mut(&mut after_root, layer_id)
            .ok_or(McpError::LayerNotFound(layer_id))?;

        let mut next_iid = el.effects.iter().map(|e| e.instance_id).max().unwrap_or(0) + 1;
        let mut applied_effects = Vec::with_capacity(preset.effects.len());
        for fx in &preset.effects {
            let mut instance = fx.clone();
            instance.instance_id = next_iid;
            next_iid += 1;
            applied_effects.push(json!({
                "instance_id": instance.instance_id,
                "effect_id": instance.effect_id,
                "enabled": instance.enabled
            }));
            el.effects.push(instance);
        }

        self.undo.execute(
            scene,
            Box::new(BatchReplaceCommand::new(
                "Apply Effect Preset",
                vec![(before_root, after_root)],
            )),
        )?;

        Ok(json!({
            "layer_id": layer_id,
            "preset_id": preset.id,
            "preset_name": preset.name,
            "applied_count": applied_effects.len(),
            "applied_effects": applied_effects
        }))
    }

    fn resolve_presets_dir(&self, raw_dir: Option<&str>) -> Result<PathBuf, McpError> {
        if let Some(dir) = raw_dir {
            self.policy.validate_path(dir, &[])
        } else {
            let paths = AppPaths::resolve().map_err(|e| bad_arg("dir", e.to_string()))?;
            Ok(paths
                .projects_dir
                .parent()
                .unwrap_or(&paths.projects_dir)
                .join("presets"))
        }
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

fn load_shared_default_projects_dir() -> PathBuf {
    if let Ok(paths) = AppPaths::resolve() {
        if let Ok(cfg) = AppConfig::load(&paths.config_file) {
            return cfg.effective_projects_dir();
        }
    }
    default_projects_dir()
}

fn slugify_project_stem(title: &str) -> String {
    let mut out = String::new();
    let mut last_sep = false;
    for ch in title.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_sep = false;
        } else if (ch == ' ' || ch == '-' || ch == '_') && !out.is_empty() && !last_sep {
            out.push('_');
            last_sep = true;
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "untitled_project".to_string()
    } else {
        trimmed.chars().take(64).collect()
    }
}

fn unique_project_bundle_path(dir: &Path, title: &str) -> PathBuf {
    let stem = slugify_project_stem(title);
    let first = dir.join(format!("{stem}.dmproj"));
    if !first.exists() {
        return first;
    }
    for n in 2..10_000 {
        let candidate = dir.join(format!("{stem}_{n}.dmproj"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{stem}_{}.dmproj", now_epoch_ms()))
}

fn now_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// ============================================================================
// Stage 1 MCP helpers: effect metadata, unified keyframes, text measurement
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TimeSpace {
    LocalMs,
    ProjectMs,
}

impl TimeSpace {
    fn as_str(self) -> &'static str {
        match self {
            Self::LocalMs => "local_ms",
            Self::ProjectMs => "project_ms",
        }
    }
}

#[derive(Debug, Clone)]
enum KeyframeTarget {
    Property(String),
    EffectParam { instance_id: u64, param: String },
    EffectInstanceOnly(u64),
}

#[derive(Debug, Clone)]
enum ValidatedKeyframeValue {
    Float(f32),
    Vec2(Vec2),
    Vec3(Vec3),
    Vec4(Vec4),
    Quat(Quat),
    Color(Color),
}

fn parse_time_space_str(raw: &str) -> Result<TimeSpace, McpError> {
    match raw {
        "local_ms" => Ok(TimeSpace::LocalMs),
        "project_ms" => Ok(TimeSpace::ProjectMs),
        other => Err(bad_arg(
            "time_space",
            format!("invalid time_space '{other}' (expected 'local_ms' or 'project_ms')"),
        )),
    }
}

fn parse_time_space_opt(v: Option<&Value>) -> Result<TimeSpace, McpError> {
    match v {
        None => Ok(TimeSpace::LocalMs),
        Some(val) => {
            let s = val
                .as_str()
                .ok_or_else(|| bad_arg("time_space", "expected string"))?;
            parse_time_space_str(s)
        }
    }
}

fn parse_effect_property_str(raw: &str) -> Result<KeyframeTarget, McpError> {
    let mut parts = raw.splitn(3, ':');
    let prefix = parts.next().unwrap_or("");
    let inst_str = parts.next().unwrap_or("");
    let param = parts.next().unwrap_or("");
    if prefix != "effect" || inst_str.is_empty() || param.is_empty() {
        return Err(bad_arg(
            "property",
            format!("invalid effect property '{raw}' (expected 'effect:<instance_id>:<param>')"),
        ));
    }
    let instance_id = inst_str.parse::<u64>().map_err(|_| {
        bad_arg(
            "property",
            format!("invalid effect instance_id '{inst_str}' in '{raw}'"),
        )
    })?;
    Ok(KeyframeTarget::EffectParam {
        instance_id,
        param: param.to_string(),
    })
}

fn parse_keyframe_target(args: &Value) -> Result<KeyframeTarget, McpError> {
    let inst_opt = opt_u64(args, "instance_id");
    let param_opt = opt_str(args, "param");
    let prop_opt = opt_str(args, "property");

    match (inst_opt, param_opt) {
        (Some(instance_id), Some(param)) => {
            if param.trim().is_empty() {
                return Err(bad_arg("param", "must be a non-empty parameter name"));
            }
            return Ok(KeyframeTarget::EffectParam {
                instance_id,
                param: param.to_string(),
            });
        }
        (Some(_), None) => {
            return Err(bad_arg("param", "required when 'instance_id' is specified"));
        }
        (None, Some(_)) => {
            return Err(bad_arg("instance_id", "required when 'param' is specified"));
        }
        (None, None) => {}
    }

    let prop = prop_opt.ok_or_else(|| {
        bad_arg(
            "property",
            "provide 'property' or both 'instance_id' and 'param'",
        )
    })?;
    if prop.starts_with("effect:") {
        parse_effect_property_str(prop)
    } else {
        Ok(KeyframeTarget::Property(prop.to_string()))
    }
}

fn resolve_local_time(
    el: &SceneElement,
    global_start_ms: i32,
    raw_time_ms: f64,
    time_space: TimeSpace,
    strict_bounds: bool,
) -> Result<f64, McpError> {
    if !raw_time_ms.is_finite() {
        return Err(bad_arg("time_ms", "must be finite"));
    }
    let local_t = match time_space {
        TimeSpace::LocalMs => raw_time_ms,
        TimeSpace::ProjectMs => raw_time_ms - f64::from(global_start_ms),
    };
    if !local_t.is_finite() {
        return Err(bad_arg("time_ms", "converted local time is not finite"));
    }
    if strict_bounds {
        let dur_ms = (el.end_time_ms - el.start_time_ms).max(0) as f64;
        if local_t < 0.0 || local_t > dur_ms {
            let max_display = match time_space {
                TimeSpace::LocalMs => dur_ms,
                TimeSpace::ProjectMs => f64::from(global_start_ms) + dur_ms,
            };
            let min_display = match time_space {
                TimeSpace::LocalMs => 0.0,
                TimeSpace::ProjectMs => f64::from(global_start_ms),
            };
            return Err(bad_arg(
                "time_ms",
                format!(
                    "time {raw_time_ms} ({}) is outside layer {} range [{min_display}, {max_display}]",
                    time_space.as_str(),
                    el.id
                ),
            ));
        }
    }
    Ok(local_t)
}

fn validate_keyframe_value(
    el: &SceneElement,
    target: &KeyframeTarget,
    val: &Value,
    clamp_opacity: bool,
) -> Result<ValidatedKeyframeValue, McpError> {
    match target {
        KeyframeTarget::Property(prop) => match prop.as_str() {
            "location" => Ok(ValidatedKeyframeValue::Vec3(parse_vec3(val, "value")?)),
            "pivot" | "scale" | "skew" => Ok(ValidatedKeyframeValue::Vec2(parse_vec2(val, "value")?)),
            "orientation" | "size" | "rotation" => {
                Ok(ValidatedKeyframeValue::Float(parse_f32_val(val, "value")?))
            }
            "opacity" => {
                let mut f = parse_f32_val(val, "value")?;
                if clamp_opacity {
                    f = f.clamp(0.0, 1.0);
                } else if !(0.0..=1.0).contains(&f) {
                    return Err(bad_arg("value", "opacity must be within [0.0, 1.0]"));
                }
                Ok(ValidatedKeyframeValue::Float(f))
            }
            "fill_color" => Ok(ValidatedKeyframeValue::Color(parse_color_val(val)?)),
            "text_size" | "text_line_height" | "text_tracking" | "typewriter_start"
            | "typewriter_end" => {
                if el.text.is_none() {
                    return Err(bad_arg("property", "layer is not a text layer"));
                }
                let f = parse_f32_val(val, "value")?;
                if prop == "text_size" && f < 1.0 {
                    return Err(bad_arg("value", "text_size must be >= 1.0"));
                }
                Ok(ValidatedKeyframeValue::Float(f))
            }
            "text_color" => {
                if el.text.is_none() {
                    return Err(bad_arg("property", "layer is not a text layer"));
                }
                Ok(ValidatedKeyframeValue::Color(parse_color_val(val)?))
            }
            other => Err(bad_arg("property", format!("unknown property '{other}'"))),
        },
        KeyframeTarget::EffectParam { instance_id, param } => {
            let fx = el
                .effects
                .iter()
                .find(|e| e.instance_id == *instance_id)
                .ok_or(McpError::EffectInstanceNotFound(*instance_id, el.id))?;
            let slot = fx.params.get(param).ok_or_else(|| {
                bad_arg(
                    "param",
                    format!("param '{param}' not found on effect '{}'", fx.effect_id),
                )
            })?;
            match slot {
                EffectParamValue::Float(_) => {
                    Ok(ValidatedKeyframeValue::Float(parse_f32_val(val, "value")?))
                }
                EffectParamValue::Color(_) => Ok(ValidatedKeyframeValue::Color(parse_color_val(val)?)),
                EffectParamValue::Vec2(_) => {
                    Ok(ValidatedKeyframeValue::Vec2(parse_vec2(val, "value")?))
                }
                EffectParamValue::Vec3(_) => {
                    Ok(ValidatedKeyframeValue::Vec3(parse_vec3(val, "value")?))
                }
                EffectParamValue::Vec4(_) => {
                    Ok(ValidatedKeyframeValue::Vec4(parse_vec4(val, "value")?))
                }
                EffectParamValue::Quat(_) => {
                    let v = parse_vec4(val, "value")?;
                    Ok(ValidatedKeyframeValue::Quat(Quat::new(v.x, v.y, v.z, v.w)))
                }
                _ => Err(bad_arg(
                    "param",
                    format!("param '{param}' on effect '{}' is not animatable", fx.effect_id),
                )),
            }
        }
        KeyframeTarget::EffectInstanceOnly(_) => {
            Err(bad_arg("param", "missing required parameter name"))
        }
    }
}

fn apply_validated_keyframe(
    el: &mut SceneElement,
    target: &KeyframeTarget,
    local_t: f64,
    easing: Easing,
    val: &ValidatedKeyframeValue,
) -> Result<(), McpError> {
    match target {
        KeyframeTarget::Property(prop) => match (prop.as_str(), val) {
            ("location", ValidatedKeyframeValue::Vec3(v)) => {
                el.transform
                    .location
                    .set_keyframe(Keyframe::new(*v, local_t).with_easing(easing), 0.5)?;
            }
            ("pivot", ValidatedKeyframeValue::Vec2(v)) => {
                el.transform
                    .pivot
                    .set_keyframe(Keyframe::new(*v, local_t).with_easing(easing), 0.5)?;
            }
            ("scale", ValidatedKeyframeValue::Vec2(v)) => {
                el.transform
                    .scale
                    .set_keyframe(Keyframe::new(*v, local_t).with_easing(easing), 0.5)?;
            }
            ("skew", ValidatedKeyframeValue::Vec2(v)) => {
                el.transform
                    .skew
                    .set_keyframe(Keyframe::new(*v, local_t).with_easing(easing), 0.5)?;
            }
            ("orientation", ValidatedKeyframeValue::Float(f)) => {
                el.transform
                    .orientation
                    .set_keyframe(Keyframe::new(*f, local_t).with_easing(easing), 0.5)?;
            }
            ("size", ValidatedKeyframeValue::Float(f)) => {
                el.transform
                    .size
                    .set_keyframe(Keyframe::new(*f, local_t).with_easing(easing), 0.5)?;
            }
            ("rotation", ValidatedKeyframeValue::Float(f)) => {
                el.transform
                    .rotation
                    .set_keyframe(Keyframe::new(*f, local_t).with_easing(easing), 0.5)?;
            }
            ("opacity", ValidatedKeyframeValue::Float(f)) => {
                el.transform
                    .opacity
                    .set_keyframe(Keyframe::new(*f, local_t).with_easing(easing), 0.5)?;
            }
            ("fill_color", ValidatedKeyframeValue::Color(c)) => {
                el.fill_color
                    .set_keyframe(Keyframe::new(*c, local_t).with_easing(easing), 0.5)?;
            }
            ("text_size", ValidatedKeyframeValue::Float(f)) => {
                let txt = el
                    .text
                    .as_mut()
                    .ok_or_else(|| bad_arg("property", "layer is not a text layer"))?;
                txt.size
                    .set_keyframe(Keyframe::new(*f, local_t).with_easing(easing), 0.5)?;
            }
            ("text_color", ValidatedKeyframeValue::Color(c)) => {
                let txt = el
                    .text
                    .as_mut()
                    .ok_or_else(|| bad_arg("property", "layer is not a text layer"))?;
                txt.color
                    .set_keyframe(Keyframe::new(*c, local_t).with_easing(easing), 0.5)?;
            }
            ("text_line_height", ValidatedKeyframeValue::Float(f)) => {
                let txt = el
                    .text
                    .as_mut()
                    .ok_or_else(|| bad_arg("property", "layer is not a text layer"))?;
                txt.line_height
                    .set_keyframe(Keyframe::new(*f, local_t).with_easing(easing), 0.5)?;
            }
            ("text_tracking", ValidatedKeyframeValue::Float(f)) => {
                let txt = el
                    .text
                    .as_mut()
                    .ok_or_else(|| bad_arg("property", "layer is not a text layer"))?;
                txt.tracking
                    .set_keyframe(Keyframe::new(*f, local_t).with_easing(easing), 0.5)?;
            }
            ("typewriter_start", ValidatedKeyframeValue::Float(f)) => {
                let txt = el
                    .text
                    .as_mut()
                    .ok_or_else(|| bad_arg("property", "layer is not a text layer"))?;
                txt.typewriter_start
                    .set_keyframe(Keyframe::new(*f, local_t).with_easing(easing), 0.5)?;
            }
            ("typewriter_end", ValidatedKeyframeValue::Float(f)) => {
                let txt = el
                    .text
                    .as_mut()
                    .ok_or_else(|| bad_arg("property", "layer is not a text layer"))?;
                txt.typewriter_end
                    .set_keyframe(Keyframe::new(*f, local_t).with_easing(easing), 0.5)?;
            }
            _ => {
                return Err(bad_arg(
                    "property",
                    format!("mismatched value type for property '{prop}'"),
                ))
            }
        },
        KeyframeTarget::EffectParam { instance_id, param } => {
            let fx = el
                .effects
                .iter_mut()
                .find(|e| e.instance_id == *instance_id)
                .ok_or(McpError::EffectInstanceNotFound(*instance_id, el.id))?;
            let slot = fx.params.get_mut(param).ok_or_else(|| {
                bad_arg(
                    "param",
                    format!("param '{param}' not found on effect '{}'", fx.effect_id),
                )
            })?;
            match (slot, val) {
                (EffectParamValue::Float(k), ValidatedKeyframeValue::Float(f)) => {
                    k.set_keyframe(Keyframe::new(*f, local_t).with_easing(easing), 0.5)?;
                }
                (EffectParamValue::Color(k), ValidatedKeyframeValue::Color(c)) => {
                    k.set_keyframe(Keyframe::new(*c, local_t).with_easing(easing), 0.5)?;
                }
                (EffectParamValue::Vec2(k), ValidatedKeyframeValue::Vec2(v)) => {
                    k.set_keyframe(Keyframe::new(*v, local_t).with_easing(easing), 0.5)?;
                }
                (EffectParamValue::Vec3(k), ValidatedKeyframeValue::Vec3(v)) => {
                    k.set_keyframe(Keyframe::new(*v, local_t).with_easing(easing), 0.5)?;
                }
                (EffectParamValue::Vec4(k), ValidatedKeyframeValue::Vec4(v)) => {
                    k.set_keyframe(Keyframe::new(*v, local_t).with_easing(easing), 0.5)?;
                }
                (EffectParamValue::Quat(k), ValidatedKeyframeValue::Quat(q)) => {
                    k.set_keyframe(Keyframe::new(*q, local_t).with_easing(easing), 0.5)?;
                }
                _ => {
                    return Err(bad_arg(
                        "param",
                        format!("mismatched value type for effect param '{param}'"),
                    ))
                }
            }
        }
        KeyframeTarget::EffectInstanceOnly(_) => {
            return Err(bad_arg("param", "missing required parameter name"));
        }
    }
    Ok(())
}

fn snapshot_root_of(
    scene: &Scene,
    layer_id: ElementId,
) -> Result<(ElementId, SceneElement), McpError> {
    let root_id = scene
        .root_element_id_of(layer_id)
        .ok_or(McpError::LayerNotFound(layer_id))?;
    let root = scene
        .element(root_id)
        .ok_or(McpError::LayerNotFound(root_id))?
        .clone();
    Ok((root_id, root))
}

fn find_in_root_mut(root: &mut SceneElement, target_id: ElementId) -> Option<&mut SceneElement> {
    if root.id == target_id {
        return Some(root);
    }
    if let Some(sub) = root.nested_scene.as_deref_mut() {
        return sub.element_deep_mut(target_id);
    }
    None
}

fn slider_unit(slider_type: SliderType) -> Option<&'static str> {
    match slider_type {
        SliderType::Angle | SliderType::AngleRange => Some("deg"),
        SliderType::Percent | SliderType::RelativePercent => Some("%"),
        SliderType::Seconds => Some("s"),
        SliderType::Frames => Some("frames"),
        SliderType::Hz => Some("Hz"),
        SliderType::Rpm => Some("rpm"),
        SliderType::Kelvin => Some("K"),
        SliderType::Float | SliderType::Integer | SliderType::RelativeFloat => None,
    }
}

fn param_control_meta(control: &ParamControl) -> (Value, Value, Option<&'static str>) {
    match control {
        ParamControl::Slider {
            slider_type,
            min,
            max,
            ..
        } => (json!(min), json!(max), slider_unit(*slider_type)),
        ParamControl::Spinner { min, max, .. } => (json!(min), json!(max), None),
        _ => (Value::Null, Value::Null, None),
    }
}

fn effect_param_default_json(val: &EffectParamValue) -> Value {
    match val {
        EffectParamValue::Float(k) => json!(k.value),
        EffectParamValue::Int(i) => json!(i),
        EffectParamValue::Bool(b) => json!(b),
        EffectParamValue::Color(k) => json!(k.value.to_hex()),
        EffectParamValue::Vec2(k) => json!([k.value.x, k.value.y]),
        EffectParamValue::Vec3(k) => json!([k.value.x, k.value.y, k.value.z]),
        EffectParamValue::Vec4(k) => json!([k.value.x, k.value.y, k.value.z, k.value.w]),
        EffectParamValue::Quat(k) => json!([k.value.x, k.value.y, k.value.z, k.value.w]),
        EffectParamValue::Texture(opt) => opt
            .as_ref()
            .map(|s| json!(s))
            .unwrap_or(Value::Null),
        EffectParamValue::Text(s) => json!(s),
    }
}

fn keyable_json<T, F>(k: &Keyable<T>, global_start_ms: i32, to_json: F) -> Value
where
    F: Fn(&T) -> Value,
{
    let kfs: Vec<Value> = k
        .keyframes
        .iter()
        .enumerate()
        .map(|(idx, kf)| {
            json!({
                "index": idx,
                "time_ms": kf.time_ms,
                "project_ms": kf.time_ms + f64::from(global_start_ms),
                "value": to_json(&kf.value),
                "easing": kf.easing
            })
        })
        .collect();
    json!({
        "value": to_json(&k.value),
        "animated": !kfs.is_empty(),
        "keyframes": kfs
    })
}

fn collect_keyframes_recursive(
    scene: &Scene,
    parent_start_ms: i32,
    layer_filter: Option<ElementId>,
    target_filter: Option<&KeyframeTarget>,
    out: &mut Vec<Value>,
) {
    for el in &scene.elements {
        let global_start = parent_start_ms.saturating_add(el.start_time_ms);
        let global_end = parent_start_ms.saturating_add(el.end_time_ms);
        let include = layer_filter.is_none_or(|id| id == el.id);

        if include {
            let mut props = serde_json::Map::new();
            let mut maybe_prop = |name: &str, animated: bool, val: Value| {
                let want = match target_filter {
                    None => animated,
                    Some(KeyframeTarget::Property(p)) => p == name,
                    _ => false,
                };
                if want {
                    props.insert(name.to_string(), val);
                }
            };

            maybe_prop(
                "location",
                el.transform.location.is_animated(),
                keyable_json(&el.transform.location, global_start, |v| json!([v.x, v.y, v.z])),
            );
            maybe_prop(
                "pivot",
                el.transform.pivot.is_animated(),
                keyable_json(&el.transform.pivot, global_start, |v| json!([v.x, v.y])),
            );
            maybe_prop(
                "scale",
                el.transform.scale.is_animated(),
                keyable_json(&el.transform.scale, global_start, |v| json!([v.x, v.y])),
            );
            maybe_prop(
                "orientation",
                el.transform.orientation.is_animated(),
                keyable_json(&el.transform.orientation, global_start, |v| json!(v)),
            );
            maybe_prop(
                "size",
                el.transform.size.is_animated(),
                keyable_json(&el.transform.size, global_start, |v| json!(v)),
            );
            maybe_prop(
                "rotation",
                el.transform.rotation.is_animated(),
                keyable_json(&el.transform.rotation, global_start, |v| json!(v)),
            );
            maybe_prop(
                "opacity",
                el.transform.opacity.is_animated(),
                keyable_json(&el.transform.opacity, global_start, |v| json!(v)),
            );
            maybe_prop(
                "skew",
                el.transform.skew.is_animated(),
                keyable_json(&el.transform.skew, global_start, |v| json!([v.x, v.y])),
            );
            maybe_prop(
                "fill_color",
                el.fill_color.is_animated(),
                keyable_json(&el.fill_color, global_start, |c| json!(c.to_hex())),
            );
            if let Some(txt) = &el.text {
                maybe_prop(
                    "text_size",
                    txt.size.is_animated(),
                    keyable_json(&txt.size, global_start, |v| json!(v)),
                );
                maybe_prop(
                    "text_color",
                    txt.color.is_animated(),
                    keyable_json(&txt.color, global_start, |c| json!(c.to_hex())),
                );
                maybe_prop(
                    "text_line_height",
                    txt.line_height.is_animated(),
                    keyable_json(&txt.line_height, global_start, |v| json!(v)),
                );
                maybe_prop(
                    "text_tracking",
                    txt.tracking.is_animated(),
                    keyable_json(&txt.tracking, global_start, |v| json!(v)),
                );
                maybe_prop(
                    "typewriter_start",
                    txt.typewriter_start.is_animated(),
                    keyable_json(&txt.typewriter_start, global_start, |v| json!(v)),
                );
                maybe_prop(
                    "typewriter_end",
                    txt.typewriter_end.is_animated(),
                    keyable_json(&txt.typewriter_end, global_start, |v| json!(v)),
                );
            }

            let mut effects_out = Vec::new();
            for fx in &el.effects {
                let fx_matches = match target_filter {
                    None => true,
                    Some(KeyframeTarget::EffectInstanceOnly(iid)) => fx.instance_id == *iid,
                    Some(KeyframeTarget::EffectParam { instance_id, .. }) => {
                        fx.instance_id == *instance_id
                    }
                    Some(KeyframeTarget::Property(_)) => false,
                };
                if !fx_matches {
                    continue;
                }
                let mut params_out = Vec::new();
                for (pname, pval) in &fx.params {
                    if let Some(KeyframeTarget::EffectParam { param, .. }) = target_filter {
                        if param != pname {
                            continue;
                        }
                    }
                    let (animatable, is_anim, info) = match pval {
                        EffectParamValue::Float(k) => (
                            true,
                            k.is_animated(),
                            keyable_json(k, global_start, |v| json!(v)),
                        ),
                        EffectParamValue::Color(k) => (
                            true,
                            k.is_animated(),
                            keyable_json(k, global_start, |c| json!(c.to_hex())),
                        ),
                        EffectParamValue::Vec2(k) => (
                            true,
                            k.is_animated(),
                            keyable_json(k, global_start, |v| json!([v.x, v.y])),
                        ),
                        EffectParamValue::Vec3(k) => (
                            true,
                            k.is_animated(),
                            keyable_json(k, global_start, |v| json!([v.x, v.y, v.z])),
                        ),
                        EffectParamValue::Vec4(k) => (
                            true,
                            k.is_animated(),
                            keyable_json(k, global_start, |v| json!([v.x, v.y, v.z, v.w])),
                        ),
                        EffectParamValue::Quat(k) => (
                            true,
                            k.is_animated(),
                            keyable_json(k, global_start, |q| json!([q.x, q.y, q.z, q.w])),
                        ),
                        other => (
                            false,
                            false,
                            json!({
                                "value": effect_param_default_json(other),
                                "animated": false,
                                "keyframes": []
                            }),
                        ),
                    };
                    if is_anim || target_filter.is_some() {
                        params_out.push(json!({
                            "param": pname,
                            "animatable": animatable,
                            "data": info
                        }));
                    }
                }
                if !params_out.is_empty() || matches!(target_filter, Some(KeyframeTarget::EffectInstanceOnly(_))) {
                    effects_out.push(json!({
                        "instance_id": fx.instance_id,
                        "effect_id": fx.effect_id,
                        "enabled": fx.enabled,
                        "params": params_out
                    }));
                }
            }

            if layer_filter.is_some() || target_filter.is_some() || !props.is_empty() || !effects_out.is_empty() {
                if layer_filter.is_some() || !props.is_empty() || !effects_out.is_empty() {
                    out.push(json!({
                        "layer_id": el.id,
                        "label": el.label,
                        "start_ms": el.start_time_ms,
                        "end_ms": el.end_time_ms,
                        "project_start_ms": global_start,
                        "project_end_ms": global_end,
                        "properties": props,
                        "effects": effects_out
                    }));
                }
            }
        }

        if let Some(sub) = el.nested_scene.as_deref() {
            collect_keyframes_recursive(sub, global_start, layer_filter, target_filter, out);
        }
    }
}

fn collect_font_file_paths_for_scene(scene: &Scene, mgr: &FontManager) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    collect_font_file_paths_recursive(scene, mgr, &mut seen, &mut out);
    out
}

fn collect_font_file_paths_recursive(
    scene: &Scene,
    mgr: &FontManager,
    seen: &mut HashSet<String>,
    out: &mut Vec<PathBuf>,
) {
    for el in &scene.elements {
        if let Some(nested) = el.nested_scene.as_deref() {
            collect_font_file_paths_recursive(nested, mgr, seen, out);
        }
        if let Some(txt) = &el.text {
            let fk = format!(
                "{}::{}",
                txt.font_family.to_lowercase(),
                txt.font_style.to_lowercase()
            );
            if seen.insert(fk) {
                if let Some(entry) = mgr.find_font(&txt.font_family, &txt.font_style) {
                    if entry.path.is_file() {
                        out.push(entry.path.clone());
                    }
                }
            }
        }
    }
}

fn resolve_font_bytes_for_measure(
    family: &str,
    style: &str,
    mgr: &FontManager,
    assets: &BTreeMap<String, Vec<u8>>,
) -> Result<(Vec<u8>, String, String, bool), McpError> {
    if let Some(entry) = mgr.find_font(family, style) {
        if let Ok(bytes) = mgr.read_font_bytes(entry) {
            return Ok((bytes, entry.family.clone(), entry.style.clone(), false));
        }
    }
    let fam_lower = family.to_ascii_lowercase().replace(' ', "");
    if !fam_lower.is_empty() {
        for (k, bytes) in assets {
            if k.starts_with(BUNDLED_FONTS_PREFIX)
                && k.to_ascii_lowercase().replace('_', "").contains(&fam_lower)
            {
                return Ok((bytes.clone(), family.to_string(), style.to_string(), false));
            }
        }
    }
    if let Some(entry) = mgr.find_font("Inter", "Regular") {
        if let Ok(bytes) = mgr.read_font_bytes(entry) {
            return Ok((bytes, entry.family.clone(), entry.style.clone(), true));
        }
    }
    if let Some(entry) = mgr.builtin.first().or_else(|| mgr.imported.first()) {
        if let Ok(bytes) = mgr.read_font_bytes(entry) {
            return Ok((bytes, entry.family.clone(), entry.style.clone(), true));
        }
    }
    Err(bad_arg(
        "font_family",
        format!("no font bytes found for '{family} {style}' (and no fallback font available)"),
    ))
}

// ============================================================================
// Stage 2 MCP helpers: atomic layer splitting
// ============================================================================

struct SplitRootLayerCommand {
    before: SceneElement,
    left: SceneElement,
    right: SceneElement,
}

impl Command for SplitRootLayerCommand {
    fn label(&self) -> &str {
        "Split Layer"
    }

    fn apply(&mut self, scene: &mut Scene) -> Result<(), CoreError> {
        let idx = scene
            .index_of(self.before.id)
            .ok_or(CoreError::ElementNotFound(self.before.id))?;
        scene.elements[idx] = self.left.clone();
        scene.elements.insert(idx + 1, self.right.clone());
        Ok(())
    }

    fn undo(&mut self, scene: &mut Scene) -> Result<(), CoreError> {
        if let Some(r_idx) = scene.index_of(self.right.id) {
            scene.elements.remove(r_idx);
        }
        let l_idx = scene
            .index_of(self.left.id)
            .ok_or(CoreError::ElementNotFound(self.left.id))?;
        scene.elements[l_idx] = self.before.clone();
        Ok(())
    }
}

fn find_global_start_ms(scene: &Scene, target_id: ElementId, parent_start_ms: i32) -> Option<i32> {
    for el in &scene.elements {
        let abs_start = parent_start_ms.saturating_add(el.start_time_ms);
        if el.id == target_id {
            return Some(abs_start);
        }
        if let Some(sub) = el.nested_scene.as_deref() {
            if let Some(found) = find_global_start_ms(sub, target_id, abs_start) {
                return Some(found);
            }
        }
    }
    None
}

fn build_split_halves(
    before: &SceneElement,
    new_id: ElementId,
    split_abs_ms: i32,
    split_local_ms: i32,
) -> (SceneElement, SceneElement) {
    let mut left = before.clone();
    left.end_time_ms = split_abs_ms;
    left.out_time_ms = before.in_time_ms.saturating_add(split_local_ms);

    let mut right = before.clone();
    right.id = new_id;
    right.label = format!("{} (Part 2)", before.label);
    right.start_time_ms = split_abs_ms;
    right.in_time_ms = before.in_time_ms.saturating_add(split_local_ms);
    (left, right)
}

fn split_nested_layer(
    root: &mut SceneElement,
    target_id: ElementId,
    global_start_ms: i32,
    raw_time: f64,
    time_space: TimeSpace,
    new_id: ElementId,
) -> Result<(Value, Value, i32), McpError> {
    let sub = root
        .nested_scene
        .as_deref_mut()
        .ok_or(McpError::LayerNotFound(target_id))?;
    if let Some(idx) = sub.index_of(target_id) {
        let before = sub.elements[idx].clone();
        let split_local = match time_space {
            TimeSpace::ProjectMs => raw_time.round() as i32 - global_start_ms,
            TimeSpace::LocalMs => raw_time.round() as i32,
        };
        let split_abs = before.start_time_ms.saturating_add(split_local);
        if split_abs <= before.start_time_ms + 1 || split_abs >= before.end_time_ms - 1 {
            return Err(bad_arg(
                "time_ms",
                format!(
                    "split time {split_abs} ms must lie strictly inside nested layer {} range ({}, {}) ms",
                    target_id,
                    before.start_time_ms + 1,
                    before.end_time_ms - 1
                ),
            ));
        }
        let (left, right) = build_split_halves(&before, new_id, split_abs, split_local);
        let l_summary = json!({
            "id": left.id, "label": left.label, "start_ms": left.start_time_ms,
            "end_ms": left.end_time_ms, "in_ms": left.in_time_ms, "out_ms": left.out_time_ms
        });
        let r_summary = json!({
            "id": right.id, "label": right.label, "start_ms": right.start_time_ms,
            "end_ms": right.end_time_ms, "in_ms": right.in_time_ms, "out_ms": right.out_time_ms
        });
        sub.elements[idx] = left;
        sub.elements.insert(idx + 1, right);
        return Ok((l_summary, r_summary, split_abs));
    }
    for child in &mut sub.elements {
        if child.nested_scene.is_some() {
            if let Ok(res) = split_nested_layer(
                child,
                target_id,
                global_start_ms,
                raw_time,
                time_space,
                new_id,
            ) {
                return Ok(res);
            }
        }
    }
    Err(McpError::LayerNotFound(target_id))
}
