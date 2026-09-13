# Native worker feasibility evidence — 2026-09-13

The real socketpair prototype passes descriptor and host-brokered range modes.
Both use the existing Parquet capture and Query leaves, return identical native
evidence and results, retain zero-read Row Group projections, reject writes,
and shut down/reap cleanly. This is first-party process isolation, not a sandbox.

Recorded on Apple M2 Max, arm64 macOS, 12 logical CPUs, 96 GiB RAM; Rust/Cargo
1.94.0, `dev.debug=1`, unoptimized. The lock preserves the root's external package
identities, including DataFusion 54.1.0 and Arrow/Parquet 58.4.0.

| Build evidence | Measured wall |
| --- | ---: |
| Initial empty-target build, before protocol smoke correction | 122.675 s |
| Corrective protocol build in the warm target | 1.405 s |
| **Final source, empty `target-final`, `spike-final-cold`** | **116.055 s** |

Final cold build maximum RSS reported by `time -lp`: **1,336,344,576 bytes**.
Its host compiler job took 0.72 s and worker job 3.89 s, including link where
applicable; these are not linker-only measurements. The smaller worker dependency
graph is separate from application build timings. Registry/filesystem caches were
not cleared. The final cold Cargo HTML's SHA-256 and per-unit values are in
[MEASUREMENTS.json](MEASUREMENTS.json); raw HTML/logs stay under ignored `results/`.

The final host executable is **1,590,080 bytes**, with **14 normal-graph package
identities including the host** (12 external). It has no Arrow, DataFusion, format
leaf, core, or Tauri dependency. The final rebuilt worker is **239,870,232 bytes**.
Rebuilding only the worker with a changed handshake marker kept the host SHA-256
at `2fe70d8fbae9e247d71560ae1ba1d547e749acd5465dbfb41aad7bf257a58186`.
Both worker hashes are retained in the JSON record.

Each mode received one complete unmeasured warmup before one measured run,
descriptor first. The final-target 6,000-row smoke fully drained a sorted Query
while returning 32 rows, and matched the aggregate, bounded rows and Arrow batch
summaries. Open delivered 263,836 bytes/186 ranges; the aggregate delivered
16,978 bytes/24 ranges; the sorted projection delivered 14,434 bytes/12 ranges.
Both transports reported those exact counts. Retained navigation added zero reads.

The generated medium file contains **8,000,000 rows / 96,108,627 bytes**. A full
aggregate matched independent generator counts and sums in both modes:

| Medium warm sample | Descriptor | Proxy | Source bytes / ranges, both modes |
| --- | ---: | ---: | ---: |
| Open | 36.575 ms | 103.342 ms | 96,106,558 / 252 |
| Complete aggregate Query | 1,306.603 ms | 1,343.707 ms | 96,033,716 / 246 |

Open itself delivered approximately 96 MB through existing leaf read-ahead.
Counters represent successful source deliveries, not physical-disk reads, syscall
counts or total socket bytes. These single warm samples support feasibility;
they establish no statistical transport ranking, multi-GB or proxy-throughput claim.

The initial smoke caught serde unit variants accepting unknown fields; empty
struct variants fixed the rejection. The first medium run caught the private
factory rejecting legitimate DataFusion scan ranges; it now validates bounded
ranges of the same source. Cross-Open comparison excludes only each freshly
minted opaque Session id. These corrections precede the final normal-binary cold
build. A later example-only fix omits absent vendor groups from tiny fixture
oracles; ROWS=1 and ROWS=2 then passed in both modes.

Final gates: rustfmt, all five focused Rust tests, workspace/all-target Clippy
with warnings denied, final-target smoke including worker-rebuild hash proof,
the medium oracle, and both tiny oracles pass. Reproduce with `./smoke.sh` and
optionally `./medium-scan.sh`; this dated record is not automatically overwritten.
