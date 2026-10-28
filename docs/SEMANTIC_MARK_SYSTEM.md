# Semantic Mark System

**2026-10-28 table-format marks:** stage S2 of the
[table-format Document alignment](TABLE_DOCUMENT_ALIGNMENT_PLAN.md) (plan
D4–D6) gives the four table formats their marks.
- **Targets.** Each table format has a fresh pictorial target with a
  Prisena-authored seed, bound as its plugin's `open.icon`:
  - `target.delta-table` (`deltaTable`) draws a river delta's distributaries;
  - `target.paimon-table` (`paimonTable`) draws the approved LSM levels under
    a new id;
  - `target.hudi-table` (`hudiTable`) draws two file groups, each a base file
    followed by its log files;
  - `target.iceberg-table` (`icebergTable`) draws an iceberg at the waterline.
- **Structure glyphs.** Eleven fresh glyphs draw the table concepts, one per
  concept whichever format has it (ADR-0103): `table-commit`, `table-history`
  (the pinned Codicon `history`), `manifest-listing`, `table-manifest`,
  `table-data-file`, `table-partition`, `file-id-group`, `base-log-slice`,
  `row-deletion-bitmap`, `file-tombstone` and `change-feed`. Hudi's log block
  reuses `structure.record-block`, whose meaning now covers both formats. None
  has a Color Owner.
- **The data-file level.** `tableDataFile` is the table plugins' level in
  palette slot 4. It is drawn with its own glyph, so the Shell's `dataFile`
  keeps its own tone across every plugin.
- **Retired ids.** All the retired table-format ids stay tombstoned.
- **Review.** The candidates, seeds and the owner's choice are recorded in the
  alignment plan's ledger.

**2026-10-28 preserve shared data-file role:** a plugin target declaration that
uses the existing `dataFile` binding no longer replaces its shared Workbench
data/storage role. The source83 resolution fix and combination regression
restore the contract below after DuckDB's declaration exposed an override of
Properties/metric tones across plugins. No mark meaning, Semantic Role, Color
Owner, source graph or generated mark is changed; regeneration is unnecessary.
The [prior Hudi checkpoint](research/hudi-cow-mor-integration-verification-20261028.md)
keeps source752c native and83 BrowserMock evidence separate; the
[current c0/f7 record](research/hudi-mainf7-integration-verification-20261028.md)
tracks the later shared-runtime/consumer qualification without changing mark meaning.

**2026-10-21 shared ORC structure:** the Stripe, its Column and its Stream
reuse `structure.row-group`, `structure.column-chunk` and
`structure.stored-payload` for the same physical-group, field-segment and
stored-payload concepts. The meanings and `drawnFor`/provenance now describe
both formats. Shell aliases `stripe` and `stream` preserve the existing
`bytes` utility binding's tone; the ORC declaration assigns its own three
structural palette slots. No new silhouette, Color Owner or retired ID is
introduced. Parquet's existing level assignments stay unchanged.

**2026-10-21 ORC development target:** `target.orc-file`, bound as `orcFile`,
marks an ORC inspection target with three enclosed stripes and their columns.
Its standard and compact drawings are independently authored; its violet
identity seed is Prisena-authored and follows the existing contrast derivation.
The retired `target.apache-orc` remains tombstoned. The dedicated target icon keeps
the shared `dataFile` icon's data/storage meaning unchanged across plugins.
The generated graph and specimens are authoritative for the current count.

**2026-10-17 Cancel's stop:** `workbench.stop`, bound by the Shell as `stop`,
is Cancel's mark for a queued or running Run, on the Query editor and the Run
page. Its pinned Codicon `debug-stop` is the stop square Code-OSS pairs with
its run triangle. It replaces the Close mark Cancel had borrowed: below a
576px editor page ([#659](https://github.com/prisena/prisena/issues/659))
Cancel draws only its mark, and an ✕ there read as closing the Run's Tab. It
has no Color Owner and no status meaning. The counts below include it.

**2026-10-17 Run page views:** a Run's evidence is read on its page as three
views ([ADR-0182](decisions/0182-read-a-runs-evidence-on-its-page-and-retire-the-run-result-tool.md)).
`workbench.profile`, bound by the Shell as `profile`, is the new Profile
view's mark: the runtime metrics a Run's operators reported. Its provider is
the pinned Codicon `pulse`; it has no Color Owner. The page's evidence Tabs,
its breadcrumb and its Outline rows draw it beside `workbench.results` and
`workbench.plan`. Two meanings are restated because
the Run Result Tool and the Arrow page are gone: `workbench.results` (`table`)
now means a Run's Results view and the Rows it shows, as well as the Preview
Tool's rows, and `workbench.arrow` (`symbol-array`) the Arrow batch summaries
the Results view reads as Batches. No mark is removed. The counts below
include the new mark.

**2026-10-17 Run Tab pin:** `workbench.pin`, bound by the Shell as `pin`,
marks a Run Tab kept open during bulk closes. Its pinned Codicon `pinned`
replaces that Tab's Close control; invoking it unpins without moving or
closing the Tab. It has no Color Owner and uses the control's neutral surface
color, with no new status meaning. The counts below include it.

**2026-10-13 byte parts:** a Page's bytes and the parts of them are named by
marks, as the owner asked for the Bytes page to speak the Workbench's marks
([ADR-0178](decisions/0178-browse-a-pages-complete-bytes-in-fixed-windows.md)).
The Shell binds `structure.stored-payload`, the byte grid the retired 64-byte
Stored payload route drew, as `bytes`; its meaning is now a Page's stored
bytes, the reads that open them, and bytes no decoder tells apart. Three
Workbench marks are admitted, each a pinned Codicon with no Color Owner:
`workbench.byte-header` (`byteHeader`, `bracket`), a header read field by
field; `workbench.byte-values` (`byteValues`, `symbol-variable`), encoded
values; and `workbench.byte-dictionary` (`byteDictionary`, `symbol-enum`), a
dictionary's entries. Repetition and definition levels reuse the REPEATED and
OPTIONAL cardinality marks, whose meaning they record. Each part is drawn in
its byte tone (§7) on the Bytes page, its page's preview and the Selected
bytes Tool, and in the page's tone on the page's picture of its bytes; the
Bytes page's subject bar, its crumb, its reads and the Tool's tab draw
`bytes`. The counts below include them.

**2026-09-30 Properties Tool:** `workbench.properties` is the Properties
Tool's mark ([ADR-0158](decisions/0158-state-the-routed-subjects-properties-in-a-balanced-list.md)).
The Shell binds it as `properties`; the Tool Dock draws it on the Tool's tab
and the document page's Properties read beside its label. Its provider is
the already pinned Codicon `info`; it has no Color Owner. It replaces the
File Tool's borrowed `structure.data-file`, which named a file even where
the Tool's subject is not one; that mark's own meaning is unchanged. The
counts below include it.

**2026-09-29 navigation controls:** `workbench.arrow-right` is the neutral
Forward mark for the next reachable location in Workspace history. The Shell
binds it as `arrowRight` and `NavigationControls` draws it beside the existing
`arrowLeft` Back mark at 16px inside a 28px action target. Its provider is the
already pinned Codicon `arrow-right`; it has no Color Owner. The existing
`workbench.arrow` continues to mean an Arrow RecordBatch. The counts below
include the new navigation mark.

**2026-09-28 reversal:** [ADR-0155](decisions/0155-simplify-to-one-format-generic-plugin-path.md)'s
phase P8 removed 33 marks on 2026-09-28 — all 20 storage marks, eight
structure marks (`row-group`, the five Page kinds, `stored-payload`,
`symbol-field`) and five Workbench marks (`page-data`, the three
field-cardinality companions, `columns`) — with their bindings, the
`storageMarkAdapter`, `Glyphs.tsx`'s `StorageMark`, the nine generated
storage colour tokens and the 19 storage-era tokens of `src/styles/tokens.css`,
reasoning that nothing drew them once phase P5b-2 had moved Parquet onto the
generic Inspection Document. Nothing drew them because the Document had lost
its icons, not because it no longer needed them. Removed 2026-09-28 by mistake
and restored the same day with identical meaning; the never-reuse rule is not
weakened, this is a reversal of a removal. Every mark, binding, rendition and
token is byte-for-byte what it was (graph `3e42c447f293b9cb` again), the 33
ids left `tombstones.json`, and the Inspection Document now names the icons
and marks it draws (§5, §7). The counts below include them.

**2026-09-06 refinement:** [ADR-0107](decisions/0107-make-schema-and-preview-metadata-readable.md)
adds seven Data Type family colours, renders their compact glyphs at 16px, and
admits three neutral field-cardinality companions. The current counts below
include that owner-requested change.

**Status: specification, recorded 2026-09-05; counts updated 2026-10-21.** The
registry, compiler, drift check, specimen catalog and the four admitted
namespaces are implemented and gate-green; every mark the application draws —
111 of them, including the ORC target, stop, Profile, pin, byte, Properties and navigation marks above, after [ADR-0155](decisions/0155-simplify-to-one-format-generic-plugin-path.md)
tombstoned 47 format-specific marks with the formats they served on
2026-09-26 and its phase P5 admitted `target.csv-file` when CSV returned (its
phase P8's removal of 33 more was reversed the same day, above) — comes from
the registry, and the Shell's icon names are registry bindings (ADR-0105). The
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
| `bindings/structure.json` | `format`, `nativeKind`, cross-format `role` → Structure mark, nine Parquet and three ORC rows | hand |
| `bindings/storage.json` | storage sub-namespace, exact source identity → Storage mark, 32 rows | hand |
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
`marks/storage/compression-codec/lz77` derives `storage.compression-codec.lz77`
with no special case.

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
| `target` | 8 | 16 | `compact-12`, `standard` | per mark | ADR-0099, ADR-0100, ADR-0101, ADR-0106, ADR-0184, ADR-0188, ADR-0213, ADR-0214 |
| `structure` | 23 | 23 | `standard` | none | ADR-0099, ADR-0101, ADR-0103, ADR-0111, ADR-0188, ADR-0213, ADR-0214 |
| `storage` | 20 | 80 | `compact-12`, `compact-16`, `presentation-24`, `presentation-32` | Data Type per family; encoding/codec per sub-namespace (9 tokens) | ADR-0101, ADR-0104, ADR-0107 |
| `workbench` | 78 (68 pinned Codicons, 10 authored, 8 variants) | 86 | `standard` | none | ADR-0032, ADR-0105, ADR-0107, ADR-0182 |

[ADR-0155](decisions/0155-simplify-to-one-format-generic-plugin-path.md)
(2026-09-26) removed every format but Parquet. `target.apache-avro`,
`target.apache-hudi`, `target.apache-iceberg`, `target.apache-orc`,
`target.apache-paimon`, `target.csv`, `target.delta-lake` and 47 format-specific
`structure.*` ids that only those formats' native kinds bound (manifest,
Snapshot, Stripe, File Slice, deletion vector and the rest) moved to
`tombstones.json` and are never reused. `bindings/target.json` binds
`target.apache-parquet` and `target.csv-file`, the fresh id CSV earned when
ADR-0155's phase P5 re-added it as a development format (`target.csv` stays
tombstoned); `bindings/structure.json` binds nine Parquet and three ORC native kinds.
`tombstones.json` is the record of what a future decision could not silently
reclaim.

The rules the budget rests on:

- **Identity spends hue and a pictorial mark.** A Target Icon is a filled
  pictorial mark whose subject is what the target's name means or what the
  format is — never a project's logo without written approval on file — in
  the colour derived from its brand seed, migrated one target at a time
  (ADR-0106). Parquet draws a herringbone parquet tile; CSV draws delimited
  text, four records of three fields as filled bars whose delimiter gaps are
  staggered from record to record (three records at `compact-12`), in the
  Prisena-authored seed `#B35C32` the retired `target.csv` carried. The table
  formats draw what their name means or what they are: Delta Lake a river
  delta's distributaries, Paimon its LSM levels, Hudi its file groups of a
  base file and its log files, Iceberg an iceberg at the waterline. Each has a
  Prisena-authored seed, since all four upstream blues would collide with
  Parquet's and with each other. A future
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
  The Inspection Document Outline keeps the rule through each outline node's
  `icon`: Parquet's draws the file, schema, Row Group, Column Chunk and Page
  marks, and a node that names none takes the icon of the page it opens.
- **A concept gets one silhouette, whichever format owns it.** Parquet and
  ORC now share physical-group, field-segment and stored-payload silhouettes.
  Within-format uniqueness still applies: no two node
  kinds of one format may share a mark, because those stand side by side in
  one tree (ADR-0103). It governs Parquet's nine bound native kinds now and
  applies to the returning ORC nodes as well.
- **Data Type families own seven colours.** Number, text, temporal, boolean,
  nested, binary and other use the Adapter's typed family and the registry's
  corresponding colour group. The exact source label stays beside a 16px glyph:
  the Inspection Document's type labels arrive with the family's mark id and
  draw as a tag in the family's colour. Value Encoding and Compression Codec
  retain their namespace colours and groupings. [ADR-0107](decisions/0107-make-schema-and-preview-metadata-readable.md)
  records the owner's change from ADR-0104's namespace-only Data Type colour.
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
- **Every domain has a real `other`.** `structure.role.other`,
  `storage.data-type.other`, `storage.value-encoding.other` and
  `storage.compression-codec.other` are authored marks with drawings. Nothing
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
| `compact-12` | 12px | The size below which a frame is unaffordable; a lettered Target draws the bare mnemonic here and a pictorial one a reduced drawing, Storage draws its densest core. No product surface renders a Target below 13px today, so the Target rendition is real and unreached |
| `compact-16` | 16px | Storage's compact Workbench size: the Inspection Document's type, codec and encoding tags (the schema table's tags before it) |
| `standard` | 16px and above; for `workbench`, every size the Shell renders, 11px to 24px | One drawing declared for a range, not a scaled one: measured across 12/16/24/32 the structure set changes only one pair, and only at 12px (ADR-0101); the Shell's marks are sized by their surface, as Codicons always were (ADR-0105) |
| `presentation-24` | 24px | Storage at presentation size, where the cores' detail is meant to arrive |
| `presentation-32` | 32px | The largest in-application storage rendition |

A profile's name states the size it is authored for; the compiler refuses a
profile it cannot size, because the specimen catalog draws every rendition at
that size and never guesses one.

A macOS Document profile is named by CONTEXT.md and ADR-0101 as a separate
concern with Finder's own sizes (16 to 512 points, `@2x`); it is not in the
registry yet and is part of the handoff below.

The connected editor strip uses the existing marks: a 16px glyph inside a
24–28px action target. Activity rail glyphs retain their 24px scale. Hover,
selection and keyboard focus belong to the control surface, not to a new
rendition or a change to the mark's meaning or Color Owner. Long-name context
labels never replace a Target mark or its source name.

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
| `--mark-target-orc-file` | `#A96DC4` · 4.71:1 | `#975bb1` · 4.53:1 |
| `--mark-target-avro-file` | `#789A49` · 5.41:1 | `#5d7d2c` · 4.54:1 |
| `--mark-target-delta-table` | `#37A643` · 5.56:1 | `#008621` · 4.55:1 |
| `--mark-target-paimon-table` | `#5d7aea` · 4.51:1 | `#516bda` · 4.51:1 |
| `--mark-target-hudi-table` | `#cf5791` · 4.50:1 | `#bf4883` · 4.51:1 |
| `--mark-target-iceberg-table` | `#A4B8D0` · 8.59:1 | `#63758c` · 4.53:1 |
| `--mark-storage-data-type-number` | `#4FA8A0` · 6.18:1 | `#208179` · 4.50:1 |
| `--mark-storage-data-type-text` | `#97AB63` · 6.91:1 | `#687b33` · 4.51:1 |
| `--mark-storage-data-type-temporal` | `#739DCA` · 6.15:1 | `#4e77a1` · 4.50:1 |
| `--mark-storage-data-type-boolean` | `#C981B2` · 6.03:1 | `#a15d8c` · 4.52:1 |
| `--mark-storage-data-type-nested` | `#A38CCD` · 5.97:1 | `#7f68a7` · 4.54:1 |
| `--mark-storage-data-type-binary` | `#C49A50` · 6.71:1 | `#956c1d` · 4.54:1 |
| `--mark-storage-data-type-other` | `#9CA2AB` · 6.78:1 | `#6f747d` · 4.51:1 |
| `--mark-storage-value-encoding` | `#9A7BD4` · 5.11:1 | `#8363ba` · 4.52:1 |
| `--mark-storage-compression-codec` | `#B08268` · 5.18:1 | `#966a51` · 4.50:1 |

ADR-0155 (2026-09-26) removed the other seven targets' tokens
(`--mark-target-apache-orc`, `-apache-avro`, `-csv`, `-apache-paimon`,
`-apache-iceberg`, `-apache-hudi`, `-delta-lake`) with their formats; the
compiler no longer emits them. The Shell's `--icon-parquet` in
`src/styles/tokens.css` is an alias of the target token and declares nothing
of its own, so the registry remains the single source of identity colour in
the product.

Proximity between derived colours is reported in `audit.json` and deliberately
not enforced — ADR-0100 and ADR-0106 make the letters, or the pictorial shape,
carry identity precisely because hue does not, and a storage tag always
carries its exact label. The closest pair on both surfaces is the nested Data
Type family against Value Encoding (20.5 apart in dark, 20.0 in light); a
target's nearest neighbour is the binary family, 39.2 from the CSV file target
in light. This closed the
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
  declares. Each table plugin's `open.icon` is its target kind's name
  (`deltaTable`, `paimonTable`, `hudiTable`, `icebergTable`), bound to its
  `target.*-table` mark. `bindings/target.json` bound eight format names before ADR-0155
  (2026-09-26) tombstoned the other seven with their formats.
- **Structure.** `format` + `nativeKind` resolves to a role and a mark.
  Parquet's nine native kinds bind nine marks (`bindings/structure.json`);
  three ORC kinds reuse their matching concepts. The table formats' native
  kinds bind the eleven table concept glyphs, and Hudi's log block reuses
  Avro's record block. The
  tenth, `structure.data-file`, is named directly by the Shell (`dataFile`)
  rather than by an Adapter (ADR-0111), so no native kind claims it. The
  Parquet adapter names a Page kind's mark by id on the kind's text
  (`structure.data-page-v1` and its four siblings) and the Schema catalog's
  leaf mark
  (`structure.symbol-field`, bound to `parquet.SchemaField`) on a leaf's name,
  a group's name taking the Schema's own `workbench.schema` as the Outline's
  schema rows do; both draw in the Schema level's tone. ADR-0155 tombstoned the 47
  marks that only the other seven formats' native kinds bound. The eleven
  cross-format roles remain declared:
  `schema-contract`, `revision`, `metadata-inventory`, `data-artifact`,
  `physical-group`, `field-segment`, `encoded-unit`, `stored-payload`,
  `pruning-structure`, `deletion-vector` and `layout-coordinate`.
- **Storage.** An exact source token resolves per sub-namespace — the Parquet
  `Encoding` enum for Value Encoding and its `CompressionCodec`, including
  both `UNCOMPRESSED` and `NONE`, for Compression Codec — and a token the
  vocabulary does not name lands on that sub-namespace's `other`. The Worker
  classifies before presentation: `prisena-model`'s `storage_mark` module
  states the Value Encoding and Compression Codec rows of
  `bindings/storage.json` in Rust (`value_encoding_mark`,
  `compression_codec_mark`, a codec classified by its name before any
  parameters, so Parquet's `ZSTD(ZstdLevel(1))` is `ZSTD`), and its tests hold
  the two equal row for row. The adapters publish the id beside the untouched
  label as an Inspection Document marked value.
  `src/components/primitives/storageMarkAdapter.ts` is the frontend's lookup
  of the same table and `storageMarkSvg` the `compact-16` rendition
  `Glyphs.tsx`'s `StorageMark` injects.
- **Data Type.** Its seven identities are the families themselves (`number`,
  `text`, `temporal`, `boolean`, `nested`, `binary`, `other`), because a type
  label is parameterised by nature — `FIXED_LEN_BYTE_ARRAY(5)`,
  `Timestamp(Microsecond, UTC)` — and the family is the fact an Adapter can
  state that a presentation seam cannot recover. Each Rust crate classifies its
  own typed vocabulary into `prisena_model::DataTypeFamily` and serialises it
  beside the untouched label: Parquet's physical `Type` and `LogicalType` /
  `ConvertedType` as `physicalTypeFamily` and `logicalTypeFamily` on schema
  fields, Column Chunks and Page Detail; Arrow's `DataType` as `typeFamily` on
  every Query result and `rows` window column, which the generated wire
  validators hold to the seven. `DataTypeFamily::mark_id` names a family's
  mark (`storage.data-type.number`), and the Parquet and CSV adapters publish
  it on every type label of their Documents, the Parquet catalog, field and
  Column Chunk types as `type` values that also state their layer (physical
  or logical); the Preview Tool's rail draws a
  one-column window's type after the mark its `typeFamily` names (Query
  result headers state the type label alone). Nothing reads the label to
  recover a family.

- **Workbench.** A `WorkbenchIcon` name resolves through
  `bindings/workbench.json` to a Workbench, Target or Structure mark. The compiler emits the
  table `as const` and the adapter derives its name type from it, so a name
  exists exactly when the registry binds it. ADR-0155 removed the Paimon-only
  `partition` and `bucket` names with their format; `bindings/workbench.json`
  binds 78 names today. An Inspection Document names Workbench icons by these
  names, and the Workbench draws a name it does not bind as the kind's default.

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
| `drawn-for-agrees` | a Storage or Structure mark claiming an identity the bindings send elsewhere, or that no binding names |

Generated outputs, all tracked, all mechanically regenerated and drift-checked:

| Output | Read by |
| --- | --- |
| `src/generated/semanticMarks.ts` | `WorkbenchIcon` (and its `MarkIcon`), `targetKindIcon`, `Glyphs.tsx`, `storageMarkAdapter`, the Document renderer's `documentIcons.ts`, the registry test — the catalog (`SEMANTIC_MARKS`, `SEMANTIC_MARK_BY_ID`, each authored rendition with its `viewBox`, each mark's `variants`) and the four binding tables, `WORKBENCH_ICON_BINDINGS` emitted `as const` |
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
  whose `standard` rendition it draws: an authored drawing for the three targets
  (Parquet and the CSV file), Row Group, Column Chunk, the data file and the
  five Parquet Page kinds; a provider rendition — a `<span>` carrying the
  pinned Codicon — for the other 62 Shell names. ADR-0155 tombstoned the
  manifest/snapshot marks and the nine ORC Stream kinds that the other seven
  formats' Outlines used. Every call site still passes a name. A hand-edited
  catalog with no `standard` rendition draws a bare document, deliberately
  without an interior, so nothing unmapped can look like Parquet. Its
  `MarkIcon` draws a mark by its Semantic Mark ID through the same path, for
  the ids an Inspection Document names (a Page kind, a cardinality
  companion); an id the catalog does not hold draws nothing. A caller
  may name a state with `variant`, which draws that variant's `standard`
  rendition instead.
- `src/components/workbench/WorkbenchLayoutControls.tsx` draws each title-bar
  layout toggle in its part's mark (`primarySidebar`, `bottomPanel`,
  `secondarySidebar`) while the part is requested open and in that mark's
  `off` variant — the pinned `layout-sidebar-left-off`, `layout-panel-off` and
  `layout-sidebar-right-off` Codicons — while it is closed, as Code-OSS
  1.139.1's layout control toggles its icons. The Customize Layout dialog keeps
  the default rendition beside its stated visibility, as the upstream picker
  keeps a fixed icon beside its check. No id was added: a part hidden is a
  state of the part's mark.
- `src/components/workbench/NavigationControls.tsx` consumes `arrowLeft` and
  `arrowRight` for Workspace history in each Window's title bar. Availability
  comes from reachable history targets; disabled styling uses neutral Shell
  tokens and does not change either mark's meaning or Color Owner. The target
  and the macOS shortcut remain in each button's accessible name and tooltip.
- `src/components/primitives/Glyphs.tsx` holds no geometry either. Its ten
  exports keep their props and their bare `<svg>` element, and read the
  `workbench.*` authored rendition — or the named variant the props select:
  `disclosure/expanded`, `sort-direction/descending`, `null-placement/last`,
  `appearance/dark` and `/light` — from the catalog. The element carries no
  `.workbench-icon`, so the single-class rules that resize these still win.
  `SortDirectionGlyph` and `NullPlacementGlyph` are drawn by
  `StorageEvidenceSemantics.tsx`'s `SortingDirectionLabel`, the picture of an
  Inspection Document `sortOrder` value: each key's column, its direction in
  `--sort-ascending` or `--sort-descending`, and its null placement.
- `storageMarkAdapter.ts` resolves a Data Type family, a Value Encoding token
  or a Compression Codec token, and `Glyphs.tsx`'s `StorageMark` injects the
  `compact-16` rendition.
- The Inspection Document renderer (`src/components/document/`) resolves every
  drawn slot in `documentIcons.ts` — a Workbench icon name this build binds,
  or a mark the catalog holds; anything else falls back to the kind's default
  and never throws — and lends a card, metric tile, crumb or Outline row the
  tone of the level its icon names. Target-icon inference supplies the file
  role only when that icon has no established Workbench or declared-level role:
  reusing `dataFile` as a plugin's Open icon must not recolor unrelated data-file
  evidence as a selected-file target. Explicit plugin `levels` retain their
  declared palette-slot precedence (including Parquet's Page use of `page`);
  this inference rule changes no mark identity, drawing or Color Owner.
  `documentMarks.tsx` draws a marked value:
  a Storage mark's words as a tag in its colour group's compiled token, keyed
  by the mark's `colorOwner` (`data-color-owner` in `document.css`), a Page
  kind in the Page level's tone as the Page-kind badge drew it, a cardinality
  companion in the muted neutral; a codec or encoding the vocabulary does not
  name lands on its `other` mark and is drawn subdued, with a tooltip saying
  so. A `compressionRatio` value is its factor beside its observational band
  (`--ratio-*`, `CompressionRatioIndicator`), a `sortOrder` value the sort
  marks above. A page's crumbs, a page's subject-bar tags (a physical Page's
  kind), a `rows` window's scope trail and its annotation column headers draw
  the icon their document names, in the tone of its level. A `type` value is
  a tag after its family's mark, square for a physical type and rounded for a
  logical one; a `flow` list or `flow` block draws `workbench.flow` between
  what it joins; a link into another page ends in `workbench.chevron`; a
  page's subject-bar actions draw their link's icon (`preview`,
  `introspect`). Stored bytes are tinted by what they hold with colour
  tokens, one hue per part (ADR-0178), each an alias of a
  categorical hue clear of the accent, the status tones and coverage: the
  Page header in `--byte-header` (the violet of `--semantic-metadata`),
  repetition levels in `--byte-repetition` (the gold of `--level-data-file`),
  definition levels in `--byte-definition` (the pink of `--level-page`),
  values and dictionary values, which never share a Page, in `--byte-values`
  (the teal of `--semantic-data`), and compressed or unmapped bytes in
  `--byte-opaque` (the slate of `--type-binary`), hatched where a strip
  draws the view whole. Before, how values
  nest and which are present drew one violet, and the header the accent. A
  byte is flat, its part's tone 72% of the way from the text colour on a 10%
  tint of it (every other header field 18%) that runs unbroken across a
  group of bytes and down the rows, with no corner, underline or gap of its
  own, at least 4.5:1 over the page's surface in both themes
  (`tests/theme-semantic-contrast.test.ts`). A selection is the editor's
  selection wash, `--accent-fg` on `--selection-row`, in place of each
  byte's part tint, the region it covers outlined in `--accent` wherever a
  byte beside it is outside, and the byte the reader is at is the solid
  accent; all three outrank every part's tint, a header field's alternate
  shade and a field's outline among them, and the wash and the solid accent
  both read at least 4.5:1 over the page's surface in both themes. The nearest neighbours are the teal against the coverage fill, the
  gold against the warning tone and the pink, which is the Page level's own,
  so the legend's words, not hue alone, name a part, and forced colours give
  each part its own underline (solid, dashed, dotted, double, wavy). The
  Selected bytes Tool tints its groups' heads with the same tokens, by the
  part that holds the selection, and plain for one across parts
  (`is-byte-header`, `is-byte-structure`, `is-byte-presence`,
  `is-byte-values`, `is-byte-dictionary`, `is-byte-opaque`, in the
  Properties grammar's head colour), and leaves the little-endian readings,
  which are the reader's and no part's, untinted;
  each group still names its part in words. Every surface that names a part
  names it by the same mark in its tone (`BYTE_PART_ICONS` in
  `documentIcons.ts`): `byteHeader` for a header, `fieldRepeated` and
  `fieldOptional` for the levels that record those cardinalities,
  `byteValues`, `byteDictionary`, and `bytes` for bytes no decoder tells
  apart — the Bytes page's legend and its page's preview, each entry after
  its part's Storage-marked facts as tags, the Selected bytes Tool's group
  heads, and the Parquet Page's picture of its bytes. The Open
  page names the unit a plugin declares for its capture under that unit's
  icon (Parquet's `rowGroup`, in its Row Group level's slot). Every glyph is
  `aria-hidden`; the words stay the accessible name.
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
  unique, bindings resolve; the Shell's 78 names bind to marks with a
  `standard` rendition and the registry-backed ones (`parquet`, `csvFile`,
  `columnChunk`, `dataFile`, `rowGroup`, `pageDictionary`, `close`) still
  point where they did; every mark is reachable through a binding or
  `Glyphs.tsx`; no tombstoned id is in the catalog, and the 33 ids restored on
  2026-09-28 stay out of `tombstones.json`; a structure mark claims only the
  native kinds the bindings send to it; no format draws two kinds with one
  mark; each namespace owns colour the way its budget says; the stylesheet
  holds a token for every claimed colour and no other; codecs collapse without
  merging identities; every storage identity resolves once; the specimen
  catalog draws every authored rendition and variant and nothing executable;
  two compilations produce the same bytes.
- `tests/vscode-shell-visual-contract.test.ts` — the pinned Codicons version,
  the literal-character ledger, the one hand-drawn module and its ten registry
  ids, the Codicon each migrated name draws (through the registry), every
  companion sizing rule, every referenced custom property declared.
- `tests/document-icons.test.tsx` — every icon name and mark id the recorded
  Parquet, CSV, Delta, Paimon and Hudi Documents
  (`test-data/mock/documents/`) name resolves to a binding; every registry id and name satisfies the model's patterns; the
  renderer draws the metric strip, each card's icon, the type, codec,
  encoding and Page-kind marks and the cardinality companions `aria-hidden`,
  and draws the kind's default, without throwing, for a name or id it does
  not bind.
- `prisena-model`'s tests — `data_type_family`: the enum's serialised names
  are exactly the seven identities `bindings/storage.json` binds, each to the
  mark `mark_id` names; `storage_mark`: every Value Encoding and Compression
  Codec row classifies to the mark it binds; `document`: every Shell name and
  mark id `bindings/workbench.json` binds satisfies `ICON_NAME_PATTERN` and
  `MARK_ID_PATTERN`. The Worker's
  `every_page_draws_the_registry_grammar_the_parquet_pages_had` and its CSV
  counterpart hold every name and id the adapters publish to the registry.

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
  mark decision, recorded in `CHANGELOG.md` and here (§1); the namespace entry
  in `registry.json` lists the ADRs that admitted it.
- Reversing a removal the same day, with identical meaning, restores the ids
  rather than reusing them (the 2026-09-28 reversal above); a mark removed for
  good stays tombstoned.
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
   24% at 12px (ADR-0101). Redraw under `marks/`, re-measure with the
   calibrated instrument on branch `archive/icon-prototypes` (`profile-sheet`),
   `marks:write`.
4. **The repository-wide caller migration** ADR-0098 withholds: a decision
   that either retires the name-based `WorkbenchIcon` seam in favour of
   Semantic Mark IDs at the call site, or records why names stay. Since
   ADR-0105 the names are themselves registry bindings, so the question is
   only whether call sites should say `workbench.close` rather than `close`;
   until it is answered, a new icon is a mark plus a binding row, both in the
   registry.
5. **Synonymous Shell names.** `move` and `compare` both draw `arrow-swap`,
   `query` and `search` both draw `search`, `page` and `pageData` both draw
   `file-binary`; ADR-0105 kept one mark per name. Merging any pair needs
   call-site evidence that the meanings are one, then a tombstone for the
   retired id.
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


### Returning Avro OCF marks (2026-10-21)

`target.avro-file` is a fresh identity: a schema-bearing container above record
Blocks, independently authored at 16px and 12px, with a Prisena-owned green
seed. It makes no Apache logo or brand-color claim. `structure.ocf-header`
(`avro.Header`, metadata inventory) and `structure.record-block`
(`avro.DataBlock`, physical group) are fresh neutral silhouettes with no Color
Owner. Workbench aliases are `avroFile`, `avroHeader` and `avroBlock`; only
Blocks declare structural level `recordBlock` in palette slot one. Retired
`target.apache-avro`, `structure.avro-header` and `structure.avro-block` remain
tombstoned. The graph now contains 114 marks; generation supplies the exact
light/dark contrast audit. These marks add no renderer or format switch.
