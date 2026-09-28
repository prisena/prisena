# ADR-0107: Make schema and Preview metadata readable

> **Marks removed on 2026-09-28 under [ADR-0155](0155-simplify-to-one-format-generic-plugin-path.md) (phase P8):** the seven Data Type family colours, their 16px compact glyphs and the three field-cardinality companions this record added were removed with the storage marks and the Workbench marks nothing drew any more, since phase P5b-2 replaced the Schema page and Preview components it refined with the generic Inspection Document renderer. The body below is preserved verbatim as the historical record and is not a current instruction.

- **Status:** Accepted by the repository owner through UI review on 2026-09-06
- **Amends:** ADR-0104's single Data Type colour; preserves its codec and encoding budgets
- **Preserves:** ADR-0098's compiled mark registry, typed format evidence, and revision-bound Preview

## Context

The Schema page repeated file-size and row-count metrics, every Data Type tag
used the same colour, and the 16px authored type glyph was rendered at 11px.
Repetition declarations had no visual companion. File-level Preview retained
Row Group ownership but hid the existing ownership column, making its rows hard
to relate back to structure. The owner requested these four refinements.

## Decision

Schema headlines describe the complete retained schema: top-level fields, leaf
fields, groups and maximum field depth. Disclosure never changes these counts.
Top-level fields are depth 1; the implicit file schema root is excluded.

Give the seven existing typed Data Type families separate registry-owned colour
groups. Physical and logical tags use the same family colour and keep the exact
source label. The frontend continues to receive the family from its format
adapter; it never derives a family from the rendered type string. Render the
authored compact-16 Data Type glyph at 16px. Encoding and Codec colours remain
owned by their respective sub-namespaces. Colour supports the label and drawing
and is not the sole means of identifying a type.

REQUIRED, OPTIONAL and REPEATED gain neutral cardinality companions in the
Workbench registry: filled circle, empty circle and layers. Keep the exact
declaration and explain its per-parent multiplicity in the tooltip. These marks
express neither success nor warning. Unknown declarations retain their text.

File-wide and schema-field Parquet Previews show their retained Row Group ownership column.
The context rail also lists the distinct Row Groups present in the current
window. Both navigate through the existing Session actions into Row Group
metadata. Already scoped previews keep their existing scope trail instead of
repeating a link to their own Row Group. The metadata-column visibility control continues to work. Other
formats do not present their normalized placeholder ordinals as Parquet facts.

## Consequences

Data Type consumes seven categorical colours instead of one, trading the old
namespace-only colour distinction for faster family recognition requested by
the owner. The registry/compiler remains the single colour source, including
light/dark contrast derivation. No new native evidence, command or source read
is needed for these UI projections.
