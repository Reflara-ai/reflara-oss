# Format Compatibility & Stability

The `.nrt` replay artifact format and the canonical `TraceEvent`
schema are designed to be **stable**. You can write an artifact today
and read it three months from now with a newer build of `reflara`,
or with a different SDK, without surprises.

This document records what we guarantee, what we don't, and how we
handle changes.

## Versioning

The wire format is governed by a single number:
[`reflara_core::SCHEMA_VERSION`](../crates/reflara-core/src/version.rs).

- **Current version:** `1`
- **Bumped on:** any change that alters the bit pattern of the
  on-disk artifact, the JSON shape of `TraceEvent`, or the semantics
  of existing fields.

## What's guaranteed within a major version

For all `v1.x` builds of Reflara OSS:

1. **Round-trip stability.** A `.nrt` file written by v1.x reads
   back identically (same content hash) in any other v1.x build.
2. **Forward compatibility for additive changes.** New event kinds,
   new payload fields, new analyzer codes, and new finding codes
   are additive. Older readers receive new fields in the per-event
   `metadata` map and ignore unknown event kinds.
3. **Integrity guarantees.** Magic bytes (`NRT1` / `NRTE`), CRC32,
   and BLAKE3 content hashes are recomputed and verified by every
   reader.
4. **CLI command shapes.** Existing CLI command names, flag names,
   and `--json` output keys are stable for the major version.

## What's NOT guaranteed

- **Cross-major upgrades.** A v2.x build is allowed to refuse v1.x
  files (and will return `CoreError::UnsupportedVersion`). Migration
  tooling will ship alongside the bump.
- **Benchmark numbers.** Performance baselines in
  [BENCHMARK_RESULTS.md](BENCHMARK_RESULTS.md) are tracked but may
  change. Significant regressions block releases; improvements are
  always welcome.
- **Crate-internal API surface.** `pub` items in the crates that
  aren't re-exported from the top-level prelude may move between
  modules. Stick to the documented public API.

## Adding an event variant

The procedure is in [OSS_ARCHITECTURE.md](OSS_ARCHITECTURE.md#adding-an-event-variant).
The short version:

1. Add the variant to the Rust enum + JSON schema + TypeScript types
   + Python events module.
2. Add a builder helper.
3. Update [CHANGELOG.md](../CHANGELOG.md).
4. Add a round-trip test.
5. Bump `SCHEMA_VERSION` only if you broke existing wire format
   (most additions don't).

## Golden fixtures

A small set of known-good artifacts lives in
[`tests/fixtures/`](../tests/fixtures/). Every release runs the
fixtures through `decode → validate → encode → decode` round-trip
and asserts the content hashes match the recorded values. If a PR
changes the on-disk format, the fixtures must be regenerated and
the change documented in the changelog.

## Importing from other formats

The `reflara-import` crate translates external logs into `.nrt`
artifacts. It guarantees structural correctness but does not
guarantee a stable mapping from external formats — provider APIs
evolve, and our importers track them on a best-effort basis.

If an importer can't represent a feature of the source format
losslessly, the unmapped fields land in the event's `metadata`
map, never silently dropped.

## Reporting a compat issue

If a Reflara build refuses to load a file produced by an earlier
Reflara build, that's a bug we want to hear about. Open an issue
with:

1. The build versions of the producer and the consumer.
2. A minimal `.nrt` file that triggers the error.
3. The full error message.
