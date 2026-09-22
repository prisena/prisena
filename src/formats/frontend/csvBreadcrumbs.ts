import type { InspectionSessionBinding } from "../../types";
import type {
  BreadcrumbItem,
  Translate,
} from "../../components/workbench/PaneNavigation";

export function projectCsvBreadcrumbs(
  session: InspectionSessionBinding,
  items: readonly BreadcrumbItem[],
  t: Translate,
): BreadcrumbItem[] {
  if (session.data.targetKind !== "csvFile") {
    throw new Error("CSV Breadcrumbs cannot project another target kind");
  }
  if (
    session.route.root !== "file"
    || session.route.file.kind !== "csvFile"
    || session.route.file.page.page === "overview"
  ) return [...items];
  return [...items, {
    key: "csv-contract",
    label: t("csv.readContract"),
    tone: "schema",
  }];
}
