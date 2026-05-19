//! Import external logs into Reflara replay artifacts.
//!
//! The OSS toolkit defines the canonical [`TraceEvent`] schema, but
//! plenty of tools out there produce trace-like data in their own
//! formats: line-delimited JSON dumped by a custom logger, OpenAI
//! chat-completion responses saved to disk, Anthropic message logs,
//! and so on. This crate turns those into replay artifacts you can
//! validate, diff, and inspect like any other `.nrt` file.
//!
//! # Supported sources
//!
//! - **JSONL** (line-delimited [`TraceEvent`] JSON): the canonical
//!   passthrough.
//! - **OpenAI chat-completion JSON dumps**: one JSON document per
//!   request/response.
//! - **Anthropic Messages-API dumps**: one JSON document per call.
//!
//! Each importer returns a [`reflara_replay::ReplayArtifact`] that
//! can be written to disk with [`reflara_replay::ReplayWriter`].
//!
//! # Public-safe by design
//!
//! Importers are deliberately mechanical translators. They do not
//! infer causal links, score quality, or annotate traces with hosted
//! intelligence — they just rebuild the canonical schema from a
//! known input format. Translating richer signal (intent inference,
//! anomaly attribution, etc.) belongs in the hosted product.

#![forbid(unsafe_code)]
#![deny(rust_2018_idioms)]
#![warn(missing_docs)]

pub mod anthropic;
pub mod jsonl;
pub mod openai;

use thiserror::Error;

/// Error type shared across importers.
#[derive(Debug, Error)]
pub enum ImportError {
    /// I/O error.
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    /// JSON parsing error.
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    /// The input did not match the importer's expected shape.
    #[error("invalid input: {0}")]
    Invalid(String),
    /// Underlying core error.
    #[error("core: {0}")]
    Core(#[from] reflara_core::CoreError),
}

/// Result alias used by every importer.
pub type Result<T> = std::result::Result<T, ImportError>;
