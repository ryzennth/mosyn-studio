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
    assert_eq!(tools.len(), 26, "expected 26 MCP tools");
    for expected in [
        "create_project",
        "open_project",
        "save_project",
        "get_scene_info",
        "list_layers",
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
        "set_keyframe",
        "remove_keyframe",
        "set_text",
        "set_fill_or_blend",
        "list_fonts",
        "list_effects",
        "add_effect",
        "update_effect_param",
        "remove_effect",
        "render_preview_frame",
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
