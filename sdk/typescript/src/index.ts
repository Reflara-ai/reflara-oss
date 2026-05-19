/**
 * @reflara/sdk — TypeScript SDK for the Reflara distributed AI runtime
 *
 * @example
 * ```ts
 * import { NeurouteClient, NeurouteStream } from "@reflara/sdk";
 *
 * // HTTP client
 * const client = new NeurouteClient({ baseUrl: "http://localhost:3002" });
 * const metrics = await client.getMetrics();
 *
 * // WebSocket stream
 * const stream = new NeurouteStream({
 *   channels: ["events", "graph", "metrics"],
 * }).connect();
 *
 * stream.on("graph", (env) => {
 *   console.log("graph diff:", env.data);
 * });
 *
 * // Async iteration
 * for await (const env of stream.iter("events")) {
 *   if (env.data.kind === "span_completed") break;
 * }
 *
 * // Wait for a specific event
 * const completion = await stream.nextEvent("graph", env => env.data.kind === "run_complete");
 * ```
 */

export { NeurouteClient } from "./client";
export { NeurouteStream } from "./stream";
export type {
  NeurouteClientConfig,
} from "./client";
export type {
  StreamConfig,
  StreamStatus,
} from "./stream";
export * from "./types";
