import type { FileOverview } from "./types";
import { bundledFormatFrontendModule, type FormatFrontendModule } from "./formats/frontend";

export {
  defaultQueryForColumns,
  defaultQueryForSchema,
} from "./queryDraftBase";

/**
 * The first editable query for a target, listing the columns its query surface
 * actually exposes. A Paimon table's surface is its logical view, so the Paimon
 * system columns are deliberately absent: they are reachable through Physical
 * File Rows, and putting them here would invite reading a file's rows as the
 * table's.
 */
export function defaultQueryForOverview(
  overview: FileOverview,
  modules?: readonly FormatFrontendModule[],
): string {
  // The Session's producer writes its first draft; another plugin cannot read
  // that producer's Open evidence.
  const moduleQuery = bundledFormatFrontendModule(
    overview.targetKind, overview.worker, modules,
  ).defaultQuery?.(overview);
  if (moduleQuery) return moduleQuery;
  if (overview.targetKind === "orcFile") {
    throw new Error("Selected ORC frontend has no initial Query draft");
  }
  if (overview.targetKind === "paimonTable") {
    throw new Error("Selected Paimon frontend has no initial Query draft");
  }
  if (overview.targetKind === "avroFile") {
    throw new Error("Selected Avro frontend has no initial Query draft");
  }
  if (overview.targetKind === "csvFile") {
    throw new Error("Selected CSV frontend has no initial Query draft");
  }
  if (overview.targetKind === "icebergTable") {
    throw new Error("Selected Iceberg frontend has no initial Query draft");
  }
  return "SELECT\n  *\nFROM data";
}
