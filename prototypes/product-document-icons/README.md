# Product Identity and Finder Document Icon family — throwaway prototype

> **PROTOTYPE / STATIC FIXTURE / THROWAWAY.** This route is read-only and fully in memory. It calls no Tauri command, filesystem source, Launch Services API, persistence API, or network endpoint. It does not change macOS associations and makes no new support claim.

Question tested for [Prototype the Product Identity and Document Icon family](https://github.com/prisena/prisena/issues/207): how should Prisena relate compact Workbench Target Marks and macOS Finder Document Icons to the accepted three-plate fanned-glass App Icon while keeping all three asset classes semantically honest?

The recommended candidate is `A — Fanned Family`:

- The App Icon remains a large, unmodified context specimen. `src-tauri/AppIcon.icon/` is the sole App Icon source; neither Target Marks nor Document Icons miniaturize, recolor, crop, or embed it.
- Target Marks borrow only the App Icon's three-beat fanned cadence. Their geometry is a separate Prisena-authored category system.
- Finder Document Icons use a native sheet silhouette and their own optical-profile candidates. A small data-stack rhythm relates them to the family without turning the App Icon into a file badge; production still needs independently authored masters.
- Product Identity Color identifies a target only. Current/future status, Structure Role, Evidence, diagnostics, and support are separate tokens.

All geometry in this prototype is Prisena-authored. No upstream logo is copied, traced, cropped, recolored, or embedded. The fixture stores source evidence separately from the rendered candidate: `sourceSeed: string | null` records a primary observed reference, optional `sourcePalette` retains multiple observed values, and `candidateColor` drives this prototype only. Ten targets have observed first-party reference seeds; CSV, Vortex, Nimble, and LevelDB have `sourceSeed: null` plus explicitly Prisena-authored candidates. LanceDB's `#645FFF` is only a hue reference from alpha-bearing pixels. RocksDB records both observed candidates (`#FFBE00` and `#0F2647`) while this fixture renders amber. None is a normative palette decision. The complete Light/Dark topology, contrast correction, collision policy, and final tokens remain owned by issue #213.

## Typed target catalog

The fixture contains fourteen canonical targets and six category silhouettes:

- `file`: Apache Parquet (`PQ`), Apache ORC (`OR`), Apache Avro (`AV`), CSV (`CS`), Vortex (`VX`), and Nimble (`NM`). Vortex retains the exact class label “file / toolkit”.
- `table-lake`: Apache Paimon (`PM`), Apache Iceberg (`IB`), and Delta Lake (`DL`). Paimon retains the exact class label “table / lake”.
- `platform`: Apache Hudi (`HU`).
- `database`: LanceDB (`LA`).
- `engine`: Velox (`VL`).
- `kv-store`: LevelDB (`LD`) and RocksDB (`RK`). The key-value silhouette is intentionally not flattened into the database silhouette.

The two-letter mnemonic is HTML owned by the caller in this throwaway route; there is no SVG `<text>`. If lettering is accepted for production, each optical master must use separately authored outline geometry. Exact visible labels and accessible names remain caller-owned text and never depend on reading the outline artwork.

## Finder association boundary

Exactly four current Finder Document identities are admitted:

| Document identity | Extensions | Target |
| --- | --- | --- |
| Apache Parquet document (`document.apache-parquet`) | `.parquet`, `.pq` | Apache Parquet |
| Apache ORC document (`document.apache-orc`) | `.orc` | Apache ORC |
| Apache Avro OCF document (`document.apache-avro-ocf`) | `.avro` | Apache Avro |
| CSV document (`document.csv`) | `.csv` | CSV |

Apache Paimon is a current inspection target but a table directory, so it has zero Finder Document Icons and zero file association. The other nine future/directory/library targets also have zero Document Icons and zero associations. Therefore the fixture proves `4 Document identities / 5 extensions / 10 zero-Document targets`; Target availability never implies a macOS association. If the `UTTypeIcons` lane is used later, every admitted type must supply an explicit separately authored Document badge because an omitted badge can fall back to the App Icon, which this family forbids.

## Variants

- `A — Fanned Family` (recommended): a populated Workbench plus Finder context, one large App Icon context preview, category-aware three-beat Target Marks, native-sheet Document Icons, and 12/16/24/32 target profiles.
- `B — Native Sheet`: a Finder-first association manifest and optical atlas with candidate slots for independently authored 16/32/128/256/512 pt Document masters, each declaring its separate @2x pixel representation, plus every target at 12/16/24/32. Large slots are scaled down only for browser layout; this one parametric SVG is not evidence that production optical masters exist. Compact 16/32 candidates intentionally omit interior detail that appears at 128+, while the four-identity monochrome proof keeps a non-color mnemonic cue at 16 pt. This prioritizes macOS document behavior over family expressiveness.
- `C — Identity Tiles`: a deliberately stronger tile grammar in a collision lab that hides only external labels and retains two-letter mnemonics. It includes same-silhouette, mnemonic, status-color, selected, muted, and disabled pressure while demonstrating the risk of resembling app badges and over-weighting provisional color.

Run from the repository root:

```bash
bun run prototype:product-document-icons
```

Open:

```text
http://127.0.0.1:1425/product-document-icons-prototype.html?variant=A
http://127.0.0.1:1425/product-document-icons-prototype.html?variant=B
http://127.0.0.1:1425/product-document-icons-prototype.html?variant=C
```

Use the floating arrows or Left/Right Arrow keys outside controls. Every control exposes an exact accessible name and pressed state; label-hidden marks retain their canonical accessible names. All state is in memory and resets on reload. The route is outside the normal product entry, and the shared switcher is additionally guarded by `import.meta.env.DEV`.

## Decision to capture after review

The proposed answer is the boundary shared by the recommended variant: App Icon, Target Mark, and Finder Document Icon are three separately authored asset classes; only family rhythm and target identity connect them. After human review, record the accepted family and exact association set, then implement independently authored optical masters and the compiled registry under the later implementation tickets. Do not promote this prototype component or its provisional colors directly into production.
