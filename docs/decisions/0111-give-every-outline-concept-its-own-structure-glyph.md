# ADR-0111: Give every Outline concept its own Structure Glyph

> **Glyphs removed under [ADR-0155](0155-simplify-to-one-format-generic-plugin-path.md):** the Paimon, Iceberg, Delta Lake and Hudi Outline concepts this record drew left the tree with those formats in phase P1, the Outline has drawn generic icons from the Inspection Document since phase P5b-2, and phase P8 (2026-09-28) tombstoned the Structure Glyphs nothing drew any more; only `structure.data-file` and `structure.column-chunk` remain. The body below is preserved verbatim as the historical record and is not a current instruction.

- **Status:** Accepted 2026-09-07, on the owner's finding that a Paimon Outline
  "看起来全部是一个图表" — every row drew the same mark. Implemented the same
  day for Paimon; Iceberg, Delta Lake and Hudi have the same fallback and
  migrate under this decision.
- **Decision owners:** Repository owner
- **Depends on:** [ADR-0099](0099-give-identity-weight-and-keep-structure-quiet.md),
  whose neutral line art these five drawings are;
  [ADR-0103](0103-share-a-structure-silhouette-wherever-formats-share-a-concept.md),
  whose one-silhouette-per-concept rule decides which of them are new;
  [ADR-0105](0105-admit-the-workbench-marks-into-the-registry.md), whose
  binding table is how a mark reaches the Shell.
- **Completes:** [ADR-0106](0106-draw-the-target-icon-as-a-pictorial-mark.md),
  which made the Target Icon recognisable and, by doing so, made the Outline's
  repetition of it visible.

## Context

A Paimon Outline has eighteen rows. Before this decision, fourteen of them drew
the Target Icon.

The cause is a fallback, not a drawing. `inspectionOutlineRowVisual` places a
row by its Route, and its Paimon branch named four pages — `snapshot`,
`schema`, `manifests`/`manifest` and `data-file`. `PaimonTableRoute` has
fourteen. Every page it did not name — `current-revision`, `data-files`,
`layout`, `changelog`, `index`, `deletion-vector`, `manifest-entry` — fell to
the branch that draws the Session's own target kind. The two Structure View
rows and the Manifest List groups carry no Route at all, so they fell to the
same place from the other end.

The registry was not the constraint. Nine of the concepts those rows name
already had a drawing — `structure.partition`, `structure.package`,
`structure.table-index`, `structure.changelog-entry`,
`structure.deletion-vector`, `structure.list-ordered`,
`structure.list-unordered` and the rest — authored, compiled and reachable by
no one: thirty-one of the fifty Structure Glyphs had no name in
`bindings/workbench.json`, and a mark with no name cannot be asked for, because
ADR-0105 derives `WorkbenchIconName` from that table. The Outline could not
draw a partition because nothing could.

ADR-0106 is what made this visible. While the target was two letters in a
frame, a column of identical frames read as "these rows are all Paimon". Once
the target became a picture, a column of identical pictures read as one
repeated glyph, which is what the owner saw.

## Decision

**Every concept an Outline row names draws its own mark.** A row falls back to
the Target Icon only when it names the target itself. The Paimon branch of
`inspectionOutlineRowVisual` is now total over `PaimonTableRoute`, and the rows
that carry no Route are placed by node id in one named function beside it
rather than by omission.

**A concept that already has a Structure Glyph reuses it, and gets a Shell
name so it can.** This is ADR-0103's rule applied to a surface rather than to a
format: Physical layout draws `structure.partition` because a partition is what
it lays out, a bucket draws `structure.package`, Table indexes draws
`structure.table-index`. Twelve names entered `bindings/workbench.json` in this
pass, seven of them for marks that had been in the registry since ADR-0103 and
had never been drawable.

**A concept with no glyph anywhere gets one, authored as ADR-0099 line art.**
Five did. They are neutral, they carry no Color Owner, and they are drawn at
16px on the same 1.25 stroke as the fifty that preceded them:

- `structure.bound-revision` — the Revision a Session is pinned to. One point
  on a revision line, ringed and filled, the line running on either side
  because other revisions exist and this one is the reading. It is not
  `structure.history`: that is the Snapshot record, this is the binding to it.
- `structure.current-state` — what the bound Revision holds now. A frame
  filled to the level it currently stands at.
- `structure.metadata-lineage` — how it came to hold it. Three nodes joined
  into one path. The pair is deliberate: the two Structure Views ask the same
  question forwards and backwards, so one is a filled extent and the other is
  a chain.
- `structure.manifest-list` — an artifact that enumerates manifest artifacts,
  which is not a manifest. One sheet above the two it enumerates.
- `structure.file-membership` — which data files a Revision counts as live.
  Membership is a claim about a file rather than a file, so the glyph is
  `structure.data-file` deliberately incomplete, plus the mark that counts it
  in.

**A grouping row takes the glyph of what it groups.** Physical layout and the
partitions under it both draw `structure.partition`; Manifest occurrences and
the occurrences under it both draw `structure.list-unordered`. A parent
sharing with its own children is how a tree already reads, and it costs nothing
that the repetition this decision removes was costing: rows at the same depth,
naming different things, are what must differ.

## Considered options

- **Give the unglyphed rows a Codicon.** The cheapest fix, and the Outline
  already draws four. Rejected for these rows because a Codicon is the Shell's
  vocabulary under ADR-0032 and these are format structure concepts, which
  ADR-0098 puts in the registry as authored drawings. The four that remain —
  history, symbol-structure, list-unordered, list-ordered — are provider
  renditions the registry already owns, so they are asked for by name like
  everything else.
- **Colour the rows instead of drawing them.** The tone channel already
  separates file from data-file from manifest, and it was on the whole time
  the Outline looked like one repeated glyph. Colour is a second channel, not
  the first one, and ADR-0099 spends it on identity rather than on structure.
- **Author a mark for every row, including the grouping rows.** Rejected as
  eight more drawings for a distinction the indentation already makes.
- **Widen the Target Icon fallback to something neutral.** It would have
  removed the repetition without answering what any row is. The fallback stays
  the Target Icon, which is correct for the one row that names the target, and
  is now unreachable from the others.

## Consequences

`bindings/workbench.json` binds 99 names over 153 marks, and 55 of the
Structure Glyphs are drawable where 19 were. The specimen catalog gains five
rows and the graph hash changes.

The three other table formats have the same shape of fallback:
`IcebergTableRoute` has eleven pages and its branch names six,
`DeltaTableRoute` has thirteen and its branch names five, `HudiTableRoute` is
placed by a single substring test. Their passes reuse these five marks where
the concept is the same, which is the reason the drawings name no format:
Iceberg's bound snapshot is a bound revision, its manifest list is a manifest
list, and Delta's Add and Remove actions are membership claims.

`docs/SEMANTIC_MARK_SYSTEM.md` gains the Outline rule and a handoff item for
the three remaining formats. The Structure Glyph count in README, the Product
Map and the spec moves from fifty to fifty-five.
