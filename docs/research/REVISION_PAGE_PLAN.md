# Revision page plan

> Archived 2026-09-27 under ADR-0155; historical input, not current instructions.

- Date: 2026-09-06
- Status: design fixed by the main agent; implementation delegated to one Opus
  subagent (§6); gates and Browser Mock smoke by the main agent (§7)
- Owner's ask: "rev 的信息我觉得应该可以单独加一个页面，链接点开可以看到写出对应的
  session 包含的信息，这个 Revision 是怎么算出来的" — the Source Revision hash on
  the identity bar becomes a link to its own page, which states what the
  Session is bound to and how that Revision was computed.
- Companion changes already made by the main agent the same day (not in
  scope here): the default `Metadata ready` tag is gone and the Revision hash
  sits on the identity bar's address line (ADR-0075 amendment 2026-09-06).

## 1. What the page answers

A reader sees `rev · 8f2a:35c1` beside a path and has no way to learn what it
is. The page answers four questions, each as an account in the Account Grid
grammar (ADR-0075), all from facts the Session already holds — no new native
command, no new read:

1. **What is this Revision?** The scheme (local file stamp, guarded remote
   object, or a table format's bound revision), what it was derived from, and
   how the digest was formed.
2. **What went into it?** The inputs: canonical path, file size and modified
   time for a local file; connection and object guard for a remote one; the
   bound snapshot / version / instant parts for a table.
3. **Which Session holds it?** Session id, when it opened, and the Tab.
4. **What does it guard?** Which operations re-check it, what happens on a
   mismatch, and what records it.

## 2. Decisions

- **R1 — A root route, shared by every target kind.** `InspectionRoute` gains
  `{ root: "revision" }` beside `query` and `run`. One page module renders it
  for all eight target kinds; format differences are rows, not pages. Key
  `revision` in `inspectionRouteKey`; height mode `flow`; scroll memory keyed
  by the route like any other.
- **R2 — Three ways in.** (a) The identity bar's `.source-revision` becomes a
  `DrillLink` (a `button`, aria-label `Open Revision`) whenever a
  `RevisionLinkScope` is present; `SessionRoute` provides that scope around
  the file route render, next to the existing `RouteActionScope`, with
  `onOpen: () => onNavigate({ root: "revision" })`. Outside the scope (tests,
  other hosts) the hash stays a plain span. (b) An Outline leaf `Revision`
  next to `Query` in both `inspectionNavigationModel.ts` and
  `inspectionOutlineModel.ts`. (c) The breadcrumb: `source › Revision`, the
  same shape as `source › Query`.
- **R3 — Identity.** `AccountSubjectBar`: icon `targetKindIcon[kind]`, tone
  `file` for the four file kinds and `snapshot` for the four table kinds (the
  same split `ActiveEvidenceView`'s `targetKindTone` makes — reuse it by
  export rather than copying), kind `Source Revision`, `name` the revision
  string, `address` the source path. No tags.
- **R4 — No claims band.** A revision has no magnitudes to headline.
- **R5 — Four `facts` accounts, authored in this order** (all depth 1):
  1. **Revision** — icon `evidence`, tone as R3, provenance
     `applicationContract` (the recipe is Prisena's own). Rows: *Revision*
     (`code`), *Scheme* (`text`), *Derived from* (`text`), *Digest* (`text`).
     Local file: scheme "Local file stamp"; derived from "canonical path,
     file size and modified time (nanosecond precision)"; digest "FNV-1a
     64-bit over `path:bytes:modified_nanos`, printed as `rev·` + 16 hex
     digits" — that is exactly `source_revision` in
     `crates/prisena-model/src/lib.rs`. Guarded remote object: scheme "Remote
     object under a Connection"; derived from "the Connection Revision and
     the object's revision fingerprint"; digest = the `targetRevisionId`
     rendered as `code`. Table kinds: scheme "Bound Revision"; derived from
     the format's own parts (Paimon: branch, Snapshot, Schema; Iceberg:
     metadata file, reference, Snapshot, sequence number, Schema; Delta:
     version, log fingerprint, table id; Hudi: completed Instant and closure
     fingerprint); digest: the format's fingerprint when it has one (Iceberg
     `metadataSha256`, Delta `logFingerprint`, Hudi `closureSha256`), else
     `missing` "not applicable · this scheme names its parts directly".
  2. **Inputs** — icon `targetKindIcon[kind]`, tone as R3. Local file
     (provenance `decoderNative`): *Canonical path* (`code`), *File size*
     (`bytes`), *Modified* (`text`, `formats.sourceDateTime(modifiedAt)` — the
     Status Bar's formatter). Remote (provenance `observedRead`): *Connection*
     (`text`, connectionName), *Connection Revision* (`code`), *Object guard*
     (`text`, `overview.versionQualified` / `overview.etagConditioned`),
     *Revision fingerprint* (`code`), *Transport* (`text`; `status` warning
     `source.httpCleartext` when `httpWarning`), plus the same three local
     rows when the overview carries them. Table kinds (provenance
     `sourceArtifact`): the parts named above as `code`/`text` rows read from
     the overview's bound-revision fields (`branch`/`snapshotId`/`schemaId`,
     `boundSnapshot`, `boundVersion`, `boundInstant` — verify the exact
     frontend field names in `src/types.ts` and reuse the labels the
     Run Summary already uses for its target binding).
  3. **Session** — icon `evidence`, tone `file`, provenance
     `applicationContract`. Rows: *Session* (`code`, sessionId), *Opened*
     (`text`, `formats.sourceDateTime(session.openedAt)` — verify the binding
     exposes it; if only the reducer state does, read it through the
     existing projection and say so), *Tab* (`text`, `workbenchTabTitle`),
     *Source access* (`text`, `overview.localSource` / connectionName).
  4. **What the Revision guards** — icon `preview`, tone `data`, provenance
     `applicationContract`. Rows: *Checked by* ("Preview, Page Detail and
     Query, before and after each read"), *On mismatch* ("this Session's live
     reads are refused until Open Latest"), *Renewed by* ("Open Latest, which
     opens a new Session at the current Revision"), *Recorded by* ("every
     Run's target binding"). Copy in `en.ts` under `revision.*`; these are
     statements of the existing contract (`ensure_unchanged` in the Parquet
     leaf; `RunTargetBinding`), not new behaviour.
  Coverage on every card is `complete · n` (row count). No boundary account:
  the page performed no read.
- **R6 — Empty and pending.** The route exists only once the overview does;
  if `data.overview` is null render the same `WorkbenchLoadingState` the
  other routes use for a hydrating Session.
- **R7 — Copy.** English only (`en.ts`), sentence case inside values,
  Title Case only for glossary terms already capitalised elsewhere (Session,
  Revision, Open Latest, Run). Keys: `workspace.rootRevision` = "Revision",
  `nav.revision` = "Revision", `source.openRevision` = "Open Revision",
  `revision.subjectKind` = "Source Revision", card titles
  `revision.revisionAccount` / `revision.inputsAccount` /
  `revision.sessionAccount` / `revision.guardsAccount`, and one key per term
  and per sentence above.

## 3. The page, drawn

```text
▣  SOURCE REVISION                                                     /Users/you/Data/yellow_tripdata_2025-01.parquet
   rev · 8f2a:35c1
──────────────────────────────────────────────────────────────────────────────────────────────────────────
┌ ▣ Revision              complete · 4 ┐ ┌ ▣ Inputs                 complete · 3 ┐ ┌ ▣ Session              complete · 4 ┐
│ Revision        rev · 8f2a:35c1      │ │ Canonical path  /Users/you/Data/…     │ │ Session     session_local_01        │
│ Scheme          Local file stamp     │ │ File size       9.17 GiB              │ │ Opened      Sep 6, 2026, 3:58 PM    │
│ Derived from    canonical path, …    │ │ Modified        Jul 28, 2026, 6:42 PM │ │ Tab         yellow_tripdata_…       │
│ Digest          FNV-1a 64-bit over … │ │                                       │ │ Source access  Local file           │
│ application contract                 │ │ decoder native                        │ │ application contract                │
└──────────────────────────────────────┘ └───────────────────────────────────────┘ └─────────────────────────────────────┘
┌ ▣ What the Revision guards                                                                         complete · 4 ┐
│ Checked by     Preview, Page Detail and Query, before and after each read                                        │
│ On mismatch    this Session's live reads are refused until Open Latest                                           │
│ Renewed by     Open Latest, which opens a new Session at the current Revision                                    │
│ Recorded by    every Run's target binding                                                                        │
│ application contract                                                                                             │
└──────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

Breadcrumb above: `yellow_tripdata_2025-01.parquet › Revision`. Outline:
`File`, `Revision`, `Query`.

## 4. Files

- `src/types.ts` — `InspectionRoute` gains `{ root: "revision" }`.
- `src/workbench/inspectionRoute.ts` — key `revision`; the two root
  normalisations (around lines 1174 and 1281) pass it through as a File-Tab
  route.
- `src/workbench/workspaceSelectors.ts` (around 711 and 912) and
  `src/workbench/workspaceReducer.ts` (around 2099): wherever `query` is
  handled as a root, decide `revision` explicitly (busy kind: none; scroll
  namespace / level class: `revision`).
- `src/components/workbench/inspectionNavigationModel.ts` (leaf next to
  `query`, ~258), `inspectionOutlineModel.ts` (~347),
  `inspectionNavigationLabels.ts`, `CommandCenter.tsx` (~673, title),
  `PaneNavigation.tsx` (~611 level name and ~664 breadcrumb),
  `InspectionSessionOutline.tsx` (~122, icon `evidence`, tone `file`),
  `SessionRoute.tsx` (~248 height mode `flow`; render branch beside `query`;
  the `RevisionLinkScope` around the file route render near the existing
  `RouteActionScope`, ~2029).
- `src/components/primitives/AccountGridPage.tsx` — `RevisionLinkScope` +
  `useRevisionLink()` beside `RouteActionScope` (same pattern, same reason:
  eight format modules sit between the route and the bar).
- `src/components/primitives/TargetHeader.tsx` — `.source-revision` renders a
  `DrillLink` when the scope is present.
- `src/components/workbench/ActiveEvidenceView.tsx` — export
  `targetKindTone` (no other change).
- New `src/components/revision/revisionRows.ts` (pure row builders per
  target kind, unit-testable) and `src/components/revision/RevisionAccountPage.tsx`.
- `src/i18n/en.ts` — the R7 keys.
- Tests: new `tests/revision-page-presentation.test.tsx` (identity, four
  cards, the local recipe rows, the remote rows with a remote fixture, one
  table kind, the `WorkbenchLoadingState` case); add the new module to
  `tests/account-page-composition.test.ts` MODULES; extend
  `tests/inspector-workbench-shell.test.tsx` with one test that the identity
  bar's hash is a button labelled `Open Revision` and that navigating to
  `{ root: "revision" }` renders the page (reuse the shell's `session(...)`
  and `renderWorkbench` helpers); update any Outline/breadcrumb assertion
  that enumerates `File` and `Query`.
- Docs: `docs/decisions/0109-give-the-source-revision-its-own-page.md`
  (Proposed; Amends ADR-0075's identity bar; Preserves ADR-0031's flattening
  and the Evidence rules; Context / Decision (R1–R7 condensed) /
  Consequences / Rejected alternatives: a popover on the hash; putting the
  recipe in Evidence; recomputing the digest in the browser). Add a line to
  `docs/decisions/0075-account-grid-middle-page-grammar.md`'s 2026-09-06
  amendment paragraph noting the hash is now a drill.

Not in scope: Rust, `AGENTS.md`, `CONTEXT.md`, `README`, anything under
`docs/research/`, the Evidence Tool View's rows, the other uncommitted change
sets in the working tree.

## 5. Rules

- Read-only projection: every row comes from `session.data.overview`,
  `session.tab` and the Session state; no new native command, no read, no
  timestamps the Session does not already hold.
- Typed values only (`EvidenceRow` + `EvidenceValue`); `missing` for a part a
  scheme does not have, never an empty string.
- The hash string is never re-derived in the browser: the page states the
  recipe and shows the inputs and the result; recomputing would need the
  native canonical path and nanosecond stamp and would turn a statement into
  a claim.
- Grammar numbers untouched; no new CSS beyond what a new route needs (a
  `.is-level-revision` hook may exist for free from the level-class rule).

## 6. Subagent brief (Opus)

One agent, one pass. Read §1–§5, then: `src/types.ts` (`InspectionRoute`,
`InspectionTargetIdentity`, `SourceAccess`, the table overviews' bound
revision fields), `src/workbench/inspectionRoute.ts`, the files in §4 at the
lines named, `src/components/primitives/AccountGridPage.tsx` (`RouteActionScope`
is the pattern to copy), `TargetHeader.tsx`, `DrillLink.tsx`,
`src/components/run/RunAccountPages.tsx` (how the Run Summary states a target
binding — reuse its labels), `src/components/workbench/ActiveEvidenceView.tsx`
(`targetKindTone`), `src/components/parquet/ParquetAccountPages.tsx` lines
571–680 (reference composition), `src/mockData.ts` (fixture overviews; the
mock revision strings are illustrative and do not follow the native shape),
`crates/prisena-model/src/lib.rs` `source_revision` (read only, to quote the
recipe exactly), and the three test files named in §4. Implement §2–§4, run
§7, report.

## 7. Gates

```bash
bun run build
```

```bash
bun run test:frontend
```

```bash
git diff --check
```

Then the main agent smokes the Browser Mock on port 1420: the hash on the
identity bar is a button, opens the page; Outline shows `Revision`; the
breadcrumb reads `source › Revision`; the page renders for the seeded Parquet
Session and the mock Paimon table; back navigation works; no console errors.

## 8. Outcome

Implemented 2026-09-06 by one Opus subagent (report: route plumbing across
`types.ts`, `inspectionRoute.ts`, `workspaceSelectors.ts`, the navigation and
outline models, `CommandCenter`, `PaneNavigation`, `InspectionSessionOutline`,
`SessionRoute`; `RevisionLinkScope` / `useRevisionLink`; the `DrillLink` on the
identity bar; `src/components/revision/{revisionRows.ts,RevisionAccountPage.tsx}`;
i18n; tests 1372 → 1383 across 124 files; ADR-0109 Proposed; ADR-0075's
amendment paragraph extended). Three departures accepted: `sectionFromRoute`
answers `overview` rather than growing `SectionKey`; `RevisionLinkScope` wraps
`SessionRouteView` so all eight formats' identity bars get the link (plan §4
had pointed at the Parquet-only `RouteActionScope` site); two rules in
`account-grid.css` undo `.table-drill-link`'s table-cell geometry (full width,
24px row, chevron pushed by `margin-left: auto`) on the address line.

Main-agent smoke on the Browser Mock (fresh tab, no console errors; the
"note is not defined" / "RevisionLinkScope is not defined" errors in an older
tab's buffer were HMR artifacts from the subagent's mid-edit window): the hash
is a `button` labelled `Open Revision` inline beside the path; it opens the
page with subject `Source Revision · rev · 8f2a:35c1 · <path>`, four cards
(Revision 4 rows / Inputs 3 / Session 4 / What the Revision guards 4, wide),
`is-level-revision`, breadcrumb `yellow_tripdata_2025-01.parquet › Revision`,
Outline `File / Revision / Query`, and the Evidence strip's Active Route reads
`Revision`. The mock Paimon table gives `main@snapshot-4·schema-1` in the
`snapshot` tone, scheme `Bound Revision`, inputs Branch / Snapshot / Schema
with `source artifact` provenance and a `missing` digest reading. The Outline's
`File` leaf returns to the overview and the hash is still a button there.

One defect found and fixed by the main agent: ledger values are single-line
and elided, so at a 584px pane the two recipe sentences (368px and 484px of
text) and the four guard sentences were cut to a 143px cell with no hover.
Two page-scoped rules in `account-grid.css` fix it: `.revision-page
.structure-ledger__value { white-space: normal; overflow-wrap: anywhere;
text-align: start }` and `.revision-page .account-facts { table-layout: auto }`
— the latter because `table-layout: fixed` ignored a width on the first row's
cell here whether from a sheet or inline (measured: 143px either way), while
auto layout and a `<colgroup>` both give the term column its words (89–117px)
and the sentence the rest. After the fix no value is truncated and no table
overflows its card at 584px.

ADR-0109 remains Proposed; native WKWebView acceptance is not claimed; nothing
is committed.
