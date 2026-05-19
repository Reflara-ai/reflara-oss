/**
 * @reflara/execution-types — canonical execution event + runtime schemas.
 *
 * The root barrel re-exports `trace.ts` only. The other barrels
 * (`runtime`, `gateway`, `workflow`) historically have intentional name
 * collisions with trace (e.g. `ProviderType`, `ExecutionGraph`) — they live
 * in separate subpath exports so callers stay explicit:
 *
 *   import { TraceEvent } from "@reflara/execution-types";
 *   import { RuntimeRun } from "@reflara/execution-types/runtime";
 *   import { GatewayEnvelope } from "@reflara/execution-types/gateway";
 *   import { WorkflowDefinition } from "@reflara/execution-types/workflow";
 */
export * from "./trace";
