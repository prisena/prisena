# Workbench projection seam prototype

> PROTOTYPE — browser Mock, throwaway, not production evidence.

Decision recorded 2026-08-05: variant B graduated into the production
Workbench projection seam. The reducer remains hosted by `App.tsx`; scoped
Layout, Pane, and action Contexts distribute structurally shared bindings, while
entry-drag state and scroll memory remain presentation-local. This prototype is
retained only as disposable decision evidence and may be archived after the
File/Run Tab native recheck.

Three React arrangements of the same dense Session Workspace fixture, switchable
with `?variant=A|B|C` on one throwaway route:

- A — Stabilized Props: structurally shared reducer projections and memoized
  callbacks, while drag state still threads through the recursive Split Tree.
- B — Scoped Context: Workspace, layout, Pane, and active Inspection Session
  projections are distributed by scope; drag/drop and scroll memory stay in
  presentation-local owners.
- C — Selector Store: narrow `useSyncExternalStore` subscriptions provide a
  performance ceiling while testing whether moving the reducer host outside
  React is justified.

The fixture exposes two Panes, twelve Tabs per Pane, 100 Column Chunk cards per
Pane (200 mounted cards total), a
500-row Result fixture with a 32-row mounted window, and a 100×64 Preview fixture
with an 18-row mounted window. The React Profiler and render probes reset on each
variant switch. Use one scenario at a time, reset counters between scenarios,
and compare which unrelated projections re-render.

All variants retain the same `tablist`/`tab` semantics, roving `tabIndex`,
click activation, and Arrow Left/Right/Home/End keyboard behavior. Each Pane
keeps scroll memory in a presentation-local ref rather than reducer state.

## Browser sample

One development-mode sample on 2026-08-05 produced the following render-probe
attempts. React Strict Mode intentionally makes each affected component report
twice per commit; durations are directional, not a cross-machine benchmark.

| Scenario | A — Props | B — Context | C — Store |
| --- | --- | --- | --- |
| 24 drag frames | Root, Split, both Panes, Drag ×48; 32.8 ms | Drag ×48; 3.1 ms | Drag ×48; 3.5 ms |
| Mutate inactive Session | Root, Split ×2 | Root, Split ×2 | no component probe attempts |
| Activate next Tab in Pane A | Root, Split, Pane A, Session A ×2 | Root, Split, Pane A, Session A ×2 | Pane A, Session A ×2 |

The working recommendation is B: narrowly scoped, memoized Context values
deliver reducer-owned projections and stable actions while presentation-only
drag state stays beneath that seam. It achieves the high-frequency isolation of
C without moving the canonical reducer host outside React. C remains useful as
the performance ceiling if later profiling demonstrates that root/Split commits
from inactive reducer changes are materially expensive.

Run from the repository root:

```bash
bun run prototype:workbench-projection
```

This prototype does not call `inspectorApi`, change the reducer, create native
evidence, implement mixed Inspection/Query Tabs, or establish a second
frontend/native seam.
