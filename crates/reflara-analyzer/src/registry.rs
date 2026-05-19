//! Analyzer registry.

use reflara_index::ReplayIndex;
use reflara_replay::ReplayArtifact;

use crate::builtins;
use crate::types::{Analyzer, AnalyzerCtx, AnalyzerReport};

/// Collection of analyzers run together against an artifact.
///
/// The registry holds boxed analyzers and runs each one with a shared
/// [`AnalyzerCtx`]. Each finding the analyzers return is decorated
/// with the analyzer's name so downstream tools can filter by author.
#[derive(Debug, Default)]
pub struct AnalyzerRegistry {
    analyzers: Vec<Box<dyn Analyzer>>,
}

impl AnalyzerRegistry {
    /// Construct an empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Construct a registry with all bundled analyzers pre-registered.
    /// The order here is the order they run in.
    pub fn with_builtins() -> Self {
        let mut reg = Self::new();
        reg.register(Box::new(builtins::SlowLlmCalls::default()));
        reg.register(Box::new(builtins::RetryHotspots::default()));
        reg.register(Box::new(builtins::CostOutliers::default()));
        reg.register(Box::new(builtins::ErrorRate::default()));
        reg.register(Box::new(builtins::LongRunningSpan::default()));
        reg
    }

    /// Register an analyzer.
    pub fn register(&mut self, analyzer: Box<dyn Analyzer>) -> &mut Self {
        self.analyzers.push(analyzer);
        self
    }

    /// Number of registered analyzers.
    pub fn len(&self) -> usize {
        self.analyzers.len()
    }

    /// `true` if no analyzers are registered.
    pub fn is_empty(&self) -> bool {
        self.analyzers.is_empty()
    }

    /// Names of all registered analyzers, in run order.
    pub fn names(&self) -> Vec<&'static str> {
        self.analyzers.iter().map(|a| a.name()).collect()
    }

    /// Run every registered analyzer.
    pub fn run(&self, artifact: &ReplayArtifact) -> AnalyzerReport {
        let index = ReplayIndex::build(artifact);
        self.run_with_index(artifact, &index)
    }

    /// Run every registered analyzer using a pre-built index. Useful
    /// when you already have an index for other purposes and want to
    /// avoid rebuilding.
    pub fn run_with_index(
        &self,
        artifact: &ReplayArtifact,
        index: &ReplayIndex,
    ) -> AnalyzerReport {
        let ctx = AnalyzerCtx { artifact, index };
        let mut report = AnalyzerReport::default();
        for analyzer in &self.analyzers {
            let name = analyzer.name();
            let findings = analyzer.analyze(&ctx);
            for mut f in findings {
                if f.analyzer.is_none() {
                    f.analyzer = Some(name.to_string());
                }
                report.findings.push(f);
            }
        }
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct EverythingIsFine;
    impl Analyzer for EverythingIsFine {
        fn name(&self) -> &'static str {
            "everything_is_fine"
        }
        fn analyze(&self, _ctx: &AnalyzerCtx<'_>) -> Vec<crate::Finding> {
            Vec::new()
        }
    }

    #[derive(Debug)]
    struct AlwaysWarns;
    impl Analyzer for AlwaysWarns {
        fn name(&self) -> &'static str {
            "always_warns"
        }
        fn analyze(&self, _ctx: &AnalyzerCtx<'_>) -> Vec<crate::Finding> {
            vec![crate::Finding::warn("TEST_WARN", "test")]
        }
    }

    fn empty_artifact() -> ReplayArtifact {
        ReplayArtifact::from_events(
            reflara_core::RunId::random(),
            "empty",
            Vec::new(),
            serde_json::Value::Null,
        )
    }

    #[test]
    fn empty_registry_returns_no_findings() {
        let reg = AnalyzerRegistry::new();
        let report = reg.run(&empty_artifact());
        assert!(report.findings.is_empty());
        assert!(report.is_ok());
    }

    #[test]
    fn analyzer_name_is_stamped_on_findings() {
        let mut reg = AnalyzerRegistry::new();
        reg.register(Box::new(AlwaysWarns));
        let report = reg.run(&empty_artifact());
        assert_eq!(report.findings.len(), 1);
        assert_eq!(report.findings[0].analyzer.as_deref(), Some("always_warns"));
    }

    #[test]
    fn registration_preserves_order() {
        let mut reg = AnalyzerRegistry::new();
        reg.register(Box::new(EverythingIsFine));
        reg.register(Box::new(AlwaysWarns));
        assert_eq!(reg.names(), vec!["everything_is_fine", "always_warns"]);
    }
}
