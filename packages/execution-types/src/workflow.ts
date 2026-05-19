/**
 * Workflow Type System
 *
 * Complete type definitions for:
 * - Node types and configurations
 * - Workflow structure
 * - Execution graph
 * - Provider routing
 * - Validation results
 */

// ─────────────────────────────────────────────────────────────────────────────
// Node Types
// ─────────────────────────────────────────────────────────────────────────────

export type NodeKind =
  | "input"
  | "completion"
  | "embedding"
  | "chat"
  | "transform"
  | "filter"
  | "branch"
  | "parallel"
  | "aggregate"
  | "output";

export type NodeStatus =
  | "idle"
  | "pending"
  | "executing"
  | "completed"
  | "failed"
  | "retrying";

export type ProviderType =
  | "openai"
  | "anthropic"
  | "gemini"
  | "groq"
  | "ollama"
  | "openrouter";

// ─────────────────────────────────────────────────────────────────────────────
// Node Configuration
// ─────────────────────────────────────────────────────────────────────────────

export interface NodeInput {
  key: string;
  label: string;
  type: "string" | "number" | "boolean" | "array" | "object";
  required: boolean;
  default?: unknown;
  description?: string;
}

export interface NodeOutput {
  key: string;
  label: string;
  type: "string" | "number" | "boolean" | "array" | "object";
  description?: string;
}

export interface ProviderConfig {
  provider: ProviderType;
  model: string;
  temperature?: number;
  maxTokens?: number;
  topP?: number;
}

export interface NodeConfig {
  kind: NodeKind;
  provider?: ProviderConfig;
  instructions?: string;
  streaming?: boolean;
  maxRetries?: number;
  timeout?: number;
  cache?: boolean;
  metadata?: Record<string, unknown>;
}

// ─────────────────────────────────────────────────────────────────────────────
// Workflow Node (in editor)
// ─────────────────────────────────────────────────────────────────────────────

export interface WorkflowNode {
  id: string;
  kind: NodeKind;
  label: string;
  description?: string;
  config: NodeConfig;
  inputs: NodeInput[];
  outputs: NodeOutput[];
  position?: { x: number; y: number };
  status: NodeStatus;
  error?: string;
  result?: unknown;
}

// ─────────────────────────────────────────────────────────────────────────────
// Edges (connections)
// ─────────────────────────────────────────────────────────────────────────────

export interface WorkflowEdge {
  id: string;
  source: string;
  target: string;
  sourceHandle?: string;
  targetHandle?: string;
  animated?: boolean;
  data?: {
    label?: string;
    condition?: string;
  };
}

// ─────────────────────────────────────────────────────────────────────────────
// Complete Workflow
// ─────────────────────────────────────────────────────────────────────────────

export interface Workflow {
  id: string;
  name: string;
  description?: string;
  tags?: string[];
  nodes: WorkflowNode[];
  edges: WorkflowEdge[];
  createdAt: Date;
  updatedAt: Date;
  version: number;
  metadata?: {
    author?: string;
    organization?: string;
    isPublic?: boolean;
    isFavorite?: boolean;
  };
}

// ─────────────────────────────────────────────────────────────────────────────
// Execution Graph (compiled from workflow)
// ─────────────────────────────────────────────────────────────────────────────

export interface ExecutionNode {
  nodeId: string;
  kind: NodeKind;
  provider?: string;
  model?: string;
  dependencies: string[];
  config: NodeConfig;
}

export interface ExecutionGraph {
  workflowId: string;
  nodes: ExecutionNode[];
  edges: WorkflowEdge[];
  topologicalOrder: string[];
  parallelGroups: string[][];
  criticalPath: string[];
  estimatedCost: number;
  estimatedTokens: number;
  estimatedDuration: number;
  isValid: boolean;
  errors: string[];
  warnings: string[];
}

// ─────────────────────────────────────────────────────────────────────────────
// Execution Result
// ─────────────────────────────────────────────────────────────────────────────

export interface NodeExecutionResult {
  nodeId: string;
  status: "pending" | "executing" | "completed" | "failed";
  output?: unknown;
  error?: string;
  tokensUsed?: number;
  costUsd?: number;
  durationMs?: number;
  provider?: string;
  model?: string;
  startedAt?: Date;
  completedAt?: Date;
}

export interface ExecutionResult {
  executionId: string;
  workflowId: string;
  status: "pending" | "executing" | "completed" | "failed" | "cancelled";
  nodes: Record<string, NodeExecutionResult>;
  totalCost: number;
  totalTokens: number;
  totalDuration: number;
  startedAt: Date;
  completedAt?: Date;
  error?: string;
}

// ─────────────────────────────────────────────────────────────────────────────
// Validation
// ─────────────────────────────────────────────────────────────────────────────

export interface ValidationError {
  nodeId?: string;
  message: string;
  severity: "error" | "warning";
}

export interface ValidationResult {
  isValid: boolean;
  errors: ValidationError[];
  warnings: ValidationError[];
  graph?: ExecutionGraph;
}

// ─────────────────────────────────────────────────────────────────────────────
// Node Templates
// ─────────────────────────────────────────────────────────────────────────────

export interface NodeTemplate {
  kind: NodeKind;
  label: string;
  description: string;
  category: "input" | "processing" | "output";
  icon: string;
  defaultConfig: NodeConfig;
  inputs: NodeInput[];
  outputs: NodeOutput[];
  examples?: string[];
}

// ─────────────────────────────────────────────────────────────────────────────
// React Flow Node/Edge Types
// ─────────────────────────────────────────────────────────────────────────────

export interface ReactFlowNode {
  id: string;
  data: WorkflowNode;
  position: { x: number; y: number };
  type?: string;
}

export interface ReactFlowEdge {
  id: string;
  source: string;
  target: string;
  sourceHandle?: string;
  targetHandle?: string;
  data?: WorkflowEdge["data"];
}

// ─────────────────────────────────────────────────────────────────────────────
// Studio State
// ─────────────────────────────────────────────────────────────────────────────

export interface StudioState {
  workflow?: Workflow;
  selectedNodeId?: string;
  validationResult?: ValidationResult;
  executionResult?: ExecutionResult;
  isExecuting: boolean;
  isDirty: boolean;
  zoom: number;
  panX: number;
  panY: number;
}
