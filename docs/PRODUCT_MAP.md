# Product Map

Prisena is a macOS data engineering application under development. Its current
supported workflow is local Parquet inspection, read-only SQL and Parquet
test-data generation. This page describes the product as of 2026-09-27; the
[Architecture](ARCHITECTURE.md) page describes its implementation boundaries,
and `docs/SIMPLIFICATION_PLAN.md` tracks the [ADR-0155](decisions/0155-simplify-to-one-format-generic-plugin-path.md)
phases that are still changing the plugin path, Query and governance.

The earlier accumulated product map, historical acceptance criteria and
superseded proposals — including every mention of ORC, Avro, CSV-as-a-format,
Paimon, Iceberg, Delta Lake and Hudi, which ADR-0155 removed from the tree on
2026-09-26 — are preserved in the [pre-consolidation archive](research/product-map-pre-sdk-consolidation-20260926.md)
and on the Git branch `archive/v1-formats-20260926`. Dated evidence belongs to
its recorded build and workflow, not every later build.

On 2026-10-21 the owner authorized new local read-only ORC and Avro OCF
development plugins through the generic path
([ADR-0184](decisions/0184-reintroduce-orc-and-avro-through-generic-plugins.md)).
The [execution plan](FORMAT_REINTRODUCTION_PLAN.md) tracks their staged work.
ORC inspection, bounded Preview and guarded read-only Query are implemented
in its development selection. Row Index/Bloom Stream details and raw vectors
also use bounded generic pages. Avro OCF provides bounded Header, Writer
Schema and Data Block inspection, stored/decoded Bytes, Preview and Query.
The plan records completed local development acceptance, tested revisions and
remaining verification/release limits.
The default product remains Parquet.

Delta/Iceberg ordinary local factories implement finite same-Open row closure,
generic Document Rows, registered read-only SQL and actual central-Task
Preview. Original-account encoding W and source-free result ownership stay
separate from physical source W. Compiler/frontend components at661 are
complete with explicit source-equivalence bindings. Scoped finite local
read-only native verification completes at f985, and the full feature matrix
passes by explicit source composition; final PR review/publication remains pending. The [current table status](TABLE_FORMAT_PLUGIN_PLAN.md#current-integration-status--2026-10-27)
owns exact supported profiles, unavailable detail and remaining acceptance.


On 2026-10-26 the owner requested a local read-only Hudi development plugin
through the current generic path
([ADR-0213](decisions/0213-reintroduce-local-read-only-hudi-plugin.md)).
The [Hudi execution plan](HUDI_PLUGIN_PLAN.md) separates Open/metadata,
COW snapshot Preview/SQL, MOR merging and fresh integrated acceptance.
Current development source declares Open, Data Preview and read-only Query.
Open presents literal local `hoodie.properties`, bounded active filename/raw
pages and a frozen held-member recipe for the narrow v6 COW profile; it reads
no Parquet rows. Candidate Preview/SQL validate the actual latest captured
schema and checked physical subset for each operation. A nonempty recipe page
offers a Rows block without inferred columns or total; empty or unsupported
recipes refuse row operations. Current c0/f7 qualification is recorded in [the source record](research/hudi-mainf7-integration-verification-20261028.md); the finite local v6 COW/MOR scope has passed automated checks, native acceptance and final scoped review.
The [prior main66f checkpoint](research/hudi-cow-mor-integration-verification-20261028.md) retains its752c/83 execution, source and artifact labels.


The MOR source connects candidate Open, original-P metadata/schema admission
and a full original-W typed-delete/legacy-overwrite snapshot to the same
Preview/SQL factory. Complete input selection precedes every original output
row. Native source213 update/delete/cancel/revision/retention/normal-Quit checks
and the narrower94 delta retain their separate source/artifact labels.

Inspection adds paged COW declarations/observations and a latest declared
logical-schema TreeTable with original Raw links. Existing generic blocks and
one bounded whole-result encoder serve these pages. The 375 real Worker
recordings have independent audit0; exact scopes and remaining gates are in
[the source record](research/hudi-cow-mor-integration-verification-20261028.md).
The active metadata-only native qualification at `4fc02769`
([record](research/hudi-active-metadata-native-verification-20261027.md)) and older
properties-only `c64fb874` qualification
([record](research/hudi-properties-native-verification-20261026.md)) keep their
original scopes. Neither qualifies the COW row candidate. Writes, Generate,
remote stores, catalogs and default inclusion are deferred.

On 2026-10-22 the owner approved local read-only Delta Lake and Iceberg
development plugins through the same generic path
([ADR-0188](decisions/0188-reintroduce-local-delta-and-iceberg-generic-plugins.md)).
Delta has accepted bounded metadata with JSON and checked checkpoint replay. Its [ordinary row source candidate](research/delta-ordinary-row-factory-source-20261026.md) now declares finite Preview/SQL and a genuine Rows Document through the existing checked source; its finite ordinary local workflow now has scoped native verification at f985; the feature matrix passes by explicit source composition; final review/publication remains pending. Earlier Iceberg native acceptance covers the intermediate selected-JSON slice.
Its normal factory source now selects current-Snapshot list/manifest metadata
for its supported V1/V2 profiles, with explicit Null/raw-Deflate admission and
labelled unqualified-V1/V2 JSON compatibility. Other compiled codecs still
refuse without fallback; exact component reuse and a new f985 App/Worker chain are recorded separately.
That ordinary-Open path has scoped f985 native verification with its recorded
component/App/closed-Worker bindings. The feature matrix passes by explicit source composition; final PR review/publication remains open. Historical JSON
automated checks on main6fa21acf passed at984db983 and confined/functional native
checks at paired source305cd0f5. A separate third cohort at that pair passes
native400×270 presentation and normal cleanup. Fresh37454827/main638 also
passes a new paired build, confined Parquet7/Iceberg2 and scoped selected-JSON/
Parquet native smoke. The earlier full/minimum observations keep their source
bindings. Captured raw
windows keep at most 8 KiB of original source as UTF-8 JSON or explicitly
labelled continuous hex of at most 16 KiB, preserving source offsets and UTF-8
boundaries. The [scoped native record](research/iceberg-json-native-verification-20261024.md)
records all three themes, source-change behavior, Parquet regression and normal
File/Run/FD/Quit cleanup and the separately completed native400×270 cohort.
Historical automated runs keep their original bindings. Manifest metadata
interpretation and delete/Preview/SQL paths are implemented on finite profiles;
the finite f985 native workflow is complete, with passing feature-matrix composition and final review/publication still open. Historical CDF rows, table-member
Page/Bytes/physical Preview, ORC/Avro child details and out-of-profile row
families remain explicitly unavailable. The
[checkpoint metadata native acceptance](research/delta-checkpoint-native-acceptance-20261022.md)
is source-bound. The [migration plan](TABLE_FORMAT_PLUGIN_PLAN.md) distinguishes
these historical checkpoints from the completed finite f985 ordinary local
workflow. The feature matrix passes by explicit source composition;
independent final review and publication remain pending. Remote stores, catalogs, Generate and default inclusion are deferred.

An earlier Delta checked-source checkpoint had a contiguous-
JSON slice for up to64 original commits,32KiB aggregate logs and16 final active
Adds with the same flat schema/nullable String partition/NoDV profile. It uses
real original Add version/physical-line provenance and the current metadata/
Version; that initial checkpoint enabled no declared rows or Some profile.
The current ordinary implementation and its Some callbacks are recorded above.
Checkpoint/DV/mapping/evolution and full P4 were still outstanding at that
historical checkpoint. Current finite support and remaining unsupported families
are recorded in the [migration ledger](TABLE_FORMAT_PLUGIN_PLAN.md); the feature
matrix passes by explicit source composition, with final review/publication pending.

The owner-approved DuckDB development scope now includes Host-leased catalog
inspection, selected-table Preview and schema-qualified multi-table SQL in the
shared DataFusion service. [ADR-0218](decisions/0218-select-bundled-duckdb-with-explicit-native-resource-boundary.md)
accepts only its named local native C++ funding exception after final
`cf2f1997b94702d893e80ba73150305c37620d65` gates. The [source-bound record](research/duckdb-local-readonly-development-verification-20261027.md) distinguishes actual
`5f7b5c47` signed ARM rows/lifetimes/appearances/Quit from current `cf2f1997`
automation and the older `b99d1001` metadata run. Managed P/W, raw alias payment,
source guards and real Job account-zero remain mandatory. Whole base tables
must have supported primitive columns and no generated expression; views are
unbound metadata. Native heap/RSS/read volume, hard native-call deadlines,
Intel runtime, native macOS 26 execution and release/product promotion remain
unqualified. Parquet is the default; DuckDB writes/Generate/remote sources and
arbitrary native SQL are outside scope. The [plan](DUCKDB_PLUGIN_PLAN.md)
retains all historical stages and nonpasses. Recording/consumer publication is
a separate presentation slice.

## Product focus

On 2026-10-26 the owner authorized a new local read-only Paimon development
plugin ([ADR-0214](decisions/0214-reintroduce-local-read-only-paimon-plugin.md)).
The [Paimon plan](PAIMON_PLUGIN_PLAN.md) tracks bounded inspection and
Snapshot-correct Preview/SQL, including primary-key merge/delete targets.
Metadata-only and append-only stages are intermediate. Writing, remote access,
catalogs and default-product inclusion remain outside that work. Its pure metadata protocols and current
official-writer fixture/identity comparisons are implemented under
[ADR-0215](decisions/0215-use-bounded-paimon-metadata-protocols-and-static-zstd.md);
`paimon-development.json` selects Open, Metadata Preview, finite logical Data
Preview (whose append rows name their data files, and each held append file's
page reads its own rows, 2026-10-29) and Query through five Functions. A sixth, `paimon.physical`, draws a
held data file's Parquet footer pages (ADR-0233, 2026-10-28); it has Rust, Host
and spawned confined checks but no native acceptance. Metadata has [fresh scoped native acceptance](research/paimon-metadata-main-integration-acceptance-20261026.md)
at `2af3261e`. The finite append reader has component/source-constructor, actual
confined Worker and [paired native Query acceptance](research/paimon-append-query-native-acceptance-20261027.md)
at `ed2a1203`, including source refusal, cancellation/recovery and resource
retirement. Its [guide](../plugins/formats/paimon/native/README.md) owns the finite
profile and explicit row refusals. Normal `create()` now selects finite append
or PK admission from the captured Schema. The finite MOR profile includes typed
partition groups, one BIGINT user sequence and admitted field-ID mappings; DV is
restricted to unpartitioned/internal-sequence/same-Schema files with no active L0.
The [current source-bound record](research/paimon-production-pk-query-verification-20261027.md#ordinary-preview-and-current-main-verification--2026-10-27)
separates the14-gate `78af00ae`/`ade0edb7` Rust composition, wire checks and
ordinary confined results from [paired native acceptance](research/paimon-finite-local-read-only-native-acceptance-20261027.md)
at `4719ae70`. The listed finite P4/P5/P6 local development scope is complete,
including the512 MiB/K1 Preview operational profile, one thread/partition and
batch256, source refusal/recovery and Session/Run/FD/Quit lifecycle. Unsupported
profiles remain explicit metadata-only shortfalls. This does not extend to
remote stores, writes, catalogs, RSS guarantees or release distribution.
Parquet remains the only default product, and no official Paimon
core/provider is selected as an application dependency.

Help a technically experienced data engineer answer three questions without
switching between command-line tools:

1. What structure and metadata does this Parquet file declare at its bound Revision?
2. What did the Query engine plan and execute for this SQL?
3. What bounded result and Arrow evidence did that successful execution produce?

Parquet is the default product's only format. The default application uses
the complete `parquet` plugin, the only Parquet plugin; explicit
[build configurations](../build-configs) add development selections. CSV is a
development format selected by `build-configs/csv-development.json`: the first
plugin presented through the generic Inspection Document path, with no
frontend code of its own. It opens one local `.csv` or `.tsv` file under the
`csv-standard-v1` contract with a detected delimiter and an inferred schema,
shows Overview, Schema and Sample rows pages, reads a rows window only on
request and runs read-only SQL. It offers no Generate, is not part of the
default product and has no recorded native UI acceptance.

Remote S3-compatible Connections and a contained Parquet reader exist, but
remote release and distribution remain separate unaccepted gates. The product
assumes one trusted local user; it is not a multi-user service or a
hostile-code sandbox.

## Current user journey

```mermaid
flowchart LR
  Open["Native file picker or Workspace Explorer"] --> File["Revision-bound File Tab"]
  File --> Structure["Overview / Schema / Row Groups / Column Chunks / Pages"]
  Structure --> Preview["Bounded data Preview"]
  Structure --> Inspect["Page detail, read as a Page opens"]
  File --> Query["SQL draft against data and its metadata tables"]
  Query --> Run["One Run Tab per accepted Run"]
  Run --> Evidence["Summary / offered Plans / Results / Arrow"]
  File --> Latest["Open Latest: new Session and File Tab"]
  Generate["TPC-H test-data generation"] --> Output["New local output tree"]
  Output --> Open
```

A picker-open creates an independent File Tab and Inspection Session. Ordinary
Explorer activation focuses an already-open exact Revision, gives a live
Session that only Run Tabs still reference its File Tab back, or opens a new
one; explicit fresh actions always open a new Session. A Workspace Root is bounded
source discovery, not a dataset or owner of the resulting Tabs. Selecting a
second local or remote path opens another owning Window or focuses its existing
owner. Closing or refreshing the Root leaves open work intact.

Local/S3 discovery now uses the bounded Storage Browser exclusively (WP-L).
The former entry-listing/recognition/Open commands and Explorer fallback are
removed. The original selected Root descriptor and mounted S3 AccessLease stay
native and shared with the Browser handoff; HDFS/SFTP/FTPS retain explicit
protocol opt-in and their separate source/native gates.

## Inspection and query evidence

| Surface | Current behavior | Evidence boundary |
| --- | --- | --- |
| Overview and structure | The Parquet Inspection Document: Overview, Schema and schema fields, Row Groups, Row Group, Column Chunk and physical Page pages, linked and listed lazily in the Outline, with bounded table windows. Every layer page opens with its figures, then one picture of its parts, then its details ([ADR-0177](decisions/0177-open-every-layer-page-with-figures-a-picture-then-details.md)): the Row Groups listing states how its Row Groups are sized (median rows and stored bytes with their least and most, page-index coverage, declared sort orders) over every Row Group's stored bytes in file order; a Row Group and a Column Chunk state their rows or values, chunks or nulls, physical Pages and stored bytes over their Structure overview; a physical Page states its rows, values, nulls and stored bytes over where its bytes go. Every level states stored and decoded sizes: a Compressed figure reads "of {uncompressed} uncompressed · {ratio}×", the Row Groups and Column Chunks tables list Compressed, Uncompressed and Ratio, and the Row Group, Column Chunk and Page layout facts state all three | Open-time captured structure projected as pages; navigation does not recapture the file. The Worker states the byte counts and ratio as typed values (`detailParts`); the Workbench formats them |
| Schema column catalog | The Parquet Schema page is a disclosable, sortable, filterable tree-table with one row per schema node: types with their family marks, repetition, field id, def/rep levels and column ordinal, then what the node's leaves store across every Row Group — codec (`mixed` when Row Groups disagree), every encoding, compressed and uncompressed bytes, ratio, values, nulls, Row Groups and Column Index/Offset Index/Bloom filter presence (all, some, none) — with groups rolling up their leaves, under the schema's shape figures and each leaf's stored bytes drawn largest first. Each row opens a field page: storage figures, a picture of a leaf's Column Chunk in every Row Group or a group's member leaves, declaration, a storage summary, and a leaf's Column Chunk in every Row Group (linked to the Row Group and Column Chunk pages) or a group's Members. The CSV Schema page is a flat tree-table of the inferred columns | Folded once per Session from the retained footer's Column Chunk facts (no source read); nulls are summed only when every chunk reports them, otherwise stated as absent with a warning; physical Page counts are not part of the catalog. A table stops at 4,096 rows or 1.5 MiB of rows with a warning; the Outline lists every field |
| Quick Look | The Parquet plugin's custom block, titled Structure overview, on the Overview, Row Group and Column Chunk pages: retained structural measurements with drills to the same pages; on the Overview it first draws the file's layout, its byte regions to scale and the references that locate them | A projection of captured evidence, not a new scan or independent lifetime |
| Data Preview | One replaceable, page-local File-Tab window in the Preview Tool, read from the current page's rows on an explicit action; per-row Row Group, Page and Page-row annotations beside the rows (Parquet), or a Hudi COW file slice's rows with each row's base file, which opens that file's footer page, or a Paimon append table's rows with each row's data file, which opens that file's page, where its own rows are offered. While the Session's own Query runs its reads are disabled with the reason | Bounded live rows; positions are annotations, never logical rows; no Query Run, Plan or Run fallback |
| Page detail | A physical Page's own page completes itself with its detail read ([ADR-0160](decisions/0160-read-a-pages-detail-when-it-opens.md)): header facts in the Properties Tool, a preview of the Page's first 64 bytes, decompressed layout and value provenance on the page, and decoded physical entries in the Physical entries Tool | Read from the source when a local Page is shown, and on the page's Read for a remote one; the Page's retained facts stay if it fails; physical positions are not logical rows or inferred byte spans |
| Page bytes | The Page's Bytes page ([ADR-0178](decisions/0178-browse-a-pages-complete-bytes-in-fixed-windows.md)), opened from its preview or its Bytes read and filling its pane as the Query editor does: its complete bytes on disk from the header through the stored payload, in Page or file offsets, and for a compressed Page its decompressed payload in payload offsets, as hexadecimal or binary with ASCII, as many bytes a row as the width allows; a strip and legend of its parts, each in its own hue; a go-to offset; one byte or a span selected by pressing bytes (a click, then Shift- or ⌘-click; a press dragged across them, scrolling the grid when held past its edge; Shift and the arrow keys; ⌘A), a legend entry selecting its part. The Selected bytes Tool, in the bottom Panel by default, states the selection's offsets and length, one byte in each base or a span's hexadecimal and UTF-8 text, the little-endian numbers exactly its length holds (1, 2, 4 or 8 bytes, or exactly one varint), the header field that holds it with every field of the header, each selecting its bytes, and its parts' decoded facts | 16 KiB windows read as the reader browses, at most 32 held; readings and text only for selections of at most 64 bytes; a payload decoded only within the 8 MiB limit; fields only for the header and only from the bytes the detail read checked; no per-value byte spans, copy, big-endian readings, numbers of other lengths, byte-range input or editing |
| Query | The editor page: read-only DataFusion SQL against the fixed table `data`, bound to the Session's exact source Revision, and against the metadata tables a plugin registers beside it (Parquet: `row_groups`, `column_chunks`, `pages`, built from the retained structure with no read of the file; a row-admitted Delta table: `files`, `tombstones`, `history`, from the retained log; a row-admitted Paimon table: `snapshots`, `schemas`, `manifests`, `files`, from the retained recipe; a row-admitted Hudi table: `timeline`, `properties`, `files`, from the retained capture, with `data`'s columns offered from its declared schema; all paid from the Query's own planning budget, ADR-0234); completion offers each table's columns and a Run names the tables it read. A "Collect metrics" checkbox beside Run (on for a new file, kept per Session) and one line for the Current Run: its state, Go to Run N, "SQL changed since Run N" and the Runs menu (every open Run and the 100 most recently closed, each with Use this SQL) | One unfinished Query per Session: while the Current Run waits or runs, Run is its Cancel. A submission refused before the Worker accepts it is not a Run and says why beside Run. Successful execution drains the output stream. With metrics off the Run keeps its Results and all four plan phases, the Executed one without runtime metrics |
| Run | One Run Tab per accepted Run, opened at acceptance with its queued or running page and Cancel, then its own outcome: a succeeded Run's immutable producer-owned evidence — Results (Rows, or Batches: the retained batch summaries under the batch total) in the bottom Panel, and Plan (one delivered phase) or Profile (Operators, Observations) in the editor — chosen by its evidence controls or the Outline, each address a Back/Forward position and the chosen view carrying to the next Run. Results reveals its Tool and stays active while the Dock shows it, with Plan or Profile still central; a failed Run's typed failure (`workerLost` when its Worker stopped before its claim began); a canceled Run's note. A failed or canceled Run that left Run Evidence ([ADR-0181](decisions/0181-deliver-a-runs-complete-metric-evidence-to-the-workbench.md)) offers its Plan and Profile, and its Results say it has no rows. The Capture Outcome is one word in the head (partial metrics, metrics not kept), `partial · N`, `not kept` or `off` on Profile's Tab, and its reason once in Profile. Its Properties state the file it read with its Revision and access, the bounds that held its Results back, its Table Bindings, resource reservation and engine settings. Every Run page has Edit SQL, and Use this SQL while the editor differs | Authoritative totals stay distinct from bounded captured rows/batches and unavailable evidence; Batches without retained summaries is unavailable and says why. Plan and Profile read the Run's Run Evidence segment, every observation of every Operator Instance with no per-node cap. Profile ([#655](https://github.com/prisena/prisena/issues/655)) has two views: Operators — the executed tree with each operator's share of the Run's summed engine `elapsed_compute` summaries, opening on the hottest, and an inspector of its engine summaries with one real observation per partition (heat cells for a labelled metric) — and Observations, one virtualized table of every observation with search, facets, three toggles and four orders; each has one toggle between its folded overview and everything, kept by the Run Tab. Plan and Profile lead to each other with the same Operator Instance selected, and a Map past its node limit or a cut Raw text says what it left out and points to Profile. A delivery interrupted after the Results decoded keeps the Results and the phases that arrived whole (`3 of 4`) and no metrics. Evidence never fails a Run and never passes the Worker's staged evidence ([ADR-0183](decisions/0183-hold-a-runs-staged-evidence-to-its-limit.md)): a plan phase the plan phases' 16 MiB or the staged evidence cannot hold is not kept and Plan names it and the bound once, staged evidence too full for the metrics keeps the plan phases alone, and a Run it admits nothing of keeps its Results with no segment; Staged evidence stays at least 16 MiB above the metrics budget for one Run, so an empty pool always holds a Run at its full budget. Run numbers are assigned at acceptance and never reused; closing a Run Tab releases its evidence and keeps its record, and the Tab is not reopened |
| Plans | Native artifacts, one phase at a time on the Run page as Map or Raw, the selected operator's quick look (kind, label, attributes with output schema, summary metrics, ways to Profile and its Raw line) in the Plan operator Tool in the right Side Bar, and same-Run Phase Pair presentation keeping its quick look on each side | Optional evidence is labelled; raw text does not establish scan bindings or semantic comparison, and locating an operator's Raw line reads only its label |
| Inspection Document (every plugin) | Outline and pages of typed blocks from the plugin's Open; retained pages projected on navigation, live pages only on the link or Read that asks for them; `rows` windows read on an explicit action and paged, except that the Preview Tool reads the page it shows while the reader sees it on a local source (ADR-0179). While the Session's own Query holds its Worker lane, live-read actions (Read rows, Read into Preview, a page's Read or Read detail, links to live pages) are drawn disabled with "Waits for the running Query on this Session", and a read that still arrives is refused with that typed reason where it was asked for | Retained pages are projections of the Open's evidence and never wait; only a live page or a rows window reads the source; a refusal makes no native call; the Browser Mock replays recorded Worker responses |

Every accepted Run, succeeded, failed or canceled, has its own Run Tab and
number; later Runs do not rewrite older Run Tabs. Acceptance shows the new Run
only if no newer navigation superseded the initiating browsing intent. Closing
a queued or running Run's Tab cancels the Run after a confirmation; batch
closes skip it and pinned Runs. A Run Tab can be pinned in place; its pin
follows Pane and Editor Window moves, and its Unpin button replaces the close
button. Explicit Close still closes it. Every plugin's Run
uses the shared Run page; a Run offers Batches, a plan phase and Profile only
when its own evidence retained them.

The Query editor keeps three visible SQL lines and one Current Run line in
the minimum Window with the Tool Panel closed. Its own page size controls
what gives way, in #659's order and without clipping: below 576px the
binding text, and Run's and Cancel's words, which leave their marks (Cancel's
is a stop square); below 320px the heading and the full metrics label, and
the Runs menu keeps its count. The Current Run line drops its duration, its
name while Go to Run N carries it, then words for icons, but never its state,
and its status always names the Run. A refusal moves into the run line
wherever the full alert would not fit, and a scrolled page keeps its header
with Run and Cancel in view. Run/Cancel and the checkbox stay available;
full binding and refusal details have keyboard-accessible help. A still
shorter Pane scrolls the page and remembers its position.

A Run's page gives way by its own size too, sharing the editor page's 576px
and 240px (#651, #659 D3, #656 scenario 37). Its head line never wraps: the
duration, the capture word, the state's word (its light stays), the name and
last Use this SQL leave it in that order and only as far as they must, each
kept in the status's words and hover, on Profile's Tab or the Run Tab, or in
the Run Tab's menu, the Query menu and the Runs menu; below 576px Cancel shows
its stop mark, and Edit SQL never goes. Below 240px of height a page with
evidence gives its head and SQL to the evidence and sets its actions beside
the evidence Tabs, which drop their counts below 576px (below 380px on a tall
page) and their marks below 300px; at 400×270 with the editor's SQL changed,
Use this SQL leaves that row, and a step taken before it, such as the marks,
comes back where it fits again. Each view keeps one compact toolbar row there, Profile a
240px surface and Plan's Map and Raw theirs, scrolling inside the view; a
toolbar that cannot hold its controls scrolls in its own strip, fading where
more lies beyond. A failed or canceled Run's reason scrolls its short page
under its stuck Tabs and actions. Nothing wraps and no word is cut at
400×270, beside both Side Bars at 980×680, or in a split down to the 218px
narrowest Editor Group.

Keys reach the same Query actions as the buttons ([#658](https://github.com/prisena/prisena/issues/658)):
⌘↩ runs from the editor page, inside the SQL editor too (it no longer inserts
a line), and does nothing on a Run page or while the Session's Run waits or
runs; ⌘. cancels the editor page's queued or running Current Run, or a queued
or running Run page's Run; ⌘1–⌘3 show a delivered Run's Results, Plan and
Profile, as its page's evidence Tabs do; ⌘F and / focus the shown view's own
search: the Plan Map's, or Profile's Operators or Observations search.
Keys yield to IME composition and to a component that handled them; an open
dialog, menu or popover — the SQL editor's completion list too, while it is
in view — takes them and the Query menu's entries, ⌘. closing it as Escape;
the first ⌘↩ or Run closes the completion list and the next runs, a word
typed out in full leaves no list open unless an option goes on from it or
quotes it (a column `Open` as `"Open"`), and
Back/Forward keep working with the list open. The macOS Query
menu lists the same commands with Edit SQL and Use this SQL, enabled or greyed
by the frontmost window's active Tab; keys act in the window they are pressed
in. Run, Cancel and the Run page's evidence Tabs name their key in hover and
`aria-keyshortcuts`. Profile's view choice and its two toggles have no keys
(#658 Q4).

New Run Tabs open after their file's last Run Tab in the editor's Pane,
or immediately after the File Tab when there is none; after Reopen the
replaced Session's Runs count as the file's, so its Runs stay in number
order. A Run Tab's context
menu offers counted batch closes for other Runs, Runs to the right, or
failed/canceled Runs of that Session in that Pane; the editor's Runs menu offers failed/canceled
and all Run Tab closes across the Session's Panes and Editor Windows, kept in
view at the foot of its scrolling list. Counts
and targets are captured when the menu opens; zero-count actions stay disabled,
queued/running and pinned Runs are left and named in the hover and accessible
description, by the same rule in both menus, and eligibility
is rechecked when closing. Each closed Tab releases its evidence and leaves
its record; batches ask no confirmation and cannot be undone. There is no
automatic closing or total limit on open Run Tabs. The strip stays on one
scrollable row with compact inactive Run N titles, each as wide as its number
needs, and full SQL in hover; the Runs menu reaches every open Run.

Open Latest and Reopen create a new Session/File Tab carrying the draft and the
metrics checkbox, with an empty Runs menu; after Reopen, the old Run page's
Edit SQL and Use this SQL reach the new editor. The previous Revision and Run
provenance remain unchanged. Revision witnesses are not file copies or universal
content hashes, so retained structure can stay readable when later live reads
fail because the source changed.

## Workbench and windows

A Window owns its Workspace, Tabs, Sessions, discovery Root and per-Window drafts.
File and Run Tabs sit in Pane-local groups arranged by a recursive directional
Split Tree. Moving a Tab, splitting a Pane or detaching an Editor Window is a
layout operation: it does not reread the source, create a Session or rerun SQL.
An Editor Window presents its existing owner's work; it is not another Workspace.
Closing it closes its Tabs as their own Close would; a Tab that cannot close
then, such as a queued or running Run's Tab (neither asked about nor
canceled), returns to the main window. Dragging a
Tab out or Move All Tabs Back to Main Window keeps it (ADR-0172).

Back/Forward shares at most 50 Tab/page positions across that Workspace's
windows. It follows existing Tabs to their current window, skips unavailable
locations and restores the latest main-content scroll position. It neither
reopens sources nor replays Query, Generate, Preview or live detail reads.
Controls, keyboard shortcuts and mouse side buttons share one owner controller;
the [acceptance report](research/navigation-implementation-acceptance-20260930.md)
distinguishes tested behavior from outstanding native cases.

Eight fixed Tool Views project the active context:

- Explorer discovers sources; Outline projects the active Tab's bounded
  address tree, for a Run Tab its page's addresses.
- File context exposes Properties and Preview; explicit matching physical
  detail additionally exposes Physical entries, and a page's Bytes page
  Selected bytes.
- Run context exposes Properties, whose subject is the active immutable Run,
  and Run Results after delivery. Results opens its Tool and shows an active
  state while the Dock shows it, with Plan or Profile still in the editor.
  A central single-phase Plan Map exposes Plan operator, and an operator selection reveals
  that Tool. Both Tools read the active Run Tab's retained evidence.

Tool placement, region visibility, Bottom Panel alignment/maximize and Editor
layout are presentation state. Breadcrumbs and structural quick navigation remain
inside their owning Tab. Tools do not create source authority or another evidence
owner. The UI has light, dark and system appearance and currently English copy.

The Outline stands under the Explorer on the left by default, Properties and
Plan operator read in the Secondary Side Bar, and the bottom Panel holds
Preview, Physical entries, Selected bytes and Run Results. Every boundary — Side Bars, the Panel, the
Views stacked in a Side Bar, Editor Splits, the data Tools' metadata rail,
the Plan's Phase Pair and the Settings window — drags freely down to its
minimum and up to what the window can give, and windows go down to 400×270. A restart keeps the Tool
Dock layout, including each stacked View's height, the main window's position
and size, and the reader's presentation choices — the Quick Look's colour, range and numbers, the
Plan's view and its map's zoom and Fit width, the metric profile's order, the data Tools' metadata
rail and columns, and the Bytes page's Hex or Binary and offsets — in
the Workbench State Document and AppKit's frame autosave (ADR-0173). A layout remembered before
the Selected bytes Tool existed keeps its arrangement, with that Tool beside Physical entries
(ADR-0178); an earlier layout gains Run Results and Plan operator while
keeping its other choices. The empty startup Welcome
opens with every Region closed; the first Tab restores them. Editor layout,
open Tabs, Sessions and Runs remain process-local.

## Generation

The Data generator creates new Parquet TPC-H outputs — the only writer compiled
into the default application. It offers selected tables, scale and Parquet
writer controls, plus a native-authorized local parent and new child-folder
name. A remote Workspace still requires a local output destination. Accepted
work freezes its options, output intent and producer.

Each owning Window may have one unfinished Generation Request; independent
Windows/plugins can overlap subject to plugin resource capacities. The Generation
Tab shows actual phases/counters and output disposition rather than a fabricated
percentage or ETA. Closing the Tab does not cancel the task; Cancel or owner
teardown follows the cancellation/drain contract.

All selected outputs publish together only after complete validation, without
overwriting an existing destination. Failed/canceled work does not publish a
partial batch; Worker loss can leave an explicit unknown disposition. Published
files are user-owned. Open uses an ordinary new File Session; Reveal/Open actions
belong to the Window's current received output binding, so a later batch can
make an older Tab's actions unavailable without changing its retained evidence.

Generating files does not provide write SQL, mutate an opened table or create a
multi-table Query Context. See [Data Generator](DATA_GENERATOR.md) for the
Parquet writer's controls and output semantics.

## Plugins, defaults and recovery

| Plugin | Capabilities | Product role |
| --- | --- | --- |
| `parquet` | Open, Metadata Preview, Data Preview, Query, Generate | Default implementation |
| `csv` | Open, Metadata Preview, Data Preview, Query | Development only (`csv-development.json`); no frontend module |
| `orc` | Open, Metadata Preview, Data Preview, Query, Stream/index detail and Bytes | Local read-only development (`orc-development.json`); no frontend module |
| `avro` | Open, Metadata Preview, Data Preview, Query, Block Bytes/detail | Local read-only OCF development (`avro-development.json`); no frontend module |
| `hudi` | Open, held base-file Parquet footer pages, finite COW/MOR Preview (and each COW file slice's own rows, 2026-10-28) and read-only Query | `hudi-development.json`; the footer pages (2026-10-28) have Rust, Host and confined checks only; per-operation source/schema/physical/funding admission. [Currentc0/f7 qualification](research/hudi-mainf7-integration-verification-20261028.md) has passed current checks and scoped final review; prior752c/83 acceptance stays separate. Writes/Generate/unlisted profiles remain unavailable |
| `delta` | Bounded JSON/checkpoint metadata, finite ordinary Document Rows/Preview/SQL, action/CDF declarations and held Parquet footer inspection | Local read-only development (`delta-development.json`); finite ordinary workflows natively verified at f985; [exact coverage, passing matrix composition and remaining final review/publication](TABLE_FORMAT_PLUGIN_PLAN.md#current-integration-status--2026-10-27) |
| `iceberg` | Finite current-Snapshot Complete Null/raw-Deflate metadata, labelled JSON compatibility, ordinary Document Rows/Preview/SQL and held Parquet footer inspection; no latest discovery | Local read-only development (`iceberg-development.json`); finite ordinary workflows natively verified at f985; [exact coverage, unavailable families, passing matrix composition and remaining final review/publication](TABLE_FORMAT_PLUGIN_PLAN.md#current-integration-status--2026-10-27) |

New independent Open/Generate for a format uses the format's Settings choice
when it names a plugin the Worker described, otherwise the format's described
plugin with the lowest `open.order`; Settings stores one whole-plugin default
per format (`pluginDefaults.<formatId>`), and the Host names no format.
Changing it leaves accepted Jobs, existing Sessions, Reopen/Open Latest and Runs
with their original producer. A missing capability stays visible and explained;
the application does not silently borrow another plugin's operation.

Each selected plugin has its own application-wide backend process and
resource limits, compiled into the single `prisena-default-worker` binary
([ADR-0155](decisions/0155-simplify-to-one-format-generic-plugin-path.md)).
Worker Availability shows its current state and explicit Retry. A failed
Worker makes its live File Sessions lost, while already-delivered Run
evidence remains readable. Retry starts a fresh epoch; explicit Reopen is
required to obtain a new File Session. Other plugins remain independently
usable.

Plugins are repository-owned and statically compiled: a backend adapter that
publishes an Inspection Document, presented by the one generic Workbench path,
plus an optional frontend module with custom block renderers and SQL defaults
([plugin guide](PLUGINS.md)).
This is not a downloadable extension marketplace, frontend isolation boundary
or independently versioned public SDK.

## Connections, credentials and settings

Connections manages named S3-compatible service settings and saved mounted paths.
Optional bounded bucket discovery does not replace manual bucket/prefix entry.
A Session retains the exact accepted Connection Revision and source binding;
editing a Connection does not silently retarget existing work. Remote body reads
remain contained Worker operations; the SFTP/FTPS Open Copy below is the scoped
exception, in which the Host copies one file and the Worker reads only the copy.
See [S3 remote reading](S3_REMOTE_READING.md)
for the implemented slice and its separate release gates.

Settings now writes local V8 and portable V7 with explicit S3/HDFS/SFTP/FTPS access
and mounted-root variants. Legacy S3 records keep IDs, Bindings, fields, all
preferences and cleanup obligations without a startup rewrite; portable import
still mints fresh local identities and requires native credential re-entry.
Saved HDFS configuration displays an unchecked protocol summary. Access commands
refuse it before AWS credentials or S3 work. The inline HDFS configuration/path
editors and owner-window native keytab/vault import are implemented. Access
edits require fresh native import; stale forms cannot acquire a newer mutation
basis silently. HD-3 implements an explicit Connection Check on the opt-in
Storage Browser path: Host Kerberos acquisition and NN mutual GSS/auth-conf,
with fixed failure categories and original-Revision protocol facts. HD-6 adds
typed Mounted Root Check and explicit/manual browsing on that opt-in path;
their native qualification remains pending. The finite development Parquet
metadata Open/retained composition is implemented with final source/native gates
still open; HDFS Preview/SQL remain separate. Scoped HD-3 native records do not qualify
the new browsing composition;
[HDFS Connections](HDFS_CONNECTIONS.md) owns the distinction.

SFTP Connections (WP10b, [ADR-0240](decisions/0240-configure-sftp-connections-with-vault-credentials-and-pinned-host-keys.md))
exist only on the opt-in Storage Browser path (`PRISENA_STORAGE_BROWSER=1`):
native password or OpenSSH-key entry into the vault, explicit host-key
confirmation with a changed key stopping connections, the Mounted Root Check
and budgeted read-only listing. Without explicit protocol opt-in, saved and
imported SFTP rows stay read-only and every SFTP mutation or command is refused
(owner-accepted 2026-10-31, #912). WP-L removes the old Explorer fallback while
preserving this boundary. On the opt-in path a Parquet file of at most
512 MiB opens, previews and queries through an explicit **Open Copy**
([ADR-0242](decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md), WP12):
the Host copies it once into a temporary, unnamed, Session-bound local copy
that only the Parquet plugin reads, and **Copy Again** copies it into a new
Session. Native acceptance of browsing and of Open Copy is pending;
[SFTP Connections](SFTP_CONNECTIONS.md) owns the distinction.

FTPS Connections (WP11b, [ADR-0241](decisions/0241-configure-ftps-connections-with-vault-passwords-and-pinned-leaf-certificates.md))
exist only on the opt-in Storage Browser path under the owner's D7 decision
(TLS only, no downgrade, no plaintext FTP, no anonymous profile): explicit or
implicit FTPS, native password entry into the vault, explicit confirmation of
the server's exact certificate (SHA-256 leaf pin; any change, a renewal
included, stops connections until compared; only certificates whose key the
server proved are offered), the Mounted Root Check (MLST of the path, then
one MLSD batch of a directory) and budgeted read-only listing at most as
complete as the server reported. FTPS follows the three SFTP rules the owner accepted on
2026-10-31: exponential recovery, 4 connection attempts per Connection per
minute, and read-only rows without explicit protocol opt-in. WP-L preserves
that refusal after retiring the old Explorer fallback. System-root or private-CA trust is deferred. FTPS Parquet files open, preview and query through the same
Open Copy (ADR-0242, WP12), over one TLS data connection per copy; native
acceptance of browsing and of Open Copy is pending;
[FTPS Connections](FTPS_CONNECTIONS.md) owns the distinction.

The owner's direct 2026-10-28 instruction selects pure Rust client/authentication and staged application implementation under [ADR-0232](decisions/0232-implement-native-hdfs-with-controlled-pure-rust.md). It replaces the client/MIT direction of ADR-0220 while preserving its first-cohort requirements. Its first acceptance scope remains macOS Apple Silicon, Hadoop 3.5.0, one NameNode and ordinary replicated single Parquet files, with privacy on RPC and data transfer. The pure non-secret contract leaf and opt-in Connection Check are implemented; native Check acceptance and application directory/file access remain pending. [The excluded Docker proof](../spikes/hdfs-pure-rust-client/integration-client/VERIFICATION.md) passes its normal Linux authentication/read cohort, separately from macOS/app acceptance. The later [controlled Host/provider cohort](../spikes/hdfs-pure-rust-client/checked-host/VERIFICATION.md) also passes actual external AS/TGS and native reads with checked imports, explicit source inventories and retained owning payments; that excluded runtime remains separate. The application workspace now selects the same immutable controlled provider for `prisena-hdfs-auth`, with an independent locked interface harness and preserved existing dependency identities. Native keytab admission and the opt-in Host Connection Check call this leaf; manual HDFS browsing and the finite development Reader metadata Open/retained callers are implemented, with complete source/native qualification still required; default product file reads remain unavailable.

Through a direct reply on 2026-10-27, the owner accepted [ADR-0224](decisions/0224-use-service-only-gssapi-for-controlled-hdfs.md)'s service-only GSSAPI route and required operator-installed, inventoried controlled DataNode cohort. It preserves native vault-owned keytab input and explicit principal under [ADR-0221](decisions/0221-own-hdfs-keytabs-and-delegate-job-tokens.md), with Host-owned KDC/keytab/TGT acquisition and a finite exact NN/DN service-credential set for the per-Job Reader role selected by ADR-0228. Original Binding, fixed validity, non-refreshing Generations, lock/revocation and retained-evidence rules survive. The Reader gets no keytab/TGT/KDC/default identity grant, and the Format Worker gets no HDFS service credential/block token; no silent refresh/fallback or per-ticket server-cancellation promise is adopted.

The [finite GSSAPI prototype](research/hdfs-service-ticket-gss-verification-20261027.md) proved protected range reads on one DN. Its patched receive path is GSS-only, ordinary-client coexistence and upgrade/rollback matrices are unrun, and its Rust-to-stock-DN control does not prove ordinary-client-to-patched-DN compatibility. One-DN evidence certifies no wider topology. This choice authorizes no production deployment, cluster administration or data mutation.

The owner subsequently accepted [ADR-0230](decisions/0230-separate-legacy-and-gss-hdfs-datanode-listeners.md)'s independent stock/GSS transfer listeners, with legacy algorithms limited to the ordinary Hadoop path. Prisena keeps20-only dual privacy and no fallback, using explicit advertised-to-GSS endpoint mapping. The GSS role is READ_BLOCK-only; shared resources and actual both-listener cleanup remain required. [Controlled DataNode](HDFS_CONTROLLED_DATANODE.md) owns the selected contract. No dual-listener implementation or ordinary-client compatibility has yet been verified.

The owner additionally accepted [ADR-0231](decisions/0231-maintain-controlled-java-cohorts-for-hdfs.md)'s
conditional long-term controlled Java-base/two-module/DataNode maintenance route.
The [published model](research/hdfs-controlled-jdk-runtime-direction-proposal-20261027.md)
binds exact artifacts and requires source/trust, enabled startup refusal,
requalification and whole-unit update/rollback. These are selected requirements,
not an implemented distribution or supported shipping JDK. Normal RFC4752 proof
and metadata evidence remain finite; real NN/DN/ordinary coexistence and all
application/native gates remain open.

[ADR-0225](decisions/0225-require-aes256-sha2-gssapi-for-first-hdfs-cohort.md) selects the 20-only GSSAPI/auth-conf and block-token policy. Source/protection/budget/drain and native qualification remain gated in the [HDFS map](https://github.com/prisena/prisena/issues/752). [HDFS remote reading](HDFS_REMOTE_READING.md) selects ordinary closed-file observed witnesses and private range/final fences; it claims no atomic read, lease or all-intermediate-change detection. [HDFS Connections](HDFS_CONNECTIONS.md) now implements distinct non-secret settings variants and migration; native keytab input and Connection Check have separately scoped HD-3 native records; HD-6 implements opt-in Mounted Root Check and manual browsing with native qualification pending. Open As and file activation witnesses remain pending. [HDFS Reader](HDFS_READER.md) still requires the per-Job role, post-confinement service-only supply, shared funding and actual exit/reap receipt. The settings slice grants none of that source authority. The older token-only task #769 remains off route. The [implementation plan](HDFS_IMPLEMENTATION_PLAN.md) separates policy, components and actual native Open/live-read/SQL acceptance.

Saved credentials use one application-wide SQLCipher vault. Master password is
the default. The explicit public-key mode remains labelled weak protection;
setup, unlock and secret edits use native secure sheets. Current sources are
vault-static and anonymous. Lock stops future credential acquisition while
already-issued task credentials continue; local-file inspection requires no
vault unlock. [Credential Vault](CREDENTIAL_VAULT.md) defines the exact protection,
reset and recovery behavior.

Durable non-secret settings cover appearance, Query/Open/Worker policies,
Connections/Mounts and the whole-plugin default. Accepted work keeps its frozen
policy. These settings do not save a Workspace or restore prior-process Sessions
and Runs. Appearance includes a persisted high-refresh preference for native
development and release builds. It takes effect at the next launch; all Windows
in one process share its startup choice. Off restores WebKit's system policy. Saved intent and latest policy
application are distinct from measured callback cadence. This opt-in private
WebKit adapter does not establish App Store eligibility or fixed-FPS/energy
guarantees. See [Application Settings](APPLICATION_SETTINGS.md) and
[Build](BUILD.md#native-high-refresh).

## Deferred work and limits

The following are not current product capabilities or accepted guarantees:

- Runtime plugin installation, hot replacement or independent plugin version
  compatibility. Governance consolidation (P8) is planned but not
  implemented; see `docs/SIMPLIFICATION_PLAN.md`.
- CSV beyond the `csv-standard-v1` subset: other encodings, a user-chosen
  dialect or schema, remote CSV, and CSV test-data generation.
- Directory-backed datasets assembled from loose files, catalogs, write SQL,
  DDL/DML or mutation of opened sources.
- Independent multi-source Query Contexts and their Current Run lifecycle,
  explicit multi-table bindings and evidenced scan-to-storage navigation.
  These are accepted directions, not the current Session-local SQL model.
- Saved Session/Run history, Workspace restoration (reopening Roots, Tabs or
  Sessions; each Editor Window's own layout), semantic cross-Run or
  cross-Session comparison, synchronized navigation, export or collaboration.
- Deep Arrow buffer inspection, byte views of other subjects than a physical
  Page (a Column Chunk or the footer) and lossless paged access to
  arbitrarily large Plan artifacts.
- OS sandboxing, race-free local filesystem containment, a whole-application
  memory ceiling or a release performance SLA.
- SFTP and FTPS reading beyond Open Copy. The explicit Open Copy of
  [ADR-0242](decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md)
  (WP12, under the owner's 2026-10-31 delegation) is implemented on the opt-in
  path only and awaits owner native acceptance. Not available: live SFTP
  range reading (deferred until ADR-0242's revisit conditions hold), live
  FTPS range reading (not qualified), files above the 512 MiB copy limit,
  directories and tables, formats other than Parquet, resumed transfers,
  shared or persistent copies, and Open Copy on the default path.
- Whole-directory sort, search, exact counts and revisiting beyond the
  Storage Browser's resident window. Decided, not yet implemented (WP13,
  [ADR-0243](decisions/0243-keep-storage-browser-directories-window-only-until-measured-demand.md)):
  directories stay window-only and no index is built until recorded demand
  and the record's other triggers hold, or until WP-P measures the new
  browsing path reaching fewer entries, or ordering them worse, than the
  legacy path (the parity override, which can make ordered paging or a memory
  index a prerequisite of the default switch). A memory index comes before any
  disk spill, which needs its own record.
- Remote table layouts, remote table Open and Catalogs. Decided, not yet
  implemented (WP14,
  [ADR-0244](decisions/0244-hint-remote-table-layouts-and-defer-catalogs.md)):
  only passive, zero-request layout hints on S3, SFTP and FTPS listings, with
  no Open. Remote table Open, directory or table download copies and Catalog
  integration (Hive Metastore, Glue, Iceberg REST, Unity) are not adopted; a
  future Catalog needs its own record satisfying C1–C6.
- HDFS application browsing is an opt-in implementation awaiting its own native
  qualification. HD-6 wires HD-5's Runtime, typed Root Check, original-activation
  continuation and synchronous Mount edit fences. The finite development metadata
  Open/retained composition now has its actual App/Host/Worker callers and private
  Core positive selector; final source/native gates still prevent an acceptance
  claim. See [the current Reader boundary](HDFS_READER.md#current-implementation-boundary).
  HD-3's limited native Connection Check records remain separately scoped
  ([ADR-0245](decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md),
  under the owner's 2026-10-31 delegation): Check and browsing run in the Host
  on the opt-in path once the Host credential and protection gates (Stage C1)
  hold; opening one Parquet file then goes through the per-Job Reader once its
  gates (C2, Stage F) hold. Without explicit protocol opt-in, HDFS rows stay
  saved but unavailable. Opening needs an operator-installed controlled Hadoop 3.5.0
  DataNode cohort, whose restart and rolling upgrade are not qualified
  ([#826](https://github.com/prisena/prisena/issues/826)). HDFS Preview and SQL
  (Stages G and H) remain unscheduled.

Cancellation and cross-Session/plugin concurrency are implemented. They remain
bounded by per-plugin policy and cooperative dependency behavior; the default
whole-Query execution timeout is absent. Claimed results belong to their existing
Workbench references; the Host releases its raw copy after acknowledgement and
keeps only bounded settlement metadata for reconciliation. Closing all references
can retire the decoded Run objects. This is not a whole-application or fixed-memory
promise; active Sessions, unclaimed results, frontend evidence and allocator costs
retain their separately documented lifetimes and bounds.

## Acceptance status

The [2026-09-26 SDK report](research/parquet-plugin-sdk-acceptance-20260926.md)
and the [P09 report](research/parquet-plugin-p09-native-acceptance-20260926.md)
remain evidence for their own exact recorded builds, from before ADR-0155:
receipt-bound application artifacts, prepared-package conformance, frontend
tests, Rust tests, all selected bundle profiles, both-target engine-free Host
gates and a local WKWebView matrix exercising inspection, private plugin
results, producer defaults, concurrent work, failure/retry, Editor Windows and
generation readback. Neither report covers the receipt/package removal, the
single Worker binary or the generalized `plugin.json` that ADR-0155 introduced
on 2026-09-26/27; acceptance for those phases binds to a Git commit
(`docs/LOCAL_ACCEPTANCE.md`), not a receipt.

Signing/notarization, remote release, x86_64 native UI, the complete repeated
theme/alignment matrix and full native re-acceptance of P1–P3 remain open.
Browser Mock is presentation evidence; a package/RPC pass is not a native UI
pass. [Security Policy](../SECURITY.md), [domain glossary](../CONTEXT.md) and
[decision records](decisions/) retain the detailed constraints and accepted
future decisions.

## Local performance evidence

Ordinary builds implement manual 60-second recording (optional eligible-Job extension
≤600 seconds), explicit Watching with Save Last 30 Seconds, bounded preview, native
single-JSON export and Copy Summary. Default Off, local memory only, no upload;
Frozen expires after ten minutes independently of Watching. This is typed data-free
evidence, with unplaced Worker starts and explicit missing coverage, not a release
performance guarantee. See [ADR-0170](decisions/0170-record-data-free-performance-captures-through-the-host.md).
Automated/presentation verification does not replace the native GUI gate, which passed on
2026-10-07 ([record](research/observability-native-acceptance-20261007.md)).
Phase 3b adds bounded Event Timing and separate registered-handler delay, foreground
heartbeat lower bounds, window events/refresh intervals, owner/Editor projection commit
correlation, bounded environment and explicit missing-evidence semantics. Five fixed React
regions provide real actual/base elapsed only in the explicit profiling build; normal
production remains unavailable. See the [phase 3b contract](research/observability-phase3b-contract-20261006.md).
Native GUI acceptance passed for normal and profiling builds. Phase4 implements
optional independent Worker streams,
real scopes/partial, queue reasons and reservation/spill evidence under ADR-0171;
phase5 analysis and actual non-GUI baselines are implemented.

Local capture analysis also has bounded typed summary/compare tools and explicit
Off, warm Query and process-cold Open probes. Their recorded evidence is non-GUI
and bound to source, features, profile, fixture and binary hashes. It provides no
performance SLA or OS cache-cold claim. Native WKWebView/menu/NSSavePanel acceptance
passed on an unlocked desktop on 2026-10-07 ([record](research/observability-native-acceptance-20261007.md)).
The [phase5 evidence](research/observability-phase5-verification-20261006.md),
re-measured after the Lead review fixed a Worker send-path loss, has complete
capture coverage and qualified warm and process-cold Recording/Watching comparisons;
block-to-block variance exceeds any capture effect they could resolve. Native GUI acceptance has since passed; it found and
fixed a WebKit state-update defect and nullable export fields ([#606](https://github.com/prisena/prisena/pull/606), [#607](https://github.com/prisena/prisena/pull/607)).


Historical pre-f985 source checkpoint: the Delta flat mapping/evolution family uses original field IDs/physical names and current schema over genuine held files, with prior C/P/W and last-alias ownership. It has not been compiled or natively accepted and does not qualify native Rows. The ordinary source candidate now wires its finite family; Nested/DV intersections, broader evolution, CDF/child-file reconciliation and complete P4/P7/P8 remain pending; see [its source record](research/delta-flat-mapping-evolution-source-20261026.md).
 ### Delta P7-A inspection source slice

The generated Delta adapter now declares retained Actions and Change data feed
projections. Their100-row windows index original captured Version/ordinal/kind,
physical line and byte span; action details expose8KiB original byte windows.
CDC declarations retain each occurrence's original path, size, partitions and
origin even when paths repeat. Checkpoint state continues to establish no
earlier JSON history or original Add Version. CDF configuration/range
diagnostics are declaration evidence; historical CDF rows are unavailable in
this finite local profile and the readable CDF range remains absent. This is not
a CDF SQL table or historical payload-read grant.
These source changes and new tests are UNCOMPILED_UNRUN, not native acceptance.
The finite local detail limits are explicit: table-member Page detail, Bytes,
physical Preview and ORC/Avro child detail are unavailable.
Held-Parquet footer declarations are separate from logical table Preview/SQL;
Delta's captured log/checkpoint bytes and retained raw JSON remain available.
Independent ORC/Avro plugins retain their own file authority. These limits do not
remove the required logical Preview/SQL and final native/resource acceptance.
Catalog/refusal/recovery regressions for this scope are written but UNRUN.
