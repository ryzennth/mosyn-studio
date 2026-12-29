use thiserror::Error;

/// Structured errors returned by `dm-media`.
#[derive(Debug, Error)]
pub enum MediaError {
    #[error("ffmpeg executable not found in PATH")]
    FfmpegNotFound,

    #[error("ffprobe executable not found in PATH")]
    FfprobeNotFound,

    #[error("process '{program}' failed (exit {code:?}): {stderr}")]
    ProcessFailed {
        program: String,
        code: Option<i32>,
        stderr: String,
    },

    #[error("invalid media output: {0}")]
    InvalidOutput(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON parse error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("render error: {0}")]
    Render(#[from] dm_render::RenderError),

    #[error("audio playback error: {0}")]
    Audio(String),

    #[error("export cancelled by user")]
    Cancelled,
}
