// ─── Gateway protocol types (mirrors reflara-gateway Rust protocol) ──────────

export type GatewayChannel =
  | "events"
  | "metrics"
  | "topology"
  | "scheduler"
  | "anomaly"
  | "spans"
  | "propagation"
  | "replay"
  | "graph"
  | "inspector";

// ── Client → Server ──────────────────────────────────────────────────────────

export type GatewayClientMsg =
  | { op: "subscribe"; channels: GatewayChannel[]; run_id?: string }
  | { op: "unsubscribe"; channels: GatewayChannel[] }
  | { op: "set_encoding"; binary: boolean }
  | { op: "set_run_filter"; run_id: string | null }
  | { op: "request_snapshot"; channel: GatewayChannel; run_id?: string }
  | { op: "ping" };

// ── Server → Client ──────────────────────────────────────────────────────────

export interface GatewayEnvelope<T = unknown> {
  ch: GatewayChannel | "pong" | "error" | "welcome" | "lag" | "encoding_ack" | "snapshot_ack";
  seq: number;
  run_id?: string;
  data: T;
}

export interface WelcomeData {
  node_id: number;
  version: number;
  available_channels: GatewayChannel[];
  binary_supported: boolean;
}

export interface LagData {
  dropped: number;
  channel: string;
}

// ── Kernel / metrics ─────────────────────────────────────────────────────────

export interface KernelMetrics {
  node_id: number;
  active_runs: number;
  active_spans: number;
  total_spans: number;
  in_flight: number;
  max_in_flight: number;
  subscriber_count: number;
  cancel_tree_size: number;
}

export interface RuntimePerfMetrics {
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
}

export interface MetricsData {
  kernel: KernelMetrics;
  runtime: RuntimePerfMetrics;
  gateway: GatewayMetrics;
  collected_at_ms: number;
  snapshot?: boolean;
}

export interface GatewayMetrics {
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
}

export interface SchedulerData {
  active_runs: number;
  in_flight: number;
  max_in_flight: number;
  active_spans: number;
  load_pct: number;
  cancel_tree_size: number;
  collected_at_ms: number;
  snapshot?: boolean;
}

// ── Inspector ─────────────────────────────────────────────────────────────────

export interface InspectorData {
  node_id: number;
  active_runs: number;
  active_spans: number;
  in_flight: number;
  max_in_flight: number;
  subscriber_count: number;
  tasks_submitted: number;
  tasks_cancelled: number;
  propagation_latency_p99_ns: number;
  queue_wait_p99_ns: number;
  collected_at_ms: number;
  snapshot?: boolean;
}

// ── Kernel events ─────────────────────────────────────────────────────────────

export interface KernelEvent {
  kind: "span_started" | "span_completed" | "span_cancelled" | "run_completed" | "run_cancelled" | "run_checkpointed" | string;
  run_id?: string;
  span_id?: string;
  sequence?: number;
  [key: string]: unknown;
}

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

// ── Graph diffs ───────────────────────────────────────────────────────────────

export type GraphDiffKind =
  | "node_started" | "node_completed" | "node_failed" | "node_cancelled"
  | "edge_created" | "run_started" | "run_complete" | "run_failed" | "checkpoint";

export interface GraphDiffFrame {
  run_id: string;
  seq: number;
  kind: GraphDiffKind;
  node_id?: string;
  node_kind?: string;
  node_label?: string;
  node_status?: string;
  node_latency_ms?: number;
  edge_source?: string;
  edge_target?: string;
  occurred_at_ms: number;
  snapshot?: boolean;
  // Full graph snapshot fields (when snapshot: true)
  nodes?: GraphSnapshotNode[];
  edges?: GraphSnapshotEdge[];
  summary?: GraphSummary;
}

export interface GraphSnapshotNode {
  id: string;
  run_id: string;
  kind: string;
  label: string;
  status: string;
  latency_ms?: number;
  started_at: string;
  completed_at?: string;
}

export interface GraphSnapshotEdge {
  id: string;
  source: string;
  target: string;
  kind: string;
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

// ── Topology ──────────────────────────────────────────────────────────────────

export interface TopologyData {
  node_count: number;
  edge_count: number;
  nodes: TopologyNodeData[];
  latency_entries: LatencyEntry[];
  collected_at_ms: number;
  snapshot?: boolean;
}

export interface TopologyNodeData {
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

// ── Replay ────────────────────────────────────────────────────────────────────

export type ReplayControlKind = "start" | "complete" | "resume";

export interface ReplayControlFrame {
  run_id: string;
  kind: ReplayControlKind;
  total_frames: number;
  at_lsn: number;
  live_tail: boolean;
}

export interface ReplayEventFrame {
  sequence: number;
  occurred_at: string;
  event: KernelEvent;
  diff: GraphDiff;
  summary: GraphSummary;
}

export interface GraphDiff {
  added_nodes: GraphSnapshotNode[];
  updated_nodes: GraphSnapshotNode[];
  added_edges: GraphSnapshotEdge[];
}

// ── Anomaly / propagation ─────────────────────────────────────────────────────

export interface PropagationEvent {
  source_node: number;
  target_node: number;
  event_kind: string;
  latency_ms?: number;
  timestamp_ms: number;
}

export interface AnomalyEvent {
  kind: string;
  provider?: string;
  node_id?: string;
  score: number;
  detected_at_ms: number;
  details: Record<string, unknown>;
}
