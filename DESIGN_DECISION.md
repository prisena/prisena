# Architecture Decision Records

This index replaces the prototype's original one-page UI decision note. Its
decision and rationale are preserved in ADR-0002.

Decision records:

- [ADR-0001: Use Tauri with a Rust-native data implementation](docs/decisions/0001-tauri-rust-react.md)
- [ADR-0002: Use the Inspector Workbench interaction model](docs/decisions/0002-inspector-workbench.md)
  — navigation topology partially superseded by
  [ADR-0010](docs/decisions/0010-revision-bound-inspection-sessions.md)
- [ADR-0003: Depend on published DataFusion releases](docs/decisions/0003-published-datafusion-release.md)
  — its published-release policy remains current, while ADR-0039 supersedes
  the pre-workspace manifest and lockfile locations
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
- [ADR-0039: Split the Rust kernel by concern](docs/decisions/0039-split-the-rust-kernel-by-concern.md)
  — records the five frontend-independent crates, root Cargo workspace, and
  thin Tauri adapter without claiming a lighter full-application graph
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
  bounded to the already-retained Page payload sample
- [ADR-0044: Move physical Page introspection into the Editor](docs/decisions/0044-move-page-introspection-into-the-editor.md)
  — historically replaced ADR-0043's sixth Tool identity with a typed Page
  Introspect Editor child; its placement and hierarchy are superseded by
  ADR-0045 while its explicit-load and bounded-evidence decisions remain
- [ADR-0045: Keep Page Detail inline and restore Physical entries](docs/decisions/0045-keep-page-detail-inline-and-restore-physical-entries.md)
  — keeps Introspect as an explicit command on the ordinary Page Route, expands
  structural Page Detail inline, restores decoded Physical entries beside
  Preview, and addresses Stored payload directly beneath Page
- [ADR-0046: Let the Bottom Panel use the viewport](docs/decisions/0046-let-the-bottom-panel-use-the-viewport.md)
  — removes the fixed state-level height ceiling, keeps normal rendered size
  within the current viewport with a reachable Editor restore strip, and lets
  every normal Panel Alignment enter a temporary full-Workbench maximize mode
  without rewriting peer-region or remembered normal Panel state

## Record policy

Architecture Decision Records capture decisions that are expensive to reverse
or define a durable project constraint. Each record contains status, context,
decision, consequences, alternatives, and revisit conditions.

Accepted records are historical evidence. Do not silently rewrite their
decision or rationale after implementation changes. Add a new record that
supersedes the old one and link both records.

Product scope and delivery order belong in the
[Product Map](docs/PRODUCT_MAP.md). Current implementation contracts belong in
[Architecture](docs/ARCHITECTURE.md).
