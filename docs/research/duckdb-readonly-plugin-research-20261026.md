# DuckDB read-only plugin: source research

Date: 2026-10-26. Status: research and proposed constraints, not dependency
adoption, implemented behavior or native acceptance. This note supports a new
generic plugin; it does not authorize a separate SQL engine contract.

## Findings that affect the plan

1. DuckDB is a database containing multiple schemas and tables. The current
   Prisena Query contract binds one `TableProvider` as `data` and gives a plugin
   no user SQL. A single base-table reader supplies bounded DuckDB scan batches
   to the shared DataFusion executor. The accepted plan adds database-wide names
   and joins through a deliberate generic Query binding extension in P3/P5.
   See [the current Query contract](../PLUGINS.md#query-is-a-runtime-service).
2. Passing the displayed original path to DuckDB would bypass the delivered
   descriptor contract. Copying that descriptor to private Worker scratch can
   preserve source confinement, but a main-file-only copy is insufficient
   without original WAL and live-writer admission. This is a prerequisite,
   not a detail that a label such as “closed database only” solves.
3. The latest verified engine is DuckDB **2.0.0**, released on 2026-10-21; the
   matching Rust wrapper release is **1.20000.0**, released on 2026-10-22.
   `duckdb` unconditionally brings Arrow **60**; the low-level
   `libduckdb-sys` runtime interface does not require Arrow. Keeping the
   application's DataFusion 55.1.0 / Arrow 59.3.0 cohort favors evaluating a
   small checked C API adapter rather than changing the application engine.
   [Engine release](https://github.com/duckdb/duckdb/releases/tag/v2.0.0),
   [wrapper release](https://github.com/duckdb/duckdb-rs/releases/tag/v1.20000.0),
   [tagged workspace manifest](https://github.com/duckdb/duckdb-rs/blob/v1.20000.0/Cargo.toml),
   [tagged wrapper manifest](https://github.com/duckdb/duckdb-rs/blob/v1.20000.0/crates/duckdb/Cargo.toml).

The rolling Rust documentation still returned 1.5.5 in this research session.
The dated release pages and exact tagged manifests above take precedence;
check the selected published crate archive before recording an adoption ADR.

## Embedding choices

| Candidate | Benefits | Costs and unresolved acceptance |
| --- | --- | --- |
| `duckdb = "=1.20000.0"`, default features disabled, `bundled` | Maintained ergonomic Rust connection/configuration interface | Arrow 60 is unconditional. Its Arrow iterator panics on later fetch/conversion errors. A version bridge and a fallible boundary would be necessary. |
| `libduckdb-sys = "=1.20000.0"`, default features disabled, `bundled`, `capi-v1` | C API without a runtime Arrow crate; source-built engine; can construct application Arrow 59 arrays explicitly | Requires a narrowly owned unsafe layer, complete handle/error cleanup and a documented type conversion matrix. Streaming v1 APIs used by the scan need deprecation tracking. |
| DuckDB v2 API / `duckdb-neo` | New API includes filesystem capabilities, potentially allowing descriptor-owned reads | Officially unstable; an adoption requires exact-source API review and a substantially larger compatibility commitment. |
| C++ shim | Can reach internal filesystem/allocator integration | Additional native ABI/source policy and exception containment; investigate only if the stable C boundary cannot meet source or budget requirements. |

The sys crate's defaults enable `capi-v1`, `vcpkg`, `pkg-config` and
`download-lib`. Disable those defaults deliberately for a reproducible bundled
selection; do not rely on an installed system DuckDB or build-time downloaded
library. Its declared `links = "duckdb"` also makes the native library a
workspace-wide selection.
[Tagged sys manifest](https://github.com/duckdb/duckdb-rs/blob/v1.20000.0/crates/libduckdb-sys/Cargo.toml).

The ordinary wrapper's `query_arrow` materializes the result before iteration.
`stream_arrow` fetches chunks lazily but may still materialize some statements
internally. Its iterator's `next` turns fetch failures into panics; the public
`Statement::step` is fallible, so the iterator is not the only integration
choice. [Statement source](https://github.com/duckdb/duckdb-rs/blob/v1.20000.0/crates/duckdb/src/statement.rs),
[Arrow iterator source](https://github.com/duckdb/duckdb-rs/blob/v1.20000.0/crates/duckdb/src/arrow_batch.rs).

The stable C API is declared in `duckdb.h`; the 2.0 C API v2 is explicitly not
stable and exposes filesystems. No stable-v1 descriptor-open, custom-filesystem
registration or database-deserialize API was found in the reviewed complete
API. This is a bounded research result, not proof that no internal route exists.
[C API overview](https://duckdb.org/docs/2.0/clients/c/overview).

Do not embed the CLI as a subprocess: DuckDB recommends client libraries for
embedding and documents extra CLI shell-command capabilities.
[Embedding guide](https://duckdb.org/docs/2.0/operations_manual/securing_duckdb/embedding_duckdb).

## Recognition, storage and read-only opening

Recognition can check `DUCK` at file offsets 8–11 with a bounded read. The
leading eight bytes are the main-header checksum. The following integer is
not reliable as the effective storage version: 2.0-format files place 999
there, and older files can have a header value older than their upgraded
storage. Obtain effective storage compatibility from DuckDB's admitted catalog
metadata instead of inventing a decoder claim.
[Storage format](https://duckdb.org/docs/2.0/internals/storage).

Use `READ_ONLY` at initial database open, before any catalog processing. The
Rust `Config` exposes `access_mode`, external-access and autoload settings.
The engine's read-only path loads an existing file and never enters the new
database creation branch; its existing-file loader checks magic/checksum and
fails on unsupported storage or an encrypted database without a key. An initial
unencrypted-only plugin should return an owning unsupported-encryption failure,
not add a secret through a WebView field.
[Configuration source](https://github.com/duckdb/duckdb-rs/blob/v1.20000.0/crates/duckdb/src/config.rs),
[storage loading source](https://github.com/duckdb/duckdb/blob/v2.0.0/src/storage/storage_manager.cpp),
[existing-file header loader](https://github.com/duckdb/duckdb/blob/v2.0.0/src/storage/single_file_block_manager.cpp).

DuckDB supports multiple read-only processes only while no process writes.
A copied main file no longer participates in the original engine's locking,
so read-only opening of the copy does not demonstrate that the original was
quiescent. [Concurrency contract](https://duckdb.org/docs/2.0/connect/concurrency).

### WAL and the scratch-copy prerequisite

DuckDB documents a `.wal` beside a persistent database; after a crash that WAL
is required for recovery. Typical filename extensions include `.duckdb`, `.db`
and `.ddb`; extension alone is not admission evidence.
[Files created by DuckDB](https://duckdb.org/docs/2.0/operations_manual/footprint_of_duckdb/files_created_by_duckdb).

The exact 2.0 source additionally derives `.wal.checkpoint` and `.wal.recovery`.
Loading an existing database invokes WAL replay after checkpoint loading.
Replay opens the main WAL even for read-only databases and can replay a
checkpoint WAL too. Read-only suppresses source deletion or recovery-file
merging; it does not suppress WAL reads. A scratch directory with no WAL makes
that probe report “absent” regardless of the original sibling state.
[WAL path derivation](https://github.com/duckdb/duckdb/blob/v2.0.0/src/storage/storage_manager.cpp#L322),
[read-only WAL replay](https://github.com/duckdb/duckdb/blob/v2.0.0/src/storage/wal_replay.cpp#L352).

**Inference:** a main-file header or `fstat` witness cannot generally prove that
committed state is not in an unobserved sibling WAL. The copy can look valid
and return older rows. The source audit therefore does not qualify a blind
main-file copy as ordinary DuckDB Open.

A candidate design must first prove one of these explicit source contracts:

- Host-owned admission retains the original file identity, a compatible
  nonblocking shared lock and exact negative observations for the three
  version-selected WAL sibling names, through the bounded copy. The Host
  obtains the parent descriptor without following links, observes only those
  names with no-follow semantics and rejects any present entry or inability to
  prove absence. The Worker receives no parent-directory access.
- A source adapter supplies the exact original database plus admitted sidecars
  through a custom filesystem, with source-revision, read and resource budgets.
  This requires a new dependency/API boundary; it is not supplied by v1 C APIs.

Those are proposals. Lock compatibility on macOS, descriptor-close effects,
same-process and cross-process writer conflicts, parent/file rename races,
hard-link aliases, symlinked sidecars and stale negative observations need
native tests. Neither a default Rust file lock nor the scratch copy's own
DuckDB lock may be assumed equivalent. DuckDB's POSIX source uses
`fcntl(F_SETLK)` over the whole file and can ignore `ENOTSUP` for read locks.
The proposed snapshot gate must fail closed on that case; match the selected
source rather than using an unrelated locking API.
[POSIX local filesystem source](https://github.com/duckdb/duckdb/blob/v2.0.0/src/common/local_file_system.cpp).

Once a bounded complete copy is retained as Session-owned immutable input,
document whether later operations consume that captured Revision or revalidate
the original. Do not mix a captured catalog with later rows read from a
replacement source. This choice must agree with the existing
[delivered-source contract](../PLUGINS.md#bounds-and-authority).

## Catalog browsing and query scope

`duckdb_schemas`, `duckdb_tables`, `duckdb_columns`, `duckdb_views`,
`duckdb_indexes` and `duckdb_constraints` expose engine-native metadata.
`duckdb_tables.estimated_size` is an **estimated row count**, not measured rows
or physical byte size. Column metadata includes nullability, defaults, native
type names and, in 2.0, generated-column expressions. Views expose their SQL.
[DuckDB metadata functions](https://duckdb.org/docs/2.0/sql/meta/duckdb_table_functions).

The standardized `information_schema` can supply schema/table/column listings
with explicit field selection. Bound the returned collection, per-field UTF-8
and encoded Document bytes, and state any shortfall. A `LIMIT` bounds returned
rows; it does not promise the engine only traverses that many catalog entries.
[Information schema](https://duckdb.org/docs/2.0/sql/meta/information_schema).

**Proposed initial boundary:** admit persisted user base tables only; display
view definitions and unsupported types as metadata without executing views,
macros, default expressions or generated-column expressions. A source-controlled
view or generated expression can call functions; selecting a named object is
not itself a proof of pure stored-value reading. Check generated columns before
advertising a callable table, quote each identifier component and bind metadata
values as parameters. Never concatenate user SQL or an unquoted catalog name
into the internal scan query.

Keep SQL syntax and Run Evidence owned by the shared DataFusion executor.
An adapter emits its own fixed projection/scan statement over one admitted
base table; it receives no user SQL, reports no invented DuckDB plan inside
the DataFusion plan, and supplies no false DataFusion statistics from catalog
estimates. Database-wide DataFusion bindings and joins belong to P3/P5 of the
accepted plan; view execution and DuckDB dialect remain outside this delivery.

## External access, extensions and secrets

DuckDB's read-only file mode is only one control. `enable_external_access=false`
blocks external `ATTACH`, `COPY` and file-reader functions; autoinstall and
autoload can be disabled; `lock_configuration=true` prevents subsequent
configuration changes. Do not add `allowed_paths` or `allowed_directories`
exceptions for SQL. Configure before exposing any operation, then lock the
configuration. [Security settings](https://duckdb.org/docs/2.0/operations_manual/securing_duckdb/overview).

Proposed additional startup policy: disable community/unsigned extensions,
persistent secrets and unredacted secrets; set resource limits and avoid
user-home extension/secret discovery. Where the selected build supports it,
compile out extension loading too. The exact setting names, accepted startup
scopes and observable effective values must be tested on the pinned engine;
an unknown setting must fail closed. DuckDB's defaults include persistent
secrets and extension autoloading.
[Configuration reference](https://duckdb.org/docs/2.0/configuration/overview),
[extension hardening](https://duckdb.org/docs/2.0/operations_manual/securing_duckdb/securing_extensions).

DuckDB explicitly treats SQL as executable code and assumes trusted data-file
writers; a crafted database can crash the process or allocate unbounded memory.
Its settings are defense in depth. Retain the existing closed Worker sandbox
and no-network authority; do not claim that a read-only connection is a parser
sandbox or hard process-memory boundary.
[DuckDB security model](https://duckdb.org/security).

## Batches, memory and cancellation

DuckDB chunks usually contain up to 2,048 rows; query the compiled vector size.
The row count alone cannot bound a string/blob or nested payload. The C vector
API requires knowledge of the native representation, so every supported type
needs explicit null, length, offset, nesting and conversion checks before
allocating application arrays.
[Data chunks](https://duckdb.org/docs/2.0/clients/c/data_chunk),
[C query extraction](https://duckdb.org/docs/2.0/clients/c/query).

The C API has `duckdb_interrupt`, pending/streaming execution and chunk-to-Arrow
conversion. Several v1 streaming and old Arrow query APIs are deprecated;
`duckdb_query_arrow` materializes the full result. C API Arrow arrays and schemas
have explicit release callbacks, and failed handles also require cleanup.
`duckdb_to_arrow_schema` / `duckdb_data_chunk_to_arrow` allow an ABI-level route
without depending on Rust Arrow 60, but compatibility and ownership validation
against Arrow 59.3.0 still require a checked adapter.
[Complete C API](https://duckdb.org/docs/2.0/clients/c/api).

`memory_limit` constrains DuckDB's buffer manager, not all vectors, results or
aggregate state. It is not evidence that the Job's memory account pays every
native allocation. Prefer fixed scans over pushing arbitrary aggregations into
DuckDB; set finite native working/thread/streaming budgets, disable or confine
spill to Worker scratch, and keep application result row/cell/byte checks.
[Resource pragmas](https://duckdb.org/docs/2.0/configuration/pragmas),
[engine limits](https://duckdb.org/docs/2.0/operations_manual/limits).

**Required integration proof:** reserve before copying/decoding, check limits
before ownership transfer, bound the producer queue, retain original account
charges through every Arrow alias, and stop/join the blocking reader before
terminal publication. Cancellation must interrupt the owning connection and
also check the existing Job/source checkpoint between chunks. An interrupt is
a request to stop a running query, not proof of native quiescence or account
zero. Cover cancel-before-start, during prepare/open, during scan, SQL `LIMIT`,
consumer drop, timeout and repeated interrupt without affecting another Job.
These are Prisena acceptance requirements, not upstream guarantees.

## Decision and verification work still required

- Record selected exact crate/native source, source archive checksum, native
  features and build configuration after a macOS locked build experiment.
  Compare the full manifest and lockfile together; leave Arrow 59.3.0 and
  DataFusion 55.1.0 unchanged during this evaluation.
- Resolve original source/WAL/lock authority before claiming ordinary Open.
  Test a deliberately uncheckpointed committed WAL whose main file is unchanged;
  a valid older snapshot from a blind scratch copy must not count as success.
- Define finite database-copy, catalog, column, identifier, nesting, value,
  native-working and queue budgets with owning failures. A file-size ceiling
  alone cannot prove bounded internal catalog allocation.
- Establish the supported type matrix with empty/all-null tables, unsigned and
  128-bit integers, decimal precision/scale, timestamps/time zones, invalid text,
  blobs, enum, list/struct/map/array/union, extension and unsupported types.
  Do not silently stringify unsupported values or narrow a type.
- Test that source files, sidecars and home files are byte-for-byte unchanged;
  no missing path creates a database; active writers and encrypted/newer/corrupt
  files fail contextually; denied external reads/network/extensions/secrets stay
  denied through metadata and rows, not just user SQL tests.
- Complete generic plugin declaration/build-selection checks, bounded Document
  and Query/Preview tests, Worker drain/evidence gates and the real native
  macOS workflow. Browser Mock checks cannot establish these properties.

No dependency, source-policy exception, Query extension, or native behavior is
accepted by this note alone.
