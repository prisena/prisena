# ADR-0035: Refine Tool regions and active-context projections

> [!NOTE]
> **Results and the Plan inspector superseded in part by
> [ADR-0182](0182-read-a-runs-evidence-on-its-page-and-retire-the-run-result-tool.md).**
> A Run's Results are read on its Run page, not in a Tool, and the selected
> Plan operator is read beside the Plan Map, not under the Outline. The region
> rules stand. Implementation pending.

- **Status:** Accepted; implemented; automated/build and Browser Mock
  reacceptance passed 2026-08-08; native acceptance pending
- **Date:** 2026-08-08
- **Decision owners:** Repository owner and prototype maintainers
- **Supersedes in part:** ADR-0034's rule that an empty Tool region is not
  rendered, its three-View closed set, its Activity Bar reveal surface, and its
  current-chain-only active-Tab Outline projection
- **Amended by:** ADR-0055's accepted-next Connections peer Activity and
  effective Primary Sidebar projection; Connections is not a movable Tool View
- **Preserves:** ADR-0034's presentation-only Tool Dock Layout and separation
  from the Editor Split Tree; ADR-0032's bounded Code-OSS reuse; typed Routes,
  immutable Run evidence, native ownership, evidence limits, i18n,
  accessibility, and the neutral central Editor border
- **Verification boundary:** This record does not treat the earlier ADR-0034
  Browser Mock pass as evidence for this delta. The changed production route
  received its own automated/build and Browser Mock matrix on 2026-08-08; the
  WKWebView/macOS native recheck remains separate.

## Context

Owner review of the production Tool Dock exposed seven mismatches between the
implemented ADR-0034 baseline and the intended Code-OSS 1.132-shaped
Workbench. A title layout button could hide more than the named Sidebar; an
explicitly opened but empty Secondary Sidebar disappeared; the shared Outline
showed only the current loaded trace; query Results remained a large Editor
leaf; the Structural Breadcrumb diverged from the pinned upstream control; the
Activity Bar exposed non-activity Tool Views; and the selected Plan operator's
Inspector competed with the Plan canvas inside the Editor.

These are related presentation problems, but none justifies another owner of
Workspace, Route, Run, Plan, or native evidence. They are resolved by refining
the existing Tool-region controls and by making the Tool Views honest
projections over existing typed state.

## Decision

### Regions are explicit Parts

Each title layout control toggles only its named Tool region: Primary Sidebar,
Secondary Sidebar, or Bottom Panel. It does not toggle every Tool View, change
another region, or mutate a View's placement. An explicitly visible empty
region remains rendered as a labelled, keyboard-accessible drop target that
invites the user to move a Tool View there. Empty is therefore a valid region
state, not a reason to erase the Part or its requested size.

Responsive projection may still suppress a region when the viewport cannot
honour every requested Part. That suppression remains distinct from the
explicit visibility request and must not destroy placement or requested size.

The Activity Bar retains only Workspace Explorer, because Explorer is the one
product activity in this slice. Outline, Evidence, and Results are Tool Views,
not activities; users reveal their regions through the title layout controls
and move or select the Views through the existing Tool headers, menus, drag,
and keyboard paths.

### Four fixed Tool Views

The closed Tool View set becomes:

1. **Workspace Explorer** — discovery only;
2. **active-Tab Outline** — the shared structural and selected-context
   projection described below;
3. **Evidence** — the existing read-only active-context projection; and
4. **Results** — a read-only projection of bounded query output evidence.

Reset places Explorer in Primary Sidebar, Outline in Secondary Sidebar, and
Evidence plus Results in Bottom Panel with Evidence active. Sidebars stack
their assigned Views; Bottom Panel tabs them. This remains a fixed product set,
not an extension-contributed View registry.

### Complete, bounded, lazy active-Tab Outline

The shared Outline projects the active Tab's complete structural **address
tree** within existing collection limits. It is collapsed by default and
expands lazily: for example, a Parquet file may expose every Row Group address
reported by its bounded metadata contract without preloading every Row Group's
Column Chunks or physical Pages. Large direct-child sets use bounded range
nodes or existing paged loaders rather than mounting an unbounded DOM or
inventing unloaded evidence.

Column paths are schema-scoped structural labels, not ownership of the richer
Column Chunk statistics page. When a Row Group or bounded Column range is
disclosed, Outline projects paths from the already-retained native structure
arena through an independent request lane. The Session accumulates those small
labels for the current Parquet subject, so replacing the route-owned Column
Chunk window does not make names disappear. Outline, Structural Quick
Navigation, and Breadcrumbs resolve names through that one directory. A Paimon
child uses the same projection through its walk-minted File Reference. None of
these label projections performs a source-path stat or reopen.

The Outline owns neither the addresses nor the evidence behind them. It derives
format-valid nodes from the active File/Run Tab and current bounded evidence,
dispatches existing typed navigation or load actions, and owns only disclosure
state. It never creates a Route, Session, Run, file offset, manifest reference,
Projection Node Reference, or native read shortcut. The Command Center and
Structural Quick Navigation may keep their narrower bounded/current-trace
projections; the full shared Outline does not widen those interfaces.

When the active Run Tab is on Plans, the selected single-Artifact Plan
operator Inspector appears below the structural tree in Outline rather than
beside the Plan canvas in Editor. The Editor publishes only presentation IDs —
Tab/Run, mode, Artifact, Projection node, and representation — and Outline
resolves them against that Run Tab's immutable Plan evidence. Raw and Phase
Pair views expose no single selected-operator Inspector. This bridge owns no
Plan evidence or selection identity and makes no cross-Artifact or cross-Run
node claim.

### Results is a Tool projection

Results renders in the Results Tool View rather than as a table inside the
central Editor route. For an active File Tab it projects that Session's Latest
successful Run; for an active Run Tab it projects that Tab's exact immutable
`QueryResult` snapshot and never falls back to a newer Session Run. The Tool
View retains the existing bounded preview and authoritative total semantics and
creates no query, Run, or result evidence.

The typed Run `Results` Route remains valid so existing navigation and saved
in-memory Tab state do not change meaning. During this migration its Editor
leaf is a small bridge that explains and reveals the Results Tool; it is not a
second result table.

### Structural Breadcrumb follows the pinned upstream presentation

The Structural Breadcrumb keeps Prisena's typed Route ancestry, validation,
navigation actions, semantic color, and active highlighting, but its row,
icon, separator, truncation, and focus/selection geometry adapt the pinned
Code-OSS 1.132 Breadcrumb control. This is presentation reuse behind the local
`PaneNavigation` adapter, not an import of Code-OSS editor, menu, context-key,
or Workbench services.

## Consequences

An empty Secondary Sidebar is now useful before a View is assigned, and title
layout controls have local, predictable scope. Activity Bar semantics become
narrower while the title controls remain the region-level entry point.

The Outline can be substantially larger than the old current trace, so it must
stay bounded, lazy, virtualizable or range-grouped where needed, and collapsed
by default. Loading more address evidence continues through existing typed
Session actions. Moving the Plan Inspector into Outline increases the
Secondary Sidebar's useful width but removes a competing column from the Plan
canvas.

Results becomes a reusable active-context Tool without weakening immutable Run
Tabs. A File Tab's Results projection may advance when its Latest successful
Run advances; a Run Tab's projection cannot. Keeping the typed Results Route as
a bridge avoids an ownership migration disguised as a visual change.

The working-tree implementation passed a fresh build/test and required-size
light/dark Browser Mock gate on 2026-08-08. Native WKWebView pointer, drag/drop, resize,
title-drag, source, Session, query, and Plan-selection behaviour remains a
separate acceptance boundary.

## Rejected alternatives

- **Hide an empty region automatically.** Rejected because the owner needs a
  visible destination before moving a View there and because it conflates
  assignment with visibility.
- **Keep Outline as only the current path.** Rejected because it cannot browse
  sibling Row Groups or other known structural addresses without first
  navigating through the Editor.
- **Eagerly load every descendant into Outline.** Rejected because it bypasses
  bounded paging, inflates native reads and DOM size, and turns presentation
  disclosure into evidence ownership.
- **Duplicate Results in Editor and Bottom Panel.** Rejected because two live
  tables obscure which Run snapshot is being projected and waste the central
  inspection canvas.
- **Store selected Plan evidence in Tool Dock state.** Rejected because Tool
  layout may carry presentation IDs only; immutable Run evidence remains with
  the Run Tab.
- **Adopt the Code-OSS Breadcrumb runtime.** Rejected under ADR-0032 because
  its internal services are not a React component seam and would compete with
  typed Prisena Routes.

## References

- [ADR-0032: Reuse bounded Code-OSS visual primitives through Prisena adapters](0032-reuse-bounded-code-oss-visual-primitives.md)
- [ADR-0034: Adopt a presentation-only Tool Dock Layout](0034-adopt-a-presentation-only-tool-dock-layout.md)
- [VS Code 1.132 upstream reuse manifest](../UPSTREAM_VSCODE.md)
- [Local Acceptance](../LOCAL_ACCEPTANCE.md)
