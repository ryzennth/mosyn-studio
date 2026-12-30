use thiserror::Error;

/// Structured errors for the `MosynMCP` JSON-RPC 2.0 server.
#[derive(Debug, Error)]
pub enum McpError {
    #[error("no project is currently loaded (call create_project, open_project, or import_xml_template first)")]
    NoProjectLoaded,

    #[error("invalid argument '{field}': {reason}")]
    InvalidArg { field: String, reason: String },

    #[error("layer not found: {0}")]
    LayerNotFound(u64),

    #[error("effect '{0}' not found in registry")]
    EffectNotFound(String),

    #[error("effect instance {0} not found on layer {1}")]
    EffectInstanceNotFound(u64, u64),

    #[error("path security violation: {0}")]
    SecurityViolation(String),

    #[error("refusing to overwrite existing file '{0}' (pass overwrite: true to replace)")]
    FileExists(String),

    #[error("core error: {0}")]
    Core(#[from] dm_core::CoreError),

    #[error("storage error: {0}")]
    Storage(#[from] dm_storage::StorageError),

    #[error("render error: {0}")]
    Render(#[from] dm_render::RenderError),

    #[error("media error: {0}")]
    Media(#[from] dm_media::MediaError),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}
