# Design prototypes

Throwaway design spikes. Each one answers a layout or interaction question that
was easier to settle by building it than by arguing about it, and each is frozen
at the moment its question was answered.

These are **not** part of the product. They live outside `src/` so that:

- `bun run build` does not type-check them. Production compiles `tsconfig.app.json`,
  which covers `src` only.
- Searching `src/` for a component returns the one that ships, not a spike's
  older copy of it.

They are still checked on demand:

```bash
bun run typecheck:prototypes
```

Each is served by Vite from its own root HTML entry — see the `prototype:*`
scripts in `package.json`.

[`prototypes-index.html`](../prototypes-index.html) lists all thirteen with the
question each was built to settle, its governance state, and a direct link to
every variant:

```bash
bun run prototype:index
```

It is hand-maintained — a new prototype or a renamed variant has to be added
there too.

## The harness

Every spike mounts inside [`harness/PrototypeHarness.tsx`](harness/PrototypeHarness.tsx)
(or `PrototypeBaseline`, for `icon-glass`, which has no variants to switch).

```tsx
return <PrototypeHarness variants={VARIANTS} defaultTone="dark">
  {(variant) => <div className={`x-prototype is-variant-${variant}`}>…</div>}
</PrototypeHarness>;
```

The harness owns the parts no spike set out to design, and which each of them
had previously re-decided on its own:

- **The `?variant=` route** and its keyboard chord (`Alt+←` / `Alt+→`). A bare
  arrow key competed with every spike that gave arrows their own meaning, and
  the guard that kept them apart counted `button` as a text field — so the chord
  died as soon as anything was clicked, and in `settings-page` the same guard
  swallowed Escape.
- **Surface tone**, as a property of the page rather than of a panel. Read it
  with `useSurfaceTone()`. Tone used to be component-local, so a "Light" button
  lit one panel while the page stayed dark around it — every light specimen was
  judged under simultaneous contrast, on spikes whose whole subject is colour.
  Point the spike's body background at `var(--harness-page-bg, <old value>)`.
- **The baseline interaction rules** in [`harness/harness.css`](harness/harness.css):
  one `:focus-visible` ring, in a channel selection does not already use, and the
  review chrome parked in a corner instead of across the bottom of the layout
  being reviewed.
- **Hover recovery for clipped text** ([`harness/useAutoTitles.ts`](harness/useAutoTitles.ts)),
  so an identity string that gets ellipsised is still readable. No spike set
  `title` anywhere, and several clip strings that differ only inside the clipped
  region.

A spike may override any of it. The point is that it no longer has to decide it.

## Reading them

A spike shows what the product looked like *when the spike was written*. Where a
spike and `src/` disagree, `src/` is right. In particular
`workbench-tab-management/WorkspaceTabDnd.tsx` is an early copy of
[`src/components/WorkspaceTabDnd.tsx`](../src/components/WorkspaceTabDnd.tsx);
the shipping version has since grown whole-group dragging, spring-loaded tab
activation, and the split-toggle modifier, none of which are here. Do not port
code out of a spike without checking what `src/` already does.
