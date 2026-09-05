# ADR-0099: Give identity weight and keep structure quiet

- **Status:** Accepted 2026-08-28; the Target namespace implemented 2026-09-02
  — `WorkbenchIcon` draws the framed mnemonic, and `--icon-*` carries a derived
  value per surface. Structure marks reached the product from the compiled
  registry the same day (ADR-0103 extends the rule to shape), and the Storage
  namespace on 2026-09-03 (ADR-0104). Since 2026-09-05 `--icon-*` is an alias
  of the registry's `--mark-target-*` tokens rather than a copy of their values.
- **Decision owners:** Repository owner
- **Depends on:** [ADR-0098](0098-own-semantic-marks-through-a-compiled-source-graph.md),
  which settled the Semantic Mark Registry infrastructure and stated that
  changes to meaning, Semantic Role, or Color Owner require a new decision.
  This is one of those.

## Context

Four prototypes were built to settle parts of one system: `data-format-icons`
(Structure Role), `storage-semantic-glyphs` (Data Type, Value Encoding,
Compression Codec), `product-document-icons` (the App Icon / Target Icon /
Document Icon boundary), and `semantic-state-grammar` (how operational state
composes). They were reviewed separately and each proposed an answer, but they
are not independent: CONTEXT.md defines a Color Owner as "the single semantic
color token and namespace that belongs to one mark", and the four were each
claiming part of one shared budget.

Read together, that budget is over-subscribed. Across the six candidate palettes
there are 68 categorical dark tokens and 1903 cross-owner pairs, of which 75 sit
under dE 10 and 227 under deuteranopic dE 10. Four namespaces independently
minted an `other` fallback and independently landed on the same grey —
`#a7adb6` for Data Type, Value Encoding and Compression Codec, `#a7aab2` for
Structure Role, `#a7aeb8` for the state grammar's direction tone, all within
dE 2.2 of each other. A Column Chunk whose type, encoding and codec are all
unrecognised would draw three identical grey marks in three adjacent slots,
owned by three different namespaces. Separately, five owners already occupy the
warm 20–70° hue arc that a warning Status also needs.

None of the prototypes could settle colour values, and all three colour-bearing
ones say so on screen: they defer distance thresholds, contrast correction and
collision resolution to the colour-topology work. What was left to decide was
the ownership structure — which channel carries which meaning.

The prototypes could not answer that either, because they are audit instruments.
They render fourteen targets across three families and four optical profiles
under collision, monochrome and label-hidden stress, which is the right shape
for proving an invariant and the wrong shape for choosing a style. Three
complete schemes were therefore built for comparison in
`mark-schemes-prototype.html`: the same eleven rows, the same real Explorer
geometry from `src/styles/explorer.css`, true 16px, one rule each carried
through targets, structure and state.

## Decision

Prisena adopts the **Weighted** scheme: identity carries visual weight, and
structure stays quiet.

A **Target Icon** is a filled block whose class silhouette is knocked out in the
surface colour. Product Identity Color owns that fill and is the only Color
Owner that spends weight in a tree row.

A **Structure Glyph** is neutral line art. Structure Role remains a real
Semantic Role and keeps its own stable IDs, but it does not spend hue in the
Explorer or the Outline; it is carried by silhouette, indentation and the
adjacent exact term. **This reverses the shared contract `data-format-icons`
proposed** — "Role owns colour" — and it is the substantive change this ADR
makes. Two things justify it. The colour budget above cannot afford twelve more
categorical hues in the channel a warning Status also needs, and
`docs/research/data-format-and-structure-icons.md` already requires that colour
"may reinforce category but must not replace the label".

**Operational state** composes as neutral companions adjacent to the mark and
never repaints, tints, substitutes or overlays it. This is the one rule the
state-grammar prototype established that survives independently of its column
budget, and it is already normative in CONTEXT.md's Evidence Glyph and Status
Glyph definitions.

The two tiers are the point. Under the conditions where the design cannot cheat
— labels hidden and colour removed, which is what monochrome, forced-colors and
colour-vision-deficient surfaces actually produce — this scheme keeps the
distinction between a file and a Row Group, and loses the distinction between
Parquet and ORC. That trade is deliberate, and it turns on redundancy rather
than taste: format identity always has a second channel in the visible file
extension, while the file-versus-structure distinction has no textual backup and
depends on indentation that becomes unreliable in a deep tree. Scarce visual
weight goes to the fact with no fallback.

## Considered options

- **Line — extend what ships today.** Nothing filled, colour on the stroke, no
  containers. Rejected because it spends colour on Structure Role, and because
  with colour and labels removed the file-versus-structure tier disappears
  entirely: every row is line art of a similar density.
- **Framed — one shared rounded container for every mark.** Colour on the frame,
  neutral interior silhouette. Rejected because the shared container becomes the
  most salient thing on every row and suppresses the differences it was meant to
  frame. It was the only one of the three to lose both the format distinction
  and the tier distinction once colour and labels were stripped.
- **Keep the status quo unchanged.** Rejected, but it was compared directly
  rather than assumed away: the shipping mark is one document-with-fold outline
  and five interior patterns, which is the Line scheme already, and it inherits
  Line's failure on the tier distinction.

## Consequences

CONTEXT.md's **Structure Role Color** entry must be amended: Structure Role no
longer resolves to a rendered hue in compact tree profiles. The Semantic Role
survives; the Color Owner claim on it does not.

Colour values remain undecided and out of scope here. The colour-topology work
still owns contrast correction, light/dark topology and collision resolution,
and this decision changes its brief: it now has to separate a smaller set of
Product Identity fills rather than 68 categorical tokens across seven
namespaces, which is the version of the problem that can succeed. The pooled
cross-owner measurements above are a binding input to it, not a suggestion.

Three shipping defects now contradict a decided rule rather than merely being
untidy, and are corrected alongside this ADR:
`src/styles/explorer.css` gave ORC, Avro and CSV the Parquet identity token;
`src/components/workbench/InspectionSessionOutline.tsx` fell through to the
Paimon glyph for any unmatched file route, so a standalone ORC, Avro or CSV
route could be drawn as Paimon; and `src/components/primitives/WorkbenchIcon.tsx`
ended its local silhouette fallback on the Parquet-like document, so any
unmapped name silently became Parquet.

This ADR decides the visual language, not its implementation. Authoring the
filled Target Icon masters, extending the typed structure vocabulary, and
migrating callers remain ordered work under the Semantic Mark System, and
ADR-0098's compiler still requires an explicit rendition for every legal Render
Profile before any of it compiles. The Render Profile enumeration itself is
still contested — three prototypes use three incompatible vocabularies — and is
not settled here.

`prototypes/data-format-icons`, `prototypes/product-document-icons` and
`prototypes/mark-schemes-prototype.html` become disposable evidence for this
decision under `docs/PROTOTYPE_GOVERNANCE.md` and stop evolving.
