import {
  bundledFormatFrontendModule,
  isRequestableCallability,
  type FormatCapabilities,
  type ManagedFormatTargetKind,
} from "../../formats/frontend";
import type {
  DeltaPageRequest,
  HudiPageRequest,
  IcebergPageRequest,
  InspectionRoute,
  InspectionSessionBinding,
  PaimonAccountPageRequest,
  PaimonOutlineStructureRequest
} from "../../types";
import {
  inspectionRouteKey,
} from "../../workbench/inspectionRoute";
import {
  projectInspectionNavigation,
  type InspectionNavigationLabels,
  type InspectionNavigationNode,
} from "./inspectionNavigationModel";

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
  const producer = session.producer ?? session.data.overview?.worker;
  const scoped = producer ? formatCapabilities.forProvider(producer) : formatCapabilities;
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
    for (const node of projectInspectionNavigation(session, labels, scoped)) {
      appendNavigationNode(node, 0, expandedIds, append);
    }
    return rows;
  }

  const moduleRows = scoped.frontendModule(session.data.targetKind)
    .projectOutline?.(session, labels, expandedIds);
  if (moduleRows) {
    return admitManagedOutlineRows(
      [...moduleRows],
      session,
      scoped,
    );
  }
  throw new Error(`Selected ${session.data.targetKind} frontend has no full Outline projection`);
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
  const moduleOwnsOutline = formatCapabilities.frontendModule(targetKind).projectOutline !== undefined;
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
  const moduleDecision = formatCapabilities.frontendModule(targetKind)
    .outlineLoadIsAvailable?.(load, formatCapabilities);
  if (moduleDecision !== undefined) return moduleDecision;
  return true;
}

function managedRouteAllowsExpansion(
  route: InspectionRoute | null,
  session: InspectionSessionBinding,
  formatCapabilities: FormatCapabilities,
): boolean {
  const moduleDecision = formatCapabilities.frontendModule(session.data.targetKind)
    .outlineRouteAllowsExpansion?.(route, formatCapabilities, session);
  if (moduleDecision !== undefined) return moduleDecision;
  return true;
}

export function inspectionOutlineAncestorIds(
  session: InspectionSessionBinding,
): readonly string[] {
  if (session.tab.kind === "run") {
    return session.route.root === "run" ? ["run"] : [];
  }
  const moduleAncestors = bundledFormatFrontendModule(
    session.data.targetKind,
    session.producer ?? session.data.overview?.worker ?? undefined,
  ).outlineAncestorIds?.(session);
  if (moduleAncestors) return moduleAncestors;
  throw new Error(`Selected ${session.data.targetKind} frontend has no Outline ancestor projection`);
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
