# Page-managed workbench tabs prototype

> PROTOTYPE — browser Mock, throwaway, not production behavior.
>
> Decision: superseded by ADR-0018 on 2026-08-05. Preview/pin lifecycle and
> route-level Tabs were rejected. Production Tabs bind to one File Session or
> one immutable successful Run, while structural depth stays inside a File Tab.
> Retain only until the ADR-0018 native recheck, then archive or delete it.

Question: how should a VS Code-like Tab layer automatically manage open Prisena
pages without making every page permanently occupy the strip?

- A — Classic Editor Tabs: one familiar horizontal strip. Preview pages are
  italic, but preview ownership is visually implicit.
- B — Pinned + Preview: pinned pages and the single replaceable preview slot are
  separate. This makes the automatic lifecycle visible and is the selected
  primary direction. Its Structural Breadcrumb is a smaller secondary row
  contained inside the editor navigation frame rather than a peer content bar.
- C — Open Pages Rail: vertical grouped tabs preserve long titles and scale to
  larger working sets, at the cost of editor width.

All variants share the same in-memory behaviors:

- single-click an Explorer item to open or reuse one Preview page;
- double-click to pin a stable page;
- close the active page and automatically activate its right neighbor, then its
  left neighbor when no right neighbor exists;
- click or use Arrow Left/Right/Home/End to activate another tab;
- keep click and double-click available by starting pointer drag only after a
  five-pixel movement threshold;
- keep dirty, pinned, preview, and active states visible.

Run from the repository root:

```bash
bun run prototype:workbench-tabs
```

This prototype deliberately treats Tabs as open **pages**, not as Inspection
Sessions. Selecting this direction requires a separate product/state decision;
the prototype does not change `inspectorWorkspaceState`, IPC, native Sessions,
or revision ownership.
