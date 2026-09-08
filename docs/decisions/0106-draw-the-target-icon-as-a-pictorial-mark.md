# ADR-0106: Draw the Target Icon as a pictorial mark, one target at a time

- **Status:** Accepted 2026-09-05, on the owner's finding that two letters are
  too hard to tell apart in a tree; Apache Parquet implemented the same day,
  and redrawn on 2026-09-06 when the owner ruled out drawing from the
  project's logo: the Parquet mark is a herringbone parquet tile, the floor
  the word names. Apache Paimon followed on 2026-09-07, drawn from the
  format's own structure: the LSM tree of sorted runs a bucket keeps its
  data files in.
  The six other targets — ORC, Avro, CSV, Iceberg, Hudi and Delta Lake —
  still draw ADR-0100's framed mnemonic and migrate in their own passes
  under this decision.
- **Decision owners:** Repository owner
- **Amends:** [ADR-0100](0100-put-the-mnemonic-inside-the-target-icon.md),
  whose framed two-letter form this replaces target by target. ADR-0100's
  per-tone colour derivation, its 4.5:1 floor and its separately authored
  `compact-12` rendition all stand.
- **Depends on:** [ADR-0098](0098-own-semantic-marks-through-a-compiled-source-graph.md),
  whose per-profile rendition rule and compiler this uses as designed, and
  [ADR-0099](0099-give-identity-weight-and-keep-structure-quiet.md), whose
  weight channel this restores.

## Context

ADR-0100 put a two-letter mnemonic inside an outlined frame because, with hue
removed, fourteen filled blocks had collapsed into one shape, and letters ride
a channel that monochrome, forced-colors and colour-vision deficiency leave
intact. The measurement behind it was about cap height: 5.29px of letter
inside a filled 16px block, 4.98px inside a frame, against a working floor
near 7px.

The letters shipped on 2026-09-02, and by 2026-09-05 the owner had lived with
them in the Explorer, the tab strip, the status bar and the Outline. The
finding is plain: at 16px, `PQ`, `PM`, `OR`, `AV`, `IC`, `HU`, `DL` and `CS`
in a one-pixel frame are legible in the sense ADR-0100 measured and not in the
sense that matters — a row is recognised before it is read, and two letters in
a monospace face at 8.61px are read, not recognised. The class silhouette that
ADR-0099 rejected had the opposite problem: instantly recognised as "a file",
never as Parquet. What neither tried is a picture: a shape recognised at a
glance and different from its neighbours' by silhouette rather than by hue,
which is the property ADR-0100 wanted and the letters do not deliver at this
size. The obvious source of such a shape is the project's own logo, and that
was the first thing drawn.

Two constraints decided what the picture may be of. The trademark research
(`docs/research/target-identity-colors-and-trademark-boundaries.md`) records
that ASF project logos are ASF trademarks, that an Apache-licensed derivative
graphic can still be a confusingly similar mark, and that copying, tracing or
recolouring the artwork into product chrome — or making a recognisably
similar derivative — needs written approval; shown two logo-derived drawings
and that boundary, the owner chose not to derive from the logo at all. And
ADR-0098 forbids implicit scaling: a mark that works at 16px is an authored
16px drawing, not a logo shrunk.

## Decision

**A Target Icon is a filled pictorial mark**, in the colour ADR-0100 derives
from its brand seed. It replaces the framed mnemonic. Its subject is what the
target's name means or what the format is — Parquet is a parquet floor — and
never a project's logo: the trademark research's boundary, under which a
recognisably similar derivative of an ASF or LF mark needs written approval,
is taken as a rule rather than carried as a risk. A logo becomes a
permissible subject only with that approval on file.

**The migration is one target per pass, and the two constructions coexist
until it is complete.** Each target's mark is a design of its own — the
geometry that survives 16px differs per identity and cannot be settled in
bulk — so a target keeps ADR-0100's framed mnemonic until its pass authors a
pictorial `standard` and `compact-12` rendition, records its provenance and
regenerates the catalog. The registry's namespace note names which targets
have migrated. During the migration a tree can show a pictorial Parquet row
beside a lettered Paimon row; that is accepted, because both forms still
separate from the structure glyphs (below), and a half-migrated set is
preferable to eight rushed drawings.

**The two tiers are carried by weight and enclosure.** A pictorial target is a
filled form, so ADR-0099's original mechanism — identity spends weight,
structure is line art — returns for the migrated targets, while the framed
targets keep ADR-0100's enclosure. Both put ink where the open structure
silhouettes put none.

**A mark is Prisena-authored geometry.** It is drawn at the size it will be
seen, on whole pixels wherever its subject allows, and it neither traces nor
embeds any upstream file. `provenance.json` records what the drawing depicts
and states the trademark position. The canonical project name remains
mandatory wherever text identifies the target, so the mark never carries
identity alone.

**`compact-12` is a reduced drawing, not the standard one scaled.** ADR-0100
dropped the frame at 12px; a pictorial mark drops detail instead. The parts
that survive are chosen per target and authored separately, as ADR-0098
requires. No product surface renders a Target below 13px, so the rendition is
real and unreached, as before.

### Apache Parquet

The Parquet mark is a herringbone parquet tile: the floor the word names,
which is also what the Apache project named itself after. It is not derived
from the Apache Parquet logo. Two drawings that were — parallel planks
clipped to the logo's diamond, then the two-point-perspective fan measured
plank by plank from the project's vector mark — were made, shown and set
aside on 2026-09-06 when the owner chose the word's meaning over the logo,
which also closed the trademark question for this target.

The tile is the herringbone tiling of 2×1 planks: horizontal planks at cells
`(y + 4k, y)`, vertical planks at column `y + 2 + 4k` over rows `y − 1 .. y`,
seen through a 4×4-cell window at offset (2, 0), the one of the four distinct
windows whose four cut cells scatter rather than line up along an edge. Every
plank is drawn axis-aligned on a 4-unit cell, with a 2-unit gap on the right
and bottom of every cell and a 1-unit margin, so every edge and every gap
lands on a whole pixel at 16px: the six whole planks are 6×2, the four cut
cells 2×2, the drawing spans units 1 to 15, and the tile's four outer corners
are rounded at 2 units so it reads as a tile rather than a block. That is the
reason the planks are square to the box rather than at the 45° of a laid
floor: the two diagonal drawings needed 1.6-unit gaps to survive a 1x
raster, and here a 2-unit gap is two whole pixel rows on every display.

The gap width is the owner's second correction on this subject. The first
tile used 1-unit gaps and 7×3 planks, which a pixel zoom shows clearly and a
tree row does not: at 75% ink the mark read as a solid square, and the owner
said so. At 2-unit gaps the ink is 37.5%, the planks read as planks in the
row, and the weave survives a 1x raster. The `compact-12` rendition is the
same construction on a 3×3-cell window with no margin — 6×2 planks, 2×2 cut
cells, the same rounded corners — and is a separate drawing, as ADR-0098
requires.

Rejected on the same 1x and 2x rasters, in tree rows beside a lettered
Paimon mark and the structure glyphs: the basket weave, which reads as a
grid; a 45° herringbone cluster of whole planks, which reads as the Shell's
double chevron; a 14-unit inset tile, whose 3.5-unit cells put every edge on
a half pixel; a 3×3 window of 5-unit cells, whose 3×3 cut cells read as a
dashboard of blocks; and a bare motif of two interlocking plank pairs with no
tile, which is light and not square but reads as a puzzle piece rather than
a floor.

### Apache Paimon

The Paimon mark is the LSM tree: the structure the format is built on, and
the subject the owner chose for this pass — a mark drawn from the format's
structure, with no letters. It is not derived from the Apache Paimon logo.
Paimon's own documentation describes a bucket's data files as an LSM tree of
sorted runs — a sorted run "consists of one or multiple data files", every
file belongs to exactly one run, key ranges never overlap inside a run, and
compaction merges runs into one bigger run — and draws that tree as levels
that widen downward, with level 0 holding each freshly flushed file as a run
of its own. That picture is what the mark keeps: two separate level-0 files
above two compacted runs, each level wider than the one above it.

The drawing is three levels on the 16-unit box, centred on units 2 to 14:
level 0 as two 2×2 files at columns 5 and 9, a 10×3 run at row 6 and a 14×3
run at row 11, so the levels widen by 2 units a side and every part is
separated by a 2-unit gap — the gap width Parquet's pass established, since
1-unit gaps read as a solid square in a tree row. Every edge and every gap
lands on a whole pixel at 16px, and the ink is 41% of the box. Level 0 is
drawn as separate files and the lower levels as single bars on purpose: a
run's files sit side by side without overlapping, so a run is one bar, and
level 0's files are runs of their own, so they are two. The `compact-12`
rendition keeps all three levels on the 12-unit box with no margin — the two
files, a 10×3 run and a 12×3 run — and its last step is one unit rather than
two because the box cannot hold 14; it is a separate drawing, as ADR-0098
requires.

Rejected on the same 1x and 2x rasters, in tree rows beside the Parquet
tile, the lettered targets and the structure glyphs: three 2-unit stripes
(6, 10 and 14 wide), which read as a text-alignment verb rather than an
identity; levels that grow in height (2, 3 and 5, or 2, 4 and 4), whose
heavy base reads as a cake; the same with a rounded base, which reads as a
boat; four thin levels under a single file, which read as a tree; two levels
only, which read as a bench; and a level 1 split into two files, which reads
as a face. The 3/3/3 stack was the runner-up: the chosen drawing's 2×2
level-0 files read as files where 2×3 ones read as candles.

The stepped, widening silhouette is now Paimon's. The passes for Delta Lake
and Iceberg, whose obvious subjects are also triangular, must not draw a
filled stepped triangle, and ORC's stripes, if that pass draws them, stay
equal in width.

## Considered options

- **Keep the framed mnemonic and enlarge the letters.** The frame already
  takes the letters to 4.98px cap height at 16px; dropping the frame at every
  size reaches 7.97px, which ADR-0100 rejected because bare letters put no ink
  where structure puts none. Neither change makes two letters recognisable
  rather than readable.
- **A single pictorial form for every target with the letters inside.** The
  class silhouette ADR-0099 tried, and it fails the same way: it separates a
  file from a table format and nothing from anything else.
- **Vendor the upstream logo files.** Asked for by the owner and answered:
  blocked by the trademark position the research records, and by ADR-0098
  and the raster — at 16px the Parquet logo's ten planks and 0.36-unit gaps
  are a solid diamond.
- **Draw the mark from the logo.** Done twice for Parquet, as parallel planks
  and then as the measured two-point-perspective fan, and set aside by the
  owner: a recognisably similar derivative sits inside the same boundary as
  the logo itself, and the word's own meaning gives a subject that does not.
- **Draw Paimon from its metadata tree or from a bucket.** Considered for
  the Paimon pass and set aside: the snapshot → manifest list → manifest →
  data file tree is Iceberg's tree too, so it separates nothing, and a bucket
  is object storage's picture before it is Paimon's. The LSM tree is the
  structure only Paimon has among the eight targets.
- **Migrate all eight targets in one pass.** Rejected because each mark is
  its own design problem at 16px, and because a pass that redraws Parquet is
  the right place to learn what the compiler, the catalog and the product
  surfaces need before seven more follow.

## Consequences

`target.apache-parquet` and `target.apache-paimon` no longer carry a
`mnemonic`; the field stays optional in the schema and present on the six
lettered targets, so its
presence in the catalog now says which construction a target draws. A target
migrating under this decision removes its `mnemonic`, replaces both
renditions, adds a `geometryNote` and this decision to its `provenance.json`,
and updates the namespace note in `registry.json`.

The specimen catalog's `<svg` count and the registry contract test are
unchanged: a pictorial target has the same two authored renditions as a
lettered one.

`docs/SEMANTIC_MARK_SYSTEM.md`'s target rule, its `compact-12` row and its
handoff are amended in the same change. README and the Product Map stop
describing all eight targets as framed two-letter icons.

The trademark position is a rule rather than a standing risk: no Target Icon
derives from a project's logo without written approval on file, and Parquet's
mark depicts a floor, not the Apache Software Foundation's mark. The passes
for the six remaining targets each need a subject that is not their logo;
the research already records which of them have a logo at all.
