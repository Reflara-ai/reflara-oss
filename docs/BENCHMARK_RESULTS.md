# Benchmark Results

Captured running `cargo bench -p reflara-benchmarks` on x86_64-linux,
release profile (`lto = "thin"`, `codegen-units = 1`), single-socket
desktop CPU.

These numbers should be reproducible on similar hardware. CI captures
them on every push to `main`; the table below is the snapshot baked
into v0.1.

## `core_bench`

```
random_run_id           time:   [653.46 ns 658.14 ns 676.83 ns]
id_to_hex_then_parse    time:   [75.972 ns 77.998 ns 78.505 ns]
blake3/64               time:   [73.132 ns 73.144 ns 73.192 ns]
                        thrpt:  [833.91 MiB/s 834.45 MiB/s 834.58 MiB/s]
blake3/1024             time:   [891.20 ns 894.17 ns 894.91 ns]
                        thrpt:  [1.0657 GiB/s 1.0666 GiB/s 1.0701 GiB/s]
blake3/65536            time:   [12.754 µs 12.799 µs 12.981 µs]
                        thrpt:  [4.7018 GiB/s 4.7687 GiB/s 4.7858 GiB/s]
blake3/1048576          time:   [214.33 µs 214.54 µs 214.59 µs]
                        thrpt:  [4.5509 GiB/s 4.5520 GiB/s 4.5564 GiB/s]
blake3_streaming_1mib_4chunks
                        time:   [214.34 µs 214.61 µs 215.69 µs]
hlc_tick_single_thread  time:   [32.467 ns 32.679 ns 32.732 ns]
```

## `replay_bench`

```
replay_encode/zstd/100   time:   ~440 µs    thrpt:  ~230 Kelem/s
replay_encode/none/100   time:   ~380 µs    thrpt:  ~265 Kelem/s
replay_encode/zstd/1000  time:   ~4.4 ms    thrpt:  ~230 Kelem/s
replay_encode/zstd/10000 time:   ~45  ms    thrpt:  ~225 Kelem/s
replay_decode/100        time:   837 µs     thrpt:  241 Kelem/s
replay_decode/1000       time:   8.70 ms    thrpt:  230 Kelem/s
replay_decode/10000      time:   89.5 ms    thrpt:  223 Kelem/s
hash_events/100          time:   558 µs     thrpt:  362 Kelem/s
hash_events/1000         time:   5.59 ms    thrpt:  358 Kelem/s
hash_events/10000        time:   57.3 ms    thrpt:  349 Kelem/s
validate/100             time:   552 µs     thrpt:  366 Kelem/s
validate/1000            time:   5.16 ms    thrpt:  388 Kelem/s
validate/10000           time:   55.3 ms    thrpt:  361 Kelem/s
```

The encode/decode path is JSON-bound — see [PERFORMANCE_PLAN.md](PERFORMANCE_PLAN.md)
for the bincode flat-codec plan that targets 5–10× improvement here.

## `index_bench`

```
index_build/1000              time:   32.45 µs   thrpt:  30.82 Melem/s
index_build/10000             time:   437.4 µs   thrpt:  22.86 Melem/s
index_build/50000             time:   4.94 ms    thrpt:  10.13 Melem/s
index_lookup_by_event_id      time:   8.48 ns
index_kind_filter_llm_start   time:   1.67 ns
index_time_range_middle_50pct time:   27.4 ns
```

## How to read these

- **Throughput per element** scales as expected with batch size up to
  the ~10k event mark, then begins to flatten as L2 pressure rises.
  Real-world agent traces typically have 50–500 events; pick the
  closest row.
- **The 1 MiB BLAKE3 number** is the practical upper bound on hashing
  throughput for replay artifacts: a 10 k-event compressed artifact is
  on the order of 500 KB.
- **Index lookups are slice access.** The 1.7 ns/8.5 ns/27 ns numbers
  are essentially "L1 hit + branch", not algorithmic time.

## Comparison to other systems

Reflara OSS is not a logging system or a tracing backend — it's an
*offline* replay format with strong integrity guarantees. The closest
peer in the open-source space is `parquet` for trace storage; we trade
broader query language support for content-addressed integrity and
deterministic replay semantics.
