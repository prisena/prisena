# ADR-0159: Drop the Structure overview's table twin

- **Status:** Accepted on 2026-09-30 by the repository owner, who asked for the
  table under the Structure overview's picture to be removed ("这个表格可以去掉")
  when reviewing the Properties tool.
- **Date:** 2026-09-30
- **Decision owners:** Repository owner
- **Supersedes in part:**
  - ADR-0087: the table twin in its Colour row, and its consequence that the
    table twin, like the per-cell size text, is "not optional decoration".
  - ADR-0131: "The table twin is never virtualized; it is the accessible
    whole."
- **Unchanged:**
  - ADR-0087's account, its axes, its two detail states and the even-share
    colour rule. Its per-cell size text is the Numbers control.
  - ADR-0131's one grid, its virtualized rows and its roving keyboard.
  - ADR-0156's file layout and the Structure overview's name.

## Context

ADR-0087 gave the Quick Look picture a table twin: a disclosure, "As a
table", holding every row of the account as values. The heat palette collapses
under deuteranopia and protanopia, so the twin was the reading for anyone the
palette fails. ADR-0131 later kept it unvirtualized as the accessible whole.

Two later changes read the same values without it:

- **The grid names every cell.** ADR-0131 made the picture one ARIA grid. Each
  cell names its row, its column and its value to assistive technology, and
  the roving keyboard reaches every row, including rows the virtualizer has
  not drawn yet.
- **Numbers prints every cell.** The Structure overview's Numbers control
  prints the chosen metric's value in every cell, widening the columns to fit.
  That is the per-cell size text ADR-0087 asked for, on demand.

On 2026-09-30 the owner opened the twin while reviewing the page and asked for
it to go. It restated the picture above it, as a second table of up to 2,048
rows.

## Decision

1. **No table twin.** The Structure overview no longer draws "As a table", in
   any format's picture.
2. **Where its readers go.**
   - A reader the palette fails turns Numbers on.
   - Assistive technology reads the grid's cells and moves through them with
     the grid's keyboard.

## Consequences

- `PictureTwin`, `twinRows`, the twin's copy and its styles are removed.
- The Quick Look tests assert that no twin is drawn, and they keep their
  assertions on the grid's cell labels and the Numbers control.
- ADR-0087 and ADR-0131 gain status prefaces that link here. Their bodies stay
  verbatim.

## Rejected alternatives

- **Keeping the table for assistive technology only.** A visually hidden table
  of up to 2,048 rows would double what a screen reader walks, while the grid
  already states every value.
- **Keeping the twin collapsed.** It was already a closed disclosure. The owner
  found it redundant, not in the way.

## Revisit conditions

- A reader needs to copy or export the account as a table.
- A format's picture draws cells that cannot name their values.
