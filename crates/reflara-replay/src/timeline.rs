//! Span and event timeline traversal.
//!
//! The [`Timeline`] builds a span tree from a `TraceEvent` vector and
//! exposes ancestor/descendant queries plus event iteration in
//! several orders. It's intentionally lightweight — no graph
//! algorithms beyond DFS/BFS — because the heavier "critical path /
//! hotpath" analysis stays in the private product.

use std::collections::HashMap;

use indexmap::IndexMap;

use reflara_core::SpanId;
use reflara_events::TraceEvent;

/// Order in which a [`Timeline`] traverses its event stream.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum TraversalOrder {
    /// Strict HLC ordering, oldest first.
    Chronological,
    /// Span-grouped: all events of a span emitted contiguously, in
    /// span-creation order (DFS pre-order over the span tree).
    SpanGrouped,
}

/// One node in the span tree.
#[derive(Clone, Debug)]
pub struct TimelineNode {
    /// Span identifier.
    pub span_id: SpanId,
    /// Parent span (zero for roots).
    pub parent: SpanId,
    /// Child span IDs.
    pub children: Vec<SpanId>,
    /// First-event timestamp.
    pub started_at_ns: u64,
    /// Last-event timestamp.
    pub ended_at_ns: u64,
    /// Indices into the timeline's event vector that belong to this
    /// span, in chronological order.
    pub event_indices: Vec<usize>,
}

impl TimelineNode {
    /// Span duration. Returns 0 if the span has only one event.
    pub fn duration_ns(&self) -> u64 {
        self.ended_at_ns.saturating_sub(self.started_at_ns)
    }
}

/// Span tree + event vector.
///
/// Construction is O(N log N) on event count: one sort plus one pass.
/// The resulting structure supports O(1) ancestor/descendant lookups
/// via cached parent pointers and breadth-first or depth-first
/// traversal in O(spans) time.
#[derive(Clone, Debug)]
pub struct Timeline {
    /// Events in chronological order.
    events: Vec<TraceEvent>,
    /// Span tree, indexed by SpanId.
    nodes: IndexMap<SpanId, TimelineNode>,
    /// Root span IDs (parent is zero).
    roots: Vec<SpanId>,
}

impl Timeline {
    /// Build a timeline from a vector of events. Sorts events in place.
    pub fn from_events(mut events: Vec<TraceEvent>) -> Self {
        events.sort_by(|a, b| {
            a.timestamp_ns
                .cmp(&b.timestamp_ns)
                .then_with(|| a.event_id.cmp(&b.event_id))
        });

        // First pass: build span metadata.
        let mut nodes: IndexMap<SpanId, TimelineNode> = IndexMap::new();
        for (idx, event) in events.iter().enumerate() {
            let entry = nodes.entry(event.span_id).or_insert(TimelineNode {
                span_id: event.span_id,
                parent: event.parent_span_id,
                children: Vec::new(),
                started_at_ns: event.timestamp_ns,
                ended_at_ns: event.timestamp_ns,
                event_indices: Vec::new(),
            });
            entry.event_indices.push(idx);
            entry.started_at_ns = entry.started_at_ns.min(event.timestamp_ns);
            entry.ended_at_ns = entry.ended_at_ns.max(event.timestamp_ns);
            // Take the earliest parent seen — root events should be
            // first in HLC order but a defensive minimum guards against
            // out-of-order ingestion.
            if !event.parent_span_id.is_zero() {
                entry.parent = event.parent_span_id;
            }
        }

        // Second pass: wire up children. Iterate by collecting the
        // parent IDs first so we don't double-borrow `nodes`.
        let parent_links: Vec<(SpanId, SpanId)> = nodes
            .values()
            .filter(|n| !n.parent.is_zero())
            .map(|n| (n.parent, n.span_id))
            .collect();
        for (parent, child) in parent_links {
            if let Some(p) = nodes.get_mut(&parent) {
                p.children.push(child);
            }
        }

        let roots: Vec<SpanId> = nodes
            .values()
            .filter(|n| n.parent.is_zero() || !nodes.contains_key(&n.parent))
            .map(|n| n.span_id)
            .collect();

        Self {
            events,
            nodes,
            roots,
        }
    }

    /// Number of events.
    pub fn event_count(&self) -> usize {
        self.events.len()
    }

    /// Number of distinct spans.
    pub fn span_count(&self) -> usize {
        self.nodes.len()
    }

    /// All root spans.
    pub fn roots(&self) -> &[SpanId] {
        &self.roots
    }

    /// Look up a span by ID.
    pub fn span(&self, span_id: &SpanId) -> Option<&TimelineNode> {
        self.nodes.get(span_id)
    }

    /// All events in chronological order.
    pub fn events(&self) -> &[TraceEvent] {
        &self.events
    }

    /// Iterate events in the requested order.
    pub fn iter_events(&self, order: TraversalOrder) -> Box<dyn Iterator<Item = &TraceEvent> + '_> {
        match order {
            TraversalOrder::Chronological => Box::new(self.events.iter()),
            TraversalOrder::SpanGrouped => {
                let mut ordered_indices = Vec::with_capacity(self.events.len());
                let mut stack: Vec<SpanId> = self.roots.iter().rev().copied().collect();
                while let Some(span_id) = stack.pop() {
                    if let Some(node) = self.nodes.get(&span_id) {
                        ordered_indices.extend(node.event_indices.iter().copied());
                        for child in node.children.iter().rev() {
                            stack.push(*child);
                        }
                    }
                }
                Box::new(ordered_indices.into_iter().map(move |i| &self.events[i]))
            }
        }
    }

    /// Walk ancestors from `span_id` up to (but not including) the
    /// root. Yields nothing if the span doesn't exist.
    pub fn ancestors(&self, span_id: SpanId) -> Vec<SpanId> {
        let mut out = Vec::new();
        let mut current = span_id;
        while let Some(node) = self.nodes.get(&current) {
            if node.parent.is_zero() {
                break;
            }
            out.push(node.parent);
            current = node.parent;
        }
        out
    }

    /// Depth-first iterator over descendants. Excludes `span_id`
    /// itself.
    pub fn descendants(&self, span_id: SpanId) -> Vec<SpanId> {
        let mut out = Vec::new();
        let mut stack = vec![span_id];
        let mut first = true;
        while let Some(current) = stack.pop() {
            if !first {
                out.push(current);
            }
            first = false;
            if let Some(node) = self.nodes.get(&current) {
                stack.extend(node.children.iter().rev());
            }
        }
        out
    }

    /// Aggregate latency by event kind. Useful for the CLI `stats`
    /// command.
    pub fn latency_by_kind(&self) -> HashMap<reflara_events::EventKind, LatencyStats> {
        let mut by_kind: HashMap<reflara_events::EventKind, Vec<u64>> = HashMap::new();
        for event in &self.events {
            if let Some(d) = event.duration_ns {
                by_kind.entry(event.kind()).or_default().push(d);
            }
        }
        by_kind
            .into_iter()
            .map(|(k, mut v)| {
                v.sort_unstable();
                let count = v.len();
                let sum: u64 = v.iter().sum();
                let mean = if count == 0 { 0 } else { sum / count as u64 };
                let p50 = percentile(&v, 50);
                let p95 = percentile(&v, 95);
                let p99 = percentile(&v, 99);
                let max = *v.last().unwrap_or(&0);
                (
                    k,
                    LatencyStats {
                        count: count as u64,
                        mean_ns: mean,
                        p50_ns: p50,
                        p95_ns: p95,
                        p99_ns: p99,
                        max_ns: max,
                    },
                )
            })
            .collect()
    }
}

/// Per-kind latency aggregate. Returned by [`Timeline::latency_by_kind`].
#[derive(Clone, Debug)]
pub struct LatencyStats {
    /// Number of samples.
    pub count: u64,
    /// Arithmetic mean.
    pub mean_ns: u64,
    /// p50.
    pub p50_ns: u64,
    /// p95.
    pub p95_ns: u64,
    /// p99.
    pub p99_ns: u64,
    /// Max.
    pub max_ns: u64,
}

fn percentile(sorted: &[u64], pct: u8) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let pct = pct.min(100) as f64 / 100.0;
    let idx = ((sorted.len() as f64 - 1.0) * pct).round() as usize;
    sorted[idx]
}

#[cfg(test)]
mod tests {
    use super::*;
    use reflara_core::{Id, RunId};
    use reflara_events::builder::{EventBuilder, EventContext};

    #[test]
    fn empty_timeline() {
        let t = Timeline::from_events(Vec::new());
        assert_eq!(t.event_count(), 0);
        assert_eq!(t.span_count(), 0);
    }

    #[test]
    fn span_tree_is_built() {
        let trace_id = RunId::random();
        let root_span = Id::random();
        let child_span = Id::random();

        let root_ctx = EventContext::new(trace_id, root_span);
        let child_ctx = EventContext::new(trace_id, child_span).with_parent(root_span);

        let mut events = Vec::new();
        events.push(EventBuilder::new(&root_ctx).agent_start("root", None));
        events.push(EventBuilder::new(&child_ctx).agent_start("child", None));
        events.push(EventBuilder::new(&child_ctx).agent_end(reflara_events::RunStatus::Success, None));
        events.push(EventBuilder::new(&root_ctx).agent_end(reflara_events::RunStatus::Success, None));

        let timeline = Timeline::from_events(events);
        assert_eq!(timeline.span_count(), 2);
        assert_eq!(timeline.roots(), &[root_span]);
        let root = timeline.span(&root_span).unwrap();
        assert_eq!(root.children, vec![child_span]);
        assert_eq!(timeline.ancestors(child_span), vec![root_span]);
        assert_eq!(timeline.descendants(root_span), vec![child_span]);
    }

    #[test]
    fn chronological_order_is_stable() {
        let trace_id = RunId::random();
        let ctx = EventContext::new(trace_id, Id::random());
        let b = EventBuilder::new(&ctx);
        let mut events = Vec::new();
        for i in 0..10 {
            let mut e = b.agent_start("a", None);
            e.timestamp_ns = (10 - i) as u64;
            events.push(e);
        }
        let t = Timeline::from_events(events);
        let order: Vec<u64> = t
            .iter_events(TraversalOrder::Chronological)
            .map(|e| e.timestamp_ns)
            .collect();
        assert_eq!(order, vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    }

    #[test]
    fn latency_by_kind_computes_percentiles() {
        let trace_id = RunId::random();
        let ctx = EventContext::new(trace_id, Id::random());
        let b = EventBuilder::new(&ctx);
        let mut events = Vec::new();
        for d in [10_000u64, 20_000, 30_000, 40_000, 50_000] {
            let mut e = b.tool_end(
                "search",
                reflara_events::ToolStatus::Success,
                None,
                0,
            );
            e.duration_ns = Some(d);
            events.push(e);
        }
        let t = Timeline::from_events(events);
        let stats = t.latency_by_kind();
        let tool_end = stats.get(&reflara_events::EventKind::ToolEnd).unwrap();
        assert_eq!(tool_end.count, 5);
        assert_eq!(tool_end.max_ns, 50_000);
        assert_eq!(tool_end.p50_ns, 30_000);
    }
}
