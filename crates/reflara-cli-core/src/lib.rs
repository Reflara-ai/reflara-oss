//! Shared CLI runtime — command implementations and output renderers.
//!
//! The binary in `cli/` is a thin clap wrapper around this crate. Tests
//! that exercise the CLI logic live here (where they don't have to
//! shell out) and the public bindings re-use the same renderers for
//! their "format like the CLI does" code path.

#![forbid(unsafe_code)]
#![deny(rust_2018_idioms)]
#![warn(missing_docs)]

pub mod commands;
pub mod explainer;
pub mod render;

pub use commands::{Outcome, OutputFormat};
