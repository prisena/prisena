import { defineTestPlugin } from "./completePluginTestAdapter";
import { describe, expect, test } from "bun:test";
import { mockOverview } from "../src/mockData";
import { pluginDeclaration } from "../src/formats/frontend/pluginCapabilities";
import { parquetBasicFrontendModule } from "../src/formats/frontend/parquetBasic";
import { parquetBasicCapabilities } from "../src/formats/frontend/parquetBasicCapabilities";
import { BUNDLED_PLUGINS } from "../src/formats/frontend/plugins.generated";
import {
  parquetVerifierFrontendModule,
  PARQUET_VERIFIER_PROVIDER_ID,
} from "../src/formats/frontend/parquetVerifier";
import { parquetVerifierCapabilities } from "../src/formats/frontend/parquetVerifierCapabilities";
import { admitRunPublication, offeredRunPages } from "../src/workbench/runPages";
import { inspectorApi } from "../src/api";
import { browserMockSeededOverview, freshMockOverview } from "../src/api/browserFixtures";
import { browserMockQueryRun } from "../src/api/browserMockPayloads";
import {
  browserMockOpenEvidence,
  browserMockPublishedOverview,
} from "../src/formats/frontend/browserMock";
import {
  PLUGIN_MANIFEST_PARQUET,
  PLUGIN_MANIFEST_PARQUET_AUDITOR,
  PLUGIN_MANIFEST_PARQUET_BASIC,
  PLUGIN_MANIFEST_PARQUET_VERIFIER,
} from "../src/formats/frontend/manifests.generated";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer as reduce,
} from "../src/workbench/workspaceReducer";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";
import type {
  FileOverview,
  InspectorData,
  QueryRun,
  WorkerPresentationBinding,
} from "../src/types";
import {
  mockParquetPluginRun,
  parquetPluginRun,
  PARQUET_PROVIDER_ID,
  twoParquetPluginStore,
} from "./pluginRunFixtures";
import { mockQueryRun, recordedPayloads } from "./tabularFixtures";

const full = BUNDLED_PLUGINS[0]!;
const verifier = defineTestPlugin({
  ...full.declaration, pluginId: "parquet-verifier",
  providerId: PARQUET_VERIFIER_PROVIDER_ID,
  functionIds: ["parquet.generate", "parquet.open", "parquet.query", "parquet.recognize"],
  capabilities: ["open", "query", "generate"],
}, parquetVerifierFrontendModule, parquetVerifierCapabilities);
const openOnly = defineTestPlugin({
  ...full.declaration, pluginId: "parquet-basic",
  providerId: "prisena.plugin.parquet-basic.v1",
  functionIds: ["parquet.recognize", "parquet.open"], capabilities: ["open"],
}, full.frontend, { open: full.contributions.open });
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

function createSeedData(overview: FileOverview): InspectorData {
  return {
    targetKind: "parquetFile", overview: overview as Extract<FileOverview, { targetKind: "parquetFile" }>,
    quickLook: {}, rowGroups: [], rowGroupOffset: 0, rowGroupLimit: 0, rowGroupTotal: 0,
    columnPaths: {}, columnChunks: {}, pages: {}, preview: null, pageDetail: null, query: null,
  } as InspectorData;
}

function running(state: InspectorWorkspaceState, sessionId = "session-a", attemptId = "attempt-1") {
  return reduce(state, { type: "run/started", sessionId, tabId: sessionId,
    execution: { sql: "SELECT 1", startedAtMillis: 0, attemptId } });
}

function runTabs(state: InspectorWorkspaceState) {
  return Object.values(state.tabs).filter(tab => tab.kind === "run");
}

describe("every plugin's Run is the one shared Run", () => {
  test("offered pages follow the Run's own evidence, whichever plugin produced it", () => {
    const parquet = mockParquetPluginRun("run-parquet");
    const verified = parquetPluginRun({ ...mockQueryRun, runId: "run-verifier" }, PARQUET_VERIFIER_PROVIDER_ID);
    expect(offeredRunPages(parquet)).toEqual(["summary", "plans", "arrow"]);
    expect(offeredRunPages(verified)).toEqual(offeredRunPages(parquet));
    expect(offeredRunPages(parquet)).toBe(offeredRunPages(parquet));
    const bare = { ...parquet, runId: "run-bare",
      planEvidence: { ...parquet.planEvidence, artifacts: [] }, batches: [] };
    expect(offeredRunPages(bare)).toEqual(["summary"]);
  });
});

describe("the Workbench admits a Run only from its Session's frozen producer", () => {
  test("a waiting Session Query does not block another Session's Query or consume its completion", () => {
    let state = reduce(opened(), { type: "session/opened", placement: "current", session: {
      overview: { ...mockOverview, sessionId: "session-b", worker: producer },
      openedAt: "2026-09-25T00:01:00Z" } });
    state = running(state, "session-b", "attempt-b");
    const both = running(state, "session-a", "attempt-a");
    expect(both).not.toBe(state);
    expect(both.tabs["session-a"]?.kind === "file"
      && both.tabs["session-a"].queryProgress?.attemptId).toBe("attempt-a");
    expect(both.tabs["session-b"]?.kind === "file"
      && both.tabs["session-b"].queryProgress?.attemptId).toBe("attempt-b");

    const completed = reduce(both, { type: "run/succeeded", sessionId: "session-a",
      tabId: "session-a", attemptId: "attempt-a", query: mockParquetPluginRun("run-a") });
    expect(completed.sessions["session-a"]?.latestRun?.runId).toBe("run-a");
    expect(completed.tabs["session-b"]?.kind === "file"
      && completed.tabs["session-b"].queryProgress?.attemptId).toBe("attempt-b");
    const canceled = reduce(completed, { type: "run/canceled", sessionId: "session-b",
      tabId: "session-b", attemptId: "attempt-b" });
    expect(canceled.sessions["session-a"]?.latestRun?.runId).toBe("run-a");
    expect(canceled.tabs["session-b"]?.kind === "file"
      && canceled.tabs["session-b"].queryProgress).toBeUndefined();
  });

  test("an admitted Run starts on the shared Summary page with its evidence's pages", () => {
    const run = mockParquetPluginRun("run-admitted");
    const state = reduce(running(opened()), { type: "run/succeeded", sessionId: "session-a",
      tabId: "session-a", attemptId: "attempt-1", query: run });
    const [tab] = runTabs(state);
    if (tab?.kind !== "run") throw new Error("Missing Run Tab");
    expect(tab.run).toBe(run);
    expect(tab.route).toEqual({ root: "run", page: "summary" });
    expect(state.sessions["session-a"]?.latestRun).toBe(run);
    // A Run Tab addresses only the pages its own Run offers.
    const bare = reduce(running(opened(), "session-a", "attempt-2"), { type: "run/succeeded",
      sessionId: "session-a", tabId: "session-a", attemptId: "attempt-2",
      query: mockParquetPluginRun("run-bare", { planEvidence: { ...mockQueryRun.planEvidence, artifacts: [] } }) });
    const [bareTab] = runTabs(bare);
    if (bareTab?.kind !== "run") throw new Error("Missing Run Tab");
    expect(reduce(bare, { type: "tab/navigate", sourceTabId: bareTab.id,
      route: { root: "run", page: "plans" } })).toBe(bare);
    const results = reduce(bare, { type: "tab/navigate", sourceTabId: bareTab.id,
      route: { root: "run", page: "results" } }).tabs[bareTab.id];
    expect(results?.kind === "run" ? results.route : null).toEqual({ root: "run", page: "results" });
  });

  test("another producer's or a producer-less Run publishes nothing", () => {
    const started = running(opened());
    const publish = (query: QueryRun) => reduce(started, { type: "run/succeeded",
      sessionId: "session-a", tabId: "session-a", attemptId: "attempt-1", query });
    const foreign = parquetPluginRun({ ...mockQueryRun, runId: "run-foreign" },
      PARQUET_VERIFIER_PROVIDER_ID);
    expect(publish(foreign)).toBe(started);
    expect(publish({ ...mockQueryRun, runId: "run-producerless" })).toBe(started);
    expect(runTabs(started)).toHaveLength(0);
    expect(started.sessions["session-a"]?.latestRun ?? null).toBeNull();
  });

  test("a Query-less producer offers no Run while producer-less Sessions keep producer-less Runs", () => {
    const basicProducer = { ...producer, workerGroupId: openOnly.declaration.providerId };
    const plugins = [full, openOnly, verifier];
    const admit = (worker: WorkerPresentationBinding | null, run: QueryRun) => (
      admitRunPublication(worker, run, "parquetFile", plugins));
    expect(admit(basicProducer, parquetPluginRun(mockQueryRun, openOnly.declaration.providerId))).toBe(false);
    expect(admit(basicProducer, mockQueryRun)).toBe(false);
    expect(admit(null, mockQueryRun)).toBe(true);
    expect(admit(null, mockParquetPluginRun("run-no-producer"))).toBe(false);
    const developmentWorker = { ...producer, workerGroupId: "prisena.worker.development.v1" };
    expect(admit(developmentWorker, parquetPluginRun(mockQueryRun, developmentWorker.workerGroupId))).toBe(false);
    expect(admit(producer, mockParquetPluginRun("run-parquet"))).toBe(true);
    const verifierProducer = { ...producer, workerGroupId: PARQUET_VERIFIER_PROVIDER_ID };
    expect(admit(verifierProducer, parquetPluginRun(mockQueryRun, PARQUET_VERIFIER_PROVIDER_ID))).toBe(true);
  });

  test("a seeded Run obeys the same admission as a published one", () => {
    const overview = { ...mockOverview, sessionId: "session-seeded", worker: producer };
    const data = { ...createSeedData(overview), query: mockQueryRun };
    const shared = createInspectorWorkspaceState(data);
    expect(runTabs(shared)).toHaveLength(0);
    expect(shared.sessions["session-seeded"]?.latestRun ?? null).toBeNull();
    const privateRun = mockParquetPluginRun("run-seeded");
    const seeded = createInspectorWorkspaceState(data, privateRun);
    const [tab] = runTabs(seeded);
    expect(tab?.kind === "run" && tab.run).toBe(privateRun);
    expect(seeded.sessions["session-seeded"]?.latestRun).toBe(privateRun);
    const { worker: _producer, ...withoutProducer } = overview;
    const producerless = createInspectorWorkspaceState({ ...createSeedData(withoutProducer),
      query: mockQueryRun });
    expect(runTabs(producerless)).toHaveLength(1);
  });

  test("a Query-less producer's Session projects no Query and no Run pages", async () => {
    const { store, openOnlyProvider } = await twoParquetPluginStore();
    const basicProducer = { workerGroupId: openOnlyProvider,
      entryReference: "plugin-entry-1", epochReference: "plugin-entry-1:1" };
    const scoped = store.getSnapshot().capabilities.forProvider(basicProducer);
    expect(scoped.projectQuery("parquetFile").kind).toBe("notProvided");
    expect(scoped.frontendModule("parquetFile").descriptor.capabilities).not.toContain("query");
    const fullProducer = { workerGroupId: PARQUET_PROVIDER_ID,
      entryReference: "plugin-entry-0", epochReference: "plugin-entry-0:1" };
    expect(store.getSnapshot().capabilities.forProvider(fullProducer)
      .projectQuery("parquetFile").kind).toBe("function");
    store.stop();
  });

  test("another Session, a stale attempt and late completions cannot publish", () => {
    let state = opened();
    state = reduce(state, { type: "session/opened", placement: "current", session: {
      overview: { ...mockOverview, sessionId: "session-b", worker: producer },
      openedAt: "2026-09-25T00:01:00Z" } });
    state = running(state, "session-a", "attempt-a");
    const run = mockParquetPluginRun("run-a");
    // The accepted Query belongs to Session A; nothing may land in Session B.
    expect(reduce(state, { type: "run/succeeded", sessionId: "session-b", tabId: "session-b",
      attemptId: "attempt-a", query: run })).toBe(state);
    expect(reduce(state, { type: "run/succeeded", sessionId: "session-a", tabId: "session-b",
      attemptId: "attempt-a", query: run })).toBe(state);
    expect(reduce(state, { type: "run/succeeded", sessionId: "session-a", tabId: "session-a",
      attemptId: "attempt-stale", query: run })).toBe(state);

    const canceled = reduce(state, { type: "run/canceled", sessionId: "session-a",
      tabId: "session-a", attemptId: "attempt-a" });
    expect(canceled.runningSessionIds).toEqual([]);
    expect(reduce(canceled, { type: "run/succeeded", sessionId: "session-a", tabId: "session-a",
      attemptId: "attempt-a", query: run })).toBe(canceled);

    const failed = reduce(running(canceled, "session-a", "attempt-b"), { type: "run/failed",
      sessionId: "session-a", tabId: "session-a", attemptId: "attempt-b", error: "boom" });
    expect(reduce(failed, { type: "run/succeeded", sessionId: "session-a", tabId: "session-a",
      attemptId: "attempt-b", query: mockParquetPluginRun("run-b") })).toBe(failed);
    expect(runTabs(failed)).toHaveLength(0);
  });

  test("a newer Run leaves the older Run Tab's snapshot and pages untouched", () => {
    const older = mockParquetPluginRun("run-older");
    const newer = mockParquetPluginRun("run-newer", { totalRows: 7,
      planEvidence: { ...mockQueryRun.planEvidence, artifacts: [] } });
    let state = reduce(running(opened(), "session-a", "attempt-1"), { type: "run/succeeded",
      sessionId: "session-a", tabId: "session-a", attemptId: "attempt-1", query: older });
    const [first] = runTabs(state);
    if (first?.kind !== "run") throw new Error("Missing older Run Tab");
    state = reduce(state, { type: "tab/navigate", sourceTabId: first.id, route: { root: "run",
      page: "plans" } });
    state = reduce(running(state, "session-a", "attempt-2"), { type: "run/succeeded",
      sessionId: "session-a", tabId: "session-a", attemptId: "attempt-2", query: newer });
    const tabs = runTabs(state);
    expect(tabs).toHaveLength(2);
    const oldTab = state.tabs[first.id];
    if (oldTab?.kind !== "run") throw new Error("Older Run Tab disappeared");
    expect(oldTab.run).toBe(older);
    expect(offeredRunPages(oldTab.run)).toContain("plans");
    expect(oldTab.route).toEqual({ root: "run", page: "plans" });
    expect(state.sessions["session-a"]?.latestRun).toBe(newer);
    const newTab = tabs.find(tab => tab.id !== first.id);
    expect(newTab?.kind === "run" && offeredRunPages(newTab.run)).not.toContain("plans");
  });
});

describe("Browser Mock publishes its recorded Run as the Session's producer", () => {
  test("a Parquet Session receives the recorded Worker Run tagged with its producer", async () => {
    const overview = freshMockOverview(mockOverview);
    expect(overview.worker?.workerGroupId).toBe(PARQUET_PROVIDER_ID);
    const run = await inspectorApi.runQuery(overview.sessionId, "SELECT 1");
    expect(run.providerId).toBe(PARQUET_PROVIDER_ID);
    expect(run.sql).toBe("SELECT 1");
    expect(run.table.numRows).toBe(recordedPayloads.query.table.numRows);
    expect(run.planEvidence.origin).toBe("browserMock");
    let state = reduce(createInspectorWorkspaceState(), { type: "session/opened",
      placement: "current", session: { overview, openedAt: overview.modifiedAt } });
    state = running(state, overview.sessionId, "attempt-mock");
    state = reduce(state, { type: "run/succeeded", sessionId: overview.sessionId,
      tabId: overview.sessionId, attemptId: "attempt-mock", query: run });
    expect(runTabs(state)).toHaveLength(1);

    const { worker: _producer, ...standalone } = overview;
    const producerless = browserMockQueryRun(recordedPayloads, standalone,
      { runId: "run-standalone", sql: "SELECT 1", durationMs: 1 });
    expect(producerless.providerId).toBeNull();
  });
});

describe("Browser Mock publishes each Session as its producer's Open would", () => {
  function projection(overview: FileOverview) {
    return { overview, parquet: createSeedData(mockOverview), quickLook: {}, preview: null, pageDetail: null, query: null };
  }

  test("only a producer that declares metadata Preview keeps the fixture's structural Open evidence", () => {
    expect(browserMockOpenEvidence(mockOverview, PLUGIN_MANIFEST_PARQUET)).toBe(mockOverview);
    expect(browserMockOpenEvidence(mockOverview, PLUGIN_MANIFEST_PARQUET_AUDITOR)).toBe(mockOverview);
    expect(() => full.frontend.projectData?.(projection(mockOverview))).not.toThrow();
    const basic = defineTestPlugin(pluginDeclaration(PLUGIN_MANIFEST_PARQUET_BASIC, true, true),
      parquetBasicFrontendModule, parquetBasicCapabilities);
    for (const [manifest, plugin] of [
      [PLUGIN_MANIFEST_PARQUET_BASIC, basic], [PLUGIN_MANIFEST_PARQUET_VERIFIER, verifier],
    ] as const) {
      const minimum = browserMockOpenEvidence({ ...mockOverview, worker: producer }, manifest);
      // Exactly the source identity and Revision the SDK's default projection admits.
      expect(minimum).toEqual({
        targetKind: mockOverview.targetKind, openEvidence: "minimum",
        sessionId: mockOverview.sessionId, sourceName: mockOverview.sourceName,
        sourcePath: mockOverview.sourcePath, sourceRevision: mockOverview.sourceRevision,
        fileSize: mockOverview.fileSize, modifiedAt: mockOverview.modifiedAt,
        warnings: mockOverview.warnings,
        ...(mockOverview.sourceAccess ? { sourceAccess: mockOverview.sourceAccess } : {}),
        ...(mockOverview.remoteReadSummary ? { remoteReadSummary: mockOverview.remoteReadSummary } : {}),
        worker: producer,
      });
      expect(() => plugin.frontend.projectData?.(projection(minimum))).not.toThrow();
      // The full fixture is what crashed an Open-only producer's Session before.
      expect(() => plugin.frontend.projectData?.(projection(mockOverview)))
        .toThrow("A metadata-bearing Open needs its own presentation projection");
    }
  });

  test("the seed, a new Open and Open Latest bind the selected producer", () => {
    expect(browserMockSeededOverview?.worker?.workerGroupId).toBe(PARQUET_PROVIDER_ID);
    expect(browserMockSeededOverview?.openEvidence).not.toBe("minimum");
    const opened = browserMockPublishedOverview(mockOverview);
    expect(opened.worker?.workerGroupId).toBe(PARQUET_PROVIDER_ID);
    expect(opened.openEvidence).not.toBe("minimum");
    // A kept producer that this build does not select falls back to the default.
    const foreign = { ...opened, worker: { ...producer, workerGroupId: "prisena.worker.development.v1" } };
    expect(browserMockPublishedOverview(foreign, { keepProducer: true }).worker?.workerGroupId)
      .toBe(PARQUET_PROVIDER_ID);
  });
});
