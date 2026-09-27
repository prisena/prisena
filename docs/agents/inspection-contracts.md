# Inspection and Workbench implementation rules

These are current implementation constraints extracted from the root agent
guide during the 2026-09-26 cleanup. Read them before changing inspection,
Query/Generate, source authority, evidence bounds or Workbench lifecycle.
The [architecture overview](../ARCHITECTURE.md) maps the modules; the
[plugin SDK](../FORMAT_PLUGIN_SDK.md) and native/frontend contracts define the
complete-plugin interfaces. Earlier implementation/acceptance chronology is
[archived separately](../research/agent-guide-history-20260926.md).

## Module map and seams

Use these terms consistently in architecture work: **module**, **interface**,
**implementation**, **seam**, and **adapter**.

| Module | Interface or seam | Responsibility |
| --- | --- | --- |
| Workspace state | Workspace bindings/actions in `src/types.ts` and the reducer under `src/workbench/` | Own the one open Root's generation/lazy entry pages, Tab and Session collections, recursive Split Tree, Pane-local Tab order/activation, and stale-completion guards |
| Tool Dock Layout | `createWorkbenchLayout`, `transitionWorkbenchLayout`, and `projectWorkbenchLayout(state, viewport, availableViewIds)` under `src/workbenchLayout/`, fed by `projectActiveTabTools` in `src/components/workbench/activeTabTools.ts` | Own six fixed Tool Views' placement/order, region/View visibility and collapse/active state, Bottom Panel position/alignment, generic contextual filtering/effective-active projection, explicit empty-region projection, requested/effective dimensions, responsive suppression, transient maximize/occlusion, and reset defaults; never own active-Tab policy, Workspace, Editor subroutes, or evidence state |
| Workbench Tab state | Discriminated File/Run/generation/opening Tab bindings and reducer state under `src/workbench/` | Let a File Tab own one mutable File-or-Query Route, including a physical Page and its direct Stored payload child, plus one replaceable route-local Preview slot; let a Run Tab own one immutable successful Run snapshot and mutable Run Route; let a generation Tab (ADR-0092) own one Session-less copy of a generation snapshot that follows the live job only while it runs |
| Opening Tab state | Correlation-bound `opening` Tab and source Open transitions under `src/workbench/` (ADR-0116) | Own the pending source's Tab placement, progress projection, cancellability and failure surface without a Session; replace that exact moved/reordered slot on successful publication, release the placeholder on every terminal path, and remove canceled Tabs only after native drain. Carry name, path, remoteness and a replayable origin as request-time display hints, never derived from progress. Display requested local metadata bytes separately from received remote bytes; only the latter supports average download speed |
| Inspection Session state | Workbench-owned bindings/private slots and plugin-owned state transitions | Own one Revision, bounded metadata evidence, SQL draft, Latest Run pointer, and native lifetime until its final File/Run Tab closes |
| Source adapter | `inspectorApi` in `src/api/index.ts`, with strict format decoders under `src/api/` | Normalize either Tauri command payloads or browser mock payloads |
| Native Workspace Root registry | `crates/prisena-core/src/workspace_root.rs` | Own one authorized local-directory or prepared S3 Mount Root per native Window, bounded lazy enumeration, opaque references, generation invalidation of subsequent discovery, candidate activation guarded **at acceptance**, and discovery-only removal. ADR-0117 makes the wait between acceptance and capture unbounded, so an accepted request carries its own native source grant and is no longer re-checked against the Root's generation; refreshing or removing a Root affects later discovery, not a request already accepted |
| Workbench host | The `Workbench`, `FormatWorkerRegistry` and `ProcessWorkbenchRuntime` in `crates/prisena-core/src/host.rs`, the single host composition since the Application Worker Cutover | Own Window-scoped opaque Host Session Handles, safe Worker Presentation Bindings, bounded Session Presentation Records, atomic decoded-result attachment, File/Run reference counts, epoch-loss state and background release. Worker adapters own native Session identities, arenas, providers, Retained Accounts and Open Budget enforcement; the host performs no structure or cross-Worker resource admission |
| Native capture lifecycle | `CaptureRuntime` in `crates/prisena-capture` | Freeze Open Budget V2, bound namespaced reservations/source readers/blocking work, expose constant-size progress, make accepted cancellation wait for drain, transact optional sections without displacing required capture, and require independent fallible Current-arena plus whole-Session remeasurement before sealing the common account |
| Native Parquet inspection | The `prisena-parquet` module interface, reached from the producing Worker's Parquet adapter after it resolves a Session and optional File Reference | Capture one immutable footer/Schema/Row Group/Column Chunk/physical-Page arena at Open, project structure without source I/O, qualify Page-row evidence, and keep Preview and bounded Page Detail as explicitly validated live reads |
| Offline generation | `prisena-generator`, composed by the selected plugin Worker adapter and reached through the generic `dispatch_format_generation` Job (ADR-0146) | Own TPC-H rows and the Parquet writer; the Worker owns Window-scoped output authority, bounded Job scheduling, cancellation/drain and exclusive complete-batch publication; published targets enter normal Open through opaque results |
| Native command façade | The generic entries in the `tauri::generate_handler!` list in `src-tauri/src/host.rs` | Derive Window-local ownership from the invoking WebviewWindow, expose the generic Job/Session/generation, Workspace, discovery, Settings/Connection and Window lifecycle commands, and own native pickers/credential presentation; hold no per-format command, format writer, inspection, evidence, execution, or object-body S3 transport implementation |
| Native Query orchestration | `dispatch_format_query` on the host plus the producing Worker's DataFusion seam in `crates/prisena-default-worker/src/query_engine.rs` | The host dispatches a Session-bound Query Job to its Inspection owner; the Worker owns read-only SQL policy, frozen engine settings, source preparation and the bounded Run envelope when public Query is selected |
| Native Execution Run | `execute_datafusion_run` in `crates/prisena-query/src/lib.rs`, reached only from a selected Worker | Own planning, the exact executed physical Plan, complete drain, bounded Plan evidence, results, and Arrow summaries |
| Presentation | Plugin-owned File/Run renderers and shared `src/components/` primitives | Default format evidence uses the Account Grid with typed identity, coverage and provenance; complete plugins own their private bounded pages and must not fabricate absent evidence |
| Physical Introspect presentation | Parquet leaf projections plus `activeTabTools` and `PhysicalEntriesToolView` | Admit matching Detail only from explicit Introspect; keep structural evidence inline; project the discriminated Parquet decoded-position variant in Physical entries; keep Page Stored payload as a direct typed Editor child with no additional I/O |
| Plan presentation | `PlanPane`, `PlanInspectorProjectionContext`, and `SharedTabOutline` | Render supported Map/Profile/Raw views while retaining native Plan semantics; publish only transient selected-node IDs and resolve the single Plan Inspector against immutable Run evidence in Outline |
| Theme and language | `src/theme/` and `src/i18n/` | Own semantic appearance and static UI copy |

Keep interfaces small and put complexity behind them. The accepted remote
slice follows ADR-0053 through ADR-0056: local and S3 are source forms for
the Worker-owned format adapters, concrete Settings/credential-vault ownership stays
in `prisena-core`/`src-tauri`, and no universal storage or persistence
interface is added. The browser mock remains a visual-development adapter and
is not proof that the native remote seam or its acceptance gates work.

The ADR-0034/ADR-0035/ADR-0040 Tool Dock Layout, with ADR-0045's implemented
restoration of Physical entries as a sixth fixed View, is a separate presentation module, orthogonal to
the Workspace Editor Split Tree above. It may own only fixed Tool View
placement, order, visibility, collapse/active state, requested/effective region
sizes, Bottom Panel position/alignment, explicit empty-region projection,
ADR-0046's transient maximize/occlusion state, and reset defaults. Its Explorer,
active-Tab Outline, Evidence, Preview, Physical entries, and Run Result views
project existing typed state. The pure availability projection admits Evidence
plus Preview for a File Tab, conditionally admits matching Physical entries
after Introspect, and admits only Run Result for a Run Tab without
mutating remembered Tool placement. Evidence must not invent logs, chronology, timestamps, native
observations, or query Results; Preview never falls back to Latest Run; and Run
Result resolves only the active Run Tab's immutable snapshot. Outline
disclosure and Plan presentation IDs own no Route or evidence. Tool drag uses a separate
adapter and payload namespace from File/Run Tab drag and adds no persistence,
native command, PTY/Terminal, extension registry, or detached window.

## Architecture invariants

- `src/api/index.ts` is the frontend/native seam. Native command payloads enter the
  frontend as `unknown` and are normalized there.
- Browser execution is explicitly `browserMock` visual/interaction preview
  over illustrative fixtures for the formats selected in that build. Never present it
  as native parser, filesystem, containment, or DataFusion evidence.
- The Tauri Host owns native source acceptance, Windows, Connections,
  the credential vault and bounded presentation state. Each selected Rust Worker owns
  format capture, metadata arenas, DataFusion execution, Arrow arrays and
  native Inspection Sessions.
- A local or remote Workspace Root is discovery only. It owns no Tab, Inspection
  Session, Revision, Run, route, or evidence, and it is not a directory-backed
  dataset.
- Only `pick_local_workspace_root` may introduce a local Workspace Root path.
  The dedicated generator picker grants separate new-output authority without
  binding a Root. A remote path may
  enter only through `open_mounted_root` for a committed application-wide
  Mounted Root Specification resolved by native authority. The WebView may
  enumerate or activate through opaque process-local Root, Entry, and Cursor
  references; never add an arbitrary local path, bucket, prefix, or object-key
  read command as a shortcut.
- Root-level listing without a Cursor is refresh: it starts a new generation and
  invalidates that Root's prior entries and cursors. Removing a Root releases
  discovery only and never closes a Tab or Session.
- The Host's `prisena-core::remote_discovery` makes bounded S3 discovery and
  recognition requests only; it reads no object body. Selected Worker source
  adapters make contained, revision-guarded object-body requests under the
  delegated Session source and fresh Job credential generation. Keep raw
  `AmazonS3`, credentials, endpoints, buckets, object keys, signed requests,
  Version IDs, ETags, ranges and service continuation tokens out of WebView
  IPC and public Query registration; the private Host/Worker credential RPC
  follows ADR-0140.
- Every remote operation freezes schema/policy 2 Remote Read Budget values
  owned by `prisena-model`; request/attempt/time/range/transport/concurrency/
  cache limits in runtime must come from that value. Credentials and process
  cache are not Session retention.
- Every remote object read first binds a non-null Version ID or the explicitly
  weaker ETag-conditioned observation. Version reads carry `versionId`; the
  ETag tier carries `If-Match`; missing guards, ignored ranges/conditions,
  identity drift, redirects, full-object fallback, out-of-prefix keys, and
  writes fail closed under the frozen operation budget.
- Test-only S3 services and their clients, such as the digest-pinned Silo
  image whose integration lane was removed on 2026-09-26, must never become a
  normal/build dependency, Tauri resource, sidecar, application byte marker, or
  release input.
- Ordinary Explorer activation is `focusOrOpen` for an exact canonical path and
  file stamp. Explicit fresh, fresh-to-side, and Explorer drag-to-Pane actions
  always read a new Session. Existing Tab drag remains layout-only with no read.
- Preserve native Workspace bounds: exactly zero or one open Root per native
  Window. A duplicate path focuses its owner; a new path selected from an
  occupied Window opens another Window rather than replacing or appending.
  Page default is 100 and maximum 500; 10,000 raw
  scan entries and 5,000 retained entries per directory; 256 cached
  directories, 20,000 cached entries, and 1,024 active cursors per Root.
- Current Workspace containment and stamp checks are path-based. Do not claim
  descriptor-bound or TOCTOU-safe containment; concurrent path replacement is
  a documented current limitation and release blocker until the native layer
  uses descriptor-relative no-follow traversal/opening.
- Every native inspection or Query call uses one opaque Window-owned Host
  Session Handle, which resolves the Worker and its epoch-scoped native
  Session. Tauri derives the Workbench from the invoking WebviewWindow; the
  WebView never chooses a Window, Worker or Session by path.
- `pick_local_open_source` or `accept_workspace_entry_source` accepts only a
  recognized format selected in the build and returns a delegated source
  reference. `dispatch_format_operation` opens a new Worker Session as a Job;
  explicit Reopen or Latest Revision uses the retained authorized source and
  creates a fresh Session. `close_format_session` releases the File reference
  to the named opaque handle; its final File/Run reference triggers background
  Worker Session release.
- Every Open Job freezes schema 2 / `open-budget-v2`; replacing the Settings
  policy affects only later attempts and published Sessions never
  grow, evict, spill, or refetch structure to follow a new value. Keep adjustable
  Open limits centralized in `prisena-model`, so Settings can apply the policy
  without duplicating constants in format routes or the
  frontend adapter.
- Current Revision uses namespaced counts and a 16 MiB incremental retained
  pool. Whole optional sections commit independently or become typed
  `notRetained`, and optional work cannot consume the required final-capture
  reserve. Run Evidence V1 and Physical Detail V1 have Worker-owned lifecycle
  consumers; retain their format-native availability and budget boundaries.
- The Host accepts an Open source before Worker readiness or queueing and
  retains its grant independently of later Workspace Root changes. The Worker
  schedules Open Jobs under the frozen configurable policy, rather than
  ADR-0117's former process-wide two-Open gate. Each accepted request keeps
  its Opening Tab; `openRequestId` is correlation only, not authorization or
  Session identity. Cancellation remains `canceling` until capture and
  temporary subjects drain. Only a complete Worker-local publication binds
  the Session and its Retained Account; failed or canceled attempts publish
  neither.
- A successful Session contains a complete admitted Open-time Structure
  Snapshot: every supported reachable subject is retained as `available` or a
  terminal typed availability, never lazy/unloaded. Final Revision Witness
  drift at a binding root rejects Open.
- The generic `pick_local_open_source` picker accepts recognized standalone
  files under its authorized table root. Explorer activation can introduce
  only recognized entries under its opaque Root. Opening, Reopen, close and
  optional Query use the generic source, Session and Worker Job commands,
  never per-format Tauri commands.
- The plugin seam sits at the Session, not at a runtime registry or one
  universal per-command structure interface: the Session registry and its
  protocol — open, close, Revision validation, refresh, bounded paging, the
  preview envelope, and containment — is the one shared deep module, while
  format-native evidence (Parquet metadata today) stays format-native behind
  it. Do not introduce a universal structure-node command; a future format's
  plugin keeps its own evidence vocabulary rather than widening this one.
- A Session carries one target kind, currently `parquetFile`, resolved from
  the selected plugin's manifest rather than a hand-written enum
  ([ADR-0155](../decisions/0155-simplify-to-one-format-generic-plugin-path.md)).
  `FileOverview`, `FileRoute`, `InspectorData`, and `InspectorActions` are
  unions discriminated by that kind, not one shape widened with optional
  fields. The frontend switches on the discriminator and must never infer a
  target's kind from which fields happen to be present; `src/api/` normalizers
  reject an unknown target kind exactly as they reject an unknown entry kind.
- A File Reference is an opaque, process-local reference to one physical file
  inside a Session; for a standalone Parquet Session, an absent reference
  means the Session's own file. A future format whose target nests member
  files would mint its own File References from its own retained arena,
  reusing the Parquet Row Group/Column Chunk/Page projections for a Parquet
  member rather than duplicating them, so containment on drill-in stays
  structural rather than a rule to remember.
- A File Tab references one Session and owns one mutable File-or-Query Route
  plus one replaceable route-local Preview slot projected only through the
  Preview Tool View. A physical Page remains one Route through explicit
  Introspect; only its direct Stored payload child adds route depth. Structure,
  Stored-payload, and Query navigation mutate that Route in place and never
  create route-level Tabs.
- A successful query appends one Run Tab with an immutable common envelope
  and producer-private result. The producer declares its offered pages; the
  default plugin offers Summary/Plans/Results/Arrow, while verification plugins
  may offer only Summary/Rows. Named development/mock adapters retain their
  typed `QueryResult`. Later Runs never rewrite older open Run Tabs.
- The shared Outline is a presentation-only complete address projection within
  existing collection bounds. It is collapsed by default, loads descendants
  lazily through existing typed actions, and owns no Route, Session, Run,
  evidence, file offset, manifest reference, or Projection Node Reference.
- Column paths are schema-scoped structural labels accumulated through bounded
  projections of the current Parquet subject's already-retained native arena.
  Outline owns an independent projection lane, so disclosure neither rereads
  the source nor replaces the Editor Route's richer Column Chunk evidence
  window; Outline, Quick Navigation, and Breadcrumbs share one path resolver.
- A bottom-positioned Panel may remember any finite requested height but has no
  fixed state-level maximum. Its normal effective size remains within the
  current viewport, leaves the 35px Editor restore strip and finite separator
  semantics, and never exposes infinity through pointer, keyboard, or ARIA.
  Side-positioned Panel widths retain their finite 200–420px bounds.
- Bottom Panel Maximize is explicit and available from Left, Center, Right, and
  Justify. It temporarily ignores the normal Alignment footprint and occludes
  Primary Sidebar, Secondary Sidebar, Activity rail, and Editor while preserving
  peer-region requested visibility and sizes, Tool placement, active Tool, and
  Alignment.
  Restore reprojects the remembered request against the current viewport. This
  is ADR-0046's deliberate deviation from Code-OSS's Center-only top/bottom
  maximize behavior.
- Tool availability is a pure active-Tab projection over six fixed identities:
  a File Tab exposes Evidence and Preview; matching Parquet Page Detail
  additionally exposes Physical entries after explicit Introspect; and a Run
  Tab exposes only Run Result. Merely selecting a physical Page changes no
  Tool availability. Starting a
  Preview request activates Preview in its current region before that same slot
  advances through loading to a terminal state; dismissal clears only the File
  Tab's slot and never reveals Latest Run as a fallback. Run Result
  resolves only the active Run Tab's immutable producer-bound snapshot. The
  default Parquet Results Route projects Run Result; another complete plugin
  owns its declared private Rows page and matching Result Tool presentation.
- Physical entries is a contextual Tool View beside Preview, not a Preview mode,
  and never occupies the File Tab's replaceable Preview slot. Page selection
  neither loads Detail nor admits Physical entries. Only the explicit
  Introspect command on the ordinary Page Route, or an explicit Retry, starts
  the existing bounded request; mounting or rendering the subject performs no
  I/O. A future format's Physical entries variant stays discriminated from
  Parquet's decoded positions rather than merged into one shape.
- The Page exposes peer Preview data and Introspect actions. Preview data
  replaces/reveals only the logical Preview slot. Introspect keeps the Page
  Route, expands structural Page Detail inline, and reveals matching Physical
  entries. Preview and Physical entries share ephemeral metadata-rail
  visibility/requested-width and table metadata-column preferences; rail
  restore remains reachable in the Tool's current region and this is
  presentation state only.
- The Session owns its Revision, cached metadata evidence, SQL draft, and Latest
  successful Run pointer, but no durable presentation Route. Equal paths or
  Revisions do not imply shared frontend or native Session state.
- Each Pane owns one ordered group of File and Run Tabs, its active Tab, and
  layout position. Closing a Tab releases the native Session only after its
  final File/Run Tab reference closes. Tab movement performs no native I/O;
  ordinary side-by-side layout creates no Comparison semantics.
- Do not transfer unbounded result row sets or full Arrow arrays into the
  WebView. Transfer count-limited summaries or paged windows.
- Row Groups, Column Chunks, and physical Page inventories remain paged. The
  backend caps a requested metadata page at 500 items; the UI currently requests
  100. Open captures the complete admitted Page inventory and caps it at the
  Open Budget's aggregate Parquet-subject allowance (500,000 by
  default); one decoded header remains capped at 64 KiB. Those defaults live in
  the versioned policy, not in route handlers; a committed policy change
  affects later Open Attempts, not an accepted attempt or published Session.
- `ordinal` identifies physical order among every Page in one Column Chunk;
  optional `dataPageOrdinal` counts only Data Page V1/V2. Neither is stable
  across Target Revisions. The WebView may submit validated structural ordinals
  but never file offsets or byte ranges.
- Inline current-data preview is File-Tab-, Session-, Revision-, route-, and scope-local
  inspection state. It creates no Run ID or Plan, does not enter Query, and never
  replaces Latest Run. Metadata paging and preview paging remain independent.
- Inline preview defaults to 50 and caps at 100 rows, at most 64 leaf columns,
  4,096 characters per cell, and an approximately 2 MiB response-accounting
  budget. `byteLimited` is explicit; this is not a hard serialized IPC ceiling.
  Every retained row carries Row Group ownership plus optional physical Page
  ownership and Page-local row offset. A missing Page ordinal or Page-local
  offset means no trustworthy Page-to-row mapping exists and must never be
  filled from a Data Page ordinal, value position, or file offset. A Column
  Chunk Preview may show both its own row offset and that Page-local row offset;
  a Page Preview shows only its Page-local row offset because Page identity is
  already fixed by the scope.
  Retain at most 16 warnings and summarize omitted observations. Limit a
  Schema-field `fieldPath` input to 4,096 characters. If projected column
  metadata alone exceeds the budget, return explicit unavailable evidence
  instead of an empty-looking row page.
- Page-scoped preview is available only when native evidence supplies a
  trustworthy logical row range. Dictionary and Index Pages are not rows;
  nested/repeated Data Page V1 values without usable Offset Index evidence must
  return unavailable rather than being presented as logical rows.
- Page Detail is a separate, lazy, Page-local evidence snapshot
  addressed only by Session, optional walk-minted File Reference, and Row Group,
  Column Chunk, and physical Page ordinals. It returns bounded header, stored-payload,
  decompressed-layout, and decoded physical-position evidence; the WebView may
  never submit a file offset or byte range. Retain at most 64 sampled bytes per
  hex sample, 100 decoded positions, and 512 characters per decoded value;
  attempt detailed decoding only when stored and uncompressed payloads are each
  at most 8 MiB and the Page declares at most 100,000 positions. Unsupported
  kinds or encodings must remain explicit unavailable detail while valid header
  and storage evidence stays visible.
- Encoded provenance is stream- or payload-section-level evidence. Inline Page Detail
  may name definition-level, repetition-level, and value-stream encodings once,
  while decoded rows may report position, levels, physical-value consumption,
  and decoded value. Never infer or display a per-entry encoded byte offset or
  span from shared stream membership. `physicalValueOrdinal` is the Page-local
  order among present decoded physical-value occurrences, not a Dictionary
  index, unique-value ID, logical row, or byte offset; repeated equal decoded
  values may have different ordinals. Any future Dictionary index must be
  separate typed native evidence and never inferred from the ordinal or value.
- The typed `Page > Stored payload` Editor route may transform only
  the already-retained 64-byte prefix into a read-only Hex + ASCII page with
  Page-payload-relative sample offsets and selected-byte
  hex/decimal/binary forms. Breadcrumb and Outline expose this ancestry. The
  route adds no native command, Tab, Tool View, evidence owner, or arbitrary
  byte read; entering it issues no Page Detail or other native I/O, and Back
  returns to the Page with focus restored to its invoking control. It must
  not present a codec-decoded section as the retained on-disk sample or
  claim complete Page coverage. Any later complete-Page interface must use Session, optional
  walk-minted File Reference, structural Page identity, and an opaque bounded
  cursor; the WebView must never submit a file offset or byte range.
- Query output is fully drained so total rows, total output batches, and
  terminal metrics are real.
- Native Plan Artifact text is authoritative evidence. Plan Projections are
  versioned, derived, replaceable, and generated from typed native objects;
  frontend code must not parse Raw text to invent topology.
- Projection node references are scoped to one Artifact and Projection version.
  They do not assert identity across Plan Phases, Execution Runs, or engines.
- The WebView retains at most 500 result rows and 64 batch summaries. A cell is
  truncated to 4,096 characters. Limit changes require tests and documentation.
- When public Query is selected, the Worker admits at most one unfinished
  Query per Session and schedules eligible Jobs under its configurable
  Worker capacity. There is no process-wide one-Query gate.
- A successful query replaces only its owning Session's Latest Run pointer,
  leaves the File Tab in Query, and appends a new Run Tab at the producer's
  admitted initial page. A failed
  query stays in Query and preserves the Session's prior successful Run and all
  older Run Tabs.
- SQL remains read-only. Preserve `SQLOptions` protections against DDL, DML,
  and non-query statements.
- Query registers the Session's exact bound provider read-only as the fixed
  table `data`. A containment rejection, identity conflict, or missing
  provider input disables the run control with an explicit reason. A future
  format whose provider implements `insert_into` (for example a
  primary-key/deletion-vector table format) must still enforce the Worker's
  read-only SQL policy and mutation-denying source authority; treat any future
  relaxation of `SQLOptions` as touching this guarantee.
- Parquet Row Group, Column Chunk, and Page structure projection performs no
  stat, open, or read after publication. Preview, Page Detail, Query, refresh,
  and a separate-target Open remain Live Source Reads and reject a changed path
  stamp. Retained structure stays visible under its old Revision label; do not
  silently refresh, relabel, or claim a byte snapshot.
- A Parquet Target Revision is an identity derived from canonical path, size,
  and modification time. Do not describe it as a content digest. A future
  format's Target Revision keeps its own format-native identity (a commit or
  Snapshot ID, a log version, a completed Instant) rather than being
  translated into Parquet's path/size/mtime shape or called a digest.
- Column/Offset index and Bloom-filter contracts reserve distinct `Loaded`,
  `NotLoaded`, and `NotPresent` states. Column Index and Bloom Filter currently
  emit only `NotLoaded` or `NotPresent`. Offset Index may be `Loaded` when its
  declared aggregate data fits the Open Budget's 16 MiB per-subject allowance,
  the Session's remaining 64 MiB pool, and the subject's remaining general
  retention, and loading succeeds; its retained locations support Page-row
  mapping but do not imply a dedicated index-content view. Offset Index content
  is optional evidence: exhausting any of those allowances retains a
  `notRetained` disposition naming the limiting axis and never fails an Open,
  never displaces required structure, and never crowds required evidence out of
  the subject's retention. Retained Offset Index bytes are charged to that
  Session's Retained Account, so they count toward Worker admission.
- External Parquet Column Chunk files are not followed by this application.
- Query result rows use bounded private JSON over the Host/Worker gRPC Job
  lanes and a bounded WebView projection; do not label the transport Arrow IPC.
  The frozen Job policy bounds rows, cells, batch summaries and aggregate
  result payload, while fixed parser/wire bounds remain independent of Settings.
- The Worker admits published Session count and Retained Account bytes across
  its format adapters under each Open Job's frozen policy. A Session close or
  Worker epoch teardown releases that admission; Window registries remain
  independent and the Host keeps no cross-Worker structure ledger. This
  account excludes allocator overhead and Query memory, and visible Pane count
  does not bound open Tabs or process RSS.
- Keep the Tauri command and capability surface minimal. New commands must be
  registered explicitly and receive only the permissions they need.
- Do not add network access, shell/process execution, broad filesystem access,
  telemetry, or persistence without an explicit scope and security review.
- If external content is introduced, define and enforce a CSP before loading
  it. The current `csp: null` is a documented current limitation.
