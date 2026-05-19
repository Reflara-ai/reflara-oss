//! Python bindings for the Reflara native core.
//!
//! The Python module is imported as `reflara_native`. It exposes the
//! same primitives as the Rust crates, but mapped to Pythonic shapes:
//! IDs as 32-char hex strings, replay artifacts as `dict`s, events as
//! `dict`s, etc. The bindings deliberately use JSON as the
//! Python-Rust boundary format for complex types because:
//!
//! 1. The Python SDK already speaks JSON natively.
//! 2. JSON sidesteps the `#[serde(flatten)]` / bincode-serde
//!    incompatibility we resolved in `reflara-replay`.
//! 3. Profiling shows JSON `loads`/`dumps` is not the bottleneck for
//!    realistic trace sizes — the actual hashing and validation in
//!    Rust dominates.

use pyo3::exceptions::{PyIOError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict, PyList};

use reflara_core::{ContentHash, Id, RunId, SpanId};
use reflara_events::TraceEvent;
use reflara_replay::{ReplayArtifact, ReplayReader, ReplayWriter, Timeline, TraversalOrder, WriteOptions};

fn core_err<E: std::fmt::Display>(e: E) -> PyErr {
    PyValueError::new_err(format!("{e}"))
}

fn io_err<E: std::fmt::Display>(e: E) -> PyErr {
    PyIOError::new_err(format!("{e}"))
}

// ─── IDs ──────────────────────────────────────────────────────────────

/// Generate a random run ID. Returns a 32-character lowercase hex string.
#[pyfunction]
fn new_run_id() -> String {
    RunId::random().to_hex()
}

/// Generate a random span ID.
#[pyfunction]
fn new_span_id() -> String {
    SpanId::random().to_hex()
}

/// Generate a random event ID.
#[pyfunction]
fn new_event_id() -> String {
    reflara_core::EventId::random().to_hex()
}

// ─── Hashing ──────────────────────────────────────────────────────────

/// BLAKE3 hash of a bytes-like input. Returns the 64-char hex digest.
#[pyfunction]
fn blake3_hex(data: &[u8]) -> String {
    ContentHash::of(data).to_hex()
}

/// Canonicalize a JSON object and return its BLAKE3 digest. Useful for
/// content-addressing events independently of key ordering.
#[pyfunction]
fn canonical_hash_json(data: &str) -> PyResult<String> {
    let value: serde_json::Value = serde_json::from_str(data).map_err(core_err)?;
    Ok(ContentHash::of_json(&value).map_err(core_err)?.to_hex())
}

// ─── Replay ────────────────────────────────────────────────────────────

/// Encode a list of event dicts plus metadata into a replay artifact.
///
/// `events` is a Python list of JSON-encodable dicts. Returns the
/// encoded bytes (a `bytes` object).
#[pyfunction]
#[pyo3(signature = (trace_id, agent_name, events, metadata=None, compress=true))]
fn encode_artifact(
    py: Python<'_>,
    trace_id: &str,
    agent_name: &str,
    events: PyObject,
    metadata: Option<PyObject>,
    compress: bool,
) -> PyResult<PyObject> {
    let events_json = python_to_json(py, &events)?;
    let metadata_json = match metadata {
        Some(m) => python_to_json(py, &m)?,
        None => serde_json::Value::Null,
    };
    let events_vec: Vec<TraceEvent> =
        serde_json::from_value(events_json).map_err(core_err)?;
    let trace_id = RunId::parse_hex(trace_id).map_err(core_err)?;
    let artifact = ReplayArtifact::from_events(trace_id, agent_name, events_vec, metadata_json);
    let writer = ReplayWriter::with_options(WriteOptions {
        compress,
        compression_level: 3,
    });
    let bytes = writer.encode(&artifact).map_err(core_err)?;
    Ok(PyBytes::new_bound(py, &bytes).into_py(py))
}

/// Decode a replay artifact's bytes and return a dict shaped like:
/// `{ header: { ... }, events: [ ... ] }`.
#[pyfunction]
fn decode_artifact(py: Python<'_>, data: &[u8]) -> PyResult<PyObject> {
    let artifact = ReplayReader::decode(data).map_err(core_err)?;
    let header = serde_json::to_value(&artifact.header).map_err(core_err)?;
    let events = serde_json::to_value(&artifact.events).map_err(core_err)?;
    let dict = PyDict::new_bound(py);
    dict.set_item("header", json_to_python(py, &header)?)?;
    dict.set_item("events", json_to_python(py, &events)?)?;
    Ok(dict.into_py(py))
}

/// Read a replay artifact from a file path. Convenience for
/// `decode_artifact(open(path, "rb").read())`.
#[pyfunction]
fn read_artifact(py: Python<'_>, path: &str) -> PyResult<PyObject> {
    let bytes = std::fs::read(path).map_err(io_err)?;
    decode_artifact(py, &bytes)
}

/// Write a replay artifact (built from `events`) to `path`.
#[pyfunction]
#[pyo3(signature = (path, trace_id, agent_name, events, metadata=None, compress=true))]
fn write_artifact(
    py: Python<'_>,
    path: &str,
    trace_id: &str,
    agent_name: &str,
    events: PyObject,
    metadata: Option<PyObject>,
    compress: bool,
) -> PyResult<u64> {
    let bytes = encode_artifact(py, trace_id, agent_name, events, metadata, compress)?;
    let buf: &[u8] = bytes.extract(py)?;
    std::fs::write(path, buf).map_err(io_err)?;
    Ok(buf.len() as u64)
}

// ─── Validation ───────────────────────────────────────────────────────

/// Validate a replay artifact's bytes. Returns a dict shaped like the
/// JSON form of `reflara_validate::Report`.
#[pyfunction]
fn validate_bytes(py: Python<'_>, data: &[u8]) -> PyResult<PyObject> {
    let artifact = ReplayReader::decode(data).map_err(core_err)?;
    let report = reflara_validate::validate(&artifact);
    let value = serde_json::to_value(&report).map_err(core_err)?;
    json_to_python(py, &value)
}

// ─── Diff ─────────────────────────────────────────────────────────────

/// Structural diff of two replay artifacts (bytes form). Returns a
/// dict shaped like `reflara_diff_lite::Diff`.
#[pyfunction]
fn diff_bytes(py: Python<'_>, left: &[u8], right: &[u8]) -> PyResult<PyObject> {
    let la = ReplayReader::decode(left).map_err(core_err)?;
    let ra = ReplayReader::decode(right).map_err(core_err)?;
    let d = reflara_diff_lite::Diff::of(&la, &ra);
    let value = serde_json::to_value(&d).map_err(core_err)?;
    json_to_python(py, &value)
}

// ─── Timeline ─────────────────────────────────────────────────────────

/// Build a timeline summary: `{ event_count, span_count, roots,
/// latency_by_kind }`.
#[pyfunction]
fn timeline_summary(py: Python<'_>, data: &[u8]) -> PyResult<PyObject> {
    let artifact = ReplayReader::decode(data).map_err(core_err)?;
    let timeline = Timeline::from_events(artifact.events.clone());
    let dict = PyDict::new_bound(py);
    dict.set_item("event_count", timeline.event_count())?;
    dict.set_item("span_count", timeline.span_count())?;
    let roots = PyList::new_bound(py, timeline.roots().iter().map(|s| s.to_hex()));
    dict.set_item("roots", roots)?;
    let stats = timeline.latency_by_kind();
    let by_kind = PyList::empty_bound(py);
    for (k, v) in &stats {
        let row = PyDict::new_bound(py);
        row.set_item("kind", k.as_wire())?;
        row.set_item("count", v.count)?;
        row.set_item("mean_ns", v.mean_ns)?;
        row.set_item("p50_ns", v.p50_ns)?;
        row.set_item("p95_ns", v.p95_ns)?;
        row.set_item("p99_ns", v.p99_ns)?;
        row.set_item("max_ns", v.max_ns)?;
        by_kind.append(row)?;
    }
    dict.set_item("latency_by_kind", by_kind)?;
    Ok(dict.into_py(py))
}

/// Walk timeline events in the requested order (`"chronological"` or
/// `"span_grouped"`).
#[pyfunction]
fn timeline_walk(py: Python<'_>, data: &[u8], order: &str, limit: usize) -> PyResult<PyObject> {
    let artifact = ReplayReader::decode(data).map_err(core_err)?;
    let timeline = Timeline::from_events(artifact.events.clone());
    let order = match order {
        "chronological" | "chrono" => TraversalOrder::Chronological,
        "span_grouped" | "span" => TraversalOrder::SpanGrouped,
        other => {
            return Err(PyValueError::new_err(format!(
                "unknown traversal order: {other}"
            )))
        }
    };
    let mut list_value = serde_json::Value::Array(Vec::with_capacity(limit.min(timeline.event_count())));
    if let serde_json::Value::Array(arr) = &mut list_value {
        for evt in timeline.iter_events(order).take(limit) {
            arr.push(serde_json::to_value(evt).map_err(core_err)?);
        }
    }
    json_to_python(py, &list_value)
}

// ─── Index ────────────────────────────────────────────────────────────

/// Build an index over a replay artifact and return event ID → index
/// pairs as a dict (useful for downstream Python tooling).
#[pyfunction]
fn build_index(py: Python<'_>, data: &[u8]) -> PyResult<PyObject> {
    let artifact = ReplayReader::decode(data).map_err(core_err)?;
    let index = reflara_index::ReplayIndex::build(&artifact);
    let dict = PyDict::new_bound(py);
    dict.set_item("event_count", index.event_count)?;
    dict.set_item("span_count", index.spans.by_span.len())?;
    dict.set_item("kind_count", index.kinds.by_kind.len())?;
    dict.set_item("fingerprint", index.fingerprint())?;
    Ok(dict.into_py(py))
}

// ─── Analyzers ────────────────────────────────────────────────────────

/// Run all built-in analyzers against a replay artifact (bytes).
#[pyfunction]
fn analyze_bytes(py: Python<'_>, data: &[u8]) -> PyResult<PyObject> {
    let artifact = ReplayReader::decode(data).map_err(core_err)?;
    let reg = reflara_analyzer::AnalyzerRegistry::with_builtins();
    let report = reg.run(&artifact);
    let value = serde_json::to_value(&report).map_err(core_err)?;
    json_to_python(py, &value)
}

/// Evaluate a JSON rule pack against a replay artifact (bytes).
/// The pack is the JSON form of `reflara_rules::RulePack`.
#[pyfunction]
fn check_rules(py: Python<'_>, data: &[u8], pack_json: &str) -> PyResult<PyObject> {
    let artifact = ReplayReader::decode(data).map_err(core_err)?;
    let pack: reflara_rules::RulePack =
        reflara_rules::RulePack::from_json(pack_json).map_err(core_err)?;
    let mut reg = reflara_analyzer::AnalyzerRegistry::new();
    reg.register(Box::new(reflara_rules::RuleAnalyzer::new(pack)));
    let report = reg.run(&artifact);
    let value = serde_json::to_value(&report).map_err(core_err)?;
    json_to_python(py, &value)
}

// ─── Importers ────────────────────────────────────────────────────────

/// Import a JSONL stream of canonical TraceEvent objects, returning
/// the encoded `.nrt` bytes.
#[pyfunction]
fn import_jsonl_to_bytes(py: Python<'_>, jsonl_text: &str) -> PyResult<PyObject> {
    let artifact = reflara_import::jsonl::import(jsonl_text.as_bytes(), &Default::default())
        .map_err(|e| core_err(e.to_string()))?;
    let bytes = reflara_replay::ReplayWriter::new()
        .encode(&artifact)
        .map_err(core_err)?;
    Ok(PyBytes::new_bound(py, &bytes).into_py(py))
}

/// Import an OpenAI chat-completion log (one JSON record per line).
#[pyfunction]
fn import_openai_log_to_bytes(py: Python<'_>, jsonl_text: &str) -> PyResult<PyObject> {
    let artifact =
        reflara_import::openai::import_jsonl(jsonl_text.as_bytes(), &Default::default())
            .map_err(|e| core_err(e.to_string()))?;
    let bytes = reflara_replay::ReplayWriter::new()
        .encode(&artifact)
        .map_err(core_err)?;
    Ok(PyBytes::new_bound(py, &bytes).into_py(py))
}

/// Import an Anthropic Messages-API log.
#[pyfunction]
fn import_anthropic_log_to_bytes(py: Python<'_>, jsonl_text: &str) -> PyResult<PyObject> {
    let artifact = reflara_import::anthropic::import_jsonl(
        jsonl_text.as_bytes(),
        &Default::default(),
    )
    .map_err(|e| core_err(e.to_string()))?;
    let bytes = reflara_replay::ReplayWriter::new()
        .encode(&artifact)
        .map_err(core_err)?;
    Ok(PyBytes::new_bound(py, &bytes).into_py(py))
}

// ─── Module ───────────────────────────────────────────────────────────

/// Native Reflara primitives. Imported in Python as
/// `import reflara_native`.
#[pymodule]
fn reflara_native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    m.add("SCHEMA_VERSION", reflara_core::SCHEMA_VERSION)?;
    m.add_function(wrap_pyfunction!(new_run_id, m)?)?;
    m.add_function(wrap_pyfunction!(new_span_id, m)?)?;
    m.add_function(wrap_pyfunction!(new_event_id, m)?)?;
    m.add_function(wrap_pyfunction!(blake3_hex, m)?)?;
    m.add_function(wrap_pyfunction!(canonical_hash_json, m)?)?;
    m.add_function(wrap_pyfunction!(encode_artifact, m)?)?;
    m.add_function(wrap_pyfunction!(decode_artifact, m)?)?;
    m.add_function(wrap_pyfunction!(read_artifact, m)?)?;
    m.add_function(wrap_pyfunction!(write_artifact, m)?)?;
    m.add_function(wrap_pyfunction!(validate_bytes, m)?)?;
    m.add_function(wrap_pyfunction!(diff_bytes, m)?)?;
    m.add_function(wrap_pyfunction!(timeline_summary, m)?)?;
    m.add_function(wrap_pyfunction!(timeline_walk, m)?)?;
    m.add_function(wrap_pyfunction!(build_index, m)?)?;
    m.add_function(wrap_pyfunction!(analyze_bytes, m)?)?;
    m.add_function(wrap_pyfunction!(check_rules, m)?)?;
    m.add_function(wrap_pyfunction!(import_jsonl_to_bytes, m)?)?;
    m.add_function(wrap_pyfunction!(import_openai_log_to_bytes, m)?)?;
    m.add_function(wrap_pyfunction!(import_anthropic_log_to_bytes, m)?)?;
    Ok(())
}

// ─── Python ↔ JSON conversion ─────────────────────────────────────────

fn python_to_json(py: Python<'_>, obj: &PyObject) -> PyResult<serde_json::Value> {
    let json_str: String = py
        .import_bound("json")?
        .getattr("dumps")?
        .call1((obj,))?
        .extract()?;
    Ok(serde_json::from_str(&json_str).map_err(core_err)?)
}

fn json_to_python(py: Python<'_>, value: &serde_json::Value) -> PyResult<PyObject> {
    let s = serde_json::to_string(value).map_err(core_err)?;
    let loads = py.import_bound("json")?.getattr("loads")?;
    Ok(loads.call1((s,))?.into_py(py))
}

// Suppress unused-import warning when `Id` is only referenced via macro
// expansion paths.
#[allow(dead_code)]
fn _ensure_id_used() -> Id<reflara_core::id::Run> {
    Id::zero()
}
