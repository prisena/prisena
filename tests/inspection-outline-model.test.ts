import { describe, expect, test } from "bun:test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  makeMockColumnChunks,
  makeMockPaimonEntries,
  makeMockParquetPages,
  mockOverview,
  mockPaimonManifests,
  mockPaimonOverview,
  mockQueryResult,
  mockRowGroups,
} from "../src/mockData";
import {
  mockAvroBlocks,
  mockAvroHeader,
  mockAvroOverview,
  mockAvroSchema,
  mockCsvOverview,
} from "../src/api/formatBrowserFixtures";
import type {
  InspectionRoute,
  InspectionSessionBinding,
  PaimonInspectorData,
  PaimonManifestPage,
} from "../src/types";
import {
  inspectionOutlineAncestorIds,
  projectInspectionOutline as projectInspectionOutlineWith,
} from "../src/components/workbench/inspectionOutlineModel";
import {
  InspectionSessionOutline,
  activateInspectionOutlineRow,
  activateInspectionOutlineRowFromKey,
  inspectionOutlineRowVisual,
  loadInspectionOutlineRow,
  resolveInspectionOutlineExpandedIds,
} from "../src/components/workbench/InspectionSessionOutline";
import { I18nProvider } from "../src/i18n";
import {
  projectInspectionNavigation as projectInspectionNavigationWith,
  projectQuickInspectionNavigation as projectQuickInspectionNavigationWith,
  type InspectionNavigationLabels,
} from "../src/components/workbench/inspectionNavigationModel";
import {
  FormatFrontendProvider,
  createReducedFormatFrontendsForTest,
  createCompleteFormatFrontendsForTest,
  createFixedFormatCapabilityStore,
  type FormatCapabilities,
} from "../src/formats/frontend";

const completeFormatFrontends = createCompleteFormatFrontendsForTest();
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
import {
  createInspectionOutlineDisclosureState,
  revealInspectionOutlineRoute,
  retainInspectionOutlineTabState,
  toggleInspectionOutlineDisclosure,
} from "../src/workbench/outlineDisclosureState";
import { fixtureReference } from "./paimonFixtureReferences";
import { structureWindowRows } from "../src/workbench/inspectionPaging";
import { windowOffsetFor } from "../src/shared/paging";

const labels: InspectionNavigationLabels = {
  ariaLabel: "Outline",
  fileOverview: "File",
  schema: "Schema",
  formatSchema: "Schema",
  rowGroups: "Row Groups",
  revision: "Revision",
  query: "Query",
  run: "Run",
  runSummary: "Summary",
  plans: "Plans",
  queryScanAccount: "Query Scan Account",
  arrow: "Arrow",
  rowGroup: (ordinal) => `Row Group #${ordinal}`,
  rowGroupRange: (start, end) => `Row Groups ${start}-${end}`,
  columnChunk: (ordinal) => `Column Chunk #${ordinal}`,
  columnRange: (start, end) => `Columns ${start}-${end}`,
  page: (ordinal, kind) => `Page #${ordinal}${kind ? ` ${kind}` : ""}`,
  pageRange: (start, end) => `Pages ${start}-${end}`,
  storedPayload: "Stored payload",
  orcStripes: "Stripes",
  orcStripe: (value) => `Stripe ${value}`,
  orcColumn: (value) => `Column ${value}`,
  orcStream: (value) => `Stream ${value}`,
  loading: "Loading",
  snapshot: "Snapshot",
  currentRevision: "Current Revision",
  metadataLineage: "Metadata lineage",
  currentState: "Current state",
  manifests: "Manifests",
  manifestList: (role) => `${role} Manifest List`,
  manifestOccurrence: (ordinal, manifest) => `Occurrence ${ordinal} · ${manifest}`,
  sharedManifestArtifact: (manifest) => `Shared artifact · ${manifest}`,
  dataFiles: "Data files",
  dataFile: "Data file",
  revealDataFileIdentity: (fileName) => `Reveal data file · ${fileName}`,
  layout: "Layout",
  partitionIdentity: "Partition identity",
  unpartitioned: "Unpartitioned",
  bucketCoordinate: (mode, bucket) => `${mode} · bucket ${bucket}`,
  changelog: "Changelog",
  indexes: "Indexes",
  deletionVectors: "Deletion vectors",
  manifestRange: (start, end) => `Manifests ${start}-${end}`,
  entryRange: (start, end) => `Entries ${start}-${end}`,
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

function session(
  route: InspectionSessionBinding["route"] = {
    root: "file",
    file: { kind: "parquetFile", page: { page: "overview" } },
  },
  rowGroupCount = mockOverview.rowGroupCount,
): InspectionSessionBinding {
  const overview = { ...mockOverview, rowGroupCount };
  return {
    tab: {
      tabId: "file-tab",
      kind: "file",
      route: route.root === "run" ? { root: "query" } : route,
      sessionId: "session-1",
      targetKind: "parquetFile",
      sourceName: "demo.parquet",
      sourcePath: "/demo.parquet",
      sourceRevision: "revision-1",
      fileSize: 1,
      modifiedAt: "2026-08-08T00:00:00Z",
      openedAt: "2026-08-08T00:00:00Z",
      duplicateOrdinal: 1,
      presentation: { state: "live" as const },
      resourceReport: "notReported" as const,
      hasError: false,
      closing: false,
    },
    route,
    data: {
      quickLook: {},
      targetKind: "parquetFile",
      overview,
      rowGroups: [],
      rowGroupOffset: 0,
      rowGroupLimit: 100,
      rowGroupTotal: rowGroupCount,
      columnPaths: {},
      columnChunks: {},
      pages: {},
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
      busy: null,
      error: null,
      errorCategory: null,
      queryDraft: "select * from data",
    },
    actions: {} as InspectionSessionBinding["actions"],
  };
}

/** A standalone ORC Target, with the windows a Session fills when it opens. */
function orcSession(page: unknown): InspectionSessionBinding {
  const route = {
    root: "file" as const,
    file: { kind: "orcFile" as const, page: page as never },
  } as InspectionRoute;
  const base = session();
  return {
    ...base,
    tab: { ...base.tab, route } as InspectionSessionBinding["tab"],
    route,
    data: {
      targetKind: "orcFile",
      overview: null,
      schema: {
        offset: 0,
        limit: 100,
        total: 2,
        items: [
          { columnId: 0, kind: "STRUCT", typeFamily: "nested", children: [1] },
          { columnId: 1, fieldName: "id", kind: "INT", typeFamily: "number", children: [] },
        ],
      },
      stripes: {
        offset: 0,
        limit: 100,
        total: 2,
        items: [0, 1].map((ordinal) => ({
          stripeReference: `orc-stripe-${ordinal}`,
          ordinal,
          offset: 3,
          indexBytes: 63,
          dataBytes: 17,
          footerBytes: 63,
          rows: 2,
          columnCount: 1,
          streamCount: 1,
        })),
      },
      columns: {},
      streams: {},
      streamDetails: {},
      streamDetail: null,
      preview: null,
      pageDetail: null,
      query: null,
    } as InspectionSessionBinding["data"],
  };
}

/** A standalone Avro Target, with its Open-time bounded structure windows. */
function avroSession(page: unknown): InspectionSessionBinding {
  const route = {
    root: "file" as const,
    file: { kind: "avroFile" as const, page: page as never },
  } as InspectionRoute;
  const base = session();
  return {
    ...base,
    tab: { ...base.tab, targetKind: "avroFile", route } as InspectionSessionBinding["tab"],
    route,
    data: {
      targetKind: "avroFile",
      overview: mockAvroOverview,
      quickLook: {},
      header: mockAvroHeader,
      schema: {
        offset: 0,
        limit: 100,
        total: mockAvroSchema.length,
        items: mockAvroSchema,
      },
      blocks: {
        offset: 0,
        limit: 100,
        total: mockAvroBlocks.length,
        items: mockAvroBlocks,
      },
      blockDetails: {},
      blockDetail: null,
      preview: null,
      pageDetail: null,
      query: null,
    },
    actions: { ...base.actions, targetKind: "avroFile" } as InspectionSessionBinding["actions"],
  };
}

function csvSession(page: "overview" | "contract"): InspectionSessionBinding {
  const route: InspectionRoute = {
    root: "file",
    file: { kind: "csvFile", page: { page } },
  };
  const base = session();
  return {
    ...base,
    tab: { ...base.tab, targetKind: "csvFile", route } as InspectionSessionBinding["tab"],
    route,
    data: {
      targetKind: "csvFile",
      overview: mockCsvOverview,
      quickLook: {},
      preview: null,
      pageDetail: null,
      query: null,
    },
    actions: { ...base.actions, targetKind: "csvFile" } as InspectionSessionBinding["actions"],
  };
}

function paimonSession({
  route = {
    root: "file",
    file: { kind: "paimonTable", page: { page: "overview" } },
  },
  data = {},
  actions,
}: {
  route?: InspectionRoute;
  data?: Partial<PaimonInspectorData>;
  actions?: InspectionSessionBinding["actions"];
} = {}): InspectionSessionBinding {
  const manifests: PaimonManifestPage = {
    status: "available",
    offset: 0,
    limit: 100,
    total: mockPaimonManifests.length,
    items: mockPaimonManifests,
  };
  return {
    tab: {
      tabId: "paimon-tab",
      kind: "file",
      route: route.root === "run" ? { root: "query" } : route,
      sessionId: "paimon-session",
      targetKind: "paimonTable",
      sourceName: mockPaimonOverview.sourceName,
      sourcePath: mockPaimonOverview.sourcePath,
      sourceRevision: mockPaimonOverview.sourceRevision,
      fileSize: mockPaimonOverview.fileSize,
      modifiedAt: mockPaimonOverview.modifiedAt,
      openedAt: "2026-08-08T00:00:00Z",
      duplicateOrdinal: 1,
      presentation: { state: "live" as const },
      resourceReport: "notReported" as const,
      hasError: false,
      closing: false,
    },
    route,
    data: {
      quickLook: {},
      targetKind: "paimonTable",
      overview: mockPaimonOverview,
      sessionProjection: {
        currentRevision: null,
        currentRevisionRootPending: false,
        currentRevisionRootError: null,
        currentRevisionPage: null,
        currentRevisionPagePending: null,
        currentRevisionPageError: null,
        outlineAccountPages: {},
        outlineStructure: { files: [], pending: [], errors: {} },
        retainedText: {
          snapshotJson: { committed: null, pending: false, error: null },
          schemaJson: { committed: null, pending: false, error: null },
        },
        currentRevisionRawValue: null,
        history: null,
        nonParquetPhysicalStructure: null,
      },
      manifests,
      manifestEntries: {},
      nested: null,
      nestedOrc: null,
      nestedAvro: null,
      preview: null,
      pageDetail: null,
      query: null,
      ...data,
    },
    latestRun: null,
    ui: {
      quickLookExpanded: [],
      quickLookHover: null,
      quickLookRowFilter: {},
      activeSection: "overview",
      selectedRowGroup: null,
      selectedColumn: null,
      busy: null,
      error: null,
      errorCategory: null,
      queryDraft: "select * from data",
    },
    actions: actions ?? ({} as InspectionSessionBinding["actions"]),
  };
}


function nestedLevels(rowGroupTotal = 3): NonNullable<PaimonInspectorData["nested"]> {
  const columns = makeMockColumnChunks(0);
  const pages = makeMockParquetPages(0, 0);
  return {
    rowGroups: mockRowGroups.slice(0, Math.min(rowGroupTotal, 100)),
    rowGroupOffset: 0,
    rowGroupLimit: 100,
    rowGroupTotal,
    columnPaths: Object.fromEntries(columns.map((column) => [
      column.ordinal,
      column.path,
    ])),
    columnChunks: {
      0: { status: "available", offset: 0, limit: 100, total: columns.length, items: columns },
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

function manifestAt(ordinal: number) {
  return {
    ...mockPaimonManifests[0],
    reference: `mf-${ordinal}`,
    fileName: `manifest-${ordinal}`,
    entryCount: 250,
  };
}

function entryAt(ordinal: number) {
  const base = makeMockPaimonEntries("mf-0")[0];
  return {
    ...base,
    ordinal,
    fileName: `data-${ordinal}.parquet`,
    drillIn: { status: "available" as const, fileReference: `df-${ordinal}` },
  };
}

describe("full Inspection Outline projection", () => {
  test("Quick Access routes use the retained Session producer when the mutable default is unavailable", () => {
    const current = {
      ...session(),
      producer: {
        workerGroupId: "prisena.plugin.parquet.v1",
        entryReference: "parquet-entry",
        epochReference: "parquet-entry:1",
      },
    };
    const unscoped = {
      forProvider: (provider: { workerGroupId: string }) => {
        expect(provider.workerGroupId).toBe("prisena.plugin.parquet.v1");
        return completeFormatFrontends;
      },
      projectRoute: () => { throw new Error("No frontend module for parquetFile"); },
    } as unknown as FormatCapabilities;
    expect(projectQuickInspectionNavigation(current, labels, unscoped).map((item) => item.id))
      .toContain("file");
    expect(projectInspectionOutline(current, labels, new Set(), unscoped).map((item) => item.id))
      .toContain("file");
  });

  test("filters Parquet routes and Query through a reduced function snapshot", () => {
    const admitted = createReducedFormatFrontendsForTest({
      declared: [
        "parquet.recognize",
        "parquet.open",
        "parquet.row-groups",
      ],
    });
    const current = session({
      root: "file",
      file: { kind: "parquetFile", page: { page: "row-group", rowGroup: 0 } },
    });
    const navigation = projectInspectionNavigation(current, labels, admitted);
    const file = navigation.find((node) => node.id === "file");

    expect(navigation.map((node) => node.id)).toEqual(["file", "revision"]);
    expect(file?.children.map((node) => node.id)).toEqual(["row-groups"]);
    expect(file?.children[0]?.children[0]).toMatchObject({
      id: "row-group:0",
      route: { file: { page: { page: "row-group", rowGroup: 0 } } },
    });
    expect(projectQuickInspectionNavigation(current, labels, admitted).map((item) => item.id))
      .not.toContain("query");
  });

  test("retains an unavailable Paimon route as a container for an available descendant", () => {
    const admitted = createReducedFormatFrontendsForTest({
      declared: [
        "paimon.recognize",
        "paimon.open",
        "paimon.schema",
      ],
    });
    const navigation = projectInspectionNavigation(paimonSession(), labels, admitted);
    const currentRevision = navigation[0]?.children.find((node) => (
      node.id === "current-revision"
    ));
    const metadataLineage = currentRevision?.children.find((node) => (
      node.id === "metadata-lineage"
    ));

    expect(currentRevision?.route).toBeNull();
    expect(metadataLineage?.route).toBeNull();
    expect(metadataLineage?.children.map((node) => node.id)).toEqual(["schema"]);
    expect(navigation.map((node) => node.id)).toEqual(["file", "revision"]);

    const rows = projectInspectionOutline(
      paimonSession(),
      labels,
      new Set(["file", "current-revision", "metadata-lineage"]),
      admitted,
    );
    expect(rows.find((row) => row.id === "current-revision")?.route).toBeNull();
    expect(rows.find((row) => row.id === "metadata-lineage")?.route).toBeNull();
    expect(rows.some((row) => row.id === "schema")).toBe(true);
    expect(rows.some((row) => row.id === "query")).toBe(false);
    expect(rows.some((row) => [
      "data-files",
      "manifests",
      "layout",
      "changelog",
      "indexes",
    ].includes(row.id))).toBe(false);
    expect(rows.every((row) => row.loadOnExpand === undefined)).toBe(true);
  });

  test("starts with every structural branch collapsed", () => {
    const rows = projectInspectionOutline(session(), labels, new Set());
    expect(rows.map((row) => row.id)).toEqual(["file", "revision", "query"]);
    expect(rows[0]).toMatchObject({ expandable: true, expanded: false });
  });

  test("keeps Results in its Tool instead of projecting a duplicate Run leaf", () => {
    const base = session();
    const route = { root: "run", page: "summary" } as const;
    const run: InspectionSessionBinding = {
      ...base,
      tab: {
        ...base.tab,
        tabId: "run-tab",
        kind: "run",
        route,
        runId: mockQueryResult.runId,
        producer: null,
      },
      route,
      data: { ...base.data, query: mockQueryResult },
      latestRun: mockQueryResult,
    };
    const rows = projectInspectionOutline(run, labels, new Set(["run"]));
    expect(rows.map((row) => row.id)).toEqual([
      "run",
      "run:summary",
      "run:plans",
      "run:query-scan-account",
      "run:arrow",
    ]);
  });

  test("a produced Run exposes only its plugin-qualified declared pages", () => {
    const base = session();
    const producer = { workerGroupId: "prisena.plugin.parquet.v1",
      entryReference: "entry-a", epochReference: "entry-a:1" };
    const route = { root: "run", page: "plugin", providerId: producer.workerGroupId,
      key: "summary" } as const;
    const run: InspectionSessionBinding = {
      ...base,
      producer,
      tab: { ...base.tab, kind: "run", tabId: "run-tab", runId: mockQueryResult.runId,
        producer, route },
      route,
      runSnapshot: mockQueryResult,
      runPages: ["summary", "plans", "query-scan-account", "arrow"],
      data: { ...base.data, query: mockQueryResult },
    };
    const rows = projectInspectionOutline(run, labels, new Set(["run"]));
    expect(rows.map(row => row.id)).toEqual([
      "run", "run:summary", "run:plans", "run:query-scan-account", "run:arrow",
    ]);
    expect(rows[1]?.route).toEqual(route);
    expect(rows[2]?.route).toEqual({ root: "run", page: "plugin",
      providerId: producer.workerGroupId, key: "plans" });
    expect(rows.some(row => row.id === "run:results")).toBe(false);
    const summaryOnly = projectInspectionOutline({ ...run, runPages: ["summary"] },
      labels, new Set(["run"]));
    expect(summaryOnly.map(row => row.id)).toEqual(["run", "run:summary"]);
  });

  test("maps typed structural kinds to stable icons instead of coloring by depth", () => {
    const parquet = session();
    const rows = projectInspectionOutline(
      parquet,
      labels,
      new Set(["file", "row-groups", "row-group-range:0:99"]),
    );
    expect(inspectionOutlineRowVisual(
      parquet,
      rows.find((row) => row.id === "file")!,
    )).toEqual({ icon: "parquet", tone: "file" });
    expect(inspectionOutlineRowVisual(
      parquet,
      rows.find((row) => row.id === "schema")!,
    )).toEqual({ icon: "schema", tone: "schema" });
    expect(inspectionOutlineRowVisual(
      parquet,
      rows.find((row) => row.id === "row-group:0")!,
    )).toEqual({ icon: "rowGroup", tone: "row-group" });
    expect(inspectionOutlineRowVisual(
      parquet,
      rows.find((row) => row.id === "query")!,
    )).toEqual({ icon: "query", tone: "query" });
  });

  test("states the structural level of a range row instead of leaving it to the id", () => {
    const parquet = session();
    const rows = projectInspectionOutline(
      parquet,
      labels,
      new Set(["file", "row-groups"]),
    );
    const range = rows.find((row) => row.id === "row-group-range:0:99")!;
    expect(range).toMatchObject({ route: null, level: "row-group" });
    expect(inspectionOutlineRowVisual(parquet, range))
      .toEqual({ icon: "rowGroup", tone: "row-group" });
    // Renaming the id must not repaint the row: the declared level decides.
    expect(inspectionOutlineRowVisual(parquet, { ...range, id: "span:0:99" }))
      .toEqual({ icon: "rowGroup", tone: "row-group" });
  });

  test("keeps 320 Row Group addresses reachable behind bounded ranges", () => {
    const rows = projectInspectionOutline(
      session(),
      labels,
      new Set(["file", "row-groups"]),
    );
    const ranges = rows.filter((row) => row.id.startsWith("row-group-range:"));
    expect(ranges.map((row) => row.id)).toEqual([
      "row-group-range:0:99",
      "row-group-range:100:199",
      "row-group-range:200:299",
      "row-group-range:300:319",
    ]);
    expect(rows.some((row) => row.id.startsWith("row-group:"))).toBe(false);

    const opened = projectInspectionOutline(
      session(),
      labels,
      new Set(["file", "row-groups", "row-group-range:300:319"]),
    );
    const groups = opened.filter((row) => row.id.startsWith("row-group:"));
    expect(groups).toHaveLength(20);
    expect(groups[0].id).toBe("row-group:300");
    expect(groups.at(-1)?.id).toBe("row-group:319");
  });

  test("projects the complete captured Schema rather than only current ancestry", () => {
    const rows = projectInspectionOutline(
      session(),
      labels,
      new Set(["file", "schema"]),
    );
    const fieldIds = new Set(rows
      .filter((row) => row.id.startsWith("schema-field:"))
      .map((row) => row.id));
    for (const field of mockOverview.schema) {
      expect(fieldIds.has(`schema-field:${field.id}`)).toBe(true);
    }
    expect(fieldIds.has("schema-field:payment.tip_amount")).toBe(false);

    const paymentExpanded = projectInspectionOutline(
      session(),
      labels,
      new Set(["file", "schema", "schema-field:payment"]),
    );
    expect(paymentExpanded.some(
      (row) => row.id === "schema-field:payment.tip_amount",
    )).toBe(true);
  });

  test("bounds very large collections behind 100-item range nodes", () => {
    const large = session(undefined, 1_001);
    const ranges = projectInspectionOutline(
      large,
      labels,
      new Set(["file", "row-groups"]),
    ).filter((row) => row.id.startsWith("row-group-range:"));
    expect(ranges).toHaveLength(11);
    expect(ranges[0].id).toBe("row-group-range:0:99");

    const opened = projectInspectionOutline(
      large,
      labels,
      new Set(["file", "row-groups", "row-group-range:0:99"]),
    );
    expect(opened.filter((row) => row.id.startsWith("row-group:"))).toHaveLength(100);
  });

  test("scopes Column ranges to their owning Row Group", () => {
    const base = session(undefined, 2);
    const wide: InspectionSessionBinding = {
      ...base,
      data: base.data.targetKind === "parquetFile"
        ? {
            ...base.data,
            overview: base.data.overview
              ? { ...base.data.overview, leafColumnCount: 501 }
              : null,
          }
        : base.data,
    };
    const rows = projectInspectionOutline(
      wide,
      labels,
      new Set(["file", "row-groups", "row-group:0", "row-group:1"]),
    );
    const ranges = rows.filter((row) => row.id.startsWith("column-range:"));
    // A Column range node is one Evidence window wide, so it names the window's
    // last ordinal rather than a fixed hundred.
    const last = structureWindowRows() - 1;
    expect(ranges.some((row) => row.id === `column-range:0:0:${last}`)).toBe(true);
    expect(ranges.some((row) => row.id === `column-range:1:0:${last}`)).toBe(true);
    expect(new Set(ranges.map((row) => row.id)).size).toBe(ranges.length);

    const oneOpened = projectInspectionOutline(
      wide,
      labels,
      new Set([
        "file",
        "row-groups",
        "row-group:0",
        "row-group:1",
        `column-range:0:0:${structureWindowRows() - 1}`,
      ]),
    );
    expect(oneOpened.filter((row) => row.id.startsWith("column:0:")))
      .toHaveLength(structureWindowRows());
    expect(oneOpened.filter((row) => row.id.startsWith("column:1:"))).toHaveLength(0);
  });

  test("expands the ancestors of the active structural route", () => {
    const active = session({
      root: "file",
      file: {
        kind: "parquetFile",
        page: { page: "row-group", rowGroup: 123 },
      },
    });
    const ancestors = inspectionOutlineAncestorIds(active);
    expect(ancestors).toEqual([
      "file",
      "row-groups",
      "row-group-range:100:199",
    ]);
    const rows = projectInspectionOutline(active, labels, new Set(ancestors));
    expect(rows.find((row) => row.id === "row-group:123")).toMatchObject({
      current: true,
      expanded: false,
    });
  });

  test("projects Stored payload directly under Page without an Introspect route", () => {
    const rowGroups = [mockRowGroups[0]];
    const columns = makeMockColumnChunks(0);
    const pages = makeMockParquetPages(0, 0);
    const route = {
      root: "file",
      file: {
        kind: "parquetFile",
        page: {
          page: "page-stored-payload",
          rowGroup: 0,
          column: 0,
          parquetPage: pages[0].ordinal,
        },
      },
    } as const;
    const base = session(route, 1);
    const active: InspectionSessionBinding = {
      ...base,
      data: base.data.targetKind === "parquetFile"
        ? {
            ...base.data,
            rowGroups,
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
          }
        : base.data,
    };
    const ancestors = inspectionOutlineAncestorIds(active);
    expect(ancestors).toContain("page:0:0:0");
    const rows = projectInspectionOutline(active, labels, new Set(ancestors));
    expect(rows.find((row) => row.id === "page:0:0:0:stored-payload"))
      .toMatchObject({ label: "Stored payload", current: true });

    const throughPages = createReducedFormatFrontendsForTest({
      declared: [
        "parquet.recognize",
        "parquet.open",
        "parquet.row-groups",
        "parquet.column-chunks",
        "parquet.pages",
      ],
    });
    const reduced = projectInspectionOutline(
      active,
      labels,
      new Set(ancestors),
      throughPages,
    );
    expect(reduced.some((row) => row.id === "query")).toBe(false);
    expect(reduced.some((row) => row.id === "page:0:0:0:stored-payload"))
      .toBe(false);
    expect(reduced.find((row) => row.id === "page:0:0:0")).toMatchObject({
      expandable: false,
      expanded: false,
      loadOnExpand: undefined,
    });

    const throughRowGroups = createReducedFormatFrontendsForTest({
      declared: [
        "parquet.recognize",
        "parquet.open",
        "parquet.row-groups",
      ],
    });
    const rowGroupRows = projectInspectionOutline(
      active,
      labels,
      new Set(["file", "row-groups"]),
      throughRowGroups,
    );
    expect(rowGroupRows.find((row) => row.id === "row-group:0")).toMatchObject({
      expandable: false,
      expanded: false,
      loadOnExpand: undefined,
    });
    const wide: InspectionSessionBinding = {
      ...active,
      data: active.data.targetKind === "parquetFile" && active.data.overview
        ? {
            ...active.data,
            overview: { ...active.data.overview, leafColumnCount: 501 },
            columnChunks: {},
          }
        : active.data,
    };
    const blockedRanges = projectInspectionOutline(
      wide,
      labels,
      new Set(["file", "row-groups", "row-group:0"]),
      throughRowGroups,
    );
    expect(blockedRanges.some((row) => row.id.startsWith("column-range:")))
      .toBe(false);
    expect(blockedRanges.every((row) => (
      row.loadOnExpand?.kind !== "parquetColumnChunks"
    ))).toBe(true);

    const throughColumns = createReducedFormatFrontendsForTest({
      declared: [
        "parquet.recognize",
        "parquet.open",
        "parquet.row-groups",
        "parquet.column-chunks",
      ],
    });
    const columnRows = projectInspectionOutline(
      active,
      labels,
      new Set(["file", "row-groups", "row-group:0"]),
      throughColumns,
    );
    expect(columnRows.find((row) => row.id === "column:0:0")).toMatchObject({
      expandable: false,
      expanded: false,
      loadOnExpand: undefined,
    });
  });

  test("uses hierarchical ranges so even enormous collections have bounded fanout", () => {
    const total = 100_000_001;
    const large = session(undefined, total);
    const top = projectInspectionOutline(
      large,
      labels,
      new Set(["file", "row-groups"]),
    ).filter((row) => row.depth === 2 && row.id.startsWith("row-group-range:"));
    expect(top).toHaveLength(2);
    expect(top[0].id).toBe("row-group-range:0:99999999");

    const second = projectInspectionOutline(
      large,
      labels,
      new Set(["file", "row-groups", "row-group-range:0:99999999"]),
    ).filter((row) => row.depth === 3 && row.id.startsWith("row-group-range:"));
    expect(second).toHaveLength(100);
    expect(second[0].id).toBe("row-group-range:0:999999");

    const active = session({
      root: "file",
      file: {
        kind: "parquetFile",
        page: { page: "row-group", rowGroup: 12_345_678 },
      },
    }, total);
    expect(inspectionOutlineAncestorIds(active)).toEqual([
      "file",
      "row-groups",
      "row-group-range:0:99999999",
      "row-group-range:12000000:12999999",
      "row-group-range:12340000:12349999",
      "row-group-range:12345600:12345699",
    ]);
  });
});

describe("Paimon Inspection Outline projection", () => {
  test("is default-collapsed instead of falling back to the current trace", () => {
    const rows = projectInspectionOutline(paimonSession(), labels, new Set());
    expect(rows.map((row) => row.id)).toEqual(["file", "revision", "query"]);
  });
});

describe("paged Paimon Outline addresses", () => {

  test("predicts the range a load will land in, so disclosure survives the load", () => {
    // The bug this pins: the Outline used to guess a private width of 100 when
    // nothing was retained, while the read it triggered asked for the Evidence
    // window. Opening `entry-page:mf-0:100:199` fetched rows 100–149, the tree
    // redrew as `:100:149` and `:150:199`, and the node the reader had just
    // opened no longer existed — so the press looked like it did nothing.
    const manifest = { ...manifestAt(0), entryCount: 250 };
    const route: InspectionRoute = {
      root: "file",
      file: {
        kind: "paimonTable",
        page: {
          page: "data-file",
          dataFileIdentityReference: fixtureReference("id-142"),
          manifest: manifest.reference,
          entry: 142,
          fileReference: "df-142",
          within: null,
        },
      },
    };
    const manifests = {
      status: "available" as const,
      offset: 0,
      limit: structureWindowRows(),
      total: 1,
      items: [manifest],
    };
    const predicted = inspectionOutlineAncestorIds(paimonSession({
      route,
      data: {
        overview: { ...mockPaimonOverview, manifestCount: 1 },
        manifests,
        manifestEntries: {},
      },
    }));
    const offset = windowOffsetFor(142, structureWindowRows());
    const settled = inspectionOutlineAncestorIds(paimonSession({
      route,
      data: {
        overview: { ...mockPaimonOverview, manifestCount: 1 },
        manifests,
        manifestEntries: {
          [manifest.reference]: {
            status: "available",
            manifest: manifest.reference,
            manifestFileName: manifest.fileName,
            offset,
            limit: structureWindowRows(),
            total: 250,
            items: Array.from(
              { length: structureWindowRows() },
              (_, index) => entryAt(offset + index),
            ),
            entries: { status: "decoded" },
          },
        },
      },
    }));
    expect(predicted).toEqual(settled);
  });
});

describe("Outline disclosure ownership and accessibility", () => {
  test("loads Column paths through Outline without swapping the Editor window", async () => {
    const calls: Array<[number, number, "route" | "outline" | undefined]> = [];
    const actions = {
      targetKind: "parquetFile",
      loadColumnChunkPage: async (
        rowGroup: number,
        offset: number,
        owner?: "route" | "outline",
      ) => {
        calls.push([rowGroup, offset, owner]);
      },
    } as InspectionSessionBinding["actions"];
    const current = { ...session(), actions };
    const rows = projectInspectionOutline(
      current,
      labels,
      new Set(["file", "row-groups", "row-group-range:0:99"]),
    );
    const rowGroup = rows.find((row) => row.id === "row-group:0")!;
    const navigated: InspectionRoute[] = [];
    await loadInspectionOutlineRow(current, rowGroup, (route) => navigated.push(route));
    expect(calls).toEqual([[0, 0, "outline"]]);
    expect(navigated).toEqual([]);

    const wide: InspectionSessionBinding = {
      ...current,
      data: current.data.targetKind === "parquetFile"
        ? {
            ...current.data,
            overview: current.data.overview
              ? { ...current.data.overview, leafColumnCount: 501 }
              : null,
          }
        : current.data,
    };
    const ranged = projectInspectionOutline(
      wide,
      labels,
      new Set([
        "file",
        "row-groups",
        "row-group-range:0:99",
        "row-group:0",
      ]),
    // The second Column range starts one Evidence window in, and the load it
    // carries asks for exactly that window.
    ).find((row) => row.id === `column-range:0:${structureWindowRows()}:${structureWindowRows() * 2 - 1}`)!;
    await loadInspectionOutlineRow(wide, ranged, (route) => navigated.push(route));
    expect(calls).toEqual([
      [0, 0, "outline"],
      [0, structureWindowRows(), "outline"],
    ]);
    expect(navigated).toEqual([]);
  });

  test("keeps a stable Column Chunk ordinal prefix after its column name loads", () => {
    const base = session();
    const columns = makeMockColumnChunks(0);
    const loaded: InspectionSessionBinding = {
      ...base,
      data: base.data.targetKind === "parquetFile"
        ? {
            ...base.data,
            columnChunks: {
              0: {
                status: "available",
                offset: 0,
                limit: 100,
                total: columns.length,
                items: columns,
              },
            },
          }
        : base.data,
    };
    const rows = projectInspectionOutline(
      loaded,
      labels,
      new Set([
        "file",
        "row-groups",
        "row-group-range:0:99",
        "row-group:0",
      ]),
    );
    expect(rows.find((row) => row.id === "column:0:0")?.label)
      .toBe("Column Chunk #0 · vendor_id");
    expect(rows.find((row) => row.id === "column:0:1")?.label)
      .toBe("Column Chunk #1 · pickup_at");
  });

  test("shares retained Column paths with Outline and Quick Navigation", () => {
    const route: InspectionRoute = {
      root: "file",
      file: {
        kind: "parquetFile",
        page: { page: "column-chunk", rowGroup: 0, column: 1 },
      },
    };
    const base = session(route);
    const withDirectory: InspectionSessionBinding = {
      ...base,
      data: base.data.targetKind === "parquetFile"
        ? {
            ...base.data,
            columnPaths: {
              1: "pickup_at",
            },
            columnChunks: {},
          }
        : base.data,
    };
    const rows = projectInspectionOutline(
      withDirectory,
      labels,
      new Set(inspectionOutlineAncestorIds(withDirectory)),
    );
    expect(rows.find((row) => row.id === "column:0:1")?.label)
      .toBe("Column Chunk #1 · pickup_at");
    const navigation = projectInspectionNavigation(withDirectory, labels);
    expect(navigation[0].children[1].children[0].children[0]?.label)
      .toBe("pickup_at");
  });

  test("loads a non-addressed Column's Pages from disclosure without navigating", async () => {
    const calls: Array<[number, number, number, "route" | "outline" | undefined]> = [];
    const base = session();
    const current: InspectionSessionBinding = {
      ...base,
      actions: {
        targetKind: "parquetFile",
        loadParquetPagePage: async (rowGroup, column, offset, owner) => {
          calls.push([rowGroup, column, offset, owner]);
        },
      } as InspectionSessionBinding["actions"],
    };
    const rows = projectInspectionOutline(
      current,
      labels,
      new Set([
        "file",
        "row-groups",
        "row-group-range:0:99",
        "row-group:0",
      ]),
    );
    const column = rows.find((row) => row.id === "column:0:0")!;
    expect(column).toMatchObject({
      expandable: true,
      expanded: false,
      loadOnExpand: {
        kind: "parquetPages",
        rowGroup: 0,
        column: 0,
        offset: 0,
      },
    });
    const navigated: InspectionRoute[] = [];
    await loadInspectionOutlineRow(current, column, (route) => navigated.push(route));
    expect(calls).toEqual([[0, 0, 0, "outline"]]);
    expect(navigated).toEqual([]);
  });

  test("projects cached Outline Pages under a non-addressed Column", () => {
    const base = session();
    const pages = makeMockParquetPages(0, 0);
    const withRetainedPages: InspectionSessionBinding = {
      ...base,
      outline: {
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
        pendingColumn: null,
        pendingPage: null,
      },
    };
    const rows = projectInspectionOutline(
      withRetainedPages,
      labels,
      new Set([
        "file",
        "row-groups",
        "row-group-range:0:99",
        "row-group:0",
        "column:0:0",
      ]),
    );
    expect(rows.find((row) => row.id === "column:0:0")).toMatchObject({
      expandable: true,
      expanded: true,
      loadOnExpand: undefined,
    });
    expect(rows.some((row) => row.id.startsWith("page:0:0:"))).toBe(true);
  });

  test("shows Outline loading only beneath the requested Column", () => {
    const base = session();
    const loading: InspectionSessionBinding = {
      ...base,
      outline: {
        pages: {},
        pendingColumn: null,
        pendingPage: { rowGroup: 0, column: 0, offset: 0 },
      },
    };
    const rows = projectInspectionOutline(
      loading,
      labels,
      new Set([
        "file",
        "row-groups",
        "row-group-range:0:99",
        "row-group:0",
        "column:0:0",
        "column:0:1",
      ]),
    );
    expect(rows.find((row) => row.id === "column:0:0"))
      .toMatchObject({ expandable: true, expanded: true });
    expect(rows.find((row) => row.id === "column:0:1"))
      .toMatchObject({
        expandable: true,
        expanded: false,
        loadOnExpand: {
          kind: "parquetPages",
          rowGroup: 0,
          column: 1,
          offset: 0,
        },
      });
    expect(rows.some((row) => row.id === "page-loading:0:0")).toBe(true);
    expect(rows.some((row) => row.id === "page-loading:0:1")).toBe(false);
  });

  test("keeps an addressed Column expandable after its Route load settles", () => {
    const route: InspectionRoute = {
      root: "file",
      file: {
        kind: "parquetFile",
        page: { page: "column-chunk", rowGroup: 0, column: 0 },
      },
    };
    const base = session(route);
    const loading: InspectionSessionBinding = {
      ...base,
      ui: { ...base.ui, busy: "pages" },
    };
    const expanded = new Set([
      "file",
      "row-groups",
      "row-group-range:0:99",
      "row-group:0",
      "column:0:0",
    ]);
    const loadingRows = projectInspectionOutline(loading, labels, expanded);
    expect(loadingRows.find((row) => row.id === "column:0:0"))
      .toMatchObject({ expandable: true, expanded: true });
    expect(loadingRows.some((row) => row.id === "page-loading:0:0")).toBe(true);

    const readyRows = projectInspectionOutline(base, labels, expanded);
    expect(readyRows.find((row) => row.id === "column:0:0"))
      .toMatchObject({
        expandable: true,
        expanded: false,
        loadOnExpand: {
          kind: "parquetPages",
          rowGroup: 0,
          column: 0,
          offset: 0,
        },
      });
    expect(readyRows.some((row) => row.id === "page-loading:0:0")).toBe(false);
  });

  test("retains previously revealed Route branches while marking the new path current", () => {
    let disclosure = createInspectionOutlineDisclosureState();
    const pageAncestors = new Set([
      "file",
      "row-groups",
      "row-group:8",
      "column:8:1",
    ]);
    disclosure = revealInspectionOutlineRoute(
      disclosure,
      "page-route",
      pageAncestors,
    );
    const pageExpanded = resolveInspectionOutlineExpandedIds(
      disclosure.expandedIds,
      pageAncestors,
    );
    expect(pageExpanded).toEqual(new Set([
      "file",
      "row-groups",
      "row-group:8",
      "column:8:1",
    ]));

    const rowGroupAncestors = new Set(["file", "row-groups", "row-group:42"]);
    disclosure = revealInspectionOutlineRoute(
      disclosure,
      "row-group-route",
      rowGroupAncestors,
    );
    const rowGroupExpanded = resolveInspectionOutlineExpandedIds(
      disclosure.expandedIds,
      rowGroupAncestors,
    );
    expect(rowGroupExpanded).toEqual(new Set([
      "file",
      "row-groups",
      "row-group:8",
      "column:8:1",
      "row-group:42",
    ]));

    disclosure = toggleInspectionOutlineDisclosure(
      disclosure,
      "row-group-route",
      rowGroupAncestors,
      "row-group:8",
      false,
    );
    expect(disclosure.expandedIds.has("row-group:8")).toBe(false);
  });

  test("keeps independent disclosure memory when the active Tab changes", () => {
    const bucket = revealInspectionOutlineRoute(
      createInspectionOutlineDisclosureState(),
      "bucket-route",
      new Set(["file", "current-revision", "layout", "bucket"]),
    );
    const manifest = revealInspectionOutlineRoute(
      createInspectionOutlineDisclosureState(),
      "manifest-route",
      new Set(["file", "current-revision", "manifests", "entry"]),
    );
    let tabs: ReadonlyMap<string, typeof bucket> = new Map();
    tabs = retainInspectionOutlineTabState(tabs, "tab-bucket", bucket);
    tabs = retainInspectionOutlineTabState(tabs, "tab-manifest", manifest);

    expect(tabs.get("tab-bucket")?.expandedIds.has("bucket")).toBe(true);
    expect(tabs.get("tab-bucket")?.expandedIds.has("entry")).toBe(false);
    expect(tabs.get("tab-manifest")?.expandedIds.has("entry")).toBe(true);
  });

  test("the tree owns an accessible name independently of its nav wrapper", () => {
    const markup = renderToStaticMarkup(createElement(
      I18nProvider,
      null,
      createElement(
        FormatFrontendProvider,
        {
          store: createFixedFormatCapabilityStore(completeFormatFrontends),
          children: createElement(InspectionSessionOutline, {
            session: session(),
            labels,
            onNavigate: () => undefined,
          }),
        },
      ),
    ));
    expect(markup).toContain('role="tree" aria-label="Outline"');
  });

  test("gives a standalone ORC file the same address tree its Paimon-owned twin gets", () => {
    // The Outline used to project the navigation trace for a standalone ORC
    // Target: Stripes had no disclosure and listed nothing until a table drill
    // had already moved the Route inside a Stripe. The same file inside a
    // Paimon table got the full tree, so one ORC file had two outlines
    // depending on which tab it was opened from.
    const collapsed = projectInspectionOutline(
      orcSession({ page: "stripes" }),
      labels,
      new Set(["file"]),
    );
    const stripes = collapsed.find((row) => row.id === "orc-stripes");
    expect(stripes).toMatchObject({ label: "Stripes", expandable: true });
    // The Stripe window is in hand when the file opens, so expanding it asks
    // for nothing.
    expect(stripes?.loadOnExpand).toBeUndefined();

    const expanded = projectInspectionOutline(
      orcSession({ page: "stripes" }),
      labels,
      new Set(["file", "orc-stripes"]),
    );
    expect(expanded.map((row) => row.id)).toContain("orc-stripe:0");
    expect(expanded.map((row) => row.id)).toContain("orc-stripe:1");
    // ...and a Stripe's Columns are per-Stripe, so those do ask.
    const stripe = expanded.find((row) => row.id === "orc-stripe:0");
    expect(stripe).toMatchObject({ expandable: true });
    expect(stripe?.loadOnExpand).toEqual({ kind: "orcColumns", stripe: 0, offset: 0 });

    // Schema is a peer of Stripes and lists its own nodes from the same window.
    const withSchema = projectInspectionOutline(
      orcSession({ page: "stripes" }),
      labels,
      new Set(["file", "orc-schema"]),
    );
    expect(withSchema.map((row) => row.id)).toContain("orc-schema-node:1");
  });

  test("filters standalone ORC navigation and lazy disclosure through its module capabilities", () => {
    const admitted = createReducedFormatFrontendsForTest({
      declared: ["orc.recognize", "orc.open", "orc.stripes"],
    });
    const current = orcSession({ page: "stripes" });
    const navigation = projectInspectionNavigation(current, labels, admitted);
    const file = navigation.find((node) => node.id === "file");
    expect(navigation.map((node) => node.id)).toEqual(["file", "revision"]);
    expect(file?.children.map((node) => node.id)).toEqual(["orc-stripes"]);

    const outline = projectInspectionOutline(
      current,
      labels,
      new Set(["file", "orc-stripes"]),
      admitted,
    );
    expect(outline.map((row) => row.id)).not.toContain("orc-schema");
    expect(outline.find((row) => row.id === "orc-stripe:0")).toMatchObject({
      expandable: false,
      loadOnExpand: undefined,
    });
  });

  test("opens a standalone ORC outline down to whichever level the Route names", () => {
    expect(inspectionOutlineAncestorIds(orcSession({ page: "stripes" })))
      .toEqual(["file"]);
    expect(inspectionOutlineAncestorIds(orcSession({ page: "stripe", stripe: 3 })))
      .toEqual(["file", "orc-stripes"]);
    expect(inspectionOutlineAncestorIds(
      orcSession({ page: "column", stripe: 3, column: 2 }),
    )).toEqual(["file", "orc-stripes", "orc-stripe:3"]);
  });

  test("gives a standalone Avro file its complete module-owned address tree", () => {
    const collapsed = projectInspectionOutline(
      avroSession({ page: "blocks" }),
      labels,
      new Set(["file"]),
    );
    expect(collapsed.map((row) => row.id)).toEqual([
      "file",
      "avro-header",
      "avro-schema",
      "avro-blocks",
      "revision",
      "query",
    ]);
    expect(collapsed.find((row) => row.id === "avro-blocks")).toMatchObject({
      label: "Data Blocks",
      expandable: true,
      loadOnExpand: undefined,
    });

    const expanded = projectInspectionOutline(
      avroSession({ page: "block", block: 0 }),
      labels,
      new Set(["file", "avro-blocks", "avro-block:0"]),
    );
    expect(expanded.find((row) => row.id === "avro-block:0")).toMatchObject({
      label: "Data Block 0",
      current: true,
      expandable: true,
    });
    expect(expanded.find((row) => row.id === "avro-block:0:stored-payload"))
      .toMatchObject({ label: "Stored payload" });
  });

  test("filters standalone Avro navigation and detail disclosure through its module capabilities", () => {
    const admitted = createReducedFormatFrontendsForTest({
      declared: ["avro.recognize", "avro.open", "avro.blocks"],
    });
    const current = avroSession({ page: "blocks" });
    const navigation = projectInspectionNavigation(current, labels, admitted);
    const file = navigation.find((node) => node.id === "file");
    expect(navigation.map((node) => node.id)).toEqual(["file", "revision"]);
    expect(file?.children.map((node) => node.id)).toEqual(["avro-blocks"]);

    const outline = projectInspectionOutline(
      current,
      labels,
      new Set(["file", "avro-blocks"]),
      admitted,
    );
    expect(outline.map((row) => row.id)).not.toContain("avro-header");
    expect(outline.map((row) => row.id)).not.toContain("avro-schema");
    expect(outline.find((row) => row.id === "avro-block:0")).toMatchObject({
      expandable: false,
    });
  });

  test("opens a standalone Avro outline down to the addressed Block payload", () => {
    expect(inspectionOutlineAncestorIds(avroSession({ page: "blocks" })))
      .toEqual(["file"]);
    expect(inspectionOutlineAncestorIds(avroSession({ page: "block", block: 3 })))
      .toEqual(["file", "avro-blocks"]);
    expect(inspectionOutlineAncestorIds(
      avroSession({ page: "block-stored-payload", block: 3 }),
    )).toEqual(["file", "avro-blocks", "avro-block:3"]);
  });

  test("projects and capability-filters the complete standalone CSV tree", () => {
    const complete = projectInspectionOutline(
      csvSession("contract"),
      labels,
      new Set(["file"]),
    );
    expect(complete.map((row) => row.id)).toEqual([
      "file",
      "csv-contract",
      "revision",
      "query",
    ]);
    expect(complete.find((row) => row.id === "csv-contract")).toMatchObject({
      label: "CSV read contract",
      current: true,
    });
    expect(inspectionOutlineAncestorIds(csvSession("contract"))).toEqual(["file"]);

    const reduced = createReducedFormatFrontendsForTest({
      declared: ["csv.recognize", "csv.open"],
    });
    const navigation = projectInspectionNavigation(csvSession("overview"), labels, reduced);
    expect(navigation.map((node) => node.id)).toEqual(["file", "revision"]);
    expect(navigation[0]?.children).toEqual([]);
    expect(projectInspectionOutline(
      csvSession("overview"),
      labels,
      new Set(["file"]),
      reduced,
    ).map((row) => row.id)).toEqual(["file", "revision"]);
  });
});
