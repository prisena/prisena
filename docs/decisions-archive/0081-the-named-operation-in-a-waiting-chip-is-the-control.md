# ADR-0081: The operation a waiting chip names is the control; the primary control returns to the frame

- **Status:** Accepted 2026-08-28
- **Supersedes:** ADR-0080, whose siting decision this reverses while keeping its
  invariant

## Context

ADR-0080 moved the ORC Stream page's single Introspect from the identity bar
onto the Stored payload card. Its driving complaint was real: three cards stated
`admitted by Stream Introspect` — a coverage whose definition is *"admitted only
by an explicit action, which has not been invoked"* — and none of them offered
that action. A reader studying the card that names the wait had no reason to
look a page height away.

But the siting it chose answers that complaint for one of the waiting cards and
leaves it standing for the others. The framing inventory and the posting
accounts still name an operation they do not offer; the reader who found *those*
cards has found a different card's button. And the siting costs the page the
symmetry every other route has: Preview in the bar, the page's own admitting
operation somewhere in the grid, on whichever card an ADR nominated as host.

The complaint and the siting were separable. What the waiting card actually
needs is not custody of the button — it is that the operation its own chip
names be invocable where it is named.

## Decision

Two changes, one per half of ADR-0080's problem.

**The chip's named operation is the control.** `AccountCoverage`'s `onDemand`
variant carries an optional `admit: { operation, onActivate }`. The coverage
chip finds `operation` inside its own `reason` sentence and renders that word as
an inline control — underlined, tone-inherited, a word inside the sentence the
chip was already stating rather than a bordered box inside a bordered chip. If
the translated sentence does not contain the operation name, the sentence
survives and the control is dropped: the chip's first job is stating coverage.

**The primary control returns to the identity bar.** One Introspect admits the
whole page's evidence — the sample, the framing, both posting families are
decodings of one read — so the operation belongs to the page, and the bar is
the strip ADR-0075 reserves for exactly that: frame, not evidence. It sits
beside Preview, as on every other route.

## What survives of ADR-0080

- **One operation, one primary control.** The bar hosts the single
  `DataActionButton`. The chip admits are not additional offers competing with
  it; they are the same offer restated at each place the wait is stated, and
  their form says so — a word in a sentence, never a button box. A page-level
  test pins exactly one `data-data-action="introspect"` per page.
- **A card's coverage is computed from its evidence, never from what sits
  beside it.** Unchanged.
- **Only an account that is actually waiting carries the admit.** A Stream of
  the wrong family states `notApplicable` and gets no way into a read that
  could produce nothing for it — the same reasoning ADR-0080 applied to
  per-card buttons.

## Consequences

- A reader who has found *any* account that is waiting has found the way to
  admit it — ADR-0080's goal, delivered at every waiting card instead of one.
- The identity bar renders the page's operations uniformly across routes;
  no card is nominated as host, so no future format has to pick one.
- The admit splits a translated sentence around a translated operation name
  (`lastIndexOf`, both strings from one call site). A translation that renames
  the operation in one string but not the other loses the inline control, not
  the sentence — the failure lands on the redundant affordance, not the
  statement.
- `tests/orc-structure-presentation.test.tsx` pins the bar siting, the single
  primary control, and that only genuinely waiting cards carry the admit;
  `tests/presentation-primitives.test.tsx` pins the chip's split-and-survive
  behavior.
