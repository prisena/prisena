import type { FileOverview } from "./types";
import { bundledFormatFrontendModule, type FormatFrontendModule } from "./formats/frontend";

export {
  defaultQueryForColumns,
  defaultQueryForSchema,
} from "./queryDraftBase";

/**
 * The first editable query for a target, written by the module that presents
 * it. A module that offers no draft of its own starts from every column.
 */
export function defaultQueryForOverview(
  overview: FileOverview,
  modules?: readonly FormatFrontendModule[],
): string {
  // The Session's producer writes its first draft; another plugin cannot read
  // that producer's Open evidence.
  return bundledFormatFrontendModule(
    overview.targetKind, overview.worker, modules,
  ).defaultQuery?.(overview) || "SELECT\n  *\nFROM data";
}
