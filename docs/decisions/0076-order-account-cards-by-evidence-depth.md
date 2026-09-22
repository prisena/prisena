# ADR-0076: Order a middle page's accounts by how deep into the evidence they reach

> **Source-location maintenance, 2026-09-22:** The disposable route below was
> retired; its [reasoning and observations](https://github.com/prisena/prisena/blob/425e30f0dca6344d3f6343908303d7a970ba6f9a/prototypes/account-gradient/README.md)
> remain in the fixed Git snapshot. This changes neither the original decision
> body below nor the production ordering rule's acceptance requirements.

- **Status:** Accepted 2026-08-26
- **Amends:** ADR-0075's Account Grid — the grid, the card grammar, the coverage
  vocabulary and the honesty law all stand unchanged; this settles only the
  order accounts appear in

## Context

ADR-0075 composed every File and Run middle page as an identity bar, a claims
band, a grid of account cards, and a boundary. Read top to bottom that is
already a hierarchy: the subject, then its headline readings, then its accounts.
Inside the third band it is not. The grid is `repeat(auto-fill, minmax(260px,
1fr))`, so at a wide pane the first and the last account sit at the same height
and the same width, and the only thing that reorders them is the reader dragging
the pane narrower. A page's importance ordering was a property of the window.

Two further gaps came out of the same corner. ADR-0075 named five body kinds but
left the kind expressed only as the root class of whatever a caller passed as
`children`, where nothing could read it — so no page could be ordered by it, and
six formats each remembered a different order. And a card that renders no body
kept a three-row floor so a refusal would not read as an accident; combined with
`align-items: stretch`, a one-sentence "the bounded Column Chunk window retained
none" was inflated to the height of whatever collection shared its row. The
Parquet Page route showed the compound version: five accounts that hold only a
reason, interleaved with the three that hold evidence.

A five-variant throwaway prototype (`prototypes/account-gradient/`, its
reasoning and observations recorded in that directory's `README.md`) rendered
two real Parquet routes inside the production shell — baseline, a declared
per-card rank, a body-kind escalator, a promoted lead with a flat shelf, and an
automatic demotion of reason-only cards. The owner selected the escalator.

## Decision

`AccountGridPage` orders its accounts by how deep into the evidence each one's
body reaches, and the ordering is structural rather than editorial:

- `AccountBodyKind` — `facts`, `fields`, `collection`, `bytes`, `raw`, `none` —
  is production vocabulary in `accountEvidence.ts`, and `bodyKind` is a
  **required** prop on `AccountCard`. A call site declares the kind its body
  *would* be; `resolvedBodyKind` reads absence, so a caller whose children are
  conditional never restates the condition. This is enforced in one place for
  the same reason provenance already is.
- The shell sorts, stably, by `accountBodyDepth`. A page reads as a descent:
  conclusions, then the listings behind them, then the bytes behind those, then
  what could not be read at all. Accounts of equal depth keep the sequence their
  page authored, which is where editorial judgement still lives.
- The sort reorders the rendered array, never CSS `order`. This shell claims
  reading order as the thing it owns, and `order` would move a card for the eye
  while leaving it where it was for a screen reader and for the Tab key.
- An account whose body is a `collection`, `bytes` or `raw` takes the whole grid
  row, because a seven-column table in a 260px track is the same waste on every
  page and six formats disagreed about it.
- An account that states a reason instead of a body sorts to the page's foot and
  takes one line there, replacing the three-row floor. Its coverage chip keeps
  its own tone: two reason-only kinds are warnings, and muting a refusal into
  the neutral palette is the inverse of what the tone vocabulary says.

This resolves, rather than reverses, the "detail-above-collection ambiguity"
ADR-0075 recorded as unresolved when it rejected the Evidence Spine. It does
prescribe a reading order, which was the spine's other fault, and that is the
trade accepted here: the order is derived from what each account IS rather than
from what its author found interesting, so it costs no per-card judgement and
cannot drift between formats.

## Consequences

All 103 account cards across seven format modules declare `bodyKind`. Most pages
already authored the escalator order and do not move; the Parquet Page route
changes most, gathering five reason-only accounts into a ledger at its foot.
`tests/presentation-primitives.test.tsx` pins the four properties that matter —
depth ordering, reason-only demotion whatever kind was declared, stability
within a band, and that the DOM itself is reordered.

Two known limits. The claims band and the card grammar still do not share a tone
union (`OverviewMetricTone` has no `column`), which anything moving readings
between the two bands will hit. And the Parquet Row Group page — like every page
whose reason for existing is its most detailed account — now puts the table a
reader came for at the bottom: importance-decreasing and detail-increasing point
in opposite directions there, and this decision resolves that toward detail.

Separately and not decided here: that page passes no `claims` and no
`boundary`, so its four headline readings stay buried in card bodies. The
prototype carries a toggle demonstrating the fix.

## Rejected alternatives

- **Rank declared per card (`lead`/`support`/`trace`).** Lifts a vocabulary that
  already exists on `EvidenceRow`, and makes the gradient continuous and
  pane-independent. Rejected on authoring cost: 103 cards each need a judgement,
  with nothing to stop every card being declared `lead`. The prototype also
  showed rank is a width-and-order claim and not a height one — inflating a
  three-fact lead produced a full-width box of whitespace.
- **A promoted lead with a flat shelf.** Extends the accepted `wide` mechanism
  and needs one decision per page rather than one per card. Rejected because the
  gradient it produces is two-step rather than continuous, and because it only
  pays off when the lead is a body that scrolls inside its track, which means
  choosing the lead is itself a per-page judgement.
- **Demoting only reason-only cards.** The zero-authoring-cost subset. Not
  rejected — subsumed: `none` is the deepest step of the ladder, so this
  decision includes it.
- **CSS `order` on the cards.** Cheapest to write and an accessibility
  regression against an invariant the shell documents as its own.
- **Band wrappers around each depth.** Every height promotion in
  `account-grid.css` is a strict `.account-page > .account-page__grid >
  .account-card` chain; one intervening element switches the whole height
  contract off silently.
