import { describe, expect, test } from "bun:test";
import {
  browserPaimonAccountPage,
  browserPaimonCurrentRevisionRoot,
} from "../src/api/paimonBrowserFixtures";
import {
  inspectionOutlineAncestorIds,
  projectInspectionOutline,
} from "../src/components/workbench/inspectionOutlineModel";
import { loadInspectionOutlineRow } from "../src/components/workbench/InspectionSessionOutline";
import {
  projectInspectionNavigation,
  projectQuickInspectionNavigation,
  type InspectionNavigationNode,
} from "../src/components/workbench/inspectionNavigationModel";
import { mockPaimonOverview } from "../src/mockData";
import type {
  InspectionNavigationLabels,
} from "../src/components/workbench/inspectionNavigationModel";
import type {
  InspectionSessionBinding,
  PaimonAccountPage,
  PaimonInspectorActions,
} from "../src/types";
import {
  paimonAccountRequestForRoute,
  paimonRoute,
  routeForPaimonBucketCoordinate,
  routeForPaimonDeletionVector,
  routeForPaimonIndexEntry,
} from "../src/workbench/inspectionRoute";
import {
  formatPaimonPartitionValues,
  paimonAccountPageKey,
} from "../src/workbench/paimonCurrentRevisionState";

const labels: InspectionNavigationLabels = {
  ariaLabel: "Paimon outline",
  fileOverview: "File",
  schema: "Bound schema",
  rowGroups: "Row Groups",
  query: "Query",
  run: "Run",
  runSummary: "Summary",
  plans: "Plans",
  queryScanAccount: "Query Scan Account",
  arrow: "Arrow",
  rowGroup: String,
  rowGroupRange: (a, b) => `${a}-${b}`,
  columnChunk: String,
  columnRange: (a, b) => `${a}-${b}`,
  page: String,
  pageRange: (a, b) => `${a}-${b}`,
  storedPayload: "Stored payload",
  loading: "Loading",
  snapshot: "Snapshot metadata",
  currentRevision: "Bound Revision",
  metadataLineage: "Metadata lineage",
  currentState: "Current state",
  manifests: "Manifest occurrences",
  manifestList: (role) => `${role} Manifest List`,
  manifestOccurrence: (ordinal, manifest) => `Occurrence ${ordinal} · ${manifest}`,
  sharedManifestArtifact: (manifest) => `Shared artifact · ${manifest}`,
  dataFiles: "Data file membership",
  dataFile: "Data File",
  revealDataFileIdentity: (fileName) => `Reveal data file · ${fileName}`,
  layout: "Physical layout",
  partitionIdentity: "Partition identity",
  unpartitioned: "Unpartitioned",
  bucketCoordinate: (mode, bucket) => `${mode} · bucket ${bucket}`,
  changelog: "Changelog artifacts",
  indexes: "Table indexes",
  deletionVectors: "Deletion vectors",
  manifestRange: (a, b) => `${a}-${b}`,
  entryRange: (a, b) => `${a}-${b}`,
};

function session(options: {
  route?: InspectionSessionBinding["route"];
  routePage?: PaimonAccountPage | null;
  outlinePages?: Record<string, PaimonAccountPage>;
  actions?: PaimonInspectorActions;
} = {}): InspectionSessionBinding {
  const route = options.route
    ?? { root: "file" as const, file: paimonRoute({ page: "layout" }) };
  const page = options.routePage === undefined
    ? browserPaimonAccountPage(mockPaimonOverview, {
        kind: "partitions",
        parent: null,
        offset: 0,
        limit: 100,
      })
    : options.routePage;
  return {
    tab: {
      tabId: "tab-current",
      kind: "file",
      sessionId: mockPaimonOverview.sessionId,
      targetKind: "paimonTable",
      sourceName: mockPaimonOverview.sourceName,
      sourcePath: mockPaimonOverview.sourcePath,
      sourceRevision: mockPaimonOverview.sourceRevision,
      fileSize: mockPaimonOverview.fileSize,
      modifiedAt: mockPaimonOverview.modifiedAt,
      openedAt: mockPaimonOverview.modifiedAt,
      duplicateOrdinal: 1,
      hasError: false,
      closing: false,
      route,
    },
    route,
    data: {
      targetKind: "paimonTable",
      overview: mockPaimonOverview,
      sessionProjection: {
        currentRevision: browserPaimonCurrentRevisionRoot(mockPaimonOverview),
        currentRevisionRootPending: false,
        currentRevisionRootError: null,
        currentRevisionPage: page,
        currentRevisionPagePending: null,
        currentRevisionPageError: null,
        outlineAccountPages: options.outlinePages ?? {},
        retainedText: {
          snapshotJson: { committed: null, pending: false, error: null },
          schemaJson: { committed: null, pending: false, error: null },
        },
        currentRevisionRawValue: null,
        history: null,
        nonParquetPhysicalStructure: null,
      },
      manifests: null,
      manifestEntries: {},
      nested: null,
      preview: null,
      pageDetail: null,
      query: null,
    },
    latestRun: null,
    ui: {
      activeSection: "overview",
      selectedRowGroup: null,
      selectedColumn: null,
      queryDraft: "SELECT * FROM data",
      busy: null,
      error: null,
      errorCategory: null,
    },
    actions: options.actions
      ?? ({ targetKind: "paimonTable" } as PaimonInspectorActions),
  };
}

function findNavigationNode(
  nodes: readonly InspectionNavigationNode[],
  id: string,
): InspectionNavigationNode | null {
  for (const node of nodes) {
    if (node.id === id) return node;
    const child = findNavigationNode(node.children, id);
    if (child) return child;
  }
  return null;
}

describe("Bound Revision Outline projection", () => {
  test("uses one table hierarchy with every revision-scoped destination under Bound Revision", () => {
    const current = session({ routePage: null });
    const rows = projectInspectionOutline(
      current,
      labels,
      new Set(["file", "current-revision", "current-state", "metadata-lineage"]),
    );
    const root = rows.find((row) => row.id === "file")!;
    const revision = rows.find((row) => row.id === "current-revision")!;
    const revisionChildren = rows.filter((row) => row.depth === 2).map((row) => row.id);
    const destinations = rows.filter((row) => row.depth === 3).map((row) => row.id);

    expect(root.label).toBe(mockPaimonOverview.sourceName);
    expect(revision).toMatchObject({ depth: 1, expandable: true, expanded: true });
    expect(revisionChildren).toEqual(["current-state", "metadata-lineage"]);
    expect(destinations).toEqual([
      "data-files",
      "layout",
      "changelog",
      "indexes",
      "snapshot",
      "schema",
      "manifests",
    ]);
    expect(rows.filter((row) => row.depth === 1).map((row) => row.id))
      .toEqual(["current-revision"]);
  });

  test("expands Bound Revision before the addressed data-file identity", () => {
    const identities = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "dataFileIdentities",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (identities.kind !== "dataFileIdentities") throw new Error("identity page");
    const identity = identities.items[0]!;
    const route = {
      root: "file" as const,
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: identity.dataFileIdentityReference,
        fileReference: identity.fileReference,
        within: null,
        accountRequest: {
          kind: identities.kind,
          parent: identities.parent,
          offset: identities.offset,
          limit: identities.limit,
        },
      }),
    };

    expect(inspectionOutlineAncestorIds(session({ route, routePage: identities })))
      .toEqual(["file", "current-revision", "current-state", "data-files"]);
  });

  test("keeps unloaded retained sections expandable with closed page requests", async () => {
    const calls: Array<[
      Parameters<PaimonInspectorActions["loadCurrentRevisionPage"]>[0],
      "route" | "outline" | undefined,
    ]> = [];
    const current = session({
      routePage: null,
      actions: {
        targetKind: "paimonTable",
        async loadCurrentRevisionPage(request, owner) {
          calls.push([request, owner]);
        },
      } as PaimonInspectorActions,
    });
    const rows = projectInspectionOutline(
      current,
      labels,
      new Set(["file", "current-revision", "current-state", "metadata-lineage"]),
    );
    const dataFiles = rows.find((row) => row.id === "data-files")!;
    const manifests = rows.find((row) => row.id === "manifests")!;

    expect(dataFiles).toMatchObject({
      expandable: true,
      expanded: false,
      loadOnExpand: {
        kind: "paimonAccount",
        request: {
          kind: "dataFileIdentities",
          parent: null,
          offset: 0,
          limit: 100,
        },
      },
    });
    expect(manifests.expandable).toBe(true);
    const navigated: unknown[] = [];
    await loadInspectionOutlineRow(current, dataFiles, (route) => navigated.push(route));
    expect(calls).toEqual([[
      { kind: "dataFileIdentities", parent: null, offset: 0, limit: 100 },
      "outline",
    ]]);
    expect(navigated).toEqual([]);
  });

  test("keeps account sections default-collapsed and exposes retained partition addresses", () => {
    const current = session();
    expect(projectInspectionOutline(current, labels, new Set()).map((row) => row.id))
      .toEqual(["file", "query"]);
    const rows = projectInspectionOutline(
      current,
      labels,
      new Set([
        "file",
        "current-revision",
        "current-state",
        "metadata-lineage",
        "layout",
      ]),
    );
    expect(rows.map((row) => row.id)).toContain("current-revision");
    expect(rows.map((row) => row.id)).toContain("manifests");
    expect(rows.map((row) => row.id)).toContain("changelog");
    expect(rows.map((row) => row.id)).toContain("indexes");
    expect(rows.some((row) => row.id.startsWith("account-partition:"))).toBe(true);
    expect(inspectionOutlineAncestorIds(current)).toEqual([
      "file",
      "current-revision",
      "current-state",
    ]);
  });

  test("keeps an unpartitioned identity as the parent of its Bucket Coordinates", () => {
    const partitions = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "partitions",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (partitions.kind !== "partitions") throw new Error("partition page");
    const item = partitions.items[0]!;
    const unpartitioned: PaimonAccountPage = {
      ...partitions,
      total: 1,
      items: [{
        ...item,
        typedValues: { status: "available", values: [] },
      }],
    };
    const rows = projectInspectionOutline(
      session({ routePage: unpartitioned }),
      labels,
      new Set(["file", "current-revision", "current-state", "layout"]),
    );
    expect(rows.find((row) => row.id === `account-partition:${item.partitionReference}`))
      .toMatchObject({ label: "Unpartitioned", depth: 4 });
  });

  test("pins the addressed Partition and Bucket chain when the root Partition page was replaced", () => {
    const partitions = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "partitions",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (partitions.kind !== "partitions") throw new Error("partition page");
    const partition = partitions.items[0]!;
    const partitionLabel = partition.typedValues.status === "available"
      ? formatPaimonPartitionValues(partition.typedValues.values)
      : partition.rawBinaryRowHex;
    const bucketRequest = {
      kind: "bucketCoordinates" as const,
      parent: {
        kind: "partition" as const,
        partitionReference: partition.partitionReference,
      },
      offset: 0,
      limit: 100,
    };
    const buckets = browserPaimonAccountPage(mockPaimonOverview, bucketRequest);
    if (buckets.kind !== "bucketCoordinates") throw new Error("bucket page");
    const bucket = buckets.items[0]!;
    const route = routeForPaimonBucketCoordinate(bucket, partitionLabel);
    const identitiesRequest = paimonAccountRequestForRoute(route);
    if (!identitiesRequest || identitiesRequest.kind !== "dataFileIdentities") {
      throw new Error("bucket identity request");
    }
    const identities = browserPaimonAccountPage(mockPaimonOverview, identitiesRequest);
    const current = session({ route, routePage: identities });
    const partitionId = `account-partition:${partition.partitionReference}`;
    const bucketId = `account-bucket:${bucket.bucketCoordinateReference}`;

    expect(inspectionOutlineAncestorIds(current)).toEqual([
      "file",
      "current-revision",
      "current-state",
      "layout",
      partitionId,
    ]);
    const rows = projectInspectionOutline(
      current,
      labels,
      new Set(inspectionOutlineAncestorIds(current)),
    );
    expect(rows.find((row) => row.id === partitionId)).toMatchObject({
      label: partitionLabel,
      expanded: true,
    });
    expect(rows.find((row) => row.id === bucketId)).toMatchObject({
      current: true,
      depth: 5,
    });
  });

  test("keeps the active data file under its Bucket Reveal Path instead of Membership", () => {
    const partitions = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "partitions",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (partitions.kind !== "partitions") throw new Error("partition page");
    const partition = partitions.items[0]!;
    const partitionLabel = partition.typedValues.status === "available"
      ? formatPaimonPartitionValues(partition.typedValues.values)
      : partition.rawBinaryRowHex;
    const bucketRequest = {
      kind: "bucketCoordinates" as const,
      parent: { kind: "partition" as const, partitionReference: partition.partitionReference },
      offset: 0,
      limit: 100,
    };
    const buckets = browserPaimonAccountPage(mockPaimonOverview, bucketRequest);
    if (buckets.kind !== "bucketCoordinates") throw new Error("bucket page");
    const bucket = buckets.items[0]!;
    const identityRequest = {
      kind: "dataFileIdentities" as const,
      parent: {
        kind: "bucketCoordinate" as const,
        bucketCoordinateReference: bucket.bucketCoordinateReference,
      },
      offset: 0,
      limit: 100,
    };
    const identities = browserPaimonAccountPage(mockPaimonOverview, identityRequest);
    if (identities.kind !== "dataFileIdentities") throw new Error("identity page");
    const identity = identities.items[0]!;
    const route = {
      root: "file" as const,
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: identity.dataFileIdentityReference,
        fileReference: identity.fileReference,
        within: null,
        accountRequest: identityRequest,
        revealPath: {
          kind: "bucketCoordinate",
          partitionReference: partition.partitionReference,
          partitionLabel,
          bucketCoordinateReference: bucket.bucketCoordinateReference,
          bucketMode: bucket.mode,
          bucketId: bucket.bucketId,
        },
      } as never),
    };
    const current = session({ route, routePage: identities });
    const partitionId = `account-partition:${partition.partitionReference}`;
    const bucketId = `account-bucket:${bucket.bucketCoordinateReference}`;
    const fileId = `account-bucket-file:${bucket.bucketCoordinateReference}:${identity.dataFileIdentityReference}`;

    expect(inspectionOutlineAncestorIds(current)).toEqual([
      "file",
      "current-revision",
      "current-state",
      "layout",
      partitionId,
      bucketId,
    ]);
    const rows = projectInspectionOutline(
      current,
      labels,
      new Set(inspectionOutlineAncestorIds(current)),
    );
    expect(rows.find((row) => row.id === fileId)).toMatchObject({ current: true });
    expect(rows.find((row) => row.id.startsWith("account-data-file:"))?.current)
      .not.toBe(true);
  });

  test("keeps one identity under its Manifest Entry and DV Reveal Paths", () => {
    const identityRequest = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: 100,
    };
    const identities = browserPaimonAccountPage(mockPaimonOverview, identityRequest);
    if (identities.kind !== "dataFileIdentities") throw new Error("identity page");

    const occurrences = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "manifestOccurrences",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (occurrences.kind !== "manifestOccurrences") throw new Error("occurrence page");
    const occurrence = occurrences.items[0]!;
    const entries = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "manifestEntries",
      parent: {
        kind: "manifestArtifact",
        manifestArtifactReference: occurrence.manifestArtifactReference,
      },
      offset: 0,
      limit: 100,
    });
    if (entries.kind !== "manifestEntries") throw new Error("entry page");
    const entry = entries.items.find((candidate) => (
      candidate.dataFileIdentityReference !== null
    ))!;
    const manifestIdentity = identities.items.find((candidate) => (
      candidate.dataFileIdentityReference === entry.dataFileIdentityReference
    ))!;
    const manifestPath = {
      kind: "manifestEntry" as const,
      manifestRole: occurrence.role,
      declaringManifestList: occurrence.declaringManifestList,
      manifestOccurrenceReference: occurrence.manifestOccurrenceReference,
      manifestFileName: occurrence.manifestFileName,
      sourceOrdinal: occurrence.sourceOrdinal,
      manifestArtifactReference: occurrence.manifestArtifactReference,
      manifestEntryReference: entry.manifestEntryReference,
      changeKind: entry.changeKind,
      entryFileName: entry.fileName,
    };
    const manifestRoute = {
      root: "file" as const,
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: manifestIdentity.dataFileIdentityReference,
        dataFileName: manifestIdentity.fileName,
        fileReference: manifestIdentity.fileReference,
        within: null,
        accountRequest: identityRequest,
        revealPath: manifestPath,
      }),
    };
    const manifestSession = session({ route: manifestRoute, routePage: identities });
    const manifestAncestors = inspectionOutlineAncestorIds(manifestSession);
    expect(manifestAncestors).toEqual([
      "file",
      "current-revision",
      "metadata-lineage",
      "manifests",
      `manifest-list:${occurrence.role}:${occurrence.declaringManifestList}`,
      `account-manifest:${occurrence.manifestOccurrenceReference}`,
      `manifest-artifact-view:${occurrence.manifestOccurrenceReference}:${occurrence.manifestArtifactReference}`,
      `account-manifest-entry:${entry.manifestEntryReference}`,
    ]);
    const manifestRows = projectInspectionOutline(
      manifestSession,
      labels,
      new Set(manifestAncestors),
    );
    expect(manifestRows.find((row) => (
      row.id === `account-manifest-file:${entry.manifestEntryReference}:${manifestIdentity.dataFileIdentityReference}`
    ))).toMatchObject({ current: true });

    const indexes = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "indexEntries",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (indexes.kind !== "indexEntries") throw new Error("index page");
    const index = indexes.items[0]!;
    const declarations = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "deletionVectors",
      parent: { kind: "indexEntry", indexEntryReference: index.indexEntryReference },
      offset: 0,
      limit: 100,
    });
    if (declarations.kind !== "deletionVectors") throw new Error("declaration page");
    const declaration = declarations.items.find((candidate) => (
      candidate.dataFileIdentityReference !== null
    ))!;
    const dvIdentity = identities.items.find((candidate) => (
      candidate.dataFileIdentityReference === declaration.dataFileIdentityReference
    ))!;
    const dvPath = {
      kind: "deletionVector" as const,
      indexEntryReference: index.indexEntryReference,
      indexLabel: index.indexType,
      declarationReference: declaration.declarationReference,
      declaredFileName: declaration.declaredFileName,
    };
    const dvRoute = {
      root: "file" as const,
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: dvIdentity.dataFileIdentityReference,
        dataFileName: dvIdentity.fileName,
        fileReference: dvIdentity.fileReference,
        within: null,
        accountRequest: identityRequest,
        revealPath: dvPath,
      }),
    };
    const dvSession = session({ route: dvRoute, routePage: identities });
    const dvAncestors = inspectionOutlineAncestorIds(dvSession);
    expect(dvAncestors).toEqual([
      "file",
      "current-revision",
      "current-state",
      "indexes",
      `account-index:${index.indexEntryReference}`,
      `account-deletion-vector:${declaration.declarationReference}`,
    ]);
    const dvRows = projectInspectionOutline(dvSession, labels, new Set(dvAncestors));
    expect(dvRows.find((row) => (
      row.id === `account-deletion-vector-file:${declaration.declarationReference}:${dvIdentity.dataFileIdentityReference}`
    ))).toMatchObject({ current: true });
  });

  test("pins an Index Entry above its selected Deletion Vector after its root page is replaced", () => {
    const indexes = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "indexEntries",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (indexes.kind !== "indexEntries") throw new Error("index page");
    const index = indexes.items[0]!;
    const indexRoute = routeForPaimonIndexEntry(index);
    const declarationsRequest = paimonAccountRequestForRoute(indexRoute);
    if (!declarationsRequest || declarationsRequest.kind !== "deletionVectors") {
      throw new Error("declaration request");
    }
    const declarations = browserPaimonAccountPage(mockPaimonOverview, declarationsRequest);
    if (declarations.kind !== "deletionVectors") throw new Error("declaration page");
    const declaration = declarations.items[0]!;
    const route = routeForPaimonDeletionVector(
      declaration,
      declarationsRequest,
      index.indexType,
    );
    const current = session({ route, routePage: declarations });
    const indexId = `account-index:${index.indexEntryReference}`;
    const declarationId = `account-deletion-vector:${declaration.declarationReference}`;

    expect(inspectionOutlineAncestorIds(current)).toEqual([
      "file",
      "current-revision",
      "current-state",
      "indexes",
      indexId,
    ]);
    const rows = projectInspectionOutline(
      current,
      labels,
      new Set(inspectionOutlineAncestorIds(current)),
    );
    expect(rows.find((row) => row.id === indexId)).toMatchObject({
      label: index.indexType,
      expanded: true,
    });
    expect(rows.find((row) => row.id === declarationId)).toMatchObject({
      label: declaration.declaredFileName,
      current: true,
    });
  });

  test("reveals data-file identities beneath their exact Bucket Coordinate", () => {
    const partitions = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "partitions",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (partitions.kind !== "partitions") throw new Error("partition page");
    const partition = partitions.items[0]!;
    const bucketRequest = {
      kind: "bucketCoordinates" as const,
      parent: {
        kind: "partition" as const,
        partitionReference: partition.partitionReference,
      },
      offset: 0,
      limit: 100,
    };
    const buckets = browserPaimonAccountPage(mockPaimonOverview, bucketRequest);
    if (buckets.kind !== "bucketCoordinates") throw new Error("bucket page");
    const bucket = buckets.items[0]!;
    const identitiesRequest = {
      kind: "dataFileIdentities" as const,
      parent: {
        kind: "bucketCoordinate" as const,
        bucketCoordinateReference: bucket.bucketCoordinateReference,
      },
      offset: 0,
      limit: 100,
    };
    const identities = browserPaimonAccountPage(mockPaimonOverview, identitiesRequest);
    if (identities.kind !== "dataFileIdentities") throw new Error("identity page");
    const current = session({
      routePage: partitions,
      outlinePages: {
        [paimonAccountPageKey(bucketRequest)]: buckets,
        [paimonAccountPageKey(identitiesRequest)]: identities,
      },
    });
    const bucketNode = findNavigationNode(
      projectInspectionNavigation(current, labels),
      `account-bucket:${bucket.bucketCoordinateReference}`,
    );

    expect(bucketNode?.loadRequest).toEqual(identitiesRequest);
    expect(bucketNode?.route && paimonAccountRequestForRoute(bucketNode.route))
      .toEqual(identitiesRequest);
    expect(bucketNode?.children).toHaveLength(identities.items.length);
    expect(bucketNode?.children[0]?.label).toStartWith("Reveal data file · ");
    expect(bucketNode?.children.every((node) => (
      node.id.startsWith(`account-bucket-file:${bucket.bucketCoordinateReference}:`)
      && node.route?.root === "file"
      && node.route.file.kind === "paimonTable"
      && node.route.file.page.page === "data-file"
    ))).toBe(true);
  });

  test("uses the same child request for every routed Outline disclosure", () => {
    const retained: Record<string, PaimonAccountPage> = {};
    const keep = (request: Parameters<typeof browserPaimonAccountPage>[1]) => {
      const page = browserPaimonAccountPage(mockPaimonOverview, request);
      retained[paimonAccountPageKey(request)] = page;
      return page;
    };
    const partitions = keep({
      kind: "partitions",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (partitions.kind !== "partitions") throw new Error("partition page");
    for (const partition of partitions.items) {
      const buckets = keep({
        kind: "bucketCoordinates",
        parent: { kind: "partition", partitionReference: partition.partitionReference },
        offset: 0,
        limit: 100,
      });
      if (buckets.kind !== "bucketCoordinates") throw new Error("bucket page");
      for (const bucket of buckets.items) {
        keep({
          kind: "dataFileIdentities",
          parent: {
            kind: "bucketCoordinate",
            bucketCoordinateReference: bucket.bucketCoordinateReference,
          },
          offset: 0,
          limit: 100,
        });
      }
    }
    const occurrences = keep({
      kind: "manifestOccurrences",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (occurrences.kind !== "manifestOccurrences") throw new Error("occurrence page");
    for (const occurrence of occurrences.items) {
      keep({
        kind: "manifestEntries",
        parent: {
          kind: "manifestArtifact",
          manifestArtifactReference: occurrence.manifestArtifactReference,
        },
        offset: 0,
        limit: 100,
      });
    }
    const indexes = keep({
      kind: "indexEntries",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (indexes.kind !== "indexEntries") throw new Error("index page");
    for (const index of indexes.items) {
      keep({
        kind: "deletionVectors",
        parent: { kind: "indexEntry", indexEntryReference: index.indexEntryReference },
        offset: 0,
        limit: 100,
      });
    }

    const navigation = projectInspectionNavigation(session({
      routePage: partitions,
      outlinePages: retained,
    }), labels);
    const scoped: InspectionNavigationNode[] = [];
    const visit = (nodes: readonly InspectionNavigationNode[]) => {
      for (const node of nodes) {
        if (node.route && node.loadRequest) scoped.push(node);
        visit(node.children);
      }
    };
    visit(navigation);

    expect(scoped.map((node) => node.id)).toContainEqual(
      expect.stringContaining("account-partition:"),
    );
    expect(scoped.map((node) => node.id)).toContainEqual(
      expect.stringContaining("account-bucket:"),
    );
    expect(scoped.map((node) => node.id)).toContainEqual(
      expect.stringContaining("account-manifest:"),
    );
    expect(scoped.map((node) => node.id)).toContainEqual(
      expect.stringContaining("account-index:"),
    );
    for (const node of scoped) {
      expect(paimonAccountRequestForRoute(node.route!)).toEqual(node.loadRequest);
    }
  });

  test("merges the route page and retained Outline pages into an occurrence-to-entry chain", () => {
    const partitions = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "partitions",
      parent: null,
      offset: 0,
      limit: 100,
    });
    const occurrenceRequest = {
      kind: "manifestOccurrences" as const,
      parent: null,
      offset: 0,
      limit: 100,
    };
    const occurrences = browserPaimonAccountPage(mockPaimonOverview, occurrenceRequest);
    if (occurrences.kind !== "manifestOccurrences") throw new Error("occurrence page");
    const occurrence = occurrences.items[0]!;
    const entriesRequest = {
      kind: "manifestEntries" as const,
      parent: {
        kind: "manifestArtifact" as const,
        manifestArtifactReference: occurrence.manifestArtifactReference,
      },
      offset: 0,
      limit: 100,
    };
    const entries = browserPaimonAccountPage(mockPaimonOverview, entriesRequest);
    const current = session({
      routePage: partitions,
      outlinePages: {
        [paimonAccountPageKey(occurrenceRequest)]: occurrences,
        [paimonAccountPageKey(entriesRequest)]: entries,
      },
    });
    const occurrenceId = `account-manifest:${occurrence.manifestOccurrenceReference}`;
    const listId = `manifest-list:${occurrence.role}:${occurrence.declaringManifestList}`;
    const artifactId = `manifest-artifact-view:${occurrence.manifestOccurrenceReference}:${occurrence.manifestArtifactReference}`;
    const rows = projectInspectionOutline(
      current,
      labels,
      new Set([
        "file",
        "current-revision",
        "current-state",
        "metadata-lineage",
        "layout",
        "manifests",
        listId,
        occurrenceId,
        artifactId,
      ]),
    );
    const occurrenceRow = rows.find((row) => row.id === occurrenceId)!;

    expect(rows.some((row) => row.id.startsWith("account-partition:"))).toBe(true);
    expect(occurrenceRow).toMatchObject({
      expandable: true,
      expanded: true,
      loadOnExpand: undefined,
    });
    expect(rows.some((row) => row.id.startsWith("account-manifest-entry:"))).toBe(true);
    expect(occurrenceRow.route && paimonAccountRequestForRoute(occurrenceRow.route))
      .toEqual(entriesRequest);

    const navigation = projectInspectionNavigation(current, labels);
    const manifestSection = findNavigationNode(navigation, "manifests")!;
    const entryNode = findNavigationNode(navigation, entries.kind === "manifestEntries"
      ? `account-manifest-entry:${entries.items[0]?.manifestEntryReference}`
      : "missing");
    expect(entryNode?.id).toStartWith("account-manifest-entry:");
    const quick = projectQuickInspectionNavigation(current, labels);
    expect(quick.some((item) => item.id.startsWith("account-manifest-entry:"))).toBe(false);
    expect(quick.some((item) => item.id.startsWith("account-manifest:"))).toBe(false);
    expect(quick.some((item) => item.id.startsWith("account-data-file:"))).toBe(false);
    expect(quick.some((item) => item.id === manifestSection.id)).toBe(true);
    expect(quick.find((item) => item.id === manifestSection.id)?.path).toBe(
      `${mockPaimonOverview.sourceName} › ${labels.currentRevision} › ${labels.metadataLineage} › ${labels.manifests}`,
    );
    expect(quick.some((item) => item.id === "capabilities")).toBe(false);
  });

  test("projects active ORC identities with their format-native root route", () => {
    const identityRequest = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: 100,
    };
    const identities = browserPaimonAccountPage(mockPaimonOverview, identityRequest);
    if (identities.kind !== "dataFileIdentities") throw new Error("identity page");
    const orc = identities.items.find((item) => (
      item.fileFormat === "orc" && item.structureAvailability.status === "available"
    ));
    if (!orc) throw new Error("active ORC identity");
    const current = session({ routePage: identities });

    const navigation = projectInspectionNavigation(current, labels);
    const dataFiles = findNavigationNode(navigation, "data-files")!;
    const node = dataFiles.children.find((candidate) => (
      candidate.id === `account-data-file:${orc.dataFileIdentityReference}`
    ));

    expect(node?.route).toMatchObject({
      file: {
        page: {
          page: "data-file",
          physical: { kind: "orcFile", page: { page: "stripes" } },
        },
      },
    });
  });

  test("loads one occurrence's shared Artifact entries without navigating", async () => {
    const occurrenceRequest = {
      kind: "manifestOccurrences" as const,
      parent: null,
      offset: 0,
      limit: 100,
    };
    const occurrences = browserPaimonAccountPage(mockPaimonOverview, occurrenceRequest);
    if (occurrences.kind !== "manifestOccurrences") throw new Error("occurrence page");
    const occurrence = occurrences.items[0]!;
    const calls: Array<[unknown, unknown]> = [];
    const current = session({
      routePage: null,
      outlinePages: {
        [paimonAccountPageKey(occurrenceRequest)]: occurrences,
      },
      actions: {
        targetKind: "paimonTable",
        async loadCurrentRevisionPage(request, owner) {
          calls.push([request, owner]);
        },
      } as PaimonInspectorActions,
    });
    const occurrenceId = `account-manifest:${occurrence.manifestOccurrenceReference}`;
    const listId = `manifest-list:${occurrence.role}:${occurrence.declaringManifestList}`;
    const row = projectInspectionOutline(
      current,
      labels,
      new Set(["file", "current-revision", "metadata-lineage", "manifests", listId]),
    ).find((candidate) => candidate.id === occurrenceId)!;
    const navigated: unknown[] = [];

    expect(row.loadOnExpand).toMatchObject({
      kind: "paimonAccount",
      request: {
        kind: "manifestEntries",
        parent: {
          kind: "manifestArtifact",
          manifestArtifactReference: occurrence.manifestArtifactReference,
        },
      },
    });
    await loadInspectionOutlineRow(current, row, (route) => navigated.push(route));
    expect(calls).toEqual([[row.loadOnExpand && "request" in row.loadOnExpand
      ? row.loadOnExpand.request
      : null, "outline"]]);
    expect(navigated).toEqual([]);
  });
});
