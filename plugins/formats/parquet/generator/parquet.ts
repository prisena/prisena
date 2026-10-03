import type { FormatGeneratorContribution } from "../../../../src/formats/generator/types";
import {
  PARQUET_GENERATOR_FIELDS,
  createDefaultParquetGeneratorOptions,
  validateParquetGeneratorOptions,
  type GenerationParquetOptions,
} from "./parquetOptions";

export const parquetGeneratorContribution: FormatGeneratorContribution<"parquet", GenerationParquetOptions> = /* @__PURE__ */ Object.freeze({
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
