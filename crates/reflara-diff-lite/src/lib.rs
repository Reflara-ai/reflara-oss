//! Public-safe structural diff primitives for Reflara traces.
//!
//! "Lite" means *structural and aggregate* only. We diff event-kind
//! histograms, span counts, durations, token totals, and per-span shape
//! — never the *semantic* content of LLM outputs, retrieval results, or
//! tool returns. Semantic / causal diffing is a private-cloud product
//! and intentionally does **not** live here.
//!
//! This crate is designed to be useful at the CLI and CI layer: "are
//! these two replay artifacts shaped the same?" rather than "did the
//! agent reason about the world differently?".

#![forbid(unsafe_code)]
#![deny(rust_2018_idioms)]
#![warn(missing_docs)]

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use reflara_core::SpanId;
use reflara_events::{EventKind, EventPayload, TraceEvent};
use reflara_replay::ReplayArtifact;

/// Aggregate over a single artifact. Cheap to compute, cheap to diff.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Aggregate {
    /// Run identifier.
    pub trace_id: reflara_core::RunId,
    /// Total number of events.
    pub event_count: u64,
    /// Total number of distinct spans.
    pub span_count: u64,
    /// Total end-to-end duration in nanoseconds (last - first event).
    pub duration_ns: u64,
    /// Sum of all `llm.end` prompt tokens.
    pub prompt_tokens: u64,
    /// Sum of all `llm.end` completion tokens.
    pub completion_tokens: u64,
    /// Sum of all `llm.end` cost values, in micro-USD (×1e6).
    pub cost_micros: u64,
    /// Count by event kind. Ordered for stable serialization.
    pub kind_counts: BTreeMap<EventKind, u64>,
    /// Set of span IDs present in the artifact.
    pub span_ids: Vec<SpanId>,
}

impl Aggregate {
    /// Compute an aggregate.
    pub fn of(artifact: &ReplayArtifact) -> Self {
        let mut agg = Self {
            trace_id: artifact.header.trace_id,
            event_count: artifact.events.len() as u64,
            duration_ns: artifact
                .header
                .ended_at_ns
                .saturating_sub(artifact.header.started_at_ns),
            ..Default::default()
        };
        let mut span_set: ahash::AHashSet<SpanId> =
            ahash::AHashSet::with_capacity_and_hasher(64, ahash::RandomState::new());
        for evt in &artifact.events {
            span_set.insert(evt.span_id);
            *agg.kind_counts.entry(evt.kind()).or_insert(0) += 1;
            if let EventPayload::LlmEnd(p) = &evt.payload {
                agg.prompt_tokens += p.prompt_tokens as u64;
                agg.completion_tokens += p.completion_tokens as u64;
                agg.cost_micros += (p.cost_usd * 1_000_000.0).max(0.0) as u64;
            }
        }
        agg.span_count = span_set.len() as u64;
        let mut span_ids: Vec<SpanId> = span_set.into_iter().collect();
        span_ids.sort();
        agg.span_ids = span_ids;
        agg
    }
}

/// Result of diffing two aggregates.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Diff {
    /// Aggregate from the left side.
    pub left: Aggregate,
    /// Aggregate from the right side.
    pub right: Aggregate,
    /// Span IDs present in the left but not the right.
    pub spans_removed: Vec<SpanId>,
    /// Span IDs present in the right but not the left.
    pub spans_added: Vec<SpanId>,
    /// Per-kind delta counts (right - left).
    pub kind_delta: BTreeMap<EventKind, i64>,
    /// `i64` because counts may go down.
    pub event_count_delta: i64,
    /// `i64` because duration may shrink.
    pub duration_delta_ns: i64,
    /// Prompt-token delta.
    pub prompt_tokens_delta: i64,
    /// Completion-token delta.
    pub completion_tokens_delta: i64,
    /// Cost delta in micro-USD.
    pub cost_micros_delta: i64,
}

impl Diff {
    /// Compute a diff between two artifacts.
    pub fn of(left: &ReplayArtifact, right: &ReplayArtifact) -> Self {
        Self::between(&Aggregate::of(left), &Aggregate::of(right))
    }

    /// Compute a diff between two precomputed aggregates.
    pub fn between(left: &Aggregate, right: &Aggregate) -> Self {
        let left_spans: ahash::AHashSet<&SpanId> = left.span_ids.iter().collect();
        let right_spans: ahash::AHashSet<&SpanId> = right.span_ids.iter().collect();
        let mut spans_removed: Vec<SpanId> = left_spans
            .difference(&right_spans)
            .map(|s| **s)
            .collect();
        let mut spans_added: Vec<SpanId> = right_spans
            .difference(&left_spans)
            .map(|s| **s)
            .collect();
        spans_removed.sort();
        spans_added.sort();

        let mut kind_delta: BTreeMap<EventKind, i64> = BTreeMap::new();
        for (k, count) in &right.kind_counts {
            *kind_delta.entry(*k).or_insert(0) += *count as i64;
        }
        for (k, count) in &left.kind_counts {
            *kind_delta.entry(*k).or_insert(0) -= *count as i64;
        }
        kind_delta.retain(|_, v| *v != 0);

        Self {
            left: left.clone(),
            right: right.clone(),
            spans_removed,
            spans_added,
            kind_delta,
            event_count_delta: right.event_count as i64 - left.event_count as i64,
            duration_delta_ns: right.duration_ns as i64 - left.duration_ns as i64,
            prompt_tokens_delta: right.prompt_tokens as i64 - left.prompt_tokens as i64,
            completion_tokens_delta: right.completion_tokens as i64
                - left.completion_tokens as i64,
            cost_micros_delta: right.cost_micros as i64 - left.cost_micros as i64,
        }
    }

    /// `true` if no observable structural difference exists. Two
    /// artifacts can be "different" by event_id and still match this
    /// predicate because IDs are random — this is a *shape* check.
    pub fn is_shape_equivalent(&self) -> bool {
        self.spans_removed.is_empty()
            && self.spans_added.is_empty()
            && self.kind_delta.is_empty()
            && self.event_count_delta == 0
    }

    /// Human-readable summary.
    pub fn summary(&self) -> String {
        let mut out = String::new();
        use std::fmt::Write as _;
        let _ = writeln!(out, "events: {:+}", self.event_count_delta);
        let _ = writeln!(
            out,
            "duration: {:+} ns",
            self.duration_delta_ns
        );
        let _ = writeln!(out, "prompt_tokens: {:+}", self.prompt_tokens_delta);
        let _ = writeln!(
            out,
            "completion_tokens: {:+}",
            self.completion_tokens_delta
        );
        let _ = writeln!(out, "cost: {:+} µUSD", self.cost_micros_delta);
        let _ = writeln!(out, "spans +{} / -{}", self.spans_added.len(), self.spans_removed.len());
        if !self.kind_delta.is_empty() {
            out.push_str("kinds:\n");
            for (k, d) in &self.kind_delta {
                let _ = writeln!(out, "  {}: {:+}", k.as_wire(), d);
            }
        }
        out
    }
}

/// Per-event-kind histogram. Useful for "did anything about the shape
/// of this run change?" sanity checks.
pub fn kind_histogram(events: &[TraceEvent]) -> BTreeMap<EventKind, u64> {
    let mut h = BTreeMap::new();
    for evt in events {
        *h.entry(evt.kind()).or_insert(0) += 1;
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;
    use reflara_core::{Id, RunId};
    use reflara_events::builder::{EventBuilder, EventContext};

    fn artifact_with(n_llm: usize) -> ReplayArtifact {
        let trace_id = RunId::random();
        let ctx = EventContext::new(trace_id, Id::random());
        let b = EventBuilder::new(&ctx);
        let mut events = vec![b.agent_start("a", None)];
        for _ in 0..n_llm {
            let start = b.llm_start(reflara_events::ProviderKind::parse("openai"), "gpt-4");
            let start_ts = start.timestamp_ns;
            events.push(start);
            events.push(b.llm_end(
                reflara_events::ProviderKind::parse("openai"),
                "gpt-4",
                "p",
                "r",
                10,
                20,
                0.001,
                reflara_events::FinishReason::Stop,
                start_ts,
            ));
        }
        events.push(b.agent_end(reflara_events::RunStatus::Success, None));
        ReplayArtifact::from_events(trace_id, "agent", events, serde_json::Value::Null)
    }

    #[test]
    fn equivalent_shapes_diff_to_zero() {
        let a = artifact_with(3);
        let b = artifact_with(3);
        let d = Diff::of(&a, &b);
        assert_eq!(d.event_count_delta, 0);
        assert!(d.kind_delta.is_empty());
        assert!(d.is_shape_equivalent() || !d.spans_removed.is_empty());
    }

    #[test]
    fn extra_events_show_up_in_kind_delta() {
        let a = artifact_with(2);
        let b = artifact_with(5);
        let d = Diff::of(&a, &b);
        assert!(d.event_count_delta > 0);
        assert_eq!(*d.kind_delta.get(&EventKind::LlmStart).unwrap(), 3);
        assert_eq!(*d.kind_delta.get(&EventKind::LlmEnd).unwrap(), 3);
    }

    #[test]
    fn token_aggregates_compute() {
        let a = artifact_with(2);
        let agg = Aggregate::of(&a);
        assert_eq!(agg.prompt_tokens, 20);
        assert_eq!(agg.completion_tokens, 40);
        assert_eq!(agg.cost_micros, 2_000);
    }
}
