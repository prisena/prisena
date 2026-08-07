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
| `theme-chrome` | Superseded | ADR-0029 selected the VS Code-shaped Shell on macOS-native chrome; the token retune landed instead of a session-only theme-pack flow | Archived 2026-08-07 by ADR-0029; assets removed from the tree, history retains them |
| `vscode-shell` | Graduated | Visual target for the implemented Shell; updated to the ADR-0030 floating-card grammar so the retained artifact matches what shipped | Archive after the next native File/Run Tab recheck exercises the Shell |

New prototype work must add an owner question, decision deadline or triggering
milestone, and archive condition to its README before growing beyond a minimal
fixture.
