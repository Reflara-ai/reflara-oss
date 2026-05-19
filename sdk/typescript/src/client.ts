/**
 * Reflara runtime HTTP client.
 *
 * Connects directly to the Rust `runtimed` process for run lifecycle
 * management, graph queries, metrics, and topology.
 */

import type {
  GraphResponse,
  MetricsSnapshot,
  NeurouteError,
  ReplayInfoResponse,
  RunListResponse,
  RunRecord,
  SpansResponse,
  SubmitRunRequest,
  TopologySnapshot,
} from "./types";
import { NeurouteError as NeurouteErrorClass } from "./types";

export interface NeurouteClientConfig {
  /** Base URL of the runtimed HTTP API. Default: http://localhost:3002 */
  baseUrl?: string;
  /** Optional Bearer token or API key (nr_...) for authenticated calls. */
  token?: string;
  /** Request timeout in milliseconds. Default: 30 000. */
  timeoutMs?: number;
}

const DEFAULT_BASE_URL = "http://localhost:3002";

export class NeurouteClient {
  private readonly baseUrl: string;
  private token?: string;
  private readonly timeoutMs: number;

  constructor(config: NeurouteClientConfig = {}) {
    this.baseUrl   = (config.baseUrl ?? DEFAULT_BASE_URL).replace(/\/$/, "");
    this.token     = config.token;
    this.timeoutMs = config.timeoutMs ?? 30_000;
  }

  /** Replace the auth token without constructing a new client. */
  setToken(token: string | undefined): void {
    this.token = token;
  }

  // ── Internal fetch ──────────────────────────────────────────────────────────

  private async request<T>(
    path: string,
    init: RequestInit = {}
  ): Promise<T> {
    const url = `${this.baseUrl}${path}`;
    const headers: Record<string, string> = {
      "Content-Type": "application/json",
    };
    if (this.token) {
      headers["Authorization"] = `Bearer ${this.token}`;
    }

    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), this.timeoutMs);

    let res: Response;
    try {
      res = await fetch(url, {
        ...init,
        headers: { ...headers, ...init.headers },
        signal: controller.signal,
      });
    } catch (err: unknown) {
      clearTimeout(timer);
      if (err instanceof Error && err.name === "AbortError") {
        throw new NeurouteErrorClass(`Request timed out after ${this.timeoutMs}ms`);
      }
      throw new NeurouteErrorClass(
        `Network error: ${err instanceof Error ? err.message : String(err)}`
      );
    }
    clearTimeout(timer);

    if (res.status === 204) return undefined as T;

    if (!res.ok) {
      const body = await res.text().catch(() => res.statusText);
      throw new NeurouteErrorClass(
        `runtimed ${res.status}: ${body}`,
        res.status,
        body
      );
    }

    return res.json() as Promise<T>;
  }

  // ── Health ──────────────────────────────────────────────────────────────────

  /** Check daemon liveness. Returns `true` when the daemon responds. */
  async ping(): Promise<boolean> {
    try {
      await this.request("/health");
      return true;
    } catch {
      return false;
    }
  }

  // ── Run lifecycle ───────────────────────────────────────────────────────────

  /**
   * Submit a new DAG execution run.
   *
   * @example
   * ```ts
   * const run = await client.submitRun({
   *   project_id: "proj_abc",
   *   nodes: [
   *     { kind: "llm_inference", label: "Summarize", model_name: "gpt-4o" },
   *   ],
   * });
   * console.log("Run ID:", run.run_id);
   * ```
   */
  async submitRun(request: SubmitRunRequest): Promise<{ run_id: string }> {
    return this.request<{ run_id: string }>("/api/v1/runs", {
      method: "POST",
      body: JSON.stringify(request),
    });
  }

  /** List active and recent run IDs. */
  async listRuns(projectId: string): Promise<RunListResponse> {
    return this.request<RunListResponse>(`/api/v1/runs?project_id=${projectId}`);
  }

  /** Get run record from the kernel registry. */
  async getRun(runId: string): Promise<RunRecord> {
    return this.request<RunRecord>(`/api/runs/${runId}`);
  }

  /** Cancel a live run. */
  async cancelRun(runId: string): Promise<void> {
    return this.request<void>(`/api/runs/${runId}/cancel`, { method: "POST" });
  }

  /** Trigger an immediate checkpoint. */
  async checkpointRun(runId: string): Promise<{ run_id: string; checkpoint_seq: number }> {
    return this.request(`/api/runs/${runId}/checkpoint`, { method: "POST" });
  }

  // ── Graph ───────────────────────────────────────────────────────────────────

  /** Reconstruct the execution graph from the event log. */
  async getGraph(runId: string): Promise<GraphResponse> {
    return this.request<GraphResponse>(`/api/runs/${runId}/graph`);
  }

  /** Get all spans for a run. */
  async getSpans(runId: string): Promise<SpansResponse> {
    return this.request<SpansResponse>(`/api/runs/${runId}/spans`);
  }

  // ── Replay ──────────────────────────────────────────────────────────────────

  /** Start a replay stream for a run (returns 202 immediately). */
  async startReplay(runId: string, liveTail = false): Promise<{ run_id: string; live_tail: boolean }> {
    return this.request(`/api/replay/${runId}`, {
      method: "POST",
      body: JSON.stringify({ live_tail: liveTail }),
    });
  }

  /** Get replay metadata (frame count, LSN). */
  async getReplayInfo(runId: string): Promise<ReplayInfoResponse> {
    return this.request<ReplayInfoResponse>(`/api/replay/${runId}/info`);
  }

  // ── Metrics ─────────────────────────────────────────────────────────────────

  /** Get the full runtime metrics snapshot. */
  async getMetrics(): Promise<MetricsSnapshot> {
    return this.request<MetricsSnapshot>("/api/metrics");
  }

  /**
   * Get Prometheus-format metrics.
   * Returns the raw text/plain; version=0.0.4 exposition.
   */
  async getPrometheusMetrics(): Promise<string> {
    const url = `${this.baseUrl}/api/metrics/prometheus`;
    const res = await fetch(url, {
      headers: this.token ? { Authorization: `Bearer ${this.token}` } : {},
    });
    if (!res.ok) throw new NeurouteErrorClass(`${res.status}: ${res.statusText}`, res.status);
    return res.text();
  }

  // ── Topology ─────────────────────────────────────────────────────────────────

  /** Get the full topology snapshot (nodes + latency matrix). */
  async getTopology(): Promise<TopologySnapshot> {
    return this.request<TopologySnapshot>("/api/topology");
  }

  // ── Runtime ──────────────────────────────────────────────────────────────────

  /** Get overall runtime status. */
  async getRuntimeStatus(): Promise<unknown> {
    return this.request("/api/runtime");
  }

  /** Get raw kernel stats. */
  async getKernelStats(): Promise<import("./types").KernelStats> {
    return this.request("/api/runtime/kernel");
  }
}
