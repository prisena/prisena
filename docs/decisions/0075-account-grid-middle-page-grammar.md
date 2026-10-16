# ADR-0075: Compose middle pages as an Account Grid of coverage-declared evidence cards

> [!NOTE]
> **Run pages superseded in part by
> [ADR-0182](0182-read-a-runs-evidence-on-its-page-and-retire-the-run-result-tool.md).**
> A Run Tab's page shows Results, Plan and Profile. The Summary and Arrow pages
> retire: the Run's facts move to the Properties Tool and the batch summaries
> to the Results view's Batches. Implementation pending.

> [!WARNING]
> **Partly superseded by [ADR-0156](0156-draw-inspection-documents-as-a-spec-sheet.md) on 2026-09-29:** the card grid is drawn as a spec sheet. Accounts sit in one column; a facts account is one line with its provenance at the line's end; the four-row floor and the stretch are gone; the claims band is figures. The grammar below stays: one account per block with its coverage chip and provenance, the depth order, the honesty law, the boundary account and the exempt surfaces. The body below is preserved verbatim.

> [!WARNING]
> **Partly superseded by [ADR-0157](0157-state-coverage-only-where-it-falls-short.md) on 2026-09-30:** the coverage chip is no longer mandatory on screen. Every account still declares its coverage, but only a coverage that falls short of the whole (a window, a sample, a reason, a wait, or a complete account drawn from a larger population) draws a chip; a plain complete account draws none. The Structure overview draws no provenance chip. The body below is preserved verbatim.

> [!WARNING]
> **Partly superseded by [ADR-0160](0160-read-a-pages-detail-when-it-opens.md) on 2026-09-30:** detail-backed cards render once a page's detail read has run, which on a local source it does when the page is shown, not only after an explicit Introspect. The change lands in two stages. The body below is preserved verbatim.

> **Source-location maintenance, 2026-09-22:** The disposable route below was
> retired. Its [design record](https://github.com/prisena/prisena/blob/425e30f0dca6344d3f6343908303d7a970ba6f9a/prototypes/unified-middle-page/README.md)
> and [selection evaluation](https://github.com/prisena/prisena/blob/425e30f0dca6344d3f6343908303d7a970ba6f9a/prototypes/unified-middle-page/EVALUATION.md)
> remain in the fixed Git snapshot. This changes neither the original decision
> body below nor the production Account Grid's acceptance requirements.

> [!WARNING]
> **Partly superseded by [ADR-0178](0178-browse-a-pages-complete-bytes-in-fixed-windows.md) on 2026-10-12:** the exempt surfaces no longer close at two. A page's Bytes page is a third: a byte browser that fills its pane as the Query editor does, with no subject bar or card, and that still states its coverage and provenance in the chip vocabulary. The body below is preserved verbatim.

- **Status:** Accepted 2026-08-26
- **Amended by:** ADR-0080's siting of an admitting Introspect on the account
  it returns; the 2026-09-06 identity-bar revision below (no default readiness
  tag; the Revision hash on the address line; status tags centred as chrome)
- **Amends:** supersedes in part ADR-0031's shared-frame flattening clause
  below the Breadcrumb; composes with ADR-0073's Bound Revision projections
  and ADR-0074's route-independent Outline

## Context

The middle page — everything a File or Run Tab renders below the Breadcrumb —
accreted four page containers, five header grammars, four bounded-collection
framings, three detail-placement conventions, and a 110-line per-format
height oracle inside `SessionRoute.tsx`, while the underlying data model
already agreed across every target kind: identity plus bound revision,
headline magnitudes with declared wholes, evidence with coverage and
provenance, and a closed availability vocabulary in which a bound that was
hit is never an empty collection.

A three-variant throwaway prototype
(`prototypes/unified-middle-page/`, its selection recorded in that
directory's `EVALUATION.md`) rendered one shared cross-format evidence model
inside the production frame. The owner selected Variant C. A five-agent
audit then classified all 51 production middle-page routes against the
grammar (13 direct, 36 with stated adaptations, 2 principled misfits) and
adversarially verified the adaptation package.

## Decision

Every File and Run middle page is one **Account Grid**:

- an **identity bar** — the evolved `TargetHeader`, keeping its readiness,
  remote-guarded, cleartext-HTTP, and revision tags. Preview stays on the
  route toolbar above it rather than inside the card grammar, because it
  reads the whole subject the bar names and no card holds that reading.
  **Amended by ADR-0080:** an Introspect that admits several cards is sited
  on the one account that holds what the read returns, and appears exactly
  once either way;
- a full-width **claims band** — at most four headline claims built on the
  extended `OverviewMetricStrip`; a claim declares its denominator whenever
  the reading is partial and may carry one drill;
- **account cards** in a dense auto-fill grid — every evidence section is one
  card: structure-tone top border, icon and title, a mandatory **coverage
  chip** speaking a union that mirrors Structure Availability exactly (plus
  `window`, `sample`, and narrowly-scoped `pending`), a body in one of five
  kinds (`facts` = `StructureLedger`, `collection` =
  `PagedEvidenceTable`/`VirtualTable` with its Pager, `fields`, `bytes`,
  `raw`), a **provenance chip** on evidence sections (landing and
  entry-point cards are exempt, preserving the Bound Revision landing
  division recorded in `docs/design-unification-plan.md`, which keeps section
  provenance on the specific evidence pages), and a
  card header carrying nothing else — a card's height is a property of what
  it declares and of whether it is its page's only account, never of what the
  reader last clicked;
- a **boundary account** closing the page whenever a typed read summary
  exists for it, always labelling its scope — never "this page".

The card honesty law: rendered rows are a subset of declared coverage and
the difference is always counted on screen; deliberate omission renders
neutral with its reason; absence is a reasoned state, never zero or a blank
render. The identity bar and boundary never vanish during hydration —
in-flight sections render as pending-coverage cards.

Two surfaces are exempt on principle and close the set: the Query editor (an
authoring surface, not an evidence page) and the Plan pane (a full-bleed
instrument canvas). Both keep speaking the chip vocabulary wherever they
state evidence. The Run results route keeps its address — removing it is a
navigation change, not a page-composition one — but states as one account, whose
coverage carries the reason, that its rows belong to the Run Result Tool View.

This redefines, rather than reverses, ADR-0031's flattening: an account card
whose header declares coverage is a *declared* Semantic Evidence Island;
undeclared generic route frames remain banned. The visual-contract test
suites are rewritten in the same change that lands the shell. The accent
budget stands: coverage chips bind to the
coverage token, and no card is elevated by shadow.

Evidence ownership does not move: no body kind renders logical rows (Preview
stays the sole home of bounded Physical File Rows), Run results stay in
their Tool View, Detail-backed cards render only after explicit Introspect
admission, Stored payload remains a typed child route rendered as a bytes
card in permanent focus, and drills navigate the typed Route so the
Structural Breadcrumb — not an in-page tree — carries ancestry.

## Amendment 2026-09-06 — the identity bar's chrome

Owner review found the readiness tag hanging from the headline rail beside a
centred Preview button, and asked what the tag and the hash were for. Three
changes, recorded here rather than in a new record because none of them
touches the grammar: the default `Metadata ready` tag is gone — a page that
exists is a Session whose snapshot was admitted, so the tag restated the page;
callers still print a *qualified* readiness (`Metadata incomplete`, `Actions
incomplete`, `Remeasurement disagrees`) and the remote-guarded and cleartext
tags. The Source Revision hash moved from the status column to the address
line beside the path — it is an address, not a status — and the path is what
gives way when the line is short. The status column is tags only, centred on
the same axis as the emblem and the actions; only the copy stack keeps the two
rails. The visual-contract test pins those declarations. The hash on that
address line is now a drill: ADR-0109 gives the Source Revision its own root
route, and inside the Workbench shell `.source-revision` renders a `DrillLink`
into it.

## Consequences

`SessionRoute`'s four page containers and the `flow`/`fill`/`stack-fill`
height oracle are replaced by one shell with a per-card-kind height
contract: unfocused collection cards receive a numeric whole-row viewport and
a focused or full-width card owns the viewport. `stack-fill` is gone from the
type, and `routeHeightMode` reduces to the two exempt surfaces — the nested
Paimon data-file identity it existed to carry is a card like any other now.
Paimon's master-detail-inverted account pages become true child pages
carrying `accountRequest`. Scroll memory namespaces by section. Container
queries adopt the existing `workspace-pane` breakpoints, collapsing to one
column at narrow widths with element-scoped, edge-faded horizontal scroll.
Migration proceeds route by route against the audit's classification table;
the per-format height oracles are deleted only after the last route moves.

## Rejected alternatives

- **Variant A, Evidence Spine.** A prescribed narrative column penalizes
  expert scanning and leaves detail-above-collection ambiguity unresolved.
  Its reading order survives as the grid's DOM and traversal order.
- **Variant B, Containment Navigator.** An in-page containment tree would be
  a second wayfinding owner beside the Tab Outline that ADR-0074 just made
  route-independent.
- **Variant C exactly as prototyped.** Refuted by the audit: it silently
  truncated card bodies below their declared coverage, stamped provenance on
  landing pages, spent accent at rest, and held focus in component-local
  state that leaked across pages and tabs.
- **A per-card focus toggle.** The prototype's maximize control shipped and
  was then withdrawn. It made a card's height depend on what the reader last
  clicked, which is the one thing the height rhythm exists to stop saying:
  taller must mean more evidence. The height it granted is better derived —
  a page whose evidence is one account gives that account the pane, and a
  collection sharing its page with others pages through its window instead.
- **Per-format page containers (status quo).** The mess this record ends.
