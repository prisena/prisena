# DataFusion 54.1.0 configuration catalog for bounded exposure

Status: research, non-normative

Research date: 2026-08-23

Scope: the user-relevant configuration surface of the pinned DataFusion 54.1.0 — the `SessionConfig`/`ConfigOptions` namespaces (`catalog`, `sql_parser`, `execution`, `execution.parquet`, `optimizer`, `explain`, `format`), `RuntimeEnv` construction (memory pool, disk manager/spill, cache manager, object stores), the per-registration `ParquetReadOptions`, and the `SQLOptions` statement guard — assessed for a read-only, single-query, evidence-bounded inspection workbench. Produced for [issue #190](https://github.com/prisena/prisena/issues/190) under map [#25](https://github.com/prisena/prisena/issues/25). The finding feeds a later human decision on which options become user settings versus fixed policy; the candidate lists at the end are inputs to that decision, not the decision.

Primary sources: the pinned 54.1.0 sources in the local cargo registry checkout (cited below as `<crate>-54.1.0/<path>:<line>`, e.g. `datafusion-common-54.1.0/src/config.rs`; the same files are published at the `apache/datafusion` tag `54.1.0`), the pinned `paimon-rust` checkout at `403a2b2`, and this repository at `9a969f6`.

## Decision summary

1. **Prisena runs every query on an entirely default engine.** Each run constructs a fresh `SessionContext::new()` (`crates/prisena-core/src/lib.rs:1987`), which is `SessionConfig::new()` plus `RuntimeEnv::default()` (`datafusion-54.1.0/src/execution/context/mod.rs:311-312,341`). No `SessionConfig`, `ConfigOptions`, or `RuntimeEnvBuilder` call exists anywhere in the workspace, and `DATAFUSION_*` environment variables have no effect because only the never-called `ConfigOptions::from_env` reads them (`datafusion-common-54.1.0/src/config.rs:1600-1632`; `datafusion-execution-54.1.0/src/config.rs:104-125`).
2. **The existing `SQLOptions` guard is also a configuration freeze, not just a write guard.** `with_allow_statements(false)` (`crates/prisena-core/src/lib.rs:2197-2200`) rejects every `LogicalPlan::Statement` — `SET`, `RESET`, transactions, `PREPARE`/`EXECUTE`/`DEALLOCATE` — at plan verification inside `sql_with_options`, before anything executes (`datafusion-54.1.0/src/execution/context/mod.rs:643-649,2329-2348`; `datafusion-expr-54.1.0/src/logical_plan/statement.rs:35-52`). That includes 54.1.0's `SET datafusion.runtime.*` path, which would otherwise rebuild the memory pool, disk manager, and caches mid-session (`context/mod.rs:1116-1220`). Every exposure decision is therefore a Prisena-owned settings decision; no SQL route exists or can appear without relaxing ADR-0027's guard.
3. **The riskiest defaults are the runtime ones, and they are invisible.** The default memory pool is `UnboundedMemoryPool` (`datafusion-execution-54.1.0/src/runtime_env.rs:472-473`), so a heavy sort/join/aggregate grows process memory without limit; the spill machinery (OS temp dir, 100 GiB cap — `disk_manager.rs:33,45-52`) exists but in practice never activates, because operators spill only when a pool reservation fails and the unbounded pool never fails one. Bounding memory (`RuntimeEnvBuilder::with_memory_limit`, `runtime_env.rs:416-422`) is the single most consequential knob the workbench could adopt: it converts silent memory growth into either disk spill (visible as `spill_count`/`spilled_bytes` operator metrics in the executed-plan evidence) or a clean `ResourcesExhausted` error naming the top consumers (`memory_pool/pool.rs:305,462`).
4. **The guard makes most of the catalog dead configuration.** With DDL/DML/COPY blocked, every `(writing)` option — the parquet writer half of `ParquetOptions` (`config.rs:861-976`), output-file tuning in `ExecutionOptions`, CSV/JSON options, encryption write paths — is unreachable. The live surface is roughly sixty read/plan/execute options, of which about a dozen plausibly matter to this workbench.
5. **Session parquet reader options only reach the local-file path.** `register_parquet` + `ParquetReadOptions::default()` defers `pruning`/`skip_metadata` to session config (`datafusion-54.1.0/src/datasource/file_format/options.rs:251-290`), so `datafusion.execution.parquet.*` governs local Parquet Sessions. The guarded remote provider builds its own `ParquetSource` and reader factory and ignores session parquet options (`crates/prisena-core/src/remote_parquet_query.rs:93-104`); the Paimon provider does its own reads and consults only `target_partitions` (`paimon-rust@403a2b2 crates/integrations/datafusion/src/table/mod.rs:452,466`).
6. **Prisena's four-artifact evidence pipeline makes the impactful options observable.** Partitioning, join strategy, pushdown, and coalescing options change the physical plan text and projection directly; parquet pruning options surface as executed-run metrics (`row_groups_pruned_statistics`, `page_index_rows_pruned`, `bytes_scanned`, `pushdown_rows_pruned/matched` — `datafusion-datasource-parquet-54.1.0/src/metrics.rs:47-74`); parser/type options surface in the schema lines of the logical artifacts. Options with **no** evidence trace (caches, planning concurrency, recursion limit) are poor candidates for user exposure in an evidence-first tool.

## Baseline: what Prisena constructs per run

- One `SessionContext::new()` per Run, behind a single-run gate (`crates/prisena-core/src/lib.rs:1976-1977,1987`). Config and runtime state are therefore *run-scoped*: nothing persists between runs, including all DataFusion caches.
- Exactly one table, always named `data` (`lib.rs:19`), registered via `register_parquet` with `ParquetReadOptions::default()` for local Parquet (`lib.rs:2031`), a guarded custom provider for remote Parquet (`lib.rs:2072`), or `PaimonTableProvider` for Paimon (`lib.rs:2185`).
- The three-way `SQLOptions` deny (`lib.rs:2197-2202`), per ADR-0027, is the only statement policy; `EXPLAIN` and `EXPLAIN ANALYZE` are *not* statements and pass it.
- Execution fully drains the stream regardless of preview size and bounds only the *payload*: 500 preview rows, 64 batch summaries, 4,096 chars per cell, four plan artifacts of ≤ 1 MiB raw text and ≤ 2,048 nodes each (`crates/prisena-query/src/lib.rs:29-49,414,423-449`). The engine version is embedded in the evidence (`lib.rs:489`).
- Plan evidence captures unoptimized logical, optimized logical, planned physical, and executed physical (with full metrics and schema) from the same plan `Arc` (`crates/prisena-query/src/lib.rs:349-501,503-546`).

## The `ConfigOptions` surface

`SessionConfig` is a copy-on-write `Arc<ConfigOptions>` plus opaque extensions (`datafusion-execution-54.1.0/src/config.rs:92-102`); every option is reachable as a dotted key under `datafusion.` and via typed `with_*` builders. The built-in namespaces are `catalog`, `execution` (containing `execution.parquet`), `optimizer`, `sql_parser`, `explain`, and `format` (`datafusion-common-54.1.0/src/config.rs:1445-1460`). Line references in the tables are into `datafusion-common-54.1.0/src/config.rs` unless noted. "Evidence" states whether changing the option leaves a trace in Prisena's executed-plan evidence.

### `datafusion.catalog` (`config.rs:227-260`)

| Option (line) | 54.1.0 default | Controls | Exposure risk | Evidence |
| --- | --- | --- | --- | --- |
| `create_default_catalog_and_schema` (:229) | `true` | Auto-creates the `datafusion`/`public` catalog+schema the fixed `data` registration lands in | Breaks registration outright if disabled | None (registration fails before a plan exists) |
| `default_catalog` / `default_schema` (:232, :235) | `"datafusion"` / `"public"` | Name-resolution prefix for the bare `data` reference | Renames the namespace the fixed table lives in; no user value | Table qualifier in logical plan text |
| `information_schema` (:239) | `false` | Enables `information_schema` virtual tables and therefore `SHOW TABLES` / `SHOW COLUMNS` / `SHOW [VARIABLE]` / `SHOW CREATE TABLE`, which otherwise fail at planning (`datafusion-sql-54.1.0/src/statement.rs:1634,2063,2528,2642`) | Read-only; adds virtual tables next to the single `data` table (namespace noise). `information_schema.df_settings` reveals the full engine config including runtime entries (`datafusion-catalog-54.1.0/src/information_schema.rs:229`) | Scan of a virtual table appears in the plan like any other |
| `location`, `format`, `has_header`, `newlines_in_values` (:242-259) | `None`/`None`/`true`/`false` | Directory-scanned default schema and `CREATE EXTERNAL TABLE` defaults | `location` would point the default schema at a scanned directory — contradicts the single-table sandbox; the rest are DDL-only and dead under the guard | n/a |

### `datafusion.sql_parser` (`config.rs:269-323`)

| Option (line) | 54.1.0 default | Controls | Exposure risk | Evidence |
| --- | --- | --- | --- | --- |
| `dialect` (:283) | `generic` | Which sqlparser dialect parses the SQL (13 values incl. postgresql, mysql, duckdb…) | Same text parses differently or stops parsing; per-session drift makes saved SQL non-portable | Indirect: parsed plan shape/types change |
| `parse_float_as_decimal` (:271) | `false` | Float literals become `Decimal128` | Changes result types and arithmetic semantics | Schema lines of logical artifacts show the literal types |
| `enable_ident_normalization` (:274) | `true` | Unquoted idents lowercase, so `FROM DATA` resolves to `data` | Disabling breaks unquoted references to the fixed table name — high confusion, no benefit | Resolution error, not evidence |
| `support_varchar_with_length` (:290) | `true` | Accepts and ignores `VARCHAR(n)` lengths | Disabling turns valid casts into errors | None |
| `map_string_types_to_utf8view` (:295) | `true` | SQL string types plan as `Utf8View` vs `Utf8` | Result column types change between sessions with different values | `ResultColumn.data_type` and schema lines |
| `collect_spans` (:300) | `false` | Records source-SQL spans on logical nodes | Harmless; slight plan-metadata growth | None in current projections |
| `recursion_limit` (:303) | `50` | Parser recursion depth for nested SQL | Raising risks stack exhaustion on hostile input; lowering only rejects | None (parse error or not) |
| `default_null_ordering` (:313) | `nulls_max` | Default NULL placement in ORDER BY | Result ordering changes for identical SQL | Sort expressions in plan text show `NULLS FIRST/LAST` |
| `enable_subquery_sort_elimination` (:322) | `true` | Drops result-irrelevant ORDER BY in subqueries/CTEs during planning | Rarely observable in results by construction; disabling costs performance | Optimized-logical artifact diff shows the dropped Sort |

(`enable_options_value_normalization` (:279) is deprecated and ignored.)

### `datafusion.execution` (`config.rs:475-722`)

Options that matter to a read-only single query:

| Option (line) | 54.1.0 default | Controls | Exposure risk | Evidence |
| --- | --- | --- | --- | --- |
| `target_partitions` (:515) | number of CPU cores | Partition count for scans/repartitions — the intra-query CPU parallelism bound | Main CPU knob; low risk within 1..cores; `0` remaps to core count | Direct: partition counts in `RepartitionExec`/`DataSourceExec` display, per-partition metrics, `ArrowBatchSummary.partition` |
| `batch_size` (:479) | `8192` | Rows per `RecordBatch` | Memory granularity; very small values inflate overhead and batch-summary truncation (64-summary cap) | Direct: batch summaries' `rows`, `total_batches` |
| `coalesce_batches` (:504) | `true` | Inserts `CoalesceBatchesExec` after selective operators | Disabling costs performance only | Direct: operator present/absent in physical plan |
| `collect_statistics` (:509) | `true` | Statistics collection when a `ListingTable` is created (local Parquet registration) | Disabling degrades plan quality (join sizing) | Indirect: plan-shape changes only |
| `time_zone` (:520) | `None` | Time zone used by e.g. `now()` | Changes function results — correctness-adjacent | Result values only |
| `enable_recursive_ctes` (:632) | `true` | Whether `WITH RECURSIVE` plans | A non-terminating recursive CTE runs forever and, behind the single-run gate, wedges the workbench's only run slot | Recursive nodes visible in plan |
| `meta_fetch_concurrency` (:600) | `32` | Parallelism for schema/stats inference during registration | Irrelevant for one local file; dead for remote/Paimon (no listing) | None |
| `planning_concurrency` (:530) | number of CPU cores | Parallel planning fan-out (UNION children) | Marginal | None |
| `spill_compression` (:551) | `uncompressed` | Codec for spill files (zstd/lz4_frame) | Only meaningful once spilling can happen | Metrics only (`spilled_bytes` shrinks) |
| `sort_spill_reservation_bytes` (:562) | 10 MiB | Memory reserved per spillable sort for its merge phase | Only meaningful with a bounded pool + disk manager (`config.rs:560-561`) | Metrics only |
| `sort_in_place_threshold_bytes` (:567) | 1 MiB | In-place vs merge sorting below a size | Perf-tuning noise | None |
| `max_spill_file_size_bytes` (:597) | 128 MB | Spill-file rotation size | Disk-usage shape under spill | None |
| `enforce_batch_size_in_joins` (:676) | `false` | Batch-size enforcement in joins | Perf/memory micro-tuning | Indirect |
| `hash_join_buffering_capacity` (:721) | `0` (disabled) | Probe-side buffering during build | Perf-tuning; interacts poorly with dynamic filters | None |
| `enable_file_stream_work_stealing` (:653) | `true` | Idle scan partitions steal files/morsels at run time | Single-process default is correct; disabling only degrades | Metrics: per-partition row skew |
| `skip_physical_aggregate_schema_check` (:541) | `false` | Skips an aggregate schema verification | Pure hazard: masks planner bugs | None |
| `enable_ansi_mode` (:706) | `false` | ANSI error semantics for Spark-compat functions | Changes error-vs-NULL behavior | Result/error values only |

Dead under the read-only guard: `minimum_parallel_output_files` (:606), `soft_max_rows_per_output_file` (:612), `max_buffered_batches_per_output_file` (:618), `objectstore_writer_buffer_size` (:683), `keep_partition_by_columns` (:640), `split_file_groups_by_statistics` (:637 — write-path experimental). `listing_table_ignore_subdirectory` (:624) and `listing_table_factory_infer_partitions` (:629) apply to listing registrations; Prisena registers exactly one file path locally, so they are inert today.

### `datafusion.execution.parquet` — reader half (`config.rs:778-859`)

These reach only the local `register_parquet` path (see provider matrix below). All are read-side; the writer half (`config.rs:861-976`, from `compression` to `content_defined_chunking`) plus `ParquetEncryptionOptions` (`config.rs:979-998`) is unreachable under the guard and the parquet-encryption feature gate.

| Option (line) | 54.1.0 default | Controls | Exposure risk | Evidence |
| --- | --- | --- | --- | --- |
| `pruning` (:789) | `true` | Row-group pruning from min/max stats | Disabling only slows scans — but is a useful A/B diagnostic | Metrics: `row_groups_pruned_statistics` |
| `enable_page_index` (:784) | `true` | Page-Index reads to prune pages | Same as above at page granularity | Metrics: `page_index_rows_pruned` |
| `bloom_filter_on_read` (:851) | `true` | Bloom-filter pruning | Same | Metrics: `row_groups_pruned_bloom_filter` |
| `pushdown_filters` (:807) | `false` | Late materialization: filters evaluated during decode | Perf upside, occasional regressions; classic diagnostic toggle | Direct: predicate on the scan display; metrics `pushdown_rows_pruned/matched` |
| `reorder_filters` (:812) | `false` | Heuristic reorder of pushed-down filters | Only with `pushdown_filters` | Indirect |
| `force_filter_selections` (:818) | `false` | Forces `RowSelection` representation | Internal tuning | None |
| `metadata_size_hint` (:803) | `Some(512 KiB)` | Optimistic footer prefetch size | I/O micro-tuning; matters for remote reads Prisena doesn't route here | None |
| `skip_metadata` (:794) | `true` | Ignores embedded schema metadata | Schema-conflict workaround; single-file sessions rarely need it | Schema lines |
| `schema_force_view_types` (:822) | `true` | Reads `Utf8`/`Binary` as view types | Result types change between settings | `ResultColumn.data_type`, schema lines |
| `binary_as_string` (:830) | `false` | Legacy-writer BLOB→string coercion | Correctness aid for specific files; type drift otherwise | Schema lines |
| `coerce_int96` / `coerce_int96_tz` (:838, :848) | `None`/`None` | INT96 timestamp resolution/timezone (Spark files) | Correctness aid for specific files | Schema lines and values |
| `max_predicate_cache_size` (:859) | `None` | Predicate-evaluation cache bytes under pushdown | Memory-vs-IO trade | Metrics only |

### `datafusion.optimizer` (`config.rs:1023-1316`)

Grouped; every default verified at the cited line.

| Family | Options (line, default) | Exposure risk | Evidence |
| --- | --- | --- | --- |
| Repartitioning | `enable_round_robin_repartition` (:1031, true), `repartition_aggregations` (:1100, true), `repartition_joins` (:1107, true), `repartition_windows` (:1149, true), `repartition_sorts` (:1167, true), `repartition_file_scans` (:1132, true), `repartition_file_min_size` (:1103, 10 MiB), `preserve_file_partitions` (:1145, 0), `subset_repartition_threshold` (:1195, 4), `prefer_existing_sort` (:1203, false) | Perf shape only; useful for "why is my plan parallel/serial" experiments | Direct: `RepartitionExec`/`SortPreservingMergeExec` structure |
| Join strategy | `prefer_hash_join` (:1231, true), `join_reordering` (:1221, true), `top_down_join_key_reordering` (:1215, true), `hash_join_single_partition_threshold` (:1240, 1 MiB) / `_rows` (:1244, 131072), `enable_piecewise_merge_join` (:1236, false), `filter_null_join_keys` (:1096, false), `allow_symmetric_joins_without_pruning` (:1116, true) | Memory/perf trades (`HashJoin` is memory-hungry); join-order changes confuse plan comparison across sessions | Direct: join operator kind and input order |
| Dynamic filters | `enable_dynamic_filter_pushdown` (:1090, true; master switch that overwrites the three below when set), `enable_topk_dynamic_filter_pushdown` (:1057, true), `enable_join_dynamic_filter_pushdown` (:1077, true), `enable_aggregate_dynamic_filter_pushdown` (:1081, true), `hash_join_inlist_pushdown_max_size` (:1260, 128 KiB), `hash_join_inlist_pushdown_max_distinct_values` (:1274, 150) | Perf only; the master/child overwrite quirk (`config.rs:1543-1563`) is a UX trap if exposed raw | Direct: dynamic-filter predicates on scans + pruning metrics |
| TopK / limits | `enable_topk_aggregation` (:1035, true), `enable_distinct_aggregation_soft_limit` (:1027, true), `enable_window_limits` (:1039, true), `enable_window_topn` (:1048, false), `enable_topk_repartition` (:1053, true), `enable_sort_pushdown` (:1302, true), `enable_leaf_expression_pushdown` (:1308, true) | Perf only | Direct: operator variants in plan |
| Statistics & estimates | `default_filter_selectivity` (:1279, 20), `use_row_number_estimates_to_optimize_partitioning` (:670 in execution, false), `use_statistics_registry` (:1227, false) | Plan-shape drift between sessions | Indirect |
| Hazards | `skip_failed_rules` (:1208, false — failing rule silently skipped when true), `max_passes` (:1211, 3), `enable_physical_uncorrelated_scalar_subquery` (:1073, true — disabling restores a known-incorrect rewrite per its own doc), `expand_views_at_output` (:1287, false), `prefer_existing_union` (:1282, false), `enable_unions_to_filter` (:1315, false) | `skip_failed_rules=true` and `enable_physical_uncorrelated_scalar_subquery=false` are correctness hazards; keep fixed | Mostly indirect |

### `datafusion.explain` (`config.rs:1325-1360`)

`logical_plan_only` (:1327, false), `physical_plan_only` (:1330, false), `show_statistics` (:1334, false), `show_sizes` (:1337, true), `show_schema` (:1340, false), `format` (:1344, `indent`), `tree_maximum_render_width` (:1348, 240), `analyze_level` (:1353, `dev`), `analyze_categories` (:1359, `all`).

These do **not** affect Prisena's own plan evidence, which is produced by direct calls — `display_indent_schema` for logical, `displayable(...).set_show_schema(true).indent(true)` and `DisplayableExecutionPlan::with_full_metrics` for physical (`crates/prisena-query/src/lib.rs:510-513,534-546`). They affect only user-typed `EXPLAIN` / `EXPLAIN ANALYZE`, which pass the statement guard (neither is a `LogicalPlan::Statement`) and return plan text *as query rows* — a second, differently-formatted plan channel next to the evidence pipeline. Exposing these options would tune that duplicate channel only; the confusion risk argues for leaving both the options and the duplicate channel alone (or eventually intercepting `EXPLAIN`, which is a product question, not a config one).

### `datafusion.format` (`config.rs:1379-1399`)

Controls arrow value rendering for engine-side display paths. Prisena's preview formats cells itself via `arrow::util::display::array_value_to_string` with arrow defaults (`crates/prisena-query/src/lib.rs:14,441-444`), so this namespace has no effect on anything Prisena shows. Fixed policy by irrelevance.

## `RuntimeEnv` construction (`datafusion-execution-54.1.0`)

`RuntimeEnv` = memory pool + disk manager + cache manager + object-store registry (`runtime_env.rs:74-86`). Prisena takes `RuntimeEnv::default()` implicitly. 54.1.0 also names seven `datafusion.runtime.*` keys (`memory_limit`, `max_temp_directory_size`, `temp_directory`, `metadata_cache_limit`, `list_files_cache_limit`, `list_files_cache_ttl`, `file_statistics_cache_limit` — `runtime_env.rs:108-144`), settable in stock DataFusion only through `SET`, which the guard blocks; in a library embedding they are builder calls at construction time.

| Knob | 54.1.0 default | Controls / risk | Evidence |
| --- | --- | --- | --- |
| Memory pool | `UnboundedMemoryPool` (`runtime_env.rs:472-473`; `memory_pool/pool.rs:31-37`) | No limit: a large sort/join/aggregate grows the app process until macOS intervenes. `with_memory_limit(bytes, fraction)` installs `GreedyMemoryPool` inside `TrackConsumersPool` (top-5 consumers) (`runtime_env.rs:416-422`); `FairSpillPool` exists for multi-spiller fairness (`pool.rs:140-168`). With a bounded pool, over-limit operators spill (if supported) or fail with `ResourcesExhausted` listing the biggest consumers (`pool.rs:305,462`) | Bounded pool: `spill_count`/`spilled_bytes` metrics appear in the executed artifact; exhaustion becomes a typed error. Unbounded: nothing |
| Disk manager / spill | Mode `OsTmpDirectory`, cap 100 GiB (`disk_manager.rs:33,45-52`); `Disabled` mode available (:104-118) | Spill files land in the OS temp dir up to the cap. Inert while the pool is unbounded, because spilling triggers on failed pool reservations. If a memory limit is adopted, the temp-dir location and cap become user-relevant (disk pressure, sandbox visibility); `Disabled` + bounded pool = strict fail-fast mode | Spill metrics only |
| Cache manager | Metadata cache always on, 50 MiB (`cache/cache_manager.rs:393-399,451`); file-statistics cache auto-created, 20 MiB (`cache_manager.rs:359-371`, `cache/file_statistics_cache.rs:73`); list-files cache auto-created, 1 MiB, TTL infinite (`cache_manager.rs:373-391`, `cache/list_files_cache.rs:139-142`) | Because Prisena builds a fresh context per run, all three caches are run-scoped: cross-run staleness is structurally impossible and the worst-case cache budget is ~71 MiB per run. Exposure value ≈ 0 | None |
| Object stores | `DefaultObjectStoreRegistry` (local file scheme) (`runtime_env.rs:362-372`) | Prisena never registers a remote store with DataFusion — remote Parquet reads flow through the guarded reader factory against a sentinel local URL (`crates/prisena-core/src/remote_parquet_query.rs:96-104`), and Paimon wraps its own contained FileIO. Fixed by architecture | n/a |

## Interactions with Prisena's guard, single table, and bounds

**The statement guard freezes the engine.** `verify_plan` rejects `Ddl`, `Dml`, `Copy`, and `Statement` nodes (`datafusion-54.1.0/src/execution/context/mod.rs:2329-2348`). Everything a server exposes via `SET` — all `ConfigOptions` *and* the runtime rebuild path (`context/mod.rs:1116-1220`) — is unreachable, so any exposed option must travel Prisena's own settings channel into the per-run construction site at `crates/prisena-core/src/lib.rs:1987` (a `SessionConfig`/`RuntimeEnvBuilder` before registration). The guard also keeps `insert_into` on the registered Paimon provider unreachable (ADR-0027, comment at `lib.rs:2194-2196`); nothing in the config catalog weakens that as long as `allow_dml`/`allow_ddl`/`allow_statements` stay false.

**Per-provider applicability.** The same session option can be live for one Session type and dead for another:

| Option group | Local Parquet (`register_parquet`, `lib.rs:2031`) | Remote Parquet (guarded provider, `remote_parquet_query.rs`) | Paimon (`PaimonTableProvider`, `lib.rs:2185`) |
| --- | --- | --- | --- |
| `execution.parquet.*` reader options | Applies (via `ListingTable`; `ParquetReadOptions::default()` defers to session — `options.rs:277-290`) | Ignored — provider pins `ParquetSource::new(schema)` with its own reader factory (`remote_parquet_query.rs:93-104`) and rejects pushed filters (:81-86) | Ignored — paimon-rust reads Parquet itself |
| `target_partitions` | Applies (file-group repartitioning) | Single file group as built (:99-103) | Applies — provider caps split parallelism with it (`table/mod.rs:452,466`) |
| `collect_statistics`, listing options | Applies at registration | n/a | n/a |
| Post-scan options (joins, sorts, batch size, memory) | Applies | Applies | Applies |

A user setting that silently applies to some Sessions and not others is itself a confusing-evidence hazard; any exposed parquet reader option needs that caveat in the UI or a per-format scope.

**Bounds bound the payload, not the work.** `execute_datafusion_run` drains the entire stream and counts every row regardless of the 500-row preview clamp (`crates/prisena-query/src/lib.rs:414,423-449`), so no config option can blow up the response — plan text truncates at 1 MiB with a warning (`lib.rs:594-618`) — but options like `target_partitions` and a memory limit change the *work and memory* of the drain, which the bounds do not protect. Conversely, `batch_size` interacts visibly with the bounds: smaller batches mean more batches, so the 64-summary cap truncates earlier and the preview spans more summaries. The evidence-side caps (2,048 nodes) comfortably exceed any plan a one-table query produces; only `max_passes`-style pathologies could approach them.

**Observability summary.** Directly visible in plan text/projection: partitioning family, join family, `coalesce_batches`, dynamic filters, `pushdown_filters`, TopK variants. Metrics-only (executed artifact): pruning trio, spill family, predicate cache. Schema-line visible: `map_string_types_to_utf8view`, `schema_force_view_types`, `binary_as_string`, `coerce_int96*`, `parse_float_as_decimal`. Diff-visible between the unoptimized and optimized logical artifacts: most logical optimizer rules — a Prisena-specific strength, since both artifacts ship in every run. Invisible: caches, `planning_concurrency`, `meta_fetch_concurrency`, `recursion_limit`, `collect_spans`, `skip_failed_rules`.

## Candidates for the exposure decision (input, not decision)

**Plausible user settings** (small, safe, observable):

1. **Memory limit** (`RuntimeEnvBuilder::with_memory_limit`) — the only knob that changes the workbench's failure mode from silent process growth to spill-or-typed-error; naturally paired with a spill on/off or temp-dir-cap setting (`with_max_temp_directory_size`, `DiskManagerMode::Disabled`). Default today: unlimited.
2. **`target_partitions`** — bounded CPU-concurrency dial (1..cores); strongly evidence-visible. Default today: all cores.
3. **`batch_size`** — memory granularity; evidence-visible through batch summaries. Default 8192.
4. **`execution.parquet.pushdown_filters`** (with `reorder_filters`) — the classic scan-diagnostic toggle, default false, low risk, but *local-Parquet-only* (per-provider caveat above).
5. **`catalog.information_schema`** — read-only introspection (`SHOW`, `df_settings` including runtime values); the cheapest diagnostic aid in the catalog. Could equally become fixed-on policy.
6. **Pruning trio as a diagnostic group** (`pruning`, `enable_page_index`, `bloom_filter_on_read`) — only if the product wants "explain why this scan read N bytes" experiments; otherwise fixed-on.

**Clearly fixed policy** (recommend never exposing): catalog identity (`default_catalog`/`default_schema`/`create_default_catalog_and_schema`, `location`/`format`), `enable_ident_normalization`, `skip_failed_rules`, `skip_physical_aggregate_schema_check`, `enable_physical_uncorrelated_scalar_subquery`, `enable_ansi_mode`, `sql_parser.recursion_limit`, all `(writing)` parquet options and output-file tuning (dead under the guard), CSV/JSON/encryption namespaces, `datafusion.format.*` (not consulted by Prisena's preview), cache limits and TTLs (run-scoped by construction), the object-store registry, and the `SQLOptions` triple itself (ADR-0027).

**Open questions the human decision should settle:** whether `enable_recursive_ctes` stays default-true given that a non-terminating recursive CTE wedges the single run gate (`lib.rs:1976-1977`) — the alternative is cancellation work, not configuration; whether type-affecting reader coercions (`binary_as_string`, `coerce_int96*`, `schema_force_view_types`) belong in a per-Session "file compatibility" group rather than global settings, since they exist precisely for odd files but make identical files read differently across sessions; and whether the SQL `dialect` is worth its portability cost.

## Sources

- Pinned engine source, local cargo registry checkout (content identical to `apache/datafusion` tag `54.1.0`): `datafusion-common-54.1.0/src/config.rs` (all `ConfigOptions` namespaces and defaults), `datafusion-execution-54.1.0/src/config.rs` (`SessionConfig`), `datafusion-execution-54.1.0/src/runtime_env.rs`, `.../src/memory_pool/{mod,pool}.rs`, `.../src/disk_manager.rs`, `.../src/cache/{cache_manager,file_statistics_cache,list_files_cache}.rs`, `datafusion-54.1.0/src/execution/context/mod.rs` (`SessionContext::new`, `sql_with_options`, `SQLOptions`, `set_variable`/runtime rebuild), `datafusion-54.1.0/src/datasource/file_format/options.rs` (`ParquetReadOptions`), `datafusion-expr-54.1.0/src/logical_plan/statement.rs`, `datafusion-sql-54.1.0/src/statement.rs` (SHOW guards), `datafusion-catalog-54.1.0/src/information_schema.rs`, `datafusion-datasource-parquet-54.1.0/src/metrics.rs`.
- Pinned Paimon integration: `paimon-rust` checkout at `403a2b2`, `crates/integrations/datafusion/src/table/mod.rs`.
- This repository at `9a969f6`: `crates/prisena-core/src/lib.rs` (session construction, registration, guard), `crates/prisena-core/src/remote_parquet_query.rs`, `crates/prisena-query/src/lib.rs` (bounds, execution, evidence), `AGENTS.md` (dependency policy), `docs/decisions/0027-register-a-pinned-paimon-table-as-the-read-only-data-table.md`, and `docs/research/datafusion-upgrade-path-and-page-scanner-risk.md` (upgrade-risk framing; the pin's parquet-59 expiry applies to any option surface committed here).
