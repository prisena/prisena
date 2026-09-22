import { deltaRouteTitle } from "../../components/delta/DeltaStructureViews";
import type { BreadcrumbItem, Translate } from "../../components/workbench/PaneNavigation";
import type { InspectionSessionBinding } from "../../types";
import { deltaRoute } from "../../workbench/inspectionRoute";
import { parquetLevelBreadcrumbItems } from "./parquetBreadcrumbs";

export function projectDeltaBreadcrumbs(session: InspectionSessionBinding, items: readonly BreadcrumbItem[], t: Translate): BreadcrumbItem[] {
  if (session.data.targetKind !== "deltaTable") throw new Error("Delta Breadcrumb target mismatch");
  if (session.route.root !== "file" || session.route.file.kind !== "deltaTable") return [...items];
  const page = session.route.file.page;
  if (page.page === "overview") return [...items];
  const member = (page.page === "active-file" || page.page === "cdf-file");
  const label = member ? page.fileName ?? deltaRouteTitle(page, t) : deltaRouteTitle(page, t);
  const base: BreadcrumbItem[] = [...items, {
    key: `delta-${page.page}`, label,
    tone: page.page.includes("file") ? "data-file" : "manifest",
  }];
  if (member && page.within) {
    return [...base, ...parquetLevelBreadcrumbItems(
      page.within,
      session.data.nested ?? { rowGroups: [], rowGroupOffset: 0, rowGroupLimit: 0, rowGroupTotal: 0, columnPaths: {}, columnChunks: {}, pages: {} },
      (within) => deltaRoute({ ...page, within }),
      t,
    )];
  }
  return base;
}
