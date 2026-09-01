# Delta Lake dependency and API route spike

> **PROTOTYPE — NOT PRODUCTION**
>
> This directory is excluded from Prisena's Cargo workspace and application
> dependency graph. Its lockfiles and compatibility patch are route evidence
> only. They must not be copied into the product dependency policy or used as
> release evidence.

This Phase-0/Phase-1 spike tests whether the current Delta Rust projects can
satisfy Prisena's existing DataFusion 54.1, caller-owned storage, immutable
Session and format-correct query seams. It intentionally does not integrate
Delta into `prisena-core` or the frontend.

## Result

The product route is **conditionally viable, but the published provider is not
admissible yet**:

- Published `deltalake = 0.32.4` exposes the required
  `DeltaTableBuilder::with_storage_backend(Arc<dyn ObjectStore>, Url)` seam and
  can load through a caller-owned, mutation-denying `object_store = 0.13.2`
  wrapper. `with_version(Version)` freezes an exact log version before load;
  `DeltaTable::table_provider()` then builds from that loaded snapshot.
- Its query provider is `DeltaScanNext`, built by
  `DeltaTable::table_provider()`. It is a DataFusion **53.1.0** `TableProvider`,
  not a DataFusion **54.1.0** provider. Rust treats the two traits as distinct
  identities, so it cannot be registered in Prisena's current query runtime.
- PR [delta-rs #4525](https://github.com/delta-io/delta-rs/pull/4525)
  established a historical DF54 migration. Exact delta-rs revision
  `20bdf3c2c62416923fe327bd0e41976627f143ec` compiles here against DF54.1 and
  preserves the caller-owned storage and `DeltaScanNext` APIs. It is not a
  product pin: that revision declared a floating `buoyant/main` kernel source.
  The isolated probe replaces that float with the published
  `buoyant_kernel = 0.22.2` cohort used by delta-rs 0.32.4, consistent with the
  PR's stated “pure DataFusion bump.”
- Official `delta_kernel = 0.27.1` compiles independently as a scan/protocol
  oracle. With default features disabled, its dependency tree contains no
  DataFusion crate and it exports no DataFusion `TableProvider`.
- A bounded official-fixture matrix now executes through historical DF54
  `DeltaScanNext` and a caller-owned read-only audit store. It proves exact
  v0/v1 JSON-log replay, Remove+Add reconciliation, a real UUID-relative DV
  query, name column mapping, partition/stats pruning, unknown-feature
  rejection, catalog-managed path-open rejection and foreign-DV rejection.

ADR-0083 subsequently accepted the exact `20bdf3c2...` source plus the frozen
`buoyant_kernel = 0.22.2` compatibility cohort for the prototype. The spike
remains excluded evidence, not a second product implementation. The expanded
matrix now exposes an important limit of that exact cohort: the official V2
JSON-checkpoint/sidecar fixture is rejected at the `V2Checkpoint` reader-feature
gate. V1 and generated multipart V1 checkpoints pass. V2 therefore remains a
typed dependency blocker, not a supported checkpoint claim.

Use official Delta Kernel independently where its packaged public interface
permits. The `kernel-oracle` probe now independently validates protocol/
metadata compatibility plus logical/physical column-mapping names. The
published `delta_kernel = 0.27.1` package intentionally ships no public default
Engine, so that Rust probe alone does **not** claim an independent Snapshot
replay or row-result oracle. The separate `jvm-oracle` now closes that gap with
official Delta Spark 3.3.1 / Spark 3.5.3 on Java 17. It independently replays
exact Versions and compares complete bounded logical rows for deletion vectors,
name mapping, `id` plus nested mapping, additive schema evolution, and CDF with
the same results asserted by `prisena-delta`.

## Why a `ListingTable` is not a Delta provider

A generic Parquet `ListingTable` only discovers Parquet objects and reads their
physical schemas. It cannot reconstruct or enforce Delta's selected snapshot:

1. `_delta_log` JSON commits and checkpoints determine the active Add set and
   Remove tombstones; directory presence does not.
2. An Add action may attach an inline, relative or absolute Deletion Vector.
   Query correctness requires filtering the referenced physical row indexes.
3. Column mapping can make physical Parquet field names/IDs differ from the
   logical Delta schema. Query correctness requires the scan's physical schema
   and per-file logical transformation.
4. Protocol/table-feature admission must fail closed before reading files.

The published compile assertion therefore targets
`deltalake::delta_datafusion::DeltaScanNext`, and the runtime test verifies that
`DeltaTable::table_provider()` actually returns that type. Delta-rs's provider
builds a kernel scan, replays Deletion Vectors and applies scan transformations;
substituting a `ListingTable` would delete those semantics. See the official
[Delta protocol](https://github.com/delta-io/delta/blob/master/PROTOCOL.md),
[0.32.4 provider source](https://github.com/delta-io/delta-rs/blob/rust-v0.32.4/crates/core/src/delta_datafusion/table_provider/next/mod.rs),
and [0.32.4 scan planning source](https://github.com/delta-io/delta-rs/blob/rust-v0.32.4/crates/core/src/delta_datafusion/table_provider/next/scan/plan.rs).

The product/local and spike matrices now additionally cover:

- additive schema evolution across three official-writer versions;
- `id` mapping and nested field IDs using the exact upstream physical-field
  contract plus Apache Arrow's Parquet writer;
- a native `scan_cdf` leaf returning insert/update-preimage/update-postimage
  rows from the unchanged official CDF fixture while the fixed `data` provider
  remains the bound current snapshot;
- complete CDF input closure, with missing history or column mapping producing
  a typed unsupported terminal rather than a false `available` label;
- V1, generated two-part V1, and official V2+sidecar checkpoint gates (the V2
  result is the dependency blocker above);
- official log-compaction writing and distinct exact-range artifact
  classification;
- duplicate/conflicting action-key, protocol, metadata, data-path/CDF-path
  rejection, a 49-version official-writer scale lane, and a five-feature
  unsupported-reader matrix.

Remaining local protocol work includes the broader inline/path-relative DV
malformation matrix and out-of-range row indexes. Cancellation is deliberately
not added to the format leaf: Open and Run cancellation authority belongs to
`prisena-core`/the capture and query lifecycles, while an already-built
DataFusion plan follows the process Run gate. Guarded S3 revision closure is a
separate remote seam.

Passing a plain-Parquet query is not an acceptance substitute for this matrix.

## Spike layout

### `published/`

Pins:

- `deltalake = 0.32.4`, with `datafusion` and `rustls` features;
- direct `datafusion53 = 53.1.0` and `datafusion54 = 54.1.0` dependencies;
- `object_store = 0.13.2`.

The tests prove:

- `DeltaTableBuilder::with_storage_backend` accepts a caller-owned backend;
- `DeltaTableBuilder::with_version(0)` loads the explicitly selected state;
- a minimal Delta log loads entirely through the read-only wrapper;
- `put` and `delete` fail at that wrapper;
- `DeltaTable::table_provider()` returns `DeltaScanNext`;
- `DeltaScanNext` implements only the directly pinned DF53 provider trait;
- DF53 and DF54 provider trait objects have different Rust `TypeId`s.

The exact release dependency is also visible in the official
[`rust-v0.32.4` workspace manifest](https://github.com/delta-io/delta-rs/blob/rust-v0.32.4/Cargo.toml#L36-L41),
and the caller-owned store API is documented on
[`DeltaTableBuilder`](https://docs.rs/deltalake/0.32.4/deltalake/struct.DeltaTableBuilder.html#method.with_storage_backend).

### `historical-df54/`

Pins delta-rs source to `20bdf3c` from PR #4525 and DataFusion to 54.1.0. The
compile assertion proves the historical `DeltaScanNext` satisfies DF54's
`TableProvider`, while the builder assertion preserves caller-owned
`ObjectStore` injection.

This probe has its own workspace and lockfile because the upstream revision's
kernel dependency was branch-based. Its `[patch]` removes that float only for
the spike. Neither `20bdf3c` nor the patch is approved for production.

The correctness harness reads the shared unchanged, bounded official delta-rs
fixtures from `../../test-data/delta/`, stages them into `InMemory`, installs
`ReadOnlyAuditStore`, and then
loads and queries only through `with_storage_backend` and `DeltaScanNext`:

- version 0 of `table-with-dv-small` produces physical sum 45; version 1
  replays Remove+Add, decodes keep mask
  `[false, true, true, true, true, true, true, true, true, false]`, reads the
  real `.bin` DV and produces logical sum 36;
- `table_with_column_mapping` returns five logical rows, maps physical field
  names, reads only the BME Parquet object for both partition and mapped-stats
  predicates, and reads no data object for a fully stats-pruned predicate;
- an unknown reader feature and a path-only `catalogManaged` table fail during
  load before data reads; catalog-managed load specifically requires catalog
  authority's `max_catalog_version`;
- an absolute foreign DV URL fails as outside the table root, and the audit
  proves no foreign read was attempted;
- successful queries attempt zero mutations at the caller-owned store.
- the unchanged official CDF fixture executes through `scan_cdf` and returns
  the exact insert/update row semantics (never through `ListingTable`).

### `kernel-oracle/`

Pins official `delta_kernel = 0.27.1`; `internal-api` is enabled only in this
excluded oracle so `TableConfiguration` can independently validate the exact
protocol/metadata pair and resolve the official name-mapping fixture's logical
and physical field names. The compile contract also consumes `SnapshotRef`,
`Engine`, `ScanBuilder`, logical and physical schemas, physical predicates,
scan-file batches and per-file transforms. Those outputs define what a future
independent execution oracle must preserve.

Running `cargo tree -p delta_kernel@0.27.1` prints only
`delta_kernel v0.27.1` at the matching root; no DataFusion dependency occurs.
The project is an oracle, not an executor integration.

### `jvm-oracle/`

This standalone Maven project is outside the Cargo workspace and every product
manifest. It pins the official JVM reader cohort to
`io.delta:delta-spark_2.12:3.3.1`,
`org.apache.spark:spark-sql_2.12:3.5.3`, Scala 2.12.18, and Java 17. Surefire
runs Spark in a forked local process; neither `delta-rs`, `delta-kernel-rs`,
`buoyant_kernel`, DataFusion, nor a plain Parquet listing participates.

The seven-test gate:

- asserts the runtime dependency identities and SHA-256 hashes of the critical
  official Maven Central artifacts;
- reads V0 and V1 of `table-with-dv-small`, observing physical `0..9` at V0 and
  the DV-correct logical rows `1..8` with sum 36 at V1;
- reads all five logical rows from the unchanged `name` mapping fixture through
  logical partition and data names;
- reads the unchanged official CDF fixture at exact range V0–V2 and observes
  the insert, update preimage, and update postimage rows while exact Snapshot
  V2 remains only `(0, Mino)`;
- uses the official JVM writer to create three additive-schema Versions and
  compares every row, schema, null, and aggregate with Prisena's Rust gate;
- uses the official JVM writer to create an `id`-mapped nested struct and
  observes the exact logical rows `(1, Ada)` and `(2, Lin)`.

Java Delta Kernel remains a useful supplementary Snapshot/scan oracle, but its
public Java API has no row-level CDF executor. The primary-source capability and
version research is recorded in `INDEPENDENT_ORACLE_RESEARCH.md`.

## Re-run

Published release and kernel oracle:

```bash
cargo test --manifest-path spikes/delta-integration/Cargo.toml
cargo tree --manifest-path spikes/delta-integration/Cargo.toml \
  -p delta_kernel@0.27.1
```

Historical DF54 route:

```bash
cargo test \
  --manifest-path spikes/delta-integration/historical-df54/Cargo.toml
```

Resolve the JVM oracle once, then require offline execution:

```bash
spikes/delta-integration/jvm-oracle/run.sh --resolve
spikes/delta-integration/jvm-oracle/run.sh --offline
```

Expected gate summary from 2026-08-30:

```text
published:       2 passed
kernel-oracle:   2 passed
historical-df54: 1 passed
correctness:      6 passed
jvm-oracle:       7 passed
prisena-delta:    29 passed
```

The excluded `spikes/delta-integration/Cargo.lock` contains both DataFusion
53.1.0 and 54.1.0 by design so the incompatibility is executable evidence. The
application's root lock remains on its single DF54.1 policy graph, and the
historical spike lock contains only DF54.1 for the provider line.

## Product integration entry gate

Before creating `prisena-delta`, require all of the following:

1. Record the provider dependency decision: a published DF54-compatible
   delta-rs release, or one immutable audited revision/fork. Do not adopt the
   floating historical route.
2. Extend the accepted bounded matrix only with the remaining checkpoint,
   mapping, DV and revision cases listed above; continue comparing against
   official Delta acceptance/kernel output.
3. Compose the proven caller-owned store seam with Prisena's guarded S3
   transport and object-revision closure rather than adding a second backend.
4. Freeze one selected log version plus positive/negative object observations
   before publishing a Session.
5. Only then design `prisena-delta`'s immutable Current Revision arena and its
   strict frontend decoder/routes. Reuse Prisena's Parquet leaf module, Query
   Run lifecycle and capture budgets; do not introduce a generic lakehouse
   tree or a generic storage interface.
