# Reflara OSS — Architecture

This document explains the layering, invariants, and contracts of the
Reflara open-source toolkit. It exists so that contributors can
understand the system without reading every crate's source first.

## Layering

```
┌──────────────────────────────────────────────────────────┐
│                          SDKs                             │
│  sdk/reflara (Python)   sdk/typescript                  │
└──────────────────────────────────────────────────────────┘
                          │  (uses)
                          ▼
┌──────────────────────────────────────────────────────────┐
│                    bindings (FFI)                         │
│  bindings/python (PyO3)    bindings/node (napi-rs)       │
└──────────────────────────────────────────────────────────┘
                          │
                          ▼
┌──────────────────────────────────────────────────────────┐
│                       cli, cli-core                       │
└──────────────────────────────────────────────────────────┘
                          │
                          ▼
┌──────────────────────────────────────────────────────────┐
│   diff-lite     index     validate     replay            │
└──────────────────────────────────────────────────────────┘
                          │
                          ▼
┌──────────────────────────────────────────────────────────┐
│                       events                             │
└──────────────────────────────────────────────────────────┘
                          │
                          ▼
┌──────────────────────────────────────────────────────────┐
│                        core                              │
│  IDs, timestamps, HLC, hashes, codecs, errors            │
└──────────────────────────────────────────────────────────┘
```

The arrows point upward: every crate only depends on crates strictly
below it. No back-edges. This is enforced by `Cargo.toml` and
periodically by inspecting the dependency graph.

## Crates

### `reflara-core`

Zero domain knowledge. Provides:

- `Id<K>` — phantom-typed 128-bit identifier. `RunId`, `SpanId`,
  `EventId` are aliases. Serializes as 32-char lowercase hex.
- `Hlc` — Hybrid Logical Clock backed by a single `AtomicU64`.
  Strictly monotonic, lock-free. `tick()` ~32 ns on a warm core.
- `Timestamp` — nanosecond wall-clock wrapper.
- `ContentHash` — 32-byte BLAKE3 digest with `of_json` for canonical
  hashing of JSON values.
- `codec` — bincode + framing header (magic + version + flags + CRC32)
  with streaming reader/writer. JSON helpers re-exported.
- `error::CoreError` — typed error enum every crate wraps.
- `SCHEMA_VERSION` — bumped on every wire-format break.

Hard rule: **no optional features, no heavy deps**. The bottom of the
stack stays small so every other crate inherits a small bottom.

### `reflara-events`

The canonical event schema. Mirrors `sdk/typescript/src/types.ts` and
`sdk/reflara/_events.py` 1:1.

- `TraceEvent { event_id, trace_id, span_id, parent_span_id,
  timestamp_ns, duration_ns?, payload, metadata }`
- `EventPayload` — tagged union over all 19 variants
  (`agent.start`, `llm.end`, `tool.start`, ...)
- `EventBuilder` — typed builder API; with optional HLC for
  strictly-monotonic ordering across threads.
- `EventContext` — `(trace_id, span_id, parent_span_id)`; `.child()`
  forks a new span with the right parent linkage.
- `EventStream` — bounded ring buffer (FIFO eviction) for SDK
  collectors.

Wire format: each event serializes as a JSON object with a `type`
discriminator. The same struct round-trips through bincode in the
framing layer, with `#[serde(flatten)]` falling back to JSON for the
replay artifact body (see the next section).

### `reflara-replay`

The on-disk artifact format.

```
[magic: 4]     "NRT1"
[version: 2]   u16 LE
[flags:   2]   u16 LE (bit 0 = zstd-compressed frames)
[header_len: 4] u32 BE
[header: N]    JSON object
[frame_len: 8] u64 LE
[frames: M]    JSON Vec<TraceEvent> (optionally zstd-compressed)
[trailer:  4]  "NRTE"
[content_hash: 32] BLAKE3 of frames region
[crc32:    4]  CRC32 of everything above
```

The header is JSON so anyone with `jq` can inspect it. The frame body
is JSON for a single reason: `#[serde(flatten)]` on `TraceEvent.payload`
is incompatible with bincode's serde adapter, and the wire-format
compatibility with the existing TS schema is more valuable than a
slightly smaller binary form. The whole vector is zstd-compressed
together so the compression ratio is excellent (typically >10×).

- `ReplayArtifact { header, events }` — fully-loaded artifact.
- `ReplayWriter` / `ReplayReader` — encode/decode bytes or files.
- `Timeline` — span tree + event vector with chronological and
  span-grouped traversal, ancestors/descendants, and per-kind
  latency stats.
- `hash_events` — length-prefixed canonical hash of an event vector.
  The length prefix prevents boundary-shift collisions.

### `reflara-validate`

Three classes of checks:

1. **Integrity** — content-hash match, CRC32 verification (done by
   the reader before any validator runs).
2. **Structural** — monotonic timestamps per artifact, parent spans
   exist, event IDs unique.
3. **Lifecycle** — every `*.start` has a matching `*.end` within the
   same span.

Returns a `Report` with structured `Finding`s (severity + code +
message + optional span/index pointers). Codes are stable strings so
linters can match them.

### `reflara-index`

Three composable indices over an artifact:

- `SpanIndex` — span → event indices.
- `KindIndex` — event kind → event indices.
- `TimeIndex` — sorted `(timestamp, idx)` with binary-search ranges.

`ReplayIndex` composes the three plus a `by_event_id` map and a
`source_hash` for staleness detection. Build is ~22 M events/sec on a
warm core; lookups are ~8.5 ns.

### `reflara-diff-lite`

Structural and aggregate diff between two artifacts. Computes:

- Per-kind histogram delta
- Added/removed span IDs
- Event-count, duration, token, and cost deltas

Intentionally does **not** diff LLM responses semantically. Causal
diffing and divergence root-causing are private-cloud features.

### `reflara-cli-core` / `cli`

`cli-core` contains command implementations as plain Rust functions
that return an `Outcome { text, json, exit_code }`. The `cli` crate
is a thin clap wrapper. The split lets bindings reuse the same
command logic for free.

Commands:

- `reflara init [dir]` — scaffold an example trace.
- `reflara validate <file>` — run validators.
- `reflara replay inspect <file> [--preview N]`
- `reflara replay export <file> [--format json|jsonl]`
- `reflara replay stats <file>`
- `reflara replay walk <file> [--order ...]`
- `reflara diff <a> <b>`
- `reflara benchmark`
- `reflara doctor`

### Bindings

- `bindings/python` — PyO3 0.22 with `abi3-py39` for a single wheel
  across Python 3.9–3.13. Imported as `reflara_native`.
- `bindings/node` — `napi-rs` 2 with `napi6`. Compiled as a `.node`
  addon under `@reflara/native`.

Both bindings cross the FFI boundary using JSON strings for complex
values. Profiling shows JSON conversion is *not* the bottleneck for
realistic trace sizes; hashing and validation in Rust dominate.

## Invariants

1. **IDs are 128 random bits.** They never carry semantic info
   (timestamps, types, sequence numbers). Tests rely on this for
   span-tree construction.
2. **Timestamps are nanoseconds since the Unix epoch.** HLC values
   pack ms in the high 44 bits and a counter in the low 20 bits.
3. **The content hash is canonical.** `hash_events` is length-prefixed
   over JSON-canonicalised events; two artifacts with the same
   events in the same order *always* hash equal regardless of who
   produced them.
4. **The schema version is forward-incompatible.** Loading a v2
   artifact with a v1 reader returns `Err(CoreError::UnsupportedVersion)`.
5. **Validators emit *all* findings.** They never short-circuit. The
   CLI exits non-zero if any error-severity finding exists.

## Adding an event variant

1. Add to `EventKind` (kinds.rs) with the wire-format `#[serde(rename)]`.
2. Add the payload struct in `payload.rs`.
3. Add the variant to `EventPayload`.
4. Add a builder helper to `EventBuilder`.
5. Bump `SCHEMA_VERSION` in `core/src/version.rs`.
6. Update the TS schema (`packages/execution-types/src/trace.ts`)
   and the Python SDK (`sdk/reflara/_events.py`).
7. Add a test that JSON-round-trips the new variant.

## Adding a CLI command

1. Implement it in `crates/reflara-cli-core/src/commands.rs` returning
   an `Outcome`.
2. Add a clap variant to `cli/src/main.rs`.
3. (Optional) Expose it from the Python and Node bindings as a
   one-line wrapper.

## Testing

```
cargo test --workspace          # unit + integration tests
cargo bench -p reflara-benchmarks  # criterion microbenchmarks
```

Every crate ships its own unit tests in `#[cfg(test)] mod tests`.
There are no doctests-as-examples that aren't also unit-tested —
doctests are slow and tend to bit-rot.
