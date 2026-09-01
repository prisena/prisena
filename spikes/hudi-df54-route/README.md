# Hudi DF54 and caller-owned storage route

> **ISOLATED ADOPTION SPIKE — NOT APPLICATION SUPPORT**
>
> Nothing in this directory participates in Prisena's Cargo workspace. The
> patch targets an exact temporary checkout of official `apache/hudi-rs`; it is
> evidence for an upstreamable route, not a vendored Hudi implementation.

The dependency packaging and product-adoption decision is recorded separately
in `PACKAGING.md`; it includes generated `.crate` contents, checksums, license
and notice findings, and a fresh offline consumer proof.

## Result

The bounded COW and admitted MOR matrix are viable for the official fixtures
listed below: Parquet and Avro updates, Avro delete blocks, rollback commands,
log-only slices, and compacted-log deduplication.

- Official draft PR [apache/hudi-rs#698](https://github.com/apache/hudi-rs/pull/698)
  at exact head `c3e4009136443057be564b717c41c99420ae821c`
  already ports current main to DataFusion 55, Arrow/Parquet 59.2, and
  `object_store` 0.13.2.
- Backporting that change to Prisena's DataFusion 54.1.0 and Arrow/Parquet
  58.4.0 cohort required only two DataFusion source changes: omit the
  DF55-only `ExecutionPlan::apply_expressions` implementation and use DF54's
  singular `CreateExternalTable.location`. Python `pyo3` returns from 0.29 to
  0.28 to match Arrow 58's PyArrow bridge.
- The resolved graph has one DataFusion 54.1.0, Arrow 58.4.0,
  Parquet 58.4.0, and `object_store` 0.13.2 cohort. See
  `DEPENDENCY_TREE.txt`.
- A caller-owned `Arc<dyn ObjectStore>` can open a Hudi table and execute the
  admitted COW/MOR snapshot matrix without reconstructing storage from a URI
  or credentials.

The patch is
`hudi-pr698-df54-caller-owned-store.patch`. It applies cleanly to the exact PR
head; a second clean checkout passed `git apply --check`.

## Storage seam

The interface is deliberately two methods, placed where ownership actually
varies:

```rust
TableBuilder::from_base_uri(base_uri)
    .with_object_store(caller_owned_store)
    .build()
    .await?;

HudiDataSource::from_table(table, options).await?;
```

The implementation then keeps one storage truth:

1. `OptionResolver` reads `.hoodie/hoodie.properties` through the injected
   store.
2. One `Storage` handle is owned by `Table` and shared by `Timeline` and
   `FileSystemView`.
3. Table metadata, completed instants, partition/file listing, schema/footer
   reads, and DataFusion object-store registration all use that handle.
4. Table-owned `FileGroupReader`s derive read-specific Hudi configs while
   retaining the same object store; MOR base and log reads cannot switch
   adapters.
5. `HudiDataSource::from_table` consumes the already-resolved table and does
   not rebuild storage.
6. A caller-owned metadata-table child and its HFile reader inherit the same
   object store; only the base URI and read-specific Hudi configs change.
7. Per-read storage overrides fail explicitly for a caller-owned store instead
   of silently replacing its authority. Existing URI/options constructors keep
   their original override behavior.

This is a real seam with two adapters: upstream URI/options construction and a
caller-supplied custom store. It is enough for Prisena's contained store to
remain the sole read authority on every proved route.

## Evidence by table mode

### COW execution: proved

The added integration test seeds `.hoodie` metadata and a Parquet base file in
an `object_store::memory::InMemory`, opens it through the injected store,
registers the resulting provider in DataFusion 54.1.0, and executes:

```sql
SELECT id FROM data WHERE id = 42
```

It returns exactly one row with `id = 42`. PR #698's existing local filesystem
`test_v9_txns_cow_tables` also passes after the DF54 backport, proving the
default local adapter was not displaced.

### MOR topology: proved

A second custom-memory fixture opens a completed `deltacommit` and projects one
file slice containing its base Parquet file and log file. This proves the
injected store covers the timeline and file-slice topology path.

### MOR execution — Parquet update: proved

The official
`SampleTable::V6SimplekeygenNonhivestyle` fixture is copied byte-for-byte into
an InMemory store before that store is wrapped by a mutation-denying adapter.
It contains real base Parquet files and active Parquet log payloads. A
DataFusion snapshot query exercises projection and filtering:

```sql
SELECT id, name, "isActive"
FROM sample
WHERE "byteField" = 10
ORDER BY id
```

The result is `(Alice, false)` and `(Carol, true)`. Read-optimized base state
contains `(Alice, true)`, so the false value proves that the active MOR update
was decoded and merged rather than topology being mistaken for execution.
The guarded store observes the metadata/base/log reads and returns a typed
`object_store::Error::NotImplemented` for mutation. Because a newly constructed
`memory://` store would be empty, successful execution also proves that the
table-owned FileGroupReader retained the caller's exact store.

The upstream local
`test_partitioned_parquet_mor_snapshot_query_matches_core_after_partition_pruning`
passes as well, so storage propagation did not displace the default adapter.

### MOR execution — Avro update and delete: proved

Two official V6 Avro-log fixtures supply independent SQL-authored truth:

- `V6Trips8I1U`: `rider-D` changes from fare `33.90` in the base file to
  `25.0`; a partition/filter/projection query returns only that updated value.
- `V6Trips8I3D`: an Avro delete block removes riders A, C, and D from the
  `san_francisco` partition; the projected ordered result contains only
  `rider-E`.

Both execute through the mutation-denying caller-owned store with zero Hudi
mutation attempts.

### MOR execution — rollback: proved

`SampleTable::V6NonpartitionedRollback` contains base data, a data log, a
rollback command block, and a later data log. The ordered DF54 snapshot is
exactly Alice/Bob/Carol, all active. Alice's rolled-back false update and the
rolled-back Diana insert are absent; Bob's later true update survives.

### MOR execution — log-only and compacted blocks: proved with reader v2

The V9 `MorLayoutLogOnly` fixture has no base file: three Avro logs insert
k1/k2/k3, update k1, and delete k3. With reader version 2 explicitly pinned,
the projected result is exactly `(k1, UPD)` and `(k2, WARN)`.

The V9 `MorLayoutLogCompaction` fixture has five logs and a compacted block.
The result is exactly three rows:

```text
k1 U1    severity=1  round=2
k2 U2    severity=2  round=3
k3 ERROR severity=99 round=4
```

The exact three-row assertion proves superseded source blocks do not reappear
as duplicates. Reader v1 is not admitted for either log-only fixture; upstream
gold-parity tests document that it loses required columns, so these route tests
pin `hoodie.read.file.group.reader.version=2`.

### Table-version Open: proved, deeper MDT behavior remains gated

Caller-owned basic Open succeeds for official V8/layout-2 and V9/layout-2 COW
fixtures and selects a completed instant. The upstream validation suite still
fails closed for unsupported table/layout combinations.

The patch also propagates caller-owned storage into metadata-table child
construction and the child HFile reader, removing the previously masked URI
reconstruction path. The current V9 log-only fixtures declare metadata
partitions but do not package an MDT, so they exercise contained failure plus
storage-listing fallback, not successful MDT payload decoding.

### Remaining MOR and remote gates

This matrix does not yet prove a packaged V8/V9 metadata-table payload through
the caller-owned HFile path, schema-evolution/log-only combinations, every
delete ordering type, or a real guarded S3 transport with revision conditions,
budgets, cancellation, and revocation. Those remain separate gates; no broad
remote Hudi support claim follows from the in-memory adapter.

## Reproduce

Run the helper with a new temporary checkout path:

```bash
spikes/hudi-df54-route/verify.sh /private/tmp/hudi-df54-verify
```

It clones the official repository, fetches PR #698, checks out the exact head,
applies the patch, and runs:

```text
cargo check -p hudi-datafusion --no-default-features
cargo test -p hudi-datafusion --no-default-features --test caller_owned_store
cargo test -p hudi-datafusion --no-default-features --test query_tests test_v9_txns_cow_tables
cargo test -p hudi-datafusion --no-default-features --test query_tests test_partitioned_parquet_mor_snapshot_query_matches_core_after_partition_pruning
cargo test -p hudi-core --no-default-features --lib
cargo clippy -p hudi-core -p hudi-datafusion --no-default-features --all-targets -- -D warnings
cargo fmt -p hudi-core -p hudi-datafusion -- --check
```

Observed on 2026-08-30:

- DF54 compile check: passed.
- Caller-owned custom-memory tests: 9 passed — COW query, MOR topology,
  Parquet update, Avro update, Avro delete, rollback, log-only execution,
  compacted-block deduplication, and V8/V9 basic Open.
- Official local COW regression: 1 passed.
- Official local Parquet MOR regression: 1 passed.
- Official Hudi core suite without optional Lance/spill features: 1,263 passed,
  2 explicitly ignored.
- All-target warnings-denied Clippy: passed.
- rustfmt check and `git diff --check`: passed.

## Patch scope and upstream recommendation

Relative to PR #698 head, the patch changes 16 files with 839 additions and 81
deletions; 622 added lines are the nine self-contained integration tests and
their read-only adapter/fixture loader. It does not copy upstream source into
Prisena.

Recommended upstream split:

1. Submit the caller-owned store seam, table-owned FileGroupReader propagation,
   and COW/MOR tests against the dependency cohort selected by #698.
2. Keep the small DF54 backport as a Prisena dependency-policy patch only if
   Prisena must integrate before Hudi and Prisena converge on one released
   DataFusion cohort.
3. Keep a successful packaged-MDT/HFile test and real guarded-S3 transport
   admission separate from this in-memory semantic matrix.

## Primary sources

- [Official PR #698: DataFusion 55 / Arrow 59 / object_store 0.13 port](https://github.com/apache/hudi-rs/pull/698)
- [Exact PR head commit](https://github.com/apache/hudi-rs/commit/c3e4009136443057be564b717c41c99420ae821c)
- [Official hudi-rs repository](https://github.com/apache/hudi-rs)
- [Official fixture catalog](https://github.com/apache/hudi-rs/blob/c3e4009136443057be564b717c41c99420ae821c/crates/test/src/lib.rs)
- [Official MOR layout harness and independent gold expectations](https://github.com/apache/hudi-rs/blob/c3e4009136443057be564b717c41c99420ae821c/crates/core/src/file_group/reader_v2/harness_tests.rs)
- [Official V6 Avro update fixture SQL](https://github.com/apache/hudi-rs/blob/c3e4009136443057be564b717c41c99420ae821c/crates/test/data/quickstart_trips_table/mor/avro/v6_trips_8i1u.sql)
- [Official V6 Avro delete fixture SQL](https://github.com/apache/hudi-rs/blob/c3e4009136443057be564b717c41c99420ae821c/crates/test/data/quickstart_trips_table/mor/avro/v6_trips_8i3d.sql)
- [Hudi technical specification: completed instants and file slices](https://hudi.apache.org/learn/tech-specs/)
- [Hudi storage layout](https://hudi.apache.org/docs/1.0.1/storage_layouts/)
- [DataFusion 54 changelog](https://github.com/apache/datafusion/blob/main/dev/changelog/54.0.0.md)
