# ADR-0037: Move the Panel and Editor Groups by drag, on corrected Modern UI metrics

> [!WARNING]
> **"Layout still does not persist" superseded by
> [ADR-0173](0173-remember-the-workbench-layout-and-presentation-choices.md).**
> Placements are now remembered across restarts. The original body is
> preserved.

> [!NOTE]
> **Side-docked Panel bounds amended by
> [ADR-0174](0174-let-every-workbench-boundary-follow-the-pointer.md).** Its
> "Sidebar-like bounds" are now Code-OSS's 170px Side Bar minimum with no
> fixed ceiling. The original body is preserved.

- **Status:** Accepted; implemented; focused automated tests and frontend build
  passed 2026-08-09; Browser Mock spot check passed 2026-08-09; native
  acceptance pending
- **Date:** 2026-08-09
- **Decision owners:** Repository owner and prototype maintainers
- **Supersedes in part:** ADR-0034's claim that the Editor hairline deviates
  from upstream, its fixed Bottom-only Panel placement, and ADR-0029's 38px
  title bar and 44px Activity rail metrics
- **Preserves:** ADR-0031's four role planes and accent budget; ADR-0032's
  bounded Code-OSS reuse; ADR-0033's recursive directional Editor Groups;
  ADR-0034's presentation-only Dock boundary and its ban on layout persistence;
  ADR-0036's named Grid areas and Results projection

## Context

A survey of the pinned Code-OSS 1.132 sources found that one premise recorded in
ADR-0034 is wrong. `contrib/styleOverrides/browser/media/editorBorder.css` gives
the Modern UI Editor Part a one-pixel `editorGroup.border` and an eight-pixel
radius, and redirects the Sidebar, Auxiliary Bar, Panel, and Editor borders to
the shared `surface.border` token. Prisena's Editor hairline is therefore an
*alignment* with upstream, not the deliberate deviation ADR-0034 documented.

The same survey found three metrics adopted before the Modern UI sources were
read in full: upstream's custom title bar is 35px
(`DEFAULT_CUSTOM_TITLEBAR_HEIGHT`), its floating Activity rail is 36px
(`FLOATING_ACTIVITYBAR_WIDTH`) with a centred 32px rounded square in place of
the older leading strip, and `roundedCorners.css` collapses its six corner
tokens into three steps — 4px controls, 6px inner containers, 8px overlays.

Separately, owner review of the movable Tool Dock exposed the reach of what
"movable" currently means. A Tool View can travel between the three Regions, but
the Panel Region itself is nailed to the bottom edge, and an Editor Group can
only be taken apart one Tab at a time. Upstream offers both: `setPanelPosition`
relocates the Panel by moving its node in the Workbench grid, and a group can be
dragged whole by the empty space in its title bar.

## Decision

### Corrected upstream premise

The Editor hairline is retained as an upstream alignment. Its recorded
justification changes from "deliberate deviation for evidence-canvas
separation" to "matches `editorBorder.css`". It remains neither an active-Pane
indicator nor a focus perimeter, so ADR-0031's accent budget is unaffected.

### Re-surveyed Shell metrics

The Shell adopts the surveyed values through named tokens rather than scattered
literals: a 35px title bar, a 22px status bar, a 36px Activity rail whose
selected item is a centred 32px square at the 6px inner radius, and a
three-step corner ramp of `--radius-control` 4px, `--radius-inner` 6px, and
`--radius-outer` 8px. Scrollbars inside the Shell adopt the Modern UI 8px
gauge. The responsive-suppression chrome constants and the macOS traffic-light
offset follow the new title-bar height.

### A movable Panel

The Panel Region gains a placement of `bottom`, `left`, or `right`, owned by
the same pure Dock module as every other layout fact. A side-docked Panel
becomes a column between its Sidebar and the Editor, mirroring upstream's
middle-section ordering, and is charged to the width budget instead of the
height budget. It takes Sidebar-like bounds as a width and yields space after
the Secondary Sidebar but before the Explorer.

Changing orientation swaps the live size with a remembered cross-axis size, so
a bottom-to-side-to-bottom round trip restores the original height rather than
reinterpreting a width as one. Sliding between left and right keeps the same
width. Placement is reachable by dragging the Panel's Tab strip, which previews
each candidate edge, and by a keyboard-accessible menu in that strip.

### Group-level Editor drag

The empty space in a Pane's Tab strip drags the whole group. Dropping it on
another Pane merges every Tab into that Pane; dropping it on a split edge opens
one new Pane beside the target and lands the group there. The emptied Pane
contracts out of the Split Tree exactly as it does when its last Tab closes,
and the Tab the user was looking at stays active. A group cannot be dropped on
its own Pane, since that would rebuild the Pane it came from.

Group drags widen the directional edge zones from ADR-0033's 10% to 30%,
following upstream's larger threshold for group drags: a group has no
"insert between these Tabs" reading competing for the centre.

### Drag affordances

Three upstream behaviours are adopted. Resting a dragged Tab over another Tab
for 1.5s reveals that Tab, matching `DRAG_OVER_OPEN_TAB_THRESHOLD`. Holding the
platform toggle chord — Alt on Windows and Linux, Shift on macOS — inverts the
drop: a merge splits, and a split merges. Tool View insertion indicators commit
inside the leading and trailing 40% of a neighbour and hold their current slot
through the middle band, so a pointer resting near a midpoint cannot flicker.

The drag affordances read the live drag operation rather than a copy populated
from a start callback, so drop targets stay in step with the operation.

## Consequences

Placement, orientation, size, and the remembered cross-axis size stay inside the
pure Dock module, so the movable Panel adds no imperative layout ownership. The
Shell keeps ADR-0036's named Grid areas and gains one template per placement,
which keeps a collapsed Region from displacing the Editor.

Group moves compose the same Pane primitives as single-Tab moves, so Session
ownership, Revision scope, and immutable Run Tabs are untouched; a group move is
a relocation, never a duplication. The toggle chord likewise only redirects a
drop between two already-admitted outcomes and cannot copy a Tab.

Widening group edge zones to 30% narrows the merge target on small Panes. That
is accepted because a group drop has one obvious merge reading — the Pane body —
while a Tab drop must also address positions between Tabs.

Layout still does not persist. Every placement resets with the process, as
ADR-0019 and ADR-0034 require.

## Rejected alternatives

- **Rewrite ADR-0034's hairline rationale in place.** Rejected under the record
  policy; accepted records are historical evidence, so the correction lands here
  and links back.
- **Give the Panel free floating coordinates.** Rejected because only bounded,
  named placements are admitted; arbitrary geometry needs persistence and
  hit-testing decisions this record does not make.
- **Detach an Editor Group into its own window.** Rejected for now. Upstream's
  auxiliary window carries a second Workbench instance, cross-window state
  transfer, and a window lifetime the Tauri boundary has not yet been designed
  for. Revisit when a product need names the second window's purpose.
- **Adopt a copy-on-drag chord.** Rejected because ADR-0018 binds a Tab to one
  File Session or one immutable Run; a duplicate Tab would need duplicate
  ownership semantics that no reviewed flow asks for.
- **Suppress the Panel before the Secondary Sidebar under width pressure.**
  Rejected because the reviewed order keeps the Explorer last and treats the
  Secondary Sidebar as the first to yield; a side-docked Panel is a guest in
  that budget, not its owner.

## Revisit conditions

Revisit when a reviewed flow needs a second window, when layout persistence is
admitted, or when a later Code-OSS pin changes the surveyed metrics or the
`surface.*` token defaults.

## References

- [ADR-0031: Adopt the locked VS Code 2026 Workbench direction](0031-adopt-the-vs-code-2026-workbench-direction.md)
- [ADR-0032: Reuse bounded Code-OSS visual primitives through Prisena adapters](0032-reuse-bounded-code-oss-visual-primitives.md)
- [ADR-0033: Use recursive directional Editor Groups](0033-use-recursive-directional-editor-groups.md)
- [ADR-0034: Adopt a presentation-only Tool Dock Layout](0034-adopt-a-presentation-only-tool-dock-layout.md)
- [ADR-0036: Project current-data previews through Results](0036-project-current-data-previews-through-results.md)
- [VS Code 1.132 upstream reuse manifest](../UPSTREAM_VSCODE.md)
