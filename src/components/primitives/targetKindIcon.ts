import type { WorkbenchIconName } from "./WorkbenchIcon";
import type { FileOverview } from "../../types";

/**
 * Which glyph stands for a target kind, decided once.
 *
 * The exhaustive map turns "forgot to" into a type error rather than a blank
 * square: a new format added to the union cannot reach the screen without
 * naming an icon.
 *
 * It is lifted out of `TargetHeader` because it was never only the header's:
 * the breadcrumb, the tab strip, and the inspection outline each kept a partial
 * copy, and the breadcrumb's fell through to Parquet — so an ORC file was drawn
 * with a Parquet emblem one row above its own identity band.
 */
export const targetKindIcon: Record<FileOverview["targetKind"], WorkbenchIconName> = {
  parquetFile: "parquet",
  orcFile: "orc",
  avroFile: "avro",
  csvFile: "csv",
  paimonTable: "paimon",
  icebergTable: "iceberg",
  deltaTable: "delta",
  hudiTable: "hudi",
};
