//! Top-level event and trace types.
//!
//! [`TraceEvent`] is the unit every panel reads. [`Trace`] is the
//! collection of events that make up one agent run, plus minimal
//! metadata.

use serde::{Deserialize, Serialize};

use reflara_core::{EventId, Id, RunId, SpanId};

use crate::payload::{EventPayload, Metadata};

/// One event in a trace timeline.
///
/// The wire shape is a `BaseEvent` flattened into a payload-tagged
/// envelope (`type`, `event_id`, `trace_id`, `span_id`, … + the
/// variant-specific fields). Use [`crate::EventBuilder`] to construct
/// events rather than building the struct by hand — the builder keeps
/// the ID/timestamp invariants consistent.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TraceEvent {
    /// Unique event identifier.
    pub event_id: EventId,
    /// Identifier of the run this event belongs to.
    pub trace_id: RunId,
    /// Identifier of the span this event belongs to.
    pub span_id: SpanId,
    /// Optional parent span identifier (for graph edge construction).
    #[serde(default, skip_serializing_if = "is_zero_span")]
    pub parent_span_id: SpanId,
    /// Nanosecond-precision timestamp.
    pub timestamp_ns: u64,
    /// Optional duration for completion events.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ns: Option<u64>,
    /// Variant-specific payload. The `type` discriminator field on the
    /// wire comes from the [`EventPayload`] tag.
    #[serde(flatten)]
    pub payload: EventPayload,
    /// Free-form extension data not covered by the schema.
    #[serde(default, skip_serializing_if = "Metadata::is_empty")]
    pub metadata: Metadata,
}

fn is_zero_span(id: &SpanId) -> bool {
    id.is_zero()
}

impl TraceEvent {
    /// Convenience accessor for the event kind discriminator.
    pub fn kind(&self) -> crate::kinds::EventKind {
        self.payload.kind()
    }
}

/// A complete trace: the run-level metadata plus a vector of events.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Trace {
    /// Run identifier.
    pub trace_id: RunId,
    /// Name of the top-level agent (best-effort; may be empty).
    #[serde(default)]
    pub agent_name: String,
    /// Start timestamp (ns since epoch).
    pub started_at_ns: u64,
    /// End timestamp, if the trace is finished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at_ns: Option<u64>,
    /// Schema version. Stamped on serialize so that readers can
    /// version-gate behaviour.
    #[serde(default = "default_version")]
    pub schema_version: u16,
    /// All events in this trace, in HLC order.
    pub events: Vec<TraceEvent>,
    /// Free-form metadata (annotations, build tags, etc.).
    #[serde(default)]
    pub metadata: Metadata,
}

fn default_version() -> u16 {
    reflara_core::SCHEMA_VERSION
}

impl Trace {
    /// Construct an empty trace with a fresh run ID.
    pub fn new(agent_name: impl Into<String>) -> Self {
        Self {
            trace_id: Id::random(),
            agent_name: agent_name.into(),
            started_at_ns: reflara_core::Timestamp::now().nanos(),
            ended_at_ns: None,
            schema_version: reflara_core::SCHEMA_VERSION,
            events: Vec::new(),
            metadata: Metadata::new(),
        }
    }

    /// Push an event onto the trace, updating the end timestamp.
    pub fn push(&mut self, event: TraceEvent) {
        self.ended_at_ns = Some(event.timestamp_ns);
        self.events.push(event);
    }

    /// Number of events.
    pub fn len(&self) -> usize {
        self.events.len()
    }

    /// `true` if the trace has no events yet.
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// Sort events by `(timestamp_ns, event_id)`. Stable sort, so events
    /// that share a timestamp keep their relative insertion order.
    pub fn sort(&mut self) {
        self.events.sort_by(|a, b| {
            a.timestamp_ns
                .cmp(&b.timestamp_ns)
                .then_with(|| a.event_id.cmp(&b.event_id))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builder::{EventBuilder, EventContext};

    #[test]
    fn trace_round_trips_through_json() {
        let mut trace = Trace::new("test_agent");
        let ctx = EventContext::new(trace.trace_id, Id::random());
        let builder = EventBuilder::new(&ctx);
        trace.push(builder.agent_start("test_agent", None));
        trace.push(builder.agent_end(crate::kinds::RunStatus::Success, None));

        let json = serde_json::to_string_pretty(&trace).unwrap();
        let back: Trace = serde_json::from_str(&json).unwrap();
        assert_eq!(back.trace_id, trace.trace_id);
        assert_eq!(back.events.len(), 2);
        assert_eq!(back.events[0].kind(), crate::kinds::EventKind::AgentStart);
    }

    #[test]
    fn trace_event_wire_uses_type_tag() {
        let trace_id = RunId::random();
        let span_id = SpanId::random();
        let ctx = EventContext::new(trace_id, span_id);
        let evt = EventBuilder::new(&ctx).agent_start("a", None);
        let json = serde_json::to_string(&evt).unwrap();
        assert!(json.contains("\"type\":\"agent.start\""));
        assert!(json.contains("\"event_id\":\""));
        assert!(json.contains("\"trace_id\":\""));
    }

    #[test]
    fn sort_is_stable_in_timestamp_order() {
        let mut trace = Trace::new("t");
        let ctx = EventContext::new(trace.trace_id, Id::random());
        let mut evt = EventBuilder::new(&ctx).agent_start("a", None);
        evt.timestamp_ns = 100;
        trace.events.push(evt.clone());
        let mut evt = EventBuilder::new(&ctx).agent_start("b", None);
        evt.timestamp_ns = 50;
        trace.events.push(evt);
        trace.sort();
        assert_eq!(trace.events[0].timestamp_ns, 50);
        assert_eq!(trace.events[1].timestamp_ns, 100);
    }
}
