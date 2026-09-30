# ADR-0157: State an account's coverage only where it falls short, and draw the Structure overview without a footer

- **Status:** Accepted on 2026-09-30 by the repository owner, who chose both
  options below when reviewing the File view after the spec-sheet pass.
- **Date:** 2026-09-30
- **Decision owners:** Repository owner
- **Supersedes in part:**
  - ADR-0075: the **mandatory** coverage chip on every account card. The
    coverage vocabulary, the requirement that every account declares its
    coverage, the card honesty law and the provenance chip on evidence stay.
  - ADR-0156, decision 1, "What stays from ADR-0075": its "mandatory
    coverage chip" now reads as decision 1 below, and its "provenance on
    evidence" gains the Structure overview exception in decision 2.
- **Unchanged:**
  - ADR-0087 (the Quick Look account). Its provenance is still
    `accountDerived`; only the chip that stated it is no longer drawn.
  - ADR-0076 (depth order), ADR-0077 (the deepest account's whole window),
    the boundary account, and the Query and Plan surfaces ADR-0075 exempts.

## Context

On 2026-09-30 the owner reviewed the File view and found two pieces of
account chrome that told a reader nothing.

- **`complete · N` on every section.** A complete account drew a chip with
  the number of items it retained. It read `complete · 888` on the Structure
  overview, `complete · 5` on each spec line of a physical Page, and
  `complete · 6` on each group of the File Tool.
  - The number is a retained-item count, which a reader cannot act on.
  - "Complete" is what every account is unless it says otherwise.
  - The chip matters only where an account falls short: a window, a sample,
    a reason or a wait. There it stood among a column of chips that said
    nothing, so the one that mattered did not stand out.
- **The Structure overview's footer.** Under the picture, a line held an
  `account derived` provenance chip and a reader question: "Where does this
  subject's stored weight sit inside its own structure?"
  - The picture is the account's own derivation, and its ⓘ already explains
    how it is derived.
  - The question was optional onboarding copy.

## Decision

1. **Coverage is stated where it falls short.**
   - Every account still declares its coverage. The `AccountCoverage` type
     and its vocabulary are unchanged, and the declaration stays required.
   - A chip is drawn for every state other than `complete`, and for a
     `complete` account drawn from a larger population (its `of` differs from
     `retained`, drawn as `N of M retained`).
   - A plain `complete` account draws no chip: not on a page, not in the File
     Tool, and not wherever else the chip is used. The one chip component
     decides this, so no format or caller can decide it differently.
   - The card honesty law is unchanged. Rendered rows are a subset of the
     declared coverage, and a window, a sample, a cut or a reason is always
     stated on screen.
2. **The Structure overview has no footer.**
   - It draws neither its provenance chip nor its reader question.
   - Its provenance stays `accountDerived` in the account model (ADR-0087),
     and its ⓘ explains how the picture is derived.
   - Every other evidence account keeps its provenance chip. Landing and
     entry-point cards stay exempt, as ADR-0075 states.

## Consequences

- The rule lives in one function, `coverageStated` in
  `src/components/primitives/accountEvidence.ts`, which the one chip
  component (`CoverageChip`) consults.
- The render and visual-contract tests assert that a complete account draws
  no chip, that every shortfall still does, and that the Structure overview
  has no footer.
- ADR-0075 and ADR-0156 gain status prefaces that link here. Their bodies
  stay verbatim.
- `docs/PLUGINS.md` and `CONTEXT.md` describe the chip as stated only where
  coverage falls short.

## Rejected alternatives

- **Removing only the Structure overview's chip.** Every spec line carried
  the same `complete · N`. One exception would have kept the noise and added
  an inconsistency.
- **Keeping the complete chip in a muted tone.** A quieter chip that says
  nothing is still a chip that says nothing, and it still dilutes the ones
  that do.
- **Moving the Structure overview's provenance into its head.** It would have
  kept a chip whose only reader is someone who already knows the picture is
  derived.

## Revisit conditions

- A reader needs a complete account's retained count at a glance, for a
  format whose complete accounts differ in ways the count distinguishes.
- A second picture-like account appears whose provenance is not the
  account's own derivation.
