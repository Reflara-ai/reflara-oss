//! Bundled analyzers. Each one is small, public-safe, and only uses
//! aggregates / counts / durations — never semantic content.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use reflara_core::SpanId;
use reflara_events::{EventKind, EventPayload};

use crate::types::{Analyzer, AnalyzerCtx, Finding};

/// Flags `llm.end` events whose latency is unusually high relative
/// to the run's own median. We use median × multiplier rather than
/// p95 × multiplier because the outlier itself dominates the p95
/// when N is small, hiding the very thing we want to catch.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlowLlmCalls {
    /// Absolute threshold in milliseconds; if `Some`, used instead of
    /// the run-relative multiplier.
    pub absolute_ms: Option<u64>,
    /// Multiplier over the run's own median latency. Default 5.0.
    pub median_multiplier: f64,
    /// Minimum count of `llm.end` events for the analyzer to run.
    pub min_samples: usize,
}

impl Default for SlowLlmCalls {
    fn default() -> Self {
        Self {
            absolute_ms: None,
            median_multiplier: 5.0,
            min_samples: 3,
        }
    }
}

impl Analyzer for SlowLlmCalls {
    fn name(&self) -> &'static str {
        "slow_llm_calls"
    }
    fn description(&self) -> &'static str {
        "Flag llm.end events whose latency is well above the run's own median"
    }
    fn analyze(&self, ctx: &AnalyzerCtx<'_>) -> Vec<Finding> {
        let mut latencies: Vec<u64> = ctx
            .artifact
            .events
            .iter()
            .filter_map(|e| match &e.payload {
                EventPayload::LlmEnd(p) => Some(p.latency_ms),
                _ => None,
            })
            .collect();
        if latencies.len() < self.min_samples {
            return Vec::new();
        }
        latencies.sort_unstable();
        let median = percentile_ms(&latencies, 50);
        let threshold = self
            .absolute_ms
            .unwrap_or_else(|| ((median as f64) * self.median_multiplier) as u64)
            .max(1);

        let mut out = Vec::new();
        for (idx, evt) in ctx.artifact.events.iter().enumerate() {
            if let EventPayload::LlmEnd(p) = &evt.payload {
                if p.latency_ms > threshold {
                    out.push(
                        Finding::warn(
                            "SLOW_LLM",
                            format!(
                                "llm.end on model `{}` took {} ms (threshold {} ms)",
                                p.model, p.latency_ms, threshold
                            ),
                        )
                        .with_span(evt.span_id)
                        .with_event_index(idx)
                        .with_context(serde_json::json!({
                            "latency_ms": p.latency_ms,
                            "threshold_ms": threshold,
                            "model": p.model,
                            "provider": p.provider.name(),
                            "median_ms": median,
                            "multiplier": self.median_multiplier,
                        })),
                    );
                }
            }
        }
        out
    }
}

/// Flags spans with many retry events.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RetryHotspots {
    /// Minimum retry count for a span to be flagged.
    pub min_retries: u32,
}

impl Default for RetryHotspots {
    fn default() -> Self {
        Self { min_retries: 3 }
    }
}

impl Analyzer for RetryHotspots {
    fn name(&self) -> &'static str {
        "retry_hotspots"
    }
    fn description(&self) -> &'static str {
        "Flag spans with an unusually high number of retry events"
    }
    fn analyze(&self, ctx: &AnalyzerCtx<'_>) -> Vec<Finding> {
        let mut by_span: HashMap<SpanId, u32> = HashMap::new();
        let mut total_backoff: HashMap<SpanId, u64> = HashMap::new();
        for evt in &ctx.artifact.events {
            if evt.kind() == EventKind::Retry {
                *by_span.entry(evt.span_id).or_insert(0) += 1;
                if let EventPayload::Retry(p) = &evt.payload {
                    *total_backoff.entry(evt.span_id).or_insert(0) += p.backoff_ms as u64;
                }
            }
        }
        by_span
            .into_iter()
            .filter(|(_, count)| *count >= self.min_retries)
            .map(|(span, count)| {
                Finding::warn(
                    "RETRY_HOTSPOT",
                    format!("span retried {count} times"),
                )
                .with_span(span)
                .with_context(serde_json::json!({
                    "retry_count": count,
                    "total_backoff_ms": total_backoff.get(&span).copied().unwrap_or(0),
                }))
            })
            .collect()
    }
}

/// Flags `llm.end` events whose cost is more than `multiplier` times
/// the run's mean LLM cost. Only emits findings when at least three
/// `llm.end` events exist.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CostOutliers {
    /// Multiplier over mean cost. Default 3.0.
    pub multiplier: f64,
    /// Minimum number of `llm.end` events.
    pub min_samples: usize,
}

impl Default for CostOutliers {
    fn default() -> Self {
        Self {
            multiplier: 3.0,
            min_samples: 3,
        }
    }
}

impl Analyzer for CostOutliers {
    fn name(&self) -> &'static str {
        "cost_outliers"
    }
    fn description(&self) -> &'static str {
        "Flag llm.end events whose cost is well above the run's mean"
    }
    fn analyze(&self, ctx: &AnalyzerCtx<'_>) -> Vec<Finding> {
        let costs: Vec<f64> = ctx
            .artifact
            .events
            .iter()
            .filter_map(|e| match &e.payload {
                EventPayload::LlmEnd(p) => Some(p.cost_usd),
                _ => None,
            })
            .collect();
        if costs.len() < self.min_samples {
            return Vec::new();
        }
        let mean = costs.iter().sum::<f64>() / costs.len() as f64;
        if mean <= 0.0 {
            return Vec::new();
        }
        let threshold = mean * self.multiplier;
        let mut out = Vec::new();
        for (idx, evt) in ctx.artifact.events.iter().enumerate() {
            if let EventPayload::LlmEnd(p) = &evt.payload {
                if p.cost_usd > threshold {
                    out.push(
                        Finding::info(
                            "COST_OUTLIER",
                            format!(
                                "llm.end on model `{}` cost ${:.6} (mean ${:.6})",
                                p.model, p.cost_usd, mean
                            ),
                        )
                        .with_span(evt.span_id)
                        .with_event_index(idx)
                        .with_context(serde_json::json!({
                            "cost_usd": p.cost_usd,
                            "mean_cost_usd": mean,
                            "threshold_usd": threshold,
                            "model": p.model,
                            "provider": p.provider.name(),
                        })),
                    );
                }
            }
        }
        out
    }
}

/// Emits a single finding with the trace's overall error rate. If the
/// rate exceeds `error_threshold` (default 10%) the finding's severity
/// escalates to `Error`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ErrorRate {
    /// Fraction of events that must be `error` events to escalate to
    /// `Error` severity. Default 0.10.
    pub error_threshold: f64,
}

impl Default for ErrorRate {
    fn default() -> Self {
        Self {
            error_threshold: 0.10,
        }
    }
}

impl Analyzer for ErrorRate {
    fn name(&self) -> &'static str {
        "error_rate"
    }
    fn description(&self) -> &'static str {
        "Report the trace's overall error rate; escalate to Error if it exceeds a threshold"
    }
    fn analyze(&self, ctx: &AnalyzerCtx<'_>) -> Vec<Finding> {
        let total = ctx.artifact.events.len();
        if total == 0 {
            return Vec::new();
        }
        let error_count = ctx.index.find_by_kind(EventKind::Error).len();
        let rate = error_count as f64 / total as f64;
        let context = serde_json::json!({
            "total_events": total,
            "error_events": error_count,
            "error_rate": rate,
        });
        let f = if rate >= self.error_threshold {
            Finding::error(
                "ERROR_RATE_HIGH",
                format!(
                    "{}/{} events are errors ({:.1}%)",
                    error_count,
                    total,
                    rate * 100.0
                ),
            )
        } else if error_count > 0 {
            Finding::warn(
                "ERROR_RATE",
                format!(
                    "{}/{} events are errors ({:.1}%)",
                    error_count,
                    total,
                    rate * 100.0
                ),
            )
        } else {
            Finding::info("ERROR_RATE_ZERO", "no error events in this trace")
        };
        vec![f.with_context(context)]
    }
}

/// Flags any single span whose total duration exceeds a fraction of
/// the run's wall-clock duration. Useful for spotting "one of these
/// spans is doing all the work" cases without needing critical-path
/// analysis.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LongRunningSpan {
    /// Minimum fraction of run duration a span must consume. Default 0.5.
    pub fraction_threshold: f64,
}

impl Default for LongRunningSpan {
    fn default() -> Self {
        Self {
            fraction_threshold: 0.5,
        }
    }
}

impl Analyzer for LongRunningSpan {
    fn name(&self) -> &'static str {
        "long_running_span"
    }
    fn description(&self) -> &'static str {
        "Flag spans that consume an unusually large fraction of the run's wall-clock duration"
    }
    fn analyze(&self, ctx: &AnalyzerCtx<'_>) -> Vec<Finding> {
        let run_duration = ctx
            .artifact
            .header
            .ended_at_ns
            .saturating_sub(ctx.artifact.header.started_at_ns);
        if run_duration == 0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (span_id, indices) in ctx.index.spans.by_span.iter() {
            if indices.len() < 2 {
                continue;
            }
            let first = ctx.artifact.events[indices[0] as usize].timestamp_ns;
            let last = ctx.artifact.events[indices[indices.len() - 1] as usize].timestamp_ns;
            let span_duration = last.saturating_sub(first);
            let fraction = span_duration as f64 / run_duration as f64;
            if fraction >= self.fraction_threshold {
                out.push(
                    Finding::warn(
                        "LONG_RUNNING_SPAN",
                        format!(
                            "span consumed {:.1}% of run wall-clock duration",
                            fraction * 100.0
                        ),
                    )
                    .with_span(*span_id)
                    .with_context(serde_json::json!({
                        "span_duration_ns": span_duration,
                        "run_duration_ns": run_duration,
                        "fraction": fraction,
                    })),
                );
            }
        }
        out
    }
}

fn percentile_ms(sorted: &[u64], pct: u8) -> u64 {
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
    use reflara_events::{FinishReason, ProviderKind, RunStatus};
    use reflara_index::ReplayIndex;
    use reflara_replay::ReplayArtifact;

    fn artifact_with_llm_latencies(latencies_ms: &[u64]) -> ReplayArtifact {
        let trace_id = RunId::random();
        let ctx = EventContext::new(trace_id, Id::random());
        let b = EventBuilder::new(&ctx);
        let mut events = vec![b.agent_start("a", None)];
        for (i, latency) in latencies_ms.iter().enumerate() {
            let mut start = b.llm_start(ProviderKind::parse("openai"), "gpt-4");
            let started_at_ns = (i as u64 + 1) * 1_000_000;
            start.timestamp_ns = started_at_ns;
            events.push(start);
            let mut end = b.llm_end(
                ProviderKind::parse("openai"),
                "gpt-4",
                "p",
                "r",
                10,
                20,
                0.0001,
                FinishReason::Stop,
                started_at_ns,
            );
            end.timestamp_ns = started_at_ns + latency * 1_000_000;
            end.duration_ns = Some(latency * 1_000_000);
            if let EventPayload::LlmEnd(p) = &mut end.payload {
                p.latency_ms = *latency;
            }
            events.push(end);
        }
        events.push(b.agent_end(RunStatus::Success, None));
        ReplayArtifact::from_events(trace_id, "a", events, serde_json::Value::Null)
    }

    #[test]
    fn slow_llm_flags_only_outliers() {
        let artifact = artifact_with_llm_latencies(&[50, 60, 55, 65, 700]);
        let index = ReplayIndex::build(&artifact);
        let ctx = AnalyzerCtx {
            artifact: &artifact,
            index: &index,
        };
        let findings = SlowLlmCalls::default().analyze(&ctx);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].code, "SLOW_LLM");
    }

    #[test]
    fn slow_llm_respects_min_samples() {
        let artifact = artifact_with_llm_latencies(&[1000, 1000]); // only 2
        let index = ReplayIndex::build(&artifact);
        let ctx = AnalyzerCtx {
            artifact: &artifact,
            index: &index,
        };
        assert!(SlowLlmCalls::default().analyze(&ctx).is_empty());
    }

    #[test]
    fn cost_outliers_detect_one_expensive_call() {
        let trace_id = RunId::random();
        let ctx_event = EventContext::new(trace_id, Id::random());
        let b = EventBuilder::new(&ctx_event);
        let mut events = vec![b.agent_start("a", None)];
        for i in 0..5 {
            let start = b.llm_start(ProviderKind::parse("openai"), "gpt-4");
            let started_at = start.timestamp_ns;
            events.push(start);
            let mut end = b.llm_end(
                ProviderKind::parse("openai"),
                "gpt-4",
                "p",
                "r",
                10,
                20,
                if i == 4 { 1.0 } else { 0.001 },
                FinishReason::Stop,
                started_at,
            );
            if let EventPayload::LlmEnd(p) = &mut end.payload {
                p.cost_usd = if i == 4 { 1.0 } else { 0.001 };
            }
            events.push(end);
        }
        events.push(b.agent_end(RunStatus::Success, None));
        let artifact =
            ReplayArtifact::from_events(trace_id, "a", events, serde_json::Value::Null);
        let index = ReplayIndex::build(&artifact);
        let actx = AnalyzerCtx {
            artifact: &artifact,
            index: &index,
        };
        let findings = CostOutliers::default().analyze(&actx);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].code, "COST_OUTLIER");
    }

    #[test]
    fn retry_hotspots_flag_busy_span() {
        let trace_id = RunId::random();
        let span = Id::random();
        let ctx_event = EventContext::new(trace_id, span);
        let b = EventBuilder::new(&ctx_event);
        let mut events = vec![b.agent_start("a", None)];
        for i in 0..4 {
            events.push(b.retry(i + 1, 5, 100, "rate_limit"));
        }
        events.push(b.agent_end(RunStatus::Success, None));
        let artifact =
            ReplayArtifact::from_events(trace_id, "a", events, serde_json::Value::Null);
        let index = ReplayIndex::build(&artifact);
        let actx = AnalyzerCtx {
            artifact: &artifact,
            index: &index,
        };
        let findings = RetryHotspots::default().analyze(&actx);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].code, "RETRY_HOTSPOT");
    }

    #[test]
    fn error_rate_emits_zero_when_clean() {
        let artifact = artifact_with_llm_latencies(&[50, 60, 70]);
        let index = ReplayIndex::build(&artifact);
        let ctx = AnalyzerCtx {
            artifact: &artifact,
            index: &index,
        };
        let findings = ErrorRate::default().analyze(&ctx);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].code, "ERROR_RATE_ZERO");
    }

    #[test]
    fn error_rate_escalates_when_threshold_exceeded() {
        let trace_id = RunId::random();
        let ctx_event = EventContext::new(trace_id, Id::random());
        let b = EventBuilder::new(&ctx_event);
        let mut events = Vec::new();
        for _ in 0..5 {
            events.push(b.error("RuntimeError", "boom"));
        }
        events.push(b.agent_start("a", None));
        let artifact =
            ReplayArtifact::from_events(trace_id, "a", events, serde_json::Value::Null);
        let index = ReplayIndex::build(&artifact);
        let actx = AnalyzerCtx {
            artifact: &artifact,
            index: &index,
        };
        let findings = ErrorRate::default().analyze(&actx);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].code, "ERROR_RATE_HIGH");
    }
}
