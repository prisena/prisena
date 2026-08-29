# Unified middle-page design language prototype

> **PROTOTYPE / BROWSER MOCK / THROWAWAY.** Every value is static in-memory
> design evidence. This route calls no Tauri command, native adapter, local
> file, remote source, DataFusion engine, or mutation API.

Question tested: what should the **one unified middle-page grammar** be — the
single page-composition language that replaces today's mix of four page
containers, five header grammars, four bounded-collection framings, and three
detail-placement conventions — and how does it fuse with the shipped Workbench
frame?

The grammar is derived from what the data already agrees on across every
target kind (`src/types.ts`), not from any existing view:

- **Identity** — every target extends `InspectionTargetIdentity` (name, path,
  bound revision).
- **Claims** — at most four headline numbers, each with a *declared whole*
  (`of`), mirroring the `EvidenceMagnitude` rule that a number is comparable
  only if its denominator is stated.
- **Sections** — every evidence section carries **coverage** and
  **provenance** in its header, always. Coverage speaks the shared bounded
  vocabulary (`complete` / `window` / `sample` / `notRetained` /
  `unavailable` / `conflict`): a bound that was hit is not a collection of
  size zero, and absence always has a reason.
- **Section bodies** — exactly five body kinds cover every format: `facts`,
  `collection`, `fields`, `bytes`, `raw`.
- **Boundary** — a page-level account of what was read to produce the page
  (the `RemoteReadSummary` shape) plus warnings.

Five mock cases prove the same grammar expresses every target kind plus a
Run: Parquet (deep containment: file → row group → column chunk → page),
Paimon (accounts, lineage vs current state, coverage states, conflict rows),
ORC (index/data planes, three parallel tracks, a `notRetained` budget hit),
CSV (a read contract and an *explicit* absence of physical structure), and a
query Run (statement, pruned scan account, remote read boundary).

This is UI prototype sub-shape A in spirit: the variants render inside the
production `AppChrome`, `WorkbenchDockHost`, theme, and `StatusBar`; the tab
strip, breadcrumb, Explorer, and Outline are static mock subtrees speaking
the same containment addresses.

Run exactly one command from the repository root:

```bash
bun run prototype:unified-middle-page
```

Open:

```text
http://127.0.0.1:1420/unified-middle-page-prototype.html?variant=A
```

Use the floating switcher or Left/Right Arrow keys outside controls:

- `?variant=A` — **Evidence Spine**: one narrative column with a fixed
  reading order (identity → claims → sections → boundary); a drill swaps the
  page and grows the breadcrumb.
- `?variant=B` — **Containment Navigator**: the physical containment tree is
  a persistent in-page rail; the canvas shows the selected node; navigation
  never leaves the page.
- `?variant=C` — **Account Grid**: every claim and section is one uniform
  account card in a dense grid; a card focuses to full width; no prescribed
  reading order. **Selected.** See [EVALUATION.md](EVALUATION.md).

All three variants share the *vocabulary* (tones mapped to the `--level-*`
frame tokens, coverage/provenance chips, the five body renderers) and disagree
only about *page composition* — the exact layer where production is currently
inconsistent (`SessionRoute.tsx`'s four page containers and per-format height
oracles).

Owner question deadline: settle the composition grammar before unifying
`SessionRoute` page containers in production.

Archive condition: after the selected variant and any borrowed details are
recorded, retain this only as throwaway branch/history evidence; do not evolve
it beside production.

The route is absent from `src/`, the production `index.html`, and Vite's
production input. `bun run build` neither reaches nor packages it. Its
explicit development-only switcher is also gated by `import.meta.env.DEV`.
