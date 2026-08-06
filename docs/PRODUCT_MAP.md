# Product Map

- **Status:** Current and accepted for the implemented File/Run Tab Session
  Workspace in prototype `0.1.0`; automated and Browser Mock gates pass. The
  2026-08-04 native GUI sign-off predates the current Tab lifecycle and must not be
  treated as native acceptance of that newer UI slice.
- **Last updated:** 2026-08-06
- **Scope:** macOS, bounded local-directory discovery, local Parquet files,
  in-memory revision-bound Inspection Sessions, physical Page inspection with
  bounded inline data preview, and at most two visible Panes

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

The Inspector Workbench remains the accepted shell.
[ADR-0010](decisions/0010-revision-bound-inspection-sessions.md) partially
supersedes ADR-0002 and ADR-0009 by replacing their flat destination and shared
Document model with revision-bound Inspection Sessions. [ADR-0018](decisions/0018-bind-tabs-to-files-and-runs.md)
then binds visible work to durable identity: a File Tab binds one Session and a
Run Tab binds one successful execution snapshot, while route depth remains
inside its owning Tab.

### Superseded single-Document baseline

The implemented baseline supports one real local Parquet Document, one latest
Run, and an optional second independently navigated view over that shared
Document. The recorded automated and Browser Mock evidence is scoped only to
that baseline; its native GUI checklist remained pending. None of it proves the
Session Workspace below.

### Current File/Run Tab Session Workspace

The currently implemented hierarchy is:

```text
Workspace
├── Workspace Explorer (discovery only)
│   └── local-directory Roots / lazy directories / Parquet candidates
└── recursive Split Tree (maximum two visible leaves in this slice)
    └── Pane (internal layout group)
        ├── Workbench Tab Group
        │   ├── File Tab → one revision-bound Session
        │   └── Run Tab → one successful Run snapshot
        ├── Pane-local Tab Outline
        └── active Tab
            ├── Tab-owned Structural Breadcrumb and route
            └── File structure / Query or one Run's evidence
```

The Workspace Explorer sits outside the Split Tree and owns no open work. A
native folder picker adds a user-authorized local-directory Root. Opaque
process-local references identify Roots, entries, and continuation cursors;
bounded pages discover only directories and regular `.parquet` or `.pq`
candidates. Directory expansion loads on demand. A Root refresh starts a new
discovery generation and invalidates its previous entries and cursors; removing
the Root removes discovery state only and never closes Tabs or Sessions.

Ordinary candidate activation uses **focus or open**: it focuses an open Session
whose canonical path and opening stamp match the candidate's current Revision,
or reads the file into a new Session. Explicit fresh, fresh-to-side, and
Explorer drag-to-Pane actions always create a new Session and File Tab. An
Explorer entry drag is therefore a fresh-read action, while dragging an
existing File or Run Tab is layout-only and performs no native I/O.

Each Pane owns one ordered group of File and Run Tabs and its active Tab. A File
Tab owns one mutable File-or-Query Route, Structural Breadcrumb, and route-local
inline-preview state while binding one revision-bound Inspection Session. A
Run Tab owns one immutable successful `QueryResult` snapshot plus its mutable
Summary/Plans/Results/Arrow Route. The Session owns native identity, Revision,
cached metadata evidence, SQL draft, and Latest successful Run pointer, but no
durable presentation Route.

Structure and Query navigation mutate the File Tab in place. Run evidence
navigation mutates its Run Tab in place. Only a file open or successful query
creates a Tab. The Pane navigation frame visibly separates the 42-pixel Tab row
from the smaller 24-pixel Structural Breadcrumb below it. A Pane-local overflow
Menu lists all of that Pane's File and Run Tabs without creating another Tab
owner or changing drag/reorder semantics.

The accepted page map is hierarchical rather than eight permanent peer tabs.
[ADR-0015](decisions/0015-add-parquet-page-inspection-and-inline-data-preview.md)
extends its Parquet-native depth through physical Page and keeps inline data
preview outside Query/Run ownership:

| Root | Route | Question answered | Evidence |
| --- | --- | --- | --- |
| File | Overview | What file and footer were opened? | Path, Revision identity, rows, size, codecs, index availability, warnings |
| File | Schema / field | What nested fields and physical/logical types exist? | Field tree, repetition, Field ID |
| File | Row Groups / Row Group | How is the file divided? | Paged size, rows, offsets, sorting, index/Bloom coverage, and layered native detail |
| File | Row Group / Column Chunk | How is one Row Group's leaf data encoded? | Paged type, codec, encodings, values, stats, offsets, and three distinct auxiliary-structure states |
| File | Row Group / Column Chunk / Page | What physical Pages make up this Column Chunk? | Paged physical/data-page ordinals, kind, encoding, byte sizes and offsets, value counts, and evidence-qualified row ranges |
| Query | Query | What read-only SQL should execute for this Revision? | Session-local reducer draft, deferred preloaded CodeMirror state, Schema and bounded draft-context completion for `data`, VS Code semantic colors, and attempt error |
| Run Tab | Summary | What completed in this exact successful execution? | Duration, row count, batch count, and evidence entry points |
| Run Tab | Plans / phase / view | What did DataFusion plan and observe? | Four native Plan Artifacts, Map/Profile/Raw, and same-Run Phase Pair |
| Run Tab | Results | What output values can be sampled? | Up to 500 formatted rows plus true total rows |
| Run Tab | Arrow | What did the final output stream look like? | True total batches plus up to 64 batch descriptors |

Each Pane projects its active File or Run Tab's available depth through a Tab
Outline beneath the Workbench Tab Group.
The Outline owns no route or evidence. It exposes only the current Schema-field
ancestor chain, current Row Group, current loaded Column Chunk, and current
physical Page path instead of pretending paged collections were loaded in full.
At narrow Pane widths the same projection opens as an overlay. Deeper navigation
replaces the main content and exposes a Structural Breadcrumb such as
`File / Row Groups / RG 12 / pickup_location / Page 4`. The breadcrumb expresses
route hierarchy, not visit history or native identity across Revisions.

Every Parquet structure route exposes **Query current data**. Its independently
paged inline preview appears below the current structure evidence and remains
owned by that File Tab while scoped to its Inspection Session and Revision. It is inspection data, not a SQL
Execution Run: it has no Run ID or Plan Artifact, does not change Query state,
and never replaces Latest Run. File/Schema collection routes preview logical
file rows, a Schema field projects its leaf columns, Row Group and Column Chunk
routes narrow that scope, and a Page route returns rows only when native evidence
provides a trustworthy Page-to-row range. Dictionary or Index Pages and Data
Pages without such a mapping report preview unavailable instead of presenting
encoded values as rows. Native preview rows retain their Row Group ownership;
the Row Groups collection exposes it as a drillable first column, while an
individual Row Group view omits that redundant column.

Opening through the picker always adds a new Session and File Tab in the
active Pane; it does not replace or deduplicate another Session. Opening the
same path twice is valid. Moving a Tab to another Pane changes only layout.
Opening Latest Revision creates a new Session and File Tab, copies
the source SQL draft and a route that can be resolved in the new Revision, and
copies no Run. If the leaf route is unavailable, the new File Tab falls back to
its nearest valid ancestor. Closing a Tab releases its native Session only when
it was the final File or Run Tab reference.

A successful query replaces only that Session's Latest Run pointer, leaves the
File Tab in Query, and creates a new Run Tab at Summary. A failed query remains
in Query and preserves the prior successful Run and all earlier Run Tabs. Native
execution remains globally serialized, but neither Revision nor Run is shared
between Sessions.

Two visible Panes provide independent side-by-side inspection. Tab drag is a
layout operation, while **Open Latest Revision in New Column** is an explicit
reread. Neither action creates Comparison semantics, linked selection,
synchronized scrolling, alignment, or deltas. Semantic Comparison and the old
Comparison Studio composition are deferred pending real evidence contracts.

Plan Phase Pair remains a focused same-Run presentation inside one Run Tab's
Plans route. ADR-0008's Twin Canvas remains independent from Workspace
splitting and does not infer cross-phase identity.

The repeatable local gate passes: frontend build and 193 frontend tests. The
existing Rust gate records 27 tests, formatting, and
Clippy with warnings denied. Browser Mock inspection passes at `1440 × 920` and
`1080 × 700` in light and dark modes with no console warning or error. File/Run
Tab creation, in-Tab navigation, reorder, cross-Pane movement, second-Pane creation,
and the 42 + 24 pixel navigation frame were exercised in the Browser Mock.
Native file selection and the pre-ADR-0018 GUI workflow received manual
acceptance on 2026-08-04; the File/Run Tab lifecycle still requires its own
native manual recheck.

### Accepted next ownership model — partially implemented

[ADR-0018](decisions/0018-bind-tabs-to-files-and-runs.md) supersedes the
route-specific Page model from ADR-0016/ADR-0017 and the conflicting Page
clauses of ADR-0013. Workspace discovery and Pane-local Outline remain current.
Independent multi-source Query Contexts from ADR-0011/ADR-0013 remain future
work and must preserve the durable File-or-Run Tab identity selected here:

| Information architecture | Status |
| --- | --- |
| File Tabs with in-place File/Query navigation | Implemented and current |
| Immutable successful Run Tabs with in-place evidence navigation | Implemented and current |
| Structure Inspection / Query Analysis separation from ADR-0011 | Accepted, not yet implemented |
| Independent multi-source Query Context and Current Run semantics | Accepted, not yet implemented; visible Tab shape undecided |
| Pane-local Tab Outline over the active Tab from ADR-0014 | Implemented and current |
| Local Workspace Roots and Workspace Explorer from ADR-0014 | Implemented discovery slice over current Tabs |
| Open Sessions with tabless Structure Inspection Panes from ADR-0012 | Superseded before implementation |

The implemented hierarchy that future Query Context work must extend is:

```text
Workspace
├── Workspace Roots / Explorer (discovery and open actions only)
└── Split Tree
    └── Pane
        ├── Workbench Tab Group
        │   ├── File Tab / format-native structure or Query draft
        │   └── Run Tab / one immutable successful execution
        └── active Tab
            ├── Tab Outline (projection of this Tab's hierarchy)
            ├── Structural Breadcrumb
            └── content
```

A Tab is the highest visible work item and lifecycle boundary. Each Pane owns
its Tab order, active Tab, focus, and layout position. Moving a Tab performs no
reread, rebind, or rerun. A File Tab owns one route over a fixed-revision
Session; Open Latest Revision creates another Session and File Tab and leaves
old evidence unchanged. Future Query Context work may introduce a separate
query work item only after defining how it coexists with File and Run Tabs.

An accepted attempt immediately replaces the prior Current Run and freezes its
Run Input and Target Bindings. A planning or execution failure remains visible
as the new Failed Run instead of restoring an earlier success. Editing SQL or
rebinding afterward leaves the Run evidence intact but marks that the current
draft or bindings differ. Client validation that never creates a Run does not
replace the prior Run.

The Run root is its summary or failure page. Plans, Results, and Arrow Batches
appear only when their evidence exists. Results is a leaf with authoritative
totals and a bounded preview; Arrow Batches is a real collection whose total is
kept distinct from retained Batch summaries. Plan Artifacts and Operators are
structural routes, while Map, Profile, Raw, table paging, and sorting remain
display state.

Plan scans may reveal source context only when native evidence provides a typed
`ScanBinding`. That binding resolves to the exact Target Revision captured by
the Run, never to the latest bytes at a path. Raw Plan text, displayed paths,
labels, and operator names must not be parsed to infer the association, and the
UI must not invent Row Group, byte-range, manifest, or page claims that the
typed evidence does not contain.

Source Reveal is weak navigation, not ownership. It focuses a matching exact
Revision File Tab or tries to open one without changing the Run breadcrumb,
moving an existing Tab, substituting latest bytes, or coupling
close lifetimes.

Workspace Roots are typed discovery scopes, not owners of work or evidence.
The implemented Workspace Explorer projects local-directory Roots and bounded
discoverable targets and dispatches open or focus actions; the Pane-local
Workbench Tab Group remains the only visible lifecycle surface. Each Pane's Tab
Outline then projects only its active Tab's hierarchy. Removing a Root never
closes a Tab. A later Query Context may bind exact Revisions discovered
through several Roots and will not belong to one Root.

Browsing several files under a local-directory Root does not make them one
directory-backed Parquet dataset. Dataset membership, partition discovery,
schema reconciliation, and multi-file registration remain deferred.

The recursive Split Tree remains layout only, and ordinary splitting or Tab
movement does not create comparison semantics. The current File/Run Tab
runtime, local Workspace Explorer, single-table `run_query(sessionId, ...)`
flow, implicit `data` binding, and Session-local SQL/Latest Run ownership remain
the implemented product. Independent Query Contexts, multi-table
binding validation, Current Run lifecycle, immutable Run Target Bindings, and
typed `ScanBinding` evidence remain accepted-next. Neither the implemented
Explorer nor the Tab Outline claims those later ownership changes.

## Current user journey

```mermaid
flowchart LR
  R["Authorize local Workspace Root"] --> L["Lazy bounded discovery"]
  L --> A["Focus exact Revision\nor open a File Tab"]
  A --> B["File Tab / native structure"]
  B --> C["Query / SQL draft"]
  C --> D["Fully execute query"]
  D --> E["New Run Tab / Summary"]
  E --> F["Plans / Map, Profile, Raw, Phase Pair"]
  E --> G["Results / bounded preview"]
  E --> H["Arrow / batch summaries"]
  B --> I["Open Latest Revision\nnew independent Session"]
```

Opening another file adds an independent in-memory Inspection Session and File
Tab. Opening Latest Revision also adds a Session and never rewrites the source
File Tab. The native Session retains only its latest successful Execution Run;
each open Run Tab separately retains the bounded frontend snapshot returned for
its execution. Neither Tabs nor Run snapshots persist across process restart.

## Capability map

### Implemented inspection and evidence capabilities in `0.1.0`

- Native macOS file picker for `.parquet` and `.pq`.
- Real Parquet footer parsing and nested schema display.
- Paged Row Group, Column Chunk, and physical Page metadata. Page evidence keeps
  the physical ordinal separate from the optional data-page ordinal and labels
  the evidence source for any derived row range.
- A bounded, independently paged inline current-data preview at every Parquet
  structure level. It remains separate from Query/Run/Plan state and can return
  an explicit unavailable result when Page rows cannot be mapped honestly.
- Footer-declared Column/Offset index and Bloom-filter availability; bounded
  Offset Index locations may be retained to support Page-row mapping.
- Fixed read-only DataFusion table name `data`.
- Complete output drain for total rows, total output batches, and terminal
  metrics.
- Unoptimized logical, optimized logical, planned physical, and executed
  physical Plan Artifacts with explicitly bounded authoritative Raw evidence.
- Versioned typed operator nodes and input edges derived from DataFusion objects,
  with artifact-scoped identity and Map, Profile, and Raw views. Map supports
  non-filtering operator find, keyboard traversal, viewport-derived
  virtualization, 80–120% scale with an explicit Fit Width readability floor,
  captured typed input-edge connectors, selected-path emphasis, and a
  constant-size Captured Projection path navigator for unambiguous tree/forest
  projections. The navigator reuses Artifact-local reveal/selection, preserves
  truncated-Projection labeling, and explicitly withholds a canonical parent
  path for general graphs; those retain the connector-free flattened
  ordered-list fallback. In tree/forest Maps, Find still indexes only typed
  `nativeKind` and `nativeLabel`; a hidden captured match is counted exactly
  once on its nearest visible collapsed ancestor, while the ancestor's own
  match remains direct. Next/Previous reveals the typed captured path before
  selecting a hidden result. A compact leading-edge marker keeps that clue
  visible when a narrow Pane cannot show the full card badge. General graphs
  expose no folding or hidden-match summary, and a truncated Projection reports
  only captured/retained counts, never a native total. No Raw parsing or new
  source seam supplies this presentation. Every selection route uses the same vertical and
  horizontal reveal: nearest scrolling fully exposes a fitting card, while an
  overwide card retains its logical leading edge at an approximately 14-pixel
  gutter. Manual horizontal scrolling remains stable until a selection or
  layout change such as scale, folding, or viewport size requires another
  reveal. An Artifact-local overview rail aggregates visible search results
  into at most 64 bins and adds one viewport plus one selection indicator over
  the current visible Map order; it encodes no topology, hot path, cost, or
  alignment. Each node card previews one preferred exact captured metric
  observation with scope/partition and remaining-observation count. A separately
  captured `output_rows` observation may appear beside it without aggregation;
  exact decimal text is digit-grouped without numeric coercion. Unit preference
  and capture order choose only the primary preview, while Inspector and Profile
  retain the complete captured observations.
  Profile navigates qualified Artifact-local captured
  metric sequences, defaults to Plan order, offers explicit lossless integer
  value ordering where supported, and withholds misleading relative bars when
  the evidence is incomplete or not safely comparable. Single-Artifact Map and
  Profile also share an ephemeral Inspector disclosure: hiding it releases the
  right column or narrow-Pane lower row without remounting the active view.
  Each Artifact independently remembers its exact selected operator across
  Map/Profile/Raw round trips and phase-tab visits while the current Plans
  surface remains mounted; Raw keeps the anchor latent and no cross-Artifact
  match is inferred. Map/Profile/Raw representation choice is likewise
  independently remembered and capability-validated for each Artifact.
  Focusing a Profile sequence with no observation for the selected operator
  moves only a non-selecting active cursor; explicit observation navigation is
  required to replace the anchor. A new Run or leaving Plans clears this
  ephemeral state. Other Map/Profile controls remain view-local. Raw and Phase
  Pair evidence layouts remain separate.
- Same-Execution-Run Plan Phase Pair: choose two distinct Artifacts in Evidence
  Overview, then inspect them in an adjustable Twin Canvas with independent
  selection, Raw state, and collapsible Artifact-local selected-operator
  evidence trays, Captured Projection path navigators, overview rails, and
  selected-node reveal. Evidence Overview and each Twin Canvas panel keep Raw
  capture completeness separate from derived Projection completeness; Map and
  Raw badges plus accessible surface names identify the active evidence source,
  and unsupported Map requests fail closed to Raw. No node alignment, Run
  Metric alignment, or delta is inferred.
- The previously accepted single-Document Workspace shell: zero or one current
  local Parquet Document Tab, a separate latest-Run entry, and one or two
  resizable views over the same shared Document. This is the previous Browser
  Mock-verified baseline and is explicitly superseded by the current Session
  Workspace;
  it is not the current state model.
- A concrete Parquet Detail Inspector that follows the active File Tab route and
  layers file, Row Group, and Column Chunk identity, physical layout,
  statistics, sorting, and distinct Column Index, Offset Index, and Bloom
  availability without inventing generic storage objects.
- An explicit Browser Mock badge on visual-development Plan evidence.
- Bounded result rows, batch summaries, and cell formatting.
- Virtualized large tables and long plan text.
- System/light/dark themes and four accents.
- Typed English catalog and locale-aware formatting seam.
- Reproducible complex Parquet fixture and native Rust tests.

### Implemented File/Run Tab Session Workspace

These capabilities are implemented. Their automated and Browser Mock gates
pass. The real native file-selection and pre-ADR-0018 GUI workflow received
manual acceptance on 2026-08-04; the File/Run Tab lifecycle itself remains a
separate native manual recheck:

- a native registry containing several independent local Parquet Inspection
  Sessions addressed by opaque Session ID;
- a bounded process-local registry of at most eight user-authorized local
  Workspace Roots, addressed with opaque Root, Entry, and Cursor references;
- a discovery-only Workspace Explorer outside the Split Tree, with lazy
  directory pages, Root refresh, continuation loading, and explicit Root
  removal that never closes an Inspection Session;
- ordinary Explorer activation that focuses an already-open exact current
  Revision or opens it, plus fresh, fresh-to-side, and drag-to-Pane actions that
  always read a new independent Session;
- picker-open adds a File Tab and Session instead of replacing an existing
  one, including when the same path or Revision is already open;
- every File Tab owns one File-or-Query Route, Structural Breadcrumb, and
  route-local inline preview while referencing one Session; structure depth
  mutates that Route without creating a Tab;
- every Session owns one Revision, bounded metadata evidence, SQL draft, and
  Latest successful Run pointer;
- every standard evidence Panel, including Plan and Phase Pair, uses one
  state-preserving title disclosure; folding hides rather than unmounts its
  body, while pager, Run, Close, and provenance actions remain independent;
- File and Query destinations inside a File Tab, plus Summary, Plans, Results,
  and Arrow destinations inside one immutable successful Run Tab;
- each Pane's Outline follows only its own active Tab, uses an overlay at narrow
  Pane widths, and expands only the current evidence-backed Schema, Row Group,
  Column Chunk, and Page chain;
- each Pane exposes one ordered group of File and Run Tabs; only opening a file
  or completing a query adds a Tab;
- independently paged, revision-scoped physical Page inventory and inline
  current-data preview that do not create or replace a Latest Run;
- Open Latest Revision creates a new Session for the stored canonical path,
  copies the SQL draft and a newly validated presentation route, and copies no
  Execution Run;
- successful execution replaces only the owning Session's Latest Run pointer,
  leaves the File Tab in Query, and creates a Run Tab at Summary; a failed query
  remains in Query without losing successful evidence or older Run Tabs;
- a recursive Split Tree with at most two visible Panes, Pane-local Workbench
  Tab Groups, Tab move without reread, explicit open-to-right reread, and contraction of an
  empty Pane;
- closing a Tab releases its native Session only after the final File or Run Tab
  reference closes; and
- independent side-by-side inspection with no implicit Comparison, linked
  navigation, or semantic delta.

### Candidate next slice: local safety and evidence depth

These items are candidates, not accepted commitments:

- query cancellation, timeout, and explicit resource budgets;
- native bridge integration and corrupt/large-file tests beyond the tracked,
  reproducible real-file metadata/query fixture;
- dedicated Column Index, Offset Index-location, and Bloom-filter content views,
  plus encoded dictionary/index/Data Page payload inspection beyond the current
  header inventory and logical row preview;
- more precise typed statistics rendering;
- paged lossless reading for native Plan Artifacts that exceed the current
  capture budget;
- evidenced Scan Bindings from plan nodes to storage structures, once native
  provider instrumentation exists;
- Arrow Array/Buffer/validity/offset layout inspection;
- packaging hardening, CSP, identity, signing, and notarization.

### Explicitly deferred

The repository intentionally does not implement these capabilities yet:

- directory-backed datasets assembled from loose files. ADR-0021 separately
  decides that a self-describing table directory, currently Apache Paimon only,
  is one Inspection Target rather than such a dataset;
- remote files, remote sessions, or remote metrics ingestion;
- a third visible Pane, persisted Workspace layout, persisted Tabs, or
  reopening a prior process's Sessions;
- semantic cross-Session Comparison, linked navigation, synchronized scrolling,
  alignment, Comparison Studio, or Derived Comparison Results;
- Run history, persistence, cross-Run or cross-engine semantic comparison,
  export, or reopening;
- authentication, authorization, sharing, or collaboration;
- multiple concurrent queries;
- plugin or extension loading;
- general table/catalog management;
- write SQL, DDL, DML, or file mutation.

Deferral means that the UI may leave visual room for a future concept, but no
stable production interface or compatibility promise exists for it.

## File/Run Tab Session Workspace acceptance criteria

The implemented Session Workspace must keep all of the following true. Current
automated and Browser Mock evidence covers the state model and presentation;
native file selection and the pre-ADR-0018 GUI workflow received manual
acceptance on 2026-08-04. The File/Run Tab lifecycle still needs a dedicated native
manual recheck:

The executable checklist and sign-off record live in
[Local Prototype Acceptance](LOCAL_PROTOTYPE_ACCEPTANCE.md).

- every successful picker-open adds a real revision-bound Session and File Tab
  without replacing or deduplicating existing Sessions;
- each File Tab reaches every File depth and Query through a structural
  breadcrumb without adding another Tab;
- each successful query creates an immutable Run Tab whose Summary, Plans,
  Results, and Arrow destinations do not add Tabs or change older Runs;
- each Pane has one ordered group of File and Run Tabs;
- moving a Tab changes only layout, while Open Latest Revision creates a new
  native Session, copies draft plus a valid route, and copies no Run;
- closing a Tab releases its Session only after the final File or Run Tab reference, and
  an empty Pane contracts;
- old cached evidence remains attributable to its Revision after path mutation,
  while later native I/O still validates the stamp and may reject;
- Row Groups, Column Chunks, and physical Page inventories do not truncate
  collections at a returned-page boundary;
- physical Page inventory and inline current-data windows page independently and
  remain scoped to their owning Session and Revision;
- Page routes distinguish physical `ordinal` from optional `dataPageOrdinal`,
  and an unavailable row mapping never falls back to labeling values as rows;
- inline current-data preview creates no Run or Plan and never replaces Latest
  Run;
- SQL is read-only and runs against `data`;
- a successful query replaces only its Session's Latest Run pointer, leaves its
  File Tab in Query, and opens a new Run Tab at Summary; a failure preserves the
  prior Run and remains in Query;
- query output is fully drained before terminal metrics are shown;
- true totals remain separate from retained preview collections;
- browser mock behavior is explicitly documented and is never accepted as
  native verification evidence;
- large UI collections are paged or virtualized;
- automated checks pass and the native fixture workflow succeeds;
- current limitations remain accurately documented;
- Workspace Root refresh invalidates only that Root's discovery generation,
  while Root removal leaves all open Tabs and revision-bound evidence intact;
- Explorer browsing remains discovery rather than a directory-backed dataset,
  and Browser Mock Explorer data is never accepted as native filesystem
  evidence.

## Decision points

The following decisions should be made only when their milestone begins:

| Decision | Recommended default | Why it is not decided now |
| --- | --- | --- |
| Next deep Parquet view | Dedicated Column/Offset-index and Bloom content, then encoded Page payloads | Physical Page inventory and bounded logical preview are now accepted; real use should determine which remaining evidence has the most leverage |
| Query control | Cooperative cancel plus timeout before arbitrary large-file use | Requires a DataFusion execution and state-lifetime design |
| Large Plan reading | Add an artifact store and cursor protocol only after measured need | The latest-Run prototype currently returns bounded evidence in `run_query` |
| Open Session capacity | Measure retained footer and WebView state, then choose an explicit cap | The Session registry removes the singleton's implicit memory bound but current evidence does not justify a guessed limit |
| Semantic Plan comparison | Add explicit capabilities, anchors, alignments, metric rules, and coverage | Same-Run Phase Pair deliberately provides layout without equivalence claims |
| Directory-backed dataset (loose files) | One logical dataset with explicit file membership | Discovery alone does not define partition membership or schema reconciliation. ADR-0021 does not settle this row; it decides self-describing table directories, whose formats define membership themselves |
| Remote source | Native remote adapter or external collector protocol | Security and deployment topology must be selected together |
| Saved Run | Immutable run snapshot with owning Query Context and Target Bindings | Persistence format should follow proven investigation behavior |
| Distribution license | Explicit owner-selected license | This is a legal decision, not an implementation default |

ADR-0019 has already decided the adjacent persistence question for this
milestone: theme, layout, Tabs, and recent sources remain process-local until a
versioned native restoration and authorization contract is accepted. ADR-0020
likewise records English-only UI copy as the current explicit language scope.
ADR-0021 records that an Apache Paimon table directory is one Inspection Target,
which leaves the loose-file row above open and grants no other table format
eligibility.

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

## Implemented 0.1.0 terminology

The table below describes the current runtime. Accepted-next terminology is
defined separately in `CONTEXT.md`, ADR-0011, ADR-0013, and ADR-0014.

| Term | Meaning in this project |
| --- | --- |
| Inspection Session | One independently opened Target bound once to one Revision; owns cached evidence, SQL draft, Latest Run pointer, and native lifetime until its final File/Run Tab closes, but no durable presentation route |
| File Tab | Stable work item binding one Session; owns one mutable File-or-Query Route and route-local inline preview |
| Run Tab | Stable work item binding one immutable successful `QueryResult` snapshot; owns one mutable Summary/Plans/Results/Arrow Route |
| Pane | Internal Split Tree leaf owning Tab order, active Tab, and layout position |
| File-or-Query Route | File-Tab-local hierarchy beneath File or Query; not visit history or evidence identity |
| Run Route | Run-Tab-local hierarchy beneath Summary, Plans, Results, or Arrow |
| Structural Breadcrumb | Clickable rendering of the active Tab Route's ancestors |
| Target Revision | Non-cryptographic identity derived from canonical path, size, and mtime |
| Latest Run | One Session's most recent successful Execution Run; failed attempts do not replace it |
| Execution Run | The immutable evidence from one independent query execution, bound to its Session's exact Revision |
| Terminal metrics | Metrics read from the exact physical plan after its output stream is fully drained |
| Batch summary | Bounded descriptor of one final output RecordBatch, not an internal operator batch |
| Declared index | Footer metadata says an index/Bloom location exists; its content may still be unloaded |
| Inline data preview | A bounded, potentially lossy data window below one Parquet structure route; not SQL, an Execution Run, a Plan, or an export format |
| Plan Artifact | One immutable engine-native plan representation captured for an Execution Run at one native Plan Phase |
| Plan Projection | A replaceable, versioned structure derived from a Plan Artifact for visualization and navigation |
| Plan Phase Pair | Ephemeral Evidence Overview → Twin Canvas presentation of two distinct Plan Artifacts from the same Execution Run; not a semantic diff |
| Workspace Root | Process-local typed discovery scope over one user-authorized local directory; owns no Tab, Session, Revision, Run, route, or evidence |
| Workspace Explorer | Projection of Roots and bounded discoverable targets that dispatches focus/open/fresh actions; not an Open Tabs list |
| Tab Outline | Pane-local projection of the active Tab's structural hierarchy; owns no Tab, Route, or evidence |

### Accepted-next terminology — not yet implemented

| Term | Meaning in the accepted next model |
| --- | --- |
| Query Context | Owner of SQL, explicit exact-revision Table Bindings, and at most one Current Run |
| Current Run | Sole accepted Run retained by a Query Context, including Running, Completed, or Failed |
| Run Input | Immutable SQL, options, and Target Bindings frozen when a Run is accepted |
| Source Reveal | Weak typed navigation from a Plan Scan Binding to its exact Run Revision; never cross-Tab ownership |

## Related documents

- [Domain glossary](../CONTEXT.md)
- [Architecture](ARCHITECTURE.md)
- [Frontend optimization map](FRONTEND_OPTIMIZATION_MAP.md)
- [Prototype governance](PROTOTYPE_GOVERNANCE.md)
- [Architecture decision records](../DESIGN_DECISION.md)
- [Security Policy](../SECURITY.md)
- [Contributing](../CONTRIBUTING.md)
