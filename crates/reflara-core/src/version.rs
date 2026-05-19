//! Schema versioning constants.

/// Canonical wire-format schema version.
///
/// Bumped whenever an on-disk or wire-incompatible change is made. The
/// replay artifact format and the binary codec both stamp this value
/// into their headers so older readers can refuse to load newer
/// artifacts rather than silently misinterpret them.
pub const SCHEMA_VERSION: u16 = 1;

/// Magic bytes prefixing every Reflara replay artifact on disk.
///
/// `"NRT1"` — Reflara Trace, version 1. A different magic indicates
/// either a corrupt file or a future format.
pub const REPLAY_MAGIC: [u8; 4] = *b"NRT1";

/// Magic bytes prefixing every Reflara index segment.
pub const INDEX_MAGIC: [u8; 4] = *b"NRI1";
