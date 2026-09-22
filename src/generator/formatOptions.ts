import type { MessageKey } from "../i18n";
import type {
  GenerationAvroOptions,
  GenerationCsvOptions,
  GenerationFormat,
  GenerationFormatOptions,
  GenerationParquetOptions,
  GenerationTableParquetOptions,
} from "../types";
import { bundledFormatGeneratorContribution } from "../formats/generator/registry";
import {
  choiceField,
  numberField,
  type GenerationOptionField,
} from "../formats/generator/types";

export type { GenerationOptionField } from "../formats/generator/types";

const parquetGenerator = bundledFormatGeneratorContribution("parquet");
const avroGenerator = bundledFormatGeneratorContribution("avro");
const csvGenerator = bundledFormatGeneratorContribution("csv");
const icebergGenerator = bundledFormatGeneratorContribution("iceberg");
const deltaGenerator = bundledFormatGeneratorContribution("delta");
const paimonGenerator = bundledFormatGeneratorContribution("paimon");

export const GENERATION_FORMAT_LABELS: Record<GenerationFormat, MessageKey> = {
  parquet: parquetGenerator?.label ?? "generator.formatParquet",
  avro: avroGenerator?.label ?? "generator.formatAvro",
  csv: csvGenerator?.label ?? "generator.formatCsv",
  paimon: paimonGenerator?.label ?? "generator.formatPaimon",
  iceberg: icebergGenerator?.label ?? "generator.formatIceberg",
  delta: deltaGenerator?.label ?? "generator.formatDelta",
};

export function createDefaultGenerationFormatOptions(): GenerationFormatOptions {
  const parquet = (): GenerationParquetOptions => ({
    rowGroupRows: 65536, pageKiB: 1024, pageRows: 20000, compression: "snappy", dictionary: true,
    statistics: "page", offsetIndex: true, bloomColumns: "none", bloomFpp: 0.01,
  });
  const selectedParquet = (): GenerationParquetOptions => (
    parquetGenerator?.createDefaultOptions() ?? parquet()
  );
  const avro = (): GenerationAvroOptions => ({ blockKiB: 16, codec: "null" });
  const selectedAvro = (): GenerationAvroOptions => (
    avroGenerator?.createDefaultOptions() ?? avro()
  );
  const csv = (): GenerationCsvOptions => ({
    lineEnding: "crlf",
    quoteStyle: "necessary",
  });
  const selectedCsv = (): GenerationCsvOptions => (
    csvGenerator?.createDefaultOptions() ?? csv()
  );
  const table = (): GenerationTableParquetOptions => ({
    dataFileRows: 65_536,
    parquet: selectedParquet(),
  });
  const selectedIceberg = (): GenerationTableParquetOptions => (
    icebergGenerator?.createDefaultOptions() ?? table()
  );
  const selectedDelta = (): GenerationTableParquetOptions => (
    deltaGenerator?.createDefaultOptions() ?? table()
  );
  return {
    parquet: selectedParquet(),
    avro: selectedAvro(),
    csv: selectedCsv(),
    paimon: paimonGenerator?.createDefaultOptions()
      ?? { targetFileMiB: 32, parquetBufferMiB: 16, bucketCount: -1, compression: "zstd", metadataStats: "full" },
    iceberg: selectedIceberg(),
    delta: selectedDelta(),
  };
}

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
const avroFields: readonly GenerationOptionField[] = [
  numberField("blockKiB", "generator.options.blockKiB", 1, 1024),
  choiceField("codec", "generator.options.codec", [
    ["null", "generator.options.uncompressed"],
    ["deflate", "generator.options.deflate"],
    ["snappy", "generator.options.snappy"],
    ["zstandard", "generator.options.zstd"],
  ]),
];
const csvFields: readonly GenerationOptionField[] = [
  choiceField("lineEnding", "generator.options.lineEnding", [
    ["lf", "generator.options.lf"],
    ["crlf", "generator.options.crlf"],
  ]),
  choiceField("quoteStyle", "generator.options.quoteStyle", [
    ["necessary", "generator.options.quoteNecessary"],
    ["always", "generator.options.quoteAlways"],
  ]),
];

/** Only these statically declared native options can be edited or projected. */
export const GENERATION_OPTION_FIELDS: Record<GenerationFormat, readonly GenerationOptionField[]> = {
  parquet: parquetGenerator?.fields ?? parquetFields,
  avro: avroGenerator?.fields ?? avroFields,
  csv: csvGenerator?.fields ?? csvFields,
  paimon: paimonGenerator?.fields ?? [
    numberField("targetFileMiB", "generator.options.targetFileMiB", 1, 256),
    numberField("parquetBufferMiB", "generator.options.parquetBufferMiB", 1, 128),
    numberField("bucketCount", "generator.options.bucketCount", 1, 64, -1),
    choiceField("compression", "generator.options.compression", [...compressionChoices, ["lz4", "generator.options.lz4"]]),
    choiceField("metadataStats", "generator.options.metadataStats", [["none", "generator.options.off"], ["counts", "generator.options.counts"], ["full", "generator.options.fullStatistics"]]),
  ],
  iceberg: icebergGenerator?.fields ?? tableFields(),
  delta: deltaGenerator?.fields ?? tableFields(),
};

export const GENERATION_OPTION_NOTES: Record<GenerationFormat, MessageKey> = {
  parquet: parquetGenerator?.note ?? "generator.options.parquetNote",
  avro: avroGenerator?.note ?? "generator.options.avroNote",
  csv: csvGenerator?.note ?? "generator.options.csvNote",
  paimon: paimonGenerator?.note ?? "generator.options.paimonNote",
  iceberg: icebergGenerator?.note ?? "generator.options.icebergNote",
  delta: deltaGenerator?.note ?? "generator.options.deltaNote",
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
    if (format === "parquet") {
      const contributed = parquetGenerator?.validate(options.parquet) ?? [];
      if (parquetGenerator) {
        problems.push(...contributed.map((problem) => ({ format, ...problem })));
      } else if (options.parquet.statistics === "page" && !options.parquet.offsetIndex) {
        problems.push({ format, key: "offsetIndex", message: "generator.options.pageRequiresOffsets" });
      }
    } else if (format === "avro" && avroGenerator) {
      problems.push(...avroGenerator.validate(options.avro).map((problem) => ({
        format,
        ...problem,
      })));
    } else if (format === "csv" && csvGenerator) {
      problems.push(...csvGenerator.validate(options.csv).map((problem) => ({
        format,
        ...problem,
      })));
    } else if (format === "iceberg" && icebergGenerator) {
      problems.push(...icebergGenerator.validate(options.iceberg).map((problem) => ({
        format,
        ...problem,
      })));
    } else if (format === "delta" && deltaGenerator) {
      problems.push(...deltaGenerator.validate(options.delta).map((problem) => ({
        format,
        ...problem,
      })));
    } else if (format === "iceberg" || format === "delta") {
      const parquet = options[format].parquet;
      if (parquet.statistics === "page" && !parquet.offsetIndex) problems.push({ format, key: "parquet.offsetIndex", message: "generator.options.pageRequiresOffsets" });
    }
    if (format === "paimon") {
      if (paimonGenerator) {
        problems.push(...paimonGenerator.validate(options.paimon).map((problem) => ({ format, ...problem })));
      } else if (Math.max(1, options.paimon.bucketCount) * options.paimon.parquetBufferMiB > 256) {
        problems.push({ format, key: "parquetBufferMiB", message: "generator.options.bucketBufferLimit" });
      }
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
