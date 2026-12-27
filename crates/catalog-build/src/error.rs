use std::path::PathBuf;
use thiserror::Error;

/// Typed error enum for `catalog-build` library APIs.
#[derive(Debug, Error)]
pub enum BuildError {
    #[error("validation failed with {count} diagnostic(s)")]
    ValidationFailed { count: usize },

    #[error("invalid identifier '{id}': {reason}")]
    InvalidIdentifier { id: String, reason: String },

    #[error("refusing to overwrite existing path: {path}")]
    PathExists { path: PathBuf },

    #[error("invalid configuration: {message}")]
    InvalidConfig { message: String },

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("template rendering error: {0}")]
    Template(#[from] askama::Error),
}
