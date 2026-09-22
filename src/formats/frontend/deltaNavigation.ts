import { deltaOutlineId } from "../../components/delta/deltaInformationArchitecture";
import type { InspectionNavigationLabels, InspectionNavigationNode } from "../../components/workbench/inspectionNavigationModel";
import { evidenceWindowRows } from "../../evidenceWindow";
import type { DeltaPageRequest, InspectionRoute, InspectionSessionBinding, ParquetFileRoute } from "../../types";
import { deltaRoute } from "../../workbench/inspectionRoute";

export function projectDeltaNavigation(session: InspectionSessionBinding, labels: InspectionNavigationLabels): InspectionNavigationNode {
  if (session.data.targetKind !== "deltaTable" || !session.data.overview) {
    throw new Error("Delta navigation target mismatch");
  }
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


function leaf(id: string, label: string, route: InspectionRoute): InspectionNavigationNode {
  return { id, label, route, children: [] };
}
