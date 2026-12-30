use std::path::PathBuf;

use thiserror::Error;

/// Structured error type for local storage, config, project bundle, and cache operations.
#[derive(Debug, Error)]
pub enum StorageError {
    #[error("I/O error at '{path}': {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to resolve platform application directories")]
    AppDirsUnavailable,

    #[error("TOML serialization error: {0}")]
    TomlSerialize(#[from] toml::ser::Error),

    #[error("TOML deserialization error: {0}")]
    TomlDeserialize(#[from] toml::de::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("ZIP archive error: {0}")]
    Zip(#[from] zip::result::ZipError),

    #[error("core domain error: {0}")]
    Core(#[from] dm_core::CoreError),

    #[error("unsafe archive or asset path rejected: '{0}'")]
    UnsafePath(String),

    #[error("missing required bundle entry: '{0}'")]
    MissingEntry(String),

    #[error("unsupported schema version {found} (max supported: {max_supported})")]
    UnsupportedSchemaVersion { found: u32, max_supported: u32 },

    #[error("migration failed from schema v{from} to v{to}: {reason}")]
    MigrationFailed { from: u32, to: u32, reason: String },

    #[error("project not found in index: {0}")]
    ProjectNotFound(String),

    #[error("XML template parse error: {0}")]
    XmlParse(String),

    #[error("XML template limit exceeded: {0}")]
    XmlLimitExceeded(String),

    #[error("invalid XML value for '{field}': '{value}'")]
    XmlInvalidValue { field: String, value: String },
}
