//! Mosyn Studio: FFmpeg/FFprobe sidecar wrapper (`CREATE_NO_WINDOW`),
//! lock-free real-time `cpal` audio clock, waveform peak extractor, and background export worker.

pub mod audio_clock;
pub mod error;
pub mod export;
pub mod ffmpeg;

pub use audio_clock::AudioClock;
pub use error::MediaError;
pub use export::{
    start_export, ExportContainer, ExportEffectAsset, ExportHandle, ExportProgress, ExportSettings,
};
pub use ffmpeg::{
    compute_waveform_peaks, decode_video_frame_rgba, extract_audio_pcm_f32, ffmpeg_available,
    ffprobe_available, hidden_command, probe_media, AudioBuffer, MediaMetadata, VideoFrameCache,
};
