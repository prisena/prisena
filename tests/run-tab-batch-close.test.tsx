import { expect, test } from "bun:test";
import { QueryEditor } from "../src/components/query/QueryViews";
import { tabContextMenuEntries } from "../src/components/workbench/workbenchContextMenus";
import type { ContextMenuAction, ContextMenuEntry } from "../src/components/overlays/contextMenuModel";
import { createFormatters } from "../src/format";
import { I18nProvider, interpolate, messages as en, type MessageKey } from "../src/i18n";
import type { InspectorWorkspaceActions } from "../src/types";
import { closeRunTabsInTurn } from "../src/workbench/closeRunTabs";
import { canBulkCloseTab } from "../src/workbench/runTabActions";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer as reduce } from "../src/workbench/workspaceReducer";
import { findTabPaneId, projectPaneState, projectSessionState } from "../src/workbench/workspaceSelectors";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";
import { mockOverview } from "./documentFixtures";
import { buttonNamed, mountReactDom } from "./reactDomFixture";
import { acceptRun, cancelRun, completeRun, failRun, PLANNING_FAILURE, runTabOf, submitRun } from "./runFixtures";
import { mockQueryRun } from "./tabularFixtures";
import { driveWorkspaceSources } from "./workspaceFixtures";

/*
 * #657 D1 end to end: a batch close is the ordinary Close once per Tab. The
 * menus choose their Tabs when they open; `closeRunTabsInTurn`, the owner's
 * `closeRunTabs`, asks the live Workspace again before each one and closes it
 * through `useWorkspaceSources`' own `closeTab`, which releases the Tab's
 * evidence and leaves its Run Record with no Tab.
 */

const t = (key: MessageKey, params?: Record<string, string | number>) => interpolate(en[key], params);

/** One file with Run 1 succeeded, 2 failed, 3 canceled, 4 succeeded and pinned, 5 queued. */
function workspace(): InspectorWorkspaceState {
  let state = reduce(createInspectorWorkspaceState(), { type: "session/opened", placement: "current", session: {
    overview: { ...mockOverview, sessionId: "source" }, openedAt: mockOverview.modifiedAt, queryDraft: "SELECT 1",
  } });
  state = completeRun(state, "source", { ...mockQueryRun, runId: "run-1" }, { attemptId: "a1" });
  state = acceptRun(submitRun(state, "source", { attemptId: "a2" }), "source", { attemptId: "a2", runId: "run-2" });
  state = failRun(state, "source", PLANNING_FAILURE, { attemptId: "a2" });
  state = acceptRun(submitRun(state, "source", { attemptId: "a3" }), "source", { attemptId: "a3", runId: "run-3" });
  state = cancelRun(state, "source", { attemptId: "a3" });
  state = completeRun(state, "source", { ...mockQueryRun, runId: "run-4" }, { attemptId: "a4" });
  state = reduce(state, { type: "tab/set-run-pinned", tabId: runTabOf(state, "run-4")!.id, pinned: true });
  return acceptRun(submitRun(state, "source", { attemptId: "a5" }), "source", { attemptId: "a5", runId: "run-5" });
}

const tabIdOf = (state: InspectorWorkspaceState, runId: string) => runTabOf(state, runId)!.id;

/** Each Run's state and whether its Tab is still open, in acceptance order. */
function records(state: InspectorWorkspaceState) {
  return state.sessions.source!.runs.map((record) => `${record.runId} ${record.state} ${record.tabId === null ? "closed" : "open"}`);
}

function editor(query: ReturnType<typeof projectSessionState> & object, close: (ids: readonly string[]) => Promise<void>) {
  return <I18nProvider><QueryEditor sessionId="source" sql="SELECT 1" query={query.query}
    completion={{ fields: [], tables: [] }} onSqlChange={() => {}} onRun={async () => {}}
    onCloseRunTabs={close} /></I18nProvider>;
}

function flatten(entries: readonly ContextMenuEntry[]): ContextMenuAction[] {
  return entries.flatMap((entry) => (
    entry.kind === "action" ? [entry] : entry.kind === "submenu" ? flatten(entry.entries) : []
  ));
}

function menuAction(entries: readonly ContextMenuEntry[], id: string): ContextMenuAction {
  const found = flatten(entries).find((entry) => entry.id === id);
  if (!found) throw new Error(`No action ${id}`);
  return found;
}

test("the Runs menu's batch close rechecks each Tab live, closes it the ordinary way and keeps every record", async () => {
  const h = driveWorkspaceSources(workspace());
  const first = tabIdOf(h.state(), "run-1");
  let closing: Promise<void> = Promise.resolve();
  const close = (ids: readonly string[]) => (closing = closeRunTabsInTurn(ids, { read: h.state, closeTab: h.actions.closeTab }));
  const dom = await mountReactDom(editor(projectSessionState(h.state(), "source")!, close));
  try {
    await dom.click(buttonNamed(dom.container, "Runs (5)"));
    const closeAll = buttonNamed(document, "Close All Run Tabs (3)");
    expect(closeAll.title).toBe("Kept open: Run 4, Run 5");
    // The reader pins Run 1 from its own Tab while the menu is open: the menu
    // still offers it, and the owner's live check keeps it.
    h.dispatch({ type: "tab/set-run-pinned", tabId: first, pinned: true });
    await dom.click(closeAll);
    await closing;
  } finally { await dom.dispose(); }
  const after = h.state();
  expect(records(after)).toEqual([
    "run-1 succeeded open", "run-2 failed closed", "run-3 canceled closed", "run-4 succeeded open", "run-5 queued open",
  ]);
  expect(after.tabs[first]).toMatchObject({ kind: "run", pinned: true });
  // Ordinary closes: the File Tab and the Session stay, the queued Run still runs.
  expect(after.tabs.source).toMatchObject({ kind: "file" });
  expect(after.sessions.source?.inFlight?.runId).toBe("run-5");
  expect(after.panes[findTabPaneId(after, "source")!].tabIds).toEqual([
    "source", first, tabIdOf(after, "run-4"), tabIdOf(after, "run-5"),
  ]);
});

test("a Run Tab menu's Run group and its Pane-wide batches reach the same live recheck and ordinary close", async () => {
  const h = driveWorkspaceSources(workspace());
  const paneId = findTabPaneId(h.state(), "source")!;
  const pending: Promise<void>[] = [];
  const actions: Pick<InspectorWorkspaceActions, "closeTab" | "closeRunTabs" | "setRunTabPinned" | "useRunSql" | "moveTab" | "splitTab"> = {
    closeTab: (tabId) => h.actions.closeTab(tabId),
    closeRunTabs(tabIds) {
      const closed = closeRunTabsInTurn(tabIds, { read: h.state, closeTab: h.actions.closeTab });
      pending.push(closed);
      return closed;
    },
    setRunTabPinned: (tabId, pinned) => { h.dispatch({ type: "tab/set-run-pinned", tabId, pinned }); },
    useRunSql() {}, moveTab() {}, splitTab() {},
  };
  const menuFor = (runId: string) => {
    const pane = projectPaneState(h.state(), paneId)!;
    return tabContextMenuEntries({
      tab: pane.tabs.find((tab) => tab.tabId === tabIdOf(h.state(), runId))!, tabs: pane.tabs, paneId, otherPaneId: null,
      canClose: canBulkCloseTab, actions, copyText() {}, number: createFormatters("en").number, t,
    });
  };

  const failedCanceled = menuAction(menuFor("run-1"), "tab.closeFailedCanceledRuns");
  expect(failedCanceled.label).toBe("Close Failed and Canceled Run Tabs (2)");
  // Run 3 is pinned after the menu opened; only Run 2 closes.
  h.dispatch({ type: "tab/set-run-pinned", tabId: tabIdOf(h.state(), "run-3"), pinned: true });
  failedCanceled.run();
  await Promise.all(pending);
  expect(records(h.state())).toEqual([
    "run-1 succeeded open", "run-2 failed closed", "run-3 canceled open", "run-4 succeeded open", "run-5 queued open",
  ]);

  // Close to the Right from Run 1 goes through the same path for each Run.
  const toTheRight = menuAction(menuFor("run-1"), "tab.closeToTheRight");
  expect(toTheRight.description).toBe("Kept open: Run 3, Run 4, Run 5");
  h.dispatch({ type: "tab/set-run-pinned", tabId: tabIdOf(h.state(), "run-3"), pinned: false });
  toTheRight.run();
  await Promise.all(pending);
  // The menu chose no Run 3 when it opened, so unpinning it since does not add it.
  expect(records(h.state())).toEqual([
    "run-1 succeeded open", "run-2 failed closed", "run-3 canceled open", "run-4 succeeded open", "run-5 queued open",
  ]);
  const others = menuAction(menuFor("run-3"), "tab.closeOtherRuns");
  expect(others.label).toBe("Close Other Run Tabs (1)");
  others.run();
  await Promise.all(pending);
  expect(records(h.state())).toEqual([
    "run-1 succeeded closed", "run-2 failed closed", "run-3 canceled open", "run-4 succeeded open", "run-5 queued open",
  ]);
});

test("a Run Tab's menu and the Runs menu name the same Kept open Runs for the same Session", async () => {
  let state = workspace();
  state = reduce(state, { type: "tab/set-run-pinned", tabId: tabIdOf(state, "run-2"), pinned: true });
  const paneId = findTabPaneId(state, "source")!;
  const pane = projectPaneState(state, paneId)!;
  const anchor = pane.tabs.find((tab) => tab.tabId === tabIdOf(state, "run-1"))!;
  const entries = tabContextMenuEntries({
    tab: anchor, tabs: pane.tabs, paneId, otherPaneId: null, canClose: canBulkCloseTab,
    actions: { async closeTab() {}, async closeRunTabs() {}, setRunTabPinned() {}, useRunSql() {}, moveTab() {}, splitTab() {} },
    copyText() {}, number: createFormatters("en").number, t,
  });
  const dom = await mountReactDom(editor(projectSessionState(state, "source")!, async () => {}));
  try {
    await dom.click(buttonNamed(dom.container, "Runs (5)"));
    // Every Run Tab of this file is in this one Pane, so the two scopes agree.
    const failedCanceled = menuAction(entries, "tab.closeFailedCanceledRuns");
    expect(failedCanceled.description).toBe("Kept open: Run 2");
    expect(buttonNamed(document, "Close Failed and Canceled Run Tabs (1)").title).toBe(failedCanceled.description!);
    expect(failedCanceled.label).toBe("Close Failed and Canceled Run Tabs (1)");
    // Close All in the Pane and Close All Run Tabs leave the same Runs.
    expect(menuAction(entries, "tab.closeAll").description).toBe("Kept open: Run 2, Run 4, Run 5");
    expect(buttonNamed(document, "Close All Run Tabs (2)").title).toBe("Kept open: Run 2, Run 4, Run 5");
  } finally { await dom.dispose(); }
});
