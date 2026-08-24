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
import { projectInspectionNavigation } from "../src/components/workbench/inspectionNavigationModel";
import { isStructuralQuickNavigationItem } from "../src/components/workbench/StructuralQuickNavigation";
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
} from "../src/workbench/inspectionRoute";
import {
  formatPaimonPartitionValues,
  paimonAccountPageKey,
} from "../src/workbench/paimonCurrentRevisionState";

const labels: InspectionNavigationLabels = {
  ariaLabel: "Paimon outline",
  fileOverview: "File",
  schema: "Schema",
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
  snapshot: "Snapshot",
  currentRevision: "Current Revision",
  manifests: "Manifests",
  dataFiles: "Data files",
  dataFile: "Data File",
  layout: "Partitions & buckets",
  partitionIdentity: "Partition identity",
  bucketCoordinate: (mode, bucket) => `${mode} · bucket ${bucket}`,
  changelog: "Changelog",
  indexes: "Indexes",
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

describe("Current Revision Outline projection", () => {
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
    const rows = projectInspectionOutline(current, labels, new Set(["file"]));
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
      new Set(["file", "layout"]),
    );
    expect(rows.map((row) => row.id)).toContain("current-revision");
    expect(rows.map((row) => row.id)).toContain("manifests");
    expect(rows.map((row) => row.id)).toContain("changelog");
    expect(rows.map((row) => row.id)).toContain("indexes");
    expect(rows.some((row) => row.id.startsWith("account-partition:"))).toBe(true);
    expect(inspectionOutlineAncestorIds(current)).toEqual(["file"]);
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
    const route = {
      root: "file" as const,
      file: paimonRoute({
        page: "layout",
        partitionReference: partition.partitionReference,
        partitionLabel,
        bucketReference: bucket.bucketCoordinateReference,
        accountRequest: bucketRequest,
      }),
    };
    const current = session({ route, routePage: buckets });
    const partitionId = `account-partition:${partition.partitionReference}`;
    const bucketId = `account-bucket:${bucket.bucketCoordinateReference}`;

    expect(inspectionOutlineAncestorIds(current)).toEqual([
      "file",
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
      depth: 3,
    });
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
    const rows = projectInspectionOutline(
      current,
      labels,
      new Set(["file", "layout", "manifests", occurrenceId]),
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
    const manifestSection = navigation[0]!.children.find((node) => node.id === "manifests")!;
    const entryNode = manifestSection.children[0]?.children[0];
    expect(entryNode?.id).toStartWith("account-manifest-entry:");
    expect(isStructuralQuickNavigationItem(entryNode!)).toBe(false);
    expect(isStructuralQuickNavigationItem(manifestSection.children[0]!)).toBe(false);
    expect(isStructuralQuickNavigationItem({ id: "account-data-file:identity-0" })).toBe(false);
    expect(isStructuralQuickNavigationItem(manifestSection)).toBe(true);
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
    const dataFiles = navigation[0]!.children.find((node) => node.id === "data-files")!;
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
    const row = projectInspectionOutline(
      current,
      labels,
      new Set(["file", "manifests"]),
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
