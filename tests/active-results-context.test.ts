import { describe, expect, test } from "bun:test";
import { projectActiveResultsContext } from "../src/components/workbench/activeResultsContext";
import {
  makeMockParquetPreview,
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
      query: null,
    },
    latestRun: mockQueryResult,
    ui: { busy: null, error: null, errorCategory: null, queryDraft: "select 1" },
    actions: {} as InspectionSessionBinding["actions"],
  };
}

describe("active Results context", () => {
  test("prefers a File Tab's current-data preview over its Latest Run", () => {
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

    expect(projectActiveResultsContext(active)).toEqual({
      kind: "filePreview",
      sessionId: "session-1",
      tabId: "file-tab",
      sourceName: "demo.parquet",
      sourceRevision: "revision-1",
      preview,
      showRowGroupColumn: true,
    });
  });

  test("falls back to the File Tab's Latest Run after preview dismissal", () => {
    const active = session({
      ...reference,
      kind: "file",
      tabId: "file-tab",
      route: { root: "query" },
    }, null);
    expect(projectActiveResultsContext(active)).toMatchObject({
      kind: "fileLatest",
      query: mockQueryResult,
    });
  });
});
