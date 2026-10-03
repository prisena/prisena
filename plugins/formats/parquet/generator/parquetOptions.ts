import {
  choiceField,
  numberField,
  type GenerationOptionField,
  type GenerationOptionIssue,
} from "../../../../src/formats/generator/types";

export type GenerationParquetCompression = "none" | "snappy" | "zstd" | "gzip";
export type GenerationBloomColumns = "none" | "keys" | "all";

/** The Parquet writer's options in a generation request's `formatOptions.parquet`. */
export type GenerationParquetOptions = {
  rowGroupRows: number;
  pageKiB: number;
  pageRows: number;
  compression: GenerationParquetCompression;
  dictionary: boolean;
  statistics: "none" | "chunk" | "page";
  offsetIndex: boolean;
  bloomColumns: GenerationBloomColumns;
  bloomFpp: number;
};

const compressionChoices = [
  ["none", "generator.options.uncompressed"],
  ["snappy", "generator.options.snappy"],
  ["zstd", "generator.options.zstd"],
  ["gzip", "generator.options.gzip"],
] as const;

export const PARQUET_GENERATOR_FIELDS = /* @__PURE__ */ Object.freeze([
  /* @__PURE__ */ numberField("rowGroupRows", "generator.options.rowGroupRows", 1, 1_048_576),
  /* @__PURE__ */ numberField("pageKiB", "generator.options.pageKiB", 1, 1_024),
  /* @__PURE__ */ numberField("pageRows", "generator.options.pageRows", 1, 65_536),
  /* @__PURE__ */ choiceField("compression", "generator.options.compression", compressionChoices),
  { key: "dictionary", label: "generator.options.dictionary", kind: "toggle" },
  /* @__PURE__ */ choiceField("statistics", "generator.options.statistics", [
    ["none", "generator.options.off"],
    ["chunk", "generator.options.chunkStatistics"],
    ["page", "generator.options.pageStatistics"],
  ]),
  { key: "offsetIndex", label: "generator.options.offsetIndex", kind: "toggle" },
  /* @__PURE__ */ choiceField("bloomColumns", "generator.options.bloomColumns", [
    ["none", "generator.options.off"],
    ["keys", "generator.options.keyColumns"],
    ["all", "generator.options.allColumns"],
  ]),
  {
    key: "bloomFpp",
    label: "generator.options.bloomFpp",
    kind: "number",
    min: 0.0001,
    max: 0.1,
    integer: false,
  },
] satisfies readonly GenerationOptionField[]);

export function createDefaultParquetGeneratorOptions(): GenerationParquetOptions {
  return {
    rowGroupRows: 65_536,
    pageKiB: 1_024,
    pageRows: 20_000,
    compression: "snappy",
    dictionary: true,
    statistics: "page",
    offsetIndex: true,
    bloomColumns: "none",
    bloomFpp: 0.01,
  };
}

export function validateParquetGeneratorOptions(
  options: GenerationParquetOptions,
): readonly GenerationOptionIssue[] {
  return options.statistics === "page" && !options.offsetIndex
    ? [{
        key: "offsetIndex",
        message: "generator.options.pageRequiresOffsets",
      }]
    : [];
}
