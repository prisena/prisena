# Quick Look landing plan

> Archived 2026-09-27 under ADR-0155; historical input, not current instructions.

- **Status:** Proposed 2026-09-02; phases 0–6 below are executed in order, each by
  one focused agent, each gated before the next starts. Owner decisions from
  the prototype are fixed inputs, not open questions. Phases 0, 1 and **2
  (Parquet, native and wiring)** are done (2026-09-03; 1069 frontend tests,
  Browser Mock smoke walked Overview → opened range → Row Group → Column
  Chunk). Phase 3b (Paimon frontend) is done (2026-09-03; 1095 frontend
  tests; Browser Mock smoke walked Overview → Layout partition → Layout
  bucket with the Outline ring); Phase 3a (Paimon native, with the contract
  move to `prisena-model`) is done (2026-09-03; cargo fmt/clippy/test clean
  across the workspace, 79 handlers unchanged). Phase 4b (ORC/Avro/CSV
  frontend) is done (2026-09-03; 1154 frontend tests; Browser Mock smoke walked
  ORC Overview → Stripe → Column with the Outline ring, Avro Overview, CSV
  Overview); Phase 4a (ORC/Avro native) is done (2026-09-03; 642 workspace
  tests, 79 handlers). Phase 5 (Iceberg/Delta/Hudi) is done (2026-09-03;
  670 workspace tests, 1225 frontend tests, 79 handlers; Browser Mock smoke
  walked the three Overviews in light and dark). Phase 6: the records are
  written (governance row, README capability row, `AGENTS.md` native smoke
  step 14, `EVALUATION.md` closed); the owner ran step 14 natively on
  2026-09-04 and confirmed the pictures, and ADR-0087 is Accepted. The
  prototype was archived to the throwaway branch `archive/paimon-quick-look`
  on 2026-09-04 and left the tree. The landing is
  committed as `798240f` on `quick-look-landing` and pushed. **Phase 7 (two states of detail) was added on
  2026-09-03 from the owner's review and is done** (674 workspace tests, 1254
  frontend tests; the Browser Mock walks 320 Row Groups → 24 ranges → Load
  all → 320 rows). **Phase 8 (colour against the even share) is done (2026-09-04). Phase 9 (column totals as a horizontal list) is done (2026-09-04). Phase 10 (a Parquet column head opens the column's page) is done (2026-09-04), and a click on a folded head or cell now loads the whole layer and lands on its first member (2026-09-04).**
- **Source of the decisions:** `prototypes/paimon-quick-look/EVALUATION.md`
  (rounds 1–7; archived 2026-09-04 on the throwaway branch
  `archive/paimon-quick-look`, no longer in the tree). The prototype is decision evidence and a reference for
  behaviour; it is never a source to port from — production is a rewrite under
  production constraints (native evidence, bounded accounts, strict decoders,
  i18n, tokens, tests).
- **Relates to:** ADR-0074 (Outline owns addresses), ADR-0075 (Account Grid),
  ADR-0076 (evidence-depth ordering), ADR-0077 (one deepest account, last),
  ADR-0078 (evidence window), ADR-0082 (table-format parity). Introduces
  ADR-0087 (phase 0).

## 1. What lands

**One standard component.** `QuickLookCard` renders one picture from one
`QuickLookAccount`: the heat matrix (rows × columns, cells coloured by one
load metric on one scale), round one's metadata lineage ribbon above it on a
target's own page, margin totals, a row cap with a load-once strip, hover
readings, a table twin, and drills. It knows no format: every word it prints
(row kind, column kind, leaf word, record word) and every address it opens
comes from the account.

**One native projection.** `get_quick_look_account(sessionId, fileReference?,
request)` projects the account for one *subject* — the target itself or one
addressed node beneath it — from the Session's already-retained arena with
**zero source I/O**, dispatched by target kind in `prisena-core`, bounded and
explicit. Everything the picture needs is already retained at Open:
Parquet's complete footer, Row Group, Column Chunk and physical Page
inventory; ORC's stripes, columns and streams; Avro's blocks; Paimon's Current
Revision partitions, bucket coordinates, data-file identities, DV ledger and
manifest lineage; Iceberg's manifest entries with partition tuples; Delta's
log artifacts and active files with partition values; Hudi's timeline, file
groups and slices.

**One address rule.** The picture is a projection of the Tab's route (the
prototype's variant E, on the Page card the owner chose). A row head or a
native cell carries a typed *identity*, never a route; a per-format frontend
adapter turns identities into routes with the builders that already exist.
Where a page has children with readings, that page's account draws them.
Where no page exists for a node (Iceberg/Delta/Hudi partitions have listing
pages, not per-partition pages), the head is a head and not a drill. The
Outline stays the address owner (ADR-0074); one Tab-owned hover id lights the
same node in the picture, the Outline and the page's collection.

**One height rule.** 24 rows are drawn; a strip says how many more and loads
them once. Loaded-ness is Tab UI state keyed by subject: it survives every
move within the Tab and dies with it. Margins and totals count every row
before the reader asks; the cap hides rows of the picture, never readings.

## 2. Owner decisions carried in

| Decision | Chosen | Where it binds |
| --- | --- | --- |
| The picture | Heat matrix replaces the icicle | `QuickLookCard` draws only the matrix |
| Colour | Green → red heat, continuous, kept as is; CVD caveat, size/leaf text and table twin ship with it | Tokens `--quick-look-*` in `tokens.css`, both themes |
| Placement | Page card (an account card on every layer page) | `bodyKind: "picture"`, `wide`, first on the page |
| Metadata | Round one's lineage ribbon (chips with a lead reading and a bytes bar, ≤12 per head, folded) above the target page's matrix | `QuickLookRibbon` |
| Axes beneath the target | Parquet: column chunk × page ordinal. Every other format: the subject's children × a role of the leaves; when the children are leaves the row is the subject itself; a leaf has no picture | §5 |
| Height | 24-row cap, load once per layer, kept until the Tab closes | §6 |
| Detail | Two states per subject (Phase 7): `folded` — rows past 24 and columns past 48 fold into ranges, count-based and native — and `all` — nothing folded, bounded at 2,048 rows / 256 columns / 32,768 cells, else `notRetained`. A folded head opens nothing; "Load all" is the Tab's choice per subject | §4, §7 |

## 3. Frontend contract (`src/types.ts`)

Exact shapes; names are final unless phase 0 records a reason to change one.

```ts
/** Which node of the Session's retained structure the picture is drawn for. */
export type QuickLookSubject =
  | { kind: "target" }
  | { kind: "parquetRowGroup"; rowGroup: number }
  | { kind: "parquetColumnChunk"; rowGroup: number; column: number }
  | { kind: "orcStripe"; stripe: number }
  | { kind: "orcColumn"; stripe: number; column: number }
  | { kind: "paimonPartition"; partitionReference: PaimonPartitionReference }
  | { kind: "paimonBucket"; bucketCoordinateReference: PaimonBucketCoordinateReference };

/** A folded range opened in place: the same subject, one axis narrowed. */
export type QuickLookDetail = "folded" | "all";

export interface QuickLookRequest {
  subject: QuickLookSubject;
  detail: QuickLookDetail;
}

/** The format's own words, as keys the catalog renders. */
export type QuickLookAxisKind =
  | "rowGroup" | "column" | "page" | "pagePosition"
  | "stripe" | "streamKind"
  | "blockRange" | "sizeBand"
  | "partition" | "bucket" | "level"
  | "fileClass" | "fileRole";

export type QuickLookLeafKind = "dataFile" | "page" | "stream" | "block" | "file";
export type QuickLookRecordWord = "physicalRecords" | "rows" | "values" | "objects";

export interface QuickLookLoad {
  bytes: number;
  /** Null when this layer declares no such reading (an ORC stream, a Paimon bucket's rows). */
  records: number | null;
  deleteRecords: number | null;
  leaves: number;
}

/** Typed identity of a node the picture can open. Never a route. */
export type QuickLookIdentity =
  | { kind: "parquetRowGroup"; rowGroup: number }
  | { kind: "parquetColumnChunk"; rowGroup: number; column: number }
  | { kind: "parquetPage"; rowGroup: number; column: number; page: number }
  | { kind: "orcStripe"; stripe: number }
  | { kind: "orcColumn"; stripe: number; column: number }
  | { kind: "orcStream"; stripe: number; stream: number }
  | { kind: "avroBlock"; block: number }
  | { kind: "paimonPartition"; partitionReference: PaimonPartitionReference; label: string }
  | { kind: "paimonBucket"; partitionReference: PaimonPartitionReference; bucketCoordinateReference: PaimonBucketCoordinateReference; mode: PaimonBucketCoordinateItem["mode"]; bucketId: number }
  | { kind: "paimonDataFile"; dataFileIdentityReference: PaimonDataFileIdentityReference; fileName: string };

export interface QuickLookHead {
  key: string;
  /** Verbatim evidence (a partition value, a column path, "p3"); never translated. */
  label: string;
  short: string;
  load: QuickLookLoad;
  identity: QuickLookIdentity | null;
  /** Present on a folded range: how many heads it stands for. Only a `folded` account has any; it opens nothing. */
  folded: number | null;
}

export type QuickLookFlag = "deletionVector" | "deleteFile" | "pendingClean" | "dictionary";

export interface QuickLookCell {
  row: number;
  column: number;
  load: QuickLookLoad;
  identity: QuickLookIdentity | null;
  flags: QuickLookFlag[];
}

export interface QuickLookRibbonMember {
  key: string;
  label: string;
  /** The member's own lead reading, verbatim ("29 entries", "v512", "deltacommit"). */
  lead: string;
  bytes: number;
  identity: QuickLookIdentity | null;
  folded: number | null;
}

export interface QuickLookRibbonHead {
  key: string;
  kind: "snapshot" | "schema" | "manifestList" | "indexManifest" | "footer" | "columnIndex" | "offsetIndex" | "bloomFilters" | "postscript" | "fileFooter" | "stripeStatistics" | "stripeFooters" | "header" | "writerSchema" | "tableMetadata" | "manifestGroup" | "pointer" | "checkpointGroup" | "commitGroup" | "properties" | "timeline" | "metadataTable";
  label: string;
  lead: string | null;
  bytes: number;
  members: QuickLookRibbonMember[];
  /** Consecutive memberless heads with `chain: true` are drawn joined by an arrow. */
  chain: boolean;
}

export type QuickLookCoverage =
  | { kind: "complete"; leaves: number }
  | { kind: "notApplicable"; reason: string }
  | { kind: "notRetained"; axis: string; attempted: number; limit: number }
  | { kind: "unavailable"; reason: string };

export interface QuickLookAccount {
  subject: QuickLookSubject;
  detail: QuickLookDetail;
  rowKind: QuickLookAxisKind;
  columnKind: QuickLookAxisKind;
  rowsNative: boolean;
  columnsNative: boolean;
  leafKind: QuickLookLeafKind;
  recordWord: QuickLookRecordWord;
  rows: QuickLookHead[];
  columns: QuickLookHead[];
  cells: QuickLookCell[];
  /** Only on a `target` subject; a layer beneath it inherits nothing. */
  ribbon: QuickLookRibbonHead[] | null;
  coverage: QuickLookCoverage;
  provenance: "accountDerived";
  /** Labels the account had to fold or omit, as terms the caption states. */
  notes: string[];
}

export interface QuickLookState {
  requestId: string;
  request: QuickLookRequest;
  data: QuickLookAccount | null;
  loading: boolean;
  error: string | null;
}
```

Every `*InspectorData` gains `quickLook: Record<string, QuickLookState>` keyed
by `quickLookKey(request, fileReference)`. The Tab's `InspectorUiState` gains
`quickLookExpanded: string[]` (subject keys whose rows were loaded) and
`quickLookHover: string | null` (a head/cell key or an Outline node id).

Native payloads decode through a new strict `src/api/quickLookDecode.ts`
(`normalizeQuickLookAccount(raw): QuickLookAccount`), rejecting unknown kinds
the way `paimonDecode.ts` does. The browser mock derives accounts from
`src/mockData.ts` and the format fixtures so the whole slice is exercised in
Browser Mock before native acceptance.

## 4. Native contract

`get_quick_look_account` joins the Tauri façade (`src-tauri/src/lib.rs`), is
dispatched in `prisena-core` on the Session's target kind, and is implemented
per format module as a pure projection over the retained arena. It performs
no stat/open/read. Payload structs use `serde(rename_all = "camelCase")` and
mirror §3 exactly.

Limits, added to `docs/ARCHITECTURE.md` "Capacity and performance limits":

| Limit | Value | Purpose |
| --- | ---: | --- |
| Quick Look folded rows / columns / cells | 24 / 48 / 1,152 | The elided form of a whole layer, drawn without a cap |
| Quick Look all rows / columns / cells | 2,048 / 256 / 32,768 | The un-elided form; beyond any bound the account answers `notRetained` and the folded picture stands |
| Quick Look ribbon heads / members per head | 16 / 12 | Members beyond fold into ranges |
| Quick Look head label / ribbon lead | 128 / 64 UTF-8 bytes | Bound verbatim evidence fields |

A subject whose retained section is terminal `notRetained` (a Paimon layout
section that hit its budget) answers `notRetained` with the axis, attempted
count and limit — the account never publishes a prefix. A leaf subject or a
format with no axes answers `notApplicable` with the reason. Unknown subject
kinds for the Session's format, foreign references, and ranges whose key the
current layout did not mint are rejected.

## 5. Axes per format and page

`rows × columns` for each page that draws a picture; "→ route" names the
frontend route a head or native cell opens; "classified" means the column axis
is a reading of the leaves, not a layer the format wrote, and the card says so.

| Format | Page (subject) | Rows → route | Columns | A cell is → route |
| --- | --- | --- | --- | --- |
| Parquet | Overview (`target`) | Row Groups → `row-group` | leaf Columns (native) | one Column Chunk → `column-chunk`; bytes = compressed, records = values, leaves = pages |
| Parquet | Row Group | Column Chunks → `column-chunk` | page position: `dict`, `p0`… (native) | one Page → `page` |
| Parquet | Column Chunk | the chunk itself (one row) | page position | one Page → `page` |
| Parquet | Page | — | — | `notApplicable`: a page has no members to cross |
| ORC | Overview | Stripes → `stripe` | Columns (native) | one column of one stripe → `column`; bytes = its index + data streams, records = null |
| ORC | Stripe | Columns → `column` | stream kinds, index kinds first (native) | one Stream → `stream` |
| ORC | Column | the column itself | stream kinds | one Stream → `stream` |
| ORC | Stream | — | — | `notApplicable` |
| Avro | Overview | block ranges (native, folded by count; unfolded → `block`) | size bands (classified) | blocks in that band |
| Avro | Block | — | — | `notApplicable` |
| CSV | Overview | — | — | `notApplicable`: CSV declares no physical substructure |
| Paimon | Overview | Partitions → `layout{partitionReference}` | Buckets (native) | one Bucket Coordinate → `layout{partition, bucket}`; flag `deletionVector` when its files carry DV declarations |
| Paimon | Layout · partition | Buckets → `layout{partition, bucket}` | LSM levels (classified) | that bucket's files at that level (no route) |
| Paimon | Layout · bucket | the bucket itself | LSM levels | files at that level |
| Paimon | Data file (nested Parquet/ORC/Avro) | the member's own Parquet/ORC/Avro subjects with `fileReference` | as above | as above |
| Iceberg | Overview | partition tuples (no per-partition route) | size bands + `deleteFile` class (classified) | files in that class; flag `deleteFile` |
| Iceberg | File identity (nested) | the member's physical subjects with `fileReference` | | |
| Delta | Overview | partition tuples | size bands (classified) | files; flag `deletionVector` |
| Delta | Active file (nested) | physical subjects with `fileReference` | | |
| Hudi | Overview | partition paths | file roles: base / log / previous slice (classified) | files in that role; flag `pendingClean` |
| Hudi | Active base file (nested) | physical subjects with `fileReference` | | |

Ribbon heads per format (target page only): Parquet — footer, column index,
offset index, bloom filters (from retained arena facts). ORC — postscript,
file footer, stripe statistics, stripe footers (members). Avro — OCF header
→ writer schema. Paimon — snapshot → schema, base/delta/changelog manifest
lists (members: manifests with entries and added/deleted), index manifest
(members). Iceberg — table metadata → manifest list, data manifests
(members), delete manifests (members). Delta — `_last_checkpoint` →
checkpoints (members), JSON commits (members). Hudi — `hoodie.properties`,
timeline (members: instants), metadata table when retained.

## 6. State, lifetime and linkage

- **Loading.** A route change requests the account for the page's subject
  exactly as Paimon account pages are requested today
  (`useInspectionSessionIO`): idempotent per key, stale completions guarded,
  zero I/O. The result stays in the Session's `quickLook` map until the
  Session closes with its last Tab. The one Route no IO pass sees is the one a
  Session was already open on when the workbench mounted (the Browser Mock's
  seeded Session; any future restore), so the page host asks once on mount for
  an entry that is still absent (`parquetQuickLookMountRequest`, which answers
  `null` for anything held, in flight, landed or failed alike). Later format
  phases keep the same two asks: the Route first, the page only for what the
  Route never saw.
- **Expansion.** `quickLookExpanded` lives in the Tab's `InspectorUiState`,
  keyed by subject key. Opening a range requests a second account (`range`
  set) and keeps it under its own key; a range is view state, never a route.
- **Hover.** `quickLookHover` in the Tab's UI state. The picture sets it from
  a head/cell key; the Outline and the page's collection set it from their
  node ids; a per-format `quickLookIdentityToOutlineId` maps identities to
  Outline node ids so all three ring the same node.
- **Drill.** A per-format `quickLookIdentityToRoute(identity, current route)`
  builds the route with the existing builders (`parquetRoute`,
  `paimonRoute` + `paimonInformationArchitecture` reveal paths, `orcRoute`,
  `avroRoute`), including nested member routes via `within`/`physical`.
- **Grammar.** `bodyKind: "picture"` joins `AccountBodyKind` at depth 1
  (with `facts`); the card is `wide` and the page places it first. The
  composition test admits exactly one picture per page.

## 7. Phases

Each phase is one agent brief. Every phase: no commits (the owner commits per
phase), no changes outside the listed files unless a contract forces it,
report the verification output verbatim, and stop on any gate failure with a
diagnosis rather than a workaround.

### Phase 0 — Decision and contract (frontend-only, Browser Mock)
- ADR-0087 `docs/decisions/0087-adopt-the-quick-look-account-and-picture-body.md`:
  context (prototype rounds, owner decisions), decision (account, native
  projection, picture body kind, ribbon, axes rule, cap, linkage rules,
  limits), consequences, what stays out (Iceberg/Delta/Hudi per-partition
  pages; "top N by bytes" ordering; safe palette default).
- `src/types.ts`: §3 types; `InspectorData` and `InspectorUiState` fields.
- `src/components/primitives/accountEvidence.ts`: `picture` body kind, depth
  1; `AccountCard`/`AccountGridPage` accept it; `account-grid.css`
  `.is-body-picture` (flush like facts, min-height none).
- `src/styles/tokens.css`: `--quick-look-ramp-0..-4` (five OKLCH-derived hex
  stops of the green→red heat, per theme), `--quick-look-ink-light`,
  `--quick-look-ink-dark`, `--quick-look-empty`. Values from
  `prototypes/paimon-quick-look/lakePalettes.ts` `heat` stops (compute hex;
  the prototype now lives on `archive/paimon-quick-look`).
- `src/i18n/en.ts`: every axis kind, leaf kind, record word, flag, ribbon
  head kind, card title/question, cap strip, legend, captions, notes.
- `src/api/quickLookDecode.ts` + `inspectorApi.getQuickLookAccount` with
  Browser Mock fixtures for Parquet (`mockRowGroups`/`makeMockColumnChunks`/
  `makeMockParquetPages`) and Paimon (`paimonBrowserFixtures`); other formats
  return `notApplicable` from the mock until their phase.
- Tests: decoder rejects unknown kinds; `account-page-composition.test.ts`
  and `presentation-primitives.test.tsx` updated for `picture`.
- Docs: `docs/ARCHITECTURE.md` command table row + limits; `CONTEXT.md`
  terms *Quick Look Account*, *Picture*, *Row cap*; `docs/PRODUCT_MAP.md`
  slice entry.
- Gate: `bun run build`, `bun run test:frontend`, `git diff --check`.

### Phase 1 — The standard component
- `src/components/quicklook/quickLookModel.ts`: pure — subject key, totals,
  normalisation (linear / √), palette LUT from tokens (read at render via
  CSS variables, interpolate in OKLab), cap slicing, twin rows.
- `src/components/quicklook/QuickLookCard.tsx`: `AccountCard` wrapper with
  `bodyKind="picture"`, `wide`, coverage from the account, provenance
  `accountDerived`, question per state, the control row (metric, scale),
  legend, caveat, ribbon (target only), grid with margins, cap strip, hover
  reading (keyboard: focus shows the same), selection strip (drill label from
  identity), table twin. Props: `state: QuickLookState`, `expanded`,
  `onExpand`, `onOpenRange`, `hoverKey`, `onHover`, `onDrill(identity)`.
- `src/components/quicklook/QuickLookRibbon.tsx`.
- `src/styles/quick-look.css` (tokens only; light/dark/min-window).
- Tests: model unit tests; presentation tests via `renderToStaticMarkup`
  for complete / notApplicable / notRetained / folded / capped accounts.
- Gate: build, frontend tests, Browser Mock visual smoke (light/dark).

### Phase 2 — Parquet (native + wiring)
- 2a (Rust) — **done**: `crates/prisena-parquet/src/quick_look.rs` — target, row
  group, column chunk subjects, ranges, ribbon; limits; unit tests on the
  tracked fixture and generated tall/wide fixtures. `prisena-core` dispatch with
  `fileReference` (standalone and nested members), CSV `notApplicable`, and a
  named rejection for every kind whose phase has not landed. Tauri command
  registered (79 entries), capability unchanged, IPC round-trip tests for the
  standalone file and for a Paimon member. (The Phase 2 contract extension for
  an axis longer than one fold level, and range opening itself, were
  superseded by Phase 7's two states of detail.)
- 2b (frontend) — **done**: `useInspectionSessionIO` `loadQuickLook` (a lane
  per key, idempotent for the Session's life, failures retried) and
  `ensureQuickLook` at the top of `ensureRouteData` and in `initializeSession`'s
  Parquet path; reducer actions `quick-look/started|loaded|failed|expand|hover`
  with the revision/close/requestId guards; `quickLookParquet.ts` adapter
  (route → subject, identity → level / Outline id / label, account → Outline
  id map by walking node keys, mount request); cards first on Overview, Row
  Group, Column Chunk; Page `notApplicable` naming the owning Column Chunk;
  Outline `is-quick-look-hover` (standalone Parquet Outlines only — member
  Outlines qualify their ids); the three intents live on
  `SharedInspectorActions` for every later format; `QuickLookCard.accountBody =
  "picture"` declares the body kind once (`declaredAccountBody` seam in
  `accountEvidence.ts`, read by the grid's depth sort). `ParquetScopeTrail`
  untouched. Browser Mock row heads on the pages account now sum their Page
  cells like the native projection.
- Gate: all frontend checks; `cargo fmt --check`, `cargo test --workspace
  --locked`, `cargo clippy --workspace --all-targets --locked -D warnings`;
  native smoke on `test-data/prisena-demo.parquet`.

### Phase 3 — Paimon
- Rust — **done**: the format-neutral contract (18 types, the seven limit
  constants, `Projection` / `AxisHead` / `SourceCell` / `LoadSum` /
  `NoteBook` / `margin` / `bounded_utf8`, `not_applicable`) moved to
  `crates/prisena-model/src/quick_look.rs`; `prisena_parquet::quick_look`
  keeps only Parquet's projection plus re-exports; `prisena-core` imports the
  model directly. `crates/prisena-paimon/src/quick_look.rs` projects the
  Current Revision arena: target = partitions (label as the Layout page
  prints them, `field=VALUE / field=VALUE`, `NULL`) × ascending bucket ids,
  cell = the Bucket Coordinate with `paimonBucket` identity and the
  `deletionVector` flag from the DV ledger; partition/bucket subjects =
  coordinates × the LSM levels their active files reached (classified),
  one-file cells carry `paimonDataFile`; ribbon on the target only
  (Snapshot → Schema, one `ManifestList` head per declaring list, one
  `IndexManifest` head per index manifest) because the decoder refuses a
  ribbon beneath the target; coverage `complete` / `notRetained` (from the
  section's capacity limit, axis worded as the arena population) /
  `unavailable` (the section's own reason); decimal strings parse through a
  named error path. Two contract-level facts to carry forward: a load sum's
  `deleteRecords` is null-preserving like `records`, and two source cells at
  one unfolded crossing drop the identity. A postpone-mode bucket (`-1`)
  publishes its id as a label and no identity, because the contract's
  `bucketId` is non-negative. Folding is proven through the shared model
  helper (no tracked fixture exceeds 96 partitions). Open reconciliation: the
  Browser Mock prints partition labels with `, ` and `null`; the native
  prints ` / ` and `NULL` — align the mock.
- Frontend — **done**: adapter `src/components/paimon/quickLookPaimon.ts`
  (`overview` / `current-revision` / `data-files` → `target`; `layout` with a
  partition → `paimonPartition`; with a bucket → `paimonBucket`; the Layout
  root and every other page → none; a nested `data-file` page with a Parquet
  `within` delegates to the Parquet adapter and carries the member's
  `fileReference` so IO and page mint one key). Identities open through the
  existing builders (`routeForPaimonPartitionReference`,
  `routeForPaimonBucketReference`); a `paimonDataFile` identity opens a
  **reveal** (`revealDataFileIdentity`), not a hand-built route, because the
  identity carries no File Reference and a route without one lands on a page
  with no preview and no nested picture. Outline ids `account-partition:` /
  `account-bucket:` / `account-bucket-file:` (or `account-data-file:` on a
  partition picture, where no bucket was entered). Page host
  `usePaimonQuickLookPicture` (a hook, because `PaimonRouteView` returns
  early from several branches) feeds an additive `picture?: ReactNode` on the
  Overview and Layout pages. The Outline ring dispatches per format
  (`quickLookOutlineIdByNode`). The mount rule is shared:
  `quickLookMountRequest` in `quickLookModel.ts`. Browser Mock answers
  partition and bucket subjects (buckets × `L0`, `L1`… classified; active
  files only, inactive ones named in `notes`; one-file cells carry the
  `paimonDataFile` identity; DV flags from the ledger).
- Gate as Phase 2 plus `test-data/paimon` showcase walk (native, manual).

### Phase 4 — ORC, Avro, CSV
- ORC stripe × column, stripe/column subjects × stream kinds; Avro block
  ranges × size bands; CSV `notApplicable`. Ribbons. Adapters. Cards.
- Frontend — **done**: adapters `src/components/orc/quickLookOrc.ts`,
  `src/components/avro/quickLookAvro.ts`, `src/components/csv/quickLookCsv.ts`
  (ORC `overview`/`schema`/`stripes` → `target`, `stripe`/`stripe-streams` →
  `orcStripe`, `column` → `orcColumn`, stream pages → none; Avro
  `overview`/`header`/`schema`/`blocks` → `target`, block pages → none; CSV
  both pages → `target`); cards on ORC Overview/Stripe/Column, Avro Overview,
  CSV Overview; a format-free host hook `useQuickLookPicture`
  (`src/components/quicklook/QuickLookPicture.tsx`; Paimon keeps its own
  because a data file reveals); `OrcRouteView`/`AvroRouteView`/`CsvRouteView`
  extracted in `SessionRoute.tsx` so the hook is unconditional; the Outline
  ring dispatches on `orcFile`/`avroFile`. Browser Mock: ORC target = stripes
  × schema columns (cells sum a column's streams, `records` null with the
  omission note), stripe/column = columns × stream kinds (index kinds first);
  Avro target = block ranges × power-of-two size bands (`floor(log2(bytes))`,
  at most 8 non-empty bands, the smallest collapsing into one `< 2^e` band),
  ribbon Header → Writer schema; CSV `notApplicable`. Two rules settled here:
  a card whose account settled `notApplicable` declares body `none` and sorts
  with the footnotes (`QuickLookCard.accountBody` is a function of props;
  `declaredAccountBody(type, props)`), and the mock prints Paimon partition
  labels as the native and the Layout page do (` / `, `NULL`) and LSM levels
  as `L0`, `L1`…
- Rust — **done**: `crates/prisena-orc/src/quick_look.rs` (target = stripes
  × schema columns, label = field name else the id; stripe/column subjects =
  columns × stream kinds, index-section kinds first; a second stream of one
  kind at one crossing sums and opens nothing; `records` null with the
  omission note; ribbon Postscript → File footer → Stripe statistics (only
  when the writer wrote the section) then Stripe footers with one chip per
  stripe, from `OrcMetadataExtents` retained on `OrcSubject` from lengths
  Open already read) and `crates/prisena-avro/src/quick_look.rs` (blocks ×
  size bands; **the band rule every format shares**: band 0 = `[0, 1 KiB)`,
  band k = `[2^(9+k), 2^(10+k))`, occupied bands only, at most 8 with the
  smallest merging upward into one `< 2^e` column and its note, exact
  power-of-two labels; ribbon Header → Writer schema). The model gained the
  `orcStripe`/`orcColumn`/`orcStream`/`avroBlock` identity variants and the
  shared ribbon-member fold (`SourceRibbonMember`, `ribbon_members()`; Paimon
  calls it). `notRetained` is unreachable for ORC and Avro because their Open
  rejects an over-budget inventory instead of retaining a prefix; a
  schema-less ORC structure answers `unavailable`; empty files answer
  `complete { leaves: 0 }`. No ORC flag is drawn: a `dictionary` flag (from
  the column encoding or a `DICTIONARY_DATA` stream) is an owner decision
  recorded in §9. Open reconciliation: the Browser Mock's Avro bands use
  `floor(log2(bytes))` without the 1 KiB floor — align the mock (Phase 5b
  was told the native rule).
- Finding (navigation, out of this plan's scope; see §9): the ORC and Avro
  Outlines materialise only the addressed path, so the ring lights a rendered
  row only on the ORC Column page today; an Avro block row exists only on a
  `block` Route, which has no picture.

### Phase 5 — Iceberg, Delta, Hudi
- Overview accounts from retained inventories (partition tuples/values/paths ×
  classified classes) and ribbons; nested member pages reuse Phase 2/4.
- Rust — **done**: `crates/prisena-iceberg/src/quick_look.rs` (live
  partition tuples grouped by a canonical typed signature × data-file size
  bands then one `delete files` class; data cells publish `deleteRecords: 0`,
  a known zero; ribbon Table metadata with lead `snapshot {id}` → the
  manifest list's file name with one member per manifest occurrence),
  `crates/prisena-delta/src/quick_look.rs` (active-file partition tuples in the
  retained `partitionValues` order × size bands; `deletionVector`; ribbon
  `_last_checkpoint` → checkpoints → commits; one entry point over the local
  and the remote Bound Version), `crates/prisena-hudi/src/quick_look.rs`
  (partition paths × occupied roles; `previous` is never occupied because the
  bound Instant retains one slice per group; `pendingClean` is never flagged
  because a clean plan is Avro the arena does not retain; ribbon Timeline →
  Properties → Metadata table). The **shared size-band helper** now lives in
  `prisena-model` (`size_bands`, `QUICK_LOOK_MAX_SIZE_BANDS = 8`) and Avro
  calls it. `notRetained`/`unavailable` are unreachable for all three: their
  Opens reject an over-budget inventory. Two path dependencies on
  `prisena-model` were added (Iceberg, Hudi). **Two rules settled at the end
  of Phase 5, native and mock alike:** (1) a reading above 2^53 − 1 (the
  largest count a JSON reader keeps exact) is withheld — counts publish as
  undeclared, sizes at the bound — and the account notes how many
  (`QUICK_LOOK_MAX_SAFE_READING` in `prisena-model`; the tracked Iceberg
  fixture's 9007199254740997 rows exercise it); (2) every sum is
  null-preserving for records and delete records alike and the sum of
  nothing is a known zero (`LoadSum` natively; `sumLoads` / `EMPTY_LOAD` in
  `quickLookModel.ts` and the Browser Mock — the frontend's earlier
  skip-null asymmetry is gone). The mock was aligned to the native on Iceberg
  labels, binary partition values (payload alone) and Delta label order;
  column/row key grammar still differs (not load-bearing).
- Frontend — **done**: adapters `src/components/iceberg/quickLookIceberg.ts`,
  `src/components/delta/quickLookDelta.ts`, `src/components/hudi/quickLookHudi.ts`
  (every whole-table page → `target`, the card on the Overview only; a
  nested member page with a Parquet `within` delegates to the Parquet adapter
  with the member's file reference; every head and cell `identity: null`,
  so no drill and no ring — the Outline dispatch answers nothing explicitly
  rather than falling through to Parquet). Browser Mock: Iceberg = live
  partition tuples × data-file size bands then one `delete files` class
  (flag `deleteFile`, `deleteRecords` on that column), ribbon Table metadata
  → Manifests; Delta = partition tuples × size bands (flag `deletionVector`),
  ribbon `_last_checkpoint` → checkpoints → commits; Hudi = partition paths ×
  `base` / `log` / `previous` roles (`records` null with the omission note;
  `pendingClean` from a pending clean naming the file's group or partition,
  guarded against the empty partition path), ribbon Timeline → Properties →
  Metadata table. **The size-band rule is now one shared mock helper** with
  the native rule (1 KiB floor, ≤ 8 bands, smallest merge upward) used by
  Avro, Iceberg and Delta. A mock Session leak between test files (a
  `freshMockOverview` never closed) was the cause of the one failing Iceberg
  API test; the three new test files now close their Sessions. Open
  reconciliation with the native Iceberg (labels only, not load-bearing):
  the mock labels the manifest head `Manifests` and leads the metadata head
  with the format version, the native uses the manifest-list file name and
  `snapshot {id}`; the mock keys classes by index, the native by lower bound.

### Phase 6 — Acceptance and archive
- Light/dark and 1080×700 checks; native smoke matrix rows for Quick Look;
  `docs/PROTOTYPE_GOVERNANCE.md` row (Graduated); prototype moved to a
  throwaway branch; README capability summary; `EVALUATION.md` closed.
- **Done (2026-09-03):** light/dark 1080×700 Browser Mock checks for every
  format's pictures; smoke step 14 in `AGENTS.md`; the governance row; the
  README row; the evaluation closed against production. **Owner actions done
  (2026-09-04):** step 14 ran in the Tauri app (`./run-dev.sh`) and
  confirmed the pictures, ADR-0087 moved from Proposed to Accepted on that
  evidence, and `prototypes/paimon-quick-look/`,
  `paimon-quick-look-prototype.html` and the `prototype:paimon-quick-look`
  script moved to the throwaway branch `archive/paimon-quick-look` (at
  `993e108`) and left the tree.

### Phase 7 — Two states of detail: folded or all (owner, 2026-09-03)

The owner's rule, after seeing Phases 2–5 in the Browser Mock: once "load
all" has been clicked nothing may be elided any more, on either axis; before
it, the whole layer is shown in an elided form when it is too long; there is
never a state that is both elided and not fully loaded; the lineage ribbon
above the matrix may keep its fold. Phases 2–5 had three reductions stacked —
the native fold into ranges, the card's 24-row cap over those ranges, and one
range opened in place — which is exactly the mixed state the rule forbids.

- **Contract.** `QuickLookRequest { subject, detail: "folded" | "all" }`.
  `QuickLookRange`, `QuickLookAxis` and `range` leave the request, the
  account, the keys, the decoder, the IO and the card; `QuickLookAccount`
  carries `detail`. `QuickLookHead.folded` stays (a folded head still says how
  many members it stands for). Keys: `quickLookKey({ subject, detail },
  fileReference)`.
- **Folded** (the Route's ask; the default picture). Rows fold into at most
  **24** ranges and columns into at most **48**, and only when an axis is
  longer than that; the fold arithmetic (even split, `rows:{a}-{b}` keys,
  `#a–#b` labels, the fold note) is unchanged. Cells ≤ 1,152. Every margin and
  total counts every member. A folded head carries no identity; a click on
  a folded head or cell is the strip's own ask (2026-09-04, after the owner
  found folded cells dead): it loads the whole layer and lands on the first
  member the node stood for, pinned. A short layer folds nothing and shows
  no strip.
- **All** (the strip's ask). No folding on either axis and no cap: every
  member is a head. Bounds: rows ≤ **2,048**, columns ≤ **256**, cells ≤
  **32,768**; beyond any of them the account answers `notRetained { axis,
  attempted, limit }` and draws nothing, and the folded picture stands with
  the strip stating the bound. These three constants are owner-adjustable
  (`prisena-model` and `QUICK_LOOK_LIMITS` alike).
- **The strip.** Drawn under the folded picture whenever the folded account
  has any folded head: it states the fold ("320 Row Groups drawn as 24
  ranges · 12 Columns") and offers **Load all 320 × 12**. While the `all`
  account is in flight it reads "reading…"; when the account is refused it
  states the bound; once it lands the card draws it in place of the folded
  one. The choice is the Tab's, per subject key (`quickLookExpanded`), until
  the Tab closes; the `all` account lives in the Session under its own key.
  The Route never asks for `all`.
- **Geometry.** A wide `all` picture scrolls horizontally inside the card
  (scrolling is not elision); a tall one grows the page, as the owner asked
  in round seven. Cell width has a floor so 256 columns stay readable.
- **Ribbon.** Unchanged: 16 heads × 12 members with the overflow chip.
- **Tests.** Every format's range tests are replaced by: the folded shape at
  the new bounds; the `all` shape equal to the source inventory with no
  `folded` head; the refusal beyond a bound; the strip's three states; the
  Tab remembering the choice.
- 7a (Rust) — **done** (2026-09-03; 674 workspace tests): `QuickLookDetail`
  with `#[serde(default)]` to `folded`; the six bounds reached through
  `QuickLookDetail::{max_rows, max_columns, max_cells}`; `folded` never
  refuses (24 × 48 = 1,152 makes the cell bound unreachable there); `all`
  refuses rows, then columns, then cells by name; the cell bound is a
  `notRetained` the card reads, no longer a hard error. Two facts to carry
  into the frontend: a target's ribbon is present in **both** states (the
  same subject), and `notRetained` is now reachable for every format from
  the `all` bounds alone (a table inside its Open budget but past 2,048
  partition tuples). No tracked fixture exceeds 24 rows or 48 columns, so
  every folded account is unchanged apart from `detail` replacing `range`.
- 7b (frontend) — **done** (2026-09-03; 1254 frontend tests): the folded
  key is the subject key (what the Route asks, what `quickLookExpanded`
  holds); `onExpand` dispatches the expand and asks `all`; both keys' states
  reach the card, which draws the `all` account once it lands and the folded
  one otherwise (`drawnQuickLookState`); the mount ask covers both details
  when the Tab remembers the choice; the Outline ring reads the drawn
  account. The strip (`.quick-look-fold`) states the fold with true member
  counts read off the heads, then "Load all R × C", "reading…", the refusal
  with the axis and bound, a failure with the offer again, or "All R × C
  drawn. This tab remembers the choice until it closes." The Browser Mock
  builds one inventory per format and hands it to one shared `withDetail`
  transform (fold at 24/48, `all` within bounds, `notRetained` beyond, ribbon
  kept in both states). A folded cell that holds exactly one source cell
  keeps its identity (one leaf is one node); folded heads never do. The
  row-head column is not sticky during horizontal scroll (its background is
  transparent by design). The column fold and the sideways scroll are
  exercised by a synthetic 120-column Parquet fixture in the tests; the
  seeded demo stays at 12 columns. Two fixes after the smoke: the grid is
  the card's width (not `max-content`) with row-head / total tracks at
  72 / 64 px minimum and a 20 px cell floor, so twelve columns fill the card
  and only floors past the width scroll; and once the whole layer is drawn
  the strip states only that, not the fold it replaced.
- **Performance rules (owner's review, 2026-09-03: "hover 会卡").** Measured
  in the Browser Mock on the 320 × 12 `all` picture, a pointer move cost
  ~200 ms; the causes and the rules that fixed them, in the card
  (`QuickLookCard.tsx`) and its CSS:
  1. No React state per pointer move. The tip's position goes straight to
     its element as a `transform`; the node under the pointer lives in a tiny
     external store that only the tip subscribes to (`useSyncExternalStore`),
     so a crossed cell re-renders the tip and nothing else.
  2. The Tab is told where the pointer rested (80 ms), not every cell it
     crossed: a Tab re-render is the whole workbench. React draws the rested
     or Outline-driven ring (`.is-hover`); the live ring is three overlays.
  3. Nothing in the grid changes on a pointer move. A class, `opacity`,
     `filter` or `z-index` change on one of thousands of cells repaints the
     whole picture (~40 ms); the live ring is therefore three overlays on
     their own compositor layer (`.quick-look-ring`, `will-change:
     transform`), and the cell `:hover` filter and head `:hover` rules are
     gone. The rested `.is-hover` / `.is-pinned` rings are inset box-shadows
     with no `z-index`.
  4. The tip renders through a portal under `document.body` with
     `contain: layout paint style`: the card is a size container
     (`container-type: inline-size`), which makes it the containing block of
     a fixed-position descendant, so a tip inside it laid the whole card out
     again on every text change (~25 ms).
  5. Rows, column heads, column margins and the table twin are memoised
     (`PictureRow` etc.) so the rested-hover and pin re-renders touch only
     the rows that changed.
  Residual per-crossing cost in the harnessed browser is dominated by text
  mutations in a large DOM (an accessibility observer), which the Tauri app
  does not carry. Geometry: the grid is `fit-content` with a 32 px cell
  floor and 96 / 80 px head minimums, so a picture keeps readable cells and
  scrolls sideways rather than narrowing.
- **Colour scale (owner's review, 2026-09-03: "全部都是一个数值的话就都是红色").**
  Colour no longer normalises against the heaviest cell (which drew every
  cell of an evenly spread layer red — each was "the heaviest"). It reads
  each cell against the **even share**: the layer's declared load on the
  chosen metric ÷ the cells that declare it (`evenShare`), in doublings
  (log₂) clamped to a span the reader picks (Range 2× / 4× / 8×, default
  4×; `sharePosition`). The even share sits at the yellow stop
  (`QUICK_LOOK_EVEN_POSITION = 0.25`): the ramp cools to green below it
  (1/4× at the low end) and warms through orange to red above it (4× at the
  high end), so three quarters of the ramp's contrast go to what is heavier
  than its share. Zero load stays the empty surface; an undeclared metric
  stays the caveat. The legend reads `≤ 1/4× · ramp · ≥ 4× · 1× = {even
  share}`; the same colour therefore means the same skew in every picture.
  The margin bars keep their max-relative lengths (a length is not a
  colour). The Scale control (linear / √) is gone: a log ratio needs no
  curve.
- Gate as Phase 2; Browser Mock smoke of the Parquet demo (320 Row Groups →
  24 ranges → Load all → 320 rows), a wide Paimon layout, and a refused
  `all`.

### Phase 8 — Colour against the even share, productised (owner, 2026-09-03)

The owner's rule: a layer whose cells all carry the same load must not draw
red; colour is a reading of skew, not of "how close to the heaviest cell".
The scheme landed in `quickLookModel.ts` (`evenShare`, `sharePosition`,
`QUICK_LOOK_EVEN_POSITION`) and the card (Range control, legend) on
2026-09-03; this phase makes it complete and stated.

- **The reading.** For the chosen metric, the **even share** is the layer's
  declared load ÷ the member crossings that declare it, where a folded cell
  stands for `(row.folded ?? 1) × (column.folded ?? 1)` crossings. A cell's
  **expected** load is the even share × the crossings it stands for; its
  colour is `log₂(value ÷ expected)` clamped to the span (Range 2× / 4× / 8×,
  default 4×): the even share sits at the yellow stop
  (`QUICK_LOOK_EVEN_POSITION = 0.25`), the ramp cools to green below it and
  warms through orange to red above it. A head's expected load is the even
  share × its members × the other axis's members, so a head and its cells
  read on one scale. Zero load stays the empty surface; an undeclared metric
  stays the caveat; the margin bars keep max-relative lengths.
- **Why per member crossing, not per cell.** The folded picture's ranges are
  uneven (13 and 14 Row Groups in the demo); an even share per *cell* would
  paint the 14-member range warmer than the 13-member one on a perfectly
  even file — a skew the fold invented. Weighted by members, an evenly
  spread layer is yellow in both states of detail.
- **What the reader is told.** The legend reads `≤ 1/4× · ramp · ≥ 4× ·
  1× = {even} per {row} × {column}` (the singular axis words). The tip and
  the pinned strip state the node's ratio on the current metric
  (`1.4× of its even share`), for heads and cells alike. The axes caption
  gains one sentence: colour is each cell against its even share.
- **Frontend only.** The native contract is untouched: the share is a
  reading of the account the card already holds.
- **Tests.** Uniform members under uneven ranges are yellow in `folded` and
  `all`; a cell at 3× is red at Range 2× and orange at 4×; heads and cells
  share the scale; the legend's per-crossing wording; the tip's ratio line;
  records-undeclared cells are left out of the share; zero is still empty.
- **Docs.** `CONTEXT.md` gains **Even share**; ADR-0087 gains a section
  (with the rejected alternative: normalising against the heaviest cell);
  the README row says colour reads skew against the even share.
- 8 (frontend + docs, one agent) — **done** (2026-09-04; 1265 frontend
  tests): `quickLookModel.ts` gained `declaredValue`, `headMembers`,
  `axisMembers`, `cellCrossings`, `headCrossings`, `evenShare` (total ÷
  crossings), `expectedLoad`, `shareRatio`, `shareLine`; `sharePosition`
  now takes the node's expected load; `axisFold` and the scale count
  members the same way. The card's `PictureNode` carries `scale` (load +
  crossings; `null` for ribbon chips), `nodeLines` appends the ratio at
  render for the current metric, `indexNodes` / `SelectionStrip` are
  exported for the tests; memoisation, tip store, portal, overlays and the
  rested-hover dispatch untouched. Rendered: legend `1× = 2.45 MiB per Row
  Group × Column` (the same even share in both states of detail); caption
  `… · Colour reads each cell against its even share: yellow is even,
  green is lighter, red is heavier.`; tip and strip `Against the even
  share · 1.4×` (or `not declared`). Docs: CONTEXT **Even share**, ADR
  section "Colour against the even share" plus the rejected "normalising
  against the heaviest cell", README clause. Observation recorded, no
  action: on `records` a Parquet Row Group head reads ≈ 1/12× because the
  head declares rows while its cells declare per-column values.
- Gate as Phase 2 (frontend); Browser Mock smoke: the Parquet demo folded
  and all (rows yellow, columns skewed), the Avro single cell yellow.

### Phase 9 — Column totals as a horizontal list (owner, 2026-09-04)

The owner's ask: the vertical bars under the columns should read
horizontally, like the row totals. Today the column margin is a row of
vertical bars under the grid whose value texts collide at the 32 px cell
floor ("337 MiB1.06 GiB…"); it becomes a list under the grid in the row
margin's own language.

- **The list.** Under the scroll wrapper (full card width, never scrolled
  sideways) and above the fold strip: a header line (`Column total` ·
  the metric word · `vs 1×`), then one line per column head in axis order —
  `label · bar · value · ratio` — and a footer line `This target ·
  {grand total}` with no bar (it is not on the columns' scale). Label = the
  column's `label` (mono, truncated, `title` carries the whole); a folded
  column's line says how many columns it stands for (`foldedStands`). Bar
  length = the column's load ÷ the heaviest column's load on the current
  metric (the row bars' rule); bar fill = the column head's own ramp colour
  (`sharePosition(value, expectedLoad(even, headCrossings(column, …)),
  span)` through the LUT), the empty surface when it has none. Value =
  `formatMetric` on the current metric; ratio = `shareRatio` as `1.4×`, or
  the undeclared word. Order is the axis's order, never by size (ADR-0087's
  rejected "heaviest first").
- **Linkage.** Each line carries the column's node key as `data-node`, so
  the card's one delegated pointer path already gives it the tip, the pin
  and the drill, and the live overlay ring lands on the grid's column head.
  A line shows `is-pinned` when its column is pinned and `is-hover` for the
  rested / Outline hover only (no per-move class toggling — Phase 7's
  performance rules stand).
- **Removed.** The grid's bottom margin row (`Column total` head cell, the
  vertical bars, `.quick-look-total`) and their CSS. `quickLookMaxima.column`
  still sizes the list's bars; `.row` the row bars.
- **Two states.** Folded: at most 48 lines. All: one line per column, no
  elision (the owner's two-state rule); the list never scrolls.
- **Tests.** One line per column in axis order; bar widths against the
  heaviest column; ratio and undeclared wording; the folded line's member
  count; the footer's grand total; `data-node` on every line; the old
  bottom-margin assertions replaced; everything else green.
- **Docs.** ADR-0087: one paragraph on the margins (row totals beside the
  rows, column totals as a list beneath, both horizontal, the grand total
  as text). Plan status here. Frontend only.
- 9 (one agent) — **done** (2026-09-04; 1272 frontend tests):
  `PictureColumnTotals` (memoised, exported for the tests) after the scroll
  wrapper and before the strip: `.quick-look-columns` with a header note
  (`Column total · {metric} · vs 1×`), one `button.quick-look-columns__line`
  per column head carrying `data-node`, `is-range` and the `foldedStands`
  wording when folded, a `.quick-look-bar.is-list` whose fill is the head's
  own ramp colour, the value and the ratio from `shareLine`, and a footer
  note with `subjectLabel` and the grand total. The grid's bottom margin row,
  `PictureColumnMargins` and `.quick-look-total` are gone. The list bar's
  radius is `var(--radius-control)` because the visual-contract test forbids
  literal radii between 4 and 12 px. Hover / pin / drill reach a line through
  the card's delegated pointer path; `is-hover` on a line follows the rested
  key only.
- Gate as Phase 2 (frontend); Browser Mock smoke on the Parquet demo folded
  and all (12 lines, hover a line rings the head, the tip reads the
  column) and on a wide layout (the list stays full-width while the grid
  scrolls).

### Phase 10 — A Parquet column head opens the column's page (owner, 2026-09-04)

The owner's report after the native smoke: clicking a column still does not
open the column's page. Phase 2 gave the Parquet target picture's column
heads no identity ("one column across every Row Group is not one node"), so
a click pins the reading instead of opening anything — but Parquet does have
the column's own page, the Schema field page (`schema-field { fieldId }`),
whose id is the leaf column's dotted path (the native mints `SchemaField.id`
from the path, and `column.path().string()` is the same string). The column
head, and the column-total line beneath the grid, open it.

- **Contract.** `QuickLookIdentity` gains `parquetColumn { column: number;
  fieldId: string }` — the leaf column's ordinal and its Schema field id (the
  dotted path). Only the Parquet **target** picture carries it: a Row Group
  page's columns are page positions, a Column Chunk page's row is the chunk.
  ORC's Overview columns keep `null` (an ORC column has no page outside a
  stripe), Paimon's bucket ids keep `null` (no page). A path longer than the
  label bound (128 bytes) publishes no identity and a note, never a refused
  account.
- **Native.** `QuickLookIdentity::ParquetColumn { column, field_id }` in
  `prisena-model`; the Parquet target projection sets it on every column
  head; the serialisation test and the "column heads have no identity"
  assertion change accordingly; core and IPC tests re-run.
- **Frontend.** Decoder accepts the variant (`fieldId` non-empty, bounded
  like a label); `quickLookParquet.ts` maps it to
  `parquetRoute({ page: "schema-field", fieldId })`, Outline id
  `schema-field:{fieldId}`, label `Column {fieldId}` (new catalog key), and
  `parquetQuickLookOutlineIds` includes the column heads. A column head with
  an identity is drawn as a drill (`is-drill`, the drill aria-label / title;
  no chevron — the head is 32 px wide) and the column-total line beneath the
  grid drills through the same node; the Browser Mock's Parquet target gives
  every column head the identity. Tests: adapter mapping, Outline ids, label,
  the head's drill affordance, the list line's drill, the decoder.
- 10a native — **done** (2026-09-04; 675 workspace tests):
  `QuickLookIdentity::ParquetColumn { column, field_id }` serialising as
  `{"kind":"parquetColumn","column":7,"fieldId":"payment.type"}`; the target
  projection's column heads carry it when the path fits the label bound,
  else `null` with the note "N Columns open no Schema field page: a field is
  addressed by the leaf's whole path, and theirs is empty or longer than 128
  UTF-8 bytes"; page-position heads still open nothing (asserted); the core
  dispatch and the IPC round trip assert the identity over the wire.
- 10b frontend — **done** (2026-09-04; 1279 frontend tests): the decoder
  accepts `parquetColumn` (`column` unsigned, `fieldId` bounded like a
  label); `parquetQuickLookRoute` maps it to `schema-field { fieldId }`
  (the ordinal plays no part), the Outline id is `schema-field:{fieldId}`,
  the label `Column {fieldId}`; a column head with an identity and a host
  draws as a drill (`is-drill`, "Open {label}", no chevron) and so does its
  column-total line, both through the card's one delegated click; the
  Browser Mock's Parquet target gives every column head the identity. A
  member data file's column head opens the member's own Schema field page
  through the page-generic route composition.
- Gate as Phase 2; Browser Mock smoke: click `pickup_at` in the head row
  and in the column list → the Schema field page; the Outline rings
  `schema-field:pickup_at` when the Schema section is open.

### Phase 11 — Narrow layout and the ⓘ popover (owner, 2026-09-06)

Owner review of the Parquet target picture: "页面排版在较窄的时候处理一下，有些缩减了
不太好看，还有提示类的文字可以去掉放到一个 i 的提示组件上，点击或者 hover 可以弹出".
Measured on the Browser Mock at a 480px card: 180px of preamble above the
picture (controls 47, colour caveat 32, ribbon 97 — wrapped with a dangling
arrow and "Bloom filters" alone on its second row — caption 32, notes 16); the
twelve column heads elided to three letters each at every width the owner
looked at (32px tracks, "ven…", "pic…"); the row-margin and column-total rules
keyed to the *viewport* (`@media (max-width: 900px)`) rather than to the card.
Main agent designs, one Opus subagent implements, main agent smokes.

**Fixed decisions (do not re-open):**

- **Q1 — One ⓘ, one popover.** The card header's `actions` slot gets an
  icon-only trigger `button.quick-look-info__trigger` — a 20px circle drawn by
  CSS around a typographic "i" (`aria-label` and `title` = `About this
  picture`; the registry has no `info` mark and the icon system's sources are
  being edited by another session today, so registering one is a recorded
  follow-up, not part of this phase). It opens the existing
  `src/components/overlays/Popover.tsx` (Radix; `side="bottom"`, `align="end"`,
  non-modal, `contentClassName="quick-look-info"`, `ariaLabel` = the same
  words). Open on click (pinned until Escape, outside click or a second click)
  and on hover (open after a 120ms pointer rest on the trigger; close 200ms
  after the pointer leaves both trigger and content, unless pinned). Focus +
  Enter/Space work through Radix. The content is a column of muted 12px
  paragraphs, `max-width: 360px`, one sentence group each, in this order:
  1. the reading guide — `quickLook.captionAxes` / `captionAxesSummed`
     followed by `captionColour`;
  2. the legend sentence — `quickLook.legendEven` (or `legendNoEven`) plus
     `legendLow` / `legendHigh` for the current span, as one sentence: "1× is
     2.45 MiB per Row Group × Column · green at 1/4 of it or less · red at 4×
     or more";
  3. the colour-blind caveat — `quickLook.colourCaveat`;
  4. the classified-axis caveat — `quickLook.classified`, only when
     `!account.columnsNative`;
  5. the pin hint — `quickLook.selectionEmpty`.
  The paragraphs are built by a pure `quickLookInfoParagraphs(account, metric,
  span, t, formats): string[]` in `quickLookModel.ts` (unit-tested), so the
  popover and any future host print the same words.
- **Q2 — What leaves the flow, what stays.** Removed from the card body: the
  `is-caveat` colour paragraph, the axes/colour caption, the classified-axis
  caveat, the empty-selection sentence (when nothing is pinned the selection
  strip renders nothing), and the legend's `__even` sentence (it stays in the
  legend's `aria-label`). Kept inline, because they are states or coverage
  rather than hints: the `metricAbsent` caveat (no cell is coloured), the
  `quick-look-notes` line (what was folded or omitted), the fold strip, the
  column-totals list and its notes, and the pinned reading when there is one.
- **Q3 — The legend stays a ramp.** `≤ 1/4×  [ramp]  ≥ 4×` remains in the
  control row; the ramp is 132px and drops to 96px under a 560px card. It no
  longer takes `margin-inline-start: auto` on narrow cards (see Q6).
- **Q4 — Ribbon arrows lead, they never trail.** In `QuickLookRibbon.tsx` the
  arrow between two groups becomes a leading separator of the *following*
  group (`.quick-look-ribbon__arrow` rendered before every group after the
  first, inside that group's flex item so it wraps with it). A wrapped row
  therefore starts with "→" and no row ends with one. Chips keep their size,
  the ribbon keeps its fold.
- **Q5 — Compact heads write vertically. WITHDRAWN by the owner on 2026-09-06,
  the day it landed** ("列还是不要竖着放，还是之前的设计，横着的，宽度一致不要太长,
  如果太长省略可以点击看全部"). It was implemented as
  `writing-mode: vertical-rl` + `rotate(180deg)` with a 96px height cap on
  `.quick-look-head__label:not(.is-expanded)`, and that one rule was removed
  again; nothing else in the head changed, so Phase 10's shape stands as it
  always did: one horizontal ellipsized line, every track the same
  `minmax(32px, 1fr)`, the whole name in `title`, and a click that opens ONE
  column out to its segments with the drill arrow inside it. Do not reopen
  this: the owner has now stated the rule twice — narrow and uniform by
  default, names on hover, the full name on demand — and a rotated label reads
  as a different kind of thing from every other label in the product.

- **Q6 — The card is the container.** Replace the `@media (max-width: 900px)`
  block in `quick-look.css` with `@container account-card (max-width: 640px)`
  carrying the same three rules (legend margin reset, row-margin bar hidden,
  column-total template tightened), and add `@container account-card
  (max-width: 480px)`: `.quick-look-segmented__label { display: none }` (the
  groups keep their `aria-label`), ramp 96px, `.quick-look-controls` gap
  tightened to `var(--space-1) var(--space-2)`. `.account-card` already
  declares `container-name: account-card`.
- **Q7 — Copy.** New keys: `quickLook.infoLabel` = "About this picture",
  `quickLook.infoLegend` = "1× is {even} per {row} × {column} · green at 1/{factor}
  of it or less · red at {factor}× or more" and `quickLook.infoLegendAbsent` =
  "Nothing at this layer declares {metric}, so no cell is coloured." Existing
  keys are reused verbatim; none is deleted (`captionAxes*`, `captionColour`,
  `colourCaveat`, `classified`, `selectionEmpty`, `legendEven` still render
  somewhere).

**Files:** `src/components/quicklook/QuickLookCard.tsx` (header action, the
removals, the popover mount), new `src/components/quicklook/QuickLookInfo.tsx`
(trigger + popover + hover/pin state), `QuickLookRibbon.tsx` (Q4),
`quickLookModel.ts` (`quickLookInfoParagraphs`), `src/styles/quick-look.css`
(Q1 trigger and content, Q3, Q5, Q6), `src/i18n/en.ts` (Q7), tests
(`tests/quick-look-card.test.tsx`: the trigger is present with its label; the
five hint strings are absent from the card body; the `metricAbsent` and notes
lines still inline; `tests/quick-look-model.test.ts`: `quickLookInfoParagraphs`
for a native-columns account and a classified one), and ADR-0087 gains an
"Amendment 2026-09-06" paragraph (hints behind ⓘ, vertical compact heads,
container-scoped narrow rules). Not in scope: the other Quick Look hosts'
files (they share the card), `design/icon-system/*`, `src/generated/*`,
anything Rust, the other uncommitted change sets.

**Gates:** §8, then the main agent's Browser Mock smoke: the trigger opens on
hover and pins on click; the five sentences are in the popover and gone from
the flow; at a 480px card the ribbon wraps with a leading arrow and the
preamble is ≤ 90px; vertical heads read their full names at 32px tracks and
the expanded head still spells its segments; the 640px and 480px container
steps fire in a narrow *pane* of a wide window (the old media query did not);
light and dark; no console errors.

**Outcome (2026-09-06):** implemented by one Opus subagent (tests 1383 → 1389,
build and `git diff --check` green; main agent re-ran all three). Departures
accepted: metric/span state lifted from `QuickLookPicture` to `QuickLookCard`
so the header's ⓘ can state the current choice; the legend paragraph uses the
single `infoLegend` key, so `legendEven` / `legendNoEven` stay in the catalog
but render nowhere; the ramp's 96px is declared once at the 560px step; four
per-format Quick Look tests that asserted the classified sentence in card
markup now assert `quick-look-head is-classified` (the sentence is asserted in
the model test); hover wiring sits on a `span.quick-look-info__host` around
the popover because `Popover.tsx` forwards no pointer handlers, with a
`pointerdown` flag so a click on a hover-opened popover pins it rather than
closing it. Browser Mock smoke (main agent): at a 584px card the preamble is
controls 47 + ribbon 53 + notes 16 = 116px (was 180); at a 480px card the
segmented labels hide, the ramp is 96px, the controls fit one 26px line, the
ribbon wraps to two rows with "→ Bloom filters" leading the second, and the
preamble is 139px; heads were vertical for one round and are horizontal
again at the owner's word (see Q5); no inline caveat or empty-selection strip remains; the ⓘ
opens on a 0.6s hover with the four paragraphs, pins on click (survives the
pointer leaving), and Escape closes it; a fresh tab reports no console errors.
One measurement caveat: while the Browser pane is not displayed
(`document.hidden`), its screenshots omit portalled fixed layers — the Command
Center's own popover is equally invisible in them — so the popover was
verified by geometry, computed style and `elementFromPoint`, not by pixels.
Registering an `info` mark in the icon system remains the recorded follow-up.

### Phase 12 — The Paimon matrix at scale: ADR-0128 hardening (2026-09-11)

Review of the `paimon-quick-lookup` branch (ADR-0128, one commit) against the
bounds this plan already fixed. The retained Current Revision arena is bounded
at 20,000 data-file identities / partitions / bucket coordinates; beyond that
the layout section is `notRetained` and no picture is drawn, so "large" here
means everything up to that bound. Inside it the landed matrix measured:

| Reading | Landed | Shared card (Phases 7–11) |
| --- | --- | --- |
| Cell geometry | 116px × 66px, three lines of text | `minmax(32px, 1fr)` tracks, 26px cells, one line |
| Folded overview (24 × 48) | ≈ 5,800 × 1,600px, ~8 rows visible | one horizontal scroll, all rows visible |
| Row head while scrolling sideways | scrolls away | — (no sticky head either; fixed here) |
| Colour | `8% + 45% × value ÷ max`, linear | even share in log₂ doublings, 2×/4×/8× span |
| Hover | `setQuickLookHover` per `mouseenter`, class per cell | delegated pointer, transform-moved rings, 80ms rest |
| Keyboard | one `<button>` per cell, ~4,096 tab stops at `all` | delegated `keyAt` |
| Level count on the wire | Paimon post-pass over finished cells | — |
| Bucket file window | page order, so one level's files scatter across windows | — |

Main agent designed; two Opus subagents implement disjoint packages in
parallel (A: presentation, B: contract); main agent runs the gates, smokes the
Browser Mock and writes the ADR-0128 amendment.

**Fixed decisions — Package A (presentation; `src/components/paimon/**`,
`src/styles/paimon-picture.css`, `paimon.picture.*` keys, picture tests):**

- **Q1 — Geometry follows the shared card.** Column tracks come from
  `quickLookColumnTracks` (uniform, 32px floor, ONE column opened out by a
  click — the owner's twice-stated head rule from Phases 10/11). The head row
  is sticky top and the row-head column sticky left inside the card's own
  scroll box; scrolling is never elision. A cell is the shared 26px height and
  prints one ellipsized line: the chosen metric's value. The three readings an
  exact coordinate states — stored bytes, active files, non-empty levels — are
  together in the cell's `aria-label`/`title`, in the pointer tip, in the
  pinned reading (click pins, as the shared `SelectionStrip` does), and as a
  second in-cell line only when the track is ≥ 96px (`data-density="wide"`
  from the same measurement that sizes the tracks). Row virtualization stays;
  the row height is ONE constant published to CSS as `--paimon-matrix-row` and
  read by the virtualizer from the same module — never two literals. A test
  renders a 2,048-row `all` account and asserts the rendered row count is
  bounded by the window plus its two spacers.
- **Q2 — Colour is the even share.** ADR-0087's rule holds for every picture
  and ADR-0128 amended presentation, not colour semantics. Metric ∈
  `QUICK_LOOK_METRICS` (bytes / records / leaves) through the shared segmented
  control, span ∈ `QUICK_LOOK_SPANS` (default 4×); fill from `evenShare`,
  `expectedLoad`, `shareRatio`, `sharePosition`, `buildQuickLookLut`,
  `fillAt`, `readQuickLookRamp`, per member crossing (`cellCrossings`), with
  the even share computed over the whole account whatever the partition filter
  shows (one scale across the account, including filters — ADR-0128). Zero load
  stays the empty surface; an absent crossing stays the dashed `—` and is never
  coloured. **"Levels" leaves the heat selector:** a distinct-level count is
  non-additive and declares no even share, and ADR-0087 makes such a metric a
  stated caveat, not a colour; the count remains a reading in every exact
  cell's text/tip/aria and the folded note stays. The legend ramp and the ⓘ
  popover reuse `QuickLookInfo` + `quickLookInfoParagraphs` with the account's
  own axis words; the inline scale caption moves into the popover. Column
  totals reuse the exported `PictureColumnTotals` under the grid (Phase 9
  shape), which is what answers "which bucket is a thousand small files"; the
  per-row "Total" column goes.
- **Q3 — Hover never re-renders the grid.** One delegated pointer handler on
  the scroll box resolves `[data-node]`; the live highlight is ring overlays
  (cell, row head, column head) moved by `transform` on their own layer; the
  tip is portalled to `document.body` and positioned through a ref; the Tab
  hears `onHover` only after the pointer rests (`QUICK_LOOK_HOVER_REST_MS`,
  exported from where it lives today or moved to `quickLookModel.ts`), and the
  Tab's `hoverKey` renders as `is-hover` only while the pointer is outside the
  picture (the shared `pointerInside` rule). No `setState` per mousemove;
  maxima, even share and LUT memoised on `[account, metric, span]`. Lift the
  shared card's pointer/ring/tip logic into a hook used by both cards only if
  every existing quick-look test stays green unchanged; otherwise implement the
  same pattern locally and record the duplication.
- **Q4 — One tab stop.** `role="grid"` with roving `tabIndex`: arrows move the
  focused cell (the virtualizer scrolls it into view), Home/End reach the row's
  ends, PageUp/PageDown move by the visible row count, Enter/Space opens the
  focused exact cell or row head, Escape unpins. Folded heads and cells are
  `is-drill` and a click or Enter loads all and lands on the first member
  (`foldedReveal`, the shared rule of 2026-09-04) — not when `all` was refused.
- **Q5 — The filter belongs to `all`.** The partition filter renders only when
  no row head is folded; in the `folded` state the fold strip's "Load all" is
  the one way in (two-state rule). Case-insensitive substring over
  `head.label`; an empty result prints `paimon.picture.noMatches`; the colour
  scale and the column totals ignore the filter because they describe the
  account.
- **Q6 — The LSM bar is a share of its level.** A file's bar is its bytes over
  the level column's complete bytes, so it keeps its length across windows; the
  caption says so. For a level with no file in the window: when the window's
  items are level-monotonic, say whether the level's files lie in earlier or
  later windows; otherwise the current generic sentence. The Pager's subject is
  the data-file noun, so the readout is "Next window of Data files".
- **Q7 — Coverage tells the truth about the window.** The host passes the
  pending page *request* (or null), and the card says `pending` only when that
  request is THIS bucket's `dataFileIdentities` window; when the route slot
  holds some other page with nothing pending and no error, coverage is
  `unavailable` with `paimon.picture.windowNotLoaded` — never a spinner-less
  "pending".
- **Q8 — Copy and contract.** Plural forms follow the catalog's `…CountOne` +
  `…Count` convention; bucket heads stay horizontal, uniform and ellipsized with
  the whole name in `title`; only `paimon-(picture|matrix|lsm)` class prefixes
  (the Shell contract test), tokens only, radii `var(--radius-control)`,
  no text under 11px; `<AccountCard id="quick-look" bodyKind="picture">`, the
  `accountBody` protocol, `drawnQuickLookState`/`cardCoverage`, the ribbon in
  its `<details>`, the notes line and every drill target stay as landed.
  Threading the row's partition label through `onDrill` stays deliberately:
  carrying it on every `PaimonBucket` identity would repeat up to 128 bytes per
  cell across 32,768 cells.

**Fixed decisions — Package B (contract; `crates/prisena-model`,
`crates/prisena-paimon`, `src/api/**`, `src/types.ts`, decoder/API tests):**

- **R1 — The projection owns the nested count.** `SourceCell` gains
  `nested: Option<QuickLookNestedCount>`; `Projection::finish` keeps it exactly
  when it keeps the identity (`first && !folded`; a second source cell in the
  slot clears both). The Paimon post-pass over finished cells is deleted;
  `target_account` computes distinct active levels per bucket coordinate in one
  pass over `data_file_identities(arena)` before building cells and sets
  `nested` on each `SourceCell`. Wire shape unchanged. `prisena-model` tests:
  exact keeps, folded row or column drops, two sources in one slot drop, `all`
  keeps.
- **R2 — The decoder validates the shape, not the format.** `nestedCount.kind`
  is any axis kind the decoder already accepts for `rowKind`/`columnKind`;
  `count` is an unsigned integer ≤ `load.leaves` with `(count === 0) ===
  (leaves === 0)`; the cell has an identity and both of its heads are unfolded.
  The `target` / `partition` × `bucket` / `paimonBucket` checks go.
  `QuickLookCell.nestedCount` is typed `{ kind: QuickLookAxisKind; count }`.
  The two `toThrow` regexes in `tests/paimon-lsm-picture.test.tsx` may be
  updated to the new wording; nothing else in that file is Package B's.
- **R3 — Manifest entry kinds are a typed set.** `PaimonManifestEntryKind
  { Add, Delete, Unknown }` (serde lowercase) and a `Copy` bitset newtype that
  serializes as the ordered list, so `manifestEntryKinds: Array<"add" | "delete"
  | "unknown">` is unchanged on the wire and the item carries no heap term for
  it (`shrink_account_item`/`measure_account_item` follow). Convert the other
  `kind: &'static str` fields only if it does not ripple past
  `current_revision.rs`. Decide whether an `occurrence_lookup` miss is reachable
  for a position taken from the same walk: if not, `Unknown` is the typed
  fallback with a comment saying it marks an inconsistency; if it is, count the
  misses and surface them the way the arena surfaces other inconsistencies.
- **R4 — A bucket's file window walks the LSM in level order.** For
  `dataFileIdentities` under `parent: bucketCoordinate`, items are ordered by
  `level` ascending with ties in retained order, at page-projection time for
  that parent only; `parent: null` and every other page keep their order. The
  Browser fixtures apply the same order for the same parent. Tests: every bucket
  page of `partitioned_buckets` and `showcase_pk_dv` is level-monotonic across
  its whole range, its item set equals the unsorted filter and `total` is
  unchanged.

**Not in scope, recorded:** lifting metric/span (and now the filter) into Tab
UI state — the shared card keeps them component-local since Phase 11, so
either both cards move or neither; column virtualization (16 × 256 cells with
overlay hover is within the measured budget); a per-level file page kind (the
picture and the collection share one route window by ADR-0128's own decision);
the dynamic-bucket matrix (a sparse union of bucket ids reads as a ragged
table — an owner question, not a defect).

**Gates:** §8 for both packages, plus the Rust gates for Package B. The
standalone `editor_window_configuration` test's three-second native wait times
out on this machine (ADR-0128 records it); report it, do not hide it. Then the
main agent's Browser Mock smoke: folded and `all` target pictures at a 1,200px
and a 700px card, sticky heads while scrolling both axes, an even-share legend
that reads yellow on an even table, no `mousemove` re-render (frame cost via
`requestAnimationFrame` pairs), arrow-key travel across a virtualized row
boundary, a bucket LSM whose bars keep their length across two windows, light
and dark, no console errors.

**Outcome (2026-09-12):** both packages landed in parallel (A: presentation, B: contract), gates green — frontend 1,622 → 1,650 tests, build, diff-check; Rust 816 → 822, fmt, Clippy; `editor_window_configuration` still times out in its pre-existing native wait. Departures accepted: the stateful pointer hook (rest timer, `pointerInside`, portal, rings) is implemented in both cards while the pure primitives moved to `quickLookPointer.ts`; the two Paimon ⓘ sentences are appended after the shared paragraphs; a Paimon cell drills rather than pins, as in the shared card (pinning stays reachable from the column-total lines); the nested count is gated on `bucket_identity`, so a postponed or negative bucket carries none; `ManifestOccurrence.kind` stays a `&'static str` because converting it ripples into `lib.rs` and `remote.rs`; the bucket window order was already produced by the arena's `BTreeMap` key and is now a stated, tested rule. Browser Mock smoke facts and what remains unverified are in ADR-0128's amendment of 2026-09-12. Follow-up recorded: an `info` mark for the icon registry is still owed from Phase 11.

**Owner review (2026-09-12):** on seeing the landed card the owner asked for
the lineage before the matrix ("lineage在前面，然后才是矩阵") and for the
matrix's text to be designed rather than plain ("矩阵的字可以设计一下，现在太
简单"). Landed by the main agent, superseding Q8's "ribbon in its `<details>`":
the ribbon stands between the controls and the grid exactly where the shared
picture draws it and the disclosure is gone (`paimon.picture.lineage` removed);
heads and values set in the mono face at tabular widths — bucket ids and the
leading reading `500 12px/14px`, partition specs and row totals `11px` — the
second register `11px/12px` at 80% with a middle-dot separator
(`paimon.picture.readingSeparator`), and the frozen head row and row-head
column each carry an inset hairline. `tests/paimon-matrix-picture.test.tsx`
pins controls → ribbon → grid and the absence of any disclosure.

**Owner review, second round (2026-09-12):** "这里排布能不能做一下，能看出具体的
血缘关系". The flat ribbon became a tree for the Paimon target only:
`paimonLineageTree` (pure, `paimonLineageModel.ts`) roots the ribbon at its
`snapshot` head and makes every other head a branch in ribbon order, `null`
for an empty or unrooted ribbon; `PaimonLineageTree.tsx` draws root, a
`<ul>` of branches with a CSS stem and elbows (`paimon-picture-lineage*`),
and each head's members after the shared arrow, through the shared
`RibbonHeadChip` (exported, with a `between` slot the ribbon leaves empty) so
keys, bars and hover are unchanged; it falls back to `QuickLookRibbon` when
there is no snapshot root. Not generalised: the wire carries no parent
relation, and Parquet/ORC/Iceberg/Delta/Hudi ribbons keep Phase 11's row.
Tests: `tests/paimon-lineage-model.test.ts` and the tree assertions in
`tests/paimon-matrix-picture.test.tsx` (root first, one `<li>` per head in
order, members inside their own branch, arrow only where there are members).
Browser Mock: four branches under the snapshot, tree 225px tall at a 1,100px
card (the row was 100px), stem and ticks drawn, matrix unchanged beneath.

### Phase 13 — After the review of 2026-09-12: legible rows, the LSM as a picture, one grid

Review of the five-commit `paimon-quick-lookup` branch (ADR-0128 amended
twice, ADR-0129, ADR-0130) against its own bounds, read in the Browser Mock at
1440 × 920 on the illustrative table with all 1,682 frontend tests green. What
it found, with the numbers that decide this phase:

| Reading | Found | Where |
| --- | --- | --- |
| Row-head track | `minmax(96px, 168px)`, tail ellipsis; `region=east / optional_region=NULL` is already truncated at the mock; column heads open out on a click, row heads have no gesture at all; under row virtualization a content-sized track can resize as different rows are drawn | `paimon-picture.css`, `quickLookColumnTracks` |
| LSM picture | level heading (files · bytes) + file cards + Pager; the only geometry is a file's share of its own level; nothing reads one level against another, so a bucket of 900 small L0 files and three large L4 files is a paged card list, not a shape | `PaimonBucketLsm.tsx` |
| Pointer crossing | matrix rows do not re-render (verified with a MutationObserver); `PaimonRevisionMap` and the column margin subscribe to the immediate pointer, so every crossing re-renders every lineage chip (`RibbonHeadChip` is not memoised) and every column line | `PaimonRevisionMap.tsx`, `LinkedColumnTotals` |
| Metadata reveal | a click on an uncached member scans its collection at 500 items per IPC call — up to 17 calls for 8,192 index entries, more for occurrences — while the arena already holds the items keyed in a `BTreeMap` | `paimonMetadataNavigation.ts` |
| Head-key grammar | `manifestList:{name}` and `indexManifest:{name}` are built by template literal in two modules, with no constructor either imports | `quickLookPaimon.ts`, `paimonMetadataNavigation.ts` |
| The two grids | `PaimonBucketMatrix.tsx` (1,204 lines) has a bounded scroll box, sticky head row and row-head column, row virtualization and a roving one-tab-stop keyboard; the shared `QuickLookPicture` in `QuickLookCard.tsx` (1,796 lines) draws every row at `all` (`account.rows.map`, `overflow-y: visible`) and has no keyboard grid. The format-neutral picture is the less scalable one, and Parquet's 2,048 Row Groups × 256 columns reach that bound more often than Paimon does | both |
| Bounds | the layout account exists only while the Current Revision arena retains ≤ 20,000 data-file identities, partitions and bucket coordinates (`open_budget.rs`); `all` ≤ 2,048 × 256 / 32,768 cells; folded 24 × 48; the bucket file window is 50 per page (setting, 10–500); the partition filter exists only in `all`, so a table of more than 2,048 partitions has no way from the matrix to one partition | `open_budget.rs`, `quick_look.rs`, `applicationSettings.ts` |

Three waves. **Wave 1:** two Opus subagents in parallel on disjoint file sets
(A: presentation; B: contract and navigation). **Wave 2:** one subagent (C:
one grid) after A lands, because it re-bases A's files. **Wave 3:** one subagent (D: a
filtered target subject) after B and C, on the owner's decision of the same
day. The main agent runs the gates after each wave, smokes the Browser
Mock, and writes ADR-0131 when C lands; until then ADR-0128's sentence that
Paimon owns the matrix presentation stands.

**Package A — presentation.** May edit `src/components/paimon/**` except
`quickLookPaimon.ts`; `src/components/quicklook/QuickLookRibbon.tsx`;
`src/components/quicklook/QuickLookCard.tsx` only to extract one memoised
column-total line from `PictureColumnTotals`; `src/components/quicklook/quickLookModel.ts`
only to give `quickLookColumnTracks` its row-head parameter and to export the
one helper S3 needs; `src/styles/paimon-picture.css`; `src/styles/quick-look.css`
only for the extracted line; `src/i18n/en.ts` (new keys); tests
`tests/paimon-matrix-*.test.*`, `tests/paimon-lsm-picture.test.tsx`,
`tests/quick-look-paimon.test.tsx`, `tests/paimon-lineage-model.test.ts`, and
an existing `tests/quick-look-*.test.tsx` only where a query has to follow the
extraction. Nothing under `src/api`, `src/workbench`, `src/types.ts`,
`src/App.tsx`, `crates`, `src-tauri`, `docs`, `prototypes`.

- **S1 — The row-head track is fixed, and the corner opens it out.** In the
  virtualized matrix the row-head track is never content-sized: it is
  `QUICK_LOOK_ROW_HEAD_TRACK.max` (168px) by default and
  `QUICK_LOOK_COLUMN_EXPANDED_CAP` (320px) when opened out, as one
  component-local boolean that resets with the account like `expandedColumns`.
  The corner cell is the control, built exactly as `MatrixColumnHead` builds a
  bucket head: the cell itself is the roving stop at (−1, −1) — `clampFocus`
  stops skipping the corner — with `data-action="toggle-row-heads"`,
  `aria-expanded`, a click or Enter/Space toggling it, its accessible name the
  two axis words it already prints, and its `title` the action in the row axis
  word (`paimon.picture.widenRows` / `paimon.picture.narrowRows`, with `{kind}`).
  The label stays one line, nowrap, tail-ellipsized, whole in `title` and in
  the `aria-label` (unchanged). `quickLookColumnTracks(columns, expanded,
  rowHeadTrack?)` takes the row-head track as an optional third argument whose
  default is today's shared `minmax`; `paimonMatrixTrack` and
  `paimonMatrixDensity` take the row-head width they subtract as a parameter
  instead of reading the shared maximum. Tests: the template's first track is
  `168px` and then `320px` across the toggle, never `minmax`; the corner is
  reachable by arrow travel and toggles by keyboard; density is computed against
  the wider track after the toggle.
- **S2 — The LSM has its level margin.** Between the totals strip and the level
  sections, the picture draws the shared `PictureColumnTotals` over the bucket
  account's columns — the levels — in the Phase 9 shape: label · bar · value ·
  ratio vs 1×, one line per level in level order, folded lines stating what they
  stand for, `drills={false}`, `rowMembers` from `axisMembers(account.rows)`,
  `columnMax` from `quickLookMaxima`, the ramp and LUT from
  `readQuickLookRamp`/`buildQuickLookLut`, the even share from
  `evenShare(account, metric)` so 1× is the bucket's load per level. Above it,
  the same two `Segmented` controls the matrix draws — metric ∈
  `QUICK_LOOK_METRICS`, span ∈ `QUICK_LOOK_SPANS` (default 4×) — owned by
  `PaimonQuickLookCard` like the matrix's (Phase 11: the ⓘ can only state the
  choice if the choice sits above both), and the bucket ⓘ prepends the shared
  `quickLookInfoParagraphs` to `paimon.picture.lsmBasis` so 1× is stated. The
  margin's lines carry the level's `columnNodeKey`, which is the key the level
  heading already lights on, so the Tab's one rested hover rings both: the LSM
  delegates `mouseover`/`mouseout`/`focus`/`blur` on the margin to
  `reportRestedHover` the way the heading does. A click on a line expands that
  level's section if collapsed and scrolls it into view. The file cards and
  their bars are unchanged: a file's bar is still its share of its own level's
  complete bytes (ADR-0128 amendment). The margin does not scroll with the file
  list. Tests in `tests/paimon-lsm-picture.test.tsx`: one line per level in
  level order with the level's bytes and its ratio; switching the metric changes
  the values; a margin line and its level heading share one `data-node`; the
  file bars are unchanged; the ⓘ states 1×.
- **S3 — A pointer crossing re-renders only what changed.** `RibbonHeadChip`
  and `RibbonMemberChip` become `memo` components. `PaimonRevisionMap` hands
  each branch only the part of the active key that names it — a `withinHead`
  helper beside `withinRow` (exported from `quickLookModel.ts`), `null` for
  every other branch — and a stable `between` element (a memoised arrow, not a
  new element per render), so a crossing re-renders the branch the pointer left
  and the one it entered. `PictureColumnTotals` renders a memoised
  `ColumnTotalLine` per column with `hovered` and `pinned` booleans, so a
  crossing re-renders two lines. Verification: a test that mounts the target
  picture, moves the tip store from one cell to another in the same column and
  asserts through a `MutationObserver` (or a render probe the test owns) that
  no lineage branch and no column line mutated; then to another column and
  asserts only two lines mutated. If happy-dom cannot observe it, say so in the
  report and measure it in the Browser Mock instead.
- **S4 — Copy and contract.** Plural forms follow `…CountOne` + `…Count`;
  every new control has a name; no text under 11px; tokens only; radii
  `var(--radius-control)`; class prefixes `paimon-(picture|matrix|lsm)` for
  Paimon files and `quick-look-*` for shared ones (the Shell contract test);
  no new i18n key duplicates an existing `quickLook.*` one.

**Package B — contract and navigation.** May edit `crates/**`, `src-tauri/**`,
`src/api/**`, `src/types.ts`, `src/workbench/**`, `src/App.tsx` (callback
plumbing only), `docs/ARCHITECTURE.md`, and in
`src/components/paimon/quickLookPaimon.ts` ONLY the three head-key template
literals (at lines 306, 316 and 340 as of this record — re-read first); tests
`tests/paimon-metadata-navigation.test.ts`, `tests/paimon-current-revision-api.test.ts`,
`tests/paimon-current-revision-state.test.ts`, `tests/workspace-bindings.test.ts`,
`tests/inspector-workbench-shell.test.tsx` (a pinned handler count only), and
Rust tests. Nothing else under `src/components`, nothing under `src/styles`,
`src/i18n`, `docs/decisions`, this plan, or `prototypes`.

- **T1 — One native window replaces the scan.** A new command answers "which
  window of this collection holds this reference": `locate_paimon_account_item`
  with `{ kind, parent, reference, limit }` returns the `PaimonAccountPage` that
  `get_paimon_account_page` would return for `offset = index − index mod limit`
  — the same order (`window_items`), the same bounds (`page_bounds`), the same
  shape, proven by a test that compares the two — or a contextual error when
  the reference is not in that collection under that parent. The reference is
  the item's own primary reference for its kind (`manifestOccurrenceReference`,
  `indexEntryReference`, `dataFileIdentityReference`, …); add one accessor on
  `PaimonAccountItem` if none exists. It performs no source I/O and retains
  nothing new. The seam end to end: Rust fn → `src-tauri` command →
  `inspectorApi` → Browser mock in `paimonBrowserFixtures.ts` (same order via
  its `windowItems`) → the existing page decoder → an IO callback.
  `resolvePaimonMetadataDestination` keeps cached pages first and every guard
  (`canContinue`, the section-status gate, the masked transport failure), then
  makes ONE locate call instead of the loop, validates the returned page as it
  validates one today (kind, parent, limit, `total` against the known total,
  `items.length ≤ limit`, and that the page holds the target under its
  declaring head — else the same "does not match" error), and returns `null`
  for a page whose status is not `available`. Tests: "walks bounded retained
  pages" becomes "locates through one native window"; the declaring-head,
  late-completion, close and masked-failure tests stay; the totals/identity
  test adapts to the located page. `docs/ARCHITECTURE.md`: a row in the
  command table and the ADR-0130 paragraph rewritten from "pages of at most
  500 items" to one located window.
- **T2 — Typed head keys.** `paimonManifestListHeadKey(name)` and
  `paimonIndexManifestHeadKey(name)` in `src/workbench/paimonCurrentRevisionState.ts`
  mint the grammar the native ribbon mints, and the four comparison sites (two
  in `paimonMetadataNavigation.ts`, three literals in `quickLookPaimon.ts`;
  the `manifest-list:{role}:{name}` Outline id on line 307 is a different
  grammar and stays) call them. A test pins both strings against the fixture's
  ribbon heads so a native rename fails loudly here.
- **T3 — The bounds are stated where limits live.** `docs/ARCHITECTURE.md`'s
  Paimon picture paragraph states the ceiling in words: the layout account and
  therefore the matrix exist only while the arena retains ≤ 20,000 data-file
  identities, partitions and bucket coordinates (the `open_budget.rs` policy),
  beyond which the target picture is `notRetained` with axis, attempted and
  limit; the `all` bounds (2,048 rows, 256 columns, 32,768 cells); the folded
  bounds (24 × 48); the bucket file window default (50, setting 10–500). B
  reads `cardCoverage` and reports whether the Paimon card prints that reason
  when the layout section was cut at Open; it does not edit the card.

**Package C — one grid (Wave 2, after A).** May edit `src/components/quicklook/**`,
`src/styles/quick-look.css`, `src/components/paimon/PaimonBucketMatrix.tsx`,
`src/components/paimon/paimonMatrixModel.ts`, `src/styles/paimon-picture.css`,
and every `tests/quick-look-*.test.tsx`, `tests/paimon-matrix-*.test.*`,
`tests/vscode-shell-visual-contract.test.ts`.

- **U1 — The shared picture gets the matrix's scroll box.** Bounded height
  (`max-height: min(560px, 68vh)`), sticky head row and sticky row-head column
  inside the card's own scroll box, row virtualization on one published pitch
  (`--quick-look-row`), the roving one-tab-stop keyboard (arrows, Home/End,
  PageUp/PageDown, Enter/Space, Escape), the fixed row-head track and the
  corner toggle from S1. `paimonMatrixModel.ts`'s pure maths move under
  `quickLookModel.ts` (or a sibling `quickLookGrid.ts`) with `QUICK_LOOK_*`
  names; the `PAIMON_MATRIX_*` names go.
- **U2 — Paimon's matrix becomes a configuration.** `PaimonBucketMatrix.tsx`
  keeps only what is Paimon's — the `PaimonRevisionMap` wrapper, the
  nested-count reading line, the partition label that travels with a drill, the
  client-side `all`-only filter, the two Paimon ⓘ sentences — and draws no
  grid markup, pointer handler, keyboard handler or tip of its own: under 300
  lines. The shared picture offers at most four injection points, named in the
  report (a wrapper around the picture body, extra reading lines per cell, extra
  controls, a row predicate).
- **U3 — The twin stays whole.** `PictureTwin` is never virtualized: it is the
  accessible whole table. Everything else follows the virtualized grid.
- **U4 — Tests.** Every existing test stays green unchanged, except tests that
  assert the un-virtualized DOM (row counts, every cell present) or Paimon-only
  selectors (`.paimon-matrix-*`), each updated with a one-line reason listed in
  the report. The 2,048-row `all` test moves to the shared card. The
  `paimon-matrix-*` CSS rules go when nothing uses them; the Shell contract
  test's prefix rule holds. Main-agent smoke: Parquet target (Row Groups ×
  Columns) folded and `all`, Paimon target and bucket, light and dark, 1440 ×
  920 and 1080 × 700.

**Package D — a filtered target subject on the target's own scale (Wave 3).**
Owner decision of 2026-09-12: "D 用整表的色标，进线协议，启动吧" — the filter
earns wire status, and a filtered picture is coloured on the WHOLE target's even
share. Runs after B and C land, because it edits both of their file sets. May
edit `crates/**`, `src-tauri/**`, `src/api/**`, `src/types.ts`, `src/workbench/**`,
`src/App.tsx`, `src/components/workbench/InspectionSessionOutline.tsx`,
`src/components/paimon/PaimonQuickLookPicture.tsx`, `PaimonQuickLookCard.tsx`,
`PaimonBucketMatrix.tsx`, `PaimonRevisionMap.tsx`, `quickLookPaimon.ts`,
`src/components/quicklook/**`, `src/styles/**`, `src/i18n/en.ts`,
`docs/ARCHITECTURE.md`, and every test those touch. Not `docs/decisions` (the
main agent writes ADR-0132), not this plan, not `prototypes`.

- **V1 — The filter is a subject, never a state.** `QuickLookSubject::Target`
  gains `row_filter: Option<String>` (`serde(default,
  skip_serializing_if)`, so `{ "kind": "target" }` is unchanged on the wire in
  both directions), bounded by `QUICK_LOOK_MAX_ROW_FILTER_BYTES = 128`, trimmed,
  refused with a contextual error when empty after trimming or over the bound.
  A filtered subject has its own folded/all pair, its own `expanded` flag and
  its own bounds — the two-state rule holds per subject, and the picture is
  never both elided and partially filtered. The filter changes which subject is
  drawn; it never changes the state of one.
- **V2 — The shared projection applies it, so no format can ignore it.**
  `Projection::finish(detail, notes)` becomes `finish(&request, notes)` and
  reads the detail and the row filter from the request; every format's call
  sites change mechanically. Before folding and bounds, rows whose `label`
  contains the filter case-insensitively (`to_lowercase()` on both sides — the
  same rule the frontend's `toLocaleLowerCase().includes` applied) survive with
  their cells; every column head is kept, with or without surviving cells, so
  the column set is stable across filters. The account publishes
  `row_filter: Option<QuickLookRowFilter { text, matched, of }>` (member counts
  before folding) and `scale: Option<QuickLookScale { load: QuickLookLoad,
  crossings: u64 }>` — the null-preserving `LoadSum` of EVERY source cell and
  the Σ of member crossings of the whole target — both present only when a
  filter was applied, so an unfiltered account is byte-identical to today's.
  Coverage and bounds are computed on the filtered set: that is the exit for a
  table whose whole `all` is refused. Tests in `prisena-model`: subset rows and
  cells, columns kept, `scale` equal to the unfiltered account's totals and
  crossings, `matched`/`of`, folded and all, the wire unchanged without a
  filter, refused empty and over-long filters; in `prisena-paimon`: the filter
  "east" on `partitioned_buckets` yields the east partitions only, all bucket
  columns, `scale` equal to the whole table's, `of` equal to the partition
  count; every other format crate compiles and its tests pass unchanged.
- **V3 — The frontend reads the scale, not the subset.** `src/types.ts` and
  `quickLookDecode.ts` carry and validate `rowFilter` (`matched ≤ of`,
  `matched` = Σ `(row.folded ?? 1)`, present only when the subject has a
  filter) and `scale` (null-preserving load, `crossings ≥ matched × column
  members`); `quickLookKey` includes the filter; `QUICK_LOOK_LIMITS.rowFilterBytes`.
  The Browser fixtures apply the identical rule through one shared transform
  before `withDetail`. `evenShare(account, metric)` reads `account.scale` when
  present, so a filtered picture's colours, its legend's 1× and its column
  lines' ratios are the whole target's; `quickLookMaxima` (bar lengths) stay
  the drawn account's. `subjectLabel` of a filtered target reads
  `quickLook.filteredSubject` ("{matched} of {of} {rows} matching “{text}”"),
  which is what the column-totals footer names; the ⓘ states that colours are
  read against the whole target. The revision map's scope strip reads
  `account.scale?.load ?? totals.all`, so Active files and Stored bytes stay
  the revision's (ADR-0129).
- **V4 — The filter lives on the Tab.** `InspectorUiState` gains
  `quickLookRowFilter: Record<string, string>` keyed by the target's folded key
  (beside `quickLookExpanded`), set through a new `setQuickLookRowFilter(key,
  text)` intent; the host (`usePaimonQuickLookPicture`) draws the input from it
  immediately, asks for the filtered subject's folded account after a 150 ms
  debounce (and its `all` when that key is expanded), hands the card the
  filtered key's folded/all/expanded when the trimmed filter is non-empty and
  the route's otherwise, and keeps drawing the previous account while the
  filtered one is loading so a keystroke never blanks the picture. The Outline
  ring (`quickLookOutlineIdByNode`, `drawnQuickLookAccount`) resolves the
  filtered subject when the Tab holds a filter for the route's key. The
  reducer keeps at most 8 filtered target accounts per Session, evicting the
  oldest; unfiltered subjects are never evicted (tests).
- **V5 — The control is always there.** The matrix's filter input renders in
  both states (the `!folded` gate and the client-side row predicate go; if
  Package C's `rows` injection point is then unused, remove it) and still
  renders when the filtered account has no rows, beside
  `paimon.picture.noMatches`, so a reader can always clear it; the fold strip,
  `Load all`, `foldedReveal` and drills act on the drawn subject. A drawn
  filtered account's `rowFilter.matched === 0` is the no-match state, never the
  card's `paimon.picture.empty`.
- **V6 — Records.** `docs/ARCHITECTURE.md`: the request/response shape, the
  128-byte bound, the 8-entry cap, and that only Paimon's card offers the
  control today although the wire is format-neutral. The main agent writes
  ADR-0132 (amending ADR-0087's subject list and Phase 12's Q5) after D lands.
- **V7 — A card with no picture still says what it holds.** Two gaps
  Package B traced while proving T3: a `notRetained` target account keeps its
  ribbon natively, but both `QuickLookCard` and `PaimonQuickLookCard` gate the
  whole body on `coverage.kind === "complete"`, so the lineage is never drawn
  beside the stated reason; and `PaimonQuickLookCard` always asks the
  picture's question, where the shared card switches to
  `quickLook.questionAbsent`. D draws the ribbon (or Paimon's revision map)
  above the stated reason for a `notRetained` account that carries one, in
  both cards, and switches the Paimon question line the way the shared card
  does — which is also where the no-match state of V5 is drawn.
- **V8 — The bucket head is labelled on the wire.** Package C gave Paimon's
  heads the shared wording, and a bucket head's own label is the bare id, so
  "Bucket 0" left the accessible names, the column-total lines and the tips.
  The native target projection labels the bucket head `Bucket {id}` (a composed
  native label like `L0` and the partition spec) with `short` still the id; the
  Browser fixture and the tests follow. No Paimon-only wording returns to the
  component.

**Not in scope, recorded:** a drag-resizable row-head track; a middle ellipsis
(exact under the mono face, but the tail is not always the distinguishing
part); column virtualization (unchanged from Phase 12); the dynamic-bucket
sparse matrix (owner question, unchanged); the `info` mark for the icon
registry (still owed from Phase 11).

**Gates:** §8 for every package, plus the Rust gates for B. Report format for
each package: what landed (files), departures from the decisions above with
reasons, gate output with test counts, what is unverified. No commits; the
owner commits on instruction.

**Outcome, Waves 1 and 2 (2026-09-12):** A, B and C landed in the working tree
(the owner commits on instruction). A: fixed row-head track and the corner
toggle, the LSM level margin over the shared `PictureColumnTotals`, memoised
chips and column lines; departures: the corner's name is the shared
`quickLook.gridLabel`, `clampFocus` became the pure `paimonMatrixFocus` (later
`quickLookGridFocus`), `paimonPictureInfo` extracted. B: `locate_paimon_account_item`
(one located window replaces the page scan; delegates to the page command over
the same `window()`; a foreign reference is a contextual error naming the
collection), `PaimonAccountItem::reference()`, the two head-key constructors in
`paimonCurrentRevisionState.ts`, ARCHITECTURE.md rows and the bounds paragraph;
T3 traced: a layout cut at Open prints "not retained · partition identities
stopped at 20,000 of 30,000" on the card (two card gaps recorded as V7). C:
ADR-0131 — the shared picture owns the bounded box, sticky edges, row
virtualization, roving keyboard, fixed row-head track and corner toggle;
`quickLookGrid.ts` holds the maths; `PaimonBucketMatrix.tsx` 1,221 → 265 lines
through `layout` / `cellReadings` / `controls` / `rows` and a drill context;
`QuickLookLegend` and the `heading` prop (U5); three densities (`bare` < 64px).
Main-agent fix after the Parquet smoke: only the `all` box is height-bounded
(`data-detail` on `.quick-look-scroll`; the folded overview draws whole) and
scroll chaining is on (`overscroll-behavior` removed from both boxes). Gates:
build, 1,702 frontend tests, diff-check; fmt, 823 Rust tests, clippy (the
`editor_window_configuration` timeout did not reproduce). Browser Mock facts are
in ADR-0131's validation and ADR-0130's amendment. Recorded for D: the bucket
head's wire label ("Bucket {id}", V8). Still not verified: the native app and
WKWebView, a physical pointer, the non-Parquet non-Paimon hosts in the Mock, a
wide or tall real account. Harness fact learned: the frontend tests have no DOM
(`renderToStaticMarkup` only), so interaction claims are Mock-verified by the
main agent, never by a package.

**Outcome, Wave 3 (2026-09-12/13):** D landed on the owner's decision (whole
target's scale, wire status) as ADR-0132. Wire: `QuickLookSubject::Target
{ rowFilter? }` (byte-identical without one), `QuickLookAccount.rowFilter
{ text, matched, of }` and `scale { load, crossings }` — `crossings` counts
OCCUPIED crossings, which is what makes a narrowed picture's colours identical
to the whole one's; `Projection::finish(&request, notes)` applies the filter in
every format; the decoder enforces the margins rule on filtered accounts. Tab
state `quickLookRowFilter` + intent `setQuickLookRowFilter`; pure
`drawnQuickLookSubject`, `quickLookFilteredSubject`, `quickLookWithinCap` (8);
the `rows` injection point is gone (ADR-0131 amended: three points); bucket
heads `Bucket {id}` on the wire (V8); V7's lineage on a `notRetained` card and
the absent question. Two defects the Mock smoke found were fixed by the same
agent on resume: the Mock fixture had not re-summed a filtered account's heads
(native always had; "west" showed the whole table's 80.3 KiB in Bucket 0's
line) and the no-match state remounted the input — a filtered account with no
rows now draws the zero-row grid with the shared `quickLook.noMatches` line
inside the box, so the input element never changes. Main-agent fix after the
last smoke: a key that cannot move the roving stop no longer arms the focus
effect, and an account change disarms it unless it is a reveal (an armed flag
pulled focus out of the filter on the next account change). Gates: build,
1,723 frontend tests, diff-check, fmt, 827 Rust tests, clippy; the standalone
`editor_window_configuration` target panicked at its native wait on the last
two runs after passing on three earlier ones — pre-existing, not touched.
Browser Mock (dev-smoke on 1421; the owner's Vite on 1420 died mid-session):
"east" keeps the cell's fill and the legend's 1×, footer "1 of 2 partitions
matching “east”", scope strip unchanged; "west" lists Bucket 0 at 0 B / 0.0×;
"zzz" keeps the same focused input, head row, no-match line and zero totals;
clearing returns both rows with focus kept, including after an arrow key that
could not move. Not verified: `Load all` on a filtered subject of a table
large enough to fold, the eight-entry eviction under real typing, the Outline
ring on a narrowed picture, a `notRetained` account in the Mock, native
WKWebView. Open owner items: the in-cell values now printed for every format's
compact tracks (one selector reverts it), the Paimon layout's omitted twin,
and the `QuickLookPicture.tsx` host-hook file name that now shadows the
exported component.

**Follow-ups taken (2026-09-13, "按照建议改进吧"):** the Paimon layout draws the
shared table twin after its column totals (the picture test now pins exactly
one disclosure, the twin, after the column totals); the page-host hook file is
`useQuickLookPicture.tsx` (seven importers updated) so the exported
`QuickLookPicture` component no longer shares its name; the in-cell values on
every format's compact tracks stay — read at the owner's 2,258px window, the
Parquet folded target draws 96px tracks with every value ("13.9 MiB", 11px
mono) fitting without overflow, and at narrower cards the `bare` density
prints none, so nothing is ever ellipsized. ADR-0131's consequences record all
three.

## 8. Gates (every phase)

```bash
bun run build
bun run test:frontend
git diff --check
```

Rust-touching phases add:

```bash
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

## 9. Out of scope (recorded, not forgotten)

- Listing stripes/blocks in the ORC/Avro Outlines from the retained window so
  the hover ring has rows to light (a navigation change, not a Quick Look one).
- An ORC `dictionary` cell flag (owner decision: the evidence exists in the
  column encoding and the `DICTIONARY_DATA` stream; no phase fixed the axis).
- Nested ORC/Avro members of a table Session (Paimon `orc_append` /
  `avro_append`, Iceberg ORC/Avro identities): the member-reference path
  still resolves Parquet children only, so those member pages draw no
  picture yet.
- Per-partition subjects and drill for Iceberg, Delta and Hudi, and a Hudi
  partition ring (`hudi-partition:` Outline ids exist, but the contract carries
  no Hudi identity): Phase 5 draws target pictures only, with nested member
  pages reusing Phase 2/4.

- Per-partition pages for Iceberg, Delta and Hudi (would make their partition
  heads drills). Separate slice.
- "Heaviest first" ordering under the row cap; the cap draws file order.
- A colour-blind-safe palette as a setting; the heat palette ships with its
  caveat, size text and table twin.
- Native folding beyond one level; a range's members are never re-folded.
- Any source I/O for a picture; a picture is always a projection.

## 10. Glossary additions (`CONTEXT.md`)

**Quick Look Account**: one bounded zero-I/O projection of a Session's
retained structure as two axes and their crossed cells, for one subject.
_Avoid_: chart data, aggregate table, structure DTO.

**Picture**: an account card whose body is a reading drawn as a matrix, not
a listing; depth 1 in the Account Grid, one per page, first.
_Avoid_: chart, visualization, dashboard.

**Row cap**: the number of picture rows drawn before the reader asks; a Tab
remembers which subjects were asked. _Avoid_: pagination, window, limit.
