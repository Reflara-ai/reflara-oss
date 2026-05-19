//! Schema, integrity, and structural validation for Reflara traces.
//!
//! Three kinds of validation live here:
//!
//! 1. **Schema** — does the event have the right fields for its kind?
//! 2. **Integrity** — does the replay artifact's content hash match
//!    its declared hash? Are timestamps monotonic per span? Do parent
//!    spans exist?
//! 3. **Correctness** — does every `*.start` event have a matching
//!    `*.end`? Are tool/agent/llm/retrieval lifecycles consistent?
//!
//! The validator emits a structured `Report` rather than `Result<()>`
//! because most callers want to see *all* the problems at once, not
//! the first one that triggered a short-circuit.

#![forbid(unsafe_code)]
#![deny(rust_2018_idioms)]
#![warn(missing_docs)]

use std::collections::HashMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use reflara_core::SpanId;
use reflara_events::{EventKind, TraceEvent};
use reflara_replay::ReplayArtifact;

/// One validation finding.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Finding {
    /// Severity.
    pub severity: Severity,
    /// Short code identifying the check.
    pub code: String,
    /// Human-readable description.
    pub message: String,
    /// Optional span the finding applies to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span_id: Option<SpanId>,
    /// Optional event index in the artifact's event vector.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event_index: Option<usize>,
}

/// Finding severity.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// Cosmetic / advisory.
    Info,
    /// Probably-incorrect input, but the artifact is usable.
    Warning,
    /// Artifact is structurally invalid.
    Error,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Info => "info",
            Self::Warning => "warn",
            Self::Error => "error",
        })
    }
}

/// Aggregate result of running validators against an artifact.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Report {
    /// Every finding the validators produced.
    pub findings: Vec<Finding>,
}

impl Report {
    /// Count findings of severity ≥ `min`.
    pub fn count_at_least(&self, min: Severity) -> usize {
        self.findings
            .iter()
            .filter(|f| severity_rank(f.severity) >= severity_rank(min))
            .count()
    }

    /// `true` if no findings at error severity were produced.
    pub fn is_ok(&self) -> bool {
        self.count_at_least(Severity::Error) == 0
    }

    /// All findings of a given severity.
    pub fn at_severity(&self, sev: Severity) -> impl Iterator<Item = &Finding> {
        self.findings.iter().filter(move |f| f.severity == sev)
    }
}

fn severity_rank(s: Severity) -> u8 {
    match s {
        Severity::Info => 0,
        Severity::Warning => 1,
        Severity::Error => 2,
    }
}

/// Top-level entry point. Runs every built-in validator against the
/// artifact and returns the aggregated report.
///
/// For pluggable validation (registering your own checks alongside
/// the built-ins), see [`ValidatorRegistry`].
pub fn validate(artifact: &ReplayArtifact) -> Report {
    let mut report = Report::default();
    check_content_hash(artifact, &mut report);
    check_schema_version(artifact, &mut report);
    check_event_ordering(artifact, &mut report);
    check_span_parents(artifact, &mut report);
    check_lifecycle_pairs(artifact, &mut report);
    check_unique_event_ids(artifact, &mut report);
    report
}

/// Pluggable validator. Implement to register a custom check
/// alongside the built-ins.
///
/// Validators run independently and emit zero or more [`Finding`]s
/// each. They must be cheap, idempotent, and `Send + Sync`.
///
/// ```no_run
/// use reflara_validate::{Validator, Finding, Severity};
/// use reflara_replay::ReplayArtifact;
///
/// #[derive(Debug)]
/// struct RequireAgentName;
/// impl Validator for RequireAgentName {
///     fn name(&self) -> &'static str { "require_agent_name" }
///     fn validate(&self, artifact: &ReplayArtifact) -> Vec<Finding> {
///         if artifact.header.agent_name.is_empty() {
///             vec![Finding {
///                 severity: Severity::Warning,
///                 code: "AGENT_NAME_EMPTY".into(),
///                 message: "artifact has no agent_name".into(),
///                 span_id: None,
///                 event_index: None,
///             }]
///         } else {
///             vec![]
///         }
///     }
/// }
/// ```
pub trait Validator: Send + Sync + std::fmt::Debug {
    /// Short, stable name (lowercase_snake_case).
    fn name(&self) -> &'static str;

    /// One-line description.
    fn description(&self) -> &'static str {
        "(no description)"
    }

    /// Run the validator. Must not panic.
    fn validate(&self, artifact: &ReplayArtifact) -> Vec<Finding>;
}

/// Registry of validators (built-ins + user-registered) that runs
/// them all and aggregates the findings.
#[derive(Debug, Default)]
pub struct ValidatorRegistry {
    custom: Vec<Box<dyn Validator>>,
    skip_builtins: bool,
}

impl ValidatorRegistry {
    /// Construct a registry that includes the built-in checks.
    pub fn with_builtins() -> Self {
        Self {
            custom: Vec::new(),
            skip_builtins: false,
        }
    }

    /// Construct a registry that runs *only* user-registered checks.
    /// Useful for testing a single validator in isolation.
    pub fn custom_only() -> Self {
        Self {
            custom: Vec::new(),
            skip_builtins: true,
        }
    }

    /// Register an additional validator.
    pub fn register(&mut self, v: Box<dyn Validator>) -> &mut Self {
        self.custom.push(v);
        self
    }

    /// Names of all custom validators in registration order.
    pub fn custom_names(&self) -> Vec<&'static str> {
        self.custom.iter().map(|v| v.name()).collect()
    }

    /// Run every validator and return the aggregate report.
    pub fn run(&self, artifact: &ReplayArtifact) -> Report {
        let mut report = if self.skip_builtins {
            Report::default()
        } else {
            validate(artifact)
        };
        for v in &self.custom {
            for f in v.validate(artifact) {
                report.findings.push(f);
            }
        }
        report
    }
}

/// Run validation and panic-free serialize to JSON.
pub fn validate_to_json(artifact: &ReplayArtifact) -> String {
    serde_json::to_string_pretty(&validate(artifact)).unwrap_or_else(|_| "{}".to_string())
}

fn check_content_hash(artifact: &ReplayArtifact, report: &mut Report) {
    let computed = reflara_replay::artifact::hash_events(&artifact.events);
    if computed != artifact.header.content_hash {
        report.findings.push(Finding {
            severity: Severity::Error,
            code: "INTEGRITY_HASH_MISMATCH".into(),
            message: format!(
                "header content_hash {} does not match recomputed hash {}",
                artifact.header.content_hash.short(),
                computed.short()
            ),
            span_id: None,
            event_index: None,
        });
    }
}

fn check_schema_version(artifact: &ReplayArtifact, report: &mut Report) {
    if artifact.header.schema_version != reflara_core::SCHEMA_VERSION {
        report.findings.push(Finding {
            severity: Severity::Warning,
            code: "SCHEMA_VERSION_DIFFERENT".into(),
            message: format!(
                "artifact schema version {} differs from validator's expected {}",
                artifact.header.schema_version,
                reflara_core::SCHEMA_VERSION,
            ),
            span_id: None,
            event_index: None,
        });
    }
}

fn check_event_ordering(artifact: &ReplayArtifact, report: &mut Report) {
    let mut last_ts = 0u64;
    let mut last_index = 0usize;
    for (idx, evt) in artifact.events.iter().enumerate() {
        if evt.timestamp_ns < last_ts {
            report.findings.push(Finding {
                severity: Severity::Error,
                code: "ORDER_NON_MONOTONIC".into(),
                message: format!(
                    "event at index {} has timestamp {} earlier than event {} ({})",
                    idx, evt.timestamp_ns, last_index, last_ts
                ),
                span_id: Some(evt.span_id),
                event_index: Some(idx),
            });
        }
        last_ts = evt.timestamp_ns;
        last_index = idx;
    }
}

fn check_span_parents(artifact: &ReplayArtifact, report: &mut Report) {
    let span_ids: std::collections::HashSet<SpanId> =
        artifact.events.iter().map(|e| e.span_id).collect();
    for (idx, evt) in artifact.events.iter().enumerate() {
        if evt.parent_span_id.is_zero() {
            continue;
        }
        if !span_ids.contains(&evt.parent_span_id) {
            report.findings.push(Finding {
                severity: Severity::Warning,
                code: "PARENT_SPAN_MISSING".into(),
                message: format!(
                    "event references parent span {} which has no events",
                    evt.parent_span_id.pretty()
                ),
                span_id: Some(evt.span_id),
                event_index: Some(idx),
            });
        }
    }
}

fn check_lifecycle_pairs(artifact: &ReplayArtifact, report: &mut Report) {
    // Map of (span_id, family) -> start event index, expected end kind.
    let mut open: HashMap<(SpanId, &'static str), usize> = HashMap::new();
    for (idx, evt) in artifact.events.iter().enumerate() {
        match evt.kind() {
            EventKind::AgentStart => {
                open.insert((evt.span_id, "agent"), idx);
            }
            EventKind::AgentEnd => {
                if open.remove(&(evt.span_id, "agent")).is_none() {
                    report.findings.push(Finding {
                        severity: Severity::Warning,
                        code: "LIFECYCLE_END_WITHOUT_START".into(),
                        message: "agent.end without matching agent.start".into(),
                        span_id: Some(evt.span_id),
                        event_index: Some(idx),
                    });
                }
            }
            EventKind::LlmStart => {
                open.insert((evt.span_id, "llm"), idx);
            }
            EventKind::LlmEnd => {
                if open.remove(&(evt.span_id, "llm")).is_none() {
                    report.findings.push(Finding {
                        severity: Severity::Warning,
                        code: "LIFECYCLE_END_WITHOUT_START".into(),
                        message: "llm.end without matching llm.start".into(),
                        span_id: Some(evt.span_id),
                        event_index: Some(idx),
                    });
                }
            }
            EventKind::ToolStart => {
                open.insert((evt.span_id, "tool"), idx);
            }
            EventKind::ToolEnd => {
                if open.remove(&(evt.span_id, "tool")).is_none() {
                    report.findings.push(Finding {
                        severity: Severity::Warning,
                        code: "LIFECYCLE_END_WITHOUT_START".into(),
                        message: "tool.end without matching tool.start".into(),
                        span_id: Some(evt.span_id),
                        event_index: Some(idx),
                    });
                }
            }
            EventKind::RetrievalStart => {
                open.insert((evt.span_id, "retrieval"), idx);
            }
            EventKind::RetrievalEnd => {
                if open.remove(&(evt.span_id, "retrieval")).is_none() {
                    report.findings.push(Finding {
                        severity: Severity::Warning,
                        code: "LIFECYCLE_END_WITHOUT_START".into(),
                        message: "retrieval.end without matching retrieval.start".into(),
                        span_id: Some(evt.span_id),
                        event_index: Some(idx),
                    });
                }
            }
            _ => {}
        }
    }
    for ((span_id, family), idx) in open {
        report.findings.push(Finding {
            severity: Severity::Warning,
            code: "LIFECYCLE_START_WITHOUT_END".into(),
            message: format!("{family}.start without matching {family}.end"),
            span_id: Some(span_id),
            event_index: Some(idx),
        });
    }
}

fn check_unique_event_ids(artifact: &ReplayArtifact, report: &mut Report) {
    let mut seen: ahash::AHashMap<reflara_core::EventId, usize> =
        ahash::AHashMap::with_capacity(artifact.events.len());
    for (idx, evt) in artifact.events.iter().enumerate() {
        if let Some(prev) = seen.insert(evt.event_id, idx) {
            report.findings.push(Finding {
                severity: Severity::Error,
                code: "DUPLICATE_EVENT_ID".into(),
                message: format!(
                    "event ID {} appears at indices {} and {}",
                    evt.event_id.pretty(),
                    prev,
                    idx
                ),
                span_id: Some(evt.span_id),
                event_index: Some(idx),
            });
        }
    }
}

/// Validate a single event in isolation. Used by SDKs to reject
/// malformed events at ingest time before they hit the wire.
pub fn validate_event(event: &TraceEvent) -> Result<(), Finding> {
    if event.trace_id.is_zero() {
        return Err(Finding {
            severity: Severity::Error,
            code: "EVENT_TRACE_ID_ZERO".into(),
            message: "event has zero trace_id".into(),
            span_id: Some(event.span_id),
            event_index: None,
        });
    }
    if event.span_id.is_zero() {
        return Err(Finding {
            severity: Severity::Error,
            code: "EVENT_SPAN_ID_ZERO".into(),
            message: "event has zero span_id".into(),
            span_id: None,
            event_index: None,
        });
    }
    if event.timestamp_ns == 0 {
        return Err(Finding {
            severity: Severity::Error,
            code: "EVENT_TIMESTAMP_ZERO".into(),
            message: "event has zero timestamp_ns".into(),
            span_id: Some(event.span_id),
            event_index: None,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use reflara_core::{Id, RunId};
    use reflara_events::builder::{EventBuilder, EventContext};

    fn good_artifact() -> ReplayArtifact {
        let trace_id = RunId::random();
        let ctx = EventContext::new(trace_id, Id::random());
        let b = EventBuilder::new(&ctx);
        let mut events = vec![
            b.agent_start("a", None),
            b.llm_start(reflara_events::ProviderKind::parse("openai"), "gpt-4"),
        ];
        events.push(b.llm_end(
            reflara_events::ProviderKind::parse("openai"),
            "gpt-4",
            "p",
            "r",
            10,
            20,
            0.0,
            reflara_events::FinishReason::Stop,
            events[1].timestamp_ns,
        ));
        events.push(b.agent_end(reflara_events::RunStatus::Success, None));
        ReplayArtifact::from_events(trace_id, "a", events, serde_json::Value::Null)
    }

    #[test]
    fn good_artifact_passes() {
        let a = good_artifact();
        let r = validate(&a);
        assert!(r.is_ok(), "{:?}", r);
    }

    #[test]
    fn order_violation_is_detected() {
        let mut a = good_artifact();
        a.events.swap(0, 3);
        let r = validate(&a);
        assert!(r.findings.iter().any(|f| f.code == "ORDER_NON_MONOTONIC"));
    }

    #[test]
    fn duplicate_event_id_is_detected() {
        let mut a = good_artifact();
        a.events[1].event_id = a.events[0].event_id;
        let r = validate(&a);
        assert!(r.findings.iter().any(|f| f.code == "DUPLICATE_EVENT_ID"));
    }

    #[test]
    fn hash_mismatch_is_detected() {
        let mut a = good_artifact();
        a.header.content_hash = reflara_core::ContentHash::of(b"wrong");
        let r = validate(&a);
        assert!(r
            .findings
            .iter()
            .any(|f| f.code == "INTEGRITY_HASH_MISMATCH"));
    }

    #[test]
    fn end_without_start_is_detected() {
        let trace_id = RunId::random();
        let ctx = EventContext::new(trace_id, Id::random());
        let b = EventBuilder::new(&ctx);
        let events = vec![b.llm_end(
            reflara_events::ProviderKind::parse("openai"),
            "gpt-4",
            "p",
            "r",
            10,
            20,
            0.0,
            reflara_events::FinishReason::Stop,
            0,
        )];
        let a = ReplayArtifact::from_events(trace_id, "a", events, serde_json::Value::Null);
        let r = validate(&a);
        assert!(r
            .findings
            .iter()
            .any(|f| f.code == "LIFECYCLE_END_WITHOUT_START"));
    }

    #[test]
    fn validate_event_rejects_zero_ids() {
        let mut evt = good_artifact().events.remove(0);
        evt.trace_id = Id::zero();
        assert!(validate_event(&evt).is_err());
    }

    #[derive(Debug)]
    struct RequireAgentName;
    impl Validator for RequireAgentName {
        fn name(&self) -> &'static str {
            "require_agent_name"
        }
        fn validate(&self, artifact: &ReplayArtifact) -> Vec<Finding> {
            if artifact.header.agent_name.is_empty() {
                vec![Finding {
                    severity: Severity::Warning,
                    code: "AGENT_NAME_EMPTY".into(),
                    message: "artifact has no agent_name".into(),
                    span_id: None,
                    event_index: None,
                }]
            } else {
                vec![]
            }
        }
    }

    #[test]
    fn registry_runs_builtins_plus_custom() {
        let a = good_artifact();
        let mut reg = ValidatorRegistry::with_builtins();
        reg.register(Box::new(RequireAgentName));
        let report = reg.run(&a);
        // built-ins should pass, custom should pass (agent_name is "a")
        assert!(report.is_ok());
        // No AGENT_NAME_EMPTY finding because the name is set.
        assert!(!report
            .findings
            .iter()
            .any(|f| f.code == "AGENT_NAME_EMPTY"));
    }

    #[test]
    fn custom_only_skips_builtins() {
        let mut a = good_artifact();
        a.header.agent_name.clear();
        let mut reg = ValidatorRegistry::custom_only();
        reg.register(Box::new(RequireAgentName));
        let report = reg.run(&a);
        assert_eq!(report.findings.len(), 1);
        assert_eq!(report.findings[0].code, "AGENT_NAME_EMPTY");
    }
}
