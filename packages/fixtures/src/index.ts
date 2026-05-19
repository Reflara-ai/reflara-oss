/**
 * @reflara/fixtures — deterministic seed data for Reflara UIs.
 *
 * The frontend (and demos / docs) consume these fixtures to render coherent
 * state without a live kernel. When the production backend is wired into a
 * surface, swap fixture imports for real API calls — fixture data must not
 * ship to production traffic.
 */
export * from "./mock-runtime";
export * from "./mock-trace";
