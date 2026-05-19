//! Long-form explanations for finding codes.
//!
//! Surfaced via `reflara explain <CODE>`. Every validator and
//! analyzer in the workspace gets a paragraph here so users can act
//! on findings without having to grep the source.

/// Returns the long-form description for a finding code, or `None`
/// if the code isn't known to this build.
pub fn lookup(code: &str) -> Option<&'static str> {
    match code {
        // ── reflara-validate ─────────────────────────────────────
        "INTEGRITY_HASH_MISMATCH" => Some(
            "The replay artifact's header claims one BLAKE3 content hash, but \
             recomputing the hash over the actual events produces a different \
             value. This means the events were modified after the artifact \
             was written. To fix: re-export the artifact from the original \
             trace, or, if you intentionally edited the events, rebuild the \
             artifact with `ReplayArtifact::from_events` which will compute \
             a fresh hash for you.",
        ),
        "SCHEMA_VERSION_DIFFERENT" => Some(
            "The artifact's schema_version differs from the version this \
             build of reflara understands. The artifact may still load, but \
             unknown fields will round-trip into `metadata` rather than \
             populating their proper variants. Upgrade reflara or re-export \
             with a matching SDK.",
        ),
        "ORDER_NON_MONOTONIC" => Some(
            "Two adjacent events appear out of timestamp order. Most often \
             this means the SDK is emitting events without an HLC and the \
             OS clock stepped backwards. Pass an `Hlc` to `EventBuilder` to \
             guarantee monotonicity across threads.",
        ),
        "PARENT_SPAN_MISSING" => Some(
            "An event references a parent_span_id that has no events of its \
             own. Usually this is a buggy span linker that's writing parent \
             pointers for spans the SDK didn't actually emit. The artifact \
             still loads but the timeline tree will have detached subtrees.",
        ),
        "LIFECYCLE_END_WITHOUT_START" => Some(
            "An *.end event appeared without a matching *.start in the same \
             span. Either the .start was dropped (check your event stream's \
             eviction policy) or the .end was synthesized incorrectly. The \
             trace is usable but per-step duration is unreliable.",
        ),
        "LIFECYCLE_START_WITHOUT_END" => Some(
            "An *.start event was never closed by a matching *.end. This is \
             expected for a trace captured mid-flight; for a finalized trace \
             it usually means the process died before the SDK could flush.",
        ),
        "DUPLICATE_EVENT_ID" => Some(
            "Two events in the trace share an event_id. Event IDs are \
             supposed to be unique — most likely a buggy event builder is \
             re-using an ID, or two parallel collectors merged the same \
             events twice.",
        ),

        // ── reflara-analyzer built-ins ───────────────────────────
        "SLOW_LLM" => Some(
            "An llm.end event is slow relative to the run's own median \
             latency. Tune the threshold by configuring `SlowLlmCalls` with \
             `absolute_ms` or a different `median_multiplier`.",
        ),
        "RETRY_HOTSPOT" => Some(
            "A single span retried more times than the threshold (default 3). \
             Investigate the underlying error category — rate limits, \
             timeouts, and content-filter rejections all surface here.",
        ),
        "COST_OUTLIER" => Some(
            "An llm.end event cost more than the configured multiplier × the \
             run's mean LLM cost. Often points at an unexpectedly large \
             prompt or a model upgrade.",
        ),
        "ERROR_RATE_HIGH" | "ERROR_RATE" | "ERROR_RATE_ZERO" => Some(
            "Trace-level error rate (count of `error` events / total events). \
             Severity escalates to Error past the configured threshold; \
             defaults to 10%.",
        ),
        "LONG_RUNNING_SPAN" => Some(
            "One span consumed an unusually large fraction of the run's \
             total wall-clock duration. Useful for spotting a single step \
             that dominates a workflow without needing the hosted causal-path \
             analysis.",
        ),

        // ── reflara-rules ────────────────────────────────────────
        "RULE_LLM_LATENCY_PCT" => Some(
            "The configured percentile of llm.end latencies exceeded the \
             rule's threshold. Use this for CI-grade hard limits — combine \
             with `severity: error` to fail builds.",
        ),
        "RULE_TOTAL_COST_USD" => Some(
            "Total LLM cost across the run exceeded the rule's threshold. \
             The aggregate sums `cost_usd` across every `llm.end` event.",
        ),
        "RULE_MAX_EVENT_COUNT" => Some(
            "More events of the specified kind than the rule allows. Useful \
             to limit the number of retries, provider switches, or tool calls \
             per trace.",
        ),
        "RULE_REQUIRE_EVENT_KIND" => Some(
            "A required event kind was never seen in this trace. Use it for \
             smoke checks like 'every test trace must include a tool call'.",
        ),
        "RULE_MAX_DURATION" => Some(
            "Total wall-clock duration of the run exceeded the rule's \
             threshold.",
        ),

        // ── reflara-events sanity checks ─────────────────────────
        "EVENT_TRACE_ID_ZERO" | "EVENT_SPAN_ID_ZERO" | "EVENT_TIMESTAMP_ZERO" => Some(
            "An individual event failed `validate_event` because one of its \
             required identifying fields was zero. SDKs reject these at \
             ingest time so they never end up in a trace; if you see one in \
             a replay artifact, the source SDK is buggy.",
        ),

        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_codes_have_explanations() {
        for code in [
            "INTEGRITY_HASH_MISMATCH",
            "SLOW_LLM",
            "RETRY_HOTSPOT",
            "RULE_TOTAL_COST_USD",
        ] {
            assert!(lookup(code).is_some(), "missing explainer for {code}");
        }
    }

    #[test]
    fn unknown_code_returns_none() {
        assert!(lookup("DEFINITELY_NOT_A_REAL_CODE").is_none());
    }
}
