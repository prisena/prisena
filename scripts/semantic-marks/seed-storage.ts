/**
 * Seed the Storage namespace into the source graph, as ADR-0093 settled it.
 *
 * Additive, unlike `bootstrap.ts`: it writes only under `marks/storage/` and
 * `bindings/storage.json` and never removes anything, because the graph is now
 * the source of truth rather than an empty directory waiting to be filled.
 *
 * Two things ADR-0093 decided show up here as structure rather than as prose.
 *
 * Compression Codec collapses to five visual families while keeping all
 * fourteen source identities: the identities live in the bindings, the families
 * live in `marks/`, and the mapping between them is the file the Format Adapter
 * reads. Nothing merges — `orc LZ4` and Parquet's deprecated `LZ4` remain
 * separate facts that happen to be drawn alike.
 *
 * And the drawing for each codec family is the core of a representative source
 * identity rather than new geometry. That is deliberate: the reduction was
 * measured on those exact cores, so authoring something else here would publish
 * a set nobody measured.
 */
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  CODEC_META, CodecCore, ENCODING_META, EncodingCore, TYPE_META, TypeCore,
} from "../../prototypes/storage-semantic-glyphs/StorageSemanticGlyphsPrototype";

const ROOT = "design/icon-system";
const PROFILES = { "compact-12": 12, "compact-16": 16, "presentation-24": 24, "presentation-32": 32 } as const;

const write = (rel: string, body: string) => {
  const path = join(ROOT, rel);
  mkdirSync(join(path, ".."), { recursive: true });
  writeFileSync(path, body.endsWith("\n") ? body : `${body}\n`);
};
const json = (rel: string, value: unknown) => write(rel, JSON.stringify(value, null, 2));

/** The cores are SVG children; a rendition is a standalone drawing. */
function rendition(inner: string, size: number): string {
  const stroke = size <= 12 ? 1.3 : size >= 32 ? 1.45 : 1.25;
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${size} ${size}"><g fill="none" stroke="currentColor" stroke-width="${stroke}" stroke-linecap="round" stroke-linejoin="round">${inner}</g></svg>`;
}

type Group = {
  ns: "data-type" | "value-encoding" | "compression-codec";
  colour: string;
  /** Visual family to the core that draws it. */
  families: Record<string, string>;
  Comp: never;
  /** Source identity to visual family. Identity is never merged, only drawn alike. */
  bindings: Record<string, string>;
};

const identity = (keys: string[]) => Object.fromEntries(keys.map((k) => [k, k]));

const GROUPS: Group[] = [
  {
    ns: "data-type",
    colour: "storage.data-type",
    families: identity(Object.keys(TYPE_META)),
    Comp: TypeCore as never,
    // Family-level, deliberately, and the only namespace that is. A Parquet
    // physical type is an exact token but the product concatenates its
    // parameter into the display string — `FIXED_LEN_BYTE_ARRAY(5)` — and a
    // logical type is parameterised by nature: `Timestamp(Microsecond, UTC)`.
    // Exact-token binding cannot key on either, and parsing the string back
    // apart is the regex classification ADR-0087 forbids. These bind once the
    // Adapter reports a typed fact rather than a rendered label.
    bindings: identity(Object.keys(TYPE_META)),
  },
  {
    ns: "value-encoding",
    colour: "storage.value-encoding",
    families: identity(Object.keys(ENCODING_META)),
    Comp: EncodingCore as never,
    // The Parquet Encoding enum as written in the file, not the family names.
    // A binding table is only useful to a Format Adapter if its keys are the
    // tokens a decoder actually reports.
    bindings: {
      PLAIN: "plain",
      PLAIN_DICTIONARY: "dictionary",
      RLE_DICTIONARY: "dictionary",
      RLE: "rle",
      BIT_PACKED: "bit-packed",
      DELTA_BINARY_PACKED: "delta",
      DELTA_LENGTH_BYTE_ARRAY: "delta",
      DELTA_BYTE_ARRAY: "delta",
      BYTE_STREAM_SPLIT: "byte-stream-split",
      DIRECT: "direct",
      other: "other",
    },
  },
  {
    ns: "compression-codec",
    colour: "storage.compression-codec",
    // Five families, each drawn by the core of the identity the reduction was
    // measured on.
    families: {
      uncompressed: "uncompressed",
      lz77: "snappy",
      "lz-entropy": "zstd",
      "block-sort": "bzip2",
      other: "other",
    },
    Comp: CodecCore as never,
    // Parquet's CompressionCodec and ORC's CompressionKind as the files spell
    // them. NONE and UNCOMPRESSED are two vocabularies' word for one fact and
    // both are bound; ADR-0093 collapses the drawing, never the identity.
    bindings: {
      UNCOMPRESSED: "uncompressed",
      NONE: "uncompressed",
      SNAPPY: "lz77",
      LZO: "lz77",
      LZ4: "lz77",
      LZ4_RAW: "lz77",
      GZIP: "lz-entropy",
      ZLIB: "lz-entropy",
      DEFLATE: "lz-entropy",
      ZSTD: "lz-entropy",
      BROTLI: "lz-entropy",
      XZ: "lz-entropy",
      BZIP2: "block-sort",
      other: "other",
    },
  },
];

const LABEL: Record<string, string> = {
  ...Object.fromEntries(Object.entries(TYPE_META).map(([k, v]) => [`data-type.${k}`, v.label])),
  ...Object.fromEntries(Object.entries(ENCODING_META).map(([k, v]) => [`value-encoding.${k}`, v.label])),
  "compression-codec.uncompressed": "Uncompressed",
  "compression-codec.lz77": "LZ77 without an entropy stage",
  "compression-codec.lz-entropy": "LZ with an entropy stage",
  "compression-codec.block-sort": "Block-sorting",
  "compression-codec.other": "Other",
};

let marks = 0;
let renditions = 0;
const allBindings: { namespace: string; sourceIdentity: string; mark: string }[] = [];

for (const g of GROUPS) {
  for (const [family, core] of Object.entries(g.families)) {
    const id = `storage.${g.ns}.${family}`;
    const dir = `marks/storage/${g.ns}/${family}`;
    const drawnFor = Object.entries(g.bindings).filter(([, f]) => f === family).map(([k]) => k);

    json(`${dir}/mark.json`, {
      id,
      namespace: "storage",
      meaning: LABEL[`${g.ns}.${family}`] ?? family,
      colorOwner: g.colour,
      drawnFor,
      renditions: Object.fromEntries(
        Object.keys(PROFILES).map((p) => [p, { kind: "authored", source: `renditions/${p}.svg` }]),
      ),
    });
    json(`${dir}/provenance.json`, {
      decisions: ["ADR-0090", "ADR-0093"],
      note:
        drawnFor.length > 1
          ? `Drawn by the core of \`${core}\`, the identity the reduction in ADR-0093 was measured on. ${drawnFor.length} source identities share this drawing and none is merged.`
          : "One source identity, one drawing.",
    });
    for (const [profile, size] of Object.entries(PROFILES)) {
      const inner = renderToStaticMarkup(createElement(g.Comp, { family: core, size } as never));
      write(`${dir}/renditions/${profile}.svg`, rendition(inner, size));
      renditions += 1;
    }
    marks += 1;
  }
  for (const [source, family] of Object.entries(g.bindings)) {
    allBindings.push({ namespace: g.ns, sourceIdentity: source, mark: `storage.${g.ns}.${family}` });
  }
}

json("bindings/storage.json", {
  note:
    "Source identity to mark, per storage namespace. Several identities may draw the same mark — ADR-0093 collapses fourteen codecs to five families — but the identity itself is never merged, and the exact label is always visible beside the mark.",
  bindings: allBindings.sort((a, b) => a.namespace.localeCompare(b.namespace) || a.sourceIdentity.localeCompare(b.sourceIdentity)),
});

console.log(`seeded ${marks} storage marks and ${renditions} renditions, ${allBindings.length} source identities bound`);
