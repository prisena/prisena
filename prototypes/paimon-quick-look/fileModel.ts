// PROTOTYPE / THROWAWAY. The four single-file formats, in the same tree the
// icicle already draws for the table formats:
//
//   Parquet  file → row group → column chunk → page (dictionary + data)
//   ORC      file → stripe → column → stream (index and data sections)
//   Avro     file → data block
//   CSV      no physical substructure at all — an absence with a reason
//
// The interesting differences between formats are readings, not shapes, so
// they are carried as declared readings rather than as special cases in the
// view: a Parquet page declares its own values, an ORC stream declares no
// record count, and a CSV file declares no containment. Browser Mock only:
// nothing here was read from a source.

import { createFormatters } from "../../src/format";
import {
  branch,
  leaf,
  metadataArtifact,
  shortBytes,
  type FileFormat,
  type LakeHead,
  type LakeNode,
  type LakeSize,
  type LakeTable,
} from "./lakeModel";
import { mulberry32, sumLoad } from "./quickLookModel";

const fmt = createFormatters("en");
const KiB = 1024;
const MiB = 1024 * 1024;
/** The writer's target uncompressed page size, which decides page count. */
const PAGE_BYTES = MiB;

// ---- Parquet ---------------------------------------------------------------------

interface ColumnTemplate {
  name: string;
  physical: string;
  logical: string;
  codec: string;
  dictionary: boolean;
  /** Uncompressed bytes per row. */
  weight: number;
  /** Compressed ÷ uncompressed, as the codec actually achieved. */
  ratio: number;
}

const PARQUET_COLUMNS: readonly ColumnTemplate[] = [
  { name: "order_id", physical: "INT64", logical: "Int(64, signed)", codec: "ZSTD", dictionary: false, weight: 8, ratio: 0.42 },
  { name: "placed_at", physical: "INT64", logical: "Timestamp(MICROS, UTC)", codec: "ZSTD", dictionary: false, weight: 8, ratio: 0.21 },
  { name: "customer_id", physical: "INT64", logical: "Int(64, signed)", codec: "ZSTD", dictionary: false, weight: 8, ratio: 0.55 },
  { name: "session_id", physical: "BYTE_ARRAY", logical: "String", codec: "ZSTD", dictionary: false, weight: 36, ratio: 0.68 },
  { name: "status", physical: "BYTE_ARRAY", logical: "String", codec: "SNAPPY", dictionary: true, weight: 9, ratio: 0.04 },
  { name: "country", physical: "BYTE_ARRAY", logical: "String", codec: "SNAPPY", dictionary: true, weight: 3, ratio: 0.05 },
  { name: "device", physical: "BYTE_ARRAY", logical: "String", codec: "SNAPPY", dictionary: true, weight: 11, ratio: 0.03 },
  { name: "channel", physical: "BYTE_ARRAY", logical: "String", codec: "SNAPPY", dictionary: true, weight: 7, ratio: 0.03 },
  { name: "amount", physical: "FIXED_LEN_BYTE_ARRAY", logical: "Decimal(12, 2)", codec: "ZSTD", dictionary: false, weight: 6, ratio: 0.61 },
  { name: "currency", physical: "BYTE_ARRAY", logical: "String", codec: "SNAPPY", dictionary: true, weight: 4, ratio: 0.02 },
  { name: "quantity", physical: "INT32", logical: "Int(32, signed)", codec: "ZSTD", dictionary: false, weight: 4, ratio: 0.18 },
  { name: "discount", physical: "DOUBLE", logical: "—", codec: "ZSTD", dictionary: false, weight: 8, ratio: 0.34 },
  { name: "latency_ms", physical: "INT32", logical: "Int(32, signed)", codec: "ZSTD", dictionary: false, weight: 4, ratio: 0.44 },
  { name: "retries", physical: "INT32", logical: "Int(8, signed)", codec: "ZSTD", dictionary: false, weight: 2, ratio: 0.06 },
  { name: "client_ip", physical: "BYTE_ARRAY", logical: "String", codec: "ZSTD", dictionary: false, weight: 15, ratio: 0.47 },
  { name: "user_agent", physical: "BYTE_ARRAY", logical: "String", codec: "ZSTD", dictionary: true, weight: 42, ratio: 0.09 },
  { name: "notes", physical: "BYTE_ARRAY", logical: "String", codec: "ZSTD", dictionary: false, weight: 58, ratio: 0.36 },
  // The one column that owns the file. Every wide Parquet table has one.
  { name: "payload", physical: "BYTE_ARRAY", logical: "JSON", codec: "ZSTD", dictionary: false, weight: 186, ratio: 0.29 },
];

function parquetColumns(count: number): ColumnTemplate[] {
  const columns = [...PARQUET_COLUMNS];
  // A wide table is the narrow columns repeated, not the fat one repeated.
  const narrow = PARQUET_COLUMNS.filter((column) => column.weight <= 12);
  for (let index = columns.length; index < count; index += 1) {
    const base = narrow[index % narrow.length];
    columns.push({ ...base, name: `${base.name}_${Math.floor(index / narrow.length) + 1}` });
  }
  return columns.slice(0, count);
}

function parquetFile(size: LakeSize): LakeTable {
  const rng = mulberry32(size === "fixture" ? 41 : size === "production" ? 42 : 43);
  const fixture = size === "fixture";
  const groupCount = fixture ? 2 : size === "production" ? 24 : 64;
  const columns = parquetColumns(fixture ? 4 : size === "production" ? 18 : 240);
  const rowsPerGroup = fixture ? 5_000 : size === "production" ? 400_000 : 150_000;
  let pageCount = 0;
  let dictionaryPages = 0;

  const groups: LakeNode[] = Array.from({ length: groupCount }, (_, g) => {
    // The last row group is the writer's remainder, so it is short.
    const rows = g === groupCount - 1 ? Math.round(rowsPerGroup * (0.3 + rng() * 0.4)) : rowsPerGroup;
    const chunks: LakeNode[] = columns.map((column, c) => {
      const uncompressed = Math.max(64, Math.round(rows * column.weight * (0.9 + rng() * 0.2)));
      const compressed = Math.max(48, Math.round(uncompressed * column.ratio));
      const dataPages = Math.max(1, Math.ceil(uncompressed / PAGE_BYTES));
      const pages: LakeNode[] = [];
      if (column.dictionary) {
        // A dictionary page is one copy of the distinct values, so it does not
        // scale with rows and carries no values of its own.
        const dictionaryBytes = Math.round(1_200 + rng() * 9_000);
        dictionaryPages += 1;
        pages.push(leaf({
          id: `pq:${g}:${c}:dict`,
          kind: "Page",
          label: `dictionary · ${shortBytes(dictionaryBytes)}`,
          short: "dict",
          name: `row group ${g} · ${column.name} · dictionary page`,
          facts: [
            ["Kind", "dictionary"],
            ["Encoding", "PLAIN"],
            ["Uncompressed", fmt.bytes(Math.round(dictionaryBytes / 0.45))],
            ["Note", "one copy of the distinct values; declares no row values"],
          ],
          marks: ["dictionary"],
          bytes: dictionaryBytes,
          records: 0,
          deleteRecords: 0,
          fileCount: 1,
        }));
      }
      for (let p = 0; p < dataPages; p += 1) {
        const share = dataPages === 1 ? 1 : (p === dataPages - 1 ? 0.7 : 1.02) / dataPages;
        const pageUncompressed = Math.round(uncompressed * share);
        const pageCompressed = Math.max(32, Math.round(compressed * share));
        pageCount += 1;
        pages.push(leaf({
          id: `pq:${g}:${c}:${p}`,
          kind: "Page",
          label: `v2 · ${shortBytes(pageCompressed)}`,
          short: `p${p}`,
          name: `row group ${g} · ${column.name} · data page ${p}`,
          facts: [
            ["Kind", "dataPageV2"],
            ["Encoding", column.dictionary ? "RLE_DICTIONARY" : "DELTA_BINARY_PACKED"],
            ["Uncompressed", fmt.bytes(pageUncompressed)],
            ["Compression", `${column.codec} · ${fmt.decimal(pageUncompressed / Math.max(1, pageCompressed), 2)}×`],
          ],
          bytes: pageCompressed,
          records: Math.max(1, Math.round(rows * share)),
          deleteRecords: 0,
          fileCount: 1,
        }));
      }
      return branch(
        {
          id: `pq:${g}:${c}`,
          kind: "Column chunk",
          label: `${column.name} · ${shortBytes(compressed)}`,
          short: column.name.slice(0, 6),
          name: `row group ${g} · ${column.name}`,
          facts: [
            ["Path", column.name],
            ["Physical type", column.physical],
            ["Logical type", column.logical],
            ["Codec", column.codec],
            ["Uncompressed", fmt.bytes(uncompressed)],
            ["Compression", `${fmt.decimal(uncompressed / Math.max(1, compressed), 2)}×`],
            ["Column index", "Loaded"],
            ["Bloom filter", column.dictionary ? "Loaded" : "NotPresent"],
          ],
          marks: column.dictionary ? ["dictionary"] : [],
        },
        pages,
      );
    });
    return branch(
      {
        id: `pq:${g}`,
        kind: "Row group",
        label: `row group ${g} · ${fmt.compact(rows)} rows`,
        short: `rg${g}`,
        name: `row group ${g}`,
        facts: [
          ["Rows", fmt.number(rows)],
          ["Columns", fmt.number(columns.length)],
          ["Sorting column", "placed_at ascending"],
        ],
      },
      chunks,
      // A row group's bytes ARE its chunks' bytes; its rows are not their
      // values — every chunk holds the same rows, so summing would multiply
      // the row count by the column count.
      { records: rows },
    );
  });

  const root = branch(
    { id: "table", kind: "File", label: "orders.parquet", name: "orders.parquet" },
    groups,
  );

  const footerBytes = 2_400 + columns.length * groupCount * 210;
  const columnIndexBytes = columns.length * groupCount * 96;
  const offsetIndexBytes = pageCount * 22;
  const bloomColumns = columns.filter((column) => column.dictionary);
  const footer = metadataArtifact("pq-footer", "Footer", "FileMetaData (thrift)", footerBytes, [
    ["Row groups", fmt.number(groupCount)],
    ["Leaf columns", fmt.number(columns.length)],
    ["Created by", "parquet-mr version 1.14.1"],
  ]);
  const heads: LakeHead[] = [
    { node: footer, members: [] },
    {
      node: metadataArtifact("pq-column-index", "Column index", `column index · ${columns.length} columns`, columnIndexBytes),
      members: columns.map((column, c) => metadataArtifact(
        `pq-ci:${c}`,
        "Column index page",
        `${column.name} index`,
        Math.round((columnIndexBytes / columns.length) * (0.7 + rng() * 0.6)),
        [["Column", column.name], ["Pages covered", fmt.number(groupCount)]],
      )),
    },
    {
      node: metadataArtifact("pq-offset-index", "Offset index", `offset index · ${fmt.compact(pageCount)} pages`, offsetIndexBytes),
      members: columns.map((column, c) => metadataArtifact(
        `pq-oi:${c}`,
        "Offset index page",
        `${column.name} offsets`,
        Math.round((offsetIndexBytes / columns.length) * (0.7 + rng() * 0.6)),
        [["Column", column.name]],
      )),
    },
    ...(bloomColumns.length
      ? [{
          node: metadataArtifact("pq-bloom", "Bloom filters", `bloom filters · ${bloomColumns.length} columns`, bloomColumns.length * groupCount * 48 * KiB),
          members: bloomColumns.map((column, c) => metadataArtifact(
            `pq-bf:${c}`,
            "Bloom filter",
            `${column.name} bloom`,
            groupCount * 48 * KiB,
            [["Column", column.name], ["Algorithm", "BLOCK · XXHASH"]],
          )),
        }]
      : []),
  ];
  const metadataNodes = heads.flatMap((head) => [head.node, ...head.members]);
  const uncompressedTotal = Math.round(root.bytes / 0.31);

  return {
    family: "file",
    format: "parquet",
    recordWord: "Rows",
    identityTitle: "File identity",
    containment: "Parquet's row group › column chunk › page",
    leafKind: "Page",
    name: "orders.parquet",
    sourcePath: fixture
      ? "/Users/you/Source/prisena/test-data/prisena-demo.parquet"
      : "/Users/you/Data/exports/orders.parquet",
    revisionKind: "Format",
    revisionValue: "2.6",
    revisionId: "2.6",
    revision: "parquet-mr 1.14.1 · format 2.6",
    committedAt: "2026-08-31T22:14:02.000Z",
    layers: ["File", "Row group", "Column chunk", "Page"],
    root,
    metadata: { load: sumLoad(metadataNodes), heads },
    facts: [
      ["Format version", "2.6"],
      ["Created by", "parquet-mr version 1.14.1 (build 9a3c…)"],
      ["Rows", fmt.number(root.records)],
      ["Row groups", fmt.number(groupCount)],
      ["Leaf columns", fmt.number(columns.length)],
      ["Footer", fmt.bytes(footerBytes)],
      ["Indexes", `column index · offset index${bloomColumns.length ? " · bloom" : ""}`],
    ],
    shape: [
      ["Compressed", fmt.bytes(root.bytes)],
      ["Uncompressed", fmt.bytes(uncompressedTotal)],
      ["Compression", `${fmt.decimal(uncompressedTotal / Math.max(1, root.bytes), 2)}×`],
      ["Pages", fmt.number(pageCount + dictionaryPages)],
      ["Dictionary pages", fmt.number(dictionaryPages)],
      ["Codecs", "ZSTD · SNAPPY"],
    ],
  };
}

// ---- ORC -------------------------------------------------------------------------

interface OrcColumnTemplate {
  name: string;
  type: string;
  encoding: string;
  /** Stream kinds this column writes, in the order ORC lays them out. */
  streams: Array<{ kind: string; section: "index" | "data"; weight: number }>;
}

function orcColumnTemplates(count: number): OrcColumnTemplate[] {
  const base: OrcColumnTemplate[] = [
    {
      name: "<root>",
      type: "STRUCT",
      encoding: "DIRECT",
      streams: [{ kind: "ROW_INDEX", section: "index", weight: 0.02 }],
    },
    {
      name: "order_id",
      type: "BIGINT",
      encoding: "DIRECT_V2",
      streams: [
        { kind: "ROW_INDEX", section: "index", weight: 0.06 },
        { kind: "DATA", section: "data", weight: 3.4 },
      ],
    },
    {
      name: "placed_at",
      type: "TIMESTAMP",
      encoding: "DIRECT_V2",
      streams: [
        { kind: "ROW_INDEX", section: "index", weight: 0.08 },
        { kind: "DATA", section: "data", weight: 2.1 },
        { kind: "SECONDARY", section: "data", weight: 1.3 },
      ],
    },
    {
      name: "status",
      type: "STRING",
      encoding: "DICTIONARY_V2",
      streams: [
        { kind: "ROW_INDEX", section: "index", weight: 0.05 },
        { kind: "PRESENT", section: "data", weight: 0.13 },
        { kind: "DATA", section: "data", weight: 0.4 },
        { kind: "LENGTH", section: "data", weight: 0.02 },
        { kind: "DICTIONARY_DATA", section: "data", weight: 0.01 },
        { kind: "BLOOM_FILTER_UTF8", section: "index", weight: 0.6 },
      ],
    },
    {
      name: "notes",
      type: "STRING",
      encoding: "DIRECT_V2",
      streams: [
        { kind: "ROW_INDEX", section: "index", weight: 0.07 },
        { kind: "PRESENT", section: "data", weight: 0.13 },
        { kind: "DATA", section: "data", weight: 21 },
        { kind: "LENGTH", section: "data", weight: 0.7 },
      ],
    },
    {
      name: "payload",
      type: "STRING",
      encoding: "DIRECT_V2",
      streams: [
        { kind: "ROW_INDEX", section: "index", weight: 0.09 },
        { kind: "DATA", section: "data", weight: 54 },
        { kind: "LENGTH", section: "data", weight: 0.8 },
      ],
    },
  ];
  const out = [...base];
  const repeatable = base.filter((column) => column.name !== "<root>" && column.name !== "payload");
  for (let index = out.length; index < count; index += 1) {
    const template = repeatable[index % repeatable.length];
    out.push({ ...template, name: `${template.name}_${Math.floor(index / repeatable.length) + 1}` });
  }
  return out.slice(0, count);
}

function orcFile(size: LakeSize): LakeTable {
  const rng = mulberry32(size === "fixture" ? 51 : size === "production" ? 52 : 53);
  const fixture = size === "fixture";
  const stripeCount = fixture ? 1 : size === "production" ? 16 : 150;
  const columns = orcColumnTemplates(fixture ? 3 : size === "production" ? 18 : 100);
  const rowsPerStripe = fixture ? 2 : size === "production" ? 250_000 : 120_000;
  let streamCount = 0;

  const stripes: LakeNode[] = Array.from({ length: stripeCount }, (_, s) => {
    const rows = s === stripeCount - 1 && !fixture
      ? Math.round(rowsPerStripe * (0.35 + rng() * 0.4))
      : rowsPerStripe;
    const columnNodes: LakeNode[] = columns.map((column, c) => {
      const streams: LakeNode[] = column.streams.map((stream, index) => {
        streamCount += 1;
        const bytes = Math.max(6, Math.round(rows * stream.weight * (0.9 + rng() * 0.2)));
        return leaf({
          id: `orc:${s}:${c}:${index}`,
          kind: "Stream",
          label: `${stream.kind} · ${shortBytes(bytes)}`,
          short: stream.kind.slice(0, 4),
          name: `stripe ${s} · ${column.name} · ${stream.kind}`,
          facts: [
            ["Kind", stream.kind],
            ["Section", stream.section],
            ["Column", `${c} · ${column.name}`],
            ["Note", "a stream declares bytes, never a record count"],
          ],
          marks: [stream.section],
          bytes,
          // An ORC stream carries no row count of its own; the stripe does.
          records: 0,
          deleteRecords: 0,
          fileCount: 1,
        });
      });
      return branch(
        {
          id: `orc:${s}:${c}`,
          kind: "Column",
          label: `${column.name} · ${column.type}`,
          short: column.name.slice(0, 6),
          name: `stripe ${s} · column ${c} · ${column.name}`,
          facts: [
            ["Column id", String(c)],
            ["Type", column.type],
            ["Encoding", column.encoding],
            ["Streams", String(column.streams.length)],
          ],
          marks: column.encoding.startsWith("DICTIONARY") ? ["dictionary"] : [],
        },
        streams,
      );
    });
    const indexBytes = columnNodes.reduce(
      (sum, node) => sum + node.children
        .filter((stream) => stream.marks.includes("index"))
        .reduce((inner, stream) => inner + stream.bytes, 0),
      0,
    );
    return branch(
      {
        id: `orc:${s}`,
        kind: "Stripe",
        label: `stripe ${s} · ${fmt.compact(rows)} rows`,
        short: `s${s}`,
        name: `stripe ${s}`,
        facts: [
          ["Rows", fmt.number(rows)],
          ["Columns", fmt.number(columns.length)],
          ["Index bytes", fmt.bytes(indexBytes)],
          ["Footer bytes", fmt.bytes(180 + columns.length * 24)],
        ],
      },
      columnNodes,
      // Declared by the stripe footer, and not summable from below: neither a
      // column nor a stream states a row count.
      { records: rows },
    );
  });

  const root = branch(
    { id: "table", kind: "File", label: "orders.orc", name: "orders.orc" },
    stripes,
  );

  const postscript = metadataArtifact("orc-postscript", "Postscript", "postscript", 27, [
    ["Compression", "ZSTD"],
    ["Compression block", fmt.bytes(256 * KiB)],
    ["Writer version", "ORC-14"],
  ]);
  const fileFooter = metadataArtifact("orc-footer", "File footer", "file footer", 420 + columns.length * 96 + stripeCount * 48, [
    ["Types", fmt.number(columns.length)],
    ["Stripes", fmt.number(stripeCount)],
  ]);
  const stripeFooters = stripes.map((stripe, s) => metadataArtifact(
    `orc-stripe-footer:${s}`,
    "Stripe footer",
    `stripe ${s} footer`,
    180 + columns.length * 24,
    [["Stripe", String(s)], ["Encodings", fmt.number(columns.length)]],
  ));
  const statistics = metadataArtifact("orc-metadata", "Metadata", "stripe statistics", stripeCount * columns.length * 52, [
    ["Records", fmt.number(stripeCount * columns.length)],
  ]);
  const heads: LakeHead[] = [
    { node: postscript, members: [] },
    { node: fileFooter, members: [] },
    { node: statistics, members: [] },
    {
      node: metadataArtifact("orc-stripe-footers", "Stripe footers", `stripe footers · ${stripeCount}`, stripeFooters.reduce((sum, item) => sum + item.bytes, 0)),
      members: stripeFooters,
    },
  ];
  const metadataNodes = heads.flatMap((head) => [head.node, ...head.members]);

  return {
    family: "file",
    format: "orc",
    recordWord: "Rows",
    identityTitle: "File identity",
    containment: "ORC's stripe › column › stream",
    leafKind: "Stream",
    name: "orders.orc",
    sourcePath: fixture
      ? "/Users/you/Source/prisena/test-data/paimon/orc_append/bucket-0/data-….orc"
      : "/Users/you/Data/exports/orders.orc",
    revisionKind: "Format",
    revisionValue: "0.12",
    revisionId: "0.12",
    revision: "ORC format 0.12 · writer ORC-14",
    committedAt: "2026-08-31T21:02:44.000Z",
    layers: ["File", "Stripe", "Column", "Stream"],
    root,
    metadata: { load: sumLoad(metadataNodes), heads },
    facts: [
      ["Format version", "0.12"],
      ["Writer", "ORC-14 (Java 1.9.4)"],
      ["Compression", `ZSTD · ${fmt.bytes(256 * KiB)} blocks`],
      ["Rows", fmt.number(root.records)],
      ["Stripes", fmt.number(stripeCount)],
      ["Types", fmt.number(columns.length)],
      ["User metadata", "0 entries"],
    ],
    shape: [
      ["Stored bytes", fmt.bytes(root.bytes)],
      ["Streams", fmt.number(streamCount)],
      ["Index streams", fmt.number(stripeCount * columns.length)],
      ["Bloom streams", fmt.number(stripeCount * columns.filter((column) => column.streams.some((stream) => stream.kind.startsWith("BLOOM"))).length)],
      ["Rows per stripe", fmt.number(rowsPerStripe)],
      ["Note", "streams declare bytes, not records"],
    ],
  };
}

// ---- Avro ------------------------------------------------------------------------

function avroFile(size: LakeSize): LakeTable {
  const rng = mulberry32(size === "fixture" ? 61 : size === "production" ? 62 : 63);
  const fixture = size === "fixture";
  const blockCount = fixture ? 3 : size === "production" ? 1_200 : 48_000;
  const objectsPerBlock = fixture ? 1 : 4_096;
  const headerBytes = fixture ? 240 : 1_180;

  let offset = headerBytes;
  const blocks: LakeNode[] = Array.from({ length: blockCount }, (_, index) => {
    const objects = index === blockCount - 1 && !fixture
      ? Math.max(1, Math.round(objectsPerBlock * (0.2 + rng() * 0.6)))
      : objectsPerBlock;
    const bytes = fixture
      ? Math.round(14 + rng() * 40)
      : Math.round(objects * (46 + rng() * 26));
    const framingOffset = offset;
    offset += bytes + 20;
    return leaf({
      id: `avro:${index}`,
      kind: "Data block",
      label: `block ${index} · ${shortBytes(bytes)}`,
      short: `b${index}`,
      name: `data block ${index}`,
      facts: [
        ["Objects", fmt.number(objects)],
        ["Stored bytes", fmt.bytes(bytes)],
        ["Framing offset", fmt.number(framingOffset)],
        ["Codec", fixture ? "zstandard" : "deflate"],
      ],
      bytes,
      records: objects,
      deleteRecords: 0,
      fileCount: 1,
    });
  });

  const root = branch(
    { id: "table", kind: "File", label: "events.avro", name: "events.avro" },
    blocks,
  );

  const writerSchema = metadataArtifact("avro-schema", "Writer schema", "avro.schema", fixture ? 128 : 842, [
    ["Root", "record Event"],
    ["Nodes", fixture ? "3" : "21"],
  ]);
  const heads: LakeHead[] = [
    {
      node: metadataArtifact("avro-header", "Header", "OCF header", headerBytes, [
        ["Magic", "Obj\\x01"],
        ["Metadata entries", fixture ? "2" : "3"],
        ["Sync marker", "16 bytes"],
      ]),
      members: [writerSchema],
    },
  ];

  return {
    family: "file",
    format: "avro",
    recordWord: "Objects",
    identityTitle: "File identity",
    containment: "Avro's object container file › data block",
    leafKind: "Data block",
    name: "events.avro",
    sourcePath: fixture
      ? "/Users/you/Source/prisena/test-data/paimon/avro_append/bucket-0/data-….avro"
      : "/Users/you/Data/exports/events.avro",
    revisionKind: "Format",
    revisionValue: "OCF 1.11",
    revisionId: "1.11",
    revision: "Avro object container file · 1.11.3",
    committedAt: "2026-08-31T20:41:19.000Z",
    layers: ["File", "Data block"],
    root,
    metadata: { load: sumLoad([...heads.flatMap((head) => [head.node, ...head.members])]), heads },
    facts: [
      ["Container", "Avro OCF"],
      ["Codec", fixture ? "zstandard" : "deflate"],
      ["Header bytes", fmt.bytes(headerBytes)],
      ["Metadata entries", fixture ? "2" : "3"],
      ["Schema nodes", fixture ? "3" : "21"],
      ["Sync marker", "16 bytes, repeated between blocks"],
    ],
    shape: [
      ["Stored bytes", fmt.bytes(root.bytes)],
      ["Data blocks", fmt.number(blockCount)],
      ["Objects", fmt.number(root.records)],
      ["Objects per block", fmt.number(objectsPerBlock)],
      ["Depth", "two layers — a block is the deepest addressable unit"],
    ],
  };
}

// ---- CSV -------------------------------------------------------------------------

/**
 * The one format with nothing to draw.
 *
 * CSV declares no physical substructure: no block, no page, no index, no
 * footer. That is not a failed read and not an empty collection — it is the
 * format being flat, and the honest quick look says so instead of inventing a
 * hierarchy out of rows or columns, neither of which has a byte extent.
 */
function csvFile(size: LakeSize): LakeTable {
  const fixture = size === "fixture";
  const bytes = fixture ? 47 : size === "production" ? 268 * MiB : 12 * 1024 * MiB;
  const rows = fixture ? 2 : size === "production" ? 1_940_112 : 86_400_000;
  const columns = fixture ? 3 : 14;
  const sampled = Math.min(bytes, 256 * KiB);

  const root = leaf({
    id: "table",
    kind: "File",
    label: fixture ? "browser_sample.csv" : "orders_export.csv",
    name: fixture ? "browser_sample.csv" : "orders_export.csv",
    facts: [["Rows", fmt.number(rows)], ["Columns", fmt.number(columns)]],
    bytes,
    records: rows,
    deleteRecords: 0,
    fileCount: 1,
  });

  return {
    family: "file",
    format: "csv",
    recordWord: "Rows",
    identityTitle: "Read contract",
    containment: "nothing — CSV declares no physical substructure",
    leafKind: "File",
    name: root.name,
    sourcePath: fixture
      ? "/Users/you/Source/prisena/test-data/csv-standard-v1.csv"
      : "/Users/you/Data/exports/orders_export.csv",
    revisionKind: "Contract",
    revisionValue: "csv-standard-v1",
    revisionId: "csv-standard-v1",
    revision: "csv-standard-v1 · UTF-8 · header required",
    committedAt: "2026-08-31T19:12:08.000Z",
    layers: ["File"],
    root,
    absence: {
      reason: "CSV declares no physical substructure",
      detail: `The format has no block, page, index or footer to measure, so there is nothing for a picture to divide. Rows and columns exist, but neither has a byte extent, and width here is always bytes — dividing the file by them would state a layout the source never wrote. What is retained is the file's ${fmt.bytes(bytes)} and the Read Contract that interprets it.`,
    },
    metadata: { load: { bytes: 0, records: 0, deleteRecords: 0, fileCount: 0 }, heads: [] },
    facts: [
      ["Contract", "csv-standard-v1"],
      ["Encoding", "UTF-8"],
      ["Delimiter", "comma"],
      ["Quote", "double quote"],
      ["Escape", "doubled quote"],
      ["Header", "required"],
      ["Record ending", fixture ? "LF" : "CRLF"],
      ["Byte order mark", "absent"],
    ],
    shape: [
      ["Stored bytes", fmt.bytes(bytes)],
      ["Rows", fmt.number(rows)],
      ["Columns", fmt.number(columns)],
      ["Sampled at open", `${fmt.bytes(sampled)} of ${fmt.bytes(bytes)}`],
      ["Declared schema", "all Utf8"],
      ["Physical structure", "not applicable — the format is flat"],
    ],
  };
}

const cache = new Map<string, LakeTable>();

export function fileTable(format: FileFormat, size: LakeSize): LakeTable {
  const key = `${format}:${size}`;
  const cached = cache.get(key);
  if (cached) return cached;
  const built = format === "parquet"
    ? parquetFile(size)
    : format === "orc"
      ? orcFile(size)
      : format === "avro"
        ? avroFile(size)
        : csvFile(size);
  cache.set(key, built);
  return built;
}
