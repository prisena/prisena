# ADR-0033: Use recursive directional Editor Groups

> [!WARNING]
> **Decision 5's 10–90 percent ratio bound superseded by
> [ADR-0174](0174-let-every-workbench-boundary-follow-the-pointer.md).** A Split's
> divider now stops only where a side would leave its Editor Groups less than
> their pixel minimum, and a double-click shares the Split evenly. The
> original body is preserved.

- **Status:** Accepted
- **Date:** 2026-08-08
- **Decision owners:** Repository owner and prototype maintainers
- **Supersedes in part:** ADR-0018's retained two-Pane limit and
  second-Pane-only creation wording; ADR-0031's protected two-visible-Pane cap
- **Preserves:** File/Run Tab identity, Pane-local Tab ordering, layout-only Tab
  movement, empty-Pane contraction, explicit Comparison semantics, reducer
  ownership, native Session lifetime, and ADR-0032's bounded Code-OSS reuse

## Context

Prisena already represented layout as a recursive Split Tree and rendered
nested horizontal or vertical Split nodes. The production interface nevertheless
exposed only “new column,” the reducer capped the tree at two leaves, and the
drag adapter offered one global right-side target. That made the implementation
look recursive while behaving like a fixed comparison pair.

The desired interaction is VS Code-shaped Editor Group management inside the
one native Prisena window: a Tab can move between existing groups or create a
group above, below, left, or right of any target group; every Split remains
independently resizable. A Pane is still a layout leaf, not a detached macOS
window and not a Comparison participant.

Code-OSS 1.132 supplies a useful interaction reference: `GroupDirection`
defines `UP`, `DOWN`, `LEFT`, and `RIGHT`; editor drag uses narrow edge hit
zones and previews the destination half of the group; the close-empty-groups
path prevents moving a group's sole editor onto its own edge. Its Editor Part,
GridView, SplitView, DI, configuration, and transfer implementations are not a
compatible React library and remain excluded.

## Decision

1. The Split Tree has no fixed leaf-count cap. Each leaf is one Pane with one
   Workbench Tab Group; nested horizontal and vertical Split nodes may be
   combined in any order.
2. The layout module exposes one directional split operation over the closed
   union `up | down | left | right`. The reducer creates the new Pane and Split,
   then moves the existing File or Run Tab through the same membership logic
   used for an ordinary cross-Pane move. React never owns durable group state.
3. Dragging a Tab over roughly the outer ten percent of any Pane offers a
   directional Split. Left/right directions preview the corresponding half;
   up/down directions preview the corresponding half. Dropping in the center
   moves the Tab into the existing Pane, and dropping on another Tab retains
   ordered insertion.
4. Moving the only Tab of a Pane onto that same Pane's edge is invalid because
   it would create and immediately contract an empty group. Moving a sole Tab
   relative to another Pane is valid; normal empty-Pane contraction then
   relocates the source group without cloning or rereading the Tab.
5. Every Split owns an independently focusable separator. Pointer and keyboard
   resizing use the Split's own container and retain a 10–90 percent bounded
   ratio. The visible separator is a neutral one-pixel hairline inside the
   existing eight-pixel hit target; focus and hover use accent.
6. Closing or moving the final Tab out of a Pane continues to contract that
   empty leaf. Layout remains in-memory and main-window-only. This decision does
   not add detached native windows, group persistence, Tab copying, or semantic
   Comparison.

## Consequences

Tab movement, directional splitting, contraction, focus, and resize are all
observable through the existing Workspace reducer interface. Three or more
visible Panes can make evidence too narrow at small window sizes, so content
continues to reflow per Pane and the user—not an automatic responsive rewrite—
owns the chosen Split orientation and ratios.

The shared Tab Outline still follows exactly one globally active Pane and Tab;
adding more Panes never duplicates it. Opening many Tabs and Panes does not
bound native Session memory, and no layout is restored after process exit.

## Alternatives considered

### Import Code-OSS Editor Part and GridView

Rejected because those implementations depend on Electron/Workbench services,
DI, context keys, configuration, editor inputs, and internal DOM widgets. The
small directional interface provides the intended leverage without creating a
second owner of Prisena Tabs and Sessions.

### Keep the two-Pane cap

Rejected because it prevents the requested IDE-style group workflow even
though the state and rendering model are already recursive.

### Keep empty groups permanently

Rejected for this slice. Automatic contraction is already part of Tab lifetime
behavior and avoids blank group accumulation; explicit empty-group creation and
close controls can be considered separately if a real workflow requires them.
