//! Bounded in-memory event stream with timestamp ordering invariants.
//!
//! Production-grade collectors normally write events directly to disk
//! (see [`reflara-replay`]); this module is for tests, in-process
//! debugging, and small SDK use cases where ~MB-scale buffering is
//! enough. The buffer enforces a maximum length and a max bytes
//! ceiling: when either is hit the oldest event is dropped (FIFO).

use std::collections::VecDeque;

use crate::types::TraceEvent;

/// FIFO ring buffer with byte and length budgets.
#[derive(Debug)]
pub struct EventStream {
    events: VecDeque<TraceEvent>,
    max_events: usize,
    max_bytes: usize,
    approx_bytes: usize,
    dropped: u64,
}

impl EventStream {
    /// Construct a stream with the given budgets.
    pub fn new(max_events: usize, max_bytes: usize) -> Self {
        Self {
            events: VecDeque::with_capacity(max_events.min(4096)),
            max_events,
            max_bytes,
            approx_bytes: 0,
            dropped: 0,
        }
    }

    /// Append an event. Evicts oldest events to fit budgets.
    pub fn push(&mut self, event: TraceEvent) {
        let size = approx_event_bytes(&event);
        self.approx_bytes += size;
        self.events.push_back(event);
        self.evict_to_budget();
    }

    fn evict_to_budget(&mut self) {
        while self.events.len() > self.max_events
            || (self.max_bytes > 0 && self.approx_bytes > self.max_bytes)
        {
            if let Some(old) = self.events.pop_front() {
                self.approx_bytes = self.approx_bytes.saturating_sub(approx_event_bytes(&old));
                self.dropped += 1;
            } else {
                break;
            }
        }
    }

    /// Drain the stream, returning a vector of all events.
    pub fn drain(&mut self) -> Vec<TraceEvent> {
        self.approx_bytes = 0;
        let out: Vec<TraceEvent> = self.events.drain(..).collect();
        out
    }

    /// Current number of buffered events.
    pub fn len(&self) -> usize {
        self.events.len()
    }

    /// `true` if no events are buffered.
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// Total events dropped due to budgets (since construction).
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    /// Approximate byte footprint of buffered events.
    pub fn approx_bytes(&self) -> usize {
        self.approx_bytes
    }

    /// Iterate events in FIFO order without draining.
    pub fn iter(&self) -> impl Iterator<Item = &TraceEvent> + '_ {
        self.events.iter()
    }
}

fn approx_event_bytes(event: &TraceEvent) -> usize {
    // Cheap heuristic — we don't want to JSON-encode every push.
    // 96B fixed header (IDs, timestamps, discriminator) plus an
    // estimate of the payload. The bigger the variant, the more we
    // overestimate slightly; this is fine because we want to evict
    // conservatively when budgets are tight.
    use crate::payload::EventPayload::*;
    let payload_bytes = match &event.payload {
        AgentStart(p) => p.agent_name.len() + 32,
        AgentEnd(p) => p.error.as_ref().map(|s| s.len()).unwrap_or(0) + 32,
        LlmStart(p) => p.model.len() + 32,
        LlmChunk(p) => p.chunk.len() + 32,
        LlmEnd(p) => p.prompt.len() + p.response.len() + p.model.len() + 64,
        ToolStart(p) => p.tool_name.len() + 32,
        ToolEnd(p) => p.tool_name.len() + p.error.as_ref().map(|s| s.len()).unwrap_or(0) + 32,
        MemoryRead(p) => p.key.len() + p.preview.len() + 32,
        MemoryWrite(p) => p.key.len() + p.preview.len() + 32,
        RetrievalStart(p) => p.query.len() + 32,
        RetrievalEnd(p) => {
            p.query.len()
                + p.chunks
                    .iter()
                    .map(|c| c.text.len() + 64)
                    .sum::<usize>()
                + 64
        }
        ProviderSwitch(_) => 64,
        Retry(p) => p.reason.len() + 64,
        OrchestrationDecision(p) => p.decision.len() + 64,
        CacheHit(p) => p.cache_key.len() + 32,
        CacheMiss(p) => p.cache_key.len() + 32,
        Error(p) => p.message.len() + p.error_type.len() + 32,
        Cancellation(p) => p.reason.as_ref().map(|s| s.len()).unwrap_or(0) + 32,
        UserAnnotation(p) => p.key.len() + 64,
    };
    96 + payload_bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builder::{EventBuilder, EventContext};
    use reflara_core::{Id, RunId};

    #[test]
    fn length_budget_evicts_oldest() {
        let mut stream = EventStream::new(3, 0);
        let ctx = EventContext::new(RunId::random(), Id::random());
        let b = EventBuilder::new(&ctx);
        for i in 0..5 {
            let mut e = b.agent_start("a", None);
            e.timestamp_ns = i as u64 + 1;
            stream.push(e);
        }
        assert_eq!(stream.len(), 3);
        assert_eq!(stream.dropped(), 2);
        let kept: Vec<u64> = stream.iter().map(|e| e.timestamp_ns).collect();
        assert_eq!(kept, vec![3, 4, 5]);
    }

    #[test]
    fn bytes_budget_evicts() {
        let mut stream = EventStream::new(1000, 1024);
        let ctx = EventContext::new(RunId::random(), Id::random());
        let b = EventBuilder::new(&ctx);
        for _ in 0..50 {
            stream.push(b.agent_start("agent-with-name", None));
        }
        assert!(stream.approx_bytes() <= 1024);
        assert!(stream.dropped() > 0);
    }

    #[test]
    fn drain_empties_buffer() {
        let mut stream = EventStream::new(10, 0);
        let ctx = EventContext::new(RunId::random(), Id::random());
        let b = EventBuilder::new(&ctx);
        for _ in 0..4 {
            stream.push(b.agent_start("a", None));
        }
        let drained = stream.drain();
        assert_eq!(drained.len(), 4);
        assert!(stream.is_empty());
    }
}
