/**
 * Reflara — Synthetic Runtime Data Engine
 * Generates realistic, oscillating runtime data for all platform surfaces.
 * All data is deterministic-seeded so it renders consistently SSR → client.
 */

import type {
  RuntimeRun,
  RuntimeGraph,
  GraphNode,
  GraphEdge,
  TopologyNode,
  TopologyEdge,
  TopologyGraph,
  RuntimeEvent,
} from "@reflara/execution-types/runtime";

// ─── Seeded PRNG ──────────────────────────────────────────────────────────────

function seededRng(seed: number) {
  let s = seed >>> 0;
  return () => {
    s = Math.imul(s ^ (s >>> 15), s | 1);
    s ^= s + Math.imul(s ^ (s >>> 7), s | 61);
    return ((s ^ (s >>> 14)) >>> 0) / 0x100000000;
  };
}

// ─── Node kind types ──────────────────────────────────────────────────────────

export type NodeKindEx =
  | "llm_call" | "embedding" | "retrieval" | "tool_call"
  | "memory_write" | "memory_read" | "context_assembly"
  | "routing" | "validation" | "transform" | "output"
  | "fork" | "join" | "checkpoint" | "guard" | "rerank";

export type NodeExecStatus =
  | "idle" | "queued" | "planning" | "routing" | "invoking"
  | "waiting" | "retrying" | "adapting" | "propagating"
  | "running" | "completed" | "failed" | "degraded";

// ─── Provider registry ────────────────────────────────────────────────────────

export interface MockProvider {
  id: string;
  name: string;
  vendor: string;
  model: string;
  latency_p50: number;
  latency_p95: number;
  error_rate: number;
  cost_per_1k_tokens: number;
  health_score: number;
  region: string;
  tokens_per_min: number;
  capabilities: string[];
  status: "healthy" | "degraded" | "down";
}

export const MOCK_PROVIDERS: MockProvider[] = [
  {
    id: "openai-gpt4o",
    name: "GPT-4o",
    vendor: "OpenAI",
    model: "gpt-4o-2024-11-20",
    latency_p50: 1180,
    latency_p95: 3200,
    error_rate: 0.008,
    cost_per_1k_tokens: 0.015,
    health_score: 0.99,
    region: "us-east-1",
    tokens_per_min: 85000,
    capabilities: ["LlmInference", "ToolInvocation", "MultiModal"],
    status: "healthy",
  },
  {
    id: "anthropic-sonnet",
    name: "Claude 3.5 Sonnet",
    vendor: "Anthropic",
    model: "claude-3-5-sonnet-20241022",
    latency_p50: 890,
    latency_p95: 2400,
    error_rate: 0.003,
    cost_per_1k_tokens: 0.012,
    health_score: 1.0,
    region: "us-west-2",
    tokens_per_min: 100000,
    capabilities: ["LlmInference", "ToolInvocation", "MultiModal"],
    status: "healthy",
  },
  {
    id: "google-gemini",
    name: "Gemini 1.5 Pro",
    vendor: "Google",
    model: "gemini-1.5-pro-002",
    latency_p50: 1450,
    latency_p95: 4100,
    error_rate: 0.021,
    cost_per_1k_tokens: 0.0035,
    health_score: 0.87,
    region: "us-central1",
    tokens_per_min: 60000,
    capabilities: ["LlmInference", "MultiModal"],
    status: "degraded",
  },
  {
    id: "cohere-embed",
    name: "Embed v3",
    vendor: "Cohere",
    model: "embed-english-v3.0",
    latency_p50: 85,
    latency_p95: 180,
    error_rate: 0.001,
    cost_per_1k_tokens: 0.0001,
    health_score: 1.0,
    region: "global",
    tokens_per_min: 500000,
    capabilities: ["Embedding", "Reranking"],
    status: "healthy",
  },
  {
    id: "openai-embed",
    name: "text-embedding-3-large",
    vendor: "OpenAI",
    model: "text-embedding-3-large",
    latency_p50: 95,
    latency_p95: 210,
    error_rate: 0.002,
    cost_per_1k_tokens: 0.00013,
    health_score: 0.98,
    region: "us-east-1",
    tokens_per_min: 300000,
    capabilities: ["Embedding"],
    status: "healthy",
  },
  {
    id: "mistral-7b",
    name: "Mistral 7B Instruct",
    vendor: "Mistral",
    model: "mistral-7b-instruct-v0.3",
    latency_p50: 420,
    latency_p95: 980,
    error_rate: 0.015,
    cost_per_1k_tokens: 0.0002,
    health_score: 0.94,
    region: "eu-west-3",
    tokens_per_min: 200000,
    capabilities: ["LlmInference", "ToolInvocation"],
    status: "healthy",
  },
];

// ─── Execution templates ──────────────────────────────────────────────────────

const EXEC_NAMES = [
  "rag-knowledge-pipeline",
  "multi-model-reasoning-chain",
  "vision-llm-analysis",
  "autonomous-research-agent",
  "document-intelligence-v2",
  "code-review-analysis",
  "multi-step-planning-agent",
  "semantic-search-pipeline",
  "context-assembly-chain",
  "reflection-loop-agent",
  "tool-augmented-reasoning",
  "embedding-cluster-analysis",
  "structured-extraction-flow",
  "cross-modal-synthesis",
  "adaptive-retrieval-chain",
];

const EXEC_STATUSES = [
  "running", "running", "running", "running",
  "completed", "completed", "completed",
  "failed", "cancelled",
] as const;

// ─── DAG generation ───────────────────────────────────────────────────────────

const NODE_LABEL_MAP: Record<NodeKindEx, string[]> = {
  llm_call:         ["Reason", "Analyze", "Generate", "Synthesize", "Plan", "Reflect", "Judge"],
  embedding:        ["Embed Query", "Embed Documents", "Vectorize Input"],
  retrieval:        ["VectorDB Lookup", "BM25 Retrieve", "Hybrid Search", "Semantic Lookup"],
  tool_call:        ["Web Search", "Code Executor", "API Gateway", "File Reader", "Calculator"],
  memory_write:     ["Store Context", "Cache Result", "Write Episodic", "Persist State"],
  memory_read:      ["Recall Context", "Load Memory", "Retrieve State", "Read Episodic"],
  context_assembly: ["Assemble Context", "Build Prompt", "Format Input", "Merge Chunks"],
  routing:          ["Route Request", "Select Provider", "Load Balance", "Dispatch"],
  validation:       ["Validate Output", "Guard Check", "Schema Validate", "Safety Filter"],
  transform:        ["Parse Response", "Extract Fields", "Normalize", "Chunk Text"],
  output:           ["Format Response", "Serialize Result", "Emit Event"],
  fork:             ["Fork Parallel", "Split Stream", "Distribute"],
  join:             ["Join Results", "Merge Outputs", "Aggregate"],
  checkpoint:       ["Save Checkpoint", "Persist State", "Snapshot"],
  guard:            ["Safety Check", "Rate Limit", "PII Filter"],
  rerank:           ["Rerank Results", "Score Candidates", "Cross-encode"],
};

const PIPELINE_TEMPLATES: NodeKindEx[][] = [
  // RAG pipeline
  ["context_assembly", "embedding", "retrieval", "rerank", "llm_call", "validation", "output"],
  // Multi-model reasoning
  ["routing", "fork", "llm_call", "llm_call", "join", "llm_call", "memory_write", "output"],
  // Tool-augmented agent
  ["context_assembly", "llm_call", "tool_call", "tool_call", "llm_call", "validation", "output"],
  // Memory-heavy chain
  ["memory_read", "context_assembly", "llm_call", "memory_write", "transform", "output"],
  // Embedding pipeline
  ["transform", "embedding", "retrieval", "rerank", "llm_call", "output"],
];

export function generateDAGGraph(runId: string, templateIdx = 0): RuntimeGraph {
  const rand = seededRng(parseInt(runId.replace(/\D/g, "").slice(0, 8) || "42", 10));
  const template = PIPELINE_TEMPLATES[templateIdx % PIPELINE_TEMPLATES.length];

  const statusPool: NodeExecStatus[] = [
    "completed", "completed", "completed", "completed",
    "running", "invoking",
    "queued", "idle",
  ];

  const nodes: GraphNode[] = template.map((kind, i) => {
    const labels = NODE_LABEL_MAP[kind];
    const label = labels[i % labels.length];
    const status = i < 3 ? "completed"
      : i === 3 ? "running"
      : statusPool[Math.floor(rand() * statusPool.length)];

    const baseMs = kind === "llm_call"         ? 600 + rand() * 1400
                 : kind === "embedding"          ? 60 + rand() * 120
                 : kind === "retrieval"          ? 100 + rand() * 350
                 : kind === "rerank"             ? 80 + rand() * 180
                 : kind === "tool_call"          ? 200 + rand() * 800
                 : 30 + rand() * 150;

    return {
      id: `node-${i}`,
      kind,
      label,
      status,
      duration_ms: status === "completed" || status === "failed" ? Math.round(baseMs) : undefined,
      metadata: {
        provider: kind === "llm_call"
          ? MOCK_PROVIDERS[Math.floor(rand() * 3)].name
          : undefined,
        tokens: kind === "llm_call"
          ? Math.round(300 + rand() * 3500)
          : undefined,
        retry_count: status === "retrying" ? 1 + Math.floor(rand() * 3) : 0,
        confidence: kind === "llm_call" ? parseFloat((0.7 + rand() * 0.28).toFixed(2)) : undefined,
      },
    };
  });

  const edges: GraphEdge[] = [];
  for (let i = 1; i < nodes.length; i++) {
    edges.push({
      id: `edge-${i - 1}-${i}`,
      source: nodes[i - 1].id,
      target: nodes[i].id,
      latency_ms: Math.round(5 + rand() * 45),
    });
  }

  // Add fan-out edges for fork nodes
  nodes.forEach((n, i) => {
    if (n.kind === "fork" && i + 2 < nodes.length) {
      edges.push({
        id: `edge-fork-${i}-${i + 2}`,
        source: n.id,
        target: nodes[i + 2].id,
        latency_ms: Math.round(5 + rand() * 20),
      });
    }
  });

  const totalDuration = nodes.reduce((s, n) => s + (n.duration_ms ?? 0), 0);

  return {
    run_id: runId,
    summary: {
      total_duration_ms: totalDuration + Math.round(rand() * 400),
      success: !nodes.some((n) => n.status === "failed"),
      node_count: nodes.length,
    },
    nodes,
    edges,
    topological_order: nodes.map((n) => n.id),
    memory_events: [],
    context_mutations: [],
  };
}

// ─── Mock executions ──────────────────────────────────────────────────────────

export const MOCK_EXECUTIONS: RuntimeRun[] = Array.from({ length: 28 }, (_, i) => {
  const rand = seededRng(i * 12345);
  const status = EXEC_STATUSES[i % EXEC_STATUSES.length];
  const name = EXEC_NAMES[i % EXEC_NAMES.length];
  const provider = MOCK_PROVIDERS[i % MOCK_PROVIDERS.length];
  const now = Date.now();

  return {
    id: `run-${(0xabcdef00 + i).toString(16).padStart(16, "0")}`,
    project_id: "demo-project-1",
    trace_id: `trace-${(0xdeadbeef + i).toString(16).padStart(16, "0")}`,
    status,
    created_at: new Date(now - (i * 48_000 + Math.round(rand() * 25_000))).toISOString(),
    summary: {
      name,
      provider: provider.name,
      duration_ms: status !== "running" ? Math.round(1200 + rand() * 5200) : undefined,
      total_tokens: Math.round(800 + rand() * 8500),
      cost_micros: Math.round(50 + rand() * 3200),
      node_count: 6 + Math.floor(rand() * 8),
      retry_count: i % 7 === 0 ? 1 : 0,
    },
  };
});

// ─── Event stream ─────────────────────────────────────────────────────────────

const EVENT_TYPES = [
  "run.started",
  "run.completed",
  "run.failed",
  "node.invoked",
  "node.completed",
  "node.retrying",
  "node.degraded",
  "memory.written",
  "memory.read",
  "context.assembled",
  "provider.selected",
  "provider.degraded",
  "provider.recovered",
  "scheduler.dispatched",
  "scheduler.queued",
  "checkpoint.saved",
  "anomaly.detected",
  "cascade.warning",
  "routing.adapted",
  "reflection.triggered",
] as const;

export const MOCK_EVENTS: RuntimeEvent[] = Array.from({ length: 120 }, (_, i) => {
  const rand = seededRng(i * 7777);
  const eventType = EVENT_TYPES[i % EVENT_TYPES.length];
  const run = MOCK_EXECUTIONS[i % MOCK_EXECUTIONS.length];

  return {
    sequence: i + 1,
    run_id: run.id,
    trace_id: run.trace_id,
    occurred_at: new Date(Date.now() - (120 - i) * 2800).toISOString(),
    event_type: eventType,
    event: {
      event_type: eventType,
      provider: i % 3 === 0 ? MOCK_PROVIDERS[i % MOCK_PROVIDERS.length].name : undefined,
      node_kind: (["llm_call","embedding","retrieval","tool_call","memory_write"] as const)[i % 5],
      latency_ms: Math.round(40 + rand() * 2200),
      severity: eventType.includes("failed") || eventType.includes("cascade")
        ? "high"
        : eventType.includes("degraded") || eventType.includes("anomaly") || eventType.includes("warning")
          ? "medium"
          : "low",
    },
  };
});

// ─── Memory banks ─────────────────────────────────────────────────────────────

export interface MemoryBank {
  id: string;
  name: string;
  type: "episodic" | "semantic" | "vector" | "temporal" | "workspace" | "execution";
  description: string;
  size_mb: number;
  entries: number;
  hit_rate: number;
  last_accessed_ms: number;
  pressure: number;
  status: "healthy" | "pressured" | "degraded";
  color: string;
  read_ops_sec: number;
  write_ops_sec: number;
}

export const MOCK_MEMORY_BANKS: MemoryBank[] = [
  {
    id: "mem-episodic",
    name: "Episodic Store",
    type: "episodic",
    description: "Timestamped event sequences from past agent sessions",
    size_mb: 124,
    entries: 8420,
    hit_rate: 0.91,
    last_accessed_ms: Date.now() - 8000,
    pressure: 0.42,
    status: "healthy",
    color: "var(--indigo)",
    read_ops_sec: 342,
    write_ops_sec: 48,
  },
  {
    id: "mem-semantic",
    name: "Semantic Graph",
    type: "semantic",
    description: "Entity relationships and concept embeddings",
    size_mb: 892,
    entries: 156000,
    hit_rate: 0.87,
    last_accessed_ms: Date.now() - 3000,
    pressure: 0.68,
    status: "healthy",
    color: "var(--cyan)",
    read_ops_sec: 1840,
    write_ops_sec: 124,
  },
  {
    id: "mem-vector",
    name: "Vector Index",
    type: "vector",
    description: "High-dimensional embedding space, 1536-dim",
    size_mb: 2140,
    entries: 1200000,
    hit_rate: 0.94,
    last_accessed_ms: Date.now() - 1000,
    pressure: 0.79,
    status: "pressured",
    color: "var(--purple)",
    read_ops_sec: 6200,
    write_ops_sec: 340,
  },
  {
    id: "mem-temporal",
    name: "Temporal Cache",
    type: "temporal",
    description: "Short-lived context windows with TTL eviction",
    size_mb: 48,
    entries: 3200,
    hit_rate: 0.95,
    last_accessed_ms: Date.now() - 500,
    pressure: 0.21,
    status: "healthy",
    color: "var(--green)",
    read_ops_sec: 8400,
    write_ops_sec: 2100,
  },
  {
    id: "mem-workspace",
    name: "Workspace Memory",
    type: "workspace",
    description: "Per-session working memory for active agents",
    size_mb: 216,
    entries: 45000,
    hit_rate: 0.72,
    last_accessed_ms: Date.now() - 12000,
    pressure: 0.55,
    status: "healthy",
    color: "var(--yellow)",
    read_ops_sec: 920,
    write_ops_sec: 380,
  },
  {
    id: "mem-execution",
    name: "Execution Store",
    type: "execution",
    description: "Intermediate execution states and checkpoints",
    size_mb: 680,
    entries: 89000,
    hit_rate: 0.83,
    last_accessed_ms: Date.now() - 2000,
    pressure: 0.91,
    status: "degraded",
    color: "var(--red)",
    read_ops_sec: 2800,
    write_ops_sec: 1200,
  },
];

// ─── Missions ─────────────────────────────────────────────────────────────────

export type MissionStatus = "active" | "planning" | "paused" | "completed" | "failed";
export type MissionPriority = "critical" | "high" | "medium" | "low";

export interface MissionObjective {
  id: string;
  label: string;
  completed: boolean;
}

export interface Mission {
  id: string;
  name: string;
  description: string;
  status: MissionStatus;
  priority: MissionPriority;
  progress: number;
  execution_count: number;
  success_rate: number;
  created_at: string;
  eta_ms?: number;
  workflow_ids: string[];
  tags: string[];
  objectives: MissionObjective[];
  active_agents: number;
}

export const MOCK_MISSIONS: Mission[] = [
  {
    id: "mission-001",
    name: "Autonomous Research Pipeline",
    description: "Multi-stage research agent with web grounding, synthesis, and fact verification across 140+ source domains",
    status: "active",
    priority: "critical",
    progress: 0.67,
    execution_count: 142,
    success_rate: 0.96,
    created_at: new Date(Date.now() - 3_600_000).toISOString(),
    eta_ms: 1_200_000,
    workflow_ids: ["wf-001", "wf-003"],
    tags: ["research", "rag", "autonomous", "production"],
    active_agents: 4,
    objectives: [
      { id: "obj-1", label: "Source discovery & crawling", completed: true },
      { id: "obj-2", label: "Document extraction pipeline", completed: true },
      { id: "obj-3", label: "Multi-hop reasoning chains", completed: false },
      { id: "obj-4", label: "Fact verification & citation", completed: false },
      { id: "obj-5", label: "Synthesis & report generation", completed: false },
    ],
  },
  {
    id: "mission-002",
    name: "Document Intelligence Sweep",
    description: "Batch document processing with classification, structured extraction, and vector indexing at scale",
    status: "active",
    priority: "high",
    progress: 0.34,
    execution_count: 87,
    success_rate: 0.98,
    created_at: new Date(Date.now() - 7_200_000).toISOString(),
    eta_ms: 2_800_000,
    workflow_ids: ["wf-002"],
    tags: ["documents", "classification", "batch", "extraction"],
    active_agents: 2,
    objectives: [
      { id: "obj-1", label: "File ingestion & parsing", completed: true },
      { id: "obj-2", label: "Document classification", completed: false },
      { id: "obj-3", label: "Structured data extraction", completed: false },
      { id: "obj-4", label: "Vector indexing", completed: false },
    ],
  },
  {
    id: "mission-003",
    name: "Code Review Agent",
    description: "Automated code review with security vulnerability scanning, complexity analysis, and remediation suggestions",
    status: "planning",
    priority: "medium",
    progress: 0.12,
    execution_count: 18,
    success_rate: 0.89,
    created_at: new Date(Date.now() - 1_800_000).toISOString(),
    eta_ms: 5_400_000,
    workflow_ids: ["wf-002"],
    tags: ["code", "security", "quality", "agentic"],
    active_agents: 1,
    objectives: [
      { id: "obj-1", label: "Repository scanning", completed: true },
      { id: "obj-2", label: "Static analysis pipeline", completed: false },
      { id: "obj-3", label: "Security vulnerability detection", completed: false },
      { id: "obj-4", label: "Remediation proposal generation", completed: false },
    ],
  },
  {
    id: "mission-004",
    name: "Multi-Modal Analysis",
    description: "Vision + text analysis pipeline for product catalog processing with structured attribute extraction",
    status: "active",
    priority: "high",
    progress: 0.89,
    execution_count: 204,
    success_rate: 0.97,
    created_at: new Date(Date.now() - 9_000_000).toISOString(),
    workflow_ids: ["wf-001"],
    tags: ["vision", "multimodal", "catalog", "extraction"],
    active_agents: 3,
    objectives: [
      { id: "obj-1", label: "Image preprocessing", completed: true },
      { id: "obj-2", label: "Visual feature extraction", completed: true },
      { id: "obj-3", label: "Text + vision fusion", completed: true },
      { id: "obj-4", label: "Attribute structured output", completed: false },
    ],
  },
  {
    id: "mission-005",
    name: "Semantic Search Optimization",
    description: "Continuous improvement loop for retrieval quality, embedding model selection, and relevance scoring",
    status: "paused",
    priority: "low",
    progress: 0.55,
    execution_count: 312,
    success_rate: 0.94,
    created_at: new Date(Date.now() - 86_400_000).toISOString(),
    workflow_ids: ["wf-001"],
    tags: ["search", "optimization", "rag", "evaluation"],
    active_agents: 0,
    objectives: [
      { id: "obj-1", label: "Evaluation dataset construction", completed: true },
      { id: "obj-2", label: "Embedding model benchmarking", completed: true },
      { id: "obj-3", label: "Retrieval pipeline optimization", completed: false },
      { id: "obj-4", label: "A/B test deployment", completed: false },
    ],
  },
];

// ─── Workflow definitions ─────────────────────────────────────────────────────

export interface WorkflowNode {
  id: string;
  type: NodeKindEx;
  label: string;
  x: number;
  y: number;
  provider?: string;
}

export interface WorkflowEdgeDef {
  id: string;
  source: string;
  target: string;
  condition?: string;
  type?: "default" | "conditional" | "error";
}

export interface WorkflowDef {
  id: string;
  name: string;
  description: string;
  status: "active" | "draft" | "archived";
  run_count: number;
  success_rate: number;
  avg_duration_ms: number;
  last_run: string;
  tags: string[];
  nodes: WorkflowNode[];
  edges: WorkflowEdgeDef[];
  version: string;
}

export const MOCK_WORKFLOWS: WorkflowDef[] = [
  {
    id: "wf-001",
    name: "RAG Knowledge Pipeline",
    description: "Full retrieval-augmented generation with hybrid search, cross-encoder reranking, and citation tracking",
    status: "active",
    run_count: 4820,
    success_rate: 0.97,
    avg_duration_ms: 2840,
    last_run: new Date(Date.now() - 45000).toISOString(),
    tags: ["rag", "retrieval", "production"],
    version: "v2.4.1",
    nodes: [
      { id: "n1", type: "context_assembly", label: "Assemble Context",  x: 50,  y: 200 },
      { id: "n2", type: "embedding",        label: "Embed Query",       x: 200, y: 100 },
      { id: "n3", type: "retrieval",        label: "Vector Search",     x: 200, y: 300 },
      { id: "n4", type: "rerank",           label: "Cross-Encode",      x: 380, y: 200 },
      { id: "n5", type: "llm_call",         label: "Generate Answer",   x: 560, y: 200, provider: "claude-3-5-sonnet" },
      { id: "n6", type: "validation",       label: "Validate Output",   x: 720, y: 200 },
      { id: "n7", type: "output",           label: "Format Response",   x: 880, y: 200 },
    ],
    edges: [
      { id: "e1", source: "n1", target: "n2" },
      { id: "e2", source: "n1", target: "n3" },
      { id: "e3", source: "n2", target: "n4" },
      { id: "e4", source: "n3", target: "n4" },
      { id: "e5", source: "n4", target: "n5" },
      { id: "e6", source: "n5", target: "n6" },
      { id: "e7", source: "n6", target: "n7" },
    ],
  },
  {
    id: "wf-002",
    name: "Multi-Model Reasoning",
    description: "Chain-of-thought reasoning with parallel model consensus, reflection, and uncertainty quantification",
    status: "active",
    run_count: 2140,
    success_rate: 0.94,
    avg_duration_ms: 4200,
    last_run: new Date(Date.now() - 120000).toISOString(),
    tags: ["reasoning", "chain-of-thought", "multi-model"],
    version: "v1.8.0",
    nodes: [
      { id: "n1", type: "routing",     label: "Route Request",    x: 50,  y: 200 },
      { id: "n2", type: "llm_call",    label: "Initial Analysis", x: 220, y: 100, provider: "gpt-4o" },
      { id: "n3", type: "llm_call",    label: "Deep Reasoning",   x: 220, y: 300, provider: "claude-3-5-sonnet" },
      { id: "n4", type: "join",        label: "Merge Insights",   x: 400, y: 200 },
      { id: "n5", type: "llm_call",    label: "Synthesize",       x: 580, y: 200, provider: "gpt-4o" },
      { id: "n6", type: "memory_write",label: "Store Result",     x: 760, y: 200 },
    ],
    edges: [
      { id: "e1", source: "n1", target: "n2" },
      { id: "e2", source: "n1", target: "n3" },
      { id: "e3", source: "n2", target: "n4" },
      { id: "e4", source: "n3", target: "n4" },
      { id: "e5", source: "n4", target: "n5" },
      { id: "e6", source: "n5", target: "n6" },
    ],
  },
  {
    id: "wf-003",
    name: "Agentic Tool Loop",
    description: "ReAct-style agent with dynamic tool selection, parallel execution, and adaptive replanning",
    status: "active",
    run_count: 986,
    success_rate: 0.91,
    avg_duration_ms: 6800,
    last_run: new Date(Date.now() - 300000).toISOString(),
    tags: ["agent", "tool-use", "react", "autonomous"],
    version: "v1.2.3",
    nodes: [
      { id: "n1", type: "context_assembly", label: "Build System Prompt", x: 50,  y: 200 },
      { id: "n2", type: "llm_call",         label: "Think + Plan",        x: 220, y: 200, provider: "gpt-4o" },
      { id: "n3", type: "routing",          label: "Select Tool",         x: 400, y: 200 },
      { id: "n4", type: "tool_call",        label: "Execute Tool",        x: 580, y: 100 },
      { id: "n5", type: "tool_call",        label: "Execute Tool 2",      x: 580, y: 300 },
      { id: "n6", type: "llm_call",         label: "Observe + Reflect",   x: 760, y: 200, provider: "gpt-4o" },
      { id: "n7", type: "validation",       label: "Check Goal",          x: 940, y: 200 },
      { id: "n8", type: "output",           label: "Final Answer",        x: 1100, y: 200 },
    ],
    edges: [
      { id: "e1", source: "n1", target: "n2" },
      { id: "e2", source: "n2", target: "n3" },
      { id: "e3", source: "n3", target: "n4" },
      { id: "e4", source: "n3", target: "n5" },
      { id: "e5", source: "n4", target: "n6" },
      { id: "e6", source: "n5", target: "n6" },
      { id: "e7", source: "n6", target: "n7" },
      { id: "e8", source: "n7", target: "n8" },
      { id: "e9", source: "n7", target: "n2", condition: "if not complete", type: "conditional" },
    ],
  },
  {
    id: "wf-004",
    name: "Streaming Embedding Pipeline",
    description: "High-throughput batch embedding with adaptive chunking, deduplication, and HNSW indexing",
    status: "draft",
    run_count: 124,
    success_rate: 0.99,
    avg_duration_ms: 480,
    last_run: new Date(Date.now() - 3_600_000).toISOString(),
    tags: ["embedding", "batch", "indexing", "high-throughput"],
    version: "v0.9.2",
    nodes: [
      { id: "n1", type: "transform",  label: "Chunk Documents",  x: 50,  y: 200 },
      { id: "n2", type: "embedding",  label: "Embed (Cohere)",   x: 220, y: 200, provider: "cohere-embed" },
      { id: "n3", type: "validation", label: "Dedup Check",      x: 400, y: 200 },
      { id: "n4", type: "memory_write",label: "Index to VectorDB",x: 580, y: 200 },
    ],
    edges: [
      { id: "e1", source: "n1", target: "n2" },
      { id: "e2", source: "n2", target: "n3" },
      { id: "e3", source: "n3", target: "n4" },
    ],
  },
];

// ─── Topology ─────────────────────────────────────────────────────────────────

export const MOCK_TOPOLOGY: TopologyGraph = {
  nodes: [
    { id: "runtime-primary",   kind: "runtime",      region: "us-east-1",   metadata: { version: "0.4.5", cpu: 0.42, memory: 0.61, role: "primary"   }, last_seen_unix_ms: Date.now() - 200  },
    { id: "runtime-secondary", kind: "runtime",      region: "us-west-2",   metadata: { version: "0.4.5", cpu: 0.28, memory: 0.44, role: "secondary" }, last_seen_unix_ms: Date.now() - 500  },
    { id: "edge-worker-1",     kind: "edge_worker",  region: "us-east-1",   metadata: { cpu: 0.71, memory: 0.53 },                                      last_seen_unix_ms: Date.now() - 100  },
    { id: "edge-worker-2",     kind: "edge_worker",  region: "eu-west-1",   metadata: { cpu: 0.35, memory: 0.29 },                                      last_seen_unix_ms: Date.now() - 800  },
    { id: "edge-worker-3",     kind: "edge_worker",  region: "ap-south-1",  metadata: { cpu: 0.88, memory: 0.72 },                                      last_seen_unix_ms: Date.now() - 300  },
    { id: "gateway-main",      kind: "gateway",      region: "us-east-1",   metadata: { connections: 142, throughput_rps: 2840 },                       last_seen_unix_ms: Date.now() - 50   },
    { id: "scheduler-main",    kind: "scheduler",    region: "us-east-1",   metadata: { queue_depth: 18, dispatch_rate: 42 },                           last_seen_unix_ms: Date.now() - 150  },
    { id: "provider-openai",   kind: "provider",     region: "global",      metadata: { provider: "openai",    status: "healthy"  },                   last_seen_unix_ms: Date.now() - 400  },
    { id: "provider-anthropic",kind: "provider",     region: "global",      metadata: { provider: "anthropic", status: "healthy"  },                   last_seen_unix_ms: Date.now() - 200  },
    { id: "provider-google",   kind: "provider",     region: "global",      metadata: { provider: "google",    status: "degraded" },                   last_seen_unix_ms: Date.now() - 1200 },
  ],
  edges: [
    { source: "gateway-main",      target: "runtime-primary",    latency_ms: 2.1,  bandwidth_mbps: 1000 },
    { source: "gateway-main",      target: "runtime-secondary",  latency_ms: 48,   bandwidth_mbps: 500  },
    { source: "runtime-primary",   target: "edge-worker-1",      latency_ms: 1.8,  bandwidth_mbps: 1000 },
    { source: "runtime-primary",   target: "edge-worker-2",      latency_ms: 82,   bandwidth_mbps: 200  },
    { source: "runtime-secondary", target: "edge-worker-3",      latency_ms: 124,  bandwidth_mbps: 200  },
    { source: "runtime-primary",   target: "scheduler-main",     latency_ms: 0.5,  bandwidth_mbps: 1000 },
    { source: "edge-worker-1",     target: "provider-openai",    latency_ms: 45,   bandwidth_mbps: null },
    { source: "edge-worker-1",     target: "provider-anthropic", latency_ms: 38,   bandwidth_mbps: null },
    { source: "edge-worker-2",     target: "provider-google",    latency_ms: 156,  bandwidth_mbps: null },
    { source: "edge-worker-3",     target: "provider-openai",    latency_ms: 182,  bandwidth_mbps: null },
  ],
};

// ─── Live metrics (oscillating) ───────────────────────────────────────────────

export interface LiveMetrics {
  active_executions: number;
  queued_executions: number;
  success_rate_1h: number;
  avg_latency_ms: number;
  tokens_per_second: number;
  cost_per_hour_usd: number;
  memory_pressure: number;
  scheduler_utilization: number;
  active_nodes: number;
  healthy_providers: number;
}

export function getLiveMetrics(): LiveMetrics {
  const t = Date.now() / 1000;
  const osc = (f: number, p = 0, amp = 0.5, base = 0.5) =>
    base + amp * Math.sin(t * f + p);

  return {
    active_executions:    Math.round(8  + osc(0.1,  0, 7,  0)),
    queued_executions:    Math.round(2  + osc(0.15, 1, 5,  0)),
    success_rate_1h:      parseFloat((osc(0.05, 2, 0.04, 0.95)).toFixed(3)),
    avg_latency_ms:       Math.round(osc(0.08, 3, 310, 1180)),
    tokens_per_second:    Math.round(osc(0.12, 4, 1600, 8400)),
    cost_per_hour_usd:    parseFloat(osc(0.06, 5, 0.6, 2.84).toFixed(2)),
    memory_pressure:      parseFloat(osc(0.04, 6, 0.09, 0.62).toFixed(3)),
    scheduler_utilization:parseFloat(osc(0.09, 7, 0.1, 0.65).toFixed(3)),
    active_nodes:         Math.round(osc(0.03, 8, 2, 10)),
    healthy_providers:    4 + (Date.now() % 7000 < 3500 ? 1 : 0),
  };
}

// ─── Timeseries ───────────────────────────────────────────────────────────────

export function generateTimeseries(
  points: number,
  baseValue: number,
  amplitude: number,
  seed = 0,
  intervalMs = 60_000
): { time: string; value: number }[] {
  const rand = seededRng(seed);
  return Array.from({ length: points }, (_, i) => {
    const ts = new Date(Date.now() - (points - i) * intervalMs);
    const noise = (rand() - 0.5) * 2 * amplitude;
    return {
      time: ts.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }),
      value: Math.max(0, Math.round((baseValue + noise) * 100) / 100),
    };
  });
}

// ─── Reasoning trace ──────────────────────────────────────────────────────────

export interface ReasoningStep {
  id: string;
  type: "thought" | "observation" | "action" | "reflection" | "plan" | "output";
  content: string;
  timestamp_ms: number;
  duration_ms: number;
  confidence?: number;
  provider?: string;
  tokens?: number;
}

export const MOCK_REASONING_TRACE: ReasoningStep[] = [
  { id: "rs-1", type: "plan",        content: "Decomposing query into sub-tasks: (1) retrieve context, (2) reason over sources, (3) synthesize answer", timestamp_ms: Date.now() - 8400, duration_ms: 312, confidence: 0.94, provider: "GPT-4o" },
  { id: "rs-2", type: "action",      content: "Executing VectorDB lookup with hybrid BM25+dense retrieval for query embedding similarity > 0.72", timestamp_ms: Date.now() - 8088, duration_ms: 187, tokens: 124 },
  { id: "rs-3", type: "observation", content: "Retrieved 12 candidate chunks. Top-3 cosine similarity: 0.91, 0.88, 0.84. Applying cross-encoder reranking.", timestamp_ms: Date.now() - 7901, duration_ms: 94 },
  { id: "rs-4", type: "thought",     content: "Context sufficient for multi-hop reasoning. Confidence in source quality: 0.89. Proceeding to synthesis.", timestamp_ms: Date.now() - 7807, duration_ms: 218, confidence: 0.89, provider: "Claude 3.5 Sonnet" },
  { id: "rs-5", type: "action",      content: "Invoking LLM with 3.2k token context window. Structured output schema enforced via tool_call.", timestamp_ms: Date.now() - 7589, duration_ms: 1240, tokens: 3218, provider: "Claude 3.5 Sonnet" },
  { id: "rs-6", type: "reflection",  content: "Output validated against schema. Citation coverage: 94%. Factual consistency score: 0.91. No hallucinations detected.", timestamp_ms: Date.now() - 6349, duration_ms: 156, confidence: 0.91 },
  { id: "rs-7", type: "output",      content: "Final response assembled with 4 citations, 847 tokens. Writing to episodic memory store.", timestamp_ms: Date.now() - 6193, duration_ms: 48, tokens: 847 },
];
