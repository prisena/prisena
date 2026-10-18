import { expect, test } from "bun:test";
import { completionStatus, startCompletion } from "@codemirror/autocomplete";
import { EditorView } from "@codemirror/view";
import { act } from "react";
import { preloadSqlEditor } from "../src/components/sql-editor/LazyCodeMirrorEditor";
import { sqlEditorKeymap } from "../src/components/sql-editor/SessionCodeMirrorEditor";
import { InspectorWorkbench } from "../src/components/workbench/InspectorWorkbench";
import { FormatFrontendProvider, createCompleteFormatFrontendsForTest, createFixedFormatCapabilityStore } from "../src/formats/frontend";
import type { QueryMenuCommand } from "../src/generated/wire/types";
import { I18nProvider } from "../src/i18n";
import { deliverQueryMenuCommand } from "../src/nativeQueryMenu";
import { ThemeProvider } from "../src/theme";
import type { InspectionRoute, InspectionSessionBinding, InspectorWorkspaceActions, RunRecord, WorkbenchNavigation } from "../src/types";
import { queryMenuEnabled } from "../src/workbench/queryCommands";
import { mockOverview } from "./documentFixtures";
import { idleGeneratorController } from "./generationFixtures";
import { buttonNamed, mountReactDom } from "./reactDomFixture";
import { fileTabBinding, noopWorkspaceActions, runExecution, sessionBinding } from "./sessionFixtures";
import { paneOf } from "./workbenchFixtures";
import { runTabBinding } from "./workspaceFixtures";
import { offeredRunAddresses } from "../src/workbench/runPages";

const store = createFixedFormatCapabilityStore(createCompleteFormatFrontendsForTest());

function workbench(
  session: InspectionSessionBinding,
  actions: InspectorWorkspaceActions = noopWorkspaceActions(),
  navigation?: WorkbenchNavigation,
) {
  const pane = paneOf(session);
  return <I18nProvider><FormatFrontendProvider store={store}><ThemeProvider>
    <InspectorWorkbench navigation={navigation} panes={[pane]} layout={{ kind: "pane", paneId: pane.id }} activePaneId={pane.id}
      workspaceRoot={null} rootSelectionInFlight={false} runningSessionIds={[]}
      error={null} errorCategory={null} generatorController={idleGeneratorController()} workspaceActions={actions} />
  </ThemeProvider></FormatFrontendProvider></I18nProvider>;
}

function editorPage(
  calls: string[],
  query: NonNullable<Parameters<typeof sessionBinding>[0]>["query"] = {},
  queryDraft = "SELECT 1",
): InspectionSessionBinding {
  const route: InspectionRoute = { root: "query" };
  return sessionBinding({
    route, tab: fileTabBinding(mockOverview, { route }), ui: { queryDraft }, query,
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

const until = async (done: () => boolean) => {
  for (let wait = 0; wait < 80 && !done(); wait += 1) await new Promise((resolve) => setTimeout(resolve, 25));
};

/**
 * Lays the open list's tooltip out at `top`, as CodeMirror places it in a
 * browser: under the caret, or parked at top -10000px with the caret out of
 * view. happy-dom lays nothing out.
 */
function placeList(container: ParentNode, top = 120) {
  const tooltip = container.querySelector<HTMLElement>(".cm-tooltip-autocomplete")!;
  tooltip.getBoundingClientRect = () => ({
    top, left: 40, bottom: top + 160, right: 340, width: 300, height: 160, x: 40, y: top, toJSON: () => ({}),
  }) as DOMRect;
}

/** Opens the SQL editor's completion list at the end of its draft and waits for it to be drawn. */
async function openCompletion(content: HTMLElement, top = 120): Promise<EditorView> {
  const view = EditorView.findFromDOM(content)!;
  await act(async () => {
    view.dispatch({ selection: { anchor: view.state.doc.length } });
    startCompletion(view);
    await until(() => completionStatus(view.state) === "active");
  });
  placeList(content.ownerDocument, top);
  return view;
}

/** Types at the caret as a reader does, a character at a time, and lets the completion sources answer. */
async function type(content: HTMLElement, text: string): Promise<EditorView> {
  const view = EditorView.findFromDOM(content)!;
  for (const character of text) {
    await act(async () => {
      const at = view.state.selection.main.head;
      view.dispatch({ changes: { from: at, insert: character }, selection: { anchor: at + 1 }, userEvent: "input.type" });
    });
  }
  await act(async () => { await until(() => completionStatus(view.state) !== "pending"); });
  if (completionStatus(view.state) === "active") placeList(content.ownerDocument);
  return view;
}

/** A Query menu entry chosen as the native menu offers it: never one the window's active Tab greys (D2). */
async function chooseFromQueryMenu(command: QueryMenuCommand, session: InspectionSessionBinding) {
  expect(queryMenuEnabled({ session, openReadersBusy: false }, createCompleteFormatFrontendsForTest())).toContain(command);
  await act(async () => { deliverQueryMenuCommand(command); });
}

const running: RunRecord = {
  runId: "run-4", displayOrdinal: 4, state: "running", tabId: "run-tab", durationMs: null, closedSequence: null,
  input: { sql: "SELECT 1", captureProfile: { runtimeMetrics: "collect" } },
};

test("with the completion list open, the first ⌘↩ closes it and the next runs; no line is inserted", async () => {
  await preloadSqlEditor();
  const calls: string[] = [];
  const dom = await mountReactDom(workbench(editorPage(calls, {}, "SELECT d")));
  try {
    const content = dom.container.querySelector<HTMLElement>(".cm-content")!;
    content.focus();
    const view = await openCompletion(content);
    expect(completionStatus(view.state)).toBe("active");
    expect(dom.container.querySelector('.cm-tooltip-autocomplete [role="listbox"]')).not.toBeNull();
    let event!: KeyboardEvent;
    await act(async () => { event = key(content, RUN_KEY); });
    // The list has the key: it closes, nothing runs behind it and no line is inserted.
    expect(event.defaultPrevented).toBe(true);
    expect(calls).toEqual([]);
    expect(view.state.doc.toString()).toBe("SELECT d");
    expect(completionStatus(view.state)).toBeNull();
    expect(dom.container.querySelector(".cm-tooltip-autocomplete")).toBeNull();
    // With the list closed, ⌘↩ runs the draft as typed.
    await act(async () => { event = key(content, RUN_KEY); });
    expect(event.defaultPrevented).toBe(true);
    expect(calls).toEqual(["run:SELECT d"]);
    expect(view.state.doc.toString()).toBe("SELECT d");
    // ⌘. closes it as Escape does, and cancels nothing.
    await openCompletion(content);
    await act(async () => { event = key(content, { key: ".", code: "Period", metaKey: true }); });
    expect(event.defaultPrevented).toBe(true);
    expect(completionStatus(view.state)).toBeNull();
    expect(calls).toEqual(["run:SELECT d"]);
  } finally { await dom.dispose(); }
});

test("the Query menu's Run closes an open completion list first, then runs, as ⌘↩ does", async () => {
  await preloadSqlEditor();
  const calls: string[] = [];
  const page = editorPage(calls, {}, "SELECT d");
  const dom = await mountReactDom(workbench(page));
  try {
    const content = dom.container.querySelector<HTMLElement>(".cm-content")!;
    content.focus();
    const view = await openCompletion(content);
    await chooseFromQueryMenu("run", page);
    expect(completionStatus(view.state)).toBeNull();
    expect(calls).toEqual([]);
    await chooseFromQueryMenu("run", page);
    expect(calls).toEqual(["run:SELECT d"]);
  } finally { await dom.dispose(); }
});

test("while a Run runs, the Query menu's Cancel Run closes an open completion list first, as ⌘. does", async () => {
  await preloadSqlEditor();
  const calls: string[] = [];
  const page = editorPage(calls, { runs: [running] }, "SELECT d");
  const dom = await mountReactDom(workbench(page));
  try {
    const content = dom.container.querySelector<HTMLElement>(".cm-content")!;
    content.focus();
    const view = await openCompletion(content);
    await chooseFromQueryMenu("cancelRun", page);
    expect(completionStatus(view.state)).toBeNull();
    expect(calls).toEqual([]);
    await chooseFromQueryMenu("cancelRun", page);
    expect(calls).toEqual(["cancel"]);
  } finally { await dom.dispose(); }
});

test("a word typed out in full leaves no list open, so ⌘↩ runs at once; a half-typed one keeps its list", async () => {
  await preloadSqlEditor();
  const calls: string[] = [];
  const dom = await mountReactDom(workbench(editorPage(calls, {}, "")));
  // The page shows the draft as its Session holds it, as the reducer would after each edit.
  const typed = async (text: string) => {
    const content = dom.container.querySelector<HTMLElement>(".cm-content")!;
    const view = await type(content, text);
    await dom.update(workbench(editorPage(calls, {}, view.state.doc.toString())));
    return view;
  };
  const runs = () => calls.filter((call) => call.startsWith("run:"));
  try {
    const content = dom.container.querySelector<HTMLElement>(".cm-content")!;
    content.focus();
    // `d` keeps its list, so the first ⌘↩ only closes it: `SELECT d` is not run by that press.
    let view = await typed("SELECT d");
    expect(completionStatus(view.state)).toBe("active");
    await act(async () => { key(content, RUN_KEY); });
    expect(runs()).toEqual([]);
    expect(completionStatus(view.state)).toBeNull();
    // Typed on to its end, `data` offers neither the table nor the keyword, nor any
    // name merely holding its letters: no list stays open, and ⌘↩ runs at once.
    await act(async () => { view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: "" } }); });
    view = await typed("SELECT * FROM d");
    expect(completionStatus(view.state)).toBe("active");
    const options = [...dom.container.querySelectorAll(".cm-completionLabel")].map((label) => label.textContent);
    expect(options).toContain("data");
    expect(options).toContain("DATA");
    view = await typed("ata");
    expect(view.state.doc.toString()).toBe("SELECT * FROM data");
    expect(completionStatus(view.state)).toBeNull();
    expect(dom.container.querySelector(".cm-tooltip-autocomplete")).toBeNull();
    await act(async () => { key(content, RUN_KEY); });
    expect(runs()).toEqual(["run:SELECT * FROM data"]);
    // A keyword that goes on — DESC, DESCRIBE — keeps its list for one more ⌘↩.
    view = await typed(" ORDER BY trip_id");
    expect(completionStatus(view.state)).toBeNull();
    view = await typed(" DESC");
    expect([...dom.container.querySelectorAll(".cm-completionLabel")].map((label) => label.textContent))
      .toEqual(["DESCRIBE", "DESCRIPTOR"]);
    await act(async () => { key(content, RUN_KEY); });
    expect(runs()).toHaveLength(1);
    await act(async () => { key(content, RUN_KEY); });
    expect(runs()).toEqual(["run:SELECT * FROM data", "run:SELECT * FROM data ORDER BY trip_id DESC"]);
  } finally { await dom.dispose(); }
});

test("Back and Forward keep working with the completion list open, by keys and side buttons", async () => {
  await preloadSqlEditor();
  const calls: string[] = [];
  // The window's history has somewhere to go either way.
  const navigation: WorkbenchNavigation = {
    backLabel: "prisena-demo.parquet · Overview", forwardLabel: "prisena-demo.parquet · Schema",
    navigate(direction, source) { calls.push(`${direction}:${source}`); },
    currentIntent: () => 0, focus: null,
  };
  const dom = await mountReactDom(workbench(editorPage(calls, {}, "SELECT d"), noopWorkspaceActions(), navigation));
  try {
    const content = dom.container.querySelector<HTMLElement>(".cm-content")!;
    content.focus();
    const view = await openCompletion(content);
    let event!: KeyboardEvent;
    await act(async () => { event = key(content, { key: "-", code: "Minus", keyCode: 189, ctrlKey: true }); });
    expect(event.defaultPrevented).toBe(true);
    await act(async () => { key(content, { key: "_", code: "Minus", keyCode: 189, ctrlKey: true, shiftKey: true }); });
    await act(async () => {
      for (const type of ["pointerdown", "mousedown", "mouseup", "auxclick"]) {
        content.dispatchEvent(new MouseEvent(type, { button: 3, bubbles: true, cancelable: true }));
      }
    });
    expect(calls).toEqual(["back:keyboard", "forward:keyboard", "back:pointer"]);
    // They leave the list as it was; nothing ran.
    expect(completionStatus(view.state)).toBe("active");
  } finally { await dom.dispose(); }
});

test("a completion list parked off screen takes no key: ⌘↩ runs, and ⌘. cancels a running Run at once", async () => {
  await preloadSqlEditor();
  const calls: string[] = [];
  const dom = await mountReactDom(workbench(editorPage(calls, {}, "SELECT d")));
  try {
    const content = dom.container.querySelector<HTMLElement>(".cm-content")!;
    content.focus();
    // With the caret scrolled out of view, CodeMirror keeps the list open but parks it at top -10000px.
    const view = await openCompletion(content, -10_000);
    await act(async () => { key(content, RUN_KEY); });
    expect(calls).toEqual(["run:SELECT d"]);
    await dom.update(workbench(editorPage(calls, { runs: [running] }, "SELECT d")));
    if (completionStatus(view.state) !== "active") await openCompletion(content, -10_000);
    placeList(dom.container, -10_000);
    await act(async () => { key(content, { key: ".", code: "Period", metaKey: true }); });
    expect(calls).toEqual(["run:SELECT d", "cancel"]);
    expect(completionStatus(view.state)).toBe("active");
  } finally { await dom.dispose(); }
});

test("an editor put away and drawn again keeps its draft, never an open completion list", async () => {
  await preloadSqlEditor();
  const calls: string[] = [];
  const dom = await mountReactDom(workbench(editorPage(calls, {}, "SELECT d")));
  try {
    const content = dom.container.querySelector<HTMLElement>(".cm-content")!;
    content.focus();
    await openCompletion(content);
    // Back, say, with the list open: the page goes, and later comes back.
    const route: InspectionRoute = { root: "revision" };
    await dom.update(workbench(sessionBinding({ route, tab: fileTabBinding(mockOverview, { route }), ui: { queryDraft: "SELECT d" } })));
    expect(dom.container.querySelector(".cm-content")).toBeNull();
    await dom.update(workbench(editorPage(calls, {}, "SELECT d")));
    const again = EditorView.findFromDOM(dom.container.querySelector<HTMLElement>(".cm-content")!)!;
    expect(again.state.doc.toString()).toBe("SELECT d");
    expect(completionStatus(again.state)).toBeNull();
    expect(dom.container.querySelector(".cm-tooltip-autocomplete")).toBeNull();
  } finally { await dom.dispose(); }
});

test("Run and Cancel name their keys in their tooltips and aria-keyshortcuts", async () => {
  await preloadSqlEditor();
  const calls: string[] = [];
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
