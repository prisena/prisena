import { describe, expect, test } from "bun:test";
import type { ActivePreviewContext } from "../src/components/workbench/activeTabTools";
import {
  projectActivePreviewContext as projectActivePreviewContextWith,
  projectActiveTabTools as projectActiveTabToolsWith,
} from "../src/components/workbench/activeTabTools";
import {
  makeMockParquetPages,
  mockOverview,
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
import { mockQueryRun, recordedPreview } from "./tabularFixtures";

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
  producer: null,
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
    latestRun: mockQueryRun,
    ui: { quickLookExpanded: [], quickLookHover: null, quickLookRowFilter: {}, activeSection: "overview",
      selectedRowGroup: null,
      selectedColumn: null, busy: null, error: null, errorCategory: null, queryDraft: "select 1" },
    actions: {} as InspectionSessionBinding["actions"],
  };
}

describe("active Tab Tool availability", () => {
  test("Parquet file and schema previews expose Row Group ownership outside the directory", () => {
    const preview: InspectionPreviewState = {
      requestId: "preview-file", scope: { kind: "file" }, scopeKey: "file",
      offset: 0, limit: 2, data: recordedPreview({ kind: "file" }, 0, 2),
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
      data: recordedPreview({ kind: "file" }, 0, 50),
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
});
