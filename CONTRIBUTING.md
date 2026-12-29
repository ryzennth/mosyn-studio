# Contributing to Mosyn Studio

Thank you for your interest in contributing to **Mosyn Studio**.

## Guidelines

1. **Clean-Room Rule:** All shaders, schemas, icons, UI code, and algorithms submitted must be original or permissively licensed. Do not submit copied proprietary assets, shaders, or trademarked resources.
2. **Error Handling:** Avoid unchecked `unwrap()` calls in library crates (`dm-core`, `dm-storage`, `dm-render`, `dm-media`, `dm-script`). Return structured `thiserror` error types.
3. **Color & Render Contract:** Every GPU pass in `dm-render` and `assets/effects/` operates in **linear color space** with **premultiplied alpha** (`Rgba16Float`), converting sRGB only at input/output boundaries.
4. **Z-Order Contract:** `scene.elements[0]` is the frontmost layer (top row in Layers & Timeline). Compositing iterates back-to-front (`iter().rev()`), while canvas hit-testing iterates front-to-back.
5. **Testing:** Before opening a pull request, verify:
   ```powershell
   cargo check --workspace
   cargo test --workspace
   cargo build --release -p dm-app
   ```
   All WGSL shaders under `assets/effects/` and `crates/dm-render/src/shaders/` are automatically validated via `naga`.

## Pull Requests

- Keep changes focused and modular.
- Add unit tests for new core commands, storage behavior, or shader/geometry helpers.
- Update `CHANGELOG.md` and `THIRD_PARTY_NOTICES.md` if adding features or dependencies.
