import { BUILD_FORMAT_DELTA, BUILD_FORMAT_HUDI, BUILD_FORMAT_ICEBERG, BUILD_FORMAT_PAIMON, BUILD_QUERY } from "../../buildSelection";
import type {
  IcebergPage,
  IcebergPageRequest,
  IcebergFileIdentityItem,
  DeltaPageRequest,
  HudiPageRequest,
  InspectionRoute,
  InspectionSessionBinding,
  PaimonAccountPage,
  PaimonAccountPageRequest,
  PaimonDataFileRevealPath,
  PaimonDataFileIdentityItem,
  PaimonPartitionReference,
  PaimonTableRoute,
  ParquetFileRoute,
  ParquetPage,
  SchemaField,
} from "../../types";
import {
  avroRoute,
  csvRoute,
  inspectionRouteKey,
  icebergRoute,
  deltaRoute,
  hudiRoute,
  orcRoute,
  paimonAccountRequestForRoute,
  paimonRoute,
  parquetRoute,
  parquetRoutePage,
  routeForPaimonBucketCoordinate,
  routeForPaimonDataFileIdentity,
  routeForPaimonDeletionVector,
  routeForPaimonIndexEntry,
  routeForPaimonManifestEntry,
  routeForPaimonManifestOccurrence,
  routeForIcebergFileIdentity,
  routeForIcebergManifestArtifact,
  routeForIcebergManifestEntry,
  routeForIcebergManifestOccurrence,
  routeForIcebergRetainedValue,
} from "../../workbench/inspectionRoute";
import { evidenceWindowRows } from "../../evidenceWindow";
import { parquetPageCollectionKey } from "../../workbench/previewScope";
import { parquetColumnPath } from "../../workbench/parquetColumnPaths";
import { findSchemaTrace } from "../../workbench/schemaTrace";
import {
  formatPaimonPartitionValues,
  paimonAccountPageLimit,
  samePaimonAccountPageRequest,
} from "../../workbench/paimonCurrentRevisionState";
import {
  isStablePaimonNavigationId,
  paimonDataFileRevealPathForRoute,
  paimonDataFileRevealItemId,
  paimonDataFileRevealPathKey,
  PAIMON_VIEW_DESTINATIONS,
  type PaimonStableDestinationId,
  type PaimonStructureViewId,
} from "../paimon/paimonInformationArchitecture";
import {
  icebergOutlineId,
} from "../iceberg/icebergInformationArchitecture";
import { deltaOutlineId } from "../delta/deltaInformationArchitecture";
import { hudiOutlineId } from "../hudi/hudiInformationArchitecture";
import {
  isRequestableCallability,
  type FormatCapabilities,
  type ManagedFormatTargetKind,
} from "../../formats/frontend";

export interface InspectionNavigationLabels {
  ariaLabel: string;
  fileOverview: string;
  schema: string;
  /** A format's own type tree, which is never the Paimon table's bound schema. */
  formatSchema: string;
  rowGroups: string;
  /** What the Session is bound to, and how that binding was computed. */
  revision: string;
  query: string;
  run: string;
  runSummary: string;
  plans: string;
  queryScanAccount: string;
  arrow: string;
  rowGroup(ordinal: number): string;
  rowGroupRange(start: number, end: number): string;
  columnChunk(ordinal: number): string;
  columnRange(start: number, end: number): string;
  page(ordinal: number, kind?: ParquetPage["kind"]): string;
  pageRange(start: number, end: number): string;
  storedPayload: string;
  orcStripes: string;
  orcStripe(ordinal: number): string;
  orcColumn(column: number): string;
  orcStream(stream: number): string;
  loading: string;
  snapshot: string;
  currentRevision: string;
  metadataLineage: string;
  currentState: string;
  capabilities?: string;
  manifests: string;
  manifestList(role: "base" | "delta" | "changelog"): string;
  manifestOccurrence(ordinal: number, manifest: string): string;
  sharedManifestArtifact(manifest: string): string;
  dataFiles: string;
  dataFile: string;
  revealDataFileIdentity(fileName: string): string;
  layout: string;
  partitionIdentity: string;
  unpartitioned: string;
  bucketCoordinate(mode: string, bucket: number): string;
  changelog: string;
  indexes: string;
  deletionVectors: string;
  /**
   * Iceberg's own nouns. Grouped rather than flattened beside Paimon's because
   * a Manifest Occurrence means one thing in each format and the two must not
   * come to share a label by sharing a field name (ADR-0082).
   */
  iceberg: {
    boundSnapshot: string;
    schema: string;
    partitionSpecs: string;
    sortOrders: string;
    manifestOccurrences: string;
    manifestArtifacts: string;
    fileIdentities: string;
    retainedValues: string;
    occurrence(ordinal: string): string;
    entry(ordinal: string): string;
  };
  /** Hudi's own nouns, grouped for the same reason Iceberg's and Delta's are. */
  hudi: {
    boundInstant: string;
    contract: string;
    timeline: string;
    instantMetadata: string;
    partitions: string;
    fileGroups: string;
    fileSlices: string;
    artifacts: string;
    logBlocks: string;
    activeBaseFiles: string;
    operations: string;
    capabilities: string;
    providerInventory: string;
    resourceAccount: string;
    rawValues: string;
  };
  /** Delta's own nouns, grouped for the same reason Iceberg's are. */
  delta: {
    boundVersion: string;
    protocol: string;
    metadata: string;
    capabilities: string;
    logArtifacts: string;
    actionOccurrences: string;
    cdf: string;
    activeFiles: string;
    tombstones: string;
    providerInventory: string;
  };
  avroHeader: string;
  avroBlocks: string;
  avroBlock(ordinal: number): string;
  manifestRange(start: number, end: number): string;
  entryRange(start: number, end: number): string;
}

export interface InspectionNavigationNode {
  id: string;
  label: string;
  route: InspectionRoute | null;
  children: InspectionNavigationNode[];
  /** Closed retained-page request used only when Outline discloses this node. */
  loadRequest?: PaimonAccountPageRequest;
  /** Closed Iceberg account request used only by Outline disclosure. */
  icebergLoadRequest?: IcebergPageRequest;
  deltaLoadRequest?: DeltaPageRequest;
  hudiLoadRequest?:HudiPageRequest;
  /** Format-native child admission carried by a Current Revision identity. */
  dataFileStructure?: {
    format: PaimonDataFileIdentityItem["fileFormat"];
    availability: PaimonDataFileIdentityItem["structureAvailability"];
  };
}

export interface InspectionNavigationItem {
  id: string;
  label: string;
  route: InspectionRoute;
  path: string;
}

export function flattenInspectionNavigation(
  nodes: readonly InspectionNavigationNode[],
): InspectionNavigationItem[] {
  const result: InspectionNavigationItem[] = [];
  const visit = (node: InspectionNavigationNode, ancestors: readonly string[]) => {
    const path = [...ancestors, node.label];
    if (node.route) {
      result.push({ id: node.id, label: node.label, route: node.route, path: path.join(" › ") });
    }
    for (const child of node.children) visit(child, path);
  };
  for (const node of nodes) visit(node, []);
  return result;
}

/** Stable destinations plus the exact active evidence route for Paimon. */
export function projectQuickInspectionNavigation(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
  formatCapabilities: FormatCapabilities,
): InspectionNavigationItem[] {
  const items = flattenInspectionNavigation(projectInspectionNavigation(
    session,
    labels,
    formatCapabilities,
  ));
  if (!BUILD_FORMAT_PAIMON || session.data.targetKind !== "paimonTable") return items;
  const activeRouteKey = inspectionRouteKey(session.route);
  return items.filter((item) => (
    isStablePaimonNavigationId(item.id)
    || inspectionRouteKey(item.route) === activeRouteKey
  ));
}

export function projectInspectionNavigation(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
  formatCapabilities: FormatCapabilities,
): InspectionNavigationNode[] {
  if (session.tab.kind === "run") {
    return [{
      id: "run",
      label: labels.run,
      route: null,
      children: [
        leaf("run:summary", labels.runSummary, { root: "run", page: "summary" }),
        leaf("run:plans", labels.plans, { root: "run", page: "plans" }),
        leaf("run:query-scan-account", labels.queryScanAccount, {
          root: "run",
          page: "query-scan-account",
        }),
        leaf("run:arrow", labels.arrow, { root: "run", page: "arrow" }),
      ],
    }];
  }

  const file = BUILD_FORMAT_PAIMON && session.data.targetKind === "paimonTable"
    ? projectPaimonFile(session, labels)
    : BUILD_FORMAT_ICEBERG && session.data.targetKind === "icebergTable"
      ? projectIcebergFile(session, labels)
    : BUILD_FORMAT_DELTA && session.data.targetKind === "deltaTable"
      ? projectDeltaFile(session, labels)
    : BUILD_FORMAT_HUDI && session.data.targetKind === "hudiTable"
      ? projectHudiFileDeep(session, labels)
    : session.data.targetKind === "orcFile"
      ? projectOrcFile(session, labels)
      : session.data.targetKind === "avroFile"
        ? projectAvroFile(session, labels)
        : session.data.targetKind === "csvFile"
          ? projectCsvFile(labels)
      : projectParquetFile(session, labels);
  const navigation = [
    file,
    // Beside the file rather than under it: the Revision is a fact about the
    // Session's binding, not a level of the target's structure (ADR-0109).
    leaf("revision", labels.revision, { root: "revision" }),
    ...(BUILD_QUERY ? [leaf("query", labels.query, { root: "query" })] : []),
  ];
  return session.data.targetKind === "parquetFile"
    || session.data.targetKind === "paimonTable"
    ? filterManagedFormatNavigation(
        navigation,
        session.data.targetKind,
        formatCapabilities,
        session.tab.presentation.state === "lost",
      )
    : navigation;
}

/**
 * Apply the frozen application capability snapshot after each format has
 * projected its own hierarchy. A missing parent route may still carry
 * independently available descendants, so it becomes a presentation-only
 * container instead of deleting the subtree.
 */
function filterManagedFormatNavigation(
  nodes: readonly InspectionNavigationNode[],
  targetKind: ManagedFormatTargetKind,
  formatCapabilities: FormatCapabilities,
  lost: boolean,
): InspectionNavigationNode[] {
  return nodes.flatMap((node): InspectionNavigationNode[] => {
    const children = filterManagedFormatNavigation(
      node.children,
      targetKind,
      formatCapabilities,
      lost,
    );
    if (node.route === null) {
      // Keep an original display-only leaf: shared Manifest-artifact context
      // and bounded loading markers intentionally have no Route or children.
      // A grouping node whose selected descendants were all removed may go.
      return node.children.length > 0 && children.length === 0
        ? []
        : [{ ...node, children }];
    }
    if (node.route.root === "revision" || node.route.root === "run") {
      return [{ ...node, children }];
    }
    // A lost Session keeps only its Run Tabs navigable (ADR-0145).
    const available = lost
      ? false
      : node.route.root === "query"
      ? (() => {
          const action = formatCapabilities.projectQuery(targetKind);
          return action.kind === "function" && isRequestableCallability(action.callability);
        })()
      : isRequestableCallability(
          formatCapabilities.projectRoute(node.route.file).required.callability,
        );
    if (available) {
      return [{ ...node, children }];
    }
    return children.length === 0
      ? []
      : [{ ...node, route: null, children }];
  });
}
function projectHudiFileDeep(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
): InspectionNavigationNode {
  if (session.data.targetKind !== "hudiTable") return projectParquetFile(session, labels);
  // One window length for every listing (ADR-0078). The old hardcoded 100 made
  // the Outline ask for a window the Evidence setting had already decided.
  const request = (kind: HudiPageRequest["kind"]): HudiPageRequest => ({
    kind,
    parentRef: null,
    offset: 0,
    limit: evidenceWindowRows(),
  });
  const node = (
    id: string,
    label: string,
    page: import("../../types").HudiTableRoute,
    loadRequest?: HudiPageRequest,
    children: InspectionNavigationNode[] = [],
  ): InspectionNavigationNode => ({
    id,
    label,
    route: { root: "file", file: hudiRoute(page) },
    children,
    hudiLoadRequest: loadRequest,
  });
  const activeRequest = request("activeBaseFiles");
  const retained = [session.data.currentPage, ...Object.values(session.data.outlinePages)]
    .filter((page) => page?.kind === "activeBaseFiles")
    .flatMap((page) => page?.items ?? []);
  const activeItems = new Map(retained.flatMap((item) => (
    item.kind === "activeBaseFile" ? [[item.fileRef, item] as const] : []
  )));
  const activeChildren = [...activeItems.values()].map((item) => {
    const route = { page: "active-base-file" as const, fileRef: item.fileRef, fileName: item.relativePath.split("/").pop(), within: null, request: activeRequest };
    const isActive = session.route.root === "file"
      && session.route.file.kind === "hudiTable"
      && session.route.file.page.page === "active-base-file"
      && session.route.file.page.fileRef === item.fileRef;
    const within = isActive
      && session.route.root === "file"
      && session.route.file.kind === "hudiTable"
      && session.route.file.page.page === "active-base-file"
      ? session.route.file.page.within
      : null;
    const rowGroup = within && "rowGroup" in within ? within.rowGroup : null;
    const column = within && "column" in within ? within.column : null;
    const parquetPage = within && "parquetPage" in within ? within.parquetPage : null;
    const rowGroupChildren: InspectionNavigationNode[] = rowGroup === null ? [] : [
      node(
        hudiOutlineId.memberRowGroup(item.fileRef, rowGroup),
        labels.rowGroup(rowGroup),
        { ...route, within: { page: "row-group", rowGroup } },
        undefined,
        column === null ? [] : [
          node(
            hudiOutlineId.memberColumn(item.fileRef, rowGroup, column),
            labels.columnChunk(column),
            { ...route, within: { page: "column-chunk", rowGroup, column } },
            undefined,
            parquetPage === null ? [] : [
              node(
                hudiOutlineId.memberPage(item.fileRef, rowGroup, column, parquetPage),
                labels.page(parquetPage),
                { ...route, within: { page: "page", rowGroup, column, parquetPage } },
                undefined,
                within?.page === "page-stored-payload" ? [
                  node(
                    hudiOutlineId.memberStored(item.fileRef, rowGroup, column, parquetPage),
                    labels.storedPayload,
                    { ...route, within },
                  ),
                ] : [],
              ),
            ],
          ),
        ],
      ),
    ];
    const children = isActive ? [
      node(hudiOutlineId.memberSchema(item.fileRef), labels.formatSchema, { ...route, within: { page: "schema" } }),
      node(
        hudiOutlineId.memberRowGroups(item.fileRef),
        labels.rowGroups,
        { ...route, within: { page: "row-groups" } },
        undefined,
        rowGroupChildren,
      ),
    ] : [];
    return node(hudiOutlineId.baseFile(item.fileRef), item.relativePath, route, undefined, children);
  });
  // A collection whose read is in flight states that, rather than drawing as a
  // node with no children a reader would read as "empty" (ADR-0074).
  const pendingKind = session.data.currentPagePending?.request.kind ?? null;
  const hudiData = session.data;
  // The base file the Route still addresses, re-projected when its window has
  // moved away, so the Outline keeps the parent of the open page (ADR-0074).
  const addressedBaseFile = session.route.root === "file"
    && session.route.file.kind === "hudiTable"
    && session.route.file.page.page === "active-base-file"
    ? session.route.file.page
    : null;
  const ghostBaseFile = (drawn: InspectionNavigationNode[]): InspectionNavigationNode[] => {
    if (!addressedBaseFile) return drawn;
    const id = hudiOutlineId.baseFile(addressedBaseFile.fileRef);
    if (drawn.some((child) => child.id === id)) return drawn;
    return [...drawn, {
      id,
      label: addressedBaseFile.fileName ?? addressedBaseFile.fileRef,
      route: {
        root: "file" as const,
        file: hudiRoute({ ...addressedBaseFile, within: null }),
      },
      children: [],
    }];
  };
  // Every listing lane already fetches its rows; without this they landed in
  // `outlinePages` and were never drawn, so an expanded account read as empty.
  const retainedRows = (kind: HudiPageRequest["kind"]): InspectionNavigationNode[] => {
    const found = [hudiData.currentPage, ...Object.values(hudiData.outlinePages)]
      .find((candidate) => candidate?.kind === kind);
    if (!found) return [];
    const request: HudiPageRequest = {
      kind,
      parentRef: null,
      offset: Number(found.offset),
      limit: evidenceWindowRows(),
    };
    const rows = new Map<string, InspectionNavigationNode>();
    for (const item of found.items) {
      const projected = hudiRowNode(item, request);
      if (projected && !rows.has(projected.id)) rows.set(projected.id, projected);
    }
    return [...rows.values()];
  };
  const childrenOf = (
    kind: HudiPageRequest["kind"],
    id: string,
    nodes: InspectionNavigationNode[],
  ): InspectionNavigationNode[] => (
    nodes.length === 0 && pendingKind === kind
      ? [{ id: hudiOutlineId.loading(id), label: labels.loading, route: null, children: [] }]
      : nodes
  );
  return {
    id: "file",
    // The table the Session is bound to, by the name it was opened under. A
    // generic "File" here names the node after its Route rather than after its
    // subject, which is the one thing the Outline root exists to say.
    label: session.data.overview?.sourceName ?? labels.fileOverview,
    route: { root: "file", file: hudiRoute({ page: "overview" }) },
    children: [
      node("hudi-bound", labels.hudi.boundInstant, { page: "bound-instant" }),
      node("hudi-contract", labels.hudi.contract, { page: "table-contract" }),
      node("hudi-timeline", labels.hudi.timeline, { page: "timeline", request: request("timelineOccurrences") }, request("timelineOccurrences"), childrenOf("timelineOccurrences", "hudi-timeline", retainedRows("timelineOccurrences"))),
      node("hudi-instant", labels.hudi.instantMetadata, { page: "instant-metadata", request: request("instantMetadata") }, request("instantMetadata"), childrenOf("instantMetadata", "hudi-instant", retainedRows("instantMetadata"))),
      node("hudi-partitions", labels.hudi.partitions, { page: "partitions", request: request("partitions") }, request("partitions"), childrenOf("partitions", "hudi-partitions", retainedRows("partitions"))),
      node("hudi-groups", labels.hudi.fileGroups, { page: "file-groups", request: request("fileGroups") }, request("fileGroups"), childrenOf("fileGroups", "hudi-groups", retainedRows("fileGroups"))),
      node("hudi-slices", labels.hudi.fileSlices, { page: "file-slices", request: request("fileSlices") }, request("fileSlices"), childrenOf("fileSlices", "hudi-slices", retainedRows("fileSlices"))),
      node("hudi-artifacts", labels.hudi.artifacts, { page: "artifacts", request: request("artifacts") }, request("artifacts"), childrenOf("artifacts", "hudi-artifacts", retainedRows("artifacts"))),
      node("hudi-blocks", labels.hudi.logBlocks, { page: "log-blocks", request: request("logBlocks") }, request("logBlocks"), childrenOf("logBlocks", "hudi-blocks", retainedRows("logBlocks"))),
      node("hudi-active", labels.hudi.activeBaseFiles, { page: "active-base-files", request: activeRequest }, activeRequest, ghostBaseFile(childrenOf("activeBaseFiles", "hudi-active", activeChildren))),
      node("hudi-operations", labels.hudi.operations, { page: "operations" }),
      node("hudi-capabilities", labels.hudi.capabilities, { page: "capabilities" }),
      node("hudi-inventory", labels.hudi.providerInventory, { page: "provider-inventory" }),
      node("hudi-resource", labels.hudi.resourceAccount, { page: "resource-account" }),
      node("hudi-raw", labels.hudi.rawValues, { page: "raw-values", request: request("rawValues") }, request("rawValues"), childrenOf("rawValues", "hudi-raw", retainedRows("rawValues"))),
    ],
  };
}

/**
 * One retained Hudi row as an Outline node.
 *
 * Rows the reader can address get their own Route; the rest are named but not
 * navigable, because a node whose activation goes nowhere is worse than a node
 * that plainly states it is a reading.
 */
function hudiRowNode(
  item: import("../../types").HudiPageItem,
  request: HudiPageRequest,
): InspectionNavigationNode | null {
  const route = (page: import("../../types").HudiTableRoute): InspectionRoute => ({
    root: "file",
    file: hudiRoute(page),
  });
  switch (item.kind) {
    case "activeBaseFile":
      return {
        id: hudiOutlineId.baseFile(item.fileRef),
        label: item.relativePath,
        route: route({
          page: "active-base-file",
          fileRef: item.fileRef,
          fileName: item.relativePath.split("/").pop(),
          within: null,
          request,
        }),
        children: [],
      };
    case "artifact":
      return {
        id: `hudi-artifact:${item.nodeRef}`,
        label: item.relativePath,
        route: route({ page: "artifact", artifactRef: item.nodeRef, request }),
        children: [],
      };
    case "rawValue":
      return {
        id: `hudi-raw-value:${item.valueRef}`,
        label: item.label,
        route: route({ page: "raw-value", valueRef: item.valueRef, request }),
        children: [],
      };
    case "timelineOccurrence":
      return { id: `hudi-instant:${item.nodeRef}`, label: item.relativePath, route: null, children: [] };
    case "partition":
      return { id: `hudi-partition:${item.nodeRef}`, label: item.path, route: null, children: [] };
    case "fileGroup":
      return { id: `hudi-group:${item.nodeRef}`, label: item.fileId, route: null, children: [] };
    case "fileSlice":
      return {
        id: `hudi-slice:${item.nodeRef}`,
        label: `${item.fileId} · ${item.creationInstant}`,
        route: null,
        children: [],
      };
    case "logBlock":
      return {
        id: `hudi-block:${item.nodeRef}`,
        label: `${item.ordinal} · ${item.blockType}`,
        route: null,
        children: [],
      };
    case "instantMetadata":
      return {
        id: `hudi-instant-metadata:${item.occurrenceRef}`,
        label: item.operationType ?? item.occurrenceRef,
        route: null,
        children: [],
      };
  }
}

function projectDeltaFile(session: InspectionSessionBinding, labels: InspectionNavigationLabels): InspectionNavigationNode {
  if (session.data.targetKind !== "deltaTable" || !session.data.overview) return projectParquetFile(session, labels);
  const sections = session.data.overview.sections;
  // One window length for every listing (ADR-0078). The old hardcoded 100 made
  // the Outline ask for a window the Evidence setting had already decided.
  const request = (parentRef: string): DeltaPageRequest => ({ parentRef, cursor: null, offset: 0, limit: evidenceWindowRows() });
  const node = (id: string, label: string, page: import("../../types").DeltaTableRoute, load?: DeltaPageRequest, children: InspectionNavigationNode[] = []): InspectionNavigationNode => ({ id, label, route: { root: "file", file: deltaRoute(page) }, children, deltaLoadRequest: load });
  const pages = [session.data.currentPage, ...Object.values(session.data.outlinePages)].filter((page) => page !== null);
  const activeRequest = request(sections.activeFiles);
  const cdfRequest = request(sections.actionOccurrences);
  const activeItems = new Map<string, Extract<import("../../types").DeltaPageItem, { kind: "activeFile" }>>();
  const cdfItems = new Map<string, Extract<import("../../types").DeltaPageItem, { kind: "actionOccurrence" }>>();
  for (const page of pages.filter((candidate) => candidate.kind === "activeFiles")) for (const item of page.items) if (item.kind === "activeFile") activeItems.set(item.value.fileReference, item);
  for (const page of pages.filter((candidate) => candidate.kind === "actionOccurrences")) for (const item of page.items) if (item.kind === "actionOccurrence" && item.value.kind === "addCdcFile" && item.value.logicalFileReference) cdfItems.set(item.value.logicalFileReference, item);
  // A collection whose read is in flight states that, rather than drawing as a
  // node with no children a reader would read as "empty" (ADR-0074).
  const pendingParent = session.data.currentPagePending?.request.parentRef ?? null;
  // Every listing lane already fetches its rows; without this they landed in
  // `outlinePages` and were never drawn, so an expanded account read as empty.
  const retainedRows = (parentRef: string): InspectionNavigationNode[] => {
    const kind = parentRef === sections.logArtifacts ? "logArtifacts"
      : parentRef === sections.actionOccurrences ? "actionOccurrences"
      : parentRef === sections.activeFiles ? "activeFiles"
      : parentRef === sections.tombstones ? "tombstones"
      : parentRef === sections.providerInventory ? "providerInventory"
      : null;
    const found = kind ? pages.find((candidate) => candidate.kind === kind) : undefined;
    if (!found) return [];
    const listing: DeltaPageRequest = {
      parentRef,
      cursor: null,
      offset: Number(found.offset),
      limit: evidenceWindowRows(),
    };
    const rows = new Map<string, InspectionNavigationNode>();
    for (const item of found.items) {
      const projected = deltaRowNode(item, listing);
      if (projected && !rows.has(projected.id)) rows.set(projected.id, projected);
    }
    return [...rows.values()];
  };
  const childrenOf = (id: string, parentRef: string, nodes: InspectionNavigationNode[]): InspectionNavigationNode[] => (
    nodes.length === 0 && pendingParent === parentRef
      ? [{ id: deltaOutlineId.loading(id), label: labels.loading, route: null, children: [] }]
      : nodes
  );
  // The member the Route still addresses, re-projected when its window has
  // moved away, so the Outline keeps the parent of the open page (ADR-0074).
  const addressedMember = session.route.root === "file"
    && session.route.file.kind === "deltaTable"
    && (session.route.file.page.page === "active-file" || session.route.file.page.page === "cdf-file")
    ? session.route.file.page
    : null;
  const activeChildren = [...activeItems.values()].map((item) => node(deltaOutlineId.activeFile(item.value.fileReference), item.value.path, { page: "active-file", fileReference: item.value.fileReference, fileName: item.value.path.split("/").pop(), within: null, request: activeRequest }, undefined, deltaMemberChildren(item.value.fileReference, item.value.path, activeRequest, session, labels)));
  const cdfChildren = [...cdfItems.values()].map((item) => node(deltaOutlineId.cdfFile(item.value.logicalFileReference!), item.value.path ?? item.value.logicalFileReference!, { page: "cdf-file", actionRef: item.value.reference, fileReference: item.value.logicalFileReference!, fileName: item.value.path?.split("/").pop(), within: null, request: cdfRequest }, undefined, deltaMemberChildren(item.value.logicalFileReference!, item.value.path ?? item.value.logicalFileReference!, cdfRequest, session, labels, "cdf-file", item.value.reference)));
  const ghostMember = (kind: "active-file" | "cdf-file", drawn: InspectionNavigationNode[]) => {
    if (!addressedMember || addressedMember.page !== kind) return drawn;
    const id = kind === "cdf-file"
      ? deltaOutlineId.cdfFile(addressedMember.fileReference)
      : deltaOutlineId.activeFile(addressedMember.fileReference);
    if (drawn.some((child) => child.id === id)) return drawn;
    return [...drawn, {
      id,
      label: addressedMember.fileName ?? addressedMember.fileReference,
      route: {
        root: "file" as const,
        file: deltaRoute({ ...addressedMember, within: null }),
      },
      children: deltaMemberChildren(
        addressedMember.fileReference,
        addressedMember.fileName ?? addressedMember.fileReference,
        addressedMember.request,
        session,
        labels,
        kind,
        addressedMember.page === "cdf-file" ? addressedMember.actionRef : undefined,
      ),
    }];
  };
  return {
    id: "file",
    // The table the Session is bound to, by the name it was opened under. A
    // generic "File" here names the node after its Route rather than after its
    // subject, which is the one thing the Outline root exists to say.
    label: session.data.overview.sourceName ?? labels.fileOverview,
    route: { root: "file", file: deltaRoute({ page: "overview" }) },
    children: [
      node("delta-bound-version", labels.delta.boundVersion, { page: "bound-version" }),
      node("delta-protocol", labels.delta.protocol, { page: "protocol" }),
      node("delta-metadata", labels.delta.metadata, { page: "metadata" }),
      node("delta-log", labels.delta.logArtifacts, { page: "log-artifacts", request: request(sections.logArtifacts) }, request(sections.logArtifacts), childrenOf("delta-log", sections.logArtifacts, retainedRows(sections.logArtifacts))),
      node("delta-actions", labels.delta.actionOccurrences, { page: "action-occurrences", request: cdfRequest }, cdfRequest, childrenOf("delta-actions", cdfRequest.parentRef, retainedRows(cdfRequest.parentRef))),
      node("delta-cdf", labels.delta.cdf, { page: "cdf", request: cdfRequest }, cdfRequest, ghostMember("cdf-file", childrenOf("delta-cdf", sections.actionOccurrences, cdfChildren))),
      node("delta-active", labels.delta.activeFiles, { page: "active-files", request: activeRequest }, activeRequest, ghostMember("active-file", childrenOf("delta-active", sections.activeFiles, activeChildren))),
      node("delta-tombstones", labels.delta.tombstones, { page: "tombstones", request: request(sections.tombstones) }, request(sections.tombstones), childrenOf("delta-tombstones", sections.tombstones, retainedRows(sections.tombstones))),
      node("delta-capabilities", labels.delta.capabilities, { page: "capabilities" }),
      node("delta-inventory", labels.delta.providerInventory, { page: "provider-inventory", request: request(sections.providerInventory) }, request(sections.providerInventory), childrenOf("delta-inventory", sections.providerInventory, retainedRows(sections.providerInventory))),
    ],
  };
}

/**
 * One retained Delta row as an Outline node. Rows the reader can address get
 * their own Route; the rest are named but not navigable.
 */
function deltaRowNode(
  item: import("../../types").DeltaPageItem,
  request: DeltaPageRequest,
): InspectionNavigationNode | null {
  const route = (page: import("../../types").DeltaTableRoute): InspectionRoute => ({
    root: "file",
    file: deltaRoute(page),
  });
  switch (item.kind) {
    case "activeFile":
      return {
        id: deltaOutlineId.activeFile(item.value.fileReference),
        label: item.value.path,
        route: route({
          page: "active-file",
          fileReference: item.value.fileReference,
          fileName: item.value.path.split("/").pop(),
          within: null,
          request,
        }),
        children: [],
      };
    case "logArtifact":
      return {
        id: `delta-artifact:${item.value.reference}`,
        label: item.value.path,
        route: route({ page: "log-artifact", artifactRef: item.value.reference, request }),
        children: [],
      };
    case "actionOccurrence":
      return {
        id: `delta-action:${item.value.reference}`,
        label: `${item.value.kind} · v${item.value.version}:${item.value.ordinal}`,
        route: route({ page: "action-occurrence", actionRef: item.value.reference, request }),
        children: [],
      };
    case "tombstone":
      return {
        id: `delta-tombstone:${item.value.reference}`,
        label: item.value.path,
        route: route({ page: "tombstone", tombstoneRef: item.value.reference, request }),
        children: [],
      };
    case "providerInventory":
      return {
        id: `delta-inventory-entry:${item.value.reference}`,
        label: item.value.path,
        route: null,
        children: [],
      };
  }
}

function deltaMemberChildren(fileReference: string, path: string, request: DeltaPageRequest, session: InspectionSessionBinding, labels: InspectionNavigationLabels, memberKind: "active-file" | "cdf-file" = "active-file", actionRef?: string): InspectionNavigationNode[] {
  if (session.route.root !== "file" || session.route.file.kind !== "deltaTable" || session.route.file.page.page !== memberKind || session.route.file.page.fileReference !== fileReference) return [];
  const active = session.route.file.page; const current = active.within;
  const route = (within: ParquetFileRoute): InspectionRoute => ({ root: "file", file: deltaRoute(memberKind === "active-file" ? { page: "active-file", fileReference, fileName: path.split("/").pop(), within, request } : { page: "cdf-file", actionRef: actionRef!, fileReference, fileName: path.split("/").pop(), within, request }) });
  const rowGroup = current && "rowGroup" in current ? current.rowGroup : null; const column = current && "column" in current ? current.column : null; const physicalPage = current && "parquetPage" in current ? current.parquetPage : null;
  const rowChildren: InspectionNavigationNode[] = rowGroup === null ? [] : [{ id: deltaOutlineId.memberRowGroup(fileReference, rowGroup), label: labels.rowGroup(rowGroup), route: route({ page: "row-group", rowGroup }), children: column === null ? [] : [{ id: deltaOutlineId.memberColumn(fileReference, rowGroup, column), label: labels.columnChunk(column), route: route({ page: "column-chunk", rowGroup, column }), children: physicalPage === null ? [] : [{ id: deltaOutlineId.memberPage(fileReference, rowGroup, column, physicalPage), label: labels.page(physicalPage), route: route({ page: "page", rowGroup, column, parquetPage: physicalPage }), children: current?.page === "page-stored-payload" ? [{ id: deltaOutlineId.memberStored(fileReference, rowGroup, column, physicalPage), label: labels.storedPayload, route: route(current), children: [] }] : [] }] }] }];
  return [leaf(deltaOutlineId.memberSchema(fileReference), labels.formatSchema, route({ page: "schema" })), { id: deltaOutlineId.memberRowGroups(fileReference), label: labels.rowGroups, route: route({ page: "row-groups" }), children: rowChildren }];
}

function projectIcebergFile(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
): InspectionNavigationNode {
  if (session.data.targetKind !== "icebergTable") return projectParquetFile(session, labels);
  const allPages: IcebergPage[] = [
    session.data.currentPage,
    ...Object.values(session.data.outlinePages),
  ].filter((page): page is IcebergPage => page !== null);
  const request = (
    kind: IcebergPageRequest["kind"],
    parentRef: string | null = null,
  ): IcebergPageRequest => ({ kind, parentRef, offset: 0, limit: evidenceWindowRows() });
  const page = (kind: IcebergPageRequest["kind"], parentRef: string | null = null) => (
    allPages.find((candidate) => candidate.kind === kind && candidate.parentRef === parentRef)
  );
  const requestOf = (candidate: IcebergPage): IcebergPageRequest => ({
    kind: candidate.kind,
    parentRef: candidate.parentRef,
    offset: Number(candidate.offset),
    limit: evidenceWindowRows(),
  });
  // A collection whose read is in flight states that, rather than drawing as a
  // node with no children a reader would read as "empty" (ADR-0074).
  const pendingKind = session.data.currentPagePending?.request.kind ?? null;
  const pendingParent = session.data.currentPagePending?.request.parentRef ?? null;
  const childrenOf = (
    kind: IcebergPageRequest["kind"],
    id: string,
    parentRef: string | null,
    nodes: InspectionNavigationNode[],
  ): InspectionNavigationNode[] => (
    nodes.length === 0 && pendingKind === kind && pendingParent === parentRef
      ? [{
          id: icebergOutlineId.loading(id),
          label: labels.loading,
          route: null,
          children: [],
        }]
      : nodes
  );
  const occurrenceChildren = page("manifestOccurrences")?.items.flatMap((item) => (
    item.kind === "manifestOccurrence"
      ? [{
          id: icebergOutlineId.occurrence(item.occurrenceRef),
          label: labels.iceberg.occurrence(item.ordinal),
          route: routeForIcebergManifestOccurrence(item, requestOf(page("manifestOccurrences")!)),
          children: [],
        }]
      : []
  )) ?? [];
  const artifactChildren = page("manifestArtifacts")?.items.flatMap((item) => (
    item.kind === "manifestArtifact"
      ? [{
          id: icebergOutlineId.artifact(item.manifestRef),
          label: item.manifestLocation.split("/").pop() ?? item.manifestLocation,
          route: routeForIcebergManifestArtifact(item, requestOf(page("manifestArtifacts")!)),
          // Without its own request this node is not even expandable, so the
          // entries under an artifact could never be disclosed from the Outline.
          icebergLoadRequest: request("manifestEntries", item.manifestRef),
          children: childrenOf(
            "manifestEntries",
            icebergOutlineId.artifact(item.manifestRef),
            item.manifestRef,
            page("manifestEntries", item.manifestRef)?.items.flatMap((entry) => (
              entry.kind === "manifestEntry"
                ? [{
                    id: icebergOutlineId.entry(entry.entryRef),
                    label: labels.iceberg.entry(entry.ordinal),
                    route: routeForIcebergManifestEntry(
                      entry,
                      requestOf(page("manifestEntries", item.manifestRef)!),
                    ),
                    children: [],
                  }]
                : []
            )) ?? [],
          ),
        }]
      : []
  )) ?? [];
  // The identity the Route still addresses, re-projected when its window has
  // moved away. Without it the Outline drops the parent of the page the reader
  // is standing on (ADR-0074).
  const addressedIdentity = session.route.root === "file"
    && session.route.file.kind === "icebergTable"
    && session.route.file.page.page === "file-identity"
    ? session.route.file.page
    : null;
  const identityChildren = page("fileIdentities")?.items.flatMap((item) => (
    item.kind === "fileIdentity"
      ? [{
          id: icebergOutlineId.identity(item.fileIdentityRef),
          label: item.location.split("/").pop() ?? item.location,
          route: routeForIcebergFileIdentity(item, requestOf(page("fileIdentities")!)),
          children: icebergMemberNavigation(
            item,
            session,
            requestOf(page("fileIdentities")!),
            labels,
          ),
        }]
      : []
  )) ?? [];
  const identityNodes = addressedIdentity
    && !identityChildren.some(
      (child) => child.id === icebergOutlineId.identity(addressedIdentity.identityRef),
    )
    ? [...identityChildren, {
        id: icebergOutlineId.identity(addressedIdentity.identityRef),
        label: addressedIdentity.fileName ?? addressedIdentity.identityRef,
        route: {
          root: "file" as const,
          file: icebergRoute({ ...addressedIdentity, within: null, physical: null }),
        },
        children: [] as InspectionNavigationNode[],
      }]
    : identityChildren;
  const retainedChildren = page("retainedValues")?.items.flatMap((item) => (
    item.kind === "retainedValue"
      ? [{
          id: icebergOutlineId.retainedValue(item.valueRef),
          label: item.label,
          route: routeForIcebergRetainedValue(item, requestOf(page("retainedValues")!)),
          children: [],
        }]
      : []
  )) ?? [];
  const collection = (
    id: string,
    label: string,
    pageName: "bound-snapshot" | "schema" | "partition-specs" | "sort-orders"
      | "manifest-occurrences" | "manifest-artifacts" | "file-identities",
    loadRequest: IcebergPageRequest,
    children: InspectionNavigationNode[] = [],
  ): InspectionNavigationNode => ({
    id,
    label,
    route: { root: "file", file: icebergRoute({ page: pageName }) },
    children: childrenOf(loadRequest.kind, id, null, children),
    icebergLoadRequest: loadRequest,
  });
  return {
    id: "file",
    // The table the Session is bound to, by the name it was opened under. A
    // generic "File" here names the node after its Route rather than after its
    // subject, which is the one thing the Outline root exists to say.
    label: session.data.overview?.sourceName ?? labels.fileOverview,
    route: { root: "file", file: icebergRoute({ page: "overview" }) },
    children: [
      collection("iceberg-snapshot", labels.iceberg.boundSnapshot, "bound-snapshot", request("snapshotSummary")),
      collection("iceberg-schema", labels.iceberg.schema, "schema", request("schemaFields")),
      collection("iceberg-partition-specs", labels.iceberg.partitionSpecs, "partition-specs", request("partitionSpecs")),
      collection("iceberg-sort-orders", labels.iceberg.sortOrders, "sort-orders", request("sortOrders")),
      collection("iceberg-occurrences", labels.iceberg.manifestOccurrences, "manifest-occurrences", request("manifestOccurrences"), occurrenceChildren),
      collection("iceberg-artifacts", labels.iceberg.manifestArtifacts, "manifest-artifacts", request("manifestArtifacts"), artifactChildren),
      collection("iceberg-files", labels.iceberg.fileIdentities, "file-identities", request("fileIdentities"), identityNodes),
      {
        id: "iceberg-retained-values",
        label: labels.iceberg.retainedValues,
        route: null,
        children: childrenOf("retainedValues", "iceberg-retained-values", null, retainedChildren),
        icebergLoadRequest: request("retainedValues"),
      },
    ],
  };
}

function icebergMemberNavigation(
  item: IcebergFileIdentityItem,
  session: InspectionSessionBinding,
  accountRequest: IcebergPageRequest,
  labels: InspectionNavigationLabels,
): InspectionNavigationNode[] {
  if (
    session.route.root !== "file"
    || session.route.file.kind !== "icebergTable"
    || session.route.file.page.page !== "file-identity"
    || session.route.file.page.identityRef !== item.fileIdentityRef
    || !item.fileRef
  ) return [];
  const active = session.route.file.page;
  const route = (
    within: ParquetFileRoute | null,
    physical: Extract<typeof active, { page: "file-identity" }>["physical"],
  ): InspectionRoute => ({
    root: "file",
    file: icebergRoute({
      page: "file-identity",
      identityRef: item.fileIdentityRef,
      fileRef: item.fileRef,
      fileName: item.location.split("/").pop() ?? item.location,
      fileFormat: item.fileFormat,
      content: item.content,
      within,
      physical,
      accountRequest,
    }),
  });
  if (item.fileFormat === "parquet") {
    const current = active.within;
    const rowGroup = current && "rowGroup" in current ? current.rowGroup : null;
    const column = current && "column" in current ? current.column : null;
    const parquetPage = current && "parquetPage" in current ? current.parquetPage : null;
    const rowGroupChildren: InspectionNavigationNode[] = rowGroup === null ? [] : [{
      id: icebergOutlineId.memberRowGroup(item.fileIdentityRef, rowGroup),
      label: labels.rowGroup(rowGroup),
      route: route({ page: "row-group", rowGroup }, null),
      children: column === null ? [] : [{
        id: icebergOutlineId.memberColumn(item.fileIdentityRef, rowGroup, column),
        label: labels.columnChunk(column),
        route: route({ page: "column-chunk", rowGroup, column }, null),
        children: parquetPage === null ? [] : [{
          id: icebergOutlineId.memberPage(item.fileIdentityRef, rowGroup, column, parquetPage),
          label: labels.page(parquetPage),
          route: route({ page: "page", rowGroup, column, parquetPage }, null),
          children: current?.page === "page-stored-payload" ? [{
            id: icebergOutlineId.memberStored(item.fileIdentityRef, rowGroup, column, parquetPage),
            label: labels.storedPayload,
            route: route(current, null),
            children: [],
          }] : [],
        }],
      }],
    }];
    return [
      leaf(icebergOutlineId.memberSchema(item.fileIdentityRef), labels.formatSchema, route({ page: "schema" }, null)),
      {
        id: icebergOutlineId.memberRowGroups(item.fileIdentityRef),
        label: labels.rowGroups,
        route: route({ page: "row-groups" }, null),
        children: rowGroupChildren,
      },
    ];
  }
  if (item.fileFormat === "orc") {
    const physical = active.physical?.kind === "orcFile" ? active.physical.page : null;
    const stripe = physical && "stripe" in physical ? physical.stripe : null;
    const stream = physical && "stream" in physical ? physical.stream : null;
    return [
      leaf(icebergOutlineId.memberOrcSchema(item.fileIdentityRef), labels.formatSchema, route(null, {
        kind: "orcFile",
        page: { page: "schema" },
      })),
      {
        id: icebergOutlineId.memberOrcStripes(item.fileIdentityRef),
        label: labels.orcStripes,
        route: route(null, { kind: "orcFile", page: { page: "stripes" } }),
        children: stripe === null ? [] : [{
          id: icebergOutlineId.memberOrcStripe(item.fileIdentityRef, stripe),
          label: labels.orcStripe(stripe),
          route: route(null, { kind: "orcFile", page: { page: "stripe", stripe } }),
          children: stream === null ? [] : [{
            id: icebergOutlineId.memberOrcStream(item.fileIdentityRef, stripe, stream),
            label: labels.orcStream(stream),
            route: route(null, { kind: "orcFile", page: { page: "stream", stripe, stream } }),
            children: physical?.page === "stream-stored-payload" ? [{
              id: icebergOutlineId.memberOrcStored(item.fileIdentityRef, stripe, stream),
              label: labels.storedPayload,
              route: route(null, { kind: "orcFile", page: physical }),
              children: [],
            }] : [],
          }],
        }],
      },
    ];
  }
  if (item.fileFormat === "avro") {
    const physical = active.physical?.kind === "avroFile" ? active.physical.page : null;
    const block = physical && "block" in physical ? physical.block : null;
    return [
      leaf(icebergOutlineId.memberAvroHeader(item.fileIdentityRef), labels.avroHeader, route(null, {
        kind: "avroFile", page: { page: "header" },
      })),
      leaf(icebergOutlineId.memberAvroSchema(item.fileIdentityRef), labels.formatSchema, route(null, {
        kind: "avroFile", page: { page: "schema" },
      })),
      {
        id: icebergOutlineId.memberAvroBlocks(item.fileIdentityRef),
        label: labels.avroBlocks,
        route: route(null, { kind: "avroFile", page: { page: "blocks" } }),
        children: block === null ? [] : [{
          id: icebergOutlineId.memberAvroBlock(item.fileIdentityRef, block),
          label: labels.avroBlock(block),
          route: route(null, { kind: "avroFile", page: { page: "block", block } }),
          children: physical?.page === "block-stored-payload" ? [{
            id: icebergOutlineId.memberAvroStored(item.fileIdentityRef, block),
            label: labels.storedPayload,
            route: route(null, { kind: "avroFile", page: physical }),
            children: [],
          }] : [],
        }],
      },
    ];
  }
  return [];
}

function projectCsvFile(labels: InspectionNavigationLabels): InspectionNavigationNode {
  return {
    id: "file",
    label: labels.fileOverview,
    route: { root: "file", file: csvRoute({ page: "overview" }) },
    children: [leaf(
      "csv-contract",
      "Read Contract",
      { root: "file", file: csvRoute({ page: "contract" }) },
    )],
  };
}

function projectAvroFile(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
): InspectionNavigationNode {
  if (session.data.targetKind !== "avroFile") return projectParquetFile(session, labels);
  const page = session.route.root === "file" && session.route.file.kind === "avroFile"
    ? session.route.file.page
    : null;
  const block = page?.page === "block" || page?.page === "block-stored-payload"
    ? page.block
    : null;
  const blockChildren = block === null ? [] : [{
    id: `avro-block:${block}`,
    label: `Block ${block}`,
    route: { root: "file" as const, file: avroRoute({ page: "block", block }) },
    children: page?.page === "block-stored-payload"
      ? [leaf(
          `avro-block-stored:${block}`,
          labels.storedPayload,
          { root: "file", file: avroRoute(page) },
        )]
      : [],
  }];
  return {
    id: "file",
    label: labels.fileOverview,
    route: { root: "file", file: avroRoute({ page: "overview" }) },
    children: [
      leaf("avro-header", "Header", { root: "file", file: avroRoute({ page: "header" }) }),
      leaf("schema", labels.schema, { root: "file", file: avroRoute({ page: "schema" }) }),
      {
        id: "avro-blocks",
        label: "Data Blocks",
        route: { root: "file", file: avroRoute({ page: "blocks" }) },
        children: blockChildren,
      },
    ],
  };
}

function projectOrcFile(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
): InspectionNavigationNode {
  if (session.data.targetKind !== "orcFile") return projectParquetFile(session, labels);
  const page = session.route.root === "file" && session.route.file.kind === "orcFile"
    ? session.route.file.page
    : null;
  const stripeChildren: InspectionNavigationNode[] = [];
  if (page && (page.page === "stripe" || page.page === "column" || page.page === "stream" || page.page === "stream-stored-payload")) {
    const stream = page.page === "stream" || page.page === "stream-stored-payload"
      ? Object.values(session.data.streams)
        .flatMap((window) => window.items)
        .find((item) => (
          item.stripeOrdinal === page.stripe
          && item.streamOrdinal === page.stream
        ))
      : undefined;
    const column = page.page === "column" ? page.column : stream?.columnId;
    const streamChildren = page.page === "stream" || page.page === "stream-stored-payload"
      ? [{
          id: `orc-stream:${page.stripe}:${page.stream}`,
          label: labels.orcStream(page.stream),
          route: {
            root: "file" as const,
            file: orcRoute({ page: "stream", stripe: page.stripe, stream: page.stream }),
          },
          children: page.page === "stream-stored-payload"
            ? [leaf(
                `orc-stream-stored:${page.stripe}:${page.stream}`,
                labels.storedPayload,
                { root: "file", file: orcRoute(page) },
              )]
            : [],
        }]
      : [];
    const columnChildren = column === undefined ? streamChildren : [{
      id: `orc-column:${page.stripe}:${column}`,
      label: labels.orcColumn(column),
      route: {
        root: "file" as const,
        file: orcRoute({ page: "column", stripe: page.stripe, column }),
      },
      children: streamChildren,
    }];
    stripeChildren.push({
      id: `orc-stripe:${page.stripe}`,
      label: labels.orcStripe(page.stripe),
      route: { root: "file", file: orcRoute({ page: "stripe", stripe: page.stripe }) },
      children: columnChildren,
    });
  }
  return {
    id: "file",
    label: labels.fileOverview,
    route: { root: "file", file: orcRoute({ page: "overview" }) },
    children: [
      leaf("schema", labels.schema, { root: "file", file: orcRoute({ page: "schema" }) }),
      {
        id: "orc-stripes",
        label: labels.orcStripes,
        route: { root: "file", file: orcRoute({ page: "stripes" }) },
        children: stripeChildren,
      },
    ],
  };
}

function projectParquetFile(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
): InspectionNavigationNode {
  const route = session.route;
  const filePage = route.root === "file" ? parquetRoutePage(route.file) : null;
  const schemaChildren = currentSchemaTrace(session).map((field) => leaf(
    `schema-field:${field.id}`,
    field.name,
    { root: "file", file: parquetRoute({ page: "schema-field", fieldId: field.id }) },
  ));
  const rowGroup = currentRowGroup(route);
  const rowGroupChildren: InspectionNavigationNode[] = [];
  if (rowGroup !== null) {
    const columnChildren: InspectionNavigationNode[] = [];
    if (
      filePage?.page === "column-chunk"
      || filePage?.page === "page"
      || filePage?.page === "page-stored-payload"
    ) {
      const columnPath = session.data.targetKind === "parquetFile"
        ? parquetColumnPath(session.data, rowGroup, filePage.column)
        : undefined;
      const pageChildren: InspectionNavigationNode[] = filePage.page !== "column-chunk"
        ? [{
            id: `page:${rowGroup}:${filePage.column}:${filePage.parquetPage}`,
            label: labels.page(
              filePage.parquetPage,
              currentParquetPage(session)?.kind,
            ),
            route: {
              root: "file",
              file: parquetRoute({
                page: "page",
                rowGroup,
                column: filePage.column,
                parquetPage: filePage.parquetPage,
              }),
            },
            children: [leaf(
              `page-stored-payload:${rowGroup}:${filePage.column}:${filePage.parquetPage}`,
              labels.storedPayload,
              {
                root: "file",
                file: parquetRoute({
                  page: "page-stored-payload",
                  rowGroup,
                  column: filePage.column,
                  parquetPage: filePage.parquetPage,
                }),
              },
            )],
          }]
        : [];
      columnChildren.push({
        id: `column:${rowGroup}:${filePage.column}`,
        label: columnPath ?? labels.columnChunk(filePage.column),
        route: {
          root: "file",
          file: parquetRoute({
            page: "column-chunk",
            rowGroup,
            column: filePage.column,
          }),
        },
        children: pageChildren,
      });
    }
    rowGroupChildren.push({
      id: `row-group:${rowGroup}`,
      label: labels.rowGroup(rowGroup),
      route: { root: "file", file: parquetRoute({ page: "row-group", rowGroup }) },
      children: columnChildren,
    });
  }

  return {
    id: "file",
    label: labels.fileOverview,
    route: { root: "file", file: parquetRoute({ page: "overview" }) },
    children: [{
      id: "schema",
      label: labels.schema,
      route: { root: "file", file: parquetRoute({ page: "schema" }) },
      children: chain(schemaChildren),
    }, {
      id: "row-groups",
      label: labels.rowGroups,
      route: { root: "file", file: parquetRoute({ page: "row-groups" }) },
      children: rowGroupChildren,
    }],
  };
}

function projectPaimonFile(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
): InspectionNavigationNode {
  if (session.data.targetKind !== "paimonTable") {
    return projectParquetFile(session, labels);
  }
  const route = session.route;
  const page: PaimonTableRoute | null = route.root === "file"
    && route.file.kind === "paimonTable"
    ? route.file.page
    : null;
  const hasSnapshot = session.data.overview?.snapshotId !== undefined;
  const projection = session.data.sessionProjection;
  const accountPages = [
    projection?.currentRevisionPage,
    ...Object.values(projection?.outlineAccountPages ?? {}),
  ].filter((candidate): candidate is PaimonAccountPage => candidate != null);
  const activeDataFileRevealPath: PaimonDataFileRevealPath | null = page?.page === "data-file"
    ? page.revealPath ?? { kind: "dataFileMembership" }
    : null;
  const activeDataFileIdentityReference = page?.page === "data-file"
    ? page.dataFileIdentityReference
    : undefined;
  const pageAccountRequest = page && "accountRequest" in page
    ? page.accountRequest
    : undefined;
  const exactAccountPage = (request: PaimonAccountPageRequest) => (
    accountPages.find((candidate) => samePaimonAccountPageRequest(
      accountRequest(candidate),
      request,
    )) ?? null
  );
  const rootAccountPage = (kind: PaimonAccountPage["kind"]) => (
    exactAccountPage({
      kind,
      parent: null,
      offset: 0,
      limit: paimonAccountPageLimit(),
    })
    ?? accountPages.find((candidate) => (
      candidate.kind === kind && candidate.parent === null
    ))
    ?? null
  );
  const children: InspectionNavigationNode[] = [];
  const destinationNodes = new Map<
    PaimonStableDestinationId,
    InspectionNavigationNode
  >();
  if (hasSnapshot) {
    destinationNodes.set("snapshot", leaf(
      "snapshot",
      labels.snapshot,
      { root: "file", file: paimonRoute({ page: "snapshot" }) },
    ));
  }
  destinationNodes.set("schema", leaf(
    "schema",
    labels.schema,
    { root: "file", file: paimonRoute({ page: "schema" }) },
  ));
  if (hasSnapshot) {
    const dataFileIdentityNode = (
      item: PaimonDataFileIdentityItem,
      request: PaimonAccountPageRequest,
      revealPath: PaimonDataFileRevealPath = { kind: "dataFileMembership" },
    ): InspectionNavigationNode => {
      const node = leaf(
        paimonDataFileRevealItemId(revealPath, item.dataFileIdentityReference),
        item.fileName,
        routeForPaimonDataFileIdentity(item, request, revealPath),
      );
      const described = {
        ...node,
        dataFileStructure: {
          format: item.fileFormat,
          availability: item.structureAvailability,
        },
      };
      return page?.page === "data-file"
        && page.dataFileIdentityReference === item.dataFileIdentityReference
        && activeDataFileRevealPath !== null
        && paimonDataFileRevealPathKey(activeDataFileRevealPath)
          === paimonDataFileRevealPathKey(revealPath)
        ? {
            ...described,
            children: item.fileFormat === "orc" || item.fileFormat === "avro"
              ? projectNestedFormat(session, labels, page, item.fileFormat)
              : projectNestedParquet(session, labels, page),
          }
        : described;
    };
    const identities = rootAccountPage("dataFileIdentities");
    const identityChildren = identities?.kind === "dataFileIdentities"
      ? identities.items.map((item) => dataFileIdentityNode(
          item,
          accountRequest(identities),
        ))
      : [];
    if (
      page?.page === "data-file"
      && activeDataFileRevealPath?.kind === "dataFileMembership"
      && !identityChildren.some((node) => (
        node.id === `account-data-file:${page.dataFileIdentityReference}`
      ))
    ) {
      // A data file's Route no longer names a physical page — the file page is
      // the file — so the format is read from the Session's retained structure
      // rather than inferred from where the reader is standing. Without that,
      // an ORC or Avro file reached on this fallback fell into the Parquet
      // branch and lost its format-native tree.
      const retainedKind = projection?.outlineStructure?.files.find((candidate) => (
        candidate.dataFile.dataFileIdentityReference === page.dataFileIdentityReference
      ))?.structure.kind;
      const fallbackFormat = page.physical?.kind === "orcFile" || retainedKind === "orcFile"
        ? "orc" as const
        : page.physical?.kind === "avroFile" || retainedKind === "avroFile"
          ? "avro" as const
          : null;
      identityChildren.push({
        id: `account-data-file:${page.dataFileIdentityReference}`,
        label: labels.dataFile,
        route: {
          root: "file",
          file: paimonRoute({ ...page, within: null, physical: page.physical ?? null }),
        },
        children: fallbackFormat
          ? projectNestedFormat(session, labels, page, fallbackFormat)
          : projectNestedParquet(session, labels, page),
        ...(fallbackFormat
          ? {
              dataFileStructure: {
                format: fallbackFormat,
                availability: { status: "available" as const },
              },
            }
          : {}),
      });
    }
    for (const retained of projection?.outlineStructure?.files ?? []) {
      const identity = retained.dataFile.dataFileIdentityReference;
      if (identityChildren.some((node) => (
        node.id === `account-data-file:${identity}`
      ))) continue;
      identityChildren.push({
        id: `account-data-file:${identity}`,
        label: retained.dataFile.dataFileName ?? labels.dataFile,
        route: {
          root: "file",
          file: paimonRoute({
            ...retained.dataFile,
            revealPath: { kind: "dataFileMembership" },
          }),
        },
        children: [],
        dataFileStructure: {
          format: retained.structure.kind === "orcFile"
            ? "orc"
            : retained.structure.kind === "avroFile"
              ? "avro"
              : "parquet",
          availability: { status: "available" },
        },
      });
    }
    const dataFilesNode: InspectionNavigationNode = {
      id: "data-files",
      label: labels.dataFiles,
      route: { root: "file", file: paimonRoute({ page: "data-files" }) },
      children: identityChildren,
    };
    const manifests = rootAccountPage("manifestOccurrences");
    const manifestOccurrences = manifests?.kind === "manifestOccurrences"
      ? manifests.items.map((item): InspectionNavigationNode => {
          const occurrenceRoute = routeForPaimonManifestOccurrence(item);
          const entriesRequest: PaimonAccountPageRequest = {
            kind: "manifestEntries",
            parent: {
              kind: "manifestArtifact",
              manifestArtifactReference: item.manifestArtifactReference,
            },
            offset: 0,
            limit: paimonAccountPageLimit(),
          };
          const entries = exactAccountPage(entriesRequest);
          const entryChildren = entries?.kind === "manifestEntries"
            ? entries.items.map((entry) => {
                const revealPath = paimonDataFileRevealPathForRoute(
                  occurrenceRoute,
                  { kind: "manifestEntry", item: entry },
                );
                const entryRoute = routeForPaimonManifestEntry(
                  entry,
                  accountRequest(entries),
                  revealPath.kind === "manifestEntry" ? revealPath : undefined,
                );
                const identity = activeDataFileRevealPath?.kind === "manifestEntry"
                  && activeDataFileRevealPath.manifestEntryReference
                    === entry.manifestEntryReference
                  && projection.currentRevisionPage?.kind === "dataFileIdentities"
                  ? projection.currentRevisionPage.items.find((candidate) => (
                      candidate.dataFileIdentityReference === activeDataFileIdentityReference
                    ))
                  : undefined;
                return {
                  id: `account-manifest-entry:${entry.manifestEntryReference}`,
                  label: `${entry.changeKind} · ${entry.fileName}`,
                  route: entryRoute,
                  children: identity && activeDataFileRevealPath
                    ? [dataFileIdentityNode(
                        identity,
                        accountRequest(projection.currentRevisionPage!),
                        activeDataFileRevealPath,
                      )]
                    : [],
                };
              })
            : [];
          return {
            id: `account-manifest:${item.manifestOccurrenceReference}`,
            label: labels.manifestOccurrence(item.sourceOrdinal, item.manifestFileName),
            route: occurrenceRoute,
            children: [{
              id: `manifest-artifact-view:${item.manifestOccurrenceReference}:${item.manifestArtifactReference}`,
              label: labels.sharedManifestArtifact(item.manifestFileName),
              route: null,
              children: entryChildren,
            }],
            loadRequest: entriesRequest,
          };
        })
      : [];
    const manifestLists = new Map<string, {
      role: "base" | "delta" | "changelog";
      declaringManifestList: string;
      children: InspectionNavigationNode[];
    }>();
    if (manifests?.kind === "manifestOccurrences") {
      for (const [index, item] of manifests.items.entries()) {
        const key = `${item.role}:${item.declaringManifestList}`;
        const group = manifestLists.get(key) ?? {
          role: item.role,
          declaringManifestList: item.declaringManifestList,
          children: [],
        };
        const occurrence = manifestOccurrences[index];
        if (occurrence) group.children.push(occurrence);
        manifestLists.set(key, group);
      }
    }
    const manifestChildren: InspectionNavigationNode[] = [...manifestLists.entries()]
      .map(([key, group]) => ({
        id: `manifest-list:${key}`,
        label: labels.manifestList(group.role),
        route: null,
        children: group.children,
      }));
    if (
      activeDataFileRevealPath?.kind === "manifestEntry"
      && projection.currentRevisionPage?.kind === "dataFileIdentities"
    ) {
      const path = activeDataFileRevealPath;
      const identity = projection.currentRevisionPage.items.find((candidate) => (
        candidate.dataFileIdentityReference === activeDataFileIdentityReference
      ));
      if (identity) {
        const entriesRequest: PaimonAccountPageRequest = {
          kind: "manifestEntries",
          parent: {
            kind: "manifestArtifact",
            manifestArtifactReference: path.manifestArtifactReference,
          },
          offset: 0,
          limit: paimonAccountPageLimit(),
        };
        ensureNavigationPath(manifestChildren, [{
          id: `manifest-list:${path.manifestRole}:${path.declaringManifestList}`,
          label: labels.manifestList(path.manifestRole),
          route: null,
          children: [],
        }, {
          id: `account-manifest:${path.manifestOccurrenceReference}`,
          label: labels.manifestOccurrence(path.sourceOrdinal, path.manifestFileName),
          route: {
            root: "file",
            file: paimonRoute({
              page: "manifest",
              manifest: path.manifestFileName,
              manifestOccurrenceReference: path.manifestOccurrenceReference,
              manifestRole: path.manifestRole,
              declaringManifestList: path.declaringManifestList,
              sourceOrdinal: path.sourceOrdinal,
              manifestArtifactReference: path.manifestArtifactReference,
              accountRequest: entriesRequest,
            }),
          },
          children: [],
          loadRequest: entriesRequest,
        }, {
          id: `manifest-artifact-view:${path.manifestOccurrenceReference}:${path.manifestArtifactReference}`,
          label: labels.sharedManifestArtifact(path.manifestFileName),
          route: null,
          children: [],
        }, {
          id: `account-manifest-entry:${path.manifestEntryReference}`,
          label: `${path.changeKind} · ${path.entryFileName}`,
          route: {
            root: "file",
            file: paimonRoute({
              page: "manifest-entry",
              manifestEntryReference: path.manifestEntryReference,
              dataFileRevealPath: path,
              accountRequest: entriesRequest,
            }),
          },
          children: [],
        }, dataFileIdentityNode(
          identity,
          accountRequest(projection.currentRevisionPage),
          path,
        )]);
      }
    }
    const manifestsNode: InspectionNavigationNode = {
      id: "manifests",
      label: labels.manifests,
      route: { root: "file", file: paimonRoute({ page: "manifests" }) },
      children: manifestChildren,
    };
    const bucketChildren = (
      partitionReference: PaimonPartitionReference,
      partitionLabel: string,
      request: PaimonAccountPageRequest,
    ): InspectionNavigationNode[] => {
      const buckets = exactAccountPage(request);
      const nodes = buckets?.kind === "bucketCoordinates"
        ? buckets.items
          .filter((bucket) => bucket.partitionReference === partitionReference)
          .flatMap((bucket): InspectionNavigationNode[] => {
            const bucketRoute = routeForPaimonBucketCoordinate(bucket, partitionLabel);
            const revealPath: PaimonDataFileRevealPath = {
              kind: "bucketCoordinate",
              partitionReference: bucket.partitionReference,
              partitionLabel,
              bucketCoordinateReference: bucket.bucketCoordinateReference,
              bucketMode: bucket.mode,
              bucketId: bucket.bucketId,
            };
            const identitiesRequest = paimonAccountRequestForRoute(bucketRoute);
            if (!identitiesRequest || identitiesRequest.kind !== "dataFileIdentities") return [];
            const bucketIdentities = exactAccountPage(identitiesRequest);
            const identityChildren = bucketIdentities?.kind === "dataFileIdentities"
              ? bucketIdentities.items.map((item) => ({
                  ...dataFileIdentityNode(
                    item,
                    accountRequest(bucketIdentities),
                    revealPath,
                  ),
                  label: labels.revealDataFileIdentity(item.fileName),
                }))
              : [];
            return [{
              id: `account-bucket:${bucket.bucketCoordinateReference}`,
              label: labels.bucketCoordinate(bucket.mode, bucket.bucketId),
              route: bucketRoute,
              children: identityChildren,
              loadRequest: identitiesRequest,
            }];
          })
        : [];

      // The Editor owns only its current retained page. Once a Bucket replaces
      // the parent collection with its filtered identity page, the Route is the
      // remaining address for that already-admitted scope. Re-project that one
      // current Bucket so Outline does not lose the parent the Editor still
      // names; the Route's display fields never become evidence identity.
      if (
        ((page?.page === "layout"
            && page.partitionReference === partitionReference
            && page.bucketReference)
          || (page?.page === "data-file"
            && activeDataFileRevealPath?.kind === "bucketCoordinate"
            && activeDataFileRevealPath.partitionReference === partitionReference))
      ) {
        if (
          page.page === "layout"
          && (page.bucketMode === undefined || page.bucketId === undefined)
        ) return nodes;
        const path = page.page === "data-file"
          ? activeDataFileRevealPath as Extract<
              PaimonDataFileRevealPath,
              { kind: "bucketCoordinate" }
            >
          : {
              kind: "bucketCoordinate" as const,
              partitionReference: page.partitionReference!,
              partitionLabel: page.partitionLabel ?? partitionLabel,
              bucketCoordinateReference: page.bucketReference!,
              bucketMode: page.bucketMode!,
              bucketId: page.bucketId!,
            };
        if (nodes.some((node) => (
          node.id === `account-bucket:${path.bucketCoordinateReference}`
        ))) return nodes;
        const bucketRoute: InspectionRoute = {
          root: "file",
          file: paimonRoute({
            page: "layout",
            partitionReference: path.partitionReference,
            partitionLabel: path.partitionLabel,
            bucketReference: path.bucketCoordinateReference,
            bucketMode: path.bucketMode,
            bucketId: path.bucketId,
            accountRequest: page.accountRequest,
          }),
        };
        const identitiesRequest = paimonAccountRequestForRoute(bucketRoute);
        const bucketIdentities = identitiesRequest?.kind === "dataFileIdentities"
          ? exactAccountPage(identitiesRequest)
          : null;
        const identityChildren = bucketIdentities?.kind === "dataFileIdentities"
          ? bucketIdentities.items.map((item) => ({
              ...dataFileIdentityNode(
                item,
                accountRequest(bucketIdentities),
                path,
              ),
              label: labels.revealDataFileIdentity(item.fileName),
            }))
          : [];
        if (identitiesRequest?.kind === "dataFileIdentities") {
          nodes.push({
            id: `account-bucket:${path.bucketCoordinateReference}`,
            label: labels.bucketCoordinate(path.bucketMode, path.bucketId),
            route: bucketRoute,
            children: identityChildren,
            loadRequest: identitiesRequest,
          });
        }
      }
      return nodes;
    };
    const partitionNode = (
      partitionReference: PaimonPartitionReference,
      label: string,
      bucketsRequest: PaimonAccountPageRequest,
    ): InspectionNavigationNode => ({
      id: `account-partition:${partitionReference}`,
      label,
      route: {
        root: "file",
        file: paimonRoute({
          page: "layout",
          partitionReference,
          partitionLabel: label,
          accountRequest: bucketsRequest,
        }),
      },
      children: bucketChildren(partitionReference, label, bucketsRequest),
      loadRequest: bucketsRequest,
    });
    const partitions = rootAccountPage("partitions");
    const layoutChildren = partitions?.kind === "partitions"
      ? partitions.items.map((item) => {
          const bucketsRequest: PaimonAccountPageRequest = {
            kind: "bucketCoordinates",
            parent: { kind: "partition", partitionReference: item.partitionReference },
            offset: 0,
            limit: paimonAccountPageLimit(),
          };
          return partitionNode(
            item.partitionReference,
            item.typedValues.status === "available"
              ? formatPaimonPartitionValues(item.typedValues.values)
                || labels.unpartitioned
              : item.rawBinaryRowHex,
            bucketsRequest,
          );
        })
      : [];
    const addressedPartition = page?.page === "layout" && page.partitionReference
      ? {
          reference: page.partitionReference,
          label: page.partitionLabel ?? labels.partitionIdentity,
        }
      : activeDataFileRevealPath?.kind === "bucketCoordinate"
        ? {
            reference: activeDataFileRevealPath.partitionReference,
            label: activeDataFileRevealPath.partitionLabel || labels.partitionIdentity,
          }
        : null;
    if (
      addressedPartition
      && !layoutChildren.some((node) => (
        node.id === `account-partition:${addressedPartition.reference}`
      ))
    ) {
      const bucketsRequest: PaimonAccountPageRequest = pageAccountRequest?.kind
          === "bucketCoordinates"
        && pageAccountRequest.parent?.kind === "partition"
        && pageAccountRequest.parent.partitionReference === addressedPartition.reference
        ? pageAccountRequest
        : {
            kind: "bucketCoordinates",
            parent: { kind: "partition", partitionReference: addressedPartition.reference },
            offset: 0,
            limit: paimonAccountPageLimit(),
          };
      layoutChildren.push(partitionNode(
        addressedPartition.reference,
        addressedPartition.label,
        bucketsRequest,
      ));
    }
    const layoutNode: InspectionNavigationNode = {
      id: "layout",
      label: labels.layout,
      route: { root: "file", file: paimonRoute({ page: "layout" }) },
      children: layoutChildren,
    };
    const changelog = rootAccountPage("changelogEntries");
    const changelogChildren = changelog?.kind === "changelogEntries"
      ? changelog.items.map((item) => leaf(
          `account-changelog:${item.manifestEntryReference}`,
          item.fileName,
          {
            root: "file",
            file: paimonRoute({
              page: "changelog",
              manifestEntryReference: item.manifestEntryReference,
              accountRequest: accountRequest(changelog),
            }),
          },
        ))
      : [];
    const changelogNode: InspectionNavigationNode = {
      id: "changelog",
      label: labels.changelog,
      route: { root: "file", file: paimonRoute({ page: "changelog" }) },
      children: changelogChildren,
    };
    const indexes = rootAccountPage("indexEntries");
    const indexNode = (
      indexEntryReference: string,
      indexLabel: string,
      indexRoute: InspectionRoute,
    ): InspectionNavigationNode => {
      const declarationsRequest = paimonAccountRequestForRoute(indexRoute);
      const declarations = declarationsRequest
        ? exactAccountPage(declarationsRequest)
        : null;
      const declarationChildren = declarations?.kind === "deletionVectors"
        ? declarations.items.map((declaration) => {
            const identity = activeDataFileRevealPath?.kind === "deletionVector"
              && activeDataFileRevealPath.declarationReference
                === declaration.declarationReference
              && projection.currentRevisionPage?.kind === "dataFileIdentities"
              ? projection.currentRevisionPage.items.find((candidate) => (
                  candidate.dataFileIdentityReference === activeDataFileIdentityReference
                ))
              : undefined;
            return {
              id: `account-deletion-vector:${declaration.declarationReference}`,
              label: declaration.declaredFileName,
              route: routeForPaimonDeletionVector(
                declaration,
                accountRequest(declarations),
                indexLabel,
              ),
              children: identity && activeDataFileRevealPath
                ? [dataFileIdentityNode(
                    identity,
                    accountRequest(projection.currentRevisionPage!),
                    activeDataFileRevealPath,
                  )]
                : [],
            };
          })
        : [];
      return {
        id: `account-index:${indexEntryReference}`,
        label: indexLabel,
        route: indexRoute,
        children: declarationChildren,
        loadRequest: declarationsRequest ?? undefined,
      };
    };
    const indexChildren = indexes?.kind === "indexEntries"
      ? indexes.items.map((item) => indexNode(
          item.indexEntryReference,
          item.indexType,
          routeForPaimonIndexEntry(item),
        ))
      : [];
    const addressedIndex = (page?.page === "index" || page?.page === "deletion-vector")
      && page.indexEntryReference
      ? {
          reference: page.indexEntryReference,
          label: page.indexLabel ?? labels.indexes,
          request: page.accountRequest,
          currentRoute: page.page === "index",
        }
      : activeDataFileRevealPath?.kind === "deletionVector"
        ? {
            reference: activeDataFileRevealPath.indexEntryReference,
            label: activeDataFileRevealPath.indexLabel || labels.indexes,
            request: undefined,
            currentRoute: false,
          }
        : null;
    if (
      addressedIndex
      && !indexChildren.some((node) => (
        node.id === `account-index:${addressedIndex.reference}`
      ))
    ) {
      const indexEntryReference = addressedIndex.reference;
      const indexLabel = addressedIndex.label;
      const declarationsRequest: PaimonAccountPageRequest = {
        kind: "deletionVectors",
        parent: { kind: "indexEntry", indexEntryReference },
        offset: 0,
        limit: paimonAccountPageLimit(),
      };
      const indexRoute: InspectionRoute = addressedIndex.currentRoute
        && page?.page === "index"
        ? { root: "file", file: paimonRoute(page) }
        : {
            root: "file",
            file: paimonRoute({
              page: "index",
              indexEntryReference,
              indexLabel,
              accountRequest: addressedIndex.request ?? declarationsRequest,
            }),
          };
      indexChildren.push(indexNode(indexEntryReference, indexLabel, indexRoute));
    }
    if (
      activeDataFileRevealPath?.kind === "deletionVector"
      && projection.currentRevisionPage?.kind === "dataFileIdentities"
    ) {
      const path = activeDataFileRevealPath;
      const identity = projection.currentRevisionPage.items.find((candidate) => (
        candidate.dataFileIdentityReference === activeDataFileIdentityReference
      ));
      if (identity) {
        const declarationsRequest: PaimonAccountPageRequest = {
          kind: "deletionVectors",
          parent: { kind: "indexEntry", indexEntryReference: path.indexEntryReference },
          offset: 0,
          limit: paimonAccountPageLimit(),
        };
        ensureNavigationPath(indexChildren, [{
          id: `account-index:${path.indexEntryReference}`,
          label: path.indexLabel,
          route: {
            root: "file",
            file: paimonRoute({
              page: "index",
              indexEntryReference: path.indexEntryReference,
              indexLabel: path.indexLabel,
              accountRequest: declarationsRequest,
            }),
          },
          children: [],
          loadRequest: declarationsRequest,
        }, {
          id: `account-deletion-vector:${path.declarationReference}`,
          label: path.declaredFileName,
          route: {
            root: "file",
            file: paimonRoute({
              page: "deletion-vector",
              declarationReference: path.declarationReference,
              indexEntryReference: path.indexEntryReference,
              indexLabel: path.indexLabel,
              declaredFileName: path.declaredFileName,
              accountRequest: declarationsRequest,
            }),
          },
          children: [],
        }, dataFileIdentityNode(
          identity,
          accountRequest(projection.currentRevisionPage),
          path,
        )]);
      }
    }
    const indexesNode: InspectionNavigationNode = {
      id: "indexes",
      label: labels.indexes,
      route: { root: "file", file: paimonRoute({ page: "index" }) },
      children: indexChildren,
    };
    destinationNodes.set("manifests", manifestsNode);
    destinationNodes.set("data-files", dataFilesNode);
    destinationNodes.set("layout", layoutNode);
    destinationNodes.set("changelog", changelogNode);
    destinationNodes.set("indexes", indexesNode);
    const viewNode = (
      viewId: PaimonStructureViewId,
      label: string,
    ): InspectionNavigationNode => ({
      id: viewId,
      label,
      route: null,
      children: PAIMON_VIEW_DESTINATIONS[viewId]
        .flatMap((id) => destinationNodes.get(id) ?? []),
    });
    children.push({
      id: "current-revision",
      label: labels.currentRevision,
      route: { root: "file", file: paimonRoute({ page: "current-revision" }) },
      children: [
        viewNode("current-state", labels.currentState),
        viewNode("metadata-lineage", labels.metadataLineage),
      ],
    });
  } else {
    const schema = destinationNodes.get("schema");
    if (schema) children.push(schema);
  }
  return {
    id: "file",
    label: session.data.overview?.sourceName ?? labels.fileOverview,
    route: { root: "file", file: paimonRoute({ page: "overview" }) },
    children,
  };
}

function projectNestedFormat(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
  dataFile: Extract<PaimonTableRoute, { page: "data-file" }>,
  format?: PaimonDataFileIdentityItem["fileFormat"],
): InspectionNavigationNode[] {
  const physical = dataFile.physical;
  // A data file's own Route names no physical page — the file page is the file
  // — so the listings under it are placed by what the file IS, not by where
  // the reader happens to be standing inside it.
  const kind = physical?.kind
    ?? (format === "orc" ? "orcFile" as const : format === "avro" ? "avroFile" as const : null);
  if (!kind || dataFile.fileReference === null) return [];
  const level = (
    next: NonNullable<Extract<PaimonTableRoute, { page: "data-file" }>["physical"]>,
  ): InspectionRoute => ({
    root: "file",
    file: paimonRoute({ ...dataFile, within: null, physical: next }),
  });
  if (kind === "avroFile") {
    const avroPage = physical?.kind === "avroFile" ? physical.page : null;
    const block = avroPage?.page === "block"
      || avroPage?.page === "block-stored-payload"
      ? avroPage.block
      : null;
    return [
      leaf("nested-avro-header", "Header", level({
        kind: "avroFile",
        page: { page: "header" },
      })),
      leaf("nested-avro-schema", labels.formatSchema, level({
        kind: "avroFile",
        page: { page: "schema" },
      })),
      {
        id: "nested-avro-blocks",
        label: "Data Blocks",
        route: level({ kind: "avroFile", page: { page: "blocks" } }),
        children: block === null ? [] : [{
          id: `nested-avro-block:${block}`,
          label: `Block ${block}`,
          route: level({ kind: "avroFile", page: { page: "block", block } }),
          children: avroPage?.page === "block-stored-payload"
            ? [leaf(
                `nested-avro-block-stored:${block}`,
                labels.storedPayload,
                level({ kind: "avroFile", page: avroPage }),
              )]
            : [],
        }],
      },
    ];
  }
  const page = physical?.kind === "orcFile" ? physical.page : null;
  const stripe = page?.page === "stripe"
    || page?.page === "column"
    || page?.page === "stream"
    || page?.page === "stream-stored-payload"
    ? page.stripe
    : null;
  const streamPage = page?.page === "stream" || page?.page === "stream-stored-payload"
    ? page
    : null;
  const nestedStream = streamPage && session.data.targetKind === "paimonTable"
    ? Object.values(session.data.nestedOrc?.streams ?? {})
      .flatMap((window) => window.items)
      .find((item) => (
        item.stripeOrdinal === streamPage.stripe
        && item.streamOrdinal === streamPage.stream
      ))
    : undefined;
  const column = page?.page === "column" ? page.column : nestedStream?.columnId;
  const streamChildren = streamPage
    ? [{
        id: `nested-orc-stream:${stripe}:${streamPage.stream}`,
        label: labels.orcStream(streamPage.stream),
        route: level({
          kind: "orcFile",
          page: { page: "stream", stripe: streamPage.stripe, stream: streamPage.stream },
        }),
        children: streamPage.page === "stream-stored-payload"
          ? [leaf(
              `nested-orc-stream-stored:${stripe}:${streamPage.stream}`,
              labels.storedPayload,
              level({ kind: "orcFile", page: streamPage }),
            )]
          : [],
      }]
    : [];
  const columnChildren = stripe === null || column === undefined ? streamChildren : [{
    id: `nested-orc-column:${stripe}:${column}`,
    label: labels.orcColumn(column),
    route: level({ kind: "orcFile", page: { page: "column", stripe, column } }),
    children: streamChildren,
  }];
  const stripeChildren = stripe === null ? [] : [{
    id: `nested-orc-stripe:${stripe}`,
    label: labels.orcStripe(stripe),
    route: level({ kind: "orcFile", page: { page: "stripe", stripe } }),
    children: columnChildren,
  }];
  return [
    leaf("nested-orc-schema", labels.formatSchema, level({
      kind: "orcFile",
      page: { page: "schema" },
    })),
    {
      id: "nested-orc-stripes",
      label: labels.orcStripes,
      route: level({ kind: "orcFile", page: { page: "stripes" } }),
      children: stripeChildren,
    },
  ];
}

function accountRequest(page: PaimonAccountPage): PaimonAccountPageRequest {
  return {
    kind: page.kind,
    parent: page.parent,
    offset: page.offset,
    limit: page.limit,
  };
}

function projectNestedParquet(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
  dataFile: Extract<PaimonTableRoute, { page: "data-file" }>,
): InspectionNavigationNode[] {
  if (
    session.data.targetKind !== "paimonTable"
    || !session.data.nested
    || dataFile.fileReference === null
  ) return [];
  const within = dataFile.within;
  const level = (page: ParquetFileRoute): InspectionRoute => ({
    root: "file",
    file: paimonRoute({ ...dataFile, within: page }),
  });
  const rowGroup = within && (
    within.page === "row-group"
    || within.page === "column-chunk"
    || within.page === "page"
    || within.page === "page-stored-payload"
  ) ? within.rowGroup : null;
  const rowGroupChildren: InspectionNavigationNode[] = [];
  if (rowGroup !== null) {
    const columnOrdinal = within
      && (
        within.page === "column-chunk"
        || within.page === "page"
        || within.page === "page-stored-payload"
      )
      ? within.column
      : null;
    const columnChildren: InspectionNavigationNode[] = [];
    if (columnOrdinal !== null) {
      const columnPath = parquetColumnPath(
        session.data.nested,
        rowGroup,
        columnOrdinal,
      );
      const addressedPage = within && (
        within.page === "page"
        || within.page === "page-stored-payload"
      ) ? within : null;
      const pageChildren: InspectionNavigationNode[] = addressedPage
        ? [{
            id: `nested-page:${addressedPage.parquetPage}`,
            label: labels.page(
              addressedPage.parquetPage,
              session.data.nested.pages[
                parquetPageCollectionKey(rowGroup, columnOrdinal)
              ]?.items.find((item) => item.ordinal === addressedPage.parquetPage)?.kind,
            ),
            route: level({
              page: "page",
              rowGroup,
              column: columnOrdinal,
              parquetPage: addressedPage.parquetPage,
            }),
            children: [leaf(
              `nested-page-stored-payload:${addressedPage.parquetPage}`,
              labels.storedPayload,
              level({
                page: "page-stored-payload",
                rowGroup,
                column: columnOrdinal,
                parquetPage: addressedPage.parquetPage,
              }),
            )],
          }]
        : [];
      columnChildren.push({
        id: `nested-column:${columnOrdinal}`,
        label: columnPath ?? labels.columnChunk(columnOrdinal),
        route: level({ page: "column-chunk", rowGroup, column: columnOrdinal }),
        children: pageChildren,
      });
    }
    rowGroupChildren.push({
      id: `nested-row-group:${rowGroup}`,
      label: labels.rowGroup(rowGroup),
      route: level({ page: "row-group", rowGroup }),
      children: columnChildren,
    });
  }
  return [{
    id: "nested-row-groups",
    label: labels.rowGroups,
    route: level({ page: "row-groups" }),
    children: rowGroupChildren,
  }];
}

function currentSchemaTrace(session: InspectionSessionBinding): SchemaField[] {
  const route = session.route;
  if (route.root !== "file" || session.data.targetKind !== "parquetFile") return [];
  const filePage = parquetRoutePage(route.file);
  if (!filePage || filePage.page !== "schema-field") return [];
  return findSchemaTrace(session.data.overview?.schema ?? [], filePage.fieldId) ?? [];
}

function currentRowGroup(route: InspectionRoute): number | null {
  if (route.root !== "file") return null;
  const filePage = parquetRoutePage(route.file);
  return filePage && (
    filePage.page === "row-group"
    || filePage.page === "column-chunk"
    || filePage.page === "page"
    || filePage.page === "page-stored-payload"
  ) ? filePage.rowGroup : null;
}

function currentParquetPage(session: InspectionSessionBinding): ParquetPage | null {
  const route = session.route;
  if (route.root !== "file" || session.data.targetKind !== "parquetFile") return null;
  const filePage = parquetRoutePage(route.file);
  if (
    !filePage
    || (filePage.page !== "page"
      && filePage.page !== "page-stored-payload")
  ) return null;
  return session.data.pages[parquetPageCollectionKey(
    filePage.rowGroup,
    filePage.column,
  )]?.items.find((item) => item.ordinal === filePage.parquetPage) ?? null;
}

function chain(nodes: InspectionNavigationNode[]): InspectionNavigationNode[] {
  if (nodes.length < 2) return nodes;
  const [first, ...rest] = nodes;
  return [{ ...first, children: chain(rest) }];
}

function leaf(
  id: string,
  label: string,
  route: InspectionRoute,
): InspectionNavigationNode {
  return { id, label, route, children: [] };
}

function ensureNavigationPath(
  siblings: InspectionNavigationNode[],
  path: readonly InspectionNavigationNode[],
) {
  const [next, ...rest] = path;
  if (!next) return;
  const existing = siblings.find((node) => node.id === next.id);
  if (existing) {
    ensureNavigationPath(existing.children, rest);
    return;
  }
  siblings.push({
    ...next,
    children: [...next.children],
  });
  ensureNavigationPath(siblings.at(-1)!.children, rest);
}
