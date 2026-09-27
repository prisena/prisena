import { describe, expect, test } from "bun:test";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer as reduce } from "../src/workbench/workspaceReducer";
import { projectPaneState } from "../src/workbench/workspaceSelectors";
import { mockOverview } from "./documentFixtures";
import { browserOpen, browserOpenSnapshots, cancelBrowserRequest, setBrowserQueryRunning } from "../src/api/browserOpenRequests";
import { normalizeOpenAttempt } from "../src/api/decode";
import { monitorOpenRequests } from "../src/workbench/openAttemptMonitor";
import { MAX_WINDOW_PENDING_OPENS } from "../src/shared/openPolicy";

function start(state: ReturnType<typeof createInspectorWorkspaceState>, id: string) {
  return reduce(state, { type: "workspace/open-started", openRequestId: id });
}
function finish(state: ReturnType<typeof createInspectorWorkspaceState>, id: string) {
  return reduce(state, { type: "session/opened", openRequestId: id, placement: "current", session: {
    overview: { ...mockOverview, sessionId: `session-${id}` }, openedAt: mockOverview.modifiedAt,
  } });
}
describe("multiple source Open requests", () => {
  test("all three get Tabs; reverse completion only replaces the matching Tab and retains focus", () => {
    let state = start(start(start(createInspectorWorkspaceState(), "A"), "B"), "C");
    expect(state.panes["pane-1"].tabIds).toEqual(["opening-A", "opening-B", "opening-C"]);
    state = reduce(state, { type: "workspace/open-progress", openRequestId: "C", snapshot: {
      openRequestId: "C", status: "queued", progress: null, queuePosition: 1, waitingMillis: 100,
    } });
    const c = state.openAttempts.C;
    state = finish(state, "B");
    expect(state.panes["pane-1"].tabIds).toEqual(["opening-A", "session-B", "opening-C"]);
    expect(state.panes["pane-1"].activeTabId).toBe("opening-C");
    expect(state.openAttempts.C).toBe(c);
    expect(state.openAttempts.A).toBeDefined();
    expect(projectPaneState(state, "pane-1")?.tabs.at(-1)?.kind).toBe("opening");
    state = reduce(state, { type: "workspace/open-cancelled", openRequestId: "A" });
    expect(Object.keys(state.sessions)).toEqual(["session-B"]);
    expect(state.openAttempts.C).toBe(c);
    expect(finish(state, "A")).toBe(state);
  });
  test("failure and retry preserve the exact slot and reject stale completions", () => {
    let state = start(start(createInspectorWorkspaceState(), "A"), "B");
    state = reduce(state, { type: "workspace/open-failed", openRequestId: "A", error: "changed" });
    state = reduce(state, { type: "workspace/open-started", openRequestId: "retry-A", replaceTabId: "opening-A" });
    expect(state.panes["pane-1"].tabIds).toEqual(["opening-A", "opening-B"]);
    expect(state.panes["pane-1"].activeTabId).toBe("opening-B");
    expect(finish(state, "A")).toBe(state);
    state = finish(state, "retry-A");
    expect(state.panes["pane-1"].tabIds).toEqual(["session-retry-A", "opening-B"]);
  });
  test("Root picking cannot reset in-flight source requests; the pending bound is explicit", () => {
    let state = start(createInspectorWorkspaceState(), "A");
    // Root discovery has its own names now. It used to share these three by
    // leaving the request id off, which made an id-less `open-started` a
    // well-typed way to start a Root pick — and a Root pick's own terminal
    // action a well-typed way to reach into source-Open state.
    state = reduce(state, { type: "workspace-root/selection-started" });
    expect(state.rootSelectionInFlight).toBe(true);
    state = reduce(state, { type: "workspace-root/selection-failed", error: "no such folder" });
    expect(state.rootSelectionInFlight).toBe(false);
    // Discovery, filed under discovery — not as a failed source Open.
    expect(state.errorCategory).toBe("workspaceDiscovery");
    expect(state.openAttempts.A).toBeDefined();
    for (let i = 1; i < MAX_WINDOW_PENDING_OPENS; i++) state = start(state, `bound-${i}`);
    // The bound is refused rather than absorbed; saying so is the controller's,
    // because it is the layer that can translate the sentence.
    const full = start(state, "overflow");
    expect(full).toBe(state);
    expect(Object.keys(state.openAttempts)).toHaveLength(MAX_WINDOW_PENDING_OPENS);
  });
  test("batch polling stays four hertz for multiple requests and ignores late ids", async () => {
    let current = true;
    let ids = ["A", "B", "C"];
    const waits: number[] = [], batches: string[][] = [], observed: string[] = [];
    await monitorOpenRequests({
      isCurrent: () => current, ids: () => ids,
      wait: async ms => { waits.push(ms); },
      read: async values => { batches.push(values); ids = ["B", "C"]; return values.map(id => ({ openRequestId: id, status: "queued" as const, progress: null })); },
      publish: snapshot => { observed.push(snapshot.openRequestId); if (snapshot.openRequestId === "C") current = false; },
    });
    expect(waits).toEqual([250]); expect(batches).toEqual([["A", "B", "C"]]); expect(observed).toEqual(["B", "C"]);
  });
  test("queued payloads carry no fabricated reading or source total", () => {
    expect(normalizeOpenAttempt({ openRequestId: "A", status: "queued", progress: null, queuePosition: 1, waitingMillis: 500 }, "A").progress).toBeNull();
    expect(() => normalizeOpenAttempt({ openRequestId: "A", status: "queued", progress: { completedUnits: 1 }, queuePosition: 1 }, "A")).toThrow();
    expect(() => normalizeOpenAttempt({ openRequestId: "A", status: "queued", progress: null, queuePosition: 0 }, "A")).toThrow();
  });
});

test("Browser Mock executes two Opens, queues a third and can cancel it without executing its work", async () => {
  let releaseA = () => {}, releaseB = () => {};
  const aReady = new Promise<void>(r => { releaseA = r; });
  const bReady = new Promise<void>(r => { releaseB = r; });
  let readC = false;
  const a = browserOpen("parallel-A", () => aReady, 0);
  const b = browserOpen("parallel-B", () => bReady, 0);
  const c = browserOpen("parallel-C", () => { readC = true; }, 0).catch(error => error);
  expect(browserOpenSnapshots(["parallel-A", "parallel-B", "parallel-C"]).map(s => s.status)).toEqual(["running", "running", "queued"]);
  expect(cancelBrowserRequest("parallel-C")).toBe("accepted");
  expect(await c).toBeInstanceOf(Error);
  expect(readC).toBe(false);
  releaseB(); await b;
  expect(browserOpenSnapshots(["parallel-A"])[0].status).toBe("running");
  releaseA(); await a;
});

test("Browser Mock keeps Open queued until both concurrent Queries finish", async () => {
  setBrowserQueryRunning(true);
  setBrowserQueryRunning(true);
  const opened = browserOpen("parallel-query-hold", () => "opened", 0);
  try {
    expect(browserOpenSnapshots(["parallel-query-hold"])[0]).toMatchObject({
      status: "queued", waitReason: "query",
    });
    setBrowserQueryRunning(false);
    expect(browserOpenSnapshots(["parallel-query-hold"])[0]?.status).toBe("queued");
    setBrowserQueryRunning(false);
    expect(await opened).toBe("opened");
  } finally {
    // Balance any interrupted assertion before the next Browser Mock test.
    setBrowserQueryRunning(false);
    setBrowserQueryRunning(false);
    await opened;
  }
});
