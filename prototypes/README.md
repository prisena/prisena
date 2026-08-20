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

## Reading them

A spike shows what the product looked like *when the spike was written*. Where a
spike and `src/` disagree, `src/` is right. In particular
`workbench-tab-management/WorkspaceTabDnd.tsx` is an early copy of
[`src/components/WorkspaceTabDnd.tsx`](../src/components/WorkspaceTabDnd.tsx);
the shipping version has since grown whole-group dragging, spring-loaded tab
activation, and the split-toggle modifier, none of which are here. Do not port
code out of a spike without checking what `src/` already does.
