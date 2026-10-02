# Historical Product Map snapshot — 2026-09-26

This archive preserves the complete pre-consolidation contents of
[`docs/PRODUCT_MAP.md`](../PRODUCT_MAP.md). It includes superseded architecture,
product proposals and dated acceptance claims; use the current entry page
for present behavior. Original relative links are rebased one directory
up; original headings and prose below are unchanged. Original file SHA-256:
`4cd0d8cee47a22f5d0e8ba7599e7a2f72527896948df3a9d6de63d90c8fb575f` (117898 bytes).

---

# Product Map

> **Credential storage:** ADR-0152 adds one user-controlled SQLCipher vault,
> native secret entry, a master-password default, and explicitly warned public-key
> weak protection. Soft lock preserves in-flight tasks. This does not expand the
> macOS/local-Parquet supported-product boundary; see [Credential Vault](../CREDENTIAL_VAULT.md).


## Current product focus

Prisena is a desktop data engineering application for macOS. **Parquet is the
currently supported format**, with structure inspection, Preview, physical
Introspect, read-only DataFusion SQL, Run/Arrow evidence and Parquet test-data
generation. [ADR-0149](../decisions/0149-focus-the-default-product-on-parquet.md)
sets that default composition and product scope.

| Format | Product status |
| --- | --- |
| Parquet | Enabled in the default application |
| ORC, Avro OCF, CSV | Under development; disabled by default |
| Paimon, Iceberg, Delta Lake, Hudi | Under development; disabled by default |

Prioritize the local Parquet workflow and its native acceptance. The broader
implementation map and dated acceptance records below retain development
context; they do not expand current support. Other formats require an
explicit development build configuration. Remote access and distribution
retain their separate unpassed release gates.

## Accepted next: complete frontend plugin composition

[ADR-0150](../decisions-archive/0150-assemble-complete-format-frontend-modules-at-build-time.md)
records the design for adding a complete format contribution without editing
each shared Workbench surface. The
[composition design](FORMAT_PLUGIN_COMPOSITION.md) owns the declaration,
frontend interface, generated build proof, six migration checkpoints and
behavioral acceptance matrix. Source manifests now generate selection,
frontend registration and generic Welcome/Open contributions. Page/state/I/O
migration now covers standalone Parquet rendering, Session data, Outline and
Breadcrumbs, plus Preview/Quick Look and structure/Page Detail reads. Shared
other formats and the unknown-format gate remain; Parquet action binding, fixed
Tool capability, Quick Access route labels, Query draft, bounded full-Outline
and independently selected Generator options are module-owned. No complete
extension or native acceptance claim follows from this foundation.

The first implementation milestone, complete Parquet plugins, landed under
[map #422](https://github.com/prisena/prisena/issues/422). It includes
plugin-owned File, Session, Tab and Run models, and two independently
implemented non-shipping Parquet plugins. Its local native matrix passed under
[#500](https://github.com/prisena/prisena/issues/500), with
[dated evidence](../research/parquet-plugin-p09-native-acceptance-20260926.md).

Architectural completion additionally requires four further things:

- different format structures;
- private table children;
- all existing development variants;
- an unknown-format insertion/removal test.

Parquet remains the default supported product format.

## Format Worker redirect

The Application Worker Cutover
([#322](https://github.com/prisena/prisena/issues/322),
[PR #344](https://github.com/prisena/prisena/pull/344), 2026-09-20) made this
redirect the application composition: one featureless `prisena-core`/Tauri host
with `crates/prisena-core/src/host.rs` as its single Workbench composition, one
`prisena-default-worker` package and one frontend that
routes every native read by capability class from the live Format Capability
Directory. The [default build configuration](../../build-configs/default.json)
selects Parquet Inspection, public Query and the Parquet writer;
[ADR-0148](../decisions-archive/0148-select-first-party-format-capabilities-at-build-time.md)
and [PR #355](https://github.com/prisena/prisena/pull/355) allow validated
subsets while keeping internal read dependencies private.
[PR #356](https://github.com/prisena/prisena/pull/356) removes unselected
frontend import roots from reduced bundles. The static `compatibility-all`
kernel, the `selected-worker`
feature, every `embeddedMigration` provider, every per-format Tauri command
and the `bun run tauri` scripts are gone; `bun run prisena:dev` and
`bun run prisena:build` are the only ways to run or bundle the application.
Rollback is an exact source revert plus a rebuilt prior artifact/receipt,
never an in-process fallback. Product routing evidence remains with #323.

| Merged change | Verified scope |
| --- | --- |
| [#344](https://github.com/prisena/prisena/pull/344), cutover `cfc058d` | 760 Rust tests passed with 4 ignored; 1,849 frontend tests; both-target Host graph gate; dev-profile prepared `d4ab74e6…`, release-profile prepared `b7be43c7…` and application `9dc91173…` receipts; required-size light/dark/four-Alignment Browser Mock matrix; pinned Silo CI. The [rollback record](../research/application-worker-cutover-rollback-20260920.md) found 1,389/1,390 artifacts byte-identical, with `Assets.car` nondeterministic under unchanged input |
| [#355](https://github.com/prisena/prisena/pull/355), build selection | Default and Paimon inspection-only `.app` builds, selected Worker/Host checks, frontend suite and Silo black-box gate passed; the receipts bind each selected configuration |
| [#356](https://github.com/prisena/prisena/pull/356), reduced frontend | Rendered-module audit excludes unselected Delta/Hudi/Iceberg roots from Paimon-only Inspection and Generate bundles while retaining private child projections |

Browser Mock verifies presentation and Silo verifies the tested remote Worker
path. Real native WKWebView acceptance, an x86_64 application receipt, signed
credential UX, notarized artifacts and distribution acceptance remain
unverified.

The [request-and-display host decision map](https://github.com/prisena/prisena/issues/288)
replaces the earlier staged Format Plugin direction. Its first accepted
availability decision,
[ADR-0139](../decisions/0139-track-format-worker-availability-independently.md),
keeps the ordinary host usable through Worker failures, starts lazy Workers on
first use, retains verified Explorer recognition while they are offline, and
allows failure-only manual restart with a fresh epoch of the same artifact.
Old Sessions never recover automatically. The cut-over host implements these
decisions; native/frontend acceptance evidence remains with #323.

[ADR-0140](../decisions/0140-delegate-session-source-authority-to-format-workers.md)
also accepts explicit local/table source scope, fresh credentials per remote
reading job through the Session's original Connection binding, immediate host
closure and confirmed revocation. Missing revoke confirmation fails the whole
affected Worker epoch. Existing format-native scope, closure and Revision
checks move into the Worker; the host retains Connections, Keychain and
engine-free discovery. Source delegation is implemented since the cutover;
release acceptance is not claimed.

All Worker destination decisions are accepted and the replacement composition
is implemented. Its contract and runtime use exact Protobuf messages, bounded
dual gRPC lanes and common asynchronous Jobs; the cutover completed the
product routing, and ADR-0148 later added build selection.

[ADR-0141](../decisions/0141-own-inspection-sessions-in-format-workers.md) accepts
Worker-owned Sessions, bounded host presentation and separate Tab attachment.
Worker loss disables File inspection while preserving delivered Run evidence;
explicit Reopen replaces the failed File Tab in place. The default Worker
enforces local Open limits, and the host displays scope-labelled resource
reports without a cross-Worker ledger. Implemented since the cutover;
native/frontend acceptance evidence remains with #323.

[ADR-0142](../decisions/0142-run-worker-operations-as-asynchronous-jobs.md) accepts
asynchronous Worker Jobs over private tonic/prost gRPC. Sessions can submit
independently within Worker capacity; each Session has at most one unfinished
Query. Query fully executes while retaining a bounded window, explicit cancel
waits for drain, and receipt/expiry governs undelivered results and orphan Opens.
All agreed concurrency, queue, timeout and result-retention values are editable
in Opening & Resources. Schema v3 persists the exact 20-value catalog, migrates
v1→v2→v3, broadcasts across Windows, freezes `nextJob`/`nextCall`, and applies
`nextAdmission` only after Worker acknowledgement. Existing Jobs keep their
accepted policy; lowering shared capacity affects later admission without
canceling or resizing them. The exact transport, configurable Job foundation
and non-shipping lifecycle adapter pass focused native/frontend tests; the
cutover integrated the production adapters and Sessions on that foundation.

[ADR-0143](../decisions/0143-route-query-by-target-kind-and-capability.md) accepts
Query capability declarations separate from Inspection ownership. Current
Session Query stays with its Inspection owner; there is no automatic engine
switch or engine picker in this scope. Runs record their engine, version
availability and applied settings even when Plan evidence is unavailable.
Registered engine profiles own syntax assistance and evidence presentation,
while the executing Worker enforces read-only SQL and source/Revision rules.
Compute Connections and named-source bindings are reserved; real external
engines, their selection UI and credential provisioning remain a later effort.
#310 implements the common target/owner route, typed settings handoff, bounded
Run envelope, result/evidence coverage and the non-shipping DataFusion
lifecycle proof; the production format adapters, live frontend profiles and
the Application Worker Cutover landed with #322.

[ADR-0144](../decisions-archive/0144-build-one-default-format-worker-with-the-application.md)
accepted one fixed application build with a format/engine-free host and one
complete default Worker. ADR-0148 partially supersedes its full-composition
rule with a strict build configuration. Existing
build planning keeps exact source/receipt/staging and per-worktree cache
separation; the former selection grammar, two cohorts, embedded providers,
per-format cutovers and their old speed gates retired. The default Worker
can select eight Inspection adapters and six Rust Generate Functions under
ADR-0147/ADR-0148; ADR-0149 enables only Parquet by default. The foundations landed first, #321
implemented the fixed Application Build Plan with target-specific `.app`
assembly, and #322 performed the one direct application cutover that removed
the static graph.

[ADR-0145](../decisions/0145-derive-frontend-capability-availability-from-live-worker-state.md)
accepts live per-Worker availability in the single frontend. Routes and actions
remain visible while their Worker checks, starts, fails or stops; unavailable
actions lead to one Status Bar explanation/retry panel. The ordinary Workbench,
Connections, Settings and verified offline recognition survive package/root or
Worker failure. Every main/Editor realm follows a revisioned native directory.
Epoch loss keeps File Tabs with labelled last-delivered evidence and explicit
Reopen, and keeps delivered Run Tabs immutable; it never restores old Sessions
or invents current resource use. The cut-over frontend routes every native
read through this directory; native, Browser Mock and visual acceptance
evidence remains with #323.

[ADR-0146](../decisions/0146-own-generation-publication-and-helpers-in-the-worker.md)
accepts Generate as a Worker Job with one local create-only output grant. The
Default Format Worker owns the selected subset of six retained Rust writers,
staging, validation, no-replace publication and cleanup. The host keeps the
picker, current Window output binding, Finder Reveal and ordinary fresh Open.
Cancellation reaches terminal state only after staging drain; published
output is never deleted by Tab/Window close, result expiry or Worker retry.
Worker loss reports whether output is not published, published or unknown and
never auto-retries/adopts it. #311 implements the common native grant,
Worker-local staging/publication claim, bounded result/current binding and a
non-shipping eight-format fake-writer/helper proof. The cutover delegates
generation to the same Worker Job API; the native cancellation/presentation matrix remains
acceptance evidence for #323.

[ADR-0147](../decisions/0147-retire-non-rust-orc-and-hudi-generation.md)
removes ORC and Hudi Generate Functions and their C++/JVM helper toolchains.
Their inspection paths remain selectable, as does public Query for selected
formats. The six Rust writers can each be selected independently by
[ADR-0148](../decisions-archive/0148-select-first-party-format-capabilities-at-build-time.md)
and [PR #355](https://github.com/prisena/prisena/pull/355), the next step of
the [configurable Rust plugin decision map](https://github.com/prisena/prisena/issues/346).

## Archived Format Plugin plan and implemented foundations

> [!WARNING]
> The selection/cohort/cutover direction in this section is superseded by
> ADR-0139 through ADR-0146, and the Application Worker Cutover (#322,
> 2026-09-20) removed the static application, both cohorts and the embedded
> providers from the source tree. Preserve its completed foundation evidence,
> but follow the target native/startup/frontend interfaces for new work.

The [Format Plugin decision map](https://github.com/prisena/prisena/issues/242)
started from independently built format code and frontend assets loaded at
startup, with first-build and branch-switch cost as the primary motivation. The
owner's architecture review retained independently selectable native code but
superseded the frontend-asset premise with one frontend build.
[ADR-0133](../decisions-archive/0133-run-each-format-behind-a-supervised-worker-interface.md)
accepts supervised worker groups and exact shared contract identity; one group
may package one or more complete top-level formats.
[ADR-0134](../decisions-archive/0134-select-format-native-functions-with-complete-open-capture.md)
accepts fine-grained native functions with complete Open capture and independent
Generator, recorded in the [archived capability contract](FORMAT_PLUGIN_CAPABILITIES.md).
[ADR-0135](../decisions-archive/0135-register-format-native-presentation-in-one-frontend.md)
keeps one frontend build and supplies the first executable registration seam:
Parquet and Paimon project format-native routes and contextual actions from one
immutable admitted-function snapshot, and Paimon privately owns its child-file
presentation. The representative navigation, Tool and I/O boundaries consume
that same snapshot. The
[startup-schema evaluation](../research/format-plugin-contract-schema.md) selects
one Rust schema as the source for canonical JSON Schema, its SHA-256 and matching
TypeScript. [ADR-0136](../decisions-archive/0136-admit-fixed-format-inventory-before-rendering.md)
and its implementation added the executable #249 slice:
fixed inventory and artifact admission, grouped-worker supervision, host-owned
recognition, a process-lifetime Ready/Blocked terminal, pre-render frontend
decoding, blocked native commands and generated Parquet/Paimon
`embeddedMigration` resources. The embedded providers preserved the
then-current behavior and provided no build-time reduction; the cutover removed
them. Its per-format migration/performance work never became the accepted
target.

[ADR-0137](../decisions-archive/0137-build-selected-format-worker-cohorts.md) and the
[archived selective build contract](FORMAT_PLUGIN_BUILDS.md) defined the build boundary:
explicit coarse Format Build Selection, one frontend plus selected Worker
Groups, worktree-local cache/receipt isolation, selected-only helpers and
artifacts, and paired numeric cold/edit gates. #270 now implements the strict
commands and plan closure, closed source manifests, cache roles,
worktree-bound receipts, complete preparation reports, streamed helper/resource
staging, atomic activation, and one real admitted/reaped test worker. No
production format migrated through that path. #271 now adds the exact
operation contract, dual-lane host/worker connection, bounded first-party
worker runtime,
purpose-scoped source/output/helper ports, accounting, cancel/drain and
candidate lifecycle behind a private test adapter. #272 adds the mutually
exclusive format-neutral Workbench/Tauri composition, generic bounded private
dispatch and host-owned publication lifecycle, plus an executable dependency
gate and host-only selected application build. #273 attaches verified operation
catalogs and sockets, then proves multi-Window publication, cancellation,
arbitration, worker loss, output and teardown with the non-shipping lifecycle
worker. The production adapters arrived with the Default Format Worker, and
ADR-0144 retired the numeric gates.

#303 and #304 supersede that operation path: PFO1, host ports/accounting,
candidate commitment, pushed-result calls and permanent terminal handles are
removed. The current foundation uses two exact gRPC lanes and bounded
Worker-owned Jobs with stable submission reconciliation, polling, cancellation,
result receipt/expiry, orphan Open Session cleanup, retained projections and
owner release.

#305 added the single `prisena-default-worker` library/executable and its private
adapter seam. At that pre-ADR-0148 foundation, DataFusion was unconditional
inside the Worker and `all-formats` was the fixed production union. The eight
format features retained their table-child closures. Catalog validation
rejects duplicate Inspection ownership, broken prerequisites,
private-profile mismatches and an incomplete production closure before Hello.
The eight production adapters were added
afterwards, and the cutover made that package the application's only
provider.

[ADR-0138](../decisions-archive/0138-migrate-formats-through-selected-worker-cohorts.md)
and the [archived migration handoff](FORMAT_PLUGIN_MIGRATION.md) historically fixed the production
sequence and rollback boundary. That sequence would have kept the static
all-format application as a Compatibility Cohort while a separately built
Selected Worker Cohort gained Parquet, CSV, Avro, ORC, Paimon, Iceberg, Delta
and Hudi in that order; ADR-0144 replaced it with the single cutover that
#322 performed.

## Source loading in its own Tab

ADR-0116's loading page is now composed with ADR-0117's process-wide two-reader
queue. Every accepted source request immediately gets a Tab; two can load at
once, and additional requests wait with a static icon and queue position.
Source counters and cancellation are independent per Tab. Completion replaces
that Tab in place; failure offers Retry in the same position. Existing files
remain navigable and closeable. Waiting time and actual capture time are separate,
and only native dispatch determines the frozen deadline.

The local debug WKWebView check on 2026-09-08 used three real 400,000-page Parquet
files to observe two active readers, a third queued request, automatic completion
and independent queued cancellation. Picker dismissal and closing a Window during
capture also passed. Required-size light/dark Browser Mock checks remain visual
evidence only. Wider remote/distribution acceptance remains governed by the
existing format, credential and artifact gates.

## Offline test-data Generator Activity

ADR-0091 adds the working-tree Generator Activity in Primary Sidebar: TPC-H,
SF 0.001/0.01/0.1/1 (default 0.01), up to six selectable Rust output
formats, current/selected local directory, and new-child output publication.
The default build includes all six; an Inspection-only build omits Generator
Activity, and a reduced Generate build lists only selected writers.
ADR-0089's 2026-09-04 refinement
keeps table multi-selection and selects one output format per generation.
Its configuration appears immediately below the format selector, and switching
formats preserves each format's draft settings. The format-specific controls
cover Row Groups/Pages, blocks, codecs, supported index/statistics
settings and file sizing. ADR-0092 (proposed 2026-09-04, implemented in the
working tree) presents the sidebar as a four-step flow and shows each
accepted generation as its own Session-less Workbench Tab: an Account Grid
page with a step rail, progress, the frozen configuration and the published
outputs. A complete batch of selected tables can be opened one target at a
time from that Tab using the existing File Tab and Session model. Selected Rust
writer implementations are bundled for first use offline. Remote output,
updates to opened
tables, benchmark execution and durable job history remain deferred; a
generation Tab's snapshot is Tab state that dies with the Tab.

[Offline test-data generator](../DATA_GENERATOR.md) owns its current verification
status and limits; the historical inspection acceptance records below remain
scoped to their dated work. ADR-0088 records the required Hudi provider URI fix.

- **Status:** Current and accepted for the implemented File/Run Tab Session
  Workspace in development build `0.1.0`; ADR-0045's frontend/Rust, production-build,
  and focused 1280×720 Browser Mock gates pass, while the full required-size matrix
  and native acceptance remain pending. The
  2026-08-04 native GUI sign-off predates the current Tab lifecycle and must not be
  treated as native acceptance of that newer UI slice. The Apache Paimon Table
  Format Target (ADR-0021 through ADR-0028) is likewise implemented behind the
  same automated gates; it has not yet had its own native GUI acceptance pass,
  so treat it under the same boundary rather than as separately verified.
  ADR-0031 locks the Workbench presentation. Issue #77's role surfaces,
  neutral framing, Codicons adapter, typography floor, #78's bounded Command
  Center, and #79's shared navigation/editor-frame slice are implemented; #80
  passed native acceptance on 2026-08-08. ADR-0033 subsequently removes the
  fixed two-Pane limit and implements recursive directional Editor Groups.
  ADR-0034's later Docking Workbench Variant A is implemented behind passing
  pure/frontend/browser gates; its separate native WKWebView recheck remains
  pending. ADR-0035's refinement of region controls, the fixed
  Tool set, full bounded/lazy Outline, Results and Plan Inspector placement,
  and Code-OSS 1.132 Breadcrumb presentation is implemented; its fresh
  automated/build and Browser Mock gates passed on 2026-08-08, while native
  acceptance remains pending. ADR-0040 accepts five fixed Tool Views with a
  pure contextual projection: File Tabs expose Evidence plus one replaceable
  Preview, while Run Tabs expose only their immutable Run Result. Its 404
  frontend tests, production build, and focused plus required-size light/dark
  Browser Mock gates passed 2026-08-11; native acceptance remains pending.
  ADR-0041's bounded Page Detail and scope-specific Preview columns pass 423
  frontend tests, 71 locked Rust workspace tests, the production build, and a
  focused light/dark Browser Mock gate; native acceptance remains pending.
  ADR-0043 historically accepted a sixth physical-Page-only Physical entries Tool View,
  activation-gated Page Detail loading, and shared ephemeral metadata-rail
  presentation. Its 435 frontend tests with 2,457 assertions, 71 locked Rust
  workspace tests, production build, rustfmt, workspace all-target Clippy with
  warnings denied, and focused Browser Mock checks passed 2026-08-12. The
  complete required-size light/dark four-Panel-Alignment matrix and native
  acceptance remained pending before ADR-0044 superseded that Tool placement.
  ADR-0044 then historically restored five fixed Tool Views by moving bounded physical Page
  introspection into a typed Editor child. Its 438 frontend tests across 44
  files with 2,472 `expect()` calls, 71 locked Rust workspace tests, production
  build, rustfmt, and workspace all-target Clippy with warnings denied pass. A focused 1280×720
  DPR-1 Browser Mock Page/Introspect/Stored-payload smoke also passes with zero
  application-console errors; the complete required-size light/dark
  four-Panel-Alignment matrix and native acceptance remain pending.
  ADR-0045 supersedes that placement: Introspect keeps the Page Route and
  expands structural Page Detail inline; matching decoded positions appear in
  a contextual Physical entries Tool beside Preview; Stored payload is the
  Page's direct child. Its 455 frontend tests across 47 files with 2,608
  `expect()` calls, 71 locked Rust workspace tests, production frontend build,
  rustfmt check, and workspace all-target Clippy with warnings denied pass. A
  focused 1280×720 Browser Mock passes the
  corrected route, placement, selection, focus, overflow, and clean-console
  checks. The full required-size light/dark four-Panel-Alignment matrix and
  native acceptance remain pending; ADR-0044's focused Browser result is
  historical evidence only.
  ADR-0046 removes the fixed Bottom Panel state ceiling, keeps normal effective
  height inside the current viewport with a 35px Editor restore strip, and lets
  every normal Alignment enter a temporary full-Workbench maximize mode. Its
  457 frontend tests across 47 files with 2,641 `expect()` calls, production
  frontend build, and focused 1280×720 Browser Mock interaction pass; the full
  required-size matrix and native acceptance remain pending.
  ADR-0050 through ADR-0052's product-critical complete Open-time Structure
  Snapshot, immutable format-native arenas, Open Attempt lifecycle, and
  versioned Session/process admission are implemented. Their gate passes the
  complete frontend and locked Rust workspace suites, the production build,
  rustfmt, and workspace all-target Clippy with
  warnings denied. Their ADR status sections retain the larger representation,
  cancellation, parallelism, settings, and diagnostic acceptance work. The
  broader shared File/Run/Paimon source-mutation and Open-lifecycle native
  acceptance remains pending; this does not override the separate
  Iceberg/Delta/Hudi debug-bundle functional pass below.
- **Implemented next, not release-accepted:** ADR-0053 through ADR-0056 and
  [`S3_REMOTE_READING.md`](../S3_REMOTE_READING.md) specify named Connections,
  native Keychain capabilities, one path per native Window, guarded direct
  read-only S3 adapters, complete file/Paimon/Iceberg/Delta/Hudi Session
  composition, and the
  Silo/native/shipping gates. The Tauri-composed settings/authority foundation
  now covers owner-only descriptor-relative fixed-child access, lifetime
  locking, explicit startup classification, and strict typed V1 Connection,
  Mount, and tombstone parsing/retention with field, identity, reference, and
  collection-limit validation. One cleanup-reconciliation mutation now
  exercises optimistic concurrency and atomic current-mirror commit. Explicit
  recovery keeps the backup's revision and quarantines an unreadable primary.
  Typed Connection/Mount/cleanup mutations use that same boundary. An owner-
  Window AppKit prototype, exact device-local Keychain operations, and safe
  Connection commands are composed. The trusted native Window directory
  now isolates Root/Session/Open state, enforces zero/one path per Window, and
  shares only query Run admission. Connections, bounded Bucket Discovery,
  manual Mount, and one remote Root per native Window are composed. The native
  guarded S3 path passes the current Rust workspace gate for complete remote
  file Sessions, revision-keyed caching,
  guarded live reads, private DataFusion Query, safe summaries, typed errors,
  and fresh-lease Open Latest. Remote Paimon now passes its append-only
  table-rooted closure, retained structure, nested Preview, Query,
  replacement-failure and Workspace recognition gates. Iceberg, Delta, and
  Hudi now pass their deterministic contained-transport/core gates and the
  exact pinned per-format Silo matrix. Broader provider/adversarial coverage,
  the remaining properly signed/entitled credential gates, and
  signed/notarized artifact acceptance keep the supported product claim
  local-only.
- **Paimon Deep Inspection:** Phase 0 and Phase 1 are implemented in the
  working tree. Versioned lifecycle contracts, exact namespaced/remote-closure
  accounting, exhaustive capability reporting, and one immutable Current
  Revision Account now reach the strict frontend decoder and File routes.
  Complete required-size Browser Mock and real native WKWebView acceptance
  remain pending. History/Revision Change, an available same-pass Query Scan
  Account, and Physical Artifact Detail remain deferred; remote remains
  implemented but not release accepted.
- **Static sibling table formats:** ADR-0082 through ADR-0086 add local and
  contained-S3 Iceberg, Delta Lake, and Hudi Inspection Targets behind the
  existing closed Session seam. Each has format-native revision/account pages,
  opaque member drill-in, exact-revision Query/Open Latest, a strict frontend
  decoder, Outline/Breadcrumb routes, and Account Grid presentation. The
  cross-format Browser Mock matrix and exact pinned Iceberg/Delta/Hudi Silo lane
  pass, but neither is native UI proof. A separate 2026-08-30 local
  debug-bundle native functional matrix exercised pickers, revision pages,
  navigation, member Preview,
  Query/Run, Open Latest, focus, and Panel maximize/restore. Signed credential
  handling, signing/notarization, clean delivered-artifact, and shipping-
  exclusion acceptance remain open. The product claim therefore remains a
  local-only development build rather than a release-supported remote capability.
- **Last updated:** 2026-08-30
- **Scope:** macOS, bounded local-directory discovery, local Parquet/ORC/Avro/
  CSV files, and local Paimon, Iceberg, Delta, or Hudi table targets opened through their native
  authority entry point or an opaque recognized Explorer entry, in-memory
  revision-bound Inspection Sessions, format-native Table Revision Accounts,
  physical member inspection with bounded Preview/Introspect, and a recursive
  directional main-window Split Tree, plus implemented but not release-
  accepted contained S3-compatible file and table-format vertical slices

This document is the canonical product and information-architecture map. It
distinguishes implemented behavior from candidate and explicitly deferred work.
Sequence below expresses dependency order, not a delivery commitment.

## Locked Workbench slice — implemented and natively accepted

[ADR-0031](../decisions/0031-adopt-the-vs-code-2026-workbench-direction.md)
records the owner-approved role, navigation, density, and editor contracts.
Issues #77–#79 implement its role surfaces, bounded title Command Center,
shared structural navigation, and named route-frame flattening. ADR-0034 later
supersedes the fixed-left placement of its Tool projections; ADR-0035 refines
the Outline projection and Breadcrumb presentation without changing the typed
Route or ownership:

```text
Workspace
├── fixed Tool projections
│   ├── Workspace Explorer (Root discovery only)
│   └── one Tab Outline (active Pane + active Tab projection)
└── recursive directional Split Tree
    └── Pane / Editor surface
        ├── File and Run Tabs
        ├── Structural Breadcrumb + on-demand Structural Quick Navigation
        └── continuous evidence editor with bounded semantic islands
```

The implementation sequence is deliberately presentation-only:

| Ticket | Locked outcome |
| --- | --- |
| #77 | Editor/Tool/Action role surfaces, neutral resting Pane, 13/12/11px density, and the accepted icon/accent budget |
| #78 | Context-labelled bounded Command Center over open Tabs, valid active-Tab Routes, and a fixed real-command union; no fake history or arbitrary search |
| #79 | One required shared active-Tab Tab Outline below Explorer, Pane-local Breadcrumb/quick navigation, and continuous editor frames with semantic evidence islands |
| #80 | Completed 2026-08-08: native macOS acceptance at 1440×920 and 1080×700 across light/dark/system, one/two Panes, keyboard/focus, reducer/API/native workflows, and clean application-console gates |

The shared Tab Outline is not part of discovery and not a lifecycle surface;
multiple Panes never create multiple shared Outlines. ADR-0034 allows it and
Explorer to move or hide independently while preserving both identities.
Every Pane retains independent local route navigation even when Tool regions
are hidden. No item in this slice changes File/Run Tab, Session, Revision, Run,
evidence, scroll, reducer, API, or native ownership.

[ADR-0033](../decisions/0033-use-recursive-directional-editor-groups.md) extends
only the presentation arrangement: a Tab may move into an existing Pane or
create a Pane in any cardinal direction, and every nested Split has its own
resizable separator. It adds no detached macOS window, Tab copy, persistence,
native I/O, or Comparison relationship.

## Tool Dock slice — ADR-0045/ADR-0046 focused browser passed; full matrix/native pending

[ADR-0034](../decisions/0034-adopt-a-presentation-only-tool-dock-layout.md)
records the owner-selected **Docking Workbench Variant A**, which is separate
from ADR-0031's earlier Variant A. [ADR-0035](../decisions/0035-refine-tool-regions-and-active-context-projections.md)
partially supersedes it, and [ADR-0040](../decisions/0040-split-preview-and-run-result-tool-views.md)
supersedes the combined Results projection. [ADR-0043](../decisions-archive/0043-separate-physical-entries-from-preview.md)
historically introduced a sixth fixed Physical entries View and superseded
ADR-0042's nested Preview mode. [ADR-0044](../decisions-archive/0044-move-page-introspection-into-the-editor.md)
historically replaced that placement with an Editor route.
[ADR-0045](../decisions/0045-keep-page-detail-inline-and-restore-physical-entries.md)
restores the separate Tool while keeping Introspect explicit. The current reset layout stores Explorer
in Primary Sidebar, the one active-Tab Outline in Secondary Sidebar, and
Evidence, Preview, Physical entries, and Run Result in Bottom Panel order. File
context admits Evidence plus Preview with Evidence active; matching Page Detail
adds Physical entries after Preview, and Run context admits only Run Result.
Merely selecting an exact physical Page changes no Tool availability.
Sidebars stack their fixed Tool Views; Bottom Panel presents only context-valid
Views as tabs. Views and regions may move, reorder,
reveal, toggle, collapse, resize, and reset. The bottom-positioned Panel may be
aligned Left, Center, Right, or Justify; Reset keeps Justify so the Panel spans
both Sidebars and the Editor, while Customize Layout exposes the other three
presentation-only footprints. A region toggle controls only the
named Part; an explicitly visible empty region remains a legitimate drop
target. Activity Bar retains only Explorer.

[ADR-0046](../decisions/0046-let-the-bottom-panel-use-the-viewport.md) refines the
current Panel presentation without adding a new Tool or layout owner. A
bottom-positioned Panel may remember any finite requested height; normal
rendering clamps that request to the current viewport and leaves a 35px Editor
restore strip. Explicit Maximize is available from Left, Center, Right, and
Justify and temporarily ignores the normal footprint. It occludes Activity,
Primary Sidebar, Secondary Sidebar, and Editor across the Workbench content
surface while preserving peer-region requested visibility and sizes, Tool
placement, active Tool, and Alignment for Restore. The rendered Panel never leaves the
window. This all-Alignment maximize is an intentional Prisena deviation from
Code-OSS 1.132's Center-only top/bottom rule.

This is current presentation capability. The Tool Dock Layout remains
orthogonal to the recursive File/Run Editor Split Tree and adds no source read,
Session/Route/Run/evidence ownership, persistence, native command,
PTY/Terminal, extension host, or detached window. Its Modern UI geometry
includes one deliberate Prisena deviation: a neutral 1px border around the
central Editor Part so it remains legible against the shared backdrop.

ADR-0034's pure transition tests, complete frontend suite/build, and required
1440×920 / 1080×700 light/dark Browser Mock geometry/interaction matrix passed
on 2026-08-08. ADR-0035 received its own fresh automated/build and required-size
Browser Mock pass on the same date. Native acceptance remains pending until the
separate WKWebView/macOS checklist is completed.

ADR-0040's active-Tab availability, single-slot replacement, no-fallback rule,
and immutable Run binding passed the fresh 404-test frontend gate and production
build on 2026-08-11 (with only the existing chunk-size warning). A focused
Browser Mock smoke also passed the File/Run context, Preview replacement,
state-restoration, no-duplicate, and clean-console paths. Required-size
light/dark Browser Mock reacceptance also passed with four Panel Alignment
footprints and the adjustable Preview frame. Native gates remain; the dated
ADR-0035/0036 results are historical baseline evidence only.

ADR-0043's historical six-View implementation and its automated/build plus
focused Browser Mock gates passed on 2026-08-12. ADR-0044 supersedes its Tool
placement and shared Preview/Physical-entries rail preference; those results
remain historical evidence rather than the current runtime contract.

[ADR-0044](../decisions-archive/0044-move-page-introspection-into-the-editor.md) was
implemented historically. It removed Physical entries from Tool Dock, restored
ADR-0040's five fixed identities, and gave an exact physical Page default
Overview plus a typed Introspect Editor child. Overview exposes peer Preview
data and Introspect actions but performs no Page Detail I/O; the explicit
Introspect transition or Retry is the load boundary. Introspect owns a nested
Stored payload Editor child that reuses the retained 64-byte sample, appears in
Breadcrumb and Outline, and performs no additional native I/O. Encoded
provenance remained stream- or payload-section-level. The migration passed 438
frontend tests across 44 files with 2,472 `expect()` calls, 71 locked Rust
workspace tests, the production build, rustfmt, and workspace all-target Clippy with warnings
denied. A focused 1280×720 DPR-1 Browser Mock smoke passed the
Page/Introspect/Stored-payload route and focus lifecycle with zero application
console errors. The complete required-size light/dark four-Panel-Alignment matrix
and native acceptance remain pending.

[ADR-0045](../decisions/0045-keep-page-detail-inline-and-restore-physical-entries.md)
implements the corrected current placement. Introspect is an explicit command
on the ordinary Page Route, and only that command or Retry starts Page Detail.
Structural detail expands inline beneath the Page summary without the decoded
table. Matching decoded positions appear in Physical entries immediately after
Preview, with both File-data Tools sharing ephemeral rail visibility/width and
table metadata-column preferences. Rail restoration stays in the Tool's current
region—before Bottom Panel tabs or in a stacked Sidebar header—and hands focus
to the replacement control; narrow headers keep an accessible icon-only form.
Table metadata columns are toggled inside the retained rail.
Stored payload is the direct `Page > Stored payload` child and performs no new
I/O. The fresh gate passes 455 frontend tests across 47 files with 2,608
`expect()` calls, 71 locked Rust workspace tests, the production
build, rustfmt check, and workspace all-target Clippy with warnings denied. A
focused 1280×720 Browser Mock also
passes: the Breadcrumb stays on Page; Detail is inline; Physical entries is the
active peer Tool after Preview and owns the sole decoded table; its loading
state, vertical scope hierarchy, rail-local provenance, and compact
physical-value ordinals are shown as Page-local present-value occurrences—not
Dictionary indices, unique IDs, or byte offsets—and Preview remains
independently selectable and shares rail visibility, requested width, and table
metadata-column visibility with Physical entries;
dismissing Physical entries preserves the Page Route and logical Preview;
Stored payload is the Page's direct child and keeps
Tool selection; Back restores Page and **Inspect bytes** focus; body overflow
and console errors are zero. The full required-size light/dark
four-Panel-Alignment matrix and native acceptance remain pending.

ADR-0046's final frontend gate passes 457 tests across 47 files with 2,641
`expect()` calls and the production frontend build. A focused 1280×720 DPR-1
Browser Mock interaction drags the Bottom Panel from 220px to 620px while
leaving the 35px Editor restore strip, maximizes it to 661px inside the 663px
Workbench content row, restores 220px, and reports zero application-console
errors. The complete 1440×920 / 1080×700 light/dark four-Alignment matrix and
native WKWebView/macOS acceptance remain pending.

## Product promise

Help a data engineer understand Parquet data and investigate query behavior
without switching between command-line tools:

1. What structure and metadata does this Parquet file declare
   at its bound revision?
2. What did DataFusion plan and execute for this SQL?
3. What bounded Arrow output evidence did the completed query produce?

The current product optimizes for local inspection, evidence fidelity, dense
tables, and fast navigation. It does not try to be a SQL IDE, data catalog,
general-purpose database client, or observability platform.

## Accepted Connection and remote-reading slice — implemented, release acceptance pending

[The implementation specification](../S3_REMOTE_READING.md) assembles the
resolved [#127 map](https://github.com/prisena/prisena/issues/127) and
coordinates it with ADR-0050 through ADR-0052 rather than replacing their
Open-time Structure Snapshot and Live Source Read contract.

The accepted product direction is:

- application-wide named Connections and Mounted Root Specifications, with up
  to 256 current Connections in one native settings document;
- static secrets only through an owner-Window AppKit secure Sheet and macOS
  Keychain; explicit environment-only, named static profile, and anonymous
  Sources have no fallback;
- Connections as an Activity Bar peer with inline management; Explorer shows
  zero or one local or remote path for each native Window, and several paths
  use several Windows;
- optional bounded Bucket Discovery plus manual bucket/prefix Mount in every
  discovery state;
- direct native library-backed S3 ranges guarded by an exact Object Revision,
  with finite retry/cache/request/byte/deadline policy and no full-object
  staging fallback;
- complete contained format-owned object closure and caller-injected read-only
  storage for Paimon, Iceberg, Delta, and Hudi, or no remote capability for
  that table format; and
- the existing Session/route/Preview/Introspect/query behavior, with remote
  provenance and failures kept explicit.

ADR-0114 extends the File-Tab logical Paimon Preview to remote table,
Partition and Bucket populations through the Session's frozen S3 object
closure. Rows are decoded locally under the existing Preview window and
execution gate, with typed remote failures and read summaries; no Query Run
is created. Its fresh acceptance is recorded separately from the Query lane.

The supported product claim is still local-only, while the following remote
file and table-format development slices are implemented. Their native foundation
includes settings startup/recovery/atomic mutation plus a non-secret
`ConnectionAuthority` tracer that mints identities, gates revisions, projects
restored configuration as unchecked, resolves only anonymous,
environment-only, and an exact named shared static profile into fresh
zeroizing Generations, and issues revision-bound non-serializable Access
Leases with process-local revocation/late-completion admission. The Tauri shell
now composes an owner-Window AppKit static-credential sheet, exact device-local
Keychain staging/read/delete, durable cleanup tombstones, and safe registry,
mutation, Check, and revocation commands. A native Window directory now owns
isolated Root/Session/Open state per trusted WebviewWindow label, enforces one
path per Window, focuses an existing path owner or creates a new Window, and
shares the process-wide Worker registry; each Worker schedules Query Jobs
under its frozen policy, with at most one unfinished Query per Session.
Connections is an Activity peer
with inline management, bounded Bucket Discovery, manual Mount, and remote Root
binding. The guarded transport contains the locked S3 data plane, revision
conditions, bounded ranges, redirect/proxy isolation, retries, revocation, and
aggregate admission. Remote Parquet publishes the ordinary complete Session
shape and supports retained structure, guarded Preview/Page Detail/Query, safe
provenance/read summaries, typed failures, and exact-Revision Open Latest.
Remote Paimon uses the same Root/Session seam with an injected read-only
Operator, frozen positive/negative object closure, retained Manifest plus
Parquet/ORC/Avro child structure, guarded Query, and typed failure/Open Latest.
Remote Iceberg begins only at an explicit metadata JSON and freezes its exact
metadata/Manifest/data/delete closure. Remote Delta recognizes a bounded
`_delta_log` and freezes log/checkpoint/sidecar/data/CDF/DV evidence for one
Bound Version. Remote Hudi recognizes bounded `.hoodie` evidence and freezes
one completed Instant plus Timeline/File Slice/provider inventory. Query and
Open Latest for all three reacquire a fresh Generation through the retained
Connection Revision/Mount binding, and every unknown read or mutation fails
closed. Deterministic injected-transport gates and the real compatible
Iceberg-v2/Delta-V1-DV/Hudi-v6-COW Silo matrix pass. A separate 2026-08-30
local debug-bundle native functional matrix passes for all three formats, with
the capture-associated AppKit diagnostics caveat recorded in Local
Acceptance.
The 2026-08-17 focused
1280×720 Browser Mock recheck also keeps Connections as a peer Activity,
preserves inline drafts and existing Editor Tabs across Activity switches,
uses no Web dialog, passes roving Activity keyboard navigation, fits without
root overflow, and reports no console warning/error. A freshly rebuilt debug
macOS bundle with identifier `app.prisena.desktop` separately passes the same
focused native Activity/inline-form/draft-preservation/Up-Down-focus smoke with
no Web dialog. File > New Window also creates a second real blank native Window;
the Window menu exposes both, their Activity/draft state stays independent, and
closing the blank Window restores the first. The owner manually confirmed the
complete focused checklist on 2026-08-17: two local fixture paths remain
one-per-Window, and selecting the path already owned by another Window focuses
that Window without copying or replacement. That narrow current-bundle check
is not the remote-Mount owner matrix, signed Keychain Sheet,
progress/cancellation, or distribution acceptance. Remaining adversaries, the
  full properly signed/entitled Keychain and credential UX matrix, and
  signed/notarized artifact acceptance remain incomplete.

The following real Silo-backed native smoke found and repaired a production-
only Query white screen, then owner review found the initial state-only repair
still lacked syntax highlighting and completion. The worktree-linked Vite graph
loaded distinct CodeMirror state/view/language identities. Explicit
deduplication of those three singleton extension owners now has a configuration
regression test; removing view or language deterministically returns both
presentation probes to zero. The production Browser loop keeps Query mounted,
renders 58 highlighted tokens, offers eight automatic `SEL` candidates, and
reports no new chunk error. The owner subsequently confirmed syntax colors and
completion hints in the freshly rebuilt native bundle.

The owner also confirmed one successful five-row immutable remote Run. With the
exact Silo endpoint stopped, retained structure and the prior Run stayed
readable while new Query, Open Latest, and Path Check operations failed safely
without publishing or rewriting evidence. Restart recovery remains covered by
the pinned automated Silo lane; the final visual run did not recreate the
already-cleaned test Connection only to duplicate that case.

The real Data Protection Keychain gate is now explicit rather than silent. The
current linker ad-hoc debug bundle has no valid signing identity,
TeamIdentifier, or entitlements, so `SecItemAdd` returns
`MissingEntitlement`, creates no item, and commits no Connection. This Mac has
zero valid code-signing identities; Prisena therefore does not weaken to the
legacy Keychain. The native command maps the condition to a stable safe code,
and the Connections Activity preserves and focuses an inline error after
refreshing the unchanged registry. Actual static save remains a properly
signed/entitled credential acceptance item.

The implementation may describe only tested used operations, never “100% S3
compatible.” Browser Mock remains presentation evidence. The digest-pinned Silo
service is external CI/development infrastructure, and a clean macOS artifact
audit must prove that no server/client/image, fixture, test binary, credential,
or harness enters the delivered `.app` or release archive.

## Users and jobs

| User | Primary job |
| --- | --- |
| DataFusion developer | Relate SQL, logical/physical plans, and terminal metrics |
| File/table-format developer | Inspect physical layout metadata, Paimon/Iceberg/Delta/Hudi revision structure, and output batch shape |
| Performance investigator | Identify suspicious Row Groups, columns, encodings, statistics, or plan operators |
| Data engineer | Sanity-check a local file before using lower-level tools |

The application assumes a technically experienced, trusted local user. It does
not currently serve end users, teams, or untrusted multi-tenant environments.

## Information architecture

The Inspector Workbench remains the accepted shell.
[ADR-0010](../decisions/0010-revision-bound-inspection-sessions.md) partially
supersedes ADR-0002 and ADR-0009 by replacing their flat destination and shared
Document model with revision-bound Inspection Sessions. [ADR-0018](../decisions/0018-bind-tabs-to-files-and-runs.md)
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
├── Tool Dock Layout (presentation only)
│   ├── Workspace Explorer (discovery only)
│   │   └── one local or remote Root / lazy directories / recognized file and table candidates
│   ├── one shared active-Tab Outline
│   ├── File context → Evidence + one replaceable Preview + contextual Physical entries
│   └── Run context → one immutable Run Result
└── recursive directional Editor Split Tree
    └── Pane (internal layout group)
        ├── Workbench Tab Group
        │   ├── File Tab → one revision-bound Session
        │   └── Run Tab → one successful Run snapshot
        └── active Tab
            ├── Tab-owned Structural Breadcrumb and route
            └── File structure / Query or one Run's evidence
```

The Workspace Explorer is a movable Tool View outside the Editor Split Tree and
owns no open work. The Outline, Evidence, Preview, Physical entries, and Run
Result Tool Views likewise project only existing active context under ADR-0045.
A native picker or one committed Mount opens zero or one Workspace Root per
native Window; choosing a second path from an occupied Window creates another
Window or focuses the existing owner. Opaque process-local references identify
the Root, entries, and continuation cursors; bounded pages discover
directories; regular Parquet, ORC, Avro, and CSV candidates; Paimon, Delta,
and Hudi table directories; and explicit Iceberg metadata JSON candidates.
Directory expansion loads
on demand. A Root refresh starts a new discovery generation and invalidates
its previous entries and cursors; closing the Root removes discovery state
only and never closes Tabs or Sessions.

Ordinary candidate activation uses **focus or open**: it focuses an open Session
whose canonical path and opening stamp match the candidate's current Revision,
or reads the file into a new Session. Explicit fresh, fresh-to-side, and
Explorer drag-to-Pane actions always create a new Session and File Tab. An
Explorer entry drag is therefore a fresh-read action, while dragging an
existing File or Run Tab is layout-only and performs no native I/O.

Each Pane owns one ordered group of File and Run Tabs and its active Tab. A File
Tab owns one mutable File-or-Query Route, Structural Breadcrumb, and route-local
single-slot Preview state projected only through Preview while binding one revision-bound Inspection Session. A
Run Tab owns one immutable successful `QueryResult` snapshot plus its mutable
Summary/Plans/Results/Arrow Route. The Session owns native identity, Revision,
cached metadata evidence, SQL draft, and Latest successful Run pointer, but no
durable presentation Route.

Structure and Query navigation mutate the File Tab in place. Run evidence
navigation mutates its Run Tab in place. Only a file open or successful query
creates a Tab. The Pane navigation frame visibly separates the 32-pixel Tab row
from the smaller 22–24-pixel Structural Breadcrumb below it. A Pane-local overflow
Menu lists all of that Pane's File and Run Tabs without creating another Tab
owner or changing drag/reorder semantics.

The accepted page map is hierarchical rather than eight permanent peer tabs.
[ADR-0015](../decisions/0015-add-parquet-page-inspection-and-inline-data-preview.md)
extends its Parquet-native depth through physical Page and keeps inline data
preview outside Query/Run ownership:

| Root | Route | Question answered | Evidence |
| --- | --- | --- | --- |
| File | Overview | What file and footer were opened? | Path, Revision identity, rows, size, codecs, index availability, warnings |
| File | Schema / field | What nested fields and physical/logical types exist? | Field tree, repetition, Field ID |
| File | Row Groups / Row Group | How is the file divided? | Paged size, rows, offsets, sorting, index/Bloom coverage, and layered native detail |
| File | Row Group / Column Chunk | How is one Row Group's leaf data encoded? | Paged type, codec, encodings, values, stats, offsets, and three distinct auxiliary-structure states |
| File | Row Group / Column Chunk / Page | What physical Pages make up this Column Chunk? | Paged physical/data-page ordinals, kind, encoding, byte sizes and offsets, value counts, and evidence-qualified row ranges |
| File | Row Group / Column Chunk / Page | How is this exact physical Page encoded? | Explicit Introspect expands bounded header/storage and stream-layout evidence inline; decoded positions appear in Physical entries |
| File | Row Group / Column Chunk / Page / Stored payload | What retained on-disk bytes can be inspected for this Page? | Full Editor page over the already-retained 64-byte prefix; visible in Breadcrumb and Outline; zero additional native I/O |
| Query | Query | What read-only SQL should execute for this Revision? | Session-local reducer draft, deferred preloaded CodeMirror state, Schema and bounded draft-context completion for `data`, VS Code semantic colors, and attempt error |
| Run Tab | Summary | What completed in this exact successful execution? | Duration, row count, batch count, and evidence entry points |
| Run Tab | Plans / phase / view | What did DataFusion plan and observe? | Four native Plan Artifacts, Map/Profile/Raw, and same-Run Phase Pair |
| Run Tab | Results | What output values can be sampled? | Compatibility Route reveals Run Result with up to 500 formatted rows plus true total rows; no duplicate Editor table |
| Run Tab | Arrow | What did the final output stream look like? | True total batches plus up to 64 batch descriptors |

A Paimon Table Format Target adds its own native route chain instead of
widening the table above.
[ADR-0025](../decisions-archive/0025-expose-a-paimon-native-route-hierarchy.md) fixes it
as one Structure View, with partition and bucket as attributes of an entry
rather than route levels:

| Root | Route | Question answered | Evidence |
| --- | --- | --- | --- |
| File | Overview | Which table, bound to which snapshot? | Table directory path, Target Revision, commit kind, record counts, options, containment status |
| File | Snapshot | What does this snapshot declare? | Every snapshot field plus the snapshot file's own JSON text |
| File | Schema | What shape does the current schema have? | Fields with field IDs, primary keys, partition keys, types |
| File | Manifests | Which manifests constitute this snapshot? | Base, delta, and changelog lists plus the index manifest; per manifest the size, added and deleted file counts, schema ID, partition statistics, and bucket and level ranges |
| File | Manifests / Manifest | Which file changes does one manifest record? | Paged entries: ADD or DELETE kind, partition, bucket, level, row count, delete row count, sequence range, schema ID |
| File | Manifest / Data file | What does one data file declare? | Every `DataFileMeta` field: min and max key, key and value statistics, sequence range, level, creation time, delete row count, embedded index, external path |
| File | Data file / Parquet levels | How is this Parquet file organised? | The existing Row Groups, Column Chunk, and Page routes, unchanged |
| File | Data file / ORC levels | How is this ORC file organised? | The retained format-native Schema, Stripes, Columns, Streams, and explicit Stream Introspect evidence |
| File | Data file / Avro levels | How is this Avro OCF file organised? | The retained Header, Writer Schema, Data Blocks, and explicit Block Introspect evidence |
| Query | Query | What read-only SQL should run? | Unchanged from the Parquet path |

A Parquet-backed data file nests the existing Row Group, Column Chunk, and
Page routes rather than restating them, so drilling into one from inside a
table keeps the Route pointing at that table's data file; the same file may
also be opened as its own standalone Parquet Target with an independent
Session. Active ORC- and Avro-backed data files receive the same kind of
walk-minted capability but retain and project their own native hierarchy rather
than Parquet levels. They support bounded inline Preview and may open as
independent ORC or Avro Targets. Inline preview at a data file shows **Physical
File Rows**, labelled as such and pointing at Query for the table's actual
rows. ADR-0066's complete family release gate remains separate from this
implemented development capability under ADR-0071.

Exactly one shared Tab Outline projects the globally active File or Run Tab.
It owns no route or evidence and is collapsed by default. For a Parquet File
Tab it can expose every known bounded structural address — including all
reported Row Groups — while deeper Column Chunk and Page evidence loads lazily
through the existing paged actions; large child sets remain range-grouped or
paged instead of pretending evidence is loaded or mounting an unbounded tree.
The narrower Command Center and Structural Quick Navigation still project the
current evidence-backed trace. Deeper navigation replaces the main content and
exposes a Structural Breadcrumb such as
`File / Row Groups / RG 12 / pickup_location / Page 4`. The breadcrumb expresses
route hierarchy, not visit history or native identity across Revisions; its
presentation follows the pinned Code-OSS 1.132 Breadcrumb geometry while typed
Prisena Routes remain authoritative.

Every Parquet structure route exposes **Preview data**. Its independently
paged bounded Preview immediately reveals and activates the movable
Preview Tool View when the request starts. The same slot advances from loading
to a terminal state. It replaces that File Tab's one Preview slot and remains scoped to its
Inspection Session, Revision, Route, and structural scope. Dismissal exposes an
honest empty Preview and never falls back to Latest Run. It is inspection data, not a SQL
Execution Run: it has no Run ID or Plan Artifact, does not change Query state,
and never replaces Latest Run. File/Schema collection routes preview logical
file rows, a Schema field projects its leaf columns, Row Group and Column Chunk
routes narrow that scope, and a Page route returns rows only when native evidence
provides a trustworthy Page-to-row range. Dictionary or Index Pages and Data
Pages without such a mapping report preview unavailable instead of presenting
encoded values as rows. Native preview rows retain their Row Group ownership;
the Row Groups collection exposes it as a drillable first column, while an
individual Row Group view omits that redundant column.

ADR-0045 supersedes ADR-0044's historical Editor-route placement. Page exposes
peer **Preview data** and **Introspect** actions: Preview data retains the
logical Tool flow, while Introspect keeps the Page Route and is the explicit
Page Detail load boundary. Structural detail expands beneath the Page summary,
decoded positions appear in Physical entries beside Preview, encoded
provenance stays at stream/section level, and the 64-byte on-disk viewer is the
typed `Page > Stored payload` full Editor page. It is projected in Breadcrumb
and Outline and reuses matching retained Page Detail without new I/O.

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

Any number of viewport-bounded Panes may provide independent side-by-side or
stacked inspection. Tab drag can move into an existing Pane or create one above,
below, left, or right of a target Pane; every nested Split is independently
resizable and empty leaves contract. This remains a layout operation, while
**Open Latest Revision to Side** is an explicit reread. Neither action creates Comparison semantics, linked selection,
synchronized scrolling, alignment, or deltas. Semantic Comparison and the old
Comparison Studio composition are deferred pending real evidence contracts.

ADR-0119 adds **Move into New Window** and Tab tear-off into an Editor Window
of the same Workspace. The moved Tab keeps its Session, SQL, Preview and Run
state. Each Editor Window can arrange its own Groups; closing it returns its
Tabs to the main window. It does not open another Root or read the source again.
Cross-workspace transfer and persisted window restoration remain deferred.

ADR-0121 finishes that gesture in both directions. Dropping a Tab on a window
of the same Workspace moves it into that window instead of opening another, and
dropping it back on the window it came from does nothing. **Move into Main
Window** returns one Tab, while **Move All Tabs Back to Main Window** moved to
the Tab strip's own menu. A newly opened file or table appears in the window the
reader is working in, not the one used last, and its native picker is presented
on that same window rather than on the main one. An Editor Window no longer offers
the Explorer, the Workspace Root command or a Primary Side Bar it could only
show empty, and its Command Center is centred as in the main window.

ADR-0124 gives each presentation an independently managed macOS window. The
Window menu lists them separately and exposes the system movement, resize,
minimize, fullscreen and tiling controls. Minimizing the Workspace's main
window leaves its Editor Windows usable. Moving a Tab back to main restores
and focuses that native window; closing the Workspace ends its own Editor
Windows after pending work drains. Workspace ownership keeps the inspection
lifetime shared while macOS manages each presentation independently.

Plan Phase Pair remains a focused same-Run presentation inside one Run Tab's
Plans route. ADR-0008's Twin Canvas remains independent from Workspace
splitting and does not infer cross-phase identity.

The repeatable local gate passes: frontend build and the frontend test suite.
The Rust gate covers the Paimon containment and adversarial-fixture cases
alongside the existing suites, with formatting and Clippy warnings denied. Browser Mock inspection passes at `1440 × 920` and
`1080 × 700` in light and dark modes with no console warning or error. File/Run
Tab creation, in-Tab navigation, reorder, cross-Pane movement, second-Pane creation,
and the 42 + 24 pixel navigation frame were exercised in the Browser Mock.
Native file selection and the pre-ADR-0018 GUI workflow received manual
acceptance on 2026-08-04; the File/Run Tab lifecycle still requires its own
native manual recheck.

### Current ownership model

[ADR-0018](../decisions/0018-bind-tabs-to-files-and-runs.md) supersedes the
route-specific Page model from ADR-0016/ADR-0017 and the conflicting Page
clauses of ADR-0013. Workspace discovery remains independent from the shared
active-Tab Outline implemented by ADR-0031's #79 slice.
Independent multi-source Query Contexts from ADR-0011/ADR-0013 remain future
work and must preserve the durable File-or-Run Tab identity selected here:

| Information architecture | Status |
| --- | --- |
| File Tabs with in-place File/Query navigation | Implemented and current |
| Immutable successful Run Tabs with in-place evidence navigation | Implemented and current |
| Structure Inspection / Query Analysis separation from ADR-0011 | Accepted, not yet implemented |
| Independent multi-source Query Context and Current Run semantics | Accepted, not yet implemented; visible Tab shape undecided |
| One shared movable active-Tab Outline | Implemented and Browser Mock accepted: follows the globally active Pane/Tab, exposes a complete bounded/lazy/default-collapsed address tree, and owns no Route or evidence; native acceptance pending |
| Movable Tool Dock Layout from ADR-0034/ADR-0035/ADR-0040/ADR-0045/ADR-0046 | The six-View implementation has local region toggles, explicit empty regions, Explorer-only Activity Bar, one-row Panel tabs/actions, four normal Bottom Panel Alignments, viewport-bounded normal height with a 35px Editor restore strip, all-Alignment full-content maximize/occlusion, and pure contextual availability. ADR-0045/ADR-0046 automated/build and focused 1280×720 Browser Mock gates pass; the complete required-size light/dark four-Panel-Alignment matrix and native reacceptance remain pending |
| Preview, Physical entries, and Run Result Tool Views | File context admits Evidence plus one replaceable Preview slot with no Latest-Run fallback; matching explicit Page Detail adds Physical entries immediately after Preview; Run context admits only immutable Run Result |
| ADR-0045 inline Page Detail and Physical entries placement | Implemented: only explicit Introspect or Retry loads Page Detail; the Page Route stays active and structural detail expands inline without the decoded table; Physical entries is a peer Tool after Preview; Stored payload is the direct Page child; encoded provenance stays stream-level; the retained 64-byte sample remains zero-I/O. Automated/build and focused Browser Mock gates pass; full matrix and native gates remain pending |
| Local Workspace Roots and Workspace Explorer from ADR-0014 | Implemented discovery slice over current Tabs |
| Open Sessions with tabless Structure Inspection Panes from ADR-0012 | Superseded before implementation |

The implemented hierarchy that future Query Context work must extend is:

```text
Workspace
├── Tool Dock Layout
│   ├── Workspace Explorer (discovery and open actions only)
│   ├── one shared active-Tab Outline
│   ├── File context → Evidence + Preview + contextual Physical entries
│   └── Run context → Run Result only
└── Editor Split Tree
    └── Pane
        ├── Workbench Tab Group
        │   ├── File Tab / format-native structure or Query draft
        │   └── Run Tab / one immutable successful execution
        └── active Tab
            ├── Structural Breadcrumb + Quick Navigation
            └── content
                └── physical Page → summary + inline Page Detail after Introspect
                                    └── Stored payload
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
appear only when their evidence exists. Results remains a typed leaf but its
Editor presentation is temporarily a compatibility bridge to Run Result,
which renders authoritative totals and bounded retained rows from the active
Run Tab's immutable snapshot. File context never projects this through Latest
Run; it exposes only Evidence and its separate Preview slot. Arrow Batches is a real collection whose total is kept distinct from
retained Batch summaries. Plan Artifacts and Operators are structural routes,
while Map, Profile, Raw, table paging, and sorting remain display state.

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

A Workspace Root is a typed discovery scope, not an owner of work or evidence.
The implemented Workspace Explorer projects the open local-directory Root and
its bounded discoverable targets and dispatches open or focus actions; the
Pane-local Workbench Tab Group remains the only visible lifecycle surface. The
one shared Tab Outline projects only the globally active Pane's active Tab
hierarchy. Closing the Root never closes a Tab. A later Query Context may bind exact Revisions
discovered across successive Roots and will not belong to whichever Root
happens to be open when it runs.

Browsing several files under a local-directory Root does not make them one
directory-backed Parquet dataset. Dataset membership, partition discovery,
schema reconciliation, and multi-file registration remain deferred.

The recursive Split Tree remains layout only, and ordinary splitting or Tab
movement does not create comparison semantics. The current File/Run Tab
runtime, local Workspace Explorer, selected Worker's single-table Query Job,
implicit `data` binding, and Session-local SQL/Latest Run ownership remain
the Query-enabled product. A Query-off build exposes no public SQL or Run
action, though DataFusion can remain an internal Open dependency. Independent
Query Contexts, multi-table
binding validation, Current Run lifecycle, immutable Run Target Bindings, and
typed `ScanBinding` evidence remain accepted-next. Neither the implemented
Explorer nor the Tab Outline claims those later ownership changes.

## Current user journey

The diagram shows the default Query-enabled build. A Query-off build still
opens selected Inspection targets and their format-native structure/Preview,
but has no public SQL or Run path.

```mermaid
flowchart LR
  R["Authorize local Workspace Root"] --> L["Lazy bounded discovery"]
  L --> A["Focus exact Revision\nor open a File Tab"]
  A --> B["File Tab / native structure"]
  B --> C["Query / SQL draft"]
  C --> D["Fully execute query"]
  D --> E["New Run Tab / Summary"]
  E --> F["Plans / Map, Profile, Raw, Phase Pair"]
  E --> G["Run Result / bounded retained rows"]
  E --> H["Arrow / batch summaries"]
  B --> P["Preview / current structural scope"]
  B --> I["Open Latest Revision\nnew independent Session"]
```

Opening another file adds an independent in-memory Inspection Session and File
Tab. Opening Latest Revision also adds a Session and never rewrites the source
File Tab. The native Session retains only its latest successful Execution Run;
each open Run Tab separately retains the bounded frontend snapshot returned for
its execution. Neither Tabs nor Run snapshots persist across process restart.

## Capability map

### Implemented inspection and evidence capabilities in `0.1.0`

The items below describe implemented development capabilities across the
repository. The default product exposes only Parquet Inspection, Query and
Generate. Other formats are under development and need an explicit build
configuration; table child readers remain private and do not add an Open target.

- Native macOS pickers for Parquet (`.parquet` / `.pq`), ORC (`.orc`), Avro OCF
  (`.avro`), and `csv-standard-v1` (`.csv`).
- Real Parquet footer parsing and nested schema display.
- Format-native ORC Schema/Stripe/Stream inspection with bounded explicit
  Stream Introspect, Avro OCF Header/Writer-Schema/Block inspection with
  bounded explicit Block Introspect, and the strict CSV V1 Read Contract.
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
  Profile publish only transient Tab/Run, Artifact, Projection-node, mode, and
  representation IDs; the shared Outline validates them against the active Run
  Tab's immutable Plan evidence and renders the selected-operator Inspector
  below its structural tree. The central Plan canvas therefore keeps its full
  width and owns no second Inspector evidence copy.
  Each Artifact independently remembers its exact selected operator across
  Map/Profile/Raw round trips and phase-tab visits while the current Plans
  surface remains mounted; Raw keeps the anchor latent and no cross-Artifact
  match is inferred. Map/Profile/Raw representation choice is likewise
  independently remembered and capability-validated for each Artifact.
  Focusing a Profile sequence with no observation for the selected operator
  moves only a non-selecting active cursor; explicit observation navigation is
  required to replace the anchor. A new Run or leaving Plans clears this
  ephemeral state. Other Map/Profile controls remain view-local. Raw publishes
  no single selected-node Inspector, and Phase Pair evidence layouts remain
  separate.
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
- System/light/dark themes with one fixed semantic accent palette, persisted in
  the Application Settings Document and applied in every Window on commit;
  user-selectable accent colors are parked pending a separate appearance redesign.
- An application settings surface (ADR-0102) covering appearance, a bounded
  DataFusion set applied at the next run, and the Open budget limits applied at
  the next open.
- Typed English catalog and locale-aware formatting seam.
- Reproducible complex Parquet fixture and native Rust tests.

### Implemented File/Run Tab Session Workspace

These capabilities are implemented. Their automated and Browser Mock gates
pass. The real native file-selection and pre-ADR-0018 GUI workflow received
manual acceptance on 2026-08-04; the File/Run Tab lifecycle itself remains a
separate native manual recheck:

- a native registry containing several independent local Parquet Inspection
  Sessions addressed by opaque Session ID;
- a bounded process-local registry holding the one user-authorized local
  Workspace Root, addressed with opaque Root, Entry, and Cursor references;
- a discovery-only Workspace Explorer outside the Split Tree, with lazy
  directory pages, Root refresh, continuation loading, and explicit Root
  removal that never closes an Inspection Session;
- ordinary Explorer activation that focuses an already-open exact current
  Revision or opens it, plus fresh, fresh-to-side, and drag-to-Pane actions that
  always read a new independent Session;
- picker-open adds a File Tab and Session instead of replacing an existing
  one, including when the same path or Revision is already open;
- every File Tab owns one File-or-Query Route, Structural Breadcrumb, and one
  replaceable route-local Preview slot while referencing one Session; structure
  depth mutates that Route without creating a Tab;
- every Session owns one Revision, bounded metadata evidence, SQL draft, and
  Latest successful Run pointer;
- every standard evidence Panel, including Plan and Phase Pair, uses one
  state-preserving title disclosure; folding hides rather than unmounts its
  body, while pager, Run, Close, and provenance actions remain independent;
- File and Query destinations inside a File Tab, plus Summary, Plans, Results,
  and Arrow destinations inside one immutable successful Run Tab;
- one shared collapsible Outline follows the globally active Pane and Tab, and
  every Pane keeps its Breadcrumb plus an on-demand picker over the same
  evidence-backed Schema, Row Group, Column Chunk, Page, or Run chain;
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
- a recursive directional Split Tree with Pane-local Workbench Tab Groups,
  move-or-split Tab drag without reread, independently resizable nested
  separators, explicit open-to-side reread, and contraction of an empty Pane;
- closing a Tab releases its native Session only after the final File or Run Tab
  reference closes; and
- independent side-by-side inspection with no implicit Comparison, linked
  navigation, or semantic delta.

### Implemented Apache Paimon Table Format Target and Current Revision

[ADR-0021](../decisions-archive/0021-treat-a-paimon-table-directory-as-one-inspection-target.md)
through
[ADR-0028](../decisions-archive/0028-bind-a-paimon-session-to-a-pinned-snapshot.md) are
implemented. Their automated gates pass; the native GUI pass noted under
Status above has not separately covered this slice. Paimon Deep Inspection
Phase 0/1 extends that baseline in the working tree; its complete required-size
Browser and native acceptance remains pending. The repeatable frontend/build
and locked Rust formatting/test/Clippy gates pass; exact suite counts belong to
the test runner rather than this product contract:

- opening a local Apache Paimon table directory as one revision-bound Table
  Format Target, either through an explicit picker in the Open menu or by
  activating a table directory the Explorer discovered, whose row opens the
  table while a separate control still discloses its files;
- binding the Session to the latest `main`-branch snapshot; a table with no
  snapshot yet opens successfully with query disabled rather than failing;
- projecting one immutable zero-I/O Current Revision Account with an Evidence
  Spine, typed section status/provenance/coverage, Manifest occurrence and
  shared-artifact layers, complete native entry occurrences, pure data
  identities, exact active/inactive/conflict membership, partitions/buckets,
  layout aggregates, changelog, Index, deletion-vector, statistics, and
  provider-agreement evidence;
- separate identity, Paimon Artifact, and File Reference namespaces; only an
  admitted active physical child receives File authority, while bounded
  Snapshot/Schema/native raw values retain one owner and project through
  zero-I/O windows;
- a Target Revision that composes table directory, branch, snapshot ID, and
  schema ID, rendered as `main@snapshot-2·schema-0` — a composite identity,
  never a hash;
- the File, Snapshot, Schema, Manifests, Manifest, and Data-file routes of the
  table above, with a Parquet-backed data file nesting the existing Row Group,
  Column Chunk, and Page routes, and with a data file also openable as its own
  standalone Parquet Target;
- registering the already-pinned table read-only as the fixed table `data`;
  append-only, primary-key, deletion-vector, and schema-evolution tables are
  queryable when Open captured a coherent provider-readable closure, and the
  Run's Target Binding names the bound snapshot and schema IDs;
- inline preview at a data file that shows Physical File Rows — the rows as
  that file stores them before merge, delete markers, deletion vectors, and
  schema mapping, including Paimon system columns — labelled as such and
  pointing at Query for the table's rows; system columns never appear in query
  results;
- ORC- and Avro-backed active files whose walk-minted File References project
  native Stripe/Stream or Header/Block structure, bounded Preview, and an
  independent format-target action without translating either format into
  Parquet levels;
- open-time containment: the validated walk that produces this structure also
  allowlists every manifest-list, manifest, and data/changelog/deletion-vector/
  index file name the pinned snapshot can cause to be read, before the name is
  joined onto the directory the snapshot's own structure predicts. A violation
  opens the table, lists the rejected paths verbatim, and disables query for
  the whole table rather than excluding the offending entries. This
  containment is temporal, not physical. No release may claim Paimon support
  without it; it is now implemented and covered by the adversarial fixtures
  below;
- a File Reference minted only by that validated walk, letting the Worker's
  Parquet adapter serve child Row Group, Column Chunk, Page, Preview and Page
  Detail requests through the generic Job/retained-projection surface rather
  than duplicating the format-native implementation;
- the generic native source picker or Explorer acceptance followed by a Worker
  Open Job, synchronous retained-evidence projections and bounded live-read
  Jobs for Manifest, Current Revision, account pages, retained values and
  Preview; an independent child Target Open requires its own selected public
  format and a walk-minted File Reference, not a per-format Tauri command;
- local Paimon Logical Preview for the bound table and exact retained
  partition/bucket scopes (ADR-0110), with bounded paging, no Query Run and
  explicit lower-bound totals; physical data-file Preview remains separate;
- nine clean tracked fixtures under `test-data/paimon/`: `append_only`,
  `avro_append`, `dynamic_pk`, `orc_append`, `partitioned_buckets`,
  `pk_changelog`, `pk_dv`, `pk_mor`, and `schema_evo`, plus three adversarial
  tables and their generator, exercising typed Current Revision outcomes and
  containment rejection paths against hostile tables rather than only
  asserting them; and
- a documented asymmetry with the Parquet Session: a concurrent writer
  committing new Paimon snapshots does not invalidate an open Paimon Session,
  while source drift can block later live reads for either standalone files or
  tables. Paimon and nested format-native child structure remain available
  from the complete Open-time arena
  without checking the Snapshot, Manifest, or data-file paths again. Query
  validates the retained provider-readable witness inventory before and after
  execution and discards a Run on detected drift;
- snapshot-first exact-Schema binding, complete Manifest native-value retention,
  active ADD/DELETE merge semantics, identity-shared File References, and
  Open-time capture of every unique active Parquet, ORC, or Avro child's
  complete admitted format-native structure; and
- one non-queued foreground Open Attempt with progress/cancellation/drain,
  atomic Session plus Retained Account publication, and versioned policy-based
  per-Session/process admission. Policy replacement applies to future Opens and
  is the native seam the accepted-next settings design binds (ADR-0102,
  [docs/APPLICATION_SETTINGS.md](../APPLICATION_SETTINGS.md)).

Paimon catalogs, writes, branch and tag
selection, historical snapshots, snapshot-history browsing, Revision Change,
an available same-pass Query Scan Account, Physical Artifact Detail,
table/index payload content remains out of scope for this slice; see Explicitly
deferred below. ORC/Avro drill-in is implemented through retained format-native
child arenas. Every successful Run carries the closed
Query Scan availability value, but Paimon scans at the pinned dependency report
only `notImplemented/samePassObserverUnavailable`; that terminal contract is
not a delivered scan explanation. Explorer
auto-detection of table directories was in this list originally and shipped
after — see ADR-0021's amendment.

### Implemented Iceberg, Delta Lake, and Hudi Table Format Targets

[ADR-0082](../decisions-archive/0082-add-iceberg-delta-and-hudi-as-static-table-format-targets.md)
adds three static sibling modules behind the same Session/Open/Query seam. The
formats share lifecycle and Account Grid grammar, not domain DTOs:

- **Iceberg** opens one explicitly authorized metadata JSON and binds its exact
  v1/v2 Snapshot. It retains metadata, schema/spec/sort, Manifest occurrence/
  artifact/entry, data/delete, metrics, partition, raw-value, provider-
  inventory, and resource-account evidence. Admitted Parquet/ORC/Avro members
  keep their physical hierarchy. Query uses the exact static provider with
  equality and position deletes; catalog refresh, v3, encryption, and Puffin
  DV remain typed terminal outcomes.
- **Delta Lake** opens one ordinary filesystem-managed table directory and
  binds an exact Log Version. It retains protocol/metadata, JSON/checkpoint/
  sidecar, ordered Action, active/tombstone, data/CDF/DV, raw-value, provider-
  inventory, and resource-account evidence. Query uses the exact
  `DeltaScanNext` provider; catalog-managed authority and unsupported reader
  features fail closed rather than falling back to a loose Parquet listing.
- **Hudi** opens one table directory and binds one completed Timeline Instant.
  It retains table contract, Timeline/Instant, partition/File Group/File Slice,
  base/log artifact, log-block/operation, raw-value, provider-inventory,
  capability, and resource-account evidence. Query is available only for the
  admitted COW/MOR/table-version matrix; unproved MDT/LSM/index/payload paths
  stay explicit.

All three expose Overview, bound-revision, bounded account-page, retained-raw,
member-file, Query, and Open Latest routes through strict frontend decoders,
the route-independent Outline, Breadcrumb, and Account Grid. Opaque member
references are minted only by the source arena and may open an independent
physical Target without asserting identity across Sessions.

Their contained-S3 adapters begin only at opaque Workspace entries under a
committed Mount. The Host's `prisena-core::remote_discovery` signs bounded
discovery requests but reads no object body. ConnectionAuthority keeps the
exact Connection Revision and credential ownership; the Default Format Worker
receives delegated source authority and its source adapters own contained
body-read transport, retries, ranges, cache and revision checks. Each format
leaf receives a caller-owned revision-aware read seam, rejects unknown reads
and every mutation, and has no catalog or default credential chain. Dated
deterministic injected-transport and pinned Silo coverage passed. The earlier
local debug-bundle functional matrix predates the cutover and does not close
its current native WKWebView gate. Signed credential, notarized artifact and
remote-release acceptance remain open.

### Implemented Quick Look picture

Every Overview and layer page of every format leads with one Quick Look
Account (ADR-0087, accepted 2026-09-04): a bounded, zero-I/O projection of
the subject's own structure as two native axes and their crossed cells,
drawn by one standard card. The shared contract and assembly live in
`prisena-model`; each format crate projects it from what Open already
retained — Parquet Row Groups × leaf Columns and Column Chunks × page
positions, ORC stripes × columns and columns × stream kinds, Avro block
ranges × size bands, Paimon partitions × buckets and buckets × LSM levels,
Iceberg and Delta partition tuples × file classes or size bands, Hudi
partition paths × file roles, and CSV as a stated `notApplicable` — through
one Tauri command, `get_quick_look_account`, that also serves a table's
Parquet members by reference. A picture has two states of detail, `folded`
(rows past 24 and columns past 48 fold into ranges, nothing capped beneath)
and `all` (nothing elided, bounded at 2,048 rows × 256 columns × 32,768
cells, else `notRetained`), chosen per Tab. Colour reads each cell against
its even share per member crossing in doublings (Range 2× / 4× / 8×);
margins are null-preserving sums of their cells, row totals beside the rows
and column totals as a list beneath the grid; the lineage ribbon sits above.
Heads and cells drill through the app's own routes and ring the Outline.
Frontend and Rust gates pass, the Browser Mock walks every format, and the
native smoke step 14 in `AGENTS.md` passed on the demo Parquet file and the
`partitioned_buckets` Paimon table.

### Implemented Semantic Mark System

Every in-application mark — the eight Target Icons (Parquet's herringbone
parquet tile, Paimon's LSM tree of sorted runs, and a framed two-letter
mnemonic for each of the six targets still awaiting their own pass), the fifty-five neutral Structure Glyphs and the twenty Data Type, Value Encoding and
Compression Codec marks — is owned by one versioned source graph under
`design/icon-system/` (ADR-0098) and compiled, validated and drift-checked by
`scripts/semantic-marks/compile.ts` into the typed catalog, the per-theme
colour tokens, an audit and a specimen catalog. Identity spends hue and a pictorial mark, migrated one target at a time
(ADR-0106; two letters until a target migrates), structure stays quiet and shares a silhouette wherever formats share
a concept, storage spends one colour per sub-namespace and collapses fourteen
codecs to five drawings without merging their identities (ADR-0099 through
ADR-0104). The Shell still asks for a mark by name through ADR-0032's one
`WorkbenchIcon` seam; Value Encoding and Compression Codec tags resolve exact
source tokens through the registry's bindings, and Data Type tags resolve the
family each Format Adapter reports as a typed fact beside the label
(`prisena_model::DataTypeFamily`, from the Parquet, ORC, Avro and Paimon crates
and from every Arrow preview and result column); no literal character stands
for a mark, no presentation module classifies a rendered string, and the
Shell's identity colour tokens alias the registry's. ADR-0105 admitted the
Shell's own marks as a fourth namespace — 57 provider renditions of the pinned
Codicons and the ten hand-drawn glyphs, four with named variants — and made
the `WorkbenchIcon` names a registry binding table, so all 145 in-application
marks change through one workflow: edit `design/icon-system/`, run
`bun run marks:write`.
`docs/SEMANTIC_MARK_SYSTEM.md` is the specification. Decided and not yet
wired, and named there as the handoff: the macOS Document Icon profile and the
Document Associations wait on the association decision and its
disposable-environment spike; the operational-state companion grammar is
prototype-only.

### Candidate next slice: local safety and evidence depth

These items are candidates, not accepted commitments:

- **Quick Look follow-ups** (recorded in `docs/QUICK_LOOK_LANDING_PLAN.md`
  §9): pictures for the nested ORC and Avro members of a table Session (the
  member-reference path resolves Parquet children only), an ORC `dictionary`
  cell flag, per-partition subjects and drill for Iceberg, Delta and Hudi, and
  a colour-blind-safe palette beside the heat ramp;
- query cancellation, timeout, and execution resource budgets; Open capture has
  separate versioned admission and cooperative cancellation already;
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

- directory-backed datasets assembled from loose files. ADR-0021 decides that
  a self-describing Paimon table directory is one Inspection Target rather than
  such a dataset; ADR-0082 makes the equivalent separate decision for Delta and
  Hudi, while Iceberg starts from an explicit metadata authority beneath an
  authorized root;
- Paimon catalogs of any kind and writes to an opened Paimon table; remote
  storage outside the contained S3-compatible adapter is also deferred;
- Paimon branch and tag selection, historical snapshot browsing, and time
  travel; the bound Revision is always the latest `main`-branch snapshot;
- Paimon History Inventory, Revision Change, and the ordered cross-Session
  relationship needed to derive it;
- an available same-pass Query Scan Account. The four-state terminal contract
  exists, but the current pinned dependency has no accepted observer seam;
- Paimon table-index and data-file-index payload content and other Physical
  Artifact Detail. Current Revision exposes declarations, identities,
  partitions/buckets, and typed terminal capability only;
- payload-level index readers beyond the implemented ORC/Avro child structure,
  Preview, and bounded Introspect surfaces;
- general remote-file or remote-metrics ingestion outside the implemented,
  non-release-accepted S3-compatible Parquet/ORC/Avro/CSV/Paimon/Iceberg/
  Delta/Hudi
  Connection/Session slice;
- detached native editor windows, persisted Workspace layout, persisted Tabs,
  or reopening a prior process's Sessions;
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
[Local Acceptance](../LOCAL_ACCEPTANCE.md).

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
- complete Row Group, Column Chunk, Page, Paimon Manifest, and nested-child
  structure remains attributable to its Revision and continues paging without
  source I/O after path mutation, while Preview, Page Detail, Query, refresh, or
  separate-target Open may reject detected drift;
- Row Groups, Column Chunks, and physical Page inventories do not truncate
  collections at a returned-page boundary;
- physical Page inventory and inline current-data windows page independently and
  remain scoped to their owning Session and Revision;
- Page routes distinguish physical `ordinal` from optional `dataPageOrdinal`,
  and an unavailable row mapping never falls back to labeling values as rows;
- Column Chunk Preview identifies a physical Page and exposes both
  Column-Chunk-relative and Page-relative row offsets only when native Page
  ranges prove the mapping; Page Preview shows only its Page-relative offset;
- Page Detail is lazy and Page-local, keeps header/storage evidence when deeper
  decoding is unavailable, and under ADR-0045 starts only on explicit
  Introspect or Retry; its structure expands inline while decoded positions are
  projected through Physical entries and never become Preview, Query, or a Run;
- encoded provenance belongs to a definition-level, repetition-level, or value
  stream/section; decoded entries never receive an inferred encoded byte span;
- `physicalValueOrdinal` orders present decoded physical-value occurrences
  within one Page; repeated equal values may have different ordinals, and a
  real Dictionary index would require separate typed decoder evidence tracked
  by [issue #93](https://github.com/prisena/prisena/issues/93), never inference;
- the 64-byte on-disk Page payload prefix may be rendered only by the typed
  `Page > Stored payload` read-only Hex + ASCII Editor page with
  Page-payload-relative sample offsets. Breadcrumb and Outline expose the
  route, but entering it does not claim full Page coverage or add a native read;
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
| Next deep Parquet view | Dedicated Column/Offset-index and Bloom content; deepen Page Detail only after measured use | Physical Page inventory, bounded logical Preview, and bounded Page payload/detail evidence are now implemented; real use should determine which remaining evidence has the most leverage |
| Complete-Page binary viewer | Session + optional walk-minted File Reference + structural Page identity + opaque bounded cursor | The accepted viewer intentionally transforms only the retained 64-byte prefix. Full bytes need explicit response/aggregate budgets, cursor lifetime, stored/decoded modes, security review, and native acceptance; the WebView must never submit a file offset or byte range |
| Large Plan reading | Add an artifact store and cursor protocol only after measured need | The selected Query Worker Job currently returns bounded Run and Plan evidence |
| Semantic Plan comparison | Add explicit capabilities, anchors, alignments, metric rules, and coverage | Same-Run Phase Pair deliberately provides layout without equivalence claims |
| Directory-backed dataset (loose files) | One logical dataset with explicit file membership | Discovery alone does not define partition membership or schema reconciliation. ADR-0021 does not settle this row; it decides self-describing table directories, whose formats define membership themselves |
| Additional remote protocol | Separate authority, revision, containment and budget design | S3-compatible reading exists as a contained development implementation; another protocol or collector still needs its own security and deployment decision |
| Saved Run | Immutable run snapshot with owning Query Context and Target Bindings | Persistence format should follow proven investigation behavior |
| Distribution license | Explicit owner-selected license | This is a legal decision, not an implementation default |

ADR-0019 has already decided the adjacent persistence question for this
milestone: layout, Tabs, and recent sources remain process-local until a
versioned native restoration and authorization contract is accepted, while
ADR-0102's theme persistence is implemented through the Application Settings
Document alongside the query-engine and Open-budget settings. ADR-0020
likewise records English-only UI copy as the current explicit language scope.
ADR-0021 records that an Apache Paimon table directory is one Inspection Target,
which leaves the loose-file row above open and grants no other table format
eligibility. ADR-0022 through ADR-0028 carry that decision through dependency
adoption, open-time containment, the route hierarchy, the Session seam, query
registration, and Target Revision binding; the Implemented Apache Paimon Table
Format Target section above reflects the resulting implementation.

## Product principles

1. **Observed evidence over inference.** Label declared, loaded, observed, and
   suggested facts separately.
2. **True totals, limited collections.** Complete native execution must not
   imply unbounded WebView row or batch collections. The current path still
   lacks one aggregate QueryResult cap; ADR-0142's configurable bounded Worker
   result replaces it when the redirect is implemented.
3. **Dense, predictable navigation.** Tables and plans remain in stable,
   independently scrollable surfaces.
4. **Local-first trust.** Do not silently add remote access, telemetry, or
   persistence.
5. **One real adapter before abstraction.** Add durable seams when a second
   production implementation exists, not only because a future one is
   imaginable.
6. **Evidence accuracy.** Planned features and mock evidence never masquerade
   as shipped behavior.

## Implemented 0.1.0 terminology

The table below describes the current runtime. Future terminology is defined
separately in `CONTEXT.md`, ADR-0011, ADR-0013, and ADR-0014.

| Term | Meaning in this project |
| --- | --- |
| Inspection Session | One independently opened Target bound once to one Revision; owns cached evidence, SQL draft, Latest Run pointer, and native lifetime until its final File/Run Tab closes, but no durable presentation route |
| File Tab | Stable work item binding one Session; owns one mutable File-or-Query Route and one replaceable route-local Preview slot projected only through Preview |
| Run Tab | Stable work item binding one immutable successful `QueryResult` snapshot; owns one mutable Summary/Plans/Results/Arrow Route |
| Pane | Internal Split Tree leaf owning Tab order, active Tab, and layout position |
| File-or-Query Route | File-Tab-local hierarchy beneath File or Query; not visit history or evidence identity |
| Run Route | Run-Tab-local hierarchy beneath Summary, Plans, Results, or Arrow |
| Structural Breadcrumb | Clickable rendering of the active Tab Route's ancestors |
| Table Format Target | An Inspection Target authorized by a Paimon/Delta/Hudi table directory or an Iceberg metadata authority beneath an authorized root; opening that authority binds the Session to one exact table revision. The table, not a member file reached beneath it, is the subject |
| Table Revision Account | One immutable format-native Open-time account for a Paimon Current Revision, Iceberg Bound Snapshot, Delta Bound Version, or Hudi Bound Instant; lifecycle and Account Grid grammar are shared, while native DTOs and semantics stay separate |
| Target Revision | Scheme-qualified identity of the exact observed target state, never a universal content digest: canonical path/stamp for standalone files; branch/Snapshot/Schema for Paimon; explicit metadata/table/Snapshot identity for Iceberg; Log Version/fingerprint/table identity for Delta; completed Instant/table/timeline/closure identity for Hudi |
| Latest Run | One Session's most recent successful Execution Run; failed attempts do not replace it |
| Execution Run | The immutable evidence from one independent query execution, bound to its Session's exact Revision |
| Results | One Execution Run's logical output evidence: output schema, authoritative totals, and explicitly bounded retained rows; never a File Preview or Tool owner |
| Terminal metrics | Metrics read from the exact physical plan after its output stream is fully drained |
| Batch summary | Bounded descriptor of one final output RecordBatch, not an internal operator batch |
| Declared index | Footer metadata says an index/Bloom location exists; its content may still be unloaded |
| Preview | The single replaceable, bounded current-data inspection slot owned by one File Tab and its current structural scope; not SQL, Results, an Execution Run, a Plan, history, or an export format |
| Physical File Rows | The rows as one Paimon data file stores them, before merge, delete-marker application, deletion-vector masking, or schema-evolution mapping, including system columns; evidence about the file, not the table's rows |
| Plan Artifact | One immutable engine-native plan representation captured for an Execution Run at one native Plan Phase |
| Plan Projection | A replaceable, versioned structure derived from a Plan Artifact for visualization and navigation |
| Plan Phase Pair | Ephemeral Evidence Overview → Twin Canvas presentation of two distinct Plan Artifacts from the same Execution Run; not a semantic diff |
| Workspace Root | Process-local typed discovery scope over one user-authorized local directory; owns no Tab, Session, Revision, Run, route, or evidence |
| Workspace Explorer | Projection of the open Root and its bounded discoverable targets that dispatches focus/open/fresh actions; not an Open Tabs list |
| Tab Outline | Single shared Tool-surface projection of the active Pane's active Tab complete bounded/lazy/default-collapsed structural address tree and, on single-Artifact Plans, its selected-node Inspector; owns no Tab, Route, Session, Revision, Run, Plan evidence, or native lifetime |
| Structural Quick Navigation | Pane-local, on-demand projection of current format-valid typed Routes; accepts no arbitrary path, ordinal, offset, manifest name, or File Reference and owns no route or history |
| Tool Dock Layout | Presentation-only placement, requested/effective visibility, collapse, active-region, Bottom Panel normal Alignment, finite viewport-derived effective size, and transient maximize/occlusion state for fixed Tool Views; orthogonal to the Editor Split Tree and owns no work or evidence |
| Tool View | One fixed Explorer, active-Tab Outline, Evidence, Preview, Physical entries, or Run Result projection placed in Primary Sidebar, Secondary Sidebar, or Bottom Panel under ADR-0045; not an Editor Tab or runtime extension |
| Evidence Tool View | File-context read-only projection of exact existing typed state; creates no evidence, event log, chronology, telemetry, or native observation |
| Preview Tool View | File-only read-only projection of the active File Tab's one Preview slot; creates no Preview, query, Run, or Results evidence and never falls back to Latest Run |
| Introspect | Explicit command on one exact physical Page that admits matching Page Detail while keeping the Page Route and ordinary navigation request-free; not a Route, Tool View, Preview mode, or Tab |
| Stored payload | Typed Editor child directly beneath Page that renders the matching already-retained 64-byte on-disk prefix as a full page in Breadcrumb/Outline hierarchy; entering it performs no native I/O and it is not a Tool View, Preview, Tab, complete Page, or arbitrary byte reader |
| Physical entries | Contextual Tool View of bounded decoded level/value positions from matching Page Detail; not logical rows, a Preview mode, or evidence of a per-entry encoded byte span |
| Run Result Tool View | Run-only read-only projection of the active Run Tab's exact immutable Results; creates no query, Run, or Results evidence and never resolves through a File Tab's Latest Run pointer |
| Plan Node Inspector | Read-only selected Projection-node context resolved against one exact immutable Run/Artifact; placement in Outline creates no evidence or cross-Artifact identity |

### Accepted-next terminology

| Term | Meaning in the accepted next model |
| --- | --- |
| Query Context | Owner of SQL, explicit exact-revision Table Bindings, and at most one Current Run |
| Current Run | Sole accepted Run retained by a Query Context, including Running, Completed, or Failed |
| Run Input | Immutable SQL, options, and Target Bindings frozen when a Run is accepted |
| Source Reveal | Weak typed navigation from a Plan Scan Binding to its exact Run Revision; never cross-Tab ownership |

## Related documents

- [Domain glossary](../../CONTEXT.md)
- [Architecture](../ARCHITECTURE.md)
- [Paimon Table Target specification](PAIMON_TABLE_TARGET.md)
- [Frontend optimization map](FRONTEND_OPTIMIZATION_MAP.md)
- [Retired design prototype evidence](../PROTOTYPE_GOVERNANCE.md)
- [Architecture decision records](../../DESIGN_DECISION.md)
- [Security Policy](../../SECURITY.md)
- [Contributing](../../CONTRIBUTING.md)
- [Format Worker native interface](FORMAT_PLUGIN_NATIVE_INTERFACE.md)
- [Format Worker startup and availability](FORMAT_PLUGIN_STARTUP.md)
- [Format-native frontend registration and live availability](FORMAT_PLUGIN_FRONTEND_INTERFACE.md)
