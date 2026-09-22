import { BUILD_QUERY } from "../../buildSelection";
import type {
  IcebergInspectorData,
  IcebergPageRequest,
  InspectionRoute,
  InspectionSessionBinding,
} from "../../types";
import { inspectionRouteKey } from "../../workbench/inspectionRoute";
import { icebergPageKey } from "../../workbench/icebergRevisionState";
import { icebergStableAncestorIds } from "../../components/iceberg/icebergInformationArchitecture";
import type {
  InspectionOutlineLoad,
  InspectionOutlineRow,
} from "../../components/workbench/inspectionOutlineModel";
import type {
  InspectionNavigationLabels,
  InspectionNavigationNode,
} from "../../components/workbench/inspectionNavigationModel";
import { projectIcebergNavigation } from "./icebergNavigation";
import {
  formatFunctionIsRequestable,
  type FormatCapabilities,
  type IcebergFunctionId,
} from "./types";

export function projectIcebergOutline(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
  expandedIds: ReadonlySet<string>,
): readonly InspectionOutlineRow[] {
  if (session.data.targetKind !== "icebergTable") {
    throw new Error("Iceberg Outline cannot project another target kind");
  }
  const rows: InspectionOutlineRow[] = [];
  const currentKey = inspectionRouteKey(session.route);
  const append = (
    id: string,
    label: string,
    route: InspectionRoute | null,
    depth: number,
    expandable: boolean,
    loadOnExpand?: InspectionOutlineLoad,
  ) => rows.push({
    id,
    label,
    route,
    depth,
    current: route !== null && inspectionRouteKey(route) === currentKey,
    expandable,
    expanded: expandable && expandedIds.has(id),
    loadOnExpand,
  });
  const roots: InspectionNavigationNode[] = [
    projectIcebergNavigation(session, labels),
    { id: "revision", label: labels.revision, route: { root: "revision" }, children: [] },
    ...(BUILD_QUERY
      ? [{ id: "query", label: labels.query, route: { root: "query" as const }, children: [] }]
      : []),
  ];
  for (const node of roots) {
    appendIcebergNode(node, 0, expandedIds, append, {
      ...session,
      data: session.data,
    });
  }
  return rows;
}

function appendIcebergNode(
  node: InspectionNavigationNode,
  depth: number,
  expandedIds: ReadonlySet<string>,
  append: (
    id: string,
    label: string,
    route: InspectionRoute | null,
    depth: number,
    expandable: boolean,
    loadOnExpand?: InspectionOutlineLoad,
  ) => void,
  session: InspectionSessionBinding & { data: IcebergInspectorData },
) {
  const request = node.icebergLoadRequest;
  const routeWindow = session.data.currentPage;
  const retained = request
    ? session.data.outlinePages[icebergPageKey(request)] !== undefined
      || (routeWindow?.kind === request.kind
        && routeWindow.parentRef === request.parentRef
        && Number(routeWindow.offset) === request.offset)
    : true;
  const expandable = node.children.length > 0 || request !== undefined;
  append(
    node.id,
    node.label,
    node.route,
    depth,
    expandable,
    request && !retained ? { kind: "icebergAccount", request } : undefined,
  );
  if (!expandable || !expandedIds.has(node.id)) return;
  for (const child of node.children) {
    appendIcebergNode(child, depth + 1, expandedIds, append, session);
  }
}

export function icebergOutlineAncestorIds(
  session: InspectionSessionBinding,
): readonly string[] {
  if (
    session.data.targetKind !== "icebergTable"
    || session.route.root !== "file"
    || session.route.file.kind !== "icebergTable"
  ) return [];
  return icebergStableAncestorIds(session.route.file.page);
}

function accountFunctionId(request: IcebergPageRequest): IcebergFunctionId {
  switch (request.kind) {
    case "snapshotSummary": return "iceberg.snapshot";
    case "schemaFields": return "iceberg.schema";
    case "partitionSpecs": return "iceberg.partition-specs";
    case "sortOrders": return "iceberg.sort-orders";
    case "manifestOccurrences":
    case "manifestArtifacts":
    case "manifestEntries": return "iceberg.manifests";
    case "fileIdentities": return "iceberg.files";
    case "retainedValues": return "iceberg.retained-values";
  }
}

export function icebergOutlineLoadIsAvailable(
  load: InspectionOutlineLoad,
  capabilities: FormatCapabilities,
): boolean {
  return load.kind !== "icebergAccount"
    || formatFunctionIsRequestable(capabilities, accountFunctionId(load.request));
}

export function icebergOutlineRouteAllowsExpansion(
  _route: InspectionRoute | null,
  _capabilities: FormatCapabilities,
): boolean {
  return true;
}
