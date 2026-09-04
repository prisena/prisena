# Prototype Governance

- **Status:** Active inventory
- **Reviewed:** 2026-08-10

Throwaway routes answer bounded design questions. They are never runtime or
native evidence, do not define product state, and stop evolving after their
learning graduates, is rejected, or the route is parked. A retained prototype
is disposable decision evidence, not a parallel implementation.

| Prototype | Decision state | Production outcome | Archive condition |
| --- | --- | --- | --- |
| `workbench-projection` | Graduated | Scoped Context projection is implemented in the Workbench | Archive after the File/Run Tab native recheck |
| `plan-map` | Graduated | Direct surface, pure model, focused viewport hook, and bounded rendering are implemented | Archive after Map keyboard/viewport browser acceptance |
| `workbench-tab-management` | Superseded | ADR-0018 binds Tabs to Files and immutable Runs; preview/pin and route-level Tabs were rejected | Archive after ADR-0018 native recheck |
| `sidebar-workbench` | Superseded in part | Workspace Explorer and Pane-local Tabs graduated; its older Session-local Query Tab model did not | Archive after ADR-0018 native recheck |
| `mature-workbench` | Deferred | Comparison and Observatory remain outside current scope | Archive when the current prototype evidence is captured in a future Comparison ADR, or delete if that milestone is dropped |
| `theme-chrome` | Superseded | ADR-0029 selected the VS Code-shaped Shell on macOS-native chrome; the token retune landed instead of a session-only theme-pack flow | Archived 2026-08-07 by ADR-0029; assets removed from the tree, history retains them |
| `vscode-shell` | Graduated and archived | Variant A plus the owner-requested shared active-Tab Outline graduated through #77–#79 and passed #80 native acceptance | Archived 2026-08-08; disposable route/assets removed, ADR-0031 and git history retain the evidence |
| `docking-workbench` | Graduated; frozen for native recheck | [ADR-0034](decisions/0034-adopt-a-presentation-only-tool-dock-layout.md) Variant A is implemented with movable Explorer, active-Tab Outline, and real active-context Evidence projections across Primary/Secondary/Bottom regions; automated/browser gates pass and native acceptance remains explicit pending | Retain only through the native recheck, then archive the disposable route/assets; ADR-0034, acceptance record, and history remain durable evidence |
| `spikes/gpui-workbench` | Parked and archived | [ADR-0038](decisions/0038-park-the-gpui-native-workbench-route.md) keeps Tauri and React as the active route while preserving the shell-independent Rust kernel and explicit GPUI revisit conditions | Archived 2026-08-10; disposable workspace removed, while ADR-0038, the integration-seam research, map and child-issue records, and earlier scaffold commits retain the evidence they captured |
| `account-gradient` | Graduated | [ADR-0076](decisions/0076-order-account-cards-by-evidence-depth.md) selected the body-kind escalator: `AccountGridPage` orders accounts by evidence depth, `bodyKind` is required on every card, and reason-only accounts take one line at the page's foot | Archive once the escalator has passed native acceptance; the route's non-selected variants already no longer reproduce, since the shell now does the ordering they demonstrated |
| `paimon-quick-look` | Graduated | [ADR-0087](decisions/0087-adopt-the-quick-look-account-and-picture-body.md) landed the heat matrix as the Quick Look Account and the `picture` body kind: one standard card (`QuickLookCard`) drawn from a bounded zero-I/O native projection for every format (Parquet, ORC, Avro, CSV as `notApplicable`, Paimon, Iceberg, Delta, Hudi), per-layer subjects that drill through the app's own routes, two states of detail (folded / all) kept per Tab, colour against the even share and both margins horizontal; `docs/QUICK_LOOK_LANDING_PLAN.md` records every phase; the native recheck of smoke step 14 passed on 2026-09-04 and ADR-0087 is Accepted | Archived 2026-09-04 to the throwaway branch `archive/paimon-quick-look` (at `993e108`, the last commit that carries it); the disposable route, assets and the `prototype:paimon-quick-look` script left the tree, while ADR-0087, the landing plan, that branch and git history retain the evidence, including `EVALUATION.md` (closed 2026-09-03) |

New prototype work must add an owner question, decision deadline or triggering
milestone, and archive condition to its README before growing beyond a minimal
fixture.
