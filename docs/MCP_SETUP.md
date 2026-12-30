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

## Available Tools (26)

- **Project:** `create_project`, `open_project`, `save_project`, `get_scene_info`, `list_layers`
- **Template XML:** `import_xml_template`, `export_xml_template`
- **Layers & Grouping:** `add_layer` (`shape`, `text`, `media`, `audio`, `null`, `camera`), `update_layer`, `delete_layers`, `duplicate_layers`, `reorder_layer`, `group_layers` (`normal`/`mask`/`exclude`), `ungroup_layer`
- **Animation & Style:** `set_transform`, `set_keyframe`, `remove_keyframe`, `set_text`, `set_fill_or_blend`, `list_fonts`
- **Effects:** `list_effects`, `add_effect`, `update_effect_param`, `remove_effect`
- **Render & Export:** `render_preview_frame`, `export_media` (`mp4`, `webm`, `gif`, `png_sequence`, `m4a` — requires `ffmpeg` in `PATH`)
