# Database storage structures and query-plan evidence

Status: research recommendation
Reviewed: 2026-07-30
Scope: SQLite, DuckDB, PostgreSQL, ClickHouse, and the DataFusion 54.1.0 execution path currently used by Prisena.

This document answers two design questions:

1. Can one storage hierarchy represent files, lakehouse objects, and databases?
2. Can one plan viewer represent all engines without erasing what their evidence actually means?

Only official project documentation, public API documentation, and the repository's own execution path were used.

## Decision

Do not make `Connection -> Target -> Adapter -> Structure -> Evidence` a fixed containment tree.

Keep the five ideas, but give them different roles and add two missing concepts:

- A **Connection** is an access and session context. It is not an ancestor of every local target.
- A **Target Reference** identifies what the user wants to inspect, independently of whether it is presently reachable.
- An **Adapter** is an implementation behind capability interfaces. It is not a user-visible node in the inspected structure.
- An **Observation** records how a target resolved at a point in time, including identity and revision claims.
- A **Structure Graph** contains typed native objects and typed relationships. A tree in the sidebar is one projection of that graph.
- A **Query Run** records a planned or executed statement and may refer to zero, one, or many target observations.
- An **Evidence Artifact** is immutable, provenance-bearing output such as metadata, a native plan, runtime metrics, or warnings.

The resulting relationships are:

```text
Connection ──opens──> Session
Target Reference ──resolved through Adapter──> Observation
Observation ──describes──> Structure Graph
Query Run ──reads──> 0..n Observations
Query Run ──produces──> 1..n Evidence Artifacts
Adapter ──advertises──> Capabilities
```

This is the smallest model that fits all five systems. In particular, a query plan is evidence of a **run**, not a child of one file or table. A PostgreSQL or ClickHouse plan can span many relations; a DataFusion plan can span multiple `TableProvider` implementations.

## Storage structures compared

| System | Useful logical projection | Inspectable physical projection | Identity and revision conclusion |
| --- | --- | --- | --- |
| SQLite | attached database -> schema object -> table/index | database file -> B-tree/root page -> page -> cell/payload; overflow and freelist pages are referenced rather than strictly contained | An attachment name is session-scoped. A root page identifies a current B-tree, not an immutable object. The file change counter and schema cookie are useful observed fields, but the change counter is not advanced for every WAL-mode transaction. They are revision **signals**, not a content revision. |
| DuckDB | attached database -> schema -> table/view/index -> column | database file -> row group -> column path -> segment -> block/offset | Catalog OIDs are documented as internal identifiers. Storage version describes compatibility, not data revision. The reviewed public introspection interface exposes no portable immutable database/table revision; record a time-bound observation and native identifiers at their declared scope. |
| PostgreSQL | cluster/server -> database -> schema -> relation | relation -> fork (`main`, `fsm`, `vm`, optionally `init`) -> file segment -> fixed-size page -> item/tuple; TOAST is a related relation | Relation OID is logical identity for an object's catalog lifetime. `relfilenode` is a physical incarnation and can change while the OID remains. An MVCC snapshot identifies a visibility horizon, and a page LSN identifies a page change boundary; neither is a whole-table content revision. |
| ClickHouse MergeTree | database -> table -> partition -> active data part | data part -> column file(s) -> mark/granule; parts may live on local or object-backed disks | A table UUID is available in Atomic databases. Parts are immutable and have names/UUIDs/hashes, but merges and mutations replace the active part set. A table observation therefore needs its active-part set and snapshot/time context rather than one scalar revision. |
| DataFusion | session catalog -> schema -> registered table provider | provider-defined execution partitions -> provider-defined files, objects, batches, or remote fragments | DataFusion is a query engine, not a durable storage format. Table registration names are session-scoped; identity and revision must come from each provider/adapter. Do not invent a universal DataFusion storage hierarchy. |

### SQLite

SQLite's on-disk structure is explicitly page-oriented. The database header carries page size, page count, schema cookie, file change counter, and freelist information. Rowid tables and indexes use separate B-trees, `WITHOUT ROWID` tables use index B-trees, and `sqlite_schema` maps schema objects to root pages. Payload may spill onto overflow pages. See the official [database file format](https://www.sqlite.org/fileformat.html).

This validates a native hierarchy lens such as `Database file / Schema object / B-tree / Page`, but not a generic `Database / Table / Partition / File` hierarchy. It also shows why structure must be a graph: overflow chains, freelists, and schema references are cross-links.

For revision handling, retain the canonical file identity plus an observation time and the header fields. Do not promote the file change counter to a transaction revision: SQLite documents WAL-mode cases in which it is not incremented for every change.

### DuckDB

DuckDB exposes attached databases, schemas, tables, columns, and indexes through its [`duckdb_*` table functions](https://duckdb.org/docs/current/sql/meta/duckdb_table_functions). `duckdb_databases()` includes the database path, type, tags, read-only state, and an internal database OID.

Its storage inspection surface is unusually useful for Prisena. [`PRAGMA database_size` and `PRAGMA storage_info(table)`](https://duckdb.org/docs/current/configuration/pragmas) expose block counts and WAL size, then row-group, column-path, segment, compression, statistics, update state, persistence, block ID, and block offset. DuckDB's [storage documentation](https://duckdb.org/docs/current/internals/storage) also identifies row groups as horizontal partitions of a table.

The UI can therefore offer both a catalog lens and a storage lens. It should label OIDs as native/internal and avoid promising that they survive export, attachment changes, or future engine behavior.

### PostgreSQL

PostgreSQL's logical namespace and physical storage deliberately diverge. A cluster has per-database directories; tables and indexes are relations; a relation has main, free-space-map, visibility-map, and sometimes initialization forks; large relations are split into numbered file segments; and TOAST data lives in a related relation. The official [database file layout](https://www.postgresql.org/docs/current/storage-file-layout.html) documents these mappings.

Within a relation, files are arrays of fixed-size pages, normally 8 KiB. A page contains a header, line pointers, items, free space, and optional access-method-specific data; tuple identity uses a page number plus item identifier. See [database page layout](https://www.postgresql.org/docs/current/storage-page-layout.html).

The relation OID and physical filenode must remain separate fields. PostgreSQL documents that [`pg_relation_filenode`](https://www.postgresql.org/docs/current/functions-admin.html) can change after operations that rewrite a relation while the logical object remains. Likewise, [`pg_current_snapshot()`](https://www.postgresql.org/docs/current/functions-info.html) captures MVCC visibility, not a content digest. Prisena should show each field with its scope rather than compressing them into one `revision` string.

### ClickHouse MergeTree

MergeTree tables are composed of partitioned, immutable data parts sorted by the table key. Background merges create replacement parts. In a wide part each column is stored separately; in a compact part all columns share one file. Parts are divided into granules, and marks connect the sparse primary index to column data. A granule is the smallest indivisible set of rows read by ClickHouse. See the official [MergeTree storage documentation](https://clickhouse.com/docs/engines/table-engines/mergetree-family/mergetree).

[`system.tables`](https://clickhouse.com/docs/operations/system-tables/tables) exposes the table UUID, engine, paths, metadata version/time, keys, and active part/mark counts. [`system.parts`](https://clickhouse.com/docs/operations/system-tables/parts) exposes part names, UUIDs, active state, rows, marks, byte counts, disk/path, hashes, and transaction visibility data.

This is a strong fit for `Table / Partition / Data part / Granule`, but the part is the stable physical unit—not an arbitrary object-store blob. A merge changes the active part set without changing the table UUID. Remote backing storage is therefore a second lens connected by `stored-at` edges, not another mandatory level below every part.

### DataFusion

DataFusion separates structured [`LogicalPlan`](https://datafusion.apache.org/library-user-guide/building-logical-plans.html) nodes from physical [`ExecutionPlan`](https://docs.rs/datafusion/54.1.0/datafusion/physical_plan/trait.ExecutionPlan.html) nodes. The physical interface streams record batches by execution partition, but the meaning of a table, file, object, or remote fragment belongs to its provider.

For Prisena, DataFusion should be the query adapter and plan-evidence provider. It should not become the vocabulary owner for every source's physical structure.

## Identity is not revision

A single universal `sourceRevision: string` will become misleading as soon as databases are added. Store typed claims instead:

| Claim | Required fields | Examples |
| --- | --- | --- |
| `IdentityClaim` | namespace, native kind, value, scope | canonical file path; PostgreSQL database OID + relation OID; ClickHouse table UUID; object-store bucket/key/version ID |
| `RevisionClaim` | native kind, value, strength, scope, observed at | file size + modification time (`weak`); object version ID (`strong` within provider); SQLite change counter (`weak`); active ClickHouse part-set digest (`derived`) |
| `SnapshotClaim` | native kind, value, transaction/session scope | PostgreSQL MVCC snapshot; database transaction ID; DataFusion session state |
| `Observation` | target, connection/session, all claims, adapter and engine versions, captured at, warnings | one internally consistent metadata inspection |

`strength` should be explicit: `strong`, `derived`, `weak`, or `unknown`. `scope` should distinguish `content`, `physical-incarnation`, `transaction-visibility`, `session`, and `locator`.

The current Prisena file source revision—canonical path, size, and modification time—remains useful, but it is an identity/freshness fingerprint rather than a content digest, as already stated in the [current architecture contract](../ARCHITECTURE.md). Map it to typed claims instead of generalizing its name to database tables.

## Query-plan evidence compared

| System | Native stages available | Raw/structured forms | Runtime binding | Estimates and actuals | Important caveat |
| --- | --- | --- | --- | --- | --- |
| SQLite | optimized access-path tree (`EXPLAIN QUERY PLAN`); virtual-machine bytecode (`EXPLAIN`) | EQP returns a four-column node table; bytecode is tabular | Prepared-statement counters through `sqlite3_stmt_scanstatus()` when compiled with scan-status support | loop/visit counts, estimated rows, cycles, names and descriptions | EQP output is explicitly unstable and is not an application contract. It does not expose a general initial logical plan. |
| DuckDB | initial logical, optimized logical, physical; profiling/runtime tree | native text/tree plus supported JSON, Graphviz, HTML, and Mermaid forms | `EXPLAIN ANALYZE` executes and profiles the statement it shows | estimated and actual cardinality, operator time; detailed profiling adds planner/optimizer phase timing and query/operator metrics | Cumulative operator wall time can exceed query latency under parallel execution. |
| PostgreSQL | selected planner/executor plan; no public initial-logical-plan sequence | text, JSON, XML, YAML | `EXPLAIN ANALYZE` executes the statement and annotates its plan | costs, estimated rows/width; actual time/rows/loops; optional buffers, I/O, WAL, memory, settings, planning/execution totals | `ANALYZE` executes side effects unless the caller protects the transaction. A machine reader should use JSON/XML/YAML, not parse text. |
| ClickHouse | AST, optimized syntax, query tree, execution plan, processor pipeline, estimate, analyze | native text; PLAN JSON; pipeline graph/DOT where supported | direct `EXPLAIN ANALYZE` where supported; query/process logs can be joined by query ID for post-hoc evidence | parts/granules/rows estimates; read/result rows and bytes, time, memory, parallelism, processor input/output metrics | Analyze does not support distributed or streaming execution in the documented current implementation; a log join is weaker than inline analyze and must be labeled separately. |
| DataFusion 54.1.0 | initial/intermediate/final logical and physical stages with verbose output; runtime metrics | indent/tree, Graphviz, and supported PostgreSQL-style JSON | direct Analyze; Prisena additionally retains and executes the exact physical-plan `Arc`, drains it, then reads metrics from that instance | output rows, elapsed compute, partition/operator metrics and engine-native extras | Intermediate stages are optimizer diagnostics, not a stable cross-engine taxonomy. Metric completeness requires draining all output partitions. |

### SQLite plan semantics

[`EXPLAIN QUERY PLAN`](https://www.sqlite.org/eqp.html) is a high-level tree of scans/searches and their nesting. SQLite explicitly warns that its output format can change and applications must not depend on it. [`EXPLAIN`](https://www.sqlite.org/lang_explain.html) instead exposes virtual-machine instructions; neither is an unoptimized relational plan.

Runtime evidence comes from the same prepared statement through [`sqlite3_stmt_scanstatus()`](https://www.sqlite.org/c3ref/stmt_scanstatus.html). The official scan-status fields include loop count, visited rows, estimated rows, cycles, select/parent IDs, and explanatory text. Prisena should retain the raw rows and parser/version metadata, and show scan-status availability as a capability rather than assume it exists.

### DuckDB plan semantics

DuckDB can return all three broad plan stages by setting `explain_output` to `ALL`; the default is physical-only. Its official [EXPLAIN guide](https://duckdb.org/docs/current/guides/meta/explain) describes estimated operator cardinality, while [EXPLAIN ANALYZE](https://duckdb.org/docs/current/guides/meta/explain_analyze) executes the query and adds actual cardinality and timing.

The [profiling API](https://duckdb.org/docs/current/dev/profiling) adds machine-readable output and detailed planner, optimizer, physical-planner, query, and operator metrics. These native metrics should remain intact. A normalized `rowsActual` field is helpful for comparison, but it must point back to the authoritative DuckDB metric and preserve DuckDB's cumulative timing semantics.

### PostgreSQL plan semantics

PostgreSQL [`EXPLAIN`](https://www.postgresql.org/docs/current/sql-explain.html) exposes the planner's selected scan/join plan with costs, row estimates, and widths. `ANALYZE` executes it and adds actual rows, loops, and timing; options can add buffers, serialization, WAL, settings, memory, and summary values. JSON, XML, and YAML are documented machine-readable forms; the [EXPLAIN usage guide](https://www.postgresql.org/docs/current/using-explain.html) recommends them for programmatic use.

Do not manufacture `logical` and `physical` tabs for PostgreSQL. Name the artifact with PostgreSQL's native stage (`planned statement`) and optionally map it to a broad `physical-selected` family for cross-engine filtering. The native stage name remains authoritative.

### ClickHouse plan semantics

ClickHouse's current [`EXPLAIN`](https://clickhouse.com/docs/sql-reference/statements/explain) surface is broader than a logical/physical pair: AST, optimized syntax, query tree, execution plan, processor pipeline, estimates, and analyze output are distinct artifacts. PLAN can expose index pruning by parts and granules; PIPELINE shows processor topology; ANALYZE executes and annotates the plan with read bytes/rows, timing, memory, and parallelism.

For executions that cannot use inline analyze, [`system.query_log`](https://clickhouse.com/docs/operations/system-tables/query_log) records query IDs, duration, rows/bytes, memory, settings, and profile events. [`system.processors_profile_log`](https://clickhouse.com/docs/operations/system-tables/processors_profile_log) records plan-step and processor identifiers plus input/output and elapsed metrics. Joining these by `query_id` or `initial_query_id` is useful, but must have `executionBinding = telemetry_join`; it is not equivalent to an inline artifact.

### DataFusion plan semantics and current exact binding

DataFusion [`EXPLAIN`](https://datafusion.apache.org/user-guide/sql/explain.html) can show logical and physical plans, and verbose optimizer output can show intermediate logical and physical rule results. The [optimizer documentation](https://datafusion.apache.org/library-user-guide/query-optimizer.html) makes those stage boundaries explicit.

Prisena already provides unusually strong provenance. The [current native execution path](../../src-tauri/src/lib.rs#L348-L422) obtains one physical `Arc`, renders it, executes a clone of the same `Arc`, drains all output, and then renders full metrics from that same instance. Preserve that property as an explicit, engine-neutral binding value rather than an undocumented DataFusion special case.

## Plan-evidence contract

Use a plan capability descriptor on each adapter and immutable artifacts on each run.

### Adapter capabilities

An adapter advertises data, not booleans scattered through UI code:

```text
PlanCapability
  nativePhases[]          # e.g. query_tree, plan, pipeline
  formatsByPhase{}        # text, JSON, YAML, DOT, native rows...
  canAnalyze
  analyzeSafety           # read_only_only, transactional_guard, unrestricted
  runtimeMetricScopes[]   # query, operator, partition, processor
  supportsDistributedAnalyze
  supportsPerPartition
  maximumEvidenceSize
```

Unsupported views should be absent or disabled with the adapter's reason. They should never be filled with synthetic placeholders.

### Immutable plan artifact

Each captured artifact needs:

```text
PlanArtifact
  artifactId, runId
  engine, engineVersion, adapterVersion
  nativePhase             # authoritative engine term
  normalizedFamily?       # optional: parsed, rewritten, logical, physical, pipeline, runtime
  mode                    # estimate | actual
  contentType, encoding
  rawPayload              # authoritative and retained
  normalizedProjection?   # derived, replaceable, versioned
  parserVersion?
  executionBinding
  capturedAt
  completeness, truncation, warnings
```

`rawPayload` is the evidence. A normalized tree is a presentation index over it, not a replacement. This matters because SQLite warns that EQP is unstable, PostgreSQL adds versioned fields, ClickHouse has stages with no relational-plan equivalent, and native metrics have different timing semantics.

### Execution binding

Use a closed vocabulary ordered by what can actually be proven:

| Value | Meaning | Current examples |
| --- | --- | --- |
| `same_execution_instance` | the displayed executable plan object is the object that ran and accumulated metrics | current Prisena/DataFusion path |
| `inline_analyze` | the engine's Analyze operation planned, executed, and annotated one statement in one operation | DuckDB, PostgreSQL, ClickHouse where supported, DataFusion SQL Analyze |
| `prepared_statement_counters` | counters are read from the executed prepared statement | SQLite scan status |
| `telemetry_join` | plan and runtime records were correlated afterward by a run/query identifier | ClickHouse query and processor logs |
| `plan_only` | no runtime evidence is attached | ordinary EXPLAIN/EQP |

Do not collapse these values to `hasActuals: true`. The binding is part of the evidence users need when comparing plans.

### Metrics and provenance

Every estimate or measurement should carry its own semantics:

- native name and value;
- normalized name only when the mapping is defensible;
- unit;
- `estimated` or `actual`;
- scope: run, stage, operator, partition, processor, relation, part, or page;
- aggregation: sum, maximum, wall-clock interval, cumulative time, snapshot, or engine-defined;
- source artifact and native node identifier.

A `QueryRun` also records the statement (or a redacted/hash form), parameters, engine settings, connection/session identity without secrets, transaction or snapshot claims, start/end time, referenced target observations, completion state, and any collection limits. Plan text, metrics, and warnings remain evidence and must not be translated or rewritten.

## UI consequences

The workbench can stay modular while respecting these differences:

- A target tab owns navigation and observation state. A query/run tab owns plan and runtime evidence and can reference multiple target tabs.
- The structure sidebar renders adapter-supplied **views** over the same graph: `Catalog`, `Storage`, `Files/Objects`, and `Dependencies`. It does not force every node into all four views.
- The Plan area renders native phase tabs from capabilities. Examples are `EQP / Bytecode`, `Logical / Optimized / Physical`, `Plan`, or `AST / Query tree / Plan / Pipeline`, depending on the engine.
- Every plan surface shows `Estimate` or `Actual`, execution binding, engine/version, capture time, completeness, and truncation before visual embellishment.
- Cross-run comparison defaults to raw side-by-side evidence. Synchronized node comparison is enabled only where normalized node roles and metric units are compatible.
- `ANALYZE` controls must state that the statement executes. The existing Prisena read-only SQL restriction is a safe default; future database adapters need an explicit safety policy rather than inheriting trust from the UI.
- Distributed and parallel timing caveats belong beside the affected metric, not in a generic help page.

## Recommended canonical vocabulary

Use these terms in the domain model and UI specifications:

1. **Connection** — access configuration; secrets remain outside evidence.
2. **Session** — ephemeral engine/transaction context opened through a connection.
3. **Target Reference** — stable user intent/locator for a file, object, dataset, relation, or database.
4. **Adapter** — implementation of declared discovery, structure, query, and evidence capabilities; not a hierarchy node.
5. **Observation** — time-bound resolution of a target with scoped identity, revision, and snapshot claims.
6. **Structure Graph** — typed native objects and relationships.
7. **Structure View** — a named tree/table projection such as Catalog or Storage.
8. **Query Run** — one planning or execution attempt and its provenance.
9. **Evidence Artifact** — immutable raw native output plus optional derived projection.
10. **Plan Phase** — native stage name plus an optional normalized family.
11. **Execution Binding** — the proven relationship between a displayed plan and runtime metrics.
12. **Evidence Bundle** — the artifacts, metrics, observations, warnings, and limits belonging to one run.

The immediate architectural change is conceptual, not a demand for all future adapters now: introduce these contracts at the frontend/native seam, retain Parquet and DataFusion as the first implementations, and add a second real adapter before generalizing production remote-source or persistence behavior.
