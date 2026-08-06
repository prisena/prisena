# DataFusion upgrade path and page-scanner risk

Status: research, non-normative

Research date: 2026-08-06

Scope: the exact dependency requirements of `paimon-datafusion` 0.3.0, the parquet-rs 59 removal of the thrift page-header API used by `src-tauri/src/parquet_inspection.rs`, a concrete breakage inventory for the Tauri backend at the next DataFusion release, and a migration-scope estimate. Produced for [issue #46](https://github.com/prisena/prisena/issues/46) under map [#44](https://github.com/prisena/prisena/issues/44).

Only crates.io registry metadata, the Apache repositories (`apache/paimon-rust`, `apache/arrow-rs`, `apache/datafusion`) at published tags or `main`, the official DataFusion upgrade guides, and this repository's own source were used.

## Decision summary

1. **Adopting `paimon-datafusion` 0.3.0 does not require leaving DataFusion 54.1.0.** The crate requires `datafusion ^54.0.0` on the arrow/parquet 58 line — exactly what Prisena's dependency-policy pin already resolves (`datafusion 54.1.0` with `arrow`/`parquet` 58.4.0 in `src-tauri/Cargo.lock`). The map's working assumption that adoption forces a DataFusion upgrade is falsified; DataFusion 54.1.0 is also the newest published DataFusion release as of the research date.
2. **The page-scanner hazard is real but decoupled from Paimon adoption.** parquet-rs 59.0.0 (2026-06-09) removed `parquet::format`, `parquet::thrift`, and the `thrift` dependency entirely. That break reaches Prisena only with the next DataFusion release (unreleased 55.0.0; DataFusion `main` already pins arrow/parquet 59.1.0). Nothing forces that upgrade for the Paimon route today, but the pin now has a hard expiry: every future DataFusion release ≥ 55 carries the removal.
3. **A full-fidelity public replacement for the raw page-header scan does not exist in parquet 59.** The public path is `SerializedPageReader` + the Offset Index; it preserves most of the scanner's evidence for data pages but loses per-page byte offsets, header sizes, and compressed sizes whenever a file lacks an Offset Index. Keeping full fidelity requires vendoring a small thrift-compact `PageHeader` decoder into the scanner module.
4. **Migration scope: small now, medium at DataFusion 55.** Adoption-now touches only manifests (plus an MSRV bump to 1.91). The eventual DataFusion 55 migration is confined to three known files, dominated by the page-scanner rework, and contains one product decision about page-evidence fidelity.

## What paimon-datafusion 0.3.0 actually requires

From the crates.io dependency metadata for `paimon-datafusion` 0.3.0 and the `apache/paimon-rust` workspace manifest at tag `v0.3.0`:

| Requirement | paimon-datafusion 0.3.0 | Prisena today (`src-tauri/Cargo.lock`) | Compatible? |
| --- | --- | --- | --- |
| `datafusion` | `^54.0.0` (workspace pins `54.0.0`, plus `datafusion-ffi 54.0.0`) | 54.1.0 | Yes |
| `arrow` family | `^58.0` (via `paimon` and its own `arrow-select`) | 58.4.0 | Yes |
| `parquet` | `^58.0` with `async`/`zstd`/`lz4`/`snap` features (via `paimon`) | 58.4.0 | Yes |
| `paimon` | `^0.3.0` | — (new) | n/a |
| Rust toolchain | `rust-version = "1.91.0"` (workspace; `paimon` 0.3.0 publishes `rust_version 1.91.0`) | `rust-version = "1.88"` in `src-tauri/Cargo.toml` | Needs MSRV bump |

DataFusion 54.1.0 itself requires `arrow ^58.3.0`, `parquet ^58.3.0`, `object_store ^0.13.2`, `sqlparser ^0.62.0` — consistent with the lockfile. paimon-rust's own `Cargo.lock` at tag `v0.3.0` resolves `datafusion 54.0.0` with `arrow`/`parquet` 58.3.0 and `object_store 0.13.3`, corroborating the pairing. One resolved graph can therefore contain Prisena's pinned engine and `paimon-datafusion` 0.3.0 simultaneously.

The `paimon` 0.3.0 crate additionally brings `opendal-core ^0.58`, `orc-rust ^0.8.0`, `apache-avro ^0.21`, and optional `vortex ^0.75` — a substantial new dependency surface for the lockfile-review gate, but no version conflict with the pinned engine.

Sources: [paimon-datafusion 0.3.0 dependencies (crates.io API)](https://crates.io/api/v1/crates/paimon-datafusion/0.3.0/dependencies), [paimon 0.3.0 dependencies](https://crates.io/api/v1/crates/paimon/0.3.0/dependencies), [paimon 0.3.0 version metadata](https://crates.io/api/v1/crates/paimon/0.3.0), [paimon-rust workspace Cargo.toml at v0.3.0](https://github.com/apache/paimon-rust/blob/v0.3.0/Cargo.toml), [datafusion 54.1.0 dependencies](https://crates.io/api/v1/crates/datafusion/54.1.0/dependencies).

## The parquet-rs 59 removal

Timeline, from the `apache/arrow-rs` tracker:

- **Deprecation:** PR [#8615 "Deprecate `parquet::format` module"](https://github.com/apache/arrow-rs/pull/8615) (merged 2025-10-14, first shipped in parquet 57.0.0, whose [module docs](https://docs.rs/parquet/57.0.0/parquet/format/index.html) announce removal in 59.0.0), after the "thrift-remodel" campaign moved parquet's own metadata and page-header parsing off the generated thrift types (PRs [#8048](https://github.com/apache/arrow-rs/pull/8048), [#8376](https://github.com/apache/arrow-rs/pull/8376), [#8476](https://github.com/apache/arrow-rs/pull/8476)). In parquet 58.4.0 — Prisena's resolved version — `parquet::format` is present but `#[deprecated]` ([parquet/src/lib.rs at 58.4.0](https://github.com/apache/arrow-rs/blob/58.4.0/parquet/src/lib.rs), lines 189–193); the scanner's `#[allow(deprecated)]` markers acknowledge this.
- **Removal:** PR [#9962 "Remove deprecated parquet::format module and thrift dependency"](https://github.com/apache/arrow-rs/pull/9962) (merged 2026-05-13), shipped in **parquet 59.0.0 (2026-06-09)**. The removal was scheduled for 59.0 by the [release ticket #9110](https://github.com/apache/arrow-rs/issues/9110) and accelerated by [issue #9953](https://github.com/apache/arrow-rs/issues/9953): the Apache Thrift Rust crate has a memory-allocation-with-excessive-size vulnerability ([GHSA-2f9f-gq7v-9h6m](https://github.com/advisories/GHSA-2f9f-gq7v-9h6m)) fixed only in thrift 0.23.0, which is not on crates.io. parquet 59.0.0 has **no thrift dependency at all** ([59.0.0 dependency list](https://crates.io/api/v1/crates/parquet/59.0.0/dependencies)), versus required `thrift ^0.17` in [58.4.0](https://crates.io/api/v1/crates/parquet/58.4.0/dependencies).
- The `PageHeader` type still exists in parquet 59, but as `pub(crate)` inside the new hand-written parser (`parquet::file::metadata::thrift`, declared `pub(crate) mod thrift` in [file/metadata/mod.rs at 59.1.0](https://github.com/apache/arrow-rs/blob/59.1.0/parquet/src/file/metadata/mod.rs)). It is not reachable by consumers. Tellingly, PR #9962 also removed page-detail printing from arrow-rs's own `parquet-layout` binary "since that still depended on the deprecated code" — upstream itself had no public replacement to fall back on.

### The public replacement surface at parquet 59

What remains public for page-level work ([serialized_reader.rs](https://github.com/apache/arrow-rs/blob/59.1.0/parquet/src/file/serialized_reader.rs), [column/page.rs](https://github.com/apache/arrow-rs/blob/59.1.0/parquet/src/column/page.rs) at 59.1.0):

- `SerializedPageReader::new(Arc<R>, &ColumnChunkMetaData, total_rows, Option<Vec<PageLocation>>)`, implementing the `PageReader` trait: `get_next_page() -> Option<Page>`, `peek_next_page() -> Option<PageMetadata>`, `skip_next_page()`.
- `Page` (decompressed) exposes `page_type()`, `num_values()`, `encoding()`, `statistics()`, and the uncompressed buffer; the `DataPageV2` variant carries `num_nulls` and `num_rows`.
- `PageMetadata` exposes only `num_rows: Option<usize>`, `num_levels: Option<usize>`, `is_dict: bool`.
- The Offset Index (`PageLocation { offset, compressed_page_size, first_row_index }`) remains the only public source of per-page byte layout, and only for data pages of files that wrote one. `PageIndexPolicy` and `ArrowReaderOptions::with_column_index_policy` / `with_offset_index_policy` survive unchanged in 59.1.0.

### Scanner rework paths and feasibility

The scanner (`scan_column_chunk_pages`, `src-tauri/src/parquet_inspection.rs:628`) currently walks the chunk byte range decoding each raw header. Its per-page evidence versus the two viable reworks:

| Evidence today | A. `SerializedPageReader` + Offset Index | B. Vendored thrift-compact `PageHeader` decoder |
| --- | --- | --- |
| Page kind, encoding, `num_values` | Kept (`Page` accessors) | Kept |
| V2 `num_rows` / `num_nulls` | Kept (`DataPageV2` variant) | Kept |
| Row ranges (`first_row_index`, `row_count`) | Kept where the Offset Index exists; V2-header/flat-count fallbacks shrink to what `PageMetadata` exposes | Kept, unchanged logic |
| Byte offset, `header_bytes`, `compressed_bytes`, `uncompressed_bytes` per page | Offset + compressed size only from the Offset Index (data pages, index-bearing files); header size lost; nothing for index-less files | Kept |
| Corrupt-layout detection (byte-walk bounds checks) | Lost — the reader trusts metadata | Kept |
| Forced page decompression | Yes (`get_next_page` decompresses; heavier than today's header-only scan) | No |

Path B is feasible and small: the scanner already owns the byte-walking, bounds-checking, and counting logic; what it needs from thrift is one struct's compact-protocol decode (`PageHeader` with its three sub-headers), replacing `thrift::protocol::TCompactInputProtocol` + `TSerializable`. That drops the vulnerable `thrift 0.17` crate while keeping every field the UI shows today. Cost: Prisena maintains the decoder against a stable, versioned wire format ([Parquet thrift definition](https://github.com/apache/parquet-format/blob/master/src/main/thrift/parquet.thrift)). Path A is less code but is an evidence regression for index-less files and converts the scanner from bounded header reads into full page decompression. Which fidelity loss is acceptable is a product decision for the map, not a research conclusion.

Security note: Prisena's lockfile ships `thrift 0.17.0` today, inside the advisory's affected range (fixed only in 0.23.0, unpublished on crates.io). Exposure is limited — the scanner wraps the reader in a 64 KiB `take()` before decoding (`parquet_inspection.rs:890`) — but both rework paths remove the dependency, and that removal is worth doing before parquet 59 forces it.

## Concrete breakage inventory at the next DataFusion release

DataFusion `main` (unreleased 55.0.0) pins `arrow`/`parquet` 59.1.0 and MSRV 1.94.0 ([workspace Cargo.toml](https://github.com/apache/datafusion/blob/main/Cargo.toml)); the arrow-59 bump was verified downstream in [apache/datafusion#22744](https://github.com/apache/datafusion/pull/22744). Compiling Prisena against it breaks:

| Site | Break |
| --- | --- |
| `src-tauri/src/parquet_inspection.rs:17-19` | `use datafusion::parquet::format::{PageHeader, PageType}` and `use datafusion::parquet::thrift::TSerializable` — both modules removed in parquet 59 (unresolved imports) |
| `src-tauri/src/parquet_inspection.rs:22`, `src-tauri/Cargo.toml:24` | `use thrift::protocol::TCompactInputProtocol` and the direct `thrift = "0.17"` dependency — orphaned once `format` is gone; independently subject to GHSA-2f9f-gq7v-9h6m |
| `src-tauri/src/parquet_inspection.rs:886-908` (`read_page_header`), `:923-932` (`page_kind`), `:934-978` (`page_header_values`), `:693-723` (header-field consumers in `scan_column_chunk_pages`) | Every use of the removed `PageHeader`/`PageType` types — the whole private scanner core |
| `src-tauri/src/execution_run.rs:987-1011` (`metric_value`) | Exhaustive `match` on `MetricValue` with no wildcard arm; DataFusion `main` adds a `MetricValue::PeakMemoryUsage { .. }` variant absent from 54.1.0 ([physical-expr-common/src/metrics/value.rs on main](https://github.com/apache/datafusion/blob/main/datafusion/physical-expr-common/src/metrics/value.rs) vs [54.1.0](https://github.com/apache/datafusion/blob/54.1.0/datafusion/physical-expr-common/src/metrics/value.rs)) — non-exhaustive-match compile error |
| `src-tauri/Cargo.toml:7` | `rust-version = "1.88"` versus DataFusion 55's documented MSRV 1.94.0 (["MSRV updated to 1.94.0", upgrade guide 55.0.0](https://github.com/apache/datafusion/blob/main/docs/source/library-user-guide/upgrading/55.0.0.md)); `paimon` 0.3.0 alone already requires 1.91.0 |

Verified survivors — no change required at parquet 59.1.0 / DataFusion `main`:

- `SessionContext::register_parquet` (`lib.rs:470`), `SQLOptions::new().with_allow_ddl/dml/statements` + `sql_with_options` (`lib.rs:476-482`), `ParquetReadOptions::default()` — present unchanged on DataFusion `main`.
- `DataFrame::create_physical_plan`, `execute_stream`, `DisplayableExecutionPlan::with_full_metrics` / `set_show_schema` (`execution_run.rs:364`, `:420`, `:534-546`).
- `ParquetRecordBatchReaderBuilder::try_new` / `try_new_with_options` / `with_projection` / `with_offset` / `with_limit` / `with_batch_size` / `with_row_groups` (`lib.rs:539`, `:588`, `parquet_inspection.rs:287-295`), `ArrowReaderOptions` page-index policies and `PageIndexPolicy` (`lib.rs:585-587`), `ProjectionMask::leaves`.
- `Statistics` / `ValueStatistics` / `null_count_opt` / `min_opt` / `max_opt` (`lib.rs:869`, `:896-919`), `logical_type_ref` (`lib.rs:748`, `:850`).
- The `logical_kind` exhaustive `LogicalPlan` match (`execution_run.rs:1047-1074`): the variant set on DataFusion `main` is identical to 54.1.0 today, so it compiles — but it is the same fragility class as `metric_value` and deserves a wildcard arm during the migration.
- The hand-rolled footer-size read (`lib.rs:950-961`) touches no parquet API at all.

The remaining upgrade-guide entries for 55.0.0 (`fill_null` borrowing, `FileScanConfig`, spill traits, `GroupsAccumulator`, boxed `DdlStatement`, session/catalog trait moves, etc.) touch none of the APIs Prisena uses.

## Migration-scope estimate

- **Adopting `paimon-datafusion` 0.3.0 against the existing pin: small.** Manifest additions, MSRV 1.88 → 1.91, and the ordinary lockfile-review gate for the new `paimon`/`opendal`/`orc-rust`/`avro` surface. No engine-API change. The dependency-policy note in AGENTS.md stays truthful as written.
- **The eventual DataFusion ≥ 55 upgrade: medium.** Three known files; the work is dominated by the page-scanner rework (one module, `parquet_inspection.rs`, with an existing native test seam), plus a one-arm `metric_value` fix, a wildcard hardening of `logical_kind`, and toolchain/MSRV bumps. It is not large — no architectural seam moves — but it is not mechanical either, because the scanner rework contains a product decision (evidence fidelity: Offset-Index reconstruction versus a vendored header decoder) and a full native-smoke re-verification of Page evidence.
- **Risk posture for the map:** the Paimon route can proceed on 54.1.0, but any future ticket that assumes "just bump DataFusion" inherits the scanner rework. Recording the parquet-59 expiry against the 54.1.0 pin keeps that from surprising a later effort.

## Sources

- crates.io registry metadata: [paimon-datafusion 0.3.0](https://crates.io/api/v1/crates/paimon-datafusion/0.3.0/dependencies), [paimon 0.3.0](https://crates.io/api/v1/crates/paimon/0.3.0/dependencies), [datafusion 54.1.0](https://crates.io/api/v1/crates/datafusion/54.1.0/dependencies), [datafusion versions](https://crates.io/api/v1/crates/datafusion), [parquet versions](https://crates.io/api/v1/crates/parquet), [parquet 58.4.0 deps](https://crates.io/api/v1/crates/parquet/58.4.0/dependencies), [parquet 59.0.0 deps](https://crates.io/api/v1/crates/parquet/59.0.0/dependencies)
- apache/paimon-rust: [workspace Cargo.toml at v0.3.0](https://github.com/apache/paimon-rust/blob/v0.3.0/Cargo.toml)
- apache/arrow-rs: [PR #8615 (deprecation)](https://github.com/apache/arrow-rs/pull/8615), [PR #9962 (removal)](https://github.com/apache/arrow-rs/pull/9962), [issue #9953 (thrift advisory)](https://github.com/apache/arrow-rs/issues/9953), [GHSA-2f9f-gq7v-9h6m](https://github.com/advisories/GHSA-2f9f-gq7v-9h6m), [release ticket #9110](https://github.com/apache/arrow-rs/issues/9110), [parquet/src/lib.rs at 58.4.0](https://github.com/apache/arrow-rs/blob/58.4.0/parquet/src/lib.rs) and [59.1.0](https://github.com/apache/arrow-rs/blob/59.1.0/parquet/src/lib.rs), [file/metadata/mod.rs at 59.1.0](https://github.com/apache/arrow-rs/blob/59.1.0/parquet/src/file/metadata/mod.rs), [serialized_reader.rs at 59.1.0](https://github.com/apache/arrow-rs/blob/59.1.0/parquet/src/file/serialized_reader.rs), [column/page.rs at 59.1.0](https://github.com/apache/arrow-rs/blob/59.1.0/parquet/src/column/page.rs), [arrow_reader/mod.rs at 59.1.0](https://github.com/apache/arrow-rs/blob/59.1.0/parquet/src/arrow/arrow_reader/mod.rs)
- apache/datafusion: [main workspace Cargo.toml](https://github.com/apache/datafusion/blob/main/Cargo.toml), [upgrade guide 55.0.0](https://github.com/apache/datafusion/blob/main/docs/source/library-user-guide/upgrading/55.0.0.md), [PR #22744 (arrow/parquet 59 bump)](https://github.com/apache/datafusion/pull/22744), [MetricValue on main](https://github.com/apache/datafusion/blob/main/datafusion/physical-expr-common/src/metrics/value.rs) vs [54.1.0](https://github.com/apache/datafusion/blob/54.1.0/datafusion/physical-expr-common/src/metrics/value.rs), [LogicalPlan on main](https://github.com/apache/datafusion/blob/main/datafusion/expr/src/logical_plan/plan.rs) vs [54.1.0](https://github.com/apache/datafusion/blob/54.1.0/datafusion/expr/src/logical_plan/plan.rs)
- apache/parquet-format: [parquet.thrift wire definition](https://github.com/apache/parquet-format/blob/master/src/main/thrift/parquet.thrift)
- This repository at `6d5aefa`: `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/src/parquet_inspection.rs`, `src-tauri/src/lib.rs`, `src-tauri/src/execution_run.rs`, `AGENTS.md`
