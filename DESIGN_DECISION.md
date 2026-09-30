# Architecture Decision Records

This index replaces the project's original one-page UI decision note. Its
decision and rationale are preserved in ADR-0002.

Decision records:

- [ADR-0001: Use Tauri with a Rust-native data implementation](docs/decisions/0001-tauri-rust-react.md)
- [ADR-0002: Use the Inspector Workbench interaction model](docs/decisions/0002-inspector-workbench.md)
  — navigation topology partially superseded by
  [ADR-0010](docs/decisions/0010-revision-bound-inspection-sessions.md)
- [ADR-0003: Depend on published DataFusion releases](docs/decisions/0003-published-datafusion-release.md)
  — its published-release policy remains current, while ADR-0039 supersedes
  the pre-workspace manifest and lockfile locations and ADR-0161 upgrades
  the selected engine release
- [ADR-0004: Use Prisena as the product name](docs/decisions/0004-prisena-product-name.md)
- [ADR-0005: Align the technical identity with Prisena](docs/decisions/0005-prisena-technical-identity.md)
- [ADR-0006: Keep brand exploration in GitHub Issues](docs/decisions/0006-brand-exploration-in-github-issues.md)
- [ADR-0007: Preserve native Plan Artifacts and derive versioned projections](docs/decisions/0007-native-plan-artifacts-and-derived-projections.md)
- [ADR-0008: Use a same-Run Plan Phase Pair for side-by-side inspection](docs/decisions/0008-same-run-plan-phase-pair.md)
- [ADR-0009: Use a tabs-first Workspace and make Comparison explicit](docs/decisions/0009-tabs-first-workspace-and-explicit-comparison.md)
  — Session/Pane ownership and Comparison Studio direction partially superseded
  by [ADR-0010](docs/decisions/0010-revision-bound-inspection-sessions.md), and
  its Inspection-only Tab role by
  [ADR-0013](docs/decisions/0013-use-pane-local-tabs-for-inspection-and-query.md)
- [ADR-0010: Bind each File Tab to a revision-scoped Inspection Session](docs/decisions/0010-revision-bound-inspection-sessions.md)
  — Query ownership is superseded by
  [ADR-0011](docs/decisions/0011-separate-structure-inspection-and-query-analysis.md),
  while its implemented runtime remains documented until migration
- [ADR-0011: Separate structure inspection from query analysis](docs/decisions/0011-separate-structure-inspection-and-query-analysis.md)
  — Current Run replacement semantics are refined by
  [ADR-0013](docs/decisions/0013-use-pane-local-tabs-for-inspection-and-query.md)
- [ADR-0012: Use Open Sessions with tabless inspection Panes](docs/decisions/0012-use-open-sessions-with-tabless-inspection-panes.md)
  — superseded before implementation by
  [ADR-0013](docs/decisions/0013-use-pane-local-tabs-for-inspection-and-query.md)
- [ADR-0013: Use pane-local Tabs for independent inspection and query work](docs/decisions/0013-use-pane-local-tabs-for-inspection-and-query.md)
- [ADR-0014: Use Workspace Roots and Tab-local navigation](docs/decisions/0014-use-workspace-roots-and-tab-local-navigation.md)
- [ADR-0015: Add Parquet Page inspection and inline data preview](docs/decisions/0015-add-parquet-page-inspection-and-inline-data-preview.md)
- [ADR-0016: Use page-managed Tabs](docs/decisions/0016-use-page-managed-tabs.md)
  — superseded by [ADR-0018](docs/decisions/0018-bind-tabs-to-files-and-runs.md)
- [ADR-0017: Use uniform Page Tabs](docs/decisions/0017-use-uniform-page-tabs.md)
  — superseded by [ADR-0018](docs/decisions/0018-bind-tabs-to-files-and-runs.md)
- [ADR-0018: Bind Tabs to Files and Execution Runs](docs/decisions/0018-bind-tabs-to-files-and-runs.md)
- [ADR-0019: Defer Workspace and source persistence](docs/decisions/0019-defer-workspace-persistence.md)
- [ADR-0020: Keep the current prototype English-only](docs/decisions/0020-keep-the-prototype-english-only.md)
- [ADR-0031: Adopt the locked VS Code 2026 Workbench direction](docs/decisions/0031-adopt-the-vs-code-2026-workbench-direction.md)
- [ADR-0032: Reuse bounded Code-OSS visual primitives through Prisena adapters](docs/decisions/0032-reuse-bounded-code-oss-visual-primitives.md)
- [ADR-0033: Use recursive directional Editor Groups](docs/decisions/0033-use-recursive-directional-editor-groups.md)
- [ADR-0034: Adopt a presentation-only Tool Dock Layout](docs/decisions/0034-adopt-a-presentation-only-tool-dock-layout.md)
- [ADR-0035: Refine Tool regions and active-context projections](docs/decisions/0035-refine-tool-regions-and-active-context-projections.md)
  — partially supersedes ADR-0034's empty-region, fixed-View-set, Activity Bar,
  and current-chain-only Outline clauses while preserving its layout boundary;
  ADR-0040 later supersedes its four-View set and combined Results projection
- [ADR-0036: Project current-data previews through Results](docs/decisions/0036-project-current-data-previews-through-results.md)
  — its single combined Results Tool and File Latest-Run fallback are partially
  superseded by ADR-0040
- [ADR-0037: Move the Panel and Editor Groups by drag, on corrected Modern UI metrics](docs/decisions/0037-move-the-panel-and-editor-groups-by-drag.md)
  — corrects ADR-0034's Editor-hairline premise and supersedes its Bottom-only
  Panel placement plus ADR-0029's title-bar and Activity-rail metrics
- [ADR-0038: Park the GPUI-native Workbench route](docs/decisions/0038-park-the-gpui-native-workbench-route.md)
  — keeps Tauri and React as the active route until a measured product trigger
  justifies a new native-route evaluation
- [ADR-0040: Split Preview and Run Result into contextual Tool Views](docs/decisions/0040-split-preview-and-run-result-tool-views.md)
  — replaces the combined Results Tool with mutually exclusive File and Run
  projections while preserving File-owned Preview and immutable Run Results
- [ADR-0041: Add bounded Parquet Page Detail evidence](docs/decisions/0041-add-bounded-parquet-page-detail-evidence.md)
  — keeps decoded Page Preview separate from a lazy, structurally addressed,
  fixed-budget view of Page headers, storage, encoded streams, and level/value
  positions
- [ADR-0042: Project Page Detail through Overview and Preview](docs/decisions/0042-project-page-detail-through-overview-and-preview.md)
  — removes the redundant Editor Page Detail subview and projects matching
  Page Detail evidence through the Page Overview and, historically, Preview
- [ADR-0043: Separate Physical entries from Preview](docs/decisions/0043-separate-physical-entries-from-preview.md)
  — gives decoded physical positions their own explicit-activation Tool View,
  shares only File-data presentation preferences, and keeps binary inspection
  bounded to the already-retained Page payload sample; ADR-0160 reads Page
  Detail when a Page is shown
- [ADR-0044: Move physical Page introspection into the Editor](docs/decisions/0044-move-page-introspection-into-the-editor.md)
  — historically replaced ADR-0043's sixth Tool identity with a typed Page
  Introspect Editor child; its placement and hierarchy are superseded by
  ADR-0045 and its explicit load by ADR-0160, while its bounded-evidence
  decisions remain
- [ADR-0045: Keep Page Detail inline and restore Physical entries](docs/decisions/0045-keep-page-detail-inline-and-restore-physical-entries.md)
  — keeps Introspect as an explicit command on the ordinary Page Route, expands
  structural Page Detail inline, restores decoded Physical entries beside
  Preview, and addresses Stored payload directly beneath Page; ADR-0160
  replaces the command with the read a Page makes when it is shown
- [ADR-0046: Let the Bottom Panel use the viewport](docs/decisions/0046-let-the-bottom-panel-use-the-viewport.md)
  — removes the fixed state-level height ceiling, keeps normal rendered size
  within the current viewport with a reachable Editor restore strip, and lets
  every normal Panel Alignment enter a temporary full-Workbench maximize mode
  without rewriting peer-region or remembered normal Panel state

## Current plugin architecture

- [ADR-0155: Simplify to one format-generic plugin path, a single Worker binary and build-identity admission](docs/decisions/0155-simplify-to-one-format-generic-plugin-path.md)
  — accepted on 2026-09-26 and executed in phases P0–P8 of the
  [simplification plan](docs/SIMPLIFICATION_PLAN.md). One `plugin.json`
  declaration, one Rust adapter and an optional frontend module per format;
  one Worker binary with one process per plugin; a build identity exchanged in
  the Hello instead of receipts; Query as a Worker runtime service with Arrow
  IPC results; the Inspection Document and one renderer; wire types generated
  from Rust; Job events on Tauri Channels. Supersedes ADR-0144, ADR-0148,
  ADR-0150, ADR-0151 and ADR-0154; retires ADR-0022, ADR-0066, ADR-0082
  through ADR-0086 and ADR-0090 by removing their formats; leaves ADR-0147,
  ADR-0149, ADR-0152 and ADR-0153 unchanged. Its decision 8 sets the record
  policy below. The [plugin guide](docs/PLUGINS.md) is the current contract.

- [ADR-0161: Upgrade the published engine and toolchains](docs/decisions/0161-upgrade-the-published-engine-and-toolchains.md)
  — published DataFusion 55.1.0 / Arrow-Parquet 59.3.0, tested Rust 1.98.1,
  Bun 1.4.2 and an independently bounded raw Page-header parser. Partly
  supersedes ADR-0003's selected release and preserves its source policy.

## Current File view presentation

- [ADR-0156: Draw Inspection Documents as a spec sheet, with a File tool, compound rows and the file's layout](docs/decisions/0156-draw-inspection-documents-as-a-spec-sheet.md)
  — accepted on 2026-09-29 after six prototype rounds and landing in stages
  tracked by [#525](https://github.com/prisena/prisena/issues/525). Every Account Grid page becomes one column of
  sections, with facts as spec lines, rules between sections, bands inside
  them and figures for the claims. The file's own facts move to a File Tool
  View through a `file` block placement. Pages offer Query and File details
  beside their own reads. Tables may declare compound column groups. The
  Quick Look, titled Structure overview, draws the file's layout in place of
  the lineage ribbon. Partly supersedes ADR-0075 (the card grid), ADR-0087
  (the ribbon) and ADR-0108 (what the Evidence Tool states). Its mandatory
  coverage chip is refined by ADR-0157.
- [ADR-0157: State an account's coverage only where it falls short, and draw the Structure overview without a footer](docs/decisions/0157-state-coverage-only-where-it-falls-short.md)
  — accepted on 2026-09-30. Every account still declares its coverage, but
  only a shortfall draws a chip (a window, a sample, a reason, a wait, or a
  complete account drawn from a larger population); a plain complete
  account draws none. The Structure overview draws neither its provenance
  chip nor its reader question. Partly supersedes ADR-0075 and ADR-0156.
- [ADR-0158: State the routed subject's properties in a Properties tool, as one balanced list](docs/decisions/0158-state-the-routed-subjects-properties-in-a-balanced-list.md)
  — accepted on 2026-09-30 after a throwaway prototype and landing in stages
  tracked by [#544](https://github.com/prisena/prisena/issues/544). The File
  tool becomes the Properties tool and states the routed page's subject:
  `DocumentBlockTool` `file` becomes `properties`, which any page's facts,
  badges and caveats may name, and a page with none shows the file's. Its
  groups are one list balanced across as many columns as fit, each its own
  listing in its level's colour, set apart from the next by a gap. Partly
  supersedes ADR-0156 (decision 2 and the File details read) and ADR-0108
  (the Panel form).
- [ADR-0159: Drop the Structure overview's table twin](docs/decisions/0159-drop-the-structure-overviews-table-twin.md)
  — accepted on 2026-09-30. The picture's "As a table" twin is gone: a reader
  the palette fails turns on Numbers, and assistive technology reads the
  grid's cells, which name their row, column and value. Partly supersedes
  ADR-0087 and ADR-0131.
- [ADR-0160: Read a page's detail when it opens](docs/decisions/0160-read-a-pages-detail-when-it-opens.md)
  — accepted on 2026-09-30 and landing in two stages. A projected page may
  name a detail read (`DocumentPage.detail`), a live read returning the same
  page completed with what only the source holds. The Workbench runs it when
  it shows the page: on its own for a local source, on the page's Read for a
  remote one. The projection stays drawn while it reads and if it fails. A
  physical Parquet Page reads its Page Detail this way, and the Introspect
  action and the separate Page detail page go. Partly supersedes ADR-0043,
  ADR-0044, ADR-0045 (the explicit Introspect admission), ADR-0075 and
  ADR-0158 (the Introspect page).

## Format Worker redirect decisions

- [ADR-0139: Track Format Worker availability independently](docs/decisions/0139-track-format-worker-availability-independently.md)
  — accepted on 2026-09-15 and implemented by the 2026-09-20 cutover (#322). Records independent
  availability, lazy first-use startup, offline recognition and manual recovery;
  the fixed package identities it assumed are replaced by ADR-0155's build
  identity.

- [ADR-0140: Delegate Session source authority to Format Workers](docs/decisions/0140-delegate-session-source-authority-to-format-workers.md)
  — accepted on 2026-09-15 and implemented by #322. Keeps source bindings fixed
  per Session, resolves fresh credentials per reading job, requires confirmed
  revocation and immediate host closure, and moves scope/closure checks into
  trusted Workers.

- [ADR-0141: Own Inspection Sessions in Format Workers](docs/decisions/0141-own-inspection-sessions-in-format-workers.md)
  — accepted on 2026-09-15 and implemented by #322. Separates Worker Session
  publication from host attachment, keeps bounded Run evidence after loss,
  reopens failed File Tabs in place and makes resource accounts Worker reports.

- [ADR-0142: Run Worker operations as asynchronous jobs](docs/decisions/0142-run-worker-operations-as-asynchronous-jobs.md)
  — accepted on 2026-09-15 and implemented by #322. Replaces PFO1 with private
  tonic/prost gRPC, separates Job and RPC lifetime, defines bounded receipt,
  cancellation/drain and per-Worker scheduling, and makes the agreed numeric
  defaults configurable with frozen Job policies and explicit effect timing.

- [ADR-0143: Route Query by target kind and capability](docs/decisions/0143-route-query-by-target-kind-and-capability.md)
  — accepted on 2026-09-16 and implemented by #322 for the first-party
  DataFusion route. Separates unique Inspection
  ownership from Worker-qualified Query implementations, records independent
  Run engine provenance, keeps native evidence and engine-owned settings/editor
  profiles, and reserves compute authority without cross-Worker execution.

- [ADR-0144: Build one default Format Worker with the application](docs/decisions/0144-build-one-default-format-worker-with-the-application.md)
  — accepted on 2026-09-16; the Application Build Plan was implemented on
  2026-09-19 by #321 and the Application Worker Cutover landed on 2026-09-20
  via #322. Superseded by ADR-0155 on 2026-09-26: its engine-free Host and one
  first-party Rust Worker remain, while the Application Build Plan, receipts,
  caches, staging and package admission are replaced by one build identity and
  the Tauri CLI build.

- [ADR-0145: Derive frontend capability availability from live Worker state](docs/decisions/0145-derive-frontend-capability-availability-from-live-worker-state.md)
  — accepted on 2026-09-16 and implemented by #322. Separates the compiled
  frontend registry, native capability directory and source applicability;
  adds revisioned multi-realm updates, Status Bar recovery and retained
  lost-Session/Run presentation.

- [ADR-0146: Own generation, publication and helpers in the Worker](docs/decisions/0146-own-generation-publication-and-helpers-in-the-worker.md)
  — accepted on 2026-09-16 and implemented by #322 for the Rust writers of
  that time; the Parquet writer is the only one since ADR-0155. Delegates one
  create-only output scope per Job, puts writers/staging/publication in the
  Worker, retains host Reveal/Open bindings, and keeps cancel/result expiry
  distinct from user-owned published files. ADR-0147 retires the ORC/Hudi
  helpers.

- [ADR-0147: Retire non-Rust ORC and Hudi generation](docs/decisions/0147-retire-non-rust-orc-and-hudi-generation.md)
  — accepted and implemented by #353 on 2026-09-20; removed the C++/JVM
  writer Functions and resources. Its rule stays in force; ADR-0155 later
  removed every writer but Parquet's and every format integration but
  Parquet's (CSV returned as a development plugin on the generic path).

- [ADR-0148: Select first-party format capabilities at application build time](docs/decisions/0148-select-first-party-format-capabilities-at-build-time.md)
  — accepted and implemented by #355 and #356 on 2026-09-20. Superseded by
  ADR-0155 on 2026-09-26: the build configuration file remains, mapped to
  Cargo features and Vite defines; the plan, receipt and cache mechanics and
  the V1 format roster are removed.

- [ADR-0149: Focus the default data engineering product on Parquet](docs/decisions/0149-focus-the-default-product-on-parquet.md)
  — accepted on 2026-09-21; unchanged by ADR-0155. Parquet inspection, Query
  and the Parquet writer are the default and only product.

- [ADR-0150: Assemble complete format frontend modules at build time](docs/decisions/0150-assemble-complete-format-frontend-modules-at-build-time.md)
  — superseded by ADR-0155 on 2026-09-26: the V1 development-format assembly
  was removed rather than completed; every format uses the generalized plugin
  path.

- [ADR-0151: Select complete format plugins with isolated processes](docs/decisions/0151-select-complete-format-plugins-with-isolated-processes.md)
  — superseded by ADR-0155 on 2026-09-26: one process per plugin remains;
  per-plugin packages, package verification and receipts give way to one
  Worker binary and a build-identity Hello.

- [ADR-0152: Own credentials in a user-controlled SQLCipher vault](docs/decisions/0152-own-credentials-in-a-user-controlled-sqlcipher-vault.md)
  — accepted design on 2026-09-22 and current, unchanged by ADR-0155. See
  [Credential Vault](docs/CREDENTIAL_VAULT.md).

- [ADR-0153: Keep frontend plugin state in Workbench-owned lifetime slots](docs/decisions/0153-keep-frontend-plugin-state-in-workbench-owned-slots.md)
  — accepted on 2026-09-23; ADR-0155 leaves it unchanged. Since phase P5b-2
  the Workbench's one typed Document state holds each Session's and File Tab's
  state for every plugin, and a plugin renderer keeps only React state.

- [ADR-0154: Narrow complete-plugin authoring and distinguish contract identities](docs/decisions/0154-narrow-complete-plugin-authoring-and-contract-identities.md)
  — superseded by ADR-0155 on 2026-09-26: the typed authoring SDK remains,
  generalized beyond Parquet; its three contract identities are replaced by
  one build identity.

Implementation follows the [plugin guide](docs/PLUGINS.md), which replaced the
native interface, startup, frontend interface, composition and SDK documents
on 2026-09-28; those five are archived under [research](docs/research/). The
guide describes the implemented seams and states which native and release
gates remain open.

## Retired by removal

ADR-0155 removed these formats and their dependencies on 2026-09-26. Each
record keeps its body verbatim under a status preface; the source is preserved
on the Git branch `archive/v1-formats-20260926`.

- [ADR-0022: Adopt the Paimon crates under a bounded dependency policy](docs/decisions/0022-adopt-the-paimon-crates-under-a-bounded-dependency-policy.md)
  — the Paimon integration and its pinned `paimon`/`paimon-datafusion`
  revision.
- [ADR-0066: Admit ORC and Avro structure through fixed scale gates](docs/decisions/0066-admit-orc-and-avro-structure-through-fixed-scale-gates.md)
  — the ORC and Avro development integrations and their scale gates.
- [ADR-0082: Add Iceberg, Delta, and Hudi as static Table Format Targets](docs/decisions/0082-add-iceberg-delta-and-hudi-as-static-table-format-targets.md)
  — the three table-format integrations; ADR-0144 had earlier moved their
  top-level adapters into the Default Worker.
- [ADR-0083: Temporarily adopt an exact unreleased delta-rs DF54 revision](docs/decisions/0083-adopt-an-exact-unreleased-delta-rs-df54-revision.md)
  — the delta-rs pin and `prisena-delta`.
- [ADR-0084: Temporarily adopt an exact unreleased Iceberg Rust DF54 revision](docs/decisions/0084-temporarily-adopt-an-exact-unreleased-iceberg-rust-df54-revision.md)
  — the Iceberg Rust pin and `prisena-iceberg`.
- [ADR-0085: Use an audited vendored Hudi Rust snapshot temporarily](docs/decisions/0085-use-an-audited-vendored-hudi-rust-snapshot.md)
  — the vendored `third_party/hudi-rs` snapshot.
- [ADR-0086: Admit a local exact-Instant Hudi module](docs/decisions/0086-admit-a-local-exact-instant-hudi-module.md)
  — `prisena-hudi`.
- [ADR-0090: Fix fragmented Avro sync markers and terminate failed readers](docs/decisions/0090-fix-fragmented-avro-sync-markers.md)
  — the checked Arrow Avro base under `third_party/arrow-avro` and
  `prisena-avro`.

## Superseded decisions and clauses

- [ADR-0039: Split the Rust kernel by concern](docs/decisions/0039-split-the-rust-kernel-by-concern.md)
  — root workspace/lock, shell-free leaf modules and dependency pins remain;
  ADR-0144 supersedes top-level core/Tauri format, engine, writer and helper
  composition at the Application Worker Cutover.
- [ADR-0070: Keep format extension static and Session-shaped](docs/decisions/0070-keep-format-extension-static-and-session-shaped.md)
  — Session-shaped format-native modules remain; ADR-0141/0143/0145 replace
  closed static host dispatch and availability with Worker Sessions/catalogs
  and one compiled frontend/live directory.
- [ADR-0089: Expose format-native generation options](docs/decisions/0089-expose-format-native-generation-options.md)
  — typed Generator options remain for the Parquet writer, the only one since
  ADR-0155; ADR-0146 moves execution into Worker Jobs, and ADR-0147 removes
  ORC/Hudi writer options.
- [ADR-0091: Add an offline test-data Generator Activity](docs/decisions/0091-add-an-offline-test-data-generator.md)
  — ADR-0146 replaces host-composed execution/staging/helper ownership with
  Worker generation and leaves picker, Window, Reveal/Open presentation in the
  host. ADR-0147 reduced the Generator to six Rust formats and ADR-0155 to the
  Parquet writer.
- [ADR-0092: Show a generation as a Workbench Tab](docs/decisions/0092-show-a-generation-as-a-workbench-tab.md)
  — ADR-0146 binds the Tab from host request through Worker Job/result and adds
  honest publication disposition; its layout and terminal snapshot remain.
- [ADR-0093: Use a bundled native ORC Generator writer](docs/decisions/0093-use-a-bundled-native-orc-generator-writer.md)
  — historical C++ helper choice, superseded by ADR-0147 after ADR-0146 moved
  its launch/reap responsibility to the Worker.

- [ADR-0050: Publish structure snapshots at one validated boundary](docs/decisions/0050-publish-structure-snapshots-at-one-validated-boundary.md)
  — publication moves from core to the Worker under ADR-0141; completeness and
  final witness validation remain.
- [ADR-0051: Freeze format-native structure arenas behind a capture runtime](docs/decisions/0051-freeze-format-native-structure-arenas-behind-a-capture-runtime.md)
  — core arena/registry/publication ownership is superseded by ADR-0141;
  immutable zero-I/O projections remain.
- [ADR-0052: Admit structure snapshots through a versioned budget policy](docs/decisions/0052-admit-structure-snapshots-through-a-versioned-budget-policy.md)
  — host audit/admission becomes Worker-local enforcement and reported
  resource accounts under ADR-0141, without a cross-Worker ledger.

- [ADR-0102: Adopt application settings across three domains](docs/decisions/0102-adopt-application-settings-across-three-domains.md)
  — ADR-0142 extends effect timing and permits configurable Worker Job/result
  limits; durable typed settings, reset and validation behavior remain.
- [ADR-0117: Queue source requests behind two concurrent Opens](docs/decisions/0117-queue-source-requests-behind-two-concurrent-opens.md)
  — ADR-0142 replaces process-wide scheduling and dispatch-time policy capture;
  accepted source grants, queued cancellation and source-budget separation remain.
- [ADR-0133: Run formats behind supervised worker interfaces](docs/decisions/0133-run-each-format-behind-a-supervised-worker-interface.md)
  — source ports are superseded by ADR-0140, candidate commitment by ADR-0141,
  operation transport/accounting/lifetime by ADR-0142, and Generator/helper/
  output ownership by ADR-0146.

- [ADR-0134: Select format-native functions with complete Open capture](docs/decisions/0134-select-format-native-functions-with-complete-open-capture.md)
  — ADR-0143 replaces Query's blanket package-local Open prerequisite with an
  explicit eligible source/Session binding; ADR-0145 replaces selected Function
  availability with declaration, Worker Callability and source applicability.
- [ADR-0135: Register format-native presentation in one frontend](docs/decisions/0135-register-format-native-presentation-in-one-frontend.md)
  — ADR-0145 keeps the compiled module/profile ownership and replaces its
  immutable `available/notSelected` snapshot with one observable, revisioned
  Format Capability Directory in every realm.

- [ADR-0136: Admit a fixed format inventory before rendering](docs/decisions/0136-admit-fixed-format-inventory-before-rendering.md)
  — its global Ready/Blocked, shared deadline, Worker-loss propagation and
  no-restart clauses are superseded by ADR-0139; source delegation is governed
  by ADR-0140. ADR-0143 separates unique Inspection ownership from Query
  implementation declarations. ADR-0144 replaces selectable/embedded package
  composition with one complete Default Format Worker. ADR-0145 replaces the
  frontend Ready/Blocked gate. ADR-0155 replaces its fixed inventory and
  artifact admission with the build-identity description; the earlier runtime
  is historical evidence.

- [ADR-0137: Build selected format worker cohorts before startup](docs/decisions/0137-build-selected-format-worker-cohorts.md)
  — superseded by ADR-0144. Its source manifests, cache isolation, exact
  receipts, reports and atomic staging survived in the Application Build Plan
  until ADR-0155 removed them; its old selection flags and numeric gates did
  not. The build configuration file remains.
- [ADR-0138: Migrate formats through selected worker cohorts](docs/decisions/0138-migrate-formats-through-selected-worker-cohorts.md)
  — superseded by ADR-0144's single complete Application Worker Cutover. Two
  cohorts, eight product cutovers, `embeddedMigration` and compiled fallback
  are retired.

The former selective build, capability and migration documents are retained as
prominently archived historical artifacts. They are not implementation
instructions for the redirect.

## Record policy

Architecture Decision Records capture decisions that are expensive to reverse.
Since ADR-0155 (decision 8) a new record is reserved for an irreversible
choice: a dependency pin, a security boundary, product scope or a
cross-cutting contract. UI, copy and presentation choices go to
[CHANGELOG.md](CHANGELOG.md) and the document that owns the behavior; see
[when to write a decision record](docs/agents/domain.md#when-to-write-a-decision-record).
Each record contains status, context, decision, consequences, alternatives,
and revisit conditions.

Accepted decision bodies are historical evidence. Do not silently rewrite
their context, decision, consequences, alternatives, revisit conditions or
rationale after implementation changes. Add a new record that supersedes the
old one and link both records. A later accepted ADR may add or replace only a
prominent status/supersession preface on the earlier record when the original
body remains verbatim.

Product scope and delivery order belong in the
[Product Map](docs/PRODUCT_MAP.md). Current implementation contracts belong in
[Architecture](docs/ARCHITECTURE.md).
