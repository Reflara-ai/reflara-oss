# Changelog

All notable changes to Reflara OSS are documented here.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/);
versions follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] — 2026-05-19

Initial release of the native core.

### Added

- **`reflara-core`** — Phantom-typed 128-bit IDs (`RunId`, `SpanId`,
  `EventId`), Hybrid Logical Clock backed by a single `AtomicU64`,
  BLAKE3 hashing with canonical-JSON support, framed bincode codec
  with CRC32 + magic-byte integrity check, typed `CoreError`.
- **`reflara-events`** — Canonical event schema with 19 variants
  matching the existing TypeScript and Python SDK formats. Typed
  `EventBuilder` with optional HLC for monotonic ordering. Bounded
  `EventStream` with FIFO eviction.
- **`reflara-replay`** — Self-describing replay artifact format
  (magic `NRT1`, versioned, content-addressed). Encode/decode with
  optional zstd compression. `Timeline` traversal with span-tree
  ancestors/descendants and per-kind latency stats.
- **`reflara-validate`** — Integrity, structural, and lifecycle
  validators. Returns a structured `Report` rather than a single
  pass/fail so callers can see every problem.
- **`reflara-index`** — Composite local index: span → events, kind →
  events, sorted time-range, event-ID → index. Build at ~22 M
  events/sec; ~8.5 ns ID lookups.
- **`reflara-diff-lite`** — Public-safe structural diff between two
  artifacts (aggregate counts, span add/remove, per-kind histogram
  delta, token/cost deltas). Semantic / causal diffing intentionally
  stays in the hosted product.
- **`reflara-cli-core` + `cli`** — `reflara init / validate /
  replay inspect|export|stats|walk / diff / benchmark / doctor`.
  `--json` toggle for machine-readable output.
- **PyO3 Python bindings** (`reflara_native`) with `abi3-py39` for
  a single wheel across Python 3.9–3.13.
- **napi-rs Node bindings** producing a `.node` addon.
- **Criterion benchmarks** for the foundation, replay, and index
  layers, with reproducible numbers documented in
  `docs/BENCHMARK_RESULTS.md`.
- **JSON Schemas** for `TraceEvent` and `ReplayArtifact` under
  `schemas/`.
- **Documentation**: `OSS_ARCHITECTURE.md`, `OSS_BOUNDARY.md`,
  `PERFORMANCE_PLAN.md`, `PUBLIC_ROADMAP.md`, `BENCHMARK_RESULTS.md`.

### Performance baselines

- BLAKE3 1 MiB: 4.55 GiB/s
- HLC tick: ~32 ns
- Index build: ~22 M events/sec
- Index lookup by event ID: ~8.5 ns

See [docs/BENCHMARK_RESULTS.md](docs/BENCHMARK_RESULTS.md).
