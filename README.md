<p align="center">
  <img src="assets/icon_256.png" width="96" height="96" alt="Mosyn Studio icon" />
</p>

<h1 align="center">Mosyn Studio</h1>

<p align="center">
  Lightweight, offline-first motion graphics editor written in pure Rust (<code>eframe</code> / <code>egui</code> + zero-copy <code>wgpu</code>).
</p>

## Highlights

- **Linear HDR GPU Compositor (`dm-render`):** Strict linear color space with premultiplied alpha (`Rgba16Float`), offscreen ping-pong render passes for all **29 blend modes**, `MSAA 4x` anti-aliased vector shapes, scale-aware `RoundRect` corners, and multi-pass **Dual Kawase** blur (smooth up to radius 150+).
- **Multi-Track Timeline & Layer Workflow (`dm-app`):**
  - Unified Z-order (top row = frontmost layer across Layers, Timeline, Canvas hit-test, Preview, and Export).
  - Multi-selection (`Click`, `Ctrl+Click`, `Shift+Click`), smooth auto-follow during playback with lookahead, `Ctrl+Wheel` cursor-anchored zoom, magnetic snapping, anchor-based clip trim, keyframe focus/context gates, **keyframe copy/paste (`Ctrl+C` / `Ctrl+V`)**, and drag-and-drop reorder.
  - **Grouping:** `Group` (`Ctrl+G`), `Mask Group`, `Exclude Group`, `Ungroup` (`Ctrl+Shift+G`), and `Enter Group` breadcrumb editing, with isolated offscreen group buffers and **child layer effect stacks**.
- **80 Data-Driven Original Effects:** Categorized searchable browser (`Color`, `Blur`, `Distort`, `Transform`, `Stylize`, `Procedural`, `Matte`, `Repeat`, `Other / Utility`) with lazy WGSL shader compilation, favorites/recents, JSON presets, and live plugin shader loading.
- **20 Parametric Live Shapes & Drawing Tool:** `Rect`, `RoundRect`, `Circle`, `Ellipse`, `Triangle`, `Quad`, `Penta`, `Poly`, `Star`, `Arc`, `Pie`, `Arrow`, `Line`, `WideLine`, `Plus`, `Moon`, `Multifoil`, `Stamp`, `Teardrop`, `CalloutRoundRect`, plus `Pen`/`Brush`/`Eraser` layers.
- **Editorial Typography & Curated Font Pack:** 14 bundled **SIL OFL 1.1** font families, user font importing (`.ttf`/`.otf`), dynamic bucket glyph atlases (up to `384px`), typewriter reveal, background highlight pills, and recursive `.dmproj` font bundling (including nested groups).
- **Canvas & Playback Tools:** Zero-copy preview canvas with **Preview Resolution Scale** (`Full` / `Half` / `Quarter`), **Fullscreen Preview (`F11`)**, 8-handle + rotate gizmo, **Eyedropper (`Pipette`)**, HSV Hue Ring color picker, gradient editor, and interactive Bezier graph editor.
- **Real-Time Audio, Media & Export (`dm-media`):**
  - Lock-free `cpal` audio clock, waveform peaks, FFmpeg preflight diagnostics, and background export to **MP4 (H.264)**, **WebM (VP9)**, **GIF**, **PNG Sequence**, and **M4A (AAC)** (dynamic multi-clip `-filter_complex` with `adelay`/`apad`, full composition duration preserved).
  - **Export Current Frame (PNG)** (`Ctrl+Shift+E`) with optional transparent alpha and accurate linear premultiplied to straight sRGB RGBA8 conversion.
  - **Pexels Stock Media Browser (BYOK):** Offline-first search & download cache (`%LOCALAPPDATA%\Mosyn\media_cache\pexels\`).
- **Shared Projects Folder & Portability:**
  - Single default projects folder (`<Documents>\Mosyn Studio\Projects\`, customizable in Settings) shared between `Mosyn.exe` and `MosynMCP.exe`, with automatic Dashboard discovery, **Recent Projects**, **Open Project… (`Ctrl+O`)**, drag-and-drop `.dmproj`, and CLI launch (`Mosyn.exe path\to\project.dmproj`).
  - Periodic crash-recovery autosave, **Collect Assets into Project**, and **Relink Missing Media**.
- **AI & Automation (`dm-mcp` → `MosynMCP.exe`):**
  - JSON-RPC 2.0 MCP server (`stdio`) with **34 tools** covering project management, XML templates, layers/grouping, recursive `parent_id`, `set_camera`, effect parameter keyframes, atomic `batch_keyframes` (single Undo), `get_keyframes`, `measure_text`, `undo`/`redo`, `collect_project_assets`, headless PNG preview, and FFmpeg export.
  - **Live Sync** auto-reloads external `.dmproj` changes from `MosynMCP.exe` directly in `Mosyn.exe`.
- **Open XML Templates (`<mosyn-template version="1">`):** Safe, schema-validated XML import/export with XXE, depth, element-count, and `NaN`/`Inf` guards.
- **Plugin Standard (API v1) & Plugin Store (`dm-plugins`):** Pure-Rust plugin manifest (`mosyn-plugin.toml`), SHA-256 verified ZIP installer with zip-slip protection, offline-first Plugin Store catalog, starter plugin scaffolding, and JSON-RPC 2.0 `sidecar_tool` host runner.
- **Sandboxed Expressions (`dm-script`):** Feature-gated pure-Rust expression evaluator with step and recursion depth limits.

## Documentation

| Document | Contents |
| --- | --- |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Architecture guide, clean-room rules, testing & PR workflow |
| [CHANGELOG.md](CHANGELOG.md) | Version history and release notes |
| [docs/MCP_SETUP.md](docs/MCP_SETUP.md) | Registering `MosynMCP.exe` in Antigravity, Claude Desktop, and Cursor |
| [docs/XML_TEMPLATE.md](docs/XML_TEMPLATE.md) | Open XML Template (`<mosyn-template version="1">`) schema reference |
| [docs/PLUGIN_STANDARD.md](docs/PLUGIN_STANDARD.md) | Plugin Standard API v1 (`mosyn-plugin.toml`, WGSL contract, sidecar protocol) |
| [plugins/README.md](plugins/README.md) | Community Plugin Store registry (`registry.json`) and example plugin |
| [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) | Rust crate, Lucide icon, font, and FFmpeg attribution |

## Requirements

- **OS:** Windows 10 / 11 (x64)
- **GPU:** DirectX 12 / Vulkan compatible adapter (for `wgpu` rendering and `MSAA 4x`)
- **FFmpeg & FFprobe:** Required in `PATH` for media probing, audio extraction, video frame decoding, and exporting video/GIF/audio.

## Download

Prebuilt Windows portable archives (`Mosyn.exe`, `MosynMCP.exe`, and `assets/`) are published on GitHub Releases:

`https://github.com/ryzennth/mosyn-studio/releases`

Keep the `assets/` folder next to `Mosyn.exe` and `MosynMCP.exe` so built-in effects and curated fonts load at runtime.

## Build from Source

Requires the stable **Rust toolchain** (`rustup`) and Visual Studio Build Tools (MSVC linker + Windows SDK).

```powershell
# Clone repository
git clone https://github.com/ryzennth/mosyn-studio.git
cd mosyn-studio

# Check and test all 8 crates
cargo check --workspace
cargo test --workspace

# Build optimized release binaries (Mosyn.exe & MosynMCP.exe)
cargo build --release --workspace
```

## Workspace Structure

```text
mosyn-studio/
├── Cargo.toml
├── Cargo.lock
├── DESIGN.md
├── assets/
│   ├── effects/       # 80 declarative .toml schemas + original .wgsl shaders
│   ├── fonts/         # 14 SIL OFL 1.1 families + Lucide icon font
│   ├── icon.ico       # Multi-size Windows PE executable icon
│   └── icon_256.png   # Embedded window/header icon
├── docs/
│   ├── MCP_SETUP.md
│   ├── PLUGIN_STANDARD.md
│   └── XML_TEMPLATE.md
├── plugins/
│   ├── registry.json  # Official Plugin Store catalog (schema_version: 1)
│   └── examples/      # Reference warm_vintage_effect contributor plugin
└── crates/
    ├── dm-core/       # Scene model, keyframes, easing, math, commands, UndoStack
    ├── dm-storage/    # TOML config, shared projects dir, .dmproj ZIP, XML templates, registries
    ├── dm-render/     # wgpu linear premultiplied compositor, MSAA 4x, Dual Kawase blur, text metrics
    ├── dm-media/      # FFmpeg/FFprobe sidecar, preflight, cpal audio clock, Pexels client, export worker
    ├── dm-script/     # Sandboxed pure-Rust expression evaluator
    ├── dm-plugins/    # Plugin Standard API v1, SHA-256, registry, offline store client, sidecar runner
    ├── dm-mcp/        # MCP JSON-RPC 2.0 stdio server (outputs MosynMCP.exe)
    └── dm-app/        # eframe/egui desktop UI (outputs Mosyn.exe)
```

## Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| `Space` / `J` `K` `L` | Play/Pause, Reverse/Pause/Forward |
| `Left` / `Right` | Step 1 frame |
| `Up` / `Down` | Jump to selected layer end / start (or composition end / start) |
| `F11` / `Esc` | Toggle / exit Fullscreen Preview |
| `Ctrl+O` / `Ctrl+S` | Open / Save `.dmproj` project bundle |
| `Ctrl+Shift+E` | Export current frame as PNG |
| `Ctrl+Z` / `Ctrl+Shift+Z` / `Ctrl+Y` | Undo / Redo |
| `Ctrl+C` / `Ctrl+V` | Copy / Paste selected keyframe at playhead |
| `Ctrl+D` | Duplicate selected layer(s) |
| `Ctrl+G` / `Ctrl+Shift+G` | Group / Ungroup layers |
| `Delete` | Delete selected keyframe or layer(s) |
| `Esc` | Cancel modal/Eyedropper or clear selection |
| `Ctrl+Wheel` / `Shift+Wheel` | Zoom / Horizontal pan over Timeline |

## License

Mosyn Studio source code is licensed under the **MIT License**. See [LICENSE](LICENSE).

Third-party Rust crates, Lucide icons, curated SIL OFL 1.1 fonts, and external FFmpeg usage are documented in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
