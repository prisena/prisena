# ADR-0036: Project current-data previews through Results

- **Status:** Accepted; implemented; focused automated/build and Browser Mock
  spot reacceptance passed 2026-08-09; native acceptance pending
- **Date:** 2026-08-09
- **Decision owners:** Repository owner and prototype maintainers
- **Supersedes in part:** ADR-0035's Results projection limited to Execution
  Runs and the earlier placement of File-owned current-data preview below the
  Editor route
- **Preserves:** File-Tab-, Session-, Revision-, Route-, and scope-local preview
  ownership; preview paging and limits; Latest Run independence; immutable Run
  Tabs; typed Routes; ADR-0034/0035 presentation-only Tool Dock; ADR-0032's
  bounded Code-OSS reuse

## Context

Owner review found that **Query current data** still expanded a large table
inside the central evidence Editor while SQL output used the movable Results
Tool. That split made the same product word, Results, point at two different
places and let a data table consume the structural route's vertical space.
The review also exposed two Shell-adapter defects: conditionally removing the
Primary Sidebar shifted the Editor into the wrong CSS Grid track, and the
Activity Explorer button only revealed an already-visible View instead of
toggling it.

The requested visual fidelity is the pinned Code-OSS 1.132 Modern UI. Prisena
can adapt its bounded CSS rules and Codicons, but cannot import the Code-OSS
Workbench runtime without also importing its dependency-injection, registry,
theme, menu, storage, and imperative layout ownership. Local typed layout and
Workspace reducers therefore remain authoritative.

## Decision

The Results Tool projects a closed active-context union:

1. an active File Tab's current route-local `InspectionPreviewState`, when one
   exists;
2. otherwise that File Tab's Session Latest successful Run; or
3. an active Run Tab's exact immutable `QueryResult` snapshot.

Completing a current-data request, including an explicit unavailable or failed
result, reveals and activates Results in its current Tool region. Completing a
successful SQL query continues to reveal the same Tool View. The File Editor
retains the **Query current data** action and structural evidence but renders no
second preview table. Dismissing the preview clears only the File Tab's existing
preview state; if a Latest Run exists, Results then falls back to that Run.

This is a presentation relocation, not an ownership migration. Preview paging
still dispatches the existing Session actions and remains keyed by the File
Tab's Session, Revision, Route scope, request, and offset. It creates no SQL,
Run ID, Plan, batch evidence, or Bottom-Panel-owned data.

The Shell uses explicit named CSS Grid areas for Activity, Primary, Editor,
Secondary, and Bottom slots so removing one Region cannot reassign another.
The Activity Explorer item calls the same named-View toggle as Command Center;
it hides or reveals Explorer at its current placement.

Tool headers and Editor Tabs adapt the pinned `paneHeaders.css`, `tabs.css`, and
`fontRamp.css`: 28px Tool headers, 32px Tab strips, 24px borderless pills, 4px
radius/gap, 12px semibold Tool titles, 13px semibold Tab labels, and neutral
theme-derived active/hover fills. Tool View pointer drops resolve a target
Region and insertion index; keyboard menus expose earlier/later ordering plus
movement among the three fixed Regions. The local Dock module remains the only
layout state owner.

## Consequences

The central Editor stays structural while all bounded row windows use one
movable Results surface. Results can change kind when active context changes,
so its header and accessible description must distinguish current-data preview,
File Latest Run, and immutable Run snapshot.

Explicit Grid placement removes conditional-DOM auto-placement bugs. Indexed
drops and keyboard reorder make movement deterministic without admitting
arbitrary floating coordinates, detached windows, persistence, or extension
View registration.

The focused automated tests and frontend build passed on 2026-08-09. A Browser
Mock spot check verified Primary hide/restore, Activity toggle, preview
completion activation, absence of an Editor duplicate, and Results movement
between Bottom and Secondary. Required-size light/dark and native WKWebView
reacceptance remain separate gates.

## Rejected alternatives

- **Keep current-data preview in Editor and duplicate it in Results.** Rejected
  because two live pagers obscure ownership and waste the evidence canvas.
- **Convert current-data preview into a Run.** Rejected because it has no SQL,
  Plan, full drain, immutable Run identity, or Run lifecycle.
- **Import the Code-OSS Workbench runtime.** Rejected because its service graph
  would compete with Prisena's React DOM, Tool Dock state, Workspace reducer,
  typed Routes, i18n, and native boundary. Bounded MIT CSS/icon adaptation stays
  the accepted seam.
- **Allow unbounded free-floating Tool windows.** Rejected because only the
  three in-window Tool Regions are admitted; detached windows and persistence
  require separate product, lifetime, and security decisions.

## References

- [ADR-0032: Reuse bounded Code-OSS visual primitives through Prisena adapters](0032-reuse-bounded-code-oss-visual-primitives.md)
- [ADR-0035: Refine Tool regions and active-context projections](0035-refine-tool-regions-and-active-context-projections.md)
- [VS Code 1.132 upstream reuse manifest](../UPSTREAM_VSCODE.md)
- [Local Prototype Acceptance](../LOCAL_PROTOTYPE_ACCEPTANCE.md)
