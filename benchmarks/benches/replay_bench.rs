//! Replay benchmarks: encode, decode, hash, validate, build artifact.

use criterion::{black_box, criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};

use reflara_core::{Hlc, Id, RunId};
use reflara_events::builder::{EventBuilder, EventContext};
use reflara_events::{FinishReason, ProviderKind, RunStatus};
use reflara_replay::{ReplayArtifact, ReplayReader, ReplayWriter, WriteOptions};

fn synthetic_artifact(n: usize) -> ReplayArtifact {
    let trace_id = RunId::random();
    let ctx = EventContext::new(trace_id, Id::random());
    let clock = Hlc::new();
    let b = EventBuilder::new(&ctx).with_clock(&clock);
    let mut events = vec![b.agent_start("benchmark", None)];
    for _ in 0..n {
        let start = b.llm_start(ProviderKind::parse("openai"), "gpt-4o-mini");
        let start_ts = start.timestamp_ns;
        events.push(start);
        events.push(b.llm_end(
            ProviderKind::parse("openai"),
            "gpt-4o-mini",
            "what is a tachyon?",
            "Quanta of hypothetical faster-than-light particles.",
            12,
            34,
            0.0007,
            FinishReason::Stop,
            start_ts,
        ));
    }
    events.push(b.agent_end(RunStatus::Success, None));
    ReplayArtifact::from_events(trace_id, "benchmark", events, serde_json::Value::Null)
}

fn bench_encode(c: &mut Criterion) {
    let mut group = c.benchmark_group("replay_encode");
    for n in [100usize, 1_000, 10_000] {
        let artifact = synthetic_artifact(n);
        group.throughput(Throughput::Elements(artifact.events.len() as u64));
        group.bench_with_input(
            BenchmarkId::new("zstd", n),
            &artifact,
            |b, artifact| {
                let writer = ReplayWriter::new();
                b.iter(|| black_box(writer.encode(artifact).unwrap()));
            },
        );
        group.bench_with_input(
            BenchmarkId::new("none", n),
            &artifact,
            |b, artifact| {
                let writer = ReplayWriter::with_options(WriteOptions {
                    compress: false,
                    compression_level: 0,
                });
                b.iter(|| black_box(writer.encode(artifact).unwrap()));
            },
        );
    }
    group.finish();
}

fn bench_decode(c: &mut Criterion) {
    let mut group = c.benchmark_group("replay_decode");
    for n in [100usize, 1_000, 10_000] {
        let artifact = synthetic_artifact(n);
        let writer = ReplayWriter::new();
        let bytes = writer.encode(&artifact).unwrap();
        group.throughput(Throughput::Elements(artifact.events.len() as u64));
        group.bench_with_input(BenchmarkId::from_parameter(n), &bytes, |b, bytes| {
            b.iter(|| black_box(ReplayReader::decode(bytes).unwrap()));
        });
    }
    group.finish();
}

fn bench_hash_events(c: &mut Criterion) {
    let mut group = c.benchmark_group("hash_events");
    for n in [100usize, 1_000, 10_000] {
        let artifact = synthetic_artifact(n);
        group.throughput(Throughput::Elements(artifact.events.len() as u64));
        group.bench_with_input(BenchmarkId::from_parameter(n), &artifact, |b, art| {
            b.iter(|| black_box(reflara_replay::artifact::hash_events(&art.events)));
        });
    }
    group.finish();
}

fn bench_validate(c: &mut Criterion) {
    let mut group = c.benchmark_group("validate");
    for n in [100usize, 1_000, 10_000] {
        let artifact = synthetic_artifact(n);
        group.throughput(Throughput::Elements(artifact.events.len() as u64));
        group.bench_with_input(BenchmarkId::from_parameter(n), &artifact, |b, art| {
            b.iter(|| black_box(reflara_validate::validate(art)));
        });
    }
    group.finish();
}

criterion_group!(
    benches,
    bench_encode,
    bench_decode,
    bench_hash_events,
    bench_validate
);
criterion_main!(benches);
