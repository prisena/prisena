# Paimon Deep Inspection navigation prototype

> **PROTOTYPE / BROWSER MOCK / THROWAWAY.** Every value is static in-memory
> design evidence. This route calls no Tauri command, native adapter, local
> file, remote source, DataFusion engine, or mutation API.

Question tested: how should a user navigate and relate the **Current Revision
Account**, **Revision Change Account**, **Query Scan Account**, and
format-native **Physical Artifact Detail** inside Prisena's existing Workbench
without moving evidence into presentation state or confusing logical table
rows with Physical File Rows?

This is UI prototype sub-shape A: the three variants render inside the real
production `WorkbenchDockHost`, pure Tool Dock state machine, App Chrome,
theme, and layout controls. Only the Editor, Outline, Explorer, and contextual
Tool projections are static mock subtrees.

Run exactly one command from the repository root:

```bash
bun run prototype:paimon-deep
```

Open:

```text
http://127.0.0.1:1420/paimon-deep-inspection-prototype.html?variant=A
```

Use the corner switcher or the `Alt+←` / `Alt+→` chord:

- `?variant=A` — **Evidence Spine**: a route-local explanation spine leads
  from claim to provenance to bounded authority. Recommended.
- `?variant=B` — **Question Canvas**: diagnostic questions are the primary
  affordance and open compact evidence chains.
- `?variant=C` — **Dense Navigator**: a master/detail ledger favors expert
  scanning and keyboard density.

Each variant has to reach all six accounts through its own affordances. The
cross-Tab **Fixture walkthrough** strip above the Editor content is review
scaffolding, not a fourth navigation hypothesis, so it stays folded until you
open it.

All three variants share one in-memory state — deliberately *not*
complete-by-construction — and can exercise:

1. a head-bound Current Revision Account at Snapshot 214, and a historical
   Session whose independent provider cross-check disagrees;
2. an Open-retained History Inventory that is terminal, not complete (200 of
   214 committed Snapshots retained), opening the oldest retained Snapshot 15
   as a new independent File Tab/Session, and a same-branch ordered Revision
   Change Account;
3. typed partition/bucket exploration and Physical File Rows in Preview;
4. one immutable Run Tab's illustrative pruned Query Scan Account; and
5. Avro, deletion-vector, and HASH physical-detail mock states.

Owner question deadline: settle the navigation hierarchy before the final
Paimon Deep Inspection implementation specification is closed.

Archive condition: after the selected variant and any borrowed details are
recorded in the Wayfinder prototype ticket and final specification, retain this
only as throwaway branch/history evidence; do not evolve it beside production.

The route is absent from `src/`, the production `index.html`, and Vite's
production input. `bun run build` neither reaches nor packages it. Its explicit
development-only switcher is also gated by `import.meta.env.DEV`.
