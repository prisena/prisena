import { describe, expect, test } from "bun:test";
import { mockOverview, mockPaimonOverview, mockQueryResult } from "../src/mockData";
import type { InspectorActions, PaimonAccountPageRequest, PluginRunSnapshot } from "../src/types";
import { BUNDLED_PARQUET_PLUGINS } from "../src/formats/frontend/plugins.generated";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
} from "../src/workbench/workspaceReducer";
import { createWorkspacePaneBindingsProjector } from "../src/workbench/workspaceBindings";

const inspectorActions: InspectorActions = {
  targetKind: "parquetFile",
  async pickFile() {},
  selectSection() {},
  async loadRowGroupPage() {},
  async selectRowGroup() {},
  async loadColumnChunkPage() {},
  selectColumn() {},
  async loadParquetPagePage() {},
  selectParquetPage() {},
  async loadParquetPageDetail() {},
  dismissPageDetail() {},
  async loadPreview() {},
  dismissPreview() {},
  updateQueryDraft() {},
  async runQuery() {},
  async loadQuickLook() {},
  expandQuickLook() {},
  setQuickLookHover() {},
  setQuickLookRowFilter() {},
};

describe("Workspace Pane binding projector", () => {
  test("keeps a private Run and Latest Run opaque in the Workbench projection", () => {
    const providerId = BUNDLED_PARQUET_PLUGINS[0]!.declaration.providerId;
    const run: PluginRunSnapshot = { kind: "plugin", providerId,
      runId: "run-private", status: "completed", durationMs: 3,
      sql: "SELECT 7", targetBinding: null,
      privateResult: { answer: 7 }, offeredRunPageKeys: ["summary"] };
    const state = [
      { type: "session/opened" as const, placement: "current" as const,
        session: { overview: { ...mockOverview, sessionId: "session-private",
          worker: { workerGroupId: providerId,
            entryReference: "entry-private", epochReference: "entry-private:1" } },
          openedAt: "2026-08-05T09:00:00Z" } },
      { type: "run/started" as const, sessionId: "session-private", tabId: "session-private" },
      { type: "run/succeeded" as const, sessionId: "session-private",
        tabId: "session-private", query: run },
    ].reduce(inspectorWorkspaceReducer, createInspectorWorkspaceState());
    const active = createWorkspacePaneBindingsProjector(() => inspectorActions)(state)[0]
      ?.activeSession;
    expect(active?.runSnapshot).toBe(run);
    expect(active?.latestRun).toBe(run);
    expect(active?.data.query).toBeNull();
  });

  test("preserves unaffected Pane projections across reducer changes", () => {
    let state = createInspectorWorkspaceState();
    state = inspectorWorkspaceReducer(state, {
      type: "session/opened",
      placement: "current",
      session: sessionSeed("session-a", "2026-08-05T09:00:00Z"),
    });
    state = inspectorWorkspaceReducer(state, {
      type: "session/opened",
      placement: "current",
      session: sessionSeed("session-b", "2026-08-05T09:01:00Z"),
    });
    state = inspectorWorkspaceReducer(state, {
      type: "tab/split",
      tabId: "session-b",
      targetPaneId: "pane-1",
      direction: "right",
    });

    const project = createWorkspacePaneBindingsProjector(
      () => inspectorActions,
    );
    const initial = project(state);
    const initialFirstPane = initial.find((pane) => pane.id === "pane-1");
    const initialSecondPane = initial.find((pane) => pane.id === "pane-2");

    state = inspectorWorkspaceReducer(state, {
      type: "session/set-query-draft",
      sessionId: "session-a",
      sql: "SELECT count(*) FROM data",
    });
    const afterFirstSessionChange = project(state);

    expect(afterFirstSessionChange).not.toBe(initial);
    expect(afterFirstSessionChange.find((pane) => pane.id === "pane-1"))
      .not.toBe(initialFirstPane);
    expect(afterFirstSessionChange.find((pane) => pane.id === "pane-2"))
      .toBe(initialSecondPane);

    state = inspectorWorkspaceReducer(state, {
      type: "layout/set-split-ratio",
      splitId: "split-1",
      ratio: 61,
    });
    const afterLayoutChange = project(state);

    expect(afterLayoutChange).toBe(afterFirstSessionChange);

    state = inspectorWorkspaceReducer(state, {
      type: "workspace/set-error",
      error: "illustrative Workspace error",
    });
    expect(project(state)).toBe(afterLayoutChange);
  });

  test("reuses a projection when only action-object identity changes", () => {
    let state = createInspectorWorkspaceState();
    state = inspectorWorkspaceReducer(state, {
      type: "session/opened",
      placement: "current",
      session: sessionSeed("session-a", "2026-08-05T09:00:00Z"),
    });
    const project = createWorkspacePaneBindingsProjector(
      () => ({ ...inspectorActions }),
    );

    const initial = project(state);
    expect(project(state)).toBe(initial);
    expect(project(state)[0].activeSession?.actions)
      .toBe(initial[0].activeSession?.actions);
  });

  test("invalidates the affected projection for observable Tab, data, and UI changes", () => {
    let state = createInspectorWorkspaceState();
    state = inspectorWorkspaceReducer(state, {
      type: "session/opened",
      placement: "current",
      session: sessionSeed("session-a", "2026-08-05T09:00:00Z"),
    });
    const project = createWorkspacePaneBindingsProjector(
      () => inspectorActions,
    );
    const initial = project(state);

    state = inspectorWorkspaceReducer(state, {
      type: "tab/navigate",
      sourceTabId: "session-a",
      route: { root: "query" },
    });
    const afterRoute = project(state);
    expect(afterRoute[0]).not.toBe(initial[0]);

    state = inspectorWorkspaceReducer(state, {
      type: "session/set-query-draft",
      sessionId: "session-a",
      sql: "SELECT fare_amount FROM data",
    });
    const afterDraft = project(state);
    expect(afterDraft[0]).not.toBe(afterRoute[0]);

    state = {
      ...state,
      sessions: {
        ...state.sessions,
        "session-a": {
          ...state.sessions["session-a"],
          latestRun: mockQueryResult,
        },
      },
    };
    const afterLatestRun = project(state);
    expect(afterLatestRun[0]).not.toBe(afterDraft[0]);
    expect(afterLatestRun[0].activeSession?.latestRun).toBe(mockQueryResult);

    state = {
      ...state,
      sessions: {
        ...state.sessions,
        "session-a": {
          ...state.sessions["session-a"],
          overview: {
            ...state.sessions["session-a"].overview,
            warnings: ["new observable warning"],
          },
        },
      },
    };
    expect(project(state)[0]).not.toBe(afterLatestRun[0]);
  });

  test("invalidates a Paimon projection when an equal-message failure belongs to another page", () => {
    let state = createInspectorWorkspaceState();
    state = inspectorWorkspaceReducer(state, {
      type: "session/opened",
      placement: "current",
      session: {
        overview: { ...mockPaimonOverview, sessionId: "session-paimon" },
        openedAt: "2026-09-12T00:00:00Z",
      },
    });
    const firstRequest: PaimonAccountPageRequest = {
      kind: "partitions",
      parent: null,
      offset: 0,
      limit: 100,
    };
    const secondRequest: PaimonAccountPageRequest = {
      kind: "dataFileIdentities",
      parent: null,
      offset: 0,
      limit: 100,
    };
    const fail = (requestId: string, request: PaimonAccountPageRequest) => {
      state = inspectorWorkspaceReducer(state, {
        type: "paimon-current/page-started",
        sessionId: "session-paimon",
        targetRevision: mockPaimonOverview.sourceRevision,
        owner: "route",
        requestId,
        request,
      });
      state = inspectorWorkspaceReducer(state, {
        type: "paimon-current/page-failed",
        sessionId: "session-paimon",
        targetRevision: mockPaimonOverview.sourceRevision,
        owner: "route",
        requestId,
        request,
        error: "same transport failure",
      });
    };
    const project = createWorkspacePaneBindingsProjector(() => inspectorActions);

    fail("paimon-page-a", firstRequest);
    const afterFirstFailure = project(state);
    fail("paimon-page-b", secondRequest);
    const afterSecondFailure = project(state);

    expect(afterSecondFailure[0]).not.toBe(afterFirstFailure[0]);
    const data = afterSecondFailure[0].activeSession?.data;
    if (data?.targetKind !== "paimonTable") throw new Error("Paimon binding");
    expect(data.sessionProjection.currentRevisionPageError).toEqual({
      request: secondRequest,
      message: "same transport failure",
    });
  });
});

function sessionSeed(sessionId: string, openedAt: string) {
  return {
    overview: { ...mockOverview, sessionId },
    openedAt,
  };
}
