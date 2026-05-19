//! Human-friendly renderers shared between the CLI and the bindings.

use std::fmt::Write;

use reflara_replay::{ReplayArtifact, ReplayMetadata};
use reflara_validate::Report;

/// Render a [`ReplayMetadata`] summary as a fixed-width key/value table.
pub fn metadata_table(meta: &ReplayMetadata) -> String {
    let mut out = String::with_capacity(256);
    let _ = writeln!(out, "trace_id        {}", meta.trace_id);
    let _ = writeln!(out, "agent_name      {}", meta.agent_name);
    let _ = writeln!(out, "frame_count     {}", meta.frame_count);
    let _ = writeln!(out, "schema_version  {}", meta.schema_version);
    let _ = writeln!(out, "duration_ms     {}", meta.duration_ns / 1_000_000);
    let _ = writeln!(out, "size_bytes      {}", meta.size_bytes);
    let _ = writeln!(out, "compression     {}", meta.compression);
    let _ = writeln!(out, "content_hash    {}", meta.content_hash_short);
    out
}

/// Render a validation report as a multi-line plain-text block.
pub fn validation_report(report: &Report) -> String {
    if report.findings.is_empty() {
        return "no findings — artifact is valid\n".to_string();
    }
    let mut out = String::with_capacity(256);
    for f in &report.findings {
        let span_part = f
            .span_id
            .map(|s| format!(" span={}", s.pretty()))
            .unwrap_or_default();
        let idx_part = f
            .event_index
            .map(|i| format!(" idx={i}"))
            .unwrap_or_default();
        let _ = writeln!(
            out,
            "{:>6}  {}{}{}  {}",
            f.severity.to_string(),
            f.code,
            span_part,
            idx_part,
            f.message
        );
    }
    let _ = writeln!(
        out,
        "\nsummary: {} findings ({} errors, {} warnings, {} info)",
        report.findings.len(),
        report
            .findings
            .iter()
            .filter(|f| f.severity == reflara_validate::Severity::Error)
            .count(),
        report
            .findings
            .iter()
            .filter(|f| f.severity == reflara_validate::Severity::Warning)
            .count(),
        report
            .findings
            .iter()
            .filter(|f| f.severity == reflara_validate::Severity::Info)
            .count(),
    );
    out
}

/// Render a per-kind latency table.
pub fn latency_table(stats: &std::collections::HashMap<reflara_events::EventKind, reflara_replay::timeline::LatencyStats>) -> String {
    let mut rows: Vec<(reflara_events::EventKind, &reflara_replay::timeline::LatencyStats)> =
        stats.iter().map(|(k, v)| (*k, v)).collect();
    rows.sort_by_key(|(_, v)| std::cmp::Reverse(v.p95_ns));

    let mut out = String::with_capacity(256);
    let _ = writeln!(
        out,
        "{:<22} {:>8} {:>10} {:>10} {:>10} {:>10}",
        "kind", "count", "mean_ms", "p50_ms", "p95_ms", "p99_ms"
    );
    let _ = writeln!(out, "{}", "─".repeat(74));
    for (k, v) in rows {
        let _ = writeln!(
            out,
            "{:<22} {:>8} {:>10} {:>10} {:>10} {:>10}",
            k.as_wire(),
            v.count,
            v.mean_ns / 1_000_000,
            v.p50_ns / 1_000_000,
            v.p95_ns / 1_000_000,
            v.p99_ns / 1_000_000
        );
    }
    out
}

/// Render a diff summary as text.
pub fn diff_summary(diff: &reflara_diff_lite::Diff) -> String {
    diff.summary()
}

/// Render the first N events one per line, in HLC order.
pub fn event_preview(artifact: &ReplayArtifact, limit: usize) -> String {
    let mut out = String::new();
    for (i, evt) in artifact.events.iter().take(limit).enumerate() {
        let _ = writeln!(
            out,
            "{:>4}  {:>20}  {}  {:>6}ms",
            i,
            evt.kind().as_wire(),
            evt.span_id.pretty(),
            evt.duration_ns.unwrap_or(0) / 1_000_000
        );
    }
    if artifact.events.len() > limit {
        let _ = writeln!(out, "... {} more events", artifact.events.len() - limit);
    }
    out
}
