# ADR-0078: Give each namespace its own Render Profile set

- **Status:** Accepted 2026-08-28
- **Decision owners:** Repository owner
- **Depends on:** [ADR-0075](0075-own-semantic-marks-through-a-compiled-source-graph.md),
  which requires an explicit rendition for every legal Render Profile and forbids
  implicit cross-profile scaling or fallback. That requirement is what makes the
  profile set expensive, and this decides how large it has to be.
- **Completes:** [ADR-0077](0077-put-the-mnemonic-inside-the-target-icon.md), which
  created two Target profiles that differ in construction without saying what the
  legal set is.

## Context

Three prototypes had arrived at three incompatible profile vocabularies.
`storage-semantic-glyphs` names four — `compact-12`, `compact-16`,
`presentation-24`, `presentation-32` — with authored geometry notes for each.
`product-document-icons` carries two bare numeric sets, `12 | 16 | 24 | 32` for
Target marks and `16 | 32 | 128 | 256 | 512` for macOS Document Icons.
`semantic-state-grammar` has no profile vocabulary at all. CONTEXT.md names four
profile *classes* — compact Workbench, presentation, macOS Document, App Icon —
which is a different kind of statement again.

The cost of getting this wrong is large and one-directional. There are 86 in-app
marks: 14 Target identities, 43 Native Kind silhouettes and 29 storage marks.
Because ADR-0075 forbids implicit scaling, every profile in the legal set is
another 86 drawings someone has to author. A uniform four-profile set is 344.

The question is therefore not which sizes the product renders but which sizes are
genuinely different drawings, and the artefacts can answer that. Every mark was
rasterised at all four candidate sizes, each adjacent pair normalised to one
canvas, and the share of ink that changes measured. A boundary where nothing
changes is a profile that buys nothing.

## Decision

**Each namespace declares its own Render Profile set.** The registry does not
hold one global list; it holds a list per namespace, and the compiler requires an
authored rendition for each entry of that namespace's own set.

**Target identity takes two profiles.** Between 12px and 16px, 5 of 5 marks
change and the median change is 66% of ink, because ADR-0077 drops the frame at
the compact size. Above that nothing changes: 10% at 16→24 and 2% at 24→32, both
well inside the noise. The set is `compact-12` and `standard`.

**Structure takes two profiles**, `compact-12` and `standard`.

It has one authored drawing today: no boundary changes anything, 0 of 8 rows at
each of the three, median 0%. That is a fact about what exists, and it was first
mistaken for a finding that one drawing suffices. The audit that appeared to
confirm it was broken — it forced every probe to one canvas before rasterising,
so a 12px probe and a 32px probe of the same size-invariant silhouette produced
identical pixels and the comparison could only ever report that nothing merges.

Rendering at the real size and magnifying afterwards reverses it. Of the 903
pairs, **59 separate at 32px and merge at 12px**: `parquet.RowGroup` against
`parquet.Page.dataPageV1` goes 50% to 13%, against `orc.Stripe` 50% to 16%, and
`parquet.Page.dataPageV1` against `avro.DataBlock` 40% to 8%. One drawing scaled
four ways is exactly the implicit cross-profile scaling ADR-0075 forbids, and
here it costs real distinctions. The 43 silhouettes need compact renditions
authored for them.

**Storage semantics takes four profiles**, keeping the vocabulary
`storage-semantic-glyphs` already authored. Its cores branch on size and draw
real detail per profile: 6 of 10 rows change at 12→16 and again at 16→24. The
24→32 boundary is weaker — 2 of 10 rows, median 9% — and is kept deliberately,
because those cores are the densest marks in the system and the presentation
sizes are where their detail is meant to arrive.

This brings the in-app total to 230 renditions rather than 344 — Target 14x2,
Structure 43x2, Storage 29x4.

## Considered options

- **One global four-profile set.** Rejected at 344 renditions, of which the
  measurements say roughly 157 would be redrawings of a mark that did not change.
- **One global two-profile set.** Rejected because it merges `compact-12` with
  `compact-16`, which ADR-0077 has already decided differ in construction, and
  because it would strip storage of detail levels its cores genuinely author.
- **Dropping the storage 24→32 boundary.** A defensible reading of its own
  numbers and not taken: only 2 of 10 rows change there, but those cores carry
  the most detail in the system and presentation is the profile where detail is
  the point. The 29 extra renditions are accepted.
- **Leaving the structure set on one drawing.** This is what the ADR first
  decided, on an audit that turned out to be comparing each glyph with itself.
  Corrected, 59 of the 903 pairs lose their distinction at 12px, so the 43
  compact renditions protect something real.

## Consequences

The compiler must resolve a profile set per namespace rather than globally, and
must reject a mark whose namespace set has an unauthored entry. `standard` means
one drawing serving 16px and above, which is not implicit scaling: it is one
profile whose declared range is wider than one size, and the registry says so.

`prototypes/storage-semantic-glyphs`' four-name vocabulary becomes the accepted
spelling. `product-document-icons`' bare numeric sets do not survive as a
vocabulary; its Document Icon sizes remain a separate macOS concern and are not
in scope here.

The audit also reports pairs too alike at every size, which no profile set can
fix. On the corrected instrument there are 13 of them; before the Page family was
redrawn the four worst were:
`parquet.Page.dataPageV1` against `dataPageV2` at 14%, `dataPageV1` against
`Page.unknown` at 22%, `Page.dictionary` against `dataPageV2` at 24%, and
`orc.Stream.ROW_INDEX` against `avro.block-stored-payload` at 20%. Three of the
four are Parquet Page kinds. They are a drawing problem for the Page family and
need their own pass; this ADR does not address them.

`structure.role.other` is authored in the same pass, which closes a compile
blocker rather than making a new decision: the role already existed and already
meant "a retained node whose Native Kind is outside the vocabulary", but it had
no rendition and fell through the drawing chain to a circle with an exclamation.
That is both the implicit fallback ADR-0075 forbids and a Status shape on a mark
that carries no Status — an unrecognised node looked broken. It is now three
solid dots: the ellipsis is the existing notation for "and others", it borrows no
hazard or interrogative geometry, and dots are area rather than line so they hold
at 12px. Measured against all 43 silhouettes at their real rendered size, the
nearest is `orc.Stream.LENGTH` at 68%, against 44% for the next best candidate.
The circle and exclamation stays, now meaning only that a glyphId has no authored
rendition — which is a bug, and should look like one.

It keeps no specimen. `other` means a kind the fixtures do not contain, so
authoring one would falsify the atlas's own "0 current unknown fallbacks" claim;
the mark sheet lists it separately instead.

`parquet.Page.index` is revised in the same pass: its corner mark becomes a
closed pennant rather than two thin strokes, raising the mark's share of ink at
12px from 5.3% to 11.5% while separation from its siblings holds at 39%.
Lengthening the strokes was measured first and does not work — at 1.75x the
corner reaches 7.7% and at 2.5x it falls back to 7.3%, because a 1.25 stroke at
that size loses most of its weight to antialiasing however long it is. Area
beats length at compact sizes, which is worth remembering for the Page family
pass.
