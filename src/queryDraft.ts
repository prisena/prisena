import type { DocumentOverview } from "./types";
import { bundledFormatFrontendModule, type FormatFrontendModule } from "./formats/frontend";
import { catalogDefaultQuery } from "./queryCatalog";

export { defaultQueryForColumns } from "./queryDraftBase";

/**
 * The first editable query for a Session, written by its producer's Query
 * defaults. A producer that offers none starts from every column.
 */
export function defaultQueryForOverview(
  overview: DocumentOverview,
  modules?: readonly FormatFrontendModule[],
): string {
  if (overview.queryCatalog) return catalogDefaultQuery(overview.queryCatalog);
  // The Session's producer writes its first draft; another plugin cannot read
  // that producer's document.
  return bundledFormatFrontendModule(
    overview.targetKind, overview.worker, modules,
  ).query?.defaultQuery(overview) || "SELECT\n  *\nFROM data";
}
