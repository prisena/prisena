# Account Gradient — throwaway prototype

> **PROTOTYPE / BROWSER MOCK / THROWAWAY.** Every value is static in-memory
> design evidence. This route calls no Tauri command, native adapter, local
> file, remote source, DataFusion engine, or mutation API.

> **CLOSED — variant C was selected and has graduated.** `AccountGridPage` now
> orders every page's accounts by declared body kind, so the shell does the
> sorting the arrangers here used to do. **Variants A, B, D and E therefore no
> longer reproduce what they showed when the choice was made** — their
> orderings are overwritten by the shell's. They are kept as the record of what
> was compared, not as a working comparison. Read this file for the reasoning
> and the git history for the frames.

```bash
bun run prototype:account-gradient
```

Arrow keys (outside a control) cycle variants; `?variant=A|B|C|D|E` is the
address. The route toggle and the claims checkbox are prototype chrome, not
proposals.

## The question

ADR-0075 gave every middle page four bands — identity, claims, account cards,
boundary. Read top to bottom that is already the stated hierarchy: subject,
then headline readings, then accounts. But the third band is a dense auto-fill
grid, so **within** it importance is row-major rather than vertical, and at a
wide pane the first and last cards sit at the same height and the same width.

The question this spike answers: can importance be made to decrease
monotonically down a middle page without re-prescribing the narrative column
that ADR-0075 rejected as Variant A?

## What is real, and what is not

Real: the shell (`AccountGridPage`), the card (`AccountCard`), the bodies
(`AccountFacts`, `AccountCollection`), the row builders
(`rowGroupStructureRows`, `parquetFormatRows`, …), the fixtures
(`mockOverview`, `mockRowGroups`, `makeMockColumnChunks`), and the
`.session-page-scroll` / `.session-page-content` wrapper the `:has()` height
rules need in order to match. Variant A is therefore the production page, not a
redrawing of it.

Not real, and deliberately so:

- **The Column chunks table has 7 of production's 10 columns.** `ColumnChunkRange`
  and `AvailabilityReading` are module-private to `ParquetAccountPages.tsx`.
  Layout is unaffected; the cell inventory is not the question.
- **The Row Group page carries a fifth card** (`parquet-row-group-bloom`,
  `notRetained`) that production does not have. Production's Row Group route has
  no reason-only card at all — CSV's `csv-physical-structure` does — so one is
  carried here to give variant E something real to demote.
- **The claims checkbox is an intervention, not a variant.** Production's Row
  Group page passes no `claims`, so its four headline readings live inside card
  bodies. The checkbox lifts exactly those four into the band. It is isolated
  from the five arrangements on purpose, because it is separately adoptable.
- **Drills and pagers are inert.** `onPageChange` and the path `DrillLink` are
  no-ops; this spike is about vertical composition, not navigation.

## Observations from building it

Not verdicts — the owner question is still open — but three things the spike
settled on its own, each of which changed the code:

1. **Rank is a width-and-order claim, not a height one.** The first cut gave
   `is-rank-lead` a taller row rhythm. A three-fact lead became a full-width box
   of whitespace, which is the same reading `account-grid.css` already records
   about giving a ledger a definite track. Only a body that scrolls inside its
   track — collection, bytes, raw — can spend height.

2. **Lead-and-shelf is only worth it if the lead is the right card.** Promoting
   `cards[0]` promoted a facts card. The lead has to be the account the route
   exists to show, which on a Row Group page is Column Chunks, not Structure.

3. **The two axes disagree, and a Row Group page is where they disagree.**
   "Importance decreases downward" wants the collection first; "detail increases
   downward" wants it last. A page whose reason for existing *is* its most
   detailed account cannot satisfy both. Variant D resolves it toward
   importance; variant C resolves it toward detail; they are not two renderings
   of one idea, they are a real fork.

The clearest single frame is variant A at a ~900px pane: `align-items: stretch`
inflates the reason-only card to match the twelve-row table beside it, so a
sentence about a window that retained nothing occupies a full grid cell. Variant
E collapses exactly that to one line, and needs no authoring judgement to do it
because the coverage kind already carries the answer.

## Known limitation the variants cannot hide

`AccountCollection` derives its height from `useAccountCardOwnsPage()`, which is
`wide && soleAccount`. A card promoted to lead **beside peers** is a third state
that context cannot express, so variant D reaches for the documented
`height` escape hatch to hand its lead a fixed 12-row band. A production
lead-and-shelf would need that context widened to `'sole' | 'lead' | 'peer'`
instead — the escape hatch is the prototype's stand-in, not the proposal.

## Governance

**Owner question:** does declaring importance per card (B), deriving it from
body kind (C), promoting a single lead (D), or demoting only reason-only cards
(E) produce a gradient worth the authoring cost across 103 cards — and does any
of them re-introduce the prescribed narrative column ADR-0075 rejected?

**Decision deadline / triggering milestone:** before any further route lands on
the Account Grid, and in any case before the per-format height oracles are
deleted. B and C would each amend an ADR-0075 rejection, so neither can be
adopted without a follow-up decision record; D and E extend accepted mechanisms
and do not.

**Archive condition:** archive once the owner picks an arrangement (or picks
none), the choice is recorded in a decision record, and the shipped shell
carries it. If E ships alone — the zero-authoring-cost subset — archive
immediately after, since B/C/D would then be re-opened as a separate question
with different evidence.
