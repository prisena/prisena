import { describe, expect, test } from "bun:test";
import { mockOverview } from "../src/mockData";
import { mockParquetPluginRun } from "./pluginRunFixtures";
import type { FileOverview, WorkerPresentationBinding } from "../src/types";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
  type InspectorWorkspaceAction,
} from "../src/workbench/workspaceReducer";
import { getSessionState, getTabState, projectSessionState } from "../src/workbench/workspaceSelectors";
import { readSessionQuickLook } from "../src/workbench/pluginSessionSlot";
import { sessionIsLive, type InspectorWorkspaceState } from "../src/workbench/workspaceState";

const BINDING: WorkerPresentationBinding = {
  workerGroupId: "prisena.plugin.parquet.v1",
  entryReference: "worker-entry-1",
  epochReference: "worker-entry-1:1",
};

function reduce(state: InspectorWorkspaceState, ...actions: InspectorWorkspaceAction[]) {
  return actions.reduce(inspectorWorkspaceReducer, state);
}

function opened(overview: FileOverview, worker: WorkerPresentationBinding | null = BINDING): InspectorWorkspaceAction {
  return {
    type: "session/opened",
    placement: "current",
    session: {
      overview: worker === null ? overview : { ...overview, worker },
      openedAt: "2026-09-19T00:00:00Z",
      queryDraft: "SELECT 1",
    },
  };
}

function directory(
  workers: Array<{ entryReference: string; epochReference: string | null; status: string }>,
  directoryRevision = "7",
): InspectorWorkspaceAction {
  return { type: "workers/directory-applied", directoryRevision, workers };
}

const parquet = { ...mockOverview, sessionId: "session-parquet" };
const second = { ...mockOverview, sessionId: "session-second", sourceName: "second.parquet" };
const legacy = { ...mockOverview, sessionId: "session-legacy", sourceName: "legacy.parquet" };

describe("Session epoch loss", () => {
  test("publishes the Worker binding, starts live and not reported, and stays live on the same ready epoch", () => {
    const state = reduce(createInspectorWorkspaceState(), opened(parquet), opened(legacy, null));
    const session = getSessionState(state, "session-parquet");
    expect(session?.worker).toEqual(BINDING);
    expect(session?.presentation).toEqual({ state: "live" });
    expect(session?.resourceReport).toBe("notReported");
    expect(getSessionState(state, "session-legacy")?.worker).toBeNull();
    const same = reduce(state, directory([{ ...BINDING, status: "ready" }]));
    expect(same).toBe(state);
    expect(projectSessionState(same, "session-parquet")?.tab.presentation).toEqual({ state: "live" });
  });

  test("marks every Session of an ended epoch lost atomically and leaves unbound Sessions alone", () => {
    const opened2 = reduce(createInspectorWorkspaceState(), opened(parquet), opened(second), opened(legacy, null));
    for (const change of [
      directory([{ entryReference: BINDING.entryReference, epochReference: null, status: "failed" }]),
      directory([{ entryReference: BINDING.entryReference, epochReference: "worker-entry-1:2", status: "ready" }]),
      directory([{ entryReference: BINDING.entryReference, epochReference: BINDING.epochReference, status: "stopping" }]),
      directory([]),
    ]) {
      const lost = reduce(opened2, change);
      for (const id of ["session-parquet", "session-second"]) {
        const session = getSessionState(lost, id);
        expect(session?.presentation).toEqual({
          state: "lost",
          entryReference: "worker-entry-1",
          epochReference: "worker-entry-1:1",
          directoryRevision: "7",
        });
        expect(sessionIsLive(session!)).toBe(false);
        expect(session?.queryDraft).toBe("SELECT 1");
        expect(session?.overview.sourceName).toBe(id === "session-parquet" ? parquet.sourceName : second.sourceName);
      }
      expect(getSessionState(lost, "session-legacy")?.presentation).toEqual({ state: "live" });
      expect(Object.keys(lost.tabs)).toHaveLength(3);
      // A second application of the same directory changes nothing more.
      expect(reduce(lost, change)).toBe(lost);
    }
  });

  test("invalidates pending requests, rejects late old-epoch replies and preserves delivered Runs", () => {
    let state = reduce(createInspectorWorkspaceState(), opened(parquet));
    const tabId = "session-parquet";
    state = reduce(state, {
      type: "run/started",
      sessionId: "session-parquet",
      tabId,
      execution: { sql: "SELECT 1", startedAtMillis: 1 },
    });
    expect(state.runningSessionIds).toEqual(["session-parquet"]);
    state = reduce(state, {
      type: "run/succeeded",
      sessionId: "session-parquet",
      tabId,
      query: mockParquetPluginRun("run-1"),
    });
    const runTab = Object.values(state.tabs).find((tab) => tab.kind === "run");
    expect(runTab).toBeDefined();
    state = reduce(state, {
      type: "run/started",
      sessionId: "session-parquet",
      tabId,
      execution: { sql: "SELECT 2", startedAtMillis: 2 },
    });
    state = reduce(state, {
      type: "quick-look/started",
      sessionId: "session-parquet",
      targetRevision: parquet.sourceRevision,
      key: "quick-look-key",
      requestId: "ql-1",
      request: { subject: { kind: "file" }, detail: "folded" } as never,
    });
    expect(readSessionQuickLook(getSessionState(state, "session-parquet")!)["quick-look-key"]?.loading).toBe(true);

    const lost = reduce(state, directory([{ entryReference: BINDING.entryReference, epochReference: null, status: "failed" }]));
    expect(lost.runningSessionIds).toEqual([]);
    const fileTab = getTabState(lost, tabId);
    expect(fileTab?.kind === "file" && fileTab.queryProgress).toBeFalsy();
    const session = getSessionState(lost, "session-parquet")!;
    expect(session.pendingMetadata).toBeNull();
    expect(readSessionQuickLook(session)["quick-look-key"]).toBeUndefined();
    expect(session.latestRun?.runId).toBe("run-1");
    expect(Object.values(lost.tabs).filter((tab) => tab.kind === "run")).toHaveLength(1);

    // Late completions from the ended epoch are rejected wholesale.
    const lateRun = reduce(lost, {
      type: "run/succeeded",
      sessionId: "session-parquet",
      tabId,
      query: mockParquetPluginRun("run-late"),
    });
    expect(lateRun).toBe(lost);
    const lateQuickLook = reduce(lost, {
      type: "quick-look/loaded",
      sessionId: "session-parquet",
      targetRevision: parquet.sourceRevision,
      key: "quick-look-key",
      requestId: "ql-1",
      account: {} as never,
    });
    expect(lateQuickLook).toEqual(lost);
    // A lost Session admits no new Run either.
    expect(reduce(lost, {
      type: "run/started",
      sessionId: "session-parquet",
      tabId,
      execution: { sql: "SELECT 3", startedAtMillis: 3 },
    })).toBe(lost);
  });

  test("turns a current resource report into last reported and keeps not reported honest", () => {
    const state = reduce(createInspectorWorkspaceState(), opened(parquet), opened(second));
    const current: InspectorWorkspaceState = {
      ...state,
      sessions: {
        ...state.sessions,
        "session-parquet": { ...state.sessions["session-parquet"]!, resourceReport: "current" },
      },
    };
    const lost = reduce(current, directory([{ entryReference: BINDING.entryReference, epochReference: null, status: "failed" }]));
    expect(getSessionState(lost, "session-parquet")?.resourceReport).toBe("lastReported");
    expect(getSessionState(lost, "session-second")?.resourceReport).toBe("notReported");
    expect(projectSessionState(lost, "session-parquet")?.tab.resourceReport).toBe("lastReported");
  });

  test("reopens a lost File Tab in its exact slot and copies only SQL and route intent", () => {
    let state = reduce(createInspectorWorkspaceState(), opened(parquet), opened(second));
    const pane = state.panes[state.activePaneId]!;
    expect(pane.tabIds).toEqual(["session-parquet", "session-second"]);
    state = reduce(state, directory([{ entryReference: BINDING.entryReference, epochReference: null, status: "failed" }]));
    const started = reduce(state, {
      type: "workspace/open-started",
      openRequestId: "open-reopen",
      placement: { kind: "pane", paneId: state.activePaneId },
      replaceTabId: "session-parquet",
    });
    const startedPane = started.panes[state.activePaneId]!;
    expect(startedPane.tabIds).toEqual(["opening-open-reopen", "session-second"]);
    expect(started.tabs["session-parquet"]).toBeUndefined();
    expect(started.sessions["session-parquet"]).toBeUndefined();
    expect(started.sessions["session-second"]?.presentation.state).toBe("lost");

    const fresh: WorkerPresentationBinding = { ...BINDING, epochReference: "worker-entry-1:2" };
    const published = reduce(started, {
      type: "session/opened",
      openRequestId: "open-reopen",
      placement: { kind: "pane", paneId: state.activePaneId },
      copyFromSessionId: "session-parquet",
      session: {
        overview: { ...parquet, sessionId: "session-parquet-2", worker: fresh },
        openedAt: "2026-09-19T00:01:00Z",
        queryDraft: "SELECT 1",
        route: { root: "file", file: { kind: "parquetFile", page: { page: "schema" } } },
      },
    });
    const publishedPane = published.panes[state.activePaneId]!;
    expect(publishedPane.tabIds).toEqual(["session-parquet-2", "session-second"]);
    const reopened = getSessionState(published, "session-parquet-2")!;
    expect(reopened.presentation).toEqual({ state: "live" });
    expect(reopened.resourceReport).toBe("notReported");
    expect(reopened.worker).toEqual(fresh);
    expect(reopened.queryDraft).toBe("SELECT 1");
    expect(reopened.latestRun).toBeNull();
    const reopenedTab = getTabState(published, "session-parquet-2");
    expect(reopenedTab?.kind === "file" ? reopenedTab.route : null).toEqual({
      root: "file",
      file: { kind: "parquetFile", page: { page: "schema" } },
    });
    // The new epoch keeps the reopened Session live while the old loss stands.
    const later = reduce(published, directory([{ entryReference: BINDING.entryReference, epochReference: "worker-entry-1:2", status: "ready" }], "9"));
    expect(getSessionState(later, "session-parquet-2")?.presentation.state).toBe("live");
    expect(getSessionState(later, "session-second")?.presentation.state).toBe("lost");
  });

  test("does not hand a live File Tab's slot to an Open", () => {
    const state = reduce(createInspectorWorkspaceState(), opened(parquet));
    const started = reduce(state, {
      type: "workspace/open-started",
      openRequestId: "open-2",
      placement: "current",
      replaceTabId: "session-parquet",
    });
    expect(started.panes[state.activePaneId]?.tabIds).toEqual(["session-parquet", "opening-open-2"]);
    expect(started.sessions["session-parquet"]).toBeDefined();
  });
});
