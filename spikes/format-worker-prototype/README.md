# Throwaway native format worker prototype

This excluded Cargo workspace tests a real process boundary before frontend or
startup integration design. It changes no production module. It is first-party
process isolation, **not a filesystem sandbox** or a production worker lifecycle.
The dated executed gates and measurements are in [MEASUREMENTS.md](MEASUREMENTS.md).

`format-worker-host` depends only on the tiny protocol crate, serde/JSON, and
libc. `parquet-format-worker` links the existing Parquet leaf, shared model and
Query leaf with published DataFusion **54.1.0** / Arrow and Parquet **58.4.0**.
Neither executable depends on `prisena-core`, Tauri, or sibling format crates.

The host creates a Unix socketpair, starts the worker, validates its versioned
handshake and list of supported formats, and selects `parquet` in Open. The list
currently contains one implemented format; the protocol does not require one
format per executable. Frames are length-prefixed serde JSON. Unknown variants
and fields are rejected. Only range replies carry a following bounded raw byte
payload; no Arrow batch buffers cross the process boundary.

The host opens the fixture read-only. Descriptor mode transfers that descriptor
through `SCM_RIGHTS`; proxy mode retains it in the host and brokers exact ranges.
Both use positioned `read_exact_at` reads, so SCM_RIGHTS sharing the underlying
open-file description does not share or race a mutable seek offset. Rust owns
each received descriptor and closes it when the retained source is dropped.
The host clears the worker's environment at spawn; this prototype needs no
runtime environment variables or credential inheritance.
There is no arbitrary-path read RPC and no source path is sent to the worker.
Both modes check descriptor identity, size, mtime and ctime around every actual
read. These stamps are a prototype mutation guard, not cryptographic immutability.
An unsandboxed worker remains a trusted process with ambient OS filesystem rights.

Open calls `inspect_parquet_file_from_random_access` to retain actual footer,
schema, Row Group, Column Chunk and Page structure. Row Groups then uses
`get_row_groups` and is checked to cause zero additional reads. Query uses a
private, single-source native Parquet `TableProvider` patterned after core's
guarded provider; it never preloads the whole file into a memory table. The
existing `prisena-query::execute_datafusion_run` constructs and drains the exact
physical-plan Arc, retaining native plan artifacts, terminal metrics, bounded
results and Arrow batch summaries. SQL uses the same DataFusion `SQLOptions`
read-only policy as core. A full sorted projection proves complete drainage even
when only 32 rows are returned; an aggregate checks values across both modes.

Run from this directory or call the script by its path:

```bash
./smoke.sh
```

The optional first argument replaces the demo fixture and must expose `vendor_id`
and `trip_id`. `CARGO_TARGET_DIR` can select an existing compatible build cache.
All Cargo commands are offline and locked. The script runs protocol tests, builds
the two binaries, compares both transports, rebuilds **only the worker** with a
different advertised build marker, and repeats the same tests using the unchanged
host executable. `results/summary.json` records timings, source bytes/calls, and
SHA-256 hashes. Full native evidence is retained in each mode's JSON report.
The script checks the host dependency graph excludes all engine/format crates.
Read counters count fully delivered bounded source ranges, with separate Open
and Query deltas; they are neither physical-disk bytes nor syscall counts. The
proxy host independently counts the same deliveries. Frame bytes, ancillary
descriptor metadata, and bytes from failed/short reads are outside these counters.

Explicit prototype bounds: one source and one sequential operation per worker,
64 commands, 128 MiB file, 1 MiB broker chunks, 1 GiB cumulative delivered reads,
100,000 read calls, 8 MiB protocol frame, 16 KiB SQL, 64 result columns, 32 result
rows and the Query leaf's 64 Arrow summaries. Open additionally caps its retained
subject at 32 MiB, footer at 8 MiB, schema fields at 256, Row Groups at 4,096,
Column Chunks at 32,768 and Pages at 100,000. DataFusion's accounted memory pool
is 256 MiB with disk spill disabled. This is not a whole-process RSS bound: native
allocations outside that pool and transient serialization still exist.

Operations and socket I/O have 30-second deadlines; the host requires clean
shutdown/reap within five seconds and kills/reaps on error. A failed timed-out
operation terminates the worker instead of advertising a drained reusable
session. There is no cancellation protocol, restart recovery, hostile-worker
hardening, cross-worker concurrency, credential transport, UI, or sandbox profile.
The measurements are single warm-cache local samples, not performance acceptance.
Each binary version receives one unmeasured complete invocation in each transport
before collecting reports. The spike uses `dev.debug=1`, matching the experiment's
application candidate symbol policy. Its smaller compilation dependency graph
is still a separate experiment, not an application build-time result.

For an optional medium scan, run `./medium-scan.sh`. It generates a new ~96 MB
uncompressed Parquet file with the pinned ArrowWriter, with 8,000,000 rows in
bounded 65,536-row writes, then checks a full aggregate against counts and sums
computed during generation. Both transports receive an unmeasured warmup followed
by one measured aggregate-only run. The host's optional final `aggregate-only`
argument selects this query set to avoid the full sort's memory cost. The script
prints its unique results directory; fixture bytes and native reports stay there.
