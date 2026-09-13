# Throwaway native format worker prototype

This excluded workspace exercises a trusted, unsandboxed worker process before
production extraction. Protocol v2 added real local File capture, a separate
Query control channel, finite multi-GB experiments, joined cancellation, and CSV
selection in the same executable. Protocol v3 makes idle waits independent of
in-progress frame deadlines, permanently fences a corrupted proxy stream, and
adds a correlated drained failure terminal. Protocol v4 adds the Paimon table
authority described in [PAIMON.md](PAIMON.md). [MEASUREMENTS.md](MEASUREMENTS.md)
records the reviewed v3 backfill and its separate pre-backfill v2 performance
cohort; [historical/v1](historical/v1/MEASUREMENTS.md) preserves the original
whole-column Open experiment and its source hashes.

The CLI host depends on serde/JSON/libc and SHA-256 for its table closure digest.
The worker statically links Parquet, CSV and Paimon, including Paimon's ORC/Avro
children, with Query, Model and Capture. It preserves published DataFusion
54.1.0, Arrow/Parquet 58.4.0 and the root lock identities. The historical binary
name `parquet-format-worker` advertises `["parquet", "csv", "paimon"]`. Protocol
v4 selects one native implementation at runtime; it does not select a smaller
Cargo dependency graph. One source or table per invocation keeps the experiment
bounded. Multi-Session scheduling remains deferred. See [PAIMON.md](PAIMON.md)
for the host-owned table authority and `bash paimon-smoke.sh` for its real fixture
and failure/cancellation gates. Its evidence remains separate from the reviewed
v3 backfill and historical v1/v2 cohorts.

Run from this directory:

```bash
./smoke.sh        # Parquet, current protocol tests, unchanged-host rebuild proof
./csv-smoke.sh    # same executable selects both formats; CSV streaming/drain
./large-scan.sh   # explicit >2 GiB fixture, full Queries and midway cancellation
bash paimon-smoke.sh # same worker, exact table authority and native children
```

All Cargo commands are offline and locked. `CARGO_TARGET_DIR` selects a compatible
cache in this worktree. Generated fixtures and raw reports stay in ignored
`results/`; dated measurements are not overwritten by the drivers.

The host opens a read-only File and transfers it with `SCM_RIGHTS`, or retains it
and services bounded range RPC. It clears the child's environment. One socketpair
carries control; another carries range requests, so a Cancel cannot be mistaken
for a range reply. Only those sockets are inherited at exec. No arbitrary-path
read operation exists in the protocol.

Descriptor Parquet Open calls the new leaf-owned
`inspect_parquet_file_from_file_with_control`. This shares the existing local
File body, its seeks and 64-byte Page-header prefixes. Its label is display-only.
`ParquetCaptureControl` observes actual File.read requests/completions. The existing
Path API retains its path/witness checks and delegates to the same body. Production
subjects now distinguish canonical path authority from adapter-owned display labels;
only canonical subjects expose fallible `local_path()` and `source_witness()`.
This reusable File/source-authority seam and the corresponding local call-site
migration are an intentional owner-requested exception to the excluded prototype.
The measurement-only seek observer was removed; recorded seek counts are historical.

Proxy Parquet Open still calls the random-access column-block implementation.
Every report names its algorithm and counter unit. Consequently Open samples
compare both algorithm and transport. Query uses the same retained native metadata
and guarded Parquet reader in both modes. It scans native data and preserves the
existing Query module's exact executed plan, complete stream drainage, terminal
metrics and bounded result/batch summaries. Row Groups projects retained evidence
with zero reads. Source stamp checks surround range I/O; File capture validates
its descriptor before/after. Stamps are mutation guards, not content hashes.

Local File capture changes the shared open-file description's seek position.
There are no simultaneous cursor reads by the host; later Query and all broker
reads use positioned `read_exact_at`. CSV uses its fixed `csv-standard-v1` module,
retains native Header/column evidence, and streams all-Utf8 rows through a bounded
DataFusion `StreamingTable`. Numeric Query expressions cast explicitly. CSV keeps
its existing 24 MiB Open admission even with the Parquet multi-GB preset.

Each admitted Query owns a prebuilt Tokio Runtime before QueryStarted; runtime
or thread construction failure is a pre-start rejection. Each started Query runs
in a joinable OS thread owning that complete Runtime.
Accepted Cancel closes read admission. Internal failure stops reads without
inventing a host cancellation. The owner drops the Runtime, waits for blocking
and asynchronous work to retire, then joins the thread before emitting
`Cancelled`, `Query`, or `QueryFailed`. A settled failure carries its correlated
request, final monotonic reads and zero-active join/drop evidence. If any of that
evidence cannot be obtained, the worker closes instead of emitting an
uncorrelated terminal. A subsequent native Query uses the same retained source.
The natural probe adds no delay. A separate deterministic probe holds one
completion after real source I/O; it does not pretend that a disk syscall is
blocked. The host also checks an idle retained projection after drain.

Open uses one absolute operation deadline beginning when its command is received.
Descriptor, proxy and CSV capture share the same read-admission stop scope. A
timeout stops additional reads, waits for admitted work and nested format runtimes,
drops the owning Runtime and joins its thread before terminal failure. A delayed
success cannot publish after the deadline. Per-socket timeouts remain independent
transport limits on an in-progress frame; waiting for a new command or range
request has no idle deadline. A partial or mismatched proxy response closes and
permanently poisons that source, so later Queries cannot reinterpret residual
bytes. Successful sources shed the Open scope so later Queries do not inherit its
expired deadline.

| Bound | Default | Explicit `--multi-gb` |
| --- | ---: | ---: |
| Source file | 128 MiB | 4 GiB |
| Cumulative source bytes | 1 GiB | 32 GiB |
| Read-operation count | 100,000 | 1,000,000 |
| Operation/socket deadline | 30 s | 600 s |

Other bounds remain fixed: 64 commands, 1 MiB transport ranges, 16 MiB assembled
range, 8 MiB frame, 16 KiB SQL, 64 result columns, 32 result rows, and 64 Arrow
summaries. Standard Parquet capture retains at most 32 MiB, with an 8 MiB footer,
256 schema fields, 4,096 Row Groups, 32,768 Column Chunks and 100,000 Pages. The
large preset retains the leaf's finite default capture envelope. DataFusion uses
a 256 MiB accounted memory pool and disabled disk spill. This is not a whole-process
RSS bound. Protocol unknown variants/fields and writes are rejected.

Counters report actual File deliveries or completed range I/O, with distinct units
and per-Query deltas. A range completed during cancellation may be charged while
its data is discarded; guard outcomes identify the canceled completion. Counts do
not represent physical-disk bytes, every underlying syscall, or socket framing.
Shutdown reaps the child; forced kill is only error cleanup and is never the drain
proof. These are local feasibility samples, not shipping or performance acceptance.
