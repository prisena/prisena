import type { GenerationParquetOptions } from "../../types";
import type { FormatGeneratorContribution } from "./types";
import {
  PARQUET_GENERATOR_FIELDS,
  createDefaultParquetGeneratorOptions,
  validateParquetGeneratorOptions,
} from "./parquetOptions";

export const parquetGeneratorContribution: FormatGeneratorContribution<"parquet"> = /* @__PURE__ */ Object.freeze({
  format: "parquet",
  label: "generator.formatParquet",
  note: "generator.options.parquetNote",
  fields: PARQUET_GENERATOR_FIELDS,
  createDefaultOptions(): GenerationParquetOptions {
    return createDefaultParquetGeneratorOptions();
  },
  validate(options: GenerationParquetOptions) {
    return validateParquetGeneratorOptions(options);
  },
});
