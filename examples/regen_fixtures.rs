//! Regenerate golden fixtures under `tests/fixtures/`.
//!
//! Each fixture is a small replay artifact + a JSON companion
//! recording its expected metadata. The companion is what the
//! cross-language conformance tests check against.
//!
//! Run with:
//!
//! ```bash
//! cargo run --release --example regen_fixtures -p reflara-examples
//! ```

use std::path::{Path, PathBuf};

use reflara_core::{Hlc, Id, RunId};
use reflara_events::builder::{EventBuilder, EventContext};
use reflara_events::{FinishReason, ProviderKind, RunStatus, ToolStatus};
use reflara_replay::{ReplayArtifact, ReplayWriter};
use serde::Serialize;

#[derive(Serialize)]
struct ExpectedFixture<'a> {
    trace_id: String,
    agent_name: &'a str,
    frame_count: u64,
    schema_version: u16,
    content_hash: String,
    compression: &'a str,
    notes: &'a str,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out_dir = workspace_root().join("tests").join("fixtures");
    std::fs::create_dir_all(&out_dir)?;

    write_fixture(
        &out_dir,
        "minimal",
        "minimal replay: agent.start → agent.end",
        build_minimal_artifact(),
    )?;
    write_fixture(
        &out_dir,
        "llm_only",
        "single llm.start/llm.end pair plus agent lifecycle",
        build_llm_only_artifact(),
    )?;
    write_fixture(
        &out_dir,
        "tool_chain",
        "agent → llm → tool → llm chain",
        build_tool_chain_artifact(),
    )?;

    println!("fixtures regenerated under {}", out_dir.display());
    Ok(())
}

fn write_fixture(
    out_dir: &Path,
    name: &str,
    notes: &str,
    artifact: ReplayArtifact,
) -> Result<(), Box<dyn std::error::Error>> {
    let writer = ReplayWriter::new();
    let nrt_path = out_dir.join(format!("{name}.nrt"));
    let json_path = out_dir.join(format!("{name}.expected.json"));
    writer.write_path(&artifact, &nrt_path)?;
    let expected = ExpectedFixture {
        trace_id: artifact.header.trace_id.to_string(),
        agent_name: &artifact.header.agent_name,
        frame_count: artifact.header.frame_count,
        schema_version: artifact.header.schema_version,
        content_hash: artifact.header.content_hash.to_string(),
        compression: &artifact.header.compression,
        notes,
    };
    std::fs::write(&json_path, serde_json::to_string_pretty(&expected)?)?;
    println!(
        "  {:<14} {} ({} events, hash {})",
        name,
        nrt_path.display(),
        artifact.header.frame_count,
        artifact.header.content_hash.short(),
    );
    Ok(())
}

fn build_minimal_artifact() -> ReplayArtifact {
    let trace_id = deterministic_run_id(b"minimal");
    let span = Id::from_bytes(*b"minimal_span0001");
    let ctx = EventContext::new(trace_id, span);
    let clock = Hlc::new();
    let b = EventBuilder::new(&ctx).with_clock(&clock);
    let mut events = Vec::new();
    let mut start = b.agent_start("fixture_agent", None);
    start.event_id = Id::from_bytes(*b"minimal_evt00001");
    start.timestamp_ns = 1_000_000_000;
    events.push(start);
    let mut end = b.agent_end(RunStatus::Success, None);
    end.event_id = Id::from_bytes(*b"minimal_evt00002");
    end.timestamp_ns = 1_000_001_000;
    end.duration_ns = Some(1_000);
    events.push(end);
    ReplayArtifact::from_events(trace_id, "fixture_agent", events, serde_json::Value::Null)
}

fn build_llm_only_artifact() -> ReplayArtifact {
    let trace_id = deterministic_run_id(b"llm_only");
    let span = Id::from_bytes(*b"llmonly_span0001");
    let ctx = EventContext::new(trace_id, span);
    let clock = Hlc::new();
    let b = EventBuilder::new(&ctx).with_clock(&clock);
    let mut events = Vec::new();

    let mut start = b.agent_start("fixture_llm_agent", None);
    start.event_id = Id::from_bytes(*b"llmonly_evt00001");
    start.timestamp_ns = 2_000_000_000;
    events.push(start);

    let mut llm_start = b.llm_start(ProviderKind::parse("openai"), "gpt-4o-mini");
    llm_start.event_id = Id::from_bytes(*b"llmonly_evt00002");
    llm_start.timestamp_ns = 2_000_001_000;
    let llm_started_at_ns = llm_start.timestamp_ns;
    events.push(llm_start);

    let mut llm_end = b.llm_end(
        ProviderKind::parse("openai"),
        "gpt-4o-mini",
        "what is 2+2?",
        "4",
        7,
        1,
        0.00005,
        FinishReason::Stop,
        llm_started_at_ns,
    );
    llm_end.event_id = Id::from_bytes(*b"llmonly_evt00003");
    llm_end.timestamp_ns = llm_started_at_ns + 12_000_000;
    llm_end.duration_ns = Some(12_000_000);
    events.push(llm_end);

    let mut end = b.agent_end(RunStatus::Success, None);
    end.event_id = Id::from_bytes(*b"llmonly_evt00004");
    end.timestamp_ns = llm_started_at_ns + 12_000_500;
    events.push(end);

    ReplayArtifact::from_events(
        trace_id,
        "fixture_llm_agent",
        events,
        serde_json::Value::Null,
    )
}

fn build_tool_chain_artifact() -> ReplayArtifact {
    let trace_id = deterministic_run_id(b"tool_chain");
    let root_span = Id::from_bytes(*b"toolchain_root01");
    let ctx = EventContext::new(trace_id, root_span);
    let clock = Hlc::new();
    let b = EventBuilder::new(&ctx).with_clock(&clock);

    let mut events = Vec::new();
    let mut t = 3_000_000_000u64;
    let mut next_ts = || {
        let cur = t;
        t += 1_000;
        cur
    };

    let mut start = b.agent_start("fixture_tool_agent", None);
    start.event_id = Id::from_bytes(*b"toolchain_evt001");
    start.timestamp_ns = next_ts();
    events.push(start);

    // First LLM call
    let llm1_start_ts = next_ts();
    let mut llm1_start = b.llm_start(ProviderKind::parse("openai"), "gpt-4o-mini");
    llm1_start.event_id = Id::from_bytes(*b"toolchain_evt002");
    llm1_start.timestamp_ns = llm1_start_ts;
    events.push(llm1_start);

    let mut llm1_end = b.llm_end(
        ProviderKind::parse("openai"),
        "gpt-4o-mini",
        "look up the weather",
        "I need to call the weather tool.",
        25,
        12,
        0.0002,
        FinishReason::ToolUse,
        llm1_start_ts,
    );
    llm1_end.event_id = Id::from_bytes(*b"toolchain_evt003");
    llm1_end.timestamp_ns = next_ts();
    llm1_end.duration_ns = Some(2_000);
    events.push(llm1_end);

    // Tool call
    let tool_start_ts = next_ts();
    let mut tool_start = b.tool_start("weather_lookup", None);
    tool_start.event_id = Id::from_bytes(*b"toolchain_evt004");
    tool_start.timestamp_ns = tool_start_ts;
    events.push(tool_start);

    let mut tool_end = b.tool_end("weather_lookup", ToolStatus::Success, None, tool_start_ts);
    tool_end.event_id = Id::from_bytes(*b"toolchain_evt005");
    tool_end.timestamp_ns = next_ts();
    tool_end.duration_ns = Some(2_000);
    events.push(tool_end);

    // Second LLM call (final response)
    let llm2_start_ts = next_ts();
    let mut llm2_start = b.llm_start(ProviderKind::parse("openai"), "gpt-4o-mini");
    llm2_start.event_id = Id::from_bytes(*b"toolchain_evt006");
    llm2_start.timestamp_ns = llm2_start_ts;
    events.push(llm2_start);

    let mut llm2_end = b.llm_end(
        ProviderKind::parse("openai"),
        "gpt-4o-mini",
        "the weather tool returned sunny, 21C",
        "It's sunny and 21 degrees.",
        35,
        18,
        0.0003,
        FinishReason::Stop,
        llm2_start_ts,
    );
    llm2_end.event_id = Id::from_bytes(*b"toolchain_evt007");
    llm2_end.timestamp_ns = next_ts();
    llm2_end.duration_ns = Some(3_000);
    events.push(llm2_end);

    let mut end = b.agent_end(RunStatus::Success, None);
    end.event_id = Id::from_bytes(*b"toolchain_evt008");
    end.timestamp_ns = next_ts();
    events.push(end);

    ReplayArtifact::from_events(
        trace_id,
        "fixture_tool_agent",
        events,
        serde_json::Value::Null,
    )
}

fn deterministic_run_id(seed: &[u8]) -> RunId {
    let mut bytes = [0u8; 16];
    let copy = seed.len().min(16);
    bytes[..copy].copy_from_slice(&seed[..copy]);
    RunId::from_bytes(bytes)
}

fn workspace_root() -> PathBuf {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    // examples/ → workspace root
    path.pop();
    path
}
