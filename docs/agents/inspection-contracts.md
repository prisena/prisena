# Inspection and Workbench implementation rules

These are the Workbench and UI invariants, plus the evidence rules of the
Parquet adapter, that a change to inspection, Query presentation, Tools, Tabs
or Workbench lifecycle must keep. They were extracted from the root agent guide
during the 2026-09-26 cleanup and trimmed on 2026-09-28, when the
[plugin guide](../PLUGINS.md) became the one owner of the plugin contracts: the
declaration, the Worker adapter, the Inspection Document and its bounds, source
and output authority, Query, Jobs, results, Sessions, recognition and the
native lifecycle. Read the guide for anything a plugin, the Worker runtime or
the Host does. The [architecture overview](../ARCHITECTURE.md) maps the
modules, and [S3 remote reading](../S3_REMOTE_READING.md) owns the remote
source rules. Earlier implementation/acceptance chronology is
[archived separately](../research/agent-guide-history-20260926.md).

## Module map and seams

Use these terms consistently in architecture work: **module**, **interface**,
**implementation**, **seam**, and **adapter**.

| Module | Interface or seam | Responsibility |
| --- | --- | --- |
| Workspace state | Workspace bindings/actions in `src/types.ts` and the reducer under `src/workbench/` | Own the selected Root and its removal state, Tab and Session collections, recursive Split Tree, Pane-local Tab order/activation, and stale-completion guards; Storage Browser owns directory observations |
| Run Tab actions | `src/workbench/runTabActions.ts` (`runTabCloseScope`, `runTabCloseTargets`, `runTabsLeftOpen`), `SessionQueryState.openRunTabs`, `closeRunTabsInTurn` with `runTabCanBulkClose`, and `tab/set-run-pinned` | Hold the one set of batch-close rules both the Run Tab menu and the Runs menu apply: select targets from a menu-opening snapshot, protect queued/running and pinned Run Tabs, name the Runs a batch leaves open, recheck current close eligibility, and keep the pin on the Tab through Pane and Editor Window moves |
| Query commands | `src/workbench/queryCommands.ts` (key table, `queryCommandAvailability`, key and menu decisions), `src/workbench/runEvidenceViews.ts`, one `installQueryCommandInput` per window and `src-tauri/src/query_menu.rs` (#658) | Decide ⌘↩, ⌘., ⌘1–⌘3, ⌘F and `/` and the native Query menu's entries from the window's active Tab, through that Tab's own Session actions and the Workspace's `selectRunView`; yield to IME composition, handled keys and open overlays (⌘. as Escape); keep one owner per key press (the WebView prevents its keys' default, so no accelerator repeats one); keys and the menu meet the Run views only through `runEvidenceViews.ts`, which offers them where `runAddresses.delivered` |
| Tool Dock Layout | `createWorkbenchLayout`, `transitionWorkbenchLayout`, `restoreWorkbenchLayout`, `transitionMaskedWorkbenchLayout`, and `projectWorkbenchLayout(state, viewport, availableViewIds)` under `src/workbenchLayout/`, fed by `projectActiveTabTools` in `src/components/workbench/activeTabTools.ts` | Own eight fixed Tool Views' placement/order, region/View visibility and collapse/active state, Bottom Panel position/alignment, generic contextual filtering/effective-active projection, explicit empty-region projection, requested/effective dimensions, stacked Views' shares and every sash's range, snap line and reset (ADR-0174), responsive suppression, transient maximize/occlusion, reset defaults, which remembered layout it accepts, and the startup Welcome's mask; never own active-Tab policy, Workspace, Editor subroutes, evidence state, or the I/O that remembers a layout (`src/workbenchState.ts`, ADR-0173) |
| Workbench Tab state | Discriminated File/Run/generation/opening Tab bindings and reducer state under `src/workbench/` | Let a File Tab own one mutable File-or-Query Route over its Session's document pages, its bounded inline `rows` windows and one replaceable page-local Preview window; a File Route may name a `view` of its page, `bytes` (ADR-0178), a place one level below the page for history, scroll, busy state and the breadcrumb (`inspectionRouteKey`) that every Tool, the Outline row and the page's reads follow as the page itself (`inspectionRoutePage`, `documentPageIdOfRoute`); let a Run Tab own one accepted Run from acceptance (ADR-0180: queued or running, then frozen at its one end — succeeded, failed, `workerLost` among the failures, or canceled), a succeeded Run's immutable delivered snapshot (`null` before delivery and for any other end) and a mutable Run Route, one address of its page (ADR-0182); let a generation Tab (ADR-0092) own one Session-less copy of a generation snapshot that follows the live job only while it runs |
| Opening Tab state | Correlation-bound `opening` Tab and source Open transitions under `src/workbench/` (ADR-0116) | Own the pending source's Tab placement, progress projection, cancellability and failure surface without a Session; replace that exact moved/reordered slot on successful publication, release the placeholder on every terminal path, and remove canceled Tabs only after native drain. Carry name, path, remoteness and a replayable origin as request-time display hints, never derived from progress. Display requested local metadata bytes separately from received remote bytes; only the latter supports average download speed |
| Inspection Session state | The one typed Document state (`src/workbench/documentState.ts`) under Workbench-owned bindings | Own one Revision, the Inspection Document and the pages, deferred-page descriptors and outline listings projected from it, SQL draft, metrics checkbox, Run Records (ADR-0180), and native lifetime until its final File/Run Tab closes |
| Source adapter | `inspectorApi` in `src/api/index.ts`, the Job client `src/api/formatOperation.ts`, the generated validators behind `src/api/wire.ts`, and the Document, rows and Run decoders | Decode Tauri command replies, Job Channel events and framed responses, or Browser Mock replays of recorded Worker payloads |
| Native Workspace Root registry | `crates/prisena-core/src/workspace_root.rs` | Retain one selected Root per native Window and its native handoff: the original Local RootHandle, volume facts and bound recognizer, or exact mounted S3 AccessLease, plus protocol facts and HDFS activation seed. Storage Browser owns observations, scheduling, cancellation/drain and native row witnesses. Root removal uses its Browser fences; accepted Session and Run source owners remain independent of the Root |
| Workbench host | The `Workbench`, `FormatWorkerRegistry` and `ProcessWorkbenchRuntime` in `crates/prisena-core/src/host.rs` | Own Window-scoped opaque Host Session Handles, safe Worker Presentation Bindings, bounded Session Presentation Records, atomic decoded-result attachment, File/Run reference counts, epoch-loss state, submission retirement and background release; the Host performs no structure or cross-Worker resource admission |
| Native command façade | The generic entries in the `tauri::generate_handler!` list in `src-tauri/src/host.rs` | Derive Window-local ownership from the invoking WebviewWindow, expose the generic Job/Session/generation, Workspace, discovery, Settings/Connection and Window lifecycle commands, and own native pickers/credential presentation; hold no per-format command, format writer, inspection, evidence, execution, or object-body S3 transport implementation |
| Presentation | The one Document renderer (`src/components/document/`), the shared Run page and `src/components/` primitives; a plugin's frontend module adds only its `custom` block renderers | Every document page is an Account Grid of one account per block, drawn as a spec sheet (ADR-0156), with typed identity, coverage and provenance; absent values state their reason and nothing fabricates absent evidence. Each reading is stated once and nothing explains itself; a table draws one reading per cell between column rules, and no row, fact or rail reading grows past one line (ADR-0175). Every layer page opens with its figures, then one picture of its parts (a Structure overview, or a `bars` or `series` block), then its details (ADR-0177). A page's one `bytes` block is a preview on the page and is browsed whole on its Bytes page (`DocumentBytesPage`, ADR-0178), which fills its pane as the Query editor does and whose grid alone scrolls |
| Tool placement | `activeTabTools`, `PreviewToolView`, `PhysicalEntriesToolView` and `SelectedBytesToolView` over the current page's blocks | A block's `tool` decides where it appears instead of its page: `preview` rows are read into the Preview Tool on request, `physical` blocks (Parquet's decoded Page entries) are drawn only by the Physical entries Tool, offered while the current page has any, and a page's `properties` blocks (its own facts about its subject: the file's on the landing page) are drawn only by the Properties Tool, which states the routed page's subject and the file's where a page states none of its own (ADR-0158). The Selected bytes Tool is offered only on a Bytes page whose page holds its `bytes` block, and states the bytes that page selected, read only as the numbers exactly their length holds (`readSelectionAs`, ADR-0178) |
| Byte selection | `documentBytesSelection`/`documentBytesSelectionPort` in `src/workbench/documentBytesSelection.ts` | One presentation-only channel per Tab between a Bytes page and the Selected bytes Tool: the page publishes its view, its selection's first and last bytes and its first 64 bytes (`MAX_SELECTION_BYTES`, `null` where unread; none for a view the producer cannot read) and clears only its own; the Tool's one request selects a span, which the page clamps and carries out as the reader's own selection. It holds no window, performs no read and is never persisted |
| Run page | `RunPage`, `RunEvidence` and `RunResultsView` under `src/components/run/`, over `src/workbench/runPages.ts` (`offeredRunAddresses`, `resolveRunRoute`, `runRouteIsOffered`, `RunPageChoice`) and the `run/view-selected` action behind `selectRunView` | Keep Results (Rows or Batches), Plan (one retained phase) and Profile (Operators or Observations) as Run Route addresses; reveal Results in its Tool while keeping Plan or Profile in the editor; offer only the addresses its own immutable Run has; carry the chosen view to the next Run Tab; state its Run's facts the page does not in Properties (`runProperties.tsx`) |
| Plan presentation | `PlanPane`, `PlanComparePane`, Profile's one data boundary `src/workbench/runProfile.ts` and the metrics index `src/workbench/runMetrics.ts` | Render a Run page's Plan phase, read from its Run Evidence segment, as Map or Raw, a presentation choice, and project the selected operator's quick look into the Plan operator Tool while retaining native Plan semantics; hold only transient selected-node and selected-instance IDs per Tab and artifact, never in the Outline |
| Profile | `RunProfileView` and its Operators and Observations views under `src/components/run/profile/`, over the pure `profileModel.ts`; the Run Tab's `profileDisclosure` and the `run/profile-disclosure` action | Read a Run's metrics as #655 decided: the executed tree with time share and an inspector of engine summaries, strips and heat cells, and one table of every observation with search, facets, toggles and orders; keep each list's one toggle on the Run Tab and everything else on the page; merge nothing |
| Theme and language | `src/theme/` and `src/i18n/` | Own semantic appearance and static UI copy |

Keep interfaces small and put complexity behind them. The accepted remote
slice follows ADR-0053 through ADR-0056: local and S3 are source forms for the
Worker-owned format adapters, concrete Settings/credential-vault ownership
stays in `prisena-core`/`src-tauri`, and no universal storage or persistence
interface is added. The Browser Mock remains a visual-development adapter and
is not proof that the native remote seam or its acceptance gates work.

The ADR-0034/ADR-0035/ADR-0040 Tool Dock Layout now has eight fixed Views,
including Run Results and Plan operator, and is a separate
presentation module, orthogonal to the Workspace Editor Split Tree above. It
may own only fixed Tool View placement, order, visibility, collapse/active
state, requested/effective region sizes, Bottom Panel position/alignment,
explicit empty-region projection, ADR-0046's transient maximize/occlusion
state, and reset defaults. Its Explorer, active-Tab Outline, Properties, Preview,
Physical entries, Selected bytes, Run Results and Plan operator Views project
existing typed state. The pure availability projection admits Properties plus Preview for a
File Tab, conditionally admits Physical entries while the current page carries
`physical` blocks and Selected bytes while the Tab shows a page's Bytes page
whose page holds its bytes. A Run Tab admits Properties, whose subject is the
Run, plus Run Results after delivery and Plan operator while its central
single-phase Plan Map is shown, without mutating remembered Tool placement.
The Properties Tool (ADR-0158, formerly the File
Tool of ADR-0156 and the Evidence Tool before it) states only the routed
page's `properties` blocks under its subject, the landing page's (the file's)
where the routed page states none — the file's path and Revision among its
Source facts, not repeated on the subject line (ADR-0175); it states
nothing while the routed page is still being read, and must not invent logs,
chronology, timestamps, native observations, or query Results; Preview never falls back to
a Run; and a Run Tab's Properties resolves only the active Run Tab's
immutable producer-bound snapshot, stating what is known so far before one
is delivered. A document page's Properties read asks the Dock to show the
Properties Tool through the one intent the editor subtree may send, `view.reveal`
(`WorkbenchToolRevealScope`); it never places the View. Outline disclosure
and Plan presentation IDs own no Route or evidence. Tool drag uses a separate adapter and payload namespace from File/Run
Tab drag and adds no persistence, native command, PTY/Terminal, extension
registry, or detached window.

## Workspace and discovery

- A local or remote Workspace Root is discovery only. It owns no Tab,
  Inspection Session, Revision, Run, route, or evidence, and it is not a
  directory-backed dataset.
- Only `pick_local_workspace_root` may introduce a local Workspace Root path.
  The dedicated generator picker grants separate new-output authority without
  binding a Root. A remote path may enter only through `open_mounted_root` for
  a committed application-wide Mounted Root Specification resolved by native
  authority. The WebView observes or activates through generated Storage
  Browser lease/view/entry selections; never add an arbitrary
  local path, bucket, prefix, or object-key read command as a shortcut.
- WP-L removes the former list/recognize/entry Open APIs and their opaque
  Workspace Entry/cursor cache. Browser Refresh creates bounded new observation
  work and keeps its native identity, coverage and publication fences. Removing
  a Root releases discovery only and never closes a Tab or Session.
- Ordinary Explorer activation is `focusOrOpen` for an exact canonical path and
  file stamp. Explicit fresh, fresh-to-side, and Explorer drag-to-Pane actions
  always read a new Session. Existing Tab drag remains layout-only with no read.
- Explorer presentation follows the Storage Browser projection and its bounded
  resident selections. Display paths and old Entry references cannot reconstruct
  native locators or obtain another page/source. Keep the Browser reducer and
  native witness as the owners of observation identity and entry intentions;
  [Storage Browser guide](../STORAGE_BROWSER.md) owns current reveal/Open limits.
- Preserve native Workspace bounds: exactly zero or one open Root per native
  Window. A duplicate path focuses its owner; a new path selected from an
  occupied Window opens another Window rather than replacing or appending.
  Preserve the separate source scan, resident row/byte, view, delivery and
  resource limits from BrowserPolicy and its source Drivers; the removed
  registry's cache/cursor limits are historical baselines, not extra budgets.
- Native Local selection, recognition and Browser Open share the original
  RootHandle and held candidate witnesses with descriptor-relative no-follow
  admission. Preserve ancestry/identity revalidation and original FD ownership;
  do not infer an atomic directory snapshot or whole-application race freedom.

## Sessions, Tabs and Runs

- `src/api/` is the frontend/native seam. Replies are decoded with their
  generated validators plus only the checks a schema cannot state; Worker Jobs
  go through the one Job client, which resolves on the Host's terminal Channel
  event and never polls.
- The Browser Mock replays recorded Worker responses for the plugins selected
  in that build. Never present it as native parser, filesystem, containment,
  or DataFusion evidence.
- Every native inspection or Query call uses one opaque Window-owned Host
  Session Handle, which resolves the Worker and its epoch-scoped native
  Session. Tauri derives the Workbench from the invoking WebviewWindow; the
  WebView never chooses a Window, Worker or Session by path.
- `pick_local_open_source` or `accept_browser_entry_source` accepts only a
  recognized format selected in the build and returns a delegated source
  reference; `dispatch_format_operation` opens a new Worker Session as a Job.
  Explicit Reopen or Latest Revision uses the retained authorized source and
  creates a fresh Session. `close_format_session` releases one File reference;
  the final File/Run reference triggers background Worker Session release.
  There are no per-format Tauri commands.
- Each accepted Open keeps its Opening Tab; `openRequestId` is correlation
  only, not authorization or Session identity. Cancellation remains
  `canceling` until the Worker drains. Only a complete Worker-local
  publication binds a Session; failed or canceled attempts publish none.
- A Session carries the target kind its producing plugin declares. `DocumentOverview`
  and `FileRoute` carry that kind; the frontend never infers it from which
  fields happen to be present, and no shared Workbench file names a plugin's
  page, scope or evidence type.
- A File Tab references one Session and owns one mutable File-or-Query Route
  (`overview` or `document/<pageId>`) plus one replaceable page-local Preview
  window projected only through the Preview Tool View. Page, link and Query
  navigation mutate that Route in place and never create route-level Tabs.
  Parquet's Page detail completes a physical Page's own page: its detail
  read (ADR-0160) runs when the page is shown, on its own for a local source
  and on the page's Read for a remote one.
- A rows window is File-Tab-, Session-, Revision-, page- and scope-local
  inspection state. It creates no Run ID or Plan, does not enter Query, and
  never touches the Session's Runs. A card reads windows of 50 rows (at most 100 per
  request, the Document bound); a File Tab holds at most eight. Metadata
  paging and rows paging remain independent.
- Every accepted Run gets its own Run Tab (ADR-0180). Only the File Tab's
  Query page (the editor page) starts one, one at a time per Session; it
  freezes the SQL and the Session's metrics checkbox into the Run Input
  (`captureProfile.runtimeMetrics`, `collect` by default for a new file) and
  submits. The Job's `submitted` is acceptance: the Run Tab opens then, in the
  Pane of the File Tab that submitted it, after that file's last Run Tab
  there or immediately after the File Tab when there is none. A file's Run
  Tabs are those whose editor (`editorSessionFor`) is the submitting Session,
  so after Reopen the replaced Session's Runs count and the successor's first
  Run follows them. It is queued or
  running with its Cancel, and takes focus only if the reader has not moved
  since pressing Run. The
  File Tab stays in Query. A submission refused before acceptance is not a
  Run: no Tab, no number, and its reason stays beside Run on the editor page.
  The Run Tab then holds its own outcome for good: a succeeded Run's page
  with its Results, Plan and Profile views as its evidence allows, a failed
  Run's typed failure (`workerLost` when its Worker stopped), or a canceled
  Run's note; later Runs never rewrite older Run Tabs. Its Run Evidence
  (ADR-0181) lives in one place, the Run Tab (`evidence`, a succeeded Run's
  the same object as its Run's), read through `runEvidenceOf`,
  `offeredRunAddresses` and `runProfileReading`. A failed or canceled Run
  that left evidence offers Plan and Profile beside its failure or note, and
  its Results say it has no rows. The Capture Outcome is the Run's, never its
  state: the head shows one word for a partial capture or one not kept,
  Profile's evidence Tab reads `partial · N`, `not kept` or `off`, and only
  Profile says why.
- From the decoded Results — or a failed or canceled Run's terminal event
  that left evidence — a Run is delivering (`run/delivering`): the Session
  still refuses a second Run; Worker loss no longer fails it as `workerLost`,
  its claim settles it with what arrived; a cancel stops the delivery and
  keeps no metrics; closing its Run Tab releases the Job
  (`releaseSessionQuery`, before the Tab's cancel) and publishes nothing: a
  succeeded Run ends Succeeded as a record only (`run/released`). Its
  acknowledgement still decides: any refusal but its Worker's loss fails the
  Run (ADR-0163). A Worker lost before that point fails the Run as
  `workerLost`, whether the Worker directory or a Host refusal
  (`workerEpochFailed`) reports it first. Failure details retain the code
  supplied by the refusal.
- A Run page's views are the Run Route's addresses (ADR-0182): Results (Rows,
  or Batches — its retained Arrow batch summaries under the batch total,
  unavailable with its reason where none were retained), Plan (one retained
  phase, by its engine id; Map or Raw is a presentation choice, not an
  address) and Profile (Operators or Observations). The page offers them as
  evidence controls, each stating the count it reads. Its evidence control and an
  Outline view row choose a view (`selectRunView(tabId, view)`, the entry
  ⌘1–⌘3 are to call, #658) at the address last chosen in it; a toggle or an Outline address row goes to that
  address. Every choice is a Navigation History visit, and the view the
  reader last went to — by a choice or by Back and Forward — carries to the
  next Run Tab from its acceptance (`RunPageChoice`).
  On delivery a Run Tab shows the nearest address its Run has
  (`resolveRunRoute`): its Rows for Batches it retained no summaries of, its
  executed phase for a phase it did not retain. `runRouteIsOffered` refuses
  every other address and every malformed or retired one (the Summary,
  Arrow and plugin pages). A queued or running Run states its state and has
  no view to choose; a failed or canceled Run keeps its note and gets
  evidence Tabs only where it delivered evidence (`runEvidenceOf`, none
  today). Results reveals its Tool through `view.reveal`, including when its
  address was already selected, and its active state follows the Dock's
  effective visibility. The editor keeps the Tab's last Plan or Profile
  reading while the Results address is selected, preferring its retained Plan
  phase, then Profile where no phase is available. This central reading and
  the operator projection are Tab-scoped presentation state, with no new
  result claim, read or reducer authority.
- The Session keeps its Run Records in acceptance order (number, frozen Run
  Input, state, duration, open Tab) and separately keeps the Current Run, its
  most recently accepted Run, whatever its state. Evicting a closed record
  from the Runs menu never changes the Current Run. The editor page's one run
  line states the Current Run, offers Go to Run N while its Tab is open,
  and marks "SQL changed since Run N" when the
  draft differs beyond whitespace; the Runs menu lists every open Run and the
  100 most recently closed, each with Use this SQL. While the Current Run is
  queued or running, Run becomes its Cancel and the Session's live reads wait
  as before.
- A Run Tab's context menu adds Close Other Run Tabs, Close Run Tabs to the
  Right and Close Failed and Canceled Run Tabs for the same Session in that
  Pane; the existing Close Others, Close to the Right and Close All remain
  Pane-wide. Its menu also offers Pin / Unpin, Use this SQL and Copy SQL.
  The editor's Runs menu ends with Close Failed and Canceled Run Tabs and
  Close All Run Tabs for that Session across all Panes and Editor Windows.
  Run batch counts and target ids are captured when the menu opens; zero-count
  items stay disabled. All batch actions skip queued, running and pinned
  Runs and exclude them from the count. Each names the Run Tabs of its scope
  that it leaves open (`runTabsLeftOpen`: queued, running, pinned, or held
  while the Session's last Query settles, never one already closing) in its
  hover text and accessible description, with the same rule in both menus.
  The Runs menu reads its Session's `openRunTabs` from the Query projection,
  so both menus select with `runTabActions.ts`. Closing
  (`closeRunTabsInTurn`) rechecks live eligibility for each target, asks no
  confirmation and cannot be undone; each Tab releases its evidence and
  leaves its Run Record as ordinary Close does.
- Every Run page carries Edit SQL, and Use this SQL while the editor holds
  different SQL. Both reach the editor of the Run's Session — after Reopen,
  the Session that replaced it — reopening a closed File Tab beside the Run
  Tab; Use this SQL replaces the draft as one undoable edit and runs nothing.
  These actions and Go to Run activate the destination's Window; SQL focus
  and Undo belong to the Window that draws the editor.
- Admitting a Run (at acceptance) assigns a Workspace-wide monotonic display
  ordinal, starting at 1; failed and canceled Runs keep theirs, a refused
  submission takes none, and closing Tabs or Sessions and changing the Root
  never reuses it.
  The sequence is process-local presentation, never persisted (ADR-0019) or part
  of Run identity. Tabs, breadcrumbs, Quick Access, page headers and result titles
  pair it with a whitespace-collapsed SQL excerpt of at most 64 Unicode code points,
  including an ellipsis when cut. Editor Windows project the owner's same name.
  Inactive Run Tabs show the compact Run N label; hover retains the full SQL.
  Exact SQL and `runId` stay unchanged; the handle remains in details and hover text.
- Query failures retain their typed code, subject and bounded native diagnostic
  through the reducer. A failed Run's page owns its primary alert, a refused
  submission's is beside Run on the editor page; shell and Properties do not
  repeat either. Planning guidance names only the Session's real tables
  (`data` first, followed by the overview's retained metadata tables). Raw
  diagnostics and truncation/omission markers remain secondary, verbatim
  evidence. [ADR-0295](../decisions/0295-admit-unclassified-local-development-diagnostics.md)
  adds the unknown-table and read-only planning categories under ADR-0164.
  The next submission or dismissal clears a refusal. Earlier Run Tabs stay
  retained.
- The shared Outline is a presentation-only projection of the document's
  outline within its bounds. It is collapsed by default, lists a node's
  children lazily through the node's own retained listing (at most 4,096
  listed nodes and 128 opened deferred-page descriptors per Session, with
  "load more" while a listing continues), and owns no Route, Session, Run,
  evidence, file offset or manifest reference. Outline, Quick Navigation and
  Breadcrumbs read the same pages, descriptors and listings. A row points the
  Tab at the page its node opens while the pointer rests on it, and rings the
  row whose page a custom block's picture points at
  (`src/workbench/documentPointer.ts`): presentation only, never a Route,
  Workspace state or read, and each surface clears only its own pointing.
  The Outline follows the active editor: a new Route opens the rows on the
  way to its current page, a newly active Tab or Pane reopens them even where
  the reader shut them on that Route (`reopenInspectionOutlineRoute`), and
  either scrolls the current row to the middle of the tree unless it is
  wholly in view and makes it the roving owner without moving DOM focus.
  When the current row has not been listed, its delivered page's breadcrumb
  trail identifies the unique deepest known ancestor. Reveal opens that
  path and follows its retained listings one at a time until the row appears,
  within the same Session bounds. It stops on ambiguous ancestry, failed or
  truncated listings, repeated continuations or reader input in the tree;
  it never searches unrelated branches or invents nodes from page ids.
  Breadcrumbs resolve parents from these retained listings even if those
  pages were never opened. They share the bounded path-listing helper to
  resolve missing parents while the Outline is hidden. The complete trail
  must identify one page; an Outline-only descriptor opens through the
  document-link action, never an unregistered Route. Breadcrumb discovery
  does not restart a reader-canceled Outline reveal.
  For a Run Tab the Outline lists its page's addresses instead (ADR-0182
  decision 5): Results (Rows, and Batches where summaries were retained),
  Plan (each retained phase, in the engine's names) and Profile (Operators,
  Observations, where metrics were captured) — only what the Run has, nothing
  under a queued or running Run, and no Operator Instances. It marks the
  current address and opens its view; activating an address shows it, and
  activating a view's row chooses that view as its evidence Tab does.
- The Session owns its Revision, the pages and listings projected from its
  document, SQL draft, metrics checkbox, Run Records (and so its Current Run)
  and, after Reopen, the link to the Session that replaced it, but no durable
  presentation Route. Reopen and Open Latest copy the draft, the metrics
  checkbox and the page position into a new Session whose Runs menu starts
  empty. Equal paths or Revisions do not imply shared frontend or native
  Session state.
- Each Pane owns one ordered group of File and Run Tabs, its active Tab, and
  layout position. Closing a Run Tab releases its evidence and keeps its
  record; a closed Run Tab is not reopened. Closing a queued or running Run's
  Tab cancels the Run after the reader confirms (a late cancel still closes);
  batch closes skip such Tabs and pinned Runs. Only Run Tabs can be pinned:
  the pin is frontend Tab state, stays in place and follows moves, replaces
  the close button with Unpin, and ends with the Tab. Explicit Close still
  closes a pinned Tab. No Run Tab closes automatically or because too many
  are open. The strip stays on one line, scrolls horizontally, converts a
  vertical wheel and brings the active Tab into view. Closing an Editor Window
  by hand sends a queued or running Run's Tab back to the main window without
  asking or canceling. A File Tab closes
  while its Run runs; closing a Session's last Tab releases the native Session
  once its Query has settled. An Explorer open or Query Current File of a
  source whose live Session only Run Tabs still reference reopens that
  Session's File Tab instead of opening a second Session; Query Current File
  replaces the draft with `SELECT * FROM data` as one undoable edit, then runs
  it as Run does. Tab movement performs no native I/O; ordinary side-by-side
  layout creates no Comparison semantics.
- A read the Session's producer cannot serve now is explained on the card or
  Tool that would offer it, never dispatched.
- Do not transfer unbounded result row sets or full Arrow arrays into the
  WebView. Tabular payloads stay within the Job's frozen result bounds; by
  default a Run retains at most 500 result rows and 64 batch summaries, with
  cells cut at 4,096 characters. Limit changes require tests and
  documentation.

## Tools and layout

- No Region has a fixed state-level maximum (ADR-0174): a Side Bar and a
  side-positioned Panel keep Code-OSS's 170px minimum, a bottom Panel 77px, and
  any finite larger request is remembered. Effective sizes stay within the
  current viewport so the Editor keeps 220×70 — a bottom Panel may still leave
  it only the 35px restore strip — and every sash exposes that finite range
  through pointer, keyboard and ARIA, never infinity. Below half its minimum a
  dragged Side Bar or Panel closes; a closed Side Bar or bottom Panel keeps a
  pointer-only sash at its edge, and a double-click returns a Region to its
  default size.
- Views stacked in a Side Bar are separated by sashes that drag through the
  stack the way Code-OSS's SplitView does (`resizeWorkbenchViewStack`); each
  expanded View keeps its 28px header and a 120px body unless the Side Bar is
  too short for every one to, and a double-click shares the nearest two
  evenly. Their heights are remembered per View as shares of the Side Bar
  (`viewSizes`). Editor Splits stop only at their Editor Groups' 220×90
  minimum, counted through nested Splits at their own shares
  (`splitRatioBounds`); a side already below it may still grow.
- A View dragged by its header shows where it lands as Code-OSS's
  `ViewPaneDropOverlay` does (`dockStackDrop`): among a Side Bar's Views, the
  half of the View under the pointer that it would take — all of a View no
  taller than its header, with that edge ruled — or the free space below the
  last View. ADR-0037's 40% commit and sticky middle band choose the slot.
  Over the dragged View itself there is no drop, and a View released into its
  own slot is left as it was, collapsed or not. The Panel keeps its marker
  between Tool Tabs, and a Region with no View to drop beside lights up whole.
  The header's image hangs from the pointer and the grabbing cursor holds over
  the whole window until release.
- The default stacks the Outline under the Explorer in the Primary Side Bar,
  docks Properties and Plan operator in the Secondary Side Bar and keeps
  Preview, Physical entries, Selected bytes and Run Results in the bottom Panel. A
  Workspace window's requested layout is remembered across restarts in the
  Workbench State Document (ADR-0173; schema 5). An earlier layout gains Run
  Results at the end of the Panel and Plan operator at the end of the
  Secondary Side Bar, keeping its other placements, sizes, collapse and
  presentation choices; a new Tool becomes active only if its Region was
  empty. Schema 1–3 layouts first lose the retired `runResult` View as
  ADR-0182 required, and schema 1 or 2 gains Selected bytes after Physical
  entries as ADR-0178 required. A remembered layout the layout module refuses
  is ignored whole. The empty startup Welcome masks every Region without
  rewriting the request, until the first Tab or the reader opens one. An
  Editor Window starts from its owner's current layout, asked through the
  opener when its Workbench mounts, and keeps none of its own.
- Bottom Panel Maximize is explicit and available from Left, Center, Right, and
  Justify. It temporarily ignores the normal Alignment footprint and occludes
  Primary Sidebar, Secondary Sidebar, Activity rail, and Editor while
  preserving peer-region requested visibility and sizes, Tool placement,
  active Tool, and Alignment. Restore reprojects the remembered request against
  the current viewport. This is ADR-0046's deliberate deviation from
  Code-OSS's Center-only top/bottom maximize behavior.
- Tool availability is a pure active-Tab projection over eight fixed identities:
  a File Tab exposes Properties and, when its producer declares data Preview,
  Preview; a page carrying `physical` blocks additionally exposes Physical
  entries; a page's Bytes page whose page holds its bytes additionally exposes
  Selected bytes, which entering that page reveals; and a Run Tab exposes the
  Explorer, the Outline and Properties, whose subject is its Run, plus Run
  Results after delivery and Plan operator while its central single-phase
  Plan Map is shown. Arriving at a Results address reveals Run Results, and selecting an
  operator reveals Plan operator. Navigating to a page whose
  projection has not been read changes no Tool availability. A page's detail
  read (ADR-0160) runs once a File Tab shows its projection, on its own for
  a local source and on the page's Read for a remote one; the projection, and
  the Tools it admits, stay until the page it returns replaces them. Starting a
  Preview read activates Preview in its current region before that window
  advances through loading to a terminal state; the window is the File Tab's
  and never reveals a Run as a fallback. While the Dock's projection
  shows the Preview Tool (its region open, and it the Panel's selected Tool
  or an expanded Side Bar View; mounted and hidden is not shown) and the Tab
  holds no window of the page it shows, the Tool reads that page's rows
  (ADR-0179): on its own for a local source, through the Session I/O's
  `ensurePreview`, and on the Tool's Read for a remote one. It offers no
  Close. A Run Tab's Properties and Run Results resolve only the active Run
  Tab's immutable producer-bound snapshot; Run Results never reads a File
  Preview or another Run. Plan operator reads the selected artifact's retained
  evidence through the Tab-scoped presentation projection and makes no read.
- An explicitly visible Tool region keeps its requested size even when no
  assigned Tool applies to the active Tab (ADR-0035). The pure projection names
  unassigned, inapplicable and reader-collapsed states. The adapter offers
  `region.toggle` to hide an inapplicable region; a genuinely empty region and
  Tool drags retain the drop invitation. A region with no applicable Tool
  states that fact and offers its close action. Hiding the Panel's last
  Tool also leaves maximized mode.
- Physical entries is a contextual Tool View beside Preview, not a Preview
  mode, and never occupies the Preview window. It draws the current page's
  `physical` blocks, which only an explicit read projected; mounting or
  rendering it performs no I/O, and it draws no context rail (ADR-0175).
  Preview's metadata-rail visibility/requested-width and table metadata-column
  preferences are remembered presentation state only; rail restore remains
  reachable in the Tool's current region.

## Plan presentation

- Native Plan Artifact text is authoritative evidence. Plan Projections are
  versioned, derived, replaceable, and generated from typed native objects;
  frontend code must not parse Raw text to invent topology.
- Projection node references are scoped to one Artifact and Projection version.
  They do not assert identity across Plan Phases, Execution Runs, or engines.
- A Run page's Plan view draws one delivered phase, Map or Raw; a phase that
  did not arrive is said once (`3 of 4`). The selected operator's quick look
  appears in the Plan operator Tool, in the right Side Bar by default: its
  kind, label and attributes
  with its output schema, then, on the Executed phase only, its Operator
  Instance's summary-type engine summaries, then the ways to its
  observations in Profile and to its line in Raw. A cut Raw text points to
  Profile, where every metric is. A Plan Phase Pair keeps its quick look on
  each side; it publishes no Plan operator Tool projection. The Outline
  holds no inspector.
  Selections are transient presentation of the Tab, keyed by artifact, and
  never part of a Route. The projection publishes and clears only its own
  Tab's content, holds no second evidence owner and performs no I/O.
- Show in Raw marks the operator's line through a presentation-only text
  locator (`rawLineOfNode`): the k-th line naming the k-th operator with that
  label, where the projection and the text count the same labels, and no
  line where they do not. It never parses Raw text into topology.
- Profile (#655) reads through one data boundary, `src/workbench/runProfile.ts`:
  the Run Evidence segment's metrics — every Operator Instance, every
  observation, the engine summaries — and its Capture Outcome; it fabricates
  no count. A Run with metrics off, or a capture not kept, states why it has
  no Profile, with the remedy where one exists; an incomplete or partial
  capture says why once, on top, and is read as a complete one is. Its two
  views are Operators (the executed tree with time share, the hottest
  operator chosen on open, and an inspector of engine summaries with
  per-partition strips and heat cells) and Observations (one virtualized
  table of every observation). Each has exactly two states — folded, or
  everything after one toggle — and that choice is the Run Tab's
  `profileDisclosure`, set only by `run/profile-disclosure`: it follows the
  Tab across Panes and Editor Windows and ends with it. The search, facets,
  toggles, order and picked reading are the page's presentation, kept while
  the page is shown. Plan and Profile lead to each other with the same
  Operator Instance selected; an instance the Map does not draw still reaches
  Plan, which says so. `src/workbench/runMetrics.ts` indexes one Run's
  metrics by instance and reads one value exactly: decimal text, ratio and
  pruning parts, RFC 3339 timestamps, a Custom metric's native display, and a
  BigInt quantity for counts, gauges and times only. A Time of zero and a
  `null` timestamp read as not recorded and keep their exact value; repeats
  of a name, partition and labels stay separate rows. A label list is its
  labels' names and values, never their `name=value` text: lists that read
  alike are different identities, a facet counts an observation once per
  label, and heat columns read their values from the labels. Heat cells keep
  only their filled cells and draw only those in and around their view, the
  active one always; a label value head is written every few columns from
  the first (at most eight), a longer value cut in its middle, so any
  window's head row reads, and the focus ring goes round the cells' scroller.

## Security surface

- Keep the Tauri command and capability surface minimal. New commands must be
  registered explicitly and receive only the permissions they need.
- Do not add network access, shell/process execution, broad filesystem access,
  telemetry, or persistence without an explicit scope and security review.
- If external content is introduced, define and enforce a CSP before loading
  it. The current `csp: null` is a documented current limitation.

## Parquet evidence rules

The `parquet` adapter (`plugins/formats/parquet/native`: `lib.rs` and
`document.rs` over the `prisena-parquet` leaf) captures one immutable footer/Schema/Row Group/Column
Chunk/physical-Page arena at Open and publishes it as an Inspection Document.
The plugin guide states what every adapter owes; these rules are Parquet's own.

- Every Open freezes the versioned `open-budget-v2` policy owned by
  `prisena-model`; a Settings change affects only later attempts, and a
  published Session never grows, evicts, spills, or refetches structure to
  follow a new value. The current Revision uses namespaced counts and a 16 MiB
  incremental retained pool; whole optional sections commit independently or
  become typed `notRetained`, and optional work cannot consume the required
  final-capture reserve. A published Session holds a complete admitted
  Structure Snapshot (every supported reachable subject `available` or a
  terminal typed availability, never lazy), and final Revision Witness drift
  rejects the Open.
- Row Group, Column Chunk, and Page structure projection performs no stat,
  open, or read after publication. Rows windows, Page detail, Query and a
  separate-target Open remain live source reads: they read the descriptor the
  Open was delivered and reject a changed witness. Retained structure stays
  visible under its old Revision label; do not silently refresh, relabel, or
  claim a byte snapshot. A local Target Revision is the opened descriptor's
  device, inode, size and modification time
  ([ADR-0165](../decisions/0165-deliver-local-sources-to-workers-as-opened-descriptors.md)),
  not a content digest; a file renamed over the path is not read.
- Row Groups, Column Chunks, and physical Page inventories remain paged: their
  document tables carry `offset`, `total` and the adapter's own `more` and
  `previous` operations, and the outline lists them lazily. The backend caps a
  requested metadata page at 500 items; the document requests 100. Open
  captures the complete admitted Page inventory and caps it at the Open
  Budget's aggregate Parquet-subject allowance (500,000 by default); one
  decoded header remains capped at 64 KiB.
- `ordinal` identifies physical order among every Page in one Column Chunk;
  optional `dataPageOrdinal` counts only Data Page V1/V2. Neither is stable
  across Target Revisions. The WebView may submit validated structural ordinals
  but never file offsets or byte ranges.
- A Parquet rows window caps at 100 rows, 64 leaf columns, 4,096 characters per
  cell, and an approximately 2 MiB response-accounting budget; `byteLimited`
  is explicit, and this is not a hard serialized IPC ceiling. Each retained
  row is annotated with what its scope does not fix: Row Group ownership for
  the file and a schema field, physical Page and Page-local row offset for a
  Column Chunk, Page-local row offset for a Page. An absent annotation value
  means no trustworthy Page-to-row mapping exists and must never be filled
  from a Data Page ordinal, value position, or file offset. Annotations are
  metadata columns beside the rows, never data. Retain at most 16 warnings and
  summarize omitted observations; limit a Schema-field `fieldPath` input to
  4,096 characters; if projected column metadata alone exceeds the budget,
  return explicit unavailable evidence instead of an empty-looking row page.
- Page-scoped rows are available only when native evidence supplies a
  trustworthy logical row range. Dictionary and Index Pages are not rows;
  nested/repeated Data Page V1 values without usable Offset Index evidence must
  return unavailable rather than being presented as logical rows.
- Page Detail is a separate, lazy, Page-local evidence snapshot addressed only
  by Session, optional walk-minted File Reference, and Row Group, Column Chunk,
  and physical Page ordinals, read as the Page page's detail read. It returns
  the Page's page whole with bounded header, storage, decompressed-layout, and
  decoded physical-position evidence and the first 16 KiB window of each of
  the Page's byte views (ADR-0178). Retain at most 64 sampled bytes per
  codec-decoded section prefix, 100 decoded positions, and 512 characters per
  decoded value; attempt detailed decoding only when stored and uncompressed
  payloads are each at most 8 MiB and the Page declares at most 100,000
  positions, and never read a payload past that limit whole. Unsupported kinds
  or encodings remain explicit unavailable detail while valid header and
  storage evidence stays visible.
- Encoded provenance is stream- or payload-section-level evidence. A Page's
  completed page may name definition-level, repetition-level, and value-stream
  encodings once, while decoded rows may report position, levels,
  physical-value consumption, dictionary index, and decoded value. Never infer
  or display a per-entry encoded byte offset or span from shared stream
  membership. `physicalValueOrdinal` is the Page-local order among present
  decoded physical-value occurrences, not a Dictionary index, unique-value ID,
  logical row, or byte offset.
- `dictionaryIndex` is separate typed native evidence: the index into its
  Column Chunk's Dictionary Page that a present value consumed, decoded from
  the Page's own `PLAIN_DICTIONARY` or `RLE_DICTIONARY` value stream by the
  admission crate's checked hybrid walker: a bit-width byte, then exactly one
  index per present value, each below the dictionary's entry count, with every
  byte consumed. Never infer it from a decoded value or an ordinal. A Page
  whose value encoding has no dictionary, a `PLAIN` fallback Page included,
  has no index. A dictionary-encoded stream that does not decode states why
  and keeps its decoded values, with no index on any entry. The stream's index
  bit width is a fact of the whole value stream.
- A Page's completed page states its bytes whole as a `bytes` block
  (ADR-0178): **On disk**, from the header's first byte through the stored
  payload's last, in Page offsets and file offsets, and, only where a codec
  was applied, **Decompressed**, the codec-decoded payload in payload offsets
  with no file offset. Never mix the two offset spaces: a compressed payload
  on disk is one opaque range under its codec (a Data Page V2's uncompressed
  level streams excepted), and its sections are tinted only in the
  decompressed view. Each range states what Page Detail decoded it to, as
  facts of the whole range. Fields are stated only for the Page header, at
  the bytes its decoder consumed, recorded from the header bytes the detail
  read already checked and never read again from the source; when the
  recorder cannot follow the decoder, the header runs past the first window
  or it has more than 64 fields, the fields are unstated and the header's
  `Fields` fact says why. A level or a value never gets a byte span. Further windows are read through `parquet.page-bytes` with the
  view's Worker-minted request and a window ordinal of the fixed 16 KiB grid,
  never a file offset or byte range; the Worker refuses a window the view
  does not have before reading (`invalidByteWindow`) and reads only inside the
  Page its retained inventory places. A decoded window decodes the payload
  again within the 8 MiB limit and keeps nothing. A byte not read is drawn as
  dots, the card states how much of the view is loaded, and a payload that
  could not be decoded is the decoded view's stated reason.
- A failed live read closes the Session's later live reads only when it
  established that the source changed or went away (`sourceChanged`,
  `objectUnavailable`); a canceled, timed-out or budget-limited read fails
  alone.
- Column/Offset index and Bloom-filter contracts reserve distinct `Loaded`,
  `NotLoaded`, and `NotPresent` states. Column Index and Bloom Filter currently
  emit only `NotLoaded` or `NotPresent`. Offset Index may be `Loaded` when its
  declared aggregate data fits the Open Budget's 16 MiB per-subject allowance,
  the Session's remaining 64 MiB pool, and the subject's remaining general
  retention, and loading succeeds; its retained locations support Page-row
  mapping but do not imply a dedicated index-content view. Exhausting any of
  those allowances retains a `notRetained` disposition naming the limiting
  axis and never fails an Open or displaces required structure. Retained
  Offset Index bytes are charged to the Session's Retained Account.
- External Parquet Column Chunk files are not followed.
