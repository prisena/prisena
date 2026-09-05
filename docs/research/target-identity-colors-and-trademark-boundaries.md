# Target identity colors and trademark boundaries

- **Status:** research input for the Prisena Semantic Mark System
- **Research date:** 2026-08-28
- **Source policy:** first-party project repositories, project sites, standards,
  licenses, and trademark policies only
- **Scope:** target identity names, classifications, source palettes, asset
  provenance, and safe-use boundaries; no application code or production asset
  changed

This is product-design research, not legal advice.

## Resolution

This research supports one conservative legal and provenance boundary: Prisena
should not vendor, trace, crop, or recolor an upstream project logo into a
recurring Workbench Target Icon or macOS Document Icon unless a retained written
permission covers that exact use. It also gives the later prototype bounded
inputs without deciding the final artwork:

1. use each canonical project name when text identifies the target;
2. retain the target class so a later prototype can test class-aware geometry;
3. treat the two-letter forms below as **candidate compact mnemonics**, not
   approved abbreviations or locked glyph content;
4. treat first-party colors as **observed reference colors**, not as an
   upstream-approved Prisena palette or already-selected Product Identity Color;
5. let the later color/glyph prototype choose Prisena-owned geometry and
   light/dark tokens after collision, contrast, monochrome, and label-hidden
   testing; and
6. keep support state, structure role, evidence, and operational status out of
   the Product Identity Color.

The source palettes cannot be assumed to work as final tokens: Apache Avro,
Apache Paimon, Apache Iceberg, Apache Hudi, Delta Lake, and Velox all contribute
colors in a crowded blue/cyan region. The later prototype must measure whether
particular candidates actually collide rather than treating this observation as
a completed palette decision. A reference seed records ancestry; it does not
override Prisena's color-distance, contrast, monochrome, or no-label acceptance
gates.

## Canonical target taxonomy

The fourteen requested names do not all denote file formats. The registry must
retain the class so the later geometry prototype can avoid presenting an engine
or database as though it were a file; this research does not prescribe the
silhouette itself.

| Stable registry identity | Canonical display name | Candidate compact mnemonic | Classification from the first-party source |
| --- | --- | --- | --- |
| `target.apache-parquet` | **Apache Parquet** | `PQ` | Column-oriented data **file format**. The [format repository](https://github.com/apache/parquet-format/tree/24102ed5c56e51b610a4897e5f79e76e43732d1d) describes Parquet as a column-oriented data file format. |
| `target.apache-orc` | **Apache ORC** | `OR` | Self-describing, type-aware columnar **file format**. See the [official repository](https://github.com/apache/orc/tree/7f1dd1821bac79ccd017ca73d082bcaba1055b86). |
| `target.apache-avro` | **Apache Avro** | `AV` | Data serialization system with an Object Container File representation, not merely a table. See the [official project repository](https://github.com/apache/avro/tree/d02512a5d7cc75c552ec1a7fcd50ed01b960911c). |
| `target.csv` | **CSV** | `CS` | Generic `text/csv` interchange convention, not a branded software project. [RFC 4180](https://www.rfc-editor.org/rfc/rfc4180) documents the common format and MIME type. |
| `target.apache-paimon` | **Apache Paimon** | `PM` | **Lake format** for building a realtime lakehouse architecture for streaming and batch operations. This is the wording in the [official repository](https://github.com/apache/paimon/tree/55fe85f641b82ba8cebf6d555884641eb9546078); “platform” is not used as the registry class. |
| `target.apache-iceberg` | **Apache Iceberg** | `IB` | Open table format for large analytic datasets. See the [official project site](https://iceberg.apache.org/) and [repository](https://github.com/apache/iceberg/tree/81045840187d172df9a9abb32a7c39420a4f10fc). |
| `target.apache-hudi` | **Apache Hudi** | `HU` | Open-source data lakehouse **platform**, with an open table format as its core. This is the wording used by the [official site](https://hudi.apache.org/); the [official repository](https://github.com/apache/hudi/tree/85033e339f667c0d0bd8ed16de465bf27c517e3a) is the pinned source snapshot. |
| `target.delta-lake` | **Delta Lake** | `DL` | Open-source storage framework/lakehouse table format, not a standalone data file. See the [official project site](https://delta.io/) and [repository](https://github.com/delta-io/delta/tree/61edf2b84120659df2f70ba03b78d332c6d35714). |
| `target.lancedb` | **LanceDB** | `LA` | The OSS target is an embedded multimodal retrieval library/database, not the Lance file format or LanceDB Enterprise. See the [official repository](https://github.com/lancedb/lancedb/tree/9d3962686e847be3e81a48005642b01f7ad9698f) and [official OSS FAQ](https://docs.lancedb.com/faq/faq-oss). |
| `target.vortex` | **Vortex** | `VX` | Extensible columnar data **format and toolkit**. See the [official site](https://vortex.dev/) and [repository](https://github.com/vortex-data/vortex/tree/1fe8dda030764bb3ac6faed21182fb968b516529). |
| `target.nimble` | **Nimble** | `NM` | Meta-created columnar **file format**. The [official repository](https://github.com/facebookincubator/nimble/tree/acead744054eb006da753390ba80d3b6a29212ce) also says it is work in progress and gives no stability guarantee. |
| `target.velox` | **Velox** | `VL` | Composable C++ **execution engine library**, not a file or table format. See the [official site](https://velox-lib.io/) and [repository](https://github.com/facebookincubator/velox/tree/b7be48aaa3a1300cbc2099d42d244ec42511297d). |
| `target.leveldb` | **LevelDB** | `LD` | Embedded ordered key-value storage library. See the [official Google repository](https://github.com/google/leveldb/tree/7ee830d02b623e8ffe0b95d59a74db1e58da04c5). |
| `target.rocksdb` | **RocksDB** | `RK` | Embeddable persistent key-value store backed by a log-structured database engine. See the [official project site](https://rocksdb.org/) and [repository](https://github.com/facebook/rocksdb/tree/d699ffbd5cd3c77e6c7db10abf806027d6823ea6). |

`OR`, `CS`, and the other two-letter forms are research candidates, not claimed
upstream abbreviations and not a decision to put letters inside the final
artwork. Accessible names and ordinary visible labels must use the canonical
display name. A Product Identity Color indicates only the identity in this
table; it must not imply that Prisena currently supports the target.

## 2026-08-28 verification snapshot

The GitHub links in this document were rechecked against each repository's
default branch on 2026-08-28 (Asia/Shanghai). The immutable commits used for
classification, license, negative asset search, or asset provenance are:

| Repository | Verified default-branch commit |
| --- | --- |
| `apache/parquet-format` | [`24102ed5c56e51b610a4897e5f79e76e43732d1d`](https://github.com/apache/parquet-format/commit/24102ed5c56e51b610a4897e5f79e76e43732d1d) |
| `apache/orc` | [`7f1dd1821bac79ccd017ca73d082bcaba1055b86`](https://github.com/apache/orc/commit/7f1dd1821bac79ccd017ca73d082bcaba1055b86) |
| `apache/avro` | [`d02512a5d7cc75c552ec1a7fcd50ed01b960911c`](https://github.com/apache/avro/commit/d02512a5d7cc75c552ec1a7fcd50ed01b960911c) |
| `apache/paimon` | [`55fe85f641b82ba8cebf6d555884641eb9546078`](https://github.com/apache/paimon/commit/55fe85f641b82ba8cebf6d555884641eb9546078) |
| `apache/paimon-website` | [`489f589dd0a5a3853d96661c6d02016002f2db98`](https://github.com/apache/paimon-website/commit/489f589dd0a5a3853d96661c6d02016002f2db98) |
| `apache/iceberg` | [`81045840187d172df9a9abb32a7c39420a4f10fc`](https://github.com/apache/iceberg/commit/81045840187d172df9a9abb32a7c39420a4f10fc) |
| `apache/hudi` | [`85033e339f667c0d0bd8ed16de465bf27c517e3a`](https://github.com/apache/hudi/commit/85033e339f667c0d0bd8ed16de465bf27c517e3a) |
| `delta-io/delta` | [`61edf2b84120659df2f70ba03b78d332c6d35714`](https://github.com/delta-io/delta/commit/61edf2b84120659df2f70ba03b78d332c6d35714) |
| `lancedb/lancedb` | [`9d3962686e847be3e81a48005642b01f7ad9698f`](https://github.com/lancedb/lancedb/commit/9d3962686e847be3e81a48005642b01f7ad9698f) |
| `vortex-data/vortex` | [`1fe8dda030764bb3ac6faed21182fb968b516529`](https://github.com/vortex-data/vortex/commit/1fe8dda030764bb3ac6faed21182fb968b516529) |
| `facebookincubator/nimble` | [`acead744054eb006da753390ba80d3b6a29212ce`](https://github.com/facebookincubator/nimble/commit/acead744054eb006da753390ba80d3b6a29212ce) |
| `facebookincubator/velox` | [`b7be48aaa3a1300cbc2099d42d244ec42511297d`](https://github.com/facebookincubator/velox/commit/b7be48aaa3a1300cbc2099d42d244ec42511297d) |
| `google/leveldb` | [`7ee830d02b623e8ffe0b95d59a74db1e58da04c5`](https://github.com/google/leveldb/commit/7ee830d02b623e8ffe0b95d59a74db1e58da04c5) |
| `facebook/rocksdb` | [`d699ffbd5cd3c77e6c7db10abf806027d6823ea6`](https://github.com/facebook/rocksdb/commit/d699ffbd5cd3c77e6c7db10abf806027d6823ea6) |

Iceberg, Delta Lake, LanceDB, Vortex, and Velox advanced after the prior day's
research snapshot. The four repository-hosted image assets among those five
retained exactly the SHA-256 values recorded below; Velox's current website SVG
also retained its recorded hash. These are source snapshots, not claims about a
project release version. Mutable project sites and the Hudi, Velox, and RocksDB
website assets were retrieved again on 2026-08-28.

The mutable policy pages were also rechecked on that date. The ASF page labels
itself policy version 1.2 (March 2021). The Linux Foundation trademark list says
it was last updated 2024-11-19, while its usage guidelines, Meta's open-source
trademark policy, and Google's general brand guidance expose no policy version
number on the reviewed page.

## First-party assets and observed source palettes

The following values were extracted from the exact first-party assets listed.
They are observations of the asset, not a claim that the project publishes a
formal brand-color specification. SVG values are literal paint tokens (or their
RGB equivalents). Raster values are frequent source RGBA components after
excluding transparent/white background and antialiasing noise. In particular,
the LanceDB violet and pale violet are stored with partial alpha, so their
displayed composite depends on the background; they are not documented solid
brand colors.

| Target | First-party asset evidence | Observed source palette | Candidate prototype seed (non-normative) | Provenance boundary |
| --- | --- | --- | --- | --- |
| Apache Parquet | Official repository [mark-only SVG](https://github.com/apache/parquet-format/blob/24102ed5c56e51b610a4897e5f79e76e43732d1d/logo/parquet-logos_1.svg), with horizontal and stacked lockups beside it. | Single fill `#55ACEE` (the SVG encodes the equivalent RGB percentages). | `#55ACEE`, tagged `observed-official-asset`; final Light/Dark values remain undecided Prisena tokens. | **Reference only.** Do not copy the Parquet mark into product chrome without ASF approval. |
| Apache ORC | Official repository [raster wordmark](https://github.com/apache/orc/blob/7f1dd1821bac79ccd017ca73d082bcaba1055b86/site/img/logo.png) and small favicon. | Green `#63D14E` with black `#000000`. | `#63D14E` is the direct observed candidate for testing. | **Reference only.** The raster wordmark is also unsuitable as a compact source master. |
| Apache Avro | Official [airplane mark SVG](https://github.com/apache/avro/blob/d02512a5d7cc75c552ec1a7fcd50ed01b960911c/doc/assets/images/logo.svg) and [mark-plus-text SVG](https://github.com/apache/avro/blob/d02512a5d7cc75c552ec1a7fcd50ed01b960911c/doc/assets/images/logo-text.svg). | Deep indigo `#000094`, blue `#0068E0`, cyan `#1CCCFC`. | `#000094` is one candidate for collision testing; this research does not choose it as the final Avro token. | **Reference only.** Do not reproduce or trace the airplane. |
| CSV | RFC 4180 is a text-format memo, not a visual identity system; there is no project repository or project-logo authority to inspect. | None. In particular, Microsoft Excel green is not a CSV standard color. | `prisena-authored`, to be selected by the color prototype. | Record that there is no upstream project asset; final geometry and any mnemonic remain prototype decisions. |
| Apache Paimon | Official website [vector favicon](https://github.com/apache/paimon-website/blob/489f589dd0a5a3853d96661c6d02016002f2db98/public/favicon.svg); the larger website logo wraps embedded raster data. | Blue `#0666FF`. | `#0666FF` is the direct observed candidate for testing. | **Reference only.** Do not vendor or trace the Paimon logo; final geometry remains a prototype decision. |
| Apache Iceberg | Official repository [Iceberg mark SVG](https://github.com/apache/iceberg/blob/81045840187d172df9a9abb32a7c39420a4f10fc/site/docs/assets/images/Iceberg-logo.svg), plus raster wordmark/icon variants in the same directory. | Blue/ice ramp including `#266FA8`, `#4B94CB`, `#68C1EA`, and pale `#EAF7FD`. | `#68C1EA` is one candidate for collision/contrast testing, not a selected final token. | **Reference only.** Do not copy the iceberg illustration. |
| Apache Hudi | ASF-published [Hudi logo PNG](https://www.apache.org/logos/res/hudi/default.png). | Navy `#06376D`, mid blue `#074D86`, cyan `#0DB1F9`. | `#06376D` is one candidate for blue/cyan collision testing, not a selected final token. | **Reference only.** Keep the original artwork out of product chrome without approval. |
| Delta Lake | Official repository [light SVG](https://github.com/delta-io/delta/blob/61edf2b84120659df2f70ba03b78d332c6d35714/docs/src/assets/delta-lake-logo-light.svg) and [dark SVG](https://github.com/delta-io/delta/blob/61edf2b84120659df2f70ba03b78d332c6d35714/docs/src/assets/delta-lake-logo-dark.svg). | Cyan `#00ADD4`, with text/background companions `#17181C` and `#FFFFFF`. | `#00ADD4` is the direct observed candidate for testing. | **Reference only.** LF Projects governance does not make the logo a product-icon asset. |
| LanceDB | Official repository [logo PNG](https://github.com/lancedb/lancedb/blob/9d3962686e847be3e81a48005642b01f7ad9698f/docs/src/assets/logo.png). | Violet RGB `#645FFF` at alpha `0x33`, black `#000000`, and pale-violet RGB `#E4E4FF` at alpha `0x99` in dominant pixels. | `#645FFF` is a hue reference only; opacity/compositing must not be silently converted into a claimed official solid color. | **Reference only.** No reviewed first-party source granted routine third-party logo use. |
| Vortex | Official repository [white logo SVG](https://github.com/vortex-data/vortex/blob/1fe8dda030764bb3ac6faed21182fb968b516529/vortex-web/public/logo.svg) and [white compact mark](https://github.com/vortex-data/vortex/blob/1fe8dda030764bb3ac6faed21182fb968b516529/vortex-web/public/logo-icon.svg). The current public site also presents the logo in white. | The mark itself is monochrome white. The site uses several UI accents, but no reviewed first-party brand guide declares one as the Vortex identity color. | `prisena-authored`; do not promote an incidental website accent to “official Vortex color.” | **Reference only** for the upstream mark; final geometry and any mnemonic remain prototype decisions. |
| Nimble | No standalone logo, mark, brand, favicon, SVG, PNG, or ICO asset was located in the recursively enumerated pinned first-party repository tree. | None. Meta blue is not evidence of a Nimble project color. | `prisena-authored`. | Record the bounded negative search; final geometry and any mnemonic remain prototype decisions. |
| Velox | Current official site [Velox logo SVG](https://velox-lib.io/img/velox-logo.svg). | Navy `#001D6D`, blue `#143D99`, steel blue `#3569C4`, light blue `#4A98E5`. | `#3569C4` is one candidate for collision testing, not a selected final token. | **Reference only.** Meta permits nominative text more readily than logo use. |
| LevelDB | No standalone logo, brand, favicon, SVG, PNG, or ICO asset was located in the recursively enumerated pinned first-party repository tree. | None. Google’s four-color palette is not a LevelDB palette. | `prisena-authored`. | Record the bounded negative search; do not substitute a Google `G` or Google colors. |
| RocksDB | Official site [RocksDB logo SVG](https://rocksdb.org/static/logo.svg). | Navy `#0F2647` and amber `#FFBE00`. | Amber `#FFBE00` and navy `#0F2647` are candidates for testing; this research does not choose their final roles. | **Reference only.** Do not reproduce the rocks/orbit artwork. |

The initial color prototype can therefore test ten observed source-color seeds
(`Parquet`, `ORC`, `Avro`, `Paimon`, `Iceberg`, `Hudi`, `Delta Lake`, `LanceDB`,
`Velox`, and `RocksDB`) and four as explicitly Prisena-authored (`CSV`, `Vortex`,
`Nimble`, and `LevelDB`). The prototype remains free to reject or adjust every
candidate. This is intentionally not described as an “official palette.”

## Source-license matrix

The license of source code or of a repository-hosted image is a copyright
permission, not a trademark permission. The following matrix records the
first-party license evidence for every identity and the separate asset boundary.

| Target | First-party source/license evidence | Asset and name boundary |
| --- | --- | --- |
| Apache Parquet | [`Apache-2.0`](https://github.com/apache/parquet-format/blob/24102ed5c56e51b610a4897e5f79e76e43732d1d/LICENSE) | ASF says project logos are Apache-licensed copyrighted works but separately controlled trademarks; recurring product-icon use still requires written approval. |
| Apache ORC | [`Apache-2.0`](https://github.com/apache/orc/blob/7f1dd1821bac79ccd017ca73d082bcaba1055b86/LICENSE) | Same ASF name/logo boundary. |
| Apache Avro | [`Apache-2.0`](https://github.com/apache/avro/blob/d02512a5d7cc75c552ec1a7fcd50ed01b960911c/LICENSE.txt) | Same ASF name/logo boundary. |
| CSV | [RFC 4180](https://www.rfc-editor.org/rfc/rfc4180) is an informational RFC; the RFC text is governed by its publication-era terms, whose chronology is explained by the [IETF Trust copyright FAQ](https://trustee.ietf.org/documents/trust-legal-provisions/copyright-policy-and-tlp-faq/). | Prisena needs only the generic format name, not copied RFC prose or an upstream image. No project-logo license exists to inherit. |
| Apache Paimon | [`Apache-2.0`](https://github.com/apache/paimon/blob/55fe85f641b82ba8cebf6d555884641eb9546078/LICENSE) | Same ASF name/logo boundary. |
| Apache Iceberg | [`Apache-2.0`](https://github.com/apache/iceberg/blob/81045840187d172df9a9abb32a7c39420a4f10fc/LICENSE) | Same ASF name/logo boundary. |
| Apache Hudi | [`Apache-2.0`](https://github.com/apache/hudi/blob/85033e339f667c0d0bd8ed16de465bf27c517e3a/LICENSE) | Same ASF name/logo boundary; the ASF logo-gallery PNG is not a blanket product-icon permission. |
| Delta Lake | [`Apache-2.0`](https://github.com/delta-io/delta/blob/61edf2b84120659df2f70ba03b78d332c6d35714/LICENSE.txt) | The repository license covers copyright on repository material subject to its terms, but it does not supply a trademark grant. The LF Projects boundary below remains controlling for safe product use. |
| LanceDB | [`Apache-2.0`](https://github.com/lancedb/lancedb/blob/9d3962686e847be3e81a48005642b01f7ad9698f/LICENSE) | Apache License section 6 grants no trademark rights. No dedicated first-party logo-use policy or explicit product-icon grant was found in the reviewed repository, documentation, or public site. |
| Vortex | [`Apache-2.0`](https://github.com/vortex-data/vortex/blob/1fe8dda030764bb3ac6faed21182fb968b516529/LICENSE) | The repository license does not replace the LF Projects trademark boundary or grant a recolored/composite logo use. |
| Nimble | [`Apache-2.0`](https://github.com/facebookincubator/nimble/blob/acead744054eb006da753390ba80d3b6a29212ce/LICENSE) | No project image was found; the Meta policy separately controls project names/logos and does not justify importing Meta corporate branding. |
| Velox | [`Apache-2.0`](https://github.com/facebookincubator/velox/blob/b7be48aaa3a1300cbc2099d42d244ec42511297d/LICENSE) | The source license is not evidence that the separately served website logo may become Prisena product chrome; Meta's trademark policy applies independently. |
| LevelDB | [`BSD-3-Clause`](https://github.com/google/leveldb/blob/7ee830d02b623e8ffe0b95d59a74db1e58da04c5/LICENSE) | The license prohibits using Google/contributor names to endorse or promote derived products without permission. No LevelDB image was found, and Google corporate/product branding is not a substitute. |
| RocksDB | Source is offered under [`GPLv2`](https://github.com/facebook/rocksdb/blob/d699ffbd5cd3c77e6c7db10abf806027d6823ea6/COPYING) or [`Apache-2.0`](https://github.com/facebook/rocksdb/blob/d699ffbd5cd3c77e6c7db10abf806027d6823ea6/LICENSE.Apache), as stated by the [official repository](https://github.com/facebook/rocksdb/tree/d699ffbd5cd3c77e6c7db10abf806027d6823ea6). | Neither source option grants routine use of the separately served website logo as product chrome; Meta's trademark policy applies independently. |

## Trademark and license boundary

### Apache Software Foundation projects

Apache Parquet, Apache ORC, Apache Avro, Apache Paimon, Apache Iceberg, and
Apache Hudi share one decisive rule. The [ASF Trademark Policy](https://www.apache.org/foundation/marks/)
says that all ASF project names and graphic logos are ASF trademarks. It permits
nominative reference to the software, but says project graphic logos may be used
without advance permission only in the stated hyperlink/reference case; all
other uses require written approval from ASF Brand Management or the relevant
project VP. The policy also warns that an Apache-licensed derivative graphic can
still be an infringing, confusingly similar trademark.

Their Apache-2.0 source licenses do not solve that issue. [Apache License 2.0
section 6](https://www.apache.org/licenses/LICENSE-2.0) explicitly says that the
license does not grant permission to use trade names, trademarks, service marks,
or product names except for reasonable customary descriptions of origin and
NOTICE reproduction.

Consequences for Prisena:

- canonical text such as “Apache Parquet” is appropriate to identify the target;
- the no-advance-permission project-logo case is narrowly an official logo on a
  website used solely as a hyperlink to the applicable ASF project; this
  research does **not** treat an in-app About/help surface as that website case;
- a Finder Document Icon, Explorer icon, Tab icon, or recurring target badge is
  product chrome, not that narrow hyperlink case; and
- copying, tracing, cropping, recoloring, combining, or making a recognizably
  similar derivative is blocked pending written approval.

### Linux Foundation projects

Delta Lake’s site says it is a sub-project of Linux Foundation Projects, and the
Vortex site identifies Vortex as an incubating project and a series of LF
Projects. Both sites direct readers to LF Projects for project policies. The
[Linux Foundation Trademark Usage
Guidelines](https://www.linuxfoundation.org/legal/tm-usage) state that an
open-source copyright license does not imply a trademark license; logos must not
be altered, recolored, or combined with other elements. They permit an official
logo as a link to the applicable project under the stated conditions, while
commercial or marketing use otherwise requires express permission.

The [public Linux Foundation trademark
list](https://www.linuxfoundation.org/legal/trademarks), last updated
2024-11-19 on the reviewed page, does not enumerate “Delta Lake” or “Vortex.”
This review therefore does not claim that the list proves a particular owner or
registration status for either mark, and it found no project-specific logo grant.
The general LF Projects rules are the conservative boundary signposted by the
projects themselves; direct logo reuse still needs owner clarification or
written permission.

Consequently, use the project name nominatively and independently author any
routine Prisena mark. Do not recolor the official cyan Delta mark or the white
Vortex mark into a Prisena file icon.

### Meta open-source projects

Nimble, Velox, and RocksDB fall under the [Meta Open Source Trademark
Policy](https://opensource.fb.com/legal/trademark/). It allows nominative fair
use when only the minimum necessary mark is used and gives the project name—but
not stylized wording or a logo—as its explicit example. All other project-name
or logo uses require written permission.

Consequences:

- display the canonical text name and a Prisena-owned glyph;
- do not use the Velox or RocksDB logo artwork in Target/Document icons;
- do not infer or invent a Nimble logo from Meta branding; and
- record `trademarkUse: nominative-text` unless written permission is actually
  obtained.

### LanceDB

The LanceDB repository is [Apache-2.0 licensed](https://github.com/lancedb/lancedb/blob/9d3962686e847be3e81a48005642b01f7ad9698f/LICENSE),
so Apache License section 6 still means that the code/content license does not
grant trademark rights. No dedicated LanceDB logo-use or trademark policy was
located in the reviewed first-party repository, documentation, or public site.
That absence is not permission. Treat the violet logo as reference-only and ask
the owner before any direct reuse.

### LevelDB and Google identity

LevelDB source uses the [BSD 3-Clause license](https://github.com/google/leveldb/blob/7ee830d02b623e8ffe0b95d59a74db1e58da04c5/LICENSE),
whose third condition prohibits using Google’s or contributors’ names to endorse
or promote derived products without written permission. Google’s [Brand Resource
Center guidance](https://about.google/brand-resource-center/guidance/) permits
plain-text informational references but says not to imply endorsement or imitate
Google’s logo, distinctive color combination, or product icons.

LevelDB has no project logo in the reviewed tree, so there is no gap to fill with
the Google `G`: use an original `LD` key-value-store mark and a Prisena-authored
color.

### RocksDB source-license detail

The RocksDB repository says its source is dual-licensed under GPLv2 or Apache
2.0 in its [official README](https://github.com/facebook/rocksdb/tree/d699ffbd5cd3c77e6c7db10abf806027d6823ea6).
That governs source use, not the separate website logo. The Meta trademark
policy remains the controlling safe boundary for the project name and logo in
Prisena product chrome.

### CSV

CSV has no project owner or canonical logo. Use of a generic table/grid and the
text `CSV` does not require borrowing a spreadsheet application’s identity.
Prisena should deliberately avoid an Excel-like document silhouette or exact
Excel green, because that would replace a neutral interchange format with an
unrelated vendor identity.

## Reference versus copied-asset test

An asset is **reference-only** when the upstream file is inspected to learn the
canonical name, general visual character, and source palette, while the shipped
Prisena drawing has independently authored geometry and source paths. A single
observed color may seed the later OKLCH palette, provided the final registry says
it is a Prisena token and the result does not reproduce the upstream mark’s
distinctive composition.

Treat the work as a **copied or derivative upstream asset** if any of these are
true:

- the upstream SVG path, bitmap, embedded image, or font glyph ships in Prisena;
- a tool traces, vectorizes, crops, masks, recolors, or simplifies the upstream
  logo;
- the new mark preserves the distinctive upstream silhouette/composition even
  with freshly drawn paths;
- the official logo is placed inside Prisena’s document sheet, database
  cylinder, table frame, or App Icon; or
- an exact multi-color arrangement is retained so the result reads as the
  upstream logo rather than a Prisena target mark.

For a copied/derivative asset, stop the default design path. A separate approval
must identify the trademark owner, permission terms, allowed surfaces,
modification rules, attribution/NOTICE obligations, expiry or revocation terms,
and exact approved asset hash. “The repository is open source” is never approval.

## Provenance facts for the later registry design

Whichever canonical source layout the registry decision adopts, every target
needs a provenance record, including targets with no upstream image. The
absence record prevents a later contributor from silently introducing an
unofficial community logo. The following object demonstrates the facts that
must survive; it is not a decision about the final JSON schema, filenames, or
generated-versus-authored boundary.

```json
{
  "id": "target.apache-parquet",
  "canonicalName": "Apache Parquet",
  "candidateCompactMnemonic": "PQ",
  "classification": "file-format",
  "reference": {
    "kind": "first-party-asset",
    "projectUrl": "https://parquet.apache.org/",
    "sourceUrl": "https://github.com/apache/parquet-format/blob/24102ed5c56e51b610a4897e5f79e76e43732d1d/logo/parquet-logos_1.svg",
    "sourceRevision": "24102ed5c56e51b610a4897e5f79e76e43732d1d",
    "retrievedAt": "2026-08-28",
    "sha256": "eb226a99f788cdc117d173a9d9bb0aa214352af0c01ea4ed29506481996ab1b0",
    "mimeType": "image/svg+xml",
    "observedPalette": ["#55ACEE"],
    "licenseSpdx": "Apache-2.0",
    "licenseUrl": "https://github.com/apache/parquet-format/blob/24102ed5c56e51b610a4897e5f79e76e43732d1d/LICENSE",
    "trademarkOwner": "Apache Software Foundation",
    "trademarkPolicyUrl": "https://www.apache.org/foundation/marks/",
    "trademarkUse": "reference-only",
    "writtenApprovalEvidence": null
  },
  "prisenaIdentity": {
    "geometryOwnership": "prisena-original",
    "sourceColorKind": "observed-reference-seed",
    "sourceColor": "#55ACEE",
    "finalLightToken": null,
    "finalDarkToken": null,
    "notAnOfficialProjectAsset": true
  }
}
```

Facts and invariants the eventual source record must preserve:

- asset presence distinguishes a first-party chromatic asset, a first-party
  monochrome asset, and a bounded `no-first-party-asset-found` search result;
- `sourceRevision` is a full immutable commit when the asset is in Git;
- URL-only website assets also require the retrieved byte hash and date;
- palette entries state their extraction method (`svg-fill`, `dominant-raster`,
  or `none`) in the final schema;
- `trademarkUse` is `reference-only`, `nominative-text`, or
  `copied-with-written-approval`; there is no generic `open-source-logo` state;
- `writtenApprovalEvidence` points to a retained approval record and must never
  be inferred from a source license;
- an original target with no source asset still records the searched first-party
  repository revision and `sourceColorKind: prisena-authored`; and
- final tokens are versioned separately from the observed source palette so an
  optical correction never rewrites history.

## Reproducible asset snapshot

The palette extraction used these exact byte hashes. They are research evidence,
not assets to add to the product bundle.

| Target asset | Upstream revision or retrieval source | SHA-256 |
| --- | --- | --- |
| Apache Parquet mark SVG | `apache/parquet-format@24102ed5c56e51b610a4897e5f79e76e43732d1d` | `eb226a99f788cdc117d173a9d9bb0aa214352af0c01ea4ed29506481996ab1b0` |
| Apache ORC logo PNG | `apache/orc@7f1dd1821bac79ccd017ca73d082bcaba1055b86` | `ac46d0020cf80227d1be86c09b5dc01f8380d9496b5a330a001df669155cc591` |
| Apache Avro mark SVG | `apache/avro@d02512a5d7cc75c552ec1a7fcd50ed01b960911c` | `5056da849cfca958a9a58488570ec05fb1eaade1aaabde5b539ba8ca90f7a847` |
| Apache Paimon favicon SVG | `apache/paimon-website@489f589dd0a5a3853d96661c6d02016002f2db98` | `0a930c741ca3452091b1cf5a60854d675c1bcb99c11d352dc5437860020147b0` |
| Apache Iceberg mark SVG | `apache/iceberg@81045840187d172df9a9abb32a7c39420a4f10fc` | `752dc874fb32746404f4de441958993459e8fcbe4f1805517f7d62d30db20759` |
| Apache Hudi logo PNG | `https://www.apache.org/logos/res/hudi/default.png`, retrieved 2026-08-28 | `914c5994c31eeba3a9afde9a1280598b485cf018cd50ebf93496e1c24a6cdc72` |
| Delta Lake light SVG | `delta-io/delta@61edf2b84120659df2f70ba03b78d332c6d35714` | `e4cfc796fae95220406bbbb89fc68c3cd3ad782739dfb2849587bdb53cef5d6d` |
| Delta Lake dark SVG | `delta-io/delta@61edf2b84120659df2f70ba03b78d332c6d35714` | `598106205e61bd3dd179c3eb0ebe1ee3a015ce75affff07ee1de1c44815b224d` |
| LanceDB logo PNG | `lancedb/lancedb@9d3962686e847be3e81a48005642b01f7ad9698f` | `8108ce5e0533ebac83a5ad95ff25ba8e0bee4a8a3f2a6404d132c58c48510448` |
| Vortex white logo SVG | `vortex-data/vortex@1fe8dda030764bb3ac6faed21182fb968b516529` | `a4ca14042f95a83cc92bbd02dc62cadf620a5a191c19b2fdcb1f3881ae6db0ad` |
| Velox website logo SVG | `https://velox-lib.io/img/velox-logo.svg`, retrieved 2026-08-28 | `e932369434bd7177430b861dfda2366a38aee25af0893e64d4a3b04a54753b12` |
| RocksDB website logo SVG | `https://rocksdb.org/static/logo.svg`, retrieved 2026-08-28 | `aac7c5e0ea46f76de42486775da90407b060803e5c7cc9f36aa95f1ce5ffbf80` |

CSV, Nimble, and LevelDB intentionally have no asset hash. The Nimble and
LevelDB records must name the pinned repository tree searched and state the
bounded `no-first-party-asset-found` result. CSV instead records that RFC 4180
has no project repository or project-logo authority. Vortex has an asset hash
but no chromatic logo seed.

## Remaining uncertainties

- No reviewed first-party source published a formal color specification for
  these fourteen identities. Every color in this document is an asset
  observation or a Prisena-authored placeholder, not a certified brand token.
- The reviewed Linux Foundation trademark list does not name Delta Lake or
  Vortex, so this research does not establish their exact trademark owner or
  registration status. Their sites' LF Projects policy links justify a
  conservative no-logo-reuse boundary, not a positive license conclusion.
- LanceDB exposes no reviewed dedicated trademark/logo-use policy, and the
  separately served Velox and RocksDB website logo files expose no
  asset-specific reuse grant in the reviewed pages. Direct reuse therefore
  remains blocked without owner clarification.
- The Nimble and LevelDB no-asset findings are bounded to the exact recursively
  enumerated source trees above. A future first-party asset can replace that
  negative record only with a new revision, byte hash, and policy review.
- Trademark policies and mutable website assets can change. A shipping review
  must re-fetch policy pages and URL-hosted assets rather than treating this
  2026-08-28 snapshot as perpetual permission.

## Handoff to the design prototype

The next prototype can now work from a bounded input:

- test whether class-aware, Prisena-owned base geometry improves recognition;
- the candidate compact mnemonics in this document, with no assumption that
  letters must appear in the final artwork;
- observed source colors as candidate metadata only;
- authored colors for CSV, Vortex, Nimble, and LevelDB;
- an explicit blue/cyan collision test for Avro, Paimon, Iceberg, Hudi, Delta,
  and Velox;
- light/dark, color/monochrome, and label-hidden comparisons; and
- no official logo paths, bitmaps, or recognizable tracings in the prototype's
  candidate assets.

No conclusion in this research changes Prisena’s current support claim. Future
targets remain identity vocabulary only until a separate product and adapter
decision admits them.
