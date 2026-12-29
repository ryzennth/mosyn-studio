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
  - Multi-selection (`Click`, `Ctrl+Click`, `Shift+Click`), synchronized vertical/horizontal scrollbars, `Ctrl+Wheel` cursor-anchored zoom, magnetic snapping, anchor-based clip trim, bookmarks, and drag-and-drop reorder.
  - **Grouping:** `Group` (`Ctrl+G`), `Mask Group`, `Exclude Group`, `Ungroup` (`Ctrl+Shift+G`), and double-click `Enter Group` breadcrumb editing, all isolated in offscreen group buffers and backed by atomic `UndoStack`.
- **80 Data-Driven Original Effects:** Categorized searchable modal browser (`Color`, `Blur`, `Distort`, `Transform`, `Stylize`, `Procedural`, `Matte`, `Repeat`, `Other / Utility` including `Copy Background` and `Magnify Background`) with lazy WGSL shader compilation, favorites/recents, and JSON presets.
- **20 Parametric Live Shapes & Drawing Tool:** `Rect`, `RoundRect`, `Circle`, `Ellipse`, `Triangle`, `Quad`, `Penta`, `Poly`, `Star`, `Arc`, `Pie`, `Arrow`, `Line`, `WideLine`, `Plus`, `Moon`, `Multifoil`, `Stamp`, `Teardrop`, `CalloutRoundRect`, plus `Pen`/`Brush`/`Eraser` layers.
- **Editorial Typography & Curated Font Pack:** 14 bundled **SIL OFL 1.1** font families (`Inter`, `Plus Jakarta Sans`, `DM Sans`, `Outfit`, `Bebas Neue`, `Oswald`, `Space Grotesk`, `Syne`, `Playfair Display`, `DM Serif Display`, `Caveat`, `Dancing Script`, `JetBrains Mono`, `Space Mono`), user font importing (`.ttf`/`.otf`), dynamic bucket glyph atlases (up to `384px`), typewriter reveal, background highlight pills, and portable `.dmproj` font bundling.
- **Canvas Tools & Controls:** Zero-copy preview canvas, interactive 8-handle + rotate bounding box, combined multi-select drag, **Eyedropper (`Pipette`)** sampling linear to sRGB directly from the GPU buffer, tactile Move/Rotate/Scale/Skew controls, HSV Hue Ring color picker, gradient editor, and interactive Bezier graph editor.
- **Real-Time Audio & Export (`dm-media`):** Lock-free `cpal` audio clock with selectable resampling, waveform display, FFmpeg/FFprobe sidecar (`CREATE_NO_WINDOW`), and background export to **MP4 (H.264)**, **WebM (VP9)**, **GIF**, **PNG Sequence**, and **M4A (AAC)** with full preview/export parity.
- **Sandboxed Expressions (`dm-script`):** Feature-gated pure-Rust expression evaluator with step and recursion depth limits.

## Requirements

- **OS:** Windows 10 / 11 (x64)
- **GPU:** DirectX 12 / Vulkan compatible adapter (for `wgpu` rendering and `MSAA 4x`)
- **FFmpeg & FFprobe:** Required in `PATH` for media probing, audio extraction, video frame decoding, and exporting video/GIF/audio.

## Download

Prebuilt Windows binaries can be downloaded from GitHub Releases:

`https://github.com/<YOUR_USERNAME>/mosyn-studio/releases`

When running a standalone release zip, keep the `assets/` folder next to `Mosyn.exe` so built-in effects and curated fonts load at runtime.

## Build from Source

Requires the latest stable **Rust toolchain** (`rustup`) and Visual Studio Build Tools (MSVC linker + Windows SDK).

```powershell
# Clone repository
git clone https://github.com/<YOUR_USERNAME>/mosyn-studio.git
cd mosyn-studio

# Run checks and tests
cargo check --workspace
cargo test --workspace

# Build optimized release binary (outputs target/release/Mosyn.exe)
cargo build --release -p dm-app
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
└── crates/
    ├── dm-core/       # Scene model, keyframes, easing, math, commands, UndoStack
    ├── dm-storage/    # TOML config, project index, .dmproj ZIP bundles, font & effect registries
    ├── dm-render/     # wgpu linear premultiplied compositor, MSAA 4x, Dual Kawase blur, font atlas
    ├── dm-media/      # FFmpeg/FFprobe sidecar, lock-free cpal audio clock, export worker
    ├── dm-script/     # Sandboxed pure-Rust expression evaluator
    └── dm-app/        # eframe/egui desktop UI (outputs Mosyn.exe)
```

## Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| `Space` / `J` `K` `L` | Play/Pause, Reverse/Pause/Forward |
| `Left` / `Right` | Step 1 frame |
| `Ctrl+Z` / `Ctrl+Shift+Z` / `Ctrl+Y` | Undo / Redo |
| `Ctrl+S` | Save `.dmproj` project bundle |
| `Ctrl+D` | Duplicate selected layer(s) |
| `Ctrl+G` / `Ctrl+Shift+G` | Group / Ungroup layers |
| `Delete` | Delete selected keyframe or layer(s) |
| `Esc` | Cancel modal/Eyedropper or clear selection |
| `Ctrl+Wheel` / `Shift+Wheel` | Zoom / Horizontal pan over Timeline |

## License

Mosyn Studio source code is licensed under the **MIT License**. See [LICENSE](LICENSE).

Third-party Rust crates, Lucide icons, curated SIL OFL 1.1 fonts, and external FFmpeg usage are documented in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
