//! Foundation-layer microbenchmarks: ID generation, hashing, HLC.

use criterion::{black_box, criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};

use reflara_core::{ContentHash, Hasher, Hlc, Id, RunId};

fn bench_random_run_id(c: &mut Criterion) {
    c.bench_function("random_run_id", |b| b.iter(|| black_box(RunId::random())));
}

fn bench_id_hex_round_trip(c: &mut Criterion) {
    let id = RunId::random();
    c.bench_function("id_to_hex_then_parse", |b| {
        b.iter(|| {
            let s = id.to_hex();
            let back: RunId = reflara_core::Id::parse_hex(&s).unwrap();
            black_box(back);
        })
    });
}

fn bench_blake3(c: &mut Criterion) {
    let mut group = c.benchmark_group("blake3");
    for size in [64usize, 1024, 65_536, 1_048_576] {
        let buf = vec![0xA5u8; size];
        group.throughput(Throughput::Bytes(size as u64));
        group.bench_with_input(BenchmarkId::from_parameter(size), &buf, |b, buf| {
            b.iter(|| black_box(ContentHash::of(buf)));
        });
    }
    group.finish();
}

fn bench_streaming_blake3(c: &mut Criterion) {
    let buf = vec![0xA5u8; 1_048_576];
    c.bench_function("blake3_streaming_1mib_4chunks", |b| {
        b.iter(|| {
            let mut h = Hasher::new();
            h.update(&buf[..262_144]);
            h.update(&buf[262_144..524_288]);
            h.update(&buf[524_288..786_432]);
            h.update(&buf[786_432..]);
            black_box(h.finalize());
        });
    });
}

fn bench_hlc_tick(c: &mut Criterion) {
    let clock = Hlc::new();
    c.bench_function("hlc_tick_single_thread", |b| {
        b.iter(|| black_box(clock.tick()));
    });
}

criterion_group!(
    benches,
    bench_random_run_id,
    bench_id_hex_round_trip,
    bench_blake3,
    bench_streaming_blake3,
    bench_hlc_tick
);
criterion_main!(benches);

#[allow(dead_code)]
fn _avoid_unused() {
    let _: Id<reflara_core::id::Run> = Id::zero();
}
