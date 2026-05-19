# Public Roadmap

This is the public roadmap for the Reflara OSS toolkit. Items are
roughly ordered by priority; nothing here is a commitment to a date.

## v0.1 (now)

Initial release of the native core plus extensibility surfaces.

- ✅ `reflara-core` — IDs, HLC, BLAKE3, codecs
- ✅ `reflara-events` — canonical event schema, builder, stream
- ✅ `reflara-replay` — artifact format, timeline, traversal
- ✅ `reflara-validate` — integrity, structural, lifecycle checks + pluggable `Validator` trait
- ✅ `reflara-index` — span/kind/time/by-id indices
- ✅ `reflara-diff-lite` — aggregate + structural diff
- ✅ `reflara-analyzer` — pluggable analyzers + 5 built-ins
- ✅ `reflara-rules` — declarative rule packs (JSON-loadable)
- ✅ `reflara-import` — JSONL + OpenAI/Anthropic chat-log importers
- ✅ `reflara-cli` — `init/validate/analyze/check/explain/diff/replay (inspect|export|stats|walk|grep|head|tail)/import (jsonl|openai-log|anthropic-log)/benchmark/doctor`
- ✅ Python bindings (PyO3, abi3-py39) — exposes validate, analyze, check, import
- ✅ Node bindings (napi-rs) — same surface
- ✅ Python notebook helper (`sdk.reflara.notebook`)
- ✅ Golden fixtures + conformance tests
- ✅ Criterion microbenchmarks

## v0.2

Performance + ergonomics.

- [ ] Custom bincode codec for `TraceEvent` (5–10× decode)
- [ ] Streaming `FrameStream` reader (constant memory for prefix ops)
- [ ] mmap-backed reader (`reflara-replay::reader::mmap`)
- [ ] `reflara replay export --jsonl --filter kind=llm.*`
- [ ] `reflara validate --strict` (warnings become errors)
- [ ] Python wheels on PyPI (`pip install reflara-native`)
- [ ] Prebuilt Node addons on npm (`@reflara/native`)

## v0.3

Authoring + tooling depth.

- [ ] `reflara trace record` — wrap a command and capture its
      traces into an artifact (uses the local SDK).
- [ ] `reflara trace replay` — re-execute a captured trace through
      a mock LLM (deterministic, offline).
- [ ] OpenTelemetry exporter bridge (incoming OTLP → artifact).
- [ ] Multiple SDK languages: Go, Java.
- [ ] Editor integrations: VS Code extension surfacing
      `reflara replay stats` inline.

## v0.4+

Platform deepening.

- [ ] Pluggable storage backends (the artifact format is the
      contract; provide S3 / filesystem implementations).
- [ ] Streaming validation API (validate events as they arrive,
      not after the artifact is sealed).
- [ ] `reflara-bench` — a packaged regression-testing harness
      that's still local-first.

## Non-goals

Listed for clarity, with pointers to where the equivalent capability
lives in the hosted product.

- **Visual replay UI** — Replay Studio (hosted)
- **Replay branching / override** — Branching workflow (hosted)
- **Causal / semantic diff** — Causality engine (hosted)
- **Anomaly detection** — Anomaly overlays (hosted)
- **Multi-tenant collaboration** — Workspaces (hosted)
- **Distributed search** — Hosted indexing infra
- **CI regression mission gates** — Mission validation (hosted)

If a contributor pitches one of these, we'll explain the boundary
and offer the most useful OSS-shaped alternative.
