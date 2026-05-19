//! Core types used by every analyzer.

use serde::{Deserialize, Serialize};

use reflara_core::SpanId;
use reflara_index::ReplayIndex;
use reflara_replay::ReplayArtifact;

/// Severity of a finding.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// Advisory only.
    Info,
    /// Likely a problem but the trace is still usable.
    Warning,
    /// A serious issue worth blocking on.
    Error,
}

impl std::fmt::Display for Severity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Info => "info",
            Self::Warning => "warn",
            Self::Error => "error",
        })
    }
}

/// One finding emitted by an analyzer.
///
/// Findings are deliberately small — a severity, a stable code, a
/// human message, and optional pointers. Anything heavier (metrics,
/// time series, cross-trace aggregates) belongs in dedicated tools,
/// not in the analyzer surface.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Finding {
    /// Severity.
    pub severity: Severity,
    /// Short stable code (`"SLOW_LLM_P95"`, `"RETRY_HOTSPOT"`, …).
    pub code: String,
    /// Human-readable message.
    pub message: String,
    /// Optional analyzer name that produced this finding. Populated
    /// automatically by the registry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analyzer: Option<String>,
    /// Optional span the finding applies to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span_id: Option<SpanId>,
    /// Optional event index in the artifact's event vector.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_index: Option<usize>,
    /// Free-form structured context (counts, percentiles, etc.).
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub context: serde_json::Value,
}

impl Finding {
    /// Construct an info-severity finding.
    pub fn info(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(Severity::Info, code, message)
    }
    /// Construct a warning-severity finding.
    pub fn warn(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(Severity::Warning, code, message)
    }
    /// Construct an error-severity finding.
    pub fn error(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(Severity::Error, code, message)
    }

    fn new(severity: Severity, code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            severity,
            code: code.into(),
            message: message.into(),
            analyzer: None,
            span_id: None,
            event_index: None,
            context: serde_json::Value::Null,
        }
    }

    /// Attach a span ID.
    pub fn with_span(mut self, span: SpanId) -> Self {
        self.span_id = Some(span);
        self
    }

    /// Attach an event-vector index.
    pub fn with_event_index(mut self, idx: usize) -> Self {
        self.event_index = Some(idx);
        self
    }

    /// Attach structured context.
    pub fn with_context(mut self, ctx: serde_json::Value) -> Self {
        self.context = ctx;
        self
    }
}

/// Context handed to every analyzer.
///
/// Owns shared, pre-computed work (currently just a [`ReplayIndex`])
/// so a registry of analyzers doesn't re-build the index N times. New
/// shared state can be added here without breaking the [`Analyzer`]
/// trait.
#[derive(Debug)]
pub struct AnalyzerCtx<'a> {
    /// The artifact under analysis.
    pub artifact: &'a ReplayArtifact,
    /// A built index over the artifact.
    pub index: &'a ReplayIndex,
}

/// The analyzer trait. Implement to produce findings from a trace.
///
/// Trait is intentionally object-safe: it can be stored as
/// `Box<dyn Analyzer>` in a registry. Analyzers must be `Send + Sync`
/// so registries can be shared across threads if needed.
pub trait Analyzer: Send + Sync + std::fmt::Debug {
    /// Short, stable name. Surfaced in [`Finding::analyzer`] and
    /// usable as a stable key for runtime configuration.
    fn name(&self) -> &'static str;

    /// Short one-line description shown in `reflara analyze --list`.
    fn description(&self) -> &'static str {
        "(no description)"
    }

    /// Run the analyzer against the context. Must not panic; return
    /// findings, or an empty vector if nothing was wrong.
    fn analyze(&self, ctx: &AnalyzerCtx<'_>) -> Vec<Finding>;
}

/// Aggregate result of running a registry of analyzers.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AnalyzerReport {
    /// All findings, in the order analyzers ran.
    pub findings: Vec<Finding>,
}

impl AnalyzerReport {
    /// `true` if no findings of `Error` severity are present.
    pub fn is_ok(&self) -> bool {
        !self.findings.iter().any(|f| f.severity == Severity::Error)
    }

    /// Count of findings of a given severity.
    pub fn count(&self, sev: Severity) -> usize {
        self.findings.iter().filter(|f| f.severity == sev).count()
    }

    /// Findings of a given severity.
    pub fn at_severity(&self, sev: Severity) -> impl Iterator<Item = &Finding> {
        self.findings.iter().filter(move |f| f.severity == sev)
    }

    /// Append findings from another report.
    pub fn extend(&mut self, other: AnalyzerReport) {
        self.findings.extend(other.findings);
    }
}
