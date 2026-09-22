import { BUILD_QUERY } from "../../buildSelection";
import { hudiStableAncestorIds } from "../../components/hudi/hudiInformationArchitecture";
import type { InspectionNavigationLabels, InspectionNavigationNode } from "../../components/workbench/inspectionNavigationModel";
import type { InspectionOutlineLoad, InspectionOutlineRow } from "../../components/workbench/inspectionOutlineModel";
import type { InspectionRoute, InspectionSessionBinding } from "../../types";
import { hudiPageKey } from "../../workbench/hudiRevisionState";
import { inspectionRouteKey } from "../../workbench/inspectionRoute";
import { hudiAccountFunctionId } from "./hudiAccess";
import { projectHudiNavigation } from "./hudiNavigation";
import { formatFunctionIsRequestable, type FormatCapabilities } from "./types";

export function projectHudiOutline(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
  expandedIds: ReadonlySet<string>,
): readonly InspectionOutlineRow[] {
  if (session.data.targetKind !== "hudiTable") throw new Error("Hudi Outline target mismatch");
  const data = session.data;
  const rows: InspectionOutlineRow[] = [];
  const currentKey = inspectionRouteKey(session.route);
  const append = (node: InspectionNavigationNode, depth: number) => {
    const request = node.hudiLoadRequest;
    const retained = !request || data.outlinePages[hudiPageKey(request)] !== undefined;
    const expandable = node.children.length > 0 || request !== undefined;
    rows.push({
      id: node.id, label: node.label, route: node.route, depth,
      current: node.route !== null && inspectionRouteKey(node.route) === currentKey,
      expandable, expanded: expandable && expandedIds.has(node.id),
      loadOnExpand: request && !retained ? { kind: "hudiAccount", request } : undefined,
    });
    if (expandable && expandedIds.has(node.id)) {
      for (const child of node.children) append(child, depth + 1);
    }
  };
  append(projectHudiNavigation(session, labels), 0);
  append({ id: "revision", label: labels.revision, route: { root: "revision" }, children: [] }, 0);
  if (BUILD_QUERY) append({ id: "query", label: labels.query, route: { root: "query" }, children: [] }, 0);
  return rows;
}

export function hudiOutlineAncestorIds(session: InspectionSessionBinding): readonly string[] {
  return session.route.root === "file" && session.route.file.kind === "hudiTable"
    ? hudiStableAncestorIds(session.route.file.page)
    : [];
}

export function hudiOutlineLoadIsAvailable(load: InspectionOutlineLoad, capabilities: FormatCapabilities): boolean {
  return load.kind !== "hudiAccount" || formatFunctionIsRequestable(capabilities, hudiAccountFunctionId(load.request));
}

export function hudiOutlineRouteAllowsExpansion(route: InspectionRoute | null, capabilities: FormatCapabilities): boolean {
  if (route?.root !== "file" || route.file.kind !== "hudiTable") return true;
  const page = route.file.page;
  if (page.page === "active-base-file" && page.within?.page === "page") {
    return formatFunctionIsRequestable(capabilities, "hudi.child.parquet.page-introspect");
  }
  return true;
}
