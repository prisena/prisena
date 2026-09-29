// PROTOTYPE / THROWAWAY. What each recorded table would need to declare for
// the two table designs that cannot be derived from today's Document model:
//
// - `lead`: the columns a table shows before the reader chooses more (the
//   Essentials variant). Production would need a per-column rank in
//   `DocumentTableColumn`, the table twin of a key-value row's `rank`.
// - `compound`: which columns share one two-line cell (the Compound variant).
//   Production would need a column grouping the plugin declares.
//
// Keyed by the table's title as the Parquet Worker writes it; any other table
// falls back to its first columns and one column per cell.
import type { DocumentBlock } from "../../src/types";

export type TableBlock = Extract<DocumentBlock, { type: "table" }>;

/** One part of a compound cell's second line: a column's value, with words around it. */
export interface CompoundPart {
  readonly column: string;
  readonly prefix?: string;
  readonly suffix?: string;
}

export interface CompoundColumn {
  readonly title: string;
  readonly primary: string;
  /** Words before the primary value, for a cell that holds two readings of one kind. */
  readonly primaryPrefix?: string;
  readonly secondary?: readonly CompoundPart[];
  readonly align?: "end";
}

interface TableDesign {
  readonly lead: readonly string[];
  readonly compound: readonly CompoundColumn[];
}

const STORED = (compressed: string, uncompressed: string, ...extra: CompoundPart[]): CompoundColumn => ({
  title: "Stored",
  primary: compressed,
  secondary: [{ column: uncompressed, prefix: "of" }, ...extra],
  align: "end",
});

const DESIGNS: Readonly<Record<string, TableDesign>> = {
  "Row Groups": {
    lead: ["Row Group", "Rows", "Compressed", "Ratio", "Sorting"],
    compound: [
      { title: "Row Group", primary: "Row Group", secondary: [{ column: "Rows", suffix: "rows" }] },
      STORED("Compressed", "Uncompressed", { column: "Ratio" }),
      { title: "File offset", primary: "File offset", align: "end" },
      { title: "Indexes", primary: "Page indexes", primaryPrefix: "page", secondary: [{ column: "Bloom filters", prefix: "bloom" }] },
      { title: "Sorting", primary: "Sorting" },
    ],
  },
  "Column Chunks": {
    lead: ["Column path", "Physical → Logical", "Compressed", "Ratio", "Codec"],
    compound: [
      // The long logical type goes last on its line, so the ordinal and the count stay whole when it truncates.
      { title: "Column", primary: "Column path", secondary: [{ column: "Column", prefix: "#" }, { column: "Values", suffix: "values" }, { column: "Physical → Logical" }] },
      // The codec is how the bytes were stored, and it repeats down the table: it rides the storage line.
      STORED("Compressed", "Uncompressed", { column: "Ratio" }, { column: "Codec" }),
      { title: "Range", primary: "Minimum", primaryPrefix: "min", secondary: [{ column: "Maximum", prefix: "max" }] },
      { title: "Index", primary: "Column index", secondary: [{ column: "Data offset", prefix: "data at" }] },
    ],
  },
  "Physical Pages": {
    lead: ["Physical Page", "Page kind", "Encoding", "Logical rows", "Compressed size"],
    compound: [
      { title: "Page", primary: "Physical Page", secondary: [{ column: "Page kind" }] },
      { title: "Encoding", primary: "Encoding", secondary: [{ column: "Data Page ordinal", prefix: "data page" }] },
      { title: "Rows", primary: "Logical rows", secondary: [{ column: "Values", suffix: "values" }] },
      STORED("Compressed size", "Uncompressed size", { column: "Header bytes", prefix: "header" }),
      { title: "File offset", primary: "File offset", align: "end" },
      { title: "Preview", primary: "Preview" },
    ],
  },
  "Storage across Row Groups": {
    lead: ["Row Group", "Compressed", "Ratio", "Values", "Nulls", "Codec"],
    compound: [
      { title: "Row Group", primary: "Row Group", secondary: [{ column: "Column Chunk" }] },
      STORED("Compressed", "Uncompressed", { column: "Ratio" }),
      { title: "Values", primary: "Values", secondary: [{ column: "Nulls", prefix: "nulls" }], align: "end" },
      { title: "Encoding", primary: "Codec", secondary: [{ column: "Encodings" }] },
      { title: "Range", primary: "Minimum", primaryPrefix: "min", secondary: [{ column: "Maximum", prefix: "max" }] },
      { title: "Indexes", primary: "Column index", primaryPrefix: "column", secondary: [{ column: "Offset index", prefix: "offset" }, { column: "Bloom filter", prefix: "bloom" }] },
    ],
  },
  "Codec-decoded Page payload layout": {
    lead: ["Payload section", "Encoding", "Decompressed offset", "Byte length"],
    compound: [
      { title: "Section", primary: "Payload section", secondary: [{ column: "Encoding" }] },
      { title: "Bytes", primary: "Byte length", secondary: [{ column: "Decompressed offset", prefix: "at" }], align: "end" },
      { title: "Encoded source prefix", primary: "Encoded source prefix" },
    ],
  },
};

export function designOf(block: TableBlock): TableDesign {
  const known = DESIGNS[block.title ?? ""];
  if (known !== undefined) return known;
  return {
    lead: block.columns.slice(0, 5).map((column) => column.label),
    compound: block.columns.map((column) => ({ title: column.label, primary: column.label })),
  };
}

export function columnAt(block: TableBlock, label: string): number {
  return block.columns.findIndex((column) => column.label === label);
}

export function alignsEnd(kind: string): boolean {
  return kind === "number" || kind === "bytes" || kind === "duration" || kind === "compressionRatio";
}
