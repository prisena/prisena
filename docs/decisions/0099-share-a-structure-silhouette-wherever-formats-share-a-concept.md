# ADR-0099: Share a structure silhouette wherever two formats share a concept

- **Status:** Accepted 2026-09-02
- **Decision owners:** Repository owner
- **Depends on:** [ADR-0094](0094-own-semantic-marks-through-a-compiled-source-graph.md),
  which requires an authored rendition per legal Render Profile and forbids
  implicit fallback, and
  [ADR-0095](0095-give-identity-weight-and-keep-structure-quiet.md), which took
  hue off the structure marks on the grounds that format identity is carried
  elsewhere. This extends that argument from colour to shape.
- **Extends:** [ADR-0082](0082-add-iceberg-delta-and-hudi-as-static-table-format-targets.md),
  which admitted the three formats the vocabulary now has to cover.

## Context

Iceberg, Delta and Hudi became real targets while the mark vocabulary described
five. The Target side was ready — all three already had an authored two-letter
mnemonic sitting in the roster — but the Structure side had nothing: 43
silhouettes covering ORC (17), Paimon (12), Parquet (9), Avro (4) and CSV (1),
and none for the three new formats. The mark sheet still labelled them "not yet
supported" while the app was shipping them.

The three formats add 23 structural node kinds: Iceberg 9, Delta 5, Hudi 9.

The convention up to here was one drawing per node, and it was absolute: 43
nodes, 43 distinct glyph ids, no drawing serving two nodes. That convention was
set when five formats overlapped very little. It does not survive contact with
these three. Iceberg's structure is close to isomorphic with Paimon's — snapshot,
schema field, manifest occurrence, manifest artifact, manifest entry, file
identity, retained values are the same seven concepts under the same seven names
— and Hudi's partitions and Delta's active files are Paimon's too.

Extending one-drawing-per-node would mean authoring 23 marks whose job is to say
that an Iceberg Snapshot is not a Paimon Snapshot, which is a distinction no
reader needs and none of them can use. It would also take the silhouette space
from 903 pairs to 2145, all of which must clear the 25% floor — and the last few
points of separation are where this vocabulary has repeatedly failed.

## Decision

**A concept gets one silhouette, whichever format it belongs to.** Iceberg's
Snapshot is drawn with the mark Paimon's Snapshot uses; so are the manifest
trio, the file identity and the retained-values payload. Delta's active files
and Hudi's partitions likewise.

The reasoning is ADR-0095's, one step further. That ADR spends no hue on
structure because the format is already known from the Target Icon in the tab and
the breadcrumb. If format identity does not need to be encoded in the mark's
colour, it does not need to be encoded in its shape either.

**The rule that replaces it is within-format uniqueness.** No two node kinds of
the same format may share a silhouette, because those are the marks that stand
side by side in one tree. Nodes from different formats never do: a Parquet file's
tree contains only Parquet nodes.

**Seven concepts are genuinely new and are authored.**

| mark | format | what it means |
| --- | --- | --- |
| `partition-spec` | Iceberg | the rule that assigns rows to partitions, which is not a partition |
| `sort-order` | Iceberg | a declared ordering within a partition |
| `tombstone` | Delta | a file the version removed; the identity survives, the membership does not |
| `file-group` | Hudi | every slice sharing one file ID |
| `file-slice` | Hudi | one base file and the log files written after it |
| `artifact-bundle` | Hudi | every physical file a slice is made of |
| `log-block` | Hudi | one framed block inside a log file |

That takes the vocabulary to 66 structure nodes drawn by 50 silhouettes, and the
in-app total to 110 marks. Against the calibrated instrument, **no pair of the
1225 sits under 25% at 32px**, and one pair merges only at the compact size —
the same `orc.Stream.FILE_STATISTICS` against `paimon.DataFileIdentity` that
ADR-0097 already declined to buy a whole profile for.

Iceberg, Delta and Hudi also move from the Target roster to shipping, which is a
data change: their mnemonics were authored when the roster was drawn.

## Considered options

- **One drawing per node, as before.** Rejected at 23 new drawings and 2145
  pairs, to encode a distinction — which table wrote this snapshot — that the
  Target Icon already carries and that no reader is asking the silhouette.
- **Share by Semantic Role rather than by concept.** Rejected because a role is
  far coarser than a concept: `metadata-inventory` covers a manifest occurrence,
  a manifest artifact, a manifest entry and an Avro header, and collapsing those
  to one mark would lose distinctions inside a single format's tree.
- **Give the three formats no structure marks and let them fall back.** Rejected
  outright by ADR-0094, and it is the failure that made an unrecognised node look
  broken before `structure.role.other` was authored.

## Consequences

Two of the seven had to be redrawn before they measured, and both failed in ways
this line has seen before.

`tombstone` was first drawn as the `data-file` outline with a bar struck across
it, and measured 19% from `data-file`. An overlay adds ink without taking any
away, which makes the original a near-subset of the overlay — the exact failure
that cost the Data Page pair its separation until V2 gave up body height for
header. Cutting the document at the bar makes the difference mutual: the mark
loses the lower half `data-file` has and gains a bar it lacks, and goes to 43% at
32px and 50% at 12px.

`file-slice` was first drawn as a solid base beside two outlined logs, and merged
with `deletion-vector` at the compact size — 41% apart at 32px, 20% at 12px —
because a row of vertical bars is what `deletion-vector` already is. Stacking the
logs under the base separates them on the axis 12px keeps, and takes the pair to
47%.

The collision sheet had to learn that a silhouette can have several users. It
resolved a glyph id to the first node holding it, which was harmless while the
mapping was one-to-one and wrong the moment it was not: the `tombstone` collision
was reported as a stranger to Paimon when `data-file` is also drawn by Delta, so
the same collision stood inside one tree. Kinship is now the closest relationship
among all users of the two marks, not the relationship of two arbitrary
representatives.

`prototypes/product-document-icons` carries a fixture contract that asserts the
current and future target counts. It fired on this change, correctly, and is
updated from 5 and 9 to 8 and 6.

Adoption is staged, and the Target namespace went first on 2026-09-02: the eight
shipping formats now draw the framed mnemonic in the product, with a colour
derived per surface. The Structure and Storage namespaces are still
prototype-only, and no compiled Semantic Mark Registry exists yet — ADR-0094's
infrastructure is unbuilt, so nothing today enforces that every legal profile has
an authored rendition.
