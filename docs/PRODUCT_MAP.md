# Product Map

- **Status:** Current for prototype `0.1.0`
- **Last updated:** 2026-07-29
- **Scope:** macOS, one local Parquet file, one in-memory inspection session

This document is the canonical product and information-architecture map. It
distinguishes implemented behavior from candidate and explicitly deferred work.
Sequence below expresses dependency order, not a delivery commitment.

## Product promise

Help a DataFusion, Arrow, or Parquet developer answer three questions without
switching between command-line tools:

1. What structure and metadata does this Parquet file declare?
2. What did DataFusion plan and execute for this SQL?
3. What bounded Arrow output evidence did the completed query produce?

The current product optimizes for local inspection, evidence fidelity, dense
tables, and fast navigation. It does not try to be a SQL IDE, data catalog,
general-purpose database client, or observability platform.

## Users and jobs

| User | Primary job |
| --- | --- |
| DataFusion developer | Relate SQL, logical/physical plans, and terminal metrics |
| Parquet/Arrow developer | Inspect physical layout metadata and output batch shape |
| Performance investigator | Identify suspicious Row Groups, columns, encodings, statistics, or plan operators |
| Data engineer | Sanity-check a local file before using lower-level tools |

The prototype assumes a technically experienced, trusted local user. It does
not currently serve end users, teams, or untrusted multi-tenant environments.

## Information architecture

The Inspector Workbench is the accepted UI direction. Its eight stable
destinations form the current V1 map:

| Group | Destination | Question answered | Current evidence |
| --- | --- | --- | --- |
| Parquet | Overview | What file and footer were opened? | Path, revision identity, rows, size, codecs, index availability, warnings |
| Parquet | Schema | What nested fields and physical/logical types exist? | Field tree, repetition, Field ID |
| Parquet | Row Groups | How is the file divided? | Paged size, rows, offsets, sorting, index/Bloom coverage |
| Parquet | Columns | How is one Row Group's leaf data encoded? | Paged type, codec, encodings, values, stats, offsets, declared index state |
| DataFusion | Query | What read-only SQL should execute? | SQL editor and completed-run summary |
| DataFusion | Plans | What did DataFusion plan and observe? | Logical, physical, and terminal-metrics text |
| DataFusion | Results | What output values can be sampled? | Up to 500 formatted rows plus true total rows |
| DataFusion | Arrow | What did the final output stream look like? | True total batches plus up to 64 batch descriptors |

The fixed source navigator, document surface, query drawer, and typed detail
inspector keep structure, execution evidence, and current selection visible in
one workspace.

## Current user journey

```mermaid
flowchart LR
  A["Open local Parquet"] --> B["Inspect footer and schema"]
  B --> C["Select Row Group"]
  C --> D["Inspect Column Chunks"]
  D --> E["Write read-only SQL"]
  E --> F["Fully execute query"]
  F --> G["Inspect plans and metrics"]
  F --> H["Inspect retained result preview"]
  F --> I["Inspect batch summaries"]
```

Opening another file starts a new in-memory inspection session and removes the
previous query result. Each query is an independent execution; there is no
saved Run collection.

## Capability map

### Implemented in `0.1.0`

- Native macOS file picker for `.parquet` and `.pq`.
- Real Parquet footer parsing and nested schema display.
- Paged Row Group and Column Chunk metadata.
- Footer-declared Column/Offset index and Bloom-filter availability.
- Fixed read-only DataFusion table name `data`.
- Complete output drain for total rows, total output batches, and terminal
  metrics.
- Logical, optimized logical, physical, and full-metrics plan text.
- Bounded result rows, batch summaries, and cell formatting.
- Virtualized large tables and long plan text.
- System/light/dark themes and four accents.
- Typed English catalog and locale-aware formatting seam.
- Reproducible complex Parquet fixture and native Rust tests.

### Candidate next slice: local safety and evidence depth

These items are candidates, not accepted commitments:

- query cancellation, timeout, and explicit resource budgets;
- native integration and corrupt/large-file tests;
- actual Column Index, Offset Index, Bloom-filter, and Data Page inspection;
- more precise typed statistics rendering;
- a visible Browser/Mock indicator in the development UI;
- a structured plan node model with text retained as authoritative evidence;
- Arrow Array/Buffer/validity/offset layout inspection;
- packaging hardening, CSP, identity, signing, and notarization.

### Explicitly deferred

The repository intentionally does not implement these capabilities yet:

- directory-backed Parquet datasets;
- remote files, remote sessions, or remote metrics ingestion;
- Run history, persistence, comparison, export, or reopening;
- authentication, authorization, sharing, or collaboration;
- multiple concurrent queries;
- plugin or extension loading;
- general table/catalog management;
- write SQL, DDL, DML, or file mutation.

Deferral means that the UI may leave visual room for a future concept, but no
stable production interface or compatibility promise exists for it.

## Current MVP acceptance criteria

The single-file local MVP is complete when all of the following remain true:

- a real selected Parquet file reaches every Parquet destination;
- Row Groups and Column Chunks do not truncate collections at a page boundary;
- SQL is read-only and runs against `data`;
- query output is fully drained before terminal metrics are shown;
- true totals remain separate from retained preview collections;
- browser mock behavior is explicitly documented and is never accepted as
  native verification evidence;
- source changes invalidate the session;
- large UI collections are paged or virtualized;
- automated checks pass and the native fixture workflow succeeds;
- current limitations remain accurately documented.

## Decision points

The following decisions should be made only when their milestone begins:

| Decision | Recommended default | Why it is not decided now |
| --- | --- | --- |
| First deep Parquet view | Column/Offset indexes, then page map | Real use should determine whether index or page debugging provides more leverage |
| Query control | Cooperative cancel plus timeout before arbitrary large-file use | Requires a DataFusion execution and state-lifetime design |
| Plan visualization | Structured node DTO plus authoritative raw text | A graph without stable node identity would be cosmetic |
| Directory source | One logical dataset with explicit file membership | Partition discovery and schema reconciliation need a real contract |
| Remote source | Native remote adapter or external collector protocol | Security and deployment topology must be selected together |
| Saved Run | Immutable run snapshot with source revision binding | Persistence format should follow proven investigation behavior |
| Distribution license | Explicit owner-selected license | This is a legal decision, not an implementation default |

## Product principles

1. **Observed evidence over inference.** Label declared, loaded, observed, and
   suggested facts separately.
2. **True totals, limited collections.** Complete native execution must not
   imply unbounded WebView row or batch collections. Total payload bytes remain
   a separately documented limitation.
3. **Dense, predictable navigation.** Tables and plans remain in stable,
   independently scrollable surfaces.
4. **Local-first trust.** Do not silently add remote access, telemetry, or
   persistence.
5. **One real adapter before abstraction.** Add durable seams when a second
   production implementation exists, not only because a future one is
   imaginable.
6. **Prototype honesty.** Planned features and mock evidence never masquerade
   as shipped behavior.

## Terminology

| Term | Meaning in this project |
| --- | --- |
| Inspection session | The in-memory state bound to the currently opened file |
| Source revision | Non-cryptographic identity derived from canonical path, size, and mtime |
| Run | The result of one independent query execution; currently only the latest Run is held |
| Terminal metrics | Metrics read from the exact physical plan after its output stream is fully drained |
| Batch summary | Bounded descriptor of one final output RecordBatch, not an internal operator batch |
| Declared index | Footer metadata says an index/Bloom location exists; its content may still be unloaded |
| Preview | A bounded, potentially lossy view that is not an export format |

## Related documents

- [Architecture](ARCHITECTURE.md)
- [Architecture decision records](../DESIGN_DECISION.md)
- [Security Policy](../SECURITY.md)
- [Contributing](../CONTRIBUTING.md)
