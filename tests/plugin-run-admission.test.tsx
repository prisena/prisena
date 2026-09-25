import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider } from "../src/i18n";
import { mockOverview, mockQueryResult } from "../src/mockData";
import {
  admitOfferedRunPages,
  defineParquetPlugin,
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
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer as reduce,
} from "../src/workbench/workspaceReducer";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";
import type {
  PluginRunRoute,
  PluginRunSnapshot,
  RetainedRun,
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
    expect(admitRunPublication(basicProducer, mockParquetPluginRun("run-q"), plugins))
      .toEqual({ kind: "refused" });
    expect(admitRunPublication(basicProducer, mockQueryResult, plugins))
      .toEqual({ kind: "refused" });
    expect(admitRunPublication(null, mockQueryResult, plugins)).toEqual({ kind: "legacy" });
    expect(admitRunPublication(null, mockParquetPluginRun("run-no-producer"), plugins))
      .toEqual({ kind: "refused" });
    const developmentWorker = { ...producer, workerGroupId: "prisena.worker.development.v1" };
    expect(admitRunPublication(developmentWorker, mockQueryResult, plugins))
      .toEqual({ kind: "legacy" });
    expect(admitRunPublication(developmentWorker, mockParquetPluginRun("run-dev"), plugins))
      .toEqual({ kind: "refused" });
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
    expect(canceled.runningSessionId).toBeNull();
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
