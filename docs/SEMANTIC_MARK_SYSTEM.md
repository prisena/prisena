# Semantic Mark System

**2026-09-28 removal:** [ADR-0155](decisions/0155-simplify-to-one-format-generic-plugin-path.md)'s
phase P8 removed every binding that no product code resolves, most of them
left without a consumer once phase P5b-2 had replaced the Parquet evidence
components with the generic Inspection Document renderer, and tombstoned the
33 marks those bindings left unbound: all 20 storage marks, eight structure
marks and five Workbench marks, with the nine storage colour tokens (§2). The
counts below are the result.

**2026-09-06 refinement:** [ADR-0107](decisions/0107-make-schema-and-preview-metadata-readable.md)
adds seven Data Type family colours, renders their compact glyphs at 16px, and
admits three neutral field-cardinality companions. The counts below included
that owner-requested change until the 2026-09-28 removal took its colours,
glyphs and companions away with the surfaces that drew them.

**Status: specification, recorded 2026-09-05; counts updated 2026-09-28.** The
registry, compiler, drift check, specimen catalog and the four admitted
namespaces are implemented and gate-green (`storage` admitted with no marks
since 2026-09-28); every mark the application draws comes from the registry —
69 marks, after [ADR-0155](decisions/0155-simplify-to-one-format-generic-plugin-path.md)
tombstoned 47 format-specific marks with the formats they served on
2026-09-26, its phase P5 admitted `target.csv-file` when CSV returned, and its
phase P8 tombstoned 33 marks nothing drew any more on 2026-09-28 — and the
Shell's icon names are registry bindings (ADR-0105). The
macOS Document Icon profile and the operational-state companions are decided
in part and named in the handoff at the end. This document is the one buildable description of the system; the
decisions it records are [ADR-0098](decisions/0098-own-semantic-marks-through-a-compiled-source-graph.md)
through [ADR-0104](decisions/0104-settle-the-storage-namespace-budget.md), and
the vocabulary is `CONTEXT.md`'s (Semantic Mark ID, Semantic Mark Registry,
Color Owner, Render Profile, Target Icon, Structure Glyph, and the rest), plus
[ADR-0105](decisions/0105-admit-the-workbench-marks-into-the-registry.md)
for the Shell's own marks. It
answers [#216](https://github.com/prisena/prisena/issues/216) under the map
[#202](https://github.com/prisena/prisena/issues/202).

The App Icon is not part of this system. Its sole source stays
`src-tauri/AppIcon.icon/` and its specification stays
[`APP_ICON_SPEC.md`](APP_ICON_SPEC.md); the registry may never claim it as a
mark.

## 1. The source graph

`design/icon-system/` is the one versioned source of every in-application mark.
Nothing else is authoritative: the generated TypeScript, CSS, audit and
specimen catalog are projections of it. The prototypes it was seeded from were
archived on 2026-09-05 to the throwaway branch `archive/icon-prototypes`; the
SVG files under `marks/` are the drawings now, and a redraw is an edit to them.

| Path | Holds | Edited by |
| --- | --- | --- |
| `registry.json` | `schemaVersion` (1), the two surfaces a mark is measured against (dark `#191a1b`, light `#fafafd`), the contrast floor (4.5:1), the specimen ink, and one entry per namespace: whether it is admitted, its legal Render Profiles, who owns colour, its deciding ADRs | hand |
| `tombstones.json` | retired Semantic Mark IDs; an ID here may never be claimed again | hand |
| `bindings/target.json` | typed target kind → Target mark | hand |
| `bindings/structure.json` | `format`, `nativeKind`, cross-format `role` → Structure mark; no rows since ADR-0155's phase P8, the roles still declared | hand |
| `bindings/storage.json` | storage sub-namespace, exact source identity → Storage mark; no rows since ADR-0155's phase P8 | hand |
| `bindings/workbench.json` | `WorkbenchIcon` name → mark: the Shell's whole icon vocabulary, from which `WorkbenchIconName` is derived | hand |
| `marks/<namespace>/<slug>/mark.json` | the mark: `id`, `namespace`, `meaning`, optional `mnemonic`, `colorOwner`, `drawnFor`, one rendition per legal profile, and optional `variants` — named states, each total over the same profiles | hand |
| `marks/…/provenance.json` | where the drawing and any brand seed came from, and the decisions that admitted it; required | hand |
| `marks/…/color.json` | the seed and its derivation, only where the namespace gives each mark a colour | hand |
| `marks/…/renditions/<profile>.svg` | one optically authored drawing per legal profile (a variant's drawing sits beside it under the variant's name); a provider rendition has no file and names a pinned Codicon in `mark.json` instead | hand |
| `audit.json` | generated: counts, shared marks, derived colours with their ratios, and the three closest colour pairs per surface | `bun run marks:write` |
| `specimens.html` | generated: every rendition at the size its profile is authored for, on both surfaces, in its own colour, beside the text it ships with | `bun run marks:write` |

Storage nests one level deeper, `marks/storage/<sub-namespace>/<slug>/`,
because its families group under Data Type, Value Encoding and Compression
Codec; the id rule joins every path segment after the namespace, so
`marks/storage/compression-codec/lz77` derived `storage.compression-codec.lz77`
with no special case. No storage mark is left since ADR-0155's phase P8
tombstoned them; a returning one nests the same way under a fresh id.

A Semantic Mark ID is derived from its canonical path and is stable across
every Render Profile, appearance and optical revision. An optical edit keeps
the id and changes only the graph hash; a change to meaning, Semantic Role or
Color Owner is a new mark decision, recorded in `CHANGELOG.md` and in this
document rather than as a new ADR (the
[decision-record policy](agents/domain.md#when-to-write-a-decision-record)
reserves records for irreversible choices).

## 2. Namespaces and what each may spend

| Namespace | Marks | Renditions | Render Profiles | Colour Owner | Decided by |
| --- | --- | --- | --- | --- | --- |
| `target` | 2 | 4 | `compact-12`, `standard` | per mark | ADR-0099, ADR-0100, ADR-0101, ADR-0106 |
| `structure` | 2 | 2 | `standard` | none | ADR-0099, ADR-0101, ADR-0103, ADR-0111 |
| `storage` | 0 | 0 | `compact-12`, `compact-16`, `presentation-24`, `presentation-32` | per declared colour group; none declared since ADR-0155's phase P8 (0 tokens) | ADR-0101, ADR-0104, ADR-0107 |
| `workbench` | 65 (55 pinned Codicons, 10 authored, 5 variants) | 70 | `standard` | none | ADR-0032, ADR-0105, ADR-0107 |

[ADR-0155](decisions/0155-simplify-to-one-format-generic-plugin-path.md)
(2026-09-26) removed every format but Parquet. `target.apache-avro`,
`target.apache-hudi`, `target.apache-iceberg`, `target.apache-orc`,
`target.apache-paimon`, `target.csv`, `target.delta-lake` and 47 format-specific
`structure.*` ids that only those formats' native kinds bound (manifest,
Snapshot, Stripe, File Slice, deletion vector and the rest) moved to
`tombstones.json` and are never reused. `bindings/target.json` binds
`target.apache-parquet` and `target.csv-file`, the fresh id CSV earned when
ADR-0155's phase P5 re-added it as a development format (`target.csv` stays
tombstoned); `bindings/structure.json` then bound only Parquet's nine native
kinds, until phase P8 removed them too (below).
`tombstones.json` is the record of what a future decision could not silently
reclaim.

ADR-0155's phase P8 (2026-09-28) removed what phase P5b-2 left without a
consumer when the generic Inspection Document renderer replaced
`src/components/parquet`: all 32 rows of `bindings/storage.json`, Parquet's
nine rows of `bindings/structure.json`, and the Shell names `rowGroup`,
`pageData`, `pageDataV1`, `pageDataV2`, `pageDictionary`, `pageIndex`,
`pageUnknown`, `fieldOptional`, `fieldRequired` and `fieldRepeated`; with them
went `columns`, whose last consumer had left earlier with the table-format
Outline rows. The marks those bindings left unbound moved to
`tombstones.json`: the 20 `storage.*` marks; `structure.row-group`,
`structure.data-page-v1`, `structure.data-page-v2`,
`structure.dictionary-page`, `structure.page-index`, `structure.unknown-page`,
`structure.stored-payload` and `structure.symbol-field`; and
`workbench.page-data`, `workbench.field-optional`, `workbench.field-required`,
`workbench.field-repeated` and `workbench.columns`. `structure.column-chunk`
stays for the Shell name `columnChunk`, which the metadata-columns toggle of
the Preview and Physical entries Tools draws, and `structure.data-file` for
`dataFile`, every surface's fallback target glyph; neither claims a native
kind any more, and neither's meaning, Semantic Role or Colour Owner changed.
The `storage` namespace stays admitted with its four profiles and its
per-namespace colour rule but declares no colour group, so the compiler emits
no storage token.

The rules the budget rests on:

- **Identity spends hue and a pictorial mark.** A Target Icon is a filled
  pictorial mark whose subject is what the target's name means or what the
  format is — never a project's logo without written approval on file — in
  the colour derived from its brand seed, migrated one target at a time
  (ADR-0106). Parquet draws a herringbone parquet tile; CSV draws delimited
  text, four records of three fields as filled bars whose delimiter gaps are
  staggered from record to record (three records at `compact-12`), in the
  Prisena-authored seed `#B35C32` the retired `target.csv` carried. A future
  target without its own pictorial pass would draw ADR-0100's
  two-letter mnemonic inside an outlined frame. At `compact-12` the frame is
  dropped and a pictorial mark is a separate, reduced drawing — the same tile
  on 3-unit cells for Parquet. A target's `mnemonic` field is present exactly
  while it still draws the letters. The class a target belongs to is registry
  metadata, not drawn. ADR-0155 (2026-09-26) tombstoned the other seven
  targets' ids with their formats; a returning or new target earns a fresh id
  and its own pictorial pass rather than reclaiming one.
- **Structure is quiet.** A Structure Glyph is neutral line art with no Color
  Owner; format identity is already in the tab and the breadcrumb, so it is
  encoded in neither the glyph's colour (ADR-0099) nor its shape (ADR-0103).
  The two tiers are told apart by weight and enclosure: the filled pictorial
  target, or the framed lettered one, against the open silhouettes
  (ADR-0099, ADR-0100, ADR-0106).
- **Every Outline row that names a concept draws that concept.** A row falls
  back to the Target Icon only where it names the target itself (ADR-0111). A
  concept the registry already draws is reused and given a Shell name so it
  can be asked for; a concept nothing draws is authored as line art. A
  grouping row takes the glyph of what it groups. ADR-0111 authored five marks
  (`bound-revision`, `current-state`, `metadata-lineage`, `manifest-list`,
  `file-membership`) for table-format Outline rows that ADR-0155 removed with
  their formats on 2026-09-26; those ids are tombstoned rather than reused.
  Since ADR-0155's phase P5b-2 the Inspection Document Outline draws generic
  icons, a simplification accepted under that ADR's generic-presentation-first
  decision, and phase P8 tombstoned the Row Group and Page-kind marks that had
  served Parquet's rows; a format that wants per-concept Outline marks again
  earns fresh ids.
- **A concept gets one silhouette, whichever format owns it.** With Parquet as
  the only format there is no cross-format sharing to show today; the rule
  that replaces one-drawing-per-node is within-format uniqueness: no two node
  kinds of one format may share a mark, because those stand side by side in
  one tree (ADR-0103). No native kind is bound since ADR-0155's phase P8, so
  it governs nothing today and applies again the moment a format binds its
  native kinds.
- **Data Type families owned seven colours.** Number, text, temporal, boolean,
  nested, binary and other used the Adapter's typed family and the registry's
  corresponding colour group, with the exact source label beside a 16px glyph;
  Value Encoding and Compression Codec retained their namespace colours and
  groupings. [ADR-0107](decisions/0107-make-schema-and-preview-metadata-readable.md)
  records the owner's change from ADR-0104's namespace-only Data Type colour.
  ADR-0155's phase P8 (2026-09-28) removed those glyphs and their nine colour
  groups with the surfaces that drew them; the typed family is still wire
  evidence (§5), and a returning storage mark re-declares its colour group in
  `registry.json`.
- **Operational state never repaints a mark.** Origin, evidence, availability,
  activity, selection and danger compose as neutral companions adjacent to the
  mark, and never tint, substitute or overlay it (ADR-0099, and CONTEXT.md's
  Evidence Glyph and Status Glyph).
- **The Shell's own marks spend nothing.** Verbs, chrome, layout, Tools,
  routes, options, relations and status companions live in `workbench`
  (ADR-0105) with no Color Owner; a companion such as the hazard triangle
  takes the surface's status token. Most are provider renditions of the
  pinned Codicons, so ADR-0032's boundary stands: the registry records which
  glyph a name draws and the package draws it. A state of one mark — a
  disclosure expanded, a sort descending, the dark appearance — is a named
  variant of that mark, never a second id.
- **Every domain has a real `other`.** `structure.role.other` stays declared
  among the cross-format roles, and `storage.data-type.other`,
  `storage.value-encoding.other` and `storage.compression-codec.other` were
  authored marks with drawings until ADR-0155's phase P8 tombstoned the storage
  namespace's marks. A returning vocabulary brings its `other` with it: nothing
  silently becomes Parquet, plain, binary or uncompressed.

The six identities on the roster beyond Parquet, the one shipping target —
LanceDB, Vortex, Nimble, Velox, LevelDB, RocksDB — have mnemonics and seeds in
the prototypes and no mark in the registry, distinct from the seven tombstoned
targets ADR-0155 removed with their formats. A future target receives its
Target mark when its Adapter exists, and its internal vocabulary only after its
domain model is admitted (#202).

## 3. Render Profiles

Each namespace declares its own set, and the compiler requires an authored
rendition, or a fixed provider, for every entry of that set. There is no
implicit cross-profile scaling: a missing profile fails the build rather than
falling back to a neighbour (ADR-0098, ADR-0101).

| Profile | Authored for | Meaning |
| --- | --- | --- |
| `compact-12` | 12px | The size below which a frame is unaffordable; a lettered Target draws the bare mnemonic here and a pictorial one a reduced drawing, and Storage drew its densest core until ADR-0155's phase P8. No product surface renders a Target below 13px today, so the Target rendition is real and unreached |
| `compact-16` | 16px | Storage's compact Workbench size, which the schema table's tags drew until ADR-0155's phase P8 |
| `standard` | 16px and above; for `workbench`, every size the Shell renders, 11px to 24px | One drawing declared for a range, not a scaled one: measured across 12/16/24/32 the structure set changes only one pair, and only at 12px (ADR-0101); the Shell's marks are sized by their surface, as Codicons always were (ADR-0105) |
| `presentation-24` | 24px | Storage at presentation size, where the cores' detail is meant to arrive |
| `presentation-32` | 32px | The largest in-application storage rendition |

A profile's name states the size it is authored for; the compiler refuses a
profile it cannot size, because the specimen catalog draws every rendition at
that size and never guesses one.

A macOS Document profile is named by CONTEXT.md and ADR-0101 as a separate
concern with Finder's own sizes (16 to 512 points, `@2x`); it is not in the
registry yet and is part of the handoff below.

## 4. Colour

A seed is the recorded ancestry of a colour and is never painted directly. The
rendered value is derived per surface in OKLab: lightness moves toward
legibility until the value clears the floor against the surface it will sit
on, hue and chroma are left alone, and a seed that already clears it is left
untouched (ADR-0100). The floor is 4.5:1, not the 3:1 a filled block would
take, because a lettered target carries identity in a one-pixel stroke and
two small letters; a pictorial target keeps the same floor, so a migration
under ADR-0106 changes no token.

The compiler emits one custom property per Color Owner into
`src/generated/semanticMarks.css`, dark values under `:root` and light values
under `[data-theme="light"]`:

| Token | Dark | Light |
| --- | --- | --- |
| `--mark-target-apache-parquet` | `#55ACEE` · 7.07:1 | `#1979b8` · 4.51:1 |
| `--mark-target-csv-file` | `#c26a40` · 4.51:1 | `#b25c32` · 4.51:1 |

ADR-0155 (2026-09-26) removed the other seven targets' tokens
(`--mark-target-apache-orc`, `-apache-avro`, `-csv`, `-apache-paimon`,
`-apache-iceberg`, `-apache-hudi`, `-delta-lake`) with their formats; the
compiler no longer emits them. Its phase P8 (2026-09-28) removed the nine
`--mark-storage-*` tokens (the seven Data Type families, Value Encoding and
Compression Codec) with the storage marks that claimed them: the namespace
declares no colour group, so there is nothing to emit. The Shell's
`--icon-parquet` in
`src/styles/tokens.css` is an alias of the target token and declares nothing
of its own, so the registry remains the single source of identity colour in
the product.

Proximity between derived colours is reported in `audit.json` and deliberately
not enforced — ADR-0100 and ADR-0106 make the letters, or the pictorial shape,
carry identity precisely because hue does not — and with the storage colours
gone the audit compares one pair, the Parquet and CSV file targets, 215.7
apart in dark and 205.4 in light. This closed the
colour-topology question [#213](https://github.com/prisena/prisena/issues/213)
asked before the removal: Structure Role no longer owns colour, so the ORC /
Column Chunk collision it named cannot recur even if a second target returns.

## 5. Bindings: how a fact becomes a mark

Format Adapters classify typed native facts into Semantic Mark IDs before
presentation; the mark module never regex-classifies arbitrary evidence
strings (ADR-0098). Three binding files carry that classification:

- **Target.** A typed target kind resolves through `bindings/target.json`;
  `WorkbenchIcon` maps Parquet's name to `target.apache-parquet` and
  `csvFile` to `target.csv-file`, the name the CSV plugin's `open.icon`
  declares. `bindings/target.json` bound eight format names before ADR-0155
  (2026-09-26) tombstoned the other seven with their formats.
- **Structure.** `format` + `nativeKind` resolves to a role and a mark through
  `bindings/structure.json`, which binds no native kind since ADR-0155's phase
  P8 (2026-09-28): after P5b-2 no product code resolved a mark by native kind,
  so Parquet's nine rows left, and the marks only they reached were
  tombstoned. The two structure marks kept, `structure.column-chunk` and
  `structure.data-file`, are named directly by the Shell (`columnChunk`,
  `dataFile`) rather than by an Adapter (ADR-0111), so neither claims a native
  kind. ADR-0155 tombstoned the 47 marks that only the other seven formats'
  native kinds bound on 2026-09-26. The eleven cross-format roles remain
  declared for when a format binds its kinds again:
  `schema-contract`, `revision`, `metadata-inventory`, `data-artifact`,
  `physical-group`, `field-segment`, `encoded-unit`, `stored-payload`,
  `pruning-structure`, `deletion-vector` and `layout-coordinate`.
- **Storage.** An exact source token resolved per sub-namespace — the Parquet
  `Encoding` enum for Value Encoding and its `CompressionCodec`, including
  both `UNCOMPRESSED` and `NONE`, for Compression Codec — and a token the
  vocabulary did not name landed on that sub-namespace's `other`, with the
  tooltip saying so; `src/components/primitives/storageMarkAdapter.ts` was that
  lookup. ADR-0155's phase P8 (2026-09-28) removed all 32 rows, the adapter and
  `Glyphs.tsx`'s `StorageMark`, because nothing rendered a storage mark after
  P5b-2. `bindings/storage.json` stays, empty, as the place a returning
  vocabulary binds, and the compiler still refuses an identity bound twice.
- **Data Type.** Its seven identities were the families themselves (`number`,
  `text`, `temporal`, `boolean`, `nested`, `binary`, `other`), because a type
  label is parameterised by nature — `FIXED_LEN_BYTE_ARRAY(5)`,
  `Timestamp(Microsecond, UTC)` — and the family is the fact an Adapter can
  state that a presentation seam cannot recover. The family outlived its
  marks as wire evidence: each Rust crate classifies its own typed vocabulary
  into `prisena_model::DataTypeFamily` and serialises it beside the untouched
  label — Parquet's physical `Type` and `LogicalType` / `ConvertedType` as
  `physicalTypeFamily` and `logicalTypeFamily` on its schema-field and Column
  Chunk evidence, Arrow's `DataType` as `typeFamily` on every Query result and
  `rows` window column — and the generated wire validators accept only the
  seven identities. No product surface has drawn a family's mark since
  ADR-0155's phase P8, and none reads the label to recover a family.

- **Workbench.** A `WorkbenchIcon` name resolves through
  `bindings/workbench.json` to a Workbench, Target or Structure mark. The compiler emits the
  table `as const` and the adapter derives its name type from it, so a name
  exists exactly when the registry binds it. ADR-0155 removed the Paimon-only
  `partition` and `bucket` names with their format, and its phase P8 the ten
  names only the deleted Parquet evidence surfaces asked for and `columns`,
  whose last consumer left with the table-format Outline rows (§2);
  `bindings/workbench.json` binds 59 names today.

`drawnFor` on a mark and the bindings state the same fact twice, and the
compiler checks that they agree.

## 6. The compiler

`scripts/semantic-marks/compile.ts` has exactly two entry points:

```bash
bun run marks:check
```

validates the graph and compares every generated output byte for byte, writing
nothing;

```bash
bun run marks:write
```

validates, builds every output in memory and only then touches disk, so a
failing run publishes nothing. Both are offline and deterministic: the same
graph produces the same bytes and the same 16-hex-digit graph hash, which every
output carries in its banner.

Twenty-two rules run before anything is published, and each was checked by
breaking the graph on purpose:

| Rule | Refuses |
| --- | --- |
| `schema-version` | a `schemaVersion` other than 1; migrations are sequential and a future version is rejected, not guessed at |
| `namespace-declared` | a mark whose namespace the registry does not name |
| `id-canonical` | an id that does not derive from the mark's path |
| `id-unique` | an id claimed twice |
| `id-not-reused` | a tombstoned id claimed again |
| `profile-coverage` | a legal profile with no rendition — the implicit fallback ADR-0098 forbids |
| `profile-declared` | a rendition for a profile the namespace does not admit |
| `variant-coverage` | a variant with no rendition at some legal profile; a state would fall back to the resting state silently |
| `variant-named` | a variant whose name is not kebab-case |
| `profile-sized` | a legal profile whose name does not say what size it is authored for |
| `rendition-present` | a named SVG that does not exist, or a provider with no name |
| `provider-known` | a provider other than the pinned Codicons, or a Codicon the installed package does not ship |
| `svg-safety` | a `<script>`, `<foreignObject>`, inline event handler, external `href`, entity declaration or external `url()`; and an SVG with no `viewBox` |
| `provenance` | a mark with no `provenance.json`, or one naming no decision |
| `colour-owned` | a per-mark namespace's mark with no `color.json`; a per-namespace mark naming a colour group the namespace does not declare; a colourless namespace's mark claiming an owner |
| `contrast-floor` | a seed no lightness can carry over the floor on either surface |
| `specimen-ink` | a missing or illegible neutral ink for a surface |
| `binding-resolves` | a binding naming a mark that does not exist |
| `binding-named` | a Shell icon name that is not camelCase |
| `within-format-unique` | two node kinds of one format drawn with one mark (ADR-0103) |
| `binding-unique` | one storage source identity bound twice |
| `drawn-for-agrees` | a Storage or Structure mark claiming an identity the bindings send elsewhere, or that no binding names (Structure marks since ADR-0155's phase P8, which left no storage mark to check) |

Generated outputs, all tracked, all mechanically regenerated and drift-checked:

| Output | Read by |
| --- | --- |
| `src/generated/semanticMarks.ts` | `WorkbenchIcon`, `targetKindIcon`, `Glyphs.tsx`, the registry test — the catalog (`SEMANTIC_MARKS`, `SEMANTIC_MARK_BY_ID`, each authored rendition with its `viewBox`, each mark's `variants`) and the four binding tables (the structure and storage tables empty since ADR-0155's phase P8), `WORKBENCH_ICON_BINDINGS` emitted `as const` |
| `src/generated/semanticMarks.css` | imported by `src/styles.css` right after `tokens.css` |
| `design/icon-system/audit.json` | reviewers |
| `design/icon-system/specimens.html` | reviewers; opens from a checkout with no server |

Compiled binary macOS resources, when they exist, remain ignored build output.

The graph was populated by seeding scripts that rendered the prototypes'
components rather than transcribing them — `bootstrap.ts` for Target and
Structure, `seed-storage.ts` for Storage — and those left the tree with the
prototypes they imported (branch `archive/icon-prototypes`). One remains:
`seed-workbench.ts`, self-contained, which ran once and records the Shell's
vocabulary as it stood on 2026-09-05. A rendition is now changed by editing
its SVG under `marks/` and running `marks:write`.

## 7. Where the product reads it

ADR-0032's one local `WorkbenchIcon` seam is still the way a caller asks for a
mark, and ADR-0098 withholds a repository-wide caller migration. What changed
is where the geometry behind a name comes from: since ADR-0105, entirely the
registry.

- `src/components/primitives/WorkbenchIcon.tsx` holds no table. Its name type
  is derived from `WORKBENCH_ICON_BINDINGS`, and a name resolves to a mark
  whose `standard` rendition it draws: an authored drawing for the two
  targets (Parquet and the CSV file), the Column Chunk and the data file; a
  provider rendition — a `<span>` carrying the pinned Codicon — for the other
  55 Shell names. ADR-0155 tombstoned the manifest/snapshot marks and the nine
  ORC Stream kinds that the other seven formats' Outlines used, and its phase
  P8 the Row Group and Page-kind drawings that only the deleted Parquet
  evidence surfaces asked for. Every call site still passes a name. A
  hand-edited catalog with no `standard` rendition draws a bare document,
  deliberately without an interior, so nothing unmapped can look like Parquet.
- `src/components/primitives/Glyphs.tsx` holds no geometry either. Its ten
  exports keep their props and their bare `<svg>` element, and read the
  `workbench.*` authored rendition — or the named variant the props select:
  `disclosure/expanded`, `sort-direction/descending`, `null-placement/last`,
  `appearance/dark` and `/light` — from the catalog. The element carries no
  `.workbench-icon`, so the single-class rules that resize these still win.
- `storageMarkAdapter.ts` resolved a Data Type family, a Value Encoding token
  or a Compression Codec token, and `Glyphs.tsx`'s `StorageMark` injected the
  `compact-16` rendition. Nothing rendered `StorageMark` after P5b-2, so
  ADR-0155's phase P8 (2026-09-28) deleted both; no stylesheet rule named
  them or the storage tokens by then.
- The compiled SVG is injected as markup because the catalog stores SVG; every
  string reaching the seam passed `svg-safety` at build time and is a bundle
  constant.
- A `.workbench-icon--<name>` class per drawn name lets one rule per format
  colour the mark itself, so the five surfaces that once painted a Target in
  `--level-file` inherit the identity colour instead.
- Three rules in `tests/vscode-shell-visual-contract.test.ts` keep the seam
  the only seam: a literal character used as a mark fails (the ledger of
  allowed characters is empty: its last entry, the `→` inside
  `StorageTypePair`'s accessible name, left with the Parquet pages it
  served); an inline `<svg>` outside `Glyphs.tsx`, `WorkbenchIcon.tsx`
  and the computed `PlanMapConnectors` fails; and neither of those two modules
  may hold a path or a name table — the adapter must read
  `WORKBENCH_ICON_BINDINGS`, and each Glyph must name its `workbench.*` id.

## 8. Acceptance gates

Mechanical, run by `bun run test:frontend` and `bun run build`:

- `bun run marks:check` — graph valid, outputs current; the registry test runs
  it and fails the suite on drift.
- `tests/semantic-mark-registry.test.ts` — every mark, and every variant,
  covers its namespace's profiles; renditions are authored (with their
  `viewBox`) or name a Codicon the installed package ships, never absent; ids
  unique, bindings resolve; the Shell's 59 names bind to marks with a
  `standard` rendition and the registry-backed ones (`parquet`, `csvFile`,
  `columnChunk`, `dataFile`, `close`) still point where they did; every mark
  is reachable through a binding or `Glyphs.tsx`, and no tombstoned id is in
  the catalog; a structure mark reached only by name claims no native kind; no
  format draws two kinds with one mark; each namespace owns colour the way its
  budget says; the stylesheet holds a token for every claimed colour and no
  other; storage binds and draws nothing; the specimen catalog draws every
  authored rendition and variant and nothing executable; two compilations
  produce the same bytes.
- `tests/vscode-shell-visual-contract.test.ts` — the pinned Codicons version,
  the literal-character ledger, the one hand-drawn module and its ten registry
  ids, the Codicon each migrated name draws (through the registry), every
  companion sizing rule, every referenced custom property declared.
- `prisena-model`'s `data_type_family` tests — the enum serialises to exactly
  the seven family names. They stopped reading `bindings/storage.json` when
  ADR-0155's phase P8 left it binding no family; the generated wire schemas and
  validators now carry the seven to TypeScript. The storage tag gate,
  `tests/storage-semantics.test.tsx`, left with the tags it tested.

Human, before a change to a drawing or a seed is accepted: open
`design/icon-system/specimens.html` and read the changed marks at every
profile on both surfaces; then the Browser Mock and native smoke in
`AGENTS.md`, in light and dark, on the surfaces that draw the changed mark.
Reduced-motion assertions and Finder-size specimens wait on the profiles that
need them (handoff items 1 and 2).

## 9. Versioning

- Ids are never reused. Removal adds the id to `tombstones.json`.
- An optical revision keeps the id; the graph hash records that something
  changed, and the specimen catalog shows what.
- A change to meaning, Semantic Role, Color Owner or the id rule is a breaking
  decision and requires an ADR; the namespace entry in `registry.json` lists
  the ADRs that admitted it.
- `schemaVersion` is 1. A registry migration is a deterministic, sequential,
  no-I/O `N → N+1` transformation; the compiler rejects a version it does not
  read.
- Provenance URLs are inert metadata; the compiler and the runtime remain
  offline.

## 10. Implementation handoff

Decided, and not yet built. Each names its production migration without
performing it, as #216 asks.

1. **The macOS Document Icon profile.** One document identity for Parquet's
   two extensions (`.parquet`/`.pq`), registered `Viewer` + `Alternate`, with
   explicit `.icns` resources at Finder's sizes (#206). ADR-0155 (2026-09-26)
   removed the other three document identities (ORC, Avro OCF, CSV) with
   their formats before this handoff item was built; the profile below
   applies to Parquet only unless a later format returns. The relation
   between the Document Icon and the fanned-glass App
   Icon is the half of #207 still open, #212 locks the association and Open
   lifecycle, #215 implements it, and #217's disposable-environment spike is
   the effective-behaviour gate. The registry gains a `document` profile set
   and a compiled `.icns` target once #212 decides.
2. **Operational-state companions.** ADR-0099 fixed the composition rule; the
   fixed-slot grammar `prototypes/semantic-state-grammar` recommends (base
   identity, origin, evidence provenance, completeness, status, availability,
   loading, action, each in its own slot; selection on the row only; no
   triple-overlay at 12/16px) is prototype-only, and #208 remains open until it
   is decided and its reduced-motion equivalents are authored.
3. **Four storage pairs under the floor** (ADR-0104): `type.number` against
   `type.temporal` first, then `type.boolean` / `encoding.direct`,
   `codec.uncompressed` / `codec.block-sort`, `encoding.plain` /
   `encoding.direct`; and `parquet.Page.dictionary` against `Page.unknown` at
   24% at 12px (ADR-0101). Moot since ADR-0155's phase P8 (2026-09-28)
   tombstoned every mark this item named; a returning storage or Page mark is
   measured against the floor with the calibrated instrument on branch
   `archive/icon-prototypes` (`profile-sheet`) before it is admitted.
4. **The repository-wide caller migration** ADR-0098 withholds: a decision
   that either retires the name-based `WorkbenchIcon` seam in favour of
   Semantic Mark IDs at the call site, or records why names stay. Since
   ADR-0105 the names are themselves registry bindings, so the question is
   only whether call sites should say `workbench.close` rather than `close`;
   until it is answered, a new icon is a mark plus a binding row, both in the
   registry.
5. **Synonymous Shell names.** `move` and `compare` both draw `arrow-swap`,
   `query` and `search` both draw `search`; ADR-0105 kept one mark per name.
   Merging any pair needs call-site evidence that the meanings are one, then a
   tombstone for the retired id. (`page` and `pageData` both drew
   `file-binary` until ADR-0155's phase P8 removed `pageData`, which nothing
   asked for, and tombstoned `workbench.page-data`.)
6. **Status companions' home.** `workbench.warning`, `workbench.error` and
   `workbench.unavailable` sit in the Workbench namespace until #208 decides
   how operational state composes; if that decision wants a `status`
   namespace, the three move with tombstones.
7. **Roster identities** receive marks when an Adapter admits them, never
   before.

Two handoff items are now moot rather than pending: the Iceberg/Delta
Lake/Hudi Outline fallback pass, and migrating the ORC/Avro/CSV/Iceberg/Hudi/
Delta Lake lettered targets to pictorial marks one per pass. ADR-0155
(2026-09-26) removed those six formats and their Outlines before either pass
started; Parquet's own pictorial pass (ADR-0106) is complete, and a returning
or new format earns its own Outline coverage and, if it starts lettered, its
own pictorial pass under the same rule — draw a subject that is not the
project's logo, on whole pixels where the subject allows, chosen against the
alternatives at 16px and 14px on 1x and 2x rasters.

## Related

- Decisions: ADR-0032 (the `WorkbenchIcon` seam), ADR-0098, ADR-0099,
  ADR-0100, ADR-0101, ADR-0103, ADR-0104, ADR-0105 (the Shell's own marks),
  ADR-0106 (pictorial Target Icons, one target per pass);
  ADR-0058 and `APP_ICON_SPEC.md` for the App Icon.
- Research: [`research/data-format-and-structure-icons.md`](research/data-format-and-structure-icons.md),
  [`research/data-type-encoding-codec-vocabularies.md`](research/data-type-encoding-codec-vocabularies.md),
  [`research/target-identity-colors-and-trademark-boundaries.md`](research/target-identity-colors-and-trademark-boundaries.md),
  [`research/macos-document-icons-and-associations.md`](research/macos-document-icons-and-associations.md).
- Historical design evidence: the icon line's routes are archived on the
  throwaway branch `archive/icon-prototypes`; the independent glass renderer
  was retired on 2026-09-22. The [retirement record](PROTOTYPE_GOVERNANCE.md)
  retains their source locations and decision states. The product registry and
  compiler described here remain maintained.
- Issues: map #202; #203–#206 closed; #207, #208, #212, #215, #217 open on the
  handoff; #209, #210, #211, #213, #214 and #216 are answered by the decisions
  and gates above and await the owner's closing note.
