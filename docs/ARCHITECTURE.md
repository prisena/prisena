# Architecture

- **Status:** Describes prototype `0.1.0`
- **Last updated:** 2026-07-29

This document defines the current runtime architecture and its interfaces. It
is descriptive, not a promise that deferred features already have stable seams.

## System context

```mermaid
flowchart LR
  User["Trusted local macOS user"] --> Picker["Native file picker"]
  User --> WebView["React WebView"]
  WebView --> Adapter["inspectorApi adapter"]
  Adapter -->|"Tauri invoke / JSON DTOs"| Native["Rust native inspection module"]
  Adapter -.->|"browser development only"| Mock["Mock adapter"]
  Picker --> Native
  Native --> Footer["Parquet footer metadata"]
  Native --> DF["DataFusion SessionContext"]
  DF --> File["Selected local Parquet file"]
  DF --> Arrow["Arrow output batches"]
  Arrow --> Native
```

The application is a single Tauri process with a WebKit WebView and a Rust
backend. There is no server, database, daemon, remote collector, or persistence
layer.

## Modules and interfaces

The architecture favors deep modules: callers learn a small interface while
file parsing, normalization, execution, and rendering complexity remain local
to the implementation.

| Module | Interface | Implementation responsibility |
| --- | --- | --- |
| Workbench state | `InspectorData`, `InspectorUiState`, `InspectorActions` | Own current UI session, selection, paging windows, latest query, busy/error state |
| Frontend source adapter | `inspectorApi` | Select Tauri or mock adapter and normalize untrusted payload shapes |
| Native inspection | `pick_parquet`, `get_row_groups`, `get_column_chunks`, `run_query` | File identity, footer metadata, paging, DataFusion execution, and limited preview capture |
| Presentation | Typed props under `src/components/` | Render tables, plans, details, and query controls without deriving unsupported evidence |
| Theme | `ThemeProvider` / `useTheme` | Resolve system/light/dark mode and accent tokens for this session |
| Language | `I18nProvider` / `useI18n` | Typed static copy, interpolation, document locale, and formatters |

`src/api.ts` is the important frontend/native seam. It intentionally receives
Tauri responses as `unknown`, supplies defaults, and converts them into the
frontend contracts in `src/types.ts`. Presentation code does not call Tauri
directly.

## Dependency policy

`src-tauri/Cargo.toml` targets the published crates.io DataFusion `54.1.0`
release with Cargo's compatible `54.x` requirement. The committed application
lockfile currently resolves exactly DataFusion `54.1.0` and Arrow/Parquet
`58.4.0`, all from the crates.io registry. Builds and tests require no sibling
DataFusion source checkout.

Dependency upgrades are deliberate changes: update the manifest when selecting
a new supported release line, update and review the lockfile, compile all
targets, regenerate a disposable fixture, and run the native query workflow.
Do not substitute an unreviewed path or Git dependency.

## Runtime state

The Rust `AppState` contains:

- an `RwLock<Option<CurrentFile>>` for exactly one selected source;
- a `Mutex<()>` that serializes query execution;
- atomic session and Run sequences used to create process-local identifiers.

`CurrentFile` contains the canonical path, a file stamp, the full parsed
`ParquetMetaData`, and a precomputed overview. The footer metadata remains in
native memory. Row Group and Column Chunk paging bounds IPC and UI state; it
does not perform a partial footer read.

The React `App` contains the corresponding normalized file overview, current
Row Group page, cached Column Chunk page per visited Row Group, latest query,
current selection, and transient busy/error state. Opening a new file replaces
that state and clears the previous query.

All state disappears when the process exits.

## Open-file sequence

```mermaid
sequenceDiagram
  actor U as User
  participant W as WebView
  participant N as Rust backend
  participant F as Filesystem

  U->>W: Open Parquet
  W->>N: pick_parquet()
  N->>U: Native file dialog
  U-->>N: Selected path or cancel
  N->>F: canonicalize + regular-file metadata
  N->>F: read footer and Parquet metadata
  N->>N: build FileOverview + source stamp
  N-->>W: OpenFileResponse
  W->>N: get_row_groups(0, 100)
  N-->>W: bounded RowGroupPage
  W->>N: get_column_chunks(firstRowGroup, 0, 100)
  N-->>W: bounded ColumnChunkPage
```

The WebView cannot pass an arbitrary path to a native command. The picker is
the only current path-introduction interface.

## Query sequence

```mermaid
sequenceDiagram
  participant W as WebView
  participant N as Rust backend
  participant D as DataFusion

  W->>N: run_query(sql, previewRows=500)
  N->>N: acquire query mutex
  N->>N: verify source size + mtime
  N->>D: create SessionContext
  N->>D: register selected file as data
  N->>D: plan read-only SQL
  D-->>N: logical + physical plan
  N->>D: execute exact physical plan Arc
  loop Every final output RecordBatch
    D-->>N: RecordBatch
    N->>N: count all rows/batches
    N->>N: retain bounded rows/descriptors
  end
  N->>D: render full metrics from executed Arc
  N-->>W: limited QueryResult collections + true totals
```

A fresh `SessionContext` is created for every query. The fixed table name is
`data`. `SQLOptions` disables DDL, DML, and statement execution. This is a
read-only restriction, not a general resource or security sandbox.

Only one query executes at a time. The mutex serializes calls; it does not
provide cancellation, priority, rejection, or a visible wait queue.

## Native command interface

All successful response structs serialize field names as camelCase. Commands
return a string error on failure.

| Command | Input | Output | Ordering and failure behavior |
| --- | --- | --- | --- |
| `pick_parquet` | None | `{ canceled, overview }` | Opens native picker; a successful file replaces current native state |
| `get_row_groups` | `offset`, `limit` | `{ offset, limit, total, items }` | Requires a current unchanged file; clamps limit to 500 |
| `get_column_chunks` | `rowGroup`, `offset`, `limit` | `{ rowGroup, offset, limit, total, items }` | Requires existing Row Group and unchanged file; clamps limit to 500 |
| `run_query` | `sql`, `previewRows` | `QueryResult` | Rejects empty or non-read-only SQL; serializes execution; clamps retained rows to 500 |

The interface is process-local and has no version negotiation. Any payload
change must update Rust serialization, `src/api.ts` normalization,
`src/types.ts`, mock data, UI consumers, tests, and this document together.

## Evidence semantics

### Source revision

The file stamp contains byte length and nanosecond modification time. The
displayed revision hashes canonical path plus that stamp with FNV-1a. It binds
commands to an observed local identity but is not a content hash. A same-size,
same-mtime replacement may not be detected.

### Parquet metadata

- Overview and schema come from the parsed footer.
- Row Group and Column Chunk byte counts retain their distinct Parquet
  semantics.
- Column statistics are debug-formatted and truncated to 256 characters.
- Column Index, Offset Index, and Bloom Filter values currently express
  `NotLoaded` or `NotPresent`; content is not decoded.
- External Column Chunk paths produce a warning and are not followed.

### Query result

The backend drains every final output batch. `totalRows` and `totalBatches` are
therefore true totals for the final output stream. They do not count internal
operator batches.

At most 500 rows are retained. Null stays JSON null; every non-null Arrow value
is formatted to a string and truncated at 4,096 Unicode characters. Result
column count and total response bytes are not capped. The result window is a
diagnostic preview, not a typed or lossless export.

### Arrow batch summary

At most 64 final output batches receive descriptors. Each descriptor includes
shape, null count, approximate memory sizes, and deterministic schema/layout
fingerprints. Arrow arrays and buffers remain native.

The current `partition` value is always `0` because the command observes the
single final output stream. It must not be presented as the original execution
partition identity.

### Plans and metrics

The logical view combines unoptimized and optimized DataFusion plan text. The
physical view is rendered before execution. Terminal metrics are rendered from
the same `Arc<dyn ExecutionPlan>` after complete drain so they describe the
plan that actually ran.

Plans are authoritative text projections. No stable node/edge model or
graphical DAG exists.

## Capacity and performance limits

| Limit | Value | Purpose |
| --- | ---: | --- |
| Default native metadata page | 100 items | Stable default for command callers |
| Maximum native metadata page | 500 items | Bound IPC response size |
| Frontend Row Group page | 100 items | Bound UI state and rendering |
| Frontend Column Chunk page | 100 items | Preserve complete navigation for wide schemas |
| Retained result rows | 500 | Bound WebView result state |
| Retained batch descriptors | 64 | Bound WebView Arrow evidence |
| Formatted result cell | 4,096 characters | Bound individual JSON values |

Tables and plan lines use viewport virtualization. Query work itself is not
bounded by these UI limits: DataFusion still scans, computes, and drains the
complete result. There is currently no timeout, cancellation, memory budget,
spill budget, scanned-byte budget, or total IPC response-byte budget. Complete
schema and plan text, SQL, metadata strings, and result width can exceed the
collection bounds in the table above.

## Error model

The frontend displays the latest command error in a dismissible banner. A
failed command does not create a stored failed Run. Backend errors include
context for selection, parsing, registration, planning, execution, and value
formatting failures.

Error strings cross the interface as evidence and are not localized. They must
not include credentials or unrelated machine state.

## Security and capability model

The current trust model is one trusted local user. Tauri grants the default core
capability and file-open dialog. There is no arbitrary path command, network
client, shell command, authentication, or persistence interface.

The development configuration has `csp: null` and bundling disabled. These are
release blockers, not recommended production settings. See
[Security Policy](../SECURITY.md).

## Extension discipline

Future features should deepen existing modules or introduce one deliberate seam
when a second production adapter actually exists:

- **Directory datasets:** define source membership, schema reconciliation,
  partition discovery, and revision identity before changing the picker.
- **Remote inspection:** choose whether native code reads the remote source or
  consumes an external collector protocol; update the threat model before
  exposing remote content.
- **Saved Runs:** define an immutable, versioned snapshot bound to a source
  revision before adding storage.
- **Structured plans:** retain raw plan text and add stable node identity,
  parent/child edges, typed metrics, and version compatibility.
- **Deep Arrow inspection:** keep arrays native and expose paged structural
  descriptors instead of copying full buffers into the WebView.

Do not create empty pass-through layers for hypothetical variants. A new seam
must reduce caller knowledge, concentrate behavior, and be testable through its
interface.

## Known architectural debt

- Most native implementation remains in one `lib.rs`; substantial growth needs
  focused Rust modules behind the existing command interface.
- JavaScript version is `0.0.0` while Rust/Tauri version is `0.1.0`.
- There is no frontend unit, end-to-end, accessibility, or CI test layer.
- There is no cancellation or resource-control interface.
- There is no total IPC payload budget for schema, plans, SQL, metadata strings,
  or wide results.
- There is no CSP, packaging pipeline, signing, notarization, updater, public
  security contact, or selected license.

## Related documents

- [Product Map](PRODUCT_MAP.md)
- [Architecture decision records](../DESIGN_DECISION.md)
- [Contributing](../CONTRIBUTING.md)
- [Security Policy](../SECURITY.md)
