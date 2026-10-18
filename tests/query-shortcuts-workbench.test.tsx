import { expect, test } from "bun:test";
import { act } from "react";
import { preloadSqlEditor } from "../src/components/sql-editor/LazyCodeMirrorEditor";
import { sqlEditorKeymap } from "../src/components/sql-editor/SessionCodeMirrorEditor";
import { InspectorWorkbench } from "../src/components/workbench/InspectorWorkbench";
import { FormatFrontendProvider, createCompleteFormatFrontendsForTest, createFixedFormatCapabilityStore } from "../src/formats/frontend";
import { I18nProvider } from "../src/i18n";
import { deliverQueryMenuCommand } from "../src/nativeQueryMenu";
import { ThemeProvider } from "../src/theme";
import type { InspectionRoute, InspectionSessionBinding, InspectorWorkspaceActions, RunRecord } from "../src/types";
import { mockOverview } from "./documentFixtures";
import { idleGeneratorController } from "./generationFixtures";
import { buttonNamed, mountReactDom } from "./reactDomFixture";
import { fileTabBinding, noopWorkspaceActions, runExecution, sessionBinding } from "./sessionFixtures";
import { paneOf } from "./workbenchFixtures";
import { runTabBinding } from "./workspaceFixtures";
import { offeredRunAddresses } from "../src/workbench/runPages";

const store = createFixedFormatCapabilityStore(createCompleteFormatFrontendsForTest());

function workbench(session: InspectionSessionBinding, actions: InspectorWorkspaceActions = noopWorkspaceActions()) {
  const pane = paneOf(session);
  return <I18nProvider><FormatFrontendProvider store={store}><ThemeProvider>
    <InspectorWorkbench panes={[pane]} layout={{ kind: "pane", paneId: pane.id }} activePaneId={pane.id}
      workspaceRoot={null} rootSelectionInFlight={false} runningSessionIds={[]}
      error={null} errorCategory={null} generatorController={idleGeneratorController()} workspaceActions={actions} />
  </ThemeProvider></FormatFrontendProvider></I18nProvider>;
}

function editorPage(calls: string[], query: NonNullable<Parameters<typeof sessionBinding>[0]>["query"] = {}): InspectionSessionBinding {
  const route: InspectionRoute = { root: "query" };
  return sessionBinding({
    route, tab: fileTabBinding(mockOverview, { route }), ui: { queryDraft: "SELECT 1" }, query,
    actions: {
      updateQueryDraft(sql) { calls.push(`draft:${JSON.stringify(sql)}`); },
      async runQuery(sql) { calls.push(`run:${sql}`); },
      async cancelQuery() { calls.push("cancel"); },
    },
  });
}

function key(target: EventTarget, fields: KeyboardEventInit): KeyboardEvent {
  const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...fields });
  target.dispatchEvent(event);
  return event;
}

const RUN_KEY: KeyboardEventInit = { key: "Enter", code: "Enter", keyCode: 13, metaKey: true };

test("the SQL editor binds no ⌘↩ of its own; it keeps its own find", () => {
  expect(sqlEditorKeymap.some((binding) => binding.key === "Mod-Enter" || binding.mac === "Mod-Enter")).toBe(false);
  expect(sqlEditorKeymap.some((binding) => binding.key === "Enter")).toBe(true);
  expect(sqlEditorKeymap.some((binding) => binding.key === "Mod-f")).toBe(true);
});

test("⌘↩ in the SQL editor runs the draft once and inserts no line; Enter still does", async () => {
  await preloadSqlEditor();
  const calls: string[] = [];
  const dom = await mountReactDom(workbench(editorPage(calls)));
  try {
    const content = dom.container.querySelector<HTMLElement>(".cm-content");
    expect(content).not.toBeNull();
    content!.focus();
    let event!: KeyboardEvent;
    await act(async () => { event = key(content!, RUN_KEY); });
    expect(event.defaultPrevented).toBe(true);
    expect(calls).toEqual(["run:SELECT 1"]);
    expect(content!.textContent).toBe("SELECT 1");
    // The same editor still takes Enter as a new line at its caret, so its own
    // keymap does see keys here: had it kept Mod-Enter, ⌘↩ would have been its.
    await act(async () => { key(content!, { key: "Enter", code: "Enter", keyCode: 13 }); });
    expect(calls.at(-1)).toBe('draft:"\\nSELECT 1"');
    expect(calls.filter((call) => call.startsWith("run:"))).toHaveLength(1);
  } finally { await dom.dispose(); }
});

test("Run and Cancel name their keys in their tooltips and aria-keyshortcuts", async () => {
  await preloadSqlEditor();
  const calls: string[] = [];
  const running: RunRecord = {
    runId: "run-4", displayOrdinal: 4, state: "running", tabId: "run-tab", durationMs: null, closedSequence: null,
    input: { sql: "SELECT 1", captureProfile: { runtimeMetrics: "collect" } },
  };
  const dom = await mountReactDom(workbench(editorPage(calls)));
  try {
    const run = dom.container.querySelector<HTMLButtonElement>('[data-data-action="run"]')!;
    expect(run.getAttribute("aria-keyshortcuts")).toBe("Meta+Enter");
    expect(run.title).toBe("Run & Observe (⌘↩)");
    await dom.update(workbench(editorPage(calls, { runs: [running] })));
    const cancel = buttonNamed(dom.container, "Cancel query");
    expect(cancel.getAttribute("aria-keyshortcuts")).toBe("Meta+.");
    expect(cancel.title).toBe("Cancel this Run (⌘.)");
    // The native Query menu reaches the same Cancel through this window.
    await act(async () => { deliverQueryMenuCommand("cancelRun"); });
    expect(calls).toEqual(["cancel"]);
  } finally { await dom.dispose(); }
});

test("⌘. answers the confirmation before closing a running Run's Tab as Escape: the Run keeps running", async () => {
  const calls: string[] = [];
  const route: InspectionRoute = { root: "run", view: "results", part: "rows" };
  const execution = runExecution({ runId: "run-5", displayOrdinal: 5, state: "running", durationMs: null });
  const session: InspectionSessionBinding = {
    ...sessionBinding({
      route, tab: runTabBinding("run-5", { tabId: "run-tab", route, execution, displayOrdinal: 5 }),
      actions: { async cancelQuery() { calls.push("cancel"); } },
    }),
    runAddresses: offeredRunAddresses(null, null),
  };
  const actions = noopWorkspaceActions({
    async closeRunningRunTab(tabId) { calls.push(`close-running:${tabId}`); },
  });
  const dom = await mountReactDom(workbench(session, actions));
  try {
    const page = dom.container.querySelector<HTMLElement>(".run-page")!;
    const cancel = buttonNamed(page, "Cancel query");
    expect(cancel.title).toBe("Cancel this Run (⌘.)");
    await dom.click(dom.container.querySelector<HTMLButtonElement>(".workbench-tab__close")!);
    const dialog = document.querySelector<HTMLDialogElement>("dialog.confirm-dialog")!;
    expect(dialog.open).toBe(true);
    let event!: KeyboardEvent;
    await act(async () => { event = key(document.activeElement ?? document.body, { key: ".", code: "Period", metaKey: true }); });
    expect(event.defaultPrevented).toBe(true);
    expect(dialog.open).toBe(false);
    expect(calls).toEqual([]);
    // With the question answered, ⌘. reaches the Run page's own Run.
    await act(async () => { key(document.body, { key: ".", code: "Period", metaKey: true }); });
    expect(calls).toEqual(["cancel"]);
  } finally { await dom.dispose(); }
});

test("the Run page's evidence Tabs name ⌘1–⌘3 in their tooltips and aria-keyshortcuts", async () => {
  const route: InspectionRoute = { root: "run", view: "results", part: "rows" };
  const { mockQueryRun } = await import("./tabularFixtures");
  const execution = runExecution({ runId: mockQueryRun.runId });
  const session = sessionBinding({ route, tab: runTabBinding(execution.runId, { route, execution }), runSnapshot: mockQueryRun });
  const dom = await mountReactDom(workbench(session));
  try {
    const tabs = [...dom.container.querySelectorAll<HTMLButtonElement>(".run-page__tab")];
    expect(tabs.map((tab) => tab.dataset.runView)).toEqual(["results", "plan", "profile"]);
    expect(tabs.map((tab) => tab.getAttribute("aria-keyshortcuts"))).toEqual(["Meta+1", "Meta+2", "Meta+3"]);
    expect(tabs.map((tab) => tab.title)).toEqual(
      ["⌘1", "⌘2", "⌘3"].map((glyph, index) => `${tabs[index]!.getAttribute("aria-label")} (${glyph})`),
    );
  } finally { await dom.dispose(); }
});
