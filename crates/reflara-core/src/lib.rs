//! Foundational primitives for the Reflara open-source platform.
//!
//! This crate intentionally has zero domain knowledge. It defines the
//! ID, timestamp, hashing, error, and codec primitives that the rest of
//! the workspace builds on. Higher-level crates (events, replay, index)
//! pull these in to avoid re-inventing the same building blocks.

#![forbid(unsafe_code)]
#![deny(rust_2018_idioms)]
#![warn(missing_docs)]

pub mod codec;
pub mod error;
pub mod hash;
pub mod id;
pub mod time;
pub mod version;

pub use error::{CoreError, Result};
pub use hash::{ContentHash, Hasher};
pub use id::{Id, IdKind, RunId, SpanId, EventId};
pub use time::{Hlc, Timestamp};
pub use version::SCHEMA_VERSION;
