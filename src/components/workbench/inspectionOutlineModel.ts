import type {
  IcebergInspectorData,
  IcebergPageRequest,
  DeltaInspectorData,
  DeltaPageRequest,
  HudiInspectorData,HudiPageRequest,
  PaimonDataFileIdentityItem,
  InspectionRoute,
  InspectionSessionBinding,
  PaimonAccountPage,
  PaimonAccountPageRequest,
  PaimonInspectorData,
  PaimonOutlineDataFileProjection,
  PaimonOutlineDataFileRoute,
  PaimonOutlineStructureRequest,
  PaimonManifestEntry,
  PaimonSessionProjection,
  PaimonTableRoute,
  ParquetInspectorData,
  ParquetFileRoute,
  ParquetLevels,
  SchemaField,
} from "../../types";
import {
  inspectionRouteKey,
  paimonRoute,
  paimonRoutePage,
  parquetRoute,
  parquetRoutePage,
} from "../../workbench/inspectionRoute";
import { parquetPageCollectionKey } from "../../workbench/previewScope";
import {
} from "../../workbench/inspectionPaging";
import {
  hasParquetColumnPathRange,
  mergeParquetColumnPaths,
  parquetColumnPath,
} from "../../workbench/parquetColumnPaths";
import {
  paimonAccountPageLimit,
  samePaimonAccountPageRequest,
} from "../../workbench/paimonCurrentRevisionState";
import { icebergPageKey } from "../../workbench/icebergRevisionState";
import { deltaPageKey } from "../../workbench/deltaRevisionState";
import{hudiPageKey}from"../../workbench/hudiRevisionState";
import { paimonOutlineDataFileRoute } from "../../workbench/paimonOutlineStructureState";
import { deltaStableAncestorIds } from "../delta/deltaInformationArchitecture";
import { hudiStableAncestorIds } from "../hudi/hudiInformationArchitecture";
import { icebergStableAncestorIds } from "../iceberg/icebergInformationArchitecture";
import {
  paimonDataFileRevealAncestorIds,
  paimonDataFileRevealItemId,
  paimonStableAncestorIds,
} from "../paimon/paimonInformationArchitecture";
import {
  projectInspectionNavigation,
  type InspectionNavigationLabels,
  type InspectionNavigationNode,
} from "./inspectionNavigationModel";
import {
  appendPaimonAvroOutline,
  appendPaimonOrcOutline,
  appendStandaloneAvroOutline,
  appendStandaloneOrcOutline,
} from "./paimonOutlineStructureModel";
import { structureWindowRows } from "../../workbench/inspectionPaging";
import {
  boundedRangeSpan,
  windowOffsetFor,
  OUTLINE_DIRECT_CHILD_LIMIT as DIRECT_CHILD_LIMIT,
} from "../../shared/paging";
import {
  bundledFormatFrontends,
  type AdmittedFormatFunctions,
  type FormatFunctionId,
  type ManagedFormatTargetKind,
} from "../../formats/frontend";

/**
 * Row Groups list fewer direct children than anything else, because a Row Group
 * node carries a whole column tree under it and five hundred of those is a
 * scroll, not a list.
 */
const ROW_GROUP_DIRECT_CHILD_LIMIT = 100;

type LegacyPaimonDataFileRoute = Extract<PaimonTableRoute, { page: "data-file" }> & {
  manifest: string;
  entry: number;
};

function isLegacyPaimonDataFileRoute(
  page: PaimonTableRoute | null | undefined,
): page is LegacyPaimonDataFileRoute {
  return page?.page === "data-file"
    && typeof page.manifest === "string"
    && typeof page.entry === "number";
}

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
  admittedFormatFunctions: AdmittedFormatFunctions = bundledFormatFrontends,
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
    for (const node of projectInspectionNavigation(session, labels, admittedFormatFunctions)) {
      appendNavigationNode(node, 0, expandedIds, append);
    }
    return rows;
  }

  if (session.data.targetKind === "orcFile") {
    // The file node, then ORC's own address tree under it — the same tree a
    // Paimon-owned child gets. This used to project the navigation trace
    // instead, so Stripes listed nothing until a table drill had already put
    // the Route inside a Stripe: the outline could only show where the reader
    // had been, never where they could go.
    for (const node of projectInspectionNavigation(session, labels, admittedFormatFunctions)) {
      if (node.id !== "file") {
        appendNavigationNode(node, 0, expandedIds, append);
        continue;
      }
      append(node.id, node.label, node.route, 0, true);
      if (!expandedIds.has(node.id)) continue;
      appendStandaloneOrcOutline({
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
  if (session.data.targetKind === "avroFile") {
    // See the ORC branch above: the tree belongs to the format, not to the tab
    // the file happened to be opened from.
    for (const node of projectInspectionNavigation(session, labels, admittedFormatFunctions)) {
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
    for (const node of projectInspectionNavigation(session, labels, admittedFormatFunctions)) {
      appendNavigationNode(node, 0, expandedIds, append);
    }
    return rows;
  }

  if (session.data.targetKind === "icebergTable") {
    for (const node of projectInspectionNavigation(session, labels, admittedFormatFunctions)) {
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
  if (session.data.targetKind === "deltaTable") {
    for (const node of projectInspectionNavigation(session, labels, admittedFormatFunctions)) appendCurrentDeltaNavigationNode(node, 0, expandedIds, append, { ...session, data: session.data });
    return rows;
  }
  if(session.data.targetKind==="hudiTable"){for(const node of projectInspectionNavigation(session,labels,admittedFormatFunctions))appendCurrentHudiNode(node,0,expandedIds,append,{...session,data:session.data});return rows}

  if (session.data.targetKind === "paimonTable") {
    const projection = session.data.sessionProjection;
    for (const node of projectInspectionNavigation(session, labels, admittedFormatFunctions)) {
      appendCurrentPaimonNavigationNode(
        node,
        0,
        expandedIds,
        append,
        { ...session, data: session.data },
        labels,
        currentKey,
        rows,
      );
    }
    return admitManagedOutlineRows(
      rows,
      { ...session, data: session.data },
      admittedFormatFunctions,
    );
  }

  if (session.data.targetKind !== "parquetFile") return rows;

  const overview = session.data.overview;
  const projection = standaloneParquetProjection(
    session.data,
    session.ui.busy === "pages",
    session.outline,
  );
  const fileRoute: InspectionRoute = {
    root: "file",
    file: parquetRoute({ page: "overview" }),
  };
  append("file", labels.fileOverview, fileRoute, 0, true);
  if (expandedIds.has("file")) {
    const schemaRoute: InspectionRoute = {
      root: "file",
      file: parquetRoute({ page: "schema" }),
    };
    const schema = overview?.schema ?? [];
    append("schema", labels.schema, schemaRoute, 1, schema.length > 0);
    if (expandedIds.has("schema")) {
      appendSchemaCollection(schema, 2, expandedIds, currentKey, rows, labels);
    }

    const rowGroupCount = overview?.rowGroupCount
      ?? session.data.rowGroupTotal;
    const rowGroupsRoute: InspectionRoute = {
      root: "file",
      file: parquetRoute({ page: "row-groups" }),
    };
    append("row-groups", labels.rowGroups, rowGroupsRoute, 1, rowGroupCount > 0);
    if (expandedIds.has("row-groups")) {
      appendAddressCollection({
        kind: "row-group",
        total: rowGroupCount,
        depth: 2,
        expandedIds,
        rows,
        labels,
        projection,
        currentKey,
      });
    }
  }
  // The standalone Parquet branch composes its own rows rather than walking the
  // navigation model, so the two roots beside the file are appended here.
  append("revision", labels.revision, { root: "revision" }, 0, false);
  append("query", labels.query, { root: "query" }, 0, false);
  return admitManagedOutlineRows(rows, session, admittedFormatFunctions);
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
  admittedFormatFunctions: AdmittedFormatFunctions,
): readonly InspectionOutlineRow[] {
  const targetKind = session.data.targetKind;
  if (targetKind !== "parquetFile" && targetKind !== "paimonTable") return rows;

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
      admittedFormatFunctions,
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
        admittedFormatFunctions,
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
      admittedFormatFunctions,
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
  admittedFormatFunctions: AdmittedFormatFunctions,
): boolean {
  if (route === null || route.root === "revision" || route.root === "run") return true;
  if (route.root === "query") {
    const action = admittedFormatFunctions.projectQuery(targetKind);
    return action.kind === "function" && action.decision === "available";
  }
  return admittedFormatFunctions.projectRoute(route.file).required.decision === "available";
}

function formatFunctionIsAvailable(
  functionId: FormatFunctionId,
  admittedFormatFunctions: AdmittedFormatFunctions,
): boolean {
  return admittedFormatFunctions.decision(functionId).decision === "available";
}

function outlineLoadIsAvailable(
  load: InspectionOutlineLoad,
  targetKind: ManagedFormatTargetKind,
  admittedFormatFunctions: AdmittedFormatFunctions,
): boolean {
  if (targetKind === "parquetFile") {
    if (load.kind === "parquetColumnChunks") {
      return formatFunctionIsAvailable("parquet.column-chunks", admittedFormatFunctions);
    }
    if (load.kind === "parquetPages") {
      return formatFunctionIsAvailable("parquet.pages", admittedFormatFunctions);
    }
    return true;
  }

  switch (load.kind) {
    case "manifests":
    case "manifestEntries":
      return formatFunctionIsAvailable("paimon.manifests", admittedFormatFunctions);
    case "parquetColumnChunks":
    case "parquetPages":
      return formatFunctionIsAvailable(
        "paimon.child.parquet.structure",
        admittedFormatFunctions,
      );
    case "orcSchema":
    case "orcStripes":
    case "orcColumns":
    case "orcStreams":
      return formatFunctionIsAvailable("paimon.child.orc.structure", admittedFormatFunctions);
    case "paimonAccount": {
      const functionId: FormatFunctionId = (() => {
        switch (load.request.kind) {
          case "manifestOccurrences":
          case "manifestArtifacts":
          case "manifestEntries": return "paimon.manifests";
          case "dataFileIdentities": return "paimon.membership";
          case "partitions":
          case "bucketCoordinates": return "paimon.layout";
          case "changelogEntries": return "paimon.changelog";
          case "indexEntries":
          case "deletionVectors": return "paimon.indexes";
        }
      })();
      return formatFunctionIsAvailable(functionId, admittedFormatFunctions);
    }
    case "paimonStructure": {
      const functionId: FormatFunctionId = (() => {
        switch (load.request.kind) {
          case "parquetRowGroups":
          case "parquetColumnChunks":
          case "parquetPages": return "paimon.child.parquet.structure";
          case "orcSchema":
          case "orcStripes":
          case "orcColumns":
          case "orcStreams": return "paimon.child.orc.structure";
          case "avroSchema":
          case "avroBlocks": return "paimon.child.avro.structure";
        }
      })();
      return formatFunctionIsAvailable(functionId, admittedFormatFunctions);
    }
    case "icebergAccount":
    case "deltaAccount":
    case "hudiAccount":
      return true;
  }
}

function managedRouteAllowsExpansion(
  route: InspectionRoute | null,
  session: InspectionSessionBinding,
  admittedFormatFunctions: AdmittedFormatFunctions,
): boolean {
  if (route?.root !== "file") return true;
  if (route.file.kind === "parquetFile") {
    switch (route.file.page.page) {
      case "overview":
        return formatFunctionIsAvailable("parquet.schema", admittedFormatFunctions)
          || formatFunctionIsAvailable("parquet.row-groups", admittedFormatFunctions);
      case "schema":
      case "schema-field":
        return formatFunctionIsAvailable("parquet.schema", admittedFormatFunctions);
      case "row-groups":
        return formatFunctionIsAvailable("parquet.row-groups", admittedFormatFunctions);
      case "row-group":
        return formatFunctionIsAvailable("parquet.column-chunks", admittedFormatFunctions);
      case "column-chunk":
        return formatFunctionIsAvailable("parquet.pages", admittedFormatFunctions);
      case "page":
        return formatFunctionIsAvailable("parquet.page-introspect", admittedFormatFunctions);
      case "page-stored-payload":
        return false;
    }
  }
  if (route.file.kind !== "paimonTable") return true;
  const page = route.file.page;
  if (page.page !== "data-file") return true;
  if (page.within !== null) {
    if (page.within.page === "page") {
      return formatFunctionIsAvailable(
        "paimon.child.parquet.page-introspect",
        admittedFormatFunctions,
      );
    }
    if (page.within.page === "page-stored-payload") return false;
    return formatFunctionIsAvailable(
      "paimon.child.parquet.structure",
      admittedFormatFunctions,
    );
  }
  if (page.physical?.kind === "orcFile") {
    if (page.physical.page.page === "stream") {
      return formatFunctionIsAvailable(
        "paimon.child.orc.stream-introspect",
        admittedFormatFunctions,
      );
    }
    if (
      page.physical.page.page === "stream-entries"
      || page.physical.page.page === "stream-stored-payload"
    ) return false;
    return formatFunctionIsAvailable(
      "paimon.child.orc.structure",
      admittedFormatFunctions,
    );
  }
  if (page.physical?.kind === "avroFile") {
    if (page.physical.page.page === "block") {
      return formatFunctionIsAvailable(
        "paimon.child.avro.block-detail",
        admittedFormatFunctions,
      );
    }
    if (page.physical.page.page === "block-stored-payload") return false;
    return formatFunctionIsAvailable(
      "paimon.child.avro.structure",
      admittedFormatFunctions,
    );
  }
  const childStructure = paimonChildStructureFunction(session, page);
  return childStructure !== null
    && formatFunctionIsAvailable(childStructure, admittedFormatFunctions);
}

function paimonChildStructureFunction(
  session: InspectionSessionBinding,
  route: Extract<PaimonTableRoute, { page: "data-file" }>,
): FormatFunctionId | null {
  if (session.data.targetKind !== "paimonTable") return null;
  const identityReference = route.dataFileIdentityReference;
  if (identityReference === undefined) return null;
  const pages = [
    session.data.sessionProjection.currentRevisionPage,
    ...Object.values(session.data.sessionProjection.outlineAccountPages),
  ];
  const format = pages.flatMap((page) => (
    page?.kind === "dataFileIdentities" ? page.items : []
  )).find((item) => (
    item.dataFileIdentityReference === identityReference
  ))?.fileFormat;
  if (format === "parquet") return "paimon.child.parquet.structure";
  if (format === "orc") return "paimon.child.orc.structure";
  if (format === "avro") return "paimon.child.avro.structure";
  const retained = session.data.sessionProjection.outlineStructure.files.find((file) => (
    file.dataFile.dataFileIdentityReference === identityReference
  ));
  if (retained?.structure.kind === "parquetFile") return "paimon.child.parquet.structure";
  if (retained?.structure.kind === "orcFile") return "paimon.child.orc.structure";
  if (retained?.structure.kind === "avroFile") return "paimon.child.avro.structure";
  return null;
}

export function inspectionOutlineAncestorIds(
  session: InspectionSessionBinding,
): readonly string[] {
  if (session.tab.kind === "run") {
    return session.route.root === "run" ? ["run"] : [];
  }
  if (session.data.targetKind === "orcFile") {
    if (session.route.root !== "file" || session.route.file.kind !== "orcFile") return [];
    const page = session.route.file.page;
    if (page.page === "overview") return [];
    if (page.page === "schema" || page.page === "stripes") return ["file"];
    // The Outline is a full address tree now, so a Route inside a Stripe opens
    // the whole chain down to it rather than stopping at the listing.
    const ancestors = ["file", "orc-stripes", `orc-stripe:${page.stripe}`];
    if (page.page === "stripe") return ["file", "orc-stripes"];
    if (page.page === "column" || page.page === "stripe-streams") return ancestors;
    const stream = Object.values(session.data.streams)
      .flatMap((window) => window.items)
      .find((candidate) => (
        candidate.stripeOrdinal === page.stripe
        && candidate.streamOrdinal === page.stream
      ));
    if (stream) ancestors.push(`orc-column:${page.stripe}:${stream.columnId}`);
    if (page.page === "stream-stored-payload" || page.page === "stream-entries") {
      ancestors.push(`orc-stream:${page.stripe}:${page.stream}`);
    }
    return ancestors;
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
  if (session.data.targetKind === "icebergTable") {
    if (session.route.root !== "file" || session.route.file.kind !== "icebergTable") return [];
    return icebergStableAncestorIds(session.route.file.page);
  }
  if (session.data.targetKind === "deltaTable") {
    if (session.route.root !== "file" || session.route.file.kind !== "deltaTable") return [];
    return deltaStableAncestorIds(session.route.file.page);
  }
  if (session.data.targetKind === "hudiTable") {
    if (session.route.root !== "file" || session.route.file.kind !== "hudiTable") return [];
    return hudiStableAncestorIds(session.route.file.page);
  }
  if (session.data.targetKind === "paimonTable") {
    if (session.route.root !== "file" || session.route.file.kind !== "paimonTable") {
      return [];
    }
    const page = session.route.file.page;
    const stable = paimonStableAncestorIds(
      page,
      session.data.overview?.snapshotId !== undefined,
    );
    const accountPages = [
      session.data.sessionProjection.currentRevisionPage,
      ...Object.values(session.data.sessionProjection.outlineAccountPages),
    ].filter((candidate): candidate is PaimonAccountPage => candidate != null);
    const occurrences = accountPages.find((candidate) => (
      candidate.kind === "manifestOccurrences" && candidate.parent === null
    ));
    if (page.page === "data-file") {
      const revealPath = page.revealPath ?? { kind: "dataFileMembership" as const };
      const revealAncestors = paimonDataFileRevealAncestorIds(revealPath);
      return currentPaimonDataFileAncestorIds({ ...session, data: session.data }, page, [
        ...stable,
        ...revealAncestors.slice(1),
      ]);
    }
    if (page.page === "manifest" && occurrences?.kind === "manifestOccurrences") {
      const occurrence = occurrences.items.find((item) => (
        item.manifestOccurrenceReference === page.manifestOccurrenceReference
      ));
      return occurrence
        ? [...stable, `manifest-list:${occurrence.role}:${occurrence.declaringManifestList}`]
        : stable;
    }
    if (page.page === "manifest-entry") {
      const entryPage = accountPages.find((candidate) => (
        candidate.kind === "manifestEntries"
        && candidate.items.some((item) => (
          item.manifestEntryReference === page.manifestEntryReference
        ))
      ));
      const entry = entryPage?.kind === "manifestEntries"
        ? entryPage.items.find((item) => (
            item.manifestEntryReference === page.manifestEntryReference
          ))
        : null;
      const occurrence = entry && occurrences?.kind === "manifestOccurrences"
        ? occurrences.items.find((item) => (
            item.manifestArtifactReference === entry.manifestArtifactReference
          ))
        : null;
      return occurrence
        ? [
            ...stable,
            `manifest-list:${occurrence.role}:${occurrence.declaringManifestList}`,
            `account-manifest:${occurrence.manifestOccurrenceReference}`,
            `manifest-artifact-view:${occurrence.manifestOccurrenceReference}:${occurrence.manifestArtifactReference}`,
          ]
        : stable;
    }
    if (page.page === "layout" && (page.partitionReference || page.bucketReference)) {
      return [
        ...stable,
        ...(page.partitionReference && page.bucketReference
          ? [`account-partition:${page.partitionReference}`]
          : []),
      ];
    }
    if (page.page === "deletion-vector") {
      return [...stable, `account-index:${page.indexEntryReference}`];
    }
    return stable;
  }
  if (session.data.targetKind !== "parquetFile") return [];
  if (session.route.root !== "file") return [];
  const page = parquetRoutePage(session.route.file);
  if (!page || page.page === "overview") return [];
  if (page.page === "schema") return ["file"];
  if (page.page === "schema-field") {
    return [
      "file",
      "schema",
      ...(schemaFieldAncestorIds(
        session.data.overview?.schema ?? [],
        page.fieldId,
      ) ?? []),
    ];
  }
  const ancestors = ["file", "row-groups"];
  if (page.page === "row-groups") return ["file"];
  ancestors.push(...addressRangeAncestorIds(
    standaloneParquetProjection(session.data),
    "row-group",
    page.rowGroup,
    session.data.overview?.rowGroupCount ?? 0,
  ));
  if (page.page === "row-group") return ancestors;
  ancestors.push(`row-group:${page.rowGroup}`);
  const columnTotal = session.data.columnChunks[page.rowGroup]?.total
    ?? session.data.overview?.leafColumnCount
    ?? 0;
  ancestors.push(...addressRangeAncestorIds(
    standaloneParquetProjection(session.data),
    "column",
    page.column,
    columnTotal,
    [page.rowGroup],
  ));
  if (page.page === "column-chunk") return ancestors;
  ancestors.push(`column:${page.rowGroup}:${page.column}`);
  const pageTotal = session.data.pages[
    parquetPageCollectionKey(page.rowGroup, page.column)
  ]?.total ?? 0;
  ancestors.push(...addressRangeAncestorIds(
    standaloneParquetProjection(session.data),
    "page",
    page.parquetPage,
    pageTotal,
    [page.rowGroup, page.column],
  ));
  if (page.page === "page-stored-payload") {
    ancestors.push(addressNodeId(
      standaloneParquetProjection(session.data),
      "page",
      page.rowGroup,
      page.column,
      page.parquetPage,
    ));
  }
  return ancestors;
}

function currentPaimonDataFileAncestorIds(
  session: InspectionSessionBinding & { data: PaimonInspectorData },
  page: Extract<PaimonTableRoute, { page: "data-file" }>,
  base: readonly string[],
): readonly string[] {
  const identity = page.dataFileIdentityReference;
  if (!identity) return base;
  const revealPath = page.revealPath ?? { kind: "dataFileMembership" as const };
  const dataFileId = paimonDataFileRevealItemId(revealPath, identity);
  if (!page.within && !page.physical) return base;
  const ancestors = [...base, dataFileId];

  if (page.within) {
    const within = page.within;
    if (
      within.page === "overview"
      || within.page === "schema"
      || within.page === "schema-field"
      || within.page === "row-groups"
    ) return ancestors;
    ancestors.push(`paimon-row-groups:${identity}`);
    const retained = session.data.sessionProjection.outlineStructure.files.find(
      (candidate) => (
        candidate.dataFile.dataFileIdentityReference === identity
        && candidate.structure.kind === "parquetFile"
      ),
    );
    const levels = retained?.structure.kind === "parquetFile"
      && retained.structure.rowGroupPages.length > 0
      ? parquetLevelsFromOutlineStructure(retained.structure)
      : session.data.nested;
    const dataFile = paimonOutlineDataFileRoute({
      root: "file",
      file: paimonRoute(page),
    });
    if (!levels || !dataFile) return ancestors;
    const outline = retained?.structure.kind === "parquetFile"
      ? parquetOutlineWindows(
          retained.structure,
          session.data.sessionProjection,
          dataFile,
        )
      : session.outline;
    const projection = currentPaimonParquetProjection(levels, outline, dataFile);
    ancestors.push(...addressRangeAncestorIds(
      projection,
      "row-group",
      within.rowGroup,
      levels.rowGroupTotal,
    ));
    if (within.page === "row-group") return ancestors;
    ancestors.push(addressNodeId(projection, "row-group", within.rowGroup));
    const columnTotal = levels.columnChunks[within.rowGroup]?.total
      ?? levels.rowGroups.find((group) => group.ordinal === within.rowGroup)?.columns
      ?? 0;
    ancestors.push(...addressRangeAncestorIds(
      projection,
      "column",
      within.column,
      columnTotal,
      [within.rowGroup],
    ));
    if (within.page === "column-chunk") return ancestors;
    ancestors.push(addressNodeId(
      projection,
      "column",
      within.rowGroup,
      within.column,
    ));
    const pages = outline?.pages[
      parquetPageCollectionKey(within.rowGroup, within.column)
    ] ?? levels.pages[parquetPageCollectionKey(within.rowGroup, within.column)];
    ancestors.push(...addressRangeAncestorIds(
      projection,
      "page",
      within.parquetPage,
      pages?.total ?? 0,
      [within.rowGroup, within.column],
    ));
    if (within.page === "page-stored-payload") {
      ancestors.push(addressNodeId(
        projection,
        "page",
        within.rowGroup,
        within.column,
        within.parquetPage,
      ));
    }
    return ancestors;
  }

  const physical = page.physical!;
  if (physical.kind === "avroFile") {
    const physicalPage = physical.page;
    if (physicalPage.page === "header" || physicalPage.page === "schema" || physicalPage.page === "blocks") {
      return ancestors;
    }
    ancestors.push(`paimon-avro-blocks:${identity}`);
    if (physicalPage.page === "block-stored-payload") {
      ancestors.push(`paimon-avro-block:${identity}:${physicalPage.block}`);
    }
    return ancestors;
  }
  const physicalPage = physical.page;
  if (physicalPage.page === "overview" || physicalPage.page === "schema" || physicalPage.page === "stripes") {
    return ancestors;
  }
  ancestors.push(`paimon-orc-stripes:${identity}`);
  if (physicalPage.page === "stripe") return ancestors;
  ancestors.push(`paimon-orc-stripe:${identity}:${physicalPage.stripe}`);
  // A Stripe's Streams listing is a child of the Stripe and names no Stream of
  // its own, so its ancestry stops here beside the Column pages'.
  if (physicalPage.page === "column" || physicalPage.page === "stripe-streams") {
    return ancestors;
  }
  const retained = session.data.sessionProjection.outlineStructure.files.find(
    (candidate) => (
      candidate.dataFile.dataFileIdentityReference === identity
      && candidate.structure.kind === "orcFile"
    ),
  );
  const streams = retained?.structure.kind === "orcFile"
    ? retained.structure.streamPages.flatMap((entry) => entry.page.items)
    : Object.values(session.data.nestedOrc?.streams ?? {}).flatMap((entry) => entry.items);
  const stream = streams.find((candidate) => (
    candidate.stripeOrdinal === physicalPage.stripe
    && candidate.streamOrdinal === physicalPage.stream
  ));
  if (stream) {
    ancestors.push(
      `paimon-orc-column:${identity}:${physicalPage.stripe}:${stream.columnId}`,
    );
  }
  if (
    physicalPage.page === "stream-stored-payload"
    || physicalPage.page === "stream-entries"
  ) {
    ancestors.push(
      `paimon-orc-stream:${identity}:${physicalPage.stripe}:${physicalPage.stream}`,
    );
  }
  return ancestors;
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

function appendCurrentPaimonNavigationNode(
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
  session: InspectionSessionBinding & { data: PaimonInspectorData },
  labels: InspectionNavigationLabels,
  currentKey: string,
  rows: InspectionOutlineRow[],
) {
  const projection = session.data.sessionProjection;
  const request = currentPaimonOutlineRequest(node);
  const retained = request !== null && currentPaimonPageIsRetained(projection, request);
  const dataFile = node.route ? paimonOutlineDataFileRoute(node.route) : null;
  const retainedFile = dataFile
    ? projection.outlineStructure.files.find((candidate) => (
        candidate.dataFile.dataFileIdentityReference
          === dataFile.dataFileIdentityReference
      ))
    : null;
  const structureAvailable = node.dataFileStructure?.availability.status === "available"
    || retainedFile !== null;
  const expandable = dataFile !== null && structureAvailable
    ? true
    : node.children.length > 0 || request !== null;
  append(
    node.id,
    node.label,
    node.route,
    depth,
    expandable,
    request !== null && !retained
      ? { kind: "paimonAccount", request }
      : undefined,
  );
  if (!expandable || !expandedIds.has(node.id)) return;
  if (dataFile && structureAvailable) {
    appendCurrentPaimonDataFileStructure(
      dataFile,
      retainedFile,
      node.dataFileStructure?.format ?? null,
      depth + 1,
      expandedIds,
      session,
      labels,
      currentKey,
      rows,
    );
    return;
  }
  for (const child of node.children) {
    appendCurrentPaimonNavigationNode(
      child,
      depth + 1,
      expandedIds,
      append,
      session,
      labels,
      currentKey,
      rows,
    );
  }
}

function appendCurrentPaimonDataFileStructure(
  dataFile: PaimonOutlineDataFileRoute,
  retainedFile: PaimonOutlineDataFileProjection | null | undefined,
  /**
   * What the file is, which the Route no longer says.
   *
   * Opening a data file lands on the data file, so its Route names no physical
   * page — and the children under it are placed by the file's format rather
   * than by whichever listing the reader last stood in.
   */
  format: PaimonDataFileIdentityItem["fileFormat"] | null,
  depth: number,
  expandedIds: ReadonlySet<string>,
  session: InspectionSessionBinding & { data: PaimonInspectorData },
  labels: InspectionNavigationLabels,
  currentKey: string,
  rows: InspectionOutlineRow[],
) {
  const isCurrent = session.route.root === "file"
    && session.route.file.kind === "paimonTable"
    && session.route.file.page.page === "data-file"
    && session.route.file.page.dataFileIdentityReference
      === dataFile.dataFileIdentityReference;
  const kind = dataFile.physical?.kind
    ?? (format === "orc" ? "orcFile" : format === "avro" ? "avroFile" : null)
    ?? (retainedFile?.structure.kind === "orcFile"
      ? "orcFile"
      : retainedFile?.structure.kind === "avroFile"
        ? "avroFile"
        : null);
  if (kind === "orcFile") {
    const retained = retainedFile?.structure.kind === "orcFile"
      ? retainedFile.structure
      : null;
    appendPaimonOrcOutline({
      dataFile,
      retained,
      current: isCurrent ? session.data.nestedOrc : null,
      depth,
      expandedIds,
      projection: session.data.sessionProjection,
      labels,
      currentKey,
      rows,
    });
    return;
  }
  if (kind === "avroFile") {
    const retained = retainedFile?.structure.kind === "avroFile"
      ? retainedFile.structure
      : null;
    appendPaimonAvroOutline({
      dataFile,
      retained,
      current: isCurrent ? session.data.nestedAvro : null,
      depth,
      expandedIds,
      projection: session.data.sessionProjection,
      labels,
      currentKey,
      rows,
    });
    return;
  }
  const retained = retainedFile?.structure.kind === "parquetFile"
    ? retainedFile.structure
    : null;
  appendCurrentPaimonParquetStructure(
    dataFile,
    mergeCurrentPaimonParquetStructure(
      retained,
      isCurrent ? session.data.nested : null,
      isCurrent ? session.outline : undefined,
    ),
    depth,
    expandedIds,
    session.data.sessionProjection,
    labels,
    currentKey,
    rows,
  );
}

function mergeCurrentPaimonParquetStructure(
  retained: Extract<
    PaimonOutlineDataFileProjection["structure"],
    { kind: "parquetFile" }
  > | null,
  current: ParquetLevels | null,
  outline: InspectionSessionBinding["outline"],
): Extract<
  PaimonOutlineDataFileProjection["structure"],
  { kind: "parquetFile" }
> | null {
  if (!current) return retained;
  const routeStructure = {
    kind: "parquetFile" as const,
    rowGroupPages: [{
      offset: current.rowGroupOffset,
      limit: current.rowGroupLimit,
      total: current.rowGroupTotal,
      items: current.rowGroups,
    }],
    columnChunkPages: Object.entries(current.columnChunks).map(([
      rowGroup,
      page,
    ]) => ({ rowGroup: Number(rowGroup), page })),
    pagePages: [
      ...Object.values(current.pages),
      ...Object.values(outline?.pages ?? {}),
    ],
  };
  return retained
    ? {
        kind: "parquetFile",
        rowGroupPages: [...retained.rowGroupPages, ...routeStructure.rowGroupPages],
        columnChunkPages: [
          ...retained.columnChunkPages,
          ...routeStructure.columnChunkPages,
        ],
        pagePages: [...retained.pagePages, ...routeStructure.pagePages],
      }
    : routeStructure;
}

function appendCurrentPaimonParquetStructure(
  dataFile: PaimonOutlineDataFileRoute,
  structure: Extract<
    PaimonOutlineDataFileProjection["structure"],
    { kind: "parquetFile" }
  > | null,
  depth: number,
  expandedIds: ReadonlySet<string>,
  projection: PaimonSessionProjection,
  labels: InspectionNavigationLabels,
  currentKey: string,
  rows: InspectionOutlineRow[],
) {
  const identity = dataFile.dataFileIdentityReference;
  const id = `paimon-row-groups:${identity}`;
  const route: InspectionRoute = {
    root: "file",
    file: paimonRoute({ ...dataFile, within: { page: "row-groups" }, physical: null }),
  };
  const pages = structure?.rowGroupPages ?? [];
  const pending = findPaimonStructurePending(projection, {
    kind: "parquetRowGroups",
    dataFile,
    offset: 0,
  });
  rows.push({
    id,
    label: labels.rowGroups,
    depth,
    route,
    current: inspectionRouteKey(route) === currentKey,
    expandable: true,
    expanded: expandedIds.has(id),
    loadOnExpand: pages.length === 0 && !pending
      ? {
          kind: "paimonStructure",
          request: { kind: "parquetRowGroups", dataFile, offset: 0 },
        }
      : undefined,
  });
  if (!expandedIds.has(id)) return;
  if (pages.length === 0) {
    if (pending) appendPlaceholder(`${id}:loading`, labels.loading, depth + 1, rows);
    return;
  }
  const levels = parquetLevelsFromOutlineStructure(structure!);
  const outline = parquetOutlineWindows(structure!, projection, dataFile);
  const addressProjection = currentPaimonParquetProjection(
    levels,
    outline,
    dataFile,
  );
  appendAddressCollection({
    kind: "row-group",
    total: levels.rowGroupTotal,
    depth: depth + 1,
    expandedIds,
    rows,
    labels,
    projection: addressProjection,
    currentKey,
  });
}

function findPaimonStructurePending(
  projection: PaimonSessionProjection,
  request: PaimonOutlineStructureRequest,
): boolean {
  return projection.outlineStructure.pending.some((candidate) => (
    samePaimonStructureRequest(candidate, request)
  ));
}

function samePaimonStructureRequest(
  left: PaimonOutlineStructureRequest,
  right: PaimonOutlineStructureRequest,
): boolean {
  if (
    left.kind !== right.kind
    || left.dataFile.dataFileIdentityReference
      !== right.dataFile.dataFileIdentityReference
    || left.dataFile.fileReference !== right.dataFile.fileReference
    || left.offset !== right.offset
  ) return false;
  if (left.kind === "parquetColumnChunks" && right.kind === left.kind) {
    return left.rowGroup === right.rowGroup;
  }
  if (left.kind === "parquetPages" && right.kind === left.kind) {
    return left.rowGroup === right.rowGroup && left.column === right.column;
  }
  if (left.kind === "orcColumns" && right.kind === left.kind) {
    return left.stripe === right.stripe;
  }
  if (left.kind === "orcStreams" && right.kind === left.kind) {
    return left.stripe === right.stripe && left.column === right.column;
  }
  return true;
}

function mergeBoundedItems<T, K extends string | number>(
  pages: readonly { readonly items: readonly T[] }[],
  key: (item: T) => K,
): T[] {
  const items = new Map<K, T>();
  for (const page of pages) {
    for (const item of page.items) items.set(key(item), item);
  }
  return [...items.values()];
}

/**
 * Closed retained-page requests for structural Paimon collections. Disclosure
 * may dispatch these through the Outline lane, but it never derives a source
 * path, mutates the Editor Route, or acquires a live-read reference.
 */
function currentPaimonOutlineRequest(
  node: InspectionNavigationNode,
): PaimonAccountPageRequest | null {
  if (node.loadRequest) return node.loadRequest;
  switch (node.id) {
    case "data-files":
      return {
        kind: "dataFileIdentities",
        parent: null,
        offset: 0,
        limit: paimonAccountPageLimit(),
      };
    case "manifests":
      return {
        kind: "manifestOccurrences",
        parent: null,
        offset: 0,
        limit: paimonAccountPageLimit(),
      };
    case "layout":
      return {
        kind: "partitions",
        parent: null,
        offset: 0,
        limit: paimonAccountPageLimit(),
      };
    case "changelog":
      return {
        kind: "changelogEntries",
        parent: null,
        offset: 0,
        limit: paimonAccountPageLimit(),
      };
    case "indexes":
      return {
        kind: "indexEntries",
        parent: null,
        offset: 0,
        limit: paimonAccountPageLimit(),
      };
  }
  if (
    !node.id.startsWith("account-manifest:")
    && !node.id.startsWith("account-partition:")
    && !node.id.startsWith("account-index:")
  ) return null;
  if (node.route?.root !== "file" || node.route.file.kind !== "paimonTable") {
    return null;
  }
  const page = node.route.file.page;
  return "accountRequest" in page ? page.accountRequest ?? null : null;
}

function currentPaimonPageIsRetained(
  projection: PaimonSessionProjection,
  request: PaimonAccountPageRequest,
): boolean {
  return [
    projection.currentRevisionPage,
    ...Object.values(projection.outlineAccountPages),
  ].some((page) => page !== null && samePaimonAccountPageRequest(
    {
      kind: page.kind,
      parent: page.parent,
      offset: page.offset,
      limit: page.limit,
    },
    request,
  ));
}

function appendPaimonEntries(
  session: InspectionSessionBinding & { data: PaimonInspectorData },
  labels: InspectionNavigationLabels,
  manifest: string,
  total: number,
  currentDataFile: LegacyPaimonDataFileRoute | null,
  depth: number,
  expandedIds: ReadonlySet<string>,
  currentKey: string,
  rows: InspectionOutlineRow[],
) {
  const page = session.data.manifestEntries[manifest];
  const appendEntry = (
    entry: PaimonManifestEntry | LegacyPaimonDataFileRoute,
    itemDepth: number,
  ) => appendPaimonDataFile(
    session,
    labels,
    manifest,
    entry,
    currentDataFile,
    itemDepth,
    expandedIds,
    currentKey,
    rows,
  );
  if (
    page === undefined
    && total > 0
    && total <= structureWindowRows()
    && session.ui.busy === "manifests"
  ) {
    appendPlaceholder(
      `entry-loading:${manifest}`,
      labels.loading,
      depth,
      rows,
    );
  } else if (hasCompleteSingleEntryPage(page)) {
    for (const entry of page.items) appendEntry(entry, depth);
  } else {
    appendPagedOutlineCollection<
      PaimonManifestEntry,
      LegacyPaimonDataFileRoute
    >({
      total,
      pageSize: page?.limit ?? structureWindowRows(),
      loadedOffset: page?.offset,
      loadedItems: page?.items ?? [],
      current: currentDataFile
        && currentDataFile.entry < total
        && !(page === undefined && total <= structureWindowRows())
        ? { ordinal: currentDataFile.entry, item: currentDataFile }
        : undefined,
      currentMatches: (entry, current) => entry.ordinal === current.entry,
      idPrefix: "entry",
      context: [manifest],
      depth,
      expandedIds,
      rows,
      level: "data-file",
      loading: session.ui.busy === "manifests",
      loadingLabel: labels.loading,
      rangeLabel: labels.entryRange,
      load: (offset) => ({ kind: "manifestEntries", manifest, offset }),
      appendItem: appendEntry,
    });
  }
  if (
    currentDataFile
    && (
      total === 0
      || currentDataFile.entry >= total
      || (page === undefined && total <= structureWindowRows())
    )
  ) {
    appendPaimonDataFile(
      session,
      labels,
      manifest,
      currentDataFile,
      currentDataFile,
      depth,
      expandedIds,
      currentKey,
      rows,
    );
  }
}

function appendPaimonDataFile(
  session: InspectionSessionBinding & { data: PaimonInspectorData },
  labels: InspectionNavigationLabels,
  manifest: string,
  entry: PaimonManifestEntry | LegacyPaimonDataFileRoute,
  currentDataFile: LegacyPaimonDataFileRoute | null,
  depth: number,
  expandedIds: ReadonlySet<string>,
  currentKey: string,
  rows: InspectionOutlineRow[],
) {
  const isRoute = "page" in entry;
  const ordinal = isRoute ? entry.entry : entry.ordinal;
  const fileReference = isRoute
    ? entry.fileReference
    : entry.drillIn.status === "available"
      ? entry.drillIn.fileReference
      : null;
  const dataFileIdentityReference = isRoute
    ? entry.dataFileIdentityReference
    : currentDataFile?.entry === ordinal
      ? currentDataFile.dataFileIdentityReference
      : null;
  const dataFile: LegacyPaimonDataFileRoute | null = dataFileIdentityReference
    ? {
        page: "data-file",
        dataFileIdentityReference,
        manifest,
        entry: ordinal,
        fileReference,
        within: null,
      }
    : null;
  const id = dataFileNodeId(manifest, ordinal);
  const isCurrentDataFile = currentDataFile?.entry === ordinal;
  const nested = isCurrentDataFile ? session.data.nested : null;
  // A non-current file has no children in this projection. Selecting its label
  // first binds its nested evidence; only the reprojected current row exposes
  // disclosure/aria-expanded.
  const expandable = nested !== null && dataFile !== null;
  const route: InspectionRoute | null = dataFile
    ? { root: "file", file: paimonRoute(dataFile) }
    : null;
  rows.push({
    id,
    label: isRoute ? labels.dataFile : entry.fileName,
    depth,
    route,
    current: route !== null && inspectionRouteKey(route) === currentKey,
    expandable,
    expanded: expandable && expandedIds.has(id),
    activation: { kind: "dataFile", manifest, entry: ordinal },
  });
  if (expandable && expandedIds.has(id) && nested && dataFile) {
    appendNestedParquet(
      nested,
      dataFile,
      session.ui.busy === "pages",
      session.outline,
      labels,
      depth + 1,
      expandedIds,
      currentKey,
      rows,
    );
  }
}

function appendNestedParquet(
  levels: ParquetLevels,
  dataFile: LegacyPaimonDataFileRoute,
  pagesLoading: boolean,
  outline: InspectionSessionBinding["outline"],
  labels: InspectionNavigationLabels,
  depth: number,
  expandedIds: ReadonlySet<string>,
  currentKey: string,
  rows: InspectionOutlineRow[],
) {
  const projection = nestedParquetProjection(
    levels,
    dataFile,
    pagesLoading,
    outline,
  );
  const id = nestedRowGroupsId(dataFile.manifest, dataFile.entry);
  const route = projection.buildRoute({ page: "row-groups" });
  rows.push({
    id,
    label: labels.rowGroups,
    depth,
    route,
    current: inspectionRouteKey(route) === currentKey,
    expandable: levels.rowGroupTotal > 0,
    expanded: levels.rowGroupTotal > 0 && expandedIds.has(id),
  });
  if (levels.rowGroupTotal > 0 && expandedIds.has(id)) {
    appendAddressCollection({
      kind: "row-group",
      total: levels.rowGroupTotal,
      depth: depth + 1,
      expandedIds,
      rows,
      labels,
      projection,
      currentKey,
    });
  }
}

function appendPlaceholder(
  id: string,
  label: string,
  depth: number,
  rows: InspectionOutlineRow[],
) {
  rows.push({
    id,
    label,
    depth,
    route: null,
    current: false,
    expandable: false,
    expanded: false,
    placeholder: true,
  });
}

function appendPagedOutlineCollection<T, C = T>(options: {
  readonly total: number;
  readonly pageSize: number;
  readonly loadedOffset?: number;
  readonly loadedItems: readonly T[];
  readonly current?: { readonly ordinal: number; readonly item: C };
  readonly currentMatches?: (item: T, current: C) => boolean;
  readonly idPrefix: string;
  readonly context: readonly (string | number)[];
  readonly depth: number;
  readonly expandedIds: ReadonlySet<string>;
  readonly rows: InspectionOutlineRow[];
  readonly level: InspectionOutlineLevel;
  readonly loading: boolean;
  readonly loadingLabel: string;
  readonly rangeLabel: (start: number, end: number) => string;
  readonly load: (offset: number) => InspectionOutlineLoad;
  readonly appendItem: (item: T | C, depth: number) => void;
}) {
  const total = Math.max(0, Math.floor(options.total));
  const pageSize = Number.isSafeInteger(options.pageSize) && options.pageSize > 0
    ? options.pageSize
    : structureWindowRows();
  const pageCount = Math.ceil(total / pageSize);
  const appendPageRange = (startPage: number, endPage: number, depth: number) => {
    const count = endPage - startPage;
    if (count > DIRECT_CHILD_LIMIT) {
      const span = boundedRangeSpan(count);
      for (let pageStart = startPage; pageStart < endPage; pageStart += span) {
        const pageEnd = Math.min(endPage, pageStart + span);
        const ordinalStart = pageStart * pageSize;
        const ordinalEnd = Math.min(total, pageEnd * pageSize) - 1;
        const id = pagedRangeId(
          options.idPrefix,
          options.context,
          ordinalStart,
          ordinalEnd,
        );
        options.rows.push({
          id,
          label: options.rangeLabel(ordinalStart, ordinalEnd),
          depth,
          route: null,
          current: false,
          expandable: true,
          expanded: options.expandedIds.has(id),
          level: options.level,
        });
        if (options.expandedIds.has(id)) {
          appendPageRange(pageStart, pageEnd, depth + 1);
        }
      }
      return;
    }

    for (let pageIndex = startPage; pageIndex < endPage; pageIndex += 1) {
      const offset = pageIndex * pageSize;
      const ordinalEnd = Math.min(total, offset + pageSize) - 1;
      const id = pagedLeafId(
        options.idPrefix,
        options.context,
        offset,
        ordinalEnd,
      );
      const loaded = options.loadedOffset === offset;
      options.rows.push({
        id,
        label: options.rangeLabel(offset, ordinalEnd),
        depth,
        route: null,
        current: false,
        expandable: true,
        expanded: options.expandedIds.has(id),
        loadOnExpand: loaded ? undefined : options.load(offset),
        level: options.level,
      });
      if (!options.expandedIds.has(id)) continue;
      let childCount = 0;
      const retained = loaded
        ? options.loadedItems.slice(0, pageSize)
        : [];
      for (const item of retained) {
        options.appendItem(item, depth + 1);
        childCount += 1;
      }
      const current = options.current;
      const currentInPage = current
        && current.ordinal >= offset
        && current.ordinal <= ordinalEnd;
      const retainedCurrent = currentInPage && options.currentMatches
        ? retained.some((item) => options.currentMatches!(item, current.item))
        : false;
      if (currentInPage && !retainedCurrent) {
        options.appendItem(current.item, depth + 1);
        childCount += 1;
      }
      if (childCount === 0 && options.loading) {
        appendPlaceholder(
          `${id}:loading`,
          options.loadingLabel,
          depth + 1,
          options.rows,
        );
      }
    }
  };
  appendPageRange(0, pageCount, options.depth);
}

function appendBoundedKnownItems<T>(
  items: readonly T[],
  options: {
    readonly idPrefix: string;
    readonly context: readonly (string | number)[];
    readonly depth: number;
    readonly expandedIds: ReadonlySet<string>;
    readonly rows: InspectionOutlineRow[];
    readonly level: InspectionOutlineLevel;
    readonly rangeLabel: (start: number, end: number) => string;
    readonly appendItem: (item: T, index: number, depth: number) => void;
  },
  start = 0,
  end = items.length,
) {
  const count = end - start;
  if (count <= DIRECT_CHILD_LIMIT) {
    for (let index = start; index < end; index += 1) {
      options.appendItem(items[index], index, options.depth);
    }
    return;
  }
  const span = boundedRangeSpan(count);
  for (let rangeStart = start; rangeStart < end; rangeStart += span) {
    const rangeEnd = Math.min(end, rangeStart + span);
    const id = knownRangeId(
      options.idPrefix,
      options.context,
      rangeStart,
      rangeEnd - 1,
    );
    options.rows.push({
      id,
      label: options.rangeLabel(rangeStart, rangeEnd - 1),
      depth: options.depth,
      route: null,
      current: false,
      expandable: true,
      expanded: options.expandedIds.has(id),
      level: options.level,
    });
    if (options.expandedIds.has(id)) {
      appendBoundedKnownItems(items, {
        ...options,
        depth: options.depth + 1,
      }, rangeStart, rangeEnd);
    }
  }
}

function appendSchemaCollection(
  fields: readonly SchemaField[],
  depth: number,
  expandedIds: ReadonlySet<string>,
  currentKey: string,
  rows: InspectionOutlineRow[],
  labels: InspectionNavigationLabels,
  context: readonly string[] = [],
) {
  appendBoundedKnownItems(fields, {
    idPrefix: "schema-range",
    context,
    depth,
    expandedIds,
    rows,
    level: "schema",
    rangeLabel: labels.columnRange,
    appendItem: (field, _index, itemDepth) => {
      const id = `schema-field:${field.id}`;
      const route: InspectionRoute = {
        root: "file",
        file: parquetRoute({ page: "schema-field", fieldId: field.id }),
      };
      const expandable = Boolean(field.children?.length);
      rows.push({
        id,
        label: field.name,
        depth: itemDepth,
        route,
        current: inspectionRouteKey(route) === currentKey,
        expandable,
        expanded: expandable && expandedIds.has(id),
      });
      if (expandable && expandedIds.has(id)) {
        appendSchemaCollection(
          field.children ?? [],
          itemDepth + 1,
          expandedIds,
          currentKey,
          rows,
          labels,
          [...context, field.id],
        );
      }
    },
  });
}

interface ParquetAddressProjection {
  readonly levels: ParquetLevels;
  readonly outline: InspectionSessionBinding["outline"];
  readonly idPrefix: string;
  readonly idContext: readonly (string | number)[];
  readonly fallbackColumnTotal: number;
  readonly pagesLoading: boolean;
  buildRoute(page: ParquetFileRoute): InspectionRoute;
  loadRowGroups?(offset: number): InspectionOutlineLoad;
  loadColumnChunks(rowGroup: number, offset: number): InspectionOutlineLoad;
  loadPages(rowGroup: number, column: number, offset: number): InspectionOutlineLoad;
}

function standaloneParquetProjection(
  data: ParquetInspectorData,
  pagesLoading = false,
  outline?: InspectionSessionBinding["outline"],
): ParquetAddressProjection {
  return {
    levels: data,
    outline,
    idPrefix: "",
    idContext: [],
    fallbackColumnTotal: data.overview?.leafColumnCount ?? 0,
    pagesLoading,
    buildRoute: (page) => ({ root: "file", file: parquetRoute(page) }),
    loadColumnChunks: (rowGroup, offset) => ({
      kind: "parquetColumnChunks",
      rowGroup,
      offset,
    }),
    loadPages: (rowGroup, column, offset) => ({
      kind: "parquetPages",
      rowGroup,
      column,
      offset,
    }),
  };
}

function nestedParquetProjection(
  levels: ParquetLevels,
  dataFile: LegacyPaimonDataFileRoute,
  pagesLoading = false,
  outline?: InspectionSessionBinding["outline"],
): ParquetAddressProjection {
  const base = { ...dataFile, within: null };
  return {
    levels,
    outline,
    idPrefix: "nested-",
    idContext: [dataFile.manifest, dataFile.entry],
    fallbackColumnTotal: 0,
    pagesLoading,
    buildRoute: (within) => ({
      root: "file",
      file: paimonRoute({ ...base, within }),
    }),
    loadColumnChunks: (rowGroup, offset) => ({
      kind: "parquetColumnChunks",
      rowGroup,
      offset,
    }),
    loadPages: (rowGroup, column, offset) => ({
      kind: "parquetPages",
      rowGroup,
      column,
      offset,
    }),
  };
}

function currentPaimonParquetProjection(
  levels: ParquetLevels,
  outline: InspectionSessionBinding["outline"],
  dataFile: PaimonOutlineDataFileRoute,
): ParquetAddressProjection {
  const base = { ...dataFile, within: null, physical: null };
  return {
    levels,
    outline,
    idPrefix: "paimon-",
    idContext: [dataFile.dataFileIdentityReference],
    fallbackColumnTotal: 0,
    pagesLoading: false,
    buildRoute: (within) => ({
      root: "file",
      file: paimonRoute({ ...base, within }),
    }),
    loadRowGroups: (offset) => ({
      kind: "paimonStructure",
      request: { kind: "parquetRowGroups", dataFile, offset },
    }),
    loadColumnChunks: (rowGroup, offset) => ({
      kind: "paimonStructure",
      request: {
        kind: "parquetColumnChunks",
        dataFile,
        rowGroup,
        offset,
      },
    }),
    loadPages: (rowGroup, column, offset) => ({
      kind: "paimonStructure",
      request: {
        kind: "parquetPages",
        dataFile,
        rowGroup,
        column,
        offset,
      },
    }),
  };
}

function parquetLevelsFromOutlineStructure(
  structure: Extract<
    PaimonOutlineDataFileProjection["structure"],
    { kind: "parquetFile" }
  >,
): ParquetLevels {
  const rowGroups = mergeBoundedItems(
    structure.rowGroupPages,
    (rowGroup) => rowGroup.ordinal,
  ).sort((left, right) => left.ordinal - right.ordinal);
  let columnPaths: Record<number, string> = {};
  const chunksByRowGroup = new Map<number, typeof structure.columnChunkPages>();
  for (const retained of structure.columnChunkPages) {
    columnPaths = mergeParquetColumnPaths(columnPaths, retained.page);
    const pages = chunksByRowGroup.get(retained.rowGroup) ?? [];
    chunksByRowGroup.set(retained.rowGroup, [...pages, retained]);
  }
  const columnChunks = Object.fromEntries([...chunksByRowGroup].map(([
    rowGroup,
    retained,
  ]) => {
    const items = mergeBoundedItems(
      retained.map((entry) => entry.page),
      (column) => column.ordinal,
    ).sort((left, right) => left.ordinal - right.ordinal);
    const first = retained[0]!.page;
    return [rowGroup, {
      status: first.status,
      offset: Math.min(...retained.map((entry) => entry.page.offset)),
      limit: first.limit,
      total: first.total,
      items,
    }];
  }));
  return {
    rowGroups,
    rowGroupOffset: Math.min(...structure.rowGroupPages.map((page) => page.offset)),
    rowGroupLimit: structure.rowGroupPages[0]?.limit ?? structureWindowRows(),
    rowGroupTotal: structure.rowGroupPages[0]?.total ?? rowGroups.length,
    columnPaths,
    columnChunks,
    pages: {},
  };
}

function parquetOutlineWindows(
  structure: Extract<
    PaimonOutlineDataFileProjection["structure"],
    { kind: "parquetFile" }
  >,
  projection: PaimonSessionProjection,
  dataFile: PaimonOutlineDataFileRoute,
): NonNullable<InspectionSessionBinding["outline"]> {
  const byColumn = new Map<string, typeof structure.pagePages>();
  for (const page of structure.pagePages) {
    const key = parquetPageCollectionKey(page.rowGroup, page.column);
    byColumn.set(key, [...(byColumn.get(key) ?? []), page]);
  }
  const pages = Object.fromEntries([...byColumn].map(([key, retained]) => {
    const first = retained[0]!;
    return [key, {
      ...first,
      offset: Math.min(...retained.map((page) => page.offset)),
      items: mergeBoundedItems(retained, (page) => page.ordinal)
        .sort((left, right) => left.ordinal - right.ordinal),
      warnings: [...new Set(retained.flatMap((page) => page.warnings))],
    }];
  }));
  const pendingColumn = projection.outlineStructure.pending.find((request) => (
    request.kind === "parquetColumnChunks"
    && request.dataFile.dataFileIdentityReference
      === dataFile.dataFileIdentityReference
  ));
  const pendingPage = projection.outlineStructure.pending.find((request) => (
    request.kind === "parquetPages"
    && request.dataFile.dataFileIdentityReference
      === dataFile.dataFileIdentityReference
  ));
  return {
    pages,
    pendingColumn: pendingColumn?.kind === "parquetColumnChunks"
      ? { rowGroup: pendingColumn.rowGroup, offset: pendingColumn.offset }
      : null,
    pendingPage: pendingPage?.kind === "parquetPages"
      ? {
          rowGroup: pendingPage.rowGroup,
          column: pendingPage.column,
          offset: pendingPage.offset,
        }
      : null,
  };
}

function columnPathLoad(
  projection: ParquetAddressProjection,
  rowGroup: number,
  start: number,
  end: number,
): InspectionOutlineLoad | undefined {
  if (
    end <= start
    || end - start > structureWindowRows()
    || hasParquetColumnPathRange(projection.levels, rowGroup, start, end)
  ) return undefined;
  const pending = projection.outline?.pendingColumn;
  if (pending?.offset === start) {
    return undefined;
  }
  return projection.loadColumnChunks(rowGroup, start);
}

function appendAddressCollection({
  kind,
  total,
  start = 0,
  end = total,
  depth,
  expandedIds,
  rows,
  labels,
  projection,
  currentKey,
  rowGroup,
}: {
  kind: "row-group" | "column" | "page";
  total: number;
  start?: number;
  end?: number;
  depth: number;
  expandedIds: ReadonlySet<string>;
  rows: InspectionOutlineRow[];
  labels: InspectionNavigationLabels;
  projection: ParquetAddressProjection;
  currentKey: string;
  rowGroup?: number;
}) {
  const count = Math.max(0, end - start);
  const directChildLimit = kind === "row-group"
    ? ROW_GROUP_DIRECT_CHILD_LIMIT
    : kind === "column"
      ? structureWindowRows()
      : DIRECT_CHILD_LIMIT;
  if (count > directChildLimit) {
    const span = boundedRangeSpan(count, directChildLimit);
    for (let rangeStart = start; rangeStart < end; rangeStart += span) {
      const rangeEnd = Math.min(end, rangeStart + span);
      const id = addressRangeIdForProjection(
        projection,
        kind,
        rangeStart,
        rangeEnd - 1,
        rowGroup === undefined ? [] : [rowGroup],
      );
      const label = rangeLabel(labels, kind, rangeStart, rangeEnd - 1);
      rows.push({
        id,
        label,
        depth,
        route: null,
        current: false,
        expandable: true,
        expanded: expandedIds.has(id),
        level: addressLevel(kind),
        loadOnExpand: kind === "column" && rowGroup !== undefined
          ? columnPathLoad(
              projection,
              rowGroup,
              rangeStart,
              rangeEnd,
            )
          : undefined,
      });
      if (expandedIds.has(id)) {
        appendAddressCollection({
          kind,
          total,
          start: rangeStart,
          end: rangeEnd,
          depth: depth + 1,
          expandedIds,
          rows,
          labels,
          projection,
          currentKey,
          rowGroup,
        });
      }
    }
    return;
  }

  for (let ordinal = start; ordinal < end; ordinal += 1) {
    if (kind === "row-group") {
      appendRowGroup(ordinal, depth, expandedIds, rows, labels, projection, currentKey);
    } else if (kind === "column") {
      if (rowGroup !== undefined) {
        appendColumn(
          rowGroup,
          ordinal,
          depth,
          expandedIds,
          rows,
          labels,
          projection,
          currentKey,
        );
      }
    }
  }
}

function appendRowGroup(
  ordinal: number,
  depth: number,
  expandedIds: ReadonlySet<string>,
  rows: InspectionOutlineRow[],
  labels: InspectionNavigationLabels,
  projection: ParquetAddressProjection,
  currentKey: string,
) {
  const id = addressNodeId(projection, "row-group", ordinal);
  const route = projection.buildRoute({ page: "row-group", rowGroup: ordinal });
  const retainedRowGroup = projection.levels.rowGroups.find(
    (group) => group.ordinal === ordinal,
  );
  const total = projection.levels.columnChunks[ordinal]?.total
    ?? retainedRowGroup?.columns
    ?? projection.fallbackColumnTotal
    ?? 0;
  const rowGroupLoad = !retainedRowGroup && projection.loadRowGroups
    ? projection.loadRowGroups(windowOffsetFor(ordinal, structureWindowRows()))
    : undefined;
  const expandable = total > 0 || rowGroupLoad !== undefined;
  const expanded = expandable && expandedIds.has(id);
  rows.push({
    id,
    label: labels.rowGroup(ordinal),
    depth,
    route,
    current: inspectionRouteKey(route) === currentKey,
    expandable,
    expanded,
    loadOnExpand: rowGroupLoad
      ?? (expandable && total <= structureWindowRows()
        ? columnPathLoad(projection, ordinal, 0, total)
        : undefined),
  });
  if (!expanded || rowGroupLoad) return;
  appendAddressCollection({
    kind: "column",
    total,
    depth: depth + 1,
    expandedIds,
    rows,
    labels,
    projection,
    currentKey,
    rowGroup: ordinal,
  });
}

function appendColumn(
  rowGroup: number,
  ordinal: number,
  depth: number,
  expandedIds: ReadonlySet<string>,
  rows: InspectionOutlineRow[],
  labels: InspectionNavigationLabels,
  projection: ParquetAddressProjection,
  currentKey: string,
) {
  const id = addressNodeId(projection, "column", rowGroup, ordinal);
  const path = parquetColumnPath(projection.levels, rowGroup, ordinal);
  const route = projection.buildRoute({
    page: "column-chunk",
    rowGroup,
    column: ordinal,
  });
  const columnKey = inspectionRouteKey(route);
  const isAddressedColumn = currentKey === columnKey
    || currentKey.startsWith(`${columnKey}/pages/`);
  const pageKey = parquetPageCollectionKey(rowGroup, ordinal);
  const routePage = isAddressedColumn
    ? projection.levels.pages[pageKey]
    : undefined;
  const page = routePage ?? projection.outline?.pages[pageKey];
  const routeLoading = isAddressedColumn && projection.pagesLoading;
  const outlinePending = projection.outline?.pendingPage;
  const outlineLoading = Boolean(
    outlinePending?.rowGroup === rowGroup
      && outlinePending.column === ordinal,
  );
  // Every physical Column address can disclose Pages. A retained bounded page
  // or the exact in-flight request keeps it visibly open; if the cache evicts
  // the page, the row falls back to collapsed and can be loaded again.
  const expandable = page?.total !== 0;
  const expanded = expandable
    && expandedIds.has(id)
    && (page !== undefined || routeLoading || outlineLoading);
  const loadOnExpand = expandable
    && page === undefined
    && !routeLoading
    && !outlineLoading
    ? projection.loadPages(rowGroup, ordinal, 0)
    : undefined;
  rows.push({
    id,
    label: path
      ? `${labels.columnChunk(ordinal)} · ${path}`
      : labels.columnChunk(ordinal),
    depth,
    route,
    current: inspectionRouteKey(route) === currentKey,
    expandable,
    expanded,
    loadOnExpand,
  });
  if (!expanded) return;
  if (!page) {
    rows.push({
      id: `page-loading:${rowGroup}:${ordinal}`,
      label: labels.loading,
      depth: depth + 1,
      route: null,
      current: false,
      expandable: false,
      expanded: false,
      placeholder: true,
    });
    return;
  }
  appendPageCollection(page.total, rowGroup, ordinal, depth + 1, expandedIds, rows, labels, projection, currentKey);
}

function appendPageCollection(
  total: number,
  rowGroup: number,
  column: number,
  depth: number,
  expandedIds: ReadonlySet<string>,
  rows: InspectionOutlineRow[],
  labels: InspectionNavigationLabels,
  projection: ParquetAddressProjection,
  currentKey: string,
) {
  if (total > DIRECT_CHILD_LIMIT) {
    const span = boundedRangeSpan(total);
    for (let start = 0; start < total; start += span) {
      const end = Math.min(total, start + span);
      const id = addressRangeIdForProjection(
        projection,
        "page",
        start,
        end - 1,
        [rowGroup, column],
      );
      rows.push({
        id,
        label: labels.pageRange(start, end - 1),
        depth,
        route: null,
        current: false,
        expandable: true,
        expanded: expandedIds.has(id),
        level: "page",
      });
      if (expandedIds.has(id)) {
        if (end - start > DIRECT_CHILD_LIMIT) {
          appendPageRange(
            start,
            end,
            rowGroup,
            column,
            depth + 1,
            expandedIds,
            rows,
            labels,
            projection,
            currentKey,
          );
        } else {
          appendPages(start, end, rowGroup, column, depth + 1, expandedIds, rows, labels, projection, currentKey);
        }
      }
    }
    return;
  }
  appendPages(0, total, rowGroup, column, depth, expandedIds, rows, labels, projection, currentKey);
}

function appendPageRange(
  start: number,
  end: number,
  rowGroup: number,
  column: number,
  depth: number,
  expandedIds: ReadonlySet<string>,
  rows: InspectionOutlineRow[],
  labels: InspectionNavigationLabels,
  projection: ParquetAddressProjection,
  currentKey: string,
) {
  const count = end - start;
  if (count <= DIRECT_CHILD_LIMIT) {
    appendPages(start, end, rowGroup, column, depth, expandedIds, rows, labels, projection, currentKey);
    return;
  }
  const span = boundedRangeSpan(count);
  for (let rangeStart = start; rangeStart < end; rangeStart += span) {
    const rangeEnd = Math.min(end, rangeStart + span);
    const id = addressRangeIdForProjection(
      projection,
      "page",
      rangeStart,
      rangeEnd - 1,
      [rowGroup, column],
    );
    rows.push({
      id,
      label: labels.pageRange(rangeStart, rangeEnd - 1),
      depth,
      route: null,
      current: false,
      expandable: true,
      expanded: expandedIds.has(id),
      level: "page",
    });
    if (expandedIds.has(id)) {
      appendPageRange(
        rangeStart,
        rangeEnd,
        rowGroup,
        column,
        depth + 1,
        expandedIds,
        rows,
        labels,
        projection,
        currentKey,
      );
    }
  }
}

function appendPages(
  start: number,
  end: number,
  rowGroup: number,
  column: number,
  depth: number,
  expandedIds: ReadonlySet<string>,
  rows: InspectionOutlineRow[],
  labels: InspectionNavigationLabels,
  projection: ParquetAddressProjection,
  currentKey: string,
) {
  const pageKey = parquetPageCollectionKey(rowGroup, column);
  const page = projection.levels.pages[pageKey]
    ?? projection.outline?.pages[pageKey];
  for (let ordinal = start; ordinal < end; ordinal += 1) {
    const evidence = page?.items.find((item) => item.ordinal === ordinal);
    const route = projection.buildRoute({
      page: "page",
      rowGroup,
      column,
      parquetPage: ordinal,
    });
    const id = addressNodeId(projection, "page", rowGroup, column, ordinal);
    const expanded = expandedIds.has(id);
    rows.push({
      id,
      label: labels.page(ordinal, evidence?.kind),
      depth,
      route,
      current: inspectionRouteKey(route) === currentKey,
      expandable: true,
      expanded,
    });
    if (expanded) {
      const storedPayloadRoute = projection.buildRoute({
        page: "page-stored-payload",
        rowGroup,
        column,
        parquetPage: ordinal,
      });
      rows.push({
        id: `${id}:stored-payload`,
        label: labels.storedPayload,
        depth: depth + 1,
        route: storedPayloadRoute,
        current: inspectionRouteKey(storedPayloadRoute) === currentKey,
        expandable: false,
        expanded: false,
      });
    }
  }
}

function addressLevel(
  kind: "row-group" | "column" | "page",
): InspectionOutlineLevel {
  if (kind === "row-group") return "row-group";
  // The address space calls the level "column"; the chrome that draws it calls
  // the same level "column-chunk". Translating here keeps the two names from
  // meeting anywhere else.
  if (kind === "column") return "column-chunk";
  return "page";
}

function rangeLabel(
  labels: InspectionNavigationLabels,
  kind: "row-group" | "column" | "page",
  start: number,
  end: number,
): string {
  if (kind === "row-group") return labels.rowGroupRange(start, end);
  if (kind === "column") return labels.columnRange(start, end);
  return labels.pageRange(start, end);
}

function knownRangeId(
  prefix: string,
  context: readonly (string | number)[],
  start: number,
  end: number,
): string {
  return [prefix, ...context, start, end].join(":");
}

function pagedRangeId(
  prefix: string,
  context: readonly (string | number)[],
  start: number,
  end: number,
): string {
  return [`${prefix}-page-range`, ...context, start, end].join(":");
}

function pagedLeafId(
  prefix: string,
  context: readonly (string | number)[],
  start: number,
  end: number,
): string {
  return [`${prefix}-page`, ...context, start, end].join(":");
}

function pagedAncestorIds(
  prefix: string,
  context: readonly (string | number)[],
  ordinal: number,
  total: number,
  pageSize: number,
): string[] {
  if (ordinal < 0 || ordinal >= total || pageSize <= 0) return [];
  const pageCount = Math.ceil(total / pageSize);
  const pageIndex = Math.floor(ordinal / pageSize);
  const ids: string[] = [];
  let scopeStart = 0;
  let scopeEnd = pageCount;
  while (scopeEnd - scopeStart > DIRECT_CHILD_LIMIT) {
    const span = boundedRangeSpan(scopeEnd - scopeStart);
    const startPage = windowOffsetFor(pageIndex, span, scopeStart);
    const endPage = Math.min(scopeEnd, startPage + span);
    ids.push(pagedRangeId(
      prefix,
      context,
      startPage * pageSize,
      Math.min(total, endPage * pageSize) - 1,
    ));
    scopeStart = startPage;
    scopeEnd = endPage;
  }
  const offset = pageIndex * pageSize;
  ids.push(pagedLeafId(
    prefix,
    context,
    offset,
    Math.min(total, offset + pageSize) - 1,
  ));
  return ids;
}

function knownRangeAncestorIds(
  prefix: string,
  context: readonly (string | number)[],
  ordinal: number,
  total: number,
): string[] {
  const ids: string[] = [];
  let scopeStart = 0;
  let scopeEnd = total;
  while (scopeEnd - scopeStart > DIRECT_CHILD_LIMIT) {
    const span = boundedRangeSpan(scopeEnd - scopeStart);
    const start = windowOffsetFor(ordinal, span, scopeStart);
    const end = Math.min(scopeEnd, start + span);
    ids.push(knownRangeId(prefix, context, start, end - 1));
    scopeStart = start;
    scopeEnd = end;
  }
  return ids;
}

function schemaFieldAncestorIds(
  fields: readonly SchemaField[],
  targetId: string,
  context: readonly string[] = [],
): string[] | null {
  for (let index = 0; index < fields.length; index += 1) {
    const field = fields[index];
    const ranges = knownRangeAncestorIds(
      "schema-range",
      context,
      index,
      fields.length,
    );
    // An exact match can legitimately have no range ancestors. Keep `null` as
    // the not-found sentinel so a direct child is not mistaken for a miss.
    if (field.id === targetId) return ranges;
    const child = schemaFieldAncestorIds(
      field.children ?? [],
      targetId,
      [...context, field.id],
    );
    if (child !== null) {
      return [...ranges, `schema-field:${field.id}`, ...child];
    }
  }
  return null;
}

function addressNodeId(
  projection: ParquetAddressProjection,
  kind: "row-group" | "column" | "page",
  ...coordinates: readonly number[]
): string {
  return [
    `${projection.idPrefix}${kind}`,
    ...projection.idContext,
    ...coordinates,
  ].join(":");
}

function addressRangeIdForProjection(
  projection: ParquetAddressProjection,
  kind: "row-group" | "column" | "page",
  start: number,
  end: number,
  context: readonly number[],
): string {
  return [
    `${projection.idPrefix}${kind}-range`,
    ...projection.idContext,
    ...context,
    start,
    end,
  ].join(":");
}

function addressRangeAncestorIds(
  projection: ParquetAddressProjection,
  kind: "row-group" | "column" | "page",
  ordinal: number,
  total: number,
  context: readonly number[] = [],
): string[] {
  if (
    !Number.isSafeInteger(ordinal)
    || ordinal < 0
    || ordinal >= total
  ) return [];
  const ids: string[] = [];
  let scopeStart = 0;
  let scopeEnd = total;
  const directChildLimit = kind === "row-group"
    ? ROW_GROUP_DIRECT_CHILD_LIMIT
    : kind === "column"
      ? structureWindowRows()
      : DIRECT_CHILD_LIMIT;
  while (scopeEnd - scopeStart > directChildLimit) {
    const span = boundedRangeSpan(scopeEnd - scopeStart, directChildLimit);
    const start = windowOffsetFor(ordinal, span, scopeStart);
    const end = Math.min(scopeEnd, start + span);
    ids.push(addressRangeIdForProjection(
      projection,
      kind,
      start,
      end - 1,
      context,
    ));
    scopeStart = start;
    scopeEnd = end;
  }
  return ids;
}
function currentPaimonPage(
  session: InspectionSessionBinding & { data: PaimonInspectorData },
): PaimonTableRoute | null {
  return session.route.root === "file"
    ? paimonRoutePage(session.route.file)
    : null;
}

function hasCompleteSingleManifestPage(
  page: PaimonInspectorData["manifests"],
): boolean {
  return page !== null
    && page.offset === 0
    && page.total <= page.limit
    && page.items.length === page.total;
}

function hasCompleteSingleEntryPage(
  page: PaimonInspectorData["manifestEntries"][string] | undefined,
): boolean {
  return page !== undefined
    && page.offset === 0
    && page.total <= page.limit
    && page.items.length === page.total;
}

function dataFileNodeId(manifest: string, entry: number): string {
  return `data-file:${manifest}:${entry}`;
}

function nestedRowGroupsId(manifest: string, entry: number): string {
  return `nested-row-groups:${manifest}:${entry}`;
}
