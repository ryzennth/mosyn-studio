# Third-Party Notices

Mosyn Studio uses the following open-source libraries, icon sets, fonts, and external tools. All third-party assets retain their original licenses and copyrights.

## Fonts (`assets/fonts/`)

- **Lucide Icons** (`lucide.ttf`): ISC License. https://lucide.dev
- **Curated Text Fonts** (SIL Open Font License 1.1; see `assets/fonts/LICENSES.md` for full family breakdown):
  - `Inter`, `Plus Jakarta Sans`, `DM Sans`, `Outfit`
  - `Bebas Neue`, `Oswald`, `Space Grotesk`, `Syne`
  - `Playfair Display`, `DM Serif Display`
  - `Caveat`, `Dancing Script`
  - `JetBrains Mono`, `Space Mono`

## Rust Crates (see `Cargo.toml` / `Cargo.lock`)

- `eframe`, `egui`, `egui-wgpu` (MIT / Apache-2.0)
- `wgpu`, `naga` (MIT / Apache-2.0)
- `lyon_tessellation` (MIT / Apache-2.0)
- `ab_glyph` (Apache-2.0)
- `cpal` (Apache-2.0)
- `serde`, `serde_json`, `toml` (MIT / Apache-2.0)
- `quick-xml` (MIT)
- `zip` (MIT)
- `directories` (MIT / Apache-2.0)
- `rfd` (MIT)
- `png` (MIT / Apache-2.0)
- `uuid`, `thiserror`, `bytemuck`, `pollster` (MIT / Apache-2.0)
- `winresource` (MIT, Windows build-dependency)
- `tempfile` (MIT / Apache-2.0, dev-dependency)

## External Tools (Not Bundled)

- **FFmpeg / FFprobe** (LGPL / GPL depending on user-installed build): Invoked as an external CLI process from the user's `PATH`. Mosyn Studio does not redistribute FFmpeg binaries inside this repository.
