import { BUILD_QUERY } from "../../buildSelection";
import { deltaStableAncestorIds } from "../../components/delta/deltaInformationArchitecture";
import type { InspectionNavigationLabels, InspectionNavigationNode } from "../../components/workbench/inspectionNavigationModel";
import type { InspectionOutlineLoad, InspectionOutlineRow } from "../../components/workbench/inspectionOutlineModel";
import type { InspectionRoute, InspectionSessionBinding } from "../../types";
import { deltaPageKey } from "../../workbench/deltaRevisionState";
import { inspectionRouteKey } from "../../workbench/inspectionRoute";
import { deltaAccountFunctionId } from "./deltaAccess";
import { projectDeltaNavigation } from "./deltaNavigation";
import { formatFunctionIsRequestable, type FormatCapabilities } from "./types";

export function projectDeltaOutline(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
  expandedIds: ReadonlySet<string>,
): readonly InspectionOutlineRow[] {
  if (session.data.targetKind !== "deltaTable") throw new Error("Delta Outline target mismatch");
  const data = session.data;
  const rows: InspectionOutlineRow[] = [];
  const currentKey = inspectionRouteKey(session.route);
  const append = (node: InspectionNavigationNode, depth: number) => {
    const request = node.deltaLoadRequest;
    const retained = !request || data.outlinePages[deltaPageKey(request)] !== undefined;
    const expandable = node.children.length > 0 || request !== undefined;
    rows.push({
      id: node.id, label: node.label, route: node.route, depth,
      current: node.route !== null && inspectionRouteKey(node.route) === currentKey,
      expandable, expanded: expandable && expandedIds.has(node.id),
      loadOnExpand: request && !retained ? { kind: "deltaAccount", request } : undefined,
    });
    if (expandable && expandedIds.has(node.id)) {
      for (const child of node.children) append(child, depth + 1);
    }
  };
  append(projectDeltaNavigation(session, labels), 0);
  append({ id: "revision", label: labels.revision, route: { root: "revision" }, children: [] }, 0);
  if (BUILD_QUERY) append({ id: "query", label: labels.query, route: { root: "query" }, children: [] }, 0);
  return rows;
}

export function deltaOutlineAncestorIds(session: InspectionSessionBinding): readonly string[] {
  return session.route.root === "file" && session.route.file.kind === "deltaTable"
    ? deltaStableAncestorIds(session.route.file.page)
    : [];
}

export function deltaOutlineLoadIsAvailable(load: InspectionOutlineLoad, capabilities: FormatCapabilities): boolean {
  return load.kind !== "deltaAccount" || formatFunctionIsRequestable(capabilities, deltaAccountFunctionId(load.request));
}

export function deltaOutlineRouteAllowsExpansion(route: InspectionRoute | null, capabilities: FormatCapabilities): boolean {
  if (route?.root !== "file" || route.file.kind !== "deltaTable") return true;
  const page = route.file.page;
  if ((page.page === "active-file" || page.page === "cdf-file") && page.within?.page === "page") {
    return formatFunctionIsRequestable(capabilities, "delta.child.parquet.page-introspect");
  }
  return true;
}
