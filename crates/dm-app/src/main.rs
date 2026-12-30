#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Mosyn Studio: Pure-Rust Motion Graphics Editor (`eframe` / `egui` + zero-copy `wgpu`).

mod app;
mod app_icon;
mod canvas;
mod color_picker;
mod dashboard;
mod effects_ui;
mod export_ui;
mod graph_editor;
mod icons;
mod inspector;
mod layer_menu;
mod platform;
mod plugins_ui;
mod settings_ui;
mod state;
mod stock_media_ui;
mod text_ui;
mod theme;
mod timeline;

use app::MotionApp;
use eframe::egui;

fn main() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Mosyn Studio")
        .with_inner_size([1380.0, 840.0])
        .with_min_inner_size([980.0, 620.0]);
    if let Some(icon) = app_icon::load_viewport_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "Mosyn Studio",
        options,
        Box::new(|cc| Ok(Box::new(MotionApp::new(cc)))),
    )
}
