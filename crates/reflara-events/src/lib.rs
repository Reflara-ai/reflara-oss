//! Canonical event schema for the Reflara trace format.
//!
//! Every Reflara SDK — Python, TypeScript, the planned Go and Rust
//! SDKs — produces a stream of events conforming to this schema.
//! Downstream tooling (replay artifacts, indexing, validation,
//! analytics) reads only this surface. Adding a new event variant is a
//! deliberate breaking change tracked by [`SCHEMA_VERSION`].
//!
//! # Wire format
//!
//! Events serialize as JSON objects with a `type` discriminator
//! (matching the existing TypeScript schema). The same `TraceEvent`
//! enum round-trips through bincode for the binary replay format.
//!
//! ```
//! use reflara_events::{TraceEvent, EventBuilder, EventContext};
//! use reflara_core::{RunId, SpanId, Id};
//!
//! let ctx = EventContext::new(RunId::random(), SpanId::random());
//! let evt = EventBuilder::new(&ctx).agent_start("support_agent", None);
//! let json = serde_json::to_string(&evt).unwrap();
//! assert!(json.contains("\"type\":\"agent.start\""));
//! ```

#![forbid(unsafe_code)]
#![deny(rust_2018_idioms)]
#![warn(missing_docs)]

pub mod builder;
pub mod kinds;
pub mod payload;
pub mod stream;
pub mod types;

pub use builder::{EventBuilder, EventContext};
pub use kinds::{EventKind, FinishReason, ProviderKind, RunStatus, ToolStatus};
pub use payload::EventPayload;
pub use stream::EventStream;
pub use types::{Trace, TraceEvent};

pub use reflara_core::SCHEMA_VERSION;
