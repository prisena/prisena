# DataFusion 56 core upgrade — 2026-12-01

Research and implementation record for the first step of
[ADR-0301](../decisions/0301-upgrade-the-engine-to-datafusion-56-and-arrow-60.md):
the core cohort. Sources are the published crates in the local Cargo registry
at the stated versions. "Holds" means the cited upstream code is unchanged for
the use described; "changes" lists the edit made here.

## Baseline and targets

| Component | Baseline | Target |
| --- | --- | --- |
| DataFusion | 55.1.0 | 56.0.0 (published 2026-11-18) |
| Arrow / Parquet | 59.3.0 | 60.2.0 (published 2026-11-21) |
| `object_store` | 0.13.2 | 0.14.2 |
| `sqlparser` | 0.62.0 | 0.63.0 |
| `zstd-sys` / native Zstandard | 2.0.16 / 1.5.7 | 2.2.0 / 1.6.0 |
| Rust | 1.98.1 pinned | unchanged; DataFusion 56 requires 1.95, which every DataFusion-facing crate already declares |

## Steps

The core step builds every workspace member except the third-party-backed
`prisena-orc`, `prisena-plugin-orc`, `prisena-plugin-avro`,
`prisena-plugin-iceberg` and `prisena-plugin-delta`. Their inventoried sources
are still on Arrow 59 / DataFusion 55, and their plugins pass Arrow and
DataFusion types to the SDK, so they wait for the next steps. The lockfile
holds both cohorts until then.

| Upstream | Arrow 60 / DataFusion 56 status (2026-12-01) |
| --- | --- |
| `arrow-avro` | 60.2.0 published |
| `orc-rust` | still Arrow 59 published; the upstream upgrade (datafusion-contrib/orc-rust#91, open) only raises the manifest's Arrow requirement |
| `iceberg-rust`, `datafusion-iceberg` | main on Arrow 60 / DataFusion 56; unreleased |
| `deltalake-core` | 1.1.5 requires DataFusion 55; main (2.0.0) on DataFusion 56, unreleased |

## Step 2: ORC

The inventoried orc-rust 0.9.0 snapshot keeps its published sources. Its
maintained manifests raise `arrow` from 59.0 to 60.0 and the dev-only
`arrow-ipc` / `arrow-json` from 58.0 to 60.0, mirroring the open upstream
upgrade; the source compiles unchanged. The recorded patch and inventory are
regenerated with the verifier's own diff format (`verify-source.py` passes).
The `checks/` crate pins Arrow 60.2.0: 26 tests pass, and its Clippy gates and
the ORC leaf and plugin (67 tests) pass without code changes.

## Step 2: Avro

The inventoried `arrow-avro` snapshot is re-based on the published 60.2.0
archive (SHA-256 `ee843c3d…6eb6fda631ea3`). Each 59.3.0 checked-reader hunk
was re-applied to the 60.2.0 sources; the patch and inventory were regenerated
in the verifier's own diff format. Published 60.2.0 assembles fragmented
Header and Block sync markers and rejects a mismatched repeated Block marker
before decompression, so those fixes leave the patch together with
`src/reader/header.rs` (six files, 1,316 lines). A mismatch now reports
upstream's message; the leaf and `checks` tests match on "sync marker" and are
unchanged. Arrow Buffer's `Bytes` layout is unchanged, so the OCF flat-cost
quote keeps its 56-byte buffer control.

The snapshot moves to `zstd` 0.14 and `rand` 0.10, which the core cohort
already locks: the application lock gains no package and still links one
`zstd-sys`. The `checks/` crate pins Arrow 60.2.0 and `zstd` 0.14.

Tests: `checks` 26; the OCF feature matrix (10 without features and per codec,
44 `complete-records`, 47 `complete-native-deflate` and all features);
`prisena-avro` 21, `prisena-plugin-avro` 15 and `prisena-paimon` 163; the
Worker with the Avro plugin 74. Clippy with `-D warnings` is clean for each.

The documented `checks -p arrow-avro --lib` Clippy command never linted the
snapshot: Clippy lints only workspace members, and the snapshot is a path
dependency. Linted as its own package with its published lockfile and the five
application codecs, the checked 60.2.0 crate is clean, and the README now
documents that command.

## API changes fixed in the core

- `TableProvider::scan` takes `Option<&[usize]>`: the SDK's three providers,
  the Parquet, Paimon and DuckDB providers and ten Worker test providers.
- `LogicalPlan::DescribeTable` is gone; `Show`, `MaterializedCte` and
  `AsOfJoin` are new: Query's plan-kind labels.
- `ParquetMetaData::offset_index()` is replaced by a `PageIndexProvider`: four
  Parquet inspection sites and one test.
- `RowGroupMetaData::ordinal()` returns `i32`; the wire field stays `i16`.
- `LogicalType::File` is new: labelled `FILE`.
- `object_store` 0.14 adds `extensions` to `GetResult` and `ListResult`.
- Arrow 60 `Metadata` replaces `HashMap<String, String>` for field and schema
  metadata.

## Behavior that changed and how it is kept

- **Local execution.** DataFusion 56 has 26 default logical optimizer rules
  (`eliminate_aggregate_distinct` is new). The SDK's local origin check
  hard-coded 25, which would have failed every local live read with
  `localExecutionInvalid`; it now expects 26 (49 retained rule allocations).
- **Read-only SQL.** DataFusion 56 plans `SHOW TABLES`, `SHOW COLUMNS`,
  `SHOW CREATE TABLE`, `SHOW ALL`, `SHOW <variable>` and `SHOW FUNCTIONS` and
  answers them from the virtual information schema even while it is off; 55.1
  failed them at planning. `SHOW ALL` would also list the Worker's spill
  directory. The Query planner refuses any `Show` other than `Describe`, at any
  depth (an `EXPLAIN ANALYZE SHOW …` included), as the same unclassified
  planning failure 55.1 returned. `DESCRIBE` stays accepted. ASOF joins now
  plan; they are ordinary read-only queries.
- **JSON object order.** `datafusion-physical-plan` 55.1 enabled
  `serde_json/preserve_order` for every Worker build; 56 does not, which would
  have switched every Worker `serde_json::Map` to sorted keys. The plugin SDK
  and Query crates now declare it. The Host graph never had it.

## Re-derived ledgers

- **Footer preflight** (`prisena-parquet-admission/src/footer.rs`). Compared
  against the 60.2 Thrift reader: `ColumnOrder` 2 (IEEE 754 total order) and
  3 (INT96 timestamp order) are empty markers its writer emits for every
  floating-point and INT96 column; `Statistics.nan_count` (9) is a
  non-negative i64; `LogicalType.FILE` (19) is an empty marker. All four are
  admitted by the neutral walk; the strict physical profile admits the orders
  and NaN counts and refuses `FILE`. `RowGroup.ordinal` stays an `i16` on the
  wire. Without this, every Parquet 60 DOUBLE footer was refused. 60.2's
  Thrift hardening narrows two documented reader differences (generic skip now
  consumes one byte per collection boolean; empty known lists accept any
  element type, which the preflight still refuses).
- **Schema quotes** (`schema_only.rs`, `read_metadata.rs`, `schema.rs`).
  Parquet still builds a one-entry `HashMap` for a field ID; Arrow 60 copies it
  into an ordered map: a pair `Vec`, one B-tree node and an `Arc`. The quotes
  now add that copy, pricing the node as internal as the SDK does. The
  measured peaks that had exceeded the old quotes (996 B against 810 B; 1,017 B
  against 791 B) are now covered.
- **Rows invoices** (`rows_frame_funding.rs`, `nested_rows_frame_funding.rs`).
  Metadata has no capacity and needs no sort scratch for IPC encoding or
  Display; IPC preallocates one private `DictionaryToEncode` slot per flattened
  field, now priced from its `{i64, ArrayData, bool}` field layouts instead of
  `EncodedData`; a batch message is no longer copied (the term over-prices it);
  validity buffers are zero-length for nodes without nulls (over-priced). The
  dead `metadata_slots` bound is removed from the nested invoice and from the
  Hudi value-alias quote, whose equality probe count is now one.
- **Paimon Zstandard.** The bindings, `ZSTD_FrameHeader`, error and frame
  enums, static-context functions and macOS trace default are unchanged in
  1.6.0; `ZSTD_estimateDCtxSize()` is 95,984 bytes (1.5.7: 95,968), inside the
  128 KiB workspace. The core Worker graph selects only `std` and
  `experimental` on `zstd-sys`. Runtime 10600 is the selected cohort.
- **Session census tests.** `ParquetOptions` now types four former strings as
  `Copy` enums; `ConfigTimeZone` still clones its `String`. `SessionState` keeps
  its body behind an `Arc`, so a clone requests nothing without variable
  providers; the 55.1-derived snapshot quote over-funds it. The logical quote
  counts 26 rules.
- **Golden Run Evidence.** Only `engineVersion` changes (56.0.0).

## Verification

See the pull request for the exact commands and results of this step. Native
acceptance is not part of this record.
