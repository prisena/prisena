# Mature Tauri/React workbench prototype

> Decision: deferred. Comparison and Evidence Observatory remain outside the
> current product scope. Archive when its observations enter a future
> Comparison ADR, or delete it if that milestone is dropped; do not evolve it
> alongside the File/Run Workbench.

This throwaway, browser-only prototype asks whether format-native Inspection
Documents can move from tabs-first inspection into explicit Comparison and
evidence observation without losing native focus or silently rebinding Plan
evidence. The Workspace shell still does not understand Row Groups, Manifests,
or database storage. It intentionally avoids macOS visual imitation and uses
static mock evidence only.

Run it with one command:

```bash
bun run prototype:workbench
```

Open:

```text
http://127.0.0.1:1420/mature-workbench-prototype.html?variant=A
```

Use the corner switcher or the shared `Alt+←` / `Alt+→` chord to compare:

- **A — Docked Inspector:** tabs-first source explorer, optional independent
  editor split, an explicit `Compare in Studio` transition, bottom evidence
  panel, and contextual inspector.
- **B — Comparison Studio:** drag a Document badge or active Document Tab into
  participant A/B, drag or keyboard-resize the relationship divider, swap
  participants, open either participant in the Observatory, and reset the
  in-memory layout. Selection linking is visibly unavailable because the mock
  provides no Comparison Capability, Bridge, or Alignment.
- **C — Evidence Observatory:** a resizable evidence matrix that keeps the
  chosen participant's native focus, the other revision-scoped participant as a
  dynamic pinned reference, Run/Target-bound Plan evidence, and details in view.

The product-like transition spine is A → B → C, with explicit return actions.
The floating A/B/C switcher remains a prototype control rather than a product
navigation element. It preserves the same in-memory context so each structural
view can be evaluated against identical state.

Plan evidence follows the four current native DataFusion Artifact phases and
can be viewed as an operator Map, an Execution Profile where actual metrics
exist, or Raw text. Map and Profile are explicitly labeled derived static mock
projections; Raw remains the authoritative evidence sample. Operator cards link
back to their source line rather than claiming stable backend node identities.

Appearance, density, native selections, tab assignment, split sizes, Plan stage,
and Plan representation are in-memory only. Dragging copies a read-only mock
Document into a Pane; it does not mutate any source or assert semantic
equivalence. A Parquet/DataFusion Plan is shown only when the focused or pinned
context contains the Parquet Target Revision bound to its mock Execution Run.
The prototype does not call Tauri, Rust, DataFusion, local files, databases, or
remote storage.
