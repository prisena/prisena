import { describe, expect, test } from "bun:test";
import {
  projectActivePageDetailContext,
  projectActivePreviewContext,
  projectActiveTabTools,
} from "../src/components/workbench/activeTabTools";
import {
  makeMockParquetPreview,
  makeMockParquetPageDetail,
  makeMockParquetPages,
  mockOverview,
  mockQueryResult,
} from "../src/mockData";
import type {
  InspectionPreviewState,
  InspectionSessionBinding,
  InspectionTabBinding,
} from "../src/types";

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
  hasError: false,
  closing: false,
};

function session(
  tab: InspectionTabBinding,
  preview: InspectionPreviewState | null,
): InspectionSessionBinding {
  return {
    tab,
    route: tab.route,
    data: {
      targetKind: "parquetFile",
      overview: mockOverview,
      rowGroups: [],
      rowGroupOffset: 0,
      rowGroupLimit: 100,
      rowGroupTotal: mockOverview.rowGroupCount,
      columnChunks: {},
      pages: {},
      preview,
      pageDetail: null,
      query: null,
    },
    latestRun: mockQueryResult,
    ui: { busy: null, error: null, errorCategory: null, queryDraft: "select 1" },
    actions: {} as InspectionSessionBinding["actions"],
  };
}

describe("active Tab Tool availability", () => {
  test("admits only shell Tools when no Tab is active", () => {
    expect(projectActiveTabTools(null)).toEqual({
      activeTabKind: "none",
      availableViews: ["workspaceExplorer", "activeTabOutline"],
      preview: null,
      runResult: null,
    });
    expect(projectActivePreviewContext(null)).toBeNull();
  });

  test("admits Evidence and the File Tab's current Preview slot", () => {
    const preview: InspectionPreviewState = {
      requestId: "preview-1",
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

    const expectedPreview = {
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
      runResult: null,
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
      runResult: null,
    });
  });

  test("projects only matching physical Page evidence without turning it into Preview", () => {
    const page = makeMockParquetPages(0, 6)[1];
    const active = session({
      ...reference,
      kind: "file",
      tabId: "file-tab",
      route: {
        root: "file",
        file: {
          kind: "parquetFile",
          page: { page: "page", rowGroup: 0, column: 6, parquetPage: page.ordinal },
        },
      },
    }, null);
    active.data.pages = {
      "0:6": {
        rowGroup: 0,
        column: 6,
        offset: 0,
        limit: 100,
        total: 1,
        items: [page],
        warnings: [],
      },
    };
    active.data.pageDetail = {
      requestId: "detail-1",
      subjectKey: "session",
      rowGroup: 0,
      column: 6,
      page: page.ordinal,
      data: makeMockParquetPageDetail(0, 6, page.ordinal),
      loading: false,
      error: null,
    };

    expect(projectActivePreviewContext(active)).toBeNull();
    expect(projectActivePageDetailContext(active)).toMatchObject({
      kind: "pageDetail",
      subjectKey: "session",
      page: { ordinal: page.ordinal },
      detailState: { requestId: "detail-1" },
    });
    active.data.pageDetail = { ...active.data.pageDetail, page: page.ordinal + 1 };
    expect(projectActivePageDetailContext(active)).toBeNull();
  });
});
