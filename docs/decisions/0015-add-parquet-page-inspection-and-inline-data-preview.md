# ADR-0015: Add Parquet Page inspection and inline current-data preview

- **Status:** Accepted
- **Date:** 2026-08-03
- **Decision owners:** Repository owner and prototype maintainers
- **Extends:** ADR-0010's revision-bound Inspection Sessions and ADR-0014's
  format-native Tab-local navigation
- **Preserves:** The separation between structure inspection and Execution Runs,
  authoritative native evidence, bounded WebView collections, and local
  Parquet-only scope
- **Amended by:** ADR-0050, which moves physical Page inventory into the
  Open-time Structure Snapshot while Preview remains a Live Source Read;
  ADR-0052, which replaces the per-Column-Chunk Page cap with joint subject and
  Session admission while keeping Offset Index explicitly optional

## Context

The Parquet structure view previously stopped at Column Chunk metadata. That
made physical Page boundaries invisible and forced a user who wanted to check
the values represented by the current structural scope to leave the File route,
write SQL, and create an Execution Run. A full SQL Run is useful for planning
and execution evidence, but it is the wrong ownership and lifecycle model for a
small data sample used while inspecting one file structure.

Page identity also has a Parquet-specific ambiguity that cannot be hidden behind
one generic ordinal: a Column Chunk may contain Dictionary or Index Pages as
well as Data Page V1 and V2. The ordinal of a physical Page in the byte stream
therefore differs from the ordinal among data pages used by an Offset Index.
Moreover, a Page's value count is not always a trustworthy logical-row count,
especially for nested or repeated columns.

## Decision

- Extend the implemented Parquet hierarchy through **Physical Page**:
  `File / Row Groups / Row Group / Column Chunk / Page`. Page inventory is
  session- and revision-scoped evidence obtained from the already authorized
  local file; the WebView supplies Row Group, Column Chunk, and Page ordinals,
  never file paths or byte ranges.
- Add two focused Tauri commands: `get_parquet_pages` returns a bounded physical
  Page inventory for one Column Chunk, and `preview_parquet_data` returns one
  bounded inline data window for a typed Parquet scope. Together with the four
  Workspace commands and six prior Session commands, the registered façade now
  contains twelve commands.
- Give each Parquet structure route a **Query current data** action. Its result
  appears below that route's structure evidence and has independent pagination.
  File-level collection routes preview file rows, Schema-field routes project
  that field's leaf columns, Row Group routes preview that Row Group, Column
  Chunk routes preview one column's values, and Page routes preview only the
  rows attributable to that Page.
- Keep an **inline data preview** separate from Query and Execution Run state.
  It creates no Run ID or Plan Artifact, does not replace the Session's Latest
  Run, and does not navigate into Query or Latest Run. Its paging state is
  session-, revision-, route-, and scope-local inspection state.
- Record both `ordinal`, meaning the physical order of every Page in the Column
  Chunk byte stream, and optional `dataPageOrdinal`, meaning order among Data
  Page V1/V2 entries only. Dictionary, Index, and unknown Page kinds remain
  physical evidence and must not be presented as logical rows.
- Expose Page-to-row evidence only with an explicit source such as retained
  Offset Index locations, a Data Page V2 header row count, or a flat-column
  Data Page V1 value count. When no trustworthy row range exists, return an
  explicit unavailable result instead of decoding values and calling them rows.
  In particular, nested/repeated Data Page V1 values are not mapped to rows
  without usable Offset Index evidence.
- Bound the new collections and several expensive operations. Page inventory
  defaults to 100 and caps at 500 items; one Column Chunk scan caps at 100,000
  physical Pages, while each Page header caps at 64 KiB. Inline preview defaults
  to 50 and caps at 100 rows,
  projects at most 64 Parquet leaf columns, truncates one formatted cell to
  4,096 characters, applies an approximately 2 MiB response budget, and retains
  at most 16 warnings with an omission summary. A Schema-field path is limited
  to 4,096 characters. If projected column metadata alone cannot fit the preview
  budget, return explicit unavailable evidence. Offset Index contents may be
  retained for Page-row mapping only when their declared aggregate size is at
  most 16 MiB for that Session.
- Keep Page-header decoding private to the native Parquet module. The current
  header-only scanner uses `parquet::format::PageHeader` with `thrift 0.17`;
  parquet-rs `58.4.0` marks that format API deprecated and plans to remove it in
  version 59. A future dependency upgrade must replace this private scanner and
  rerun fixture coverage without changing the two-command frontend/native seam.
- Keep this as a Parquet-native deep module, not a generic storage-node or
  database preview interface. Directory datasets, remote sources, lakehouse or
  database adapters, encoded Page-payload inspection, and a cross-format
  structure kernel remain outside this scope.

## Consequences

The File route can now answer both “what physical structure is this?” and “what
bounded data does this exact scope represent?” without conflating inspection
with SQL execution. A user can descend to a physical Page, distinguish it from
its data-page ordinal, and see a logical Page-row preview only when native
evidence supports that mapping.

The preview remains deliberately diagnostic and lossy: values are Arrow-formatted
for display, wide schemas may be projected, cells may be truncated, and the
response budget may end a page early. Pagination and true scope totals remain
separate from the retained rows. Page inventory reads headers and byte sizes;
it does not expose or promise decoded dictionary/index structures or raw
encoded Page payloads.

This decision adds native file reads and count-limited decoding outside the
global query mutex. It does not impose a general native allocation,
decompression, or scanned-byte budget. Every request therefore validates the
owning Session and its path stamp before and after work. Those checks preserve
revision attribution
but do not fix the prototype's existing path-based TOCTOU limitation or turn a
Target Revision into a byte snapshot or content digest.
