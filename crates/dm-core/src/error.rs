use thiserror::Error;

/// Domain errors returned by `dm-core`.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum CoreError {
    #[error("element not found: {0}")]
    ElementNotFound(u64),

    #[error("parenting cycle detected for element {child} -> {parent}")]
    ParentCycle { child: u64, parent: u64 },

    #[error("invalid index {index} for length {len}")]
    IndexOutOfBounds { index: usize, len: usize },

    #[error("invalid color hex string: {0}")]
    InvalidColorHex(String),

    #[error("invalid keyframe time: {0} (must be finite)")]
    InvalidTime(f64),

    #[error("invalid parameter value for '{name}': {reason}")]
    InvalidParameter { name: String, reason: String },

    #[error("invalid operation: {0}")]
    InvalidOperation(String),

    #[error("serialization error: {0}")]
    Serialization(String),
}
