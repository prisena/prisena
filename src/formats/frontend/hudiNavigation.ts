import { hudiOutlineId } from "../../components/hudi/hudiInformationArchitecture";
import type { InspectionNavigationLabels, InspectionNavigationNode } from "../../components/workbench/inspectionNavigationModel";
import { evidenceWindowRows } from "../../evidenceWindow";
import type { HudiPageRequest, InspectionRoute, InspectionSessionBinding } from "../../types";
import { hudiRoute } from "../../workbench/inspectionRoute";

export function projectHudiNavigation(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
): InspectionNavigationNode {
  if (session.data.targetKind !== "hudiTable") throw new Error("Hudi navigation target mismatch");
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


function leaf(id: string, label: string, route: InspectionRoute): InspectionNavigationNode {
  return { id, label, route, children: [] };
}
