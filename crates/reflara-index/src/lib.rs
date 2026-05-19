//! Local indexing and query primitives for Reflara traces.
//!
//! Three indices live here:
//!
//! - [`SpanIndex`] — span ID → event indices, plus span tree pointers.
//! - [`KindIndex`] — `EventKind` → event indices.
//! - [`TimeIndex`] — sorted timestamps → event indices, with range
//!   query support.
//!
//! A higher-level [`ReplayIndex`] composes the three and exposes a
//! tiny query API (`find_by_kind`, `find_in_range`, `find_by_span`).
//! This is intentionally a flat, file-local index. Distributed
//! search-grade indexing remains a private-cloud concern.

#![forbid(unsafe_code)]
#![deny(rust_2018_idioms)]
#![warn(missing_docs)]

use std::hash::Hasher as _;

use ahash::AHashMap;
use serde::{Deserialize, Serialize};

use reflara_core::{ContentHash, SpanId, EventId};
use reflara_events::{EventKind, TraceEvent};
use reflara_replay::ReplayArtifact;

/// Span → event-indices index.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SpanIndex {
    /// Map of span ID to the event indices belonging to that span.
    pub by_span: AHashMap<SpanId, Vec<u32>>,
    /// Map of span ID to its parent span (zero = root).
    pub parent_of: AHashMap<SpanId, SpanId>,
}

impl SpanIndex {
    /// Build from an event slice.
    pub fn build(events: &[TraceEvent]) -> Self {
        let mut idx = Self::default();
        for (i, evt) in events.iter().enumerate() {
            idx.by_span
                .entry(evt.span_id)
                .or_default()
                .push(i as u32);
            if !evt.parent_span_id.is_zero() {
                idx.parent_of
                    .entry(evt.span_id)
                    .or_insert(evt.parent_span_id);
            }
        }
        idx
    }

    /// Event indices that belong to a given span.
    pub fn events_in(&self, span_id: &SpanId) -> &[u32] {
        self.by_span.get(span_id).map(|v| v.as_slice()).unwrap_or(&[])
    }

    /// Ancestors of a span, root last.
    pub fn ancestors(&self, mut span_id: SpanId) -> Vec<SpanId> {
        let mut out = Vec::new();
        while let Some(parent) = self.parent_of.get(&span_id).copied() {
            if parent.is_zero() {
                break;
            }
            out.push(parent);
            span_id = parent;
        }
        out
    }
}

/// `EventKind` → event-indices index.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct KindIndex {
    /// Map of event kind to the event indices of that kind.
    pub by_kind: AHashMap<EventKind, Vec<u32>>,
}

impl KindIndex {
    /// Build from an event slice.
    pub fn build(events: &[TraceEvent]) -> Self {
        let mut idx = Self::default();
        for (i, evt) in events.iter().enumerate() {
            idx.by_kind
                .entry(evt.kind())
                .or_default()
                .push(i as u32);
        }
        idx
    }

    /// Event indices of a kind.
    pub fn events_of_kind(&self, kind: EventKind) -> &[u32] {
        self.by_kind
            .get(&kind)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    /// Total count for a kind.
    pub fn count(&self, kind: EventKind) -> usize {
        self.by_kind.get(&kind).map(|v| v.len()).unwrap_or(0)
    }
}

/// Sorted (timestamp, event-index) index. Supports range queries.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TimeIndex {
    /// Pairs of `(timestamp_ns, event_index)` sorted by timestamp.
    pub entries: Vec<(u64, u32)>,
}

impl TimeIndex {
    /// Build from an event slice.
    pub fn build(events: &[TraceEvent]) -> Self {
        let mut entries: Vec<(u64, u32)> = events
            .iter()
            .enumerate()
            .map(|(i, e)| (e.timestamp_ns, i as u32))
            .collect();
        entries.sort_by_key(|e| e.0);
        Self { entries }
    }

    /// Event indices in `[start_ns, end_ns]`. Returned indices are
    /// in *timestamp* order, which matches the natural HLC order of
    /// the source events.
    pub fn range(&self, start_ns: u64, end_ns: u64) -> &[(u64, u32)] {
        // Binary search lower/upper bounds.
        let lo = self
            .entries
            .binary_search_by(|e| match e.0.cmp(&start_ns) {
                std::cmp::Ordering::Less => std::cmp::Ordering::Less,
                _ => std::cmp::Ordering::Greater,
            })
            .unwrap_or_else(|i| i);
        let hi = self
            .entries
            .binary_search_by(|e| match e.0.cmp(&end_ns) {
                std::cmp::Ordering::Greater => std::cmp::Ordering::Greater,
                _ => std::cmp::Ordering::Less,
            })
            .unwrap_or_else(|i| i);
        &self.entries[lo..hi]
    }

    /// Number of entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// `true` if empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Composite index over a replay artifact.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReplayIndex {
    /// Content hash of the source artifact at build time. Used to
    /// detect stale indices.
    pub source_hash: ContentHash,
    /// Span index.
    pub spans: SpanIndex,
    /// Kind index.
    pub kinds: KindIndex,
    /// Time index.
    pub time: TimeIndex,
    /// Event-ID → index. Used for O(1) lookups by ID.
    pub by_event_id: AHashMap<EventId, u32>,
    /// Total event count.
    pub event_count: u32,
}

impl ReplayIndex {
    /// Build all indices over an artifact.
    pub fn build(artifact: &ReplayArtifact) -> Self {
        let events = &artifact.events;
        let mut by_event_id =
            AHashMap::with_capacity_and_hasher(events.len(), ahash::RandomState::new());
        for (i, evt) in events.iter().enumerate() {
            by_event_id.insert(evt.event_id, i as u32);
        }
        Self {
            source_hash: artifact.header.content_hash,
            spans: SpanIndex::build(events),
            kinds: KindIndex::build(events),
            time: TimeIndex::build(events),
            by_event_id,
            event_count: events.len() as u32,
        }
    }

    /// Returns `true` if this index was built from the given artifact.
    pub fn matches(&self, artifact: &ReplayArtifact) -> bool {
        self.source_hash == artifact.header.content_hash
            && self.event_count == artifact.events.len() as u32
    }

    /// Look up event index by event ID.
    pub fn find_by_id(&self, id: &EventId) -> Option<u32> {
        self.by_event_id.get(id).copied()
    }

    /// Look up events by kind.
    pub fn find_by_kind(&self, kind: EventKind) -> &[u32] {
        self.kinds.events_of_kind(kind)
    }

    /// Look up events in a span.
    pub fn find_by_span(&self, span_id: &SpanId) -> &[u32] {
        self.spans.events_in(span_id)
    }

    /// Range query.
    pub fn find_in_range(&self, start_ns: u64, end_ns: u64) -> &[(u64, u32)] {
        self.time.range(start_ns, end_ns)
    }

    /// Quick fingerprint of the index contents — used by tests that
    /// want to assert "the index changed" without caring about how.
    pub fn fingerprint(&self) -> u64 {
        let mut h = twox_hash::XxHash64::with_seed(0);
        h.write_u32(self.event_count);
        h.write(self.source_hash.as_bytes());
        h.write_usize(self.spans.by_span.len());
        h.write_usize(self.kinds.by_kind.len());
        h.write_usize(self.time.entries.len());
        h.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reflara_core::{Id, RunId};
    use reflara_events::builder::{EventBuilder, EventContext};

    fn sample_artifact(n_spans: usize, events_per_span: usize) -> ReplayArtifact {
        let trace_id = RunId::random();
        let mut events = Vec::new();
        for i in 0..n_spans {
            let span = Id::random();
            let parent = if i == 0 {
                SpanId::zero()
            } else {
                // make each span a child of span 0 — wide tree
                events
                    .first()
                    .map(|e: &TraceEvent| e.span_id)
                    .unwrap_or(SpanId::zero())
            };
            let ctx = EventContext::new(trace_id, span).with_parent(parent);
            let b = EventBuilder::new(&ctx);
            events.push(b.agent_start("agent", None));
            for _ in 0..events_per_span - 1 {
                events.push(b.llm_chunk("chunk"));
            }
        }
        ReplayArtifact::from_events(trace_id, "test", events, serde_json::Value::Null)
    }

    #[test]
    fn span_index_groups_events() {
        let a = sample_artifact(3, 4);
        let idx = SpanIndex::build(&a.events);
        assert_eq!(idx.by_span.len(), 3);
        for indices in idx.by_span.values() {
            assert_eq!(indices.len(), 4);
        }
    }

    #[test]
    fn kind_index_counts_correctly() {
        let a = sample_artifact(2, 3);
        let idx = KindIndex::build(&a.events);
        assert_eq!(idx.count(EventKind::AgentStart), 2);
        assert_eq!(idx.count(EventKind::LlmChunk), 4);
    }

    #[test]
    fn time_index_supports_range_queries() {
        let a = sample_artifact(2, 5);
        let idx = TimeIndex::build(&a.events);
        let all = idx.range(0, u64::MAX);
        assert_eq!(all.len(), 10);
        // Range of zero width returns nothing.
        let nothing = idx.range(0, 0);
        assert_eq!(nothing.len(), 0);
    }

    #[test]
    fn replay_index_round_trips() {
        let a = sample_artifact(2, 3);
        let idx = ReplayIndex::build(&a);
        assert_eq!(idx.event_count, 6);
        assert!(idx.matches(&a));
        // Look up the first event by ID.
        let target_id = a.events[2].event_id;
        let pos = idx.find_by_id(&target_id);
        assert_eq!(pos, Some(2));
    }

    #[test]
    fn fingerprint_changes_when_events_change() {
        let a = sample_artifact(1, 4);
        let b = sample_artifact(2, 4);
        let fa = ReplayIndex::build(&a).fingerprint();
        let fb = ReplayIndex::build(&b).fingerprint();
        assert_ne!(fa, fb);
    }
}
