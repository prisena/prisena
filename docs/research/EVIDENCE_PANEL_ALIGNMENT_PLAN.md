# Evidence Tool View alignment plan

> Archived 2026-09-27 under ADR-0155; historical input, not current instructions.

- Date: 2026-09-06
- Status: first pass (§2–§8, the card form) implemented and smoked on
  2026-09-06, then set aside by the owner in review ("放在这里有点浪费空间");
  §9 is the replacement design, the Panel form, awaiting the owner's go before
  it is handed to an Opus subagent
- Scope: the Bottom Panel **Evidence** Tool View (`ActiveEvidenceView.tsx`)
  and nothing else in the Dock. The Preview, Physical entries and Run Result
  Tool Views are untouched.

## 1. What is wrong today

The Evidence view is the one File-Tab surface that does not speak the Account
Grid grammar (ADR-0075). It is a hand-rolled `<header>` + `<dl>` of hairline
cells + `<h3>` + `<footer>` (`src/components/workbench/ActiveEvidenceView.tsx`,
styled in `src/styles/explorer.css` lines 238–255), rendered directly under a
middle page that is an identity bar, a claims band, account cards and a
boundary account. Specifically:

- The header is a bold file name with a floating “File” span; the page above
  it is an emblem, an eyebrow, an `h1`, a mono address rail and tags.
- Six facts are laid out as bordered cells (`repeat(auto-fit, minmax(180px,
  1fr))`) with 11px faint labels over 12px values; the page above states facts
  as `AccountFacts` ledger rows inside tone-edged cards with a coverage chip
  and a provenance chip.
- “Latest successful Run” is a bare `<h3>`; every evidence section on the page
  above is a card that declares its coverage and its origin.
- The projection notice is a table-footer strip; the page above ends with a
  Boundary account that names its scope.
- “Current state: Ready” is a cell; the page above states readiness as a Tag on
  the identity bar.

None of the *facts* are wrong. What is wrong is that the same reader sees two
visual languages for the same kind of statement, one above the other.

## 2. Decisions fixed by this plan

Do not re-open these during implementation.

- **D1 — One grammar.** The view renders one `AccountGridPage` with the
  existing primitives: `AccountSubjectBar` (identity), `AccountCard` +
  `AccountFacts` (accounts), `AccountBoundary` (boundary). No new visual
  vocabulary, no new tokens, no new colours, no shadow, no accent at rest.
- **D2 — The subject is the active Tab, not the file.** The identity bar is
  `AccountSubjectBar`, not `TargetHeader`. The middle page already states
  *Source Revision · name · path · Metadata ready*; the panel states *which
  Tab, bound to which Revision, in what state*. Eyebrow `File Tab`, `h1` =
  `workbenchTabTitle(session.tab, t)`, address = `session.tab.sourceRevision`
  (mono, the “where it sits” rail), tags = one state `Tag` (`Ready` in
  `positive`, otherwise the busy label from `inspectorBusyMessageKey` in
  `neutral`). Emblem icon = `targetKindIcon[session.tab.targetKind]`; tone
  `file` for `parquetFile | orcFile | avroFile | csvFile`, `snapshot` for the
  four table kinds (mirrors `.source-heading.is-paimonTable .file-emblem`).
- **D3 — No claims band.** Claims are headline magnitudes. A File Tab's
  magnitudes (rows, Row Groups, leaf columns, bytes) are the middle page's, and
  restating them one pane below is the duplication this plan removes; the
  Run's magnitudes belong inside the Run account. `claims` is omitted, so the
  band is absent.
- **D4 — Three `facts` accounts, in this authored order** (the shell keeps it;
  all three are depth 1):
  1. **Source** — `id="evidence-source"`, icon `targetKindIcon[...]`, tone as in
     D2, title `Source`. Rows: *Target* (`text`, the existing
     `evidenceTargetLabelKey` label), *Target Revision* (`code`), *Source access*
     (`text`: `overview.localSource` when `sourceAccess` is absent or `local`;
     the `connectionName` when `remote`). Coverage `complete · 3`. Provenance
     `observedRead` when remote, else `decoderNative` (the same rule the middle
     page's Source access card uses). Read `sourceAccess` from
     `session.data.overview.sourceAccess` (verify the field on `InspectorData`).
  2. **Session** — `id="evidence-session"`, icon `evidence`, tone `file`, title
     `Session`. Rows: *Session* (`code`, `session.tab.sessionId`), *Active
     Route* (`text`, the flattened navigation label as today), *Current state*
     (`text`, as today). Coverage `complete · 3`. Provenance
     `applicationContract` — Session and Route are Prisena's own contract.
  3. **Latest successful Run** — `id="evidence-latest-run"`, icon `results`,
     tone `data`, title `Latest successful Run` (`evidence.latestRun`). Rows:
     *Execution Run* (`code`, `runId`), *Output rows* (`count`, `totalRows`),
     *Output batches* (`count`, `totalBatches`), *Duration* (`text`,
     `formats.duration(durationMs)`). Coverage `complete · 4`; provenance
     `observedRead` (what `RunAccountPages.tsx` uses for observed Run facts).
     With no Run the card gets **no children**: `resolvedBodyKind` turns it
     into a `none` card that sorts last and states its reason in the chip —
     coverage `{ kind: "notApplicable", reason: t("evidence.noRun") }`.
- **D5 — The notice becomes the Boundary account.** `AccountBoundary` gains an
  optional `note?: string`, rendered as `<p class="account-boundary__note">`
  after the reads and before the warnings; the early `return null` now also
  requires `note` to be absent. The Evidence page passes
  `scope={t("evidence.boundaryScope")}` and `note={t("evidence.projectionNotice")}`
  with no reads and no warnings. The notice sentence itself is unchanged (a
  shell test asserts it verbatim).
- **D6 — Errors announce, they do not decorate.** `session.ui.error` renders
  as `<div role="alert" class="evidence-warnings is-standalone">` between the
  identity bar and the grid (inside the scroll owner, before
  `AccountGridPage`), so it borrows the read-state announcement surface the
  grammar already has. The old `.active-evidence-view__error` box goes away.
- **D7 — Panel density comes from the container, not from the cards.** The
  view root keeps `height: 100%; overflow: auto` and gets `padding:
  var(--space-2) var(--space-3) var(--space-3)` plus
  `container: workspace-pane / inline-size`, so the grammar's own narrow-pane
  rules (card-body horizontal scroll at 680px, identity wrap at 500px) apply in
  the Bottom Panel and in a left/right-docked Panel. The page keeps every
  grammar number — `--space-3` gap, the 260–356px track quantum, the four-row
  `facts` floor, `--card-inset`. Nothing is overridden per card. A ~150px-tall
  Panel therefore shows the identity bar and the tops of the cards and
  scrolls; a maximised Panel (ADR-0046) shows the whole page.
- **D8 — Run-Tab fallback stays minimal.** ADR-0040 admits Evidence only for a
  File Tab, so the `run` branch is unreachable from the Dock. Keep it coherent
  rather than deleting it: eyebrow `Run Tab`, the Run account titled
  `evidence.runSnapshot`, facts from `projectActiveRunContext(session)?.query`.
- **D9 — Empty state unchanged.** `is-empty` keeps its copy and layout.
- **D10 — CSS ownership.** Delete the `.active-evidence-view` block in
  `explorer.css` (lines 238–255 today) and replace it with the root, empty
  state and alert rules only. Add `.account-boundary__note` to
  `account-grid.css` beside the other boundary rules. No literal radii or
  ad-hoc pixel colours (the visual-contract test forbids them); use the
  tokens the neighbouring rules use.
- **D11 — i18n.** Add to `src/i18n/en.ts`, next to the other `evidence.*`
  keys: `evidence.fileTabKind` = "File Tab", `evidence.runTabKind` = "Run Tab",
  `evidence.sourceAccount` = "Source", `evidence.sessionAccount` = "Session",
  `evidence.boundaryScope` = "the active Tab's Session and Latest Run". Reuse
  `overview.localSource`, `overview.sourceAccess`, `run.summaryTitle`,
  `run.duration`, `evidence.*` for everything else. Keep every existing
  `evidence.*` key and the exported `evidenceTargetLabelKey` (a test imports
  it).

## 3. The page, drawn

Wide Bottom Panel (three 356px tracks fit):

```text
┌ .active-evidence-view  (scroll owner · padding 8px 12px 12px) ──────────────────────────────┐
│ ▣  FILE TAB                                                     rev · 8f2a:35c1   [ READY ]  │ ← AccountSubjectBar
│    yellow_tripdata_2025-01.parquet                                                            │
│ ─────────────────────────────────────────────────────────────────────────────────────────── │
│ ┌ ▣ Source        complete · 3 ┐ ┌ ▣ Session        complete · 3 ┐ ┌ ▣ Latest successful Run   complete · 4 ┐
│ │ Target          Parquet file │ │ Session   session_local_01     │ │ Execution Run   run_01JQ4Q7B           │
│ │ Target Revision rev·8f2a:35c1│ │ Active Route          File     │ │ Output rows      128,420,916           │
│ │ Source access   Local file   │ │ Current state        Ready     │ │ Output batches         1,024           │
│ │                              │ │                                │ │ Duration               1.2 s           │
│ │ decoder-native               │ │ application contract           │ │ observed read                          │
│ └──────────────────────────────┘ └────────────────────────────────┘ └────────────────────────────────────────┘
│ ┌ ⓘ Boundary account   the active Tab's Session and Latest Run ────────────────────────────┐
│ │ This Tool View restates existing typed Session and Run facts. It owns no evidence, …      │
│ └───────────────────────────────────────────────────────────────────────────────────────────┘
└─────────────────────────────────────────────────────────────────────────────────────────────┘
```

At ~700px of Panel: Source and Session share a row, the Run card takes the
next. In a left/right-docked Panel: one column. With no Run: the Run card is a
one-line `none` card at the foot reading `Not applicable · No successful Run is
captured for this Session.` above the boundary.

## 4. Files the implementation owns

- `src/components/workbench/ActiveEvidenceView.tsx` — rewrite the body; keep
  the exported `evidenceTargetLabelKey`; drop the local `EvidenceFact`.
- `src/components/primitives/AccountGridPage.tsx` — `AccountBoundary.note`.
- `src/styles/explorer.css` (replace the block), `src/styles/account-grid.css`
  (the note rule).
- `src/i18n/en.ts` — the five keys in D11.
- `tests/inspector-workbench-shell.test.tsx` — extend the existing test
  “keeps Run navigation out of a File Tab while the separate Evidence Tool may
  restate its Latest Run” (it already renders a Session with a prior Run):
  assert the Evidence markup contains `class="account-subject`, the eyebrow
  `File Tab`, three `account-card` articles titled Source / Session / Latest
  successful Run, `account-chip--provenance`, the run id, and the unchanged
  notice inside `account-boundary__note`. Add one test with `latestRun: null`
  asserting the `is-body-none` Run card and the `notApplicable` chip text.
- `docs/decisions-archive/0108-render-the-evidence-tool-view-as-an-account-grid.md` —
  Proposed; **Amends** ADR-0035's Evidence projection presentation; **Preserves**
  ADR-0040's availability, ADR-0075's grammar, and the Evidence rules in
  `AGENTS.md` (“must not invent logs, chronology, timestamps, native
  observations, or query Results”). Context / Decision (D1–D11 condensed) /
  Consequences / Rejected alternatives (`TargetHeader` as the bar; a claims
  band of Run magnitudes; keeping the `<dl>` and restyling it).
- This file, §8 — the outcome paragraph.

Nothing else. In particular: no other Tool View, no `AGENTS.md`, no
`CONTEXT.md`, no `README`, no Rust, nothing under `docs/research/`, and no
file the working tree already shows as modified (the branch carries an
unrelated, uncommitted Rust change set).

## 5. Rules the implementation keeps

- Evidence is a read-only projection: no new state, effects, timestamps,
  native calls, or actions. Every value comes from `session.tab`,
  `session.route`, `session.ui`, `session.data.overview.sourceAccess`,
  `session.latestRun` / `projectActiveRunContext`.
- Typed values only: every ledger row is an `EvidenceRow` with an
  `EvidenceValue` (`text` / `code` / `count`), rendered by `AccountFacts`.
- The card honesty law holds trivially (`complete · n` where `n` is the row
  count), exactly as the middle page's `facts` cards state it.
- Reading order is the authored order; do not set CSS `order`.
- Accent budget: none of this spends accent at rest.

## 6. Subagent brief (Opus)

One agent, one pass. It reads §1–§5, then `ActiveEvidenceView.tsx`,
`AccountGridPage.tsx`, `AccountCard.tsx`, `StructureLedger.tsx`
(`AccountFacts`, `EvidenceValueView`), `accountEvidence.ts`,
`ParquetAccountPages.tsx` lines 571–680 (the reference composition),
`account-grid.css`, the Evidence block of `explorer.css`, the `evidence.*` keys
in `en.ts`, and the two tests that touch the view. It implements §2–§4, runs
§7's gates, and reports: files changed, test counts before/after, any place
the plan could not be followed as written and what it did instead. It does not
start a dev server, does not use the Browser pane, does not commit, stash,
checkout or touch git state.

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

All three green, then the main agent smokes the Browser Mock on the running
Vite server (port 1420 — attach, never start a second one): File Tab open,
Bottom Panel at its default height and maximised, light and dark, a Session
with and without a Latest Run, and a left-docked Panel for the one-column case.

## 8. Outcome

Implemented 2026-09-06 by one Opus subagent (report: 7 files, 1371 → 1372
frontend tests, build and `git diff --check` green), then verified by the main
agent: `bun run build`, `bun run test:frontend` (1372 pass / 0 fail / 123
files) and `git diff --check` all green; Browser Mock smoke on the running Vite
server (port 1420, fresh tab, no console errors) covered the default-height
Panel, the maximised Panel, light and dark, a Session with a Latest Run (the
seeded Parquet Session) and one without (the mock Paimon table
`trips_by_vendor`, which also exercises the `snapshot` tone), and a left-docked
216px Panel.

One defect found in the smoke and fixed by the main agent: the view root is a
`height: 100%` grid scroll box, and Chrome sized its single auto row to the
box's height rather than to the page, so `.account-page__grid`'s `min-height:
0` shrank the card row to 24px and the boundary account drew over the cards.
`grid-auto-rows: max-content` on `.active-evidence-view` (with the reason in
the CSS comment) restores content sizing; the page is then 532px tall in a
186px box and scrolls, as §2 D7 intended.

Deviations from the text above, all accepted: D5's `note` renders above the
reads rather than between reads and warnings (it scopes what follows, and the
Evidence page has neither); D6's alert is the first child of the scroll owner,
above the page (the shell has no slot between its identity band and its grid),
and moving the Session error onto the grammar's announcement surface changes
its colour from danger to warning; two existing shell assertions that counted
cards and "Latest Run" over the whole Shell were re-scoped to the Editor host
and to the Outline, because the Dock now holds a second Account Grid page.

Observed, not defects: in the 216px left dock the identity bar wraps and the
state Tag elides to its first letter with the full words in its `title`, and
mono ledger values wrap inside their cells — the same behaviour the middle
page's bar and cards have at that width. The `ui.error` announcement path has
no Browser Mock fixture and was verified by markup only. ADR-0108 is Proposed;
native WKWebView acceptance is not claimed. Nothing is committed.

### 8.1 Revision 2 outcome (the Panel form, 2026-09-06)

The owner reviewed the card form in the app and set it aside ("放在这里有点浪费
空间"); §9 replaced it and one Opus subagent implemented §9.4 (report: 7 files;
`AccountGridPage.tsx` and `account-grid.css` back to their `HEAD` bytes; the
`evidence.boundaryScope` key removed; tests 1372 → 1372 with three more
`expect()` calls; build and `git diff --check` green). Two deviations, both
accepted: the "first chip" rule is written as `.evidence-strip__title +
.account-chip` because every head child is a `span`, and `--account-tone` is
not declared because nothing in the strip reads it.

Main-agent verification: `bun run build`, `bun run test:frontend` (1372 pass /
0 fail / 123 files) and `git diff --check` green again; Browser Mock smoke on
the running Vite server (port 1420, fresh tab, no console errors — a stale
"note is not defined" in the older tab was an HMR artifact from the subagent's
mid-edit window). Measured on the seeded Parquet Session at the default Panel
(186px body): strip content 152px, identity 26px, heads 20px, ledger rows 19px,
footnote 16px, no scrollbar, three 406px columns at a 1266px Panel. At a
1100px viewport (1038px Panel, three 330px columns) the Run head wraps its
chips to a second line (42px) and the strip is 174px, still without a
scrollbar. The mock Paimon table `trips_by_vendor` (no Run, `snapshot` tone)
gives 153px with the `is-none` group spanning the full 1234px as one 20px
line. Dark mode renders on the tokens. A 258px left dock gives one 234px
column, a three-line identity (73px), wrapped heads (37–42px) and no
horizontal overflow. Maximised, the strip sits at the top with empty surface
below, as §9.2 P9 says.

ADR-0108 was revised in place and remains Proposed; native WKWebView
acceptance is not claimed; nothing is committed.

## 9. Revision 2 — the Panel form (owner review, 2026-09-06)

### 9.1 Why the card form is wrong here

The card form is the *page* form of the grammar, and a Bottom Panel is not a
page: it is wide and short. Measured on the smoke tab (window 800×736, Panel
body 186px, three 191px cards): the identity band and three card headers are
all the reader sees at the default height, and everything else scrolls; each
`facts` card pays the four-row floor (128px) for three rows of evidence, a
30px header and a 22px provenance footer; the boundary spends a 77px dashed
block on one sentence; and the identity band stacks an eyebrow over an `h1`
for a Tab whose title is already on the Editor tab strip. Maximised, the page
is 532px of which roughly 180px is evidence.

What the owner wants is a design *for the Panel* that still reads as this
grammar. The grammar already has that form: ADR-0075's `StructureLedger` is
the same three declarations — group, coverage, provenance — stated as a
labelled ledger instead of a framed card. In a Panel the frame is the Panel
itself, so the accounts do not need frames of their own; they need to be
ledger groups, laid side by side because the Panel is wide.

### 9.2 Decisions (replace D1–D7; D8–D11 stand)

- **P1 — One strip, no cards.** The view renders one `evidence-strip`: an
  identity line, an optional alert line, a row of ledger groups, and a
  footnote. No `AccountGridPage`, no `AccountCard`, no `AccountBoundary`
  (revert the `note` prop added in D5; it is no longer used anywhere). The
  vocabulary stays: `CoverageChip` and `ProvenanceChip` (both exported by
  `AccountCard.tsx`), `AccountFacts` for the rows, `Tag`, the tone classes.
- **P2 — Identity is one line, 22px.** `header.evidence-strip__identity`:
  target-kind icon (16px, in the subject's tone, no box) · `.eyebrow` kind
  (`File Tab` / `Run Tab`) · name (13px, weight 650, `--text-heading`,
  ellipsis) · address (`--font-mono`, 11px, `--text-muted`,
  `margin-inline-start: auto`, ellipsis) · one state `Tag`. `flex-wrap: wrap`
  so a narrow dock breaks after the name. Bottom hairline `--border-editor`,
  4px below the line. Same facts as D2; a third of the height.
- **P3 — Accounts are ledger groups in columns.** `.evidence-strip__groups`
  is `grid-template-columns: repeat(auto-fit, minmax(min(100%, 300px), 1fr))`
  with a 12px column gap and no row gap. Each account is a
  `section.evidence-strip__group.is-{tone}` with a 2px tone edge on its
  inline-start (`--ledger-tone`, exactly the ledger's own group-label edge)
  and 8px of inset after it. Three columns from ~950px of Panel, two from
  ~620px, one below — no breakpoint, auto-fit does it.
- **P4 — The head carries the declarations.** `.evidence-strip__head` is a
  20px flex line: 13px icon in tone · title in the ledger's column-head voice
  (11px, weight 650, uppercase, `.07em`, `--text-secondary`) · `CoverageChip`
  pushed to the end (`margin-inline-start: auto`) · `ProvenanceChip`. Chips
  keep their 18px height. `flex-wrap: wrap` so a 300px column can break the
  chips onto a second line rather than clip them. Titles: `Source`,
  `Session`, `Latest successful Run` (the D11 keys).
- **P5 — Rows are the ledger at Panel density.** The group body is the same
  `AccountFacts` table (`structure-ledger account-facts`), with the strip
  setting `padding-block: 3px` on `.structure-ledger__term` and
  `.structure-ledger__value` so a row is 22px, the term column inset 0 and the
  value column inset 0 at the outer edges, and `table-layout: fixed` halves
  left as they are. Even-row banding stays (it is what makes a ledger a
  ledger); the magnitude marks never fire here (no `count` with an `of`).
  Rows per group are D4's, unchanged: Target / Target Revision / Source
  access; Session / Active Route / Current state; Execution Run / Output rows
  / Output batches / Duration.
- **P6 — No Run: the group is its head.** With no Run the third group renders
  its head with the `notApplicable` chip (`not applicable · No successful Run
  is captured for this Session.`) and no table. Because that chip is a
  sentence and chips do not wrap, the group takes the whole strip width
  (`grid-column: 1 / -1`) and sits last — the same rule the grammar applies to
  a `none` card. Provenance is omitted, as a body-less card omits it.
- **P7 — The notice is a footnote line.** `p.evidence-strip__note`, 11px,
  `--text-muted`, the projection sentence verbatim (a test asserts it), placed
  after the groups. No dashed box, no title, no scope line: the Panel tab's
  own hint already says "Read-only active context", and the footnote is the
  sentence that says what that means.
- **P8 — Errors stay an announcement.** `session.ui.error` renders as the D6
  alert line between the identity line and the groups.
- **P9 — Density and scroll.** Root: `height: 100%; overflow: auto;
  box-sizing: border-box; display: grid; grid-auto-rows: max-content;
  align-content: start; gap: 4px; padding: 6px 12px 8px`. Keep the
  `container: workspace-pane / inline-size` declaration (it is what lets
  `.evidence-warnings` and the chips behave in a docked Panel) and keep
  `grid-auto-rows: max-content` — §8 records why. With three groups and a
  four-row Run the strip is about 174px tall: identity 22 + hairline 5 +
  head 20 + 4 × 22 rows + note 16 + gaps and padding. It fits the default
  Panel without scrolling; a shorter Panel scrolls; a maximised Panel shows
  the strip at the top and empty surface below, which is honest — there is
  no more evidence.
- **P10 — Empty state and Run-Tab fallback** as D8 and D9.

### 9.3 The strip, drawn

Wide Panel, Session with a Latest Run:

```text
┌ .active-evidence-view (scroll owner · padding 6px 12px 8px) ─────────────────────────────────────────┐
│ ▣ FILE TAB  yellow_tripdata_2025-01.parquet                               rev · 8f2a:35c1   [ READY ] │ 22px
│ ───────────────────────────────────────────────────────────────────────────────────────────────────── │
│ ▎▣ SOURCE      complete · 3  decoder native │ ▎▣ SESSION     complete · 3  application contract │ ▎▣ LATEST SUCCESSFUL RUN  complete · 4  observed read │ 20px
│ ▎Target              Parquet file           │ ▎Session              session_local_01           │ ▎Execution Run              run · 01JQ4Q7B          │ 22px
│ ▎Target Revision     rev · 8f2a:35c1        │ ▎Active Route         File                       │ ▎Output rows                1,200                   │ 22px
│ ▎Source access       Local file             │ ▎Current state        Ready                      │ ▎Output batches             12                      │ 22px
│ ▎                                           │ ▎                                                │ ▎Duration                   1.84 s                  │ 22px
│ This Tool View restates existing typed Session and Run facts. It owns no evidence, history, native I/O, or shell process. │ 16px
└─────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

Session with no Run: the first two groups share the row; below them one
full-width line `▎▣ LATEST SUCCESSFUL RUN  [not applicable · No successful Run
is captured for this Session.]`, then the footnote. Left dock at ~220px: the
identity line wraps after the name; groups stack in one column; chips wrap
under their titles.

### 9.4 Files (replaces §4 for the subagent)

- `src/components/workbench/ActiveEvidenceView.tsx` — rewrite to the strip;
  keep `evidenceTargetLabelKey`, `targetKindTone`, `sessionStateLabel`.
- `src/components/primitives/AccountGridPage.tsx` — remove the `note` prop
  and its `null`-return clause (restore the file to its pre-§2 shape).
- `src/styles/explorer.css` — replace the `.active-evidence-view` block with
  the strip rules (`.active-evidence-view`, `.evidence-strip__identity`,
  `__groups`, `__group`, `__head`, `__note`, the two ledger padding
  overrides, `.is-none` span); tokens only, no literal radii.
- `src/styles/account-grid.css` — remove `.account-boundary__note`.
- `src/i18n/en.ts` — no change (the D11 keys are reused; `evidence.boundaryScope`
  becomes unused and is removed).
- `tests/inspector-workbench-shell.test.tsx` — rewrite the two Evidence
  assertions blocks to the strip markup: `evidence-strip__identity` with
  `<span class="eyebrow">File Tab</span>`, three `evidence-strip__group`
  sections with the three heads, three `account-chip--provenance`, the run
  id, the note verbatim inside `evidence-strip__note`; the no-Run test asserts
  the `is-none` group, the `notApplicable` chip text, no table inside it, and
  two provenance chips. Keep `extractEvidenceTool` and `extractEditorHost`.
- `docs/decisions/0108-…` — revise in place (still Proposed): Decision states
  the strip; add the card form to Rejected alternatives with the owner's
  reason (frames, four-row floors and a boundary block spend the Panel's
  height; only card tops visible at the default height).
- This file: §8 gains the revision-2 outcome.

Gates and smoke as §7, plus one measurement: the strip's height at the
default Panel with the seeded Session (target ≤ 180px, no scrollbar).
