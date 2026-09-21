/**
 * The build plan supplies these constants to Vite. Bun's direct test runner
 * does not, so tests exercise the complete development format catalog.
 * Vite (including browser preview) reads the repository build configuration.
 * Keep the full domain types independent of this selected application shape.
 */
declare const __PRISENA_FORMAT_PARQUET__: boolean;
declare const __PRISENA_FORMAT_ORC__: boolean;
declare const __PRISENA_FORMAT_AVRO__: boolean;
declare const __PRISENA_FORMAT_CSV__: boolean;
declare const __PRISENA_FORMAT_PAIMON__: boolean;
declare const __PRISENA_FORMAT_ICEBERG__: boolean;
declare const __PRISENA_FORMAT_DELTA__: boolean;
declare const __PRISENA_FORMAT_HUDI__: boolean;
declare const __PRISENA_QUERY__: boolean;
declare const __PRISENA_GENERATE_PARQUET__: boolean;
declare const __PRISENA_GENERATE_AVRO__: boolean;
declare const __PRISENA_GENERATE_CSV__: boolean;
declare const __PRISENA_GENERATE_PAIMON__: boolean;
declare const __PRISENA_GENERATE_ICEBERG__: boolean;
declare const __PRISENA_GENERATE_DELTA__: boolean;

export const BUILD_FORMAT_PARQUET = typeof __PRISENA_FORMAT_PARQUET__ === "undefined" ? true : __PRISENA_FORMAT_PARQUET__;
export const BUILD_FORMAT_ORC = typeof __PRISENA_FORMAT_ORC__ === "undefined" ? true : __PRISENA_FORMAT_ORC__;
export const BUILD_FORMAT_AVRO = typeof __PRISENA_FORMAT_AVRO__ === "undefined" ? true : __PRISENA_FORMAT_AVRO__;
export const BUILD_FORMAT_CSV = typeof __PRISENA_FORMAT_CSV__ === "undefined" ? true : __PRISENA_FORMAT_CSV__;
export const BUILD_FORMAT_PAIMON = typeof __PRISENA_FORMAT_PAIMON__ === "undefined" ? true : __PRISENA_FORMAT_PAIMON__;
export const BUILD_FORMAT_ICEBERG = typeof __PRISENA_FORMAT_ICEBERG__ === "undefined" ? true : __PRISENA_FORMAT_ICEBERG__;
export const BUILD_FORMAT_DELTA = typeof __PRISENA_FORMAT_DELTA__ === "undefined" ? true : __PRISENA_FORMAT_DELTA__;
export const BUILD_FORMAT_HUDI = typeof __PRISENA_FORMAT_HUDI__ === "undefined" ? true : __PRISENA_FORMAT_HUDI__;
export const BUILD_QUERY = typeof __PRISENA_QUERY__ === "undefined" ? true : __PRISENA_QUERY__;
export const BUILD_GENERATE_PARQUET = typeof __PRISENA_GENERATE_PARQUET__ === "undefined" ? true : __PRISENA_GENERATE_PARQUET__;
export const BUILD_GENERATE_AVRO = typeof __PRISENA_GENERATE_AVRO__ === "undefined" ? true : __PRISENA_GENERATE_AVRO__;
export const BUILD_GENERATE_CSV = typeof __PRISENA_GENERATE_CSV__ === "undefined" ? true : __PRISENA_GENERATE_CSV__;
export const BUILD_GENERATE_PAIMON = typeof __PRISENA_GENERATE_PAIMON__ === "undefined" ? true : __PRISENA_GENERATE_PAIMON__;
export const BUILD_GENERATE_ICEBERG = typeof __PRISENA_GENERATE_ICEBERG__ === "undefined" ? true : __PRISENA_GENERATE_ICEBERG__;
export const BUILD_GENERATE_DELTA = typeof __PRISENA_GENERATE_DELTA__ === "undefined" ? true : __PRISENA_GENERATE_DELTA__;

export const BUILD_GENERATOR = BUILD_GENERATE_PARQUET || BUILD_GENERATE_AVRO || BUILD_GENERATE_CSV
  || BUILD_GENERATE_PAIMON || BUILD_GENERATE_ICEBERG || BUILD_GENERATE_DELTA;

export const BUILT_INSPECTION_FORMATS = Object.freeze([
  ...(BUILD_FORMAT_AVRO ? ["avro"] : []),
  ...(BUILD_FORMAT_CSV ? ["csv"] : []),
  ...(BUILD_FORMAT_DELTA ? ["delta"] : []),
  ...(BUILD_FORMAT_HUDI ? ["hudi"] : []),
  ...(BUILD_FORMAT_ICEBERG ? ["iceberg"] : []),
  ...(BUILD_FORMAT_ORC ? ["orc"] : []),
  ...(BUILD_FORMAT_PAIMON ? ["paimon"] : []),
  ...(BUILD_FORMAT_PARQUET ? ["parquet"] : []),
] as const);

export function isBuiltInspectionFormat(value: string): boolean {
  return (BUILT_INSPECTION_FORMATS as readonly string[]).includes(value);
}
