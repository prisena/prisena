import { beforeAll, describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { renderToStaticMarkup } from "react-dom/server";
import { freshMockOverview, recordedFurtherRuns } from "../src/api/browserFixtures";
import { browserMockDocumentQueryRun } from "../src/api/browserMockDocuments";
import { FormatJobFailure } from "../src/api/formatOperation";
import { QueryFailedWithEvidence } from "../src/api/queryOperation";
import { RUN_EVIDENCE_CHUNK_BYTES } from "../src/api/runEvidence";
import { RunPage } from "../src/components/run/RunPage";
import { preloadDeferredPresentations } from "../src/components/workbench/deferredPresentations";
import {
  FormatFrontendProvider,
  createCompleteFormatFrontendsForTest,
  createFixedFormatCapabilityStore,
} from "../src/formats/frontend";
import type { FormatJobEvent, FormatJobResultEnvelope } from "../src/generated/wire/types";
import { I18nProvider } from "../src/i18n";
import type { QueryCaptureProfileV1, QueryRun, RunEvidence, RunRoute } from "../src/types";
import { operationFailureFromError } from "../src/api/operationFailure";
import { offeredRunAddresses } from "../src/workbench/runPages";
import { seededRunOf } from "../src/workbench/useWorkspaceReducer";
import { createInspectorWorkspaceState } from "../src/workbench/workspaceReducer";
import { mockOverview, parquetDocument } from "./documentFixtures";
import { elements, labelled } from "./markupQueries";
import { runExecution, sessionBinding } from "./sessionFixtures";
import { runTabBinding } from "./workspaceFixtures";

/**
 * The Browser Mock's recorded Runs of statements of their own (#656
 * scenarios 15, 26 and 27): a Run that failed part way and one whose
 * metrics exceeded the per-Run budget, recorded by the real Worker
 * (`record_browser_mock_payloads`) and replayed through the production
 * decoders, their segments read in 1 MiB chunks. Nothing here is a
 * hand-written envelope or segment.
 */

const capabilities = createFixedFormatCapabilityStore(createCompleteFormatFrontendsForTest());
beforeAll(preloadDeferredPresentations);

const query = parquetDocument.index.query!;
const partial = query.partial!;
const notKept = query.notKept!;
const COLLECT: QueryCaptureProfileV1 = { runtimeMetrics: "collect" };
const number = new Intl.NumberFormat("en-US");

function recorded<T>(file: string): T {
  return JSON.parse(readFileSync(new URL(`../test-data/mock/documents/parquet/${file}`, import.meta.url), "utf8")) as T;
}

const partialEvent = recorded<Extract<FormatJobEvent, { kind: "failed" }>>(partial.event);
const partialEnvelope = recorded<FormatJobResultEnvelope>(partial.envelope).queryRun!;
const notKeptEnvelope = recorded<FormatJobResultEnvelope>(notKept.envelope).queryRun!;

/**
 * One mock Run of `sql` in a fresh Session of the recorded document, or in
 * the producer-less recorded Session a page fixture's Run Tab binds.
 */
function replay(sql: string, captureProfile: QueryCaptureProfileV1 = COLLECT, overview = freshMockOverview(mockOverview)) {
  return browserMockDocumentQueryRun(overview, { runId: "run-outcome", sql, durationMs: 1, captureProfile });
}

/** The evidence of the recorded Run that failed part way, as the replay rejects with it. */
async function failedReplay(sql = partial.sql, overview = freshMockOverview(mockOverview)): Promise<QueryFailedWithEvidence> {
  const error: unknown = await replay(sql, COLLECT, overview).then(() => null, (rejected: unknown) => rejected);
  if (!(error instanceof QueryFailedWithEvidence)) throw new Error(`the replay did not fail with evidence: ${String(error)}`);
  return error;
}

describe("the recorded Run that failed part way", () => {
  test("its statement replays the Worker's failure and the partial evidence it left", async () => {
    const error = await failedReplay();
    // The Job failed as its recorded terminal event says, leaving its evidence.
    expect(error.failure).toBeInstanceOf(FormatJobFailure);
    expect(error.failure).toMatchObject({
      jobId: "run-outcome", state: "failed", code: partialEvent.code,
      subject: partialEvent.subject ?? null, resultAvailable: true,
    });
    expect(partialEvent.code).toBe("queryExecutionFailed");
    const { evidence } = error;
    expect(evidence.origin).toBe("browserMock");
    expect(evidence.capture).toEqual({ outcome: "partial" });
    expect(evidence.interruption).toBeNull();
    // Every record the envelope states arrived: four phases and the kept metrics.
    const segment = partialEnvelope.evidenceSegment;
    expect(evidence.plan.artifacts).toHaveLength(segment.planPhases);
    expect(evidence.metrics?.operators).toHaveLength(segment.operatorInstances);
    expect(evidence.metrics?.observations).toHaveLength(segment.observations);
    expect(evidence.metrics?.summaries).toHaveLength(segment.summaries);
    expect(segment.observations).toBeGreaterThan(0);
    // The recording is an evidence-only result: no Results coverage at all.
    expect(partialEnvelope.resultCoverage).toBeUndefined();
  });

  test("it stands for its statement whatever separates the words, and only with metrics collected", async () => {
    const respaced = partial.sql.replaceAll(" FROM ", "\n  FROM ").replaceAll(" GROUP BY ", "\n\tGROUP BY ");
    expect((await failedReplay(`  ${respaced}\n`)).evidence.capture).toEqual({ outcome: "partial" });
    // The recorder ran it with metrics collected only; off replays the recorded statement's Run.
    const off = await replay(partial.sql, { runtimeMetrics: "off" });
    expect(off.evidence.capture).toEqual({ outcome: "notCollected" });
    expect(off.sql).toBe(partial.sql);
  });
});

describe("the recorded Run whose metrics were not kept", () => {
  test("its statement replays Results and plan phases, and no metrics, over the budget it states", async () => {
    const run = await replay(notKept.sql);
    expect(run.evidence.capture).toEqual(notKeptEnvelope.capture);
    expect(run.evidence.capture).toMatchObject({
      outcome: "notKept", reason: "exceedsBudget", budget: "runMetrics", budgetMib: notKeptEnvelope.jobPolicy.runMetricsMib,
    });
    // The smallest per-Run budget the Settings allow.
    expect(notKeptEnvelope.jobPolicy.runMetricsMib).toBe(16);
    expect(run.evidence.metrics).toBeNull();
    expect(run.evidence.plan.artifacts).toHaveLength(4);
    // Its segment spans two chunks, each read once in order.
    expect(notKeptEnvelope.evidenceSegment.chunks).toBe(2);
    expect(notKeptEnvelope.evidenceSegment.bytes).toBeGreaterThan(RUN_EVIDENCE_CHUNK_BYTES);
    // The Results and the Query settings are the recording's.
    expect(run.totalRows).toBe(notKeptEnvelope.resultCoverage!.totalRows);
    expect(run.table.numRows).toBe(run.totalRows);
    expect(run.settings?.values).toContainEqual({ valueKind: "integer", key: "queryEngine.targetPartitions", value: 64 });
  });

  test("any other statement still replays the recorded statement's Run", async () => {
    const run = await replay("SELECT 1");
    expect(run.evidence.capture).toEqual({ outcome: "complete" });
    expect(run.sql).toBe("SELECT 1");
  });
});

const RESULTS: RunRoute = { root: "run", view: "results", part: "rows" };
const PROFILE: RunRoute = { root: "run", view: "profile", part: "operators" };

/** Run 3's page over one recorded Run: succeeded with `run`, or failed with `error`. */
function page(route: RunRoute, outcome: { run: QueryRun } | { error: QueryFailedWithEvidence }) {
  const failed = "error" in outcome;
  const evidence: RunEvidence = failed ? outcome.error.evidence : outcome.run.evidence;
  const execution = runExecution({
    runId: "run-outcome", displayOrdinal: 3, state: failed ? "failed" : "succeeded",
    failure: failed ? operationFailureFromError(outcome.error) : null,
    input: { sql: failed ? partial.sql : notKept.sql, captureProfile: COLLECT },
  });
  const session = sessionBinding({
    tab: runTabBinding(execution.runId, { execution, route, displayOrdinal: 3 }), route,
    runSnapshot: failed ? null : outcome.run, runEvidence: evidence,
  });
  return renderToStaticMarkup(<I18nProvider><FormatFrontendProvider store={capabilities}>
    <RunPage session={session} execution={execution} route={route} onNavigate={() => {}} onSelectView={() => {}} />
  </FormatFrontendProvider></I18nProvider>);
}

function headWord(markup: string): string | null {
  return markup.match(/<span class="run-page__capture is-(neutral|warning)"[^>]*>([^<]+)<\/span>/)?.slice(1).join(" ") ?? null;
}

function profileTab(markup: string) {
  const tab = elements(labelled(markup, "Run evidence"), (tag) => tag.includes('data-run-view="profile"'))[0] ?? "";
  const whole = markup.slice(markup.indexOf(tab), markup.indexOf("</button>", markup.indexOf(tab)));
  return {
    label: tab.match(/aria-label="([^"]+)"/)?.[1] ?? null,
    count: whole.match(/<span class="run-page__tab-count(?: is-off)?" aria-hidden="true">([^<]+)<\/span>/)?.[1] ?? null,
  };
}

describe("the recorded outcomes' Run pages (#656 scenarios 10, 15 and 27)", () => {
  test("the failed Run: no rows, its Plan, and its partial metrics read in Profile", async () => {
    const error = await failedReplay(partial.sql, mockOverview);
    const observations = partialEnvelope.evidenceSegment.observations;
    expect(offeredRunAddresses(null, error.evidence)).toMatchObject({ delivered: true, results: false, profile: true });
    const results = page(RESULTS, { error });
    const profile = page(PROFILE, { error });
    for (const markup of [results, profile]) {
      expect(markup).toContain('data-run-state="failed"');
      expect(headWord(markup)).toBe("neutral partial metrics");
      expect(profileTab(markup)).toEqual({
        label: `Profile, partial metrics, ${number.format(observations)} observations`,
        count: `partial · ${number.format(observations)}`,
      });
    }
    expect(results).toContain("Run 3 failed, so it has no rows.");
    expect(results).toContain('aria-label="Plan, 4 plan phases"');
    expect(profile.split("Partial metrics, frozen at the failure")).toHaveLength(2);
    expect(results).not.toContain("frozen at the failure");
    expect(profile).toContain('class="profile-operators"');
  });

  test("the not-kept Run: its Results as usual, and the budget said once, in Profile", async () => {
    const run = await replay(notKept.sql, COLLECT, mockOverview);
    const capture = notKeptEnvelope.capture;
    if (capture.outcome !== "notKept" || capture.atLeastObservations === undefined) throw new Error("not a budget refusal");
    const results = page(RESULTS, { run });
    const profile = page(PROFILE, { run });
    for (const markup of [results, profile]) {
      expect(markup).toContain('data-run-state="succeeded"');
      expect(headWord(markup)).toBe("warning metrics not kept");
      expect(profileTab(markup)).toEqual({ label: "Profile, metrics not kept", count: "not kept" });
    }
    const reason = `Run 3 kept no metrics: at least ${number.format(capture.atLeastObservations)} observations `
      + "exceeded the 16 MiB metrics budget for one Run.";
    expect(profile.split(reason)).toHaveLength(2);
    expect(results).not.toContain(reason);
    expect(profile.split("Raise Metrics budget for one Run in Settings › Worker")).toHaveLength(2);
    expect(profile).not.toContain('class="profile-operators"');
    expect(results).toContain(`aria-label="Results, ${number.format(run.totalRows)} rows"`);
  });
});

describe("seeding every recorded Run (`?seedRuns=recorded`)", () => {
  test("the Session carries each recorded Run after the first, each as its Query settled", async () => {
    const overview = freshMockOverview(mockOverview);
    const first = await browserMockDocumentQueryRun(overview, {
      runId: "mock-run-seeded", sql: query.sql, durationMs: 1, captureProfile: COLLECT,
    });
    const further = await recordedFurtherRuns(overview, query);
    expect(further.map((run) => [run.input.sql, run.input.captureProfile.runtimeMetrics])).toEqual([
      [query.sql, "off"], [partial.sql, "collect"], [notKept.sql, "collect"],
    ]);
    const state = createInspectorWorkspaceState(overview, first, further.map(seededRunOf), "2026-10-22T00:00:00.000Z");
    const runs = Object.values(state.tabs).flatMap((tab) => tab.kind === "run" ? [tab] : [])
      .sort((left, right) => left.execution.displayOrdinal - right.execution.displayOrdinal);
    expect(runs.map((tab) => [tab.execution.displayOrdinal, tab.execution.state, tab.evidence?.capture.outcome])).toEqual([
      [1, "succeeded", "complete"],
      [2, "succeeded", "notCollected"],
      [3, "failed", "partial"],
      [4, "succeeded", "notKept"],
    ]);
    // The failed Run keeps its Worker's failure and the evidence it left, and no Results.
    const failed = runs[2]!;
    expect(failed.run).toBeNull();
    expect(failed.execution.failure?.code).toBe(partialEvent.code);
    // The seed still lands on the File Tab.
    expect(state.panes[state.activePaneId]?.activeTabId).toBe(overview.sessionId);
  });
});
