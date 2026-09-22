import type { GenerationPaimonOptions } from "../../types";
import {
  choiceField,
  numberField,
  type FormatGeneratorContribution,
  type GenerationOptionField,
} from "./types";

function createPaimonGeneratorContribution(): FormatGeneratorContribution<"paimon"> {
  const fields = Object.freeze([
    numberField("targetFileMiB", "generator.options.targetFileMiB", 1, 256),
    numberField("parquetBufferMiB", "generator.options.parquetBufferMiB", 1, 128),
    numberField("bucketCount", "generator.options.bucketCount", 1, 64, -1),
    choiceField("compression", "generator.options.compression", [
      ["none", "generator.options.uncompressed"],
      ["snappy", "generator.options.snappy"],
      ["zstd", "generator.options.zstd"],
      ["gzip", "generator.options.gzip"],
      ["lz4", "generator.options.lz4"],
    ]),
    choiceField("metadataStats", "generator.options.metadataStats", [
      ["none", "generator.options.off"],
      ["counts", "generator.options.counts"],
      ["full", "generator.options.fullStatistics"],
    ]),
  ] satisfies readonly GenerationOptionField[]);
  return Object.freeze({
    format: "paimon" as const,
    label: "generator.formatPaimon" as const,
    note: "generator.options.paimonNote" as const,
    fields,
    createDefaultOptions(): GenerationPaimonOptions {
      return {
        targetFileMiB: 32,
        parquetBufferMiB: 16,
        bucketCount: -1,
        compression: "zstd",
        metadataStats: "full",
      };
    },
    validate(options: GenerationPaimonOptions) {
      return Math.max(1, options.bucketCount) * options.parquetBufferMiB > 256
        ? [{ key: "parquetBufferMiB", message: "generator.options.bucketBufferLimit" as const }]
        : [];
    },
  });
}

export const paimonGeneratorContribution = /* @__PURE__ */ createPaimonGeneratorContribution();
