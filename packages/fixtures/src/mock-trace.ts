/**
 * Mock trace data for building Replay Studio UI without the SDK.
 * Five realistic scenarios:
 * 1. Success case (simple)
 * 2. Failure case (root cause investigation)
 * 3. Retry storm
 * 4. Provider switch + fallback
 * 5. Expensive run with memory growth
 */

import { Trace, TraceEvent, RunMetadata } from "@reflara/execution-types";

// Utility: create timestamps in ns (starting 1 second ago)
const now = Date.now();
const baseNs = (now - 1000) * 1_000_000;
let eventCounter = 0;

function ts(offsetMs: number): number {
  return baseNs + offsetMs * 1_000_000;
}

function eventId(): string {
  return `evt_${++eventCounter}`;
}

/**
 * Scenario 1: Success case
 * Simple agent: retrieval → LLM → tool call → end
 * Duration: 1.2s, Cost: $0.003
 */
export const mockTraceSuccess: Trace = {
  trace_id: "trace_success_001",
  agent_name: "support_agent",
  started_at_ns: ts(0),
  ended_at_ns: ts(1200),
  events: [
    {
      event_id: eventId(),
      trace_id: "trace_success_001",
      span_id: "agent_root",
      timestamp_ns: ts(0),
      type: "agent.start",
      agent_name: "support_agent",
      input: { query: "How do I reset my password?" },
    },
    {
      event_id: eventId(),
      trace_id: "trace_success_001",
      span_id: "retrieval_1",
      parent_span_id: "agent_root",
      timestamp_ns: ts(50),
      type: "retrieval.start",
      query: "password reset",
    },
    {
      event_id: eventId(),
      trace_id: "trace_success_001",
      span_id: "retrieval_1",
      parent_span_id: "agent_root",
      timestamp_ns: ts(150),
      duration_ns: 100 * 1_000_000,
      type: "retrieval.end",
      query: "password reset",
      chunks_count: 3,
      latency_ms: 100,
      chunks: [
        {
          score: 0.95,
          text: "To reset your password, go to Settings > Security > Change Password",
          metadata: { source: "help_docs_15" },
        },
        {
          score: 0.87,
          text: "Password must be 8+ characters with uppercase and numbers",
          metadata: { source: "help_docs_42" },
        },
      ],
    },
    {
      event_id: eventId(),
      trace_id: "trace_success_001",
      span_id: "llm_1",
      parent_span_id: "agent_root",
      timestamp_ns: ts(160),
      type: "llm.start",
      provider: "anthropic",
      model: "claude-3-5-sonnet-20241022",
    },
    {
      event_id: eventId(),
      trace_id: "trace_success_001",
      span_id: "llm_1",
      parent_span_id: "agent_root",
      timestamp_ns: ts(350),
      duration_ns: 190 * 1_000_000,
      type: "llm.end",
      provider: "anthropic",
      model: "claude-3-5-sonnet-20241022",
      prompt:
        "You are a support agent. User asks: How do I reset my password? Context: [retrieved docs]. Respond helpfully.",
      response:
        "To reset your password: 1. Go to Settings > Security 2. Click Change Password 3. Enter current password 4. Enter new password (8+ chars, uppercase, numbers) 5. Click Save",
      prompt_tokens: 156,
      completion_tokens: 64,
      cost_usd: 0.0021,
      latency_ms: 190,
      finish_reason: "stop",
    },
    {
      event_id: eventId(),
      trace_id: "trace_success_001",
      span_id: "memory_1",
      parent_span_id: "agent_root",
      timestamp_ns: ts(360),
      type: "memory.write",
      key: "conversation_context",
      size_bytes: 512,
      size_bytes_total: 512,
      preview: '{"user_query": "password reset", "response": "see above"}',
    },
    {
      event_id: eventId(),
      trace_id: "trace_success_001",
      span_id: "agent_root",
      timestamp_ns: ts(1200),
      duration_ns: 1200 * 1_000_000,
      type: "agent.end",
      status: "success",
      output: { answer: "Password reset instructions provided" },
    },
  ],
  metadata: {},
};

export const mockMetadataSuccess: RunMetadata = {
  trace_id: "trace_success_001",
  agent_name: "support_agent",
  started_at: now - 1000,
  ended_at: now - 1000 + 1200,
  duration_ms: 1200,
  status: "success",
  total_cost_usd: 0.003,
  total_tokens: { input: 156, output: 64 },
  provider_count: 1,
  event_count: 7,
};

/**
 * Scenario 2: Failure case
 * Agent makes a decision, LLM hallucinates, tool fails
 * Duration: 8.4s, Cost: $0.041, Investigation needed
 */
export const mockTraceFailure: Trace = {
  trace_id: "trace_failure_001",
  agent_name: "customer_router",
  started_at_ns: ts(0),
  ended_at_ns: ts(8400),
  events: [
    {
      event_id: eventId(),
      trace_id: "trace_failure_001",
      span_id: "agent_root",
      timestamp_ns: ts(0),
      type: "agent.start",
      agent_name: "customer_router",
      input: { customer_id: "cust_5829", intent: "billing_inquiry" },
    },
    {
      event_id: eventId(),
      trace_id: "trace_failure_001",
      span_id: "llm_classifier",
      parent_span_id: "agent_root",
      timestamp_ns: ts(20),
      type: "llm.start",
      provider: "openai",
      model: "gpt-4o",
    },
    {
      event_id: eventId(),
      trace_id: "trace_failure_001",
      span_id: "llm_classifier",
      parent_span_id: "agent_root",
      timestamp_ns: ts(820),
      duration_ns: 800 * 1_000_000,
      type: "llm.end",
      provider: "openai",
      model: "gpt-4o",
      prompt:
        "Classify customer intent: billing_inquiry. Route to: [billing_team | support_team | escalation]",
      response: "Route to: billing_team (confidence: 0.92)",
      prompt_tokens: 87,
      completion_tokens: 12,
      cost_usd: 0.0031,
      latency_ms: 800,
      finish_reason: "stop",
    },
    {
      event_id: eventId(),
      trace_id: "trace_failure_001",
      span_id: "tool_fetch_invoice",
      parent_span_id: "agent_root",
      timestamp_ns: ts(850),
      type: "tool.start",
      tool_name: "fetch_latest_invoice",
      input: { customer_id: "cust_5829" },
    },
    {
      event_id: eventId(),
      trace_id: "trace_failure_001",
      span_id: "tool_fetch_invoice",
      parent_span_id: "agent_root",
      timestamp_ns: ts(3250),
      duration_ns: 2400 * 1_000_000,
      type: "tool.end",
      tool_name: "fetch_latest_invoice",
      status: "failed",
      error: "Customer has no active invoices",
      latency_ms: 2400,
    },
    {
      event_id: eventId(),
      trace_id: "trace_failure_001",
      span_id: "retry_1",
      parent_span_id: "agent_root",
      timestamp_ns: ts(3300),
      type: "retry",
      attempt: 1,
      max_attempts: 3,
      backoff_ms: 500,
      reason: "tool_failed: fetch_latest_invoice",
      context: "Will retry with backoff",
    },
    {
      event_id: eventId(),
      trace_id: "trace_failure_001",
      span_id: "tool_fetch_invoice_2",
      parent_span_id: "agent_root",
      timestamp_ns: ts(3850),
      type: "tool.start",
      tool_name: "fetch_latest_invoice",
      input: { customer_id: "cust_5829" },
    },
    {
      event_id: eventId(),
      trace_id: "trace_failure_001",
      span_id: "tool_fetch_invoice_2",
      parent_span_id: "agent_root",
      timestamp_ns: ts(6150),
      duration_ns: 2300 * 1_000_000,
      type: "tool.end",
      tool_name: "fetch_latest_invoice",
      status: "failed",
      error: "Database timeout after 2000ms",
      latency_ms: 2300,
    },
    {
      event_id: eventId(),
      trace_id: "trace_failure_001",
      span_id: "agent_root",
      timestamp_ns: ts(6200),
      type: "error",
      error_type: "ToolExecutionError",
      message: "Tool fetch_latest_invoice failed 2 times. Max retries exceeded.",
      context: { tool: "fetch_latest_invoice", attempts: 2 },
    },
    {
      event_id: eventId(),
      trace_id: "trace_failure_001",
      span_id: "agent_root",
      timestamp_ns: ts(8400),
      duration_ns: 8400 * 1_000_000,
      type: "agent.end",
      status: "failed",
      error: "Tool execution failed: fetch_latest_invoice",
    },
  ],
  metadata: {},
};

export const mockMetadataFailure: RunMetadata = {
  trace_id: "trace_failure_001",
  agent_name: "customer_router",
  started_at: now - 1000,
  ended_at: now - 1000 + 8400,
  duration_ms: 8400,
  status: "failed",
  total_cost_usd: 0.041,
  total_tokens: { input: 87, output: 12 },
  provider_count: 1,
  error: {
    type: "ToolExecutionError",
    message: "Tool execution failed: fetch_latest_invoice",
    node_id: "agent_root",
  },
  event_count: 10,
};

/**
 * Scenario 3: Retry storm
 * Quick successive retries, cascading fallbacks
 * Duration: 12.5s, Cost: $0.089
 */
export const mockTraceRetryStorm: Trace = {
  trace_id: "trace_retry_storm_001",
  agent_name: "research_pipeline",
  started_at_ns: ts(0),
  ended_at_ns: ts(12500),
  events: [
    {
      event_id: eventId(),
      trace_id: "trace_retry_storm_001",
      span_id: "agent_root",
      timestamp_ns: ts(0),
      type: "agent.start",
      agent_name: "research_pipeline",
      input: { topic: "quantum computing", depth: "detailed" },
    },
    // LLM call 1 - hits rate limit
    {
      event_id: eventId(),
      trace_id: "trace_retry_storm_001",
      span_id: "llm_1",
      parent_span_id: "agent_root",
      timestamp_ns: ts(50),
      type: "llm.start",
      provider: "openai",
      model: "gpt-4o",
    },
    {
      event_id: eventId(),
      trace_id: "trace_retry_storm_001",
      span_id: "llm_1",
      parent_span_id: "agent_root",
      timestamp_ns: ts(1050),
      duration_ns: 1000 * 1_000_000,
      type: "llm.end",
      provider: "openai",
      model: "gpt-4o",
      prompt: "Research quantum computing...",
      response: "",
      prompt_tokens: 200,
      completion_tokens: 0,
      cost_usd: 0.0,
      latency_ms: 1000,
      finish_reason: "error",
    },
    {
      event_id: eventId(),
      trace_id: "trace_retry_storm_001",
      span_id: "agent_root",
      timestamp_ns: ts(1055),
      type: "error",
      error_type: "RateLimitError",
      message: "OpenAI rate limit exceeded",
    },
    // Retry 1
    {
      event_id: eventId(),
      trace_id: "trace_retry_storm_001",
      span_id: "retry_1",
      parent_span_id: "agent_root",
      timestamp_ns: ts(1100),
      type: "retry",
      attempt: 1,
      max_attempts: 4,
      backoff_ms: 200,
      reason: "RateLimitError",
    },
    {
      event_id: eventId(),
      trace_id: "trace_retry_storm_001",
      span_id: "llm_2",
      parent_span_id: "agent_root",
      timestamp_ns: ts(1350),
      type: "llm.start",
      provider: "openai",
      model: "gpt-4o",
    },
    {
      event_id: eventId(),
      trace_id: "trace_retry_storm_001",
      span_id: "llm_2",
      parent_span_id: "agent_root",
      timestamp_ns: ts(2350),
      duration_ns: 1000 * 1_000_000,
      type: "llm.end",
      provider: "openai",
      model: "gpt-4o",
      prompt: "Research quantum computing...",
      response: "",
      prompt_tokens: 200,
      completion_tokens: 0,
      cost_usd: 0.0,
      latency_ms: 1000,
      finish_reason: "error",
    },
    // Provider switch after 2 failures
    {
      event_id: eventId(),
      trace_id: "trace_retry_storm_001",
      span_id: "agent_root",
      timestamp_ns: ts(2400),
      type: "provider.switch",
      from_provider: "openai",
      to_provider: "anthropic",
      reason: "circuit_breaker",
      context: "OpenAI circuit breaker open (2 failures in 10s)",
    },
    {
      event_id: eventId(),
      trace_id: "trace_retry_storm_001",
      span_id: "retry_2",
      parent_span_id: "agent_root",
      timestamp_ns: ts(2450),
      type: "retry",
      attempt: 2,
      max_attempts: 4,
      backoff_ms: 400,
      reason: "RateLimitError + circuit_breaker",
    },
    // Retry with Anthropic
    {
      event_id: eventId(),
      trace_id: "trace_retry_storm_001",
      span_id: "llm_3",
      parent_span_id: "agent_root",
      timestamp_ns: ts(2900),
      type: "llm.start",
      provider: "anthropic",
      model: "claude-3-5-sonnet-20241022",
    },
    {
      event_id: eventId(),
      trace_id: "trace_retry_storm_001",
      span_id: "llm_3",
      parent_span_id: "agent_root",
      timestamp_ns: ts(4900),
      duration_ns: 2000 * 1_000_000,
      type: "llm.end",
      provider: "anthropic",
      model: "claude-3-5-sonnet-20241022",
      prompt: "Research quantum computing...",
      response:
        "Quantum computing harnesses quantum mechanics principles... [detailed explanation]",
      prompt_tokens: 220,
      completion_tokens: 1024,
      cost_usd: 0.0418,
      latency_ms: 2000,
      finish_reason: "stop",
    },
    {
      event_id: eventId(),
      trace_id: "trace_retry_storm_001",
      span_id: "agent_root",
      timestamp_ns: ts(12500),
      duration_ns: 12500 * 1_000_000,
      type: "agent.end",
      status: "success",
      output: { research: "Detailed quantum computing research provided" },
    },
  ],
  metadata: {},
};

export const mockMetadataRetryStorm: RunMetadata = {
  trace_id: "trace_retry_storm_001",
  agent_name: "research_pipeline",
  started_at: now - 1000,
  ended_at: now - 1000 + 12500,
  duration_ms: 12500,
  status: "success",
  total_cost_usd: 0.089,
  total_tokens: { input: 620, output: 1024 },
  provider_count: 2,
  event_count: 14,
};

/**
 * All mock traces
 */
export const ALL_MOCK_TRACES = [
  mockTraceSuccess,
  mockTraceFailure,
  mockTraceRetryStorm,
];

export const ALL_MOCK_METADATA = [
  mockMetadataSuccess,
  mockMetadataFailure,
  mockMetadataRetryStorm,
];
