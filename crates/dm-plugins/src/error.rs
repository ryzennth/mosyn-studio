use std::path::PathBuf;
use thiserror::Error;

/// Structured errors for Mosyn Studio plugin manifest validation, installation, store, and host RPC.
#[derive(Debug, Error)]
pub enum PluginError {
    #[error("plugin API version {found} is not supported (expected {expected})")]
    UnsupportedApiVersion { found: u32, expected: u32 },

    #[error("invalid plugin manifest: {0}")]
    InvalidManifest(String),

    #[error("invalid plugin catalog: {0}")]
    InvalidCatalog(String),

    #[error("plugin not found: {0}")]
    NotFound(String),

    #[error("unsafe archive or plugin path: {0}")]
    UnsafePath(String),

    #[error("plugin archive exceeds safety limit: {0}")]
    ArchiveLimit(String),

    #[error("SHA-256 checksum mismatch (expected {expected}, got {actual})")]
    ChecksumMismatch { expected: String, actual: String },

    #[error("network error: {0}")]
    Network(String),

    #[error("download cancelled")]
    Cancelled,

    #[error("plugin runtime error: {0}")]
    Runtime(String),

    #[error("storage error: {0}")]
    Storage(#[from] dm_storage::StorageError),

    #[error("TOML error: {0}")]
    Toml(#[from] toml::de::Error),

    #[error("TOML serialize error: {0}")]
    TomlSer(#[from] toml::ser::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("ZIP error: {0}")]
    Zip(#[from] zip::result::ZipError),

    #[error("I/O error ({path}): {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}
