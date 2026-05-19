//! Declarative rule engine for local Reflara trace checks.
//!
//! A [`Rule`] is a tiny declarative spec: "p95 of `llm.end` durations
//! must be under 5000 ms", "total cost must be under $0.50", "more
//! than 3 retry events on any single span is an error".
//!
//! Rules layer cleanly on top of [`reflara_analyzer`]: at load time
//! they become a single dynamic [`Analyzer`] that emits findings as
//! the rules trip.
//!
//! # Why programmatic, not YAML?
//!
//! YAML rule files are easy to *write* but hard to compose. The
//! programmatic form ships a stable Rust API that downstream tools
//! (a YAML loader, a CLI flag parser, a custom DSL) can target
//! without coupling the rule semantics to any one surface. A YAML
//! loader is one of the planned downstream tools — see
//! [`docs/PUBLIC_ROADMAP.md`].

#![forbid(unsafe_code)]
#![deny(rust_2018_idioms)]
#![warn(missing_docs)]

use serde::{Deserialize, Serialize};

use reflara_analyzer::{Analyzer, AnalyzerCtx, Finding};
use reflara_diff_lite::Aggregate;
use reflara_events::{EventKind, EventPayload};

/// Built-in rules.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Rule {
    /// "p<percentile> of `llm.end` latencies must be ≤ `threshold_ms`."
    LlmLatencyPercentile {
        /// 50, 95, 99, ...
        percentile: u8,
        /// Threshold in milliseconds.
        threshold_ms: u64,
        /// Severity emitted when the rule trips.
        severity: RuleSeverity,
    },
    /// "Total LLM cost across the run must be ≤ `threshold_usd`."
    TotalCostUsd {
        /// Maximum allowed USD spend (as a float).
        threshold_usd: f64,
        /// Severity.
        severity: RuleSeverity,
    },
    /// "At most `max` events of a given kind."
    MaxEventCount {
        /// Event kind to count.
        kind: EventKind,
        /// Maximum allowed occurrences.
        max: u64,
        /// Severity.
        severity: RuleSeverity,
    },
    /// "At least one event of a given kind must be present."
    RequireEventKind {
        /// Kind that must exist.
        kind: EventKind,
        /// Severity.
        severity: RuleSeverity,
    },
    /// "Total wall-clock duration must be ≤ `threshold_ms`."
    MaxDurationMs {
        /// Maximum allowed duration in milliseconds.
        threshold_ms: u64,
        /// Severity.
        severity: RuleSeverity,
    },
}

/// Severity to emit when a rule trips.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuleSeverity {
    /// Advisory.
    Info,
    /// Warning.
    Warning,
    /// Blocking error.
    Error,
}

impl From<RuleSeverity> for reflara_analyzer::Severity {
    fn from(s: RuleSeverity) -> Self {
        match s {
            RuleSeverity::Info => reflara_analyzer::Severity::Info,
            RuleSeverity::Warning => reflara_analyzer::Severity::Warning,
            RuleSeverity::Error => reflara_analyzer::Severity::Error,
        }
    }
}

/// Pack of rules. Loadable from JSON (and later YAML) by downstream
/// tools.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RulePack {
    /// Optional name to identify this pack in findings (e.g. "ci-gate").
    #[serde(default)]
    pub name: String,
    /// The rules themselves.
    pub rules: Vec<Rule>,
}

impl RulePack {
    /// Construct from a list of rules.
    pub fn new(rules: impl IntoIterator<Item = Rule>) -> Self {
        Self {
            name: String::new(),
            rules: rules.into_iter().collect(),
        }
    }

    /// Load from a JSON string.
    pub fn from_json(s: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(s)
    }

    /// Number of rules.
    pub fn len(&self) -> usize {
        self.rules.len()
    }

    /// `true` if no rules.
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }
}

/// Wrap a [`RulePack`] as an [`Analyzer`] so it slots into any
/// analyzer registry.
#[derive(Debug)]
pub struct RuleAnalyzer {
    pack: RulePack,
}

impl RuleAnalyzer {
    /// Construct from a rule pack.
    pub fn new(pack: RulePack) -> Self {
        Self { pack }
    }
}

impl Analyzer for RuleAnalyzer {
    fn name(&self) -> &'static str {
        "rules"
    }

    fn description(&self) -> &'static str {
        "Evaluate a declarative rule pack against the trace"
    }

    fn analyze(&self, ctx: &AnalyzerCtx<'_>) -> Vec<Finding> {
        let agg = Aggregate::of(ctx.artifact);
        let mut out = Vec::new();
        for rule in &self.pack.rules {
            if let Some(finding) = evaluate(rule, ctx, &agg) {
                out.push(finding);
            }
        }
        out
    }
}

fn evaluate(rule: &Rule, ctx: &AnalyzerCtx<'_>, agg: &Aggregate) -> Option<Finding> {
    match rule {
        Rule::LlmLatencyPercentile {
            percentile,
            threshold_ms,
            severity,
        } => {
            let mut lats: Vec<u64> = ctx
                .artifact
                .events
                .iter()
                .filter_map(|e| match &e.payload {
                    EventPayload::LlmEnd(p) => Some(p.latency_ms),
                    _ => None,
                })
                .collect();
            if lats.is_empty() {
                return None;
            }
            lats.sort_unstable();
            let p = percentile_of(&lats, *percentile);
            if p > *threshold_ms {
                Some(finding(
                    *severity,
                    "RULE_LLM_LATENCY_PCT",
                    format!(
                        "p{} of llm.end latencies = {} ms (threshold {} ms)",
                        percentile, p, threshold_ms
                    ),
                    serde_json::json!({
                        "rule": rule,
                        "observed_ms": p,
                        "threshold_ms": threshold_ms,
                    }),
                ))
            } else {
                None
            }
        }
        Rule::TotalCostUsd {
            threshold_usd,
            severity,
        } => {
            let observed = agg.cost_micros as f64 / 1_000_000.0;
            if observed > *threshold_usd {
                Some(finding(
                    *severity,
                    "RULE_TOTAL_COST_USD",
                    format!(
                        "total LLM cost ${:.6} > threshold ${:.6}",
                        observed, threshold_usd
                    ),
                    serde_json::json!({
                        "rule": rule,
                        "observed_usd": observed,
                        "threshold_usd": threshold_usd,
                    }),
                ))
            } else {
                None
            }
        }
        Rule::MaxEventCount {
            kind,
            max,
            severity,
        } => {
            let count = ctx.index.find_by_kind(*kind).len() as u64;
            if count > *max {
                Some(finding(
                    *severity,
                    "RULE_MAX_EVENT_COUNT",
                    format!(
                        "{} events of kind {} (max {})",
                        count,
                        kind.as_wire(),
                        max
                    ),
                    serde_json::json!({
                        "rule": rule,
                        "observed": count,
                        "threshold": max,
                    }),
                ))
            } else {
                None
            }
        }
        Rule::RequireEventKind { kind, severity } => {
            let count = ctx.index.find_by_kind(*kind).len();
            if count == 0 {
                Some(finding(
                    *severity,
                    "RULE_REQUIRE_EVENT_KIND",
                    format!("required event kind {} is missing", kind.as_wire()),
                    serde_json::json!({
                        "rule": rule,
                    }),
                ))
            } else {
                None
            }
        }
        Rule::MaxDurationMs {
            threshold_ms,
            severity,
        } => {
            let observed = agg.duration_ns / 1_000_000;
            if observed > *threshold_ms {
                Some(finding(
                    *severity,
                    "RULE_MAX_DURATION",
                    format!(
                        "run duration {} ms > threshold {} ms",
                        observed, threshold_ms
                    ),
                    serde_json::json!({
                        "rule": rule,
                        "observed_ms": observed,
                        "threshold_ms": threshold_ms,
                    }),
                ))
            } else {
                None
            }
        }
    }
}

fn finding(
    sev: RuleSeverity,
    code: &str,
    message: String,
    context: serde_json::Value,
) -> Finding {
    let f = Finding {
        severity: sev.into(),
        code: code.to_string(),
        message,
        analyzer: Some("rules".to_string()),
        span_id: None,
        event_index: None,
        context,
    };
    f
}

fn percentile_of(sorted: &[u64], pct: u8) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let pct = pct.min(100) as f64 / 100.0;
    let idx = ((sorted.len() as f64 - 1.0) * pct).round() as usize;
    sorted[idx]
}

#[cfg(test)]
mod tests {
    use super::*;
    use reflara_core::{Id, RunId};
    use reflara_events::builder::{EventBuilder, EventContext};
    use reflara_events::{FinishReason, ProviderKind};
    use reflara_index::ReplayIndex;
    use reflara_replay::ReplayArtifact;

    fn artifact_with_costs(costs: &[f64]) -> ReplayArtifact {
        let trace_id = RunId::random();
        let ctx = EventContext::new(trace_id, Id::random());
        let b = EventBuilder::new(&ctx);
        let mut events = vec![b.agent_start("a", None)];
        for cost in costs {
            let start = b.llm_start(ProviderKind::parse("openai"), "gpt-4");
            let started = start.timestamp_ns;
            events.push(start);
            let mut end = b.llm_end(
                ProviderKind::parse("openai"),
                "gpt-4",
                "p",
                "r",
                10,
                20,
                *cost,
                FinishReason::Stop,
                started,
            );
            if let EventPayload::LlmEnd(p) = &mut end.payload {
                p.cost_usd = *cost;
            }
            events.push(end);
        }
        events.push(b.agent_end(reflara_events::RunStatus::Success, None));
        ReplayArtifact::from_events(trace_id, "a", events, serde_json::Value::Null)
    }

    #[test]
    fn total_cost_rule_trips() {
        let artifact = artifact_with_costs(&[0.10, 0.20, 0.30]);
        let pack = RulePack::new([Rule::TotalCostUsd {
            threshold_usd: 0.50,
            severity: RuleSeverity::Error,
        }]);
        let index = ReplayIndex::build(&artifact);
        let ctx = AnalyzerCtx {
            artifact: &artifact,
            index: &index,
        };
        let findings = RuleAnalyzer::new(pack).analyze(&ctx);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].code, "RULE_TOTAL_COST_USD");
    }

    #[test]
    fn total_cost_rule_passes_when_under_threshold() {
        let artifact = artifact_with_costs(&[0.01, 0.02]);
        let pack = RulePack::new([Rule::TotalCostUsd {
            threshold_usd: 1.0,
            severity: RuleSeverity::Error,
        }]);
        let index = ReplayIndex::build(&artifact);
        let ctx = AnalyzerCtx {
            artifact: &artifact,
            index: &index,
        };
        assert!(RuleAnalyzer::new(pack).analyze(&ctx).is_empty());
    }

    #[test]
    fn require_event_kind_trips_when_missing() {
        let artifact = artifact_with_costs(&[0.0]);
        let pack = RulePack::new([Rule::RequireEventKind {
            kind: EventKind::ToolStart,
            severity: RuleSeverity::Warning,
        }]);
        let index = ReplayIndex::build(&artifact);
        let ctx = AnalyzerCtx {
            artifact: &artifact,
            index: &index,
        };
        let findings = RuleAnalyzer::new(pack).analyze(&ctx);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].code, "RULE_REQUIRE_EVENT_KIND");
    }

    #[test]
    fn max_event_count_trips_when_too_many() {
        let artifact = artifact_with_costs(&[0.0, 0.0, 0.0, 0.0]);
        let pack = RulePack::new([Rule::MaxEventCount {
            kind: EventKind::LlmEnd,
            max: 2,
            severity: RuleSeverity::Error,
        }]);
        let index = ReplayIndex::build(&artifact);
        let ctx = AnalyzerCtx {
            artifact: &artifact,
            index: &index,
        };
        let findings = RuleAnalyzer::new(pack).analyze(&ctx);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].code, "RULE_MAX_EVENT_COUNT");
    }

    #[test]
    fn rule_pack_round_trips_through_json() {
        let pack = RulePack {
            name: "ci-gate".into(),
            rules: vec![
                Rule::TotalCostUsd {
                    threshold_usd: 0.10,
                    severity: RuleSeverity::Error,
                },
                Rule::LlmLatencyPercentile {
                    percentile: 95,
                    threshold_ms: 2000,
                    severity: RuleSeverity::Warning,
                },
            ],
        };
        let s = serde_json::to_string(&pack).unwrap();
        let back = RulePack::from_json(&s).unwrap();
        assert_eq!(back.rules.len(), 2);
        assert_eq!(back.name, "ci-gate");
    }
}
