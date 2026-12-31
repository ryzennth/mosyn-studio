# Mosyn Studio MCP Server (`MosynMCP.exe`) Setup Guide

`MosynMCP.exe` exposes **Mosyn Studio** through the **Model Context Protocol (JSON-RPC 2.0 over `stdio`)**, letting AI coding agents create, inspect, animate, apply effects, import/export XML templates, render preview PNG frames, and export video/audio using the exact same `dm-core`, `dm-storage`, `dm-render`, and `dm-media` crates as the desktop app.

## Build

```powershell
cargo build --release -p dm-mcp
```

The binary is created at:

```text
E:\mosyn-studio\target\release\MosynMCP.exe
```

Keep `assets/` reachable (either run next to `assets/`, inside the repo root, or set `MOSYN_ASSETS_DIR`).

## Security Options

- `--root <dir>` (or env `MOSYN_MCP_ROOT`): Confines all project, XML, preview PNG, and media export paths strictly inside `<dir>` (blocks path traversal `..`, symlink escapes, and `.git/` access).
- `MOSYN_AUTO_SAVE=1` (enabled by default; disable with `MOSYN_AUTO_SAVE=0` or `--no-auto-save`, or pass `"auto_save": true|false` to `create_project` / `open_project`): Automatically performs an atomic save to the active `.dmproj` after every mutating tool call so **Mosyn Studio**'s **Live Sync** toolbar toggle hot-reloads AI edits in real time.
- All write tools (`create_project`, `save_project`, `export_xml_template`, `render_preview_frame`, `export_media`) refuse to overwrite existing files unless `"overwrite": true` is explicitly passed.
- Debug logs are written exclusively to **`stderr`** so `stdout` carries clean JSON-RPC 2.0 frames only.

## Client Configuration Examples

### Antigravity

Add to your MCP server config (`mcp_config.json`):

```json
{
  "mcpServers": {
    "mosyn-studio": {
      "command": "E:/mosyn-studio/target/release/MosynMCP.exe",
      "args": ["--root", "E:/mosyn-projects"],
      "env": {
        "MOSYN_ASSETS_DIR": "E:/mosyn-studio/assets"
      }
    }
  }
}
```

### Claude Desktop

Add to `%APPDATA%\Claude\claude_desktop_config.json`:

```json
{
  "mcpServers": {
    "mosyn-studio": {
      "command": "E:\\mosyn-studio\\target\\release\\MosynMCP.exe",
      "args": ["--root", "E:\\mosyn-projects"],
      "env": {
        "MOSYN_ASSETS_DIR": "E:\\mosyn-studio\\assets"
      }
    }
  }
}
```

### Cursor

Add to `.cursor/mcp.json` (workspace or global):

```json
{
  "mcpServers": {
    "mosyn-studio": {
      "command": "E:/mosyn-studio/target/release/MosynMCP.exe",
      "args": ["--root", "E:/mosyn-projects"],
      "env": {
        "MOSYN_ASSETS_DIR": "E:/mosyn-studio/assets"
      }
    }
  }
}
```

## Available Tools (49)

- **Project & Batch:** `create_project`, `open_project`, `save_project`, `update_scene` (incl. bookmarks), `get_scene_info`, `list_layers`, `get_layer`, `batch_ops` (single round-trip, 1× auto-save), `probe_media`, `collect_project_assets`
- **Template XML:** `import_xml_template`, `export_xml_template`
- **Layers & Grouping:** `add_layer` (`shape`, `text`, `media`, `audio`, `null`, `camera`; auto-probes audio duration), `update_layer` (supports intra-group `parent_id`), `delete_layers` (root & nested), `duplicate_layers` (group-safe ID/parent remapping), `reorder_layer` (root & nested), `split_layer` (root & nested, single Undo), `group_layers` (`normal`/`mask`/`exclude`), `ungroup_layer`
- **Animation, Camera & Style:** `set_transform` (warns when editing animated properties), `set_camera`, `set_keyframe`, `keyframe_effect_param`, `batch_keyframes` (atomic + single Undo), `get_keyframes`, `remove_keyframe`, `measure_text`, `set_text` (incl. highlight padding/radius & typewriter range), `set_fill_or_blend` (incl. `media_fill_mode`), `set_audio` (`gain`/`muted`/`fade_in_ms`/`fade_out_ms`), `set_edge_style` (`stroke`/`drop_shadow`/`glow`), `set_gradient`, `set_shape_params`, `list_fonts`
- **Effects & Presets:** `list_effects` (with param min/max/default/unit/animatable), `add_effect` (strict param name validation), `update_effect_param`, `remove_effect`, `list_presets`, `apply_effect_preset`, `save_preset`, `delete_preset`
- **History:** `undo`, `redo`
- **Render & Export:** `render_preview_frame` (optional `return_image`), `render_filmstrip` (contact sheet up to 16 timestamps, optional `return_image`), `export_frame_png` (optional straight-alpha `transparent` & `return_image`), `export_media` (`mp4`, `webm`, `gif`, `png_sequence`, `m4a` — requires `ffmpeg` in `PATH`)
