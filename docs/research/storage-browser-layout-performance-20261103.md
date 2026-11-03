# WP14 release loopback performance — 2026-11-03

This is a finite backend loopback measurement on source
`83d585a047270268405b6196a720d1d50355256e`, with all 120 samples retained.
It does not establish zero overhead, general remote-service performance or
release GUI/native acceptance. The [raw samples, environment and statistics](storage-browser-layout-performance-20261103.json)
contain every pair in execution order, each mode's HTTP/acquisition count,
first-window duration and original 50-publish total in nanoseconds.

## Build and quiet window

The single shared `sb-hd3/target` was used with jobs=2 and incremental=0; no
second full target or feature/dependency reduction was introduced. The actual
Core **normal/build/dev** graph has 267 package names, including the Worker
runtime and HDFS mapped-storage/DataNode dev edges. It contains no Arrow,
DataFusion, Parquet or DuckDB family. The final Cargo command compiled only the
Core library test target with `storage-browser-measurements`, release and locked
resolution, using `--no-run`; it did not execute another Worker test target or
selection matrix.

Build time was **336.57 s**, reported maximum RSS **4,213,555,200 bytes**;
the new release cache was approximately **726 MiB**, leaving approximately
**26 GiB** free. Cargo's artifact profile records opt-level 3, debug assertions
off, debuginfo 0 and test=true. The 51,306,416-byte binary SHA-256 is
`244720689938a703a33c6cfd8de8c223b288d93b3a10203c9fec8ddd09fc44a8`.
The build manifest records the clean source state, manifest/instrument hashes,
OS/build, Rust toolchain, Apple M2 Max/12 logical CPUs and memory size.

Compilation ended before measurement. All compiler processes had exited, and
a separate at-least-30-second cooling interval preceded the first direct binary
run. No Cargo or other benchmark was scheduled during these measurements; the
coordinator reserved a window without native UI interaction, and no protocol
harness was executed. Existing owner fixtures were left unchanged. Measured pre-run CPU idle was 88.16%, 93.40%, 92.75%; post-run
idle was 94.51%, 82.71%, 93.80%. Load averages and UTC timestamps are preserved.
The first run checked compiler absence immediately before execution; repeat
runs checked both before and after. This was a quiet coordinated window, not an
isolated real-time system or proof that the OS performed no background work.

## Measurement definition

Each run has 20 adjacent pairs with alternating within-pair mode order. Each
mode starts a fresh random-loopback S3 server and observes a 500-entry response
(499 objects plus the `_delta_log/` Prefix) with a **50-row window** and zero or
one Delta-shaped rule. The first-window timer starts after fixture registration
and optional rule installation. It includes the existing **1 ms polling sleeps**,
HTTP/Driver work and core turns until the observed nonempty window; it excludes
later WebView rendering and is not a user-click-to-paint measurement.

After the lease settles, each sample times **50 publishes on the same retained
window**, without interleaved ACKs. Delivery coalescing is included. Reported
publish values are the total divided by 50. A maximum in that metric is the
maximum of sample **means**, not a maximum individual call, p-max or GUI stall.
Every one of the **120 samples** asserted **one HTTP request and one credential
acquisition**. No source or production policy was changed for the measurement.

The initial 20 pairs showed tail variation, so exactly two additional 20-pair
runs used the same binary and configuration. There was no warmup exclusion,
outlier removal, best-run selection or additional repeat to seek a passing
number. Existing test output uses the upper median (sorted index 10 for each
20-mode cohort); the table preserves that convention. The JSON additionally
provides conventional midpoint medians. Pair deltas are hint minus no-hint;
quantiles use nearest rank, `ceil(p*N)-1`.

## Observed values

First-window latency:

| Run | No hint upper median / max (ms) | Hint upper median / max (ms) |
| --- | ---: | ---: |
| 1 | 6.208000 / 6.397667 | 6.203083 / 6.977375 |
| 2 | 6.196667 / 6.299167 | 6.241500 / 6.285042 |
| 3 | 6.088709 / 6.666166 | 6.187458 / 6.817208 |
| All 60 pairs | 6.143083 / 6.666166 | 6.196167 / 6.977375 |

Publish duration (50-call sample means):

| Run | No hint upper median / max (µs) | Hint upper median / max (µs) |
| --- | ---: | ---: |
| 1 | 20.462500 / 42.110000 | 20.588340 / 70.307500 |
| 2 | 20.243340 / 22.216660 | 20.540820 / 21.450820 |
| 3 | 20.435840 / 22.779160 | 20.660000 / 21.644180 |
| All 60 pairs | 20.243340 / 42.110000 | 20.588340 / 70.307500 |

Paired differences; positive means the hint mode was slower:

| Metric / run | Pair Δ median | Pair Δ p90 | Pair Δ p95 | Pair Δ worst |
| --- | ---: | ---: | ---: | ---: |
| First window, ms / 1 | +0.022687 | +1.243959 | +1.530959 | +1.637250 |
| First window, ms / 2 | +0.053126 | +1.278084 | +1.298167 | +1.345292 |
| First window, ms / 3 | +0.012605 | +1.234417 | +1.252499 | +1.434875 |
| First window, ms / all 60 | +0.047376 | +1.252499 | +1.345292 | +1.637250 |
| Publish mean, µs / 1 | +0.134580 | +0.861680 | +0.921660 | +50.539180 |
| Publish mean, µs / 2 | +0.070410 | +0.328340 | +0.822520 | +1.122500 |
| Publish mean, µs / 3 | +0.012910 | +0.480000 | +0.512500 | +0.848320 |
| Publish mean, µs / all 60 | +0.052910 | +0.545840 | +0.861680 | +50.539180 |

## Interpretation and remaining evidence

Across all 60 pairs the conventional mode medians were **6.127521 → 6.192938 ms**
for first-window latency, and **20.203340 → 20.564580 µs** for publish means. The
paired medians were **+0.047376 ms** and **+0.052910 µs** respectively. These are
small positive observations, so this record does **not** assert zero cost or
strict no-regression. The first-window signed pair range was approximately
−1.300 to +1.637 ms, on the scale of the polling/scheduling boundary. The finite
sample alone does not establish a universal tail or significance threshold.

The 70.307500 µs publish sample mean occurred in run 1, pair 9 (execution index
19), alongside the 6.977375 ms first-window sample. It was not a warmup sample.
A 42.110000 µs baseline mean also occurred in that run. Both remain in the
record. Hint maxima in runs 2 and 3 were 21.450820 and 21.644180 µs, below their
baseline maxima of 22.216660 and 22.779160 µs. Thus the large publish tail did not
repeat in these two repeats; its cause was not identified, and it cannot be
translated into a GUI stall claim. Per-pair signs, minima and means are in the
JSON so the summary does not conceal favorable or unfavorable samples.

This completes the requested finite release measurement and raw-data capture,
without automatically making PR #973 ready or merging it. Combined native
S3/SFTP/FTPS UI behavior, minimum window/themes and owner acceptance remain
[separate pending gates](../LOCAL_ACCEPTANCE.md#storage-browser-wp14--remote-layout-hints--owner-smoke-pending).
The [debug protocol report](storage-browser-layout-protocol-verification-20261103.md)
continues to own the independent OpenSSH/FTPS request and cleanup evidence.
