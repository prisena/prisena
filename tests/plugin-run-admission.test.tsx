import { defineTestParquetPlugin as defineParquetPlugin } from "./completePluginTestAdapter";
import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider } from "../src/i18n";
import { mockOverview, mockQueryResult } from "../src/mockData";
import {
  admitOfferedRunPages,
  type PluginQueryDecodeContext,
} from "../src/formats/frontend/pluginCapabilities";
import { BUNDLED_PARQUET_PLUGINS } from "../src/formats/frontend/plugins.generated";
import {
  parquetPluginCapabilities,
  readParquetPrivateResult,
} from "../src/formats/frontend/parquetCapabilities";
import {
  parquetVerifierFrontendModule,
  PARQUET_VERIFIER_PROVIDER_ID,
} from "../src/formats/frontend/parquetVerifier";
import {
  parquetVerifierCapabilities,
  PARQUET_VERIFIER_QUERY_SCHEMA,
} from "../src/formats/frontend/parquetVerifierCapabilities";
import {
  pluginRunEvidenceRows,
  renderPluginRunPage,
  renderPluginRunResult,
} from "../src/formats/frontend/pluginRunPresentation";
import { admitRunPublication } from "../src/workbench/pluginRunRoute";
import { isPluginRunSnapshot } from "../src/workbench/pluginRunSlot";
import { inspectorApi } from "../src/api";
import { freshMockOverview } from "../src/api/browserFixtures";
import { browserMockRun } from "../src/formats/frontend/browserMock";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer as reduce,
} from "../src/workbench/workspaceReducer";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";
import type {
  FileOverview,
  InspectorData,
  PluginRunRoute,
  PluginRunSnapshot,
  RetainedRun,
  TargetKind,
  WorkerPresentationBinding,
} from "../src/types";
import {
  mockParquetPluginRun,
  parquetPluginRun,
  PARQUET_PROVIDER_ID,
  twoParquetPluginStore,
} from "./pluginRunFixtures";

const full = BUNDLED_PARQUET_PLUGINS[0]!;
const verifier = defineParquetPlugin({
  ...full.declaration, pluginId: "parquet-verifier",
  providerId: PARQUET_VERIFIER_PROVIDER_ID, legacyDefault: false,
  functionIds: ["parquet.generate", "parquet.open", "parquet.query", "parquet.recognize"],
  capabilities: ["open", "query", "generate"],
}, parquetVerifierFrontendModule, parquetVerifierCapabilities);
const openOnly = defineParquetPlugin({
  ...full.declaration, pluginId: "parquet-basic",
  providerId: "prisena.plugin.parquet-basic.v1", legacyDefault: false,
  functionIds: ["parquet.recognize", "parquet.open"], capabilities: ["open"],
}, full.frontend, { open: full.contributions.open });
const producer: WorkerPresentationBinding = Object.freeze({
  workerGroupId: PARQUET_PROVIDER_ID,
  entryReference: "entry-a",
  epochReference: "entry-a:1",
});
const binding = Object.freeze({ targetKind: "parquetFile" as const,
  sourceName: "orders.parquet", sourceRevision: "rev-accepted",
  sourceAccess: { kind: "local" as const } });
const context: PluginQueryDecodeContext = Object.freeze({ runId: "run-accepted",
  workerJobId: "job-accepted", durationMs: 4, sql: "SELECT 1", targetBinding: binding });
const markup = (node: React.ReactNode) => renderToStaticMarkup(<I18nProvider locale="en">{node}</I18nProvider>);
const translate = (key: string) => key;

function parquetPayload(overrides: Record<string, unknown> = {}) {
  return {
    schemaVersion: "prisena-datafusion-query-result-v1",
    runId: context.workerJobId, sql: context.sql,
    targetRevision: binding.sourceRevision, engineVersion: "test",
    output: { execution: { planEvidence: null,
      columns: [{ name: "one", dataType: "Int64", typeFamily: "integer" }],
      rows: [[1]], totalRows: 1, totalBatches: 1, batches: [] } },
    ...overrides,
  };
}

function verifierPayload(overrides: Record<string, unknown> = {}) {
  return {
    schemaVersion: PARQUET_VERIFIER_QUERY_SCHEMA,
    runId: context.workerJobId, sql: context.sql,
    targetRevision: binding.sourceRevision,
    result: { fields: [{ label: "one", type: "Int64" }], cells: [[1]], total: 1 },
    ...overrides,
  };
}

function verifierRun(): PluginRunSnapshot {
  const privateResult = verifier.contributions.query!.decode(verifierPayload(), context);
  return Object.freeze({ kind: "plugin" as const, providerId: PARQUET_VERIFIER_PROVIDER_ID,
    runId: context.runId, status: "completed" as const, durationMs: context.durationMs,
    sql: context.sql, targetBinding: binding, privateResult,
    offeredRunPageKeys: admitOfferedRunPages(verifier.contributions.query!, privateResult) });
}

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

describe("complete plugin Query results cross only their accepted Run binding", () => {
  test("both private decoders reject another Job, statement or source Revision", () => {
    const query = parquetPluginCapabilities.query!;
    const decoded = readParquetPrivateResult(query.decode(parquetPayload(), context));
    expect(decoded.runId).toBe(context.runId);
    expect(decoded.sql).toBe(context.sql);
    expect(() => query.decode(parquetPayload({ runId: "job-other" }), context))
      .toThrow("does not name this Job");
    expect(() => query.decode(parquetPayload({ sql: "SELECT 2" }), context))
      .toThrow("accepted Run binding");
    expect(() => query.decode(parquetPayload({ targetRevision: "rev-older" }), context))
      .toThrow("accepted Run binding");
    expect(() => query.decode(parquetPayload({ targetRevision: undefined }), context))
      .toThrow("accepted Run binding");

    const minimal = verifier.contributions.query!;
    expect(minimal.decode(verifierPayload(), context)).toMatchObject({ total: 1 });
    for (const drift of [{ runId: "job-other" }, { sql: "SELECT 2" }, { targetRevision: "rev-older" }]) {
      expect(() => minimal.decode(verifierPayload(drift), context)).toThrow("accepted Run binding");
    }
    // Neither plugin accepts the other's private profile as its own result.
    expect(() => minimal.decode(parquetPayload(), context)).toThrow();
    expect(() => query.decode(verifierPayload(), context)).toThrow("unsupported private result");
  });

  test("a delivered result cannot disagree with its immutable envelope or change producer", () => {
    const run = mockParquetPluginRun("run-envelope");
    const page: PluginRunRoute = { root: "run", page: "plugin", providerId: PARQUET_PROVIDER_ID,
      key: "summary" };
    expect(markup(renderPluginRunPage(run, page, "tab-a", () => {}))).toContain("run-summary-page");
    expect(() => renderPluginRunPage({ ...run, runId: "run-other" }, page, "tab-a", () => {}))
      .toThrow("immutable envelope");
    expect(() => renderPluginRunResult({ ...run, sql: "SELECT 2" }, "orders.parquet", "tab-a",
      0, () => {})).toThrow("immutable envelope");
    expect(() => pluginRunEvidenceRows({ ...run, durationMs: run.durationMs + 1 }, translate))
      .toThrow("immutable envelope");

    const minimal = verifierRun();
    expect(() => verifier.contributions.query!.render({
      page: { ...page, providerId: PARQUET_PROVIDER_ID },
      run: { ...minimal, providerId: PARQUET_PROVIDER_ID }, tabId: "tab-b", onNavigate() {},
    })).toThrow("foreign producer");
    expect(() => renderPluginRunPage(minimal, { ...page, providerId: PARQUET_PROVIDER_ID },
      "tab-b", () => {}, [full, verifier])).toThrow("outside its producing snapshot");

    // The frozen page decision belongs to exactly one producer's contribution.
    const shared = { ...mockQueryResult, runId: "run-shared" };
    expect(admitOfferedRunPages(full.contributions.query!, shared)).toContain("summary");
    const impostor = { ...full.contributions.query!, offeredPages: () => ["summary"] };
    expect(() => admitOfferedRunPages(impostor, shared)).toThrow("changed producer");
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

  test("a matching private snapshot starts on its producer's first offered page", () => {
    const run = mockParquetPluginRun("run-admitted");
    const state = reduce(running(opened()), { type: "run/succeeded", sessionId: "session-a",
      tabId: "session-a", attemptId: "attempt-1", query: run });
    const [tab] = runTabs(state);
    if (tab?.kind !== "run") throw new Error("Missing Run Tab");
    expect(tab.run).toBe(run);
    expect(tab.route).toEqual({ root: "run", page: "plugin", providerId: PARQUET_PROVIDER_ID,
      key: "summary" });
    expect(tab.offeredRunPageKeys).toEqual(run.offeredRunPageKeys);
    expect(state.sessions["session-a"]?.latestRun).toBe(run);
  });

  test("another producer, a shared result or a forged page list publishes nothing", () => {
    const started = running(opened());
    const publish = (query: RetainedRun) => reduce(started, { type: "run/succeeded",
      sessionId: "session-a", tabId: "session-a", attemptId: "attempt-1", query });
    const foreign = parquetPluginRun({ ...mockQueryResult, runId: "run-foreign" },
      PARQUET_VERIFIER_PROVIDER_ID);
    expect(publish(foreign)).toBe(started);
    expect(publish({ ...mockQueryResult, runId: "run-shared-shape" })).toBe(started);
    const withoutPlans = { ...mockQueryResult, runId: "run-forged",
      planEvidence: { ...mockQueryResult.planEvidence, artifacts: [] }, batches: [], totalBatches: 0 };
    const honest = parquetPluginRun(withoutPlans);
    expect(honest.offeredRunPageKeys).toEqual(["summary"]);
    expect(publish({ ...honest, offeredRunPageKeys: ["summary", "plans"] })).toBe(started);
    expect(publish({ ...honest, offeredRunPageKeys: [] })).toBe(started);
    expect(runTabs(started)).toHaveLength(0);
    expect(started.sessions["session-a"]?.latestRun ?? null).toBeNull();
  });

  test("a Query-less complete producer offers no Run while legacy producers keep V1 pages", () => {
    const basicProducer = { ...producer, workerGroupId: openOnly.declaration.providerId };
    const plugins = [full, openOnly];
    const admit = (worker: WorkerPresentationBinding | null, run: RetainedRun,
      targetKind: TargetKind = "parquetFile") => admitRunPublication(worker, run, targetKind, plugins);
    expect(admit(basicProducer, mockParquetPluginRun("run-q"))).toEqual({ kind: "refused" });
    expect(admit(basicProducer, mockQueryResult)).toEqual({ kind: "refused" });
    expect(admit(null, mockQueryResult)).toEqual({ kind: "legacy" });
    expect(admit(null, mockParquetPluginRun("run-no-producer"))).toEqual({ kind: "refused" });
    const developmentWorker = { ...producer, workerGroupId: "prisena.worker.development.v1" };
    expect(admit(developmentWorker, mockQueryResult)).toEqual({ kind: "legacy" });
    expect(admit(developmentWorker, mockParquetPluginRun("run-dev"))).toEqual({ kind: "refused" });
    // A complete plugin owns Runs only for its own target kind.
    expect(admit(producer, mockQueryResult, "paimonTable")).toEqual({ kind: "legacy" });
    expect(admit(producer, mockParquetPluginRun("run-paimon"), "paimonTable"))
      .toEqual({ kind: "refused" });
    expect(admit(producer, mockParquetPluginRun("run-parquet"))).toMatchObject({ kind: "plugin" });
  });

  test("a seeded Run obeys the same admission as a published one", () => {
    const overview = { ...mockOverview, sessionId: "session-seeded", worker: producer };
    const data = { ...createSeedData(overview), query: mockQueryResult };
    const shared = createInspectorWorkspaceState(data);
    expect(runTabs(shared)).toHaveLength(0);
    expect(shared.sessions["session-seeded"]?.latestRun ?? null).toBeNull();
    const privateRun = mockParquetPluginRun("run-seeded");
    const seeded = createInspectorWorkspaceState(data, privateRun);
    const [tab] = runTabs(seeded);
    expect(tab?.kind === "run" && tab.run).toBe(privateRun);
    expect(seeded.sessions["session-seeded"]?.latestRun).toBe(privateRun);
    const { worker: _producer, ...withoutProducer } = overview;
    const legacy = createInspectorWorkspaceState({ ...createSeedData(withoutProducer),
      query: mockQueryResult });
    expect(runTabs(legacy)).toHaveLength(1);
  });

  test("a Query-less producer's Session projects no Query and no Run pages", async () => {
    const { store, openOnlyProvider } = await twoParquetPluginStore();
    const basicProducer = { workerGroupId: openOnlyProvider,
      entryReference: "plugin-entry-1", epochReference: "plugin-entry-1:1" };
    const scoped = store.getSnapshot().capabilities.forProvider(basicProducer);
    expect(scoped.projectQuery("parquetFile").kind).toBe("notProvided");
    expect(scoped.frontendModule("parquetFile").pluginContributions?.query).toBeUndefined();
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
      planEvidence: { ...mockQueryResult.planEvidence, artifacts: [] } });
    let state = reduce(running(opened(), "session-a", "attempt-1"), { type: "run/succeeded",
      sessionId: "session-a", tabId: "session-a", attemptId: "attempt-1", query: older });
    const [first] = runTabs(state);
    if (first?.kind !== "run") throw new Error("Missing older Run Tab");
    state = reduce(state, { type: "tab/navigate", sourceTabId: first.id, route: { root: "run",
      page: "plugin", providerId: PARQUET_PROVIDER_ID, key: "plans" } });
    state = reduce(running(state, "session-a", "attempt-2"), { type: "run/succeeded",
      sessionId: "session-a", tabId: "session-a", attemptId: "attempt-2", query: newer });
    const tabs = runTabs(state);
    expect(tabs).toHaveLength(2);
    const oldTab = state.tabs[first.id];
    if (oldTab?.kind !== "run") throw new Error("Older Run Tab disappeared");
    expect(oldTab.run).toBe(older);
    expect(oldTab.offeredRunPageKeys).toEqual(older.offeredRunPageKeys);
    expect(oldTab.route).toMatchObject({ key: "plans" });
    expect(state.sessions["session-a"]?.latestRun).toBe(newer);
    const newTab = tabs.find(tab => tab.id !== first.id);
    expect(newTab?.kind === "run" && newTab.offeredRunPageKeys).not.toContain("plans");
  });
});

describe("Browser Mock publishes its illustrative Run as the Session's producer", () => {
  test("a Parquet Session receives the default plugin's private Run; others keep V1 results", async () => {
    const overview = freshMockOverview(mockOverview);
    expect(overview.worker?.workerGroupId).toBe(PARQUET_PROVIDER_ID);
    const run = await inspectorApi.runQuery(overview.sessionId, "SELECT 1");
    if (!isPluginRunSnapshot(run)) throw new Error("Browser Mock returned a shared Run shape");
    expect(run.providerId).toBe(PARQUET_PROVIDER_ID);
    expect(run.sql).toBe("SELECT 1");
    expect(run.offeredRunPageKeys).toContain("summary");
    expect(readParquetPrivateResult(run.privateResult).runId).toBe(run.runId);
    let state = reduce(createInspectorWorkspaceState(), { type: "session/opened",
      placement: "current", session: { overview, openedAt: overview.modifiedAt } });
    state = running(state, overview.sessionId, "attempt-mock");
    state = reduce(state, { type: "run/succeeded", sessionId: overview.sessionId,
      tabId: overview.sessionId, attemptId: "attempt-mock", query: run });
    expect(runTabs(state)).toHaveLength(1);

    const { worker: _producer, ...standalone } = overview;
    expect(browserMockRun(standalone, mockQueryResult)).toBe(mockQueryResult);
    expect(browserMockRun({ ...overview, worker: { ...producer,
      workerGroupId: "prisena.worker.development.v1" } }, mockQueryResult)).toBe(mockQueryResult);
  });
});
