import { describe, expect, test } from "bun:test";
import { Window } from "happy-dom";
import { inspectionPanelId } from "../src/components/workbench/PaneNavigation";
import {
  RUN_VIEW_SEARCH_ATTRIBUTE,
  installQueryCommandInput,
  runViewSearchField,
} from "../src/components/workbench/queryCommandInput";
import { dismissWorkbenchOverlay, workbenchOverlay, workbenchOverlayOpen } from "../src/components/workbench/workbenchOverlays";
import { createCompleteFormatFrontendsForTest } from "../src/formats/frontend";
import type { InspectionRoute, InspectionSessionBinding, RunRecord } from "../src/types";
import { mockOverview } from "./documentFixtures";
import { fileTabBinding, noopSessionActions, runExecution, sessionBinding } from "./sessionFixtures";
import { mockQueryRun } from "./tabularFixtures";
import { runTabBinding } from "./workspaceFixtures";
import { offeredRunAddresses } from "../src/workbench/runPages";

const complete = createCompleteFormatFrontendsForTest();

const pendingRun: RunRecord = {
  runId: "run-1", displayOrdinal: 1, state: "running", tabId: "run-tab", durationMs: null, closedSequence: null,
  input: { sql: "SELECT * FROM data", captureProfile: { runtimeMetrics: "collect" } },
};

/** The calls one window's Tab receives, each Session action and each navigation. */
function recordingActions(calls: string[]) {
  return noopSessionActions({
    async runQuery(sql) { calls.push(`run:${sql}`); },
    async cancelQuery() { calls.push("cancel"); },
    editSql() { calls.push("edit"); },
    useRunSql(runId) { calls.push(`use:${runId}`); },
  });
}

function editorPage(calls: string[], overrides: Parameters<typeof sessionBinding>[0] = {}): InspectionSessionBinding {
  const route: InspectionRoute = { root: "query" };
  return {
    ...sessionBinding({ route, tab: fileTabBinding(mockOverview, { route }), ui: { queryDraft: "SELECT 2" }, ...overrides }),
    actions: recordingActions(calls),
  };
}

function runPage(calls: string[], execution = runExecution(), tabId = "run-tab"): InspectionSessionBinding {
  const route: InspectionRoute = { root: "run", view: "results", part: "rows" };
  const succeeded = execution.state === "succeeded";
  return {
    ...sessionBinding({
      route,
      tab: runTabBinding(execution.runId, { tabId, route, execution }),
      runSnapshot: succeeded ? mockQueryRun : null,
    }),
    runAddresses: offeredRunAddresses(succeeded ? mockQueryRun : null, succeeded ? mockQueryRun.evidence : null),
    actions: recordingActions(calls),
  };
}

/**
 * One window: its document, its Query input and the keys a reader presses in
 * it. Navigations are recorded beside the Tab's own actions.
 */
function windowWith(initial: InspectionSessionBinding | null, calls: string[] = []) {
  const browser = new Window({ url: "http://localhost/" });
  const document = browser.document as unknown as Document;
  let session = initial;
  const input = installQueryCommandInput(document, () => ({
    session,
    openReadersBusy: false,
    formatCapabilities: complete,
    selectRunView(tabId, view) { calls.push(`view:${tabId}:${view}`); return true; },
  }));
  const press = (fields: Record<string, unknown>, target: EventTarget = document.body, handled = false) => {
    const event = new browser.KeyboardEvent("keydown", {
      bubbles: true, cancelable: true, key: "", code: "", ...fields,
    }) as unknown as KeyboardEvent;
    if (handled) event.preventDefault();
    target.dispatchEvent(event);
    return event;
  };
  const panel = (tabId: string) => {
    const element = document.createElement("div");
    element.id = inspectionPanelId(tabId);
    document.body.append(element);
    return element;
  };
  return {
    browser, document, input, press, panel, calls,
    show(next: InspectionSessionBinding | null) { session = next; },
    dispose() { input.dispose(); void browser.happyDOM.close(); },
  };
}

const RUN = { key: "Enter", code: "Enter", metaKey: true };
const CANCEL = { key: ".", code: "Period", metaKey: true };

describe("the window's Query keys", () => {
  test("⌘↩ runs the editor page's draft once and keeps its default from the native menu", () => {
    const calls: string[] = [];
    const w = windowWith(editorPage(calls));
    try {
      expect(w.press(RUN).defaultPrevented).toBe(true);
      expect(calls).toEqual(["run:SELECT 2"]);
    } finally { w.dispose(); }
  });

  test("⌘↩ does nothing on a Run page or while the Session's Run waits or runs, still keeping its default", () => {
    const calls: string[] = [];
    const w = windowWith(runPage(calls));
    try {
      expect(w.press(RUN).defaultPrevented).toBe(true);
      w.show(editorPage(calls, { query: { runs: [pendingRun] } }));
      expect(w.press(RUN).defaultPrevented).toBe(true);
      expect(calls).toEqual([]);
    } finally { w.dispose(); }
  });

  test("⌘. cancels the editor page's Current Run, or a Run page's own Run, and nothing elsewhere", () => {
    const calls: string[] = [];
    const w = windowWith(editorPage(calls, { query: { runs: [pendingRun] } }));
    try {
      expect(w.press(CANCEL).defaultPrevented).toBe(true);
      w.show(runPage(calls, runExecution({ state: "queued", durationMs: null })));
      w.press(CANCEL);
      w.show(runPage(calls, runExecution({ state: "running", durationMs: null, cancelRequested: true })));
      w.press(CANCEL);
      w.show(runPage(calls));
      w.press(CANCEL);
      w.show(editorPage(calls));
      w.press(CANCEL);
      expect(calls).toEqual(["cancel", "cancel"]);
    } finally { w.dispose(); }
  });

  test("⌘1–⌘3 show a delivered Run's Results, Plan and Profile; none act elsewhere", () => {
    const calls: string[] = [];
    const w = windowWith(runPage(calls), calls);
    try {
      w.press({ key: "1", code: "Digit1", metaKey: true });
      w.press({ key: "2", code: "Digit2", metaKey: true });
      expect(w.press({ key: "3", code: "Digit3", metaKey: true }).defaultPrevented).toBe(true);
      w.show(runPage(calls, runExecution({ state: "running", durationMs: null })));
      expect(w.press({ key: "1", code: "Digit1", metaKey: true }).defaultPrevented).toBe(true);
      w.show(editorPage(calls));
      w.press({ key: "2", code: "Digit2", metaKey: true });
      expect(calls).toEqual(["view:run-tab:results", "view:run-tab:plan", "view:run-tab:profile"]);
    } finally { w.dispose(); }
  });

  test("every key yields to the IME's composition and to a component that handled it", () => {
    const calls: string[] = [];
    const w = windowWith(editorPage(calls, { query: { runs: [pendingRun] } }));
    try {
      expect(w.press({ ...CANCEL, isComposing: true }).defaultPrevented).toBe(false);
      expect(w.press({ ...CANCEL, keyCode: 229 }).defaultPrevented).toBe(false);
      w.document.dispatchEvent(new w.browser.Event("compositionstart") as unknown as Event);
      expect(w.press(CANCEL).defaultPrevented).toBe(false);
      w.document.dispatchEvent(new w.browser.Event("compositionend") as unknown as Event);
      w.press(CANCEL, w.document.body, true);
      expect(calls).toEqual([]);
      w.press(CANCEL);
      expect(calls).toEqual(["cancel"]);
    } finally { w.dispose(); }
  });

  test("an open popover takes the keys: ⌘. closes it as Escape and ⌘↩ runs nothing behind it", () => {
    const calls: string[] = [];
    const w = windowWith(editorPage(calls, { query: { runs: [pendingRun] } }));
    try {
      const popover = w.document.createElement("div");
      popover.setAttribute("role", "dialog");
      const field = w.document.createElement("button");
      popover.append(field);
      w.document.body.append(popover);
      // A Radix layer answers Escape on its document, in the capture phase.
      w.document.addEventListener("keydown", (event) => {
        if (event.key === "Escape") { event.preventDefault(); popover.remove(); calls.push("escape"); }
      }, true);
      field.focus();
      expect(w.press(RUN, field).defaultPrevented).toBe(true);
      expect(calls).toEqual([]);
      expect(w.press(CANCEL, field).defaultPrevented).toBe(true);
      expect(calls).toEqual(["escape"]);
      expect(workbenchOverlayOpen(w.document)).toBe(false);
      // With the popover gone, the next ⌘. reaches the Run.
      w.press(CANCEL);
      expect(calls).toEqual(["escape", "cancel"]);
    } finally { w.dispose(); }
  });

  /**
   * A SQL editor as CodeMirror draws one with its completion list open: the
   * list a listbox in the completion tooltip, inside the editor, laid out at
   * `top` (happy-dom lays nothing out); Escape at the editor's content closes it.
   */
  function editorWithList(w: ReturnType<typeof windowWith>, top = 120) {
    const editor = w.document.createElement("div");
    editor.className = "cm-editor";
    const content = w.document.createElement("div");
    content.className = "cm-content";
    content.contentEditable = "true";
    const outside = w.document.createElement("button");
    w.document.body.append(editor, outside);
    editor.append(content);
    const open = () => {
      const tooltip = w.document.createElement("div");
      tooltip.className = "cm-tooltip cm-tooltip-autocomplete";
      tooltip.getBoundingClientRect = () => ({
        top, left: 40, bottom: top + 160, right: 340, width: 300, height: 160, x: 40, y: top, toJSON: () => ({}),
      }) as DOMRect;
      const list = w.document.createElement("ul");
      list.setAttribute("role", "listbox");
      tooltip.append(list);
      editor.append(tooltip);
    };
    content.addEventListener("keydown", (event) => {
      const tooltip = editor.querySelector(".cm-tooltip-autocomplete");
      if (event.key === "Escape" && tooltip) { event.preventDefault(); tooltip.remove(); w.calls.push("escape"); }
    });
    open();
    content.focus();
    return { content, outside, open };
  }

  test("the SQL editor's open completion list takes the keys; a listbox that is part of a page does not", () => {
    const calls: string[] = [];
    const w = windowWith(editorPage(calls), calls);
    try {
      // A Profile strip and the Command Center's results are listboxes of their page.
      const strip = w.document.createElement("div");
      strip.setAttribute("role", "listbox");
      w.document.body.append(strip);
      expect(workbenchOverlay(w.document)).toBeNull();
      const { content, open } = editorWithList(w);
      expect(workbenchOverlay(w.document)).toBe("completionList");
      expect(workbenchOverlayOpen(w.document)).toBe(true);
      // The first ⌘↩ closes the list as Escape does and runs nothing; the next runs.
      expect(w.press(RUN, content).defaultPrevented).toBe(true);
      expect(calls).toEqual(["escape"]);
      expect(workbenchOverlay(w.document)).toBeNull();
      w.press(RUN, content);
      expect(calls).toEqual(["escape", "run:SELECT 2"]);
      // ⌘. closes it as Escape too, and ⌘1 does nothing behind it.
      open();
      expect(w.press({ key: "1", code: "Digit1", metaKey: true }, content).defaultPrevented).toBe(true);
      expect(w.press(CANCEL, content).defaultPrevented).toBe(true);
      expect(calls).toEqual(["escape", "run:SELECT 2", "escape"]);
    } finally { w.dispose(); }
  });

  test("the Query menu's Run closes the completion list first, then runs, as ⌘↩ does", () => {
    const calls: string[] = [];
    const w = windowWith(editorPage(calls), calls);
    try {
      editorWithList(w);
      w.input.menuCommand("run");
      expect(calls).toEqual(["escape"]);
      w.input.menuCommand("run");
      expect(calls).toEqual(["escape", "run:SELECT 2"]);
    } finally { w.dispose(); }
  });

  test("the list's Escape goes to its own editor, wherever the focus is", () => {
    const calls: string[] = [];
    const w = windowWith(editorPage(calls), calls);
    try {
      const { outside } = editorWithList(w);
      outside.focus();
      expect(w.press(RUN, outside).defaultPrevented).toBe(true);
      expect(calls).toEqual(["escape"]);
      expect(workbenchOverlay(w.document)).toBeNull();
    } finally { w.dispose(); }
  });

  test("a completion list parked off screen takes no key: ⌘↩ runs and ⌘. cancels the Run at once", () => {
    const calls: string[] = [];
    // With the caret scrolled out of view, CodeMirror keeps the list open at top -10000px.
    const w = windowWith(editorPage(calls), calls);
    try {
      const { content } = editorWithList(w, -10_000);
      expect(workbenchOverlay(w.document)).toBeNull();
      expect(w.press(RUN, content).defaultPrevented).toBe(true);
      expect(calls).toEqual(["run:SELECT 2"]);
      w.show(editorPage(calls, { query: { runs: [pendingRun] } }));
      w.press(CANCEL, content);
      expect(calls).toEqual(["run:SELECT 2", "cancel"]);
    } finally { w.dispose(); }
  });

  test("a dialog, menu or popover is above the completion list: ⌘↩ closes neither and ⌘. closes the surface", () => {
    const calls: string[] = [];
    const w = windowWith(editorPage(calls), calls);
    try {
      editorWithList(w);
      const menu = w.document.createElement("div");
      menu.setAttribute("role", "menu");
      const item = w.document.createElement("button");
      menu.append(item);
      w.document.body.append(menu);
      w.document.addEventListener("keydown", (event) => {
        if (event.key === "Escape" && menu.isConnected) { menu.remove(); calls.push("menu"); }
      }, true);
      item.focus();
      expect(workbenchOverlay(w.document)).toBe("surface");
      expect(w.press(RUN, item).defaultPrevented).toBe(true);
      expect(calls).toEqual([]);
      w.press(CANCEL, item);
      expect(calls).toEqual(["menu"]);
      expect(workbenchOverlay(w.document)).toBe("completionList");
    } finally { w.dispose(); }
  });

  test("Settings is not a modal block, and hidden or closed surfaces are not open", () => {
    const calls: string[] = [];
    const w = windowWith(editorPage(calls));
    try {
      const settings = w.document.createElement("section");
      settings.setAttribute("role", "dialog");
      settings.setAttribute("aria-modal", "false");
      const closedMenu = w.document.createElement("div");
      closedMenu.setAttribute("role", "menu");
      closedMenu.setAttribute("data-state", "closed");
      const closedDialog = w.document.createElement("dialog");
      closedDialog.setAttribute("role", "alertdialog");
      w.document.body.append(settings, closedMenu, closedDialog);
      expect(workbenchOverlayOpen(w.document)).toBe(false);
      expect(dismissWorkbenchOverlay(w.document)).toBe(false);
      w.press(RUN);
      expect(calls).toEqual(["run:SELECT 2"]);
    } finally { w.dispose(); }
  });

  test("⌘F and / focus the current Run view's own search; / types itself in a field", () => {
    const calls: string[] = [];
    const w = windowWith(runPage(calls));
    try {
      const panel = w.panel("run-tab");
      const search = w.document.createElement("input");
      search.type = "search";
      search.setAttribute(RUN_VIEW_SEARCH_ATTRIBUTE, "");
      const note = w.document.createElement("input");
      note.type = "text";
      panel.append(note, search);
      expect(w.press({ key: "f", code: "KeyF", metaKey: true }).defaultPrevented).toBe(true);
      expect(w.document.activeElement).toBe(search);
      note.focus();
      expect(w.press({ key: "/", code: "Slash" }, note).defaultPrevented).toBe(false);
      expect(w.document.activeElement).toBe(note);
      w.document.body.focus();
      note.blur();
      expect(w.press({ key: "/", code: "Slash" }).defaultPrevented).toBe(true);
      expect(w.document.activeElement).toBe(search);
      // A view that already handled its own / or ⌘F keeps it.
      note.focus();
      expect(w.press({ key: "f", code: "KeyF", metaKey: true }, note, true).defaultPrevented).toBe(true);
      expect(w.document.activeElement).toBe(note);
      expect(calls).toEqual([]);
    } finally { w.dispose(); }
  });

  test("⌘F does nothing where the active Tab has no view search, leaving the key alone", () => {
    const calls: string[] = [];
    const w = windowWith(editorPage(calls));
    try {
      const search = w.document.createElement("input");
      search.setAttribute(RUN_VIEW_SEARCH_ATTRIBUTE, "");
      w.panel("tab-1").append(search);
      expect(w.press({ key: "f", code: "KeyF", metaKey: true }).defaultPrevented).toBe(false);
      expect(w.document.activeElement).not.toBe(search);
      w.show(runPage(calls));
      expect(w.press({ key: "f", code: "KeyF", metaKey: true }).defaultPrevented).toBe(false);
    } finally { w.dispose(); }
  });

  test("of two views' searches on one page, the one around the focus wins", () => {
    const w = windowWith(runPage([]));
    try {
      const panel = w.panel("run-tab");
      const sides = ["left", "right"].map((side) => {
        const module = w.document.createElement("section");
        const search = w.document.createElement("input");
        search.setAttribute(RUN_VIEW_SEARCH_ATTRIBUTE, "");
        search.name = side;
        const tree = w.document.createElement("div");
        tree.tabIndex = 0;
        module.append(search, tree);
        panel.append(module);
        return { search, tree };
      });
      const page = runPage([]);
      expect(runViewSearchField(w.document, page)).toBe(sides[0].search);
      sides[1].tree.focus();
      expect(runViewSearchField(w.document, page)).toBe(sides[1].search);
    } finally { w.dispose(); }
  });
});

describe("one owner per key", () => {
  test("a key acts once in its own window and never in another window's Tab (D3)", () => {
    const mainCalls: string[] = [];
    const editorCalls: string[] = [];
    const main = windowWith(editorPage(mainCalls));
    const editor = windowWith(editorPage(editorCalls, { ui: { queryDraft: "SELECT 'editor window'" } }));
    try {
      editor.press(RUN);
      expect(editorCalls).toEqual(["run:SELECT 'editor window'"]);
      expect(mainCalls).toEqual([]);
    } finally { main.dispose(); editor.dispose(); }
  });

  test("a menu command acts once, by the key's rules, and is not repeated by the window's keys", () => {
    const calls: string[] = [];
    const w = windowWith(editorPage(calls, { query: { runs: [pendingRun] } }));
    try {
      w.input.menuCommand("cancelRun");
      w.input.menuCommand("run");
      expect(calls).toEqual(["cancel"]);
      const popover = w.document.createElement("div");
      popover.setAttribute("role", "menu");
      w.document.body.append(popover);
      w.document.addEventListener("keydown", (event) => {
        if (event.key === "Escape") { popover.remove(); calls.push("escape"); }
      }, true);
      w.input.menuCommand("cancelRun");
      expect(calls).toEqual(["cancel", "escape"]);
    } finally { w.dispose(); }
  });

  test("a menu command waits out the IME's composition, as the key it stands for does", () => {
    const calls: string[] = [];
    const w = windowWith(editorPage(calls));
    try {
      w.document.dispatchEvent(new w.browser.Event("compositionstart") as unknown as Event);
      w.input.menuCommand("run");
      expect(calls).toEqual([]);
      w.document.dispatchEvent(new w.browser.Event("compositionend") as unknown as Event);
      w.input.menuCommand("run");
      expect(calls).toEqual(["run:SELECT 2"]);
    } finally { w.dispose(); }
  });

  test("an uninstalled window takes no key", () => {
    const calls: string[] = [];
    const w = windowWith(editorPage(calls));
    w.input.dispose();
    try {
      expect(w.press(RUN).defaultPrevented).toBe(false);
      expect(calls).toEqual([]);
    } finally { w.dispose(); }
  });
});
