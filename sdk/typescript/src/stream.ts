/**
 * Reflara gateway WebSocket streaming client.
 *
 * Connects directly to the Rust gateway for realtime channel subscriptions.
 * Supports automatic reconnect with exponential backoff, run-scoped filtering,
 * and typed channel handlers.
 */

import type {
  GatewayChannel,
  GatewayEnvelope,
  GatewayEventHandler,
} from "./types";

export type StreamStatus = "connecting" | "open" | "closed" | "error";

export interface StreamConfig {
  /** WebSocket URL of the runtimed gateway. Default: ws://localhost:3002/v1/gateway/ws */
  url?: string;
  /** Channels to subscribe to on connect. */
  channels?: GatewayChannel[];
  /** Optional run_id filter for scoped channels (events, spans, graph, replay). */
  runId?: string;
  /** Reconnect delay in milliseconds. Default: 1 000. */
  reconnectDelayMs?: number;
  /** Maximum reconnect backoff. Default: 30 000. */
  maxBackoffMs?: number;
  /** Called when the connection status changes. */
  onStatusChange?: (status: StreamStatus) => void;
}

const DEFAULT_WS_URL = "ws://localhost:3002/v1/gateway/ws";
const MAX_BACKOFF    = 30_000;

export class NeurouteStream {
  private ws: WebSocket | null = null;
  private readonly config: Required<Omit<StreamConfig, "runId" | "onStatusChange">> & Pick<StreamConfig, "runId" | "onStatusChange">;
  private status: StreamStatus = "closed";
  private attempt = 0;
  private timer: ReturnType<typeof setTimeout> | null = null;
  private destroyed = false;

  private readonly handlers = new Map<GatewayChannel | "*", Set<GatewayEventHandler>>();

  constructor(config: StreamConfig = {}) {
    this.config = {
      url:               config.url              ?? DEFAULT_WS_URL,
      channels:          config.channels         ?? [],
      reconnectDelayMs:  config.reconnectDelayMs ?? 1_000,
      maxBackoffMs:      config.maxBackoffMs      ?? MAX_BACKOFF,
      runId:             config.runId,
      onStatusChange:    config.onStatusChange,
    };
  }

  // ── Connection ──────────────────────────────────────────────────────────────

  /** Open the WebSocket connection. Call once. */
  connect(): this {
    if (this.destroyed) throw new Error("NeurouteStream has been destroyed");
    this._connect();
    return this;
  }

  private _connect(): void {
    if (this.destroyed) return;
    this._clearTimer();
    this.ws?.close();

    this.ws = new WebSocket(this.config.url);
    this._setStatus("connecting");

    this.ws.onopen = () => {
      if (this.destroyed) return;
      this.attempt = 0;
      this._setStatus("open");
      this._sendSubscribe();
    };

    this.ws.onclose = () => {
      if (this.destroyed) return;
      this._setStatus("closed");
      const delay = Math.min(
        this.config.maxBackoffMs,
        this.config.reconnectDelayMs * Math.pow(2, this.attempt)
      );
      this.attempt += 1;
      this.timer = setTimeout(() => this._connect(), delay);
    };

    this.ws.onerror = () => {
      if (!this.destroyed) this._setStatus("error");
    };

    this.ws.onmessage = (evt) => {
      if (this.destroyed) return;
      try {
        const env = JSON.parse(evt.data as string) as GatewayEnvelope;
        if (env.ch === "pong" || env.ch === "welcome") return;
        this._dispatch(env);
      } catch {
        /* non-JSON frames are silently ignored */
      }
    };
  }

  /** Close the connection permanently. */
  destroy(): void {
    this.destroyed = true;
    this._clearTimer();
    this.ws?.close();
    this.handlers.clear();
  }

  /** Send a raw message (WebSocket must be open). */
  send(msg: unknown): boolean {
    if (this.ws?.readyState === WebSocket.OPEN) {
      this.ws.send(JSON.stringify(msg));
      return true;
    }
    return false;
  }

  // ── Subscription management ─────────────────────────────────────────────────

  /** Subscribe to additional channels at runtime. */
  subscribe(channels: GatewayChannel[], runId?: string): void {
    this.send({ op: "subscribe", channels, run_id: runId ?? this.config.runId });
  }

  /** Unsubscribe from channels. */
  unsubscribe(channels: GatewayChannel[]): void {
    this.send({ op: "unsubscribe", channels });
  }

  /** Update the run_id filter. */
  setRunFilter(runId: string | null): void {
    this.config.runId = runId ?? undefined;
    this.send({ op: "set_run_filter", run_id: runId });
  }

  /** Request an immediate snapshot for a channel. */
  requestSnapshot(channel: GatewayChannel, runId?: string): void {
    this.send({ op: "request_snapshot", channel, run_id: runId });
  }

  /** Send a ping. */
  ping(): void {
    this.send({ op: "ping" });
  }

  // ── Event handling ──────────────────────────────────────────────────────────

  /**
   * Register a handler for a specific channel, or `"*"` for all channels.
   *
   * Returns an unsubscribe function.
   *
   * @example
   * ```ts
   * const off = stream.on("metrics", (env) => {
   *   console.log("metrics:", env.data);
   * });
   * // Later:
   * off(); // unregister
   * ```
   */
  on<T = unknown>(
    channel: GatewayChannel | "*",
    handler: GatewayEventHandler<T>
  ): () => void {
    if (!this.handlers.has(channel)) {
      this.handlers.set(channel, new Set());
    }
    const set = this.handlers.get(channel)!;
    set.add(handler as GatewayEventHandler);
    return () => set.delete(handler as GatewayEventHandler);
  }

  /**
   * Register a one-time handler that auto-removes after the first match.
   */
  once<T = unknown>(
    channel: GatewayChannel,
    handler: GatewayEventHandler<T>
  ): () => void {
    const wrapper: GatewayEventHandler<T> = (env) => {
      handler(env);
      off();
    };
    const off = this.on(channel, wrapper);
    return off;
  }

  /**
   * Return a Promise that resolves with the next envelope on `channel`.
   * Optionally pass a predicate to wait for a specific envelope.
   */
  nextEvent<T = unknown>(
    channel: GatewayChannel,
    predicate?: (env: GatewayEnvelope<T>) => boolean,
    timeoutMs = 30_000
  ): Promise<GatewayEnvelope<T>> {
    return new Promise((resolve, reject) => {
      const timer = setTimeout(
        () => { off(); reject(new Error(`Timeout waiting for ${channel} event`)); },
        timeoutMs
      );
      const off = this.once<T>(channel, (env) => {
        if (!predicate || predicate(env)) {
          clearTimeout(timer);
          resolve(env);
        }
      });
    });
  }

  // ── Async iteration ──────────────────────────────────────────────────────────

  /**
   * Async iterator over all envelopes on a channel.
   *
   * @example
   * ```ts
   * for await (const env of stream.iter("events")) {
   *   console.log(env.data);
   * }
   * ```
   */
  async *iter<T = unknown>(channel: GatewayChannel): AsyncGenerator<GatewayEnvelope<T>> {
    const queue: GatewayEnvelope<T>[] = [];
    let resolve: (() => void) | null = null;

    const off = this.on<T>(channel, (env) => {
      queue.push(env);
      resolve?.();
      resolve = null;
    });

    try {
      while (!this.destroyed) {
        if (queue.length > 0) {
          yield queue.shift()!;
        } else {
          await new Promise<void>(r => { resolve = r; });
        }
      }
    } finally {
      off();
    }
  }

  // ── Status ──────────────────────────────────────────────────────────────────

  get currentStatus(): StreamStatus { return this.status; }
  get isOpen(): boolean { return this.status === "open"; }

  // ── Private helpers ─────────────────────────────────────────────────────────

  private _setStatus(s: StreamStatus): void {
    this.status = s;
    this.config.onStatusChange?.(s);
  }

  private _sendSubscribe(): void {
    if (this.config.channels.length > 0 || this.config.runId) {
      this.send({
        op: "subscribe",
        channels: this.config.channels,
        run_id: this.config.runId,
      });
    }
  }

  private _dispatch(env: GatewayEnvelope): void {
    const ch = env.ch as GatewayChannel;
    this.handlers.get(ch)?.forEach(h => h(env));
    this.handlers.get("*")?.forEach(h => h(env));
  }

  private _clearTimer(): void {
    if (this.timer) { clearTimeout(this.timer); this.timer = null; }
  }
}
