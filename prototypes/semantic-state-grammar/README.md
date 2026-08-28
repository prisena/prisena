# Semantic State Grammar — throwaway prototype

> **PROTOTYPE / STATIC FIXTURE / THROWAWAY.** This route calls no Tauri
> command, filesystem source, remote provider, query engine, persistence, or
> mutation API. Every value is an explicit in-memory fixture.

Question tested for [Prototype Evidence, Status, Action, and parametric motion
grammar](https://github.com/prisena/prisena/issues/208): how should Prisena
compose operational state around a stable Semantic Mark without letting origin,
evidence, availability, activity, selection, or danger repaint the thing
itself?

The recommended candidate is a fixed-slot grammar:

1. **Base identity** always owns its role/target color and is never replaced.
2. Adapter **origin**, **Evidence provenance**, and **completeness** occupy
   separate slots; Plan contract is another independent, optional typed fact.
   Before Session publication, completeness and availability are explicitly
   absent rather than mislabeled `notRetained` or `unavailable`.
3. **Operational Status**, namespaced **Availability**, **Loading**, and
   **Action** remain independent adjacent companions.
4. Selection, focus, and hover belong only to the containing row/control.
5. At 12/16 px, companions remain adjacent; no triple-overlay badge stack is
   admitted.

The fixtures intentionally keep these facts independent: native is not
success, browser mock is not warning, truncated is not failure, available is
not success, and not-retained is not unavailable. A Deletion Vector keeps its
categorical base color even beside a danger/failure companion.

Source drift is also split honestly: retained Structure remains complete while
`LiveRead.unavailable` reports that a fresh source read cannot proceed. Open
frames publish neither completeness nor availability until the Session exists.

## Variants

- `A — Workbench`: real 32 px rows, 28 px headers, and 22 px actions across
  ready, capturing, warning, failed, canceling, query-disabled,
  structure-unavailable, source-drift, and browser-mock scenarios, plus a
  long-name bulk-capture branch whose nested Row Group and Data Page rows push
  the indent against the three fixed companion columns. Each companion axis owns
  one x position down the whole tree, and a Row containment card renders hover,
  selection, and selection with keyboard focus on the same 32 px row.
- `B — Composition Lab`: independently adjustable typed axes, 12/16/24/32 px
  specimens, selectable Base, Light/Dark and container-selection controls,
  live legal/illegal-combination diagnostics, before/after base-color proof,
  and monochrome, forced-color, and color-vision simulations. Availability
  retains Structure, Query, Provider, Connection, and LiveRead namespaces.
- `C — Lifecycle Theater`: Open, Cancel, Preview replacement, and Source Drift
  timelines with play/pause/step, normal/reduced-motion comparison, live copy,
  bounded counters, and no fabricated percentage or ETA. The Page Detail
  cancel lane freezes six outstanding reads at acceptance and retains terminal
  `6 / 6` drain evidence.

Run from the repository root:

```bash
bun run prototype:semantic-state-grammar
```

Open:

```text
http://127.0.0.1:1423/semantic-state-grammar-prototype.html?variant=A
http://127.0.0.1:1423/semantic-state-grammar-prototype.html?variant=B
http://127.0.0.1:1423/semantic-state-grammar-prototype.html?variant=C
```

Use the corner switcher or the `Alt+←` / `Alt+→` chord. The
switcher is rendered only under `import.meta.env.DEV`. Reload resets all state.

## Decision to capture after review

Prefer the fixed-slot grammar if the Workbench and lifecycle variants remain
readable at real density. The production implementation should compile the
accepted typed state into accessible companions rather than promote this
prototype code.
