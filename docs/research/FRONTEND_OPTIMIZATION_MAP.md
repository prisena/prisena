# Frontend Optimization Map

> Archived 2026-09-27 under ADR-0155; historical input, not current instructions.

- **Status:** Active engineering map for the development application
- **Last updated:** 2026-09-22 (design-source retirement; earlier gate results remain dated below)
- **Scope:** Frontend structure, interaction consistency, visual-system
  foundations, performance boundaries, retired design evidence, and decisions
  required before scope-expanding work

This map turns the accepted frontend review into independently verifiable
slices. It does not change the File/Run Tab product model, reducer ownership,
native evidence contracts, or the frontend/native seam in `src/api.ts`.

## Completion contract

An item is complete only when its implementation has a focused interface,
relevant tests pass, `bun run build` and `git diff --check` pass, affected
architecture/product documentation is synchronized, and visual changes receive
the available Browser Mock checks. A scope-expanding item is complete for this
map only after an ADR either accepts implementation or explicitly retains the
deferral; an undocumented partial implementation does not count.

## Map

| ID | Priority | Slice | Status | Exit evidence |
| --- | --- | --- | --- | --- |
| F01 | P0 | Split Workspace state and Workbench presentation god files | Complete | `App.tsx` is a 348-line composition root over reducer, Session I/O, and source-lifecycle hooks; `InspectorWorkbench` delegates Pane navigation, Route content, and divider behavior; Plan Map delegates controls, nodes, connectors, evidence, overview, and viewport behavior; Workspace actions and Root generation/cursor transitions are separate from the Session/Tab reducer implementation. |
| F02 | P0 | Scoped Workspace projection instead of deep prop forwarding | Complete | Scoped providers distribute stable projected bindings/actions; unchanged Pane identities survive unrelated Session updates. |
| F03 | P0 | One source of truth for open/query single-flight | Complete | `useWorkspaceReducer` synchronously applies the same pure reducer before scheduling React state; reducer identity reports admission, mirrored open/query guard refs are gone, and duplicate/open-vs-run races have direct tests. |
| F04 | P0 | Shared utilities, hooks, and compact components | Complete | Clamp, observed size, Pager/page math, evidence-cell rendering, compression ratio, schema trace, and operator glyphs each have one source; the remaining `ArtifactNodePath` observer performs scroll reveal rather than size projection. |
| F05 | P1 | Pure Parquet presentation model | Complete | `parquetModel.ts` owns compression, coverage, and typed Page-label derivation with direct unit tests; React adapters only localize and render the result. |
| F06 | P1 | Consistent error ownership and recovery | Complete | Workspace and Session errors retain backend messages plus a typed category; inactive errored Sessions mark their Tabs, active owners render dismissible errors, and valid reload/preview/query actions remain the retry paths. |
| F07 | P1 | Spacing and typography scales | Complete | Repeated spacing and typography values consume `--space-*` and `--font-size-*` tokens in every theme, while deliberate dense evidence exceptions remain explicit. |
| F08 | P1 | Render and large-collection boundaries | Complete | Scoped projections plus memoized Pane/Route/Plan-node boundaries isolate content; VirtualTable compares structural column contracts after render without per-frame string allocation; Column Chunk cards remain bounded to one 100-item page and use offscreen rendering containment. |
| F09 | P1 | Shared geometry and paging constants | Complete | Plan Map geometry, inspection page sizes, table heights, and virtualization overscan have explicit model/configuration owners. |
| F10 | P2 | Prototype graduation and archival | Complete | All remaining design prototype pages, harness, entries, scripts, separate type-check configuration and README-only records were retired on 2026-09-22. The [retirement record](../PROTOTYPE_GOVERNANCE.md) links their fixed Git sources and preserves deferred design and outstanding native acceptance boundaries. |
| F11 | P2 | i18n completeness validation | Complete | ADR-0020 keeps the application English-only; all production static copy remains typed, and the prior literal `NULL` marker now uses the catalog. |
| F12 | P2 | Theme/layout/recent-source persistence decision | Complete — deferred | ADR-0019 rejects ad hoc WebView persistence and records the security, authorization, versioning, and migration contract required before implementation. |

## Closure record

All twelve slices are closed in code or by an explicit accepted decision. The
automated frontend gate passes with 246 tests and 1,302 assertions. Browser Mock
visual acceptance remains a separate manual workflow and native File/Run Tab
acceptance remains pending; neither is inferred from the automated gate.
