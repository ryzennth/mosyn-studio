use std::fs;
use std::io::Cursor;

use dm_mcp::{McpServer, PathPolicy, MCP_PROTOCOL_VERSION};
use serde_json::{json, Value};
use tempfile::TempDir;

fn call_json(server: &mut McpServer, req: Value) -> Value {
    let line = serde_json::to_string(&req).expect("serialize request");
    server
        .handle_json_line(&line)
        .expect("expected JSON-RPC response")
}

#[test]
fn mcp_full_lifecycle_create_edit_animate_effect_xml_and_render() {
    let dir = TempDir::new().expect("tempdir");
    let policy = PathPolicy::confined_to(dir.path()).expect("confined policy");
    let mut server = McpServer::new(policy);

    // 1. initialize + notifications/initialized
    let init = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": MCP_PROTOCOL_VERSION, "capabilities": {}, "clientInfo": { "name": "test", "version": "1.0" } }
        }),
    );
    assert_eq!(init["result"]["protocolVersion"], MCP_PROTOCOL_VERSION);
    assert_eq!(init["result"]["serverInfo"]["name"], "mosyn-mcp");

    let notif = server.handle_json_line(
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
    );
    assert!(notif.is_none(), "notification must not emit a response");

    // 2. tools/list
    let tools_resp = call_json(
        &mut server,
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
    );
    let tools = tools_resp["result"]["tools"].as_array().expect("tools array");
    assert_eq!(tools.len(), 49, "expected 49 MCP tools (38 prior + 11 Stage 3 tools)");
    for expected in [
        "create_project",
        "open_project",
        "save_project",
        "update_scene",
        "get_scene_info",
        "list_layers",
        "get_layer",
        "batch_ops",
        "probe_media",
        "import_xml_template",
        "export_xml_template",
        "add_layer",
        "update_layer",
        "delete_layers",
        "duplicate_layers",
        "reorder_layer",
        "group_layers",
        "ungroup_layer",
        "set_transform",
        "set_camera",
        "set_keyframe",
        "keyframe_effect_param",
        "batch_keyframes",
        "get_keyframes",
        "remove_keyframe",
        "measure_text",
        "set_text",
        "set_fill_or_blend",
        "set_audio",
        "set_edge_style",
        "set_gradient",
        "set_shape_params",
        "list_fonts",
        "list_effects",
        "add_effect",
        "update_effect_param",
        "remove_effect",
        "undo",
        "redo",
        "collect_project_assets",
        "render_preview_frame",
        "render_filmstrip",
        "export_frame_png",
        "split_layer",
        "list_presets",
        "apply_effect_preset",
        "save_preset",
        "delete_preset",
        "export_media",
    ] {
        assert!(
            tools.iter().any(|t| t["name"] == expected),
            "missing MCP tool '{expected}'"
        );
    }

    // 3. create_project
    let bundle_path = dir.path().join("mcp_demo.dmproj");
    let created = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "create_project",
                "arguments": {
                    "title": "MCP Integration Demo",
                    "width": 320,
                    "height": 180,
                    "fps": 30,
                    "duration_ms": 3000,
                    "background": "#101420FF",
                    "save_path": bundle_path.display().to_string()
                }
            }
        }),
    );
    assert_eq!(created["result"]["isError"], false, "create failed: {created}");
    assert!(bundle_path.exists());

    // 4. add_layer (shape)
    let added = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "add_layer",
                "arguments": {
                    "layer_type": "shape",
                    "label": "Hero Star",
                    "shape_kind": "star",
                    "start_ms": 0,
                    "end_ms": 3000
                }
            }
        }),
    );
    assert_eq!(added["result"]["isError"], false, "add_layer failed: {added}");
    let layer_payload: Value =
        serde_json::from_str(added["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let layer_id = layer_payload["id"].as_u64().expect("layer id");

    // 5. set_keyframe
    let kf = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "set_keyframe",
                "arguments": {
                    "layer_id": layer_id,
                    "property": "rotation",
                    "time_ms": 500,
                    "value": 90.0,
                    "easing": "ease_in_out"
                }
            }
        }),
    );
    assert_eq!(kf["result"]["isError"], false, "set_keyframe failed: {kf}");

    // 6. list_effects + add_effect
    let fx_list = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": {
                "name": "list_effects",
                "arguments": { "query": "exposure" }
            }
        }),
    );
    assert_eq!(fx_list["result"]["isError"], false);
    let fx_json: Value =
        serde_json::from_str(fx_list["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!(fx_json["count"].as_u64().unwrap() >= 1);

    let add_fx = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "tools/call",
            "params": {
                "name": "add_effect",
                "arguments": {
                    "layer_id": layer_id,
                    "effect_id": "color_exposure",
                    "params": { "exposure": 0.4 }
                }
            }
        }),
    );
    assert_eq!(add_fx["result"]["isError"], false, "add_effect failed: {add_fx}");

    // 7. export_xml_template
    let xml_path = dir.path().join("demo.xml");
    let exp_xml = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "tools/call",
            "params": {
                "name": "export_xml_template",
                "arguments": {
                    "path": xml_path.display().to_string()
                }
            }
        }),
    );
    assert_eq!(exp_xml["result"]["isError"], false, "export_xml failed: {exp_xml}");
    let xml_text = fs::read_to_string(&xml_path).expect("read exported xml");
    assert!(xml_text.contains("<mosyn-template version=\"1\">"));
    assert!(xml_text.contains("Hero Star"));
    assert!(xml_text.contains("color_exposure"));

    // 8. overwrite protection check
    let blocked_overwrite = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "tools/call",
            "params": {
                "name": "export_xml_template",
                "arguments": { "path": xml_path.display().to_string() }
            }
        }),
    );
    assert_eq!(blocked_overwrite["result"]["isError"], true);

    // 9. path traversal check
    let blocked_traversal = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": {
                "name": "export_xml_template",
                "arguments": { "path": "../escape.xml" }
            }
        }),
    );
    assert_eq!(blocked_traversal["result"]["isError"], true);

    // 10. render_preview_frame (headless GPU / software adapter)
    let png_path = dir.path().join("preview.png");
    let rendered = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": {
                "name": "render_preview_frame",
                "arguments": {
                    "time_ms": 500,
                    "output_path": png_path.display().to_string(),
                    "width": 320,
                    "height": 180
                }
            }
        }),
    );
    assert_eq!(rendered["result"]["isError"], false, "render_preview_frame failed: {rendered}");
    let png_bytes = fs::read(&png_path).expect("read preview png");
    assert!(png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "output is not a valid PNG");
    assert!(png_bytes.len() > 100);
}

#[test]
fn mcp_stdio_roundtrip_writes_only_jsonrpc_to_stdout() {
    let mut server = McpServer::new(PathPolicy::unrestricted());
    let input = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#, "\n",
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#, "\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#, "\n",
    );
    let mut output = Vec::new();
    server
        .serve_stdio(Cursor::new(input.as_bytes()), &mut output)
        .expect("serve_stdio");

    let text = String::from_utf8(output).expect("utf8 stdout");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "expected exactly 2 JSON-RPC responses (no notif reply)");
    for line in lines {
        let parsed: Value = serde_json::from_str(line).expect("valid json line");
        assert_eq!(parsed["jsonrpc"], "2.0");
    }
}

#[test]
fn mcp_auto_save_writes_atomically_on_mutations_and_respects_disable() {
    use dm_storage::load_bundle;

    let dir = TempDir::new().expect("tempdir");
    let bundle_path = dir.path().join("live_sync_test.dmproj");
    let policy = PathPolicy::confined_to(dir.path()).expect("confined policy");
    let mut server = McpServer::new(policy);

    // 1. Create project with auto_save enabled (default)
    let created = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "create_project",
                "arguments": {
                    "title": "Live Sync Demo",
                    "width": 1280,
                    "height": 720,
                    "fps": 30,
                    "duration_ms": 5000,
                    "save_path": bundle_path.display().to_string(),
                    "auto_save": true
                }
            }
        }),
    );
    assert_eq!(created["result"]["isError"], false);

    // 2. add_layer (text) -> must auto-save immediately to disk
    let added = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "add_layer",
                "arguments": { "layer_type": "text", "label": "Live Title", "text": "Hello" }
            }
        }),
    );
    assert_eq!(added["result"]["isError"], false);
    let add_payload: Value =
        serde_json::from_str(added["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(add_payload["auto_saved"], true);
    let layer_id = add_payload["id"].as_u64().unwrap();

    let disk_after_add = load_bundle(&bundle_path).expect("load after add_layer");
    assert_eq!(disk_after_add.scene.elements.len(), 1);
    assert_eq!(disk_after_add.scene.elements[0].label, "Live Title");

    // 3. set_text -> must auto-save updated text immediately
    let set_txt = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "set_text",
                "arguments": { "layer_id": layer_id, "content": "Live from MCP!" }
            }
        }),
    );
    assert_eq!(set_txt["result"]["isError"], false);
    let disk_after_text = load_bundle(&bundle_path).expect("load after set_text");
    assert_eq!(
        disk_after_text.scene.elements[0].text.as_ref().unwrap().content,
        "Live from MCP!"
    );

    // 4. add_effect -> must auto-save effect stack immediately
    let add_fx = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "add_effect",
                "arguments": { "layer_id": layer_id, "effect_id": "color_exposure", "params": { "exposure": 0.6 } }
            }
        }),
    );
    assert_eq!(add_fx["result"]["isError"], false);
    let disk_after_fx = load_bundle(&bundle_path).expect("load after add_effect");
    assert_eq!(disk_after_fx.scene.elements[0].effects.len(), 1);

    // 5. Disabling auto_save stops automatic disk writes
    server.set_auto_save(false);
    let muted_add = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "add_layer",
                "arguments": { "layer_type": "shape", "label": "Unsaved Shape" }
            }
        }),
    );
    assert_eq!(muted_add["result"]["isError"], false);
    let disk_unchanged = load_bundle(&bundle_path).expect("load after disabled auto_save");
    assert_eq!(disk_unchanged.scene.elements.len(), 1, "disk should not update when auto_save is false");
}

fn read_png_rgba_and_dims(path: &std::path::Path) -> (u32, u32, Vec<u8>) {
    let file = fs::File::open(path).expect("open png");
    let decoder = png::Decoder::new(std::io::BufReader::new(file));
    let mut reader = decoder.read_info().expect("read png info");
    let mut buf = vec![0_u8; reader.output_buffer_size().expect("buf size")];
    let info = reader.next_frame(&mut buf).expect("decode png frame");
    buf.truncate(info.buffer_size());
    (info.width, info.height, buf)
}

#[test]
fn mcp_bugfixes_media_png_mp4_grouped_font_color_late_audio_and_150ms_seq() {
    use dm_media::{extract_audio_pcm_f32, ffmpeg_available, ffprobe_available, hidden_command, preflight_ffmpeg, probe_media, ExportContainer};

    if !ffmpeg_available() || !ffprobe_available() {
        eprintln!("Skipping FFmpeg-dependent bugfix integration test.");
        return;
    }

    // 0. FFmpeg preflight check
    let pf = preflight_ffmpeg(ExportContainer::Mp4H264).expect("preflight mp4");
    assert!(pf.supports_rawvideo);
    assert!(pf.encoder_available);
    assert_eq!(pf.encoder_name, "libx264");

    let dir = TempDir::new().expect("tempdir");

    // Create a 160x160 transparent PNG with a solid red square in the center (80x80).
    let png_src = dir.path().join("badge.png");
    {
        let mut rgba = vec![0_u8; 160 * 160 * 4];
        for y in 40..120 {
            for x in 40..120 {
                let off = (y * 160 + x) * 4;
                rgba[off] = 255;
                rgba[off + 1] = 0;
                rgba[off + 2] = 0;
                rgba[off + 3] = 255;
            }
        }
        let f = fs::File::create(&png_src).unwrap();
        let mut enc = png::Encoder::new(std::io::BufWriter::new(f), 160, 160);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().unwrap();
        w.write_image_data(&rgba).unwrap();
    }

    // Create a 1s MP4 that is BLUE for 0..0.5s and GREEN for 0.5..1.0s.
    let mp4_src = dir.path().join("blue_green.mp4");
    let st = hidden_command("ffmpeg")
        .arg("-y").arg("-v").arg("error")
        .arg("-f").arg("lavfi").arg("-i").arg("color=c=blue:s=160x160:d=0.5:r=10")
        .arg("-f").arg("lavfi").arg("-i").arg("color=c=green:s=160x160:d=0.5:r=10")
        .arg("-filter_complex").arg("[0:v][1:v]concat=n=2:v=1:a=0[v]")
        .arg("-map").arg("[v]")
        .arg("-c:v").arg("libx264").arg("-pix_fmt").arg("yuv420p")
        .arg(&mp4_src)
        .status().expect("generate mp4");
    assert!(st.success());

    // === TEST 1: Transparent PNG + MP4 seek across save/reopen/XML ===
    {
        let mut srv = McpServer::new(PathPolicy::confined_to(dir.path()).unwrap());
        let proj = dir.path().join("media_test.dmproj");
        call_json(&mut srv, json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": "create_project", "arguments": {
                "title": "Media Test", "width": 320, "height": 320, "fps": 10, "duration_ms": 1000,
                "background": "#101018FF", "save_path": proj.display().to_string()
            }}
        }));
        let add_png = call_json(&mut srv, json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": { "name": "add_layer", "arguments": {
                "layer_type": "media", "label": "Red Badge", "media_path": png_src.display().to_string(),
                "start_ms": 0, "end_ms": 1000
            }}
        }));
        assert_eq!(add_png["result"]["isError"], false);

        let p_png = dir.path().join("frame_png.png");
        let r1 = call_json(&mut srv, json!({
            "jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": { "name": "render_preview_frame", "arguments": {
                "time_ms": 0, "output_path": p_png.display().to_string(), "width": 320, "height": 320, "overwrite": true
            }}
        }));
        assert_eq!(r1["result"]["isError"], false, "{r1}");
        let (w, h, buf) = read_png_rgba_and_dims(&p_png);
        assert_eq!((w, h), (320, 320));
        // Transparent outer edge of PNG inside the 200x200 quad must show dark background, NOT white!
        let edge_off = ((160 - 80) * 320 + (160 - 80)) * 4;
        assert!(buf[edge_off] < 60 && buf[edge_off + 1] < 60 && buf[edge_off + 2] < 80,
            "PNG transparent border must show dark bg, got {:?}", &buf[edge_off..edge_off + 4]);
        // Center of PNG must be RED, NOT white!
        let ctr_off = (160 * 320 + 160) * 4;
        assert!(buf[ctr_off] > 200 && buf[ctr_off + 1] < 40 && buf[ctr_off + 2] < 40,
            "PNG center must be red, got {:?}", &buf[ctr_off..ctr_off + 4]);

        // Replace with MP4 and check 2 timestamps (100ms=blue, 750ms=green)
        let mut srv2 = McpServer::new(PathPolicy::confined_to(dir.path()).unwrap());
        let proj_mp4 = dir.path().join("mp4_test.dmproj");
        call_json(&mut srv2, json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": "create_project", "arguments": {
                "title": "MP4 Test", "width": 320, "height": 320, "fps": 10, "duration_ms": 1000,
                "background": "#000000FF", "save_path": proj_mp4.display().to_string()
            }}
        }));
        call_json(&mut srv2, json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": { "name": "add_layer", "arguments": {
                "layer_type": "media", "label": "BG Video", "media_path": mp4_src.display().to_string(),
                "start_ms": 0, "end_ms": 1000
            }}
        }));
        let xml_path = dir.path().join("mp4_test.xml");
        call_json(&mut srv2, json!({
            "jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": { "name": "export_xml_template", "arguments": { "path": xml_path.display().to_string() }}
        }));

        // Reopen in a fresh MCP server via XML import to verify persistence across sessions!
        let mut srv3 = McpServer::new(PathPolicy::confined_to(dir.path()).unwrap());
        let imp = call_json(&mut srv3, json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": "import_xml_template", "arguments": { "path": xml_path.display().to_string() }}
        }));
        assert_eq!(imp["result"]["isError"], false, "{imp}");

        let f_blue = dir.path().join("mp4_t100.png");
        let f_green = dir.path().join("mp4_t750.png");
        call_json(&mut srv3, json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": { "name": "render_preview_frame", "arguments": {
                "time_ms": 100, "output_path": f_blue.display().to_string(), "width": 320, "height": 320, "overwrite": true
            }}
        }));
        call_json(&mut srv3, json!({
            "jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": { "name": "render_preview_frame", "arguments": {
                "time_ms": 750, "output_path": f_green.display().to_string(), "width": 320, "height": 320, "overwrite": true
            }}
        }));
        let (_, _, b_buf) = read_png_rgba_and_dims(&f_blue);
        let (_, _, g_buf) = read_png_rgba_and_dims(&f_green);
        let c = (160 * 320 + 160) * 4;
        assert!(b_buf[c + 2] > 180 && b_buf[c] < 60 && b_buf[c + 1] < 60,
            "MP4 t=100ms must be blue, got {:?}", &b_buf[c..c + 4]);
        assert!(g_buf[c + 1] > 100 && g_buf[c] < 60 && g_buf[c + 2] < 60,
            "MP4 t=750ms must be green, got {:?}", &g_buf[c..c + 4]);
    }

    // === TEST 2: Grouped non-default font bundled + set_text(color) visible immediately ===
    {
        let mut srv = McpServer::new(PathPolicy::confined_to(dir.path()).unwrap());
        let proj = dir.path().join("grouped_font.dmproj");
        call_json(&mut srv, json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": "create_project", "arguments": {
                "title": "Grouped Font", "width": 480, "height": 200, "fps": 30, "duration_ms": 2000,
                "background": "#000000FF", "save_path": proj.display().to_string()
            }}
        }));
        let added = call_json(&mut srv, json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": { "name": "add_layer", "arguments": {
                "layer_type": "text", "label": "Lime Title", "text": "HELLO"
            }}
        }));
        let tid = serde_json::from_str::<Value>(added["result"]["content"][0]["text"].as_str().unwrap()).unwrap()["id"].as_u64().unwrap();
        call_json(&mut srv, json!({
            "jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": { "name": "set_text", "arguments": {
                "layer_id": tid, "content": "██████", "font_family": "Playfair Display",
                "font_style": "Italic", "size": 120, "color": "#D1FC47FF"
            }}
        }));
        call_json(&mut srv, json!({
            "jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": { "name": "group_layers", "arguments": {
                "layer_ids": [tid], "mode": "normal", "label": "Title Group"
            }}
        }));
        let saved = call_json(&mut srv, json!({
            "jsonrpc": "2.0", "id": 5, "method": "tools/call",
            "params": { "name": "save_project", "arguments": {} }
        }));
        assert_eq!(saved["result"]["isError"], false);
        // Verify the actual `.dmproj` archive contains the bundled Playfair Display font
        // (whether added during `group_layers` auto-save or explicit `save_project`).
        let loaded_proj = dm_storage::load_bundle(&proj).expect("load grouped font bundle");
        let font_keys: Vec<&String> = loaded_proj
            .assets
            .keys()
            .filter(|k| k.starts_with("fonts/"))
            .collect();
        assert!(
            font_keys.iter().any(|k| k.to_lowercase().contains("playfair")),
            "expected Playfair Display font bundled inside .dmproj, got {font_keys:?}"
        );

        // Reopen in fresh process/server and verify lime #D1FC47 pixels render (NOT white!)
        let mut srv2 = McpServer::new(PathPolicy::confined_to(dir.path()).unwrap());
        call_json(&mut srv2, json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": "open_project", "arguments": { "path": proj.display().to_string() }}
        }));
        let out_png = dir.path().join("grouped_text.png");
        call_json(&mut srv2, json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": { "name": "render_preview_frame", "arguments": {
                "time_ms": 0, "output_path": out_png.display().to_string(), "width": 480, "height": 200, "overwrite": true
            }}
        }));
        let (_, _, t_buf) = read_png_rgba_and_dims(&out_png);
        let found_lime = t_buf.chunks_exact(4).any(|px| {
            px[0] > 160 && px[1] > 200 && px[2] < 120 && px[3] > 200
        });
        assert!(found_lime, "expected lime (#D1FC47) text pixels from set_text(color) inside group!");
    }

    // === TEST 3: 20s composition with 8s audio starting at 12,000ms stays full 20s ===
    {
        let wav_src = dir.path().join("tone_8s.wav");
        let st = hidden_command("ffmpeg")
            .arg("-y").arg("-v").arg("error")
            .arg("-f").arg("lavfi").arg("-i").arg("sine=frequency=440:duration=8:sample_rate=16000")
            .arg(&wav_src)
            .status().expect("generate 8s wav");
        assert!(st.success());

        let mut srv = McpServer::new(PathPolicy::confined_to(dir.path()).unwrap());
        call_json(&mut srv, json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": "create_project", "arguments": {
                "title": "Late Audio 20s", "width": 64, "height": 64, "fps": 5, "duration_ms": 20000,
                "auto_duration": false, "background": "#203040FF"
            }}
        }));
        call_json(&mut srv, json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": { "name": "add_layer", "arguments": {
                "layer_type": "shape", "label": "BG", "start_ms": 0, "end_ms": 20000
            }}
        }));
        call_json(&mut srv, json!({
            "jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": { "name": "add_layer", "arguments": {
                "layer_type": "audio", "label": "Late Tone", "media_path": wav_src.display().to_string(),
                "start_ms": 12000, "end_ms": 20000
            }}
        }));
        let out_mp4 = dir.path().join("late_audio_20s.mp4");
        let exp = call_json(&mut srv, json!({
            "jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": { "name": "export_media", "arguments": {
                "format": "mp4", "output_path": out_mp4.display().to_string(),
                "width": 64, "height": 64, "fps": 5, "overwrite": true
            }}
        }));
        assert_eq!(exp["result"]["isError"], false, "export 20s failed: {exp}");
        let meta = probe_media(&out_mp4).expect("probe 20s mp4");
        assert!(meta.duration_ms >= 19_800, "expected full ~20s MP4, got {} ms", meta.duration_ms);
        assert!(meta.has_audio);

        let pcm = extract_audio_pcm_f32(&out_mp4, 8000, 1).expect("extract pcm");
        let early = &pcm.samples[0..(8000 * 10).min(pcm.samples.len())];
        let late_start = (8000 * 13).min(pcm.samples.len());
        let late_end = (8000 * 19).min(pcm.samples.len());
        let late = &pcm.samples[late_start..late_end];
        let rms = |s: &[f32]| -> f32 {
            if s.is_empty() { return 0.0; }
            (s.iter().map(|v| v * v).sum::<f32>() / s.len() as f32).sqrt()
        };
        assert!(rms(early) < 0.005, "0-10s must be silent, got rms={}", rms(early));
        assert!(rms(late) > 0.05, "13-19s must contain tone, got rms={}", rms(late));
    }

    // === TEST 4: 150ms auto_duration=false @ 60fps png_sequence outputs EXACTLY 9 frames ===
    {
        let mut srv = McpServer::new(PathPolicy::confined_to(dir.path()).unwrap());
        call_json(&mut srv, json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": "create_project", "arguments": {
                "title": "Short 150ms", "width": 64, "height": 64, "fps": 60, "duration_ms": 150,
                "auto_duration": false, "background": "#336699FF"
            }}
        }));
        call_json(&mut srv, json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": { "name": "add_layer", "arguments": {
                "layer_type": "shape", "label": "Flash"
            }}
        }));
        let seq_dir = dir.path().join("seq150");
        fs::create_dir_all(&seq_dir).unwrap();
        let seq_out = seq_dir.join("clip.png");
        let exp = call_json(&mut srv, json!({
            "jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": { "name": "export_media", "arguments": {
                "format": "png_sequence", "output_path": seq_out.display().to_string(),
                "width": 64, "height": 64, "fps": 60, "overwrite": true
            }}
        }));
        assert_eq!(exp["result"]["isError"], false, "export 150ms failed: {exp}");
        let exp_json: Value = serde_json::from_str(exp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(exp_json["total_frames"].as_u64().unwrap(), 9);
        let png_count = fs::read_dir(&seq_dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().and_then(|x| x.to_str()) == Some("png"))
            .count();
        assert_eq!(png_count, 9, "expected exactly 9 PNG frames for 150ms @ 60fps");
    }
}

#[test]
fn mcp_stage1_effect_keyframes_batch_undo_measure_text_and_collect_assets() {
    let dir = TempDir::new().unwrap();
    let policy = PathPolicy::confined_to(dir.path()).unwrap();
    let mut server = McpServer::new(policy);

    let proj_dir = dir.path().join("proj");
    fs::create_dir_all(&proj_dir).unwrap();
    let bundle_path = proj_dir.join("stage1.dmproj");

    let external_dir = dir.path().join("external");
    fs::create_dir_all(&external_dir).unwrap();
    let png_path = external_dir.join("badge.png");
    {
        let mut rgba = Vec::with_capacity(32 * 32 * 4);
        for _ in 0..(32 * 32) {
            rgba.extend_from_slice(&[255, 80, 40, 255]);
        }
        let f = fs::File::create(&png_path).unwrap();
        let mut enc = png::Encoder::new(std::io::BufWriter::new(f), 32, 32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().unwrap();
        w.write_image_data(&rgba).unwrap();
    }

    // 1. Create project & verify list_effects parameter metadata.
    let created = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": "create_project", "arguments": {
                "title": "Stage 1 Test", "width": 640, "height": 360, "fps": 30,
                "duration_ms": 5000, "auto_duration": false,
                "save_path": bundle_path.display().to_string(),
                "overwrite": true
            }}
        }),
    );
    assert_eq!(created["result"]["isError"], false, "create failed: {created}");

    let fx_resp = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": { "name": "list_effects", "arguments": {} }
        }),
    );
    let fx_json: Value =
        serde_json::from_str(fx_resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let effects = fx_json["effects"].as_array().unwrap();
    let gauss = effects
        .iter()
        .find(|e| e["id"] == "blur_gaussian")
        .expect("blur_gaussian effect present");
    let radius_meta = gauss["params"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "radius")
        .expect("radius param metadata");
    assert_eq!(radius_meta["min"].as_f64().unwrap(), 0.0);
    assert_eq!(radius_meta["max"].as_f64().unwrap(), 150.0);
    assert_eq!(radius_meta["default"].as_f64().unwrap(), 8.0);
    assert_eq!(radius_meta["animatable"], true);
    let has_unit_param = effects.iter().any(|e| {
        e["params"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p.get("unit").and_then(Value::as_str).is_some())
    });
    assert!(has_unit_param, "expected at least one effect param with unit metadata");

    // 2. Add a shape layer starting at 1000ms..4000ms with TWO blur_gaussian instances.
    let shape_resp = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": { "name": "add_layer", "arguments": {
                "layer_type": "shape", "label": "Card", "start_ms": 1000, "end_ms": 4000
            }}
        }),
    );
    let shape_json: Value =
        serde_json::from_str(shape_resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let shape_id = shape_json["id"].as_u64().unwrap();

    let fx1_resp = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": { "name": "add_effect", "arguments": {
                "layer_id": shape_id, "effect_id": "blur_gaussian"
            }}
        }),
    );
    let fx1_id = serde_json::from_str::<Value>(fx1_resp["result"]["content"][0]["text"].as_str().unwrap())
        .unwrap()["instance_id"]
        .as_u64()
        .unwrap();

    let fx2_resp = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 5, "method": "tools/call",
            "params": { "name": "add_effect", "arguments": {
                "layer_id": shape_id, "effect_id": "blur_gaussian"
            }}
        }),
    );
    let fx2_id = serde_json::from_str::<Value>(fx2_resp["result"]["content"][0]["text"].as_str().unwrap())
        .unwrap()["instance_id"]
        .as_u64()
        .unwrap();
    assert_ne!(fx1_id, fx2_id);

    // Animate instance 1 via keyframe_effect_param, instance 2 via backwards-compat set_keyframe.
    let kf1 = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 6, "method": "tools/call",
            "params": { "name": "keyframe_effect_param", "arguments": {
                "layer_id": shape_id, "instance_id": fx1_id, "param": "radius",
                "time_ms": 0, "value": 2.0
            }}
        }),
    );
    assert_eq!(kf1["result"]["isError"], false, "kf1 failed: {kf1}");

    let kf2 = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 7, "method": "tools/call",
            "params": { "name": "set_keyframe", "arguments": {
                "layer_id": shape_id, "instance_id": fx2_id, "param": "radius",
                "time_ms": 500, "value": 45.0
            }}
        }),
    );
    assert_eq!(kf2["result"]["isError"], false, "kf2 failed: {kf2}");

    let get_before = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 8, "method": "tools/call",
            "params": { "name": "get_keyframes", "arguments": { "layer_id": shape_id } }
        }),
    );
    let before_json: Value =
        serde_json::from_str(get_before["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let fx_list = before_json["layers"][0]["effects"].as_array().unwrap();
    assert_eq!(fx_list.len(), 2, "both blur instances should have independent keyframes");
    let inst1_val = fx_list
        .iter()
        .find(|e| e["instance_id"].as_u64() == Some(fx1_id))
        .unwrap()["params"][0]["data"]["keyframes"][0]["value"]
        .as_f64()
        .unwrap();
    let inst2_val = fx_list
        .iter()
        .find(|e| e["instance_id"].as_u64() == Some(fx2_id))
        .unwrap()["params"][0]["data"]["keyframes"][0]["value"]
        .as_f64()
        .unwrap();
    assert!((inst1_val - 2.0).abs() < 1e-4);
    assert!((inst2_val - 45.0).abs() < 1e-4);

    // 3. Atomic batch_keyframes failure: entry [1] is out-of-range -> reject entire batch!
    let bad_batch = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 9, "method": "tools/call",
            "params": { "name": "batch_keyframes", "arguments": {
                "time_space": "project_ms",
                "keyframes": [
                    { "layer_id": shape_id, "property": "opacity", "time_ms": 1500, "value": 0.5 },
                    { "layer_id": shape_id, "property": "opacity", "time_ms": 9999, "value": 1.0 }
                ]
            }}
        }),
    );
    assert_eq!(bad_batch["result"]["isError"], true);
    let err_txt = bad_batch["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        err_txt.contains("keyframes[1]"),
        "expected failing index keyframes[1], got: {err_txt}"
    );
    let after_fail = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 10, "method": "tools/call",
            "params": { "name": "get_keyframes", "arguments": { "layer_id": shape_id, "property": "opacity" } }
        }),
    );
    let after_fail_json: Value =
        serde_json::from_str(after_fail["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(
        after_fail_json["layers"][0]["properties"]["opacity"]["keyframes"]
            .as_array()
            .unwrap()
            .len(),
        0,
        "failed batch must not mutate scene state"
    );

    // 4. Valid batch_keyframes (project_ms) + single-step undo & redo!
    let good_batch = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 11, "method": "tools/call",
            "params": { "name": "batch_keyframes", "arguments": {
                "time_space": "project_ms",
                "keyframes": [
                    { "layer_id": shape_id, "property": "opacity", "time_ms": 1000, "value": 0.0 },
                    { "layer_id": shape_id, "property": "opacity", "time_ms": 3000, "value": 1.0 },
                    { "layer_id": shape_id, "property": format!("effect:{fx1_id}:radius"), "time_ms": 2000, "value": 24.0 }
                ]
            }}
        }),
    );
    assert_eq!(good_batch["result"]["isError"], false, "good batch failed: {good_batch}");

    let after_good = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 12, "method": "tools/call",
            "params": { "name": "get_keyframes", "arguments": { "layer_id": shape_id, "property": "opacity" } }
        }),
    );
    let op_kfs = serde_json::from_str::<Value>(after_good["result"]["content"][0]["text"].as_str().unwrap())
        .unwrap()["layers"][0]["properties"]["opacity"]["keyframes"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(op_kfs.len(), 2);
    assert!((op_kfs[0]["time_ms"].as_f64().unwrap() - 0.0).abs() < 1e-4);
    assert!((op_kfs[0]["project_ms"].as_f64().unwrap() - 1000.0).abs() < 1e-4);
    assert!((op_kfs[1]["time_ms"].as_f64().unwrap() - 2000.0).abs() < 1e-4);
    assert!((op_kfs[1]["project_ms"].as_f64().unwrap() - 3000.0).abs() < 1e-4);

    // Single undo removes ALL 3 keyframes from the batch at once!
    let undo_resp = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 13, "method": "tools/call",
            "params": { "name": "undo", "arguments": {} }
        }),
    );
    assert_eq!(undo_resp["result"]["isError"], false);
    let after_undo = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 14, "method": "tools/call",
            "params": { "name": "get_keyframes", "arguments": { "layer_id": shape_id } }
        }),
    );
    let undo_json: Value =
        serde_json::from_str(after_undo["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!(
        undo_json["layers"][0]["properties"].get("opacity").is_none(),
        "undo should revert opacity keyframes from batch"
    );
    let inst1_kfs_after_undo = undo_json["layers"][0]["effects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["instance_id"].as_u64() == Some(fx1_id))
        .unwrap()["params"][0]["data"]["keyframes"]
        .as_array()
        .unwrap();
    assert_eq!(inst1_kfs_after_undo.len(), 1, "undo should also revert effect kf added in batch");

    // Redo restores all 3 keyframes cleanly.
    let redo_resp = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 15, "method": "tools/call",
            "params": { "name": "redo", "arguments": {} }
        }),
    );
    assert_eq!(redo_resp["result"]["isError"], false);
    let after_redo = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 16, "method": "tools/call",
            "params": { "name": "get_keyframes", "arguments": { "layer_id": shape_id, "property": "opacity" } }
        }),
    );
    let redo_kfs = serde_json::from_str::<Value>(after_redo["result"]["content"][0]["text"].as_str().unwrap())
        .unwrap()["layers"][0]["properties"]["opacity"]["keyframes"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(redo_kfs.len(), 2, "redo should restore batch keyframes");

    // 5. measure_text: glyph_bounds must be distinct from line_box for uppercase display text.
    let txt_resp = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 17, "method": "tools/call",
            "params": { "name": "add_layer", "arguments": {
                "layer_type": "text", "label": "Headline", "text": "HELLO WORLD"
            }}
        }),
    );
    let txt_id = serde_json::from_str::<Value>(txt_resp["result"]["content"][0]["text"].as_str().unwrap())
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 18, "method": "tools/call",
            "params": { "name": "set_text", "arguments": {
                "layer_id": txt_id, "font_family": "Bebas Neue", "size": 96.0
            }}
        }),
    );
    let m_resp = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 19, "method": "tools/call",
            "params": { "name": "measure_text", "arguments": { "layer_id": txt_id } }
        }),
    );
    assert_eq!(m_resp["result"]["isError"], false, "measure_text failed: {m_resp}");
    let m_json: Value =
        serde_json::from_str(m_resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(m_json["has_content"], true);
    let lb_h = m_json["line_box"]["height"].as_f64().unwrap();
    let gb_h = m_json["glyph_bounds"]["height"].as_f64().unwrap();
    assert!(
        gb_h > 10.0 && gb_h < lb_h,
        "expected tight glyph_bounds height ({gb_h}) < line_box height ({lb_h}) for uppercase text"
    );
    assert!(m_json["visual_center_offset"].as_array().unwrap().len() == 2);
    assert!(m_json["baseline_offset"].as_f64().unwrap().is_finite());

    // 6. collect_project_assets bundles external media into <proj_dir>/assets/ with relative path.
    let media_resp = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 20, "method": "tools/call",
            "params": { "name": "add_layer", "arguments": {
                "layer_type": "media", "label": "Badge",
                "media_path": png_path.display().to_string()
            }}
        }),
    );
    assert_eq!(media_resp["result"]["isError"], false, "add media failed: {media_resp}");

    let collect_resp = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 21, "method": "tools/call",
            "params": { "name": "collect_project_assets", "arguments": {} }
        }),
    );
    assert_eq!(collect_resp["result"]["isError"], false, "collect failed: {collect_resp}");
    let collect_json: Value =
        serde_json::from_str(collect_resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!(collect_json["copied_media"].as_u64().unwrap() >= 1);
    assert!(collect_json["rewritten_refs"].as_u64().unwrap() >= 1);
    assert!(proj_dir.join("assets").join("badge.png").is_file());

    let reloaded = dm_storage::load_bundle(&bundle_path).unwrap();
    let badge = reloaded
        .scene
        .elements
        .iter()
        .find(|e| e.label == "Badge")
        .unwrap();
    assert_eq!(badge.fill_media.as_deref(), Some("assets/badge.png"));
}

#[test]
fn mcp_set_camera_and_grouped_parent_id_with_cycle_check() {
    let dir = TempDir::new().unwrap();
    let policy = PathPolicy::confined_to(dir.path()).unwrap();
    let mut server = McpServer::new(policy);

    let bundle_path = dir.path().join("cam_parent.dmproj");
    let xml_path = dir.path().join("cam_parent.xml");

    let created = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": "create_project", "arguments": {
                "title": "Camera & Parent", "width": 640, "height": 360, "fps": 30,
                "duration_ms": 4000, "auto_duration": false,
                "save_path": bundle_path.display().to_string(),
                "overwrite": true
            }}
        }),
    );
    assert_eq!(created["result"]["isError"], false, "create failed: {created}");

    // 1. Add camera layer and shape layer.
    let cam_resp = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": { "name": "add_layer", "arguments": {
                "layer_type": "camera", "label": "Main Cam"
            }}
        }),
    );
    let cam_id = serde_json::from_str::<Value>(cam_resp["result"]["content"][0]["text"].as_str().unwrap())
        .unwrap()["id"]
        .as_u64()
        .unwrap();

    let shape_resp = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": { "name": "add_layer", "arguments": {
                "layer_type": "shape", "label": "Child Card"
            }}
        }),
    );
    let child_id = serde_json::from_str::<Value>(shape_resp["result"]["content"][0]["text"].as_str().unwrap())
        .unwrap()["id"]
        .as_u64()
        .unwrap();

    // Error when targeting a non-camera layer.
    let wrong_target = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": { "name": "set_camera", "arguments": {
                "layer_id": child_id, "fov": 60.0
            }}
        }),
    );
    assert_eq!(wrong_target["result"]["isError"], true);

    // Error on invalid FOV & fog range.
    let bad_fov = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 5, "method": "tools/call",
            "params": { "name": "set_camera", "arguments": {
                "layer_id": cam_id, "fov": 200.0
            }}
        }),
    );
    assert_eq!(bad_fov["result"]["isError"], true);

    let bad_fog = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 6, "method": "tools/call",
            "params": { "name": "set_camera", "arguments": {
                "layer_id": cam_id, "fog_near_z": 1000.0, "fog_far_z": 500.0
            }}
        }),
    );
    assert_eq!(bad_fog["result"]["isError"], true);

    // Valid set_camera updating camera_type, fov, DoF, and fog.
    let set_cam = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 7, "method": "tools/call",
            "params": { "name": "set_camera", "arguments": {
                "layer_id": cam_id,
                "camera_type": "orthographic",
                "fov": 65.0,
                "focus_blur_enabled": true,
                "focus_blur_strength": 12.5,
                "focus_depth_of_field": 250.0,
                "focus_distance": 1200.0,
                "fog_enabled": true,
                "fog_color": "#112233FF",
                "fog_near_z": 400.0,
                "fog_far_z": 2800.0
            }}
        }),
    );
    assert_eq!(set_cam["result"]["isError"], false, "set_camera failed: {set_cam}");
    let cam_json: Value =
        serde_json::from_str(set_cam["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let cp = &cam_json["camera_properties"];
    assert_eq!(cp["camera_type"], "orthographic");
    assert!((cp["fov"].as_f64().unwrap() - 65.0).abs() < 1e-4);
    assert_eq!(cp["focus_blur_enabled"], true);
    assert!((cp["focus_blur_strength"].as_f64().unwrap() - 12.5).abs() < 1e-4);
    assert!((cp["focus_depth_of_field"].as_f64().unwrap() - 250.0).abs() < 1e-4);
    assert!((cp["focus_distance"].as_f64().unwrap() - 1200.0).abs() < 1e-4);
    assert_eq!(cp["fog_enabled"], true);
    assert_eq!(cp["fog_color"], "#112233FF");
    assert!((cp["fog_near_z"].as_f64().unwrap() - 400.0).abs() < 1e-4);
    assert!((cp["fog_far_z"].as_f64().unwrap() - 2800.0).abs() < 1e-4);

    // 2. Add null layer, group [child, null], then parent child -> null INSIDE the group.
    let null_resp = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 8, "method": "tools/call",
            "params": { "name": "add_layer", "arguments": {
                "layer_type": "null", "label": "Rig Null"
            }}
        }),
    );
    let null_id = serde_json::from_str::<Value>(null_resp["result"]["content"][0]["text"].as_str().unwrap())
        .unwrap()["id"]
        .as_u64()
        .unwrap();

    let grp_resp = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 9, "method": "tools/call",
            "params": { "name": "group_layers", "arguments": {
                "layer_ids": [child_id, null_id], "mode": "normal", "label": "Rig Group"
            }}
        }),
    );
    assert_eq!(grp_resp["result"]["isError"], false, "group failed: {grp_resp}");

    // Move null inside group to (100, 50, 0).
    let tr_resp = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 10, "method": "tools/call",
            "params": { "name": "set_transform", "arguments": {
                "layer_id": null_id, "location": [100.0, 50.0, 0.0]
            }}
        }),
    );
    assert_eq!(tr_resp["result"]["isError"], false, "set_transform failed: {tr_resp}");

    // Parent child -> null inside the group.
    let par_ok = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 11, "method": "tools/call",
            "params": { "name": "update_layer", "arguments": {
                "layer_id": child_id, "parent_id": null_id
            }}
        }),
    );
    assert_eq!(par_ok["result"]["isError"], false, "grouped parent failed: {par_ok}");
    let par_json: Value =
        serde_json::from_str(par_ok["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(par_json["parent"].as_u64(), Some(null_id));

    // Self-parent inside group must fail.
    let self_par = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 12, "method": "tools/call",
            "params": { "name": "update_layer", "arguments": {
                "layer_id": child_id, "parent_id": child_id
            }}
        }),
    );
    assert_eq!(self_par["result"]["isError"], true);

    // Cycle inside group (null -> child -> null) must fail.
    let cycle_par = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 13, "method": "tools/call",
            "params": { "name": "update_layer", "arguments": {
                "layer_id": null_id, "parent_id": child_id
            }}
        }),
    );
    assert_eq!(cycle_par["result"]["isError"], true);

    // Save + export XML + verify persisted camera properties & inherited world matrix.
    let exp_xml = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 14, "method": "tools/call",
            "params": { "name": "export_xml_template", "arguments": {
                "path": xml_path.display().to_string(), "overwrite": true
            }}
        }),
    );
    assert_eq!(exp_xml["result"]["isError"], false);

    let loaded_bundle = dm_storage::load_bundle(&bundle_path).unwrap();
    let cam_saved = loaded_bundle
        .scene
        .element_deep(cam_id)
        .unwrap()
        .camera_properties
        .as_ref()
        .unwrap();
    assert_eq!(cam_saved.camera_type, dm_core::CameraType::Orthographic);
    assert!((cam_saved.fov.value - 65.0).abs() < 1e-4);
    let w_bundle = loaded_bundle.scene.resolve_world_matrix(child_id, 500.0).unwrap();
    assert!((w_bundle.cols[3][0] - 100.0).abs() < 1e-3);
    assert!((w_bundle.cols[3][1] - 50.0).abs() < 1e-3);

    let xml_scene = dm_storage::load_xml_template(&xml_path).unwrap();
    let cam_xml = xml_scene
        .element_deep(cam_id)
        .unwrap()
        .camera_properties
        .as_ref()
        .unwrap();
    assert_eq!(cam_xml.camera_type, dm_core::CameraType::Orthographic);
    assert_eq!(cam_xml.fog_enabled, true);
    let w_xml = xml_scene.resolve_world_matrix(child_id, 500.0).unwrap();
    assert!((w_xml.cols[3][0] - 100.0).abs() < 1e-3);
    assert!((w_xml.cols[3][1] - 50.0).abs() < 1e-3);
}

#[test]
fn mcp_unrestricted_relative_and_omitted_project_paths_use_default_dir() {
    let dir = TempDir::new().unwrap();
    let default_dir = dir.path().join("shared_projects");

    let mut server = McpServer::new(PathPolicy::unrestricted());
    server.set_default_projects_dir(default_dir.clone());

    // 1. create_project without save_path auto-saves into default_dir.
    let c1 = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": "create_project", "arguments": {
                "title": "My Promo Video"
            }}
        }),
    );
    assert_eq!(c1["result"]["isError"], false, "c1 failed: {c1}");
    let c1_json: Value =
        serde_json::from_str(c1["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let saved1 = std::path::PathBuf::from(c1_json["saved_path"].as_str().unwrap());
    assert!(saved1.is_file(), "expected auto-saved bundle at {}", saved1.display());
    assert_eq!(
        saved1.parent().unwrap().canonicalize().unwrap(),
        default_dir.canonicalize().unwrap()
    );

    // 2. create_project with relative filename resolves inside default_dir.
    let c2 = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": { "name": "create_project", "arguments": {
                "title": "Relative Promo",
                "save_path": "promo_rel.dmproj",
                "overwrite": true
            }}
        }),
    );
    assert_eq!(c2["result"]["isError"], false, "c2 failed: {c2}");
    let c2_json: Value =
        serde_json::from_str(c2["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let saved2 = std::path::PathBuf::from(c2_json["saved_path"].as_str().unwrap());
    assert_eq!(
        saved2.canonicalize().unwrap(),
        default_dir.join("promo_rel.dmproj").canonicalize().unwrap()
    );

    // 3. save_project with relative filename also resolves inside default_dir.
    let s1 = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": { "name": "save_project", "arguments": {
                "path": "promo_copy.dmproj",
                "overwrite": true
            }}
        }),
    );
    assert_eq!(s1["result"]["isError"], false, "s1 failed: {s1}");
    let s1_json: Value =
        serde_json::from_str(s1["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let saved_copy = std::path::PathBuf::from(s1_json["saved_path"].as_str().unwrap());
    assert_eq!(
        saved_copy.canonicalize().unwrap(),
        default_dir.join("promo_copy.dmproj").canonicalize().unwrap()
    );

    // 4. Relative traversal still blocked even without --root.
    let esc = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": { "name": "create_project", "arguments": {
                "title": "Escape",
                "save_path": "../escape.dmproj"
            }}
        }),
    );
    assert_eq!(esc["result"]["isError"], true);

    // 5. open_project with relative filename resolves inside default_dir.
    let op = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 5, "method": "tools/call",
            "params": { "name": "open_project", "arguments": {
                "path": "promo_rel.dmproj"
            }}
        }),
    );
    assert_eq!(op["result"]["isError"], false, "open relative failed: {op}");
    let op_json: Value =
        serde_json::from_str(op["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(op_json["scene"]["title"], "Relative Promo");
}

#[test]
fn mcp_stage2_export_frame_png_split_layer_and_presets() {
    use dm_core::{EffectPreset, EffectRef};
    use dm_storage::save_effect_preset;

    let dir = TempDir::new().unwrap();
    let policy = PathPolicy::confined_to(dir.path()).unwrap();
    let mut server = McpServer::new(policy);

    let bundle_path = dir.path().join("stage2.dmproj");
    let created = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": "create_project", "arguments": {
                "title": "Stage 2 Test", "width": 160, "height": 120, "fps": 30,
                "duration_ms": 4000, "background": "#102030FF",
                "save_path": bundle_path.display().to_string(),
                "overwrite": true
            }}
        }),
    );
    assert_eq!(created["result"]["isError"], false, "create failed: {created}");

    // Add a small shape layer centered on canvas (1000..3000 ms).
    let added = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": { "name": "add_layer", "arguments": {
                "layer_type": "shape", "label": "Clip A", "shape_kind": "circle",
                "start_ms": 1000, "end_ms": 3000
            }}
        }),
    );
    assert_eq!(added["result"]["isError"], false, "add_layer failed: {added}");
    let layer_id = serde_json::from_str::<Value>(
        added["result"]["content"][0]["text"].as_str().unwrap(),
    )
    .unwrap()["id"]
    .as_u64()
    .unwrap();
    call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": { "name": "set_transform", "arguments": {
                "layer_id": layer_id, "scale": [0.25, 0.25]
            }}
        }),
    );

    // 1. export_frame_png with transparent=true -> corners must have alpha == 0.
    let trans_png = dir.path().join("frame_transparent.png");
    let exp_t = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": { "name": "export_frame_png", "arguments": {
                "output_path": trans_png.display().to_string(),
                "time_ms": 1500, "width": 160, "height": 120,
                "transparent": true, "overwrite": true
            }}
        }),
    );
    assert_eq!(exp_t["result"]["isError"], false, "export_frame_png failed: {exp_t}");
    let (w, h, rgba) = read_png_rgba_and_dims(&trans_png);
    assert_eq!((w, h), (160, 120));
    assert_eq!(rgba[3], 0, "top-left corner must be transparent when transparent=true");

    // 2. split_layer at project_ms=1800 -> two halves (1000..1800, 1800..3000), single Undo restores 1 layer.
    let split = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 5, "method": "tools/call",
            "params": { "name": "split_layer", "arguments": {
                "layer_id": layer_id, "time_ms": 1800, "time_space": "project_ms"
            }}
        }),
    );
    assert_eq!(split["result"]["isError"], false, "split_layer failed: {split}");
    let split_json: Value =
        serde_json::from_str(split["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(split_json["left"]["start_ms"], 1000);
    assert_eq!(split_json["left"]["end_ms"], 1800);
    assert_eq!(split_json["right"]["start_ms"], 1800);
    assert_eq!(split_json["right"]["end_ms"], 3000);

    let list_after_split = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 6, "method": "tools/call",
            "params": { "name": "list_layers", "arguments": {} }
        }),
    );
    let ls_json: Value = serde_json::from_str(
        list_after_split["result"]["content"][0]["text"].as_str().unwrap(),
    )
    .unwrap();
    assert_eq!(ls_json["count"], 2);

    // Single undo collapses both halves back into the original layer!
    let undo_resp = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 7, "method": "tools/call",
            "params": { "name": "undo", "arguments": { "steps": 1 } }
        }),
    );
    assert_eq!(undo_resp["result"]["isError"], false);
    let list_after_undo = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 8, "method": "tools/call",
            "params": { "name": "list_layers", "arguments": {} }
        }),
    );
    let lu_json: Value = serde_json::from_str(
        list_after_undo["result"]["content"][0]["text"].as_str().unwrap(),
    )
    .unwrap();
    assert_eq!(lu_json["count"], 1);
    assert_eq!(lu_json["layers"][0]["end_ms"], 3000);

    // 3. list_presets + apply_effect_preset from a custom dir inside confined root.
    let presets_dir = dir.path().join("presets");
    fs::create_dir_all(&presets_dir).unwrap();
    let preset = EffectPreset {
        id: "warm_glow".to_string(),
        name: "Warm Glow".to_string(),
        effects: vec![
            EffectRef {
                instance_id: 99,
                effect_id: "color_exposure".to_string(),
                enabled: true,
                params: Default::default(),
            },
            EffectRef {
                instance_id: 100,
                effect_id: "blur_gaussian".to_string(),
                enabled: true,
                params: Default::default(),
            },
        ],
    };
    save_effect_preset(&presets_dir.join("warm_glow.json"), &preset).unwrap();

    let listed = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 9, "method": "tools/call",
            "params": { "name": "list_presets", "arguments": {
                "dir": presets_dir.display().to_string()
            }}
        }),
    );
    assert_eq!(listed["result"]["isError"], false, "list_presets failed: {listed}");
    let lp_json: Value =
        serde_json::from_str(listed["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(lp_json["count"], 1);
    assert_eq!(lp_json["presets"][0]["id"], "warm_glow");

    let applied = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 10, "method": "tools/call",
            "params": { "name": "apply_effect_preset", "arguments": {
                "layer_id": layer_id,
                "preset_id": "warm_glow",
                "dir": presets_dir.display().to_string()
            }}
        }),
    );
    assert_eq!(applied["result"]["isError"], false, "apply_effect_preset failed: {applied}");
    let ap_json: Value =
        serde_json::from_str(applied["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(ap_json["applied_count"], 2);
    assert_eq!(ap_json["applied_effects"][0]["instance_id"], 1);
    assert_eq!(ap_json["applied_effects"][1]["instance_id"], 2);
}

#[test]
fn mcp_stage3_fixes_and_power_tools() {
    let dir = TempDir::new().unwrap();
    let policy = PathPolicy::confined_to(dir.path()).unwrap();
    let mut server = McpServer::new(policy);

    let bundle_path = dir.path().join("stage3.dmproj");
    let created = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": "create_project", "arguments": {
                "title": "Stage 3 Demo", "width": 320, "height": 180, "fps": 30,
                "duration_ms": 3000, "background": "#101828FF",
                "save_path": bundle_path.display().to_string(),
                "overwrite": true
            }}
        }),
    );
    assert_eq!(created["result"]["isError"], false);

    // 1. update_scene + bookmarks
    let upd = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": { "name": "update_scene", "arguments": {
                "title": "Stage 3 Updated", "fps": 60, "duration_ms": 4000,
                "background": "#201030FF",
                "add_bookmarks": [{ "time_ms": 500, "label": "Drop" }, { "time_ms": 2000, "label": "Outro" }],
                "remove_bookmark_times": [2000]
            }}
        }),
    );
    assert_eq!(upd["result"]["isError"], false, "{upd}");
    let upd_json: Value = serde_json::from_str(upd["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(upd_json["title"], "Stage 3 Updated");
    assert_eq!(upd_json["fps"], 60.0);
    assert_eq!(upd_json["bookmarks"].as_array().unwrap().len(), 1);
    assert_eq!(upd_json["bookmarks"][0]["label"], "Drop");

    // 2. batch_ops builds shape + text + gradient + edge style + shape params in 1 call (1x auto_save)
    let batch = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": { "name": "batch_ops", "arguments": {
                "ops": [
                    { "tool": "add_layer", "args": { "layer_type": "shape", "label": "Hero Star", "shape_kind": "star" } },
                    { "tool": "add_layer", "args": { "layer_type": "text", "label": "Title", "text": "HELLO" } }
                ]
            }}
        }),
    );
    assert_eq!(batch["result"]["isError"], false, "{batch}");
    let batch_json: Value = serde_json::from_str(batch["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(batch_json["ok_count"], 2);
    assert_eq!(batch_json["auto_saved"], true);
    let star_id = batch_json["results"][0]["result"]["id"].as_u64().unwrap();
    let text_id = batch_json["results"][1]["result"]["id"].as_u64().unwrap();

    // Nested batch_ops must be rejected
    let nested_b = call_json(
        &mut server,
        json!({
            "jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": { "name": "batch_ops", "arguments": {
                "ops": [{ "tool": "batch_ops", "args": { "ops": [] } }]
            }}
        }),
    );
    let nb_json: Value = serde_json::from_str(nested_b["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(nb_json["error_count"], 1);

    // 3. set_shape_params + set_gradient + set_edge_style + set_audio + set_text extended fields
    assert_eq!(call_json(&mut server, json!({
        "jsonrpc": "2.0", "id": 5, "method": "tools/call",
        "params": { "name": "set_shape_params", "arguments": {
            "layer_id": star_id, "shape_kind": "star", "params": { "points": 6, "inner_radius": 0.42 }
        }}
    }))["result"]["isError"], false);

    assert_eq!(call_json(&mut server, json!({
        "jsonrpc": "2.0", "id": 6, "method": "tools/call",
        "params": { "name": "set_gradient", "arguments": {
            "layer_id": star_id, "gradient_type": "radial",
            "start": [0.0, 0.0], "end": [0.6, 0.6],
            "stops": [{ "offset": 0.0, "color": "#FF6600FF" }, { "offset": 1.0, "color": "#6600FFFF" }]
        }}
    }))["result"]["isError"], false);

    assert_eq!(call_json(&mut server, json!({
        "jsonrpc": "2.0", "id": 7, "method": "tools/call",
        "params": { "name": "set_edge_style", "arguments": {
            "layer_id": star_id,
            "stroke": { "enabled": true, "color": "#FFFFFFFF", "size": 3.0 },
            "drop_shadow": { "enabled": true, "color": "#000000FF", "size": 12.0, "offset": [2.0, 4.0] },
            "glow": { "enabled": true, "color": "#00FFFFFF", "size": 18.0 }
        }}
    }))["result"]["isError"], false);

    assert_eq!(call_json(&mut server, json!({
        "jsonrpc": "2.0", "id": 8, "method": "tools/call",
        "params": { "name": "set_audio", "arguments": {
            "layer_id": star_id, "gain": 0.75, "fade_in_ms": 200, "fade_out_ms": 350
        }}
    }))["result"]["isError"], false);

    assert_eq!(call_json(&mut server, json!({
        "jsonrpc": "2.0", "id": 9, "method": "tools/call",
        "params": { "name": "set_text", "arguments": {
            "layer_id": text_id, "bg_highlight_enabled": true,
            "bg_highlight_pad_x": 30, "bg_highlight_pad_y": 14, "bg_highlight_radius": 8,
            "typewriter_enabled": true, "typewriter_start": 0.1, "typewriter_end": 0.8
        }}
    }))["result"]["isError"], false);

    // 4. get_layer returns complete snapshot
    let gl = call_json(&mut server, json!({
        "jsonrpc": "2.0", "id": 10, "method": "tools/call",
        "params": { "name": "get_layer", "arguments": { "layer_id": star_id } }
    }));
    assert_eq!(gl["result"]["isError"], false, "{gl}");
    let gl_json: Value = serde_json::from_str(gl["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(gl_json["shape"]["params"]["points"], 6.0);
    assert_eq!(gl_json["fill"]["type"], "gradient");
    assert_eq!(gl_json["edge_style"]["stroke"]["size"], 3.0);
    assert_eq!(gl_json["edge_style"]["drop_shadow"]["size"], 12.0);
    assert_eq!(gl_json["edge_style"]["borders"].as_array().unwrap().len(), 1);
    assert_eq!(gl_json["audio"]["fade_in_ms"], 200);
    assert_eq!(gl_json["audio"]["fade_out_ms"], 350);

    // 5. add_effect rejects typo/unknown param name loudly
    let bad_fx = call_json(&mut server, json!({
        "jsonrpc": "2.0", "id": 11, "method": "tools/call",
        "params": { "name": "add_effect", "arguments": {
            "layer_id": star_id, "effect_id": "blur_gaussian", "params": { "not_a_real_param": 99 }
        }}
    }));
    assert_eq!(bad_fx["result"]["isError"], true);
    let bad_fx_text = bad_fx["result"]["content"][0]["text"].as_str().unwrap();
    assert!(bad_fx_text.contains("not_a_real_param"), "{bad_fx_text}");
    assert!(bad_fx_text.contains("Valid params:"), "{bad_fx_text}");

    // Add valid effect + save_preset + list_presets + delete_preset
    assert_eq!(call_json(&mut server, json!({
        "jsonrpc": "2.0", "id": 12, "method": "tools/call",
        "params": { "name": "add_effect", "arguments": {
            "layer_id": star_id, "effect_id": "blur_gaussian", "params": { "radius": 6.0 }
        }}
    }))["result"]["isError"], false);

    let pdir = dir.path().join("presets3");
    let sp = call_json(&mut server, json!({
        "jsonrpc": "2.0", "id": 13, "method": "tools/call",
        "params": { "name": "save_preset", "arguments": {
            "layer_id": star_id, "name": "Soft Halo", "dir": pdir.display().to_string()
        }}
    }));
    assert_eq!(sp["result"]["isError"], false, "{sp}");
    let dp = call_json(&mut server, json!({
        "jsonrpc": "2.0", "id": 14, "method": "tools/call",
        "params": { "name": "delete_preset", "arguments": {
            "preset_id": "soft_halo", "dir": pdir.display().to_string()
        }}
    }));
    assert_eq!(dp["result"]["isError"], false, "{dp}");

    // 6. set_transform warns when property already has keyframes
    call_json(&mut server, json!({
        "jsonrpc": "2.0", "id": 15, "method": "tools/call",
        "params": { "name": "set_keyframe", "arguments": {
            "layer_id": star_id, "property": "rotation", "time_ms": 500, "value": 90.0
        }}
    }));
    let tr_warn = call_json(&mut server, json!({
        "jsonrpc": "2.0", "id": 16, "method": "tools/call",
        "params": { "name": "set_transform", "arguments": {
            "layer_id": star_id, "rotation": 15.0
        }}
    }));
    let tr_json: Value = serde_json::from_str(tr_warn["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!(tr_json["animated_warning"].as_array().unwrap().contains(&json!("rotation")));

    // 7. Group-safe duplicate_layers remaps child IDs & parent pointers + nested reorder & delete
    let grp = call_json(&mut server, json!({
        "jsonrpc": "2.0", "id": 17, "method": "tools/call",
        "params": { "name": "group_layers", "arguments": {
            "layer_ids": [star_id, text_id], "mode": "normal", "label": "Card"
        }}
    }));
    let grp_id = serde_json::from_str::<Value>(grp["result"]["content"][0]["text"].as_str().unwrap())
        .unwrap()["group_id"].as_u64().unwrap();
    assert_eq!(call_json(&mut server, json!({
        "jsonrpc": "2.0", "id": 18, "method": "tools/call",
        "params": { "name": "update_layer", "arguments": { "layer_id": text_id, "parent_id": star_id } }
    }))["result"]["isError"], false);

    let dup = call_json(&mut server, json!({
        "jsonrpc": "2.0", "id": 19, "method": "tools/call",
        "params": { "name": "duplicate_layers", "arguments": { "layer_ids": [grp_id] } }
    }));
    assert_eq!(dup["result"]["isError"], false, "{dup}");
    let dup_json: Value = serde_json::from_str(dup["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let dup_gid = dup_json["duplicated_ids"][0].as_u64().unwrap();
    assert_eq!(dup_json["mapping"][0]["remapped_children"], 2);

    let orig_g = call_json(&mut server, json!({
        "jsonrpc": "2.0", "id": 20, "method": "tools/call",
        "params": { "name": "get_layer", "arguments": { "layer_id": grp_id } }
    }));
    let copy_g = call_json(&mut server, json!({
        "jsonrpc": "2.0", "id": 21, "method": "tools/call",
        "params": { "name": "get_layer", "arguments": { "layer_id": dup_gid } }
    }));
    let orig_children: Vec<u64> = serde_json::from_str::<Value>(orig_g["result"]["content"][0]["text"].as_str().unwrap())
        .unwrap()["children_ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
    let copy_children: Vec<u64> = serde_json::from_str::<Value>(copy_g["result"]["content"][0]["text"].as_str().unwrap())
        .unwrap()["children_ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
    for cid in &copy_children {
        assert!(!orig_children.contains(cid), "cloned child ID {cid} collided with original group!");
    }
    // Verify nested parent pointer was remapped inside the duplicate group.
    let copy_child0 = serde_json::from_str::<Value>(call_json(&mut server, json!({
        "jsonrpc": "2.0", "id": 22, "method": "tools/call",
        "params": { "name": "get_layer", "arguments": { "layer_id": copy_children[0] } }
    }))["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let copy_child1 = serde_json::from_str::<Value>(call_json(&mut server, json!({
        "jsonrpc": "2.0", "id": 23, "method": "tools/call",
        "params": { "name": "get_layer", "arguments": { "layer_id": copy_children[1] } }
    }))["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let parent_opt = copy_child0["parent"].as_u64().or_else(|| copy_child1["parent"].as_u64());
    assert!(parent_opt.is_some_and(|p| copy_children.contains(&p)),
        "expected internal parent pointer to be remapped to a cloned sibling id");

    // Reorder and delete inside nested group.
    assert_eq!(call_json(&mut server, json!({
        "jsonrpc": "2.0", "id": 24, "method": "tools/call",
        "params": { "name": "reorder_layer", "arguments": { "layer_id": copy_children[0], "to_index": 1 } }
    }))["result"]["isError"], false);
    assert_eq!(call_json(&mut server, json!({
        "jsonrpc": "2.0", "id": 25, "method": "tools/call",
        "params": { "name": "delete_layers", "arguments": { "layer_ids": [copy_children[0]] } }
    }))["result"]["isError"], false);

    // 8. render_filmstrip (2x2 contact sheet + inline base64 PNG image block)
    let sheet_path = dir.path().join("filmstrip.png");
    let fs_resp = call_json(&mut server, json!({
        "jsonrpc": "2.0", "id": 26, "method": "tools/call",
        "params": { "name": "render_filmstrip", "arguments": {
            "output_path": sheet_path.display().to_string(),
            "times_ms": [0, 300, 600, 900],
            "cols": 2, "cell_width": 80, "cell_height": 45,
            "return_image": true, "overwrite": true
        }}
    }));
    assert_eq!(fs_resp["result"]["isError"], false, "{fs_resp}");
    let contents = fs_resp["result"]["content"].as_array().unwrap();
    assert_eq!(contents.len(), 2, "expected text + inline image content blocks");
    assert_eq!(contents[1]["type"], "image");
    assert_eq!(contents[1]["mimeType"], "image/png");
    assert!(!contents[1]["data"].as_str().unwrap().is_empty());
    let (sw, sh, _) = read_png_rgba_and_dims(&sheet_path);
    assert_eq!((sw, sh), (160, 90));

    // 9. probe_media + add_layer(audio) auto-duration (when FFmpeg available)
    if dm_media::ffmpeg_available() && dm_media::ffprobe_available() {
        let wav = dir.path().join("beep.wav");
        let st = dm_media::hidden_command("ffmpeg")
            .arg("-y").arg("-v").arg("error")
            .arg("-f").arg("lavfi").arg("-i").arg("sine=frequency=440:duration=1.2:sample_rate=16000")
            .arg(&wav)
            .status().unwrap();
        assert!(st.success());

        let pm = call_json(&mut server, json!({
            "jsonrpc": "2.0", "id": 27, "method": "tools/call",
            "params": { "name": "probe_media", "arguments": { "path": wav.display().to_string() } }
        }));
        assert_eq!(pm["result"]["isError"], false, "{pm}");
        let pm_json: Value = serde_json::from_str(pm["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(pm_json["has_audio"], true);
        assert!(pm_json["duration_ms"].as_i64().unwrap() >= 1100);

        let aa = call_json(&mut server, json!({
            "jsonrpc": "2.0", "id": 28, "method": "tools/call",
            "params": { "name": "add_layer", "arguments": {
                "layer_type": "audio", "label": "Beep", "media_path": wav.display().to_string(),
                "start_ms": 500, "gain": 0.5, "fade_in_ms": 100, "fade_out_ms": 150
            }}
        }));
        assert_eq!(aa["result"]["isError"], false, "{aa}");
        let aa_json: Value = serde_json::from_str(aa["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        let end_ms = aa_json["end_ms"].as_i64().unwrap();
        assert!((1600..=1800).contains(&end_ms), "expected auto-probed end_ms ~1700, got {end_ms}");
    }
}
