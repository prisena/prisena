# ADR-0079: The deepest account renders its window whole, and a window with nowhere to go draws no control

> [!WARNING]
> **Partly superseded by [ADR-0178](0178-browse-a-pages-complete-bytes-in-fixed-windows.md) on 2026-10-12:** a page's Bytes page has no byte card to cap. Its grid takes the pane as the Query editor does and is the only scroller, and a short view's rows stop over the grid's empty surface. The page still never scrolls a byte viewer's extent, and the cap stands for every other byte viewer. The body below is preserved verbatim.

- **Status:** Accepted 2026-08-27
- **Amends:** ADR-0075, whose height clause this reverses for collections;
  ADR-0077, which is what makes the reversal safe

## Context

ADR-0075 gave a full-width collection the pane's height and put its Pager
beneath, and said so explicitly: a route that exists to show one bounded
collection wants that collection *"measured against the pane with its Pager
beneath, not grown to three thousand pixels so the page scrolls past its own
header"*.

That was right when any card could be the tall one. A card with peers below it
that grows to its whole window pushes them off the screen, and a reader who
scrolls looking for the next account instead scrolls through six hundred rows.

ADR-0077 removed that condition. A page states one most-detailed account and
states it last, so the tall card now has nothing below it to push. What is left
of the old arrangement is two scrollers in a column: the reader scrolls the page
down to the deepest account, then has to change gesture and scroll *inside* a
192-pixel viewport to read the window they came for. The pane's own scrollbar
sits still while a second one moves.

The clause also said something the evidence does not support any more. "Grown to
three thousand pixels" describes a card sized by the *sequence*; a card sized by
the *window* has a ceiling — 50 rows by default, 500 at the configured maximum
(ADR-0078).

Separately, four surfaces had each invented their own answer to "this window
cannot move": `OrcRetainedListing` forked `AccountCollection` to drop the Pager,
the Run page fabricated `total = limit` so the control would be inert,
`ParquetPageViews` tested `page.total > page.limit` at the call site, and
`AccountCollection` rendered the Pager greyed. Four behaviours for one question,
and no two collections that looked alike behaved alike.

## Decision

**The page's most-detailed account renders its window whole; the page scrolls.**

- `AccountGridPage` names its deepest account — the last one *with a body*, not
  simply the last child, because ADR-0077 leaves pages ending in reason-only
  cards and a footnote is not what the reader came down the page to reach. The
  id travels by context; a card cannot see its siblings, and this is the one
  question whose answer depends on them.
- `AccountCollection` resolves that card's height to `items.length × 32`. Bound
  by the window, not by the sequence, so the Evidence window setting is the
  ceiling however large the total is.
- Byte viewers keep the old behaviour and still measure against the pane. Their
  extent is bytes, not a window, so there is no length at which the page would
  stop growing. **Amended during implementation — see "Amendment" below.**
- The table's status strip is `position: sticky; bottom: 0`. A 1660-pixel table
  whose Pager is only reachable at the very bottom is a window control the
  reader has to go looking for.

**A window with nowhere to go draws no control**, and the Pager decides that
itself rather than each host deciding again.

- `Pager` returns `null` when the window has no previous and no next. The card
  header already distinguishes `complete · 3` from `window 0–49 of 320`, so
  nothing is lost; what goes is a stepper whose only destination is where the
  reader already stands. `compact` is exempt — its range readout is the only
  window declaration its surface makes.
- Omitting `onPageChange` means **there is no such action**; `busy` means a read
  is in flight. These were conflated, and a collection that dropped its handler
  while loading made the control vanish and return on every page turn.
- `OrcRetainedListing` is deleted, the Run page's fabricated total is gone, and
  `ParquetPageViews` no longer tests the totals itself.

This reverses ADR-0075's pinned rule that *"a window the reader cannot move is
not a window, so the collection keeps the real Pager even when one page holds
everything."* The premise no longer holds: when one page holds everything, the
coverage chip does not call it a window either.

## Consequences

- **Virtualization no longer culls rows for the deepest card.** 50 rows is 50
  DOM nodes; a reader who raises the Evidence window to 500 gets 500. Every
  other collection on the page still culls to its six-row viewport.
- A card's height now depends on what its page contains, which is a coupling
  ADR-0075 avoided on purpose. It is confined to one context value and one
  `resolvedHeight` expression, and `tests/account-page-composition.test.ts`
  guards the one-deepest-account rule the whole thing rests on.
- The pane-fill `:has()` rules narrowed to `.byte-sample-view`. A collection
  matching them again would silently restore the inner scroller.
- `@container workspace-pane (max-width: 680px)` must keep excluding
  `.account-card__body:has(> .account-collection)` from `overflow-x: auto`: a
  non-`visible` overflow on one axis forces the other to `auto`, which makes the
  card body a scroll container and strands the sticky status strip in a box that
  never scrolls.

## Amendment: the pane is the byte viewer's ceiling, not its target

"Measures against the pane" was implemented as *takes* the pane, and an ORC Row
Index stream of eleven bytes drew one hex row above a screenful of empty
`--surface-code`.

The reason the clause gives — bytes have no length at which the page would stop
growing — argues that the **page** must not own the scroll. It does not argue
that the card must be pane-tall when the sample is shorter than the pane, and
ADR-0075 argues the opposite: a card's frame is earned by what it declares, and
a frame several times its evidence declares a coverage the card does not have.

So the byte card is **capped** at the pane rather than stretched to it. This is
the same move this record already made for collections — the content sets the
height and a bound keeps it finite — applied to the one body kind that was
exempted from it.

Everything the original clause protected survives: `.session-page-scroll` stays
`overflow: hidden`, the page still does not scroll, and
`.byte-sample-view__table-scroll` is still the only scroller for a sample longer
than the pane. What changes is a short sample, which now stops where its bytes
stop.

Mechanically: `.account-page__grid` under a sole wide card becomes
`flex: 0 1 auto` (content-sized base, still allowed to shrink to the pane), and
`.byte-sample-view`'s unconditional `min-height: 340px` is zeroed in that one
context so nothing below the cap manufactures height either. The floor stays on
the class for hosts where the viewer is a guest on someone else's page.
