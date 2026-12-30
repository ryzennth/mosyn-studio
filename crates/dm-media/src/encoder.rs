//! Lightweight encoder/prober abstraction preparing **Mosyn Studio** for Android `MediaCodec`.

use std::path::Path;

use dm_core::Scene;

use crate::error::MediaError;
use crate::export::{start_export, ExportHandle, ExportSettings};
use crate::ffmpeg::{ffmpeg_available, ffprobe_available, probe_media, MediaMetadata};

/// Cross-platform media encoder & prober interface.
/// Desktop uses [`FfmpegSidecarBackend`]; Android v1.3.0 will plug in `MediaCodec` / `MediaExtractor`.
pub trait MediaEncoderBackend: Send + Sync {
    fn is_available(&self) -> bool;
    fn probe_available(&self) -> bool;
    fn probe(&self, path: &Path) -> Result<MediaMetadata, MediaError>;
    fn start_encode(&self, scene: Scene, settings: ExportSettings) -> ExportHandle;
}

/// Default desktop backend wrapping the external FFmpeg/FFprobe sidecar (`CREATE_NO_WINDOW`).
#[derive(Debug, Default, Clone, Copy)]
pub struct FfmpegSidecarBackend;

impl MediaEncoderBackend for FfmpegSidecarBackend {
    fn is_available(&self) -> bool {
        ffmpeg_available()
    }

    fn probe_available(&self) -> bool {
        ffprobe_available()
    }

    fn probe(&self, path: &Path) -> Result<MediaMetadata, MediaError> {
        probe_media(path)
    }

    fn start_encode(&self, scene: Scene, settings: ExportSettings) -> ExportHandle {
        start_export(scene, settings)
    }
}
