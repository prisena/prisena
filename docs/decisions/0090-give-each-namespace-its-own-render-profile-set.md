# ADR-0090: Give each namespace its own Render Profile set

- **Status:** Accepted 2026-08-28
- **Decision owners:** Repository owner
- **Depends on:** [ADR-0087](0087-own-semantic-marks-through-a-compiled-source-graph.md),
  which requires an explicit rendition for every legal Render Profile and forbids
  implicit cross-profile scaling or fallback. That requirement is what makes the
  profile set expensive, and this decides how large it has to be.
- **Completes:** [ADR-0089](0089-put-the-mnemonic-inside-the-target-icon.md), which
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
Because ADR-0087 forbids implicit scaling, every profile in the legal set is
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
change and the median change is 66% of ink, because ADR-0089 drops the frame at
the compact size. Above that nothing changes: 10% at 16→24 and 2% at 24→32, both
well inside the noise. The set is `compact-12` and `standard`.

**Structure takes one profile**, `standard`.

This is the third answer the measurement has given, and the first from an
instrument that passes its own checks. The history matters more than the number,
because each wrong answer arrived looking like a clean result:

- The first audit forced every probe to one canvas before rasterising, so a 12px
  probe and a 32px probe of a size-invariant silhouette produced identical
  pixels. It compared each glyph with itself and could only report that nothing
  merges. **Read: 0 pairs.**
- Rendering at the real size and magnifying afterwards fixed that, and the count
  jumped to 59, on which this ADR was revised to two profiles. But the ink
  threshold was alpha > 24 — roughly 9% coverage — which counts antialiasing
  spill as ink. At 12px that is nearly every pixel an edge touches, so glyphs
  rasterised to blobs and their distinctions vanished before the comparison
  began. **Read: 59 pairs, all but one an artefact.**
- The tell was an internal contradiction the instrument was not being asked to
  check: at that threshold the mean glyph covered 48% of its box at 12px and 36%
  at 32px. Shrinking a shape cannot raise its area fraction. Sweeping the
  threshold and minimising the spread of ink fraction across 12/16/24/32 puts the
  minimum at 136; 128, the principled half-coverage point, is one step away.
  **Read at 128: 1 pair.**

That one pair is `orc.Stream.FILE_STATISTICS` against `paimon.DataFileIdentity`,
47% apart at 32px and 6% at 12px, and it is a real collapse rather than a
rounding. It is not worth a profile. A `compact-12` profile costs 43 authored
drawings under ADR-0087's no-implicit-scaling rule; redrawing one of these two
glyphs buys the same distinction for one. The cheaper fix is the correct one, and
the profile boundary stays closed.

The instrument now refuses to answer unless it can show it sees a size difference
at all and that its threshold holds ink fraction flat across sizes. Both checks
are on the page, above the results.

**Storage semantics takes four profiles**, keeping the vocabulary
`storage-semantic-glyphs` already authored. Its cores branch on size and draw
real detail per profile: 6 of 10 rows change at 12→16 and again at 16→24. The
24→32 boundary is weaker — 2 of 10 rows, median 9% — and is kept deliberately,
because those cores are the densest marks in the system and the presentation
sizes are where their detail is meant to arrive.

This brings the in-app total to 187 renditions rather than 344 — Target 14x2,
Structure 43x1, Storage 29x4.

## Considered options

- **One global four-profile set.** Rejected at 344 renditions, of which the
  measurements say roughly 157 would be redrawings of a mark that did not change.
- **One global two-profile set.** Rejected because it merges `compact-12` with
  `compact-16`, which ADR-0089 has already decided differ in construction, and
  because it would strip storage of detail levels its cores genuinely author.
- **Dropping the storage 24→32 boundary.** A defensible reading of its own
  numbers and not taken: only 2 of 10 rows change there, but those cores carry
  the most detail in the system and presentation is the profile where detail is
  the point. The 29 extra renditions are accepted.
- **Giving structure a `compact-12` profile.** Taken briefly, on a reading of 59
  merging pairs that a mis-set ink threshold had manufactured. At a calibrated
  threshold one pair merges, and 43 drawings to rescue one pair is the wrong
  trade against redrawing one glyph.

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
fix. On the calibrated instrument there was exactly one, and it has since been
redrawn: `parquet.Page.dataPageV1` against `dataPageV2`, which measured 10% apart
at 12px once the tone measure was added.

Its cause was structural rather than a matter of degree. V2 was V1 plus a header
band, so V1's ink was a strict subset of V2's, and a subset can only be told from
its superset by the superset's extra part. That part was 1.7 units — 1.275px at
the compact size. Thickening it to 2.6 was measured and moved the pair by under a
point, because a superset stays a superset. The fix had to make the difference
mutual.

V2 now has an occupied header and a payload shortened by what left it: an inset
bar of 7.4 by 2.5 units whose lower edge lands on y5.5 and supplies the family's
division as an edge, over a body that starts at 9.9 rather than 7.2. V1 is
untouched, which matters because V1 is the far more common kind in real files.
The pair goes to 34/35/34/35% at 12/16/24/32.

It was chosen from 25 candidates, each measured at every profile size against all
43 silhouettes and each read by an adversarial reviewer before anything was
measured. The reviewers earned their place by disagreeing with the numbers: the
top-measuring candidate at 58% drops the family's header rule from both members,
puts V1's floating solid where `unknown-page` already lives, and gives V2 a
footer band for a format that has no footer. None of that is visible to a
rasteriser.

Two facts fall out of the redraw. No pair of the 903 now sits under 25% at 32px,
so the structure set is clean at presentation size. And within the Page family at
12px the worst pair is no longer a Data Page one: it is `Page.dictionary` against
`Page.unknown` at 24%, which the 32px audit does not see and which nobody has
worked on.

The kinship of a collision, not its percentage, is what says whether it is a
defect; the collision sheet groups them that way.

`structure.role.other` is authored in the same pass, which closes a compile
blocker rather than making a new decision: the role already existed and already
meant "a retained node whose Native Kind is outside the vocabulary", but it had
no rendition and fell through the drawing chain to a circle with an exclamation.
That is both the implicit fallback ADR-0087 forbids and a Status shape on a mark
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
