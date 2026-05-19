// ─── Runtime ────────────────────────────────────────────────────────────────

export type RunStatus = "running" | "completed" | "failed" | "cancelled";

export interface RuntimeRun {
  id: string;
  project_id: string;
  trace_id: string | null;
  status: RunStatus;
  summary: Record<string, unknown>;
  created_at: string;
}

export interface RuntimeEvent {
  sequence: number;
  run_id: string;
  trace_id: string | null;
  occurred_at: string;
  event: Record<string, unknown>;
  event_type?: string;
}

// ─── Graph ───────────────────────────────────────────────────────────────────

export interface GraphNode {
  id: string;
  kind: string;
  label: string;
  status?: string;
  metadata?: Record<string, unknown>;
  started_at?: string;
  completed_at?: string;
  duration_ms?: number;
}

export interface GraphEdge {
  id: string;
  source: string;
  target: string;
  label?: string;
  latency_ms?: number;
}

export interface RuntimeGraph {
  run_id: string;
  summary: Record<string, unknown>;
  nodes: GraphNode[];
  edges: GraphEdge[];
  topological_order: string[];
  memory_events: Record<string, unknown>[];
  context_mutations: Record<string, unknown>[];
}

// ─── Replay ──────────────────────────────────────────────────────────────────

export interface ReplayFrame {
  sequence: number;
  event_type: string;
  node_id?: string;
  occurred_at: string;
  payload: Record<string, unknown>;
}

export interface RuntimeReplay {
  run_id: string;
  frames: ReplayFrame[];
  final_memory: Record<string, unknown>;
}

// ─── Topology ────────────────────────────────────────────────────────────────

export type NodeKind = "runtime" | "edge_worker" | "provider" | "gateway" | "scheduler" | string;

export interface TopologyNode {
  id: string;
  kind: NodeKind;
  region: string | null;
  metadata: Record<string, unknown>;
  last_seen_unix_ms: number;
}

export interface TopologyEdge {
  source: string;
  target: string;
  latency_ms: number;
  bandwidth_mbps: number | null;
}

export interface TopologyGraph {
  nodes: TopologyNode[];
  edges: TopologyEdge[];
}

// ─── Analytics ───────────────────────────────────────────────────────────────

export interface AnalyticsSummary {
  total_traces: number;
  total_cost_micros: number;
  avg_latency_ms: number;
  error_rate: number;
  by_provider: ProviderSummary[];
}

export interface ProviderSummary {
  provider: string;
  count: number;
  avg_latency_ms: number;
  total_cost_micros: number;
  error_rate: number;
}

// ─── Metrics ─────────────────────────────────────────────────────────────────

export interface MetricsSnapshot {
  collected_at_unix_ms: number;
  reliability: {
    providers_tracked: number;
    providers_quarantined: number;
    provider_stats: ProviderReliabilityStats[];
  };
  topology: {
    total_nodes: number;
    nodes_by_kind: Record<string, number>;
    total_edges: number;
    avg_edge_latency_ms: number;
  };
}

export interface ProviderReliabilityStats {
  provider: string;
  failure_rate: number;
  window_failures: number;
  window_total: number;
  consecutive_failures: number;
  quarantined: boolean;
}

export interface CascadeSignal {
  provider: string;
  kind: string;
  failure_rate: number;
  window_failures: number;
  window_total: number;
}

// ─── Health ──────────────────────────────────────────────────────────────────

export interface HealthResponse {
  status: string;
  database: string;
  redis: string;
  service: string;
}

// ─── WebSocket Events ─────────────────────────────────────────────────────────

export interface WsRunEvent {
  event_type: string;
  run_id: string;
  sequence?: number;
  node_id?: string;
  occurred_at?: string;
  [key: string]: unknown;
}

// ─── UI ──────────────────────────────────────────────────────────────────────

export type WsStatus = "connecting" | "open" | "closed" | "error";

export interface CommandItem {
  id: string;
  label: string;
  description?: string;
  icon?: unknown;
  shortcut?: string[];
  action: () => void;
  group?: string;
}

export interface Notification {
  id: string;
  title: string;
  message: string;
  kind: "info" | "success" | "warning" | "error";
  timestamp: number;
  read: boolean;
}

export interface TimeRange {
  label: string;
  seconds: number;
}

// ─── Hotpath Analysis ─────────────────────────────────────────────────────────

export interface CriticalPathNode {
  span_id: string;
  kind: string;
  latency_ms: number;
  cumulative_ms: number;
  /** Fraction of total critical path occupied by this span [0, 1] */
  pressure: number;
}

export interface BottleneckNode {
  span_id: string;
  kind: string;
  latency_ms: number;
  fan_out: number;
  /** Pressure as percentage of total run latency */
  pressure_pct: number;
}

export interface RetryHotspot {
  origin_node: number;
  attempt_count: number;
  total_latency_ms: number;
}

export interface HotpathReport {
  run_id: string;
  critical_path_ms: number;
  critical_path: CriticalPathNode[];
  bottlenecks: BottleneckNode[];
  retry_hotspots: RetryHotspot[];
  avg_fan_out: number;
  span_count: number;
}

// ─── Prediction ────────────────────────────────────────────────────────────────

export interface NodePrediction {
  node_id: string;
  kind: string;
  base_latency_ms: number;
  adjusted_latency_ms: number;
  retry_probability: number;
  expected_attempts: number;
  on_critical_path: boolean;
}

export interface DagPrediction {
  run_id: string;
  p50_completion_ms: number;
  p95_completion_ms: number;
  confidence: number;
  node_predictions: NodePrediction[];
  critical_path: string[];
  node_count: number;
  max_parallelism: number;
}

// ─── Provider Registry ────────────────────────────────────────────────────────

export interface ProviderCostModel {
  prompt_micros_per_1k: number;
  completion_micros_per_1k: number;
}

export type ProviderCapability =
  | "LlmInference"
  | "Embedding"
  | "Reranking"
  | "VectorRetrieval"
  | "ToolInvocation"
  | "MultiModal";

export interface ProviderConfig {
  id: string;
  provider: string;
  model_name: string | null;
  display_name: string;
  region: string;
  capabilities: ProviderCapability[];
  priority_weight: number;
  max_rpm: number;
  max_tpm: number;
  cost_model: ProviderCostModel | null;
  enabled: boolean;
  registered_at: string;
  metadata: Record<string, unknown>;
}

// ─── Kind Latency (real metrics from runtime) ─────────────────────────────────

export interface KindLatencySnapshot {
  kind: string;
  count: number;
  p50_ms: number;
  p95_ms: number;
  p99_ns: number;
  mean_ns: number;
  max_ns: number;
}

export interface RuntimePerfMetrics {
  tasks_submitted: number;
  tasks_cancelled: number;
  subscriber_count: number;
  kind_latency: KindLatencySnapshot[];
}

// ─── Execution Lineage ────────────────────────────────────────────────────────

export type LineageRunStatus =
  | "pending"
  | "running"
  | "completed"
  | "failed"
  | "cancelled"
  | "unknown";

export type LineageEdgeKind =
  | "spawned_by"
  | "triggered_by"
  | "retry_of"
  | "orchestration_child";

export interface LineageNode {
  run_id: string;
  project_id: string;
  status: LineageRunStatus;
  created_at: string;
}

export interface LineageEdge {
  source: string;
  target: string;
  kind: LineageEdgeKind;
}

export interface LineageSubgraph {
  root: string;
  direction: "ancestors" | "descendants" | "both";
  max_depth: number;
  depth_reached: number;
  node_count: number;
  edge_count: number;
  nodes: LineageNode[];
  edges: LineageEdge[];
  store_stats: {
    total_runs: number;
    total_links: number;
  };
}
