# Why not just logs, or OpenTelemetry?

A reasonable question. Both are great. Here's the trade-off.

## Logs (plaintext / JSON lines)

Logs are excellent at *"I want to find a needle in a haystack at
runtime"*. They are not designed to be:

- **Replayable** — there's no canonical schema you can deterministically
  reconstruct a run from. Two loggers in the same project disagree on
  field names within a week.
- **Content-addressed** — there's no built-in integrity check, so once
  a log is on disk you can't tell if it was tampered with.
- **Lifecycle-aware** — `*.start` / `*.end` symmetry is not enforced;
  you can't run a "did every retrieval complete?" check without
  writing a custom parser per logger.

Reflara artifacts solve those three things specifically. We don't
try to replace your `INFO`/`WARN`/`ERROR` log lines — keep those.

## OpenTelemetry

OTel is closer to what Reflara does, and we like OTel a lot. We
plan an OTLP exporter that turns incoming OTel spans into `.nrt`
artifacts ([roadmap v0.3](PUBLIC_ROADMAP.md)). But the two systems
optimize for different things:

| Concern                              | OTel                                  | Reflara                            |
|--------------------------------------|---------------------------------------|---------------------------------------|
| Wire format stability                | Stable, but flexible (attribute bags) | Tagged enum, strongly typed           |
| Replay semantics                     | Not a primary goal                    | First-class                           |
| Content-addressed artifacts          | No                                    | Yes (BLAKE3, CRC32, magic bytes)      |
| Lifecycle invariants                 | Loose (free-form span events)         | Tight (`*.start` / `*.end` pairs)     |
| AI-agent vocabulary                  | Has to be re-invented per project     | Canonical: llm, tool, retrieval, retry|
| Offline replay tooling               | None native                           | CLI: inspect/validate/diff/analyze    |
| Distributed tracing                  | First-class (spans, traces, baggage)  | Local-first, no propagation layer     |
| Provider/tool/retry concepts         | Custom span attributes                | Native event kinds                    |

The short version: OTel optimizes for *aggregating telemetry from
many services*. Reflara optimizes for *being able to replay one
agent's run from a sealed file three months later, without any of
the services that produced it being online*.

## When to use which

- **You want to debug a production agent execution offline.** Use
  Reflara.
- **You want to compute SLOs over millions of requests.** Use OTel +
  a backend like Tempo / Honeycomb / Datadog.
- **You want both.** Run Reflara alongside OTel — the SDKs
  co-exist by design.

## What about Langfuse / LangSmith / Arize / Helicone?

Those are hosted products in the same neighborhood, and they're
great. The functional overlap is real on the "instrument my agent"
side; the divergence shows up on the *artifact* side:

- They store traces in a hosted store, queryable from a dashboard.
  Loss of access = loss of debuggability.
- Reflara artifacts are local, self-describing, content-addressed
  files. You can email one to a colleague and it works without
  network.

We don't argue you should drop those tools. We argue that *the
artifact format and the offline tooling around it* should be open
infrastructure, not vendor-locked.
