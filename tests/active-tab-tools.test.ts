import { fixtureReference } from "./paimonFixtureReferences";
import { describe, expect, test } from "bun:test";
import type { ActivePreviewContext } from "../src/components/workbench/activeTabTools";
import {
  projectActivePreviewContext as projectActivePreviewContextWith,
  projectActiveTabTools as projectActiveTabToolsWith,
} from "../src/components/workbench/activeTabTools";
import {
  mockOrcOverview,
  mockOrcStreamDetail,
  mockOrcStreamPage,
} from "../src/api/formatBrowserFixtures";
import {
  makeMockParquetPreview,
  makeMockParquetPages,
  mockOverview,
  mockQueryResult,
} from "../src/mockData";
import type {
  InspectionPageDetailState,
  InspectionPreviewState,
  InspectionSessionBinding,
  InspectionTabBinding,
} from "../src/types";
import {
  createReducedFormatFrontendsForTest,
  createCompleteFormatFrontendsForTest,
} from "../src/formats/frontend";

const completeFormatFrontends = createCompleteFormatFrontendsForTest();
/** Test-local default: production call sites read the live realm directory. */
const projectActivePreviewContext = (
  a0: Parameters<typeof projectActivePreviewContextWith>[0],
  capabilities: Parameters<typeof projectActivePreviewContextWith>[1] = completeFormatFrontends,
) => projectActivePreviewContextWith(a0, capabilities);

/** Test-local default: production call sites read the live realm directory. */
const projectActiveTabTools = (
  a0: Parameters<typeof projectActiveTabToolsWith>[0],
  capabilities: Parameters<typeof projectActiveTabToolsWith>[1] = completeFormatFrontends,
) => projectActiveTabToolsWith(a0, capabilities);


const reference = {
  sessionId: "session-1",
  targetKind: "parquetFile" as const,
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
};

function session(
  tab: InspectionTabBinding,
  preview: InspectionPreviewState | null,
  pageDetail: InspectionPageDetailState | null = null,
): InspectionSessionBinding {
  return {
    tab,
    route: tab.route,
    data: {
      quickLook: {},
      targetKind: "parquetFile",
      overview: mockOverview,
      rowGroups: [],
      rowGroupOffset: 0,
      rowGroupLimit: 100,
      rowGroupTotal: mockOverview.rowGroupCount,
      columnPaths: {},
      columnChunks: {},
      pages: {},
      preview,
      pageDetail,
      query: null,
    },
    latestRun: mockQueryResult,
    ui: { quickLookExpanded: [], quickLookHover: null, quickLookRowFilter: {}, activeSection: "overview",
      selectedRowGroup: null,
      selectedColumn: null, busy: null, error: null, errorCategory: null, queryDraft: "select 1" },
    actions: {} as InspectionSessionBinding["actions"],
  };
}

describe("active Tab Tool availability", () => {
  test("Paimon scope ancestry comes from the retained request instead of the route used to revisit it", () => {
    const bucketReference = fixtureReference<"bucket-coordinate">("paimon-bucket-coordinate-test-3");
    const scope = { kind: "paimon" as const, scope: { kind: "bucket" as const, bucketReference } };
    const preview: InspectionPreviewState = { requestId: "frozen-preview", scope, scopeKey: "table",
      scopeDisplay: { partitionLabel: "east", bucketId: 3 }, navigationOffsets: [0], offset: 0, limit: 2, data: null, loading: true, error: null,
    };
    for (const partitionLabel of ["east", undefined, "other display ancestry"]) {
      const active = session({ ...reference, kind: "file", tabId: "table-file", targetKind: "paimonTable",
        route: { root: "file", file: { kind: "paimonTable", page: { page: "layout", partitionLabel, bucketId: 3, bucketReference } } },
      }, preview);
      expect(projectActivePreviewContext(active)?.scopeDisplay).toEqual({ partitionLabel: "east", bucketId: 3 });
    }
  });
  test("file scope names the addressed member without substituting its containing table", () => {
    const preview: InspectionPreviewState = {
      requestId: "member-preview", scope: { kind: "file" }, scopeKey: "member:file",
      offset: 0, limit: 2, data: makeMockParquetPreview({ kind: "file" }, 0, 2),
      navigationOffsets: [0], loading: false, error: null,
    };
    for (const dataFileName of ["part-0001.parquet", undefined]) {
      const active = session({
        ...reference, kind: "file", tabId: "file-tab", targetKind: "paimonTable", sourceName: "trips_by_vendor",
        route: { root: "file", file: { kind: "paimonTable", page: {
          page: "data-file", dataFileName, fileReference: "member-1", within: { page: "overview" },
        } } },
      }, preview);
      const context = projectActivePreviewContext(active);
      expect(context?.sourceName).toBe("trips_by_vendor");
      expect(context?.fileName).toBe(dataFileName ?? null);
    }
  });

  test("Parquet file and schema previews expose Row Group ownership outside the directory", () => {
    const preview: InspectionPreviewState = {
      requestId: "preview-file", scope: { kind: "file" }, scopeKey: "file",
      offset: 0, limit: 2, data: makeMockParquetPreview({ kind: "file" }, 0, 2),
      navigationOffsets: [0], loading: false, error: null,
    };
    for (const page of [{ page: "overview" }, { page: "schema" }, { page: "schema-field", fieldId: "vendor_id" }] as const) {
      const active = session({
        ...reference, kind: "file", tabId: "file-tab",
        route: { root: "file", file: { kind: "parquetFile", page } },
      }, preview);
      expect(projectActivePreviewContext(active)?.showRowGroupColumn).toBe(true);
    }
  });
  test("admits only shell Tools when no Tab is active", () => {
    expect(projectActiveTabTools(null)).toEqual({
      activeTabKind: "none",
      availableViews: ["workspaceExplorer", "activeTabOutline"],
      preview: null,
      physicalEntries: null,
      runResult: null,
    });
    expect(projectActivePreviewContext(null)).toBeNull();
  });

  test("admits Evidence and the File Tab's current Preview slot", () => {
    const preview: InspectionPreviewState = {
      requestId: "preview-1",
      navigationOffsets: [0],
      scope: { kind: "file" },
      scopeKey: "file",
      offset: 0,
      limit: 50,
      data: makeMockParquetPreview({ kind: "file" }, 0, 50),
      loading: false,
      error: null,
    };
    const active = session({
      ...reference,
      kind: "file",
      tabId: "file-tab",
      route: {
        root: "file",
        file: { kind: "parquetFile", page: { page: "row-groups" } },
      },
    }, preview);

    const expectedPreview: ActivePreviewContext = {
      kind: "filePreview",
      sessionId: "session-1",
      tabId: "file-tab",
      sourceName: "demo.parquet",
      sourceRevision: "revision-1",
      fileName: "demo.parquet",
      preview,
      showRowGroupColumn: true,
    };
    expect(projectActivePreviewContext(active)).toEqual(expectedPreview);
    expect(projectActiveTabTools(active)).toEqual({
      activeTabKind: "file",
      availableViews: [
        "workspaceExplorer",
        "activeTabOutline",
        "evidence",
        "preview",
      ],
      preview: expectedPreview,
      physicalEntries: null,
      runResult: null,
    });
  });

  test("keeps the Parquet Preview Tool visible when that function is not selected", () => {
    const active = session({
      ...reference,
      kind: "file",
      tabId: "file-tab",
      route: {
        root: "file",
        file: { kind: "parquetFile", page: { page: "overview" } },
      },
    }, null);
    const admitted = createReducedFormatFrontendsForTest({
      declared: ["parquet.recognize", "parquet.open"],
    });

    expect(projectActiveTabTools(active, admitted)).toMatchObject({
      availableViews: ["workspaceExplorer", "activeTabOutline", "evidence", "preview"],
      preview: null,
    });
  });

  test("keeps an idle Preview slot and never falls back to File Latest Run", () => {
    const active = session({
      ...reference,
      kind: "file",
      tabId: "file-tab",
      route: { root: "query" },
    }, null);
    expect(projectActivePreviewContext(active)).toBeNull();
    expect(projectActiveTabTools(active)).toEqual({
      activeTabKind: "file",
      availableViews: [
        "workspaceExplorer",
        "activeTabOutline",
        "evidence",
        "preview",
      ],
      preview: null,
      physicalEntries: null,
      runResult: null,
    });
  });

  test("admits Physical entries beside Preview only after explicit Page introspection starts", () => {
    const pages = makeMockParquetPages(0, 1);
    const page = pages[0];
    if (!page) throw new Error("Expected a mock physical Page");
    const active = session({
      ...reference,
      kind: "file",
      tabId: "file-tab",
      route: {
        root: "file",
        file: {
          kind: "parquetFile",
          page: {
            page: "page",
            rowGroup: 0,
            column: 1,
            parquetPage: page.ordinal,
          },
        },
      },
    }, null, {
      requestId: "detail-1",
      subjectKey: "session",
      rowGroup: 0,
      column: 1,
      page: page.ordinal,
      data: null,
      loading: true,
      error: null,
    });
    if (active.data.targetKind !== "parquetFile") throw new Error("Expected Parquet data");
    active.data.pages["0:1"] = {
      status: "available",
      rowGroup: 0,
      column: 1,
      offset: 0,
      limit: 100,
      total: pages.length,
      items: pages,
      warnings: [],
    };
    const projection = projectActiveTabTools(active);
    expect(projection).toMatchObject({
      activeTabKind: "file",
      availableViews: [
        "workspaceExplorer",
        "activeTabOutline",
        "evidence",
        "preview",
        "physicalEntries",
      ],
      preview: null,
      physicalEntries: {
        kind: "pageDetail",
        subjectKey: "session",
        detailState: { requestId: "detail-1", loading: true },
      },
      runResult: null,
    });
    const withoutIntrospection = createReducedFormatFrontendsForTest({
      declared: [
        "parquet.recognize",
        "parquet.open",
        "parquet.row-groups",
        "parquet.column-chunks",
        "parquet.pages",
        "parquet.preview",
      ],
    });
    expect(projectActiveTabTools(active, withoutIntrospection)).toMatchObject({
      availableViews: [
        "workspaceExplorer",
        "activeTabOutline",
        "evidence",
        "preview",
      ],
      physicalEntries: null,
    });

    active.route = {
      root: "file",
      file: {
        kind: "parquetFile",
        page: {
          page: "page-stored-payload",
          rowGroup: 0,
          column: 1,
          parquetPage: page.ordinal,
        },
      },
    };
    expect(projectActiveTabTools(active)).toMatchObject({
      availableViews: [
        "workspaceExplorer",
        "activeTabOutline",
        "evidence",
        "preview",
        "physicalEntries",
      ],
      physicalEntries: {
        kind: "pageDetail",
        detailState: { requestId: "detail-1", loading: true },
      },
    });

  });

  test("admits format-native Physical entries for the exact ORC Stream Introspect subject", () => {
    const detail = mockOrcStreamDetail(0);
    const route = {
      root: "file" as const,
      file: {
        kind: "orcFile" as const,
        page: { page: "stream" as const, stripe: 0, stream: 0 },
      },
    };
    const tab = {
      ...reference,
      sessionId: "session-orc",
      targetKind: "orcFile" as const,
      sourceName: mockOrcOverview.sourceName,
      sourcePath: mockOrcOverview.sourcePath,
      sourceRevision: mockOrcOverview.sourceRevision,
      fileSize: mockOrcOverview.fileSize,
      kind: "file" as const,
      tabId: "file-tab-orc",
      route,
    };
    const active: InspectionSessionBinding = {
      tab,
      route,
      data: {
        quickLook: {},
        targetKind: "orcFile",
        overview: mockOrcOverview,
        schema: null,
        stripes: null,
        columns: {},
        streams: { "0:all": mockOrcStreamPage(undefined, 0, 100) },
        streamDetails: { "0:0": detail },
        streamDetail: {
          requestId: "orc-detail-1",
          subjectKey: "session",
          stripe: 0,
          stream: 0,
          offset: 0,
          limit: 100,
          data: detail,
          loading: false,
          error: null,
        },
        preview: null,
        pageDetail: null,
        query: null,
      },
      latestRun: null,
      ui: { quickLookExpanded: [], quickLookHover: null, quickLookRowFilter: {}, activeSection: "overview",
        selectedRowGroup: null,
        selectedColumn: null, busy: null, error: null, errorCategory: null, queryDraft: "select 1" },
      actions: {} as InspectionSessionBinding["actions"],
    };

    expect(projectActiveTabTools(active)).toMatchObject({
      activeTabKind: "file",
      availableViews: [
        "workspaceExplorer",
        "activeTabOutline",
        "evidence",
        "preview",
        "physicalEntries",
      ],
      physicalEntries: {
        kind: "orcStreamDetail",
        subjectKey: "session",
        stripe: 0,
        stream: 0,
        detailState: { requestId: "orc-detail-1", loading: false },
      },
    });

    active.route = {
      root: "file",
      file: {
        kind: "orcFile",
        page: { page: "stream-stored-payload", stripe: 0, stream: 0 },
      },
    };
    expect(projectActiveTabTools(active)).toMatchObject({
      physicalEntries: {
        kind: "orcStreamDetail",
        stream: 0,
      },
    });

    active.route = {
      root: "file",
      file: {
        kind: "orcFile",
        page: { page: "stream", stripe: 0, stream: 1 },
      },
    };
    expect(projectActiveTabTools(active)).toMatchObject({
      availableViews: [
        "workspaceExplorer",
        "activeTabOutline",
        "evidence",
        "preview",
      ],
      physicalEntries: null,
    });

    active.route = route;
    const withoutIntrospection = createReducedFormatFrontendsForTest({
      declared: [
        "orc.recognize",
        "orc.open",
        "orc.stripes",
        "orc.streams",
        "orc.preview",
      ],
    });
    expect(projectActiveTabTools(active, withoutIntrospection)).toMatchObject({
      availableViews: [
        "workspaceExplorer",
        "activeTabOutline",
        "evidence",
        "preview",
      ],
      physicalEntries: null,
    });

    const withoutPreview = createReducedFormatFrontendsForTest({
      declared: [
        "orc.recognize",
        "orc.open",
        "orc.stripes",
        "orc.streams",
        "orc.stream-introspect",
      ],
    });
    expect(projectActiveTabTools(active, withoutPreview)).toMatchObject({
      availableViews: [
        "workspaceExplorer",
        "activeTabOutline",
        "evidence",
        "physicalEntries",
      ],
      preview: null,
      physicalEntries: { kind: "orcStreamDetail" },
    });
  });
});
