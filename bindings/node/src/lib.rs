//! Node.js bindings for the Reflara native core.
//!
//! Built with `napi-rs`. Compiled as a Node-loadable `.node` addon
//! that ships under `@reflara/native` (see `bindings/node/index.js`).
//!
//! The N-API boundary uses JSON strings for complex values, mirroring
//! the Python binding strategy. This keeps the per-call overhead low
//! and avoids manual conversion code for every event variant.

#![deny(clippy::all)]

use napi::bindgen_prelude::*;
use napi_derive::napi;

use reflara_core::{ContentHash, RunId};
use reflara_events::TraceEvent;
use reflara_replay::{
    ReplayArtifact, ReplayReader, ReplayWriter, Timeline, TraversalOrder, WriteOptions,
};

fn err<E: std::fmt::Display>(e: E) -> napi::Error {
    napi::Error::new(napi::Status::GenericFailure, format!("{e}"))
}

#[napi]
pub fn schema_version() -> u16 {
    reflara_core::SCHEMA_VERSION
}

#[napi]
pub fn new_run_id() -> String {
    RunId::random().to_hex()
}

#[napi]
pub fn new_span_id() -> String {
    reflara_core::SpanId::random().to_hex()
}

#[napi]
pub fn new_event_id() -> String {
    reflara_core::EventId::random().to_hex()
}

#[napi]
pub fn blake3_hex(data: Buffer) -> String {
    ContentHash::of(data.as_ref()).to_hex()
}

#[napi]
pub fn canonical_hash_json(json: String) -> Result<String> {
    let value: serde_json::Value = serde_json::from_str(&json).map_err(err)?;
    Ok(ContentHash::of_json(&value).map_err(err)?.to_hex())
}

#[napi]
pub fn encode_artifact(
    trace_id: String,
    agent_name: String,
    events_json: String,
    metadata_json: Option<String>,
    compress: Option<bool>,
) -> Result<Buffer> {
    let events: Vec<TraceEvent> = serde_json::from_str(&events_json).map_err(err)?;
    let metadata = match metadata_json {
        Some(s) => serde_json::from_str(&s).map_err(err)?,
        None => serde_json::Value::Null,
    };
    let trace = RunId::parse_hex(&trace_id).map_err(err)?;
    let artifact = ReplayArtifact::from_events(trace, &agent_name, events, metadata);
    let writer = ReplayWriter::with_options(WriteOptions {
        compress: compress.unwrap_or(true),
        compression_level: 3,
    });
    let bytes = writer.encode(&artifact).map_err(err)?;
    Ok(Buffer::from(bytes))
}

#[napi]
pub fn decode_artifact(data: Buffer) -> Result<String> {
    let artifact = ReplayReader::decode(data.as_ref()).map_err(err)?;
    serde_json::to_string(&serde_json::json!({
        "header": artifact.header,
        "events": artifact.events,
    }))
    .map_err(err)
}

#[napi]
pub fn validate_bytes(data: Buffer) -> Result<String> {
    let artifact = ReplayReader::decode(data.as_ref()).map_err(err)?;
    let report = reflara_validate::validate(&artifact);
    serde_json::to_string(&report).map_err(err)
}

#[napi]
pub fn diff_bytes(left: Buffer, right: Buffer) -> Result<String> {
    let la = ReplayReader::decode(left.as_ref()).map_err(err)?;
    let ra = ReplayReader::decode(right.as_ref()).map_err(err)?;
    let d = reflara_diff_lite::Diff::of(&la, &ra);
    serde_json::to_string(&d).map_err(err)
}

#[napi]
pub fn timeline_summary(data: Buffer) -> Result<String> {
    let artifact = ReplayReader::decode(data.as_ref()).map_err(err)?;
    let timeline = Timeline::from_events(artifact.events.clone());
    let stats = timeline.latency_by_kind();
    let by_kind: Vec<_> = stats
        .iter()
        .map(|(k, v)| {
            serde_json::json!({
                "kind": k.as_wire(),
                "count": v.count,
                "mean_ns": v.mean_ns,
                "p50_ns": v.p50_ns,
                "p95_ns": v.p95_ns,
                "p99_ns": v.p99_ns,
                "max_ns": v.max_ns,
            })
        })
        .collect();
    serde_json::to_string(&serde_json::json!({
        "event_count": timeline.event_count(),
        "span_count": timeline.span_count(),
        "roots": timeline.roots().iter().map(|s| s.to_hex()).collect::<Vec<_>>(),
        "latency_by_kind": by_kind,
    }))
    .map_err(err)
}

#[napi]
pub fn timeline_walk(data: Buffer, order: String, limit: u32) -> Result<String> {
    let artifact = ReplayReader::decode(data.as_ref()).map_err(err)?;
    let timeline = Timeline::from_events(artifact.events.clone());
    let order = match order.as_str() {
        "chronological" | "chrono" => TraversalOrder::Chronological,
        "span_grouped" | "span" => TraversalOrder::SpanGrouped,
        other => {
            return Err(napi::Error::new(
                napi::Status::InvalidArg,
                format!("unknown order: {other}"),
            ))
        }
    };
    let events: Vec<&TraceEvent> = timeline.iter_events(order).take(limit as usize).collect();
    serde_json::to_string(&events).map_err(err)
}

#[napi]
pub fn build_index(data: Buffer) -> Result<String> {
    let artifact = ReplayReader::decode(data.as_ref()).map_err(err)?;
    let index = reflara_index::ReplayIndex::build(&artifact);
    serde_json::to_string(&serde_json::json!({
        "event_count": index.event_count,
        "span_count": index.spans.by_span.len(),
        "kind_count": index.kinds.by_kind.len(),
        "fingerprint": index.fingerprint(),
    }))
    .map_err(err)
}

#[napi]
pub fn analyze_bytes(data: Buffer) -> Result<String> {
    let artifact = ReplayReader::decode(data.as_ref()).map_err(err)?;
    let reg = reflara_analyzer::AnalyzerRegistry::with_builtins();
    let report = reg.run(&artifact);
    serde_json::to_string(&report).map_err(err)
}

#[napi]
pub fn check_rules(data: Buffer, pack_json: String) -> Result<String> {
    let artifact = ReplayReader::decode(data.as_ref()).map_err(err)?;
    let pack = reflara_rules::RulePack::from_json(&pack_json).map_err(err)?;
    let mut reg = reflara_analyzer::AnalyzerRegistry::new();
    reg.register(Box::new(reflara_rules::RuleAnalyzer::new(pack)));
    let report = reg.run(&artifact);
    serde_json::to_string(&report).map_err(err)
}

#[napi]
pub fn import_jsonl_to_bytes(jsonl_text: String) -> Result<Buffer> {
    let artifact =
        reflara_import::jsonl::import(jsonl_text.as_bytes(), &Default::default())
            .map_err(|e| err(e.to_string()))?;
    let bytes = reflara_replay::ReplayWriter::new()
        .encode(&artifact)
        .map_err(err)?;
    Ok(Buffer::from(bytes))
}

#[napi]
pub fn import_openai_log_to_bytes(jsonl_text: String) -> Result<Buffer> {
    let artifact =
        reflara_import::openai::import_jsonl(jsonl_text.as_bytes(), &Default::default())
            .map_err(|e| err(e.to_string()))?;
    let bytes = reflara_replay::ReplayWriter::new()
        .encode(&artifact)
        .map_err(err)?;
    Ok(Buffer::from(bytes))
}

#[napi]
pub fn import_anthropic_log_to_bytes(jsonl_text: String) -> Result<Buffer> {
    let artifact = reflara_import::anthropic::import_jsonl(
        jsonl_text.as_bytes(),
        &Default::default(),
    )
    .map_err(|e| err(e.to_string()))?;
    let bytes = reflara_replay::ReplayWriter::new()
        .encode(&artifact)
        .map_err(err)?;
    Ok(Buffer::from(bytes))
}
