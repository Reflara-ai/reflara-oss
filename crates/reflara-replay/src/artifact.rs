//! `ReplayArtifact` — the in-memory representation of a replay file.

use serde::{Deserialize, Serialize};

use reflara_core::{ContentHash, RunId};
use reflara_events::TraceEvent;

/// On-disk header. Encoded as JSON so that anybody with `jq` can
/// inspect it without our tooling.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReplayHeader {
    /// Run identifier.
    pub trace_id: RunId,
    /// Best-effort agent name.
    #[serde(default)]
    pub agent_name: String,
    /// First event timestamp.
    pub started_at_ns: u64,
    /// Last event timestamp.
    pub ended_at_ns: u64,
    /// Wire-format schema version.
    pub schema_version: u16,
    /// Number of event frames in the artifact body.
    pub frame_count: u64,
    /// `"none"` or `"zstd"`.
    pub compression: String,
    /// BLAKE3 hash of the concatenated frames region. Recomputed at
    /// read time and compared against the trailer.
    pub content_hash: ContentHash,
    /// Optional free-form metadata.
    #[serde(default)]
    pub metadata: serde_json::Value,
}

/// Lightweight summary of an artifact's contents (what `inspect` shows).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReplayMetadata {
    /// Run identifier.
    pub trace_id: RunId,
    /// Agent name.
    pub agent_name: String,
    /// Total event count.
    pub frame_count: u64,
    /// Schema version.
    pub schema_version: u16,
    /// Duration in nanoseconds.
    pub duration_ns: u64,
    /// Content hash (short form).
    pub content_hash_short: String,
    /// File size on disk.
    pub size_bytes: u64,
    /// Compression mode.
    pub compression: String,
}

/// A fully-loaded replay artifact.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReplayArtifact {
    /// Header.
    pub header: ReplayHeader,
    /// All events in HLC order.
    pub events: Vec<TraceEvent>,
}

impl ReplayArtifact {
    /// Construct an artifact from a list of events. Computes the
    /// content hash and fills in the header.
    pub fn from_events(
        trace_id: RunId,
        agent_name: impl Into<String>,
        events: Vec<TraceEvent>,
        metadata: serde_json::Value,
    ) -> Self {
        let started_at_ns = events.first().map(|e| e.timestamp_ns).unwrap_or(0);
        let ended_at_ns = events.last().map(|e| e.timestamp_ns).unwrap_or(0);
        let content_hash = hash_events(&events);
        let header = ReplayHeader {
            trace_id,
            agent_name: agent_name.into(),
            started_at_ns,
            ended_at_ns,
            schema_version: reflara_core::SCHEMA_VERSION,
            frame_count: events.len() as u64,
            compression: "none".into(),
            content_hash,
            metadata,
        };
        Self { header, events }
    }

    /// Compute a [`ReplayMetadata`] summary suitable for display.
    pub fn metadata(&self, size_bytes: u64) -> ReplayMetadata {
        ReplayMetadata {
            trace_id: self.header.trace_id,
            agent_name: self.header.agent_name.clone(),
            frame_count: self.header.frame_count,
            schema_version: self.header.schema_version,
            duration_ns: self
                .header
                .ended_at_ns
                .saturating_sub(self.header.started_at_ns),
            content_hash_short: self.header.content_hash.short(),
            size_bytes,
            compression: self.header.compression.clone(),
        }
    }
}

/// Compute the canonical content hash of an event vector.
///
/// Each event is JSON-canonicalised (sorted keys, no whitespace) and
/// length-prefixed before hashing. The length prefix prevents a
/// boundary-shift attack where two distinct event streams hash equal
/// because their concatenations are identical.
pub fn hash_events(events: &[TraceEvent]) -> ContentHash {
    let mut hasher = reflara_core::Hasher::new();
    for event in events {
        let canonical = canonical_event(event);
        hasher.update(&(canonical.len() as u64).to_le_bytes());
        hasher.update(canonical.as_bytes());
    }
    hasher.finalize()
}

fn canonical_event(event: &TraceEvent) -> String {
    // Serialize then re-canonicalize. We accept the round-trip cost in
    // exchange for using a single canonicalization implementation
    // across the workspace.
    let v: serde_json::Value =
        serde_json::to_value(event).expect("TraceEvent should be JSON-encodable");
    canonical_json(&v)
}

fn canonical_json(value: &serde_json::Value) -> String {
    let mut out = String::new();
    write_canonical(&mut out, value);
    out
}

fn write_canonical(out: &mut String, value: &serde_json::Value) {
    use serde_json::Value::*;
    match value {
        Null => out.push_str("null"),
        Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Number(n) => out.push_str(&n.to_string()),
        String(s) => {
            let encoded =
                serde_json::to_string(s).expect("string is always JSON-encodable");
            out.push_str(&encoded);
        }
        Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_canonical(out, item);
            }
            out.push(']');
        }
        Object(map) => {
            let mut entries: Vec<_> = map.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            out.push('{');
            for (i, (k, v)) in entries.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                let k_encoded =
                    serde_json::to_string(k).expect("string is always JSON-encodable");
                out.push_str(&k_encoded);
                out.push(':');
                write_canonical(out, v);
            }
            out.push('}');
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reflara_core::Id;
    use reflara_events::builder::{EventBuilder, EventContext};

    #[test]
    fn hash_is_stable_across_runs() {
        let ctx = EventContext::new(Id::random(), Id::random());
        let b = EventBuilder::new(&ctx);
        let mut e1 = b.agent_start("a", None);
        let mut e2 = b.agent_start("a", None);
        e1.event_id = Id::zero();
        e2.event_id = Id::zero();
        e1.timestamp_ns = 100;
        e2.timestamp_ns = 100;
        let h1 = hash_events(&[e1.clone()]);
        let h2 = hash_events(&[e2]);
        assert_eq!(h1, h2);
    }

    #[test]
    fn hash_differs_for_different_events() {
        let ctx = EventContext::new(Id::random(), Id::random());
        let b = EventBuilder::new(&ctx);
        let mut e1 = b.agent_start("a", None);
        let mut e2 = b.agent_start("b", None);
        e1.event_id = Id::zero();
        e2.event_id = Id::zero();
        e1.timestamp_ns = 100;
        e2.timestamp_ns = 100;
        assert_ne!(hash_events(&[e1]), hash_events(&[e2]));
    }

    #[test]
    fn length_prefix_prevents_boundary_shift() {
        // Two vectors whose concatenated canonical forms would
        // otherwise collide.
        let ctx = EventContext::new(Id::random(), Id::random());
        let b = EventBuilder::new(&ctx);
        let mut a = b.agent_start("xy", None);
        let mut bb = b.agent_start("zw", None);
        a.event_id = Id::zero();
        bb.event_id = Id::zero();
        a.timestamp_ns = 1;
        bb.timestamp_ns = 2;
        let mut c = b.agent_start("x", None);
        let mut d = b.agent_start("yzw", None);
        c.event_id = Id::zero();
        d.event_id = Id::zero();
        c.timestamp_ns = 1;
        d.timestamp_ns = 2;
        assert_ne!(hash_events(&[a, bb]), hash_events(&[c, d]));
    }
}
