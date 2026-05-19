//! Builder API for constructing trace events.
//!
//! The builder owns the run/span IDs and an HLC, and stamps every
//! event with a fresh event ID + monotonic timestamp. Direct
//! construction of [`crate::TraceEvent`] is allowed but discouraged
//! outside of test code, since it bypasses these invariants.

use reflara_core::{Hlc, Id, RunId, SpanId, Timestamp};

use crate::kinds::{FinishReason, ProviderKind, RunStatus, ToolStatus};
use crate::payload::{
    AgentEnd, AgentStart, Cancellation, ErrorEvent, EventPayload, LlmChunk, LlmEnd, LlmStart,
    MemoryRead, MemoryWrite, Metadata, ProviderSwitch, RetrievalChunk, RetrievalEnd,
    RetrievalStart, Retry, SwitchReason, ToolEnd, ToolStart, UserAnnotation,
};
use crate::types::TraceEvent;

/// Context shared by all events on one span: trace ID, span ID,
/// optional parent. Cheap to clone — three IDs and an Option.
#[derive(Clone, Debug)]
pub struct EventContext {
    /// Run identifier.
    pub trace_id: RunId,
    /// Span identifier.
    pub span_id: SpanId,
    /// Parent span identifier (zero for root spans).
    pub parent_span_id: SpanId,
}

impl EventContext {
    /// Construct a new context for a root span.
    pub fn new(trace_id: RunId, span_id: SpanId) -> Self {
        Self {
            trace_id,
            span_id,
            parent_span_id: SpanId::zero(),
        }
    }

    /// Construct a child context. The returned context has a fresh
    /// random span ID with `parent_span_id` set to this context's
    /// span ID.
    pub fn child(&self) -> Self {
        Self {
            trace_id: self.trace_id,
            span_id: Id::random(),
            parent_span_id: self.span_id,
        }
    }

    /// Set an explicit parent.
    pub fn with_parent(mut self, parent: SpanId) -> Self {
        self.parent_span_id = parent;
        self
    }
}

/// Event builder. Stateless aside from the optional [`Hlc`] used to
/// stamp timestamps — pass one in to get strictly-monotonic ordering
/// across threads, or `None` to use raw `Timestamp::now()`.
#[derive(Debug)]
pub struct EventBuilder<'a> {
    ctx: &'a EventContext,
    clock: Option<&'a Hlc>,
}

impl<'a> EventBuilder<'a> {
    /// Construct a builder.
    pub fn new(ctx: &'a EventContext) -> Self {
        Self { ctx, clock: None }
    }

    /// Use an HLC for timestamps.
    pub fn with_clock(mut self, clock: &'a Hlc) -> Self {
        self.clock = Some(clock);
        self
    }

    fn stamp(&self, payload: EventPayload) -> TraceEvent {
        let timestamp_ns = match self.clock {
            Some(clk) => clk.tick(),
            None => Timestamp::now().nanos(),
        };
        TraceEvent {
            event_id: Id::random(),
            trace_id: self.ctx.trace_id,
            span_id: self.ctx.span_id,
            parent_span_id: self.ctx.parent_span_id,
            timestamp_ns,
            duration_ns: None,
            payload,
            metadata: Metadata::new(),
        }
    }

    fn stamp_with_duration(&self, payload: EventPayload, started_at_ns: u64) -> TraceEvent {
        let mut event = self.stamp(payload);
        event.duration_ns = Some(event.timestamp_ns.saturating_sub(started_at_ns));
        event
    }

    // ─── Variant helpers ─────────────────────────────────────────────

    /// `agent.start` event.
    pub fn agent_start(&self, name: impl Into<String>, input: Option<Metadata>) -> TraceEvent {
        self.stamp(EventPayload::AgentStart(AgentStart {
            agent_name: name.into(),
            input: input.unwrap_or_default(),
        }))
    }

    /// `agent.end` event.
    pub fn agent_end(&self, status: RunStatus, output: Option<Metadata>) -> TraceEvent {
        self.stamp(EventPayload::AgentEnd(AgentEnd {
            output: output.unwrap_or_default(),
            status,
            error: None,
        }))
    }

    /// `llm.start` event.
    pub fn llm_start(&self, provider: ProviderKind, model: impl Into<String>) -> TraceEvent {
        self.stamp(EventPayload::LlmStart(LlmStart {
            provider,
            model: model.into(),
        }))
    }

    /// `llm.chunk` event.
    pub fn llm_chunk(&self, chunk: impl Into<String>) -> TraceEvent {
        self.stamp(EventPayload::LlmChunk(LlmChunk {
            chunk: chunk.into(),
            finish_reason: None,
        }))
    }

    /// `llm.end` event. `started_at_ns` is used to compute
    /// `duration_ns` consistently.
    pub fn llm_end(
        &self,
        provider: ProviderKind,
        model: impl Into<String>,
        prompt: impl Into<String>,
        response: impl Into<String>,
        prompt_tokens: u32,
        completion_tokens: u32,
        cost_usd: f64,
        finish_reason: FinishReason,
        started_at_ns: u64,
    ) -> TraceEvent {
        let now_ns = match self.clock {
            Some(clk) => clk.tick(),
            None => Timestamp::now().nanos(),
        };
        let latency_ns = now_ns.saturating_sub(started_at_ns);
        let payload = EventPayload::LlmEnd(LlmEnd {
            provider,
            model: model.into(),
            prompt: prompt.into(),
            response: response.into(),
            prompt_tokens,
            completion_tokens,
            cost_usd,
            latency_ms: latency_ns / 1_000_000,
            finish_reason,
            cached: false,
        });
        let mut event = self.stamp(payload);
        event.timestamp_ns = now_ns;
        event.duration_ns = Some(latency_ns);
        event
    }

    /// `tool.start` event.
    pub fn tool_start(&self, name: impl Into<String>, input: Option<Metadata>) -> TraceEvent {
        self.stamp(EventPayload::ToolStart(ToolStart {
            tool_name: name.into(),
            input: input.unwrap_or_default(),
        }))
    }

    /// `tool.end` event.
    pub fn tool_end(
        &self,
        name: impl Into<String>,
        status: ToolStatus,
        output: Option<Metadata>,
        started_at_ns: u64,
    ) -> TraceEvent {
        let now_ns = match self.clock {
            Some(clk) => clk.tick(),
            None => Timestamp::now().nanos(),
        };
        let latency_ns = now_ns.saturating_sub(started_at_ns);
        let payload = EventPayload::ToolEnd(ToolEnd {
            tool_name: name.into(),
            output: output.unwrap_or_default(),
            status,
            error: None,
            latency_ms: latency_ns / 1_000_000,
        });
        let mut event = self.stamp(payload);
        event.timestamp_ns = now_ns;
        event.duration_ns = Some(latency_ns);
        event
    }

    /// `memory.read` event.
    pub fn memory_read(
        &self,
        key: impl Into<String>,
        size_bytes: u64,
        preview: impl Into<String>,
    ) -> TraceEvent {
        self.stamp(EventPayload::MemoryRead(MemoryRead {
            key: key.into(),
            size_bytes,
            preview: preview.into(),
        }))
    }

    /// `memory.write` event.
    pub fn memory_write(
        &self,
        key: impl Into<String>,
        size_bytes: u64,
        size_bytes_total: u64,
        preview: impl Into<String>,
    ) -> TraceEvent {
        self.stamp(EventPayload::MemoryWrite(MemoryWrite {
            key: key.into(),
            size_bytes,
            size_bytes_total,
            preview: preview.into(),
        }))
    }

    /// `retrieval.start` event.
    pub fn retrieval_start(&self, query: impl Into<String>) -> TraceEvent {
        self.stamp(EventPayload::RetrievalStart(RetrievalStart {
            query: query.into(),
        }))
    }

    /// `retrieval.end` event.
    pub fn retrieval_end(
        &self,
        query: impl Into<String>,
        chunks: impl IntoIterator<Item = RetrievalChunk>,
        started_at_ns: u64,
    ) -> TraceEvent {
        let chunks: smallvec::SmallVec<[RetrievalChunk; 4]> = chunks.into_iter().collect();
        let now_ns = match self.clock {
            Some(clk) => clk.tick(),
            None => Timestamp::now().nanos(),
        };
        let payload = EventPayload::RetrievalEnd(RetrievalEnd {
            query: query.into(),
            chunks_count: chunks.len() as u32,
            latency_ms: now_ns.saturating_sub(started_at_ns) / 1_000_000,
            chunks,
        });
        let mut event = self.stamp(payload);
        event.timestamp_ns = now_ns;
        event.duration_ns = Some(now_ns.saturating_sub(started_at_ns));
        event
    }

    /// `provider.switch` event.
    pub fn provider_switch(
        &self,
        from_provider: ProviderKind,
        to_provider: ProviderKind,
        reason: SwitchReason,
    ) -> TraceEvent {
        self.stamp(EventPayload::ProviderSwitch(ProviderSwitch {
            from_provider,
            to_provider,
            reason,
            context: None,
        }))
    }

    /// `retry` event.
    pub fn retry(
        &self,
        attempt: u32,
        max_attempts: u32,
        backoff_ms: u32,
        reason: impl Into<String>,
    ) -> TraceEvent {
        self.stamp(EventPayload::Retry(Retry {
            attempt,
            max_attempts,
            backoff_ms,
            reason: reason.into(),
            context: None,
        }))
    }

    /// `error` event.
    pub fn error(
        &self,
        error_type: impl Into<String>,
        message: impl Into<String>,
    ) -> TraceEvent {
        self.stamp(EventPayload::Error(ErrorEvent {
            error_type: error_type.into(),
            message: message.into(),
            stack_trace: None,
            context: Metadata::new(),
        }))
    }

    /// `cancellation` event.
    pub fn cancellation(&self, reason: Option<String>) -> TraceEvent {
        self.stamp(EventPayload::Cancellation(Cancellation { reason }))
    }

    /// `user.annotation` event.
    pub fn annotation(
        &self,
        key: impl Into<String>,
        value: impl Into<serde_json::Value>,
    ) -> TraceEvent {
        self.stamp(EventPayload::UserAnnotation(UserAnnotation {
            key: key.into(),
            value: value.into(),
        }))
    }

    /// Wrap a closure so its start/end events bookend the call.
    ///
    /// The closure receives the start timestamp it can pass to the
    /// corresponding `*_end` helper if it wants to attribute duration
    /// to itself. The two events are returned along with the closure's
    /// result.
    pub fn span<R>(
        &self,
        start_payload: EventPayload,
        end_payload: impl FnOnce(u64) -> EventPayload,
        f: impl FnOnce() -> R,
    ) -> (R, TraceEvent, TraceEvent) {
        let start_event = self.stamp(start_payload);
        let started_at_ns = start_event.timestamp_ns;
        let result = f();
        let end_event = self.stamp_with_duration(end_payload(started_at_ns), started_at_ns);
        (result, start_event, end_event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reflara_core::Id;

    #[test]
    fn child_context_links_parent() {
        let parent = EventContext::new(RunId::random(), Id::random());
        let child = parent.child();
        assert_eq!(child.trace_id, parent.trace_id);
        assert_eq!(child.parent_span_id, parent.span_id);
        assert_ne!(child.span_id, parent.span_id);
    }

    #[test]
    fn events_get_monotonic_timestamps_with_hlc() {
        let ctx = EventContext::new(RunId::random(), Id::random());
        let clock = Hlc::new();
        let builder = EventBuilder::new(&ctx).with_clock(&clock);
        let mut prev = 0u64;
        for _ in 0..1000 {
            let evt = builder.agent_start("a", None);
            assert!(evt.timestamp_ns > prev);
            prev = evt.timestamp_ns;
        }
    }

    #[test]
    fn llm_end_computes_duration() {
        let ctx = EventContext::new(RunId::random(), Id::random());
        let builder = EventBuilder::new(&ctx);
        let started_at_ns = Timestamp::now().nanos() - 10_000_000;
        let evt = builder.llm_end(
            ProviderKind::parse("openai"),
            "gpt-4",
            "prompt",
            "response",
            10,
            20,
            0.001,
            FinishReason::Stop,
            started_at_ns,
        );
        assert!(evt.duration_ns.unwrap() >= 10_000_000);
    }

    #[test]
    fn span_helper_wraps_closure() {
        let ctx = EventContext::new(RunId::random(), Id::random());
        let builder = EventBuilder::new(&ctx);
        let (result, start, end) = builder.span(
            EventPayload::AgentStart(AgentStart {
                agent_name: "a".into(),
                input: Metadata::new(),
            }),
            |_| {
                EventPayload::AgentEnd(AgentEnd {
                    output: Metadata::new(),
                    status: RunStatus::Success,
                    error: None,
                })
            },
            || 7,
        );
        assert_eq!(result, 7);
        assert_eq!(start.kind(), crate::kinds::EventKind::AgentStart);
        assert_eq!(end.kind(), crate::kinds::EventKind::AgentEnd);
        assert!(end.duration_ns.is_some());
    }
}
