# Prisena Agent Guide

## Credential vault policy (ADR-0152, 2026-09-22)

The current credential implementation uses a process-wide, user-controlled
SQLCipher 4.19.0 vault. Master password is the default; the explicitly confirmed
public built-in key is weak protection and must remain visibly warned. All
secrets enter through native sheets, never WebView DTOs. Lock stops subsequent
credential acquisition only; already issued task credentials continue. Current
sources are vault-static and anonymous. Old Keychain/environment/profile paths
are retired; v4 settings preserve non-secret configurations but require credential
re-entry. No actual legacy Keychain items or external AWS files are touched.
The Keychain/signing statements and test history below are historical and are
superseded for credential storage by ADR-0152; remote/distribution acceptance
remains separate. See docs/CREDENTIAL_VAULT.md for current behavior and gates.
The native adapter is sourced from the public `prisena/rusqlite` fork through
an immutable root Cargo patch; preserve its pinned source/build policy and run
the credential-vault/native integration gates when changing the pin (ADR-0152).


This file applies to the standalone repository rooted at this directory and is
the complete project-specific guide. The repository lives directly under the
owner's `~/Source` directory and does not inherit instructions from an enclosing
source repository.

## Repository scope

- **Parquet plugin process checkpoint (ADR-0151, #404):** V2 build selection
  names complete Parquet Plugin Identities. V4 plans/receipts stage a separate
  native package/process for each selected plugin, with generated factories
  compiled by the orchestrator-owned `PRISENA_PLUGIN_ID` input. The default is
  the full `parquet` plugin; `parquet-basic` is a non-shipping Open-only test
  contribution selected only by its development configuration. V1 configs map
  Parquet to the same-named plugin. Other formats keep their existing aggregate
  development Worker. Read `docs/APPLICATION_BUILD_PLAN.md` for current commands
  and real package acceptance; older single-Worker cutover statements below
  remain baseline history. Parquet frontend ownership and focused native GUI
  acceptance are recorded under #406/#410; quantitative release performance
  and distribution gates remain separate.

- **Parquet default-selection checkpoint (#405):** the schema-V5 application
  settings document stores one whole-plugin default for new independent
  Parquet Open/Generate. The host resolves that choice before picker/startup
  work; existing Session, Run and accepted-Job bindings stay producer-scoped.
  Settings presents selected plugins and their five capability groups, with
  unavailable actions disabled and explained. Automated gates are recorded in
  `docs/PARQUET_PLUGIN_REFACTOR.md`; focused native GUI acceptance is recorded
  under #410, with quantitative release performance still outstanding.

- **Parquet frontend ownership checkpoint (#406):** complete Parquet plugins
  select File, Preview, Run Result and Generate presentation, private Query
  decoding, Session data/actions/reads and navigation through the producing
  Plugin Identity. Workbench-owned Window/Tab/Job lifecycles and bounded shared
  Parquet child-evidence state remain. Read `docs/FORMAT_PLUGIN_COMPOSITION.md`
  for the exact implemented seam and #410 acceptance boundary.

- **Accepted next Parquet plugin design:** read
  `docs/decisions/0151-select-complete-format-plugins-with-isolated-processes.md`
  and `docs/PARQUET_PLUGIN_REFACTOR.md` before changing plugin composition,
  capability presentation, default selection, Worker ownership or Run rendering.
  ADR-0151 selects statically compiled complete frontend/backend plugins with
  distinct format/plugin identities, one application-wide process per plugin,
  optional capabilities shown with explicit unavailable explanations, and frozen
  existing Session/Run bindings. The Parquet runtime and focused native gate
  are implemented; [the dated #410 report](docs/research/parquet-plugin-native-acceptance-20260923.md)
  records performance limits. Scope is Parquet plus necessary shared interfaces;
  preserve other formats' internal implementations. The older one-Worker
  baseline below is historical. Resource limits
  remain per plugin; do not add application-wide task concurrency limits.
- This directory is an independent Git repository under `~/Source`.
- Run Git commands from this repository root. Before a commit, verify the root
  with `git rev-parse --show-toplevel`.
- Keep project changes inside this repository unless the user explicitly names
  another source tree.
- The Cargo workspace root is the repository root. Frontend-independent leaf
  crates remain shell-free: `prisena-model` owns shared pure contracts;
  `prisena-capture` owns bounded capture mechanics; the eight format crates own
  format-native evidence/readers; `prisena-query` owns DataFusion execution;
  and `prisena-generator` owns TPC-H rows/writers. Format crates do not call one
  another except the accepted Paimon reuse of the Parquet footer loader.
  `spikes/` stays outside the workspace so an experiment can pin its own graph.
- **Cut-over baseline and build selection:** the Application Worker Cutover (ADR-0144, #322,
  2026-09-20) landed. `prisena-core` and the Tauri package `prisena` have no
  Cargo features; `crates/prisena-core/src/host.rs` is the single Workbench
  host composition, and the static `compatibility-all` kernel, the
  `selected-worker` feature, every `embeddedMigration` provider and every
  per-format Tauri command are gone from the source tree. The host graph is
  `prisena-model`, the Format Plugin contract/host crates and generic
  HTTP/signing/serialization dependencies only; `bun run format-host:check`
  (`scripts/check-host-graph.sh`) rejects every engine, format, Worker-runtime
  and helper package on both macOS targets. The shipped application is that
  host plus one `prisena-default-worker` package. ADR-0148 selects a nonempty
  subset of the eight inspection formats, public Query, and an independent
  subset of six Rust Generator writers through a strict repository-local
  build configuration. ADR-0149 narrows the default product to Parquet
  inspection, Query and the Parquet writer; the other seven formats are under
  development and require an explicit development configuration. DataFusion
  can remain an internal Open dependency
  when public Query is disabled. ORC/Hudi Generate and their C++/JVM helpers
  were retired by ADR-0147. The composition is staged by the Application Build
  Plan (`bun run prisena:dev|build`; the
  `tauri` package script no longer exists). Open, live reads, Query and
  Generate run as Worker Jobs over the private tonic/prost gRPC lanes;
  retained projections are synchronous `project_retained_format_evidence`
  calls; the frontend routes reads by capability class from the live Format
  Capability Directory (ADR-0145) and keeps its Browser Mock branches. The
  host's only remote surface is engine-free S3 discovery
  (`crates/prisena-core/src/remote_discovery.rs`, ADR-0140); object bodies are
  read only by the Worker under delegated source authority. The schema-v3
  Settings document persists all 20 `workerJobs` values with frozen per-Job
  and per-call snapshots and acknowledged admission revisions. Rollback of the
  cutover is an exact source revert plus a rebuilt prior artifact/receipt,
  never an in-process fallback. Dated cutover/variant gate evidence is in
  `docs/FORMAT_PLUGIN_NATIVE_INTERFACE.md` and #323; native WKWebView and
  distribution acceptance remain separate.
- For changes to Worker source/output authority, Sessions, Jobs, Query,
  generation, helpers, failure or teardown, read
  `docs/FORMAT_PLUGIN_NATIVE_INTERFACE.md`. For inventory, package verification,
  lazy start/retry, recognition or availability events, read
  `docs/FORMAT_PLUGIN_STARTUP.md`. For Function/profile registration, live
  Callability, Status Bar recovery, lost File/Run presentation or multi-realm
  state, read `docs/FORMAT_PLUGIN_FRONTEND_INTERFACE.md`.
- For new format contributions, frontend module ownership or generated
  registration, also read ADR-0150 and `docs/FORMAT_PLUGIN_COMPOSITION.md`.
  Parquet's V2 source declaration and typed capability contributions now permit
  multiple Plugin Identities and mandatory Open with optional metadata/data
  Preview, Query and Generate. Generated factories, frontend registration and
  build-plan Function selection share those facts. Additional plugin process
  packaging, defaults and complete private state/adapter migration remain the
  staged ADR-0151 work in `docs/PARQUET_PLUGIN_REFACTOR.md`.
  This is a partially implemented design: V1 Plugin Source Manifests generate
  selection, frontend imports and Open presentation. All eight selected
  formats own File rendering, typed Session-data projection, navigation,
  full Outline and Breadcrumbs through their frontend module. Delta/Hudi own
  retained root/page/raw requests and member read plans, and use the common
  scoped Parquet hydration service independently of standalone Parquet.
  Paimon/Iceberg still use temporary typed adapters over host-owned hydration.
  All six Rust writers have generated, independently selected Generator option
  contributions. Shared typed state/actions and inactive Generator draft slots,
  remaining policy switches, native/Browser Mock adapters and private-child
  composition still require migration. Thirteen selected-bundle profiles cover
  default and development variants; they are not native acceptance.
  Do not describe the complete extension interface or final composition proof
  as implemented; V4 package receipts cover the process-selection slice only.
  Preserve the existing native authority/lifetime contracts and
  Parquet default while following its staged migration and acceptance gates.
- For Application Build Plan/cache/receipt/staging work, read ADR-0144, ADR-0148, ADR-0149 and
  `docs/APPLICATION_BUILD_PLAN.md`.
  `docs/FORMAT_PLUGIN_BUILDS.md`, `docs/FORMAT_PLUGIN_MIGRATION.md` and
  `docs/FORMAT_PLUGIN_CAPABILITIES.md` are archived historical inputs: their
  selection flags, two cohorts, per-format cutovers, `embeddedMigration`,
  `available/notSelected` and selected-vs-all timing gates no longer exist in
  the source tree and are not target instructions. Reuse only their
  explicitly retained source-manifest, cache,
  receipt/report, staging, Function-identity and format-native evidence facts.
- The root workspace dependency policy selects the published crates.io
  DataFusion `54.1.0` release, and engine-facing crates inherit it. The
  workspace `Cargo.lock` at the repository root fixes the
  exact resolved application graph for all workspace crates and `src-tauri`.
  Do not replace this dependency with a local path or Git revision without an
  explicit dependency-policy decision.
- ADR-0090 retains the checked Arrow Avro base at
  `279ffeceeae212a9d795b1a61cf1b20c5da65001` in `third_party/arrow-avro` with
  narrowly audited Header/Block sync-fragment fixes. Preserve its stored-size,
  decompression and sync-validation bounds, and terminate core's reader after
  its first error. This source is distinct from the unrelated crates.io
  `arrow-avro` dependency. Source changes require the vendored verifier and the
  focused checked-reader plus Worker Query gates.
- ADR-0022 originally accepted published `paimon` and `paimon-datafusion`
  `0.3`; remote Paimon now pins both to immutable community revision
  `403a2b2e9bfc4ea66cd7e633619f1460efd18bc8` (versioned `0.4.0`) for its
  caller-owned Operator and catalog-free resolved-Table interfaces. DataFusion
  remains `54.1.0`, and the crates keep their default features. The slice
  specified in `docs/PAIMON_TABLE_TARGET.md` is implemented
  behind `crates/prisena-paimon/src/lib.rs` and `src/components/paimon/`. Adoption
  remains conditional: those crates follow manifest-supplied file paths without
  confinement, so no release may claim Paimon support without the open-time
  containment gate, which is implemented and exercised by the adversarial
  fixtures under `test-data/paimon/`. Prisena additionally constructs no REST
  catalog, no REST environment, and no Paimon-owned cloud FileIO; the remote
  FileIO wraps only the Default Format Worker's contained, read-only Operator.
  It calls no vector-search, hybrid-search, full-text, or index-build builder.
- ADR-0082 adds Iceberg, Delta Lake, and Hudi as three static sibling table-
  format modules at the existing Session seam. ADR-0083 and ADR-0084 pin exact
  unreleased upstream Delta and Iceberg revisions; ADR-0085/ADR-0086 govern the
  audited vendored Hudi snapshot and its admitted exact-Instant slice. Treat
  those dependency identities and patches as indivisible policy decisions.
  None authorizes a runtime format registry, catalog/default credential chain,
  or a universal Snapshot/Manifest/File-Slice DTO.
- The application currently targets macOS only.
- Do not commit or push unless the user explicitly requests it.

## Agent skills

### Issue tracker

Issues and PRDs are tracked in GitHub Issues for `prisena/prisena`. See `docs/agents/issue-tracker.md`.

### Triage labels

Use the five canonical triage labels with their default names. See `docs/agents/triage-labels.md`.

### Domain docs

Use a single-context layout with `CONTEXT.md` at the repository root and architecture decisions under `docs/decisions/`. See `docs/agents/domain.md`.

## Product scope

Prisena is a macOS data engineering application. The current supported format
is Parquet, with inspection, read-only SQL and Parquet test-data generation in
`build-configs/default.json`. ORC, Avro, CSV, Paimon, Iceberg, Delta Lake and Hudi
are under development and disabled by default. Native and ordinary browser
builds must use the same default selection. Keep other formats' source,
contracts, fixtures and regression tests; full-workspace checks and the
implementation/acceptance history below cover development capabilities, not
the default product's support claim. ADR-0149 records this scope change.

For Generator Activity, output authority, cancellation/publication or
generated-output verification, read `docs/DATA_GENERATOR.md` and
ADR-0147/ADR-0091/ADR-0089. ADR-0088 records the audited Hudi file-URI conversion patch.
Generation creates only new local output trees; existing Session providers,
SQL, remote transports and opened tables remain read-only.

The current supported product claim is a local, multi-Session inspection
application under development. The locked frontend/Rust/build/Clippy gates and
the required-size light/dark four-Panel-Alignment Browser Mock matrix pass for the working-tree
Iceberg/Delta/Hudi routes; Browser Mock remains presentation evidence only. Native
file selection plus the
pre-ADR-0018 Tauri GUI workflow received manual acceptance on 2026-08-04; the
File/Run Tab lifecycle requires a separate native manual recheck. ADR-0050
through ADR-0052's product-critical Open-time Structure Snapshot, immutable
format-native arenas, Open Attempt lifecycle, and versioned admission policy
slice is implemented behind those automated gates. Paimon Deep Inspection
Phase 0 and Phase 1 are also implemented in the working tree: Open Budget V2,
Run Evidence V1, Physical Detail V1, Remote Read V2, exact namespaced capture
and closure accounting, exhaustive capability contracts, and one immutable
Current Revision Account are wired from the Rust arena through strict frontend
decoding and routes. The complete required-size Browser Mock and native
WKWebView gates remain pending; History/Revision Change, an available same-pass
Query Scan Account, and Physical Artifact Detail are not implemented. The ADR
status sections retain the larger representation, cancellation, parallelism,
settings, and diagnostic acceptance work. The following File/Run, Tool, and
Paimon lifecycle still needs that recheck; it does not override the dated
Iceberg/Delta/Hudi local debug-bundle native functional pass recorded below:

1. Open zero or one user-authorized local-directory Workspace Root in each
   native Window through the native folder picker. Selecting a path already
   owned by another Window focuses that owner; selecting a new path from an
   occupied Window opens a new Window rather than appending or replacing.
   Discover
   directories, `.parquet` / `.pq`, `.orc`, `.avro`, and `.csv` candidates;
   Paimon, Delta, and Hudi table-directory candidates; and explicit Iceberg
   metadata-JSON candidates through bounded, lazy pages addressed only by opaque Root,
   Entry, and Cursor references.
2. Open local Parquet, ORC, Avro OCF, or `csv-standard-v1` files as independent, revision-bound
   Inspection Sessions and File Tabs. Picker-open adds a File Tab; ordinary
   Explorer activation focuses an already-open exact Revision or opens it;
   explicit fresh actions always create a new Session and File Tab.
3. Open a local Apache Paimon table directory as one revision-bound Table
   Format Target, through an explicit picker in the Open menu or by activating
   a table directory the Explorer discovered. Opening
   binds the latest `main`-branch snapshot and decodes each artifact once for
   the retained structural walk, which both enforces open-time containment and
   produces one Current Revision Account with Snapshot/Schema roots, Manifest
   occurrence/shared-artifact/entry/data-identity layers, exact
   active/inactive/conflict membership, typed partition/bucket/layout,
   changelog, Index, DV, statistics, and provider cross-check evidence. Before
   publication, the exact pinned provider separately enumerates its complete
   live-read path inventory. A
   Parquet-backed data file nests the same Row Group, Column Chunk, and Page
   routes used for a standalone Parquet file. ORC- and Avro-backed active data
   files retain their native Stripe/Stream or Header/Block hierarchy and reuse
   matching Preview and Introspect commands through the walk-minted File Reference.
   Open Iceberg, Delta, and Hudi through three separate sibling adapters:
   Iceberg binds an explicitly authorized metadata JSON to one exact Snapshot;
   Delta binds one exact Log Version; Hudi binds one completed Timeline
   Instant. Each owns its own retained account, bounded paging, opaque member
   references, capability outcomes, and exact-revision Query provider while
   reusing the Account Grid and admitted file-format child routes.
4. Navigate each File Tab in place through format-native structure and Query with a
   Structural Breadcrumb. Inspect Parquet footer, schema, Row Groups, and Column
   Chunks down to physical Pages through format-native routes without creating
   route-level Tabs. Every Parquet structure route may request an independently
   paged current-data preview that remains File-Tab-owned but is projected in
   the movable Preview Tool View without creating a Query Run or Plan.
   ADR-0045 keeps a physical Page as one Editor Route with peer Preview data and
   Introspect actions. Page selection performs no Page Detail I/O; the exact
   Introspect click starts one bounded, replaceable Page Detail request and
   expands its structural evidence inline beneath the Page summary. Matching
   decoded physical positions appear in the contextual Physical entries Tool
   beside Preview. Stored payload is the Page's one typed Editor child and
   re-presents the already-retained 64-byte sample without additional I/O.
   ORC Stream Introspect uses the same presentation boundary: structural
   identity, sample status, and index/Bloom counts stay inline, while exact
   compression chunks or the one uncompressed extent appear as the ORC-native
   Physical entries variant in the Bottom Panel. Avro Block Detail remains
   inline and has no Physical entries variant. ORC Stream and Avro Block
   Stored payload are direct typed Editor children that re-present only their
   matching retained samples. None of this Live evidence is multiplied into
   Open-time structure.
5. Create one immutable Run Tab for every successful query and navigate that
   Tab in place through Summary, Plans, Results, and Arrow. Later Runs never
   rewrite older open Run Tabs.
6. Arrange Pane-local File and Run Tabs in a recursive directional Split Tree.
   A Tab may move into an existing Pane or create a Pane above, below, left, or
   right of any target Pane; every nested Split is independently resizable.
   Moving a Tab performs no native reread, and an empty Pane contracts.
7. Open Latest Revision as a new Session and File Tab for the stored canonical
   path. Copy a SQL draft and newly validated File route, but never copy the
   Latest Run or revision-scoped Node References.
8. When public Query is compiled, register each Session's unchanged path or
   exact bound table provider in DataFusion as the fixed read-only table
   `data`. Execute Query as a Worker Job under the frozen accepted policy,
   allowing at most one unfinished Query per Session and keeping each Session's
   Latest successful Run independent.
9. Display engine-native Plan Artifacts through typed Map/Profile projections
   and authoritative Raw evidence, plus one active Run Tab's bounded Results in
   the Run Result Tool View and bounded Arrow batch summaries.

ADR-0034's later presentation-only Tool Dock Layout is implemented. ADR-0045
restores six fixed Tool Views: reset puts Explorer in Primary
Sidebar, the single active-Tab Outline in Secondary Sidebar, and the contextual
Evidence, Preview, Physical entries, and Run Result Views in Bottom Panel order, with the Bottom
Panel justified across both Sidebars and the Editor by default. Customize Layout exposes the four presentation-only
Panel Alignments (Left, Center, Right, and Justify) without moving Editor Tabs
or Tool Views. A File Tab admits Evidence plus Preview with Evidence active by
default; matching Page Detail additionally admits Physical entries after
explicit Introspect, while a Run Tab admits only Run Result. ADR-0035's
implemented refinement makes region toggles local, preserves an explicit empty
region as a drop target, keeps only Explorer in Activity Bar, makes Outline a
complete bounded/lazy/default-collapsed address tree, moves the single Plan
Inspector projection into Outline, and aligns Breadcrumb presentation to
Code-OSS 1.132 without changing typed Routes. ADR-0034's pure/frontend/build
and Browser Mock gates pass. ADR-0035's own fresh automated/build and required-size
light/dark Browser Mock reacceptance also passed on 2026-08-08. The separate WKWebView/macOS
pointer, title-drag, and real source/Session lifecycle acceptance remains
pending; browser evidence does not satisfy it. ADR-0040 records the contextual
View split; its 404-test frontend gate, production build, and focused plus
required-size light/dark Browser Mock gates passed 2026-08-11. Native
WKWebView/macOS acceptance remains pending; browser evidence does not satisfy
it. ADR-0041's bounded Page Detail and scope-specific Preview columns pass 423
frontend tests, 71 locked Rust workspace tests, the production build, rustfmt,
Clippy, and focused light/dark Browser Mock interaction checks; its new native
command and WKWebView presentation still require native acceptance.
ADR-0043 historically accepted a sixth fixed Physical entries View, explicit-activation-only
Page Detail loading, one non-persisted Preview/Physical-entries metadata-rail
preference, and an in-process viewer for the retained 64-byte binary sample;
its implementation, 435 frontend tests with 2,457 assertions, 71 locked Rust
workspace tests, production build, rustfmt, workspace all-target Clippy with
warnings denied, and focused Browser Mock checks passed on 2026-08-12. The
complete required-size light/dark four-Panel-Alignment matrix and native
WKWebView acceptance remained pending when ADR-0044 superseded that Tool
placement.
ADR-0044 then historically superseded ADR-0043's sixth Tool placement with Page Introspect,
restored ADR-0040's five fixed Tool identities, kept Page Overview free of
Page Detail I/O, and moved the 64-byte viewer to the typed
`Page > Introspect > Stored payload` Editor hierarchy without new I/O. Its
implementation passed 438 frontend tests across 44 files with 2,472 `expect()`
calls, 71 locked Rust workspace tests, the production build, rustfmt, and
workspace all-target
Clippy with warnings denied. A focused 1280×720 DPR-1 Browser Mock smoke passed
the Page/Introspect/Stored-payload path with a clean console; the complete
required-size light/dark four-Panel-Alignment matrix and native WKWebView acceptance
remain pending. ADR-0043's dated gate remains historical evidence only.
ADR-0045 supersedes ADR-0044's Editor-route placement while preserving its
explicit load and bounded-evidence decisions. Introspect now keeps the ordinary
Page Route, expands structural Page Detail inline without its decoded table,
and reveals Physical entries as the contextual Tool immediately after Preview.
Stored payload is addressed directly as `Page > Stored payload`. Its working-tree
implementation passes 455 frontend tests across 47 files with 2,608 `expect()`
calls, 71 locked Rust workspace tests, the production frontend build, rustfmt
check, and workspace all-target Clippy with warnings denied. A focused 1280×720
Browser Mock passes the unchanged
Page Breadcrumb, inline Detail, active Physical entries peer Tool and loading
state, vertical scope hierarchy, rail-local provenance, compact physical-value
ordinal hover detail that distinguishes occurrence order from a Dictionary
index or byte offset, region-local rail restore with focus handoff and compact Sidebar
presentation, and shared Preview/Physical rail width plus table metadata-column controls, Physical
dismissal without losing Preview or Page Route, direct Stored-payload child,
focus return, no-overflow, and clean-console checks. The
complete required-size light/dark four-Panel-Alignment matrix and native
WKWebView acceptance remain pending; ADR-0044's focused Browser Mock result is
historical evidence only.
ADR-0046 removes the Bottom Panel's fixed state-level height ceiling without
allowing rendered geometry outside the current viewport. Normal bottom resize
keeps a 35px Editor restore strip; explicit Maximize is available from Left,
Center, Right, and Justify and temporarily occludes Primary Sidebar, Secondary
Sidebar, Activity rail, and Editor across the Workbench content surface.
Requested visibility, sizes, placement, active Tool, and Alignment remain
unchanged for Restore. This is a deliberate user-prioritized deviation from
Code-OSS 1.132's Center-only top/bottom maximize rule. The final frontend gate
passes 457 tests across 47 files with 2,641 `expect()` calls and the production
build. A focused 1280×720 Browser Mock drags the Panel from 220px to 620px,
leaves the 35px restore strip, maximizes it to 661px inside the 663px Workbench
content row, restores 220px, and reports zero console errors. The complete
required-size matrix and native WKWebView acceptance remain pending.

Paimon catalogs, writes to an opened table, branch and tag selection,
historical snapshots, snapshot-history browsing, Revision Change, an available
same-pass Query Scan Account, and table/index payload-level Physical Artifact
Detail are out of scope for this slice. Active ORC- and Avro-backed Paimon data
files now retain format-native structure and support drill-in, Preview,
Introspect where applicable, and independent Target Open. Directory datasets built from loose files, a third
visible Pane, saved Session or Run history, semantic Comparison,
distribution signing/notarization, and Workspace/layout/Session persistence remain out of scope
until a recorded product decision adds them.

ADR-0053 through ADR-0056 and `docs/S3_REMOTE_READING.md` record and govern the
implemented-but-not-release-accepted slice for named Connections, non-secret
Connection/Mount settings, native Keychain credentials, one path per native
Window, direct read-only S3-compatible Parquet/ORC/Avro/CSV access, and the
contained Paimon, Iceberg, Delta, and Hudi adapters. The native
`application_settings` owner now covers first run, missing
directory creation, one lifetime lock, explicit second-process state,
owner-only directory/lock modes, no-follow descriptor-relative fixed-child
access, lock/mirror-symlink rejection, regular-file checks, and the pre-parse
8 MiB mirror bound. It also strictly parses and retains typed V1 Connection,
Mounted Root, and tombstone records; classifies mirrors as ready,
recovery-required, unsupported-version, or damaged; and validates the frozen
field grammars, identities, references, and 256/32/1,024/256 limits. The first
internal cleanup-reconciliation mutation now exercises optimistic concurrency
and an atomic backup-then-primary current-mirror commit; an indeterminate
post-commit failure freezes that settings owner until disk reload. Explicit
recovery restores the same revision from the backup and quarantines an
unreadable primary after verifying that its identity has not changed. Typed
create/presentation/access/delete Connection and create/update/forget Mount
mutations now use the same validated atomic boundary and retain cleanup/
deletion obligations. A Tauri-composed `ConnectionAuthority` now
owns native random Connection/Revision/Binding/Mount identities, sorted safe
unchecked projections, document/Connection revision gates, the non-secret
mutation workflow, and the pre-commit Keychain-static handoff stop. It also
resolves only the exact accepted anonymous, environment-only, and named shared
static-profile Sources into a fresh zeroizing Credential Generation for every
Check or new lease; environment/profile never fall back to each other, to the
Reqsign default chain, or to HTTP/command providers. Its non-serializable
revision-bound Access Lease and process-local revocation gates already reject
revoked requests and late completions while allowing an existing Revision to
survive an edit until explicit revocation. The shell now composes an owner-
Window AppKit sheet, exact device-local Keychain operations, staged static-
credential commit/compensation, deferred final-lease cleanup, and the safe
Connection command set. A native Window directory now owns one isolated
Workbench per trusted WebviewWindow label, enforces zero/one path ownership,
focuses an existing path owner or creates a new Window, and shares one
process-wide Worker registry. The Worker schedules Jobs and admits retained
Sessions across those Windows under its frozen policies.
Connections is a peer Activity with inline
management, optional bounded Bucket Discovery, manual Mount, exact-Revision
AWS HeadBucket region resolution that persists only a fixed result, and
committed remote Root binding. The concrete guarded S3 transport composes a remote
Parquet Session through the ordinary Root/Session seam with a complete retained
structure arena, guarded Preview/Page Detail, a private DataFusion reader
factory, safe source/read summaries, typed failures, and a shared bounded
revision-keyed range cache. Remote Paimon recognizes a table directory on
demand, freezes positive Object Revisions plus negative absence observations,
retains Manifest plus Parquet/ORC/Avro child structure, rebuilds one pinned provider for
each fresh-budget Query, and rejects unknown objects and every mutation method.
Iceberg starts only from an explicit metadata JSON; Delta starts from a bounded
`_delta_log` recognition; Hudi starts from a bounded `.hoodie` recognition.
The Worker adapters freeze their exact positive Object Revisions and required
negative absence observations. The Host retains the delegated source binding;
ConnectionAuthority reacquires a fresh credential Generation from that exact
Connection Revision and Mount binding for later Query or Open Latest, which
the Worker validates before reading.
The deterministic injected-transport matrices exercise these paths. The exact
pinned arm64 Silo lane passed all three adapters on 2026-08-30, including
SigV4/request-signed discovery, format Query/Open Latest, endpoint stop,
restart recovery, and ownership-labelled cleanup. A rebuilt ad-hoc debug bundle
separately passed the local Iceberg/Delta/Hudi native functional matrix on the
same date: native pickers, exact revision pages, Outline/Breadcrumb, member
drill-in/Preview, Query/Run, Open Latest, focus, and Bottom Panel
maximize/restore. Computer Use full-state capture still emits three AppKit
negative-geometry fault pairs even for a minimal static-HTML Tauri shell, so no
clean unified-log claim or unproved workaround follows from that pass. No signed
credential, notarized artifact, or shipping-exclusion pass has been accepted.
The frontend polls the coalesced native Open Attempt at no more than 4 Hz,
rejects stale request identities, renders exact phases/counters without a
percentage or ETA, and exposes cancellation in a non-modal Editor status
surface while keeping existing Tabs mounted. Remote Open Latest reacquires a fresh credential
Generation through the source Session's exact still-live Connection Revision
and Mount binding; it cannot reuse the old Generation or adopt current mutable
registry state. A focused freshly rebuilt debug-bundle smoke was manually
accepted on 2026-08-17 for peer Connections Activity, inline non-secret drafts,
roving focus, real native Window creation/closure, per-Window draft isolation,
one local path per Window, and existing-owner focus. It exercised neither a
remote Mount nor Keychain/static credential handoff and is not distribution
acceptance. A subsequent real Silo-backed remote Parquet smoke exposed and
repaired a production-only Query white screen and missing SQL highlighting/
completion caused by linked-worktree module identities for CodeMirror state,
view, and language; Vite now explicitly deduplicates those singleton extension
owners. The configuration regression test and production Browser loop pass
with 58 highlighted tokens, automatic `SEL` completion candidates, and no new
chunk error. The rebuilt native WKWebView renders Query without a console error,
and the owner confirmed syntax colors, completion hints, one successful
immutable remote Run, and the endpoint-stop retained-structure/typed-failure
matrix. Remote PK merge, deletion-vector, schema-evolution, and ORC Query pass
the deterministic injected-Operator matrix; broader provider/adversarial,
properly signed/entitled credential UX, and signed/notarized artifact gates
remain incomplete.
The real ignored Keychain round trip currently fails `SecItemAdd` with
`MissingEntitlement` because the debug bundle is linker ad-hoc signed, has no
TeamIdentifier or entitlements, and binds neither Info.plist nor a distribution
identity. Static save therefore remains intentionally unavailable until a real
Apple signing identity exists. The native mutation now maps this failure to a
stable safe code, and the Connections Activity retains, focuses, and displays
the error after refreshing the unchanged registry instead of clearing it.
Treat the current application as local-only until the signed credential,
notarized artifact, and shipping-exclusion gates pass; the local debug-bundle format
matrix does not authorize a remote or distribution claim. Never infer current
remote capability from the accepted design or Browser Mock.
A fresh 2026-08-24 Silo rerun did not reach container creation because the
public `gh attestation verify` step timed out three times. The script now
bounds attestation, pull, and manifest network calls; the interrupted/failed
run left no ownership-labelled container or volume. This is an unpassed
external release gate, not a remote-format regression or a successful rerun.
On 2026-08-30 the same exact index and reviewed arm64 child subsequently passed
the expanded Parquet/Paimon/Iceberg/Delta/Hudi controller, endpoint-stop lane,
and post-restart rerun; cleanup again left no labelled container or volume.
This Silo run itself closes only the compatible Silo gate; the separate debug
native functional pass above still does not close distribution acceptance.

Never describe the repository as production-ready or as an official Apache
project. Keep current limitations visible in user and developer documentation.

## Module map and seams

Use these terms consistently in architecture work: **module**, **interface**,
**implementation**, **seam**, and **adapter**.

| Module | Interface or seam | Responsibility |
| --- | --- | --- |
| Workspace state | Workspace bindings/actions in `src/types.ts` and the reducer under `src/workbench/` | Own the one open Root's generation/lazy entry pages, Tab and Session collections, recursive Split Tree, Pane-local Tab order/activation, and stale-completion guards |
| Tool Dock Layout | `createWorkbenchLayout`, `transitionWorkbenchLayout`, and `projectWorkbenchLayout(state, viewport, availableViewIds)` under `src/workbenchLayout/`, fed by `projectActiveTabTools` in `src/components/workbench/activeTabTools.ts` | Own six fixed Tool Views' placement/order, region/View visibility and collapse/active state, Bottom Panel position/alignment, generic contextual filtering/effective-active projection, explicit empty-region projection, requested/effective dimensions, responsive suppression, transient maximize/occlusion, and reset defaults; never own active-Tab policy, Workspace, Editor subroutes, or evidence state |
| Workbench Tab state | Discriminated File/Run/generation/opening Tab bindings and reducer state under `src/workbench/` | Let a File Tab own one mutable File-or-Query Route, including a physical Page and its direct Stored payload child, plus one replaceable route-local Preview slot; let a Run Tab own one immutable successful Run snapshot and mutable Run Route; let a generation Tab (ADR-0092) own one Session-less copy of a generation snapshot that follows the live job only while it runs |
| Opening Tab state | Correlation-bound `opening` Tab and source Open transitions under `src/workbench/` (ADR-0116) | Own the pending source's Tab placement, progress projection, cancellability and failure surface without a Session; replace that exact moved/reordered slot on successful publication, release the placeholder on every terminal path, and remove canceled Tabs only after native drain. Carry name, path, remoteness and a replayable origin as request-time display hints, never derived from progress. Display requested local metadata bytes separately from received remote bytes; only the latter supports average download speed |
| Inspection Session state | Session-scoped `InspectorData`, UI state, and actions | Own one Revision, bounded metadata evidence, SQL draft, Latest Run pointer, and native lifetime until its final File/Run Tab closes |
| Source adapter | `inspectorApi` in `src/api/index.ts`, with strict format decoders under `src/api/` | Normalize either Tauri command payloads or browser mock payloads |
| Native Workspace Root registry | `crates/prisena-core/src/workspace_root.rs` | Own one authorized local-directory or prepared S3 Mount Root per native Window, bounded lazy enumeration, opaque references, generation invalidation of subsequent discovery, candidate activation guarded **at acceptance**, and discovery-only removal. ADR-0117 makes the wait between acceptance and capture unbounded, so an accepted request carries its own native source grant and is no longer re-checked against the Root's generation; refreshing or removing a Root affects later discovery, not a request already accepted |
| Workbench host | The `Workbench`, `FormatWorkerRegistry` and `ProcessWorkbenchRuntime` in `crates/prisena-core/src/host.rs`, the single host composition since the Application Worker Cutover | Own Window-scoped opaque Host Session Handles, safe Worker Presentation Bindings, bounded Session Presentation Records, atomic decoded-result attachment, File/Run reference counts, epoch-loss state and background release. Worker adapters own native Session identities, arenas, providers, Retained Accounts and Open Budget enforcement; the host performs no structure or cross-Worker resource admission |
| Native capture lifecycle | `CaptureRuntime` in `crates/prisena-capture` | Freeze Open Budget V2, bound namespaced reservations/source readers/blocking work, expose constant-size progress, make accepted cancellation wait for drain, transact optional sections without displacing required capture, and require independent fallible Current-arena plus whole-Session remeasurement before sealing the common account and one closed Paimon/Iceberg/Delta/Hudi resource vector without learning format routes |
| Native Parquet inspection | The `prisena-parquet` module interface, reached from the Default Format Worker's Parquet adapter after it resolves a Session and optional File Reference | Capture one immutable footer/Schema/Row Group/Column Chunk/physical-Page arena at Open, project structure without source I/O, qualify Page-row evidence, and keep Preview and bounded Page Detail as explicitly validated live reads |
| Native Paimon table inspection | The `prisena-paimon` module interface, reached through the Default Format Worker's matching Session adapter | Select one Snapshot and its exact referenced Schema; build one immutable Current Revision arena with occurrence/artifact/entry/data-identity layers, exact membership, typed layout/changelog/index/DV/provider evidence, and bounded retained values; let the Worker adapter compose admitted active Parquet, ORC, and Avro child arenas; mint namespace-specific identity, artifact, and File References; and keep format-native Preview/Introspect/query as live reads. Existing Manifest operations are thin projections over this arena |
| Native Iceberg table inspection | The `prisena-iceberg` module interface, reached through the Default Format Worker's matching Session adapter | Bind an explicit metadata authority to one exact v1/v2 Snapshot, retain and audit the metadata/Manifest/data/delete inventory, mint admitted Parquet/ORC/Avro member references, and construct the exact static DataFusion provider from caller-owned local or contained storage. Catalog lookup, refresh, v3, encryption, and Puffin DV stay typed terminal outcomes |
| Native Delta table inspection | The `prisena-delta` module interface, reached through the Default Format Worker's matching Session adapter | Reconcile one exact Bound Version from log/checkpoint/sidecar actions, retain protocol/metadata/action/data/CDF/DV evidence and member references, and expose only the exact `DeltaScanNext` provider over caller-owned mutation-denying storage. Catalog-managed authority and unsupported reader features fail closed |
| Native Hudi table inspection | The `prisena-hudi` module interface, reached through the Default Format Worker's matching Session adapter | Select one completed Timeline Instant, retain Timeline/File Group/File Slice/log/capability evidence, mint admitted active-base references, and construct the exact admitted COW/MOR provider over caller-owned mutation-denying storage. Unsupported table versions and unproved MDT/LSM/native-index paths remain explicit |
| Offline generation | `prisena-generator`, composed by the selected Default Format Worker adapters and reached through the generic `dispatch_format_generation` Job (ADR-0146) | Own TPC-H rows and six build-selectable Rust writers; the Worker owns Window-scoped output authority, bounded Job scheduling, cancellation/drain and exclusive complete-batch publication; published targets enter normal Open through opaque results |
| Native command façade | The 58 generic entries in the `tauri::generate_handler!` list in `src-tauri/src/host.rs` | Derive Window-local ownership from the invoking WebviewWindow, expose the generic Job/Session/generation, Workspace, discovery, Settings/Connection and Window lifecycle commands, and own native pickers/credential presentation; hold no per-format command, format writer, inspection, evidence, execution, or object-body S3 transport implementation |
| Native Query orchestration | `dispatch_format_query` on the host plus the Default Format Worker's DataFusion seam in `crates/prisena-default-worker/src/query_engine.rs` | The host dispatches a Session-bound Query Job to its Inspection owner; the Worker owns read-only SQL policy, frozen engine settings, source preparation and the bounded Run envelope when public Query is selected |
| Native Execution Run | `execute_datafusion_run` in `crates/prisena-query/src/lib.rs`, reached only from the Default Format Worker | Own planning, the exact executed physical Plan, complete drain, bounded Plan evidence, results, and Arrow summaries |
| Presentation | `src/components/`, with the shared grammar in `src/components/primitives/AccountGridPage.tsx` | Render every ordinary File and Run middle page as an Account Grid with typed identity, coverage, provenance, bounded collections, and source boundary; keep Query and Plan as the two intentional full-bleed exceptions and never invent evidence |
| Physical Introspect presentation | Parquet/ORC leaf projections plus `activeTabTools` and `PhysicalEntriesToolView` | Admit matching Detail only from explicit Introspect; keep structural evidence inline; project the discriminated Parquet decoded-position or ORC storage-framing variant in Physical entries; keep Page/Stream Stored payload as a direct typed Editor child with no additional I/O. Avro Detail stays inline and CSV has no Introspect subject |
| Plan presentation | `PlanPane`, `PlanInspectorProjectionContext`, and `SharedTabOutline` | Render supported Map/Profile/Raw views while retaining native Plan semantics; publish only transient selected-node IDs and resolve the single Plan Inspector against immutable Run evidence in Outline |
| Paimon structure presentation | `PaimonStructureViews` and `PaimonCurrentRevisionViews` under `src/components/paimon/`, fed by strict `src/api/paimonDecode.ts` normalization | Render the Current Revision Evidence Spine and bounded layout/partition/bucket/changelog/index/DV/account routes plus Snapshot/Schema/Manifest/Data-file projections; keep the default-collapsed Outline's lazy retained-page lane independent from the Editor route page; reuse the Parquet Row Group/Column Chunk/Page View Modules for the only nested File Reference drill-in instead of reimplementing them |
| Iceberg/Delta/Hudi structure presentation | `IcebergStructureViews`, `DeltaStructureViews`, and `HudiStructureViews` under their format directories, fed by separate strict decoders | Render each format's bound revision and native account pages through the Account Grid while preserving distinct Snapshot/Manifest, Log Action, and Timeline/File Slice vocabularies; reuse admitted physical child routes without introducing a universal table-structure DTO |
| Theme and language | `src/theme/` and `src/i18n/` | Own semantic appearance and static UI copy |

Keep interfaces small and put complexity behind them. The accepted remote
slice follows ADR-0053 through ADR-0056: local and S3 are source forms for
the Worker-owned format adapters, concrete settings/Keychain ownership stays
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
  Keychain and bounded presentation state. The selected Rust Worker owns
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
  cache limits in runtime must come from that value. Remote Paimon optional
  closure work is transactional, required final-freeze work owns a real ledger
  and scheduler reserve, and retained accounting includes sorted positive and
  negative records plus closure/object-set owner and the retained source/
  Connection binding. Credentials and process cache are not Session retention.
- Every remote object read first binds a non-null Version ID or the explicitly
  weaker ETag-conditioned observation. Version reads carry `versionId`; the
  ETag tier carries `If-Match`; missing guards, ignored ranges/conditions,
  identity drift, redirects, full-object fallback, out-of-prefix keys, and
  writes fail closed under the frozen operation budget.
- Remote Paimon may run only through the caller-injected, table-rooted,
  revision-guarded, read-only Operator supplied by its Worker source adapter.
  Open freezes every
  admitted positive Object Revision and negative absence observation; later
  Preview/Query operators may read only that closure with a fresh purpose
  budget. Do not enable Paimon `storage-s3`, add a second signer, stage complete
  objects, or treat the still-open provider/native/artifact gates as passed.
- Remote Iceberg, Delta, and Hudi likewise receive only their caller-owned,
  revision-aware read seam from their Worker source adapters; the leaf modules
  receive no
  `AccessLease`, credential, bucket, endpoint, catalog, signer, or arbitrary
  object-key authority. Each Open freezes its complete admitted positive and
  negative closure, and every mutation or unknown read fails closed.
- The exact digest-pinned Silo image and its bundled clients are external
  test-only infrastructure. They may appear only in the explicit integration
  lane and must never become a normal/build dependency, Tauri resource,
  sidecar, application byte marker, or release input.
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
  drift at a binding root rejects Open; a damaged Paimon artifact or active
  child may instead retain an explicit unavailable/conflict outcome and disable
  Query only according to ADR-0050.
- The generic `pick_local_open_source` picker accepts recognized selected
  standalone files, Paimon/Delta/Hudi table directories, and an explicit
  Iceberg metadata JSON under its authorized table root. Explorer activation
  can introduce only recognized entries under its opaque Root. Opening,
  Reopen, close and optional Query use the generic source, Session and Worker
  Job commands, never per-format Tauri commands. A private table child reader
  does not grant a standalone Open target in an unselected build.
- The table-format seam sits at the Session, not at a runtime registry or one
  universal per-command
  structure interface: the Session registry and its protocol — open, close,
  Revision validation, refresh, bounded paging, the preview envelope, and
  containment — is the one shared deep module, while format-native evidence
  (Parquet metadata, Paimon/Iceberg Manifests, Delta Actions, Hudi Timeline and
  File Slices) stays format-native behind it. Do not
  introduce a universal structure-node command.
- One Paimon Session owns exactly one immutable Current Revision arena.
  Occurrence, shared Artifact, entry occurrence, native data identity, pure
  identity reference, Paimon Artifact Reference, and File Reference are
  separate namespaces. Paimon Current Revision and Account Page requests use
  `project_retained_format_evidence` as bounded zero-I/O projections; the older
  Manifest operations remain thin projections and must not rebuild or retain a
  second semantic copy.
- Paimon Active-file membership uses the exact pinned DELETE-set semantics and
  preserves `active`, `inactive`, and intrinsic `conflict` independently from
  provider agreement, containment, and child capability. Only an admitted
  active physical child may receive a File Reference. Typed partition/bucket,
  changelog, Index, DV, statistics, and bounded raw evidence remain provenance-
  labelled and never imply logical rows, compaction lineage, or index use.
- Every successful Query returns one `queryScanAccountAvailability`. At the
  current dependency pin, a Parquet-target Run is `noPaimonScan`, while every
  Paimon-bound Run is conservatively
  `notImplemented/samePassObserverUnavailable`. Do not parse Plan text, replan,
  or invent a same-pass Account. `available` and `notRetained` remain dormant
  contract states until their accepted owners are implemented.
- A Session carries one closed target kind: `parquetFile`, `orcFile`,
  `avroFile`, `csvFile`, `paimonTable`, `icebergTable`, `deltaTable`, or
  `hudiTable`.
  `FileOverview`, `FileRoute`, `InspectorData`, and `InspectorActions` are
  unions discriminated by that kind, not one shape widened with optional
  fields. The frontend switches on the discriminator and must never infer a
  target's kind from which fields happen to be present; `src/api/` normalizers
  reject an unknown target kind exactly as they reject an unknown entry kind.
- A File Reference is an opaque, process-local reference to one physical file
  inside a Session. For a standalone Parquet Session, an absent reference
  means the Session's own file. For a table Session, a File Reference can be
  minted only by that exact retained arena for an admitted physical member;
  retained Row Group/Column Chunk/Page projections and live Preview/Page Detail
  Job requests accept it as one optional parameter and reuse their Parquet
  implementation for Parquet members, so containment on drill-in is structural rather than a rule to
  remember. A reference that did not come from the validated walk must be
  rejected, and that rejection must stay tested.
- Level navigation nests rather than replaces: stepping from a Paimon table's
  data file into its Row Groups, Column Chunks, or Pages keeps the Route
  pointing at that table's data file (the Paimon route's `within` field
  carries the nested Parquet route) instead of quietly becoming a claim about
  a standalone file. A data file may also be opened as its own standalone
  Parquet Target through a generic Worker Open Job only when standalone
  Parquet is selected; it accepts only a walk-minted File Reference. The
  standalone Target and the file reached inside the table are distinct
  Inspection Targets with independent Sessions
  and no asserted relationship.
- A File Tab references one Session and owns one mutable File-or-Query Route
  plus one replaceable route-local Preview slot projected only through the
  Preview Tool View. A physical Page remains one Route through explicit
  Introspect; only its direct Stored payload child adds route depth. Structure,
  Stored-payload, and Query navigation mutate that Route in place and never
  create route-level Tabs.
- A successful query appends one Run Tab whose bounded `QueryResult` snapshot
  stays immutable while its Summary/Plans/Results/Arrow Route changes in place.
  Later successful Runs never rewrite older open Run Tabs.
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
  a File Tab exposes Evidence and Preview; matching Parquet Page Detail or ORC
  Stream Detail additionally exposes Physical entries after explicit
  Introspect; and a Run Tab exposes only Run Result. Merely selecting a physical
  Page or Stream changes no Tool
  availability. Starting a
  Preview request activates Preview in its current region before that same slot
  advances through loading to a terminal state; dismissal clears only the File
  Tab's slot and never reveals Latest Run as a fallback. Run Result
  resolves only the active Run Tab's immutable `QueryResult`. The typed Run
  Results Route remains a compatibility bridge to Run Result, and the Editor
  must not render a second result table.
- Physical entries is a contextual Tool View beside Preview, not a Preview mode,
  and never occupies the File Tab's replaceable Preview slot. Page/Stream
  selection neither loads Detail nor admits Physical entries. Only the explicit
  Introspect command on the ordinary Page or Stream Route, an explicit Retry,
  or ORC framing-page navigation starts the existing bounded request; mounting
  or rendering the subject performs no I/O. Its content stays discriminated:
  Parquet decoded positions never become ORC compression chunks/extents.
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
  Open Budget's aggregate Parquet-subject or Paimon-child allowance (500,000 by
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
  leaves the File Tab in Query, and appends a new Run Tab at Summary. A failed
  query stays in Query and preserves the Session's prior successful Run and all
  older Run Tabs.
- SQL remains read-only. Preserve `SQLOptions` protections against DDL, DML,
  and non-query statements.
- Query registers each table Session's exact bound provider read-only as the
  fixed table `data`, exactly as a standalone file Session registers its
  source.
  Append-only, primary-key, deletion-vector, and schema-evolution tables are
  queryable when Open captures a coherent provider-readable closure. A
  containment rejection, incomplete Manifest closure, active-child failure,
  identity conflict, or missing provider input disables the run control with
  an explicit reason. The registered Paimon table
  provider implements `insert_into`; the Worker read-only SQL policy and
  mutation-denying source authority must both remain enforced. Treat any
  future relaxation of `SQLOptions` as touching this guarantee.
- Parquet Row Group, Column Chunk, and Page structure projection performs no
  stat, open, or read after publication. Preview, Page Detail, Query, refresh,
  and a separate-target Open remain Live Source Reads and reject a changed path
  stamp. Retained structure stays visible under its old Revision label; do not
  silently refresh, relabel, or claim a byte snapshot.
- Paimon Overview, Snapshot, Schema, Manifest, entry, Retained Value, and nested
  Parquet structure projection likewise perform no post-Open source check. Live
  reads validate the relevant retained witnesses; whole-table Query validates
  the complete provider-readable path inventory before and after execution and
  discards a Run on detected drift. Snapshot expiration can therefore block
  live reads without erasing retained structure. A newer committed snapshot
  does **not** invalidate the Session. These are path-stamp observations, not a
  descriptor-bound or content-identity guarantee.
- A Parquet Target Revision is an identity derived from canonical path, size,
  and modification time. Do not describe it as a content digest.
- A Paimon Target Revision is table directory + branch + snapshot ID + schema
  ID, carrying no directory timestamp; a committed snapshot is immutable, so
  the snapshot ID is the commit identity. It is a composite identity, not a
  hash — never call it a digest either.
- An Iceberg Target Revision binds the explicitly selected metadata value and
  its metadata SHA-256, table UUID, reference, exact Snapshot ID, sequence, and
  schema ID. A Delta Target Revision binds the exact Log Version plus log
  fingerprint and table ID. A Hudi Target Revision binds requested/completion
  Instant, action, table/timeline versions, and its retained closure
  fingerprint. Keep those identities format-native; never translate them into
  Paimon's branch/Snapshot/Schema tuple or call the whole Revision a content
  digest.
- Opening a Paimon table validates every name its pinned snapshot's manifests
  can cause to be read — manifest-list, manifest, and each entry's data,
  changelog, deletion-vector, and index file name — against an allowlist
  before the name is joined onto the directory the snapshot's own structure
  predicts. This containment is temporal, not physical; never call it a
  sandbox. A violation opens the table, lists the rejected paths verbatim, and
  disables query for the whole table; excluding only the offending files and
  querying the rest is forbidden because it would return quietly wrong rows.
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

## Backend conventions

- Rust edition is 2024; the minimum Rust version is 1.94, pinned in
  `rust-toolchain.toml`. ADR-0022 raised it from 1.88 to 1.91 for the `paimon`
  and `paimon-datafusion` crates; 1.94 is a further floor set by the mandatory
  transitive `paimon-vindex-core`, which uses aarch64 NEON f16 intrinsics that
  were unstable through 1.91. Note that the CI gate runs x86_64, where that
  code sits behind `#[cfg(target_arch = "aarch64")]` and never compiles — a
  green CI run does not prove a toolchain works on Apple Silicon.
- Format with rustfmt and treat every Clippy warning as an error.
- Tauri payload structs use `serde(rename_all = "camelCase")`.
- Return contextual, actionable errors for user-controlled inputs. Do not panic
  on malformed files or SQL.
- Use blocking workers for synchronous filesystem or footer work that could
  stall the async runtime.
- For local Parquet Open, keep the Default Format Worker's
  `parquet_adapter.rs` as the adapter to the leaf-owned
  `ParquetCaptureControl`. Hot loops use cheap `check_live`; publish progress
  in completed Row Group units. Cancellation drain clears live resource guards
  while preserving completed work and delivered-byte counters. A standalone
  Parquet Session uses its frozen Worker read policy and retained headroom;
  whole-table children keep their owning table's budget. Count every actual
  Page-header read-ahead byte, including payload or following-header bytes,
  toward metadata-source reads; the parser's `headerBytes` is a different count.
  When changing capture or accounting, read the 2026-09-06 follow-ups
  in [ADR-0051](docs/decisions/0051-freeze-format-native-structure-arenas-behind-a-capture-runtime.md#implementation-follow-up-on-2026-09-06)
  and [ADR-0052](docs/decisions/0052-admit-structure-snapshots-through-a-versioned-budget-policy.md#implementation-follow-up-on-2026-09-06)
  for read reservation/settlement, frozen headroom, and remaining limits. The
  retained-subject/source split and descriptor-bound local Live Reads remain
  pending; a prepared Query binding alone does not implement them.
- Preserve the exact executed physical-plan `Arc` when collecting terminal
  metrics. A separately rebuilt plan is not equivalent evidence.
- Keep Page-header scanning, inline value decoding, and Page Detail parsing
  behind the focused `parquet_inspection` module. Do not turn format-native Page
  semantics into a generic cross-format structure interface without a second
  real adapter.
- The private Page-header scanner currently uses the deprecated Parquet 58.4
  `format::PageHeader` API with `thrift 0.17`; parquet-rs plans removal in 59.
  Replace and revalidate the private scanner on upgrade without leaking its
  header representation through either command contract.
- Keep the Tauri command facade small. Move substantial new parsing or query
  behavior into focused modules rather than indefinitely growing `lib.rs`.
- Add or update Rust tests for Workspace enumeration/activation bounds,
  metadata and physical Page parsing, Page/inline-data paging and limits,
  unavailable row mapping, execution semantics, bounded capture, and
  serialization contracts.

## Frontend conventions

- Keep TypeScript strict and avoid `any`.
- Keep shared frontend contracts in `src/types.ts`.
- Keep `src/mockData.ts` structurally compatible with normalized native data.
- Use React function components and hooks. Keep orchestration in `App.tsx`, but
  keep Workspace/Split Tree/Inspection Session transitions behind the focused
  reducer module under `src/workbench/` so presentation cannot recreate
  ownership rules.
- Put all static React UI copy in the typed catalog under `src/i18n/`.
- Do not translate or rewrite source paths, schema values, plans, metrics,
  warnings, or backend errors that are inspection evidence.
- Format numbers, byte sizes, and durations through the i18n formatters.
- Use semantic CSS tokens. Accent colors must remain separate from success,
  warning, evidence, and coverage semantics.
- New appearance behavior must work in system, light, and dark modes.
- Large tables and Raw plan text must retain paging or virtualization.
- Preserve keyboard access, visible focus, meaningful labels, and appropriate
  ARIA metadata when changing interactive controls.
- Keep Tool Dock transitions behind the pure ADR-0034/ADR-0035 layout interface. React
  adapters render its projection and dispatch its fixed intents; they must not
  recreate placement rules or route Tool moves through the Workspace reducer.
- Keep ordinary File and Run middle pages inside the ADR-0075 Account Grid:
  identity bar, coverage-declared evidence cards, provenance where evidence is
  asserted, bounded collection windows, and a typed source boundary. Query and
  Plan are the two full-bleed exceptions. Format-specific components keep their
  own domain DTOs and labels even when they share the card grammar.

## Standard commands

Run commands from the repository root unless the command changes directory.

Install locked frontend dependencies:

```bash
bun install --frozen-lockfile
```

Start the native development application:

```bash
bun run dev
```

Build and type-check the frontend:

```bash
bun run build
```

Validate the Semantic Mark source graph and confirm its generated outputs are
current, or regenerate them after editing `design/icon-system/`:

```bash
bun run marks:check
bun run marks:write
```

Verify Rust from the repository root. The root manifest is the authoritative
workspace-member list, including every format leaf and the `src-tauri` adapter:

```bash
cargo fmt --all -- --check
bun run icon
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

Generate a disposable fixture without overwriting the tracked file:

```bash
cargo run -p prisena-parquet --locked --example generate_demo_parquet -- \
  /tmp/prisena-demo.parquet
```

Regenerate `test-data/prisena-demo.parquet` only when a task explicitly
changes the canonical fixture.

## Verification matrix

| Change | Minimum verification |
| --- | --- |
| Documentation only | Check facts, commands, relative links, and `git diff --check` |
| TypeScript, React, i18n, theme, or CSS | `bun run build` and browser visual smoke test |
| Rust metadata or query code | Rust format, unit tests, and Clippy |
| Tauri command, payload, or capability | All frontend and Rust checks plus native smoke test |
| Fixture generator or tracked Parquet | Generate and smoke-query a disposable fixture; run Rust checks |
| Offline Generator | Run the six Rust writer tests, Worker Job/cancellation/publication gates, frontend/native Generator checks, and offline `.app` smoke; verify ORC/Hudi Generate Functions and helper resources are absent while their Open/Query tests still pass |
| Paimon table inspection, containment, or query code | Rust format, unit tests including the containment and adversarial-fixture cases, and Clippy; native smoke test (below) before any release claims Paimon support |
| Iceberg, Delta, or Hudi table inspection/query code | Format-leaf and Worker deterministic matrices, Rust format/locked workspace tests/Clippy, strict frontend decoder and Account Grid tests, and Browser Mock; additionally require that format's real Silo, native WKWebView, signing/notarization, and shipping-exclusion gates to pass before a remote or release claim |
| Tracked fixtures under `test-data/paimon/` | Regenerate only through the reference Java Paimon/Spark pipeline in `docs/research/paimon-snapshot-correctness-verification.md`; do not hand-edit tracked Avro/ORC bytes |
| Dependency or lockfile | Locked build/tests; review manifest and lockfile together |
| Cross-stack behavior | All automated checks and the native workflow below |

Native smoke workflow:

1. Add the repository's `test-data` directory as a local Workspace Root. Expand
   its lazy listing, verify only directories and `.parquet` / `.pq` candidates
   appear, and exercise continuation or a bounded large-directory fixture when
   discovery limits change.
2. Activate `prisena-demo.parquet`; verify ordinary activation focuses its exact
   open Revision, while fresh and fresh-to-side activation create independent
   File Tabs and native Session IDs. Dragging an Explorer entry must fresh-read;
   dragging an existing Tab must not.
3. Refresh the Root and verify old discovery references become stale without
   refreshing an open File Tab. Remove the Root and confirm every open Tab remains
   usable.
4. Open `test-data/prisena-demo.parquet` again through the direct file picker and
   confirm another independent File Tab and native Session ID coexist.
5. Visit File / Overview, Schema, Row Groups, Column Chunks, and physical Pages
   through each Session's Structural Breadcrumb. Confirm the Page view keeps the
   physical `ordinal` distinct from `dataPageOrdinal`.
6. Page through Row Group, Column Chunk, Page, and inline current-data
   collections and verify their offsets do not interfere or leak between
   Sessions. Exercise **Preview data** at file, Schema field, Row Group,
   Column Chunk, and Page scope; confirm it stays below File evidence, creates no
   Run or Plan, and leaves Latest Run unchanged. Exercise an unavailable Page
   mapping as well as a readable Data Page.
7. Navigate from Overview through Schema, Row Groups, Column Chunks, and
   physical Pages and verify the source filename remains one File Tab while the
   Structural Breadcrumb returns to valid ancestors. Enter Query in the same
   File Tab. Reorder and move Tabs to a second Pane without rereading; verify an
   empty Pane contracts. Open Latest Revision and verify a new Session copies
   draft plus a valid File route but no Run.
8. Mutate only a disposable copy and verify Row Group, Column Chunk, Page, and
   Paimon structure pages still project their complete retained outcome with no
   source I/O, while later Preview, Page Detail, query, refresh, or separate-
   target Open rejects the old stamp where applicable.
9. Execute a read-only query against `data`; verify success replaces only that
   Session's Latest Run pointer, leaves the File Tab in Query, and creates an
   immutable Run Tab. Execute again and verify the older Run Tab is unchanged;
   verify failure preserves prior successful evidence and remains in Query.
10. Confirm every native Plan Phase and exercise Map, Profile, and Raw views.
   Verify terminal metrics appear on the executed physical Artifact.
11. Confirm result totals, bounded retained result rows, total batch count, and Arrow
   batch summaries.
12. Close a non-final File/Run Tab and confirm its Session remains; close the
    final referencing Tab and confirm only then that its native Session is
    released. Check for WebView console errors.
13. Open `test-data/paimon` as a Workspace Root and follow
    `test-data/paimon/SHOWCASE.md`. Use the curated tables rather than asking
    one artificial table to carry mutually exclusive Paimon configurations.
14. Quick Look (ADR-0087): on `prisena-demo.parquet` confirm the Overview
    leads with the picture (Row Groups × leaf Columns, the metadata ribbon
    above it), that a Row Group head opens the Row Group page and its Column
    Chunks × page positions picture, that a Column Chunk page draws one row,
    and that a physical Page states `not applicable` as a footnote. Hover a
    head and confirm the Outline rings the same node. On a file with more
    than 24 Row Groups confirm the folded picture draws the whole file as at
    most 24 ranges with nothing capped beneath, that **Load all** replaces it
    with every Row Group and every Column un-elided (a wide picture scrolls
    sideways inside the card), and that the choice survives navigation within
    the Tab and dies with it; a layer past the `all` bounds must keep its
    folded picture and state the bound on the strip. Repeat the Overview check on
    an ORC file (stripes × columns), an Avro file (block ranges × size bands),
    a CSV file (the footnote), and on each curated Paimon, Iceberg, Delta and
    Hudi table (partitions × their classes; Paimon's Layout partition and
    bucket pages draw buckets × levels and open from the picture). Colour-by
    and scale controls must not change any head's numbers, and every margin
    must equal the sum of its cells.
    Walk Bound Revision, Snapshot, Schema, Manifest occurrences, Data file
    membership, Physical layout, Changelog, Indexes, DV declarations, retained
    raw values, and format-native child routes. Confirm browser-only fixtures
    remain visibly `browserMock` and that Structure navigation starts no later
    source read.
14. Drill into a Parquet-backed data file's Row Groups, Column Chunks, and
    Pages and confirm they behave exactly as they do for a standalone Parquet
    file. Use its **Open as a standalone Parquet target** action and confirm
    it creates an independent File Tab and Session with no asserted
    relationship to the table.
15. Open `test-data/paimon/pk_mor` or `test-data/paimon/pk_dv` and confirm a
    data file's inline preview is labelled Physical File Rows, shows Paimon
    system columns, and points at Query for the table's merged rows.
16. Open `test-data/paimon/orc_append`, reveal one exact data-file identity,
    and confirm the Table Tab projects the file's ORC-native Stripe and Stream
    hierarchy rather than Parquet Row Groups. Confirm its bounded Preview and
    whole-table Query return the expected rows; use the independent-target
    action only when a separate ORC Session is intended.
17. Run a query against `data` from an open Paimon File Tab and confirm the
    Run's Target Binding names the bound snapshot ID and schema ID and its
    Query Scan availability is exactly
    `notImplemented/samePassObserverUnavailable`; do not accept a parsed or
    replanned substitute.
18. Open `test-data/paimon/adversarial_manifest_list`,
    `adversarial_manifest_name`, and `adversarial_data_file` in turn and
    confirm each opens, shows its rejected path verbatim in Structure, and
    disables query for the whole table with an explicit reason.

For layout or theme changes, inspect the normal `1440 x 920` window and the
minimum `1080 x 700` window in both light and dark modes.

## Git and generated artifacts

- Preserve `bun.lock` and the root `Cargo.lock`; this is an application, not a
  published library.
- Do not commit `node_modules/`, `dist/`, the root `target/`, `src-tauri/target/`,
  `src-tauri/gen/`, `src-tauri/icons/`, environment files, logs, or
  macOS metadata.
- `test-data/prisena-demo.parquet` is an intentional tracked fixture, and
  `test-data/paimon/` is an intentional tracked fixture set alongside it. The
  nine reference-written clean tables, the derived `showcase_pk_dv`, and the
  three adversarial tables are governed by `test-data/paimon/SHOWCASE.md`,
  `tools/paimon-fixtures/`, and `build-adversarial-fixtures.py`.
- Binary fixture changes must be intentional, reproducible from the tracked
  generator, and described in the change summary. The Paimon warehouse
  fixtures are reproducible only from the Java Paimon/Spark pipeline in
  `docs/research/paimon-snapshot-correctness-verification.md`, not from a
  Rust example; do not hand-edit their tracked Avro/ORC bytes.
- Do not hand-edit generated Tauri schemas or build output. The application
  icon's tracked source is `src-tauri/AppIcon.icon/`; change that document, not
  compiled files under `src-tauri/icons/`.
- `src/buildSelection.ts`,
  `src/formats/frontend/bundled.generated.ts`, and
  `src-tauri/resources/format-plugins/formatPluginStartup.generated.ts` are
  generated from the Rust contract plus `plugins/formats/*/plugin.json`.
  The same generator owns `src/formats/generator/bundled.generated.ts`,
  `src/formats/frontend/plugins.generated.ts` and
  `crates/prisena-default-worker/src/plugin_factories.generated.rs`.
  Change the declarations/contract, run `bun run format-plugins:write`, and
  commit all generated outputs together; `bun run format-plugins:check` fails
  on drift. The complete page/state/I/O module migration remains pending under
  ADR-0150.
- `src/generated/semanticMarks.ts`, `src/generated/semanticMarks.css`,
  `design/icon-system/audit.json` and `design/icon-system/specimens.html` are
  tracked generated outputs of `scripts/semantic-marks/compile.ts`. Change the
  source graph under `design/icon-system/`, run `bun run marks:write`, and
  commit the regenerated files together; `bun run marks:check` and the
  registry test fail on drift.
- Never commit secrets or machine-specific credentials.
- Preserve unrelated user changes and keep changes focused.

## Documentation synchronization

- `README.md` owns the quick start, current capability summary, and limitations.
- `docs/PRODUCT_MAP.md` owns product scope, completed slices, deferred work, and
  milestone ordering.
- `docs/ARCHITECTURE.md` owns module interfaces, command contracts, state
  lifetime, collection/length limits, and security assumptions.
- `docs/APP_ICON_SPEC.md` owns the application icon: composition, geometry,
  layer split, appearances, palette, source and build contract, and the
  acceptance gate. It is a specification, not a description of current
  behavior.
- `docs/SEMANTIC_MARK_SYSTEM.md` owns every other mark: the source graph under
  `design/icon-system/`, the namespaces and what each may spend, Render
  Profiles, colour derivation, bindings, the compiler's rules and generated
  outputs, the product seams that read them, the gates, and the implementation
  handoff. A change to a mark's meaning, Semantic Role or Color Owner is a new
  decision record, not an edit there.
- `CONTRIBUTING.md` owns setup, checks, and review workflow.
- `SECURITY.md` owns the threat model, known risks, and release blockers.
- `docs/decisions/` contains immutable decision bodies. Supersede an accepted
  decision with a new record. A later accepted ADR may add or replace a
  prominent status/supersession preface that links the new record; preserve the
  original context, decision, consequences, alternatives, and revisit body
  verbatim. Never silently rewrite rationale or history.

Update documentation in the same change when modifying prerequisites, commands,
native payloads, table names, query semantics, data limits, supported sources,
persistence, Tauri capabilities, network reach, CSP, or fixture structure.
Always distinguish implemented behavior, mock behavior, proposed behavior, and
explicitly deferred behavior.

## Prohibited shortcuts

- Do not use the browser mock path to claim native integration is verified.
- Do not fabricate plans, metrics, index states, batch totals, or source
  revisions in the native path.
- Do not call the Paimon open-time containment gate a sandbox, and do not
  describe ORC/Avro data-file drill-in as unsupported or as Parquet-shaped;
  the implemented application preserves native hierarchy while ADR-0066's
  release gate remains a separate unpassed claim.
- Do not bypass read-only SQL restrictions or file-revision validation.
- Do not send complete unbounded datasets or Arrow buffers to the WebView.
- Do not broaden Tauri permissions as a workaround.
- Do not edit sibling DataFusion, Arrow, or other workspace repositories without
  an explicit task targeting them.
- Do not introduce remote or Kubernetes operations under the authority of a
  local UI task.

## Definition of Done

A change is complete only when:

- it matches documented scope or records an approved scope change;
- frontend and Rust contracts agree;
- evidence remains real and correctly labeled, and every implemented
  collection/length limit remains explicit;
- relevant automated checks pass;
- native integration is smoke-tested when the bridge or backend changes;
- light/dark and minimum-window behavior are checked for visual changes;
- security and Tauri capability implications are reviewed;
- tests cover new limits, failure behavior, or evidence semantics;
- affected documentation is updated; and
- the diff contains no unintended generated output, secrets, or unrelated
  changes.
