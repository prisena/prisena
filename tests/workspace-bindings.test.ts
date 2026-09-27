import { describe, expect, test } from "bun:test";
import { mockOverview } from "../src/mockData";
import { mockParquetPluginRun } from "./pluginRunFixtures";
import type { InspectorActions, QueryRun } from "../src/types";
import { BUNDLED_PLUGINS } from "../src/formats/frontend/plugins.generated";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
} from "../src/workbench/workspaceReducer";
import { createWorkspacePaneBindingsProjector } from "../src/workbench/workspaceBindings";
import { mockQueryRun } from "./tabularFixtures";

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
  test("projects a plugin's Run as the one shared Run in every binding slot", () => {
    const providerId = BUNDLED_PLUGINS[0]!.declaration.providerId;
    const run: QueryRun = mockParquetPluginRun("run-private");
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
    expect(active?.data.query).toBe(run);
    expect(active?.runPages).toEqual(["summary", "plans", "arrow"]);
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
          latestRun: mockQueryRun,
        },
      },
    };
    const afterLatestRun = project(state);
    expect(afterLatestRun[0]).not.toBe(afterDraft[0]);
    expect(afterLatestRun[0].activeSession?.latestRun).toBe(mockQueryRun);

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
});

function sessionSeed(sessionId: string, openedAt: string) {
  return {
    overview: { ...mockOverview, sessionId },
    openedAt,
  };
}
