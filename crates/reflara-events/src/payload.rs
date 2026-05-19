//! Per-variant payload structs.
//!
//! Every payload is a plain struct with `Serialize + Deserialize`.
//! Unknown fields are tolerated on input (forwards compatibility) but
//! ignored on output — extension data is supposed to live on the
//! enclosing [`TraceEvent::metadata`] map.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;

use crate::kinds::{FinishReason, ProviderKind, RunStatus, ToolStatus};

/// `JsonValue` is `serde_json::Value` with a stable re-export so the
/// rest of the workspace doesn't need to depend on `serde_json` itself
/// to interact with arbitrary payloads.
pub type JsonValue = serde_json::Value;

/// Free-form metadata key/value map preserved in insertion order.
pub type Metadata = IndexMap<String, JsonValue>;

/// Tagged sum of every event variant's payload. Matches the
/// canonical TS schema 1:1. Each variant is `#[serde(rename = "...")]`
/// on the discriminator field of [`crate::TraceEvent`].
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum EventPayload {
    /// An agent began executing.
    #[serde(rename = "agent.start")]
    AgentStart(AgentStart),
    /// An agent finished executing.
    #[serde(rename = "agent.end")]
    AgentEnd(AgentEnd),
    /// A model invocation began.
    #[serde(rename = "llm.start")]
    LlmStart(LlmStart),
    /// A streaming chunk arrived.
    #[serde(rename = "llm.chunk")]
    LlmChunk(LlmChunk),
    /// A model invocation finished.
    #[serde(rename = "llm.end")]
    LlmEnd(LlmEnd),
    /// A tool invocation began.
    #[serde(rename = "tool.start")]
    ToolStart(ToolStart),
    /// A tool invocation finished.
    #[serde(rename = "tool.end")]
    ToolEnd(ToolEnd),
    /// A working-memory read.
    #[serde(rename = "memory.read")]
    MemoryRead(MemoryRead),
    /// A working-memory write.
    #[serde(rename = "memory.write")]
    MemoryWrite(MemoryWrite),
    /// A retrieval query began.
    #[serde(rename = "retrieval.start")]
    RetrievalStart(RetrievalStart),
    /// A retrieval query finished.
    #[serde(rename = "retrieval.end")]
    RetrievalEnd(RetrievalEnd),
    /// Orchestration switched providers.
    #[serde(rename = "provider.switch")]
    ProviderSwitch(ProviderSwitch),
    /// A step was retried.
    #[serde(rename = "retry")]
    Retry(Retry),
    /// An orchestration decision was made.
    #[serde(rename = "orchestration.decision")]
    OrchestrationDecision(OrchestrationDecision),
    /// Cache hit.
    #[serde(rename = "cache.hit")]
    CacheHit(CacheHit),
    /// Cache miss.
    #[serde(rename = "cache.miss")]
    CacheMiss(CacheMiss),
    /// Error event.
    #[serde(rename = "error")]
    Error(ErrorEvent),
    /// Cancellation.
    #[serde(rename = "cancellation")]
    Cancellation(Cancellation),
    /// User-defined annotation.
    #[serde(rename = "user.annotation")]
    UserAnnotation(UserAnnotation),
}

impl EventPayload {
    /// Wire-format discriminator string.
    pub fn kind(&self) -> crate::kinds::EventKind {
        use crate::kinds::EventKind::*;
        match self {
            Self::AgentStart(_) => AgentStart,
            Self::AgentEnd(_) => AgentEnd,
            Self::LlmStart(_) => LlmStart,
            Self::LlmChunk(_) => LlmChunk,
            Self::LlmEnd(_) => LlmEnd,
            Self::ToolStart(_) => ToolStart,
            Self::ToolEnd(_) => ToolEnd,
            Self::MemoryRead(_) => MemoryRead,
            Self::MemoryWrite(_) => MemoryWrite,
            Self::RetrievalStart(_) => RetrievalStart,
            Self::RetrievalEnd(_) => RetrievalEnd,
            Self::ProviderSwitch(_) => ProviderSwitch,
            Self::Retry(_) => Retry,
            Self::OrchestrationDecision(_) => OrchestrationDecision,
            Self::CacheHit(_) => CacheHit,
            Self::CacheMiss(_) => CacheMiss,
            Self::Error(_) => Error,
            Self::Cancellation(_) => Cancellation,
            Self::UserAnnotation(_) => UserAnnotation,
        }
    }
}

// ─── Variant payloads ────────────────────────────────────────────────

/// Payload for [`EventPayload::AgentStart`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AgentStart {
    /// Human-readable agent name.
    pub agent_name: String,
    /// Input arguments to the agent.
    #[serde(default, skip_serializing_if = "Metadata::is_empty")]
    pub input: Metadata,
}

/// Payload for [`EventPayload::AgentEnd`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AgentEnd {
    /// Output of the agent.
    #[serde(default, skip_serializing_if = "Metadata::is_empty")]
    pub output: Metadata,
    /// Outcome.
    pub status: RunStatus,
    /// Error message if the run failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Payload for [`EventPayload::LlmStart`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LlmStart {
    /// Model provider.
    pub provider: ProviderKind,
    /// Model name.
    pub model: String,
}

impl Default for ProviderKind {
    fn default() -> Self {
        ProviderKind::Other(String::new())
    }
}

/// Payload for [`EventPayload::LlmChunk`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LlmChunk {
    /// Chunk text.
    pub chunk: String,
    /// Optional finish reason if this is the terminal chunk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish_reason: Option<FinishReason>,
}

/// Payload for [`EventPayload::LlmEnd`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LlmEnd {
    /// Model provider.
    pub provider: ProviderKind,
    /// Model name.
    pub model: String,
    /// Truncated prompt (≤ 4 KiB by default).
    #[serde(default)]
    pub prompt: String,
    /// Truncated response (≤ 4 KiB by default).
    #[serde(default)]
    pub response: String,
    /// Prompt tokens consumed.
    pub prompt_tokens: u32,
    /// Completion tokens produced.
    pub completion_tokens: u32,
    /// Total cost in USD.
    #[serde(default)]
    pub cost_usd: f64,
    /// End-to-end latency in milliseconds.
    #[serde(default)]
    pub latency_ms: u64,
    /// Finish reason.
    pub finish_reason: FinishReason,
    /// Whether the response was served from cache.
    #[serde(default)]
    pub cached: bool,
}

/// Payload for [`EventPayload::ToolStart`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolStart {
    /// Tool name.
    pub tool_name: String,
    /// Input arguments.
    #[serde(default, skip_serializing_if = "Metadata::is_empty")]
    pub input: Metadata,
}

/// Payload for [`EventPayload::ToolEnd`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolEnd {
    /// Tool name.
    pub tool_name: String,
    /// Output value.
    #[serde(default, skip_serializing_if = "Metadata::is_empty")]
    pub output: Metadata,
    /// Outcome.
    pub status: ToolStatus,
    /// Error message if the tool failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Latency in milliseconds.
    #[serde(default)]
    pub latency_ms: u64,
}

impl Default for ToolStatus {
    fn default() -> Self {
        ToolStatus::Success
    }
}

impl Default for FinishReason {
    fn default() -> Self {
        FinishReason::Stop
    }
}

/// Payload for [`EventPayload::MemoryRead`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MemoryRead {
    /// Memory key.
    pub key: String,
    /// Size of the value in bytes.
    pub size_bytes: u64,
    /// Truncated preview of the value.
    pub preview: String,
}

/// Payload for [`EventPayload::MemoryWrite`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MemoryWrite {
    /// Memory key.
    pub key: String,
    /// Size of this write in bytes.
    pub size_bytes: u64,
    /// Running total memory usage after this write.
    pub size_bytes_total: u64,
    /// Truncated preview of the value.
    pub preview: String,
}

/// Payload for [`EventPayload::RetrievalStart`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RetrievalStart {
    /// Query string.
    pub query: String,
}

/// One retrieved chunk.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RetrievalChunk {
    /// Similarity score.
    pub score: f32,
    /// Chunk text.
    pub text: String,
    /// Per-chunk metadata.
    #[serde(default, skip_serializing_if = "Metadata::is_empty")]
    pub metadata: Metadata,
}

/// Payload for [`EventPayload::RetrievalEnd`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RetrievalEnd {
    /// Query string.
    pub query: String,
    /// Number of chunks returned.
    pub chunks_count: u32,
    /// Latency in milliseconds.
    pub latency_ms: u64,
    /// Retrieved chunks. `SmallVec` keeps the common (≤4 chunks) case
    /// inline without heap allocation.
    #[serde(default)]
    pub chunks: SmallVec<[RetrievalChunk; 4]>,
}

/// Payload for [`EventPayload::ProviderSwitch`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ProviderSwitch {
    /// Old provider.
    pub from_provider: ProviderKind,
    /// New provider.
    pub to_provider: ProviderKind,
    /// Reason for the switch.
    pub reason: SwitchReason,
    /// Optional free-form context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
}

/// Reason an orchestrator switched providers.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwitchReason {
    /// Upstream circuit breaker fired.
    CircuitBreaker,
    /// Rate-limit response from the provider.
    RateLimit,
    /// Request timed out.
    Timeout,
    /// Manual override.
    #[default]
    Manual,
    /// Cost-based routing decision.
    CostOptimization,
}

/// Payload for [`EventPayload::Retry`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Retry {
    /// Attempt number (1-based).
    pub attempt: u32,
    /// Maximum attempts allowed.
    pub max_attempts: u32,
    /// Backoff between attempts (ms).
    pub backoff_ms: u32,
    /// Reason for retry.
    pub reason: String,
    /// Optional context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
}

/// Payload for [`EventPayload::OrchestrationDecision`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct OrchestrationDecision {
    /// Decision identifier (short tag).
    pub decision: String,
    /// Decision context.
    #[serde(default)]
    pub context: Metadata,
}

/// Payload for [`EventPayload::CacheHit`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CacheHit {
    /// Cache lookup key.
    pub cache_key: String,
    /// Cache hit latency in ms.
    pub latency_ms: u64,
}

/// Payload for [`EventPayload::CacheMiss`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CacheMiss {
    /// Cache lookup key.
    pub cache_key: String,
}

/// Payload for [`EventPayload::Error`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ErrorEvent {
    /// Error class (typically the exception class name).
    pub error_type: String,
    /// Error message (truncated to 2 KiB).
    pub message: String,
    /// Optional stack trace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack_trace: Option<String>,
    /// Free-form context.
    #[serde(default, skip_serializing_if = "Metadata::is_empty")]
    pub context: Metadata,
}

/// Payload for [`EventPayload::Cancellation`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Cancellation {
    /// Optional reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Payload for [`EventPayload::UserAnnotation`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct UserAnnotation {
    /// Annotation key.
    pub key: String,
    /// Annotation value.
    pub value: JsonValue,
}
