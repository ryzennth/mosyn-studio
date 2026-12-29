//! Embedded **Mosyn Studio** app icon (`assets/icon_256.png`) decoded once via `png`
//! for the OS window/taskbar (`egui::IconData`) and UI headers (`egui::TextureHandle`).

use std::io::Cursor;

use egui::{self, ColorImage, IconData, TextureHandle, TextureOptions};

const ICON_PNG: &[u8] = include_bytes!("../../../assets/icon_256.png");

/// Decodes the embedded PNG into `(rgba, width, height)`. Returns `None` if corrupt.
pub fn decode_rgba() -> Option<(Vec<u8>, u32, u32)> {
    let mut decoder = png::Decoder::new(Cursor::new(ICON_PNG));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let buf_size = reader.output_buffer_size()?;
    let mut buf = vec![0_u8; buf_size];
    let info = reader.next_frame(&mut buf).ok()?;
    buf.truncate(info.buffer_size());

    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for chunk in buf.chunks_exact(3) {
                out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
            out
        }
        _ => return None,
    };

    Some((rgba, info.width, info.height))
}

/// Builds `egui::IconData` for `ViewportBuilder::with_icon(...)`.
pub fn load_viewport_icon() -> Option<IconData> {
    let (rgba, width, height) = decode_rgba()?;
    Some(IconData {
        rgba,
        width,
        height,
    })
}

/// Uploads the embedded app icon as a single GPU texture handle for headers & About modal.
pub fn load_ui_texture(ctx: &egui::Context) -> Option<TextureHandle> {
    let (rgba, width, height) = decode_rgba()?;
    let image = ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &rgba);
    Some(ctx.load_texture("mosyn_app_icon", image, TextureOptions::LINEAR))
}
