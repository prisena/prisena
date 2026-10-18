import { beforeAll, describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { RunPage } from "../src/components/run/RunPage";
import { preloadDeferredPresentations } from "../src/components/workbench/deferredPresentations";
import {
  FormatFrontendProvider,
  createCompleteFormatFrontendsForTest,
  createFixedFormatCapabilityStore,
} from "../src/formats/frontend";
import { I18nProvider } from "../src/i18n";
import type { QueryCaptureOutcomeV1, QueryRun, QueryRunExecution, RunEvidence, RunRoute } from "../src/types";
import { offeredRunAddresses } from "../src/workbench/runPages";
import { elements, labelled } from "./markupQueries";
import { mockPlanEvidence, mockRunMetrics, runEvidenceFor } from "./planEvidenceFixtures";
import { PLANNING_FAILURE } from "./runFixtures";
import { runExecution, sessionBinding } from "./sessionFixtures";
import { mockQueryRun } from "./tabularFixtures";
import { runTabBinding } from "./workspaceFixtures";

/**
 * What became of a Run's metrics, as its page says it (ADR-0180 decision 10,
 * #655 Q6, #656 scenarios 10, 15 and 26): one word in the head, the Profile
 * Tab's count, and the reason once, in Profile. No outcome changes the
 * Run's state.
 */

const capabilities = createFixedFormatCapabilityStore(createCompleteFormatFrontendsForTest());
beforeAll(preloadDeferredPresentations);

const RESULTS: RunRoute = { root: "run", view: "results", part: "rows" };
const PROFILE: RunRoute = { root: "run", view: "profile", part: "operators" };
const OBSERVATIONS = mockRunMetrics.observations.length;

/** A Run's evidence under `capture`: its four phases, and its metrics where the capture kept them. */
function evidenceUnder(capture: QueryCaptureOutcomeV1, interruption: RunEvidence["interruption"] = null): RunEvidence {
  const kept = capture.outcome === "complete" || capture.outcome === "incomplete" || capture.outcome === "partial";
  return { ...runEvidenceFor(mockPlanEvidence, kept ? mockRunMetrics : null, capture), interruption };
}

/** The page of Run 3, succeeded with `evidence`, or ended `state` with it and no Results. */
function page(evidence: RunEvidence, route: RunRoute, state: QueryRunExecution["state"] = "succeeded") {
  const execution = runExecution({
    runId: mockQueryRun.runId, displayOrdinal: 3, state,
    failure: state === "failed" ? PLANNING_FAILURE : null,
    input: { sql: "SELECT * FROM data", captureProfile: { runtimeMetrics: evidence.capture.outcome === "notCollected" ? "off" : "collect" } },
  });
  const run: QueryRun | null = state === "succeeded" ? { ...mockQueryRun, evidence } : null;
  const session = sessionBinding({
    tab: runTabBinding(execution.runId, { execution, route, displayOrdinal: 3 }), route,
    runSnapshot: run, runEvidence: evidence,
  });
  return renderToStaticMarkup(<I18nProvider><FormatFrontendProvider store={capabilities}>
    <RunPage session={session} execution={execution} route={route} onNavigate={() => {}} onSelectView={() => {}} />
  </FormatFrontendProvider></I18nProvider>);
}

/** The head's capture word, `null` when it says none. */
function headWord(markup: string): string | null {
  return markup.match(/<span class="run-page__capture is-(neutral|warning)"[^>]*>([^<]+)<\/span>/)?.slice(1).join(" ") ?? null;
}

/** The Profile Tab's visible count and its accessible name. */
function profileTab(markup: string) {
  const tab = elements(labelled(markup, "Run evidence"), (tag) => tag.includes('data-run-view="profile"'))[0] ?? "";
  const whole = markup.slice(markup.indexOf(tab), markup.indexOf("</button>", markup.indexOf(tab)));
  return {
    label: tab.match(/aria-label="([^"]+)"/)?.[1] ?? null,
    count: whole.match(/<span class="run-page__tab-count(?: is-off)?" aria-hidden="true">([^<]+)<\/span>/)?.[1] ?? null,
    quiet: whole.includes("run-page__tab-count is-off"),
  };
}

describe("the Capture Outcome on a Run's page", () => {
  const outcomes: Array<{
    capture: QueryCaptureOutcomeV1;
    interruption?: RunEvidence["interruption"];
    word: string | null;
    count: string;
    label: string;
    reason: string | null;
  }> = [
    { capture: { outcome: "complete" }, word: null, count: String(OBSERVATIONS),
      label: `Profile, ${OBSERVATIONS} metric observations`, reason: null },
    { capture: { outcome: "incomplete", reason: "producersStillRunning" }, word: null, count: String(OBSERVATIONS),
      label: `Profile, ${OBSERVATIONS} metric observations, incomplete`,
      reason: "Incomplete: producers were still running when the capture ended" },
    { capture: { outcome: "partial" }, word: "neutral partial metrics", count: `partial · ${OBSERVATIONS}`,
      label: `Profile, partial metrics, ${OBSERVATIONS} observations`,
      reason: "Partial metrics, frozen at the failure" },
    { capture: { outcome: "notKept", reason: "exceedsBudget", budget: "runMetrics", budgetMib: 64, atLeastObservations: 1_048_577 },
      word: "warning metrics not kept", count: "not kept", label: "Profile, metrics not kept",
      reason: "Run 3 kept no metrics: at least 1,048,577 observations exceeded the 64 MiB metrics budget for one Run." },
    { capture: { outcome: "notKept", reason: "exceedsBudget", budget: "stagedEvidence", budgetMib: 256, atLeastObservations: 12 },
      word: "warning metrics not kept", count: "not kept", label: "Profile, metrics not kept",
      reason: "the Worker&#x27;s 256 MiB of staged evidence was full when it held at least 12 observations." },
    { capture: { outcome: "notKept", reason: "freezeFailed" }, word: "warning metrics not kept", count: "not kept",
      label: "Profile, metrics not kept", reason: "Run 3 kept no metrics: the Worker could not freeze them." },
    { capture: { outcome: "notKept", reason: "canceledWhileKeeping" }, word: "neutral metrics not kept", count: "not kept",
      label: "Profile, metrics not kept", reason: "Run 3 kept no metrics: you canceled while they were being kept." },
    { capture: { outcome: "notKept", reason: "deliveryInterrupted" }, interruption: "workerStopped",
      word: "warning metrics not kept", count: "not kept", label: "Profile, metrics not kept",
      reason: "Run 3 kept no metrics: its Worker stopped while they were being delivered." },
    { capture: { outcome: "notKept", reason: "deliveryInterrupted" }, interruption: "chunkUnavailable",
      word: "warning metrics not kept", count: "not kept", label: "Profile, metrics not kept",
      reason: "Run 3 kept no metrics: part of their delivery could not be fetched." },
    { capture: { outcome: "notKept", reason: "deliveryInterrupted" }, interruption: "chunkInvalid",
      word: "warning metrics not kept", count: "not kept", label: "Profile, metrics not kept",
      reason: "Run 3 kept no metrics: part of their delivery failed validation." },
    { capture: { outcome: "notCollected" }, word: null, count: "off", label: "Profile, metrics off",
      reason: "Run 3 ran with metrics off, so it kept no runtime metrics." },
  ];

  test.each(outcomes)("$capture.outcome $capture.reason $interruption: one head word, its Tab count, its reason once in Profile",
    ({ capture, interruption = null, word, count, label, reason }) => {
      const evidence = evidenceUnder(capture, interruption);
      const results = page(evidence, RESULTS);
      const profile = page(evidence, PROFILE);
      for (const markup of [results, profile]) {
        // No outcome changes the Run's state.
        expect(markup).toContain('data-run-state="succeeded"');
        expect(headWord(markup)).toBe(word);
        expect(profileTab(markup)).toEqual({ label, count, quiet: capture.outcome !== "complete" && capture.outcome !== "incomplete" });
      }
      if (reason === null) {
        expect(profile).not.toContain('role="note"');
      } else {
        // The reason is Profile's alone: never on the Results view or in the head.
        expect(profile.split(reason)).toHaveLength(2);
        expect(results).not.toContain(reason);
      }
      // Profile reads the metrics a kept capture holds, and nothing otherwise.
      expect(profile.includes('class="profile-operators"')).toBe(evidence.metrics !== null);
    });

  test("a capture not kept for its budget says what to do once; metrics off offers its SQL with metrics", () => {
    const budget = page(evidenceUnder({ outcome: "notKept", reason: "exceedsBudget", budget: "runMetrics",
      budgetMib: 64, atLeastObservations: 2 }), PROFILE);
    expect(budget.split("Raise Metrics budget for one Run in Settings › Worker").length).toBe(2);
    // The head names metrics off on its SQL line, never as a capture word.
    const off = page(evidenceUnder({ outcome: "notCollected" }), RESULTS);
    expect(off).toContain('<span class="run-page__sql-label-full">SQL · metrics off</span>');
    expect(headWord(off)).toBeNull();
  });
});

describe("a failed or canceled Run that left evidence (#656 scenario 10)", () => {
  test.each(["failed", "canceled"] as const)("a %s Run offers Plan and Profile, and its Results say it has no rows", (state) => {
    const evidence = evidenceUnder({ outcome: "partial" });
    expect(offeredRunAddresses(null, evidence)).toMatchObject({ delivered: true, results: false, profile: true });
    const results = page(evidence, RESULTS, state);
    expect(results).toContain(`data-run-state="${state}"`);
    expect(results).toContain(state === "failed" ? "Run 3 failed, so it has no rows." : "Run 3 was canceled, so it has no rows.");
    expect(results).toContain('aria-label="Results, no rows"');
    expect(results).toContain(`aria-label="Plan, ${mockPlanEvidence.artifacts.length} plan phases"`);
    expect(headWord(results)).toBe("neutral partial metrics");
    if (state === "canceled") {
      expect(results).toContain("Run 3 was canceled.</p>");
      expect(results).not.toContain("It kept no Results.");
    }
    const profile = page(evidence, PROFILE, state);
    expect(profile).toContain(state === "failed" ? "frozen at the failure" : "frozen at the cancel");
    expect(profile).toContain('class="profile-operators"');
    // Its observations are read as a succeeded Run's are, in one table.
    expect(page(evidence, { root: "run", view: "profile", part: "observations" }, state)).toContain('role="grid" aria-label="Metrics"');
  });

  test("the Plan Tab counts the phases the segment holds, as the Plan view does: a phase not kept is no phase missing", () => {
    const executed = mockPlanEvidence.artifacts.find((artifact) => artifact.phase.nativeId === "physical.executed")!;
    const notKept = [{ phase: executed.phase, budget: "planPhases", budgetMib: 16 } as const];
    // Every phase the segment holds arrived: the Tab reads them whole.
    const whole: RunEvidence = runEvidenceFor({ ...mockPlanEvidence, notKept,
      artifacts: mockPlanEvidence.artifacts.filter((artifact) => artifact !== executed) }, null,
    { outcome: "notKept", reason: "exceedsBudget", budget: "runMetrics", budgetMib: 64, atLeastObservations: 9 });
    const kept = page(whole, RESULTS);
    expect(kept).toContain('aria-label="Plan, 3 plan phases"');
    expect(kept).not.toContain("plan phases delivered");
    // Delivery stopped after the first: 1 of the 3 it holds, never 2 of 4.
    const stopped: RunEvidence = { ...whole, interruption: "workerStopped",
      capture: { outcome: "notKept", reason: "deliveryInterrupted" },
      plan: { ...whole.plan, artifacts: whole.plan.artifacts.slice(0, 1) } };
    const markup = page(stopped, RESULTS);
    expect(markup).toContain('aria-label="Plan, 1 of 3 plan phases delivered"');
    expect(markup).toContain('<span class="run-page__tab-count is-off" aria-hidden="true">1 of 3</span>');
  });

  test("a Run whose delivery stopped part way says which phases arrived: 3 of 4", () => {
    const evidence: RunEvidence = {
      ...runEvidenceFor({ ...mockPlanEvidence, artifacts: mockPlanEvidence.artifacts.slice(0, 3) }, null,
        { outcome: "notKept", reason: "deliveryInterrupted" }),
      interruption: "workerStopped",
    };
    const markup = page(evidence, RESULTS);
    expect(markup).toContain('aria-label="Plan, 3 of 4 plan phases delivered"');
    expect(markup).toContain('<span class="run-page__tab-count is-off" aria-hidden="true">3 of 4</span>');
  });
});
