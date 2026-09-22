import { describe, expect, test } from "bun:test";
import {
  mockAvroBlockPage,
  mockAvroSchemaPage,
  mockOrcColumnPage,
  mockOrcSchemaPage,
  mockOrcStreamPage,
  mockOrcStripePage,
} from "../src/api/formatBrowserFixtures";
import {
  browserPaimonAccountPage,
  browserPaimonCurrentRevisionRoot,
} from "../src/api/paimonBrowserFixtures";
import {
  inspectionOutlineAncestorIds,
  projectInspectionOutline as projectInspectionOutlineWith,
} from "../src/components/workbench/inspectionOutlineModel";
import {
  inspectionOutlineRowVisual,
  loadInspectionOutlineRow,
} from "../src/components/workbench/InspectionSessionOutline";
import {
  projectInspectionNavigation as projectInspectionNavigationWith,
  projectQuickInspectionNavigation as projectQuickInspectionNavigationWith,
  type InspectionNavigationNode,
} from "../src/components/workbench/inspectionNavigationModel";
import { projectActiveTabTools as projectActiveTabToolsWith } from "../src/components/workbench/activeTabTools";
import {
  makeMockColumnChunks,
  makeMockParquetPages,
  mockPaimonOverview,
  mockRowGroups,
} from "../src/mockData";
import type {
  InspectionNavigationLabels,
} from "../src/components/workbench/inspectionNavigationModel";
import type {
  FileTabRoute,
  InspectionSessionBinding,
  PaimonAccountPage,
  PaimonInspectorData,
  PaimonInspectorActions,
  PaimonOutlineStructureProjection,
} from "../src/types";
import {
  paimonAccountRequestForRoute,
  paimonRoute,
  routeForPaimonBucketCoordinate,
  routeForPaimonDeletionVector,
  routeForPaimonDataFileIdentity,
  routeForPaimonIndexEntry,
} from "../src/workbench/inspectionRoute";
import {
  formatPaimonPartitionValues,
  paimonAccountPageKey,
} from "../src/workbench/paimonCurrentRevisionState";
import { paimonOutlineDataFileRoute } from "../src/workbench/paimonOutlineStructureState";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
} from "../src/workbench/workspaceReducer";
import { projectSessionState } from "../src/workbench/workspaceSelectors";
import { evidenceWindowRows } from "../src/evidenceWindow";
import {
  createReducedFormatFrontendsForTest,
  createCompleteFormatFrontendsForTest,
} from "../src/formats/frontend";

const completeFormatFrontends = createCompleteFormatFrontendsForTest();
/** Test-local default: production call sites read the live realm directory. */
const projectActiveTabTools = (
  a0: Parameters<typeof projectActiveTabToolsWith>[0],
  capabilities: Parameters<typeof projectActiveTabToolsWith>[1] = completeFormatFrontends,
) => projectActiveTabToolsWith(a0, capabilities);

/** Test-local default: production call sites read the live realm directory. */
const projectQuickInspectionNavigation = (
  a0: Parameters<typeof projectQuickInspectionNavigationWith>[0], a1: Parameters<typeof projectQuickInspectionNavigationWith>[1],
  capabilities: Parameters<typeof projectQuickInspectionNavigationWith>[2] = completeFormatFrontends,
) => projectQuickInspectionNavigationWith(a0, a1, capabilities);

/** Test-local default: production call sites read the live realm directory. */
const projectInspectionNavigation = (
  a0: Parameters<typeof projectInspectionNavigationWith>[0], a1: Parameters<typeof projectInspectionNavigationWith>[1],
  capabilities: Parameters<typeof projectInspectionNavigationWith>[2] = completeFormatFrontends,
) => projectInspectionNavigationWith(a0, a1, capabilities);

/** Test-local default: production call sites read the live realm directory. */
const projectInspectionOutline = (
  a0: Parameters<typeof projectInspectionOutlineWith>[0], a1: Parameters<typeof projectInspectionOutlineWith>[1], a2: Parameters<typeof projectInspectionOutlineWith>[2],
  capabilities: Parameters<typeof projectInspectionOutlineWith>[3] = completeFormatFrontends,
) => projectInspectionOutlineWith(a0, a1, a2, capabilities);

import { parquetPageCollectionKey } from "../src/workbench/previewScope";

const labels: InspectionNavigationLabels = {
  ariaLabel: "Paimon outline",
  fileOverview: "File",
  schema: "Bound schema",
  formatSchema: "Schema",
  rowGroups: "Row Groups",
  revision: "Revision",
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
  orcStripes: "Stripes",
  orcStripe: (value) => `Stripe ${value}`,
  orcColumn: (value) => `Column ${value}`,
  orcStream: (value) => `Stream ${value}`,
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
  hudi: {
    boundInstant: "Bound Instant",
    contract: "Table / Key Contract",
    timeline: "Active / LSM Timeline",
    instantMetadata: "Instant Metadata",
    partitions: "Partitions",
    fileGroups: "File Groups",
    fileSlices: "File Slices",
    artifacts: "Base / Log Artifacts",
    logBlocks: "Native Log Blocks",
    activeBaseFiles: "Active Base Files",
    operations: "Operations",
    capabilities: "Capabilities",
    providerInventory: "Provider Inventory",
    resourceAccount: "Resource Account",
    rawValues: "Raw Retained Values",
  },
  delta: {
    boundVersion: "Bound Version",
    protocol: "Protocol & Features",
    metadata: "Metadata & Schema",
    capabilities: "Capabilities",
    logArtifacts: "Log & Checkpoint Ledger",
    actionOccurrences: "Action Occurrences",
    cdf: "Change Data Feed",
    activeFiles: "Active Files",
    tombstones: "Tombstones",
    providerInventory: "Provider Inventory",
  },
  avroHeader: "Header",
  avroBlocks: "Data Blocks",
  avroBlock: (block) => `Data Block ${block}`,
  csvContract: "CSV read contract",
  iceberg: {
    boundSnapshot: "Bound Snapshot",
    schema: "Selected Schema",
    partitionSpecs: "Partition Specs",
    sortOrders: "Sort Orders",
    manifestOccurrences: "Manifest Occurrences",
    manifestArtifacts: "Manifest Artifacts",
    fileIdentities: "File Identities",
    retainedValues: "Retained Values",
    occurrence: (ordinal) => `Occurrence ${ordinal}`,
    entry: (ordinal) => `Entry ${ordinal}`,
  },
};

function session(options: {
  // A File Tab's Route, which is every Route but a Run's. The bare
  // `InspectionRoute` would let a Run Route into a binding that cannot hold one.
  route?: FileTabRoute;
  routePage?: PaimonAccountPage | null;
  outlinePages?: Record<string, PaimonAccountPage>;
  outlineStructure?: PaimonOutlineStructureProjection;
  nested?: PaimonInspectorData["nested"];
  actions?: PaimonInspectorActions;
} = {}): InspectionSessionBinding {
  const route = options.route
    ?? { root: "file" as const, file: paimonRoute({ page: "layout" }) };
  const page = options.routePage === undefined
    ? browserPaimonAccountPage(mockPaimonOverview, {
        kind: "partitions",
        parent: null,
        offset: 0,
        limit: evidenceWindowRows(),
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
      presentation: { state: "live" as const },
      resourceReport: "notReported" as const,
      hasError: false,
      closing: false,
      route,
    },
    route,
    data: {
      quickLook: {},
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
        outlineStructure: options.outlineStructure
          ?? { files: [], pending: [], errors: {} },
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
      nested: options.nested ?? null,
      nestedOrc: null,
      nestedAvro: null,
      preview: null,
      pageDetail: null,
      query: null,
    },
    latestRun: null,
    ui: {
      quickLookExpanded: [],
      quickLookHover: null,
      quickLookRowFilter: {},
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

function nestedLevels(): NonNullable<PaimonInspectorData["nested"]> {
  const columns = makeMockColumnChunks(0);
  const pages = makeMockParquetPages(0, 0);
  return {
    rowGroups: mockRowGroups,
    rowGroupOffset: 0,
    rowGroupLimit: 100,
    rowGroupTotal: mockRowGroups.length,
    columnPaths: Object.fromEntries(columns.map((column) => [
      column.ordinal,
      column.path,
    ])),
    columnChunks: {
      0: {
        status: "available",
        offset: 0,
        limit: 100,
        total: columns.length,
        items: columns,
      },
    },
    pages: {
      [parquetPageCollectionKey(0, 0)]: {
        status: "available",
        rowGroup: 0,
        column: 0,
        offset: 0,
        limit: 100,
        total: pages.length,
        items: pages,
        warnings: [],
      },
    },
  };
}

describe("Bound Revision Outline projection", () => {
  test("admits a Paimon-owned Parquet child without standalone Parquet functions", () => {
    const request = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: evidenceWindowRows(),
    };
    const identities = browserPaimonAccountPage(mockPaimonOverview, request);
    if (identities.kind !== "dataFileIdentities") throw new Error("identity page");
    const identity = identities.items.find((item) => item.fileFormat === "parquet")!;
    const route = {
      root: "file" as const,
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: identity.dataFileIdentityReference,
        dataFileName: identity.fileName,
        fileReference: identity.fileReference,
        within: { page: "row-groups" },
        accountRequest: request,
      }),
    };
    const admitted = createReducedFormatFrontendsForTest({
      declared: [
        "paimon.recognize",
        "paimon.open",
        "paimon.membership",
        "paimon.child.parquet.structure",
      ],
    });
    const current = session({
      route,
      routePage: identities,
      nested: nestedLevels(),
    });
    const navigation = projectInspectionNavigation(current, labels, admitted);
    const identityNode = findNavigationNode(
      navigation,
      `account-data-file:${identity.dataFileIdentityReference}`,
    );

    expect(admitted.capability("parquet.open").callability).toEqual({
      state: "unavailable", reason: "notDeclared", entryReference: null, code: null,
    });
    expect(identityNode?.children[0]).toMatchObject({
      id: "nested-row-groups",
      route: {
        file: {
          kind: "paimonTable",
          page: { within: { page: "row-groups" } },
        },
      },
    });

    const expandedIds = new Set([
      "file",
      "current-revision",
      "current-state",
      "data-files",
      `account-data-file:${identity.dataFileIdentityReference}`,
    ]);
    const rows = projectInspectionOutline(current, labels, expandedIds, admitted);
    expect(rows.some((row) => row.id === "query")).toBe(false);
    expect(rows.find((row) => row.id === "current-revision")?.route).toBeNull();
    expect(rows.find((row) => (
      row.id === `paimon-row-groups:${identity.dataFileIdentityReference}`
    ))).toMatchObject({
      route: { file: { kind: "paimonTable" } },
      expandable: true,
    });

    const membershipOnly = createReducedFormatFrontendsForTest({
      declared: [
        "paimon.recognize",
        "paimon.open",
        "paimon.membership",
      ],
    });
    const blocked = projectInspectionOutline(
      current,
      labels,
      expandedIds,
      membershipOnly,
    );
    expect(blocked.some((row) => (
      row.id === `paimon-row-groups:${identity.dataFileIdentityReference}`
    ))).toBe(false);
    expect(blocked.find((row) => (
      row.id === `account-data-file:${identity.dataFileIdentityReference}`
    ))).toMatchObject({
      expandable: false,
      expanded: false,
      loadOnExpand: undefined,
    });
  });

  test("gates Paimon logical and retained-format child Preview independently", () => {
    const logicalOnly = createReducedFormatFrontendsForTest({
      declared: ["paimon.recognize", "paimon.open"],
    });
    expect(projectActiveTabTools(session({
      route: { root: "file", file: paimonRoute({ page: "overview" }) },
    }), logicalOnly)).toMatchObject({
      availableViews: ["workspaceExplorer", "activeTabOutline", "evidence"],
      preview: null,
    });
    // Preview remains one fixed File-Tab Tool under ADR-0040 even on a route
    // with no Preview action. `notApplicable` removes the button, not the empty
    // Tool identity or its remembered placement.
    expect(projectActiveTabTools(session({
      route: { root: "file", file: paimonRoute({ page: "manifests" }) },
    }), logicalOnly).availableViews).toContain("preview");

    const request = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: evidenceWindowRows(),
    };
    const identities = browserPaimonAccountPage(mockPaimonOverview, request);
    if (identities.kind !== "dataFileIdentities") throw new Error("identity page");
    const identity = identities.items.find((item) => item.fileFormat === "orc")!;
    const topLevelOrc = session({
      routePage: identities,
      route: {
        root: "file",
        file: paimonRoute({
          page: "data-file",
          dataFileIdentityReference: identity.dataFileIdentityReference,
          dataFileName: identity.fileName,
          fileReference: identity.fileReference,
          within: null,
          physical: null,
          accountRequest: request,
        }),
      },
    });
    const childStructureOnly = createReducedFormatFrontendsForTest({
      declared: [
        "paimon.recognize",
        "paimon.open",
        "paimon.membership",
        "paimon.child.orc.structure",
      ],
    });
    const childPreview = createReducedFormatFrontendsForTest({
      declared: [
        "paimon.recognize",
        "paimon.open",
        "paimon.membership",
        "paimon.child.orc.structure",
        "paimon.child.orc.preview",
      ],
    });

    expect(projectActiveTabTools(topLevelOrc, childStructureOnly).availableViews)
      .not.toContain("preview");
    expect(projectActiveTabTools(topLevelOrc, childPreview).availableViews)
      .toContain("preview");
    expect(childPreview.capability("parquet.preview").callability.state).toBe("unavailable");

    const contradicted = session({
      routePage: identities,
      route: {
        root: "file",
        file: paimonRoute({
          page: "data-file",
          dataFileIdentityReference: identity.dataFileIdentityReference,
          dataFileName: identity.fileName,
          fileReference: identity.fileReference,
          within: { page: "overview" },
          physical: null,
          accountRequest: request,
        }),
      },
    });
    expect(() => projectActiveTabTools(contradicted, childPreview))
      .toThrow("retained identity resolves orc");
  });

  test("removes Paimon Parquet Physical entries when child introspection is not selected", () => {
    const request = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: evidenceWindowRows(),
    };
    const identities = browserPaimonAccountPage(mockPaimonOverview, request);
    if (identities.kind !== "dataFileIdentities") throw new Error("identity page");
    const identity = identities.items.find((item) => item.fileFormat === "parquet")!;
    if (identity.fileReference === null) throw new Error("Expected readable Parquet identity");
    const levels = nestedLevels();
    const page = levels.pages[parquetPageCollectionKey(0, 0)]?.items[0];
    if (!page) throw new Error("Expected retained Parquet Page");
    const route = {
      root: "file" as const,
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: identity.dataFileIdentityReference,
        dataFileName: identity.fileName,
        fileReference: identity.fileReference,
        within: {
          page: "page",
          rowGroup: 0,
          column: 0,
          parquetPage: page.ordinal,
        },
        accountRequest: request,
      }),
    };
    const current = session({ route, routePage: identities, nested: levels });
    if (current.data.targetKind !== "paimonTable") throw new Error("Paimon data");
    current.data.pageDetail = {
      requestId: "paimon-detail",
      subjectKey: `file:${identity.fileReference}`,
      rowGroup: 0,
      column: 0,
      page: page.ordinal,
      data: null,
      loading: true,
      error: null,
    };
    const withoutIntrospection = createReducedFormatFrontendsForTest({
      declared: [
        "paimon.recognize",
        "paimon.open",
        "paimon.membership",
        "paimon.child.parquet.structure",
        "paimon.child.parquet.preview",
      ],
    });

    expect(projectActiveTabTools(current).physicalEntries?.kind).toBe("pageDetail");
    expect(projectActiveTabTools(current, withoutIntrospection)).toMatchObject({
      availableViews: [
        "workspaceExplorer",
        "activeTabOutline",
        "evidence",
        "preview",
      ],
      physicalEntries: null,
    });
  });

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
      limit: evidenceWindowRows(),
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

  test("keeps an opened data-file structure expandable after the Editor moves away", async () => {
    const request = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: evidenceWindowRows(),
    };
    const identities = browserPaimonAccountPage(mockPaimonOverview, request);
    if (identities.kind !== "dataFileIdentities") throw new Error("identity page");
    const identity = identities.items.find((item) => item.fileFormat === "parquet")!;
    const openedRoute = {
      root: "file" as const,
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: identity.dataFileIdentityReference,
        dataFileName: identity.fileName,
        fileReference: identity.fileReference,
        within: null,
        accountRequest: request,
      }),
    };
    const levels: NonNullable<PaimonInspectorData["nested"]> = {
      rowGroups: [],
      rowGroupOffset: 0,
      rowGroupLimit: 100,
      rowGroupTotal: 2,
      columnPaths: {},
      columnChunks: {},
      pages: {},
    };
    const expandedIds = new Set([
      "file",
      "current-revision",
      "current-state",
      "data-files",
      `account-data-file:${identity.dataFileIdentityReference}`,
    ]);
    const opened = session({ route: openedRoute, routePage: identities, nested: levels });
    expect(projectInspectionOutline(opened, labels, expandedIds).find((row) => (
      row.id === `account-data-file:${identity.dataFileIdentityReference}`
    ))).toMatchObject({ expandable: true, expanded: true });

    const dataFile = paimonOutlineDataFileRoute(openedRoute);
    if (!dataFile) throw new Error("Outline data file route");
    const structureRequests: unknown[] = [];
    const movedAway = session({
      route: { root: "file", file: paimonRoute({ page: "snapshot" }) },
      routePage: null,
      outlinePages: {},
      outlineStructure: {
        files: [{
          dataFile,
          structure: {
            kind: "parquetFile",
            rowGroupPages: [],
            columnChunkPages: [],
            pagePages: [],
          },
        }],
        pending: [],
        errors: {},
      },
      actions: {
        targetKind: "paimonTable",
        async loadOutlineStructure(request) {
          structureRequests.push(request);
        },
      } as PaimonInspectorActions,
    });
    const rows = projectInspectionOutline(movedAway, labels, expandedIds);
    expect(rows.find((row) => (
      row.id === `account-data-file:${identity.dataFileIdentityReference}`
    ))).toMatchObject({ expandable: true, expanded: true });
    const rowGroups = rows.find((row) => (
      row.id === `paimon-row-groups:${identity.dataFileIdentityReference}`
    ));
    expect(rowGroups).toMatchObject({
      depth: 5,
      expandable: true,
      loadOnExpand: { kind: "paimonStructure" },
    });
    const navigated: unknown[] = [];
    await loadInspectionOutlineRow(
      movedAway,
      rowGroups!,
      (route) => navigated.push(route),
    );
    expect(structureRequests).toEqual([
      rowGroups?.loadOnExpand && "request" in rowGroups.loadOnExpand
        ? rowGroups.loadOnExpand.request
        : null,
    ]);
    expect(navigated).toEqual([]);
  });

  test("projects one cached Paimon child through Row Group, Column Chunk, Page, and Stored payload", () => {
    const request = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: evidenceWindowRows(),
    };
    const identities = browserPaimonAccountPage(mockPaimonOverview, request);
    if (identities.kind !== "dataFileIdentities") throw new Error("identity page");
    const identity = identities.items.find((item) => item.fileFormat === "parquet")!;
    const dataFile = paimonOutlineDataFileRoute({
      root: "file",
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: identity.dataFileIdentityReference,
        dataFileName: identity.fileName,
        fileReference: identity.fileReference,
        within: null,
        accountRequest: request,
      }),
    });
    if (!dataFile) throw new Error("Outline data file route");
    const columns = makeMockColumnChunks(0);
    const pages = makeMockParquetPages(0, 0);
    const outlineStructure: PaimonOutlineStructureProjection = {
      files: [{
        dataFile,
        structure: {
          kind: "parquetFile",
          rowGroupPages: [{
            offset: 0,
            limit: evidenceWindowRows(),
            total: 1,
            items: [mockRowGroups[0]],
          }],
          columnChunkPages: [{
            rowGroup: 0,
            page: {
              status: "available",
              offset: 0,
              limit: 256,
              total: columns.length,
              items: columns,
            },
          }],
          pagePages: [{
            status: "available",
            rowGroup: 0,
            column: 0,
            offset: 0,
            limit: evidenceWindowRows(),
            total: pages.length,
            items: pages,
            warnings: [],
          }],
        },
      }],
      pending: [],
      errors: {},
    };
    const identityId = identity.dataFileIdentityReference;
    const expanded = new Set([
      "file",
      "current-revision",
      "current-state",
      "data-files",
      `account-data-file:${identityId}`,
      `paimon-row-groups:${identityId}`,
      `paimon-row-group:${identityId}:0`,
      `paimon-column:${identityId}:0:0`,
      `paimon-page:${identityId}:0:0:0`,
    ]);
    const structuralRows = (route: FileTabRoute) => (
      projectInspectionOutline(
        session({ route, routePage: null, outlineStructure }),
        labels,
        expanded,
      ).map(({ id, depth, expandable, expanded: isExpanded }) => ({
        id,
        depth,
        expandable,
        expanded: isExpanded,
      }))
    );
    const snapshotRows = structuralRows({
      root: "file",
      file: paimonRoute({ page: "snapshot" }),
    });
    expect(snapshotRows).toContainEqual(expect.objectContaining({
      id: `paimon-row-group:${identityId}:0`,
      expandable: true,
      expanded: true,
    }));
    expect(snapshotRows).toContainEqual(expect.objectContaining({
      id: `paimon-column:${identityId}:0:0`,
      expandable: true,
      expanded: true,
    }));
    expect(snapshotRows).toContainEqual(expect.objectContaining({
      id: `paimon-page:${identityId}:0:0:0`,
      expandable: true,
      expanded: true,
    }));
    expect(snapshotRows).toContainEqual(expect.objectContaining({
      id: `paimon-page:${identityId}:0:0:0:stored-payload`,
      expandable: false,
    }));
    expect(structuralRows({ root: "query" })).toEqual(snapshotRows);

    const storedRoute: InspectionSessionBinding["route"] = {
      root: "file",
      file: paimonRoute({
        ...dataFile,
        within: {
          page: "page-stored-payload",
          rowGroup: 0,
          column: 0,
          parquetPage: 0,
        },
      }),
    };
    const storedSession = session({
      route: storedRoute,
      routePage: null,
      outlineStructure,
    });
    expect(inspectionOutlineAncestorIds(storedSession)).toEqual([
      "file",
      "current-revision",
      "current-state",
      "data-files",
      `account-data-file:${identityId}`,
      `paimon-row-groups:${identityId}`,
      `paimon-row-group:${identityId}:0`,
      `paimon-column:${identityId}:0:0`,
      `paimon-page:${identityId}:0:0:0`,
    ]);
    expect(projectInspectionOutline(
      storedSession,
      labels,
      new Set(inspectionOutlineAncestorIds(storedSession)),
    ).find((row) => row.id === `paimon-page:${identityId}:0:0:0:stored-payload`))
      .toMatchObject({ current: true });
  });

  test("offers an uncached Row Group a disclosure that fetches its columns", () => {
    // The legacy Outline refused a triangle here, and was right to: it had no
    // way to fetch, so a triangle over uncached Column Chunks opened onto
    // nothing. This projection inverts that rule rather than inheriting it,
    // because it has somewhere to put the fetch — the disclosure carries a
    // `loadOnExpand`, so the promise the triangle makes is one expanding keeps.
    const request = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: evidenceWindowRows(),
    };
    const identities = browserPaimonAccountPage(mockPaimonOverview, request);
    if (identities.kind !== "dataFileIdentities") throw new Error("identity page");
    const identity = identities.items.find((item) => item.fileFormat === "parquet")!;
    const dataFile = paimonOutlineDataFileRoute({
      root: "file",
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: identity.dataFileIdentityReference,
        dataFileName: identity.fileName,
        fileReference: identity.fileReference,
        within: null,
        accountRequest: request,
      }),
    });
    if (!dataFile) throw new Error("Outline data file route");
    // The Row Group is listed; no Column Chunk page answers for it.
    const outlineStructure: PaimonOutlineStructureProjection = {
      files: [{
        dataFile,
        structure: {
          kind: "parquetFile",
          rowGroupPages: [{
            offset: 0,
            limit: evidenceWindowRows(),
            total: 1,
            items: [mockRowGroups[0]],
          }],
          columnChunkPages: [],
          pagePages: [],
        },
      }],
      pending: [],
      errors: {},
    };
    const identityId = identity.dataFileIdentityReference;
    const rows = projectInspectionOutline(
      session({ route: { root: "query" }, routePage: null, outlineStructure }),
      labels,
      new Set([
        "file",
        "current-revision",
        "current-state",
        "data-files",
        `account-data-file:${identityId}`,
        `paimon-row-groups:${identityId}`,
        `paimon-row-group:${identityId}:0`,
      ]),
    );

    expect(rows.find((row) => row.id === `paimon-row-group:${identityId}:0`))
      .toMatchObject({
        expandable: true,
        loadOnExpand: { kind: "paimonStructure" },
      });
  });

  test("levels an Outline row by what it is, not by what its id spells", () => {
    // Every nested id carries its data file's identity reference, and that
    // reference is itself a path with `manifest` and `bucket` in it. A level
    // read off the id string would call a Row Group a Manifest.
    const request = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: evidenceWindowRows(),
    };
    const identities = browserPaimonAccountPage(mockPaimonOverview, request);
    if (identities.kind !== "dataFileIdentities") throw new Error("identity page");
    const identity = identities.items.find((item) => item.fileFormat === "parquet")!;
    const dataFile = paimonOutlineDataFileRoute({
      root: "file",
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: identity.dataFileIdentityReference,
        dataFileName: identity.fileName,
        fileReference: identity.fileReference,
        within: null,
        accountRequest: request,
      }),
    });
    if (!dataFile) throw new Error("Outline data file route");
    const columns = makeMockColumnChunks(0);
    const outlineStructure: PaimonOutlineStructureProjection = {
      files: [{
        dataFile,
        structure: {
          kind: "parquetFile",
          rowGroupPages: [{
            offset: 0,
            limit: evidenceWindowRows(),
            total: 1,
            items: [mockRowGroups[0]],
          }],
          columnChunkPages: [{
            rowGroup: 0,
            page: {
              status: "available",
              offset: 0,
              limit: 256,
              total: columns.length,
              items: columns,
            },
          }],
          pagePages: [],
        },
      }],
      pending: [],
      errors: {},
    };
    const identityId = identity.dataFileIdentityReference;
    const current = session({
      route: { root: "query" },
      routePage: null,
      outlineStructure,
    });
    const rows = projectInspectionOutline(current, labels, new Set([
      "file",
      "current-revision",
      "current-state",
      "data-files",
      `account-data-file:${identityId}`,
      `paimon-row-groups:${identityId}`,
      `paimon-row-group:${identityId}:0`,
    ]));

    const rowGroup = rows.find((row) => row.id === `paimon-row-group:${identityId}:0`)!;
    const column = rows.find((row) => row.id === `paimon-column:${identityId}:0:0`)!;
    expect(rowGroup).toBeDefined();
    expect(column).toBeDefined();
    // The route names the level, so the row declares none — and the visual is
    // read off the route rather than off the id these two share a prefix of.
    expect(rowGroup.level).toBeUndefined();
    expect(column.level).toBeUndefined();
    expect(inspectionOutlineRowVisual(current, rowGroup))
      .toEqual({ icon: "rowGroup", tone: "row-group" });
    expect(inspectionOutlineRowVisual(current, column))
      .toEqual({ icon: "columnChunk", tone: "column-chunk" });
  });

  test("keeps an opened Row Group branch after another Row Group replaces the Editor window", () => {
    const request = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: evidenceWindowRows(),
    };
    const identities = browserPaimonAccountPage(mockPaimonOverview, request);
    if (identities.kind !== "dataFileIdentities") throw new Error("identity page");
    const identity = identities.items.find((item) => (
      item.fileFormat === "parquet"
      && item.structureAvailability.status === "available"
      && item.fileReference !== null
    ));
    if (!identity) throw new Error("Parquet identity");
    const dataFile = paimonOutlineDataFileRoute(
      routeForPaimonDataFileIdentity(identity, request),
    );
    if (!dataFile) throw new Error("Outline data file route");
    const routeForColumn = (rowGroup: number) => ({
      root: "file" as const,
      file: paimonRoute({
        ...dataFile,
        within: { page: "column-chunk" as const, rowGroup, column: 0 },
      }),
    });
    const sessionId = "session-outline-row-groups";
    let state = inspectorWorkspaceReducer(createInspectorWorkspaceState(), {
      type: "session/opened",
      placement: "current",
      session: {
        overview: { ...mockPaimonOverview, sessionId },
        openedAt: "2026-08-25T00:00:00Z",
        route: routeForColumn(0),
      },
    });
    const dispatch = (action: Parameters<typeof inspectorWorkspaceReducer>[1]) => {
      state = inspectorWorkspaceReducer(state, action);
    };
    const loadRowGroups = () => {
      dispatch({
        type: "metadata/row-groups-started",
        sessionId,
        requestId: "rows",
        subjectKey: `file:${identity.fileReference}`,
        offset: 0,
        limit: evidenceWindowRows(),
      });
      dispatch({
        type: "metadata/row-groups-loaded",
        sessionId,
        requestId: "rows",
        subjectKey: `file:${identity.fileReference}`,
        page: {
          offset: 0,
          limit: evidenceWindowRows(),
          total: 2,
          items: [
            { ...mockRowGroups[0], ordinal: 0 },
            { ...mockRowGroups[0], ordinal: 1 },
          ],
        },
      });
    };
    const loadColumns = (rowGroup: number, requestId: string) => {
      const columns = makeMockColumnChunks(rowGroup);
      dispatch({
        type: "metadata/column-chunks-started",
        sessionId,
        requestId,
        subjectKey: `file:${identity.fileReference}`,
        rowGroup,
        offset: 0,
        limit: 256,
      });
      dispatch({
        type: "metadata/column-chunks-loaded",
        sessionId,
        requestId,
        subjectKey: `file:${identity.fileReference}`,
        rowGroup,
        page: {
          status: "available",
          offset: 0,
          limit: 256,
          total: columns.length,
          items: columns,
        },
      });
    };
    const loadPages = (rowGroup: number, requestId: string) => {
      const route = routeForColumn(rowGroup);
      const pages = makeMockParquetPages(rowGroup, 0);
      dispatch({
        type: "metadata/pages-started",
        sessionId,
        requestId,
        route,
        rowGroup,
        column: 0,
        offset: 0,
        limit: evidenceWindowRows(),
      });
      dispatch({
        type: "metadata/pages-loaded",
        sessionId,
        requestId,
        route,
        page: {
          status: "available",
          rowGroup,
          column: 0,
          offset: 0,
          limit: evidenceWindowRows(),
          total: pages.length,
          items: pages,
          warnings: [],
        },
      });
    };

    loadRowGroups();
    loadColumns(0, "columns-a");
    loadPages(0, "pages-a");
    dispatch({
      type: "tab/navigate",
      sourceTabId: sessionId,
      route: routeForColumn(1),
    });
    loadColumns(1, "columns-b");

    const projected = projectSessionState(state, sessionId);
    if (!projected || projected.data.targetKind !== "paimonTable") {
      throw new Error("Projected Paimon session");
    }
    const identityId = identity.dataFileIdentityReference;
    const rows = projectInspectionOutline(
      projected as InspectionSessionBinding,
      labels,
      new Set([
        "file",
        "current-revision",
        "current-state",
        "data-files",
        `account-data-file:${identityId}`,
        `paimon-row-groups:${identityId}`,
        `paimon-row-group:${identityId}:0`,
        `paimon-column:${identityId}:0:0`,
        `paimon-row-group:${identityId}:1`,
      ]),
    );
    expect(rows.find((row) => row.id === `paimon-row-group:${identityId}:0`))
      .toMatchObject({ expanded: true });
    expect(rows.some((row) => row.id === `paimon-column:${identityId}:0:0`))
      .toBe(true);
    expect(rows.some((row) => row.id === `paimon-page:${identityId}:0:0:0`))
      .toBe(true);
    expect(rows.some((row) => row.id === `paimon-column:${identityId}:1:0`))
      .toBe(true);
  });

  test("keeps cached ORC and Avro child hierarchies format-native after moving to Query", () => {
    const request = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: evidenceWindowRows(),
    };
    const identities = browserPaimonAccountPage(mockPaimonOverview, request);
    if (identities.kind !== "dataFileIdentities") throw new Error("identity page");
    const admitted = (format: "orc" | "avro") => {
      const identity = identities.items.find((item) => (
        item.fileFormat === format
        && item.structureAvailability.status === "available"
        && item.fileReference !== null
      ));
      if (!identity) throw new Error(`${format} identity`);
      const dataFile = paimonOutlineDataFileRoute(
        routeForPaimonDataFileIdentity(identity, request),
      );
      if (!dataFile) throw new Error(`${format} Outline data file`);
      return { identity, dataFile };
    };
    const orc = admitted("orc");
    const avroIdentityReference = `${orc.identity.dataFileIdentityReference}-avro` as
      typeof orc.identity.dataFileIdentityReference;
    const avro = {
      identity: { dataFileIdentityReference: avroIdentityReference },
      dataFile: {
        ...orc.dataFile,
        dataFileIdentityReference: avroIdentityReference,
        dataFileName: "data-browser.avro",
        fileReference: `${orc.dataFile.fileReference}-avro`,
        physical: { kind: "avroFile" as const, page: { page: "header" as const } },
      },
    };
    const outlineStructure: PaimonOutlineStructureProjection = {
      files: [
        {
          dataFile: orc.dataFile,
          structure: {
            kind: "orcFile",
            schemaPages: [mockOrcSchemaPage(0, 100)],
            stripePages: [mockOrcStripePage(0, 100)],
            columnPages: [{ stripe: 0, page: mockOrcColumnPage(0, 100) }],
            streamPages: [{
              stripe: 0,
              column: 1,
              page: mockOrcStreamPage(1, 0, 100),
            }],
          },
        },
        {
          dataFile: avro.dataFile,
          structure: {
            kind: "avroFile",
            schemaPages: [mockAvroSchemaPage(0, 100)],
            blockPages: [mockAvroBlockPage(0, 100)],
          },
        },
      ],
      pending: [],
      errors: {},
    };
    const expanded = new Set([
      "file",
      "current-revision",
      "current-state",
      "data-files",
      `account-data-file:${orc.identity.dataFileIdentityReference}`,
      `paimon-orc-schema:${orc.identity.dataFileIdentityReference}`,
      `paimon-orc-stripes:${orc.identity.dataFileIdentityReference}`,
      `paimon-orc-stripe:${orc.identity.dataFileIdentityReference}:0`,
      `paimon-orc-column:${orc.identity.dataFileIdentityReference}:0:1`,
      `paimon-orc-stream:${orc.identity.dataFileIdentityReference}:0:1`,
      `account-data-file:${avro.identity.dataFileIdentityReference}`,
      `paimon-avro-schema:${avro.identity.dataFileIdentityReference}`,
      `paimon-avro-blocks:${avro.identity.dataFileIdentityReference}`,
      `paimon-avro-block:${avro.identity.dataFileIdentityReference}:0`,
    ]);
    const rows = projectInspectionOutline(
      session({ route: { root: "query" }, routePage: null, outlineStructure }),
      labels,
      expanded,
    );

    // No node for the file beneath the node that already names it. The Paimon
    // data file IS the ORC file; what the Revision declares about it and what
    // the decoder read out of it are two accounts on one page, not two pages.
    expect(rows.some((row) => row.id.startsWith("paimon-orc-file:"))).toBe(false);
    expect(rows.some((row) => row.id.startsWith("paimon-avro-file:"))).toBe(false);
    const dataFileRow = rows.find((row) => (
      row.id === `account-data-file:${orc.identity.dataFileIdentityReference}`
    ));
    const stripesRow = rows.find((row) => (
      row.id === `paimon-orc-stripes:${orc.identity.dataFileIdentityReference}`
    ));
    expect(stripesRow!.depth).toBe(dataFileRow!.depth + 1);

    expect(rows.find((row) => (
      row.id === `paimon-orc-stream:${orc.identity.dataFileIdentityReference}:0:1:stored-payload`
    ))).toMatchObject({ expandable: false });
    expect(rows.find((row) => (
      row.id === `paimon-avro-block:${avro.identity.dataFileIdentityReference}:0:stored-payload`
    ))).toMatchObject({ expandable: false });
    expect(rows.some((row) => row.id.includes("row-group") && (
      row.id.includes(orc.identity.dataFileIdentityReference)
      || row.id.includes(avro.identity.dataFileIdentityReference)
    ))).toBe(false);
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
          limit: evidenceWindowRows(),
        },
      },
    });
    expect(manifests.expandable).toBe(true);
    const navigated: unknown[] = [];
    await loadInspectionOutlineRow(current, dataFiles, (route) => navigated.push(route));
    expect(calls).toEqual([[
      { kind: "dataFileIdentities", parent: null, offset: 0, limit: evidenceWindowRows() },
      "outline",
    ]]);
    expect(navigated).toEqual([]);
  });

  test("keeps account sections default-collapsed and exposes retained partition addresses", () => {
    const current = session();
    expect(projectInspectionOutline(current, labels, new Set()).map((row) => row.id))
      .toEqual(["file", "revision", "query"]);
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
      limit: evidenceWindowRows(),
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
      limit: evidenceWindowRows(),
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
      limit: evidenceWindowRows(),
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
      limit: evidenceWindowRows(),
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
      limit: evidenceWindowRows(),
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
      limit: evidenceWindowRows(),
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
      limit: evidenceWindowRows(),
    };
    const identities = browserPaimonAccountPage(mockPaimonOverview, identityRequest);
    if (identities.kind !== "dataFileIdentities") throw new Error("identity page");

    const occurrences = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "manifestOccurrences",
      parent: null,
      offset: 0,
      limit: evidenceWindowRows(),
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
      limit: evidenceWindowRows(),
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
      limit: evidenceWindowRows(),
    });
    if (indexes.kind !== "indexEntries") throw new Error("index page");
    const index = indexes.items[0]!;
    const declarations = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "deletionVectors",
      parent: { kind: "indexEntry", indexEntryReference: index.indexEntryReference },
      offset: 0,
      limit: evidenceWindowRows(),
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
      limit: evidenceWindowRows(),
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
      limit: evidenceWindowRows(),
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
      limit: evidenceWindowRows(),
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
      limit: evidenceWindowRows(),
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
      limit: evidenceWindowRows(),
    });
    if (partitions.kind !== "partitions") throw new Error("partition page");
    for (const partition of partitions.items) {
      const buckets = keep({
        kind: "bucketCoordinates",
        parent: { kind: "partition", partitionReference: partition.partitionReference },
        offset: 0,
        limit: evidenceWindowRows(),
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
          limit: evidenceWindowRows(),
        });
      }
    }
    const occurrences = keep({
      kind: "manifestOccurrences",
      parent: null,
      offset: 0,
      limit: evidenceWindowRows(),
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
        limit: evidenceWindowRows(),
      });
    }
    const indexes = keep({
      kind: "indexEntries",
      parent: null,
      offset: 0,
      limit: evidenceWindowRows(),
    });
    if (indexes.kind !== "indexEntries") throw new Error("index page");
    for (const index of indexes.items) {
      keep({
        kind: "deletionVectors",
        parent: { kind: "indexEntry", indexEntryReference: index.indexEntryReference },
        offset: 0,
        limit: evidenceWindowRows(),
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
      expect(paimonAccountRequestForRoute(node.route!)).toEqual(node.loadRequest ?? null);
    }
  });

  test("merges the route page and retained Outline pages into an occurrence-to-entry chain", () => {
    const partitions = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "partitions",
      parent: null,
      offset: 0,
      limit: evidenceWindowRows(),
    });
    const occurrenceRequest = {
      kind: "manifestOccurrences" as const,
      parent: null,
      offset: 0,
      limit: evidenceWindowRows(),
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
      limit: evidenceWindowRows(),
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

  test("projects an active ORC identity onto the data file, not into it", () => {
    const identityRequest = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: evidenceWindowRows(),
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

    // The file's own page. Its Stripe listing is a level further in, reached
    // from the Outline or from this page — not the thing opening the file
    // lands on, which had skipped the file page entirely.
    expect(node?.route).toMatchObject({
      file: { page: { page: "data-file", physical: null } },
    });
    // ...and the listings under it are still placed by what the file is.
    expect(node?.dataFileStructure?.format).toBe("orc");
  });

  test("loads one occurrence's shared Artifact entries without navigating", async () => {
    const occurrenceRequest = {
      kind: "manifestOccurrences" as const,
      parent: null,
      offset: 0,
      limit: evidenceWindowRows(),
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
