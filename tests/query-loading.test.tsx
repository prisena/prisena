import { expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider } from "../src/i18n";
import { mockOverview, mockQueryResult } from "../src/mockData";
import { QueryLoadingPage, queryElapsedMillis } from "../src/components/query/QueryLoadingPage";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer as reduce } from "../src/workbench/workspaceReducer";
import { projectInspectionTab } from "../src/workbench/workspaceSelectors";
import type { InspectionTabBinding } from "../src/types";

const progress = { sql: "SELECT * FROM data", startedAtMillis: 1000 };
function initialState() {
  return reduce(createInspectorWorkspaceState(), { type: "session/opened", placement: "current", session: {
    overview: { ...mockOverview, sessionId: "source" }, openedAt: mockOverview.modifiedAt,
    queryDraft: "SELECT count(*) FROM data",
  } });
}
const start = { type: "run/started", sessionId: "source", tabId: "source", execution: progress } as const;
function loadingTab(): Extract<InspectionTabBinding, { kind: "file" }> {
  const state = reduce(initialState(), start);
  const tab = state.tabs.source;
  if (tab.kind !== "file") throw Error("Missing File Tab");
  return projectInspectionTab(tab, state.sessions.source) as Extract<InspectionTabBinding, { kind: "file" }>;
}

test("the loading page leads with status, then the actual SQL, without invented native progress", () => {
  const markup = renderToStaticMarkup(<I18nProvider><QueryLoadingPage tab={loadingTab()} progress={progress} /></I18nProvider>);
  expect(markup).toContain('query-loading-page');
  expect(markup).toContain('aria-busy="true"');
  expect(markup).toContain('role="status"');
  expect(markup.indexOf('aria-label="Statement"')).toBeGreaterThan(0);
  expect(markup.indexOf('aria-label="Query execution status"')).toBeLessThan(markup.indexOf('aria-label="Statement"'));
  expect(markup).toContain(mockOverview.sourceName);
  expect(markup).toContain(mockOverview.sourceRevision);
  expect(markup).toContain('opening-page__activity');
  expect(markup).not.toContain('role="progressbar"');
  expect(markup).not.toContain('Cancel');
  expect(markup).not.toContain('count(*)');
});

test("accepted SQL stays File-Tab-owned across draft edits and Tab moves", () => {
  let state = reduce(initialState(), start);
  const input = state.tabs.source.kind === "file" ? state.tabs.source.queryProgress : undefined;
  expect(input).toEqual(progress);
  expect(input).not.toBe(progress);
  state = reduce(state, { type: "session/set-query-draft", sessionId: "source", sql: "SELECT 123" });
  state = reduce(state, { type: "session/opened", placement: "current", session: {
    overview: { ...mockOverview, sessionId: "other" }, openedAt: mockOverview.modifiedAt,
  } });
  state = reduce(state, { type: "tab/split", tabId: "source", targetPaneId: "pane-1", direction: "right" });
  if (state.tabs.source.kind !== "file" || state.tabs.other.kind !== "file") throw Error("Missing File Tabs");
  expect(state.tabs.source.queryProgress).toBe(input);
  expect(projectInspectionTab(state.tabs.source, state.sessions.source)).toHaveProperty('queryProgress', progress);
  expect(state.tabs.other.queryProgress).toBeUndefined();
  expect(state.sessions.source.queryDraft).toBe("SELECT 123");
});

test("completion removes loading state and creates one immutable Run while failure preserves the older Run", () => {
  const completed = reduce(reduce(initialState(), start), {
    type: "run/succeeded", sessionId: "source", tabId: "source", query: mockQueryResult,
  });
  expect(completed.tabs.source).not.toHaveProperty('queryProgress');
  const run = Object.values(completed.tabs).find(tab => tab.kind === "run");
  if (!run) throw Error("Missing Run");
  expect(run).not.toHaveProperty('queryProgress');
  const running = reduce(completed, start);
  expect(running.tabs[run.id]).toBe(run);
    const failed = reduce(running, { type: "run/failed", sessionId: "source", tabId: "source", error: "Query failed" });
    expect(failed.tabs.source).not.toHaveProperty('queryProgress');
    if (failed.tabs.source.kind !== "file") throw Error("Missing File Tab");
    expect(failed.tabs.source.route).toEqual({ root: "query" });
  expect(failed.tabs[run.id]).toBe(run);
  expect(failed.sessions.source.error).toBe("Query failed");
  expect(failed.sessions.source.latestRun).toBe(mockQueryResult);
});

test("unknown input stays unknown and elapsed time derives from the retained start clock", () => {
  const state = reduce(initialState(), { type: "run/started", sessionId: "source", tabId: "source" });
  if (state.tabs.source.kind !== "file") throw Error("Missing File Tab");
  expect(state.tabs.source.queryProgress).toEqual({ sql: null, startedAtMillis: null });
  expect(queryElapsedMillis(1000, 5000)).toBe(4000);
  expect(queryElapsedMillis(1000, 500)).toBe(0);
  expect(queryElapsedMillis(null, 5000)).toBeNull();
});
