# Paimon and paimon-datafusion crate capabilities (0.3.0)

- **Status:** Research note, non-normative
- **Researched:** 2026-08-06
- **Scope:** What `paimon` 0.3.0 and `paimon-datafusion` 0.3.0 (crates.io,
  Apache paimon-rust) provide for opening a local Paimon table directory as a
  single revision-bound inspection target: filesystem-catalog layout
  requirements, typed read access to snapshot/manifest/data-file metadata,
  DataFusion TableProvider registration, time-travel/branch/tag selection,
  primary-key merge-on-read and deletion-vector handling, and pinned
  dependency versions
- **Source policy:** Primary sources only: docs.rs API documentation, the
  apache/paimon-rust repository at release tag `v0.3.0` (commit
  `7b54d44c487590f4d84952533f110ba16e9346a4`), crates.io metadata, and the
  official Paimon Rust documentation site. Source-code citations below name
  files at that tag.

## Verdict summary

The route is viable on all five axes. The filesystem catalog itself demands a
`warehouse/<db>.db/<table>` layout, but the crate's public API lets an
application bind a bare table directory directly — the catalog's own
`get_table` is a thin composition of public pieces (`FileIO::from_path`,
`SchemaManager::latest`, `Table::new`). Typed read access covers the full
structure chain (snapshot → manifest lists → manifest entries → data files
with stats), snapshot pinning is expressible per table copy, and the
DataFusion integration registers a `Table` as a `TableProvider` compatible
with Prisena's DataFusion 54.1.0 / arrow 58.4.0 resolution. Primary-key
merge-on-read and deletion vectors are genuinely implemented in the read
path, with precisely documented unsupported combinations.

## 1. Opening a bare local table directory

### The filesystem catalog requires a warehouse layout

`FileSystemCatalog::new(options)` requires a `warehouse` option and resolves
tables strictly as `warehouse / <database>.db / <table>`
(`crates/paimon/src/catalog/filesystem.rs`; `DB_SUFFIX = ".db"` in
`catalog/mod.rs`). `get_table(&Identifier)` validates the identifier, checks
table existence under that computed path, and loads the latest schema. There
is no path-based `get_table` and no way to point the catalog at a single
table directory. A user-picked table directory whose parent does not end in
`.db` cannot be opened through the catalog.

### But the catalog is not required

Everything `get_table` does is public API, so a bare directory can be bound
directly:

```rust
let file_io = FileIO::from_path(&table_dir)?.build()?;          // io/file_io.rs
let schema_manager = SchemaManager::new(file_io.clone(), table_dir.clone());
let schema = schema_manager.latest().await?                      // reads schema/schema-N
    .ok_or(/* not a Paimon table */)?;
let table = Table::new(
    file_io,
    Identifier::new("local", "data"),   // cosmetic; not validated by Table::new
    table_dir,
    (*schema).clone(),
    None,                               // no REST env
);
```

This is exactly the composition `FileSystemCatalog::get_table` performs after
computing `table_path` (`catalog/filesystem.rs:299`). `Table::new` is `pub`
(`table/mod.rs`), stores identifier/location verbatim, and derives a
`SchemaManager` from the location. The presence of at least one
`schema/schema-N` file is the effective "this is a Paimon table" probe — the
catalog's own `table_exists` uses the same signal.

Consequences for the app:

- The `Identifier` given to `Table::new` is display metadata; nothing checks
  it against the path.
- The catalog-only conveniences that are lost are the `db.table` namespace
  and the `table$snapshots`-style system-table SQL routing (section 3); the
  typed managers in section 2 cover the same evidence without a catalog.
- `CatalogFactory::create` supports only `metastore = filesystem | rest`
  (`catalog/factory.rs`), so there is no other catalog escape hatch.
- Default crate features already include `storage-fs` (local filesystem via
  `opendal-service-fs`), per the
  [getting-started documentation](https://paimon.apache.org/docs/rust/).

## 2. Typed structure evidence

The crate exposes the full metadata chain as typed, public, read-oriented
API. All of the following were verified in `crates/paimon/src` at v0.3.0.

### Snapshot level

- `SnapshotManager::new(file_io, table_path)` (`table/snapshot_manager.rs`):
  `list_all_ids`, `list_all`, `get_snapshot(id)`, `get_latest_snapshot`,
  `earliest_snapshot_id`, `get_latest_snapshot_id`, timestamp lookups
  (`earlier_or_equal_time_millis`, …), plus `snapshot_path(id)` and
  `manifest_dir()`/`manifest_path(name)` for physical paths. `with_branch`
  redirects to a branch's snapshot directory.
- `Snapshot` (`spec/snapshot.rs`) is a typed JSON mapping: `id`, `schema_id`,
  `base_manifest_list`, `delta_manifest_list`, `changelog_manifest_list`,
  `index_manifest`, `commit_user`, `commit_kind` (Append/Compact/Overwrite/…),
  `time_millis`, `total_record_count`, `delta_record_count`, `watermark`,
  `next_row_id`, `properties`.

### Manifest level

- `ManifestList::read(&file_io, path) -> Vec<ManifestFileMeta>`
  (`spec/manifest_list.rs`) reads the Avro manifest list.
  `ManifestFileMeta` carries `file_name`, `file_size`, `num_added_files`,
  `num_deleted_files`, `partition_stats` (`BinaryTableStats`), `schema_id`,
  min/max bucket, min/max level, min/max row id.
- `Manifest::read(&file_io, path) -> Vec<ManifestEntry>`
  (`spec/manifest.rs`), plus `read_filtered` for pruned reads.
  `ManifestEntry` carries kind (ADD/DELETE), `partition` bytes
  (`BinaryRow`-encoded), `bucket`, `total_buckets`, and the `DataFileMeta`.
- `IndexManifest`/`IndexFileMeta` (`spec/index_manifest.rs`,
  `spec/index_file_meta.rs`) expose index files including
  `DELETION_VECTORS` entries with per-data-file ranges.

### Data-file level

`DataFileMeta` (`spec/data_file.rs`) is fully typed: `file_name`,
`file_size`, `row_count`, `min_key`/`max_key`, `key_stats`/`value_stats`
(`BinaryTableStats`: per-column min/max/null counts), min/max sequence
number, `schema_id`, `level`, `extra_files`, `creation_time`,
`delete_row_count`, `embedded_index`, `file_source`, `value_stats_cols`,
`external_path`, `first_row_id`, `write_cols`. Path helpers
(`data_file_path(bucket_path)`, `data_file_index_path`, `collect_files`)
resolve concrete file locations — which is exactly what the app needs to hand
a member Parquet file to its existing Parquet inspector.

### Planning level (partitions, buckets, splits)

- `Table::new_read_builder() → ReadBuilder → new_scan() → TableScan` with
  `plan()` and `plan_with_trace()` (`table/table_scan.rs`). The `Plan`
  contains `Vec<DataSplit>`; each `DataSplit` (`table/source.rs`) exposes
  `snapshot_id`, `partition` (`BinaryRow`), `bucket`, `bucket_path`,
  `data_files: &[DataFileMeta]`, per-file `DeletionFile`s
  (`path`/`offset`/`length`/`cardinality`), row counts, and
  `raw_convertible`.
- `ScanTrace` (`table/scan_trace.rs`) is a typed pruning record: manifest
  counts before/after partition pruning, entries pruned by bucket, partition,
  level, row ranges, data stats, final splits/files — first-class
  scan-planning evidence.
- `list_partitions_from_file_system` (`catalog/partition_listing.rs`) and
  `PartitionStat` aggregate partition-level record counts/sizes.
- Tags and branches: `TagManager::list_all() -> Vec<(String, Snapshot)>`,
  `BranchManager::list_all()` (`table/tag_manager.rs`,
  `table/branch_manager.rs`). Schema history: `SchemaManager::list_all()`.
- Incremental deltas: `ReadBuilder::new_incremental_scan(mode,
  start_exclusive, end_inclusive)` over snapshot ID ranges.

So yes: the app can enumerate a snapshot's manifests, partitions, buckets,
and data files with statistics entirely through typed API, without parsing
Avro/JSON itself.

## 3. DataFusion registration, session, and revision options

### Registration

Three tiers exist in `paimon-datafusion`
(`crates/integrations/datafusion/src`):

1. **Single table (recommended for the app's `data` binding):**
   `PaimonTableProvider::try_new(table)` then
   `ctx.register_table("data", Arc::new(provider))` — the crate-root
   documented usage. The provider plans splits eagerly per query via
   `ReadBuilder`/`TableScan`, supports column projection, partition and data
   predicate pushdown (always reported *inexact* to DataFusion, so residual
   filters stay correct), limit pushdown, and split distribution across
   `target_partitions`. It carries its own runtime shim
   (`await_with_runtime`) for callers without an ambient Tokio runtime.
2. **Catalog level:** `PaimonCatalogProvider::new(name, Arc<dyn Catalog>,
   dynamic_options, blob_reader_registry, session_state)` +
   `PaimonSchemaProvider` — lazy `db.table` resolution, and the
   `table$snapshots` / `table$branch_b1` name routing. Requires a real
   `Catalog` implementation (filesystem or REST), so it is not directly
   usable for a bare directory.
3. **Full SQL layer:** `SQLContext` — own parsing layer adding Paimon DDL,
   DML (`INSERT`/`UPDATE`/`DELETE`/`MERGE INTO`), procedures
   (`CALL sys.create_tag` etc.), `SET`/`RESET 'paimon.*'` session options,
   and time-travel SQL.

Caution for a read-only product: `PaimonTableProvider` is documented as a
read-only provider but does implement `TableProvider::insert_into`
(append/overwrite via `PaimonDataSink`). Reads are side-effect free; the app
must simply keep its existing read-only statement policy so DataFusion never
routes an `INSERT` to the provider.

### Snapshot pinning (the revision-bound requirement)

Without a selector, every `scan()` re-resolves the *latest* snapshot at plan
time — a plain registered provider is **not** snapshot-stable across
queries. The correct pinning idiom is on the core `Table`:

```rust
let snapshot = table.snapshot_manager().get_latest_snapshot().await?...;
let pinned = table.copy_with_time_travel(HashMap::from([
    ("scan.snapshot-id".to_string(), snapshot.id().to_string()),
])).await?;
```

`copy_with_time_travel` resolves the selector once, stores the resolved
`Snapshot` in the copy (`travel_snapshot`), and switches to the snapshot's
schema if it differs; `TableScan::resolve_snapshot` then reuses that stored
snapshot on every plan (`table/table_scan.rs:1135`). Selector resolution
failures fall back silently (mirroring Java), so the app should verify
`has_resolved_travel_snapshot()` after the call. Registering a provider over
the pinned copy gives snapshot-correct semantics for the whole session.

### Time travel, branches, tags

- Selector options (per table copy or per session): `scan.snapshot-id`,
  `scan.tag-name`, `scan.timestamp-millis`, `scan.version` (accepts a
  snapshot ID or a tag name).
- SQL forms (via `SQLContext`/`PaimonRelationPlanner` only):
  `VERSION AS OF <n | 'tag'>`, `TIMESTAMP AS OF 'YYYY-MM-DD HH:MM:SS'`, and
  session-wide `SET 'paimon.scan.version' = '1'`.
- Branches: `Table::copy_with_branch(name)` switches snapshot/schema/tag
  managers to the branch directories and marks the copy as a read-only
  branch reference (writes rejected). SQL naming: `table$branch_b1`.
  Default branch constant is `main`.
- System tables (catalog/SQL route only): `$snapshots`, `$schemas`,
  `$manifests`, `$files`, `$partitions`, `$tags`, `$branches`, `$options`,
  `$table_indexes`, `$physical_files_size`, `$referenced_files_size`
  (`system_tables/mod.rs`). `$files` includes per-file min/max/null-count
  stats, level, sequence numbers; `$partitions` includes record counts and
  sizes. With plain `register_table` these are not exposed; the typed
  managers in section 2 are the equivalent evidence source.
- Explicitly rejected scan options (`CoreOptions::validate_scan_options`):
  `incremental-between`, `incremental-between-timestamp`,
  `incremental-between-scan-mode`, `scan.watermark`, and any `scan.mode`
  other than `default`/`from-snapshot`/`from-timestamp`.

## 4. Primary-key merge-on-read and deletion vectors

This was verified in the read-path source, not just docs. Merge-on-read is
implemented, not stubbed.

### Merge engines

`CoreOptions::merge_engine()` recognizes all four Java engines —
`deduplicate` (default), `partial-update`, `first-row`, `aggregation` — and
errors on anything else (`spec/core_options.rs:452`). Read dispatch
(`table/table_read.rs::to_arrow` → `read_pk`):

- **Deduplicate:** splits marked raw-convertible by scan planning read via
  the fast `DataFileReader`; the rest go through `KeyValueFileReader` into a
  LoserTree sort-merge (`table/sort_merge.rs`, modeled on Java
  `SortMergeReaderWithMinHeap` and DataFusion's `SortPreservingMergeStream`,
  using `arrow-row` for key comparison) applying a `MergeFunction` per key.
- **Partial-update / Aggregation:** KV sort-merge with
  `PartialUpdateConfig` / `FieldAggregator` merge functions.
- **First-row:** no KV merge; planned with `skip_level_zero` and read raw
  (`KeyValueFileReader` explicitly rejects `first-row`).
- Mixed plans interleave KV and raw streams; plans that would require mixing
  merged and unmerged semantics fail closed with `Unsupported`.

### Deletion vectors

- Format: RoaringBitmap-based `DeletionVector` with
  `read_from_bytes`/`cardinality`/`is_deleted` (`deletion_vector/core.rs`).
- Discovery: scan planning reads the snapshot's index manifest and attaches
  `DELETION_VECTORS`-type index entries as per-data-file `DeletionFile`
  references (`table/table_scan.rs:514–539`); `DataSplit` exposes them.
- Application: `DeletionVectorFactory` loads the DV for a file and the
  reader converts it into non-deleted row ranges pushed into the Parquet
  read (`data_file_reader.rs::dv_to_non_deleted_ranges`), so deleted rows
  are masked at scan time. DV tables read raw by design (stale key versions
  are masked, not merged).
- Options honored: `deletion-vectors.enabled`,
  `deletion-vectors.merge-on-read`.

### Precisely unsupported (verified error paths)

- `merge-engine=partial-update|aggregation` **with**
  `deletion-vectors.merge-on-read=true` → `Unsupported`.
- `merge-engine=partial-update|aggregation` with DVs can only read fully
  materialized compacted splits; otherwise `Unsupported`.
- Writing to a branch reference; incremental-between options;
  `scan.watermark`; non-default `scan.mode` values (section 3).
- Case-insensitive column matching exists only on the direct `ReadBuilder`
  API, not through SQL.

For an inspector this is a strong position: reads of PK tables are
merge-correct for the common configurations, and the failure mode for exotic
combinations is a typed error rather than wrong results.

## 5. Versions, MSRV, license, dependencies

Verified against the workspace manifests and `Cargo.lock` at tag `v0.3.0`
and crates.io metadata.

| Item | Value |
| --- | --- |
| `paimon` versions | 0.0.0 (2024-07-05), 0.1.0 (2026-04-29), 0.2.0 (2026-05-28), 0.3.0 (2026-07-27) |
| `paimon-datafusion` versions | 0.1.0, 0.2.0, 0.3.0 (same dates as paimon 0.1–0.3) |
| DataFusion requirement | `datafusion = "54.0.0"` (semver `^54`) — repo lock resolves 54.0.0 |
| arrow / parquet requirement | `arrow* = "58.0"`, `parquet = "58.0"` (features: async, zstd, lz4, snap) — repo lock resolves 58.3.0 |
| Prisena co-resolution | Prisena's lock already resolves datafusion 54.1.0 + arrow/parquet 58.4.0; both satisfy paimon's `^54` / `^58`, one arrow family in the tree |
| MSRV | `rust-version = 1.91.0` (workspace-wide, both crates); edition 2021 |
| License | Apache-2.0 (both crates) |

Notable dependencies of `paimon` (default features `storage-memory`,
`storage-fs`, `storage-oss`):

- **opendal-core 0.58** + per-service crates — all storage IO;
  `storage-fs` is the local filesystem backend.
- **apache-avro 0.21** (snappy, zstandard) — manifest/manifest-list reading.
- **parquet 58 / orc-rust 0.8** — data-file formats; `paimon-mosaic-core`
  0.2 (Mosaic read-only) and optional `vortex` 0.75 (off by default).
- **roaring 0.11** — deletion vectors.
- **reqwest 0.12** and **libloading 0.9** are unconditional dependencies
  (REST/DLF auth and index plugin loading) even for purely local use —
  worth noting for the dependency policy, though both are permissive.
- `paimon-datafusion` adds only datafusion 54, `constant_time_eq`,
  `lexical-write-float`, uuid, serde.
- Feature-trimming: `default-features = false, features = ["storage-fs"]`
  drops the OSS backend and its reqwest HTTP transport from opendal (the
  core `reqwest` dependency remains).

License hygiene of the transitive tree (repo's `DEPENDENCIES.rust.tsv`):
everything is permissive or a permissive choice. The only
copyleft-adjacent entries are OR-choices (`htmlescape` MIT/Apache/MPL-2.0,
`r-efi` MIT/Apache/LGPL, `stabby` Apache/EPL-2.0), and `stabby` enters only
via `datafusion-ffi`, which `paimon-datafusion` does not depend on.

## Consequences for the Paimon target route

1. **Open by path, not by catalog.** Bind the picked directory with
   `FileIO::from_path` + `SchemaManager::latest` + `Table::new`; treat a
   missing `schema/` listing as "not a Paimon table".
2. **Pin at open.** Resolve the latest main-branch snapshot once via
   `SnapshotManager`, then `copy_with_time_travel` with `scan.snapshot-id`
   and check `has_resolved_travel_snapshot()`. Register the pinned copy as
   `data` via `PaimonTableProvider::try_new` in the session.
3. **Structure evidence from typed managers,** not system tables:
   Snapshot → `ManifestList::read` → `Manifest::read` → `DataFileMeta`
   (+ `TagManager`/`BranchManager`/`SchemaManager`), with
   `plan_with_trace()`'s `ScanTrace` as scan-planning evidence and
   `DataFileMeta::data_file_path` as the bridge to the existing Parquet
   inspector.
4. **Keep the app's read-only statement policy** in front of the provider,
   since `insert_into` exists.

## Sources

- crates.io metadata: <https://crates.io/api/v1/crates/paimon>,
  <https://crates.io/api/v1/crates/paimon-datafusion>
- docs.rs: <https://docs.rs/paimon/0.3.0/paimon/>,
  <https://docs.rs/paimon-datafusion/0.3.0/paimon_datafusion/>
- Source: <https://github.com/apache/paimon-rust> at tag `v0.3.0`
  (commit `7b54d44c487590f4d84952533f110ba16e9346a4`), notably
  `crates/paimon/src/catalog/filesystem.rs`, `crates/paimon/src/table/`
  (`mod.rs`, `snapshot_manager.rs`, `table_scan.rs`, `table_read.rs`,
  `sort_merge.rs`, `scan_trace.rs`, `time_travel.rs`),
  `crates/paimon/src/spec/` (`snapshot.rs`, `manifest_list.rs`,
  `manifest.rs`, `manifest_entry.rs`, `data_file.rs`, `core_options.rs`),
  `crates/paimon/src/deletion_vector/`, and
  `crates/integrations/datafusion/src/` (`lib.rs`, `table/mod.rs`,
  `catalog.rs`, `sql_context.rs`, `system_tables/`)
- Official Rust docs site: <https://paimon.apache.org/docs/rust/>
  (Getting Started, SQL Integration — built from `docs/src` in the repo)
- Dependency/license inventory: `DEPENDENCIES.rust.tsv` and `Cargo.lock`
  at the same tag
