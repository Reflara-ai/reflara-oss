//! Index benchmarks: build, span lookup, time-range, ID lookup.

use criterion::{black_box, criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};

use reflara_core::{Hlc, Id, RunId};
use reflara_events::builder::{EventBuilder, EventContext};
use reflara_events::{EventKind, ProviderKind};
use reflara_index::ReplayIndex;
use reflara_replay::ReplayArtifact;

fn artifact_with_spans(spans: usize, events_per_span: usize) -> ReplayArtifact {
    let trace_id = RunId::random();
    let clock = Hlc::new();
    let mut events = Vec::new();
    for _ in 0..spans {
        let span = Id::random();
        let ctx = EventContext::new(trace_id, span);
        let b = EventBuilder::new(&ctx).with_clock(&clock);
        events.push(b.agent_start("a", None));
        for _ in 1..events_per_span {
            events.push(b.llm_start(ProviderKind::parse("openai"), "gpt-4"));
        }
    }
    ReplayArtifact::from_events(trace_id, "idx", events, serde_json::Value::Null)
}

fn bench_build(c: &mut Criterion) {
    let mut group = c.benchmark_group("index_build");
    for n in [1_000usize, 10_000, 50_000] {
        let artifact = artifact_with_spans(n / 10, 10);
        group.throughput(Throughput::Elements(artifact.events.len() as u64));
        group.bench_with_input(BenchmarkId::from_parameter(n), &artifact, |b, art| {
            b.iter(|| black_box(ReplayIndex::build(art)));
        });
    }
    group.finish();
}

fn bench_lookup(c: &mut Criterion) {
    let artifact = artifact_with_spans(1_000, 10);
    let index = ReplayIndex::build(&artifact);
    let event_ids: Vec<_> = artifact.events.iter().map(|e| e.event_id).collect();
    let mut i = 0;
    c.bench_function("index_lookup_by_event_id", |b| {
        b.iter(|| {
            let id = event_ids[i % event_ids.len()];
            i += 1;
            black_box(index.find_by_id(&id))
        });
    });
}

fn bench_kind_filter(c: &mut Criterion) {
    let artifact = artifact_with_spans(1_000, 10);
    let index = ReplayIndex::build(&artifact);
    c.bench_function("index_kind_filter_llm_start", |b| {
        b.iter(|| black_box(index.find_by_kind(EventKind::LlmStart)));
    });
}

fn bench_range(c: &mut Criterion) {
    let artifact = artifact_with_spans(1_000, 10);
    let index = ReplayIndex::build(&artifact);
    let lo = artifact.events[0].timestamp_ns;
    let hi = artifact.events.last().unwrap().timestamp_ns;
    let mid_lo = (lo + hi) / 4;
    let mid_hi = mid_lo * 3;
    c.bench_function("index_time_range_middle_50pct", |b| {
        b.iter(|| black_box(index.find_in_range(mid_lo, mid_hi)));
    });
}

criterion_group!(
    benches,
    bench_build,
    bench_lookup,
    bench_kind_filter,
    bench_range
);
criterion_main!(benches);
