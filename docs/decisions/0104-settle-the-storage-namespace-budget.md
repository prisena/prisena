# ADR-0104: Settle what the Storage namespace spends

> **Marks removed on 2026-09-28 under [ADR-0155](0155-simplify-to-one-format-generic-plugin-path.md) (phase P8):** all 20 storage marks were tombstoned with their colour tokens and the `storageMarkAdapter` was deleted, because nothing in the product drew a Compression Codec, Value Encoding or Data Type mark once phase P5b-2 had replaced the Parquet evidence components with the generic Inspection Document renderer. The `storage` namespace stays admitted with no marks, and a returning mark follows this record's budget under a fresh id. The body below is preserved verbatim as the historical record and is not a current instruction.

- **Status:** Accepted 2026-09-03; seeded into the registry the same day. The
  namespace is admitted with 20 marks and 80 authored renditions, three colour
  tokens, and 32 source identities bound. The Compression Codec and Value
  Encoding marks reach the product through a binding lookup that replaced the
  regex classifier. Data Type followed on 2026-09-05: every Format Adapter now
  reports the seven-way family as a typed fact beside the rendered label
  (`prisena_model::DataTypeFamily`), the type tags draw the family's mark in
  the namespace colour, and the last regular expression over a label is gone.
- **Decision owners:** Repository owner
- **Depends on:** [ADR-0099](0099-give-identity-weight-and-keep-structure-quiet.md),
  which gave identity the colour budget and left structure with none. This
  settles the third namespace, which that ADR did not reach.
- **Amends:** [ADR-0101](0101-give-each-namespace-its-own-render-profile-set.md),
  which set storage at four Render Profiles on the strength of cores that branch
  on size. The profiles stand; what changes is how many marks they cover.
- **Unblocked:** [ADR-0098](0098-own-semantic-marks-through-a-compiled-source-graph.md)'s
  registry declared `storage` as not admitted for want of this decision. It is
  admitted now, so all three namespaces are under the compiler.

## Owner-requested refinement on 2026-09-06

[ADR-0107](0107-make-schema-and-preview-metadata-readable.md) supersedes the
single Data Type colour below: its seven existing typed families now own seven
colour groups, and the compact-16 glyph is rendered at 16px. Value Encoding and
Compression Codec keep their namespace colours and family groupings. The
original rationale and measurements below remain historical.

## Context

Storage semantics is the one namespace whose budget was never decided. The
prototype proposes a colour per family — seven Data Type, eight Value Encoding,
fourteen Compression Codec — and its own README ends by saying that split
"remains provisional until ticket 213 locks the global colors". Between then and
now the concept board began asserting that storage spends one shared token per
namespace, which was a proposal of mine written as settled fact and is corrected
in the same pass as this decision.

The question is not aesthetic. Under ADR-0098 every mark needs an authored
rendition per legal profile, so 29 families across four profiles is 116
drawings, and a colour per family is 29 seeds to derive and hold at contrast on
two surfaces.

What settles it is that the cores can be measured. All 29 were rasterised at
every profile and compared, inked at half coverage:

| size | pairs under 25% of 406 | Data Type | Value Encoding | Compression Codec |
| --- | --- | --- | --- | --- |
| 12px | 30 | 1 of 21 | 1 of 28 | **27 of 91** |
| 16px | 8 | 1 of 21 | 1 of 28 | 6 of 91 |
| 24px | 2 | 1 of 21 | 0 of 28 | 1 of 91 |
| 32px | 5 | 0 of 21 | 0 of 28 | 5 of 91 |

Two facts fall out. Data Type and Value Encoding separate on their own geometry,
so for them colour is redundant rather than load-bearing. And the Codec family
does not separate at all at the compact size: 27 of its 91 pairs sit under the
floor, and `brotli` against `other` is 0% — pixel-identical at 12px.

Colour cannot rescue that. The prototype's own fourteen codec hues include
`gzip` #d1a661, `zlib` #d7b578 and `deflate` #c99a71, three neighbouring tans.
Fourteen categories is more than either channel carries at 12px.

## Decision

**Compression Codec collapses to five visual families.** The fourteen exact
source identities are not merged — `semanticKey` keeps every one, because ORC's
`LZ4` and Parquet's deprecated `LZ4` are different facts and the product says so
in the label beside the mark. What collapses is only the drawing:

| visual family | source identities |
| --- | --- |
| `uncompressed` | UNCOMPRESSED |
| `lz77` | snappy, lzo, lz4, lz4-raw, lz4-legacy |
| `lz-entropy` | gzip, zlib, deflate, zstd, brotli, xz |
| `block-sort` | bzip2 |
| `other` | retained but unnamed |

Grouping is by algorithm family, which is a fact about the codec, rather than by
speed or ratio, which would be a performance claim the product has no basis to
make and which varies by level and by data.

This is affordable because the label is always present. The prototype's grammar
already requires it — "exact source text and its authority remain visible beside
the mark" — so the mark is an orientation cue in a table that names the codec on
the same row, not the carrier of identity that a Structure silhouette is in a
tree.

Measured on the reduced set of 20 marks, using each family's representative core
rather than geometry invented for the measurement:

| size | pairs under 25% of 190 |
| --- | --- |
| 12px | 4 |
| 16px | 2 |
| 24px | 1 |
| 32px | 0 |

**Storage spends one colour per namespace, not per family.** Three tokens:

| namespace | seed | dark | light |
| --- | --- | --- | --- |
| `storage.data-type` | #4FA8A0 | #4FA8A0 · 6.18:1 | #208179 · 4.50:1 |
| `storage.value-encoding` | #9A7BD4 | #9A7BD4 · 5.11:1 | #8363ba · 4.52:1 |
| `storage.compression-codec` | #B08268 | #B08268 · 5.18:1 | #966a51 · 4.50:1 |

The core already tells the families apart, so colour is left to answer the only
question it is still needed for, which is which column this is. Closest pair 102
apart in dark and 107 in light.

The seeds are authored rather than derived, and the alternative was tried first:
taking each namespace's colour as the centroid of the family palette it replaces
is non-arbitrary and does not work, because the centroid of a palette spread
deliberately around the wheel is grey. The three centroids came out #a6a7af,
#a0acb7 and #b9a099, closest pair 11 apart.

Chosen against two constraints. Identity owns the blues — five of the eight
target marks derive to one — so storage takes teal, violet and clay, and the
nearest any of them comes to an identity colour is 48. And the app's status
palette is green #6ac897, amber #e7a65c and red #e87878, so a rose codec token
was rejected at 44 from danger in favour of clay at 59.

## Considered options

- **A colour per family, as the prototype proposes.** Rejected because the
  measurement shows colour is redundant where the cores already separate, and
  cannot help where they do not. It also costs 29 seeds held at contrast on two
  surfaces to buy a distinction the core is already making.
- **Fourteen codec families, with the compact-12 profile dropped.** A real
  option: codec appears in a schema table, not a tree, so 24 and 32 may be all it
  needs. Rejected because it leaves six pairs under the floor at 16px and because
  narrowing a profile set to fit a drawing is the wrong way round — ADR-0101 set
  the profiles from what the cores genuinely do at each size.
- **Fourteen codec families, redrawn to clear 12px.** Rejected on evidence: the
  Data Page pair took twenty-five measured candidates to separate one pair at
  that size, and fourteen mutually distinct silhouettes in a 9×9 usable grid is
  not something this vocabulary has ever achieved.
- **No colour at all for storage.** Coherent, and closer to what Structure does.
  Not taken: the three namespaces sit as adjacent columns in one table, and one
  token each is the cheapest thing that says which is which without asking the
  reader to re-read the header.

## Consequences

Storage becomes 20 marks rather than 29, and 80 renditions rather than 116
across its four profiles.

Four pairs remain under the floor and are a drawing problem this ADR does not
solve: `type.number` against `type.temporal` at 11% and still 20% at 24px, both
being a circle with a hand; `type.boolean` against `encoding.direct` at 17%;
`codec.uncompressed` against `codec.bzip2` at 19%; and `encoding.plain` against
`encoding.direct` at 20%. The first is the one that survives to presentation
size and should be redrawn first.

The registry admits the namespace. The 80 renditions are authored from the cores
the reduction was measured on rather than from new geometry, so the published set
is the set that was measured; the 29 source identities are bound in
`bindings/storage.json`, and three tokens reach `semanticMarks.css`.

Admitting it found a gap in the compiler worth keeping. `drawnFor` on a mark and
the bindings state the same fact twice, and nothing checked they agreed —
rebinding one codec to another family while its old mark still listed it left the
two files contradicting each other with every structural rule green. There is now
a rule for it, and writing that rule immediately surfaced a second bug in itself:
keyed by identity alone it collided on `other`, which exists in all three storage
sub-namespaces, and reported a contradiction in a graph that had none.

`prototypes/storage-semantic-glyphs` keeps all fourteen codec families as the
record of what was measured and why five was chosen. Its README's closing
sentence — that the split is provisional until the global colours are locked —
is answered here.
