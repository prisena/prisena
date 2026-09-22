import type {
  IcebergFileIdentityItem,
  IcebergPage,
  IcebergPageRequest,
  InspectionRoute,
  InspectionSessionBinding,
  ParquetFileRoute,
} from "../../types";
import {
  icebergRoute,
  routeForIcebergFileIdentity,
  routeForIcebergManifestArtifact,
  routeForIcebergManifestEntry,
  routeForIcebergManifestOccurrence,
  routeForIcebergRetainedValue,
} from "../../workbench/inspectionRoute";
import { evidenceWindowRows } from "../../evidenceWindow";
import { icebergOutlineId } from "../../components/iceberg/icebergInformationArchitecture";
import type {
  InspectionNavigationLabels,
  InspectionNavigationNode,
} from "../../components/workbench/inspectionNavigationModel";

export function projectIcebergNavigation(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
): InspectionNavigationNode {
  if (session.data.targetKind !== "icebergTable") throw new Error("Iceberg navigation target mismatch");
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

function leaf(id: string, label: string, route: InspectionRoute): InspectionNavigationNode {
  return { id, label, route, children: [] };
}
