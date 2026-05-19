// ─── Reflara TypeScript SDK — Type definitions ──────────────────────────────

export type RunStatus =
  | "pending"
  | "running"
  | "checkpointing"
  | "completed"
  | "failed"
  | "cancelled";

export type NodeKind =
  | "llm_inference"
  | "tool_call"
  | "orchestration"
  | "memory_op"
  | "edge_relay"
  | "sandbox_exec"
  | "wasm_exec"
  | "internal";

export type NodePriority = "low" | "normal" | "high" | "critical";

// ── Run management ────────────────────────────────────────────────────────────

export interface NodeDefinition {
  id?: string;
  kind: NodeKind;
  label: string;
  provider?: string;
  model_name?: string;
  priority?: NodePriority;
  max_attempts?: number;
  attributes?: Record<string, unknown>;
}

export interface EdgeDefinition {
  source: string;
  target: string;
}

export interface SubmitRunRequest {
  project_id: string;
  nodes: NodeDefinition[];
  edges?: EdgeDefinition[];
  attributes?: Record<string, unknown>;
}

export interface RunRecord {
  run_id: string;
  project_id: string;
  started_hlc: number;
  checkpoint_seq: number;
  span_count: number;
}

export interface RunListResponse {
  run_ids: string[];
  count: number;
}

// ── Graph ─────────────────────────────────────────────────────────────────────

export interface GraphNode {
  id: string;
  run_id: string;
  kind: NodeKind;
  label: string;
  provider?: string;
  model_name?: string;
  started_at: string;
  completed_at?: string;
  latency_ms?: number;
  token_count?: number;
  status: string;
  attributes: unknown;
}

export interface GraphEdge {
  id: string;
  run_id: string;
  source: string;
  target: string;
  kind: string;
  attributes: unknown;
}

export interface GraphSummary {
  run_id?: string;
  node_count: number;
  edge_count: number;
  failure_count: number;
  retry_count: number;
  total_latency_ms: number;
  total_tokens: number;
}

export interface GraphResponse {
  run_id: string;
  events_applied: number;
  snapshot_used: boolean;
  at_lsn: number;
  summary: GraphSummary;
}

// ── Spans ─────────────────────────────────────────────────────────────────────

export interface SpanRecord {
  span_id: string;
  run_id: string;
  parent_span_id?: string;
  origin_node: number;
  kind: string;
  status: "active" | "completed" | "failed" | "cancelled";
  wall_started_at: string;
  wall_completed_at?: string;
  latency_ms?: number;
  attributes: Record<string, unknown>;
}

export interface SpansResponse {
  run_id: string;
  count: number;
  spans: SpanRecord[];
}

// ── Metrics ───────────────────────────────────────────────────────────────────

export interface KernelStats {
  node_id: number;
  active_runs: number;
  active_spans: number;
  total_spans: number;
  in_flight: number;
  max_in_flight: number;
  subscriber_count: number;
  cancel_tree_size: number;
}

export interface MetricsSnapshot {
  kernel: KernelStats;
  runtime: {
    tasks_submitted: number;
    tasks_cancelled: number;
    subscriber_count: number;
    subscriber_peak: number;
    peer_count: number;
    events_received_remote: number;
    hydrations_completed: number;
    task_queue_depth: number;
    task_latency_p99_ns: number;
    task_latency_p50_ns: number;
    propagation_p99_ns: number;
    propagation_p50_ns: number;
    events_published: number;
    events_dropped: number;
  };
  gateway: {
    ws_subscribers_total: number;
    ws_events: number;
    ws_metrics: number;
    ws_topology: number;
    ws_scheduler: number;
    ws_anomaly: number;
    ws_spans: number;
    ws_propagation: number;
    ws_graph: number;
    ws_replay: number;
    ws_inspector: number;
  };
  collected_at_ms: number;
}

// ── Topology ──────────────────────────────────────────────────────────────────

export interface TopologyNode {
  id: string;
  kind: string;
  region?: string;
  metadata: Record<string, unknown>;
}

export interface LatencyEntry {
  from: string;
  to: string;
  ewma_ms: number;
  sample_count: number;
}

export interface TopologySnapshot {
  node_count: number;
  edge_count: number;
  nodes: TopologyNode[];
  latency_entries: LatencyEntry[];
  collected_at_ms: number;
}

// ── Replay ────────────────────────────────────────────────────────────────────

export interface ReplayInfoResponse {
  run_id: string;
  total_frames: number;
  at_lsn: number;
  events_applied: number;
  snapshot_used: boolean;
}

// ── Gateway subscription ──────────────────────────────────────────────────────

export type GatewayChannel =
  | "events" | "metrics" | "topology" | "scheduler"
  | "anomaly" | "spans" | "propagation" | "replay" | "graph" | "inspector";

export interface GatewayEnvelope<T = unknown> {
  ch: GatewayChannel | "pong" | "error" | "welcome" | "lag" | "encoding_ack" | "snapshot_ack";
  seq: number;
  run_id?: string;
  data: T;
}

export type GatewayEventHandler<T = unknown> = (envelope: GatewayEnvelope<T>) => void;

// ── Auth ──────────────────────────────────────────────────────────────────────

export interface TokenPair {
  access_token: string;
  refresh_token: string;
  expires_in: number;
}

// ── Error ─────────────────────────────────────────────────────────────────────

export class NeurouteError extends Error {
  constructor(
    message: string,
    public readonly statusCode?: number,
    public readonly body?: unknown
  ) {
    super(message);
    this.name = "NeurouteError";
  }
}
