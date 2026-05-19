/**
 * Canonical trace event schema for Reflara Replay Studio.
 * This is the contract all panels read from.
 * Events are immutable, time-sorted, and fully reconstructible.
 */

export type EventType =
  | "agent.start"
  | "agent.end"
  | "llm.start"
  | "llm.chunk"
  | "llm.end"
  | "tool.start"
  | "tool.end"
  | "memory.read"
  | "memory.write"
  | "retrieval.start"
  | "retrieval.end"
  | "provider.switch"
  | "retry"
  | "orchestration.decision"
  | "cache.hit"
  | "cache.miss"
  | "error"
  | "cancellation"
  | "user.annotation";

export type ProviderType =
  | "openai"
  | "anthropic"
  | "gemini"
  | "groq"
  | "ollama"
  | "openrouter";

export type StatusType =
  | "idle"
  | "queued"
  | "running"
  | "success"
  | "failed"
  | "retrying"
  | "cancelled"
  | "cached";

// All events share this base
export interface BaseEvent {
  event_id: string;
  trace_id: string; // run ID
  span_id: string; // node ID in the graph
  parent_span_id?: string; // for graph edge construction
  timestamp_ns: number; // nanosecond precision
  type: EventType;
  duration_ns?: number; // time to completion
}

// Specific event payloads

export interface AgentStartEvent extends BaseEvent {
  type: "agent.start";
  agent_name: string;
  input?: Record<string, unknown>;
}

export interface AgentEndEvent extends BaseEvent {
  type: "agent.end";
  output?: Record<string, unknown>;
  status: "success" | "failed" | "cancelled";
  error?: string;
}

export interface LLMStartEvent extends BaseEvent {
  type: "llm.start";
  provider: ProviderType;
  model: string;
}

export interface LLMChunkEvent extends BaseEvent {
  type: "llm.chunk";
  chunk: string;
  finish_reason?: "stop" | "length" | "tool_use" | "content_filter";
}

export interface LLMEndEvent extends BaseEvent {
  type: "llm.end";
  provider: ProviderType;
  model: string;
  prompt: string;
  response: string;
  prompt_tokens: number;
  completion_tokens: number;
  cost_usd: number;
  latency_ms: number;
  finish_reason: "stop" | "length" | "tool_use" | "error";
  cached?: boolean;
}

export interface ToolStartEvent extends BaseEvent {
  type: "tool.start";
  tool_name: string;
  input?: Record<string, unknown>;
}

export interface ToolEndEvent extends BaseEvent {
  type: "tool.end";
  tool_name: string;
  output?: Record<string, unknown>;
  status: "success" | "failed";
  error?: string;
  latency_ms: number;
}

export interface MemoryReadEvent extends BaseEvent {
  type: "memory.read";
  key: string;
  size_bytes: number;
  preview: string;
}

export interface MemoryWriteEvent extends BaseEvent {
  type: "memory.write";
  key: string;
  size_bytes: number;
  size_bytes_total: number; // running total
  preview: string;
}

export interface RetrievalStartEvent extends BaseEvent {
  type: "retrieval.start";
  query: string;
}

export interface RetrievalEndEvent extends BaseEvent {
  type: "retrieval.end";
  query: string;
  chunks_count: number;
  latency_ms: number;
  chunks: Array<{
    score: number;
    text: string;
    metadata?: Record<string, unknown>;
  }>;
}

export interface ProviderSwitchEvent extends BaseEvent {
  type: "provider.switch";
  from_provider: ProviderType;
  to_provider: ProviderType;
  reason:
    | "circuit_breaker"
    | "rate_limit"
    | "timeout"
    | "manual"
    | "cost_optimization";
  context?: string;
}

export interface RetryEvent extends BaseEvent {
  type: "retry";
  attempt: number;
  max_attempts: number;
  backoff_ms: number;
  reason: string;
  context?: string;
}

export interface OrchestrationDecisionEvent extends BaseEvent {
  type: "orchestration.decision";
  decision: string;
  context: Record<string, unknown>;
}

export interface CacheHitEvent extends BaseEvent {
  type: "cache.hit";
  cache_key: string;
  latency_ms: number;
}

export interface CacheMissEvent extends BaseEvent {
  type: "cache.miss";
  cache_key: string;
}

export interface ErrorEvent extends BaseEvent {
  type: "error";
  error_type: string;
  message: string;
  stack_trace?: string;
  context?: Record<string, unknown>;
}

export interface CancellationEvent extends BaseEvent {
  type: "cancellation";
  reason?: string;
}

export interface UserAnnotationEvent extends BaseEvent {
  type: "user.annotation";
  key: string;
  value: unknown;
}

// Union type for all events
export type TraceEvent =
  | AgentStartEvent
  | AgentEndEvent
  | LLMStartEvent
  | LLMChunkEvent
  | LLMEndEvent
  | ToolStartEvent
  | ToolEndEvent
  | MemoryReadEvent
  | MemoryWriteEvent
  | RetrievalStartEvent
  | RetrievalEndEvent
  | ProviderSwitchEvent
  | RetryEvent
  | OrchestrationDecisionEvent
  | CacheHitEvent
  | CacheMissEvent
  | ErrorEvent
  | CancellationEvent
  | UserAnnotationEvent;

// Run metadata (what shows in the runs list)
export interface RunMetadata {
  trace_id: string;
  agent_name: string;
  started_at: number; // unix timestamp (ms)
  ended_at: number;
  duration_ms: number;
  status: "success" | "failed" | "cancelled" | "running";
  total_cost_usd: number;
  total_tokens: {
    input: number;
    output: number;
  };
  provider_count: number;
  error?: {
    type: string;
    message: string;
    node_id: string; // where it failed
  };
  event_count: number;
}

// Graph state at a given time (derived from events)
export interface ExecutionNode {
  id: string;
  type:
    | "agent"
    | "llm"
    | "tool"
    | "retrieval"
    | "memory"
    | "decision"
    | "error";
  label: string;
  status: StatusType;
  provider?: ProviderType;
  model?: string;
  started_at?: number;
  ended_at?: number;
  duration_ms?: number;
  metadata?: Record<string, unknown>;
}

export interface ExecutionEdge {
  id: string;
  source: string;
  target: string;
  label?: string;
  data_type?: "success" | "error" | "fallback";
}

export interface ExecutionGraph {
  nodes: ExecutionNode[];
  edges: ExecutionEdge[];
  timestamp_ns: number; // state at this time
}

// Full trace with all events
export interface Trace {
  trace_id: string;
  agent_name: string;
  started_at_ns: number;
  ended_at_ns?: number;
  events: TraceEvent[];
  metadata: Record<string, unknown>;
}
