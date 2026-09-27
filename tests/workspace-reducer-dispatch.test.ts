import { describe, expect, test } from "bun:test";
import { mockOverview } from "./documentFixtures";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
} from "../src/workbench/workspaceReducer";
import { reduceWorkspaceAction } from "../src/workbench/useWorkspaceReducer";

describe("Workspace reducer admission", () => {
  test("accepts only one Root selection until it reaches a terminal action", () => {
    const initial = createInspectorWorkspaceState();
    const first = reduceWorkspaceAction(initial, {
      type: "workspace-root/selection-started",
    });

    expect(first.accepted).toBe(true);
    expect(first.state.rootSelectionInFlight).toBe(true);

    const duplicate = reduceWorkspaceAction(first.state, {
      type: "workspace-root/selection-started",
    });
    expect(duplicate.accepted).toBe(false);
    expect(duplicate.state).toBe(first.state);

    const cancelled = reduceWorkspaceAction(first.state, {
      type: "workspace-root/selection-cancelled",
    });
    expect(cancelled.accepted).toBe(true);
    expect(cancelled.state.rootSelectionInFlight).toBe(false);
  });

  test("serializes queries while accepting independent source requests", () => {
    const ready = inspectorWorkspaceReducer(createInspectorWorkspaceState(), {
      type: "session/opened",
      placement: "current",
      session: {
        overview: { ...mockOverview, sessionId: "session-single-flight" },
        openedAt: "2026-08-05T10:00:00Z",
      },
    });
    const first = reduceWorkspaceAction(ready, {
      type: "run/started",
      sessionId: "session-single-flight",
      tabId: "session-single-flight",
    });

    expect(first.accepted).toBe(true);
    expect(first.state.runningSessionIds).toEqual(["session-single-flight"]);

    const duplicate = reduceWorkspaceAction(first.state, {
      type: "run/started",
      sessionId: "session-single-flight",
      tabId: "session-single-flight",
    });
    expect(duplicate.accepted).toBe(false);
    expect(duplicate.state).toBe(first.state);

    const openDuringRun = reduceWorkspaceAction(first.state, {
      type: "workspace/open-started", openRequestId: "wait-for-query",
    });
    expect(openDuringRun.accepted).toBe(true);
    expect(openDuringRun.state.openAttempts["wait-for-query"]).toBeDefined();
  });

  test("rejects query admission while a source-opening operation is active", () => {
    const ready = inspectorWorkspaceReducer(createInspectorWorkspaceState(), {
      type: "session/opened",
      placement: "current",
      session: {
        overview: { ...mockOverview, sessionId: "session-opening" },
        openedAt: "2026-08-05T10:00:00Z",
      },
    });
    let rootSelectionInFlight = inspectorWorkspaceReducer(ready, {
      type: "workspace/open-started", openRequestId: "active-reader",
    });
    rootSelectionInFlight = inspectorWorkspaceReducer(rootSelectionInFlight, { type: "workspace/open-progress", openRequestId: "active-reader", snapshot: {
      openRequestId: "active-reader", status: "running", progress: null,
    } });
    const runDuringOpen = reduceWorkspaceAction(rootSelectionInFlight, {
      type: "run/started",
      sessionId: "session-opening",
      tabId: "session-opening",
    });

    expect(runDuringOpen.accepted).toBe(false);
    expect(runDuringOpen.state).toBe(rootSelectionInFlight);
  });
});
