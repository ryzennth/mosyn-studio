//! Unified still-image (PNG/JPG) and video-frame (MP4/WebM/MOV) texture loader
//! shared identically across live preview (`dm-app`), headless MCP preview (`dm-mcp`),
//! single-frame PNG export, and FFmpeg video export (`dm-media`).

use std::collections::HashMap;
use std::path::Path;

use dm_core::{FillType, Scene};
use dm_render::OffscreenRenderer;
use dm_storage::resolve_media_path;

use crate::ffmpeg::{probe_media, VideoFrameCache};

const MAX_VIDEO_TEX_W: u32 = 1920;
const MAX_VIDEO_TEX_H: u32 = 1080;

/// Caches decoded still images (straight sRGB RGBA8 with full alpha) and video frames
/// so rendering `FillType::Media` layers never shows blank white boxes and seeks accurately.
pub struct SceneMediaLoader {
    images: HashMap<String, (u32, u32, Vec<u8>)>,
    video_dims: HashMap<String, (u32, u32, i64)>,
    failed_paths: HashMap<String, String>,
    video_cache: VideoFrameCache,
}

impl Default for SceneMediaLoader {
    fn default() -> Self {
        Self::new(24)
    }
}

impl SceneMediaLoader {
    pub fn new(video_cache_entries: usize) -> Self {
        Self {
            images: HashMap::new(),
            video_dims: HashMap::new(),
            failed_paths: HashMap::new(),
            video_cache: VideoFrameCache::new(video_cache_entries),
        }
    }

    pub fn last_error(&self, raw_path: &str) -> Option<&str> {
        self.failed_paths.get(raw_path).map(String::as_str)
    }

    /// Walks `scene` recursively (including nested `Group` / `Mask` / `Exclude` scenes) and
    /// uploads straight sRGB RGBA8 textures for every active `FillType::Media` layer.
    pub fn sync_scene_media_textures(
        &mut self,
        renderer: &mut OffscreenRenderer,
        scene: &Scene,
        scene_time_ms: f64,
        project_dir: Option<&Path>,
    ) {
        self.sync_recursive(renderer, scene, scene_time_ms, project_dir);
    }

    fn sync_recursive(
        &mut self,
        renderer: &mut OffscreenRenderer,
        scene: &Scene,
        scene_time_ms: f64,
        project_dir: Option<&Path>,
    ) {
        for el in &scene.elements {
            if !el.is_active_at(scene_time_ms) {
                continue;
            }
            if let Some(nested) = el.nested_scene.as_deref() {
                let lt = el.local_time_ms(scene_time_ms);
                self.sync_recursive(renderer, nested, lt, project_dir);
            }
            if el.fill_type != FillType::Media {
                continue;
            }
            let Some(raw_path) = el.fill_media.as_deref() else {
                continue;
            };
            if raw_path.trim().is_empty() {
                continue;
            }
            let resolved = resolve_media_path(raw_path, project_dir);
            if !resolved.is_file() {
                self.failed_paths
                    .insert(raw_path.to_string(), format!("file not found: {}", resolved.display()));
                continue;
            }

            let ext = resolved
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();

            if is_still_image_ext(&ext) {
                if renderer.has_media_texture(raw_path) {
                    continue;
                }
                if let Some((w, h, rgba)) = self.images.get(raw_path) {
                    renderer.set_media_texture_rgba8(raw_path.to_string(), *w, *h, rgba);
                    continue;
                }
                match image::open(&resolved) {
                    Ok(dyn_img) => {
                        let rgba_img = dyn_img.to_rgba8();
                        let (w, h) = rgba_img.dimensions();
                        let raw = rgba_img.into_raw();
                        renderer.set_media_texture_rgba8(raw_path.to_string(), w, h, &raw);
                        self.images.insert(raw_path.to_string(), (w, h, raw));
                        self.failed_paths.remove(raw_path);
                    }
                    Err(e) => {
                        self.failed_paths
                            .insert(raw_path.to_string(), format!("image decode failed: {e}"));
                    }
                }
            } else {
                // Video media: decode exact frame at element local playback time.
                let (nat_w, nat_h, nat_dur_ms) = if let Some(&cached) = self.video_dims.get(raw_path) {
                    cached
                } else if let Some(mi) = scene.media_info.get(raw_path).filter(|m| m.width > 0 && m.height > 0) {
                    let info = (mi.width, mi.height, mi.duration_ms);
                    self.video_dims.insert(raw_path.to_string(), info);
                    info
                } else if let Ok(meta) = probe_media(&resolved) {
                    let info = (meta.width.max(2), meta.height.max(2), meta.duration_ms);
                    self.video_dims.insert(raw_path.to_string(), info);
                    info
                } else {
                    (640, 360, 0)
                };

                let (dec_w, dec_h) = clamp_video_dims(nat_w, nat_h, MAX_VIDEO_TEX_W, MAX_VIDEO_TEX_H);
                let mut local_t = (el.local_time_ms(scene_time_ms) + f64::from(el.in_time_ms)).max(0.0);
                if nat_dur_ms > 0 {
                    let dur_f = nat_dur_ms as f64;
                    if el.loop_media {
                        local_t = local_t.rem_euclid(dur_f);
                    } else {
                        // Clamp slightly inside end so FFmpeg always yields the last valid frame.
                        local_t = local_t.min((dur_f - 40.0).max(0.0));
                    }
                }

                match self.video_cache.get_or_decode(&resolved, local_t, dec_w, dec_h) {
                    Ok(rgba) => {
                        renderer.set_media_texture_rgba8(raw_path.to_string(), dec_w, dec_h, rgba);
                        self.failed_paths.remove(raw_path);
                    }
                    Err(e) => {
                        self.failed_paths
                            .insert(raw_path.to_string(), format!("video frame decode failed: {e}"));
                    }
                }
            }
        }
    }
}

fn is_still_image_ext(ext: &str) -> bool {
    matches!(ext, "png" | "jpg" | "jpeg" | "webp" | "bmp")
}

fn clamp_video_dims(w: u32, h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    let w = w.max(2);
    let h = h.max(2);
    if w <= max_w && h <= max_h {
        return ((w / 2) * 2, (h / 2) * 2);
    }
    let scale = (max_w as f32 / w as f32).min(max_h as f32 / h as f32);
    let nw = (((w as f32 * scale).round() as u32).max(2) / 2) * 2;
    let nh = (((h as f32 * scale).round() as u32).max(2) / 2) * 2;
    (nw.max(2), nh.max(2))
}
