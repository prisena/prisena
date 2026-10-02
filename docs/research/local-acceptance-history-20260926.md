# Local acceptance history, archived 2026-09-26

This is the complete Local Acceptance document before its 2026-09-26
reconciliation. Original dated passes, unchecked checklists, limitations and
superseded product descriptions remain below as evidence of those source states.
Only heading depth and relative links were adjusted for this archive.

Use the [current acceptance index and retest rules](../LOCAL_ACCEPTANCE.md) for
today's scope. The later [P09](parquet-plugin-p09-native-acceptance-20260926.md)
and [SDK](parquet-plugin-sdk-acceptance-20260926.md) reports own their exact
Parquet candidates. [ADR-0152](../decisions/0152-own-credentials-in-a-user-controlled-sqlcipher-vault.md)
and the [vault acceptance](../CREDENTIAL_VAULT.md#acceptance-evidence) replace
Keychain/environment/profile storage; historical Keychain entitlement failures
below are not current credential prerequisites. No earlier pending item becomes
a pass merely because this archive was created.

## Local Acceptance

> **Current acceptance scope:** The default product now selects Parquet
> inspection, Query and generation under
> [ADR-0149](../decisions/0149-focus-the-default-product-on-parquet.md). Other
> formats are under development and disabled by default. Their steps and
> dated results below apply only to explicitly selected development builds.
> Historical acceptance does not establish a pass for a newly built artifact.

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
  remains pending for both deltas. ADR-0043's historical sixth Physical entries View,
  activation-gated Page Detail load, shared metadata-rail preference, and
  bounded binary sample viewer are implemented; 435 frontend tests with 2,457
  assertions, 71 locked Rust workspace tests, the production build, rustfmt,
  workspace all-target Clippy with warnings denied, and focused Browser Mock
  checks passed on 2026-08-12. Its complete required-size light/dark
  four-Panel-Alignment matrix and native acceptance remained pending when
  ADR-0044 superseded that Tool placement.
  ADR-0044's five-Tool and typed
  `Page > Introspect > Stored payload` migration is implemented; 438 frontend
  tests across 44 files with 2,472 `expect()` calls, 71 locked Rust workspace
  tests, the production build, rustfmt, and workspace all-target Clippy with warnings denied pass.
  A focused 1280×720 DPR-1 Browser Mock smoke passes; the complete required-size
  light/dark four-Panel-Alignment matrix and native gates remain pending.
  ADR-0045 supersedes that placement: Page Detail now expands inline on the
  ordinary Page Route after explicit Introspect, decoded positions appear in a
  contextual Physical entries Tool after Preview, and Stored payload is the
  Page's direct child. Its 455 frontend tests across 47 files with 2,608
  `expect()` calls, 71 locked Rust workspace tests, production frontend build,
  rustfmt check, and workspace all-target Clippy with warnings denied pass. A
  focused 1280×720 Browser Mock also passes
  the corrected placement, Tool lifecycle, focus, overflow, and clean-console
  checks. The complete required-size light/dark four-Panel-Alignment matrix and
  native WKWebView gates remain pending; ADR-0044's focused smoke is historical
  evidence only.
  ADR-0046 removes the Bottom Panel's fixed state-level height ceiling and
  admits full-Workbench Maximize from every normal Alignment. Its 457 frontend
  tests across 47 files with 2,641 `expect()` calls, production frontend build,
  and focused 1280×720 Browser Mock interaction pass. The complete
  required-size light/dark four-Alignment and native WKWebView/macOS matrices
  remain pending.
  The owner separately accepted the focused Connections Activity and one-path-
  per-native-Window smoke in the current debug bundle on 2026-08-17; that does
  not close the remaining Tool, signed credential, remote-Mount, or release
  matrices. ADR-0082 through ADR-0086's Iceberg, Delta, and Hudi local and
  deterministic contained-S3 vertical slices are implemented in the working
  tree, including strict decoders, Account Grid routes, Outline/Breadcrumb,
  member drill-in, Query, and Open Latest. Their cross-format Browser Mock and
  exact pinned Silo matrix with three new-format lanes pass, and the 2026-08-30
  local debug-bundle native functional matrix passes. Signed Keychain behavior,
  signing/notarization, clean
  delivered-artifact inspection, and shipping-exclusion gates remain open.
- **Last updated:** 2026-08-30
- **Target:** local macOS application with bounded user-authorized local-directory
  discovery, File/Run Tab-managed revision-bound file and Paimon/Iceberg/Delta/
  Hudi Inspection Sessions, Account Grid evidence, physical member inspection,
  one bounded replaceable current-data Preview per File Tab, Session-local Latest Runs,
  and recursive directional main-window Panes

ADR-0094's Modern UI alignment of the Command Center trigger, the Quick
Access widget, the Pane-local structural picker, and the Welcome page passed
its automated gates on 2026-09-05 (`bun run build`, 1331 frontend tests
across 121 files, `git diff --check`) and a Browser Mock smoke at 1440×920 and
1080×700 in light and dark: the trigger centred on the Window and hidden
while the 600px widget sits 6px under the window top; 22px rows with
right-aligned group separators, an accent-filled focused row and highlighted
matches; ↑↓ wrapping, Home/End, Esc restoring the trigger; the 380px Pane
picker; the Getting Started Welcome in its two-column and constrained forms;
no console errors in a fresh tab. Native Window acceptance — the drag region
under the overlaid widget and the inactive-window dimming — remains pending.

ADR-0095's alignment of the Activity rail, the Explorer and the Tab selection
with Code-OSS 1.136.1 passed its automated gates on 2026-09-05 (`bun run
build`, 1334 frontend tests across 121 files, `git diff --check`) and a
Browser Mock smoke at 1440×920 and 1080×700 in light and dark, measured
against computed styles: the rail as a 44px card joined flush to the Primary
Side Bar and closing up with a 4px gap when the side bar is hidden; 36px
items with 24px icons, the selected item a 32px square in the theme's
inactive selection fill; Explorer rows at 22px, inset 4px, the active source
in the same fill; the root as a 28px pane header; regular-weight editor Tabs
and Tool tabs on the same fills. Native Window acceptance remains pending.

ADR-0096 (editor Tab sizing) and ADR-0097 (Explorer welcome pane, 4px card
seam) passed their automated gates on 2026-09-05 (`bun run build`, 1341
frontend tests across 122 files, `git diff --check`) and a Browser Mock
smoke at 1440×920 and 1080×700 in light and dark: Tabs at label width that
shrink evenly to 80px before the strip scrolls, the 24px close overlay, the
3px strip scrollbar, wheel-to-horizontal scrolling and active-Tab reveal; the
28px "No Folder Opened" pane over the welcome column with two full-width
primary buttons; every sash 4px and the projected Editor width equal to the
laid-out one. Native Window acceptance remains pending.

### Goal

Make the Session-based Plan/Map workbench locally deliverable with IDE-like
discovery, without implying that a loose directory is one dataset or that the
implemented contained-S3 paths are release-supported. Persisted workspaces,
Run history, and semantic cross-Session comparison still do not exist. The
folder/file selection and pre-ADR-0018 baseline workflow received manual
acceptance in the Tauri app on 2026-08-04. Later dated sections own the newer
format and layout evidence; Browser Mock interaction remains supporting visual
evidence only.

### 2026-08-30 Iceberg, Delta, and Hudi integration delta

ADR-0082 keeps these formats as three static sibling modules at the existing
Session seam. This working-tree delta implements:

- local Iceberg Open through two native authority choices: authorize one table
  root, then select one explicit metadata JSON; local Delta and Hudi Open
  through native table-directory pickers; and all three through opaque
  recognized Workspace entries;
- one immutable format-native Table Revision Account per Session: Iceberg
  Bound Snapshot, Delta Bound Version, or Hudi Bound Instant, with bounded
  root/page/raw projections and independently remeasured resource accounts;
- exact-revision read-only Query, Open Latest as a new Session, opaque member
  references, physical member drill-in/Preview where admitted, and independent
  member Target Open without a WebView path;
- strict frontend decoders, closed Routes/Inspector Data/Actions, complete
  route-independent Outline, Structural Breadcrumb, and Account Grid pages
  that share coverage/provenance grammar without translating format-native
  Manifest, Action, or File Slice evidence; and
- contained S3 composition only through one committed Mount and native
  `AccessLease`. Core owns credentials, endpoint, bucket/prefix, signer,
  Object Revisions, positive/negative closure, retries, ranges, and cache; each
  leaf receives only caller-owned revision-aware read authority and rejects
  unknown reads and every mutation.

The current evidence boundary is:

| Gate | Status | What it establishes |
| --- | --- | --- |
| Locked Rust/frontend/build/Clippy and deterministic format/core matrices | Passed in the working tree | Local lifecycle/query/account behavior and injected contained-transport semantics |
| Required-size plus focused cross-format Browser Mock matrix | Passed | Iceberg/Delta/Hudi routes at `1440×920`, `1280×720`, and `1080×700`, light/dark, and all four Panel Alignments, including resize/maximize/restore and clean application console |
| Exact pinned Silo matrix with three new-format lanes | Passed — 2026-08-30 | Exact reviewed arm64 child passed SigV4/request-signed discovery; all-format Open/Query/Open Latest; endpoint stop; restart recovery; and empty ownership-labelled cleanup |
| Native macOS/WKWebView format lifecycle | Passed functionally in the debug bundle — 2026-08-30 | Exercised native pickers, real local activation, Account Grid/Outline/Breadcrumb, member drill-in/Preview, Query/Run, Open Latest, focus, and Bottom Panel maximize/restore for Iceberg, Delta, and Hudi |
| Signed credentials and distribution | Pending | The current ad-hoc debug identity cannot close Keychain-static, signing/notarization, delivered-artifact, or shipping-exclusion gates |

The Iceberg pass bound Snapshot 41, returned logical rows `1, 2, 3`, opened a
second exact-revision Session, and previewed the three physical member rows. The
Delta V1 deletion-vector fixture returned logical rows `1..8`, while its member
Preview correctly retained physical rows `0..9`; Open Latest preserved the old
Run. The Hudi v6 COW fixture bound Instant `20240418173551906`, returned four
logical rows, opened Latest independently, and previewed four base-file rows.

This is a functional debug-bundle pass, not a clean native-diagnostics claim.
Each Computer Use full-state capture produced three pairs of
`Invalid view geometry: width/height is negative` AppKit faults; an idle
five-second window produced none, and the same capture reproduced against a
minimal static-HTML Tauri shell. System-visible title bars and macOS 26 compact
control metrics did not remove it, so the probes were reverted and no unproved
workaround entered the product. No format operation failed visibly. An accepted
exception for this capture-associated fault or an upstream Tauri/Wry/macOS fix
remains separate from the format integration, and all signed/distribution gates
remain pending.

Browser Mock and deterministic injected transport are supporting evidence, not
proof of native or real-S3 behavior. Until every pending gate above passes, the
three remote adapters remain implemented development paths and the supported
product claim remains local-only. Prisena is neither production-ready nor an
official Apache project.

### 2026-08-05 File/Run Tab delta

[ADR-0018](../decisions/0018-bind-tabs-to-files-and-runs.md) supersedes the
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

### In scope

- Open several independent local Parquet, ORC, Avro OCF, CSV, Paimon,
  Iceberg, Delta, or Hudi Inspection Sessions,
  including more than one File Tab and Session for the same path.
- Open one user-authorized local-directory Workspace Root at a time through the
  native folder picker. A blank Window binds it; an occupied Window creates a
  new owner Window, and a duplicate path focuses its current owner. Lazily
  discover bounded pages of directories; regular Parquet/ORC/Avro/CSV candidates;
  Paimon, Delta, and Hudi table-directory candidates; and explicit Iceberg
  metadata-JSON candidates.
- Refresh or explicitly close the discovery Root without refreshing, relabeling,
  or closing already-open Tabs or Sessions. Opening a different Root from an
  occupied Window creates a new owner Window rather than replacing the Root.
- Use ordinary Explorer activation to focus an already-open exact Revision or
  open one; use explicit fresh, fresh-to-side, or drag-to-Pane activation to
  create a new independent Session.
- Navigate each File Tab through File and Query without creating route Tabs;
  the File Tab never projects Latest Run navigation or prior Run evidence.
- Inspect each table Session through its format-native revision and bounded
  account pages in the Account Grid: Paimon Current Revision, Iceberg Bound
  Snapshot, Delta Bound Version, or Hudi Bound Instant. Preserve separate
  Manifest, Action, and Timeline/File Slice vocabularies.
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

### Automated gate

Run the repeatable gate from the repository root:

```bash
./verify-local.sh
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

The recorded 2026-08-05 post-Explorer gate passed. It included a successful frontend build,
246 frontend tests with 1,302 assertions, Rust formatting, 62 Rust tests, and
Clippy with warnings denied. The script does not launch a GUI or claim that the
WebView bridge or native folder picker was exercised.

### 2026-08-05 ADR-0018 Browser Mock evidence (not native verification)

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

### 2026-08-04 pre-ADR-0018 Browser Mock evidence (not native verification)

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

### Native GUI smoke gate

This checklist is the pre-ADR-0018 sign-off record and is retained as history,
not rewritten as the UI changes: several items below name a Latest Run root on
every Session and an **Add Workspace Root** control that added Roots without
replacing them, neither of which describes the current Tab or Explorer model
(see the 2026-08-05 delta above and [ARCHITECTURE.md](../ARCHITECTURE.md)). A
fresh native recheck against current behavior is still owed; do not use this
section as today's instructions.

Start the Tauri application:

```bash
./run-dev.sh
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

### Evidence and scope rules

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

### Explicitly outside this delivery

- Detached native editor windows, persisted Workspace layouts, persisted Tabs,
  or reopening Sessions after process exit.
- Persisted Workspace Roots, filesystem watching, directory-backed datasets,
  database/catalog adapters, remote protocols outside the contained
  S3-compatible Connection/Mount boundary, or a release-supported remote
  capability. Implemented remote paths have passed the compatible Silo gate,
  and Iceberg/Delta/Hudi pass the local debug-bundle native functional matrix; all
  remain under signed credential, signing/notarization, and shipping gates.
- Cross-Session or cross-Run semantic Plan comparison and linked navigation.
- Query cancellation, timeout, arbitrary resource budgets, or packaging,
  signing, and notarization.
- Dedicated Column Index, Offset Index-location, and Bloom-filter content views;
  complete Page export; per-value encoded byte spans; dictionary IDs; and an
  asserted physical-position-to-logical-row join beyond the implemented bounded
  Page Detail evidence.

### Sign-off record

| Gate | Result | Evidence |
| --- | --- | --- |
| 2026-08-05 repeatable automated gate | Passed | Repeatable local verification script at that recorded baseline |
| 2026-08-05 frontend build/tests | Passed | Recorded build/test evidence above |
| 2026-08-05 Rust format/tests/Clippy | Passed | Recorded rustfmt, locked tests, and warnings-denied Clippy evidence above |
| Disposable fixture/query smoke | Passed | Generator output and native tests |
| Session-keyed native registry and command contract | Passed | Locked Rust and MockRuntime tests |
| Local Workspace Root registry and activation contract | Passed | Locked Rust and MockRuntime tests plus accepted native folder-picker interaction |
| File/Run Tab Workspace state and interaction tests | Passed | Frontend model and presentation tests |
| Workspace Explorer state and Browser Mock interaction | Passed (representative Browser Mock; historical pointer drag covered by the 2026-08-04 native acceptance) | Recorded frontend and required-size light/dark interaction checks above |
| Session Workspace Browser Mock UI evidence | Passed (not native) | Controlled Vite inspection at both required sizes and themes |
| Session Workspace Tauri compile/start | Passed (startup only) | Native application started with no logged error |
| Session Workspace native GUI smoke | Passed — user-confirmed 2026-08-04 | Completed checklist above |
| ADR-0018 File/Run Tab Browser Mock UI | Passed (not native) | In-Tab file depth, Query, immutable old/new Run Tabs, pointer-created second Pane and contraction, plus `1440 × 920` and `1080 × 700` light/dark checks with a clean console |
| ADR-0018 File/Run Tab native GUI smoke | Pending owner recheck | Browser Mock evidence must not substitute for WKWebView/native verification |

### 2026-08-08 VS Code 2026 target and native acceptance

[ADR-0031](../decisions/0031-adopt-the-vs-code-2026-workbench-direction.md)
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

### 2026-08-08 recursive directional Editor Group delta

[ADR-0033](../decisions/0033-use-recursive-directional-editor-groups.md) removes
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

### 2026-08-08 Tool Dock Layout graduation gate

[ADR-0034](../decisions/0034-adopt-a-presentation-only-tool-dock-layout.md)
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

### 2026-08-08 ADR-0035 Tool projection refinement gate

[ADR-0035](../decisions/0035-refine-tool-regions-and-active-context-projections.md)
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

#### Automated and Browser Mock delta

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

#### Native delta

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

### 2026-08-09 ADR-0036 Results and Modern UI adapter delta

[ADR-0036](../decisions-archive/0036-project-current-data-previews-through-results.md)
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

#### ADR-0036 delta checklist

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

### 2026-08-11 ADR-0040 Preview and Run Result contextual gate

[ADR-0040](../decisions/0040-split-preview-and-run-result-tool-views.md)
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

#### Automated contract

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

#### Browser Mock delta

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

#### Native delta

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

### 2026-08-11 ADR-0041 bounded Page Detail gate

[ADR-0041](../decisions/0041-add-bounded-parquet-page-detail-evidence.md) keeps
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

#### Automated and evidence contract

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

### 2026-08-12 ADR-0043 Physical entries and binary sample gate

[ADR-0043](../decisions-archive/0043-separate-physical-entries-from-preview.md)
supersedes the five-View ceiling and ADR-0042's nested Preview mode. The owner
accepted the design on 2026-08-12. The implementation, automated/build gates,
and focused Browser Mock checks now pass; the complete required-size matrix and
native result remain open.

| Gate | Result | Evidence required |
| --- | --- | --- |
| Owner decision | Passed — accepted 2026-08-12 | ADR-0043 and recorded confirmation |
| Working-tree implementation | Passed — 2026-08-12 | Sixth fixed View; pure admission; explicit activation dispatch; shared rail preference; 64-byte stored-payload sample viewer |
| Frontend tests | Passed — 2026-08-12 | `bun run test:frontend`: 435 passed / 0 failed / 2,457 assertions |
| Locked Rust workspace | Passed — 2026-08-12 | 71 tests; rustfmt; workspace all-target Clippy with warnings denied |
| Production build | Passed — 2026-08-12 | Fresh production frontend build after the delta |
| Focused Browser Mock | Passed (not native) — 2026-08-12 | Page-only first-level admission; no navigation load/focus steal; explicit load; shared default-visible rail across Preview/Physical entries; stored-only Hex + ASCII byte selection; Run-only Run Result; no horizontal overflow at 1440x920 light and 1080x700 dark |
| Required-size light/dark matrix | Pending | `1440 × 920` and `1080 × 700`, light and dark, all four Panel Alignments |
| Native acceptance | Pending | Real WKWebView/macOS Page Detail activation, Tool movement, rail interaction, source/Session lifecycle, and console/terminal check |

#### Automated and evidence contract

- [x] Admit exactly six fixed Tool identities: Workspace Explorer, active-Tab
  Outline, Evidence, Preview, Physical entries, and Run Result. Keep the set
  closed and preserve generic Tool Dock filtering and remembered placement.
- [x] Admit Physical entries only for an active File Tab whose typed Route
  addresses one exact physical Parquet Page, including a nested Paimon data
  file only through its existing walk-minted File Reference.
- [x] Selecting a Page must neither request Page Detail nor focus Physical
  entries. First explicit View activation starts the bounded request and shows
  loading; matching retained evidence may be reused, while stale subject or
  ordinal completion is rejected.
- [x] Keep Preview as the File Tab's one replaceable logical-row slot. Remove
  the nested Data rows/Physical entries mode row; loading or leaving Physical
  entries must not replace, dismiss, or reveal a different Preview.
- [x] Share metadata-rail visibility and width between Preview and Physical
  entries as current-application-session presentation state. Default visible,
  keep a reachable restore action, preserve pointer and keyboard resizing, and
  do not persist the preference or move it into Tool Dock/Workspace/evidence.
- [x] Replace repeated **Shared value stream** cells with one clear stream-level
  provenance explanation and per-position physical-value consumption evidence;
  invent no encoded byte span or file offset.
- [x] Render only the already-retained 64-byte on-disk prefix as read-only Hex
  + ASCII, with Page-payload-relative sample offsets, retained-byte and codec
  labels, and selected-byte hex/decimal/eight-bit binary forms. Dispatch no new
  native operation and claim neither complete Page coverage nor a file offset.
- [x] Keep a complete-Page viewer deferred. Any future operation must be
  separately decided and addressed by Session, optional walk-minted File
  Reference, structural Page ordinals, and an opaque bounded cursor; WebView
  paths, file offsets, byte offsets, and byte ranges remain forbidden.

#### Browser Mock delta

- [x] Open a non-Page File Route and verify exactly Evidence plus Preview are
  admitted. Open a physical Page and verify Physical entries appears as a
  first-level Tool tab without a nested mode row and without taking focus.
- [x] Observe the mock adapter before and after Page selection and verify no
  Page Detail request occurs until Physical entries is activated. Activate it
  once, observe loading then terminal evidence, switch away/back, and verify no
  unrelated subject or ordinal evidence flashes.
- [x] Open logical Preview and Physical entries in turn and verify the same
  metadata-rail visibility and requested width are retained. Hide it, verify
  both content surfaces expand and expose an accessible restore action, then
  reload the application and verify default-visible state returns.
- [x] Open the payload sample viewer and verify Hex + ASCII alignment, selected
  byte forms, codec/representation/retained-length labels, keyboard access,
  focus return, and no complete-Page or file-offset claim.
- [x] Activate a Run Tab and verify Run Result remains the only contextual View;
  switch back to the Page and verify remembered placements without mutating
  Preview, Page Detail, or Run evidence.
- [ ] Repeat at `1440 × 920` and `1080 × 700` in light and dark across Left,
  Center, Right, and Justify Panel Alignment; check no page-level overflow or
  final console warning/error.

#### Native delta

- [ ] Against a real standalone Parquet file, select several Pages and verify
  native Page Detail I/O begins only on explicit Physical entries activation,
  returns the structurally addressed Page, and rejects stale completion after
  rapid navigation.
- [ ] Repeat through one Parquet-backed Paimon data-file subject and verify the
  walk-minted File Reference remains part of matching and no arbitrary path,
  file offset, or byte range crosses the WebView/native seam.
- [ ] Move all six fixed Views through pointer and labelled keyboard/menu paths;
  verify contextual filtering preserves placement, shared metadata-rail
  interaction remains local presentation state, and closing the final Tab
  retains existing Session lifetime behavior.
- [ ] Exercise the read-only 64-byte viewer in WKWebView and check visible
  focus, selection, theme contrast, WebView console, and Tauri terminal. Verify
  it issues no additional native read.

### 2026-08-12 ADR-0044 Page Introspect Editor migration gate

[ADR-0044](../decisions-archive/0044-move-page-introspection-into-the-editor.md)
supersedes ADR-0043's sixth Tool placement while preserving its explicit-load
and bounded-evidence decisions. The owner accepted the design on 2026-08-12.
The implementation, fresh automated/build gates, and focused 1280×720 DPR-1
Browser Mock smoke pass; the complete required-size light/dark four-Panel-Alignment
matrix and native verification remain pending.

| Gate | Result | Evidence required |
| --- | --- | --- |
| Owner decision | Passed — accepted 2026-08-12 | ADR-0044 and recorded confirmation |
| Working-tree implementation | Passed — 2026-08-12 | Five fixed Tools; typed `Page > Introspect > Stored payload` Editor hierarchy; explicit Introspect-side load; stream-level provenance; retained-sample-only Stored payload page |
| Frontend tests | Passed — 2026-08-12 | `bun run test:frontend`: 438 passed / 0 failed / 2,472 `expect()` calls across 44 files |
| Locked Rust workspace | Passed — 2026-08-12 | 71 tests; rustfmt; workspace all-target Clippy with warnings denied |
| Production build | Passed — 2026-08-12 | Fresh production frontend build after the migration |
| Focused Browser Mock | Passed (not native) — 2026-08-12 | 1280×720 DPR 1 with both Sidebars and a 220px Bottom Panel left a 574×435 Editor host; Page showed no Detail/loading before explicit Introspect, Introspect then loaded, Stored payload had no horizontal header overflow and kept labels on a second line, Back restored focus, semantic tones resolved, and the application console reported 0 errors |
| Required-size light/dark matrix | Pending | `1440 × 920` and `1080 × 700`, light and dark, all four Panel Alignments |
| Native acceptance | Pending | Real standalone and nested-Paimon Page Introspect workflow in WKWebView/macOS, including focus and console/terminal checks |

#### Automated and evidence contract

- [x] Restore exactly five fixed Tool identities: Workspace Explorer,
  active-Tab Outline, Evidence, Preview, and Run Result. Remove Physical entries
  from layout defaults, transitions, availability, drag payloads, active and
  collapsed state, menus, labels, and fixed-set exhaustiveness tests.
- [x] Add typed default Overview and Introspect destinations beneath an exact
  physical Page plus a typed Stored payload child beneath Introspect for
  standalone Parquet and a Parquet-backed Paimon data-file subject. Preserve
  Session, Revision, optional walk-minted File Reference, Row Group, Column
  Chunk, and physical Page ordinal; do not invent a native Structure Node or
  route-level Tab. Breadcrumb and Outline must display
  `Page > Introspect > Stored payload`.
- [x] Prove Page selection, Page Overview rendering, logical Preview,
  Breadcrumb/Outline projection, tab restoration, and Stored payload navigation
  dispatch zero Page Detail requests. The explicit Introspect transition must
  dispatch at most one matching request; an explicit Retry may dispatch again
  after terminal failure.
- [x] Keep matching retained Page Detail reusable and reject stale completion
  across Session, Revision, File Reference subject, Row Group, Column Chunk,
  physical Page ordinal, route change, and final Session close.
- [x] Render peer **Preview data** and **Introspect** actions on Page Overview.
  Preview must replace/reveal only the File Tab's logical-row slot; Introspect
  must change only the Editor route and Page Detail lifecycle. Neither action
  may dismiss or substitute the other's evidence.
- [x] Present definition-level, repetition-level, and encoded-value provenance
  once at stream or payload-section level with each reported encoding. Decoded
  rows may show position, levels, physical-value consumption, and decoded value
  only; remove repeated **Shared value stream** cells and invent no per-entry
  encoded byte offset or span.
- [x] Keep the viewer limited to the already-retained 64-byte on-disk prefix.
  Open it as the full typed Stored payload Editor child, label stored payload
  and relative sample offsets, expose Hex/ASCII and selected-byte forms, issue
  no Page Detail or other native request, exclude codec-decoded section
  samples, and return to Introspect with focus restored to the invoking control
  on Back. With no matching retained sample, show explicit unavailable state
  rather than loading implicitly.
- [x] Keep the complete-Page cursor interface deferred and preserve all current
  Page Detail request and response bounds. Add no Tauri command, arbitrary path,
  file offset, byte offset, byte range, persistence, or evidence owner.

#### Browser Mock delta

The focused path recorded above passes. Unchecked items below remain broader
scenario or complete required-size matrix work and are not implied by that
single 1280×720 DPR-1 smoke.

- [ ] Open a physical Page and verify Page Overview is selected by default,
  exactly the **Preview data** and **Introspect** peer actions are available,
  and neither navigation nor rendering starts Page Detail I/O.
- [ ] Invoke Preview data and verify Preview opens in its remembered Tool region
  with logical rows while the Editor stays on Page Overview. Dismiss or replace
  Preview and verify no Introspect/Page Detail state changes.
- [ ] Invoke Introspect and verify the Breadcrumb/route enters the Page child,
  one bounded request advances through loading to terminal evidence in Editor,
  Preview remains unchanged, and no Physical entries Tool tab appears.
- [ ] Exercise idle, unavailable, failed, Retry, rapid Page switching, same
  ordinals under different Sessions, and one nested Paimon File Reference. No
  unrelated Revision or subject evidence may flash.
- [ ] Verify stream-level definition/repetition/value provenance and decoded
  physical positions at wide and narrow sizes without implying per-entry bytes.
- [ ] Enter and leave Stored payload by pointer and keyboard; verify the full
  Editor page plus Breadcrumb/Outline ancestry, Hex + ASCII alignment,
  selected-byte forms, stored/codec/retained labels, focus return, zero new
  I/O, and no codec-decoded, complete-Page, or file-offset claim.
- [ ] Repeat at `1440 × 920` and `1080 × 700` in light and dark across Left,
  Center, Right, and Justify Panel Alignment. Verify only the five fixed Tools
  move, no page-level overflow appears, and the final console is clean.

#### Native delta

- [ ] Against a real standalone Parquet file, enter and leave Introspect across
  several Pages and verify Page Detail I/O starts only from explicit entry or
  Retry, uses the structurally addressed Page, and rejects stale completion.
- [ ] Repeat through a Parquet-backed Paimon data-file subject and verify the
  walk-minted File Reference remains part of identity while no arbitrary path,
  file offset, byte offset, or byte range crosses the WebView/native seam.
- [ ] Move all five fixed Views through pointer and labelled keyboard/menu
  paths; verify Page navigation never creates a sixth Tool or mutates Tool
  placement, Preview ownership, Run evidence, or final-Tab Session lifetime.
- [ ] Exercise Introspect, decoded positions, and the typed Stored payload page
  in WKWebView. Check Breadcrumb/Outline ancestry, visible focus and focus
  return, theme contrast, WebView console, Tauri terminal, and that entering
  Stored payload issues no additional native read.

### 2026-08-12 ADR-0045 inline Page Detail and Physical entries correction gate

[ADR-0045](../decisions/0045-keep-page-detail-inline-and-restore-physical-entries.md)
supersedes ADR-0044's Editor-route placement while retaining explicit-only
loading and bounded evidence. The working-tree automated/build plus focused
1280×720 Browser Mock gates pass; the complete required-size
matrix and native placement acceptance remain open.

| Gate | Result | Evidence required |
| --- | --- | --- |
| Owner correction | Passed — 2026-08-12 | Page Detail remains on Page; Physical entries is a peer Tool beside Preview |
| Working-tree implementation | Passed — 2026-08-12 | Introspect command keeps Page Route; inline structural Detail; contextual Physical entries; direct Stored payload child; shared rail preference |
| Frontend tests | Passed — 2026-08-12 | `bun run test:frontend`: 455 passed / 0 failed / 2,608 `expect()` calls across 47 files |
| Locked Rust workspace | Passed — 2026-08-12 | 71 tests; rustfmt check; workspace all-target Clippy with warnings denied |
| Production build | Passed — 2026-08-12 | Fresh production frontend build after the correction |
| Focused Browser Mock | Passed (not native) — 2026-08-12 | 1280×720 path plus focused control inspection: explicit load and Physical loading state; unchanged Page Breadcrumb; inline Detail; active Physical entries after Evidence/Preview; Editor decoded table 0 / Tool decoded table 1; vertical colored scope hierarchy; provenance in metadata rail; compact physical-value ordinal with hover/accessibility text distinguishing it from Dictionary index and byte offset; shared Preview/Physical rail visibility, requested width, and table metadata-column visibility; hidden-rail restore at Bottom Panel leading `x = 51` before tablist `x = 166`, with no ordinary buttons in the tablist; Sidebar placement restores from its stacked View header; Hide → restore and Show → Metadata columns transfer focus on the next animation frame; headers at or below 320px use an icon-only restore while retaining `aria-label` and `title`; Column Chunk metadata columns toggle from Physical Page + Chunk offset + Page offset + data to data only while rail/separator remain; Physical dismissal preserves Preview and Page Route; direct Stored payload child; preserved Tool selection; Page/focus return; body overflow 0; console errors 0 |
| Required-size light/dark matrix | Pending | `1440 × 920` and `1080 × 700`, light and dark, all four Panel Alignments |
| Native acceptance | Pending | Real standalone and nested-Paimon workflow in WKWebView/macOS, including Tool placement and console/terminal checks |

#### Automated and evidence contract

- [x] Keep Introspect as an explicit command on the ordinary Page Route. Prove
  Page selection, rendering, Preview, Breadcrumb/Outline projection, and Stored
  payload navigation dispatch no Page Detail request; explicit Introspect or
  Retry is the only admission.
- [x] Render matching loading, unavailable, failed, Retry, header, storage,
  retained-sample, and encoded-layout evidence inline beneath the Page summary.
  Keep the decoded physical-position table out of this inline section.
- [x] Restore Physical entries as one of six fixed Tool identities and place it
  immediately after Preview in reset order. Admit and reveal it only for
  matching Page Detail created by explicit Introspect; Page selection alone
  must neither admit nor focus it.
- [x] Keep Preview and Physical entries as first-level peer Tools with separate
  evidence ownership. Physical entries must never replace, dismiss, or mutate
  the File Tab's logical Preview slot.
- [x] Present Physical entries loading explicitly, keep structural scope and
  stream provenance in its metadata rail, and keep physical-value ordinals
  compact while explaining in hover and accessibility text that each is
  Page-local present-value occurrence order, not a Dictionary index or byte
  offset.
- [x] Keep repeated equal decoded values eligible for distinct physical-value
  ordinals. Reserve any future Dictionary index for separate typed native
  evidence; never infer one from `physicalValueOrdinal` or the decoded value.
  Track the parquet-rs interface spike and upstream PR candidate in
  [issue #93](https://github.com/prisena/prisena/issues/93).
- [x] Dismiss Physical entries independently while preserving the active Page
  Route and any logical Preview owned by that File Tab.
- [x] Share default-visible, non-persisted metadata-rail visibility, requested
  width, and table metadata-column visibility across Preview and Physical
  entries without moving those preferences into Tool Dock, Workspace, Tab,
  Session, or evidence. Keep rail restoration in the Tool's current region:
  before Bottom Panel tabs or in its stacked Sidebar header. Hand focus to the
  replacement control after Hide/Show; at or below 320px retain its accessible
  name/title while presenting only the icon. Keep the table-column control
  inside the visible rail.
- [x] Address Stored payload directly as `Page > Stored payload`, reuse only the
  matching retained 64-byte on-disk sample, perform zero new I/O, and return to
  Page with focus restored to its invoking control.
- [x] Keep encoded provenance stream- or payload-section-level and show no
  inferred per-entry encoded byte offset or span.

#### Focused Browser Mock delta

- [x] Open an exact Page and verify Breadcrumb/Outline end at Page, no Page
  Detail request occurs, and Physical entries is not admitted.
- [x] Invoke Preview data and verify only the logical Preview slot changes and
  the Editor remains request-free.
- [x] Invoke Introspect and verify the Breadcrumb remains on Page, one request
  advances through loading, structural Detail expands beneath the Page summary,
  and the Editor contains no decoded positions table.
- [x] Verify Physical entries appears immediately after Preview as a first-level
  Bottom Panel tab and shows only the exact Page's decoded positions. Switch
  Preview ↔ Physical entries and verify independent evidence plus shared rail
  visibility, requested width, and table metadata-column visibility. Hide the
  rail and verify its restore control precedes the Tool tablist rather than
  entering it. Move the Tool to a Sidebar and verify restore remains in the
  stacked View header; verify Hide focuses restore, Show focuses Metadata
  columns, and a header at or below 320px retains an accessible icon-only
  restore. Keep the rail visible, hide table metadata columns, and verify
  only structural/provenance columns leave the table while the rail, separator,
  and data columns remain. Verify the Physical loading presentation,
  readable vertical scope hierarchy, rail-local provenance, compact
  physical-value ordinal cells with full hover detail, and that dismissing Physical
  entries leaves the Page Route and Preview intact.
- [ ] Navigate rapidly among Pages, Sessions, and a nested Paimon File Reference;
  verify stale Detail never flashes and unavailable Physical entries leaves no
  dead or misleading Tool surface.
- [x] Enter Stored payload from inline Page Detail and verify Breadcrumb/Outline
  show `Page > Stored payload`, the retained Hex + ASCII sample causes no new
  request, Back returns to Page and restores focus, and no complete-Page or
  file-offset claim appears.
- [ ] Repeat at `1440 × 920` and `1080 × 700` in light and dark across Left,
  Center, Right, and Justify Panel Alignment. Verify no overflow and a clean
  application console.

#### Native delta

- [ ] Against real standalone Parquet Pages, prove exact-click-only Page Detail
  I/O, unchanged Page Route, inline structural presentation, and matching
  decoded positions in Physical entries.
- [ ] Repeat through a Parquet-backed Paimon data-file subject and prove the
  walk-minted File Reference remains part of request and projection identity.
- [ ] Move all six fixed Views through pointer and labelled keyboard/menu paths;
  verify contextual filtering preserves placement and shared rail behavior.
- [ ] Exercise Stored payload and Back in WKWebView; check focus, theme contrast,
  WebView console, Tauri terminal, and zero additional native read.

### 2026-08-12 ADR-0046 Bottom Panel viewport and maximize gate

[ADR-0046](../decisions/0046-let-the-bottom-panel-use-the-viewport.md) removes the
fixed Bottom Panel state ceiling without admitting off-window rendered
geometry. Normal resize retains a finite viewport-derived edge and a 35px
Editor restore strip. Explicit Maximize temporarily replaces the Workbench
content surface from Left, Center, Right, or Justify while preserving requested
layout state for Restore. This deliberately differs from Code-OSS 1.132's
Center-only top/bottom maximize gate.

| Gate | Result | Evidence required |
| --- | --- | --- |
| Owner decision | Passed — 2026-08-12 | ADR-0046 records the user-prioritized Code-OSS deviation and viewport boundary |
| Working-tree implementation | Passed — 2026-08-12 | No fixed bottom state ceiling; finite normal viewport clamp; 35px Editor restore strip; four-Alignment full-content maximize; peer occlusion with requested state retained |
| Frontend tests | Passed — 2026-08-12 | 457 passed / 0 failed / 2,641 `expect()` calls across 47 files |
| Production build | Passed — 2026-08-12 | Fresh production frontend build after the Bottom Panel change |
| Focused Browser Mock | Passed (not native) — 2026-08-12 | 1280×720 DPR 1: pointer drag 220px → 620px; Editor restore strip 35px; Maximize 661px inside the 663px Workbench content row; Restore 220px; application console errors 0 |
| Required-size light/dark matrix | Pending | `1440 × 920` and `1080 × 700`, light and dark, Left/Center/Right/Justify normal resize → Maximize → Restore |
| Native acceptance | Pending | Real WKWebView/macOS pointer, keyboard, window-resize, fullscreen, occlusion, focus, and Restore matrix |

#### Automated and evidence contract

- [x] Accept any finite bottom-positioned requested height at or above the
  minimum without a fixed state-level maximum. Reject non-finite requests and
  retain the existing finite 200–420px bounds when the Panel is side-positioned.
- [x] Keep normal effective geometry inside the current Workbench viewport.
  With the accepted chrome, sash, and restore-strip metrics, clamp a large
  request to `H - 100px`: 820px at 920px, 620px at 720px, and 600px at 700px.
  Preserve the larger finite requested size for later viewport growth.
- [x] Implement pointer drag, Home/End and arrow-key resize, and ARIA separator
  values against the same finite current-viewport bound. Source and SSR tests
  prove a finite 820px/979px ARIA edge and no fixed 410px adapter ceiling;
  direct DOM keyboard-handler coverage remains part of the matrix below.
- [x] Permit explicit Maximize from Left, Center, Right, and Justify. Ignore the
  normal horizontal footprint only while maximized and project `H - 59px`:
  861px at 920px, 661px at 720px, and 641px at 700px.
- [x] Mark requested-visible Primary and Secondary Sidebars as occluded rather
  than closed or responsively suppressed, project the Editor at zero size, and
  let the Shell adapter hide the Activity rail. Preserve peer-region requested
  visibility and sizes, Tool placement, active Tool, and Alignment.
- [x] Restore normal mode without rewriting the remembered request. Reproject
  it against the viewport present at Restore time; changing dock orientation or
  closing the Panel continues to leave maximized mode explicitly.

#### Focused Browser Mock delta

- [x] At 1280×720 DPR 1 with the default Justify Alignment, drag the Bottom
  Panel sash from 220px through the former 410px ceiling to 620px. Verify the
  Editor retains a 35px restore strip and the page has no overflow.
- [x] Maximize without first changing to Center. Verify the Panel is 661px
  inside the 663px Workbench content row, the sash and peer Workbench surfaces
  are occluded, App Chrome and Status Bar remain, and Restore is reachable.
- [x] Restore and verify the Panel returns to 220px with requested peer-region
  state and normal Justify geometry intact. Verify zero application-console
  errors.
- [ ] Repeat normal pointer plus keyboard End resize, finite ARIA values,
  Maximize, viewport resize/fullscreen, and Restore at `1440 × 920` and
  `1080 × 700`, in light and dark, for Left, Center, Right, and Justify.
  Verify exact viewport-derived sizes, occlusion, focus, no page-level overflow,
  and a clean application console.
- [ ] Exercise the 574×419 pure-layout admission boundary, the typed outcome
  below it, and a maximized-to-smaller-viewport Restore. Verify the boundary
  never erases requested height and restored effective geometry remains inside
  the current viewport.

#### Native delta

- [ ] Repeat pointer and keyboard resize through the former fixed ceiling in a
  real WKWebView, including finite separator announcements and the reachable
  35px Editor restore strip.
- [ ] Maximize and Restore from all four normal Alignments. Verify actual macOS
  window resize and fullscreen transitions, peer occlusion, focus retention,
  requested-state restoration, WebView console, and Tauri terminal.

### 2026-08-17 Connections Activity and one-path native Window smoke

This focused record covers the owner-confirmed interaction in the exact freshly
rebuilt debug macOS bundle at
`target/debug/bundle/macos/Prisena.app`, whose bundle identifier is
`app.prisena.desktop`. It does not promote the remote slice to a supported
product claim.

| Gate | Result | Evidence |
| --- | --- | --- |
| Peer Activity and inline configuration | Passed — owner-confirmed 2026-08-17 | Explorer and Connections are peer Activity tabs; New Connection is inline with no Web dialog; Up/Down uses roving focus |
| Per-Window presentation state | Passed — owner-confirmed 2026-08-17 | An unsaved non-secret Connection draft survives Activity switches in its owner Window and does not appear in the other Window |
| Real native Window lifecycle | Passed — owner-confirmed 2026-08-17 | File > New Window creates a separate blank macOS Window; the Window menu exposes both; closing the blank Window restores the first |
| One path per Window | Passed — owner-confirmed 2026-08-17 | `append_only` and `schema_evo` remain in separate native Windows; neither Explorer contains both paths |
| Existing-owner focus | Passed — owner-confirmed 2026-08-17 | Selecting `schema_evo` again from the `append_only` Window focuses its existing owner without adding a Window, duplicating the path, or replacing `append_only` |
| Signed/static credential path | Not exercised | No Connection was saved and no Keychain/AppKit static-secret handoff ran |
| Remote Mount and remote Session path | Not exercised | This 2026-08-17 smoke used local read-only fixtures; later deterministic and Silo gates are recorded separately, and this row supplies no remote evidence |
| Distribution acceptance | Pending | The debug bundle passes the pre-sign allowlist/dependency/dynamic-library/test-marker audit and then fails the required distribution-signature check |

#### 2026-08-17 remote Query rendering repair

The first real Silo-backed remote Parquet interaction reached Overview but
white-screened immediately on Query. Web Inspector captured CodeMirror's
`Unrecognized extension value` error and identified duplicate
`@codemirror/state` module identities from the linked worktree and main
checkout. The minimal production Browser loop reproduced the same empty
`#root` without S3, proving that transport and remote Session evidence were not
causal. Explicit Vite singleton deduplication repaired both paths.

| Gate | Result | Evidence |
| --- | --- | --- |
| Configuration regression | Passed — 2026-08-17 | Removing `resolve.dedupe` makes the focused SQL-editor test fail; restoring `@codemirror/state` makes it pass |
| Production Browser loop | Passed — 2026-08-17 | File → Query retains a non-empty root and exactly one `SQL query` textbox; the new dynamic chunk reports zero errors |
| Native remote Query route | Passed — 2026-08-17 | Rebuilt debug bundle reopened the exact Silo Mount and remote Parquet Session; Query shows the CodeMirror editor and Run action with Web Inspector reporting zero errors |
| Remote Run | Passed — owner-confirmed 2026-08-17 | The real Silo-backed Query produced one immutable Run with five retained result rows without replacing its File Tab |
| Endpoint-stop behavior | Passed — owner-confirmed 2026-08-17 | Retained structure and the prior Run stayed readable; new Query, Open Latest, and Path Check failed explicitly without a white screen, successful Run, or evidence rewrite |

The first white-screen repair deduplicated only CodeMirror state. Owner review
then found that the editor mounted but had no syntax highlighting or automatic
completion. Separate production probes proved view alone insufficient,
language restored 58 highlighted tokens, and view plus language were both
required for eight automatic `SEL` candidates; autocomplete did not need a
dedupe entry. The final Vite singleton contract is exactly state, view, and
language. Its regression test, complete 512-test/3,003-assertion frontend suite,
production build, and Browser loop pass with zero new chunk errors. The owner
then confirmed visible syntax colors and completion hints in the rebuilt native
bundle. Restart recovery remains covered by the pinned automated Silo lane; the
final visual run found the test registry already clean and did not recreate
durable test settings solely to repeat that case.

#### 2026-08-17 real Keychain failure visibility

An explicit ignored add/read/delete test against the production Data Protection
Keychain adapter fails at `SecItemAdd` with `MissingEntitlement` before any item
or settings commit. The current debug bundle is linker ad-hoc signed, has no
TeamIdentifier or entitlement, and this Mac reports zero valid code-signing
identities. That is the expected release gate, not permission to weaken the
Keychain mode. The mutation error now has a stable safe code, survives registry
refresh, and appears as a focused inline alert explaining that no Connection or
credential was saved. Pure workflow and Tauri mapping regressions pass; actual
save remains pending a valid Apple signing identity and signed-bundle rerun.
