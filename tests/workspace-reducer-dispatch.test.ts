import { describe, expect, test } from "bun:test";
import { mockOverview } from "../src/mockData";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
} from "../src/workbench/workspaceReducer";
import { reduceWorkspaceAction } from "../src/workbench/useWorkspaceReducer";

describe("Workspace reducer admission", () => {
  test("accepts only one open operation until it reaches a terminal action", () => {
    const initial = createInspectorWorkspaceState();
    const first = reduceWorkspaceAction(initial, {
      type: "workspace/open-started",
    });

    expect(first.accepted).toBe(true);
    expect(first.state.opening).toBe(true);

    const duplicate = reduceWorkspaceAction(first.state, {
      type: "workspace/open-started",
    });
    expect(duplicate.accepted).toBe(false);
    expect(duplicate.state).toBe(first.state);

    const cancelled = reduceWorkspaceAction(first.state, {
      type: "workspace/open-cancelled",
    });
    expect(cancelled.accepted).toBe(true);
    expect(cancelled.state.opening).toBe(false);
  });

  test("serializes query admission and blocks source opening in the reducer", () => {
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
    expect(first.state.runningSessionId).toBe("session-single-flight");

    const duplicate = reduceWorkspaceAction(first.state, {
      type: "run/started",
      sessionId: "session-single-flight",
      tabId: "session-single-flight",
    });
    expect(duplicate.accepted).toBe(false);
    expect(duplicate.state).toBe(first.state);

    const openDuringRun = reduceWorkspaceAction(first.state, {
      type: "workspace/open-started",
    });
    expect(openDuringRun.accepted).toBe(false);
    expect(openDuringRun.state).toBe(first.state);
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
    const opening = inspectorWorkspaceReducer(ready, {
      type: "workspace/open-started",
    });
    const runDuringOpen = reduceWorkspaceAction(opening, {
      type: "run/started",
      sessionId: "session-opening",
      tabId: "session-opening",
    });

    expect(runDuringOpen.accepted).toBe(false);
    expect(runDuringOpen.state).toBe(opening);
  });
});
