# Reviewed native worker v3 backfill evidence — 2026-09-14

The reviewed current source passes native Parquet/CSV Open and Query, retained
projection, cancellation/drain, idle-safe framed reads, permanent proxy poison,
and correlated failed-Query checks. Its exact source and rebuilt artifact hashes
are in [MEASUREMENTS.json](MEASUREMENTS.json). Earlier
[v1](historical/v1/MEASUREMENTS.md) and
[pre-review v2](historical/v2-before-review/MEASUREMENTS.md) observations remain
separate; their seek counts and multi-GB timings are not assigned to this source.
The 114.557-second cold build and 1.160-second worker rebuild below are a separate
pre-backfill v2 performance cohort. They are preserved without being attributed
to the current v3 source; no replacement cold-performance comparison was run.

Parquet now retains explicit source authority. A canonical local source owns its
path/witness; an adapter-owned source carries display provenance only.
`local_path()` and `source_witness()` reject adapter subjects, and local revision
matching/validation cannot stat or reopen their labels. Tests use a label pointing
at a real different file, reject empty and 8,193-byte labels before capture reads,
and verify fixed-size retention includes the actual typed subject fields.
Core local callers propagate the fallible accessors. This production File/source
seam is an intentional owner-requested migration exception to the excluded spike.

Open has one absolute deadline beginning when its command is received. Descriptor,
proxy and CSV reads share admission shutdown; the owner drops its Runtime, joins
its thread and checks `wait_drained(0)` before either success or failure.
Publication rejects a late successful candidate. A scoped source is not retained
for later Query, so an expired Open deadline cannot disable a healthy live source.

The deterministic proxy regression uses successful 20 ms replies under a one-second
socket timeout. The old unscoped native Open exceeds the 200 ms operation deadline;
the scoped Open stops further admission and reaches a joined, zero-active-guard
terminal. Native File and CSV pacing tests exercise the same cutoff. Per-socket
timeouts remain transport limits; admitted uninterruptible I/O can delay drain.
The production seek observer was removed. Current source reports actual read
deliveries through the existing admission/completion interface.

Recorded on Apple M2 Max, arm64 macOS, 12 logical CPUs and 96 GiB RAM, with
DataFusion 54.1.0, Arrow/Parquet 58.4.0 and unoptimized `dev.debug=1`:

| Pre-backfill v2 performance evidence | Result |
| --- | ---: |
| Fresh target, `reviewed-v2-current-cold` | 114.557 s |
| Worker-only rebuild, `reviewed-v2-worker-rebuild` | 1.160 s |
| Cold host compiler job | 0.36 s |
| Cold worker compiler job | 3.96 s |
| Build maximum RSS reported by `time -lp` | 1,346,600,960 bytes |
| Host executable | 1,891,488 bytes |
| Rebuilt worker executable | 241,605,496 bytes |

The locked [host tree](evidence/reviewed-v2/host-normal-tree.txt) contains 14 package
identities including the host; the locked
[worker tree](evidence/reviewed-v2/worker-normal-tree.txt) contains 249 including the
worker. Local checkout prefixes are normalized. All decoded Cargo units are
[retained here](evidence/reviewed-v2/cold-cargo-units.json). Compiler-job durations
include link where applicable and are not linker-only measurements. The fresh
target retained registry/filesystem caches; this smaller dependency graph is not
a full-application build comparison.

Those pre-backfill timed binaries passed both native formats, including CSV
cancellation and recovery. Their executable hashes remain attached only to that
v2 cohort. The v3 backfill rebuilt both current artifacts and reran the native
smokes without recording a new cold-build comparison.

Current backfill gates pass: 26 spike tests, both native-format smokes, rustfmt,
and spike all-target Clippy with warnings denied. The preserved v2 cohort
separately records 65 Parquet leaf tests, core Query,
prepared-member-after-parent-close and Open-Latest tests, Parquet all-target
Clippy and core library Clippy. Those production-seam counts are not reassigned
to this backfill.

The native worker is trusted and unsandboxed. Production plugin loading,
multi-Session scheduling and Paimon remain outside this reviewed experiment.
