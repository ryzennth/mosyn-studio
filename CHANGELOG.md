# Changelog

All notable changes to **Mosyn Studio** are documented in this file.

## [1.4.1] - 2026-12-31

### Added
- **`MosynMCP.exe` Stage 3 Tools (`38 → 49` tools, backwards-compatible):**
  - **Speed & Inspection:** `batch_ops` (single round-trip execution with 1× deferred auto-save), `get_layer` (full layer snapshot including nested groups), `probe_media`, and `render_filmstrip` (contact sheet up to 16 timestamps in a single PNG grid).
  - **Inline Image Blocks:** Added `return_image: true` support to `render_preview_frame`, `export_frame_png`, and `render_filmstrip` (emits standard MCP `image/png` base64 content blocks).
  - **Editor Parity:** Added `update_scene` (metadata + bookmarks), `set_audio` (`gain`/`muted`/`fade_in_ms`/`fade_out_ms`), `set_edge_style` (`stroke`/`drop_shadow`/`glow`), `set_gradient`, `set_shape_params`, `save_preset`, and `delete_preset`.
- **Extended Layer Controls:** Added `bg_highlight_pad_x`, `bg_highlight_pad_y`, `bg_highlight_radius`, `typewriter_start`, and `typewriter_end` to `set_text`, and `media_fill_mode` to `add_layer` / `set_fill_or_blend`.

### Fixed
- **Strict `add_effect` Parameter Validation:** Rejects unknown/typo parameter names with explicit errors listing valid parameters instead of silently ignoring them.
- **Group-Safe `duplicate_layers` & Nested Layer Ops:** Added deep ID allocation (`next_element_id_deep`) and recursive child ID + internal `parent` pointer remapping when duplicating groups; `delete_layers`, `duplicate_layers`, and `reorder_layer` now work inside nested groups.
- **Auto-Probed Audio Layers & Transform Warnings:** `add_layer(audio)` now probes duration automatically (and reports `probe_warning` on failure), and `set_transform` warns via `animated_warning` when editing base values of already-keyframed properties.
- **Auto-Save Performance & Docs:** Added `fonts_dirty` tracking to avoid redundant font bundling scans on non-text mutations, deferred auto-save in `batch_ops`, and updated `docs/MCP_SETUP.md` from `26` to `49` tools.

## [1.4.0] - 2026-12-31

### Added
- **Real Dashboard Project Thumbnails (`dm-app`):** Automatically renders aspect-correct offscreen preview thumbnails (max side `360px`) into `cache/thumbnails/<id>.png` on save with `mtime`-based texture cache invalidation and wireframe fallback.
- **Audio Controls & Fade Filters (`dm-core`, `dm-media`, `dm-app`):** Added `fade_in_ms` / `fade_out_ms` fields on `SceneElement`, compact **Audio** controls in the Inspector (Volume `0%..=200%`, Mute toggle, Fade In/Out ms), and FFmpeg `afade=t=in` / `afade=t=out` wiring in audio export filter graphs.
- **Multi-Keyframe Timeline Selection (`dm-app`):** Added `Shift+Click` multi-keyframe toggle, coordinated drag shifting across selected keyframes on the same layer, and atomic multi-keyframe deletion.
- **GitHub Actions CI/CD (`.github/workflows/`):** Added `ci.yml` (`windows-latest`: `plugins/registry.json` check, FFmpeg setup, `cargo check` / `cargo test --workspace`) and `release.yml` (automated `v*` tag release build, flat portable `.zip` + `.sha256`, and GitHub Release publishing).
- **`MosynMCP.exe` Stage 2 Tools (`34 → 38` tools, backwards-compatible):** Added `export_frame_png` (optional straight-alpha transparency), `split_layer` (root & nested groups, `project_ms`/`local_ms`, single Undo), `list_presets`, and `apply_effect_preset` (single Undo with unique `instance_id`s).

### Changed
- **LRU Video Frame Cache (`dm-media`):** Upgraded `VideoFrameCache::get_or_decode` to true LRU touch-on-hit eviction and increased default `SceneMediaLoader` cache capacity from `24` to `96` frames for smoother MP4 timeline scrubbing.

## [1.3.1] - 2026-12-30

### Fixed
- **Dashboard Card Row Overflow:** Fixed bottom card action row width math and frame stroke/scrollbar reserve so project cards wrap cleanly into balanced rows with zero right-edge clipping across window sizes.
- **Recent Projects Display Titles:** Resolved `.dmproj` entries in the Dashboard **Recent Projects** strip to their real project title from the project index instead of raw UUID filenames (with full path kept in tooltip).

## [1.3.0] - 2026-12-30

### Added
- **Shared Default Projects Folder & Direct `.dmproj` Open:** Single `<Documents>\Mosyn Studio\Projects\` folder (customizable in Settings) shared by `Mosyn.exe` and `MosynMCP.exe`, Dashboard auto-scan with **Refresh** / **Open Project…** / **Open Projects Folder**, **Recent Projects** strip (max 10, safe for missing files), **`Ctrl+O`** shortcut, drag-and-drop `.dmproj`, and CLI argument support.
- **Plugin Standard (API v1) & Offline-First Plugin Store (`dm-plugins`):** Standardized `mosyn-plugin.toml` manifest (`effect`, `sidecar_tool`, `template_pack`, `script_pack`, `font_pack`), pure-Rust FIPS 180-4 SHA-256 verifier, zip-slip & size-guarded installer, `PluginRegistry`, `StoreCatalog` client, JSON-RPC 2.0 `sidecar_tool` host runner, starter plugin scaffolding, `docs/PLUGIN_STANDARD.md`, `plugins/registry.json`, and example `warm_vintage_effect` plugin.
- **Editor Navigation & Fullscreen Preview:** `ArrowUp` / `ArrowDown` jump to selected layer end / start, smooth playback timeline auto-follow with lookahead, true **Fullscreen Preview (`F11` / `Esc`)** with floating transport bar up to `1920x1080`, and **keyframe copy/paste (`Ctrl+C` / `Ctrl+V`)**.
- **Documentation Refresh:** Updated `README.md` and `CONTRIBUTING.md` with full 8-crate architecture overview, links to `docs/PLUGIN_STANDARD.md`, `docs/MCP_SETUP.md`, and `docs/XML_TEMPLATE.md`, and complete keyboard shortcuts.

### Fixed
- **Child Layer Effects Inside Groups:** `encode_group_into_layer()` in `dm-render` now executes each child element's enabled effect stack (including Dual Kawase / Edge Blur and backdrop reads) in isolated scratch buffers for `Normal`, `Mask`, and `Exclude` groups.
- **Dynamic `M4aAudio` Multi-Clip Export:** Replaced hardcoded `[1:a]`..`[4:a]` stream replacement with `build_audio_filter_complex_with_offset(..., 0)` so audio-only exports work reliably with 5+ audio clips.

## [1.2.0] - 2026-12-30

### Added
- **Live Sync & Auto-Save (`dm-app` + `dm-mcp`):** Real-time external `.dmproj` hot-reload in `Mosyn.exe` (preserving playhead, zoom, and scroll) paired with atomic `MOSYN_AUTO_SAVE` in `MosynMCP.exe`.
- **Export Current Frame (PNG):** One-click frame export at the playhead (`Ctrl+Shift+E`) with optional transparent alpha and accurate linear premultiplied to straight sRGB RGBA8 conversion.
- **Pexels Stock Media Browser (BYOK):** Offline-first Pexels API photo/video search and download cache under `%LOCALAPPDATA%\Mosyn\media_cache\pexels\` with HD-preferred video selection and direct timeline import.
- **Desktop UX & Tablet Readiness:** Preview resolution scale (`Full` / `Half` / `Quarter`), contextual action bar, collapsible Inspector & Timeline panels, `Touch-Friendly Targets` mode, periodic auto-save recovery (`%LOCALAPPDATA%\Mosyn\autosave\`), portable **Collect Assets** / **Relink Missing Media**, and platform trait abstractions (`FileDialogProvider`, `MediaEncoderBackend`).
- **MCP Stage 1 Upgrade (`34` tools):** Added `keyframe_effect_param`, `batch_keyframes` (atomic validation + `project_ms`/`local_ms` + single Undo), `get_keyframes`, `measure_text` (`line_box` vs `glyph_bounds` & `visual_center_offset`), `undo`, `redo`, `collect_project_assets`, and `set_camera` (`camera_type`, `fov`, DoF, fog). Enriched `list_effects` with `name`, `min`, `max`, `default`, `unit`, and `animatable` metadata.
- **Windowless Release GUI:** Added `windows_subsystem = "windows"` on release `Mosyn.exe` while keeping `MosynMCP.exe` as a console `stdio` binary.

### Fixed
- **Imported PNG & MP4 Media Rendering:** Bound decoded still images (preserving alpha) and timestamped MP4 video frames to real `wgpu` textures (`GpuMediaTexture` + `SceneMediaLoader`) instead of solid white fallback boxes.
- **Late-Start Audio Export Truncation:** Replaced `-shortest` with explicit `-t` and FFmpeg `-filter_complex` (`atrim`, `adelay`, `apad`, `amix`) so 20s compositions with audio starting at 12s export full duration with leading silence.
- **Recursive Font Bundling & Sync:** Font bundling, preview sync, and export collection now traverse nested groups (`Group`, `Mask Group`, `Exclude Group`).
- **`set_text(color)` Immediate Sync:** Syncs text color with solid `fill_color` immediately (preserving `Gradient`/`Media` fills).
- **Exact Short `png_sequence` Duration:** Stopped forcing a 1000ms minimum duration when `auto_duration = false` so 150ms @ 60fps exports exactly 9 frames.
- **Recursive Grouped Parenting (`parent_id`):** `Scene::set_parent`, `resolve_world_matrix`, and MCP `update_layer` now support intra-group parenting with recursive cycle detection.
- **FFmpeg Preflight Checks:** Verified FFmpeg path, `rawvideo` demuxer, and target encoder before starting exports with actionable error messages.
- **Timeline Keyframe Interaction Gates:** Required layer focus and matching active property/effect context before selecting or dragging keyframe diamonds.

## [1.1.0] - 2026-12-30

### Added
- **MCP Server (`crates/dm-mcp` → `MosynMCP.exe`):** JSON-RPC 2.0 server over `stdio` wrapping `dm-core`, `dm-storage`, `dm-render`, and `dm-media` with 26 structured tools (project management, XML templates, layers/grouping, transforms/keyframes, text/fill/blend, fonts, 80 data-driven effects, headless PNG preview rendering via `OffscreenRenderer`, and FFmpeg media export). Includes `--root <dir>` / `MOSYN_MCP_ROOT` path confinement, traversal/symlink protection, overwrite guards, and `stderr`-only logging.
- **Open XML Template Import/Export (`dm-storage` + `dm-app`):** Added `<mosyn-template version="1">` powered by pure-Rust `quick-xml` (`0.43.0`) with full lossless round-trip for scenes, Z-ordered layers, groups (`Normal`, `Mask`, `Exclude`), transforms, keyframes (all 9 easing curves including recursive `Reversed`), gradients, edge decorations, 29 blend modes, typography, and effect stacks.
- **XML Parser Security:** Enforced `16 MiB` payload/file size cap, max nesting depth (`64`), max element count (`50,000`), XXE/DOCTYPE/custom-entity rejection, finite numeric validation (rejects `NaN`/`Inf`), and zero `unwrap()` calls in library code.
- **Desktop UI Integration (`dm-app`):** Added **Import XML Template** (Dashboard & Editor toolbar) and **Export XML Template** (Editor toolbar & Export dialog) via `rfd`, assigning a fresh project UUID on import to avoid overwriting existing projects.
- **Documentation & Tests:** Added `docs/XML_TEMPLATE.md` and `docs/MCP_SETUP.md` (setup guides for Antigravity, Claude Desktop, and Cursor), plus XML round-trip/security unit tests and MCP end-to-end integration tests.

## [1.0.0] - 2026-12-29

### Added
- Pure-Rust modular workspace (`dm-core`, `dm-storage`, `dm-render`, `dm-media`, `dm-script`, `dm-app`) producing `Mosyn.exe` with Windows PE metadata and embedded icon.
- Linear color space + premultiplied alpha (`Rgba16Float`) offscreen ping-pong `wgpu` compositor supporting all 29 blend modes.
- `MSAA 4x` vector rendering with adaptive `lyon_tessellation` tolerance and scale-aware `RoundRect` pill corners.
- Multi-pass **Dual Kawase** blur pyramid for smooth large-radius Gaussian Blur (up to `150+`), Drop Shadow, and Camera Depth-of-Field.
- Dynamic scale-aware font atlas buckets (`24px` to `384px`) with `2px` cell padding and 14 curated **SIL OFL 1.1** font families loaded at runtime.
- 80 original data-driven `.toml` + `.wgsl` effects across 9 categories (`Color`, `Blur`, `Distort`, `Transform`, `Stylize`, `Procedural`, `Matte`, `Repeat`, `Other / Utility`) with lazy GPU pipeline compilation.
- 20 parametric Live Shapes and freehand `Drawing` layers (`Pen`, `Brush`, `Eraser`).
- Multi-track Timeline with synchronized vertical/horizontal scrollbars, resizable panel height, `Ctrl+Wheel` cursor-anchored zoom, magnetic snapping, anchor-based trim handles, `+1.0s` right tail padding, and dynamic scene duration.
- Multi-selection (`Ctrl+Click`, `Shift+Click`), combined canvas bounding box drag, atomic batch duplicate/delete, **`Group` (`Ctrl+G`)**, **`Mask Group`**, **`Exclude Group`**, **`Ungroup` (`Ctrl+Shift+G`)**, and `Enter Group` breadcrumb editing.
- Interactive 8-handle + rotate canvas bounding box, **Eyedropper (`Pipette`)** sampling directly from the GPU buffer, tactile Move/Rotate/Scale/Skew controls, HSV Hue Ring color picker, and interactive Bezier graph editor.
- Lock-free `cpal` audio clock, FFmpeg/FFprobe sidecar integration, and background export worker (`MP4`, `WebM`, `GIF`, `PNG Sequence`, `M4A`) with full live-preview/export parity for fonts and effects.
- Atomic local storage (`config.toml`, `index.json`, `.dmproj` ZIP bundles with zip-slip validation and schema migration) and non-destructive migration from legacy `DesktopMotion` data directories.
