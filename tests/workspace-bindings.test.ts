import { describe, expect, test } from "bun:test";
import { mockOverview } from "./documentFixtures";
import { mockParquetPluginRun } from "./pluginRunFixtures";
import { completeRun } from "./runFixtures";
import type { QueryRun, SessionActions } from "../src/types";
import { BUNDLED_PLUGINS } from "../src/formats/frontend/plugins.generated";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
  type InspectorWorkspaceAction,
} from "../src/workbench/workspaceReducer";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";
import { createWorkspacePaneBindingsProjector } from "../src/workbench/workspaceBindings";
import { mockQueryRun } from "./tabularFixtures";
import { noopSessionActions } from "./sessionFixtures";

const inspectorActions: SessionActions = noopSessionActions();

describe("Workspace Pane binding projector", () => {
  test("absent source facts preserve binding identity and the explicit opening clock", () => {
    const { fileSize, modifiedAt, ...overview } = mockOverview;
    expect(fileSize).toBeGreaterThanOrEqual(0);
    expect(modifiedAt).toBeDefined();
    const openedAt = "2026-10-22T01:02:03.000Z";
    const state = createInspectorWorkspaceState(overview, undefined, [], openedAt);
    const project = createWorkspacePaneBindingsProjector(() => inspectorActions);
    const initial = project(state);
    expect(initial[0]?.activeSession?.tab.fileSize).toBeUndefined();
    expect(initial[0]?.activeSession?.tab.modifiedAt).toBeUndefined();
    expect(initial[0]?.activeSession?.tab.openedAt).toBe(openedAt);
    expect(project(state)).toBe(initial);
    const unrelated = inspectorWorkspaceReducer(state, { type: "workspace/set-error", error: "test" });
    expect(project(unrelated)).toBe(initial);
    expect(() => createInspectorWorkspaceState(overview)).toThrow("requires its opening time");
  });

  test("projects a plugin's Run as the one shared Run in every binding slot", () => {
    const providerId = BUNDLED_PLUGINS[0]!.declaration.providerId;
    const run: QueryRun = mockParquetPluginRun("run-private");
    const state = [
      { type: "session/opened" as const, placement: "current" as const,
        session: { overview: { ...mockOverview, sessionId: "session-private",
          worker: { workerGroupId: providerId,
            entryReference: "entry-private", epochReference: "entry-private:1" } },
          openedAt: "2026-08-05T09:00:00Z" } },
    ].reduce(inspectorWorkspaceReducer, createInspectorWorkspaceState());
    const ran = completeRun(state, "session-private", run);
    const active = createWorkspacePaneBindingsProjector(() => inspectorActions)(ran)[0]
      ?.activeSession;
    expect(active?.runSnapshot).toEqual({ ...run, displayOrdinal: 1 });
    expect(active?.runSnapshot?.table).toBe(run.table);
    expect(active?.runExecution).toMatchObject({ runId: run.runId, state: "succeeded", displayOrdinal: 1 });
    expect(active?.query.runs.map((record) => record.runId)).toEqual([run.runId]);
    expect(active?.runAddresses).toMatchObject({ delivered: true, batches: true, profile: true });
  });

  test("preserves unaffected Pane projections across reducer changes", () => {
    let state = reduce(
      opened("session-a", "2026-08-05T09:00:00Z"),
      opened("session-b", "2026-08-05T09:01:00Z"),
      {
        type: "tab/split",
        tabId: "session-b",
        targetPaneId: "pane-1",
        direction: "right",
      },
    );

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
    const state = reduce(opened("session-a", "2026-08-05T09:00:00Z"));
    const project = createWorkspacePaneBindingsProjector(
      () => ({ ...inspectorActions }),
    );

    const initial = project(state);
    expect(project(state)).toBe(initial);
    expect(project(state)[0].activeSession?.actions)
      .toBe(initial[0].activeSession?.actions);
  });

  test("invalidates the affected projection for observable Tab, data, and UI changes", () => {
    let state = reduce(opened("session-a", "2026-08-05T09:00:00Z"));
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

    state = inspectorWorkspaceReducer(state, {
      type: "session/set-runtime-metrics", sessionId: "session-a", runtimeMetrics: "off",
    });
    const afterLatestRun = project(state);
    expect(afterLatestRun[0]).not.toBe(afterDraft[0]);
    expect(afterLatestRun[0].activeSession?.query.runtimeMetrics).toBe("off");

    state = withSessionA(state, (session) => ({
      ...session,
      overview: { ...session.overview, warnings: ["new observable warning"] },
    }));
    expect(project(state)[0]).not.toBe(afterLatestRun[0]);
  });
});

/** The actions applied in order to an empty Workspace. */
function reduce(...actions: InspectorWorkspaceAction[]): InspectorWorkspaceState {
  return actions.reduce(inspectorWorkspaceReducer, createInspectorWorkspaceState());
}

function opened(sessionId: string, openedAt: string): InspectorWorkspaceAction {
  return {
    type: "session/opened",
    placement: "current",
    session: { overview: { ...mockOverview, sessionId }, openedAt },
  };
}

type SessionState = InspectorWorkspaceState["sessions"][string];

/** Session A replaced outside the reducer, as a data change the projector must see. */
function withSessionA(
  state: InspectorWorkspaceState,
  update: (session: SessionState) => SessionState,
): InspectorWorkspaceState {
  return { ...state, sessions: { ...state.sessions, "session-a": update(state.sessions["session-a"]) } };
}
