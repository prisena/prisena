import type { GenerationTableParquetOptions } from "../../types";
import {
  numberField,
  type FormatGeneratorContribution,
  type GenerationOptionField,
} from "./types";
import {
  createDefaultParquetGeneratorOptions,
  prefixedParquetGeneratorFields,
  validateParquetGeneratorOptions,
} from "./parquetOptions";

function createDeltaGeneratorContribution(): FormatGeneratorContribution<"delta"> {
  const fields = Object.freeze([
    numberField("dataFileRows", "generator.options.dataFileRows", 1, 1_048_576),
    ...prefixedParquetGeneratorFields("parquet."),
  ] satisfies readonly GenerationOptionField[]);
  return Object.freeze({
    format: "delta" as const,
    label: "generator.formatDelta" as const,
    note: "generator.options.deltaNote" as const,
    fields,
    createDefaultOptions(): GenerationTableParquetOptions {
      return {
        dataFileRows: 65_536,
        parquet: createDefaultParquetGeneratorOptions(),
      };
    },
    validate(options: GenerationTableParquetOptions) {
      return validateParquetGeneratorOptions(options.parquet, "parquet.");
    },
  });
}

export const deltaGeneratorContribution = /* @__PURE__ */ createDeltaGeneratorContribution();
