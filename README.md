# Reflara OSS

**Local execution tracing + replay for autonomous AI developers.**

Capture every step of your AI agent's execution. Replay it offline.
Validate, diff, and benchmark it without a network connection.

```bash
cargo install reflara-cli           # CLI: reflara --help
pip install reflara                 # Python SDK
npm install @reflara/sdk            # TypeScript SDK
```

```python
import reflara
reflara.init()                      # auto-patches OpenAI, Anthropic, LangChain, ...

# Every LLM call from this point on is traced.
```

Reflara OSS is the open-source nucleus of the Reflara platform:
SDKs, a fast Rust native core, a canonical event schema, a local
replay artifact format, and a CLI. The hosted product
([reflara.dev](https://reflara.dev)) adds Replay Studio, branching,
mission validation, and causal attribution — those stay private.

---

## What's in this repo

| Path | Description |
|------|-------------|
| [`crates/reflara-core/`](crates/reflara-core/) | Foundational types: IDs, timestamps, hashes, codecs |
| [`crates/reflara-events/`](crates/reflara-events/) | Canonical event schema (every SDK speaks this) |
| [`crates/reflara-replay/`](crates/reflara-replay/) | Replay artifact format + timeline traversal |
| [`crates/reflara-validate/`](crates/reflara-validate/) | Schema, integrity, and lifecycle validation (+ pluggable `Validator` trait) |
| [`crates/reflara-index/`](crates/reflara-index/) | Local indexing + query primitives |
| [`crates/reflara-diff-lite/`](crates/reflara-diff-lite/) | Public-safe structural diff |
| [`crates/reflara-analyzer/`](crates/reflara-analyzer/) | Pluggable offline analyzers with 5 built-ins |
| [`crates/reflara-rules/`](crates/reflara-rules/) | Declarative rule engine for local CI gates |
| [`crates/reflara-import/`](crates/reflara-import/) | JSONL + OpenAI/Anthropic log → `.nrt` importers |
| [`crates/reflara-cli-core/`](crates/reflara-cli-core/) | Shared CLI command implementations |
| [`cli/`](cli/) | The `reflara` command-line binary |
| [`bindings/python/`](bindings/python/) | PyO3 Python bindings (`reflara_native`) |
| [`bindings/node/`](bindings/node/) | napi-rs Node bindings (`@reflara/native`) |
| [`benchmarks/`](benchmarks/) | Criterion microbenchmarks |
| [`tests/fixtures/`](tests/fixtures/) | Golden replay artifacts + expected metadata |
| [`sdk/reflara/`](sdk/reflara/) | Python SDK (+ `notebook` helper for Jupyter) |
| [`sdk/typescript/`](sdk/typescript/) | TypeScript SDK |
| [`sdk/examples/`](sdk/examples/) | Runnable quickstart examples |

For the strict public/private split see [OSS_BOUNDARY.md](docs/OSS_BOUNDARY.md). \
For the extension model (validators, analyzers, rules, importers) see [PLUGINS.md](docs/PLUGINS.md). \
For "why not just logs or OTel?" see [WHY_NOT_LOGS_OR_OTEL.md](docs/WHY_NOT_LOGS_OR_OTEL.md).

---

## Quickstart — CLI

```bash
# 1. install
cargo install --path cli

# 2. scaffold an example trace
reflara init ./demo
cd demo

# 3. inspect / validate / diff / stats
reflara replay inspect hello.nrt
reflara validate hello.nrt           # add --strict to fail on warnings
reflara replay stats hello.nrt
reflara diff hello.nrt hello-2.nrt

# 4. local search + slice
reflara replay grep hello.nrt --kind llm.end --limit 10
reflara replay head hello.nrt -n 5
reflara replay tail hello.nrt -n 5

# 5. plugin surfaces
reflara analyze hello.nrt            # built-in analyzers
reflara check hello.nrt --rules rules.json   # declarative rule pack
reflara explain SLOW_LLM             # long-form finding doc

# 6. importers
reflara import jsonl events.jsonl         out.nrt
reflara import openai-log openai.jsonl    out.nrt
reflara import anthropic-log anthropic.jsonl out.nrt

# 7. micro-benchmark the local build
reflara benchmark
```

Sample `reflara replay stats hello.nrt`:

```
18 events across 1 spans, total duration 0 ms

kind                      count    mean_ms     p50_ms     p95_ms     p99_ms
──────────────────────────────────────────────────────────────────────────
llm.end                       8          0          0          0          0
```

The CLI takes `--json` globally for machine-readable output.

---

## Quickstart — Python

```bash
pip install reflara
```

```python
import reflara
reflara.init(api_key="nr_your_key_here")

import openai
client = openai.OpenAI()
response = client.chat.completions.create(
    model="gpt-4o",
    messages=[{"role": "user", "content": "Hello!"}],
)
```

Manual spans:

```python
@reflara.trace_agent(name="support")
async def support_agent(query: str):
    return await call_llm(query)

@reflara.trace_step("retrieval", kind="retrieval")
async def retrieve_docs(q: str):
    ...
```

Flush before exit:

```python
reflara.flush()
```

### Native primitives (advanced)

```python
import reflara_native

# Generate IDs
run_id = reflara_native.new_run_id()    # 32-char hex

# Decode a replay artifact directly
artifact = reflara_native.read_artifact("hello.nrt")
print(artifact["header"]["agent_name"], len(artifact["events"]))

# Validate
report = reflara_native.validate_bytes(open("hello.nrt", "rb").read())
assert not any(f["severity"] == "error" for f in report["findings"])
```

---

## Quickstart — TypeScript

```bash
npm install @reflara/sdk
```

```typescript
import { NeurouteClient } from "@reflara/sdk";
const client = new NeurouteClient({ baseUrl: "http://localhost:3002" });

const run = await client.submitRun({
  project_id: "proj_abc",
  nodes: [{ kind: "llm_inference", label: "Summarize", model_name: "gpt-4o" }],
});
console.log("Run ID:", run.run_id);
```

Real-time streaming:

```typescript
import { NeurouteStream } from "@reflara/sdk";
const stream = new NeurouteStream({ channels: ["events", "graph", "metrics"] }).connect();
stream.on("graph", (envelope) => console.log("graph:", envelope.data));
```

---

## Performance

Measured on an `x86_64-linux` workstation with `--release` profile:

| Operation                          | Throughput                  |
|------------------------------------|-----------------------------|
| BLAKE3, 1 MiB buffer               | ~4.5 GiB/s                  |
| HLC `tick()` (single thread)       | ~32 ns                      |
| ID generation (`Id::random()`)     | ~660 ns                     |
| Replay decode (zstd, JSON frames)  | ~230 k events/s             |
| Replay encode (zstd, JSON frames)  | ~250 k events/s (see PERFORMANCE_PLAN.md) |
| `hash_events`                      | ~350 k events/s             |
| `validate`                         | ~370 k events/s             |
| `ReplayIndex::build`               | ~22 M events/s              |
| Index lookup by event ID           | ~8.5 ns                     |
| Index kind filter                  | ~1.7 ns (slice access)      |
| Index time-range (binary search)   | ~27 ns                      |

Run them yourself:

```bash
cargo bench -p reflara-benchmarks --bench core_bench
cargo bench -p reflara-benchmarks --bench replay_bench
cargo bench -p reflara-benchmarks --bench index_bench
```

See [docs/PERFORMANCE_PLAN.md](docs/PERFORMANCE_PLAN.md) for the
roadmap of measured wins planned for the encode/decode path.

---

## Self-hosting

The Python and TypeScript SDKs both accept a `base_url` so you can
point them at a self-hosted runtime. The OSS toolkit (CLI, native
core, bindings) works fully offline — you never need to phone home
for replay inspection, validation, or diffing.

---

## What's in the hosted product

The hosted product at [reflara.dev](https://reflara.dev) layers on:

- **Replay Studio** — interactive visual replay of agent executions
- **Branching + diffing** — fork a replay, override a step, compare outcomes
- **Anomaly detection** — statistical anomaly overlays on traces
- **Mission validation** — CI-integrated regression gates for AI workflows
- **Provider intelligence** — degradation detection, automatic fallback routing
- **Causality engine** — root-cause attribution for agent failures
- **Multi-tenant dashboard** — workspaces, projects, environments, RBAC

These are intentionally *not* in this repo; see [docs/OSS_BOUNDARY.md](docs/OSS_BOUNDARY.md).

---

## Development

```bash
# Build everything
cargo build --workspace

# Run all tests
cargo test --workspace

# Just the CLI
cargo build -p reflara-cli --release
./target/release/reflara --help
```

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

MIT — see [LICENSE](LICENSE).
