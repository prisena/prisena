# Storage Semantic Glyphs — throwaway prototype

> **PROTOTYPE / STATIC FIXTURE / THROWAWAY.** No native command, Adapter,
> source, provider, filesystem, query, persistence, or mutation API is called.
> Every fact is an explicit typed fixture; visible labels are never parsed with
> a regex to choose a glyph.

Question tested for [Prototype Data Type, Value Encoding, and Compression Codec semantic glyphs](https://github.com/prisena/prisena/issues/210): which namespace silhouette, optical
profiles, family colors, context treatment, exact-label pairing, and boundary
behavior should represent Data Type, Value Encoding, and Compression Codec
without merging their semantics?

The recommended candidate grammar is:

- **Data Type:** value-core silhouette + color-owned seven-family glyph +
  colorless context frame (`physical`, `source-schema`, `runtime`, or
  `read-contract`).
- **Value Encoding:** flow/transform frame with eight candidate families.
- **Compression Codec:** compression-clamp outer silhouette plus a distinct
  algorithm core. Related algorithms may test related hues/geometry while
  exact source identities remain separate.
- Exact source text and its authority remain visible beside the mark. SVGs
  contain no text.
- A typed `semanticKey` owns exact source identity; a stable `markId` owns the
  reusable visual family. The key is never generated from visible text, and a
  source vocabulary never changes one mark/profile's geometry.
- `compact-12`, `compact-16`, `presentation-24`, and `presentation-32` are
  explicit profile-specific prototype specimens with different geometry/detail,
  not CSS-scaled copies. Production still requires independently authored and
  tracked SVG masters for every admitted ID/profile.
- The atlas exposes all **29 visual families × four profiles**: seven Data Type,
  eight Value Encoding, and fourteen Codec families. Light/Dark and the
  Boundary Lab's monochrome, forced-color, selected, muted, and disabled
  controls exercise the same stable marks.
- Absence and Open-time rejection have no semantic fact and emit zero semantic
  marks. A retained Page
  encoding `UNKNOWN` uses `value-encoding.other` and can only show the retained
  bare label because the raw integer is already lost.

The prototype refines the initial 13 codec candidates to **14**: deprecated
Parquet `LZ4` uses `codec.lz4-legacy`, ORC `LZ4` uses `codec.lz4`, and Parquet
`LZ4_RAW` uses `codec.lz4-raw`. Calling ORC LZ4 “legacy” would be false. This
candidate split remains provisional until ticket 213 locks the global colors.

## Variants

- `A — Workbench`: schema/table/tag density across Parquet, ORC, Avro,
  Paimon, Arrow runtime, and CSV read-contract evidence, plus a 40-field
  `telemetry_wide.parquet` fixture at a true 32px row height so the repeated
  seven-family palette can be judged as signal or as noise. Authority holds its
  own column; in-row Data Type context is read off the mark's colorless frame
  and decoded by the legend under the table.
- `B — Typed Atlas`: filterable Data Type `170/170`, Value Encoding `19/19`,
  and Codec `27/27` coverage, a reachable `29 × 4` optical matrix, and a
  provisional relationship graph containing all 20 exact Codec identities.
- `C — Boundary Lab`: label-hidden collision testing, perceptual/state stress,
  high-risk pairs, and accurate retained/absent/rejected boundaries.

Run:

```bash
bun run prototype:storage-semantic-glyphs
```

Open:

```text
http://127.0.0.1:1424/storage-semantic-glyphs-prototype.html?variant=A
http://127.0.0.1:1424/storage-semantic-glyphs-prototype.html?variant=B
http://127.0.0.1:1424/storage-semantic-glyphs-prototype.html?variant=C
```

Use the corner switcher or the `Alt+←` / `Alt+→` chord. The
switcher is guarded by `import.meta.env.DEV`; reload clears all state.

## Decision to capture after review

If the namespaces remain distinguishable under collision and optical stress,
the typed Adapter seam and candidate glyph grammar can move to the later
registry/color decision. Codec ancestry remains a prototype relationship only;
[Lock the complete semantic color topology](https://github.com/prisena/prisena/issues/213) owns the global color lock.
