import { operationFailureFromError } from "../src/api/operationFailure";
import { describe, expect, test } from "bun:test";
import { mockOverview } from "./documentFixtures";
import { BUNDLED_PLUGINS } from "../src/formats/frontend/plugins.generated";
import { admitRunPublication, offeredRunAddresses } from "../src/workbench/runPages";
import { inspectorApi } from "../src/api";
import { freshMockOverview, loadBrowserMockSeed } from "../src/api/browserFixtures";
import { browserMockDocumentQueryRun } from "../src/api/browserMockDocuments";
import { browserMockPublishedOverview } from "../src/formats/frontend/browserMock";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer as reduce,
} from "../src/workbench/workspaceReducer";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";
import type {
  QueryRun,
  WorkerPresentationBinding,
} from "../src/types";
import {
  mockParquetPluginRun,
  parquetPluginRun,
  PARQUET_PROVIDER_ID,
} from "./pluginRunFixtures";
import { mockQueryRun, recordedQueryRun } from "./tabularFixtures";
import { sourceOnlyPlugin } from "./sourceOnlyPlugin";
import { acceptRun, runTabOf, submitRun } from "./runFixtures";

const full = BUNDLED_PLUGINS[0]!;
// Synthetic second producers of the same target; no repository manifest
// declares them. `counting` declares Query, the other two do not.
const counting = sourceOnlyPlugin("parquet-count", { defaultQuery: "SELECT COUNT(*) AS total FROM data" });
const COUNT_PROVIDER = counting.declaration.providerId;
const openOnly = sourceOnlyPlugin("parquet-second");
const producer: WorkerPresentationBinding = Object.freeze({
  workerGroupId: PARQUET_PROVIDER_ID,
  entryReference: "entry-a",
  epochReference: "entry-a:1",
});

function opened(sessionId = "session-a", worker: WorkerPresentationBinding | null = producer) {
  return reduce(createInspectorWorkspaceState(), {
    type: "session/opened", placement: "current",
    session: {
      overview: { ...mockOverview, sessionId, ...(worker ? { worker } : {}) },
      openedAt: "2026-09-25T00:00:00Z",
    },
  });
}

/** A Run submitted from the Session's editor and accepted under `runId`. */
function running(state: InspectorWorkspaceState, sessionId = "session-a", attemptId = "attempt-1", runId = `run-${attemptId}`) {
  return acceptRun(submitRun(state, sessionId, { attemptId, sql: "SELECT 1" }), sessionId, { attemptId, runId });
}

function runTabs(state: InspectorWorkspaceState) {
  return Object.values(state.tabs).filter(tab => tab.kind === "run");
}

describe("every plugin's Run is the one shared Run", () => {
  test("offered addresses follow the Run's own evidence, whichever plugin produced it", () => {
    const parquet = mockParquetPluginRun("run-parquet");
    const counted = parquetPluginRun({ ...mockQueryRun, runId: "run-count" }, COUNT_PROVIDER);
    expect(offeredRunAddresses(parquet, parquet.evidence)).toMatchObject({ delivered: true, results: true, batches: true, profile: true });
    expect(offeredRunAddresses(parquet, parquet.evidence).phases.map((phase) => phase.id)).toEqual(
      mockQueryRun.evidence.plan.artifacts.map((artifact) => artifact.phase.nativeId));
    expect(offeredRunAddresses(counted, counted.evidence)).toEqual(offeredRunAddresses(parquet, parquet.evidence));
    expect(offeredRunAddresses(parquet, parquet.evidence)).toBe(offeredRunAddresses(parquet, parquet.evidence));
  });
});

describe("the Workbench admits a Run only from its Session's frozen producer", () => {
  test("a waiting Session Query does not block another Session's Query or consume its completion", () => {
    let state = reduce(opened(), { type: "session/opened", placement: "current", session: {
      overview: { ...mockOverview, sessionId: "session-b", worker: producer },
      openedAt: "2026-09-25T00:01:00Z" } });
    state = running(state, "session-b", "attempt-b", "run-b");
    const both = running(state, "session-a", "attempt-a", "run-a");
    expect(both).not.toBe(state);
    expect(both.sessions["session-a"]?.inFlight?.attemptId).toBe("attempt-a");
    expect(both.sessions["session-b"]?.inFlight?.attemptId).toBe("attempt-b");

    const completed = reduce(both, { type: "run/succeeded", sessionId: "session-a",
      attemptId: "attempt-a", query: mockParquetPluginRun("run-a") });
    expect(runTabOf(completed, "run-a")).toMatchObject({ run: { runId: "run-a" } });
    expect(completed.sessions["session-b"]?.inFlight?.attemptId).toBe("attempt-b");
    const canceled = reduce(completed, { type: "run/canceled", sessionId: "session-b",
      attemptId: "attempt-b", endedAtMillis: null });
    expect(runTabOf(canceled, "run-a")).toBe(runTabOf(completed, "run-a"));
    expect(canceled.sessions["session-b"]?.inFlight).toBeNull();
    expect(runTabOf(canceled, "run-b")).toMatchObject({ execution: { state: "canceled" }, run: null });
  });

  test("another producer's or a producer-less Run publishes no evidence", () => {
    const started = running(opened(), "session-a", "attempt-1", "run-1");
    const publish = (query: QueryRun) => reduce(started, { type: "run/succeeded",
      sessionId: "session-a", attemptId: "attempt-1", query });
    const foreign = parquetPluginRun({ ...mockQueryRun, runId: "run-1" }, COUNT_PROVIDER);
    expect(publish(foreign)).toBe(started);
    expect(publish({ ...mockQueryRun, runId: "run-1" })).toBe(started);
    // The accepted Run keeps its Tab, still waiting, with no evidence.
    expect(runTabs(started)).toHaveLength(1);
    expect(runTabOf(started, "run-1")).toMatchObject({ execution: { state: "queued" }, run: null });
  });

  test("a Query-less producer offers no Run while producer-less Sessions keep producer-less Runs", () => {
    const openOnlyProducer = { ...producer, workerGroupId: openOnly.declaration.providerId };
    const plugins = [full, openOnly, counting];
    const admit = (worker: WorkerPresentationBinding | null, run: QueryRun) => (
      admitRunPublication(worker, run, "parquetFile", plugins));
    expect(admit(openOnlyProducer, parquetPluginRun(mockQueryRun, openOnly.declaration.providerId))).toBe(false);
    expect(admit(openOnlyProducer, mockQueryRun)).toBe(false);
    expect(admit(null, mockQueryRun)).toBe(true);
    expect(admit(null, mockParquetPluginRun("run-no-producer"))).toBe(false);
    const developmentWorker = { ...producer, workerGroupId: "prisena.worker.development.v1" };
    expect(admit(developmentWorker, parquetPluginRun(mockQueryRun, developmentWorker.workerGroupId))).toBe(false);
    expect(admit(producer, mockParquetPluginRun("run-parquet"))).toBe(true);
    const countProducer = { ...producer, workerGroupId: COUNT_PROVIDER };
    expect(admit(countProducer, parquetPluginRun(mockQueryRun, COUNT_PROVIDER))).toBe(true);
  });

  test("a seeded Run obeys the same admission as a published one", () => {
    const overview = { ...mockOverview, sessionId: "session-seeded", worker: producer };
    const shared = createInspectorWorkspaceState(overview, mockQueryRun, [], "2026-10-22T00:00:00.000Z");
    expect(runTabs(shared)).toHaveLength(0);
    expect(shared.sessions["session-seeded"]?.runs).toEqual([]);
    const privateRun = mockParquetPluginRun("run-seeded");
    const seeded = createInspectorWorkspaceState(overview, privateRun, [], "2026-10-22T00:00:00.000Z");
    const [tab] = runTabs(seeded);
    expect(tab?.kind === "run" && tab.run).toEqual({ ...privateRun, displayOrdinal: 1 });
    expect(seeded.sessions["session-seeded"]?.runs.map((record) => record.runId)).toEqual(["run-seeded"]);
    // The seed lands on its File Tab, its Run one Tab away.
    expect(seeded.panes["pane-1"]?.activeTabId).toBe("session-seeded");
    const { worker: _producer, ...withoutProducer } = overview;
    const producerless = createInspectorWorkspaceState(withoutProducer, mockQueryRun, [], "2026-10-22T00:00:00.000Z");
    expect(runTabs(producerless)).toHaveLength(1);
  });

  test("another Session, a stale attempt and late completions cannot publish", () => {
    let state = opened();
    state = reduce(state, { type: "session/opened", placement: "current", session: {
      overview: { ...mockOverview, sessionId: "session-b", worker: producer },
      openedAt: "2026-09-25T00:01:00Z" } });
    state = running(state, "session-a", "attempt-a", "run-a");
    const run = mockParquetPluginRun("run-a");
    // The accepted Query belongs to Session A; nothing may land in Session B.
    expect(reduce(state, { type: "run/succeeded", sessionId: "session-b",
      attemptId: "attempt-a", query: run })).toBe(state);
    expect(reduce(state, { type: "run/succeeded", sessionId: "session-a",
      attemptId: "attempt-stale", query: run })).toBe(state);
    // Another Job's Run cannot land in this Run's Tab.
    expect(reduce(state, { type: "run/succeeded", sessionId: "session-a",
      attemptId: "attempt-a", query: mockParquetPluginRun("run-other") })).toBe(state);

    const canceled = reduce(state, { type: "run/canceled", sessionId: "session-a",
      attemptId: "attempt-a", endedAtMillis: null });
    expect(canceled.runningSessionIds).toEqual([]);
    expect(reduce(canceled, { type: "run/succeeded", sessionId: "session-a",
      attemptId: "attempt-a", query: run })).toBe(canceled);

    const failed = reduce(running(canceled, "session-a", "attempt-b", "run-b"), { type: "run/failed",
      sessionId: "session-a", attemptId: "attempt-b", error: operationFailureFromError("boom"), endedAtMillis: null });
    expect(reduce(failed, { type: "run/succeeded", sessionId: "session-a",
      attemptId: "attempt-b", query: mockParquetPluginRun("run-b") })).toBe(failed);
    // Each accepted Run kept its own Tab, and neither holds evidence.
    expect(runTabs(failed).map((tab) => tab.kind === "run" && [tab.execution.state, tab.run])).toEqual([
      ["canceled", null], ["failed", null],
    ]);
  });

  test("a newer Run leaves the older Run Tab's snapshot and pages untouched", () => {
    const older = mockParquetPluginRun("run-older");
    const newer = mockParquetPluginRun("run-newer", { totalRows: 7, evidence: { ...mockQueryRun.evidence,
      plan: { ...mockQueryRun.evidence.plan, artifacts: [] } } });
    let state = reduce(running(opened(), "session-a", "attempt-1", "run-older"), { type: "run/succeeded",
      sessionId: "session-a", attemptId: "attempt-1", query: older });
    const [first] = runTabs(state);
    if (first?.kind !== "run") throw new Error("Missing older Run Tab");
    state = reduce(state, { type: "tab/navigate", sourceTabId: first.id, route: { root: "run",
      view: "plan", phase: "physical.executed" } });
    state = reduce(running(state, "session-a", "attempt-2", "run-newer"), { type: "run/succeeded",
      sessionId: "session-a", attemptId: "attempt-2", query: newer });
    const tabs = runTabs(state);
    expect(tabs).toHaveLength(2);
    const oldTab = state.tabs[first.id];
    if (oldTab?.kind !== "run") throw new Error("Older Run Tab disappeared");
    expect(oldTab.run).toBe(first.run);
    expect(oldTab.run).toEqual({ ...older, displayOrdinal: 1 });
    expect(oldTab.evidence).toBe(oldTab.run?.evidence ?? null);
    expect(offeredRunAddresses(oldTab.run, oldTab.evidence).phases.length).toBeGreaterThan(0);
    expect(oldTab.route).toEqual({ root: "run", view: "plan", phase: "physical.executed" });
    const newTab = tabs.find(tab => tab.id !== first.id);
    expect(newTab?.kind === "run" && newTab.run).toEqual({ ...newer, displayOrdinal: 2 });
    expect(newTab?.kind === "run" && offeredRunAddresses(newTab.run, newTab.evidence).phases).toEqual([]);
    // The chosen view carried to the newer Run's page, which retained no phase.
    expect(newTab?.kind === "run" && newTab.route).toEqual({ root: "run", view: "plan", phase: null });
  });
});

describe("Browser Mock publishes its recorded Run as the Session's producer", () => {
  test("a Parquet Session receives the recorded Worker Run tagged with its producer", async () => {
    const overview = freshMockOverview(mockOverview);
    expect(overview.worker?.workerGroupId).toBe(PARQUET_PROVIDER_ID);
    const run = await inspectorApi.runQuery(overview.sessionId,
      { sql: "SELECT 1", captureProfile: { runtimeMetrics: "collect" } });
    expect(run.providerId).toBe(PARQUET_PROVIDER_ID);
    expect(run.sql).toBe("SELECT 1");
    expect(run.table.numRows).toBe(recordedQueryRun.table.numRows);
    expect(run.evidence.origin).toBe("browserMock");
    expect(run.evidence.capture).toEqual({ outcome: "complete" });
    let state = reduce(createInspectorWorkspaceState(), { type: "session/opened",
      placement: "current", session: { overview, openedAt: "2026-10-22T00:00:00.000Z" } });
    state = running(state, overview.sessionId, "attempt-mock", run.runId);
    state = reduce(state, { type: "run/succeeded", sessionId: overview.sessionId,
      attemptId: "attempt-mock", query: run });
    expect(runTabs(state)).toHaveLength(1);

    const { worker: _producer, ...standalone } = overview;
    const producerless = await browserMockDocumentQueryRun(standalone,
      { runId: "run-standalone", sql: "SELECT 1", durationMs: 1, captureProfile: { runtimeMetrics: "collect" } });
    expect(producerless.providerId).toBeNull();
  });
});

describe("Browser Mock publishes each Session as its producer's Open would", () => {
  test("the seed, a new Open and Open Latest bind the selected producer", async () => {
    const seed = await loadBrowserMockSeed();
    expect(seed?.overview.worker?.workerGroupId).toBe(PARQUET_PROVIDER_ID);
    // The seed is the recorded document, never a hand-written overview.
    expect(seed?.overview.document.pages[0]?.id).toBe(mockOverview.document.pages[0]?.id);
    expect(seed?.run?.providerId).toBe(PARQUET_PROVIDER_ID);
    // Only a page that asks (`?seedRuns=recorded`) seeds the other recorded Runs.
    expect(seed?.furtherRuns).toEqual([]);
    const opened = browserMockPublishedOverview(mockOverview);
    expect(opened.worker?.workerGroupId).toBe(PARQUET_PROVIDER_ID);
    // A kept producer that this build does not select falls back to the default.
    const foreign = { ...opened, worker: { ...producer, workerGroupId: "prisena.worker.development.v1" } };
    expect(browserMockPublishedOverview(foreign, { keepProducer: true }).worker?.workerGroupId)
      .toBe(PARQUET_PROVIDER_ID);
  });
});
