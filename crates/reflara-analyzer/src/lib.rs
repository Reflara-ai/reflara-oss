//! Pluggable offline analyzers for Reflara replay artifacts.
//!
//! An [`Analyzer`] is a small, stateless inspector that walks a
//! [`ReplayArtifact`] and emits [`Finding`]s. Analyzers are
//! intentionally simple — they're meant to be a foothold for
//! downstream tooling (Jupyter notebooks, custom CLIs, internal CI
//! gates) without leaking into the hosted product's territory.
//!
//! # What this crate is — and is not
//!
//! - **Yes**: rules of thumb that operate on aggregates ("p95 of
//!   `llm.end` durations is over 5s"), per-event rules ("more than 3
//!   retry events on a single span"), structural rules ("a span has
//!   no `*.end` event").
//! - **No**: semantic understanding of LLM outputs, causal
//!   attribution, anomaly detection trained on hosted data, or any
//!   "why" reasoning. Those are part of the hosted product on
//!   purpose. See `docs/OSS_BOUNDARY.md`.
//!
//! # Writing your own analyzer
//!
//! ```no_run
//! use reflara_analyzer::{Analyzer, AnalyzerCtx, Finding};
//!
//! #[derive(Debug)]
//! struct ManySpans;
//! impl Analyzer for ManySpans {
//!     fn name(&self) -> &'static str { "many_spans" }
//!     fn analyze(&self, ctx: &AnalyzerCtx<'_>) -> Vec<Finding> {
//!         if ctx.index.spans.by_span.len() > 100 {
//!             vec![Finding::warn(
//!                 "MANY_SPANS",
//!                 format!("trace has {} spans", ctx.index.spans.by_span.len()),
//!             )]
//!         } else {
//!             vec![]
//!         }
//!     }
//! }
//! ```
//!
//! Register and run it:
//!
//! ```no_run
//! # use reflara_analyzer::{AnalyzerRegistry, AnalyzerCtx};
//! # use reflara_replay::ReplayArtifact;
//! # fn demo(artifact: ReplayArtifact) {
//! let mut reg = AnalyzerRegistry::with_builtins();
//! // reg.register(Box::new(MyAnalyzer));
//! let report = reg.run(&artifact);
//! # }
//! ```

#![forbid(unsafe_code)]
#![deny(rust_2018_idioms)]
#![warn(missing_docs)]

pub mod builtins;
pub mod registry;
pub mod types;

pub use builtins::{
    CostOutliers, ErrorRate, LongRunningSpan, RetryHotspots, SlowLlmCalls,
};
pub use registry::AnalyzerRegistry;
pub use types::{Analyzer, AnalyzerCtx, AnalyzerReport, Finding, Severity};
