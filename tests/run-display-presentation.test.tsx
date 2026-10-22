import { expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider, messages, interpolate, type MessageKey } from "../src/i18n";
import { runDisplayName } from "../src/workbench/runDisplayName";
import { RunPage } from "../src/components/run/RunPage";
import { QueryEditor } from "../src/components/query/QueryViews";
import { PlanPane } from "../src/components/plan/PlanPane";
import { PlanComparePane } from "../src/components/plan/PlanComparePane";
import { navigationChoiceLabel } from "../src/workbench/navigationController";
import { createInspectorWorkspaceState } from "../src/workbench/workspaceReducer";
import { projectSessionState } from "../src/workbench/workspaceSelectors";
import { breadcrumbTrail } from "../src/components/workbench/PaneNavigation";
import { completeFormatFrontends } from "./workspaceFixtures";
import { noopSessionActions, runExecution, sessionBinding, sessionQuery } from "./sessionFixtures";
import { runTabBinding } from "./workspaceFixtures";
import { mockQueryRun } from "./tabularFixtures";
import { mockOverview } from "./documentFixtures";

const t = (key: MessageKey, values?: Record<string, string | number>) => interpolate(messages[key], values);
const run = {
  ...mockQueryRun,
  runId: "exact-handle-987",
  displayOrdinal: 3,
  sql: " SELECT\n COUNT(*)   FROM data ",
};
const name = "Run 3 · SELECT COUNT(*) FROM data";

test("SQL excerpts collapse whitespace, bound Unicode and leave the SQL untouched", () => {
  const sql = "SELECT " + "🍊".repeat(70);
  const original = { ...run, sql };
  const label = runDisplayName(original, t);
  expect(label.endsWith("…")).toBe(true);
  expect(Array.from(label.split(" · ")[1]!)).toHaveLength(64);
  expect(label).not.toContain("�");
  expect(original.sql).toBe(sql);
});

test("Run ordinal presentation uses the i18n number formatter", () => {
  expect(runDisplayName({ ...run, displayOrdinal: 1000 }, t)).toBe("Run 1,000 · SELECT COUNT(*) FROM data");
});

test("the Plan view keeps its producer and exact handle; the Phase Pair header names the Run", () => {
  // The Run page names the Run; its Plan view states where the plan came from.
  const producer = run.evidence.plan.producer!;
  const plan = renderToStaticMarkup(<I18nProvider><PlanPane runId={run.runId} evidence={run.evidence} /></I18nProvider>);
  expect(plan).toContain(`${producer.namespace} ${producer.engineVersion} · ${run.runId}`);
  expect(plan).not.toContain(name);
  const pair = renderToStaticMarkup(<I18nProvider>
    <PlanComparePane runId={run.runId} displayName={name} evidence={run.evidence} height="fill" onClose={() => {}} />
  </I18nProvider>);
  expect(pair).toContain(`title="${run.runId}"`);
  expect(pair).toContain(name);
  expect(pair).toContain(producer.namespace);
  expect(pair).toContain(producer.engineVersion);
});

test("the Run page names the Run by its number, retaining the exact handle in its hover", () => {
  const execution = runExecution({ runId: run.runId, displayOrdinal: 3 });
  const page = renderToStaticMarkup(<I18nProvider>
    <RunPage session={sessionBinding({ tab: runTabBinding(run.runId, { execution, displayOrdinal: 3 }), runSnapshot: run })}
      execution={execution} route={{ root: "run", view: "results", part: "rows" }} onNavigate={() => {}} onSelectView={() => {}} />
  </I18nProvider>);
  expect(page).toContain(`<h2 class="run-page__title" title="${run.runId}">Run 3</h2>`);
  // The editor page's run line goes by the Run's number alone; its Tab and
  // pages carry the full name.
  const inline = renderToStaticMarkup(
    <I18nProvider>
      <QueryEditor
        sessionId="source" sql="SELECT 1"
        query={sessionQuery({ runs: [{ runId: run.runId, displayOrdinal: 1, state: "succeeded", durationMs: 1,
          tabId: "run-tab", closedSequence: null, input: { sql: run.sql, captureProfile: { runtimeMetrics: "collect" } } }] })}
        completion={{ fields: [], tables: [] }} onSqlChange={() => {}} onRun={async () => {}}
      />
    </I18nProvider>,
  );
  expect(inline).toMatch(/<strong(?:\s[^>]*)?>Run 1<\/strong>/);
});

test("breadcrumb and navigation labels project the owner's admitted name", () => {
  const state = createInspectorWorkspaceState({ ...mockOverview, sessionId: "source" }, run, [], "2026-10-22T00:00:00.000Z");
  const tab = Object.values(state.tabs).find((tab) => tab.kind === "run")!;
  if (tab.kind !== "run") throw Error("Missing Run");
  const projected = projectSessionState(state, tab.id)!;
  const label = "Run 1 · SELECT COUNT(*) FROM data";
  const crumbs = breadcrumbTrail({ ...projected, actions: noopSessionActions() }, t, completeFormatFrontends);
  expect(crumbs[0]?.label).toBe(label);
  expect(navigationChoiceLabel(state, {
    index: 0,
    windowId: null,
    target: { kind: "run", tabId: tab.id, sessionId: "source", runId: run.runId, route: { root: "run", view: "results", part: "rows" } },
  }, t)).toContain(label);
});
