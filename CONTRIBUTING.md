# Contributing to Mosyn Studio

Thank you for your interest in contributing to **Mosyn Studio**! Documentation and clear standards are the backbone of this project — please review the guides below before submitting changes.

## Key Documentation

- [README.md](README.md) — Overview, requirements, build commands, and shortcuts
- [docs/PLUGIN_STANDARD.md](docs/PLUGIN_STANDARD.md) — Writing shaders, templates, scripts, fonts, or JSON-RPC sidecar plugins (`mosyn-plugin.toml`, API v1)
- [docs/MCP_SETUP.md](docs/MCP_SETUP.md) — Setting up and testing `MosynMCP.exe` (34 JSON-RPC 2.0 tools)
- [docs/XML_TEMPLATE.md](docs/XML_TEMPLATE.md) — Open XML Template format (`<mosyn-template version="1">`)
- [plugins/README.md](plugins/README.md) — Submitting a community plugin to `plugins/registry.json`

## Architecture at a Glance

| Crate | Responsibility |
| --- | --- |
| `dm-core` | Pure domain model (`Scene`, `SceneElement`, `Keyable`, `Easing`, `UndoStack`, commands). No desktop OS deps. |
| `dm-storage` | `AppConfig`, shared default projects folder, `.dmproj` ZIP bundles, `EffectRegistry`, `FontManager`, XML templates, autosave, portable assets. |
| `dm-render` | Pure `wgpu` linear premultiplied compositor (`Rgba16Float`), `MSAA 4x`, Dual Kawase blur, font atlas & `measure_text_metrics`. No desktop OS deps. |
| `dm-media` | FFmpeg/FFprobe sidecar (`CREATE_NO_WINDOW`), preflight checks, `cpal` audio clock, `SceneMediaLoader`, Pexels client, export worker. |
| `dm-script` | Sandboxed pure-Rust Rhai expression evaluator with step/recursion limits. |
| `dm-plugins` | Plugin Standard API v1 manifest validator, pure-Rust SHA-256, safe ZIP installer, offline-first Store client, sidecar JSON-RPC host runner. |
| `dm-mcp` | `MosynMCP.exe` JSON-RPC 2.0 `stdio` server (all logs strictly to `stderr`). |
| `dm-app` | `Mosyn.exe` desktop UI (`eframe`/`egui` + zero-copy `wgpu`). |

## Engineering Guidelines

1. **Clean-Room Rule:** All shaders, schemas, icons, UI code, and algorithms submitted must be original or permissively licensed. Do not submit copied proprietary assets, shaders, or trademarked resources.
2. **Error Handling:** Avoid unchecked `unwrap()` calls in library crates (`dm-core`, `dm-storage`, `dm-render`, `dm-media`, `dm-script`, `dm-plugins`). Return structured `thiserror` error types.
3. **Color & Render Contract:** Every GPU pass in `dm-render`, `assets/effects/`, and effect plugins operates in **linear color space** with **premultiplied alpha** (`Rgba16Float`), converting sRGB only at input/output boundaries.
4. **Effect Shader Contract (`WGSL`):** Bind `@binding(0) var<uniform> u: EffectUniforms;`, `@binding(1) var input_tex: texture_2d<f32>;`, `@binding(2) var samp: sampler;`, with entry points `vs_fullscreen` and `fs_effect`.
5. **Z-Order Contract:** `scene.elements[0]` is the frontmost layer (top row in Layers & Timeline). Compositing iterates back-to-front (`iter().rev()`), while canvas hit-testing iterates front-to-back.
6. **Offline-First & Security:** Do not perform automatic network calls on startup. Validate external paths against traversal/zip-slip, guard XML/archive sizes, and never commit API keys or secrets.
7. **Windows Console Hygiene:** Release `Mosyn.exe` uses `windows_subsystem = "windows"`. `MosynMCP.exe` must remain a console `stdio` binary, and subprocesses must use `dm_media::hidden_command`.

## Verification Commands

Before opening a pull request, run:

```powershell
cargo check --workspace
cargo test --workspace
cargo build --release --workspace
```

All WGSL shaders under `assets/effects/` and `crates/dm-render/src/shaders/` are automatically validated via `naga` during `cargo test --workspace`.

## Pull Request Checklist

- Keep changes focused and modular.
- Add unit or integration tests for new commands, storage behavior, MCP tools, or geometry/shader helpers.
- Update relevant documentation (`README.md`, `docs/*.md`, `CHANGELOG.md`, `THIRD_PARTY_NOTICES.md`) whenever behavior, schemas, or dependencies change.
- Do not commit build artifacts (`target/`, `*.exe`, `*.zip`) or local project files (`*.dmproj`).
