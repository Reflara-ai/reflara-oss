# Performance Plan

Reflara OSS is built with performance as a first-class concern,
but only where it's *measured*. This document is the rolling list of
known hot paths, their current numbers, and concrete steps to make
them faster.

The rule is simple: **no performance claim without a benchmark, and
no optimization without a before/after measurement.**

## Measurement environment

All numbers below come from `cargo bench` in the `--release` profile
with `lto = "thin"`, `codegen-units = 1`, on a modern x86_64 Linux
workstation. The benches live in `benchmarks/benches/` and you can
reproduce them locally:

```bash
cargo bench -p reflara-benchmarks --bench core_bench
cargo bench -p reflara-benchmarks --bench replay_bench
cargo bench -p reflara-benchmarks --bench index_bench
```

## Current numbers

### Foundation layer

| Operation                      | Result                       |
|--------------------------------|------------------------------|
| `Id::random()` (RunId)         | ~660 ns                      |
| `Id` ↔ hex string round-trip   | ~78 ns                       |
| BLAKE3, 64 B                   | ~73 ns (834 MiB/s)           |
| BLAKE3, 1 KiB                  | ~894 ns (1.07 GiB/s)         |
| BLAKE3, 64 KiB                 | ~12.8 µs (4.77 GiB/s)        |
| BLAKE3, 1 MiB                  | ~214 µs (4.55 GiB/s)         |
| BLAKE3 streaming (4 × 256 KiB) | ~215 µs (no-op overhead ~0)  |
| HLC `tick()` (single thread)   | ~32 ns                       |

### Replay layer

| Operation                   | Throughput              |
|-----------------------------|-------------------------|
| `encode` (zstd, 1 k events) | ~230–250 k events/s     |
| `decode` (zstd, 1 k events) | ~230 k events/s         |
| `hash_events`               | ~350 k events/s         |
| `validate`                  | ~370 k events/s         |

### Index layer

| Operation                      | Result                       |
|--------------------------------|------------------------------|
| `ReplayIndex::build` (10 k)    | ~437 µs (22.8 M events/s)    |
| `ReplayIndex::build` (50 k)    | ~4.94 ms (10.1 M events/s)   |
| Index lookup by event ID       | ~8.5 ns                      |
| Index `find_by_kind` (slice)   | ~1.7 ns                      |
| Index time-range binary search | ~27 ns                       |

## Hot paths

The encode/decode path is the only path with a known asymmetry vs.
the rest of the stack. The reason is that the artifact frame body is
JSON, not bincode, because `#[serde(flatten)]` on `TraceEvent.payload`
is incompatible with the bincode-serde adapter. JSON parsing is
inherently allocation-heavy.

## Planned optimizations

Listed in priority order. Each item has a target win and the rough
implementation plan. Anything without a target win does not get done.

### 1. Custom-derive a flat bincode codec for `TraceEvent`

**Target: 5–10× decode throughput.**

Today: JSON. After: a manual `bincode::Encode`/`Decode` impl that
expands the `#[serde(flatten)]` payload inline. The serde JSON path
remains for SDK interop, but the replay body becomes bincode.

Estimated work: 1 week. Need: a small `EventDerive` macro that
generates the codec from the existing enum.

### 2. Streaming decode, lazy materialization

**Target: O(1) memory peak for `inspect` and `walk --limit N`.**

Today: the reader allocates a `Vec<TraceEvent>` for the entire
artifact before returning. After: a `FrameStream` that yields one
event at a time, with an opt-in "load all" call for the cases where
we actually need a `Vec`.

Estimated work: 3 days, mostly in `reader.rs`. The CLI commands that
already operate on prefixes (`inspect --preview N`, `walk --limit N`)
become near-instant on large artifacts.

### 3. Per-shard parallel hashing

**Target: 2–3× `hash_events` throughput on multi-core machines.**

Today: single-threaded streaming. After: split the event vector into
shards, BLAKE3 each shard, then BLAKE3 the concatenated digests.
BLAKE3 supports this natively via `update_rayon` once `rayon` is
enabled.

The catch: this changes the bit pattern of the hash. We'd ship the
new hashing version under a flag bit in the artifact header and
honour both readers for one major release before flipping.

### 4. Mmap-backed reader

**Target: zero-copy decode of artifacts > 100 MB.**

Today: `std::fs::read` into a `Vec<u8>`. After: `memmap2::Mmap` over
the file with zero-copy slicing through the header, frame region,
and trailer. The dep is already in `reflara-replay/Cargo.toml`.

### 5. Compact ID type

**Target: 50% memory reduction for events.**

Today: `Id<K>` is 16 bytes. The PhantomData carries no runtime cost
but the deserializer accepts either a 32-char hex string or a 16-byte
sequence — we always emit hex on the wire. Compressing the in-memory
form to a `u64` is possible only if we narrow the ID space; not
recommended for the public OSS schema.

Holding the line on 128-bit IDs and instead optimizing the JSON
parser is preferable to compromising the schema.

## Anti-goals

- **No SIMD JSON parser.** `simd-json` is fast but adds ~2 MB of
  generated code per architecture and complicates the build matrix
  for the Python wheel. Item #1 (custom bincode) removes the need.
- **No global allocator swap.** `mimalloc`/`jemalloc` adds platform
  matrix complexity for marginal wins on traces that fit in L3.
- **No "fast mode" that skips validation.** The integrity guarantees
  are part of the artifact's value proposition.

## Measurement workflow

When you ship a perf change:

1. Run the relevant bench *before* your change and pin the numbers in
   the PR description.
2. Apply your change.
3. Run the same bench. Pin the new numbers.
4. If you can't beat the baseline by ≥10%, revert.
5. Update the table in this file as part of the same PR.
