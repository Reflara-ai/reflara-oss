# OSS / Hosted Boundary

Reflara is split into two repositories: this open-source toolkit
(`reflara-oss`) and a private, hosted product (the cloud platform).
This document records exactly what lives where and why.

## Why the split exists

The OSS toolkit is meant to be *useful even without the hosted
product*. A developer should be able to:

1. Install the SDK, instrument an agent, and produce a replay
   artifact entirely offline.
2. Inspect, validate, diff, and benchmark that artifact with the CLI.
3. Build their own tooling on top of canonical schemas.

The hosted product layers on capabilities that require either
significant continuous engineering investment (CI mission validation,
replay branching) or proprietary intelligence (causal attribution,
provider degradation detection). Those stay private to protect the
commercial roadmap.

## What lives in this repo (PUBLIC)

| Surface                  | Crate / Path                                  |
|--------------------------|-----------------------------------------------|
| Canonical event schema   | `crates/reflara-events`                      |
| Replay artifact format   | `crates/reflara-replay`                      |
| Integrity / lifecycle validation | `crates/reflara-validate`            |
| Local indexing primitives| `crates/reflara-index`                       |
| Public-safe structural diff | `crates/reflara-diff-lite`                |
| CLI commands & binary    | `crates/reflara-cli-core` + `cli/`           |
| Python bindings          | `bindings/python` (`reflara_native` import)  |
| Node bindings            | `bindings/node`                               |
| Python SDK               | `sdk/reflara`                                |
| TypeScript SDK           | `sdk/typescript`                              |
| Examples                 | `sdk/examples`                                |
| Benchmarks               | `benchmarks`                                  |

## What stays private (HOSTED)

| Surface                              | Reason                                   |
|--------------------------------------|-------------------------------------------|
| Replay Studio (visual UI)            | Continuous product investment             |
| Replay branching + override          | Premium workflow, paid tier               |
| Differential / causal replay         | Proprietary attribution engine            |
| Anomaly detection overlays           | Statistical models trained on hosted data |
| Mission validation (CI regression)   | Paid CI gate, requires fixture infra      |
| Provider intelligence + auto-fallback | Operational data feedback loop           |
| Multi-tenant dashboard, RBAC, billing| Commercial / governance layer             |
| Hosted persistence / search infra    | Operational + monetization                |
| Cloud workflow orchestration         | Enterprise feature set                    |

## Boundary policy

Boundary-shifting changes require a deliberate decision: every PR
that adds a new capability has to answer "does this belong here, or
in the hosted product?" The rules:

- **Public** if it's *useful offline*. Validating a replay file is
  useful offline. Diffing two artifacts structurally is useful
  offline.
- **Hosted** if it requires continuous backend infrastructure, hosted
  intelligence, or paid workflows. Branching a replay against
  override fixtures is a hosted feature. Statistical anomaly overlays
  trained on hosted data are a hosted feature.

When in doubt, prefer keeping it hosted and revisit later. It's much
easier to release a feature to OSS than to take it back.

## Carve-outs in the OSS code

A few subsystems sit close to the boundary and have a deliberately
reduced public scope:

- `reflara-diff-lite` is **lite**: it diffs aggregate shape and
  per-kind histograms only. Semantic / causal diffing remains
  private.
- `reflara-index` is a single-file local index. Distributed
  search-grade indexing — the hosted operational search infra — is
  private.
- The CLI's `benchmark` command runs a few synthetic loads. The
  hosted `Mission` engine, which runs versioned CI regression
  benchmarks against fixture baselines, is private.

These carve-outs are tested but feature-gated by *capability*, not by
feature flag. The OSS code never imports the private code, full stop.

## How we keep the boundary tight

1. The two repos are physically separate. The OSS repo does not have
   a build dependency on any private package or container.
2. PRs that touch boundary-sensitive crates require a CODEOWNERS
   review from a maintainer who knows both sides.
3. Each release of the OSS toolkit is built from a clean checkout
   with no environment variables, secrets, or substitutions.

## If you're a contributor

You don't have to think about any of this. If you're working on the
OSS toolkit, you can assume:

- Every dep you `use` is open-source.
- Every test passes in a vanilla `cargo test --workspace`.
- The hosted product does not run in CI for this repo.

If you propose a feature that obviously belongs in the hosted product
(branching, CI gates, etc.), maintainers will redirect you toward
the OSS-appropriate version (e.g., "we won't take CI gates, but we'd
love a `reflara validate --strict` flag that aborts on warnings").
