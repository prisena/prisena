# Inventoried official Iceberg DataFusion source

Complete official `apache/datafusion-iceberg` workspace at
`b641e5ebe9e92967499ae7e440ba10d7797712df` (`iceberg-datafusion` 0.12.0),
paired only with inventoried official core 0.10.1 at
`5b82ab99aeaf50bf4f5b3b776ac9cd6380a5f3e3` in the separate checked-source
harness. All original upstream manifests, licenses, tests and fixtures remain.

## Current application dependency selection

Owner-accepted [ADR-0212](../../docs/decisions/0212-adopt-inventoried-iceberg-core-and-provider.md)
selects this exact provider and its paired core through root immutable Git
identities and inventory path patches. Original manifests and checked-source
patches stay intact. Frozen `e44b5a73` passes application compiler/strict/
selection, source-bound Complete/backend artifact gates and fresh scoped native
compatibility on its qualified app pair. Format constructor/source/P-C/W,
complete capture and row admission remain separate. The [selection record](../../docs/research/iceberg-application-dependency-selection-20261025.md)
owns exact executed scope, hashes and original incomplete attempts.
The JSON-only production adapter invokes neither provider nor manifest reader.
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
106 original non-directory entries / 710,212 bytes;
raw `git archive --format=tar` SHA-256
`7142896ca727112370254c4058e88be94d1fe0346ee5ac1b9e17f59feb3219e5`.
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
