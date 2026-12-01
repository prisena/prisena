# Inventoried official Iceberg DataFusion source

## Current ordinary local read-only integration — scoped native f985

The normal local table implementation invokes this checked source on its finite
admitted profile. The original 661 component proof is explicitly reused through
exact source/artifact equality; affected f985 tests, a new App/Worker chain,
actual closed tests and the [scoped native workflow](../../docs/research/delta-iceberg-local-read-only-native-verification-20261027.md)
are complete. The feature matrix passes by explicit source composition;
final PR review/publication remains pending in [the current table ledger](../../docs/TABLE_FORMAT_PLUGIN_PLAN.md#current-integration-status--2026-10-27).
Original inventories, archive identities, patches, manifests and licenses are
unchanged by this documentation update. Dated source-only/uncompiled and
metadata-only statements below retain their original checkpoint meaning; they
do not describe the current Some factory; its finite native scope is recorded
above. Unsupported families retain their explicit refusal boundaries.

Complete official `apache/datafusion-iceberg` workspace at
`ef8b51f958f66cd62ca939cb9fe4328e6abdbfac` (`iceberg-datafusion` 0.12.0),
paired only with inventoried official core 0.10.1 at
`90e454aa51863afd0ad70dd92cf0a2aed1995e07` in the separate checked-source
harness. All original upstream manifests, licenses, tests and fixtures remain.

## Arrow 60 re-base (2026-12-01, proposed)

[ADR-0301](../../docs/decisions/0301-upgrade-the-engine-to-datafusion-56-and-arrow-60.md)
moves this inventory from `b641e5ebe9e92967499ae7e440ba10d7797712df`
(DataFusion 55) to the revision above (DataFusion 56.0.0). Upstream replaced
its data source with lazy and eager `FileScanTaskProvider`s, so the checked
routes are rebuilt on them. The checked metadata route plans through
`LazyFileScanTaskProvider::open_with_metadata_reader`, which shares one scan
builder with `build()`. The opt-in scan routes always stay lazy and build no
task context, so nothing reads metadata at planning. `scan_now` and
`scan_now_with_stream_factory` take the session and `Option<&[usize]>`, and a
scan-stream source refuses a task provider. The `_now` constructors are gone
because upstream's constructors are now synchronous. The patch covers six
files (four changed, two added) and adds
`crates/datafusion/src/read/file_scan_task_provider/lazy.rs` to the patched
set. Statements below dated before 2026-12-01 describe the previous revision.

## Current application dependency selection

Owner-accepted [ADR-0212](../../docs/decisions/0212-adopt-inventoried-iceberg-core-and-provider.md)
selects this exact provider and its paired core through root immutable Git
identities and inventory path patches. Original manifests and checked-source
patches stay intact. Frozen `e44b5a73` passes application compiler/strict/
selection, source-bound Complete/backend artifact gates and fresh scoped native
compatibility on its qualified app pair. Format constructor/source/P-C/W,
complete capture and row admission remain separate. The [selection record](../../docs/research/iceberg-application-dependency-selection-20261025.md)
owns exact executed scope, hashes and original incomplete attempts.

The ordinary-enabled integration retains separate affected gates from the
qualified dependency sources. Current format/source C/P/W and native
qualification remain required; dependency results are not relabelled.
At the dependency-only JSON checkpoint, the adapter invoked neither provider
nor manifest reader. The current finite ordinary source invokes the checked
provider under its original Task/P/C/W.
The [core guide](../iceberg-rust/README.prisena.md#current-application-dependency-selection)
links current dependency results and the unchanged source/authority boundaries.

**Historical independent source verification, 2026-10-24.** The paired locked/offline
harness passes 40 null-mode and 41 native-deflate library tests (zero ignored),
including its original 22 unchanged source tests, and both all-target Clippy
modes with warnings denied. Actual macOS Cargo metadata/compiler artifacts
select this inventoried provider/core and preserve the original 46 engine
compiled-unit features. The private finite Complete OCF consumer lives only in
the independent harness; this provider source is unchanged. This is not an
application provider or native row/metadata authority. The
[core source guide](../iceberg-rust/README.prisena.md) owns the checked-record
profile, finite bridge scope, allocation/alias/error ownership, actual
per-execution injection, complete inventory/cohort verifiers and commands.

`source-origin.json` records the exact Git revision/archive identity:
115 original non-directory entries / 848,896 bytes;
raw `git archive --format=tar` SHA-256
`bdb0c94411deb8f815d1abbc6f35cf50c819bbbc0d77247dd398fca603799494`.
`source-inventory.json` covers the complete original/modified source and
`checked-records.patch` records the exact delta.

The patch adds one current-execution `QueryMetadataReaderFactory` to the
static provider and DataSource only. The real `DataSource::open` passes the
actual execution TaskContext Arc into it before planning. It installs the
returned checked reader into the actual core scan's metadata path; no unknown
or missing-member fallback is provided. Checked-route errors preserve their
original owning typed causes through DataFusion External; the existing default
route retains its previous error encoding and raw readers. Catalog/write/data
physical-reader behavior is unchanged. A native caller must still bind and
prepay its original Query/Preview resources and source/alias/drain lifetime.
That excluded source slice added no application dependency or capability.
ADR-0212 now governs root dependency selection only. The [core guide](../iceberg-rust/README.prisena.md) records exact
commands, actual feature/source proof, retained failed attempts and remaining
constructor/ownership/native gates.

## Opt-in execution stream — unqualified implementation

`QueryScanStreamFactory` is a separate opt-in on the static provider and source.
Each source build calls `for_scan` to obtain a distinct original-P-prepaid
`QueryScanStream` owner and metrics set. Repeat plans and self-join scans must
not share that per-scan metrics owner. The original DataSourceExec calls it with the exact executing TaskContext,
partition, borrowed original scan request, the same metrics set returned by its
`metrics` method, and any current-task checked metadata reader. Projection and
fetch remain on that source. A refusal has no stock fallback; a caller must not
execute a hidden second physical plan in the hook. The unselected branch keeps
the original core scan and error route. New trusted-fixture tests execute the
actual static provider and retain its same executed plan for metrics; they are
source only and have not compiled/run. This hook supplies no original P/W,
metadata/decoder, source or row authority. Native original admission, checked
physical/delete semantics, queued/running work and final fences remain required.
The exact provider patch then covered 5 paths (106 original, 2 added sources).

A later source-only seam extracts the existing snapshot constructor into an
identical synchronous entry; the old async API delegates to it. Native code can
therefore prepay construction without an extra future/executor. An explicit
residual-only filter policy reports Unsupported and refuses direct pushed
filters, leaving WHERE ahead of LIMIT in DataFusion. Ordinary providers keep
Inexact and their existing route. Two independent real-plan WHERE/LIMIT and
no-fallback tests are written, not run. This does not quote per-scan DataFusion
controls, activate an adapter, or qualify original P/W/source/alias ownership.
