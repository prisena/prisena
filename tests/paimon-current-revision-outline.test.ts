import { describe, expect, test } from "bun:test";
import {
  browserPaimonAccountPage,
  browserPaimonCurrentRevisionRoot,
} from "../src/api/paimonBrowserFixtures";
import {
  inspectionOutlineAncestorIds,
  projectInspectionOutline,
} from "../src/components/workbench/inspectionOutlineModel";
import { projectInspectionNavigation } from "../src/components/workbench/inspectionNavigationModel";
import { mockPaimonOverview } from "../src/mockData";
import type {
  InspectionNavigationLabels,
} from "../src/components/workbench/inspectionNavigationModel";
import type {
  InspectionSessionBinding,
  PaimonInspectorActions,
} from "../src/types";
import { paimonRoute } from "../src/workbench/inspectionRoute";

const labels: InspectionNavigationLabels = {
  ariaLabel: "Paimon outline",
  fileOverview: "File",
  schema: "Schema",
  rowGroups: "Row Groups",
  query: "Query",
  run: "Run",
  runSummary: "Summary",
  plans: "Plans",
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
  snapshot: "Snapshot",
  currentRevision: "Current Revision",
  manifests: "Manifests",
  dataFiles: "Data files",
  dataFile: "Data File",
  layout: "Partitions & buckets",
  changelog: "Changelog",
  indexes: "Indexes",
  deletionVectors: "Deletion vectors",
  manifestRange: (a, b) => `${a}-${b}`,
  entryRange: (a, b) => `${a}-${b}`,
};

function session(): InspectionSessionBinding {
  const page = browserPaimonAccountPage(mockPaimonOverview, {
    kind: "partitions",
    parent: null,
    offset: 0,
    limit: 100,
  });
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
      route: { root: "file", file: paimonRoute({ page: "layout" }) },
    },
    route: { root: "file", file: paimonRoute({ page: "layout" }) },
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
        outlineAccountPages: {},
        retainedText: {
          snapshotJson: { committed: null, pending: false, error: null },
          schemaJson: { committed: null, pending: false, error: null },
        },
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
    actions: { targetKind: "paimonTable" } as PaimonInspectorActions,
  };
}

describe("Current Revision Outline projection", () => {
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

  test("gives an available ORC Data Entity a format-native Stripes entry route", () => {
    const current = session();
    const page = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "dataFileIdentities",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (page.kind !== "dataFileIdentities") throw new Error("identity page");
    const orc = {
      ...page.items[0]!,
      fileName: "part-0.orc",
      fileFormat: "orc" as const,
      fileReference: "paimon-file-orc-outline",
      structureAvailability: { status: "available" as const },
    };
    current.data.sessionProjection.currentRevisionPage = { ...page, items: [orc] };
    const file = projectInspectionNavigation(current, labels)[0]!;
    const dataFiles = file.children.find((child) => child.id === "data-files");
    expect(dataFiles?.children[0]?.route).toEqual({
      root: "file",
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: orc.dataFileIdentityReference,
        fileReference: orc.fileReference,
        within: null,
        physical: { kind: "orcFile", page: { page: "stripes" } },
        accountRequest: {
          kind: "dataFileIdentities",
          parent: null,
          offset: 0,
          limit: 100,
        },
      }),
    });
  });
});
