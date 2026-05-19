# Plugins & Extensibility

Reflara OSS exposes three extension points. Each is intentionally
small, single-purpose, and public-safe — they let you grow the tool
without re-implementing the trace format.

| Extension point      | Trait                            | Use when…                                       |
|----------------------|----------------------------------|--------------------------------------------------|
| Validator            | `reflara_validate::Validator`   | You want an offline correctness check.           |
| Analyzer             | `reflara_analyzer::Analyzer`    | You want to flag patterns in a trace.            |
| Rule (declarative)   | `reflara_rules::Rule`           | You want CI gates from a JSON spec.              |

The boundary stays public-safe because all three only see what's in
the artifact and the canonical schema — no hosted state, no causal
inference, no statistics trained on data you don't have.

## Validators

A `Validator` answers *"does this artifact violate a structural
invariant?"*. Use one when the check is binary, deterministic, and
local.

```rust
use reflara_validate::{Validator, ValidatorRegistry, Finding, Severity};
use reflara_replay::ReplayArtifact;

#[derive(Debug)]
struct RequireAgentName;
impl Validator for RequireAgentName {
    fn name(&self) -> &'static str { "require_agent_name" }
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

let mut reg = ValidatorRegistry::with_builtins();
reg.register(Box::new(RequireAgentName));
let report = reg.run(&artifact);
```

## Analyzers

An `Analyzer` answers *"is anything interesting going on here?"*. Use
one when the check looks at aggregates, percentiles, or distributions
rather than hard invariants.

```rust
use reflara_analyzer::{Analyzer, AnalyzerCtx, AnalyzerRegistry, Finding};

#[derive(Debug)]
struct ManySpans;
impl Analyzer for ManySpans {
    fn name(&self) -> &'static str { "many_spans" }
    fn analyze(&self, ctx: &AnalyzerCtx<'_>) -> Vec<Finding> {
        let n = ctx.index.spans.by_span.len();
        if n > 100 {
            vec![Finding::warn("MANY_SPANS", format!("trace has {n} spans"))]
        } else {
            vec![]
        }
    }
}

let mut reg = AnalyzerRegistry::with_builtins();
reg.register(Box::new(ManySpans));
let report = reg.run(&artifact);
```

The `AnalyzerCtx` already includes a built `ReplayIndex`, so you
don't pay the build cost per analyzer.

## Built-in analyzers

| Name               | What it flags                                                 |
|--------------------|---------------------------------------------------------------|
| `slow_llm_calls`   | `llm.end` events well above the run's median latency.         |
| `retry_hotspots`   | Spans with too many retry events.                             |
| `cost_outliers`    | `llm.end` events well above the run's mean cost.              |
| `error_rate`       | Trace-level error rate; escalates past a configurable threshold. |
| `long_running_span`| Any span consuming a large fraction of run duration.          |

Run them from the CLI:

```bash
reflara analyze hello.nrt
```

## Rules (declarative)

A `Rule` is a tiny JSON spec — perfect for CI gates.

```json
{
  "name": "ci-gate",
  "rules": [
    { "type": "total_cost_usd", "threshold_usd": 0.50, "severity": "error" },
    { "type": "max_event_count", "kind": "retry", "max": 5, "severity": "warning" },
    { "type": "llm_latency_percentile", "percentile": 95, "threshold_ms": 2000, "severity": "warning" },
    { "type": "require_event_kind", "kind": "agent.end", "severity": "error" },
    { "type": "max_duration_ms", "threshold_ms": 30000, "severity": "warning" }
  ]
}
```

Run with:

```bash
reflara check hello.nrt --rules rules.json
```

A non-zero exit code means at least one rule with `error` severity
tripped — wire that into your CI to fail the build.

## Importers

Already-recorded logs become `.nrt` artifacts via the importers in
[`reflara-import`](../crates/reflara-import/). Supported sources:

- canonical TraceEvent JSONL
- OpenAI chat-completion JSON dumps (one per line)
- Anthropic Messages-API dumps (one per line)

CLI:

```bash
reflara import jsonl       events.jsonl   out.nrt
reflara import openai-log  openai.jsonl   out.nrt
reflara import anthropic-log anthropic.jsonl out.nrt
```

Adding a new importer is mechanical: implement a free function that
returns a `ReplayArtifact`, following the shape of
[`crates/reflara-import/src/jsonl.rs`](../crates/reflara-import/src/jsonl.rs).

## What does *not* go here

Pluggable surfaces are how we keep the OSS toolkit growing without
expanding into hosted territory. The following capabilities live in
the hosted product on purpose, and pull requests adding them to OSS
will be redirected — see [docs/OSS_BOUNDARY.md](OSS_BOUNDARY.md):

- Semantic / causal analyzers (LLM-output comparison, divergence
  attribution)
- Anomaly models trained on hosted data
- Provider degradation detection driven by operational feedback
- Replay branching, mission CI fixture management, multi-tenant
  workflows
- Hosted persistence, distributed search, RBAC, billing

If your idea looks like one of those, it probably belongs in the
hosted product. If you're unsure, open an issue and tag it `boundary`
— we'll help you find the OSS-shaped alternative.

## Stability

The plugin traits and the canonical event schema are versioned
together by `reflara_core::SCHEMA_VERSION`. Breaking changes to
either trigger a version bump and a row in
[CHANGELOG.md](../CHANGELOG.md). Minor additions (new analyzer kinds,
new finding codes, new built-in analyzers) ship as additive changes
within the same major version.
