# Plan Map interaction and viewport seam — throwaway prototype

> Decision: graduated on 2026-08-05. The production Map now uses a direct
> surface, pure model, focused viewport hook, and bounded node/connector
> modules. Retain this mock only until Map keyboard/viewport browser acceptance,
> then archive it under `docs/` or delete it.

Three alternative decompositions of the current Plan Map, switchable with
`?variant=A`, `?variant=B`, or `?variant=C` on the standalone development route
`/plan-map-prototype.html`.

This is a `PROPOSED · MOCK` artifact for the Wayfinder ticket
“Prototype the Plan Map interaction and viewport seam.” It does not call Tauri,
parse authoritative Raw evidence, execute DataFusion, or change production Plan
contracts. The generated operator graphs and Raw strings are fixtures.

Run it with:

```bash
bun run prototype:plan-map
```

The variants deliberately disagree about the seam:

- **A — Topology Ledger:** one deep View Module and one event sink. Search,
  folding, viewport measurement, restoration, connector clipping, and keyboard
  policy remain internal.
- **B — Scene Protocol:** a pure transition Module produces a bounded scene and
  DOM effects for one of several compiled-in Representations. It explores the
  flexibility cost of an explicit intent/state/restoration protocol.
- **C — Direct Surface:** the common caller passes one Artifact-local Projection,
  controlled selection, and an optional opaque restoration store. A thin React
  shell hides the functional core and browser viewport implementation.

Each variant supports two MOCK Plan Artifacts. Change selection, search, folds,
scale, and scroll, switch Phase, then return to verify Artifact-local state
restoration. The state panel exposes captured interaction state and the bounded
render window. Raw stays visibly separate and authoritative within the mock.

The bottom switcher and left/right arrow keys change variants. Arrow keys are
ignored while an input, textarea, select, button, or contenteditable element is
focused. State is in memory only and disappears on reload.
