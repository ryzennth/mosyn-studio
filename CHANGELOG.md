# Changelog

All notable changes to **Mosyn Studio** are documented in this file.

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
