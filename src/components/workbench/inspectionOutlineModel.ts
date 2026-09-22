import { BUILD_FORMAT_DELTA, BUILD_FORMAT_HUDI, BUILD_FORMAT_ICEBERG } from "../../buildSelection";
import type {
  IcebergInspectorData,
  IcebergPageRequest,
  DeltaInspectorData,
  DeltaPageRequest,
  HudiInspectorData,HudiPageRequest,
  InspectionRoute,
  InspectionSessionBinding,
  PaimonAccountPageRequest,
  PaimonOutlineStructureRequest,
} from "../../types";
import {
  inspectionRouteKey,
} from "../../workbench/inspectionRoute";
import { icebergPageKey } from "../../workbench/icebergRevisionState";
import { deltaPageKey } from "../../workbench/deltaRevisionState";
import{hudiPageKey}from"../../workbench/hudiRevisionState";
import { deltaStableAncestorIds } from "../delta/deltaInformationArchitecture";
import { hudiStableAncestorIds } from "../hudi/hudiInformationArchitecture";
import { icebergStableAncestorIds } from "../iceberg/icebergInformationArchitecture";
import {
  projectInspectionNavigation,
  type InspectionNavigationLabels,
  type InspectionNavigationNode,
} from "./inspectionNavigationModel";
import {
  appendStandaloneAvroOutline,
} from "./paimonOutlineStructureModel";
import {
  bundledFormatFrontendModule,
  isRequestableCallability,
  type FormatCapabilities,
  type ManagedFormatTargetKind,
} from "../../formats/frontend";

export type InspectionOutlineLoad =
  | {
      readonly kind: "parquetColumnChunks";
      readonly rowGroup: number;
      readonly offset: number;
    }
  | {
      readonly kind: "parquetPages";
      readonly rowGroup: number;
      readonly column: number;
      readonly offset: number;
    }
  | { readonly kind: "manifests"; readonly offset: number }
  | {
      readonly kind: "manifestEntries";
      readonly manifest: string;
      readonly offset: number;
    }
  | {
      readonly kind: "paimonAccount";
      readonly request: PaimonAccountPageRequest;
    }
  | {
      readonly kind: "paimonStructure";
      readonly request: PaimonOutlineStructureRequest;
    }
  | {
      readonly kind: "icebergAccount";
      readonly request: IcebergPageRequest;
    }
  | { readonly kind: "deltaAccount"; readonly request: DeltaPageRequest }
  |{readonly kind:"hudiAccount";readonly request:HudiPageRequest}
  /** A standalone ORC Target's own windows, loaded without navigating. */
  | { readonly kind: "orcSchema" }
  | { readonly kind: "orcStripes"; readonly offset: number }
  | { readonly kind: "orcColumns"; readonly stripe: number; readonly offset: number }
  | { readonly kind: "orcStreams"; readonly stripe: number; readonly column: number };

export type InspectionOutlineActivation =
  | { readonly kind: "manifest"; readonly manifest: string }
  | {
      readonly kind: "dataFile";
      readonly manifest: string;
      readonly entry: number;
    };

/**
 * The structural level a row stands for when no Route can answer for it.
 *
 * Group and range rows address a span of the tree rather than a page, so they
 * carry no Route to read a level off. The level used to be recovered by
 * matching substrings of the row id — which mislabels any id that merely
 * contains "page", and silently repaints the tree when an id is renamed. The
 * projector knows the level at the moment it builds the row; it states it here.
 *
 * Named after the Outline's own tone vocabulary rather than the ledger's, so
 * the two chrome surfaces that already share these names keep sharing them.
 */
export type InspectionOutlineLevel =
  | "schema"
  | "manifest"
  | "data-file"
  | "row-group"
  | "column-chunk"
  | "page";

export interface InspectionOutlineRow {
  readonly id: string;
  readonly label: string;
  readonly depth: number;
  readonly route: InspectionRoute | null;
  readonly current: boolean;
  readonly expandable: boolean;
  readonly expanded: boolean;
  readonly loadOnExpand?: InspectionOutlineLoad;
  readonly activation?: InspectionOutlineActivation;
  readonly placeholder?: boolean;
  /** Declared only where the Route cannot name the level. */
  readonly level?: InspectionOutlineLevel;
}

/**
 * Projects only the currently visible rows of the shared Outline. The full
 * Parquet address space is available through bounded range nodes, while the
 * existing Quick Access projector stays intentionally limited to the current
 * evidence-backed trace.
 */
export function projectInspectionOutline(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
  expandedIds: ReadonlySet<string>,
  formatCapabilities: FormatCapabilities,
): readonly InspectionOutlineRow[] {
  const rows: InspectionOutlineRow[] = [];
  const currentKey = inspectionRouteKey(session.route);
  const append = (
    id: string,
    label: string,
    route: InspectionRoute | null,
    depth: number,
    expandable: boolean,
    loadOnExpand?: InspectionOutlineLoad,
    placeholder = false,
  ) => {
    rows.push({
      id,
      label,
      route,
      depth,
      current: route !== null && inspectionRouteKey(route) === currentKey,
      expandable,
      expanded: expandable && expandedIds.has(id),
      loadOnExpand,
      placeholder,
    });
  };

  if (session.tab.kind === "run") {
    for (const node of projectInspectionNavigation(session, labels, formatCapabilities)) {
      appendNavigationNode(node, 0, expandedIds, append);
    }
    return rows;
  }

  if (session.data.targetKind === "avroFile") {
    // The tree belongs to the format, not to the tab the file happened to be
    // opened from. ORC now supplies the same shape through its module hook.
    for (const node of projectInspectionNavigation(session, labels, formatCapabilities)) {
      if (node.id !== "file") {
        appendNavigationNode(node, 0, expandedIds, append);
        continue;
      }
      append(node.id, node.label, node.route, 0, true);
      if (!expandedIds.has(node.id)) continue;
      appendStandaloneAvroOutline({
        data: session.data,
        depth: 1,
        expandedIds,
        labels,
        currentKey,
        rows,
      });
    }
    return rows;
  }
  if (session.data.targetKind === "csvFile") {
    for (const node of projectInspectionNavigation(session, labels, formatCapabilities)) {
      appendNavigationNode(node, 0, expandedIds, append);
    }
    return rows;
  }

  if (BUILD_FORMAT_ICEBERG && session.data.targetKind === "icebergTable") {
    for (const node of projectInspectionNavigation(session, labels, formatCapabilities)) {
      appendCurrentIcebergNavigationNode(
        node,
        0,
        expandedIds,
        append,
        { ...session, data: session.data },
      );
    }
    return rows;
  }
  if (BUILD_FORMAT_DELTA && session.data.targetKind === "deltaTable") {
    for (const node of projectInspectionNavigation(session, labels, formatCapabilities)) appendCurrentDeltaNavigationNode(node, 0, expandedIds, append, { ...session, data: session.data });
    return rows;
  }
  if(BUILD_FORMAT_HUDI&&session.data.targetKind==="hudiTable"){for(const node of projectInspectionNavigation(session,labels,formatCapabilities))appendCurrentHudiNode(node,0,expandedIds,append,{...session,data:session.data});return rows}


  const moduleRows = bundledFormatFrontendModule(
    session.data.targetKind,
  ).projectOutline?.(session, labels, expandedIds);
  if (moduleRows) {
    return admitManagedOutlineRows(
      [...moduleRows],
      session,
      formatCapabilities,
    );
  }
  if (
    session.data.targetKind === "parquetFile"
    || session.data.targetKind === "orcFile"
    || session.data.targetKind === "paimonTable"
  ) {
    throw new Error(`Selected ${session.data.targetKind} frontend has no full Outline projection`);
  }
  return rows;
}

interface OutlineRowTreeNode {
  readonly row: InspectionOutlineRow;
  readonly children: OutlineRowTreeNode[];
}

/**
 * The Outline has format-specific appenders that deliberately build more than
 * the navigation trace. Admit their final rows as well, so a rebuilt child or
 * disclosure request cannot bypass the frozen format-function snapshot.
 */
function admitManagedOutlineRows(
  rows: readonly InspectionOutlineRow[],
  session: InspectionSessionBinding,
  formatCapabilities: FormatCapabilities,
): readonly InspectionOutlineRow[] {
  const targetKind = session.data.targetKind;
  const moduleOwnsOutline = bundledFormatFrontendModule(targetKind).projectOutline !== undefined;
  if (!moduleOwnsOutline) return rows;

  const roots: OutlineRowTreeNode[] = [];
  const stack: OutlineRowTreeNode[] = [];
  for (const row of rows) {
    while (stack.length > 0 && stack[stack.length - 1]!.row.depth >= row.depth) {
      stack.pop();
    }
    const node: OutlineRowTreeNode = { row, children: [] };
    const parent = stack[stack.length - 1];
    if (parent) parent.children.push(node);
    else roots.push(node);
    stack.push(node);
  }

  const admit = (node: OutlineRowTreeNode): OutlineRowTreeNode | null => {
    const children = node.children.flatMap((child) => {
      const admitted = admit(child);
      return admitted ? [admitted] : [];
    });
    const ownAvailable = outlineRouteIsAvailable(
      node.row.route,
      targetKind,
      formatCapabilities,
      session.tab.presentation.state === "lost",
    );
    if (!ownAvailable) {
      if (children.length === 0) return null;
      return {
        row: {
          ...node.row,
          route: null,
          current: false,
          expandable: true,
          expanded: node.row.expanded,
          loadOnExpand: undefined,
        },
        children,
      };
    }

    const loadAvailable = node.row.loadOnExpand === undefined
      || outlineLoadIsAvailable(
        node.row.loadOnExpand,
        targetKind,
        formatCapabilities,
      );
    const loadOnExpand = loadAvailable ? node.row.loadOnExpand : undefined;
    if (
      node.row.route === null
      && node.row.loadOnExpand !== undefined
      && !loadAvailable
      && children.length === 0
    ) return null;
    const routeAllowsExpansion = managedRouteAllowsExpansion(
      node.row.route,
      session,
      formatCapabilities,
    );
    const expandable = node.row.expanded
      ? children.length > 0 || loadOnExpand !== undefined
      : node.row.expandable
        && routeAllowsExpansion
        && (loadAvailable || children.length > 0);
    return {
      row: {
        ...node.row,
        expandable,
        expanded: expandable && node.row.expanded,
        loadOnExpand,
      },
      children,
    };
  };

  const admittedRoots = roots.flatMap((root) => {
    const admitted = admit(root);
    return admitted ? [admitted] : [];
  });
  const flattened: InspectionOutlineRow[] = [];
  const flatten = (node: OutlineRowTreeNode) => {
    flattened.push(node.row);
    for (const child of node.children) flatten(child);
  };
  for (const root of admittedRoots) flatten(root);
  return flattened;
}

function outlineRouteIsAvailable(
  route: InspectionRoute | null,
  targetKind: ManagedFormatTargetKind,
  formatCapabilities: FormatCapabilities,
  lost = false,
): boolean {
  if (route === null || route.root === "run") return true;
  // A lost Session offers no route action; Reopen replaces the Tab (ADR-0145).
  if (lost) return false;
  if (route.root === "revision") return true;
  if (route.root === "query") {
    const action = formatCapabilities.projectQuery(targetKind);
    return action.kind === "function" && isRequestableCallability(action.callability);
  }
  return isRequestableCallability(formatCapabilities.projectRoute(route.file).required.callability);
}

function outlineLoadIsAvailable(
  load: InspectionOutlineLoad,
  targetKind: ManagedFormatTargetKind,
  formatCapabilities: FormatCapabilities,
): boolean {
  const moduleDecision = bundledFormatFrontendModule(
    targetKind,
  ).outlineLoadIsAvailable?.(load, formatCapabilities);
  if (moduleDecision !== undefined) return moduleDecision;
  return true;
}

function managedRouteAllowsExpansion(
  route: InspectionRoute | null,
  session: InspectionSessionBinding,
  formatCapabilities: FormatCapabilities,
): boolean {
  const moduleDecision = bundledFormatFrontendModule(
    session.data.targetKind,
  ).outlineRouteAllowsExpansion?.(route, formatCapabilities, session);
  if (moduleDecision !== undefined) return moduleDecision;
  return true;
}

export function inspectionOutlineAncestorIds(
  session: InspectionSessionBinding,
): readonly string[] {
  if (session.tab.kind === "run") {
    return session.route.root === "run" ? ["run"] : [];
  }
  if (session.data.targetKind === "avroFile") {
    if (session.route.root !== "file" || session.route.file.kind !== "avroFile") return [];
    const page = session.route.file.page;
    if (page.page === "overview") return [];
    if (page.page === "block") return ["file", "avro-blocks"];
    if (page.page === "block-stored-payload") {
      return ["file", "avro-blocks", `avro-block:${page.block}`];
    }
    return ["file"];
  }
  if (session.data.targetKind === "csvFile") {
    if (session.route.root !== "file" || session.route.file.kind !== "csvFile") return [];
    return session.route.file.page.page === "overview" ? [] : ["file"];
  }
  if (BUILD_FORMAT_ICEBERG && session.data.targetKind === "icebergTable") {
    if (session.route.root !== "file" || session.route.file.kind !== "icebergTable") return [];
    return icebergStableAncestorIds(session.route.file.page);
  }
  if (BUILD_FORMAT_DELTA && session.data.targetKind === "deltaTable") {
    if (session.route.root !== "file" || session.route.file.kind !== "deltaTable") return [];
    return deltaStableAncestorIds(session.route.file.page);
  }
  if (BUILD_FORMAT_HUDI && session.data.targetKind === "hudiTable") {
    if (session.route.root !== "file" || session.route.file.kind !== "hudiTable") return [];
    return hudiStableAncestorIds(session.route.file.page);
  }
  const moduleAncestors = bundledFormatFrontendModule(
    session.data.targetKind,
  ).outlineAncestorIds?.(session);
  if (moduleAncestors) return moduleAncestors;
  if (
    session.data.targetKind === "parquetFile"
    || session.data.targetKind === "orcFile"
    || session.data.targetKind === "paimonTable"
  ) {
    throw new Error(`Selected ${session.data.targetKind} frontend has no Outline ancestor projection`);
  }
  return [];
}

function appendNavigationNode(
  node: InspectionNavigationNode,
  depth: number,
  expandedIds: ReadonlySet<string>,
  append: (
    id: string,
    label: string,
    route: InspectionRoute | null,
    depth: number,
    expandable: boolean,
  ) => void,
) {
  const expandable = node.children.length > 0;
  append(node.id, node.label, node.route, depth, expandable);
  if (!expandable || !expandedIds.has(node.id)) return;
  for (const child of node.children) {
    appendNavigationNode(child, depth + 1, expandedIds, append);
  }
}

function appendCurrentIcebergNavigationNode(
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
  // The route lane's window counts only when it IS this node's window. Matching
  // on kind alone let an Editor sitting at offset 200 mark the node's own
  // offset-0 request retained, so the Outline never fetched the rows it draws.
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
    appendCurrentIcebergNavigationNode(
      child,
      depth + 1,
      expandedIds,
      append,
      session,
    );
  }
}

function appendCurrentDeltaNavigationNode(node: InspectionNavigationNode, depth: number, expandedIds: ReadonlySet<string>, append: (id: string, label: string, route: InspectionRoute | null, depth: number, expandable: boolean, loadOnExpand?: InspectionOutlineLoad) => void, session: InspectionSessionBinding & { data: DeltaInspectorData }) {
  const request = node.deltaLoadRequest;
  const retained = request ? session.data.outlinePages[deltaPageKey(request)] !== undefined : true;
  const expandable = node.children.length > 0 || request !== undefined;
  append(node.id, node.label, node.route, depth, expandable, request && !retained ? { kind: "deltaAccount", request } : undefined);
  if (!expandable || !expandedIds.has(node.id)) return;
  for (const child of node.children) appendCurrentDeltaNavigationNode(child, depth + 1, expandedIds, append, session);
}
function appendCurrentHudiNode(node:InspectionNavigationNode,depth:number,expanded:ReadonlySet<string>,append:(id:string,label:string,route:InspectionRoute|null,depth:number,expandable:boolean,load?:InspectionOutlineLoad)=>void,session:InspectionSessionBinding&{data:HudiInspectorData}){const request=node.hudiLoadRequest,retained=request?session.data.outlinePages[hudiPageKey(request)]!==undefined:true,expandable=node.children.length>0||request!==undefined;append(node.id,node.label,node.route,depth,expandable,request&&!retained?{kind:"hudiAccount",request}:undefined);if(expandable&&expanded.has(node.id))for(const child of node.children)appendCurrentHudiNode(child,depth+1,expanded,append,session)}
