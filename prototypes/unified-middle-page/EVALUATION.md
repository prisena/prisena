# Unified middle-page prototype evaluation

## Recommendation

Use **Variant C — Account Grid** as the implementation direction, in the
amended form recorded below and in
[ADR-0075](../../docs/decisions/0075-account-grid-middle-page-grammar.md).
Owner selection: 2026-08-26.

It fits the domain's own shape with the least translation: Prisena's middle
pages are *accounts of retained evidence*, not narratives, and the Account
Grid makes the grammar's honesty rules — mandatory coverage, declared
provenance, declared denominators — visible chrome on every surface. Expert
scanning needs no prescribed reading order; the card focus mechanism gives a
large collection the full pane without leaving the page or spawning a new
container grammar.

Borrow from the losing variants:

- **From A (Evidence Spine):** the spine survives as *order*, not layout — the
  card DOM/traversal order stays identity → claims → sections → boundary, so
  screen readers and keyboard users still get A's narrative.
- **From B (Containment Navigator):** nothing structural. B's value was
  proving the containment tree is already owned by the Tab Outline
  (ADR-0074); duplicating it in-page would create a second wayfinding owner.
  Drills keep growing the Structural Breadcrumb instead.

## Fit audit

A five-agent audit (route coverage, interaction stress, frame/domain contract
migration, plus two adversarial verifiers) classified **51 production
middle-page routes: 13 direct fits, 36 fits with stated adaptations, 2
principled misfits** — and confirmed the adaptation set contradicts no settled
decision. Verdict: *holds with exemptions*, for the amended grammar only.

### Exemptions (principled, closed)

1. **Query editor** — an authoring surface, not an evidence page. A live SQL
   draft has no coverage or provenance; wrapping it in an account card would
   assert evidence semantics a draft does not have.
2. **Plan pane** — a full-bleed instrument canvas (pan/zoom map, phase tabs,
   compare splitter, virtualized metric profile). It is a *projection* of
   evidence, not an account of it; its evidence badges still speak the chip
   vocabulary.
3. **Run results bridge** — a signpost to the Run Result Tool View, not a
   middle page; delete the route or render one signpost card.

### Amendments (grammar generalizations, all verified necessary)

**Vocabulary**

- Coverage mirrors the closed Structure Availability vocabulary exactly
  (`notImplemented`, `rejected`, `inactive` added; `window`/`sample` paging
  states kept; `pending` admitted only for in-flight route hydration and Live
  operations, never open-time subjects). Deliberate omission renders in a
  neutral tone — only failure warns.
- Provenance gains `applicationContract` (the CSV Read Contract is neither
  account-derived nor decoder-native); `browserMock` leaves the type and
  becomes an orthogonal origin qualifier. Landing/entry-point cards carry no
  provenance chip: the Bound Revision landing division recorded in
  `docs/design-unification-plan.md` keeps section provenance on the specific
  evidence pages, and stands unamended.
- Claims admit a denominator-free `total` kind; `of` is required only where
  the reading is genuinely partial. The four-claim cap stays.
- The boundary account is conditional on an existing typed owner (Remote Read
  Summary, Query Scan Account, CSV Sample Coverage) and labels its scope
  explicitly — never "this page".

**Composition**

- Claims render in one full-width claims band (an extended
  `OverviewMetricStrip`), not as grid-track peers of section cards.
- Action surfaces are frame, not evidence: page-scoped Preview lives on the
  identity bar, subject-scoped Introspect in a card-header action slot;
  `DataActionButton` and its `aria-controls` seam survive; the Pager survives
  inside collection cards as the window-moving affordance.
- The identity bar is `TargetHeader` evolved and keeps its readiness,
  remote-guarded, cleartext-HTTP, and revision tags — mandatory
  (Transport Security Policy requires cleartext to stay visibly marked).
- Unfocused collection cards get a numeric whole-row viewport and a mandatory
  counted cut row; **rendered rows ⊆ declared coverage, with the difference
  counted on screen**. A focused card owns the viewport; `stack-fill` retires
  by collapsing nested Paimon data-file identity into the identity bar and
  breadcrumb.
- Container queries adopt the frame's `workspace-pane` breakpoints (single
  column at ≤680px; element-scoped horizontal scroll with an edge fade).
- Card focus and per-card table scroll are per-Tab presentation state keyed
  `(tabId, routeKey, pageId[, sectionId])` — not Route identity, not Session
  evidence.

**Contracts**

- Requires ADR-0075's supersede-in-part of ADR-0031's shared-frame flattening
  clause, with the visual-contract test suites rewritten in the same change:
  an account card with a mandatory coverage header is a *declared* Semantic
  Evidence Island; undeclared generic route frames stay banned.
- Accent budget restored: the Run tone uses `--run-marker` (not `--accent`),
  the bounded-coverage chip uses the coverage token, field marks render
  neutral.
- No `rows` body kind ever — Preview remains the sole home of bounded
  Physical File Rows. (The audit refuted moving preview results into a
  middle-page collection card.)
- Detail-backed cards (Parquet Page stored bytes, ORC stream detail) render
  only after explicit Introspect admission; Stored payload remains a typed
  child route, rendered as a bytes card in permanent focus.

### Primitive migration map

| Existing primitive | Fate under the Account Grid |
| --- | --- |
| `TargetHeader` | becomes the identity bar shell, tags retained |
| `OverviewMetricStrip` | extended into the claims band (keeps overlay action + tests) |
| `OverviewDetailCard` | evolves into the account-card shell (coverage/provenance props) |
| `StructureLedger` | survives as the `facts` body renderer (typed `EvidenceValue`) |
| `PagedEvidenceTable` / `VirtualTable` + `Pager` | survive inside `collection` card bodies |
| `Panel` | Tool frames only; no longer a middle-page container |
| `notice-row` / `evidence-warnings` | boundary-account warning rendering |
| `ActiveDataContextRail` | unchanged (bottom-panel Tool Views, outside the middle page) |
| Prototype `FactsBody` / collection table / chips markup | discarded; production reuses the primitives above |

> **Where this record and the shipped code differ, the code is right.** This
> is the evaluation as written at selection; the as-shipped grammar is
> [ADR-0075](../../docs/decisions/0075-account-grid-middle-page-grammar.md).
> Three amendments below landed differently: page-scoped actions stayed on the
> route action strip rather than moving onto the identity bar, card focus is
> per-page presentation state rather than keyed by tab, and the Run results
> route kept its address as a reasoned account instead of being deleted.

## Decision consequences

The production specification should replace `SessionRoute`'s four page
containers (`.file-overview-page`, `.native-detail-page` + modifiers,
`.run-overview-page`, bare content) and the 110-line per-format height oracle
with one page shell and a per-card-kind height contract. Paimon's
master-detail-inverted account pages become true child pages carrying
`accountRequest`. Blank renders are eliminated: the identity bar always
renders, in-flight sections render as pending-coverage cards, absent
addresses render as reasoned-state cards.

Variant A was rejected because a prescribed narrative order penalizes expert
scanning and leaves the detail-above-collection ambiguity unresolved; its
order survives as traversal order. Variant B was rejected because an in-page
containment tree duplicates the Tab Outline that ADR-0074 just made
route-independent. **Strict C as first prototyped was also rejected** — the
audit showed it could not honestly render even its own direct-fit routes
(silently truncating card bodies, provenance chips on landing pages, three
rest-state accent spends, component-local focus state).

After selection, three honesty fixes were applied to the prototype so the
frozen artifact does not teach refuted patterns: the counted cut row on capped
collection cards, the full-width claims band, and the accent-budget token
corrections. All other amendments are recorded here and in ADR-0075, not
implemented in the prototype.

This assessment is based on browser presentation and static code audit only.
It is not native, source, query, decoder, or remote acceptance evidence.
