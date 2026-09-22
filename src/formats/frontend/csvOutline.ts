import { BUILD_QUERY } from "../../buildSelection";
import type {
  InspectionRoute,
  InspectionSessionBinding,
} from "../../types";
import { csvRoute, inspectionRouteKey } from "../../workbench/inspectionRoute";
import type {
  InspectionOutlineLoad,
  InspectionOutlineRow,
} from "../../components/workbench/inspectionOutlineModel";
import type { InspectionNavigationLabels } from "../../components/workbench/inspectionNavigationModel";
import {
  formatFunctionIsRequestable,
  type FormatCapabilities,
} from "./types";

export function projectCsvOutline(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
  expandedIds: ReadonlySet<string>,
): readonly InspectionOutlineRow[] {
  if (session.data.targetKind !== "csvFile") {
    throw new Error("CSV Outline cannot project another target kind");
  }
  const currentKey = inspectionRouteKey(session.route);
  const rows: InspectionOutlineRow[] = [];
  const append = (
    id: string,
    label: string,
    route: InspectionRoute,
    depth: number,
    expandable: boolean,
  ) => rows.push({
    id,
    label,
    route,
    depth,
    current: inspectionRouteKey(route) === currentKey,
    expandable,
    expanded: expandable && expandedIds.has(id),
  });
  append(
    "file",
    labels.fileOverview,
    { root: "file", file: csvRoute({ page: "overview" }) },
    0,
    true,
  );
  if (expandedIds.has("file")) {
    append(
      "csv-contract",
      labels.csvContract,
      { root: "file", file: csvRoute({ page: "contract" }) },
      1,
      false,
    );
  }
  append("revision", labels.revision, { root: "revision" }, 0, false);
  if (BUILD_QUERY) append("query", labels.query, { root: "query" }, 0, false);
  return rows;
}

export function csvOutlineAncestorIds(
  session: InspectionSessionBinding,
): readonly string[] {
  if (
    session.data.targetKind !== "csvFile"
    || session.route.root !== "file"
    || session.route.file.kind !== "csvFile"
  ) return [];
  return session.route.file.page.page === "overview" ? [] : ["file"];
}

export function csvOutlineLoadIsAvailable(
  _load: InspectionOutlineLoad,
  _capabilities: FormatCapabilities,
): boolean {
  return true;
}

export function csvOutlineRouteAllowsExpansion(
  route: InspectionRoute | null,
  capabilities: FormatCapabilities,
): boolean {
  if (route?.root !== "file" || route.file.kind !== "csvFile") return true;
  return route.file.page.page === "overview"
    ? formatFunctionIsRequestable(capabilities, "csv.contract")
    : false;
}
