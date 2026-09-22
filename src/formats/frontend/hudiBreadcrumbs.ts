import { hudiRouteTitle } from "../../components/hudi/HudiStructureViews";
import type { BreadcrumbItem, Translate } from "../../components/workbench/PaneNavigation";
import type { InspectionSessionBinding } from "../../types";
import { hudiRoute } from "../../workbench/inspectionRoute";
import { parquetLevelBreadcrumbItems } from "./parquetBreadcrumbs";

export function projectHudiBreadcrumbs(session: InspectionSessionBinding, items: readonly BreadcrumbItem[], t: Translate): BreadcrumbItem[] {
  if (session.data.targetKind !== "hudiTable") throw new Error("Hudi Breadcrumb target mismatch");
  if (session.route.root !== "file" || session.route.file.kind !== "hudiTable") return [...items];
  const page = session.route.file.page;
  if (page.page === "overview") return [...items];
  const member = page.page === "active-base-file";
  const label = member ? page.fileName ?? hudiRouteTitle(page, t) : hudiRouteTitle(page, t);
  const base: BreadcrumbItem[] = [...items, {
    key: `hudi-${page.page}`, label,
    tone: page.page.includes("base-file") ? "data-file" : "manifest",
  }];
  if (member && page.within) {
    return [...base, ...parquetLevelBreadcrumbItems(
      page.within,
      session.data.nested ?? { rowGroups: [], rowGroupOffset: 0, rowGroupLimit: 0, rowGroupTotal: 0, columnPaths: {}, columnChunks: {}, pages: {} },
      (within) => hudiRoute({ ...page, within }),
      t,
    )];
  }
  return base;
}
