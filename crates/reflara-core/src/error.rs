//! Typed errors shared across the workspace.

use thiserror::Error;

/// Result alias used by every crate in the workspace.
pub type Result<T> = std::result::Result<T, CoreError>;

/// Errors that can occur in the foundational layer.
///
/// Higher-level crates wrap this with their own error enum so callers
/// can distinguish between a serialization error and, say, a missing
/// replay frame, even when the underlying cause is the same.
#[derive(Debug, Error)]
pub enum CoreError {
    /// A serialization (JSON or binary) operation failed.
    #[error("serialization error: {0}")]
    Serialize(String),

    /// A deserialization operation failed.
    #[error("deserialization error: {0}")]
    Deserialize(String),

    /// Data did not pass an integrity check (checksum, hash, magic byte).
    #[error("integrity error: {0}")]
    Integrity(String),

    /// A bounded buffer was exceeded.
    #[error("capacity error: {0}")]
    Capacity(String),

    /// An identifier was malformed.
    #[error("invalid identifier: {0}")]
    InvalidId(String),

    /// A value was outside the expected range.
    #[error("invalid value: {0}")]
    InvalidValue(String),

    /// An I/O error occurred.
    #[error("io error: {0}")]
    Io(String),

    /// The schema version of the artifact is not supported by this build.
    #[error("unsupported schema version: expected {expected}, got {actual}")]
    UnsupportedVersion {
        /// Schema version this build understands.
        expected: u16,
        /// Schema version found in the artifact.
        actual: u16,
    },
}

impl From<std::io::Error> for CoreError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value.to_string())
    }
}

impl From<serde_json::Error> for CoreError {
    fn from(value: serde_json::Error) -> Self {
        if value.is_data() || value.is_syntax() {
            Self::Deserialize(value.to_string())
        } else {
            Self::Serialize(value.to_string())
        }
    }
}

impl From<bincode::error::EncodeError> for CoreError {
    fn from(value: bincode::error::EncodeError) -> Self {
        Self::Serialize(value.to_string())
    }
}

impl From<bincode::error::DecodeError> for CoreError {
    fn from(value: bincode::error::DecodeError) -> Self {
        Self::Deserialize(value.to_string())
    }
}
