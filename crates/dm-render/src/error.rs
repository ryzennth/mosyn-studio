use thiserror::Error;

/// Structured errors returned by the `dm-render` GPU compositor.
#[derive(Debug, Error)]
pub enum RenderError {
    #[error("no compatible GPU adapter found")]
    NoAdapter,

    #[error("failed to request GPU device: {0}")]
    RequestDevice(String),

    #[error("invalid render target dimensions: {width}x{height}")]
    InvalidDimensions { width: u32, height: u32 },

    #[error("failed to map GPU readback buffer")]
    BufferMapFailed,

    #[error("vector tessellation failed: {0}")]
    Tessellation(String),

    #[error("failed to load font data: {0}")]
    FontLoad(String),

    #[error("core domain error: {0}")]
    Core(#[from] dm_core::CoreError),
}
