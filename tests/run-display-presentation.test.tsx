import { expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider, messages, interpolate, type MessageKey } from "../src/i18n";
import { runDisplayName } from "../src/workbench/runDisplayName";
import { RunSummaryPage, RunResultsPage, ArrowAccountPage } from "../src/components/run/RunAccountPages";
import { QueryEditor } from "../src/components/query/QueryViews";
import { PlanPane } from "../src/components/plan/PlanPane";
import { PlanComparePane } from "../src/components/plan/PlanComparePane";
import { navigationChoiceLabel } from "../src/workbench/navigationController";
import { createInspectorWorkspaceState } from "../src/workbench/workspaceReducer";
import { projectSessionState } from "../src/workbench/workspaceSelectors";
import { breadcrumbTrail } from "../src/components/workbench/PaneNavigation";
import { completeFormatFrontends } from "./workspaceFixtures";
import { noopSessionActions, sessionQuery } from "./sessionFixtures";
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

test("Plans and Phase Pair headers name the Run, retaining the producer and exact handle", () => {
  const headers = [
    <PlanPane query={run} />,
    <PlanComparePane runId={run.runId} displayName={name} evidence={run.planEvidence} height="fill" onClose={() => {}} />,
  ];
  for (const header of headers) {
    const markup = renderToStaticMarkup(<I18nProvider>{header}</I18nProvider>);
    expect(markup).toContain(`title="${run.runId}"`);
    expect(markup).toContain(name);
    expect(markup).toContain(run.planEvidence.producer.namespace);
    expect(markup).toContain(run.planEvidence.producer.engineVersion);
  }
});

test("page/result/inline-summary titles use the shared name, retaining the exact handle", () => {
  const pages = [
    <RunSummaryPage query={run} onNavigate={() => {}} />,
    <RunResultsPage query={run} />,
    <ArrowAccountPage query={run} />,
  ];
  for (const page of pages) {
    const markup = renderToStaticMarkup(<I18nProvider>{page}</I18nProvider>);
    expect(markup).toContain(`<h1 title="${run.runId}">${name}</h1>`);
  }
  const summary = renderToStaticMarkup(
    <I18nProvider><RunSummaryPage query={run} onNavigate={() => {}} /></I18nProvider>,
  );
  expect(summary).toContain(`<summary>Run handle</summary><code>${run.runId}</code>`);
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
  const state = createInspectorWorkspaceState({ ...mockOverview, sessionId: "source" }, run);
  const tab = Object.values(state.tabs).find((tab) => tab.kind === "run")!;
  if (tab.kind !== "run") throw Error("Missing Run");
  const projected = projectSessionState(state, tab.id)!;
  const label = "Run 1 · SELECT COUNT(*) FROM data";
  const crumbs = breadcrumbTrail({ ...projected, actions: noopSessionActions() }, t, completeFormatFrontends);
  expect(crumbs[0]?.label).toBe(label);
  expect(navigationChoiceLabel(state, {
    index: 0,
    windowId: null,
    target: { kind: "run", tabId: tab.id, sessionId: "source", runId: run.runId, route: { root: "run", page: "summary" } },
  }, t)).toContain(label);
});
