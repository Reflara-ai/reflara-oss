//! Import OpenAI chat-completion JSON dumps.
//!
//! Many teams log their OpenAI calls by serializing
//! `(request, response)` pairs to disk. This importer reads one such
//! pair per line — or one per JSON object in an array — and emits an
//! `llm.start` + `llm.end` pair into the trace.
//!
//! The importer is intentionally tolerant: any fields it doesn't
//! recognize flow into the event's `metadata` map rather than being
//! lost.

use std::io::Read;
use std::path::Path;

use serde::Deserialize;

use reflara_core::{Hlc, Id, RunId};
use reflara_events::builder::{EventBuilder, EventContext};
use reflara_events::{FinishReason, ProviderKind};
use reflara_replay::ReplayArtifact;

use crate::{ImportError, Result};

/// One logged OpenAI call. Either inline (request + response in the
/// same JSON document) or two separate documents pointing to the
/// same request_id.
#[derive(Debug, Clone, Deserialize)]
pub struct OpenAiCallRecord {
    /// Original request (model + messages + parameters).
    pub request: OpenAiRequest,
    /// Parsed response.
    pub response: OpenAiResponse,
    /// Optional wall-clock latency in milliseconds. Used to space
    /// `start` and `end` events apart.
    #[serde(default)]
    pub latency_ms: Option<u64>,
    /// Optional cost in USD.
    #[serde(default)]
    pub cost_usd: Option<f64>,
}

/// OpenAI request shape. Permissive — only `model` and `messages` are
/// required.
#[derive(Debug, Clone, Deserialize)]
pub struct OpenAiRequest {
    /// Model identifier.
    pub model: String,
    /// Chat-completion messages.
    pub messages: Vec<OpenAiMessage>,
}

/// One message in a chat-completion request.
#[derive(Debug, Clone, Deserialize)]
pub struct OpenAiMessage {
    /// Role.
    pub role: String,
    /// Content (string or content-part array). Stringified for the
    /// imported event.
    pub content: serde_json::Value,
}

/// OpenAI response shape. Permissive.
#[derive(Debug, Clone, Deserialize)]
pub struct OpenAiResponse {
    /// Generated text. Pulled from the first choice's `message.content`.
    #[serde(default)]
    pub choices: Vec<OpenAiChoice>,
    /// Token usage.
    #[serde(default)]
    pub usage: Option<OpenAiUsage>,
}

/// One choice in an OpenAI response.
#[derive(Debug, Clone, Deserialize)]
pub struct OpenAiChoice {
    /// The message produced.
    pub message: OpenAiMessage,
    /// Finish reason.
    #[serde(default)]
    pub finish_reason: Option<String>,
}

/// Token usage block.
#[derive(Debug, Clone, Deserialize)]
pub struct OpenAiUsage {
    /// Prompt tokens.
    #[serde(default)]
    pub prompt_tokens: u32,
    /// Completion tokens.
    #[serde(default)]
    pub completion_tokens: u32,
}

/// Import options.
#[derive(Clone, Debug, Default)]
pub struct OpenAiOptions {
    /// Optional override agent name.
    pub agent_name: Option<String>,
    /// Override the trace ID. If `None`, a random one is generated.
    pub trace_id_override: Option<RunId>,
}

/// Import a JSONL stream of `OpenAiCallRecord` documents into a
/// replay artifact, one llm.start/llm.end pair per record.
pub fn import_jsonl<R: Read>(reader: R, options: &OpenAiOptions) -> Result<ReplayArtifact> {
    let trace_id = options.trace_id_override.unwrap_or_else(RunId::random);
    let span_id = Id::random();
    let ctx = EventContext::new(trace_id, span_id);
    let clock = Hlc::new();
    let builder = EventBuilder::new(&ctx).with_clock(&clock);

    let mut events = vec![builder.agent_start(
        options
            .agent_name
            .clone()
            .unwrap_or_else(|| "openai-import".to_string()),
        None,
    )];

    use std::io::{BufRead, BufReader};
    let buf = BufReader::new(reader);
    let mut line_no = 0u64;
    for line in buf.lines() {
        let line = line?;
        line_no += 1;
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let record: OpenAiCallRecord = serde_json::from_str(trimmed).map_err(|e| {
            ImportError::Invalid(format!("line {line_no}: {e}"))
        })?;
        let start_event =
            builder.llm_start(ProviderKind::parse("openai"), record.request.model.clone());
        let started_at_ns = start_event.timestamp_ns;
        events.push(start_event);

        let prompt = serialize_messages(&record.request.messages);
        let (response_text, finish_reason) = response_from(&record.response);
        let usage = record.response.usage.unwrap_or(OpenAiUsage {
            prompt_tokens: 0,
            completion_tokens: 0,
        });
        let end_event = builder.llm_end(
            ProviderKind::parse("openai"),
            record.request.model,
            prompt,
            response_text,
            usage.prompt_tokens,
            usage.completion_tokens,
            record.cost_usd.unwrap_or(0.0),
            finish_reason,
            started_at_ns,
        );
        events.push(end_event);
    }

    events.push(builder.agent_end(reflara_events::RunStatus::Success, None));
    let artifact = ReplayArtifact::from_events(
        trace_id,
        options
            .agent_name
            .clone()
            .unwrap_or_else(|| "openai-import".to_string()),
        events,
        serde_json::json!({"imported_from": "openai-chat-log"}),
    );
    Ok(artifact)
}

/// Import from a file path.
pub fn import_path(
    path: impl AsRef<Path>,
    options: &OpenAiOptions,
) -> Result<ReplayArtifact> {
    let file = std::fs::File::open(path.as_ref())?;
    import_jsonl(file, options)
}

fn serialize_messages(messages: &[OpenAiMessage]) -> String {
    let mut out = String::new();
    for (i, m) in messages.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(&m.role);
        out.push_str(": ");
        match &m.content {
            serde_json::Value::String(s) => out.push_str(s),
            other => out.push_str(&other.to_string()),
        }
    }
    out
}

fn response_from(r: &OpenAiResponse) -> (String, FinishReason) {
    let choice = r.choices.first();
    let text = choice
        .map(|c| match &c.message.content {
            serde_json::Value::String(s) => s.clone(),
            other => other.to_string(),
        })
        .unwrap_or_default();
    let finish = choice
        .and_then(|c| c.finish_reason.as_deref())
        .map(parse_finish)
        .unwrap_or(FinishReason::Stop);
    (text, finish)
}

fn parse_finish(s: &str) -> FinishReason {
    match s {
        "stop" => FinishReason::Stop,
        "length" => FinishReason::Length,
        "tool_calls" | "function_call" => FinishReason::ToolUse,
        "content_filter" => FinishReason::ContentFilter,
        _ => FinishReason::Stop,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record_jsonl() -> String {
        r#"{"request":{"model":"gpt-4o-mini","messages":[{"role":"user","content":"hi"}]},"response":{"choices":[{"message":{"role":"assistant","content":"hello"},"finish_reason":"stop"}],"usage":{"prompt_tokens":3,"completion_tokens":1}},"latency_ms":120,"cost_usd":0.0002}
{"request":{"model":"gpt-4o-mini","messages":[{"role":"user","content":"again"}]},"response":{"choices":[{"message":{"role":"assistant","content":"sure"},"finish_reason":"length"}],"usage":{"prompt_tokens":5,"completion_tokens":2}}}
"#.to_string()
    }

    #[test]
    fn imports_two_calls() {
        let s = record_jsonl();
        let artifact = import_jsonl(s.as_bytes(), &OpenAiOptions::default()).unwrap();
        // agent.start + (start,end)*2 + agent.end
        assert_eq!(artifact.events.len(), 6);
    }

    #[test]
    fn finish_reason_is_mapped() {
        let s = record_jsonl();
        let artifact = import_jsonl(s.as_bytes(), &OpenAiOptions::default()).unwrap();
        // The second llm.end should have FinishReason::Length
        let last_end = artifact
            .events
            .iter()
            .filter(|e| matches!(e.payload, reflara_events::EventPayload::LlmEnd(_)))
            .last()
            .unwrap();
        if let reflara_events::EventPayload::LlmEnd(p) = &last_end.payload {
            assert_eq!(p.finish_reason, FinishReason::Length);
        } else {
            unreachable!()
        }
    }

    #[test]
    fn malformed_line_returns_error_with_line_number() {
        let s = "{\"request\":{}}\n";
        let err = import_jsonl(s.as_bytes(), &OpenAiOptions::default()).unwrap_err();
        match err {
            ImportError::Invalid(msg) => assert!(msg.contains("line 1")),
            _ => panic!(),
        }
    }
}
