import { expect, test } from "bun:test";
import { inspectPluginRetention, createPluginRetentionRecorder, RETENTION_SCAN_LIMIT } from "../src/workbench/pluginRetention";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer as reduce } from "../src/workbench/workspaceReducer";
import { WorkbenchPluginLifetimes } from "../src/workbench/pluginLifetimeScope";
import { PluginPerformanceLog } from "../src/api/pluginPerformance";
import { mockOverview } from "./documentFixtures";
import { mockParquetPluginRun } from "./pluginRunFixtures";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";

const producer = { workerGroupId: "prisena.plugin.parquet.v1", entryReference: "entry-a", epochReference: "epoch-a" };
function opened() {
  return reduce(createInspectorWorkspaceState(), {
    type: "session/opened", placement: "current",
    session: { overview: { ...mockOverview, sessionId: "source", worker: producer }, openedAt: "2026-09-26" }
  });
}
/** A Run with `bytes` measured encoded bytes, or with none measured. */
function query(state: InspectorWorkspaceState, id: string, bytes?: number) {
  const { encodedPayloadBytes: _recorded, ...unmeasured } = mockParquetPluginRun(id, {
    targetBinding: {
      targetKind: "parquetFile", sourceName: mockOverview.sourceName, sourceRevision: mockOverview.sourceRevision,
      sourceAccess: { kind: "local" },
    }
  });
  const run = Object.freeze({ ...unmeasured, ...(bytes === undefined ? {} : { encodedPayloadBytes: bytes }) });
  state = reduce(state, { type: "run/started", sessionId: "source", tabId: "source" });
  state = reduce(state, { type: "run/succeeded", sessionId: "source", tabId: "source", query: run });
  const tab = Object.values(state.tabs).find(tab => tab.kind === "run" && tab.run.runId === id);
  if (!tab) throw new Error("Run was not admitted");
  return { state, run, tabId: tab.id };
}

test("Latest and Tab references count one payload; closing Latest's Tab preserves its reason", () => {
  let { state, tabId } = query(opened(), "first", 1024);
  expect(inspectPluginRetention(state).providers[0]).toMatchObject({
    logicalRuns: 1,
    runObjects: 1, payloadObjects: 1, encodedBytes: 1024, runTabs: 1, latestReferences: 1
  });
  state = reduce(state, { type: "tab/close", tabId });
  expect(inspectPluginRetention(state).providers[0]).toMatchObject({
    logicalRuns: 1,
    encodedBytes: 1024, runTabs: 0, latestReferences: 1
  });
  state = query(state, "second", 2048).state;
  expect(inspectPluginRetention(state).providers[0]).toMatchObject({ logicalRuns: 1, encodedBytes: 2048 });
});

test("older Runs retire after their last reference and detach preserves payload identity", () => {
  const first = query(opened(), "first", 1024);
  const second = query(first.state, "second", 2048);
  let state = reduce(second.state, { type: "editor-window/detach", tabId: second.tabId, windowId: "editor-test" });
  expect(inspectPluginRetention(state).providers[0]).toMatchObject({ logicalRuns: 2, encodedBytes: 3072 });
  state = reduce(state, { type: "editor-window/return", windowId: "editor-test" });
  state = reduce(state, { type: "tab/close", tabId: first.tabId });
  expect(inspectPluginRetention(state).providers[0]).toMatchObject({ logicalRuns: 1, runObjects: 1, encodedBytes: 2048 });
});

test("50 complete owner lifetimes retire leases and retained content without leaking a sibling", () => {
  for (let cycle = 0;cycle < 50;cycle++) {
    let { state, tabId } = query(opened(), `cycle-${cycle}`, 4096);
    state = reduce(state, {
      type: "session/opened", placement: "current", session: {
        overview: { ...mockOverview, sessionId: "peer", worker: producer }, openedAt: "2026-09-26"
      }
    });
    const lifetimes = new WorkbenchPluginLifetimes(() => state);
    const sibling = lifetimes.acquireTab("peer", "peer");
    const lease = lifetimes.acquireTab("source", "source");
    expect(lease?.current()).toBe(true);
    expect(lifetimes.activeLeaseCount).toBe(2);
    state = reduce(state, { type: "tab/close", tabId });
    const requestId = `close-${cycle}`;
    state = reduce(state, { type: "session/close-started", sessionId: "source", tabId: "source", requestId });
    lifetimes.reconcile();
    expect(lease?.signal.aborted).toBe(true);
    state = reduce(state, { type: "session/close-succeeded", sessionId: "source", tabId: "source", requestId });
    lifetimes.reconcile();
    expect(sibling?.current()).toBe(true);
    expect(inspectPluginRetention(state, lifetimes.activeLeaseCount).providers[0]).toMatchObject({ sessions: 1, logicalRuns: 0, encodedBytes: 0 });
    state = reduce(state, { type: "session/close-started", sessionId: "peer", tabId: "peer", requestId });
    state = reduce(state, { type: "session/close-succeeded", sessionId: "peer", tabId: "peer", requestId });
    lifetimes.reconcile();
    expect(inspectPluginRetention(state, lifetimes.activeLeaseCount)).toEqual({ providers: [], truncated: false, activeLeases: 0 });
    lifetimes.dispose();
  }
});

test("unmeasured bytes stay unknown and diagnostics export no SQL, values or paths", () => {
  const { state, run } = query(opened(), "safe-id");
  const report = inspectPluginRetention(state);
  expect(report.providers[0]).toMatchObject({ logicalRuns: 1, encodedBytes: 0, unknownEncodedRuns: 1 });
  const log = new PluginPerformanceLog(64);
  const record = createPluginRetentionRecorder(log);
  record("run/succeeded", state, 0);
  expect(log.snapshot().records).toHaveLength(0);
  log.setEnabled(true);
  record("run/succeeded", state, 0);
  expect(log.snapshot().records.find(record => record.stage === "retainedEncodedBytes")?.safeCode).toBe("unknownPayloads");
  const exported = JSON.stringify(log.snapshot());
  expect(exported).not.toContain(mockOverview.sourcePath);
  expect(exported).not.toContain(state.sessions.source!.latestRun!.sql);
  for (const column of run.columns) expect(exported).not.toContain(column.name);
  record("session/close-succeeded", createInspectorWorkspaceState(), 0);
  expect(log.snapshot().records.filter(record => record.stage === "retainedLogicalRuns").at(-1)?.calls).toBe(0);
  log.setEnabled(false);
  expect(log.snapshot().records).toHaveLength(0);
});

test("bounded scans report partial rather than complete zeroes", () => {
  const state = opened();
  const session = state.sessions.source!;
  state.sessions = Object.fromEntries(Array.from({ length: RETENTION_SCAN_LIMIT + 1 }, (_, index) => [`s-${index}`, session]));
  expect(inspectPluginRetention(state).truncated).toBe(true);
});

test("Worker loss retires live leases while delivered Run content remains counted", () => {
  let { state } = query(opened(), "delivered", 8192);
  const lifetimes = new WorkbenchPluginLifetimes(() => state);
  const lease = lifetimes.acquireTab("source", "source");
  state = reduce(state, { type: "workers/directory-applied", directoryRevision: "lost", workers: [] });
  lifetimes.reconcile();
  expect(lease?.signal.aborted).toBe(true);
  expect(inspectPluginRetention(state, lifetimes.activeLeaseCount)).toMatchObject({
    activeLeases: 0,
    providers: [{ sessions: 1, liveSessions: 0, logicalRuns: 1, encodedBytes: 8192 }]
  });
});
