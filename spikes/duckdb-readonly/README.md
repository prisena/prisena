# DuckDB read-only dependency and source probe

P1 of [the DuckDB plan](../../docs/DUCKDB_PLUGIN_PLAN.md). This is an excluded
experiment with an independent workspace and lockfile, not an application
dependency, generic plugin, source-policy exception or native acceptance.

## Source and build identity

The candidate is published `libduckdb-sys =1.20000.0`, with defaults disabled
and only `bundled,capi-v1`. It builds its bundled DuckDB C++ source. It selects
no system library, download-library feature, unstable C API v2, Arrow 60,
network extension or application dependency. Exact Arrow packages must remain
59.3.0, matching the application cohort; the probe must not silently accept a
newer transitive patch.

- Published crate archive SHA-256:
  `ac1dcdcfde48e11bbd46112ed3b0423acd8c644413b3891e7be8104edce7fdda`.
- Crate `.cargo_vcs_info.json`: `duckdb/duckdb-rs` commit
  `1b8f7cca6e28c5ea8c4185aaa266424f25c3dfdc`, `crates/libduckdb-sys`.
- Included `duckdb.tar.gz`: 7,830,514 bytes, SHA-256
  `4f156c0bddcbfc9c35aa423c07f1d770ce20cd90c33fdc5da7f1d1d81a22b3f3`.
- Original crate manifests/licenses and bundled sources are unmodified.
  The exact resolved versions/checksums live in this directory's `Cargo.lock`.

See the [tagged original manifest](https://github.com/duckdb/duckdb-rs/blob/v1.20000.0/crates/libduckdb-sys/Cargo.toml)
and [source research](../../docs/research/duckdb-readonly-plugin-research-20261026.md).
The runtime version assertion is additional artifact evidence; a release tag
alone cannot qualify a compiled native reader. The published archive's generated
version source and cc build return **`v2.0.0-dev88614`**, while its
`.duckdb-release` and compiled `source_id` identify **`d54cbbe3df`**. The official
`v2.0.0` tag resolves to `d54cbbe3df17e8e5ce68312f483b4155836112aa` (verified
through GitHub's API). The probe asserts both exact runtime values; it neither
rewrites the bundled source/version nor accepts arbitrary version prefixes.
This packaging-label difference remains an explicit application-adoption item.

## Reproduce

Run from the repository root, using the pinned toolchain. The application
manifest already excludes `spikes/`; this crate has its own `[workspace]`.

```sh
cargo test --manifest-path spikes/duckdb-readonly/Cargo.toml --locked -j 2
cargo clippy --manifest-path spikes/duckdb-readonly/Cargo.toml --all-targets --locked -j 2 -- -D warnings
cargo fmt --manifest-path spikes/duckdb-readonly/Cargo.toml -- --check
python3 spikes/duckdb-readonly/source_probe.py
```

The OS probe requires macOS and Python 3.12 or newer and uses only the standard
library. Other systems skip its test class; that skip is not a passing macOS
source-policy qualification. It spawns actual child processes for writers and
`SCM_RIGHTS` receivers. Its source-size ceiling is 16 MiB, chunks are 64 KiB
and each snapshot has a 10-second deadline. These are experiment values, not
the final product policy. Temporary fixtures and scratch snapshots are owned
by each test and removed on success or failure.

The Rust probe copies BOOLEAN, BIGINT, DOUBLE, VARCHAR and BLOB into Arrow arrays,
including NULL, non-ASCII text and empty binary. Other native types fail
explicitly. Table identities/columns come from fixed, parameter-bound queries
of the system catalog; source-defined views, generated columns and shadowing
macros do not become admitted table scans. Limits are 8,192 copied rows,
64 columns, 4,096 bytes per variable cell and 1 MiB of logical copied
value/offset/validity bytes. These counters exclude allocator capacity,
temporary vectors, schema/Arc owners and C++ allocations. Native configuration
uses one thread, a 64 MiB buffer-manager limit, zero temporary spill allowance
and a five-second execution setting. None is a complete process-memory proof.

The ordinary reader uses deprecated v1 pending streaming and bounded chunk
copying. Fixture DDL/INSERT uses a separate test-only materializing helper with
small output. Cancellation is observed after successful pending-result
creation; this does not prove a particular expensive native task had progressed.
The handle audit proves wrapper construction/destruction balance and copied
Arrow value survival, not complete C++ allocation or Worker account-zero.

The initial run uses a task-private Cargo registry cache because other chats
hold the global package-cache lock. That cache contains no copied credentials;
it does not change source selection or compiler flags. If needed, set
`CARGO_HOME` to a similarly isolated cache before the commands. No application
target or another chat's cache may be removed for this experiment.

## What the source protocol tests prove

`source_probe.py` opens absolute paths one component at a time without following
links and acquires a whole-file Darwin `F_OFD_SETLK` shared lock on the exact
source open file description. It requires no-follow `ENOENT` for precisely
`<basename>.wal`, `.wal.checkpoint` and `.wal.recovery`, comparing the source
descriptor and leaf entry around those observations. Other errors and every
present object, including an empty file or dangling link, refuse admission.

The OFD lease conflicts with DuckDB-style POSIX `F_SETLK` writers, survives an
unrelated descriptor closing and survives real cross-process descriptor
transfer after the sender closes. The last receiver/queued-right close releases
it. A default process-associated POSIX read lock would not have those lifetime
properties. Unsupported OFD operations fail closed, with no alternate lock.

The bounded scratch copy reads the admitted original descriptor positionally,
checks its Revision and cancellation/deadline, uses exclusive private files and
cleans partial work on failure. Before-admission replacement refuses; after
admission path replacement continues to read the selected original descriptor,
consistent with ADR-0165. The lock remains owned through the source lease;
releasing it immediately after copying could allow WAL-only commits while the
main file's size/mtime remain unchanged.

These locks are advisory. This experiment does not prove safety against a
writer that ignores them or malicious timestamp restoration, and does not
change the existing trusted-user/file-witness model.

## Application adoption still required

- Exact DuckDB engine reader/locking/committed-WAL tests and fallible, bounded
  Arrow 59.3 handoff are separate from the OS mechanics. Record individual
  pass/fail results in the plan; no OS-only result qualifies row support.
- Adopt the pinned dependency/source policy and source-read-lease contract
  in reviewed ADRs before modifying application manifests or private source
  delivery. No display-path reopen or Worker parent-directory grant.
- Bind every locked descriptor ticket to accepted/rejected/duplicate Submit
  and explicit retirement. Existing queued-right eviction alone can retain a
  database lock long after a rejected Open; it is insufficient for a lease.
- Freeze per-database and aggregate scratch bytes, Session/concurrency, catalog
  counts/bytes/depth and copy/native-working/batch limits. Engine `memory_limit`
  does not cover all C++ allocations, and Arrow reservations do not pay native
  memory automatically. The spike is not a complete memory-admission proof.
- Stop/interrupt and actually drain all work before returning account/capacity;
  retain buffers/payments through their last aliases. Prove error, cancellation,
  early consumer drop, rejected Open and last-Session cleanup in the real Worker.
- Host-owned cleanup must cover crashed/reaped Workers and abandoned scratch,
  where a Worker destructor cannot run.
- Run exact application/feature/architecture gates and a newly built paired
  Host/Worker native workflow. CLI, source probes and Browser Mock cannot replace
  actual native integration evidence.

## Execution record, 2026-10-26

Environment: macOS 27.0.1 arm64, Rust 1.98.1 and Python 3.12.10. The published
crate is built locally with its cc backend and ordinary debug/test profiles;
the actual library features are `bundled,capi-v1,cc`. No native source patch,
system-library substitution or profile/RUSTFLAGS workaround is used.

Initial failures are retained as non-passes:

- The first test run passed one test and failed nine, with one ignored child
  helper. Required `temp_directory` configuration was rejected after external
  access had already been disabled. The bad-file test's broad error assertion
  was also too weak. Temporary-directory configuration now precedes disabling
  external access, all before native Open, and bad-file errors must come from
  the native Open stage.
- The next run failed all ten regular tests because the actual published
  archive reports the `dev88614` version label. Exact upstream tag/source
  identity was investigated before introducing the strict dual assertion above.
- The repaired reader source `7a98651bfb5f70cb80917268762666073535e511455e501a570b2dbc84ebfed7`
  passed ten tests and the deliberately crashed WAL child executed successfully.
  It did not yet contain the full FD-to-snapshot-to-reader composition.
- A Clippy invocation started before that final composition's direct
  `serde_json` dev-dependency was added; it failed on the stale resolved graph.
  The final independent lock explicitly adds that existing package edge; no
  application dependency or package identity changed.
- After resolving that edge, the first compile exposed an empty-slice
  comparison type ambiguity introduced by serde's extra equality impl. The
  assertion now checks `is_empty()` explicitly; the subsequent locked run
  passes the complete eleven-test composition.

The final locked/offline composition passes eleven Rust tests (plus the
actually executed crash-WAL child), fifteen OS tests, all-target strict Clippy,
format and diff/link checks. Exact source, lock and executable hashes are
recorded in [the plan ledger](../../docs/DUCKDB_PLUGIN_PLAN.md#execution-evidence).
Wrapper handle counts, source-protocol tests and source
identity are distinct from real application admission and native UI acceptance.
