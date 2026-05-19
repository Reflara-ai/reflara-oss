//! Command implementations. Each one returns an [`Outcome`] so the
//! CLI wrapper can decide between text and JSON output.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use reflara_core::Result;
use reflara_replay::{ReplayArtifact, ReplayReader, ReplayWriter, Timeline, TraversalOrder, WriteOptions};
use reflara_validate::Report;

use crate::{explainer, render};

/// Output format selector. The CLI binary maps `--json` to
/// `OutputFormat::Json`; the bindings use the same enum to render the
/// same data.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Default)]
pub enum OutputFormat {
    /// Friendly text output (default).
    #[default]
    Text,
    /// Stable JSON for scripting.
    Json,
}

/// Result of running a command. The CLI prints `text` (or
/// `serde_json::to_string_pretty(&json)`) depending on format.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Outcome {
    /// Text representation.
    pub text: String,
    /// JSON representation.
    pub json: serde_json::Value,
    /// Exit code suggestion (0 = success).
    pub exit_code: i32,
}

impl Outcome {
    fn ok(text: String, json: serde_json::Value) -> Self {
        Self {
            text,
            json,
            exit_code: 0,
        }
    }
    fn fail(text: String, json: serde_json::Value) -> Self {
        Self {
            text,
            json,
            exit_code: 1,
        }
    }
}

/// `reflara replay inspect <file>` — show metadata + first events.
pub fn replay_inspect(path: &Path, preview: usize) -> Result<Outcome> {
    let bytes = fs::read(path)?;
    let artifact = ReplayReader::decode(&bytes)?;
    let meta = artifact.metadata(bytes.len() as u64);
    let mut text = render::metadata_table(&meta);
    text.push('\n');
    text.push_str(&render::event_preview(&artifact, preview));
    let json = serde_json::json!({
        "metadata": meta,
        "preview": artifact.events.iter().take(preview).collect::<Vec<_>>(),
    });
    Ok(Outcome::ok(text, json))
}

/// `reflara replay export <file>` — export events to JSON or JSONL.
pub fn replay_export(path: &Path, format: ExportFormat) -> Result<Outcome> {
    let bytes = fs::read(path)?;
    let artifact = ReplayReader::decode(&bytes)?;
    let text = match format {
        ExportFormat::Json => serde_json::to_string_pretty(&artifact.events)?,
        ExportFormat::Jsonl => {
            let mut out = String::with_capacity(artifact.events.len() * 256);
            for evt in &artifact.events {
                out.push_str(&serde_json::to_string(evt)?);
                out.push('\n');
            }
            out
        }
    };
    let json = serde_json::json!({ "event_count": artifact.events.len() });
    Ok(Outcome::ok(text, json))
}

/// `reflara replay stats <file>` — per-kind latency table + run totals.
pub fn replay_stats(path: &Path) -> Result<Outcome> {
    let bytes = fs::read(path)?;
    let artifact = ReplayReader::decode(&bytes)?;
    let timeline = Timeline::from_events(artifact.events.clone());
    let stats = timeline.latency_by_kind();
    let mut text = String::new();
    text.push_str(&format!(
        "{} events across {} spans, total duration {} ms\n\n",
        timeline.event_count(),
        timeline.span_count(),
        artifact
            .header
            .ended_at_ns
            .saturating_sub(artifact.header.started_at_ns)
            / 1_000_000
    ));
    text.push_str(&render::latency_table(&stats));
    let aggregate = reflara_diff_lite::Aggregate::of(&artifact);
    let json = serde_json::json!({
        "aggregate": aggregate,
        "latency_by_kind": stats
            .iter()
            .map(|(k, v)| serde_json::json!({
                "kind": k.as_wire(),
                "count": v.count,
                "mean_ns": v.mean_ns,
                "p50_ns": v.p50_ns,
                "p95_ns": v.p95_ns,
                "p99_ns": v.p99_ns,
                "max_ns": v.max_ns,
            }))
            .collect::<Vec<_>>(),
    });
    Ok(Outcome::ok(text, json))
}

/// `reflara validate <file>` — run validators, exit non-zero on error.
/// When `strict` is true, warnings escalate to errors for exit-code purposes.
pub fn validate_artifact(path: &Path, strict: bool) -> Result<Outcome> {
    let bytes = fs::read(path)?;
    let artifact = ReplayReader::decode(&bytes)?;
    let report: Report = reflara_validate::validate(&artifact);
    let text = render::validation_report(&report);
    let json = serde_json::to_value(&report).unwrap_or(serde_json::Value::Null);
    let has_warnings = report
        .findings
        .iter()
        .any(|f| f.severity == reflara_validate::Severity::Warning);
    Ok(if !report.is_ok() || (strict && has_warnings) {
        Outcome::fail(text, json)
    } else {
        Outcome::ok(text, json)
    })
}

/// `reflara analyze <file>` — run built-in analyzers and emit findings.
pub fn analyze(path: &Path) -> Result<Outcome> {
    let bytes = fs::read(path)?;
    let artifact = ReplayReader::decode(&bytes)?;
    let reg = reflara_analyzer::AnalyzerRegistry::with_builtins();
    let report = reg.run(&artifact);
    let mut text = String::new();
    if report.findings.is_empty() {
        text.push_str("no findings — nothing to flag\n");
    } else {
        for f in &report.findings {
            use std::fmt::Write as _;
            let span_part = f
                .span_id
                .map(|s| format!(" span={}", s.pretty()))
                .unwrap_or_default();
            let analyzer = f.analyzer.as_deref().unwrap_or("?");
            let _ = writeln!(
                text,
                "{:>6}  [{}] {}{}  {}",
                f.severity.to_string(),
                analyzer,
                f.code,
                span_part,
                f.message
            );
        }
        use std::fmt::Write as _;
        let _ = writeln!(
            text,
            "\nsummary: {} findings ({} errors, {} warnings, {} info)",
            report.findings.len(),
            report.count(reflara_analyzer::Severity::Error),
            report.count(reflara_analyzer::Severity::Warning),
            report.count(reflara_analyzer::Severity::Info),
        );
    }
    let json = serde_json::to_value(&report).unwrap_or(serde_json::Value::Null);
    Ok(if report.is_ok() {
        Outcome::ok(text, json)
    } else {
        Outcome::fail(text, json)
    })
}

/// `reflara check <file> --rules rules.json` — run a JSON rule pack.
pub fn check_rules(path: &Path, rules_path: &Path) -> Result<Outcome> {
    let bytes = fs::read(path)?;
    let artifact = ReplayReader::decode(&bytes)?;
    let rules_json = fs::read_to_string(rules_path)?;
    let pack = reflara_rules::RulePack::from_json(&rules_json).map_err(|e| {
        reflara_core::CoreError::Deserialize(format!("rules: {e}"))
    })?;
    let mut reg = reflara_analyzer::AnalyzerRegistry::new();
    reg.register(Box::new(reflara_rules::RuleAnalyzer::new(pack)));
    let report = reg.run(&artifact);
    let mut text = String::new();
    if report.findings.is_empty() {
        text.push_str("all rules passed\n");
    } else {
        for f in &report.findings {
            use std::fmt::Write as _;
            let _ = writeln!(
                text,
                "{:>6}  {}  {}",
                f.severity.to_string(),
                f.code,
                f.message
            );
        }
    }
    let json = serde_json::to_value(&report).unwrap_or(serde_json::Value::Null);
    Ok(if report.is_ok() {
        Outcome::ok(text, json)
    } else {
        Outcome::fail(text, json)
    })
}

/// `reflara replay grep <file> --kind ...` — filter events by predicates.
pub fn replay_grep(
    path: &Path,
    kind: Option<&str>,
    span: Option<&str>,
    contains: Option<&str>,
    limit: usize,
) -> Result<Outcome> {
    let bytes = fs::read(path)?;
    let artifact = ReplayReader::decode(&bytes)?;
    let kind_filter = match kind {
        Some(k) => {
            // Parse via the wire-format JSON enum.
            let value = serde_json::Value::String(k.to_string());
            Some(
                serde_json::from_value::<reflara_events::EventKind>(value)
                    .map_err(|e| reflara_core::CoreError::InvalidValue(format!("kind: {e}")))?,
            )
        }
        None => None,
    };
    let span_filter = match span {
        Some(s) => Some(reflara_core::SpanId::parse_hex(s).map_err(|e| {
            reflara_core::CoreError::InvalidValue(format!("span: {e}"))
        })?),
        None => None,
    };
    let mut matches: Vec<&reflara_events::TraceEvent> = artifact
        .events
        .iter()
        .filter(|e| kind_filter.map_or(true, |k| e.kind() == k))
        .filter(|e| span_filter.map_or(true, |s| e.span_id == s))
        .filter(|e| match contains {
            None => true,
            Some(needle) => {
                let s =
                    serde_json::to_string(e).unwrap_or_default().to_lowercase();
                s.contains(&needle.to_lowercase())
            }
        })
        .take(limit)
        .collect();
    if matches.is_empty() {
        return Ok(Outcome::ok(
            "no events match the filter\n".to_string(),
            serde_json::json!({"matches": []}),
        ));
    }
    let mut text = String::new();
    for (i, evt) in matches.iter().enumerate() {
        use std::fmt::Write as _;
        let _ = writeln!(
            text,
            "{:>4}  {:>20}  span={}  ts={}",
            i,
            evt.kind().as_wire(),
            evt.span_id.pretty(),
            evt.timestamp_ns
        );
    }
    let json = serde_json::to_value(&matches).unwrap_or(serde_json::Value::Null);
    matches.clear();
    Ok(Outcome::ok(text, json))
}

/// `reflara replay head <file> [-n N]` — first N events.
pub fn replay_head(path: &Path, n: usize) -> Result<Outcome> {
    let bytes = fs::read(path)?;
    let artifact = ReplayReader::decode(&bytes)?;
    let take = n.min(artifact.events.len());
    let slice: Vec<&reflara_events::TraceEvent> = artifact.events.iter().take(take).collect();
    let text = render::event_preview(&artifact, take);
    let json = serde_json::to_value(&slice).unwrap_or(serde_json::Value::Null);
    Ok(Outcome::ok(text, json))
}

/// `reflara replay tail <file> [-n N]` — last N events.
pub fn replay_tail(path: &Path, n: usize) -> Result<Outcome> {
    let bytes = fs::read(path)?;
    let artifact = ReplayReader::decode(&bytes)?;
    let total = artifact.events.len();
    let start = total.saturating_sub(n);
    let slice: Vec<&reflara_events::TraceEvent> = artifact.events[start..].iter().collect();
    let mut text = String::new();
    use std::fmt::Write as _;
    for (offset, evt) in slice.iter().enumerate() {
        let _ = writeln!(
            text,
            "{:>4}  {:>20}  span={}  ts={}",
            start + offset,
            evt.kind().as_wire(),
            evt.span_id.pretty(),
            evt.timestamp_ns
        );
    }
    let json = serde_json::to_value(&slice).unwrap_or(serde_json::Value::Null);
    Ok(Outcome::ok(text, json))
}

/// `reflara import jsonl <input> <output>` — JSONL → .nrt.
pub fn import_jsonl(input: &Path, output: &Path) -> Result<Outcome> {
    let artifact =
        reflara_import::jsonl::import_path(input, &Default::default()).map_err(convert_import)?;
    let written = ReplayWriter::new().write_path(&artifact, output)?;
    let text = format!(
        "imported {} events → {} ({} bytes)\n",
        artifact.events.len(),
        output.display(),
        written
    );
    let json = serde_json::json!({
        "events": artifact.events.len(),
        "bytes_written": written,
        "trace_id": artifact.header.trace_id.to_string(),
    });
    Ok(Outcome::ok(text, json))
}

/// `reflara import openai-log <input> <output>`.
pub fn import_openai_log(input: &Path, output: &Path) -> Result<Outcome> {
    let artifact = reflara_import::openai::import_path(input, &Default::default())
        .map_err(convert_import)?;
    let written = ReplayWriter::new().write_path(&artifact, output)?;
    let text = format!(
        "imported OpenAI chat log → {} events ({} bytes)\n",
        artifact.events.len(),
        written
    );
    Ok(Outcome::ok(
        text,
        serde_json::json!({
            "events": artifact.events.len(),
            "bytes_written": written,
        }),
    ))
}

/// `reflara import anthropic-log <input> <output>`.
pub fn import_anthropic_log(input: &Path, output: &Path) -> Result<Outcome> {
    let artifact = reflara_import::anthropic::import_path(input, &Default::default())
        .map_err(convert_import)?;
    let written = ReplayWriter::new().write_path(&artifact, output)?;
    let text = format!(
        "imported Anthropic message log → {} events ({} bytes)\n",
        artifact.events.len(),
        written
    );
    Ok(Outcome::ok(
        text,
        serde_json::json!({
            "events": artifact.events.len(),
            "bytes_written": written,
        }),
    ))
}

fn convert_import(e: reflara_import::ImportError) -> reflara_core::CoreError {
    use reflara_import::ImportError as E;
    match e {
        E::Io(io) => reflara_core::CoreError::Io(io.to_string()),
        E::Json(j) => reflara_core::CoreError::Deserialize(j.to_string()),
        E::Invalid(s) => reflara_core::CoreError::InvalidValue(s),
        E::Core(c) => c,
    }
}

/// `reflara explain <code>` — long-form description of a finding code.
pub fn explain(code: &str) -> Result<Outcome> {
    let text = explainer::lookup(code).unwrap_or("(unknown code)").to_string() + "\n";
    let json = serde_json::json!({"code": code, "description": text.trim()});
    Ok(Outcome::ok(text, json))
}

/// `reflara diff <a> <b>` — structural diff of two artifacts.
pub fn diff_artifacts(left: &Path, right: &Path) -> Result<Outcome> {
    let lb = fs::read(left)?;
    let rb = fs::read(right)?;
    let la = ReplayReader::decode(&lb)?;
    let ra = ReplayReader::decode(&rb)?;
    let d = reflara_diff_lite::Diff::of(&la, &ra);
    let text = render::diff_summary(&d);
    let json = serde_json::to_value(&d).unwrap_or(serde_json::Value::Null);
    Ok(Outcome::ok(text, json))
}

/// `reflara init <dir>` — scaffold an example trace + replay artifact.
pub fn init_project(dir: &Path) -> Result<Outcome> {
    if !dir.exists() {
        fs::create_dir_all(dir)?;
    }
    let example = synthetic_artifact();
    let writer = ReplayWriter::with_options(WriteOptions::default());
    let path: PathBuf = dir.join("hello.nrt");
    let written = writer.write_path(&example, &path)?;
    let text = format!(
        "wrote example replay artifact: {} ({} bytes)\n",
        path.display(),
        written
    );
    let json = serde_json::json!({
        "path": path.to_string_lossy(),
        "bytes_written": written,
    });
    Ok(Outcome::ok(text, json))
}

/// `reflara doctor` — environment sanity check.
pub fn doctor() -> Result<Outcome> {
    use std::fmt::Write as _;
    let mut text = String::new();
    let _ = writeln!(
        text,
        "schema version: {}",
        reflara_core::SCHEMA_VERSION
    );
    let _ = writeln!(text, "cli build:      reflara-cli {} (rust)", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(text, "rng:            /dev/urandom available: {}", std::path::Path::new("/dev/urandom").exists());
    let id = reflara_core::Id::<reflara_core::id::Run>::random();
    let _ = writeln!(text, "id sample:      {} (random)", id.pretty());
    let _ = writeln!(text, "ok");
    let json = serde_json::json!({
        "schema_version": reflara_core::SCHEMA_VERSION,
        "version": env!("CARGO_PKG_VERSION"),
        "rng_available": std::path::Path::new("/dev/urandom").exists(),
    });
    Ok(Outcome::ok(text, json))
}

/// `reflara benchmark` — micro-benchmark a few core paths.
pub fn benchmark() -> Result<Outcome> {
    use std::fmt::Write as _;
    use std::time::Instant;

    let artifact = synthetic_artifact_n(10_000);

    let start = Instant::now();
    let writer = ReplayWriter::new();
    let bytes = writer.encode(&artifact)?;
    let encode_us = start.elapsed().as_micros();

    let start = Instant::now();
    let _decoded = ReplayReader::decode(&bytes)?;
    let decode_us = start.elapsed().as_micros();

    let start = Instant::now();
    let _hash = reflara_replay::artifact::hash_events(&artifact.events);
    let hash_us = start.elapsed().as_micros();

    let start = Instant::now();
    let _idx = reflara_index::ReplayIndex::build(&artifact);
    let index_us = start.elapsed().as_micros();

    let mut text = String::new();
    let _ = writeln!(text, "synthetic artifact: {} events, {} bytes encoded", artifact.events.len(), bytes.len());
    let _ = writeln!(text, "  encode:   {:>8} µs ({:.2} events/µs)", encode_us, artifact.events.len() as f64 / encode_us.max(1) as f64);
    let _ = writeln!(text, "  decode:   {:>8} µs ({:.2} events/µs)", decode_us, artifact.events.len() as f64 / decode_us.max(1) as f64);
    let _ = writeln!(text, "  hash:     {:>8} µs ({:.2} events/µs)", hash_us, artifact.events.len() as f64 / hash_us.max(1) as f64);
    let _ = writeln!(text, "  index:    {:>8} µs ({:.2} events/µs)", index_us, artifact.events.len() as f64 / index_us.max(1) as f64);
    let json = serde_json::json!({
        "events": artifact.events.len(),
        "bytes_encoded": bytes.len(),
        "encode_us": encode_us,
        "decode_us": decode_us,
        "hash_us": hash_us,
        "index_us": index_us,
    });
    Ok(Outcome::ok(text, json))
}

/// Selector for [`replay_export`].
#[derive(Copy, Clone, Debug)]
pub enum ExportFormat {
    /// Single JSON array.
    Json,
    /// One JSON object per line (JSONL / NDJSON).
    Jsonl,
}

/// Sneak-peek of the timeline iteration API in a structured form.
/// Mostly here so the CLI has a "show me how the timeline orders
/// events" command and bindings can mirror it.
pub fn timeline_walk(path: &Path, order: TraversalOrder, limit: usize) -> Result<Outcome> {
    let bytes = fs::read(path)?;
    let artifact = ReplayReader::decode(&bytes)?;
    let timeline = Timeline::from_events(artifact.events.clone());
    let events: Vec<&reflara_events::TraceEvent> = timeline.iter_events(order).take(limit).collect();
    let mut text = String::new();
    for (i, evt) in events.iter().enumerate() {
        use std::fmt::Write as _;
        let _ = writeln!(
            text,
            "{:>4}  {:>20}  span={}  ts={}",
            i,
            evt.kind().as_wire(),
            evt.span_id.pretty(),
            evt.timestamp_ns
        );
    }
    let json = serde_json::to_value(events).unwrap_or(serde_json::Value::Null);
    Ok(Outcome::ok(text, json))
}

fn synthetic_artifact() -> ReplayArtifact {
    synthetic_artifact_n(8)
}

fn synthetic_artifact_n(n: usize) -> ReplayArtifact {
    use reflara_core::Hlc;
    use reflara_events::builder::{EventBuilder, EventContext};
    use reflara_events::FinishReason;
    let trace_id = reflara_core::RunId::random();
    let span = reflara_core::Id::random();
    let ctx = EventContext::new(trace_id, span);
    let clock = Hlc::new();
    let b = EventBuilder::new(&ctx).with_clock(&clock);

    let mut events = vec![b.agent_start("example_agent", None)];
    for _ in 0..n {
        let start = b.llm_start(reflara_events::ProviderKind::parse("openai"), "gpt-4o-mini");
        let start_ts = start.timestamp_ns;
        events.push(start);
        events.push(b.llm_end(
            reflara_events::ProviderKind::parse("openai"),
            "gpt-4o-mini",
            "describe an interesting topic",
            "Here is a fact: Rust is a memory-safe systems language.",
            13,
            42,
            0.0008,
            FinishReason::Stop,
            start_ts,
        ));
    }
    events.push(b.agent_end(reflara_events::RunStatus::Success, None));
    ReplayArtifact::from_events(
        trace_id,
        "example_agent",
        events,
        serde_json::json!({"source": "reflara init"}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(0);

    fn tempdir() -> PathBuf {
        // Each test gets its own subdirectory, salted by PID + a
        // process-wide atomic counter so parallel tests can't clobber
        // each other.
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = env::temp_dir().join(format!(
            "reflara-cli-test-{}-{}",
            std::process::id(),
            n
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn init_writes_artifact_and_inspect_reads_it() {
        let dir = tempdir();
        let out = init_project(&dir).unwrap();
        assert_eq!(out.exit_code, 0);
        let path = dir.join("hello.nrt");
        let inspect = replay_inspect(&path, 5).unwrap();
        assert_eq!(inspect.exit_code, 0);
        assert!(inspect.text.contains("frame_count"));
    }

    #[test]
    fn stats_renders() {
        let dir = tempdir();
        init_project(&dir).unwrap();
        let stats = replay_stats(&dir.join("hello.nrt")).unwrap();
        assert!(stats.text.contains("p95_ms"));
    }

    #[test]
    fn validate_clean_artifact_passes() {
        let dir = tempdir();
        init_project(&dir).unwrap();
        let v = validate_artifact(&dir.join("hello.nrt"), false).unwrap();
        assert_eq!(v.exit_code, 0, "{}", v.text);
    }

    #[test]
    fn analyze_runs_without_findings_on_clean_artifact() {
        let dir = tempdir();
        init_project(&dir).unwrap();
        let v = analyze(&dir.join("hello.nrt")).unwrap();
        assert_eq!(v.exit_code, 0, "{}", v.text);
    }

    #[test]
    fn check_rules_passes_with_lenient_pack() {
        let dir = tempdir();
        init_project(&dir).unwrap();
        let rules_path = dir.join("rules.json");
        std::fs::write(
            &rules_path,
            r#"{"name":"lenient","rules":[{"type":"total_cost_usd","threshold_usd":100.0,"severity":"error"}]}"#,
        )
        .unwrap();
        let v = check_rules(&dir.join("hello.nrt"), &rules_path).unwrap();
        assert_eq!(v.exit_code, 0, "{}", v.text);
    }

    #[test]
    fn check_rules_fails_with_strict_pack() {
        let dir = tempdir();
        init_project(&dir).unwrap();
        let rules_path = dir.join("rules.json");
        std::fs::write(
            &rules_path,
            r#"{"name":"strict","rules":[{"type":"require_event_kind","kind":"tool.start","severity":"error"}]}"#,
        )
        .unwrap();
        let v = check_rules(&dir.join("hello.nrt"), &rules_path).unwrap();
        assert_eq!(v.exit_code, 1);
    }

    #[test]
    fn import_jsonl_round_trip() {
        let dir = tempdir();
        init_project(&dir).unwrap();
        // Export the synthetic artifact to JSONL, then re-import it.
        let exported =
            replay_export(&dir.join("hello.nrt"), ExportFormat::Jsonl).unwrap();
        let jsonl_path = dir.join("events.jsonl");
        std::fs::write(&jsonl_path, exported.text).unwrap();
        let nrt_path = dir.join("re_imported.nrt");
        let out = import_jsonl(&jsonl_path, &nrt_path).unwrap();
        assert_eq!(out.exit_code, 0);
        // The re-imported artifact should validate cleanly.
        let v = validate_artifact(&nrt_path, false).unwrap();
        assert_eq!(v.exit_code, 0, "{}", v.text);
    }

    #[test]
    fn explain_returns_text_for_known_code() {
        let out = explain("SLOW_LLM").unwrap();
        assert!(out.text.contains("median"), "{}", out.text);
    }

    #[test]
    fn replay_grep_filters_by_kind() {
        let dir = tempdir();
        init_project(&dir).unwrap();
        let out =
            replay_grep(&dir.join("hello.nrt"), Some("llm.end"), None, None, 100)
                .unwrap();
        assert!(out.text.contains("llm.end"), "{}", out.text);
    }

    #[test]
    fn replay_head_and_tail_complement() {
        let dir = tempdir();
        init_project(&dir).unwrap();
        let head = replay_head(&dir.join("hello.nrt"), 3).unwrap();
        let tail = replay_tail(&dir.join("hello.nrt"), 3).unwrap();
        // The text bodies should be different (head ≠ tail) when the
        // artifact has more than 3 events.
        assert_ne!(head.text, tail.text);
    }

    #[test]
    fn diff_of_two_artifacts_works() {
        let dir = tempdir();
        init_project(&dir).unwrap();
        let path_a = dir.join("hello.nrt");
        let path_b = dir.join("hello2.nrt");
        std::fs::copy(&path_a, &path_b).unwrap();
        let d = diff_artifacts(&path_a, &path_b).unwrap();
        assert_eq!(d.exit_code, 0);
    }

    #[test]
    fn doctor_reports_environment() {
        let d = doctor().unwrap();
        assert!(d.text.contains("schema version"));
    }
}
