# ADR-0105: Admit the Workbench's own marks into the registry

- **Status:** Accepted 2026-09-05, on the owner's instruction that every icon
  should be changeable from one place; implemented the same day. The
  `workbench` namespace holds 67 marks — 57 provider renditions of the pinned
  Codicons and 10 authored drawings, four of them with named variants — and
  `bindings/workbench.json` binds all 84 `WorkbenchIcon` names.
- **Decision owners:** Repository owner
- **Depends on:** [ADR-0032](0032-reuse-bounded-code-oss-visual-primitives.md),
  whose one local `WorkbenchIcon` seam and pinned Codicons boundary this keeps,
  and [ADR-0098](0098-own-semantic-marks-through-a-compiled-source-graph.md),
  whose registry, provider renditions and no-implicit-fallback rule this uses
  as designed.
- **Extends:** [ADR-0104](0104-settle-the-storage-namespace-budget.md), which
  admitted the third of the namespaces the map foresaw; this admits the marks
  the map left to the Shell.

## Context

After ADR-0104 the registry owned every mark that names a format, a structure,
a type, an encoding or a codec — 78 marks — and the product drew all of them
from the compiled catalog. Two groups of drawings still lived outside it, each
in exactly one file and each governed only by that file:

- 57 names in `WorkbenchIcon.tsx` mapped, by a table in that file, to glyphs
  of the pinned Codicons package: the Shell's verbs, chrome, layout controls,
  Tool and Activity identities, route kinds and status companions.
- 10 marks in `Glyphs.tsx` drawn by hand because a font glyph could not do the
  job: a hazard triangle that is coloured by its surface, a disclosure that
  redraws rather than rotates, a magnifier drawn at seven pixels, collapse-all
  and expand-all beside a tree of operators, fit-to-width, the Plan operator
  tile, a sort direction, a null placement whose geometry was computed, and
  the three appearance modes, one of them filled.

Both were disciplined — the visual contract test forbids a literal character
or a stray inline `<svg>` anywhere else — but neither had a Render Profile, a
provenance record, a specimen, or a drift check, and neither could be changed
by the workflow every other mark is changed by. The owner's question was
whether the icon design was in one place and could be replaced at once; the
honest answer was "for 78 of 155, yes".

## Decision

**One more namespace, `workbench`, for the marks the Shell draws for itself.**
It admits everything that names no format, structure, type, encoding or codec:
verbs, chrome, layout, Tools, routes, options, relations and the status
companions. It spends no colour (`colorOwner: none`); a companion such as the
hazard triangle takes the surface's status token, which is the rule ADR-0099
already fixed. It has one Render Profile, `standard`, meaning one drawing at
every size the Shell renders — 11px to 24px, sized by the surface — which is
how the pinned Codicons have always been drawn and how ADR-0101 already
reads `standard` for structure.

**The Codicons stay the provider.** Each of the 57 names becomes a mark whose
`standard` rendition is `{ provider: "codicon", name }`, with provenance
naming the package, its version and its CC BY 4.0 artwork licence. The
registry records which glyph a name draws; the package keeps drawing it.
ADR-0032's boundary is unchanged, and the compiler now refuses a provider it
does not know and a Codicon the pinned package does not ship.

**The hand-drawn marks become authored renditions**, transcribed path by path
from `Glyphs.tsx`, with the stroke treatment `tokens.css` gave them written
onto the root element so each file stands on its own in the specimen catalog.
In the product the surface's stylesheet still governs, exactly as before,
because the compiled markup is injected into an element the Shell owns.

**A mark may have named variants.** A disclosure expanded, a sort descending,
nulls last, the dark and light appearances are states of one mark, not marks
of their own; #203's contract says a variant "may change geometry but never
Semantic Mark ID or Color Owner", and the schema now carries it as
`variants: { <state>: { <profile>: rendition } }`. The default rendition is
the resting state; every variant is held to the same profile-coverage and
safety rules, because a state with no drawing would fall back to the resting
one silently.

**The Shell's icon names are registry bindings.** `bindings/workbench.json`
maps every `WorkbenchIcon` name to a mark — 57 to the new marks, 27 to the
Target and Structure marks they already drew — and the compiler emits the
table `as const`, so `WorkbenchIconName` is derived from it. A name exists
exactly when the registry binds it; adding an icon is a registry edit and a
`marks:write`, and a name nothing binds fails to type-check at the call site.
`WorkbenchIcon.tsx` and `Glyphs.tsx` hold no geometry and no table of their
own any more.

## Considered options

- **Separate `action` and `status` namespaces now.** CONTEXT.md names Action
  Icons, Status Glyphs and Evidence Glyphs as distinct things, and #208's
  state-grammar decision is still open. Splitting today would pre-empt that
  decision with three marks' worth of evidence; ids are never reused, so a
  wrong split costs tombstones. One namespace now, and #208 may re-home the
  status companions when it decides how state composes.
- **One mark per drawing, merging synonymous names.** Several names draw one
  Codicon — `move` and `compare` both draw `arrow-swap`, `query` and `search`
  both draw `search`. Merging them needs call-site evidence that the meanings
  are the same, which the names dispute; the seam's vocabulary is kept as it
  is, one mark per name, and a merge is a later cleanup with evidence.
- **Inline the Codicon artwork so the specimen catalog draws it.** The
  package ships SVG sources, but `docs/UPSTREAM_VSCODE.md` excludes vendoring
  Codicon artwork into the tree, and the catalog has to stay a single inert
  file. Provider renditions print their glyph name in the catalog; the
  running application and the Codicons reference show the drawing.
- **Leave the two files as they were.** Each was one place already. Rejected
  because "one place" then meant three, with three different ways to change
  a drawing and only one of them checked.

## Consequences

Every in-application mark — 145 of them — is now changed by the same
workflow: edit the source graph, run `bun run marks:write`, and the catalog,
the tokens, the audit and the specimen page follow; `bun run marks:check`
fails on drift. `WorkbenchIcon` and `Glyphs.tsx` are readers of the catalog
and nothing else, and the visual contract test asserts that neither holds a
table or a path.

The compiler gains three rules — `provider-known`, `variant-coverage` and
`variant-named`, alongside `binding-named` for the Shell's names — and every
authored rendition now carries its `viewBox` into the catalog, so a consumer
that wraps the inner markup sizes it to the drawing rather than to an
assumed 16-unit box.

Provider renditions appear in the specimen catalog as their glyph name, not
as a drawing. Swapping the provider — another font, or authored SVGs for the
Shell — is a registry edit: rewrite the renditions, and the adapter needs no
change, because it already draws whichever kind the catalog holds.

The `.appearance-glyph .is-filled` rule leaves `chrome.css`; the crescent's
fill is now part of its rendition. `seed-workbench.ts` records how the
namespace was populated and, like `bootstrap.ts`, is not to be run again.
