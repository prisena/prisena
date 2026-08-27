# Data-format and structure icon options

- **Status:** recommendation for Prisena's format targets, Outline, Breadcrumb,
  Explorer, and evidence routes
- **Research date:** 2026-08-27
- **Source policy:** first-party project assets, official icon repositories,
  package metadata, and license/trademark policies only
- **Implementation scope:** research only; no application code or assets changed

## Executive recommendation

There is no mature open-source icon set that supplies both the Apache data-format
marks and the format-native structures Prisena exposes. The practical solution is
a two-layer vocabulary:

1. **Keep `WorkbenchIcon` as the only product seam and keep the already-pinned
   Codicons family for structural semantics.** It already renders at the right
   16 px workbench scale and covers almost every useful concept: schema, field,
   table, file, ordered/unordered list, history, hierarchy, query, run, results,
   and Arrow array. Add typed Prisena names such as `stripe`, `stream`, `block`,
   `partition`, `bucket`, `index`, and `deletionVector` to that adapter; callers
   must not import library-specific names.
2. **Keep neutral, Prisena-owned target glyphs for Parquet, ORC, Avro, CSV, and
   Paimon.** Apache graphics have open copyright licenses but are also project
   trademarks. Do not use one as a recurring in-app icon unless the relevant
   project or ASF Brand Management approves that use in writing.
3. **Use an official logo only in a clearly referential surface**—for example, a
   linked “About Apache Arrow” page—after checking the current project guidance,
   preserving the mark, linking to the project, adding attribution, and avoiding
   any implication that Prisena is an official Apache product.
4. **Do not add another package now.** Simple Icons covers only three relevant
   brands and does not remove trademark conditions. Tabler and Carbon duplicate
   the installed family; Carbon is the best fallback only for a deliberate
   whole-family replacement.

This is an engineering recommendation, not legal advice.

## Current Prisena boundary

Prisena already pins [`@vscode/codicons@0.0.46-28`](../../package.json) and
imports its CSS once. [`WorkbenchIcon`](../../src/components/primitives/WorkbenchIcon.tsx)
maps product names to Codicon classes and keeps five target glyphs local. That is
the correct seam: Explorer, Tabs, Breadcrumb, Outline, and evidence cards can all
share a typed meaning without learning a font class or an upstream asset path.

The current [`InspectionOutlineLevel`](../../src/components/workbench/inspectionOutlineModel.ts)
names only `schema`, `manifest`, `data-file`, `row-group`, `column-chunk`, and
`page`. Add typed presentation names for ORC, Avro, and deeper Paimon nodes;
never recover them by parsing labels.

Three current projection gaps should be corrected before expanding the icon
set:

- [`inspectionOutlineRowVisual`](../../src/components/workbench/InspectionSessionOutline.tsx)
  handles Parquet explicitly and then interprets the remaining File Route as
  Paimon. A standalone ORC, Avro, or CSV non-Schema route can therefore receive
  the Paimon glyph; the current focused tests cover Parquet and Paimon but not
  those three fallthroughs.
- [`explorer.css`](../../src/styles/explorer.css) renders distinct local ORC,
  Avro, and CSV glyphs but gives all three the Parquet color token, while the Tab
  strip already uses their distinct format tokens.
- `codiconByName` is a partial map and the local SVG fallback's final branch is
  the Parquet-like document. New semantic names need an exhaustive provider
  mapping so an omission cannot silently become a Parquet glyph.

## Format and project marks

“Asset exists” and “safe as a normal product icon” are different questions.
Every Apache project name and graphic logo is an ASF trademark. The
[ASF Trademark Policy](https://www.apache.org/foundation/marks/) permits
nominative textual references, but says uses of Apache project graphic logos
other than the stated linking/reference cases require approval. Apache License
2.0 section 6 likewise does not grant trademark rights.

| Target | First-party assets verified | Packaged-library coverage | License and product-use result |
| --- | --- | --- | --- |
| Apache Parquet | The official format repository ships a [mark-only SVG](https://github.com/apache/parquet-format/blob/24102ed5c56e51b610a4897e5f79e76e43732d1d/logo/parquet-logos_1.svg), a [horizontal lockup](https://github.com/apache/parquet-format/blob/24102ed5c56e51b610a4897e5f79e76e43732d1d/logo/parquet-logos_2.svg), and a [stacked lockup](https://github.com/apache/parquet-format/blob/24102ed5c56e51b610a4897e5f79e76e43732d1d/logo/parquet-logos_3.svg). | Simple Icons has slug `apacheparquet` / export `siApacheparquet`. | SVG source is Apache-2.0; the logo is still an ASF project trademark. **Do not adopt as Prisena's routine file/target glyph without approval.** |
| Apache ORC | The official repository supplies a [508×206 PNG wordmark](https://github.com/apache/orc/blob/7f1dd1821bac79ccd017ca73d082bcaba1055b86/site/img/logo.png) and a 16/32 px [`favicon.ico`](https://github.com/apache/orc/blob/7f1dd1821bac79ccd017ca73d082bcaba1055b86/site/favicon.ico), but no SVG logo in that snapshot. | No dedicated ORC mark in Simple Icons, vscode-icons, or Material Icon Theme; the latter only maps `.orc` to its generic `database` asset. | Apache-2.0 repository; ASF trademark rules still apply. The official raster lockup is also a poor 16 px workbench source. **Keep the neutral local glyph.** |
| Apache Avro | The official repository supplies the [airplane mark SVG](https://github.com/apache/avro/blob/a9b88f538c74d2347444fac60d7289abcf231a50/doc/assets/images/logo.svg) and [mark-plus-text SVG](https://github.com/apache/avro/blob/a9b88f538c74d2347444fac60d7289abcf231a50/doc/assets/images/logo-text.svg). Its README explicitly calls the airplane logo a trademark. | Simple Icons has `apacheavro` / `siApacheavro`; vscode-icons has `file_type_avro.svg`. | Apache-2.0 copyright plus ASF trademark. **Do not use the airplane as Prisena product chrome by default.** |
| CSV | CSV is a generic file convention, not one project with a canonical logo. | Tabler has `file-type-csv` / `IconFileTypeCsv`; Material Icon Theme maps CSV/TSV/PSV to its generic `table` asset. | No brand mark is needed. **A document-plus-grid/table glyph and visible `CSV` label are the honest representation.** |
| Apache Paimon | The official website uses [`src/assets/icons/logo.svg`](https://github.com/apache/paimon-website/blob/489f589dd0a5a3853d96661c6d02016002f2db98/src/assets/icons/logo.svg), which is an SVG wrapper around embedded PNG data, plus a true-vector [`public/favicon.svg`](https://github.com/apache/paimon-website/blob/489f589dd0a5a3853d96661c6d02016002f2db98/public/favicon.svg). | Absent from Simple Icons, vscode-icons, and Material Icon Theme. | Apache-2.0 website assets plus ASF trademark. **Keep Prisena's neutral table-format glyph unless approval is obtained.** |
| Apache Arrow | The official [Visual Identity page](https://arrow.apache.org/visual_identity/) provides horizontal, vertical, text-only, and chevron-only SVG/PNG variants for light/dark and transparent/opaque backgrounds, with explicit integrity guidance. | Simple Icons has `apachearrow` / `siApachearrow`. | Apache-owned mark. Use only for a genuine Arrow reference under the project/ASF guidance; Prisena's Arrow result route should continue to use the semantic `symbol-array` icon. |
| Apache DataFusion | The official repository has current [primary-mark SVG variants](https://github.com/apache/datafusion/tree/a38bb10c33cff4e99a2707059df99f6971c96f33/docs/logos/primary_mark) and [standalone-logo SVG variants](https://github.com/apache/datafusion/tree/a38bb10c33cff4e99a2707059df99f6971c96f33/docs/logos/standalone_logo), including a TM in the standalone mark. | Absent from Simple Icons and the two inspected file-icon themes. | Apache-2.0 source plus ASF trademark. It belongs on an engine credit/about surface if approved, not on Run or Plan nodes; those are semantic UI concepts. |

Simple Icons' own [disclaimer](https://github.com/simple-icons/simple-icons/blob/463a118d565d5c8255ea165a5872b777aaab29d5/DISCLAIMER.md)
is important: the repository is CC0, but that does not imply every included brand
mark is CC0, its license data may change, and users must obtain any necessary
permission. Its current data records Arrow, Avro, and Parquet as Apache-2.0 and
links all three to the [ASF marks policy](https://github.com/simple-icons/simple-icons/blob/463a118d565d5c8255ea165a5872b777aaab29d5/data/simple-icons.json).

## Mature generic libraries

| Library | Exact useful names verified | Direct-use mechanism | License / fit |
| --- | --- | --- | --- |
| **VS Code Codicons** (already installed) | `file-binary`, `table`, `symbol-field`, `symbol-key`, `list-ordered`, `list-unordered`, `history`, `git-commit`, `symbol-structure`, `type-hierarchy`, `search`, `run`, `output`, `symbol-array`, `archive`, `package`, `primitive-square`, `diff-removed`, `exclude`, `bracket-dot` | Import `dist/codicon.css` and render `codicon codicon-<name>`, or use the generated SVG sprite. Both mechanisms are documented in the official [Codicons README](https://github.com/microsoft/vscode-codicons#using-css-classes). | Icon/content license CC BY 4.0; repository code MIT. Keep the existing attribution/notices. Best visual and dependency fit. |
| **Tabler Icons React 3.46.0** | `IconFileTypeCsv`, `IconTableRow`, `IconTableColumn`, `IconListTree`, `IconSchema`, `IconBucket`, `IconLayersLinked`, `IconGitCommit`, `IconHierarchy`, `IconDatabase`, `IconFileDatabase` | `import { IconSchema } from '@tabler/icons-react'`; components accept `size`, `color`, and `stroke`. See the official [React package README](https://github.com/tabler/tabler-icons/blob/5a0fe38e97784d94279ce4eb1bf85f9a91bf027e/packages/icons-react/README.md). Raw 24×24 SVGs are also published under [`icons/outline`](https://github.com/tabler/tabler-icons/tree/5a0fe38e97784d94279ce4eb1bf85f9a91bf027e/icons/outline). | MIT. Mature and easy to consume, but its 24 px, 2 px stroke family does not match the current 16 px Codicon workbench. A literal pail-shaped `Bucket` is also not a good explanation of a hash bucket. |
| **Carbon Icons React 11.87.0** | Raw assets include `data--structured`, `data-table`, `column`, `row`, `logical-partition`, `partition--collection`, `flow--stream`, `query`, `result`, `plan`, `version`, `tree-view`, `catalog`, and `data-dictionary`. Component exports follow names such as `DataStructured`, `LogicalPartition`, `FlowStream`, `Query`, `Result`, and `Plan`. | `import { DataStructured } from '@carbon/icons-react'`; the official [package README](https://github.com/carbon-design-system/carbon/blob/bd0b4c897863b7893df461af1f7b8f440a512910/packages/icons-react/README.md) documents 16/20/24/32 px sizing. | Apache-2.0. Richest data vocabulary, but introduces a second family, helper dependencies, and a postinstall telemetry package. Consider only as a deliberate whole-family replacement. |
| **Simple Icons 16.28.0** | `apachearrow`, `apacheavro`, `apacheparquet`; no ORC, Paimon, or DataFusion at the inspected snapshot. It has no row-group/page/stripe/manifest vocabulary because it is a brand library. | Download an SVG, use `icons/<slug>.svg`, or `import { siApacheparquet } from 'simple-icons'`; see the official [usage guide](https://github.com/simple-icons/simple-icons/blob/463a118d565d5c8255ea165a5872b777aaab29d5/README.md#node-usage). | Repository/package CC0, but per-icon license and trademark conditions remain. Coverage is too narrow for Prisena and adds no legal shortcut. |
| **VS Code file-icon themes** | vscode-icons 12.19.0 has only `file_type_avro.svg` and `file_type_parquet.svg` among these targets. Material Icon Theme maps CSV to `table` and ORC/Parquet to `database`; see [`fileIcons.ts`](https://github.com/material-extensions/vscode-material-icon-theme/blob/dbdaf3dec361471986530da138053538dfce9d6a/src/core/icons/fileIcons.ts). | These are themes, not React APIs; reuse means vendoring assets. | vscode-icons code is MIT but icons are CC BY-SA 4.0 or brand-owned per its [README](https://github.com/vscode-icons/vscode-icons/blob/5c19e38ab7f2eef4848f997dfd8301196a66a00b/README.md#license); Material Icon Theme is MIT. Coverage and license handling are worse than the current seam. Reject. |

## Concrete Prisena mapping

The icon must express **node kind**, while the adjacent text carries the exact
format term. Color may reinforce category but must not replace the label.

| Prisena node | Product name to expose through `WorkbenchIcon` | Default glyph | Rationale |
| --- | --- | --- | --- |
| Parquet / ORC / Avro / CSV / Paimon target | existing `parquet`, `orc`, `avro`, `csv`, `paimon` | current neutral local SVG | Stable non-brand target identity at 16 px; visible format label remains mandatory. |
| Schema / field | existing `schema` / `columnChunk` or new `field` | `symbol-structure` / `symbol-field` | Already present and visually consistent. |
| Parquet Row Group | existing `rowGroup` | `table` | Major tabular subdivision. |
| Parquet Column Chunk | existing `columnChunk` | `symbol-field` | Column-scoped physical chunk. |
| Parquet Page | existing `page`; page variants remain typed | `file-binary`; dictionary `symbol-key`; index `list-ordered` | Preserves today's page-kind differentiation. |
| ORC Stripe | new `stripe` | `table` | Format-native analogue of a major columnar subdivision; label says “Stripe”. |
| ORC Stream | new `stream` | `symbol-field` | A column/kind-scoped physical stream; avoids the event/network meaning of “broadcast”. |
| Avro Header | new `header` | `bracket-dot` | Metadata framing rather than a data row. |
| Avro Block | new `block` | `primitive-square` | Repeated physical container; label provides the Avro meaning. |
| Paimon Snapshot | existing `snapshot` | `history` (or `git-commit` if the whole family changes) | Versioned point in table state, not a clock or status badge. |
| Paimon Manifest / data file | existing `manifest` / `dataFile` | `list-unordered` / `file-binary` | Already implemented and semantically sound. |
| Paimon Partition | new `partition` | `list-tree` | Logical subdivision; avoid implying a Git branch. |
| Paimon Bucket | new `bucket` | `package` | Hash/layout container. Do **not** use Tabler's literal pail just because its name is “Bucket”. |
| Paimon Index | new `index` | `list-ordered` | Ordered lookup evidence; keep distinct from status/error colors. |
| Paimon Deletion Vector | new `deletionVector` | `diff-removed` | Explicit removed-row mask; label and count remain authoritative. |
| Query / immutable Run / Plan / Results / Arrow | existing `query`, `run`, `plan`, `results`, `arrow` | `search`, `run`, `type-hierarchy`, `table`, `symbol-array` | Existing mappings are clearer than engine/project logos. |

## Adoption checklist

1. Extend only the typed product vocabulary and central mapping. Test each glyph
   at 16 px in all themes and interaction states; text must remain sufficient.
2. Keep target marks and structural glyphs separate. Even an approved Parquet
   logo would identify the format, not a Row Group or Page.
3. For any future Apache logo, record approval, vendor the exact unmodified
   first-party asset, link and attribute it, retain license/NOTICE material, and
   recheck before distribution.
4. Pin asset versions/hashes in the relevant upstream/third-party notice. Never
   load runtime icons from a CDN in the native app.

## Reproducible source snapshots

Coverage assertions above were checked against these official repository heads:
Parquet `24102ed5`, ORC `7f1dd182`, Avro `a9b88f53`, Paimon website `489f589d`,
DataFusion `a38bb10c`, Codicons `0d9537ef`, Simple Icons `463a118d`, Tabler
`5a0fe38e`, Carbon `bd0b4c89`, vscode-icons `5c19e38a`, and Material Icon Theme
`dbdaf3de`. Negative coverage claims are snapshot-specific and should be
rechecked before a future dependency decision.
