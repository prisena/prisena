# Docking Workbench prototype

> PROTOTYPE — Browser Mock, in-memory and throwaway. It is not runtime or
> native evidence and does not add a shell Terminal.

> **Selected and frozen:** the owner selected Docking Workbench Variant A on
> 2026-08-08. [ADR-0034](../../../docs/decisions/0034-adopt-a-presentation-only-tool-dock-layout.md)
> is the durable contract. This page is decision evidence only and must not
> evolve as a parallel production implementation.

Question tested: should Prisena adopt a VS Code-shaped
`Part → ViewContainer → View` layout, and how much of the tool-docking platform
should graduate into the real Workbench? The owner-selected answer is frozen in
ADR-0034; the alternatives below remain only as review evidence.

- `?variant=A` — **Modern UI Parts**: Explorer in the Primary Side Bar, the
  active-Tab Outline in the Secondary Side Bar, and a non-shell Evidence View
  in the Bottom Panel. This most directly tests the owner's reference.
- `?variant=B` — **Stacked Tool Deck**: Explorer and Outline share one left
  stack; the right side and Bottom Panel stay hidden until a View moves there.
- `?variant=C` — **Tabbed Edge Docks**: each Tool area shows one active View at
  a time, reducing vertical stack pressure while keeping all areas movable.

All three variants now share one Code-OSS 1.132 visual baseline. It combines
the `2026 Light` / `2026 Dark` theme roles with the separately gated
`workbench.experimental.modernUI` style overrides: transparent shell chrome,
8px floating Part corners, the upstream 4px-leading/2px-trailing spacing
grammar, 32px Tab rows with 24px neutral pills, a 22px resting-transparent
Command Center, the 13/12/11px type ramp, and three-dot resize sashes. The
variants compare placement and stacking only; they no longer switch between a
classic full-bleed shell and a modern floating shell.

The Editor host carries one neutral 1px hairline. This matches upstream: Modern
UI's `editorBorder.css` outlines the Editor Part and routes every floating card
border to the shared `surface.border` token. ADR-0037 corrects the earlier note
here and in ADR-0034 that described the hairline as a deliberate deviation. It
is not an accent or focus perimeter.

Every variant supports the same presentation-only interactions:

- drag any Tool View header between Primary, Secondary, and Bottom Panel;
- use the `L`, `R`, and `B` header buttons as a keyboard-accessible move path;
- resize both Side Bars and the Bottom Panel by pointer or keyboard separator;
- show or hide each region from the title controls;
- reveal a moved View from the Activity Bar without moving it back to default;
- inspect the complete placement state in the Status Bar.

The prototype deliberately keeps File/Run Tabs in the existing Editor Group
concept. It performs no file open, Session, Route, query, native, PTY, shell,
process, persistence, or telemetry operation.

Owner decision: graduate Variant A's floating four-Part grammar with Explorer,
active-Tab Outline, and the real read-only active-context Evidence projection
all movable among Primary Sidebar, Secondary Sidebar, and Bottom Panel. Keep
File/Run Editor Groups in the separate recursive Split Tree.

Decision trigger: resolved by owner review on 2026-08-08. Production
implementation and its automated/browser gate now pass; native acceptance
remains explicitly pending, and this Mock cannot satisfy it. The frozen page is
retained only for that native recheck, after which the disposable route/assets
should remain only in branch/history.

Run from the repository root:

```bash
bun run prototype:docking-workbench
```

Then open:

```text
http://127.0.0.1:1420/docking-workbench-prototype.html?variant=A
```
