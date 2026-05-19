//! Enumerations used inside event payloads.
//!
//! Every enum here is `#[serde(rename_all = "snake_case")]` (with
//! dotted variants where appropriate) so the on-wire representation
//! matches the canonical TypeScript schema verbatim.

use serde::{Deserialize, Serialize};

/// Discriminator for [`crate::TraceEvent`]. Stored as a string on the
/// wire (`"agent.start"`, `"llm.end"`, etc.) but is a cheap `Copy` enum
/// in memory.
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Serialize, Deserialize)]
pub enum EventKind {
    /// An agent began executing.
    #[serde(rename = "agent.start")]
    AgentStart,
    /// An agent finished executing.
    #[serde(rename = "agent.end")]
    AgentEnd,
    /// A model invocation began.
    #[serde(rename = "llm.start")]
    LlmStart,
    /// A streaming chunk arrived from a model.
    #[serde(rename = "llm.chunk")]
    LlmChunk,
    /// A model invocation finished.
    #[serde(rename = "llm.end")]
    LlmEnd,
    /// A tool invocation began.
    #[serde(rename = "tool.start")]
    ToolStart,
    /// A tool invocation finished.
    #[serde(rename = "tool.end")]
    ToolEnd,
    /// The agent read from working memory.
    #[serde(rename = "memory.read")]
    MemoryRead,
    /// The agent wrote to working memory.
    #[serde(rename = "memory.write")]
    MemoryWrite,
    /// A retrieval query began.
    #[serde(rename = "retrieval.start")]
    RetrievalStart,
    /// A retrieval query finished.
    #[serde(rename = "retrieval.end")]
    RetrievalEnd,
    /// The orchestration layer switched providers.
    #[serde(rename = "provider.switch")]
    ProviderSwitch,
    /// A step was retried.
    #[serde(rename = "retry")]
    Retry,
    /// An orchestration policy was applied.
    #[serde(rename = "orchestration.decision")]
    OrchestrationDecision,
    /// A cache lookup hit.
    #[serde(rename = "cache.hit")]
    CacheHit,
    /// A cache lookup missed.
    #[serde(rename = "cache.miss")]
    CacheMiss,
    /// An error occurred.
    #[serde(rename = "error")]
    Error,
    /// The execution was cancelled.
    #[serde(rename = "cancellation")]
    Cancellation,
    /// A user-defined annotation.
    #[serde(rename = "user.annotation")]
    UserAnnotation,
}

impl EventKind {
    /// Stable string used on the wire.
    pub const fn as_wire(self) -> &'static str {
        match self {
            Self::AgentStart => "agent.start",
            Self::AgentEnd => "agent.end",
            Self::LlmStart => "llm.start",
            Self::LlmChunk => "llm.chunk",
            Self::LlmEnd => "llm.end",
            Self::ToolStart => "tool.start",
            Self::ToolEnd => "tool.end",
            Self::MemoryRead => "memory.read",
            Self::MemoryWrite => "memory.write",
            Self::RetrievalStart => "retrieval.start",
            Self::RetrievalEnd => "retrieval.end",
            Self::ProviderSwitch => "provider.switch",
            Self::Retry => "retry",
            Self::OrchestrationDecision => "orchestration.decision",
            Self::CacheHit => "cache.hit",
            Self::CacheMiss => "cache.miss",
            Self::Error => "error",
            Self::Cancellation => "cancellation",
            Self::UserAnnotation => "user.annotation",
        }
    }
}

impl std::fmt::Display for EventKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_wire())
    }
}

/// Outcome of a run or agent step.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    /// Still running (used while a trace is being collected).
    #[default]
    Running,
    /// Finished successfully.
    Success,
    /// Finished with an error.
    Failed,
    /// Cancelled by the user or by upstream cancellation.
    Cancelled,
}

/// Outcome of a tool invocation.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolStatus {
    /// Tool returned successfully.
    Success,
    /// Tool raised an exception or returned a non-success status.
    Failed,
}

/// Reason an LLM call ended. Mirrors the OpenAI/Anthropic shared
/// vocabulary plus a generic `error` variant for non-2xx responses.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FinishReason {
    /// Normal end of generation.
    Stop,
    /// Maximum-tokens / context-window cap was reached.
    Length,
    /// Tool/function call requested.
    ToolUse,
    /// Provider content filter aborted the call.
    ContentFilter,
    /// Provider error (rate limit, server, etc).
    Error,
}

/// Model provider. Open-ended — providers we don't know about are
/// represented as `Other("name")`.
#[derive(Clone, Eq, PartialEq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", untagged)]
pub enum ProviderKind {
    /// A known provider with a canonical name.
    Known(KnownProvider),
    /// Any other provider, identified by its string name.
    Other(String),
}

impl ProviderKind {
    /// Parse a provider name. Unrecognised names fall back to
    /// [`ProviderKind::Other`].
    pub fn parse(name: &str) -> Self {
        match name {
            "openai" => Self::Known(KnownProvider::Openai),
            "anthropic" => Self::Known(KnownProvider::Anthropic),
            "gemini" => Self::Known(KnownProvider::Gemini),
            "groq" => Self::Known(KnownProvider::Groq),
            "ollama" => Self::Known(KnownProvider::Ollama),
            "openrouter" => Self::Known(KnownProvider::Openrouter),
            other => Self::Other(other.to_string()),
        }
    }

    /// String view of the provider name.
    pub fn name(&self) -> &str {
        match self {
            Self::Known(k) => k.as_str(),
            Self::Other(s) => s.as_str(),
        }
    }
}

/// Canonical-name model providers.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KnownProvider {
    /// OpenAI (chat, completions, embeddings).
    Openai,
    /// Anthropic Claude.
    Anthropic,
    /// Google Gemini.
    Gemini,
    /// Groq.
    Groq,
    /// Local Ollama runtime.
    Ollama,
    /// OpenRouter aggregator.
    Openrouter,
}

impl KnownProvider {
    /// String form.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Openai => "openai",
            Self::Anthropic => "anthropic",
            Self::Gemini => "gemini",
            Self::Groq => "groq",
            Self::Ollama => "ollama",
            Self::Openrouter => "openrouter",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_kind_wire_strings_are_canonical() {
        let json = serde_json::to_string(&EventKind::AgentStart).unwrap();
        assert_eq!(json, "\"agent.start\"");
        let json = serde_json::to_string(&EventKind::LlmChunk).unwrap();
        assert_eq!(json, "\"llm.chunk\"");
    }

    #[test]
    fn event_kind_round_trips() {
        for k in [
            EventKind::AgentStart,
            EventKind::AgentEnd,
            EventKind::LlmStart,
            EventKind::LlmChunk,
            EventKind::LlmEnd,
            EventKind::ToolStart,
            EventKind::ToolEnd,
            EventKind::Error,
        ] {
            let s = serde_json::to_string(&k).unwrap();
            let back: EventKind = serde_json::from_str(&s).unwrap();
            assert_eq!(k, back);
            assert_eq!(k.as_wire(), s.trim_matches('"'));
        }
    }

    #[test]
    fn provider_parse_recognises_known() {
        assert!(matches!(
            ProviderKind::parse("openai"),
            ProviderKind::Known(KnownProvider::Openai)
        ));
        match ProviderKind::parse("bedrock") {
            ProviderKind::Other(s) => assert_eq!(s, "bedrock"),
            _ => panic!(),
        }
    }

    #[test]
    fn provider_round_trips_through_json() {
        let p = ProviderKind::parse("anthropic");
        let s = serde_json::to_string(&p).unwrap();
        let back: ProviderKind = serde_json::from_str(&s).unwrap();
        assert_eq!(p, back);

        let p = ProviderKind::parse("custom-thing");
        let s = serde_json::to_string(&p).unwrap();
        let back: ProviderKind = serde_json::from_str(&s).unwrap();
        assert_eq!(p, back);
    }
}
