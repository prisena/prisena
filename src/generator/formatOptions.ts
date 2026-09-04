import type { MessageKey } from "../i18n";
import type { GenerationFormat, GenerationFormatOptions, GenerationParquetOptions } from "../types";

export const GENERATION_FORMAT_LABELS: Record<GenerationFormat, MessageKey> = {
  parquet: "generator.formatParquet", orc: "generator.formatOrc", avro: "generator.formatAvro", csv: "generator.formatCsv",
  paimon: "generator.formatPaimon", iceberg: "generator.formatIceberg", delta: "generator.formatDelta", hudi: "generator.formatHudi",
};

export function createDefaultGenerationFormatOptions(): GenerationFormatOptions {
  const parquet = (): GenerationParquetOptions => ({
    rowGroupRows: 65536, pageKiB: 1024, pageRows: 20000, compression: "snappy", dictionary: true,
    statistics: "page", offsetIndex: true, bloomColumns: "none", bloomFpp: 0.01,
  });
  return {
    parquet: parquet(),
    orc: { compression: "zlib", stripeMiB: 64, bufferKiB: 256, rowIndexStride: 10000, bloomColumns: "none", bloomFpp: 0.05 },
    avro: { blockKiB: 16, codec: "null" },
    csv: { lineEnding: "crlf", quoteStyle: "necessary" },
    paimon: { targetFileMiB: 32, parquetBufferMiB: 16, bucketCount: -1, compression: "zstd", metadataStats: "full" },
    iceberg: { dataFileRows: 65536, parquet: parquet() },
    delta: { dataFileRows: 65536, parquet: parquet() },
    hudi: { indexType: "simple", compression: "none", rowGroupMiB: 8, pageKiB: 1024, maxFileMiB: 64 },
  };
}

interface FieldBase { key: string; label: MessageKey }
export type GenerationOptionField = FieldBase & (
  | { kind: "number"; min: number; max: number; integer: boolean; special?: number }
  | { kind: "choice"; choices: readonly { value: string; label: MessageKey }[] }
  | { kind: "toggle" }
);
const numberField = (key: string, label: MessageKey, min: number, max: number, special?: number): GenerationOptionField => ({ key, label, kind: "number", min, max, integer: true, special });
const choiceField = (key: string, label: MessageKey, values: readonly (readonly [string, MessageKey])[]): GenerationOptionField => ({ key, label, kind: "choice", choices: values.map(([value, choiceLabel]) => ({ value, label: choiceLabel })) });
const compressionChoices = [
  ["none", "generator.options.uncompressed"], ["snappy", "generator.options.snappy"], ["zstd", "generator.options.zstd"], ["gzip", "generator.options.gzip"],
] as const;
const bloomField = choiceField("bloomColumns", "generator.options.bloomColumns", [
  ["none", "generator.options.off"], ["keys", "generator.options.keyColumns"], ["all", "generator.options.allColumns"],
]);
const bloomFpp: GenerationOptionField = { key: "bloomFpp", label: "generator.options.bloomFpp", kind: "number", min: 0.0001, max: 0.1, integer: false };
const parquetFields: readonly GenerationOptionField[] = [
  numberField("rowGroupRows", "generator.options.rowGroupRows", 1, 1048576),
  numberField("pageKiB", "generator.options.pageKiB", 1, 1024),
  numberField("pageRows", "generator.options.pageRows", 1, 65536),
  choiceField("compression", "generator.options.compression", compressionChoices),
  { key: "dictionary", label: "generator.options.dictionary", kind: "toggle" },
  choiceField("statistics", "generator.options.statistics", [["none", "generator.options.off"], ["chunk", "generator.options.chunkStatistics"], ["page", "generator.options.pageStatistics"]]),
  { key: "offsetIndex", label: "generator.options.offsetIndex", kind: "toggle" },
  bloomField, bloomFpp,
];
const tableFields = (): GenerationOptionField[] => [
  numberField("dataFileRows", "generator.options.dataFileRows", 1, 1048576),
  ...parquetFields.map((field) => ({ ...field, key: `parquet.${field.key}` })),
];

/** Only these statically declared native options can be edited or projected. */
export const GENERATION_OPTION_FIELDS: Record<GenerationFormat, readonly GenerationOptionField[]> = {
  parquet: parquetFields,
  orc: [
    choiceField("compression", "generator.options.compression", [["none", "generator.options.uncompressed"], ["zlib", "generator.options.zlib"], ["snappy", "generator.options.snappy"], ["zstd", "generator.options.zstd"]]),
    numberField("stripeMiB", "generator.options.stripeMiB", 1, 128),
    numberField("bufferKiB", "generator.options.bufferKiB", 4, 1024),
    numberField("rowIndexStride", "generator.options.rowIndexStride", 1000, 1000000, 0), bloomField, bloomFpp,
  ],
  avro: [
    numberField("blockKiB", "generator.options.blockKiB", 1, 1024),
    choiceField("codec", "generator.options.codec", [["null", "generator.options.uncompressed"], ["deflate", "generator.options.deflate"], ["snappy", "generator.options.snappy"], ["zstandard", "generator.options.zstd"]]),
  ],
  csv: [
    choiceField("lineEnding", "generator.options.lineEnding", [["lf", "generator.options.lf"], ["crlf", "generator.options.crlf"]]),
    choiceField("quoteStyle", "generator.options.quoteStyle", [["necessary", "generator.options.quoteNecessary"], ["always", "generator.options.quoteAlways"]]),
  ],
  paimon: [
    numberField("targetFileMiB", "generator.options.targetFileMiB", 1, 256),
    numberField("parquetBufferMiB", "generator.options.parquetBufferMiB", 1, 128),
    numberField("bucketCount", "generator.options.bucketCount", 1, 64, -1),
    choiceField("compression", "generator.options.compression", [...compressionChoices, ["lz4", "generator.options.lz4"]]),
    choiceField("metadataStats", "generator.options.metadataStats", [["none", "generator.options.off"], ["counts", "generator.options.counts"], ["full", "generator.options.fullStatistics"]]),
  ],
  iceberg: tableFields(),
  delta: tableFields(),
  hudi: [
    choiceField("indexType", "generator.options.hudiIndexType", [["simple", "generator.options.simpleIndex"], ["bloom", "generator.options.bloomIndex"]]),
    choiceField("compression", "generator.options.compression", compressionChoices),
    numberField("rowGroupMiB", "generator.options.rowGroupMiB", 1, 64),
    numberField("pageKiB", "generator.options.pageKiB", 4, 1024),
    numberField("maxFileMiB", "generator.options.maxFileMiB", 1, 128),
  ],
};

export const GENERATION_OPTION_NOTES: Record<GenerationFormat, MessageKey> = {
  parquet: "generator.options.parquetNote", orc: "generator.options.orcNote", avro: "generator.options.avroNote", csv: "generator.options.csvNote",
  paimon: "generator.options.paimonNote", iceberg: "generator.options.icebergNote", delta: "generator.options.deltaNote", hudi: "generator.options.hudiNote",
};

export function generationOptionId(format: GenerationFormat, key: string): string { return `${format}.${key}`; }

export function readGenerationOption(options: GenerationFormatOptions, format: GenerationFormat, key: string): unknown {
  let value: unknown = options[format];
  for (const part of key.split(".")) {
    if (!value || typeof value !== "object" || Array.isArray(value)) return undefined;
    value = (value as Record<string, unknown>)[part];
  }
  return value;
}

/** Keys always come from the fixed field list, never from a native property map. */
export function setGenerationOption(options: GenerationFormatOptions, format: GenerationFormat, key: string, value: string | number | boolean): GenerationFormatOptions {
  if (!GENERATION_OPTION_FIELDS[format].some((field) => field.key === key)) throw new Error("Unknown generation option");
  const next = structuredClone(options);
  let group: unknown = next[format];
  const parts = key.split(".");
  for (const part of parts.slice(0, -1)) {
    if (!group || typeof group !== "object") throw new Error("Invalid generation option group");
    group = (group as Record<string, unknown>)[part];
  }
  if (!group || typeof group !== "object") throw new Error("Invalid generation option group");
  (group as Record<string, unknown>)[parts[parts.length - 1]] = value;
  return next;
}

export interface GenerationOptionProblem {
  format: GenerationFormat;
  key: string;
  message: MessageKey;
  min?: number;
  max?: number;
  special?: number;
}

export function generationOptionProblems(options: GenerationFormatOptions, selected: readonly GenerationFormat[]): GenerationOptionProblem[] {
  const problems: GenerationOptionProblem[] = [];
  for (const format of selected) {
    for (const field of GENERATION_OPTION_FIELDS[format]) {
      const value = readGenerationOption(options, format, field.key);
      if (field.kind === "number") {
        if (typeof value !== "number" || !Number.isFinite(value) || (field.integer && !Number.isSafeInteger(value))
          || value !== field.special && (value < field.min || value > field.max)) {
          problems.push({ format, key: field.key, message: field.special !== undefined ? "generator.options.specialRange" : field.integer ? "generator.options.integerRange" : "generator.options.decimalRange", min: field.min, max: field.max, special: field.special });
        }
      } else if (field.kind === "toggle" ? typeof value !== "boolean" : !field.choices.some((choice) => choice.value === value)) {
        problems.push({ format, key: field.key, message: "generator.options.invalidChoice" });
      }
    }
    if (format === "parquet" || format === "iceberg" || format === "delta") {
      const parquet = format === "parquet" ? options.parquet : options[format].parquet;
      if (parquet.statistics === "page" && !parquet.offsetIndex) problems.push({ format, key: format === "parquet" ? "offsetIndex" : "parquet.offsetIndex", message: "generator.options.pageRequiresOffsets" });
    }
    if (format === "orc" && options.orc.rowIndexStride === 0 && options.orc.bloomColumns !== "none") problems.push({ format, key: "rowIndexStride", message: "generator.options.bloomRequiresRowIndex" });
    if (format === "paimon" && Math.max(1, options.paimon.bucketCount) * options.paimon.parquetBufferMiB > 256) problems.push({ format, key: "parquetBufferMiB", message: "generator.options.bucketBufferLimit" });
    if (format === "hudi") {
      if (options.hudi.pageKiB > options.hudi.rowGroupMiB * 1024) problems.push({ format, key: "pageKiB", message: "generator.options.pageExceedsGroup" });
      if (options.hudi.rowGroupMiB > options.hudi.maxFileMiB) problems.push({ format, key: "rowGroupMiB", message: "generator.options.groupExceedsFile" });
    }
  }
  return problems;
}

export function resolveGenerationFormatOptions(options: GenerationFormatOptions, numericInputs: Readonly<Record<string, string>>, selected: readonly GenerationFormat[]) {
  let resolved = createDefaultGenerationFormatOptions();
  for (const format of selected) {
    for (const field of GENERATION_OPTION_FIELDS[format]) {
      let value = readGenerationOption(options, format, field.key);
      const input = numericInputs[generationOptionId(format, field.key)];
      if (field.kind === "number" && input !== undefined) {
        value = /^[+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?$/i.test(input.trim()) ? Number(input.trim()) : Number.NaN;
      }
      if (typeof value === "string" || typeof value === "number" || typeof value === "boolean") resolved = setGenerationOption(resolved, format, field.key, value);
    }
  }
  return { options: resolved, problems: generationOptionProblems(resolved, selected) };
}

export function sameGenerationFormatOptions(left: GenerationFormatOptions, right: GenerationFormatOptions): boolean {
  return (Object.keys(GENERATION_OPTION_FIELDS) as GenerationFormat[]).every((format) => GENERATION_OPTION_FIELDS[format].every((field) => Object.is(readGenerationOption(left, format, field.key), readGenerationOption(right, format, field.key))));
}
