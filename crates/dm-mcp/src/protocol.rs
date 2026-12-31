//! Tool schema definitions (`tools/list`) for the `MosynMCP` server.

use serde_json::{json, Value};

/// Returns the JSON array of all 49 MCP tool definitions exposed by `MosynMCP`.
pub fn tool_definitions() -> Value {
    Value::Array(vec![
        // --- Project ---
        json!({
            "name": "create_project",
            "description": "Create a new Mosyn Studio composition in memory and optionally save it as a .dmproj bundle.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "Project title." },
                    "width": { "type": "integer", "minimum": 64, "maximum": 7680, "default": 1920 },
                    "height": { "type": "integer", "minimum": 64, "maximum": 4320, "default": 1080 },
                    "fps": { "type": "number", "minimum": 1, "maximum": 240, "default": 30 },
                    "duration_ms": { "type": "integer", "minimum": 100, "maximum": 86400000, "default": 10000 },
                    "background": { "type": "string", "description": "Background color (#RRGGBB, #RRGGBBAA, or rgba(r,g,b,a)).", "default": "#000000FF" },
                    "auto_duration": { "type": "boolean", "default": true },
                    "save_path": { "type": "string", "description": "Optional .dmproj output path. When --root is unset, relative filenames or omitting save_path automatically save into the shared default projects folder (<Documents>/Mosyn Studio/Projects)." },
                    "auto_save": { "type": "boolean", "description": "Automatically atomic-save mutations to save_path for Live Sync (default: true, or MOSYN_AUTO_SAVE env)." },
                    "overwrite": { "type": "boolean", "default": false }
                },
                "required": ["title"]
            }
        }),
        json!({
            "name": "open_project",
            "description": "Open an existing .dmproj project bundle into the active MCP session.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Path to .dmproj bundle." },
                    "auto_save": { "type": "boolean", "description": "Automatically atomic-save mutations back to this .dmproj for Live Sync (default: true, or MOSYN_AUTO_SAVE env)." }
                },
                "required": ["path"]
            }
        }),
        json!({
            "name": "save_project",
            "description": "Save the active composition as a .dmproj bundle (bundles used fonts automatically).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Optional target .dmproj path (defaults to active bundle path, or shared default projects folder when --root is unset)." },
                    "overwrite": { "type": "boolean", "default": false }
                }
            }
        }),
        json!({
            "name": "get_scene_info",
            "description": "Return metadata for the active scene (dimensions, FPS, duration, background, bookmarks, layer count).",
            "inputSchema": {
                "type": "object",
                "properties": {}
            }
        }),
        json!({
            "name": "list_layers",
            "description": "List all layers in strict Z-order (index 0 = frontmost/top row).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "include_nested": { "type": "boolean", "default": true }
                }
            }
        }),
        // --- Template XML ---
        json!({
            "name": "import_xml_template",
            "description": "Load a safe Open XML template (<mosyn-template version='1'>) as the active project.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Path to .xml template file." },
                    "xml": { "type": "string", "description": "Inline XML template string (alternative to path)." }
                }
            }
        }),
        json!({
            "name": "export_xml_template",
            "description": "Export the active scene to an Open XML template (.xml file or returned string).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Optional output .xml path. Omit to return XML inline." },
                    "overwrite": { "type": "boolean", "default": false }
                }
            }
        }),
        // --- Layers & Grouping ---
        json!({
            "name": "update_scene",
            "description": "Update active scene metadata (title, dimensions, fps, duration_ms, auto_duration, background, thumbnail_time_ms) and manage timeline bookmarks.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "width": { "type": "integer", "minimum": 64, "maximum": 7680 },
                    "height": { "type": "integer", "minimum": 64, "maximum": 4320 },
                    "export_width": { "type": "integer", "minimum": 64, "maximum": 7680 },
                    "export_height": { "type": "integer", "minimum": 64, "maximum": 4320 },
                    "fps": { "type": "number", "minimum": 1, "maximum": 240 },
                    "duration_ms": { "type": "integer", "minimum": 100, "maximum": 86400000 },
                    "auto_duration": { "type": "boolean" },
                    "background": { "type": "string", "description": "Background color (#RRGGBB, #RRGGBBAA, or rgba(r,g,b,a))." },
                    "thumbnail_time_ms": { "type": "integer", "minimum": 0 },
                    "add_bookmarks": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "time_ms": { "type": "integer", "minimum": 0 },
                                "label": { "type": "string" }
                            },
                            "required": ["time_ms", "label"]
                        }
                    },
                    "remove_bookmark_times": { "type": "array", "items": { "type": "integer" } },
                    "clear_bookmarks": { "type": "boolean" }
                }
            }
        }),
        json!({
            "name": "get_layer",
            "description": "Return a detailed snapshot of a single layer (root or nested group) including transform (+ animation flags), fill/gradient/media, edge styles, shape params, text, audio, camera, and effects with current parameter values.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "layer_id": { "type": "integer" }
                },
                "required": ["layer_id"]
            }
        }),
        json!({
            "name": "batch_ops",
            "description": "Execute multiple MCP tool calls sequentially in a single round-trip while deferring auto-save to once at the end for maximum speed. Nested batch_ops calls are rejected.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "ops": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": 200,
                        "items": {
                            "type": "object",
                            "properties": {
                                "tool": { "type": "string", "description": "MCP tool name to execute." },
                                "args": { "type": "object", "description": "Arguments object passed to that tool." }
                            },
                            "required": ["tool"]
                        }
                    },
                    "stop_on_error": { "type": "boolean", "default": true }
                },
                "required": ["ops"]
            }
        }),
        json!({
            "name": "probe_media",
            "description": "Inspect media/audio metadata (width, height, duration_ms, fps, codecs, sample_rate, has_video, has_audio) before importing onto the timeline.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Path to video, image, or audio file." }
                },
                "required": ["path"]
            }
        }),
        json!({
            "name": "add_layer",
            "description": "Add a layer (shape, text, media, audio, null, camera) at the top (frontmost) or specified Z-order index. Audio layers are automatically probed for duration when end_ms is omitted.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "layer_type": { "type": "string", "enum": ["shape", "text", "media", "audio", "null", "camera"] },
                    "label": { "type": "string" },
                    "shape_kind": { "type": "string", "description": "LiveShapeKind for shape layers (e.g. rect, round_rect, circle, ellipse, star, arrow, ...)." },
                    "text": { "type": "string", "description": "Initial text content for text layers." },
                    "media_path": { "type": "string", "description": "Source media/audio file path for media or audio layers." },
                    "media_fill_mode": { "type": "string", "enum": ["stretch", "fit", "fill"], "description": "Crop/scaling mode for media fills (default: fill)." },
                    "gain": { "type": "number", "minimum": 0, "maximum": 4, "description": "Initial audio gain (default: 1.0)." },
                    "fade_in_ms": { "type": "integer", "minimum": 0, "description": "Initial audio fade-in duration in ms." },
                    "fade_out_ms": { "type": "integer", "minimum": 0, "description": "Initial audio fade-out duration in ms." },
                    "start_ms": { "type": "integer", "default": 0 },
                    "end_ms": { "type": "integer" },
                    "index": { "type": "integer", "minimum": 0, "description": "Insert index (0 = frontmost). Defaults to 0." }
                },
                "required": ["layer_type"]
            }
        }),
        json!({
            "name": "update_layer",
            "description": "Update basic properties of a layer (label, hidden, timing, tag, parent).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "layer_id": { "type": "integer" },
                    "label": { "type": "string" },
                    "hidden": { "type": "boolean" },
                    "start_ms": { "type": "integer" },
                    "end_ms": { "type": "integer" },
                    "in_ms": { "type": "integer" },
                    "out_ms": { "type": "integer" },
                    "loop_media": { "type": "boolean" },
                    "tag": { "type": "string" },
                    "parent_id": { "type": ["integer", "null"], "description": "Parent layer ID within the same scene scope (root or same nested group), or null to unparent." }
                },
                "required": ["layer_id"]
            }
        }),
        json!({
            "name": "delete_layers",
            "description": "Delete one or more layers by ID.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "layer_ids": { "type": "array", "items": { "type": "integer" }, "minItems": 1 }
                },
                "required": ["layer_ids"]
            }
        }),
        json!({
            "name": "duplicate_layers",
            "description": "Duplicate one or more layers atomically right above their originals.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "layer_ids": { "type": "array", "items": { "type": "integer" }, "minItems": 1 }
                },
                "required": ["layer_ids"]
            }
        }),
        json!({
            "name": "reorder_layer",
            "description": "Move a layer to a new Z-order index (0 = frontmost).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "layer_id": { "type": "integer" },
                    "to_index": { "type": "integer", "minimum": 0 }
                },
                "required": ["layer_id", "to_index"]
            }
        }),
        json!({
            "name": "group_layers",
            "description": "Group layers into an isolated container (normal, mask, or exclude).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "layer_ids": { "type": "array", "items": { "type": "integer" }, "minItems": 1 },
                    "mode": { "type": "string", "enum": ["normal", "mask", "exclude"], "default": "normal" },
                    "label": { "type": "string" }
                },
                "required": ["layer_ids"]
            }
        }),
        json!({
            "name": "ungroup_layer",
            "description": "Ungroup a group container layer back into the root scene preserving Z-order.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "group_id": { "type": "integer" }
                },
                "required": ["group_id"]
            }
        }),
        // --- Animation & Style ---
        json!({
            "name": "set_camera",
            "description": "Configure camera_properties (camera_type, fov, Depth-of-Field, and fog) on a camera layer. Only provided fields are updated.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "layer_id": { "type": "integer" },
                    "camera_type": { "type": "string", "enum": ["perspective", "orthographic"] },
                    "fov": { "type": "number", "minimum": 10, "maximum": 140 },
                    "focus_blur_enabled": { "type": "boolean" },
                    "focus_blur_strength": { "type": "number", "minimum": 0 },
                    "focus_depth_of_field": { "type": "number", "minimum": 1 },
                    "focus_distance": { "type": "number", "minimum": 0 },
                    "fog_enabled": { "type": "boolean" },
                    "fog_color": { "type": "string", "description": "Fog color (#RRGGBB, #RRGGBBAA, or rgba(r,g,b,a))." },
                    "fog_near_z": { "type": "number" },
                    "fog_far_z": { "type": "number" }
                },
                "required": ["layer_id"]
            }
        }),
        json!({
            "name": "set_transform",
            "description": "Set constant transform values on a layer (location, pivot, scale, orientation, size, rotation, opacity, skew).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "layer_id": { "type": "integer" },
                    "location": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 3 },
                    "pivot": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
                    "scale": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
                    "orientation": { "type": "number" },
                    "size": { "type": "number" },
                    "rotation": { "type": "number" },
                    "opacity": { "type": "number", "minimum": 0, "maximum": 1 },
                    "skew": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 }
                },
                "required": ["layer_id"]
            }
        }),
        json!({
            "name": "set_keyframe",
            "description": "Insert or update a keyframe on a layer transform/fill/text property OR an effect parameter (via instance_id + param, or property='effect:<instance_id>:<param>').",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "layer_id": { "type": "integer" },
                    "property": {
                        "type": "string",
                        "description": "Built-in property name (location, pivot, scale, orientation, size, rotation, opacity, skew, fill_color, text_size, text_color, text_line_height, text_tracking, typewriter_start, typewriter_end) or 'effect:<instance_id>:<param>'."
                    },
                    "instance_id": { "type": "integer", "description": "Optional effect instance ID to keyframe an effect parameter directly." },
                    "param": { "type": "string", "description": "Optional effect parameter name (used with instance_id)." },
                    "time_ms": { "type": "number", "description": "Timestamp in time_space (default local_ms relative to layer start_ms)." },
                    "time_space": { "type": "string", "enum": ["local_ms", "project_ms"], "default": "local_ms" },
                    "value": { "description": "Number, [x,y], [x,y,z], or color string (#RRGGBBAA / rgba(...))." },
                    "easing": { "description": "Easing name (linear, ease_in, ease_out, ease_in_out) or object matching dm-core Easing." }
                },
                "required": ["layer_id", "time_ms", "value"]
            }
        }),
        json!({
            "name": "keyframe_effect_param",
            "description": "Insert or update a keyframe on a specific effect instance parameter (safe when a layer has multiple instances of the same effect).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "layer_id": { "type": "integer" },
                    "instance_id": { "type": "integer" },
                    "param": { "type": "string" },
                    "time_ms": { "type": "number" },
                    "time_space": { "type": "string", "enum": ["local_ms", "project_ms"], "default": "local_ms" },
                    "value": { "description": "Number, [x,y], [x,y,z], [x,y,z,w], or color string (#RRGGBBAA / rgba(...))." },
                    "easing": { "description": "Easing name (linear, ease_in, ease_out, ease_in_out) or object matching dm-core Easing." }
                },
                "required": ["layer_id", "instance_id", "param", "time_ms", "value"]
            }
        }),
        json!({
            "name": "batch_keyframes",
            "description": "Atomically validate and apply multiple transform, style, text, or effect keyframes in a single undo/redo step. Rejects the entire batch with the failing entry index if any entry is invalid.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "time_space": {
                        "type": "string",
                        "enum": ["project_ms", "local_ms"],
                        "description": "Explicit time coordinate system for all entries in this batch."
                    },
                    "keyframes": {
                        "type": "array",
                        "minItems": 1,
                        "items": {
                            "type": "object",
                            "properties": {
                                "layer_id": { "type": "integer" },
                                "property": { "type": "string", "description": "Property name or 'effect:<instance_id>:<param>'." },
                                "instance_id": { "type": "integer" },
                                "param": { "type": "string" },
                                "time_ms": { "type": "number" },
                                "value": {},
                                "easing": {}
                            },
                            "required": ["layer_id", "time_ms", "value"]
                        }
                    }
                },
                "required": ["time_space", "keyframes"]
            }
        }),
        json!({
            "name": "get_keyframes",
            "description": "Inspect all keyframes (transform, fill, text, and effect parameters) for a layer or the whole project.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "layer_id": { "type": "integer", "description": "Optional layer filter (includes nested groups)." },
                    "property": { "type": "string", "description": "Optional property filter (or 'effect:<instance_id>:<param>')." },
                    "instance_id": { "type": "integer", "description": "Optional effect instance filter." },
                    "param": { "type": "string", "description": "Optional effect parameter filter." }
                }
            }
        }),
        json!({
            "name": "remove_keyframe",
            "description": "Remove a keyframe by index or nearest timestamp from a layer property or effect parameter.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "layer_id": { "type": "integer" },
                    "property": { "type": "string" },
                    "instance_id": { "type": "integer" },
                    "param": { "type": "string" },
                    "index": { "type": "integer", "minimum": 0 },
                    "time_ms": { "type": "number" },
                    "time_space": { "type": "string", "enum": ["local_ms", "project_ms"], "default": "local_ms" }
                },
                "required": ["layer_id"]
            }
        }),
        json!({
            "name": "measure_text",
            "description": "Measure a text layer (or inline text/font) using real font outlines, returning line_box, glyph_bounds, baseline_offset, and visual_center_offset for accurate visual centering.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "layer_id": { "type": "integer", "description": "Text layer ID to measure (supports nested groups and bundled fonts)." },
                    "time_ms": { "type": "number", "description": "Local evaluation time for animated text properties (default 0)." },
                    "text": { "type": "string", "description": "Optional text override (or inline text when layer_id is omitted)." },
                    "font_family": { "type": "string", "description": "Optional font family override." },
                    "font_style": { "type": "string", "description": "Optional font style override." },
                    "size": { "type": "number", "minimum": 1, "description": "Optional font size override." }
                }
            }
        }),
        json!({
            "name": "set_text",
            "description": "Update text content and typography settings on a text layer. Setting 'color' also updates fill_color when fill_type is color/none so the change renders immediately (gradient/media fills are preserved; use set_fill_or_blend to override fill mode).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "layer_id": { "type": "integer" },
                    "content": { "type": "string" },
                    "font_family": { "type": "string" },
                    "font_style": { "type": "string" },
                    "size": { "type": "number", "minimum": 1 },
                    "color": { "type": "string" },
                    "align": { "type": "string", "enum": ["left", "center", "right", "justify"] },
                    "v_align": { "type": "string", "enum": ["top", "middle", "bottom"] },
                    "box_mode": { "type": "string", "enum": ["auto_width", "paragraph_box"] },
                    "box_width": { "type": "number" },
                    "case_transform": { "type": "string", "enum": ["none", "uppercase", "lowercase", "title_case"] },
                    "line_spacing": { "type": "number" },
                    "letter_spacing": { "type": "number" },
                    "word_spacing": { "type": "number" },
                    "bg_highlight_enabled": { "type": "boolean" },
                    "bg_highlight_color": { "type": "string" },
                    "bg_highlight_pad_x": { "type": "number", "minimum": 0 },
                    "bg_highlight_pad_y": { "type": "number", "minimum": 0 },
                    "bg_highlight_radius": { "type": "number", "minimum": 0 },
                    "typewriter_enabled": { "type": "boolean" },
                    "typewriter_unit": { "type": "string", "enum": ["character", "word"] },
                    "typewriter_start": { "type": "number", "minimum": 0, "maximum": 1 },
                    "typewriter_end": { "type": "number", "minimum": 0, "maximum": 1 }
                },
                "required": ["layer_id"]
            }
        }),
        json!({
            "name": "set_fill_or_blend",
            "description": "Set fill type/color/media crop mode and blending mode (29 modes) or clipping mask on a layer. For text layers with fill_type=color, fill_color overrides and syncs text color; use this tool when switching away from gradient/media fills.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "layer_id": { "type": "integer" },
                    "fill_type": { "type": "string", "enum": ["none", "color", "media", "gradient", "intrinsic"] },
                    "fill_color": { "type": "string" },
                    "media_fill_mode": { "type": "string", "enum": ["stretch", "fit", "fill"] },
                    "blending_mode": { "type": "string" },
                    "clipping_mask": { "type": "boolean" }
                },
                "required": ["layer_id"]
            }
        }),
        json!({
            "name": "set_audio",
            "description": "Configure audio gain (or mute), fade_in_ms, fade_out_ms, in_ms, out_ms, and loop_media on an audio or media layer in one undo step.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "layer_id": { "type": "integer" },
                    "gain": { "type": "number", "minimum": 0, "maximum": 4 },
                    "muted": { "type": "boolean", "description": "When true sets gain=0; when false restores gain=1 if currently silent." },
                    "fade_in_ms": { "type": "integer", "minimum": 0 },
                    "fade_out_ms": { "type": "integer", "minimum": 0 },
                    "in_ms": { "type": "integer", "minimum": 0 },
                    "out_ms": { "type": "integer", "minimum": 0 },
                    "loop_media": { "type": "boolean" }
                },
                "required": ["layer_id"]
            }
        }),
        json!({
            "name": "set_edge_style",
            "description": "Configure stroke, drop_shadow, and/or glow edge decorations on a layer in one undo step.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "layer_id": { "type": "integer" },
                    "stroke": {
                        "type": ["object", "null"],
                        "properties": {
                            "enabled": { "type": "boolean" },
                            "color": { "type": "string" },
                            "alpha": { "type": "number", "minimum": 0, "maximum": 1 },
                            "size": { "type": "number", "minimum": 0 },
                            "hardness": { "type": "number", "minimum": 0, "maximum": 1 },
                            "offset": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
                            "direction": { "type": "string", "enum": ["inner", "center", "outer"] },
                            "cap": { "type": "string", "enum": ["butt", "round", "square"] },
                            "join": { "type": "string", "enum": ["miter", "round", "bevel"] }
                        }
                    },
                    "drop_shadow": {
                        "type": ["object", "null"],
                        "properties": {
                            "enabled": { "type": "boolean" },
                            "color": { "type": "string" },
                            "alpha": { "type": "number", "minimum": 0, "maximum": 1 },
                            "size": { "type": "number", "minimum": 0 },
                            "hardness": { "type": "number", "minimum": 0, "maximum": 1 },
                            "offset": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 }
                        }
                    },
                    "glow": {
                        "type": ["object", "null"],
                        "properties": {
                            "enabled": { "type": "boolean" },
                            "color": { "type": "string" },
                            "alpha": { "type": "number", "minimum": 0, "maximum": 1 },
                            "size": { "type": "number", "minimum": 0 },
                            "hardness": { "type": "number", "minimum": 0, "maximum": 1 }
                        }
                    }
                },
                "required": ["layer_id"]
            }
        }),
        json!({
            "name": "set_gradient",
            "description": "Configure gradient fill (linear, radial, or sweep) with start/end points and color stops on a layer. Automatically sets fill_type='gradient' unless activate=false.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "layer_id": { "type": "integer" },
                    "gradient_type": { "type": "string", "enum": ["linear", "radial", "sweep"], "default": "linear" },
                    "start": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
                    "end": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
                    "stops": {
                        "type": "array",
                        "minItems": 2,
                        "items": {
                            "type": "object",
                            "properties": {
                                "offset": { "type": "number", "minimum": 0, "maximum": 1 },
                                "color": { "type": "string" }
                            },
                            "required": ["offset", "color"]
                        }
                    },
                    "activate": { "type": "boolean", "default": true }
                },
                "required": ["layer_id"]
            }
        }),
        json!({
            "name": "set_shape_params",
            "description": "Set LiveShape kind and/or parametric values (e.g. radius, sides, points, inner_radius, start_angle, sweep_angle, thickness, skew, shaft_height, head_len) on a shape layer.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "layer_id": { "type": "integer" },
                    "shape_kind": { "type": "string" },
                    "params": {
                        "type": "object",
                        "additionalProperties": { "type": "number" }
                    },
                    "replace": { "type": "boolean", "default": false, "description": "When true, clears existing shape params before applying new ones." }
                },
                "required": ["layer_id"]
            }
        }),
        json!({
            "name": "list_fonts",
            "description": "List available built-in SIL OFL 1.1 and imported fonts.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "category": { "type": "string" }
                }
            }
        }),
        // --- Effects ---
        json!({
            "name": "list_effects",
            "description": "List or search the 80 data-driven visual effects loaded from EffectRegistry, including parameter metadata (name, min, max, default, unit, animatable).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "category": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "add_effect",
            "description": "Attach an effect from EffectRegistry to a layer with default parameters (optionally overriding params).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "layer_id": { "type": "integer" },
                    "effect_id": { "type": "string" },
                    "enabled": { "type": "boolean", "default": true },
                    "params": { "type": "object" }
                },
                "required": ["layer_id", "effect_id"]
            }
        }),
        json!({
            "name": "update_effect_param",
            "description": "Update a parameter value or enabled state of an effect instance on a layer.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "layer_id": { "type": "integer" },
                    "instance_id": { "type": "integer" },
                    "enabled": { "type": "boolean" },
                    "param": { "type": "string" },
                    "value": {}
                },
                "required": ["layer_id", "instance_id"]
            }
        }),
        json!({
            "name": "remove_effect",
            "description": "Remove an effect instance from a layer.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "layer_id": { "type": "integer" },
                    "instance_id": { "type": "integer" }
                },
                "required": ["layer_id", "instance_id"]
            }
        }),
        // --- History & Portable Assets ---
        json!({
            "name": "undo",
            "description": "Undo one or more recent edit commands (including atomic batch_keyframes) on the active project.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "steps": { "type": "integer", "minimum": 1, "maximum": 200, "default": 1 }
                }
            }
        }),
        json!({
            "name": "redo",
            "description": "Redo one or more previously undone edit commands on the active project.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "steps": { "type": "integer", "minimum": 1, "maximum": 200, "default": 1 }
                }
            }
        }),
        json!({
            "name": "collect_project_assets",
            "description": "Collect and bundle all reachable media (images, video, audio) and fonts (including inside nested groups) into portable relative paths under <project_dir>/assets/.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project_dir": { "type": "string", "description": "Optional target project directory (defaults to parent directory of the active .dmproj)." },
                    "bundle_fonts": { "type": "boolean", "default": true },
                    "save": { "type": "boolean", "default": true, "description": "Save the active .dmproj bundle after rewriting relative paths." }
                }
            }
        }),
        // --- Render & Export ---
        json!({
            "name": "render_preview_frame",
            "description": "Render a single preview PNG frame at time_ms using headless OffscreenRenderer so an agent can inspect the visual output. Set return_image=true to include an inline base64 PNG image content block.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "time_ms": { "type": "number", "default": 0 },
                    "output_path": { "type": "string", "description": "Destination .png file path." },
                    "width": { "type": "integer", "minimum": 16, "maximum": 3840 },
                    "height": { "type": "integer", "minimum": 16, "maximum": 2160 },
                    "return_image": { "type": "boolean", "default": false },
                    "overwrite": { "type": "boolean", "default": false }
                },
                "required": ["output_path"]
            }
        }),
        json!({
            "name": "render_filmstrip",
            "description": "Render up to 16 timestamps into a single tiled PNG contact sheet so an agent can visually verify an entire animation in one call.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "output_path": { "type": "string", "description": "Destination .png file path." },
                    "times_ms": { "type": "array", "items": { "type": "number", "minimum": 0 }, "minItems": 1, "maxItems": 16 },
                    "cols": { "type": "integer", "minimum": 1, "maximum": 8 },
                    "cell_width": { "type": "integer", "minimum": 32, "maximum": 1280, "default": 320 },
                    "cell_height": { "type": "integer", "minimum": 32, "maximum": 720, "default": 180 },
                    "transparent": { "type": "boolean", "default": false },
                    "return_image": { "type": "boolean", "default": false },
                    "overwrite": { "type": "boolean", "default": false }
                },
                "required": ["output_path", "times_ms"]
            }
        }),
        json!({
            "name": "export_frame_png",
            "description": "Render a single frame at time_ms as a straight sRGB RGBA8 PNG (with optional transparent background to avoid dark fringes).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "output_path": { "type": "string", "description": "Destination .png file path." },
                    "time_ms": { "type": "number", "default": 0 },
                    "width": { "type": "integer", "minimum": 16, "maximum": 3840 },
                    "height": { "type": "integer", "minimum": 16, "maximum": 2160 },
                    "transparent": { "type": "boolean", "default": false, "description": "Ignore scene background and export with straight alpha transparency." },
                    "return_image": { "type": "boolean", "default": false },
                    "overwrite": { "type": "boolean", "default": false }
                },
                "required": ["output_path"]
            }
        }),
        json!({
            "name": "split_layer",
            "description": "Split a layer (root or nested inside a group) into two trimmed layers at time_ms in a single undo/redo step.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "layer_id": { "type": "integer" },
                    "time_ms": { "type": "number", "description": "Split timestamp in time_space (default project_ms)." },
                    "time_space": { "type": "string", "enum": ["project_ms", "local_ms"], "default": "project_ms" }
                },
                "required": ["layer_id", "time_ms"]
            }
        }),
        json!({
            "name": "list_presets",
            "description": "List saved JSON effect presets from the app presets folder (%LOCALAPPDATA%/Mosyn/presets) or an optional custom directory.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "dir": { "type": "string", "description": "Optional custom presets directory." }
                }
            }
        }),
        json!({
            "name": "apply_effect_preset",
            "description": "Load a JSON effect preset (by preset_id, name, or explicit path) and append its effect stack to a layer in a single undo/redo step.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "layer_id": { "type": "integer" },
                    "preset_id": { "type": "string", "description": "Preset id field to match in the presets directory." },
                    "name": { "type": "string", "description": "Preset display name to match (case-insensitive)." },
                    "path": { "type": "string", "description": "Explicit .json preset file path." },
                    "dir": { "type": "string", "description": "Optional custom presets directory when looking up by preset_id or name." }
                },
                "required": ["layer_id"]
            }
        }),
        json!({
            "name": "save_preset",
            "description": "Save a layer's current effect stack as a reusable JSON effect preset.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "layer_id": { "type": "integer" },
                    "name": { "type": "string" },
                    "preset_id": { "type": "string", "description": "Optional preset id slug (defaults to slugified name)." },
                    "dir": { "type": "string", "description": "Optional custom presets directory." },
                    "overwrite": { "type": "boolean", "default": false }
                },
                "required": ["layer_id", "name"]
            }
        }),
        json!({
            "name": "delete_preset",
            "description": "Delete a saved JSON effect preset by preset_id, name, or explicit path.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "preset_id": { "type": "string" },
                    "name": { "type": "string" },
                    "path": { "type": "string" },
                    "dir": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "export_media",
            "description": "Export the active composition via FFmpeg sidecar (mp4, webm, gif, png_sequence, m4a).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "format": { "type": "string", "enum": ["mp4", "webm", "gif", "png_sequence", "m4a"] },
                    "output_path": { "type": "string" },
                    "width": { "type": "integer", "minimum": 16, "maximum": 3840 },
                    "height": { "type": "integer", "minimum": 16, "maximum": 2160 },
                    "fps": { "type": "number", "minimum": 1, "maximum": 120 },
                    "crf": { "type": "integer", "minimum": 12, "maximum": 50, "default": 23 },
                    "bitrate_kbps": { "type": "integer", "minimum": 64, "maximum": 512, "default": 192 },
                    "overwrite": { "type": "boolean", "default": false }
                },
                "required": ["format", "output_path"]
            }
        })
    ])
}
