# ADR-0077: Give each middle page one most-detailed account, and state it last

- **Status:** Accepted 2026-08-26
- **Amends:** ADR-0076's descent, which fixed the order accounts appear in but
  not how many may share the deepest rank

## Context

ADR-0076 made a middle page read as a descent — conclusions, then the listings
behind them, then the bytes behind those — by sorting accounts on declared body
kind. It settled *where* the most detailed account goes. It said nothing about
how many there may be, and three routes had more than one:

- the ORC Stripe page listed its Columns *and* its Streams, two collections of
  the same depth;
- the ORC Stream page listed Storage framing entries, Row Index postings *and*
  Bloom postings — three;
- the Parquet Page page carries a payload-layout collection and an on-disk byte
  sample, which are two heavy instruments but at two different depths.

Two tables of equal depth on one page is two instruments competing for the same
reader, and the descent cannot resolve it: sorting puts them adjacent and
identical, which is precisely the flat peer reading the descent exists to end.

## Decision

A page states **one** most-detailed account, and states it last.

- The rule binds at the page's *deepest* rank. Four peer `facts` ledgers on an
  Overview are four conclusions, not four competing instruments; two peer
  `collection` cards are.
- An account that has to leave becomes an **entry-point card** — `bodyKind:
  "none"`, keeping its title and its coverage chip, carrying a `drill` — and its
  table moves to a typed child Route. Coverage stays because a reader still has
  to learn whether there is anything to go and see; the remainder count (`cut`)
  goes with the rows, because a remainder is a statement about rows on screen.
- ORC gains two Routes: `stripe-streams`, and `stream-entries` parameterised by
  an `OrcStreamEntryFamily` of `rowIndex | bloom`. One route variant carrying a
  family rather than one variant per family — the families are the same kind of
  evidence at the same address, and every `page ===` comparison in the
  navigation models would otherwise have grown a case per family.
- The Parquet Page page stands: `collection` and `bytes` are different depths,
  so it already has exactly one most-detailed account and the descent already
  puts it last. Its byte card is a bounded sample whose full viewer is the
  `page-stored-payload` child Route, which is this decision's shape already.

`tests/account-page-composition.test.ts` reads the seven format modules and
enforces the rule at the source, because it is a property of how a page is
composed that no rendered page can show.

## Consequences

The Stripe page keeps Columns; the Stream page keeps Storage framing. Both keep
a card for what left, so nothing became unreachable and nothing lost its
coverage. Two Routes joined the ORC address space, which the Structural
Breadcrumb and the Outline carry like any other — this is the ADR-0075 rule that
drills navigate the typed Route rather than growing an in-page tree, applied to
a page that had grown three tables instead.

The guard is source-level and therefore only as good as its parse: it reads
top-level `function` declarations and `bodyKind="…"` literals. A page composed
some other way would pass it silently, so its first assertion checks that it
actually found every module and more than twenty-five pages.

## Rejected alternatives

- **Merging the families into one table with a kind column.** Cheapest, no new
  Routes. Rejected because ORC's storage framing, Row Index postings and Bloom
  postings are three artifact families with different columns and different
  meanings; one table would have to widen to their union and print blanks for
  most of it, which is the honesty law failing in a new place.
- **Dropping the Stripe's Streams listing as a duplicate of the Column page's.**
  It is not a duplicate: a Column page lists the Streams of one Column, and the
  Stripe lists all of them. Dropping it would have removed the only place a
  reader can see a Stripe's Streams as one sequence.
- **One Route per posting family (`stream-row-index`, `stream-bloom`).** Reads
  slightly better as a path, and costs a new case in roughly thirty `page ===`
  comparisons across the navigation, outline and breadcrumb models per family.
  The family belongs in the payload for the same reason a Stripe ordinal does.
- **Leaving the rule to review.** It is exactly the kind of thing that is
  obvious on the page you are writing and invisible across six formats — which
  is how one page reached three collections.
