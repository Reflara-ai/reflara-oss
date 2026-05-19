# @reflara/sdk

TypeScript SDK for the Reflara distributed AI runtime.

## Install

```bash
npm install @reflara/sdk
```

## Usage

### HTTP client

```typescript
import { NeurouteClient } from "@reflara/sdk";

const client = new NeurouteClient({
  baseUrl: "http://localhost:3002",  // runtimed process
  token: "nr_...",                  // optional API key
  timeoutMs: 30_000,
});

// Submit a new DAG execution
const run = await client.submitRun({
  project_id: "proj_abc",
  nodes: [
    { kind: "llm_inference", label: "Summarize", model_name: "gpt-4o" },
    { kind: "tool_call", label: "WebSearch" },
  ],
  edges: [{ source: "Summarize", target: "WebSearch" }],
});

// Metrics
const metrics = await client.getMetrics();

// Topology
const topology = await client.getTopology();
```

### WebSocket streaming

```typescript
import { NeurouteStream } from "@reflara/sdk";

const stream = new NeurouteStream({
  channels: ["events", "graph", "metrics"],
  baseUrl: "ws://localhost:3002",
}).connect();

stream.on("graph", (envelope) => {
  console.log("graph update:", envelope.data);
});

// Async iteration
for await (const envelope of stream.iter("events")) {
  console.log(envelope.data);
  if (envelope.data.kind === "run_complete") break;
}

// Wait for a specific event
const completion = await stream.nextEvent(
  "graph",
  (env) => env.data.kind === "run_complete"
);
```

## API reference

See [docs.reflara.dev/sdk/typescript](https://docs.reflara.dev/sdk/typescript) for the full API reference.

## License

MIT
