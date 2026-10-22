# Delta provider read-context proof — 2026-10-22

This is the excluded P4a proof in [the migration ledger](../TABLE_FORMAT_PLUGIN_PLAN.md).
It selects the [inventoried core source](../../third_party/deltalake-core/README.prisena.md)
only in its independent checks workspace. It provides no application Preview/SQL,
native acceptance or production parser/source-allocation authority.

## Tested source and graph

All final gates bind clean implementation
`2d9026e7dc42e36280e60248bf5f4f2602d7fa64`, based on merged
`f78197d5dbe8de6134ea851e1616227840b71e86`. Subsequent result/ledger edits are
documentation only. The checks use ordinary Cargo profiles and their own target;
no RUSTFLAGS, debug/incremental or global lint overrides are selected.

The complete published deltalake-core 1.1.2 archive has SHA-256
`dbbe04f5de2041c60621db9c6ea1d12dcfe836f61d4c23c19c8dffc9e1d34d5c`.
All 4036 published files/18019405 bytes are inventoried; seven source files are
modified and one source module added. Upstream manifests, lock, license and all
other bytes are preserved. All 4037 inventoried current files were checked
byte-for-byte against their Git index objects, including the intentionally
force-added upstream binaries. The original package's dirty Git marker is
disclosed; its Git SHA alone is not used as source identity.

The independent lock retains all 433 other P1 registry identities. The 47 shared
engine packages match the application's source/checksum; its three additional
protobuf helpers stay 55.1.0. Kernel/default-engine registry packages are
0.28.1/0.28.0, unpatched. Application Cargo.toml/Cargo.lock, toolchain and Delta
declaration are byte-identical to the base. Rust 1.95 applies to excluded checks;
the application's documented floor remains unchanged.

## Results

| Gate | Result |
| --- | --- |
| Locked offline actual-provider unit suite | 31 passed, zero failed/ignored: nine reused P1 row-semantic tests and 22 new tests |
| Independent harness all-target Clippy with -D warnings | Passed |
| Harness fmt and eight changed/new source files' rustfmt checks | Passed; immutable upstream child modules are not reformatted |
| Archive/full source inventory/exact patch | Passed |
| Actual checks-lock and shared application cohort | Passed |
| Complete diff whitespace check | Passed; only the immutable upstream transcript and unified-diff context have the repository's narrow existing-style exceptions |

The path dependency emits eight compiler warnings in untouched upstream code.
The macOS test linker emits its large __eh_frame warning; proc-macro-error2 2.0.1
has a future-incompatibility notice. The harness's strict Clippy gate passes.
This is not a warning-free upstream build or a run of the complete upstream
package's tests. No application/Worker/frontend/native rerun is claimed by these
excluded-source gates.

The tests execute the real DeltaScanNext/DeltaScanExec:

- Actual differing Sessions reach fresh engine/factory hooks; repeated scans
  and self-joins obtain independent readers. Executed-plan identity and metrics
  are read from the exact plan Arc passed to collection.
- Engine/factory/DV-footer refusals have no default-reader fallback. External
  and short-inline DV descriptors meet admission before conversion. The real
  trusted DV table returns eight logical rows.
- Full selected Add URLs reach admission before projection; foreign absolute,
  query and fragment identities refuse before data/backend resolution.
- Checked COUNT does not fold a false Add physical count. Required intent
  survives serde; absent authority refuses until explicit rebinding. Actual
  SQL INSERT refuses both bound and restored providers before hooks or storage
  writes, preserving every seed byte.
- A cold trusted Snapshot makes actual JSON9 and checkpoint8 sidecar reads
  pass through injected metadata handlers. A legitimate checkpoint-root hint
  or materialized seed may skip rereads; the test does not count bootstrap
  work as provider injection.
- Current-thread/multithread experiments hold an actual started DV closure
  through planning cancellation and runtime join. A parked blocking pool
  proves the queued explicit-file resolver retains context after planning
  is dropped. LIMIT, early consumer drop and an actual AsyncFileReader error
  release real readers/context after runtime join without metric traversal.

These experiments cover their stated facade/blocking producers. Delegated
published handlers still use trusted fixture inputs; the tests do not prove
complete internal handler/background-runtime drain or production reservations.

## Corrected test assumptions and audit

An initial harness build used a private reader-module import; the public
DataFusion re-export fixed compilation. The first 29-test run passed 27 and
exposed two incorrect test assumptions. Its checkpoint expectation of 45 was
replaced by an independently executed physical reference: JSON0..9 select eight
active files, actual Parquet footers and decoded IDs establish 44 rows/IDs1..44,
and the default provider with the same batch3 Session returns exactly those IDs.
SUM990 alone had not established the count. The reference remains in the suite.

The multithread cancellation assertion now accepts precisely either Tokio
abort or the original cooperative cancelled-scope error, while rejecting
successful planning and retaining the real closure/owner/join assertions.

An extra independent API audit found a P2 resolver ownership gap. The actual
blocking normalization closure now owns context and checkpoints before/after
work, preserving original normalization errors; its parked-pool regression
passes. Independent Standards and Spec reviews at the tested source each have zero
remaining actionable findings. The final documentation increment is separately
rechecked before exact-head publication.

Raw logs remain local at `/tmp/prisena-p4a-*.log`. Source/cohort commands and
current limits belong to the source guide. Bounded streaming/DV admission,
finite descriptor closure, complete Query drain, Preview/SQL/native integration,
Iceberg and the remaining P4–P8 work are still required.
