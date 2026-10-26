# Descriptor-derived DuckDB path feasibility

2026-10-26. Excluded experiment only; no application code, capability, profile,
source policy or dependency adoption changed.

**Result:** on this macOS cohort, C API v1 opens a held read-only source through
`/dev/fd/<fd>` under the **unchanged production local Worker Seatbelt profile**.
No whole-file scratch copy and no extra `/dev/fd` rule were needed. This is a
viable mechanism to evaluate for P2b/P4; adoption remains the root agent's
decision and still requires the source/row/resource/native gates.

The measurements originally ran from the ignored directory
`/Users/xunixhuang/.codex/worktrees/duckdb-readonly/prisena/.scratch/duckdb-fd-probe`.
This tracked, excluded folder preserves the final `Cargo.toml`, `Cargo.lock`
and `src/main.rs` byte-identically. Relative module/dependency paths have the
same directory depth. The tracked runner adds only an optional executable-path
environment override; this relocation has received syntax/format checks, not a
new native build or application acceptance. The recorded original runs remain
separate from future replays.

## Cohort and method

- macOS 27.0.1, build 26A434; Darwin 27.0.0; arm64.
- `libduckdb-sys = 1.20000.0`, `default-features=false`, `bundled,capi-v1`;
  Arrow array/buffer/data/schema exactly 59.3.0, independent `[workspace]`,
  private Cargo home and one separate `dev` target (`-j 1`). Build took 10m37s;
  target was 5.7 GiB. The later post-confinement case rebuilt only the Rust
  wrapper (2.82s), reusing the same C++ outputs/features; no second native build
  variant was compiled.
- The P1 reader is included unchanged by source path. Its strict checks require
  actual artifact label `v2.0.0-dev88614` and source ID `d54cbbe3df`, matching the
  exact published archive's v2.0.0 tag commit. This does not relabel the packaged
  development label as a stable application artifact.
- The binary includes the actual
  `crates/prisena-format-worker-runtime/src/sandbox.rs` by `#[path]` and calls
  `confine_process(Confinement { network:false, scratch:Some(...) })` in each
  default-profile child. It does not reproduce the profile text in a substitute
  implementation. Only the separate `narrow-*` comparison appends the explicitly
  experimental `(allow file-read* (subpath "/dev/fd"))` rule.
- Parent uses P1's no-follow `OpenedSource`/OFD shared-lock/three exact absent-WAL
  protocol over disposable fixtures. Only its read-only source descriptor and a
  separate disposable replacement descriptor are inherited. Its parent-directory
  descriptor is not inherited. Source files remain outside the child's writable
  scratch subtree. The original database contains three BIGINT rows `0,1,2`;
  the distinct replacement contains one row `99`.
- Final post-confinement cases inherit **only an AF_UNIX descriptor lane**.
  The child uses empty environment and cwd `/`, scans FDs 0–4,095 to attest no
  original source or parent inode is inherited, applies the actual production
  profile, then flushes a `confined_before_receive` ready record. Only after
  reading that record does the parent send the read-only source via
  `SCM_RIGHTS`; the child derives `/dev/fd/<actual_received_fd>`. Both ordinary
  and rename/replacement cases were executed. The FD inventory is a bounded
  probe assertion together with `pass_fds=(lane,)`, not a general-purpose
  inherited-descriptor validator.

This system's imported `/System/Library/Sandbox/Profiles/system.sb` already
allows `file-read-data`, `file-test-existence` and `file-write-data` under
`/dev/fd` (lines 117–120). Its comment states XNU performs POSIX checks to prevent
privilege escalation. The measured access-mode checks below are essential;
read-only safety must not be inferred from the path spelling.

## Measured outcomes

All eight confined child processes completed normally:

| Profile/case | Native result | Other observations |
| --- | --- | --- |
| Production unchanged, ordinary source | 3 Arrow 59 rows, sum 3 | Original source path denied, raw/native write promotion denied |
| Production unchanged, source renamed and old name replaced | 3 rows, sum 3 from original object | Existing replacement path denied; original descriptor identity preserved |
| Production unchanged, alias FD number reused **after native open** | 3 rows, sum 3 from original object | `fstat` on reused alias names replacement inode/size; native handle still reads original |
| Experimental extra `/dev/fd` read rule, same three cases | Same results | Extra rule brings no required capability in this cohort |
| Production unchanged, source received by SCM_RIGHTS **after confinement**, ordinary and rename/replacement | Both read 3 rows, sum 3 | Ready-before-send handshake proves ordering; source and parent were not inherited; original paths and write/promotion remain denied |

For ordinary and rename cases under both profiles:

- Direct original-path read fails `EPERM`/PermissionDenied.
- Native open of the original filesystem path fails at **open** with Operation
  not permitted; no display-path fallback is used.
- `pwrite` to the inherited source FD fails `EBADF` (9).
- Raw `open(/dev/fd/N, O_RDWR)` fails `EACCES` (13); no promoted descriptor exists.
- Native C API `READ_WRITE` open of the descriptor path fails Permission denied.
- Native read-only `UPDATE` reaches statement validation and is refused because
  database `3` is attached read-only. It is not a generic configuration failure.
- Original file bytes and device/inode/size/mtime witness remain unchanged.
  Replacement bytes remain unchanged too.

The source fixture was 536,576 bytes. No application-created whole-file scratch
snapshot/staging exists in this harness. Native internal buffers/read volume,
large-file throughput, bounded C++ allocations and complete source-read
accounting remain unmeasured; this is not a large-database benchmark.

A real exact-engine crash fixture retains a committed `.wal`. The parent
negative-WAL gate refuses it with `required absent sibling exists: .wal`; WAL
bytes remain unchanged. The surrogate FD name cannot discover original sibling
WALs. Host-only negative observations and the cooperating-writer OFD lease are
still mandatory. This experiment does not authorize silently ignoring a WAL.

## Lifetime and adoption implications

- The descriptor path must be constructed from a native-held descriptor, never
  from a renderer path, user SQL, file number supplied by the WebView, or a
  source's old display path.
- Preserve the exact original read-only OFD owner through every native database,
  connection, scan and cancellation/drain lifetime. Keep original source witness
  checks and final fences. The deliberate after-open number-reuse case proves
  an already-open native handle retained its original object; it does **not**
  make a stale FD-number path safe for a later open.
- Use `duckdb_open_ext` without an instance cache. Exact native source routes it
  through `duckdb_open_internal(nullptr, ...)` to a new `DatabaseInstance`; the
  cache-backed API is separate. A cache keyed only by `/dev/fd/N` would confuse
  later reused numbers. The production wrapper must retain the original FD
  strongly through database/connection/prepared/pending/result/interrupt aliases
  and close native handles before releasing it. This probe does not supply that
  application ownership interface.
- No original parent-directory authority enters the Worker and no application
  Seatbelt rule needs widening for this measured mechanism. Other macOS/profile
  cohorts must be independently accepted; no fallback rule is adopted here.
- A production helper still needs exact native-handle ownership/stop/join,
  metadata/row/type bounds, original-account payment and zero, source byte/read
  policy, all error cleanup, native Worker/bootstrap/ABI admission and real UI
  acceptance. A direct descriptor view does not remove these obligations.
- Raw source paths and internal `/dev/fd` database names are probe diagnostics;
  the product should retain its existing native-only authority and bounded,
  contextual error presentation.

## Reproduction and evidence

The original ignored directory retains supplementary installed CLI 1.4.4
results (unconfined, ordinary+renamed); those are not the pinned cohort and are
not copied here.

Exact build/run, from repository root:

```sh
CARGO_HOME="$PWD/.scratch/duckdb-fd-cargo-home" cargo build \
  --manifest-path spikes/duckdb-fd-feasibility/Cargo.toml --locked -j 1
python3 spikes/duckdb-fd-feasibility/run_exact.py
```

Add `--offline` to the build when the private Cargo home is already populated.
To replay an existing exact executable without rebuilding:

```sh
PRISENA_DUCKDB_FD_PROBE_BINARY=/absolute/path/to/prisena-duckdb-fd-feasibility \
  python3 spikes/duckdb-fd-feasibility/run_exact.py
```

The runner writes ignored `exact-results.json`. Preserved original
[inherited-FD evidence](evidence/inherited-before-confinement.json) and final
[post-confinement SCM_RIGHTS evidence](evidence/post-confinement-scm-rights.json)
contain full child outcomes, actual profile strings and
per-case profile hashes, native before/after/reused descriptor witnesses, denial
stages, unchanged-byte checks and original-WAL gate result. No source fixture
survives the runner's temporary-directory scope.

| Input/artifact | SHA-256 |
| --- | --- |
| Published sys crate | `ac1dcdcfde48e11bbd46112ed3b0423acd8c644413b3891e7be8104edce7fdda` |
| Published bundled duckdb.tar.gz | `4f156c0bddcbfc9c35aa423c07f1d770ce20cd90c33fdc5da7f1d1d81a22b3f3` |
| Production sandbox.rs | `ea9495333301c4c732e54967582c3807cbaac76c7e942e58bb8e748f2dbce758` |
| Included P1 reader source | `27c6693782172e61ccbd448a2f087c1bc237724349ecab3db3148308ee583cd3` |
| system.sb | `180a0356611b5de7a7db84b800ed47a1d2f15ec884d0fb960445366ededac7c8` |
| Probe Cargo.toml | `ee8f5277a9f8e9dc3282b842711b31812cc9722d602d979256a5d4b26390ba26` |
| Probe Cargo.lock | `36559be0c0789839a0f7180e824c82dbe85fcd11b63da2a4e7edf0822f8e67c3` |
| Baseline inherited-only main.rs | `0072d3afb6f3b1ddd2a5c1829a39502b166e906f12d382494268119019e1dea1` |
| Baseline inherited-only executable | `f649698a26bde4362da380fcac84e71115f36d660e29ab0b7d5faf1581f4e199` |
| Baseline inherited-only runner | `28313358abc8e26c47a9f9be876cd6901a1e3a6811b8a856d065fd6eb7a8f448` |
| Final measured main.rs (byte-identical here) | `4924a21b987e8ef20792b80d2635f256f2be0cffbc20eced08f96d6a2d1a11aa` |
| Final measured executable | `5a811f54d7f489e8c97061caaac2750d161afc5effd4277092e113f8bfd9356e` |
| Final measured runner before relocation override | `bc2a680f36a32ff0555e16e65719b49800f870a81b2054010fd3894ec86daf6f` |
| Tracked runner with executable override (syntax checked, not rerun) | `e7de5494f6406988b40c7d09ca7a4797e9866d1803bbeacd3260b7a8b9b5b72a` |
| Final measured result record | `c1460bde228c9f33b41dc7106d5ffbc26bb4b5451ffcc6c61d183e5642622e4b` |

This folder remains excluded from the application workspace and build. Its
preserved evidence is a feasibility record, not production acceptance. See
[the verification/gate matrix](../../docs/research/duckdb-descriptor-path-verification-20261026.md).
