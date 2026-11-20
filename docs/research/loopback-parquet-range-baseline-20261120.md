# Parquet loopback range baseline

The run used commit [`9ce9bd6b7`](https://github.com/prisena/prisena/commit/9ce9bd6b7e720086886f1c99d5d4f6045ea3b748)
and `build-configs/loopback-development.json` on 2026-11-20.
The machine reported Mac14,6, arm64, 12 CPUs and 96 GiB of memory.
It ran macOS 27.0.1 and Rust 1.98.1. The Host harness and Worker
used the unoptimized Cargo development and test profiles, with debug
information and incremental builds disabled.

Both paths used the same 20,325,300-byte Parquet file, the same normally
confined Worker artifact, and the same Workbench operations. Each mode
ran in its own Host process. Descriptor ran first, then range. Each
process warmed up once and recorded ten iterations with a warm
filesystem cache. The timed work starts after Worker admission and
ends after each Job's result is claimed. Query runtime metrics were off.

## Results

Both modes returned 50 Preview rows and 32 rows from the limited Query
in every measured iteration. The aggregate Query counted 1,048,576
`trip_id` values and returned a sum of 549,755,289,600 in both modes.

| Operation | Descriptor median | Range median | Range elapsed change | Descriptor rate | Range rate |
| --- | ---: | ---: | ---: | ---: | ---: |
| Open | 11.42 ms | 124.87 ms | +993.1% | 1,696.8 MiB/s | 155.2 MiB/s |
| Preview, 50 rows | 16.81 ms | 17.44 ms | +3.7% | 2,974 rows/s | 2,867 rows/s |
| Query, count and sum over the full column | 88.85 ms | 89.81 ms | +1.1% | 11.80 million rows/s | 11.68 million rows/s |
| Query, `LIMIT 32` | 43.65 ms | 43.24 ms | −1.0% | 733 rows/s | 740 rows/s |

Open's effective rate divides fixture size by elapsed time. Local Open
uses the descriptor capture path. Range Open uses bounded random access
and crosses the Range Channel during that capture. These measurements
include the complete Open workflows. The full-column Query rate uses
the count it returned. Preview and `LIMIT 32` use delivered rows. The
limited Query timing includes settlement of its channel reads. Its
observed ranges were 39.16–45.65 ms for the descriptor and 38.34–46.78 ms
for the range path.

The table below gives medians for the Host process. CPU is its elapsed
user plus system CPU time from `getrusage`. Resident size and physical
footprint are process snapshots from `proc_pid_rusage`. Each cell lists
descriptor first and range second.

| Operation | Host CPU, ms | Resident before, MiB | Resident after, MiB | Footprint after, MiB |
| --- | ---: | ---: | ---: | ---: |
| Open | 3.12 / 44.57 | 28.56 / 31.29 | 28.51 / 31.23 | 10.79 / 13.04 |
| Preview | 2.21 / 4.18 | 28.51 / 31.23 | 28.51 / 31.24 | 10.79 / 13.06 |
| Full-column Query | 6.77 / 14.96 | 28.51 / 31.23 | 28.51 / 31.23 | 10.79 / 13.04 |
| Limited Query | 6.02 / 9.76 | 28.51 / 31.23 | 28.52 / 31.23 | 10.80 / 13.05 |

## Reproduction

The fixture below was written with DuckDB 1.4.4. Its SHA-256 was
`ae9b1d7e00d364b2baeb5bced202d7b717303970613397257130cce1e1d57a36`.
Run from the repository root on macOS.

```sh
fixture_dir=$(mktemp -d /private/tmp/prisena-loopback.XXXXXX)
export PRISENA_LOOPBACK_BENCH_FILE="$fixture_dir/loopback-benchmark.parquet"
duckdb -init /dev/null -batch -bail :memory: -c "
  SET threads=1;
  COPY (
    SELECT i::BIGINT AS trip_id, md5(i::VARCHAR) AS payload
    FROM range(1048576) AS rows(i)
  ) TO '$PRISENA_LOOPBACK_BENCH_FILE' (
    FORMAT PARQUET, COMPRESSION ZSTD, ROW_GROUP_SIZE 32768
  );"
shasum -a 256 "$PRISENA_LOOPBACK_BENCH_FILE"

export PRISENA_BUILD_CONFIG="$PWD/build-configs/loopback-development.json"
export PRISENA_SMOKE_WORKER="$PWD/target/debug/prisena-default-worker"
export CARGO_BUILD_JOBS=8 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
features=plugin-parquet,query,generate,query-test-controls,remote-sources

cargo build --locked -p prisena-default-worker --bin prisena-default-worker \
  --no-default-features --features "$features"

for mode in descriptor range; do
  PRISENA_LOOPBACK_BENCH_MODE="$mode" cargo test --locked \
    -p prisena-default-worker --lib --no-default-features \
    --features "$features,test-support" bench_native_loopback_parquet \
    -- --ignored --nocapture --test-threads=1
done
```

Each invocation prints one `LOOPBACK_BENCH` JSON record with the samples
in microseconds and bytes. The [local acceptance workflow](../LOCAL_ACCEPTANCE.md#loopback-native-development-smoke)
covers the native app and the confined parity test.
