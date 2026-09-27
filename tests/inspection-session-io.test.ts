import { describe, expect, spyOn, test } from "bun:test";
import { inspectorApi } from "../src/api";
import { browserParquetQuickLookAccount } from "../src/api/quickLookBrowserFixtures";
import {
  makeMockColumnChunks,
  makeMockParquetPageDetail,
  makeMockParquetPages,
  mockOverview,
  mockParquetStructureFixture,
  mockRowGroups,
} from "../src/mockData";
import {
  FormatFrontendError,
  createReducedFormatFrontendsForTest,
  type FormatCapabilities,
  createCompleteFormatFrontendsForTest,
} from "../src/formats/frontend";

const completeFormatFrontends = createCompleteFormatFrontendsForTest();
import type {
  InspectionRoute,
  ParquetFileRoute,
} from "../src/types";
import { parquetRoute } from "../src/formats/frontend/parquetFileRoute";
import { createInspectionSessionIO } from "../src/workbench/useInspectionSessionIO";
import {
  createInspectorWorkspaceState,
  emptyMetadata,
  inspectorWorkspaceReducer,
  type InspectorWorkspaceAction,
} from "../src/workbench/workspaceReducer";
import type {
  InspectionSessionSeed,
  InspectorWorkspaceState,
} from "../src/workbench/workspaceState";
import { getSessionTabState } from "../src/workbench/workspaceSelectors";
import { structureWindowRows } from "../src/workbench/inspectionPaging";
import { recordedPreview } from "./tabularFixtures";

describe("Inspection Session Page Detail I/O admission", () => {
  test("loads Page Detail only from the explicit Introspect command while keeping the Page Route", async () => {
    const page = makeMockParquetPages(0, 1).find(
      (candidate) => candidate.previewAvailable,
    );
    if (!page) throw new Error("Expected a previewable mock Page");
    const pageRoute = standaloneRoute("page", page.ordinal);
    const harness = createHarness(parquetSeed(pageRoute));
    const calls: unknown[][] = [];
    const detailSpy = spyOn(inspectorApi, "getParquetPageDetail")
      .mockImplementation(async (...args) => {
        calls.push(args);
        return makeMockParquetPageDetail(0, 1, page.ordinal);
      });
    const previewSpy = spyOn(inspectorApi, "previewParquetData")
      .mockImplementation(async () => ({
        kind: "unavailable",
        evidenceOrigin: "browserMock",
        code: "unavailable",
        message: "test",
        warnings: [],
      }));

    try {
      await harness.io.ensureRouteData("session-io", pageRoute);
      await harness.io.loadPreview("session-io", "session-io", {
        kind: "page",
        rowGroup: 0,
        column: 1,
        page: page.ordinal,
      }, 0);
      expect(calls).toHaveLength(0);

      await harness.io.loadParquetPageDetail(
        "session-io",
        "session-io",
        0,
        1,
        page.ordinal,
      );
      expect(calls).toEqual([["session-io", 0, 1, page.ordinal]]);
      expect(getSessionTabState(harness.state, "session-io")?.route).toEqual(pageRoute);

      // Re-invoking the retained exact Page re-activates presentation without I/O.
      const retainedRequestId = getSessionTabState(harness.state, "session-io")?.pageDetail?.requestId;
      await harness.io.loadParquetPageDetail(
        "session-io",
        "session-io",
        0,
        1,
        page.ordinal,
      );
      expect(calls).toHaveLength(1);
      expect(getSessionTabState(harness.state, "session-io")?.pageDetail).toMatchObject({
        loading: false,
        data: { page: page.ordinal },
      });
      expect(getSessionTabState(harness.state, "session-io")?.pageDetail?.requestId)
        .not.toBe(retainedRequestId);

      const storedPayloadRoute = standaloneRoute(
        "page-stored-payload",
        page.ordinal,
      );
      harness.navigate(storedPayloadRoute);
      await harness.io.ensureRouteData("session-io", storedPayloadRoute);
      await harness.io.loadParquetPageDetail(
        "session-io",
        "session-io",
        0,
        1,
        page.ordinal,
      );
      expect(calls).toHaveLength(1);
    } finally {
      detailSpy.mockRestore();
      previewSpy.mockRestore();
    }
  });

  test("retries a failed Page Detail request only after another explicit Introspect", async () => {
    const page = makeMockParquetPages(0, 1).find(
      (candidate) => candidate.previewAvailable,
    );
    if (!page) throw new Error("Expected a previewable mock Page");
    const pageRoute = standaloneRoute("page", page.ordinal);
    const harness = createHarness(parquetSeed(pageRoute));
    let attempt = 0;
    const detailSpy = spyOn(inspectorApi, "getParquetPageDetail")
      .mockImplementation(async () => {
        attempt += 1;
        if (attempt === 1) throw new Error("fixture decode failed");
        return makeMockParquetPageDetail(0, 1, page.ordinal);
      });

    try {
      await harness.io.ensureRouteData("session-io", pageRoute);
      expect(attempt).toBe(0);

      await harness.io.loadParquetPageDetail(
        "session-io",
        "session-io",
        0,
        1,
        page.ordinal,
      );
      expect(attempt).toBe(1);
      expect(getSessionTabState(harness.state, "session-io")?.pageDetail).toMatchObject({
        loading: false,
        data: null,
        error: "fixture decode failed",
      });

      await harness.io.ensureRouteData("session-io", pageRoute);
      expect(attempt).toBe(1);

      await harness.io.loadParquetPageDetail(
        "session-io",
        "session-io",
        0,
        1,
        page.ordinal,
      );
      expect(attempt).toBe(2);
      expect(getSessionTabState(harness.state, "session-io")?.pageDetail).toMatchObject({
        loading: false,
        data: { page: page.ordinal },
        error: null,
      });
    } finally {
      detailSpy.mockRestore();
    }
  });
});

describe("Format function operation admission", () => {
  test("does not translate a malformed frontend contract into source state", async () => {
    const route: InspectionRoute = {
      root: "file",
      file: parquetRoute({ page: "overview" }),
    };
    const admitted = createReducedFormatFrontendsForTest({
      declared: ["parquet.recognize", "parquet.open", "parquet.preview"],
    });
    const malformed: FormatCapabilities = {
      phase: admitted.phase,
      directory: admitted.directory,
      forProvider: () => malformed,
      frontendModule: (targetKind) => admitted.frontendModule(targetKind),
      providerModule: (workerGroupId) => admitted.providerModule(workerGroupId),
      capability: (functionId) => admitted.capability(functionId),
      requireRequestable: () => {
        throw new FormatFrontendError("invalidProjection", "malformed test projection");
      },
      projectRoute: (fileRoute) => admitted.projectRoute(fileRoute),
      projectQuery: (targetKind) => admitted.projectQuery(targetKind),
      projectGeneration: (targetKind) => admitted.projectGeneration(targetKind),
    };
    const harness = createHarness(parquetSeed(route), malformed);
    const previewSpy = spyOn(inspectorApi, "previewParquetData");

    try {
      await expect(harness.io.loadPreview(
        "session-io",
        "session-io",
        { kind: "file" },
        0,
      )).rejects.toThrow("malformed test projection");
      expect(previewSpy).not.toHaveBeenCalled();
      expect(getSessionTabState(harness.state, "session-io")?.preview).toBeNull();
      expect(harness.state.sessions["session-io"].error).toBeNull();
    } finally {
      previewSpy.mockRestore();
    }
  });

  test("stops an unselected Route before Quick Look or structural I/O", async () => {
    const page = makeMockParquetPages(0, 1)[0];
    if (!page) throw new Error("Expected a mock Page");
    const route = standaloneRoute("page", page.ordinal);
    const formatFunctions = createReducedFormatFrontendsForTest({
      declared: [
        "parquet.recognize",
        "parquet.open",
        "parquet.row-groups",
        "parquet.column-chunks",
      ],
    });
    const seed: InspectionSessionSeed = {
      overview: { ...mockOverview, sessionId: "session-io" },
      openedAt: "2026-09-14T00:00:00Z",
      route,
    };
    const harness = createHarness(seed, formatFunctions);
    const initialHarness = createHarness(seed, formatFunctions);
    const directHarness = createHarness(
      seed,
      createReducedFormatFrontendsForTest({
        declared: ["parquet.recognize", "parquet.open"],
      }),
    );
    const quickLookSpy = spyOn(inspectorApi, "getQuickLookAccount");
    const rowGroupSpy = spyOn(inspectorApi, "getRowGroups");
    const columnSpy = spyOn(inspectorApi, "getColumnChunks");
    const pageSpy = spyOn(inspectorApi, "getParquetPages");

    try {
      await harness.io.ensureRouteData("session-io", route);
      await initialHarness.io.initializeSession("session-io", route);
      await directHarness.io.loadRowGroupPage("session-io", 0);
      await directHarness.io.loadColumnChunkPage("session-io", 0, 0);
      await directHarness.io.loadParquetPagePage("session-io", route, 0, 1, 0);

      expect(quickLookSpy).not.toHaveBeenCalled();
      expect(rowGroupSpy).not.toHaveBeenCalled();
      expect(columnSpy).not.toHaveBeenCalled();
      expect(pageSpy).not.toHaveBeenCalled();
      expect(harness.state.sessions["session-io"].pendingMetadata).toBeNull();
      expect(initialHarness.state.sessions["session-io"].pendingMetadata).toBeNull();
      expect(directHarness.state.sessions["session-io"].pendingMetadata).toBeNull();
      expect(Object.keys(harness.state.sessions["session-io"].quickLook)).toHaveLength(0);
      expect(harness.state.sessions["session-io"].error).toBeNull();
    } finally {
      for (const spy of [quickLookSpy, rowGroupSpy, columnSpy, pageSpy]) {
        spy.mockRestore();
      }
    }
  });

  test("stops unselected standalone Quick Look on an available Route", async () => {
    const parquetOverview: InspectionRoute = {
      root: "file",
      file: parquetRoute({ page: "overview" }),
    };
    const standalone = createHarness(
      parquetSeed(parquetOverview),
      createReducedFormatFrontendsForTest({
        declared: ["parquet.recognize", "parquet.open"],
      }),
    );
    const quickLookSpy = spyOn(inspectorApi, "getQuickLookAccount")
      .mockImplementation(async () => { throw new Error("unexpected Quick Look"); });

    try {
      await standalone.io.ensureRouteData("session-io", parquetOverview);
      await standalone.io.loadQuickLook(
        "session-io",
        { subject: { kind: "target" }, detail: "all" },
      );

      expect(quickLookSpy).not.toHaveBeenCalled();
      expect(Object.keys(standalone.state.sessions["session-io"].quickLook)).toHaveLength(0);
      expect(standalone.state.sessions["session-io"].error).toBeNull();
    } finally {
      quickLookSpy.mockRestore();
    }
  });

  test("stops unselected standalone Page Introspect before state or native I/O", async () => {
    const page = makeMockParquetPages(0, 1)[0];
    if (!page) throw new Error("Expected a Page fixture");
    const standalonePageRoute = standaloneRoute("page", page.ordinal);
    const standalone = createHarness(
      parquetSeed(standalonePageRoute),
      createReducedFormatFrontendsForTest({
        declared: [
          "parquet.recognize",
          "parquet.open",
          "parquet.row-groups",
          "parquet.column-chunks",
          "parquet.pages",
        ],
      }),
    );
    const detailSpy = spyOn(inspectorApi, "getParquetPageDetail");

    try {
      await standalone.io.loadParquetPageDetail(
        "session-io",
        "session-io",
        0,
        1,
        page.ordinal,
      );

      expect(detailSpy).not.toHaveBeenCalled();
      expect(getSessionTabState(standalone.state, "session-io")?.pageDetail).toBeNull();
      expect(standalone.state.sessions["session-io"].error).toBeNull();
    } finally {
      detailSpy.mockRestore();
    }
  });

  test("stops unselected standalone Preview before state or native I/O", async () => {
    const standalonePreviewRoute: InspectionRoute = {
      root: "file",
      file: parquetRoute({ page: "overview" }),
    };
    const standalone = createHarness(
      parquetSeed(standalonePreviewRoute),
      createReducedFormatFrontendsForTest({
        declared: ["parquet.recognize", "parquet.open"],
      }),
    );
    const parquetSpy = spyOn(inspectorApi, "previewParquetData");

    try {
      await standalone.io.loadPreview(
        "session-io",
        "session-io",
        { kind: "file" },
        0,
      );

      expect(parquetSpy).not.toHaveBeenCalled();
      expect(getSessionTabState(standalone.state, "session-io")?.preview).toBeNull();
      expect(standalone.state.sessions["session-io"].error).toBeNull();
    } finally {
      parquetSpy.mockRestore();
    }
  });

  test("keeps Stored payload Preview on its Preview function", async () => {
    const page = makeMockParquetPages(0, 1).find(
      (candidate) => candidate.previewAvailable,
    );
    if (!page) throw new Error("Expected a previewable mock Page");
    const route = standaloneRoute("page-stored-payload", page.ordinal);
    const scope = {
      kind: "page" as const,
      rowGroup: 0,
      column: 1,
      page: page.ordinal,
    };
    const harness = createHarness(parquetSeed(route));
    const preview = recordedPreview(scope, 0, 50);
    const previewSpy = spyOn(inspectorApi, "previewParquetData")
      .mockResolvedValue(preview);

    try {
      await harness.io.loadPreview("session-io", "session-io", scope, 0);

      expect(previewSpy.mock.calls).toEqual([[
        "session-io",
        scope,
        0,
        50,
        "preview-1",
      ]]);
      expect(getSessionTabState(harness.state, "session-io")?.preview)
        .toMatchObject({ loading: false, error: null, data: preview });
    } finally {
      previewSpy.mockRestore();
    }
  });

  test("does not continue standalone initialization after its Quick Look Route leaves", async () => {
    const route: InspectionRoute = {
      root: "file",
      file: parquetRoute({ page: "row-group", rowGroup: 0 }),
    };
    const harness = createHarness({
      overview: { ...mockOverview, sessionId: "session-io" },
      openedAt: "2026-09-14T00:00:00Z",
      route,
    });
    let releaseQuickLook: (() => void) | undefined;
    const quickLookSpy = spyOn(inspectorApi, "getQuickLookAccount")
      .mockImplementation((_sessionId, request) => new Promise((resolve) => {
        releaseQuickLook = () => resolve(
          browserParquetQuickLookAccount(mockParquetStructureFixture, request),
        );
      }));
    const rowGroupSpy = spyOn(inspectorApi, "getRowGroups");

    try {
      const pending = harness.io.initializeSession("session-io", route);
      for (let turn = 0; turn < 10 && !releaseQuickLook; turn += 1) {
        await Promise.resolve();
      }
      expect(releaseQuickLook).toBeDefined();

      harness.navigate({ root: "file", file: parquetRoute({ page: "overview" }) });
      releaseQuickLook?.();
      await pending;

      expect(quickLookSpy).toHaveBeenCalledTimes(1);
      expect(rowGroupSpy).not.toHaveBeenCalled();
      expect(harness.state.sessions["session-io"].pendingMetadata).toBeNull();
    } finally {
      quickLookSpy.mockRestore();
      rowGroupSpy.mockRestore();
    }
  });

  test("Row Groups fetches its first window after navigation cancels Open initialization", async () => {
    const overview: InspectionRoute = { root: "file", file: parquetRoute({ page: "overview" }) };
    const rowGroups: InspectionRoute = { root: "file", file: parquetRoute({ page: "row-groups" }) };
    const harness = createHarness({
      overview: { ...mockOverview, sessionId: "session-io" },
      openedAt: "2026-09-24T00:00:00Z",
      route: overview,
    });
    let releaseQuickLook: (() => void) | undefined;
    let holdFirst = true;
    const quickLookSpy = spyOn(inspectorApi, "getQuickLookAccount")
      .mockImplementation((_sessionId, request) => {
        const account = browserParquetQuickLookAccount(mockParquetStructureFixture, request);
        if (!holdFirst) return Promise.resolve(account);
        holdFirst = false;
        return new Promise((resolve) => { releaseQuickLook = () => resolve(account); });
      });
    const rowGroupSpy = spyOn(inspectorApi, "getRowGroups")
      .mockResolvedValue({ status: "available", offset: 0, limit: structureWindowRows(),
        total: mockRowGroups.length, items: mockRowGroups.slice(0, 1) });
    try {
      const opening = harness.io.initializeSession("session-io", overview);
      for (let turn = 0; turn < 10 && !releaseQuickLook; turn += 1) await Promise.resolve();
      expect(releaseQuickLook).toBeDefined();
      harness.navigate(rowGroups);
      releaseQuickLook?.();
      await opening;
      expect(rowGroupSpy).not.toHaveBeenCalled();

      await harness.io.ensureRouteData("session-io", rowGroups);
      expect(rowGroupSpy).toHaveBeenCalledTimes(1);
      expect(harness.state.sessions["session-io"].metadata.rowGroups[0]?.ordinal).toBe(0);
      expect(harness.state.sessions["session-io"].metadata.rowGroupTotal).toBe(mockRowGroups.length);
    } finally {
      quickLookSpy.mockRestore();
      rowGroupSpy.mockRestore();
    }
  });
});

function createHarness(
  seed: InspectionSessionSeed,
  formatFunctions: FormatCapabilities = completeFormatFrontends,
) {
  let state = reduce(createInspectorWorkspaceState(), {
    type: "session/opened",
    placement: "current",
    session: seed,
  });
  const workspaceRef = { get current() { return state; } };
  const dispatch = (action: InspectorWorkspaceAction) => {
    const next = inspectorWorkspaceReducer(state, action);
    if (next === state) return false;
    state = next;
    return true;
  };
  const io = createInspectionSessionIO({ workspaceRef, dispatch, formatFunctions });
  return {
    io,
    dispatch,
    get state() { return state; },
    navigate(route: InspectionRoute) {
      dispatch({ type: "tab/navigate", sourceTabId: seed.overview.sessionId, route });
    },
  };
}

function parquetSeed(route: InspectionRoute): InspectionSessionSeed {
  return {
    overview: { ...mockOverview, sessionId: "session-io" },
    openedAt: "2026-08-12T10:00:00Z",
    route,
    metadata: loadedMetadata("session"),
  };
}

function loadedMetadata(subjectKey: string): NonNullable<InspectionSessionSeed["metadata"]> {
  const columns = makeMockColumnChunks(0);
  const pages = makeMockParquetPages(0, 1);
  return {
    ...emptyMetadata(),
    parquetSubjectKey: subjectKey,
    rowGroups: mockRowGroups.slice(0, 1),
    rowGroupOffset: 0,
    rowGroupLimit: 100,
    rowGroupTotal: mockRowGroups.length,
    columnPaths: Object.fromEntries(columns.map((column) => [
      column.ordinal,
      column.path,
    ])),
    columnChunks: {
      0: { status: "available", offset: 0, limit: structureWindowRows(), total: columns.length, items: columns },
    },
    pages: {
      "0:1": {
        status: "available",
        rowGroup: 0,
        column: 1,
        offset: 0,
        limit: structureWindowRows(),
        total: pages.length,
        items: pages,
        warnings: [],
      },
    },
    outlinePages: {},
  };
}

function standaloneRoute(
  page: Extract<ParquetFileRoute["page"], "page" | "page-stored-payload">,
  ordinal: number,
): InspectionRoute {
  return {
    root: "file",
    file: parquetRoute({ page, rowGroup: 0, column: 1, parquetPage: ordinal }),
  };
}

function reduce(
  state: InspectorWorkspaceState,
  ...actions: InspectorWorkspaceAction[]
) {
  return actions.reduce(inspectorWorkspaceReducer, state);
}
