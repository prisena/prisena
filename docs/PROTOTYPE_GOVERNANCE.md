# Prototype Governance

- **Status:** Active inventory
- **Reviewed:** 2026-08-05

Throwaway routes answer bounded design questions. They are never runtime or
native evidence, do not define product state, and stop evolving after their
learning either graduates or is rejected. A retained prototype is disposable
decision evidence, not a parallel implementation.

| Prototype | Decision state | Production outcome | Archive condition |
| --- | --- | --- | --- |
| `workbench-projection` | Graduated | Scoped Context projection is implemented in the Workbench | Archive after the File/Run Tab native recheck |
| `plan-map` | Graduated | Direct surface, pure model, focused viewport hook, and bounded rendering are implemented | Archive after Map keyboard/viewport browser acceptance |
| `workbench-tab-management` | Superseded | ADR-0018 binds Tabs to Files and immutable Runs; preview/pin and route-level Tabs were rejected | Archive after ADR-0018 native recheck |
| `sidebar-workbench` | Superseded in part | Workspace Explorer and Pane-local Tabs graduated; its older Session-local Query Tab model did not | Archive after ADR-0018 native recheck |
| `mature-workbench` | Deferred | Comparison and Observatory remain outside current scope | Archive when the current prototype evidence is captured in a future Comparison ADR, or delete if that milestone is dropped |
| `theme-chrome` | Deferred | Current system/light/dark ThemeProvider remains authoritative | Archive when a window-chrome ADR selects a direction, or delete if no chrome redesign milestone is scheduled |
| `vscode-shell` | Accepted | Visual target for the VS Code-shaped Shell map (issue #60): Dark/Light Modern grammar, region composition per issue #62, Status Bar per issue #63; consumed by the Shell skeleton and token reskin slices | Archive after the Shell-direction ADR (issue #67) records graduation; delete instead if map #60 is abandoned |

New prototype work must add an owner question, decision deadline or triggering
milestone, and archive condition to its README before growing beyond a minimal
fixture.
