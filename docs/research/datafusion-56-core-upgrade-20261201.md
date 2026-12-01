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

## Step 2: Iceberg

Both inventories are re-based on official revisions that build on the new
cohort. The recorded archive identities were first reproduced exactly with
`git archive --format=tar`.

| Workspace | Revision | Archive SHA-256 | Files / bytes |
| --- | --- | --- | --- |
| iceberg-rust | `90e454aa51863afd0ad70dd92cf0a2aed1995e07` | `21a68ef9…0dd169` | 475 / 8,606,866 |
| datafusion-iceberg | `ef8b51f958f66cd62ca939cb9fe4328e6abdbfac` | `bdb0c944…799494` | 115 / 848,896 |

**Core patch.** 27 hunks in eight files conflicted; each was ported onto the
restructured code with its check intact:
- Upstream now builds the Moka cache lazily and never for capacity 0, so the
  patch's own optional cache is dropped; `enabled()` stays "capacity ≠ 0".
- Partition promotion, the dead-entry skip and the no-live-files manifest skip
  apply to the checked route through the shared entry and manifest selection.
- Reader settings moved into `ArrowReaderOptions`. The checked dispatch sits
  after upstream's zero-record skip and before any open; checked reads stay
  serial.
- Delete loading follows upstream's guarded positional loads and
  `evolve_equality_delete_stream`.

New upstream code needed new checks. A delete task with an unknown size is
refused on the checked route, so it never stats the file. Equality evolution
uses upstream's nested evolution, still paying the Layout first. The checked
row filter applies `residual_for_missing_fields` and the task schema. The
retained-storage audit counts the CRS `String` of the new Geometry and
Geography types, which adds `spec/geospatial.rs` to the patch. Two Layout
reflections expose the disabled cache cell and the row filter's captured
transformer. The patch covers 38 files (33 changed, five added) in 6,082
lines (was 5,904).

**Provider patch.** Upstream replaced its data source with lazy and eager
`FileScanTaskProvider`s, so both conflicted files (23 hunks) were rebuilt on
the new code. The checked metadata route plans through the lazy provider,
which shares one scan builder with `build()`; the opt-in routes always stay
lazy and build no task context. `scan_now` takes the session and a slice. A
scan-stream source refuses a task provider. The `_now` constructors are gone
because upstream's constructors are synchronous. The patch covers six files
(four changed, two added) in 729 lines (was 741).

**Native plugin.** It uses the synchronous constructors, opens through the
lazy provider (any other provider gets the origin refusal), and refuses at
planning the three profiles its planner already refused at open: a default
name mapping, `_`-prefixed projected names and non-empty FileIO properties.
Arrow 60 metadata refusals test `is_empty()`: an empty `Metadata` is `None`
and never allocates. Quotes re-derived from the new sources, checked against
test-allocator measurements on the five-field bootstrap table:

| Quote | Change | Quote / measured (bytes) |
| --- | --- | --- |
| Official scan at planning | adds the lazy provider and TableScan, select copies, the eager not-found `String`, planning context, reader and delete-filter state and a second metrics set; drops the projection clone | 3,173 / 2,365 (no projection) |
| Metrics set | DataFusion 56's metric registry | 48 → 104 per set |
| Native planner | the snapshot-not-found message the scan builder formats before its lookup (2 × 27 bytes) | 562 / 494 |
| Table controls | the disabled cache's `Arc<OnceLock<Cache>>` | 307 → 419 |
| Schema conversion | Arrow 60's ordered metadata copy, 880 bytes per field ID | 3,638 → 8,038 / 5,928 |
| Projection mask | a per-leaf column map replaces two hash maps | `Field::hash` allocates nothing |
| Equality evolution | prune, ID set, pruned schema, nesting set, per-batch null push-down | 2,610 / 2,540 |
| Row filter | column and ID vectors, two schema builds, the captured transformer, per-batch Int32→Int64 key promotion and literal casts | derived from source; first- and per-batch terms not separately measured |

The old schema-conversion quote (3,638) undercounts Arrow 60's copy. The row
filter now promotes physical Int32 keys and casts the bound literal on every
batch, because upstream converts filter columns to the task schema; binding
the filter to the physical view instead would avoid that work but changes
semantics, so the cost is quoted.

**Cohort proof.** The P1 probe (`spikes/iceberg-plugin-reintroduction`) is
re-run at the new revisions: seven tests, Clippy and rustfmt pass, and its
442-record lock shares every version, checksum and edge with the harness's
444-record lock. The official core now depends on the published `arrow-avro`
60.2.0, so `verify-cohort.py` requires that record to be the exact published
crate before the harness's checked reader replaces it. The checkers count 47
engine packages (new: `arrow-cmp`). DataFusion 56 no longer enables
`serde_json/preserve_order` in the harness graph.

**Lock (Iceberg).** The new packages are `parquet-geospatial` 60.2.0, `geo-types`,
`geo-traits`, `wkb` and `approx`; `url` moves to 2.5.9, `form_urlencoded` to
1.2.3 and `reqwest` 0.13 to 0.13.5. The core requires `url` 2.5.9, so the Delta
plugin's exact `url` pin moves from 2.5.8 to 2.5.9.

## Step 3: Delta paused

No published `deltalake-core` supports DataFusion 56 (1.1.5 requires 55;
2.0.0 on its main branch is unreleased). The owner chose to pause Delta until
that release rather than pin an unreleased revision. Every script finds
plugins by scanning `plugins/formats`, so the plugin moves as a whole to
`plugins/paused/delta`, with its two build configurations. Generated
registration, the Worker's plugin features and host tests, the frontend
manifests, the format catalog and the failure-code inventory regenerate
without it (347 codes; the default product's 212 are unchanged). The root
manifest drops the `deltalake-core` dependency and patch and excludes
`plugins/paused`. Worker tests that name `feature = "plugin-delta"` stay in
place: the Worker declares that value for `check-cfg` only, so they compile
out without an unexpected-cfg warning.

The lock loses 99 packages and gains none: Delta, DataFusion 55.1,
Arrow-Parquet 59.3, `object_store` 0.13 and `sqlparser` 0.62 are gone, and
one cohort remains. The leaf `prisena-delta` builds on the new cohort and
stays a workspace member. Maintained guides link to the parked paths; dated
research records and decision bodies keep their original paths. The plugin
README lists the restoration steps.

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
