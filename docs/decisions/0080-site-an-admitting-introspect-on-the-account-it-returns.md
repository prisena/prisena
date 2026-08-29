# ADR-0080: Site an admitting Introspect on the account that holds what it returns

- **Status:** Superseded by ADR-0081, 2026-08-28
- **Amends:** ADR-0075, whose action-siting clause this narrows to Preview

## Context

ADR-0075 put page-scoped actions in the identity bar: *"Page-scoped actions
(Preview, and the Introspect calls that admit several cards at once) stay on the
route toolbar above it rather than inside the card grammar, because actions are
frame and not evidence."*

Two separate things were bundled into that one sentence.

The first is an invariant, and it holds: **one operation gets one control.** The
ORC Stream page is the case that proves it. The payload sample, the storage
framing inventory, the Row Index postings and the Bloom postings are all
admitted by a single Stream Introspect, and a button on each presented one
request as four.

The second is a claim about *where* that one control belongs, and it was argued
from a worry about coverage: a card hosting the control "would then declare
coverage over a reading it does not hold". That does not follow. A card's
coverage chip is computed from its `coverage` value; `actions` is an affordance
rendered beside it in the header. Hosting a control widens nothing a card
declares.

What the bundled rule cost is visible on the ORC Stream page as shipped. Three
cards state `admitted by Stream Introspect` — the `onDemand` coverage whose own
definition is *"admitted only by an explicit action, which has not been
invoked"* — and none of them offers that action. The one control sits a page
height away in the frame, where a reader studying the card that names the wait
has no reason to look.

## Decision

An Introspect that admits several cards at once is sited on **the one account
that holds what the read returns**, in that card's `actions` slot. It still
appears exactly once on the page.

The other accounts the same read admits keep stating `onDemand` and naming the
operation in their coverage. They do not grow controls of their own: they are
decodings of the bytes the hosting account holds, and a button on each would be
one request offered four times.

Preview is unchanged and stays in the identity bar. It reads the whole subject
the bar names, and no single card holds that reading.

On the ORC Stream page this means the Stored payload card: it holds the bounded
byte sample the Introspect returns, and the framing inventory, Row Index and
Bloom accounts are readings of those same bytes. Unadmitted, that card resolves
to `none`, which ADR-0076 gives the whole row directly under the descriptor — so
the offer is the first full-width thing on the page rather than a glyph in the
frame.

## Consequences

- A reader who has found the account that is waiting has found the way to admit
  it. That is the whole point of the change.
- "One operation, one control" survives intact and is now guarded by
  `tests/orc-structure-presentation.test.tsx`, which additionally pins *which*
  card hosts it.
- A card can carry both an `actions` control and a `drill` chevron — the ORC
  Stored payload card does, once admitted and then failed on a re-page.
  `.account-card__actions` is capped at 45% width so the title and coverage chip
  keep their room.
- The identity bar on a page whose only action was an Introspect now renders no
  action strip at all.
- This does not license per-card controls for a shared operation. The invariant
  ADR-0075 established is the reason this ADR names one host rather than
  allowing each waiting card to offer the same read.
