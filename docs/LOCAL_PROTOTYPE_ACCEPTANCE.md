# Local Prototype Acceptance

- **Status:** Accepted for the 2026-08-04 pre-ADR-0018 Session Workspace and
  Workspace Explorer. The 2026-08-05 File/Run Tab lifecycle passes automated
  and Browser Mock gates; its native manual recheck is recorded separately. The
  2026-08-08 VS Code 2026 target passed #80 native acceptance. ADR-0033's
  recursive directional Editor Group delta is implemented and automated;
  directional native pointer drag remains a focused follow-up gate. ADR-0034's
  Tool Dock baseline passed its automated and Browser Mock gate but not native
  acceptance. ADR-0035's refinement passed its own fresh automated/build and
  Browser Mock gates on 2026-08-08 and passed a final automated/Browser recheck
  on 2026-08-09; native acceptance remains pending. ADR-0040's contextual
  Preview/Run Result implementation passes 404 frontend tests and the production
  build; its focused and required-size light/dark Browser Mock gates passed on
  2026-08-11. ADR-0041's Page Detail and scope-specific Preview columns pass
  423 frontend tests, 71 locked Rust workspace tests, the production build,
  rustfmt, Clippy, and a focused light/dark Browser Mock gate. Native acceptance
  remains pending for both deltas.
- **Last updated:** 2026-08-11
- **Target:** local macOS prototype with bounded user-authorized local-directory
  discovery, File/Run Tab-managed revision-bound Inspection Sessions, physical
  Page inspection, one bounded replaceable current-data Preview per File Tab,
  Session-local Latest Runs,
  and recursive directional main-window Panes

## Goal

Make the Session-based Plan/Map workbench locally deliverable with IDE-like
discovery, without implying that a directory is one dataset or that remote
sources, persisted workspaces, Run history, or semantic cross-Session comparison
already exist. The folder/file selection and full workflow below received manual
acceptance in the Tauri app on 2026-08-04. Browser Mock interaction remains
supporting visual evidence only.

## 2026-08-05 File/Run Tab delta

[ADR-0018](decisions/0018-bind-tabs-to-files-and-runs.md) supersedes the
route-per-Page model in ADR-0016/ADR-0017. The following delta is implemented:

- one ordered group of File and Run Tabs per Pane;
- one File Tab per opened Session, with every File/Query depth navigated in
  place through its Outline and Structural Breadcrumb;
- one immutable frontend Run snapshot per successful Run Tab, with
  Summary/Plans/Results/Arrow navigated in place;
- five-pixel drag activation, same-Pane reorder, cross-Pane move, and right-edge
  second-Pane creation;
- File-Tab-owned routes and inline preview state, plus final-reference lifetime
  shared with that Session's Run Tabs;
- final-reference-only native Session release in the frontend orchestration;
- a 42-pixel Tab row plus a smaller 24-pixel Structural Breadcrumb inside
  one 66-pixel Pane navigation frame; and
- responsive light/dark rendering at `1440 × 920` and `1080 × 700`, with no
  Browser Mock console errors.

This delta is not yet native-accepted. In particular, WKWebView pointer/trackpad
drag, final-reference native close failure behavior, and real-file workflow
continuity remain for the owner's manual Tauri recheck.

## In scope

- Open several independent local `.parquet` or `.pq` Inspection Sessions,
  including more than one File Tab and Session for the same path.
- Open one user-authorized local-directory Workspace Root at a time through the
  native folder picker — opening another replaces it — then lazily discover
  bounded pages of directories, regular `.parquet` / `.pq` candidates, and
  directories a Paimon-table probe classifies as table candidates.
- Refresh, close, or replace the discovery Root without refreshing, relabeling,
  or closing already-open Tabs or Sessions.
- Use ordinary Explorer activation to focus an already-open exact Revision or
  open one; use explicit fresh, fresh-to-side, or drag-to-Pane activation to
  create a new independent Session.
- Navigate each File Tab through File and Query without creating route Tabs;
  the File Tab never projects Latest Run navigation or prior Run evidence.
- Inspect file Overview, nested Schema, paged Row Groups, paged Column Chunks,
  and paged physical Pages using Parquet-native hierarchy.
- Preview data at every Parquet structure level and inspect its bounded,
  independently paged result below the current evidence without creating a Run
  or Plan or replacing Latest Run.
- Run read-only SQL against the fixed table `data`; retain at most the latest
  successful Execution Run in each Session.
- Open Latest Revision as a new Session and File Tab without changing the source
  Tab.
- Move File and Run Tabs into existing Panes or split above, below, left, or
  right without rereading them; resize nested Split separators and contract the
  layout when a Pane becomes empty.
- Inspect unoptimized logical, optimized logical, planned physical, and
  executed physical Plan Artifacts through Map, Profile, and Raw.
- Use same-Run Evidence Overview → Twin Canvas Phase Pair with independent
  Artifact state and no semantic alignment.
- Inspect bounded result rows and Arrow batch summaries.
- Use system, light, and dark appearance modes at the supported desktop window
  sizes.

## Automated gate

Run the repeatable gate from the repository root:

```bash
./verify-local-prototype.sh
```

The script's stages, in order, are: TypeScript build; frontend tests; Rust
formatting; Rust locked library tests; Clippy with warnings denied; disposable
Parquet generation with the native metadata and default SQL smoke; and a
`git diff --check` for whitespace errors in the resulting diff. Frontend and
Rust tests are each one stage, but individually cover:

- a Tauri MockRuntime IPC smoke that invokes the Session-keyed metadata,
  physical Page, inline-preview, and query commands through the registered
  handler, checks camelCase payloads, and covers independent Session coexistence
  and close;
- native Workspace Root tests for filtering, symlink/containment rejection,
  generation and Cursor invalidation, paging and cache limits, exact
  path-and-stamp focus-or-open, fresh activation, non-cascading removal, and
  camelCase MockRuntime IPC for list/activate/remove;
- frontend Workspace discovery tests for generation replacement, lazy child
  pages, continuation, stale-completion rejection, removal without Tab closure,
  deterministic focus-or-open placement, and fresh placement captured before
  asynchronous completion;
- a native fixture execution smoke through the command's stateful execution
  path that captures all four Plan phases, terminal metrics, bounded rows, and
  Arrow batch summaries;

The current post-Explorer gate passes. It includes a successful frontend build,
246 frontend tests with 1,302 assertions, Rust formatting, 62 Rust tests, and
Clippy with warnings denied. The script does not launch a GUI or claim that the
WebView bridge or native folder picker was exercised.

## 2026-08-05 ADR-0018 Browser Mock evidence (not native verification)

The File/Run Tab Workbench was inspected through the controlled Browser Mock at
`1440 × 920` and `1080 × 700` in light and dark modes:

- both sizes occupied exactly the viewport with no page-level horizontal or
  vertical overflow;
- every Pane kept a 42-pixel Tab row above a 24-pixel Structural Breadcrumb in
  one 66-pixel navigation frame;
- Overview → Row Groups → Row Group 0 → `vendor_id` → physical Page 0 retained
  exactly the same filename File Tab while the Breadcrumb exposed every valid
  ancestor;
- Breadcrumb navigation returned to Row Group 0, and Query replaced the File
  Tab content in place without changing the Tab count;
- successful Browser Mock execution left the File Tab at Query and appended a
  new Run Tab; the older Run Tab retained its own Results route and 1,200-row
  bounded evidence;
- returning to the File Tab exposed only File and Query, with no Latest Run
  branch or prior Run summary;
- each Run Tab exposed only Summary, Plans, Results, and Arrow in its Outline;
  Run-route changes did not create more Workbench Tabs;
- pointer drag created a second Pane for a Run Tab, moving it back contracted
  the empty Pane, and neither operation reread or reran evidence; and
- the clean interaction page reported no console warning or error.

This evidence proves only the Browser Mock state and presentation path. It does
not exercise native file selection, WKWebView pointer behavior, Tauri IPC, or
DataFusion execution.

## 2026-08-04 pre-ADR-0018 Browser Mock evidence (not native verification)

The then-current File Tab Session Workspace Vite surface was inspected through the
controlled browser at both `1440 × 920` and `1080 × 700`, in light and dark
modes. This is the Browser Mock path and is supporting UI evidence only; it does
not prove file selection, Tauri IPC, or native DataFusion execution.

- Both sizes rendered without horizontal overflow.
- Ordinary Open added a new independent File Tab instead of replacing the
  active Session.
- Independent Tabs retained independent Session state. Open Latest Revision to
  the right created a new Session without copying the Run.
- Submitting a Session-local Browser Mock query populated only that Session's
  Run and navigated to Latest Run / Summary.
- File hierarchy and Structural Breadcrumb navigation remained Session-local.
- Tab movement preserved the Session, and moving the final Tab out of a Pane
  contracted the empty Split Tree leaf.
- Map exposed typed tree semantics, keyboard traversal, search plus Enter
  navigation, collapsed-branch hidden-match summaries, Captured Projection
  path navigation, Fit Width, and selected-node evidence.
- Profile exposed one labeled, focusable listbox with option position/size
  semantics; Arrow Down moved the explicit selection.
- Phase Pair opened its Evidence Overview and Twin Canvas; Artifact A and B
  kept independent selected nodes and the surface stated that no node/metric
  alignment was inferred.
- Light and Dark modes changed the Session Workspace theme. The browser console
  reported no warning or error entries.

The native Tauri application also compiled and started successfully, and its
startup log contained no error. That repeatable evidence remains startup-only;
the separate native GUI checklist below received manual acceptance on
2026-08-04.

The Workspace Explorer slice was also inspected at `1440 × 920` and
`1080 × 700` in light and dark modes. The recorded supporting evidence is:

- [x] The Explorer remains a sibling of the Split Tree and never duplicates the
  Pane-local Open Tabs list.
- [x] Root discovery, lazy directory expansion, the bounded collection state
  surfaces, and minimum-window containment render without window overflow.
- [x] Ordinary activation focuses an exact open Revision; fresh and
  fresh-to-side actions create new Tabs in their captured target Pane.
- [ ] A real pointer drag from Explorer to Pane was not exercised by the
  controlled browser driver. The separate copy/fresh and existing-Tab
  move-only paths are implemented; pointer drag was subsequently covered by the
  accepted native manual checklist.
- [x] Root refresh replaces the visible discovery generation, and Root removal
  leaves all open Tabs visible and usable.
- [x] Explorer controls, keyboard alternatives, focus indicators, collapsed
  activity rail, and light/dark appearance remain usable with no console warning
  or error.
- [x] Query execution visibly disables Add Root, Explorer activation/drag, and
  direct file-open controls instead of silently ignoring those actions.

## Native GUI smoke gate

This checklist is the pre-ADR-0018 sign-off record and is retained as history,
not rewritten as the UI changes: several items below name a Latest Run root on
every Session and an **Add Workspace Root** control that added Roots without
replacing them, neither of which describes the current Tab or Explorer model
(see the 2026-08-05 delta above and [ARCHITECTURE.md](ARCHITECTURE.md)). A
fresh native recheck against current behavior is still owed; do not use this
section as today's instructions.

Start the Tauri application:

```bash
./run-prototype.sh
```

Use `test-data/prisena-demo.parquet` plus a disposable copy whose modification
time can be changed safely, and verify each item in order:

- [x] The macOS window opens with one fused title-bar surface: the native
  traffic-light controls overlay the WebView app chrome, no separate native
  title strip or simulated second set is visible, and the title-bar background
  remains correct in light and dark appearance. Dragging any non-control point
  across the full app bar moves the native window, while the appearance and
  **Open…** menus remain clickable without initiating a drag.
- [x] Add `test-data` through **Add Workspace Root**. The native folder picker
  returns a local-directory Root, and its displayed path matches the selected
  canonical directory. Reselecting the same canonical directory does not create
  a duplicate native Root.
- [x] Expand nested directories and use **Load More** where available. Listings
  contain only directories and regular `.parquet` / `.pq` candidates; symlinks,
  special entries, and unrelated files are not exposed. A deliberately bounded
  large-directory fixture reports truncation rather than implying completeness.
- [x] Ordinary candidate activation focuses a File Tab for the exact current
  path-and-stamp Revision when one exists. Fresh and fresh-to-side controls
  always create a new Session. Dragging an Explorer entry into a Pane also
  creates a fresh Session, while dragging an existing Tab remains layout-only.
- [x] Refresh the Root and confirm previously returned Entry/Cursor references
  are stale. The listing changes generation, but open Tabs keep their opening
  Revisions. Remove the Root and confirm those Tabs remain open and usable.
- [x] Opening a real file creates a new File Tab in the active Pane. Its source
  path, Revision, row count, Row Group count, and leaf-column count are visible.
- [x] Opening the same path again creates another Inspection Session instead of
  activating, replacing, or sharing the first. Closing either Tab leaves the
  other usable and releases only the closed native Session.
- [x] Each Pane has a local Tab bar. Moving a Tab within or between Panes keeps
  the same Session ID, Revision, route, SQL draft, and Latest Run and performs no
  native reread. Moving the last Tab out of a Pane contracts the Split Tree.
- [x] Keyboard-accessible **Move to New Column** and **Open Latest Revision in
  New Column** alternatives exist. The former moves; the latter rereads and
  creates a new Session.
- [x] Every Session exposes File, Query, and Latest Run roots. Deeper navigation
  replaces the main content and a clickable Structural Breadcrumb returns to
  valid ancestors without acting as visit history.
- [x] Overview and nested Schema render without a console error. Row Groups,
  Column Chunks, and physical Pages page through available metadata in the
  owning Session. A Page exposes physical `ordinal` separately from optional
  `dataPageOrdinal`, and the breadcrumb reaches
  `File / Row Groups / Row Group / Column Chunk / Page`.
- [x] Every standard Panel title toggles its body with keyboard or pointer,
  including Plan and Phase Pair. Folding then expanding preserves current table
  scroll, query draft, Plan phase/node selection, and Phase Pair state. Pager,
  Run, Close, Compare, and evidence-origin actions do not toggle the Panel; a
  folded fill Panel shrinks to its header without leaving an empty full-height
  surface.
- [x] **Preview data** works at file/collection, Schema field, Row Group,
  Column Chunk, and readable Data Page scope. Its independently paged table
  appears below the current structure evidence; changing inline-preview result pages does not
  change metadata pages, create a Run or Plan, navigate to Query, or replace the
  Session's Latest Run.
- [x] A Dictionary or Index Page, and a Data Page without a trustworthy row
  range, reports inline preview unavailable. Nested/repeated Data Page V1
  `numValues` is never mislabeled as logical rows without usable Offset Index
  evidence.
- [x] Open Latest Revision leaves the source Tab unchanged, copies its SQL draft,
  resolves its route in the new Revision, and contains no Latest Run. If the
  copied leaf no longer exists, the new Tab falls back to its nearest valid
  ancestor rather than reusing a cross-Revision Node Reference.
- [x] After a source path changes, already cached evidence in the old Tab remains
  visibly bound to the old Revision. A later metadata, physical Page,
  inline-preview, or query request that requires native I/O rejects the stamp
  mismatch and offers Open Latest Revision; it neither clears nor silently
  refreshes the old Tab.
- [x] Query accepts read-only SQL against `data`; DDL, DML, and non-query
  statements remain rejected. A successful query changes only the owning Tab's
  Latest Run and navigates to `Latest Run / Summary`.
- [x] A failed query remains in Query and preserves that Session's prior
  successful Latest Run. Another Tab's draft, route, and Run do not change.
- [x] The Run completes and the executed physical Artifact contains terminal
  metrics from the fully drained execution.
- [x] All four native Plan phases are reachable under Latest Run / Plans. Map,
  Profile, and Raw agree on the active Artifact, and Raw remains labeled
  authoritative.
- [x] Map search, tree/forest folding, keyboard navigation, selected-path
  reveal, Fit Width, overview rail, and the selected-node Inspector work at
  both 1440 × 920 and 1080 × 700.
- [x] Profile focus does not replace an Inspector selection when the current
  metric sequence lacks that operator; explicit keyboard or pointer navigation
  does replace it.
- [x] Phase Pair shows two distinct same-Run Artifacts with independent
  selection and scrolling. It does not claim node alignment or semantic diff
  and remains distinct from the Workspace's two-Pane layout.
- [x] Results show retained rows separately from total rows; Arrow shows total
  batches separately from retained batch summaries.
- [x] Two side-by-side Sessions keep independent route, selection, paging,
  scroll, SQL, and Run state and expose no implicit Comparison or synchronization.
- [x] File Tab titles distinguish same-path Sessions by Revision modification
  time and duplicate ordinal; accessible descriptions expose the complete path,
  size, precise modification time, and opening time.
- [x] Light and dark modes at 1440 × 920 and 1080 × 700 have no horizontal
  overflow, and the browser/WebView console has no application errors.

## Evidence and scope rules

- Browser-only Vite preview is visual development data, not native verification.
- A Workspace Root and Explorer are discovery only. They own no Tab,
  Inspection Session, Revision, Run, route, or evidence, and browsing several
  candidates does not define a directory-backed dataset.
- Root, Entry, and Cursor identifiers are opaque process-local references. The
  WebView must never replace them with a submitted filesystem path.
- Root refresh invalidates one discovery generation; Root removal is
  non-cascading and never refreshes or closes an Inspection Session.
- Plan Projection nodes and edges are typed, bounded, Artifact-scoped evidence;
  the frontend does not parse Raw text to invent topology.
- Map cards preview one preferred exact captured metric observation and may show
  one separately captured `output_rows` observation. They do not aggregate
  either value, invent a cost percentage, or infer cross-phase equivalence.
- A Map is unavailable when its Projection is unavailable; the UI fails closed
  to Raw rather than claiming that Raw capture is a complete Projection.
- A new Run or leaving Plans clears ephemeral Artifact-local selection and
  representation memory.
- A File Tab owns its File-or-Query Route and inline-preview state while binding
  one Session. Each Run Tab owns one immutable successful Run snapshot. Equal
  paths or Revisions do not
  authorize shared Session, SQL, cached evidence, or Run state.
- Moving a Tab is layout-only. Aside from choosing the same path again in
  the picker, Open Latest Revision is the explicit same-path reread action, and
  it always creates a new Session.
- Cached evidence keeps its opening Revision. A stamp mismatch rejects later
  native I/O rather than relabeling cached evidence as current.
- Inline current-data preview is File-Tab-, Session-, and Revision-scoped inspection,
  not a Query or Execution Run. It has no Run ID or Plan and cannot replace
  Latest Run.
- Physical Page `ordinal` counts every Page in one Column Chunk;
  `dataPageOrdinal` counts only Data Page V1/V2. Values become Page rows only
  when the reported row-range evidence supports that interpretation.

## Explicitly outside this delivery

- Detached native editor windows, persisted Workspace layouts, persisted Tabs,
  or reopening Sessions after process exit.
- Persisted Workspace Roots, filesystem watching, directory-backed datasets,
  remote files, cloud/object-store/lakehouse sessions, database adapters, or
  network access.
- Cross-Session or cross-Run semantic Plan comparison and linked navigation.
- Query cancellation, timeout, arbitrary resource budgets, or packaging,
  signing, and notarization.
- Dedicated Column Index, Offset Index-location, and Bloom-filter content views;
  complete Page export; per-value encoded byte spans; dictionary IDs; and an
  asserted physical-position-to-logical-row join beyond the implemented bounded
  Page Detail evidence.

## Sign-off record

| Gate | Result | Evidence |
| --- | --- | --- |
| Repeatable full automated gate | Passed | `./verify-local-prototype.sh` |
| Frontend build/tests | Passed | Build plus 246 tests |
| Rust format/tests/Clippy | Passed | rustfmt, 62 locked library tests, and Clippy with warnings denied |
| Disposable fixture/query smoke | Passed | Generator output and native tests |
| Session-keyed native registry and command contract | Passed | Locked Rust and MockRuntime tests |
| Local Workspace Root registry and activation contract | Passed | Locked Rust and MockRuntime tests plus accepted native folder-picker interaction |
| File/Run Tab Workspace state and interaction tests | Passed | Frontend model and presentation tests |
| Workspace Explorer state and Browser Mock interaction | Passed (representative Browser Mock; historical pointer drag covered by the 2026-08-04 native acceptance) | 246 frontend tests plus required-size light/dark interaction checks above |
| Session Workspace Browser Mock UI evidence | Passed (not native) | Controlled Vite inspection at both required sizes and themes |
| Session Workspace Tauri compile/start | Passed (startup only) | Native application started with no logged error |
| Session Workspace native GUI smoke | Passed — user-confirmed 2026-08-04 | Completed checklist above |
| ADR-0018 File/Run Tab Browser Mock UI | Passed (not native) | In-Tab file depth, Query, immutable old/new Run Tabs, pointer-created second Pane and contraction, plus `1440 × 920` and `1080 × 700` light/dark checks with a clean console |
| ADR-0018 File/Run Tab native GUI smoke | Pending owner recheck | Browser Mock evidence must not substitute for WKWebView/native verification |

## 2026-08-08 VS Code 2026 target and native acceptance

[ADR-0031](decisions/0031-adopt-the-vs-code-2026-workbench-direction.md)
locks prototype Variant A plus the owner-requested shared active-Tab Tab Outline.
This record is independent of the historical 2026-08-04/05 checklists above:
the old 42px/24px navigation and Pane-local Outline observations remain facts
about that accepted baseline and are not rewritten as evidence for the new
target.

The disposable page was inspected at `1440 × 920` in light mode and at
`1080 × 700` in dark mode, including Overview, Query, deep structure, immutable
Run, one/two Pane layouts, Explorer/Outline visibility, Command Center filter
and Escape, Pane-local structural picker Escape, and A/B/C query-param routing.
The document matched the viewport without page-level horizontal overflow and
the browser console had no application errors. Every visible value was marked
MOCK; no Tauri command, native picker, real Session, or real evidence was used.

The following is the separate issue #80 production/native acceptance matrix.
Issues #77–#79 have automated and Browser Mock evidence for role surfaces,
Codicons, typography, neutral framing, the bounded Command Center keyboard and
focus contract, shared structural navigation, named route-frame flattening,
and the 1440×920 / 1080×700 overflow gates. The production Tauri window then
passed the separate native matrix on 2026-08-08:

- [x] Inspect `1440 × 920` and `1080 × 700` in light, dark, and system modes,
  with Explorer shown/hidden and one/two Panes; no viewport overflow or console
  errors.
- [x] Verify exactly one shared collapsible Tab Outline below Explorer follows
  the active Pane and active File/Run Tab. A second Pane never creates a second
  shared Outline, an absent active Tab shows no synthetic tree, collapsed state
  retains only that one Outline header, and hiding the Tool surface creates no
  second Route owner.
- [x] Verify every Pane keeps its Structural Breadcrumb and on-demand
  Structural Quick Navigation; the picker lists only valid typed Routes,
  restores focus on dismissal, and supports Arrow/Home/End/Enter/Escape.
- [x] Verify the Command Center lists only open Tabs, valid current Routes, and
  fixed admitted actions; it has no arbitrary path/evidence search, fake
  Back/Forward history, extensible registry, or configurable keybindings.
- [x] Verify title controls are non-drag interactive regions while the remaining
  native title strip still drags the macOS window.
- [x] Inspect computed typography: 13px primary Workbench copy, 12px body and
  evidence, at least 11px secondary/status copy, and 12px monospace evidence;
  no clipped 30–32px table rows or control labels.
- [x] Verify a resting Pane has no accent perimeter; visible keyboard focus is
  2px and evidence/status/storage colors remain independent from the fixed
  semantic accent roles in light, dark, and system appearance.
- [x] Verify Overview, Query, and Run Summary read as continuous Editor surfaces
  while tables, CodeMirror/SQL, Raw Plan/evidence blocks, notices, inline
  preview, and repeated physical entities retain bounded semantic islands.
- [x] Verify standard Panel folding still applies `hidden` without unmounting,
  leaves actions outside the disclosure trigger, and preserves draft, table
  scroll, and Plan selection.
- [x] Repeat native source open, structure navigation, SQL Run creation, Tab
  move/split, Paimon navigation, containment, and final-reference Session-close
  smoke paths to prove the presentation rewrite did not bypass reducer/API/native
  ownership.

The native pass exercised the real macOS traffic lights and title drag region,
title-control no-drag hit targets, Explorer hide/restore, one shared Outline
across two Panes, Pane-local typed route selection, a direct Parquet picker,
two independent successful Parquet Runs, the Paimon directory picker,
Snapshot/Manifest/Data-file drill-in, a successful Paimon Run with snapshot and
schema binding, the adversarial data-file containment warning/query block, and
final-reference Tab removal. It found one native-only ordering defect: Quick
Access could remain exposed behind a synchronous native picker. Command
execution now starts in the next browser task after the closed state commits;
the Parquet and Paimon pickers were rerun and Quick Access was absent after both
sheets returned. No application error appeared in the Tauri terminal during
the pass.

## 2026-08-08 recursive directional Editor Group delta

[ADR-0033](decisions/0033-use-recursive-directional-editor-groups.md) removes
the old two-Pane cap without changing Tab, Session, Route, Run, or native
ownership. Its focused gate is separate from the historical #80 evidence above:

- [x] The pure Split Tree interface inserts left/right as vertical branches and
  up/down as horizontal branches while preserving stable visual leaf order.
- [x] Reducer tests create three nested Panes, move the existing Tab without a
  reread or clone, contract empty leaves, and resize a named Split independently.
- [x] Every visible Pane renders four transient ten-percent edge targets only
  during Tab drag; the selected direction previews the destination half, while
  center and Tab targets retain merge/reorder behavior.
- [x] A sole Tab cannot split against its own Pane edge; moving it relative to
  another Pane remains valid and uses normal empty-Pane contraction.
- [x] Split separators remain focusable, pointer- and keyboard-resizable, expose
  a 10–90 percent range, and render a neutral one-pixel hairline inside the
  existing eight-pixel hit target.
- [ ] Repeat real WKWebView pointer drag into all four edge directions, nested
  separator resize, and three-Pane focus/Outline following before treating this
  delta as separately native-accepted.

## 2026-08-08 Tool Dock Layout graduation gate

[ADR-0034](decisions/0034-adopt-a-presentation-only-tool-dock-layout.md)
records the owner-selected Docking Workbench Variant A. It is distinct from
ADR-0031's earlier Variant A and does not rewrite the completed #80 evidence
above. The disposable Docking Workbench page remains Browser Mock decision
evidence; the production route now supplies separate implementation/browser
evidence, but neither one proves native behavior.

| Gate | Result | Evidence required |
| --- | --- | --- |
| Owner selection | Passed — Variant A selected 2026-08-08 | ADR-0034 and frozen prototype record |
| Production Tool Dock implementation | Passed — 2026-08-08 | Pure transition/isolation tests, complete frontend tests/build, and required-size production-route browser matrix below |
| Tool Dock native acceptance | Pending | Separate real WKWebView/macOS matrix below; Browser Mock cannot substitute |

Production graduation evidence completed on 2026-08-08:

- [x] Pure Tool Dock tests cover the Explorer / Outline / Evidence default
  placement, stacked Sidebar order and collapse, tabbed Bottom Panel active
  View, move/reorder, reveal-in-current-region, View/region toggle, bounded
  resize with distinct requested/effective sizes, responsive suppression, and
  reset.
- [x] Reducer and adapter tests prove Tool View moves never dispatch Workspace
  Tab actions, mutate the recursive Editor Split Tree, reread a source, or
  change Tab/Pane/Session/Route/Run/evidence ownership.
- [x] The complete frontend test suite and production build pass, followed by
  `git diff --check`.
- [x] Inspect the real Browser Mock production route at `1440 × 920` and
  `1080 × 700` in light and dark modes with Primary Sidebar, Secondary Sidebar,
  and Bottom Panel shown and hidden; no page-level overflow, application console
  warning, or application console error.
- [x] Verify Explorer resets to Primary, the one active-Tab Outline resets to
  Secondary and follows focus across nested Editor Groups, and Evidence resets
  to Bottom. Sidebars stack assigned Views; Bottom Panel tabs assigned Views.
- [x] Move every Tool View among all three regions by pointer header drag and by
  a labelled keyboard/menu path. Activity Bar reveal must preserve the moved
  region, expose it, and expand/select the View rather than moving it home.
- [x] Resize both Sidebars and Bottom Panel by pointer and keyboard separator;
  hide/reveal regions through title controls; verify the requested size returns
  after responsive suppression and reset restores all defaults.
- [x] Inspect the Modern UI geometry in both sizes/themes: transparent shell
  chrome, rounded neutral Parts, compact headers, tight gaps, three-dot sashes,
  and the deliberate neutral 1px central Editor border. The border must not use
  the active accent or duplicate a focus perimeter around each Editor Group.
- [x] Inspect Evidence with no active Tab and with File and Run Tabs. It may show
  only exact existing typed active-context facts and honest empty/unavailable
  states; it must expose no Mock log, chronology, timestamp, synthetic native
  event, or newly invented query evidence.
- [x] Recheck keyboard focus visibility and ARIA region/tab/separator state;
  source/contract tests lock Escape, blur, pointer-cancel cleanup and keep
  Editor Tab DnD independent from Tool View DnD. The real WKWebView cancellation
  gesture remains part of the native list below.

The implementation row and current-runtime documentation were flipped after
this list passed. Native acceptance remains pending until all of the following
are exercised in the real Tauri window:

- [ ] Repeat `1440 × 920` and `1080 × 700` in light, dark, and system modes with
  all three Tool regions shown/hidden and resized; check the WebView console and
  Tauri terminal for application errors.
- [ ] Drag Explorer, Outline, and Evidence across Primary, Secondary, and Bottom
  with a real macOS pointer; exercise keyboard moves, title toggles, Activity Bar
  reveal, panel tabs, stacked Sidebar collapse, and every resize separator.
- [ ] Verify title controls remain no-drag islands while the remaining native
  title strip still drags the macOS window, including after Tool moves.
- [ ] Repeat real Parquet and Paimon source open, nested structure navigation,
  SQL Run creation, recursive File/Run Tab move/split, containment, and
  final-reference Session close to prove Tool docking bypasses no reducer,
  adapter, or native lifetime seam.

Only after that native list passes may the native row and remaining
`native acceptance pending` markers be changed to a dated pass. If the
prototype is archived before native acceptance, record that native status as
explicitly pending rather than inferring it from browser evidence.

## 2026-08-08 ADR-0035 Tool projection refinement gate

[ADR-0035](decisions/0035-refine-tool-regions-and-active-context-projections.md)
partially supersedes ADR-0034's empty-region, three-View, Activity Bar, and
current-chain-only Outline clauses. The ADR-0034 pass above remains historical
evidence for that baseline and must not be relabelled as evidence for this
delta. ADR-0040 later supersedes this section's four-View and combined Results
expectations. Checked items below preserve dated historical evidence; they do
not describe the current File/Run contextual output contract.

| Gate | Result | Evidence required |
| --- | --- | --- |
| Owner feedback | Passed — seven production-route comments accepted 2026-08-08 | ADR-0035 |
| Working-tree implementation | Present — 2026-08-08 | Region/View projection, Outline, Results, Plan Inspector, and Breadcrumb adapters |
| Automated/build reacceptance | Passed — final recheck 2026-08-09 | `bun test tests`: 302 pass / 0 fail / 1,557 expectations; `bun run build`; `git diff --check` |
| Browser Mock reacceptance | Passed (not native) — final recheck 2026-08-09 | Production route at 1440×920 and 1080×700 in light/dark; seven owner paths, bounded lazy Outline, local region toggles, persistent empty-region drop target, no page overflow, and no console warning/error |
| Native acceptance | Pending | Real WKWebView/macOS pointer, resize, title-drag, source/Session, query, and Plan-selection matrix |

Do not check any item below merely because the working-tree code renders or an
earlier Tool Dock test passed.

### Automated and Browser Mock delta

- [x] Prove each title layout button toggles only its named Primary Sidebar,
  Secondary Sidebar, or Bottom Panel and preserves every other region, View
  placement, and requested size.
- [x] Explicitly reveal an empty Secondary Sidebar and verify that it remains a
  labelled, keyboard-accessible drop target instead of disappearing. Then move
  a Tool View into it and back out without changing Editor Tabs or Routes.
- [x] Historical ADR-0035 baseline: Activity Bar contained only Workspace
  Explorer, while Outline, Evidence, and the then-combined Results Tool remained
  reachable through title region controls and labelled Tool paths.
- [x] With the Parquet Browser Mock, verify the shared Outline is collapsed by
  default and can expose all 320 Row Group addresses. Expand a Row Group and
  Column Chunk through existing bounded loaders, verify large direct-child sets
  remain range-grouped or paged, and confirm no second Route/evidence owner or
  invented unloaded path appears.
- [x] Historical ADR-0035 baseline: the Bottom Panel had Evidence and Results;
  File context followed Session Latest Run and Run context retained its exact
  immutable snapshot. ADR-0040 removes the File Latest-Run projection.
- [x] On a single-Artifact Map/Profile Plan, change selected operators and
  verify the selected-node Inspector updates below the shared Outline tree and
  no Inspector column remains in the central Plan canvas. Raw and Phase Pair
  must expose no single selected-operator Inspector; Phase Pair retains only its
  two Artifact-local evidence trays.
- [x] Inspect the Structural Breadcrumb against the pinned Code-OSS 1.132
  control: 22px row, 13px text, 16px icon/separator slots, bounded truncation,
  final-separator suppression, and underline-based focus/selection. Prisena
  semantic color and active highlighting may differ, but typed route ancestry
  and navigation must not.
- [x] Repeat the historical production Browser Mock route at `1440 × 920` and
  `1080 × 700` in light and dark modes with the then-current four Tool Views,
  explicit empty regions, deep Outline expansion, Results, and Plan selection. Record page overflow,
  keyboard/focus/ARIA state, application warnings, and application errors.

### Native delta

- [ ] Repeat the region-local title toggles, explicit empty-region drop target,
  five-View move/select paths across File and Run contexts, stacked Sidebar
  disclosure, Bottom Panel tabs, and every resize separator with a real macOS
  pointer and keyboard.
- [ ] Verify title controls remain no-drag islands while the remaining native
  title strip still drags the window after regions are emptied, hidden,
  restored, and repopulated.
- [ ] Open the real Parquet fixture, inspect all Row Group addresses lazily,
  replace and dismiss the File-owned Preview without a Latest-Run fallback,
  execute two real queries, and verify each Run Tab exposes only its own
  immutable Run Result without bypassing Session or final-reference lifetime
  rules.
- [ ] Change real single-Artifact Plan selection in Map and Profile and verify
  the Outline Inspector resolves only that Run's exact immutable Plan evidence;
  check the WebView console and Tauri terminal for application errors.

Only dated evidence for every applicable list may change ADR-0035's pending
markers. Browser Mock evidence cannot satisfy the native list.

## 2026-08-09 ADR-0036 Results and Modern UI adapter delta

[ADR-0036](decisions/0036-project-current-data-previews-through-results.md)
partially supersedes ADR-0035's Run-only Results projection and the earlier
Editor placement of current-data preview. ADR-0035's dated pass remains
historical evidence for its baseline. ADR-0040 now supersedes ADR-0036's
combined Results identity and File Latest-Run fallback. The checked list below
is retained only as dated evidence for that superseded baseline.

| Gate | Result | Evidence required |
| --- | --- | --- |
| Owner feedback | Passed — six production-route comments accepted 2026-08-09 | ADR-0036 |
| Working-tree implementation | Present — 2026-08-09 | Active Results union, completion reveal, named Grid slots, Explorer toggle, indexed Dock moves, one-row Modern UI Panel title, transient Panel maximize/restore, typed Explorer/Outline icons, and Tab/Tool header adapters |
| Full automated/build reacceptance | Passed — 2026-08-09 | `bun test tests`: 330 passed, 0 failed, 1,666 expectations across 37 files; `bun run build` passed with only the existing chunk-size warning; `git diff --check` passed |
| Browser Mock interaction reacceptance | Passed (not native) — 2026-08-09 | Activity and title toggles stayed Region-local; Results moved Bottom → Secondary by direct pointer drag and returned through reset; Panel maximize/restore preserved its size; close/reveal retained Tool placement; Results displayed typed source/Run provenance; no console warning or error |
| Required-size light/dark matrix | Passed (not native) — 2026-08-09 | 1440×920 and 1080×700, light and dark: 32px single-row Panel title, 520px-or-wider Editor at the narrow gate, no page overflow, and theme-safe Tool/Editor/semantic icon colors |
| Native acceptance | Pending | Real WKWebView/macOS preview/query, pointer Dock, Region toggle/resize, title drag, and source/Session matrix |

### ADR-0036 delta checklist

- [x] Historical ADR-0036 baseline (then labelled **Query current data**): the Preview action activated the
  combined Results Tool, rendered the bounded Preview there, and left no
  duplicate Preview in Editor.
- [x] Historical ADR-0036 baseline: dismissing a File Preview could reveal
  Latest Run in the combined Results Tool. ADR-0040 explicitly removes this
  fallback.
- [x] Toggle Primary from the title and Activity controls without changing the
  Secondary or Bottom requests or reassigning the Editor's Grid slot.
- [x] Move the historical combined Results Tool between Bottom and Secondary through the labelled menu;
  expose earlier/later keyboard ordering and indexed pointer drop semantics.
- [x] Verify the pinned Modern UI values: 32px Tab strip, 24px/4px pills,
  13px/600 Tab labels, 28px Tool headers, 12px/600 Tool titles, hidden auxiliary
  header hint, and neutral theme-derived active/hover fills.
- [x] Render the historical Bottom Panel as one 32px title row with Tool tabs,
  active-View actions, Move Panel, Maximize/Restore, and Close; suppress the
  repeated inner Tool header without suppressing content provenance.
- [x] Keep one visible Editor split/move affordance and place **Open Latest to
  Right** in the Editor overflow rather than beside the group action.
- [x] Map Explorer resources and Outline addresses to typed icons and
  theme-adaptive semantic tones; use indentation/disclosure, not hue, to encode
  tree depth.
- [x] Repeat at 1440×920 and 1080×700 in light and dark, checking overflow,
  focus, Tool movement, Panel maximize/restore/close, result provenance, and
  application warnings/errors.
- [ ] Use the current ADR-0040 native matrix below; the superseded combined
  Results path is no longer an acceptable native target.

Only dated native evidence may change the remaining pending row. Browser Mock
evidence cannot satisfy the native row.

## 2026-08-11 ADR-0040 Preview and Run Result contextual gate

[ADR-0040](decisions/0040-split-preview-and-run-result-tool-views.md)
partially supersedes ADR-0035/0036's four-View combined Results contract. It
retains five fixed Tool identities but projects a mutually exclusive active-Tab
set: File has Evidence plus Preview; Run has Run Result only. Historical passes
above do not satisfy this delta.

| Gate | Result | Evidence required |
| --- | --- | --- |
| Owner decision | Passed — accepted 2026-08-11 | ADR-0040 |
| Working-tree implementation | Present — 2026-08-11 | `projectActiveTabTools`, generic `availableViewIds` layout filtering, `PreviewToolView`, `RunResultToolView`, and five `WorkbenchViewId` values |
| Frontend tests | Passed — 2026-08-11 | `bun run test:frontend`: 404 passed / 0 failed |
| Production build | Passed — 2026-08-11 | `bun run build`; only the existing greater-than-500-KiB chunk warning |
| Focused Browser Mock reacceptance | Passed (not native) — 2026-08-11 | File exposed exactly Evidence+Preview; Preview revealed at request start and File→Row Group replaced one slot; its context rail resized by pointer and keyboard and reset by double click; Run exposed exactly Run Result; File restoration retained Preview; no Editor duplicate; 0 new console warnings/errors after the final reload |
| Required-size light/dark matrix | Passed (not native) — 2026-08-11 | Production route at 1440×920 and 1080×700 in light and dark: File exposed Evidence+Preview and Run exposed only Run Result; Left/Center/Right/Justify footprints stayed bounded; Preview context and data remained distinct adjustable blocks with a narrow-side stacked fallback; AppChrome held no split action while the Pane retained one; Column Chunk and Page provenance stayed honest; no page-level overflow or final console warnings/errors |
| Native acceptance | Pending | Real WKWebView/macOS Preview, query, contextual Tool, pointer, resize, title-drag, and source/Session matrix |

### Automated contract

- [x] Admit exactly five fixed identities: Workspace Explorer, active-Tab
  Outline, Evidence, Preview, and Run Result. Keep this a closed product set,
  not a runtime extension registry.
- [x] Keep active-Tab policy in `projectActiveTabTools`: File returns Evidence
  plus Preview, Run returns Run Result only, and no active Tab returns only the
  two Shell Views with no contextual Bottom-Panel View.
- [x] Keep `projectWorkbenchLayout(state, viewport, availableViewIds)` generic:
  filter unavailable Views, resolve an effective active View, and preserve
  remembered placement/order without learning File, Run, Preview, or Results
  semantics.
- [x] For a File Tab, starting **Preview data** immediately reveals
  Preview and advances one slot through loading to a terminal state. A new
  scope/page replaces that slot; dismissal exposes an honest empty state and
  never falls back to Latest Run.
- [x] For a Run Tab, expose only Run Result and bind it to that Tab's exact
  immutable `QueryResult`, even after a newer Run advances the Session's Latest
  Run pointer.
- [x] Keep the typed Run Results Route temporarily as a compatibility reveal
  bridge to Run Result, with no duplicate result table in Editor.
- [x] Preserve native interfaces, Preview limits, request-correlation guards,
  Session lifecycle, and Run immutability; Tool state owns no evidence.

### Browser Mock delta

- [x] Open a File Tab and verify Bottom Panel exposes exactly Evidence and
  Preview. Start a Preview and verify Preview reveals immediately with loading
  state, then renders the terminal bounded window.
- [x] Change from File scope to Row Group scope and verify the request replaces
  the same single Preview slot rather than adding a View, Tab, or history item.
- [x] Execute a query, activate its Run Tab, and verify Bottom Panel exposes
  exactly one Run Result with no Evidence or Preview and no Editor duplicate.
- [x] Switch back to the File Tab and verify its Preview state is restored; the
  application console reports no new warnings or errors after the final reload.
- [x] Resize the shared data-Tool context rail with a pointer beyond the narrow
  separator hit area, with labelled keyboard controls, and reset it by double
  click without changing Preview or Run Result ownership.
- [x] At `1440 × 920` and `1080 × 700` in light and dark modes, open a File Tab
  and verify Bottom Panel exposes only Evidence and Preview, with Evidence
  active after reset and no page-level overflow.
- [ ] At a required-size route, dismiss Preview and confirm an honest empty
  state with no Latest-Run fallback; execute another query and confirm each Run
  Tab continues to project its own immutable Results.
- [ ] Exercise pointer and labelled keyboard/menu movement for Evidence,
  Preview, and Run Result. Switch File/Run context and verify unavailable Views
  disappear without losing remembered placement or creating an empty duplicate
  Tool frame.
- [ ] Navigate the typed Run Results Route and verify it reveals Run Result
  without a second Editor table. Check visible focus, tab/region ARIA state,
  application-console warnings/errors, and viewport overflow.

### Native delta

- [ ] Repeat the Preview request/replacement/dismissal path against a real local
  Parquet file in WKWebView; verify it creates no SQL, Run, Plan, native reread
  beyond the requested Preview, Session close, or Latest Run mutation.
- [ ] Execute two real queries and verify each active Run Tab exposes only its
  own immutable Run Result while File context exposes no query-output fallback.
- [ ] Move all five fixed Views through real macOS pointer and keyboard paths;
  verify contextual filtering preserves placement, Region resize, Panel
  placement, title drag, and final-reference Session lifecycle.
- [ ] Check WebView console and Tauri terminal for application errors throughout
  the real source, Preview, query, context-switch, and close workflow.

The dated Browser evidence above closes the required-size Browser Mock matrix
only. Only dated evidence for every native item may change ADR-0040's remaining
native pending marker. Frontend tests and Browser Mock evidence cannot
substitute for the native list.

## 2026-08-11 ADR-0041 bounded Page Detail gate

[ADR-0041](decisions/0041-add-bounded-parquet-page-detail-evidence.md) keeps
decoded row Preview separate from a lazy, Page-route-local physical evidence
snapshot. A Column Chunk Preview may show physical Page ownership plus
Column-Chunk- and Page-relative row offsets only when native range evidence
proves them; a Page Preview shows only its Page-relative row offset.

| Gate | Result | Evidence |
| --- | --- | --- |
| Owner decision | Passed — accepted 2026-08-11 | ADR-0041 |
| Working-tree implementation | Present — 2026-08-11 | `get_parquet_page_detail`; route-local stale guards; strict frontend normalization; Page kind/compression/payload-layout/decoded-position presentation; scope-specific Preview columns |
| Frontend tests | Passed — 2026-08-11 | `bun run test:frontend`: 423 passed / 0 failed / 2,344 assertions |
| Rust workspace | Passed — 2026-08-11 | `cargo fmt --all -- --check`; `cargo test --workspace --locked`: 71 passed / 0 failed; workspace all-target Clippy with warnings denied |
| Production build | Passed — 2026-08-11 | `bun run build`; only the existing greater-than-500-KiB chunk warning |
| Focused Browser Mock | Passed (not native) — 2026-08-11 | Column Chunk showed Physical Page, Column Chunk row offset, Page row offset, and the sortable data column with distinct semantic tones; Page showed only Page row offset plus the data column; local Overview/Page Detail navigation exposed Page kind, compression, bounded stored bytes, decoded layout, and decoded physical positions |
| Responsive/theme check | Passed (not native) — 2026-08-11 | Light and dark interaction checks plus `1080 × 700` showed no document-level overflow; the deliverable view was restored to light and the default viewport |
| Native command/WKWebView | Pending owner recheck | Browser Mock payloads and browser rendering do not prove the real local-file command, WKWebView layout, or native lifecycle |

### Automated and evidence contract

- [x] Address Page Detail only by Session, optional walk-minted File Reference,
  and Row Group, Column Chunk, and Page ordinals; accept no path, file offset,
  or byte range from the WebView.
- [x] Keep one replaceable Page Detail snapshot local to the current physical
  Page route, isolate equal ordinals across Paimon data-file subjects, and
  reject stale completions.
- [x] Retain valid header, storage, and bounded layout evidence when decoded
  positions are unsupported or exceed their budget, including large valid
  Dictionary Pages.
- [x] Strictly normalize native Preview semantics, requested scope, Row Group
  and Page ownership, Page-relative offsets, bounded layout coverage, and
  decoded-position totals.
- [x] Keep Page Detail distinct from Preview, Query, Execution Run, Plan,
  Outline, File Tab, and Tool View lifecycles.
- [ ] Repeat Page Detail against a real local fixture in WKWebView, including a
  nested Paimon File Reference, an explicitly unavailable decode, Page switch,
  theme switch, and final Session close while checking the Tauri terminal and
  WebView console.
