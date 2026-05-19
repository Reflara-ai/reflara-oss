//! Local replay artifact format and timeline traversal.
//!
//! A replay artifact is a self-describing, content-addressed file that
//! captures a full agent execution: header metadata, an ordered stream
//! of [`TraceEvent`]s, and a trailing checksum. Artifacts are
//! readable without a network connection — you can hand somebody a
//! `.nrt` file and they can inspect, validate, and replay it locally.
//!
//! # On-disk layout
//!
//! ```text
//! [magic: 4]   "NRT1"
//! [version: 2] little-endian u16 schema version
//! [flags:   2] little-endian u16 (bit 0 = zstd-compressed frames)
//! [header_len: 4] big-endian u32 length of the JSON header
//! [header: N]  utf-8 JSON object (run_id, agent_name, timestamps,
//!              schema_version, frame_count, content_hash, ...)
//! [frames: M]  bincode frames produced by `reflara_core::codec`
//! [trailer_magic: 4] "NRTE"
//! [content_hash: 32] BLAKE3 hash of the concatenated frames region
//! [crc32: 4]   CRC32C of the full file up to and including hash
//! ```
//!
//! All multi-byte numeric fields except `header_len` are little-endian
//! (matching the `reflara-core` codec). `header_len` is big-endian so
//! that the magic + first few bytes give a stable file signature for
//! identification (`file`(1) signature line).

#![forbid(unsafe_code)]
#![deny(rust_2018_idioms)]
#![warn(missing_docs)]

pub mod artifact;
pub mod reader;
pub mod timeline;
pub mod writer;

pub use artifact::{ReplayArtifact, ReplayHeader, ReplayMetadata};
pub use reader::ReplayReader;
pub use timeline::{Timeline, TimelineNode, TraversalOrder};
pub use writer::{ReplayWriter, WriteOptions};

/// Magic bytes for a replay artifact file.
pub const ARTIFACT_MAGIC: [u8; 4] = *b"NRT1";
/// Trailer magic.
pub const ARTIFACT_TRAILER: [u8; 4] = *b"NRTE";
