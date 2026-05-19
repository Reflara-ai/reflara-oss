//! Runnable example: build a trace in Rust, write a replay artifact,
//! read it back, validate it, and print its summary.
//!
//! Run with:
//!
//! ```bash
//! cargo run --release --example rust_quickstart
//! ```

use std::path::PathBuf;

use reflara_core::{Hlc, Id, RunId};
use reflara_events::builder::{EventBuilder, EventContext};
use reflara_events::{FinishReason, ProviderKind, RunStatus, ToolStatus};
use reflara_replay::{ReplayArtifact, ReplayReader, ReplayWriter};
use reflara_validate::validate;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let trace_id = RunId::random();
    let root_span = Id::random();
    let ctx = EventContext::new(trace_id, root_span);
    let clock = Hlc::new();
    let builder = EventBuilder::new(&ctx).with_clock(&clock);

    // ── Build a small agent trace ────────────────────────────────────
    let mut events = Vec::new();
    events.push(builder.agent_start("support_agent", None));

    // Retrieval step in a child span.
    let retrieval_ctx = ctx.child();
    let retrieval = EventBuilder::new(&retrieval_ctx).with_clock(&clock);
    let r_start = retrieval.retrieval_start("how do I reset my password?");
    let r_started = r_start.timestamp_ns;
    events.push(r_start);
    events.push(retrieval.retrieval_end(
        "how do I reset my password?",
        [
            reflara_events::payload::RetrievalChunk {
                score: 0.92,
                text: "Visit /reset and enter your email.".into(),
                metadata: Default::default(),
            },
            reflara_events::payload::RetrievalChunk {
                score: 0.74,
                text: "Password reset emails may take 5 min.".into(),
                metadata: Default::default(),
            },
        ],
        r_started,
    ));

    // LLM call.
    let llm_start = builder.llm_start(ProviderKind::parse("openai"), "gpt-4o-mini");
    let llm_started = llm_start.timestamp_ns;
    events.push(llm_start);
    events.push(builder.llm_end(
        ProviderKind::parse("openai"),
        "gpt-4o-mini",
        "how do I reset my password?",
        "Go to /reset and enter your registered email. Check spam if it doesn't arrive in 5 minutes.",
        18,
        24,
        0.00041,
        FinishReason::Stop,
        llm_started,
    ));

    // Tool call.
    let tool_start = builder.tool_start("send_email", None);
    let tool_started = tool_start.timestamp_ns;
    events.push(tool_start);
    events.push(builder.tool_end(
        "send_email",
        ToolStatus::Success,
        None,
        tool_started,
    ));

    events.push(builder.agent_end(RunStatus::Success, None));

    let artifact = ReplayArtifact::from_events(
        trace_id,
        "support_agent",
        events,
        serde_json::json!({
            "example": "rust_quickstart",
            "build": env!("CARGO_PKG_VERSION"),
        }),
    );

    // ── Write to disk ────────────────────────────────────────────────
    let out: PathBuf = std::env::temp_dir().join("reflara_quickstart.nrt");
    let writer = ReplayWriter::new();
    let written = writer.write_path(&artifact, &out)?;
    println!("wrote {} bytes to {}", written, out.display());

    // ── Read it back ─────────────────────────────────────────────────
    let back = ReplayReader::read_path(&out)?;
    println!(
        "decoded {} events, content_hash={}",
        back.events.len(),
        back.header.content_hash.short()
    );

    // ── Validate ─────────────────────────────────────────────────────
    let report = validate(&back);
    if report.is_ok() {
        println!("validation: OK");
    } else {
        println!("validation findings: {}", report.findings.len());
        for f in &report.findings {
            println!("  [{}] {} — {}", f.severity, f.code, f.message);
        }
    }

    // ── Summary ──────────────────────────────────────────────────────
    let timeline = reflara_replay::Timeline::from_events(back.events.clone());
    println!(
        "spans={}, events={}, duration_ms={}",
        timeline.span_count(),
        timeline.event_count(),
        back.header.ended_at_ns.saturating_sub(back.header.started_at_ns) / 1_000_000
    );

    Ok(())
}
