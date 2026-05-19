//! Import Anthropic Messages-API JSON dumps.
//!
//! Mirrors [`crate::openai`] but for the Anthropic message shape.

use std::io::{BufRead, BufReader, Read};
use std::path::Path;

use serde::Deserialize;

use reflara_core::{Hlc, Id, RunId};
use reflara_events::builder::{EventBuilder, EventContext};
use reflara_events::{FinishReason, ProviderKind};
use reflara_replay::ReplayArtifact;

use crate::{ImportError, Result};

/// One logged Anthropic call.
#[derive(Debug, Clone, Deserialize)]
pub struct AnthropicCallRecord {
    /// Original request.
    pub request: AnthropicRequest,
    /// Parsed response.
    pub response: AnthropicResponse,
    /// Optional wall-clock latency in milliseconds.
    #[serde(default)]
    pub latency_ms: Option<u64>,
    /// Optional cost in USD.
    #[serde(default)]
    pub cost_usd: Option<f64>,
}

/// Anthropic request shape.
#[derive(Debug, Clone, Deserialize)]
pub struct AnthropicRequest {
    /// Model identifier.
    pub model: String,
    /// Chat messages.
    pub messages: Vec<AnthropicMessage>,
    /// Optional system prompt.
    #[serde(default)]
    pub system: Option<serde_json::Value>,
}

/// Anthropic message.
#[derive(Debug, Clone, Deserialize)]
pub struct AnthropicMessage {
    /// Role.
    pub role: String,
    /// Content — string or rich content-part list.
    pub content: serde_json::Value,
}

/// Anthropic response shape.
#[derive(Debug, Clone, Deserialize)]
pub struct AnthropicResponse {
    /// Response content blocks.
    #[serde(default)]
    pub content: Vec<AnthropicContentBlock>,
    /// Stop reason (`"end_turn"`, `"max_tokens"`, `"tool_use"`, ...).
    #[serde(default)]
    pub stop_reason: Option<String>,
    /// Token usage.
    #[serde(default)]
    pub usage: Option<AnthropicUsage>,
}

/// One block of response content.
#[derive(Debug, Clone, Deserialize)]
pub struct AnthropicContentBlock {
    /// Block type (`"text"`, `"tool_use"`, ...).
    #[serde(rename = "type")]
    pub block_type: String,
    /// Text content, if any.
    #[serde(default)]
    pub text: Option<String>,
}

/// Anthropic token usage.
#[derive(Debug, Clone, Deserialize)]
pub struct AnthropicUsage {
    /// Input tokens.
    #[serde(default)]
    pub input_tokens: u32,
    /// Output tokens.
    #[serde(default)]
    pub output_tokens: u32,
}

/// Import options.
#[derive(Clone, Debug, Default)]
pub struct AnthropicOptions {
    /// Override agent name.
    pub agent_name: Option<String>,
    /// Override trace ID.
    pub trace_id_override: Option<RunId>,
}

/// Import a JSONL stream of Anthropic call records.
pub fn import_jsonl<R: Read>(
    reader: R,
    options: &AnthropicOptions,
) -> Result<ReplayArtifact> {
    let trace_id = options.trace_id_override.unwrap_or_else(RunId::random);
    let span_id = Id::random();
    let ctx = EventContext::new(trace_id, span_id);
    let clock = Hlc::new();
    let builder = EventBuilder::new(&ctx).with_clock(&clock);

    let agent_name = options
        .agent_name
        .clone()
        .unwrap_or_else(|| "anthropic-import".to_string());

    let mut events = vec![builder.agent_start(agent_name.clone(), None)];
    let buf = BufReader::new(reader);
    let mut line_no = 0u64;
    for line in buf.lines() {
        let line = line?;
        line_no += 1;
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let record: AnthropicCallRecord = serde_json::from_str(trimmed).map_err(|e| {
            ImportError::Invalid(format!("line {line_no}: {e}"))
        })?;
        let start_event = builder.llm_start(
            ProviderKind::parse("anthropic"),
            record.request.model.clone(),
        );
        let started_at_ns = start_event.timestamp_ns;
        events.push(start_event);

        let prompt = serialize_request(&record.request);
        let response_text = serialize_response(&record.response);
        let usage = record.response.usage.unwrap_or(AnthropicUsage {
            input_tokens: 0,
            output_tokens: 0,
        });
        let finish = record
            .response
            .stop_reason
            .as_deref()
            .map(parse_stop_reason)
            .unwrap_or(FinishReason::Stop);
        events.push(builder.llm_end(
            ProviderKind::parse("anthropic"),
            record.request.model,
            prompt,
            response_text,
            usage.input_tokens,
            usage.output_tokens,
            record.cost_usd.unwrap_or(0.0),
            finish,
            started_at_ns,
        ));
    }
    events.push(builder.agent_end(reflara_events::RunStatus::Success, None));
    Ok(ReplayArtifact::from_events(
        trace_id,
        agent_name,
        events,
        serde_json::json!({"imported_from": "anthropic-message-log"}),
    ))
}

/// Import from a file path.
pub fn import_path(
    path: impl AsRef<Path>,
    options: &AnthropicOptions,
) -> Result<ReplayArtifact> {
    let file = std::fs::File::open(path.as_ref())?;
    import_jsonl(file, options)
}

fn serialize_request(req: &AnthropicRequest) -> String {
    let mut out = String::new();
    if let Some(sys) = &req.system {
        out.push_str("system: ");
        match sys {
            serde_json::Value::String(s) => out.push_str(s),
            other => out.push_str(&other.to_string()),
        }
        out.push('\n');
    }
    for (i, m) in req.messages.iter().enumerate() {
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

fn serialize_response(r: &AnthropicResponse) -> String {
    let mut out = String::new();
    for block in &r.content {
        if block.block_type == "text" {
            if let Some(t) = &block.text {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(t);
            }
        }
    }
    out
}

fn parse_stop_reason(s: &str) -> FinishReason {
    match s {
        "end_turn" => FinishReason::Stop,
        "max_tokens" => FinishReason::Length,
        "tool_use" => FinishReason::ToolUse,
        "stop_sequence" => FinishReason::Stop,
        _ => FinishReason::Stop,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record_jsonl() -> String {
        r#"{"request":{"model":"claude-3-5-sonnet","messages":[{"role":"user","content":"hi"}],"system":"you are helpful"},"response":{"content":[{"type":"text","text":"hello"}],"stop_reason":"end_turn","usage":{"input_tokens":5,"output_tokens":1}}}
{"request":{"model":"claude-3-5-sonnet","messages":[{"role":"user","content":"again"}]},"response":{"content":[{"type":"text","text":"sure"}],"stop_reason":"max_tokens","usage":{"input_tokens":2,"output_tokens":1}}}
"#.to_string()
    }

    #[test]
    fn imports_two_calls() {
        let s = record_jsonl();
        let artifact = import_jsonl(s.as_bytes(), &AnthropicOptions::default()).unwrap();
        assert_eq!(artifact.events.len(), 6);
    }

    #[test]
    fn stop_reason_max_tokens_is_length() {
        let s = record_jsonl();
        let artifact = import_jsonl(s.as_bytes(), &AnthropicOptions::default()).unwrap();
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
}
