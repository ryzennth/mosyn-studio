//! Mosyn Studio: FFmpeg/FFprobe sidecar wrapper (`CREATE_NO_WINDOW`),
//! lock-free real-time `cpal` audio clock, waveform peak extractor, and background export worker.

pub mod audio_clock;
pub mod encoder;
pub mod error;
pub mod export;
pub mod ffmpeg;
pub mod media_loader;
pub mod pexels;

pub use audio_clock::AudioClock;
pub use encoder::{FfmpegSidecarBackend, MediaEncoderBackend};
pub use error::MediaError;
pub use export::{
    build_audio_filter_complex, build_audio_filter_complex_with_offset, collect_scene_audio_clips,
    start_export, ExportAudioClip, ExportContainer, ExportEffectAsset, ExportHandle,
    ExportProgress, ExportSettings,
};
pub use ffmpeg::{
    compute_waveform_peaks, decode_video_frame_rgba, extract_audio_pcm_f32, ffmpeg_available,
    ffprobe_available, find_ffmpeg_executable, hidden_command, preflight_ffmpeg, probe_media,
    AudioBuffer, FfmpegPreflightReport, MediaMetadata, VideoFrameCache,
};
pub use media_loader::SceneMediaLoader;
pub use pexels::{
    cached_item_path, download_to_cache_atomic, fetch_bytes, parse_photos_response,
    parse_videos_response, pexels_cache_dir_from_root, resolve_pexels_cache_dir, search_pexels,
    select_best_video_file, PexelsError, PexelsItem, PexelsMediaKind, PexelsSearchResult,
    PEXELS_DEFAULT_PER_PAGE,
};
