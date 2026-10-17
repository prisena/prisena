import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { ContextMenuProvider, useContextMenu } from "../src/components/overlays/ContextMenu";
import {
  contextMenuHasActions,
  elementContextMenuAnchor,
  isContextMenuKey,
  joinContextMenuGroups,
  keepsNativeContextMenu,
  pointerContextMenuAnchor,
  type ContextMenuAction,
  type ContextMenuEntry,
  type ContextMenuSubmenu,
} from "../src/components/overlays/contextMenuModel";
import {
  activityBarContextMenuEntries,
  panelContextMenuEntries,
  routeBarContextMenuEntries,
  tabBarContextMenuEntries,
  tabContextMenuEntries,
  workbenchTabSource,
} from "../src/components/workbench/workbenchContextMenus";
import { workbenchTabCloseDisabled, workbenchTabRunPending } from "../src/components/workbench/PaneNavigation";
import {
  NO_TEXT_SELECTION_ATTRIBUTE,
  repeatClickReachesPastRegion,
} from "../src/shared/textSelection";
import type { MessageKey } from "../src/i18n";
import { messages as en } from "../src/i18n";
import type {
  InspectionRoute,
  InspectorWorkspaceActions,
  WorkspaceTabBinding,
  RunState,
} from "../src/types";
import { createFormatters } from "../src/format";
import { canBulkCloseTab } from "../src/workbench/runTabActions";
import { mockOverview } from "./documentFixtures";
import { generationJob } from "./generationFixtures";
import { fileTabBinding, runExecution } from "./sessionFixtures";
import {
  createWorkbenchLayout,
  type WorkbenchLayoutState,
  type WorkbenchLayoutTransition,
} from "../src/workbenchLayout";
import { stylesheet as styles } from "./stylesheet";
import { buttonNamed, mountReactDom } from "./reactDomFixture";
import { applyLayout, projectLayout, propertiesInPanelLayout } from "./workbenchLayoutFixtures";

const t = (key: MessageKey, params?: Record<string, string | number>) => (
  en[key].replace(/\{(\w+)\}/g, (match, name: string) => String(params?.[name] ?? match))
);

type FileTab = Extract<WorkspaceTabBinding, { kind: "file" }>;

/** A File Tab whose source is `/warehouse/<tabId>.parquet`. */
function fileTab(tabId: string, sessionId = `session-${tabId}`): FileTab {
  return fileTabBinding(mockOverview, {
    tabId,
    sessionId,
    route: { root: "query" },
    sourceName: `${tabId}.parquet`,
    sourcePath: `/warehouse/${tabId}.parquet`,
    producer: null,
  });
}

function runTab(tabId: string, state: RunState = "succeeded", overrides: Partial<Extract<WorkspaceTabBinding, { kind: "run" }>> = {}): Extract<WorkspaceTabBinding, { kind: "run" }> {
  return {
    ...fileTab(tabId),
    kind: "run",
    pinned: false,
    route: { root: "run", view: "results", part: "rows" },
    runId: "01JQ4Q7B",
    displayOrdinal: 1,
    execution: runExecution({ runId: "01JQ4Q7B", state, durationMs: state === "running" ? null : 10 }),
    producer: null,
    ...overrides,
  };
}

function openingTab(
  tabId: string,
  sourcePath: string | null,
  cancellable = true,
  sourceName: string | null = "orders.parquet",
): WorkspaceTabBinding {
  return {
    tabId,
    kind: "opening",
    openRequestId: `read-${tabId}`,
    target: {
      sourceName,
      sourcePath,
      targetKind: "parquetFile",
      remote: false,
      replay: null,
    },
    attempt: null,
    deadlineSeconds: null,
    heldPhaseUnits: null,
    cancellable,
    failure: null,
    hasError: false,
    closing: false,
  };
}

const labels = (entries: readonly ContextMenuEntry[]) => (
  entries.map((entry) => (entry.kind === "separator" ? "—" : entry.label))
);

function flatten(entries: readonly ContextMenuEntry[]): ContextMenuAction[] {
  return entries.flatMap((entry) => (
    entry.kind === "action" ? [entry] : entry.kind === "submenu" ? flatten(entry.entries) : []
  ));
}

function action(entries: readonly ContextMenuEntry[], id: string): ContextMenuAction {
  const found = flatten(entries).find((entry) => entry.id === id);
  if (!found) throw new Error(`No action ${id} in ${labels(entries).join(", ")}`);
  return found;
}

function submenu(entries: readonly ContextMenuEntry[], id: string): ContextMenuSubmenu {
  const found = entries.find((entry) => entry.kind === "submenu" && entry.id === id);
  if (found?.kind !== "submenu") throw new Error(`No submenu ${id}`);
  return found;
}

function recorder() {
  const calls: string[] = [];
  const actions: Pick<InspectorWorkspaceActions, "closeTab" | "closeRunTabs" | "setRunTabPinned" | "useRunSql" | "moveTab" | "splitTab"> = {
    async closeTab(tabId) { calls.push(`close ${tabId}`); },
    async closeRunTabs(tabIds) { calls.push(`close runs ${tabIds.join(",")}`); },
    setRunTabPinned(tabId, pinned) { calls.push(`${pinned ? "pin" : "unpin"} ${tabId}`); },
    useRunSql(tabId) { calls.push(`use SQL ${tabId}`); },
    moveTab(tabId, targetPaneId, targetIndex) {
      calls.push(`move ${tabId} ${targetPaneId}${targetIndex === undefined ? "" : ` ${targetIndex}`}`);
    },
    splitTab(tabId, targetPaneId, direction) {
      calls.push(`split ${tabId} ${targetPaneId} ${direction}`);
    },
  };
  return { calls, actions };
}

const tabs = [fileTab("a"), fileTab("b"), fileTab("c")];

function tabMenu(over: Partial<Parameters<typeof tabContextMenuEntries>[0]> = {}) {
  const { calls, actions } = recorder();
  const copied: string[] = [];
  const entries = tabContextMenuEntries({
    tab: tabs[1],
    tabs,
    paneId: "pane-1",
    otherPaneId: "pane-2",
    canClose: () => true,
    actions,
    copyText: (text) => copied.push(text),
    number: createFormatters("en").number,
    t,
    ...over,
  });
  return { entries, calls, copied };
}

describe("Context menu model", () => {
  const item = (id: string): ContextMenuAction => ({ kind: "action", id, label: id, run() {} });

  test("joins groups with one separator each and skips the empty ones", () => {
    expect(joinContextMenuGroups([item("a")], [], [item("b"), item("c")], []).map((entry) => (
      entry.kind === "separator" ? "—" : entry.id
    ))).toEqual(["a", "—", "b", "c"]);
    expect(joinContextMenuGroups([], [])).toEqual([]);
  });

  test("tells an empty menu from one with something to run", () => {
    const separator = { kind: "separator" } as const;
    expect(contextMenuHasActions([])).toBe(false);
    expect(contextMenuHasActions([separator])).toBe(false);
    expect(contextMenuHasActions([{ kind: "submenu", id: "s", label: "s", entries: [separator] }])).toBe(false);
    expect(contextMenuHasActions([{ kind: "submenu", id: "s", label: "s", entries: [item("a")] }])).toBe(true);
  });

  test("anchors a pointer menu to upstream's 2px block and a keyboard menu to its element", () => {
    expect(pointerContextMenuAnchor({ clientX: 10, clientY: 20 }))
      .toEqual({ x: 10, y: 20, width: 2, height: 2 });
    const element = {
      getBoundingClientRect: () => ({ left: 5, top: 6, width: 30, height: 24 }),
    } as unknown as Element;
    expect(elementContextMenuAnchor(element)).toEqual({ x: 5, y: 6, width: 30, height: 24 });
  });

  test("hears the keyboard's request the way upstream's lists do", () => {
    expect(isContextMenuKey({ key: "F10", shiftKey: true })).toBe(true);
    expect(isContextMenuKey({ key: "F10", shiftKey: false })).toBe(false);
    expect(isContextMenuKey({ key: "ContextMenu", shiftKey: false })).toBe(true);
    expect(isContextMenuKey({ key: "Enter", shiftKey: true })).toBe(false);
  });

  test("keeps the native menu only for an element that is editable", () => {
    expect(keepsNativeContextMenu(null)).toBe(false);
    expect(keepsNativeContextMenu({} as EventTarget)).toBe(false);
  });

  test("draws nothing until a surface asks", () => {
    expect(renderToStaticMarkup(
      <ContextMenuProvider><button type="button">Open</button></ContextMenuProvider>,
    )).toBe('<button type="button">Open</button>');
  });
});

describe("Tab context menu", () => {
  test("follows upstream's EditorTitleContext groups with Prisena's actions", () => {
    const { entries } = tabMenu();
    expect(labels(entries)).toEqual([
      "Close", "Close Others", "Close to the Right", "Close All",
      "—", "Copy Path", "Copy Name",
      "—", "Split Right", "Split & Move",
    ]);
    expect(labels(submenu(entries, "tab.splitAndMove").entries)).toEqual([
      "Split Up", "Split Down", "Split Left", "Split Right", "—", "Move to Other Column",
    ]);
    expect(flatten(entries).every((entry) => entry.checked === undefined)).toBe(true);
  });

  test("closes the Tabs upstream's commands name and skips the ones the strip would refuse", () => {
    const busy = (tab: WorkspaceTabBinding) => tab.tabId !== "a";
    const others = tabMenu({ canClose: busy });
    action(others.entries, "tab.closeOthers").run();
    expect(others.calls).toEqual(["close c"]);
    const right = tabMenu({ canClose: busy });
    action(right.entries, "tab.closeToTheRight").run();
    expect(right.calls).toEqual(["close c"]);
    const all = tabMenu({ canClose: busy });
    action(all.entries, "tab.closeAll").run();
    expect(all.calls).toEqual(["close b", "close c"]);
    const own = tabMenu({ tab: tabs[0], canClose: busy });
    expect(action(own.entries, "tab.close").enabled).toBe(false);
    const closable = tabMenu();
    action(closable.entries, "tab.close").run();
    expect(closable.calls).toEqual(["close b"]);
  });

  test("a running Run's own Close asks through the strip while every batch close skips it", () => {
    const running = runTab("r", "running");
    const asked: string[] = [];
    const strip = (tab: WorkspaceTabBinding) => !workbenchTabRunPending(tab);
    const own = tabMenu({
      tab: running, tabs: [tabs[0], running], canClose: strip,
      closeOne: { enabled: () => true, close: (tab) => asked.push(tab.tabId) },
    });
    expect(action(own.entries, "tab.close").enabled).toBe(true);
    action(own.entries, "tab.close").run();
    expect(asked).toEqual(["r"]);
    expect(own.calls).toEqual([]);
    const all = tabMenu({ tab: running, tabs: [tabs[0], running], canClose: strip });
    action(all.entries, "tab.closeAll").run();
    expect(all.calls).toEqual(["close a"]);
  });

  test("Run close counts stay in this Pane and Session and leave pending and pinned Runs named", () => {
    const run = (tabId: string, ordinal: number, state: RunState = "succeeded", pinned = false) => runTab(tabId, state, {
      sessionId: "shared", displayOrdinal: ordinal, pinned,
    });
    const first = run("first", 1);
    const own = run("own", 2);
    const pinned = run("pinned", 3, "failed", true);
    const waiting = run("waiting", 4, "queued");
    const failed = run("failed", 5, "failed");
    const canceled = run("canceled", 6, "canceled");
    const foreign = runTab("foreign", "failed", { sessionId: "another", displayOrdinal: 7 });
    const order = [tabs[0], first, own, foreign, pinned, waiting, failed, canceled];
    const menu = tabMenu({ tab: own, tabs: order, canClose: canBulkCloseTab });
    expect(action(menu.entries, "tab.closeOtherRuns").label).toBe("Close Other Run Tabs (3)");
    expect(action(menu.entries, "tab.closeRunsToTheRight").label).toBe("Close Run Tabs to the Right (2)");
    expect(action(menu.entries, "tab.closeFailedCanceledRuns").label).toBe("Close Failed and Canceled Run Tabs (2)");
    expect(action(menu.entries, "tab.closeOtherRuns").description).toBe("Kept open: Run 3, Run 4");
    expect(action(menu.entries, "tab.closeFailedCanceledRuns").description).toBe("Kept open: Run 3");
    action(menu.entries, "tab.closeOtherRuns").run();
    action(menu.entries, "tab.closeRunsToTheRight").run();
    action(menu.entries, "tab.closeFailedCanceledRuns").run();
    expect(menu.calls).toEqual(["close runs first,failed,canceled", "close runs failed,canceled", "close runs failed,canceled"]);
    action(menu.entries, "tab.closeAll").run();
    expect(menu.calls.slice(3)).toEqual(["close a", "close runs first", "close runs own", "close runs foreign", "close runs failed", "close runs canceled"]);
    // The count and the target identities were frozen when the menu opened.
    order.push(run("later", 8));
    action(menu.entries, "tab.closeOtherRuns").run();
    expect(menu.calls.at(-1)).toBe("close runs first,failed,canceled");
  });

  test("Run cleanup commands stay visible and disabled with no targets; SQL and Pin act on this Run", () => {
    const sql = "SELECT 'exact  SQL'\nFROM data";
    const own = runTab("own", "succeeded", { execution: runExecution({ input: { sql, captureProfile: { runtimeMetrics: "off" } } }) });
    const menu = tabMenu({ tab: own, tabs: [own], canClose: canBulkCloseTab });
    for (const id of ["tab.closeOtherRuns", "tab.closeRunsToTheRight", "tab.closeFailedCanceledRuns"]) {
      expect(action(menu.entries, id).label).toContain("(0)");
      expect(action(menu.entries, id).enabled).toBe(false);
    }
    action(menu.entries, "tab.toggleRunPinned").run();
    action(menu.entries, "tab.useRunSql").run();
    action(menu.entries, "tab.copySql").run();
    expect(menu.calls).toEqual(["pin own", "use SQL own"]);
    expect(menu.copied).toEqual([sql]);
    const pinned = tabMenu({ tab: { ...own, pinned: true }, tabs: [{ ...own, pinned: true }], canClose: canBulkCloseTab,
      closeOne: { enabled: () => true, close() {} } });
    expect(action(pinned.entries, "tab.close").enabled).toBe(true);
    expect(action(pinned.entries, "tab.closeAll").enabled).toBe(false);
    expect(action(pinned.entries, "tab.toggleRunPinned").label).toBe("Unpin");
    action(pinned.entries, "tab.toggleRunPinned").run();
    expect(pinned.calls).toEqual(["unpin own"]);
  });

  test("a Run Tab's menu runs close, Run, Pin, SQL, copy, split and window groups in that order", () => {
    const own = runTab("own", "failed", { sessionId: "shared", displayOrdinal: 2 });
    const older = runTab("older", "canceled", { sessionId: "shared", displayOrdinal: 1 });
    const { actions } = recorder();
    const entries = tabContextMenuEntries({
      tab: own, tabs: [tabs[0], older, own], paneId: "pane-1", otherPaneId: "pane-2", canClose: canBulkCloseTab,
      actions: { ...actions, moveTabToNewWindow() {}, moveTabToMainWindow() {} },
      copyText() {}, number: createFormatters("en").number, t,
    });
    expect(labels(entries)).toEqual([
      "Close", "Close Others", "Close to the Right", "Close All",
      "—", "Close Other Run Tabs (1)", "Close Run Tabs to the Right (0)", "Close Failed and Canceled Run Tabs (2)",
      "—", "Pin",
      "—", "Use this SQL", "Copy SQL",
      "—", "Copy Path", "Copy Name",
      "—", "Split Right", "Split & Move",
      "—", "Move into New Window", "Move into Main Window",
    ]);
    // A File Tab's menu gains none of the Run groups.
    expect(labels(tabMenu().entries)).not.toContain("Pin");
  });

  test("a batch item's Kept open words are its accessible description, on a disabled item too", async () => {
    const pinned = runTab("pinned", "failed", { sessionId: "shared", displayOrdinal: 3, pinned: true });
    const own = runTab("own", "succeeded", { sessionId: "shared", displayOrdinal: 4 });
    const { entries } = tabMenu({ tab: own, tabs: [own, pinned], canClose: canBulkCloseTab });
    function Opener() {
      const show = useContextMenu();
      return <button type="button" onClick={() => show({
        anchor: { x: 0, y: 0, width: 2, height: 2 }, entries, label: "own tab actions",
      })}>Open</button>;
    }
    const dom = await mountReactDom(<ContextMenuProvider><Opener /></ContextMenuProvider>);
    try {
      await dom.click(buttonNamed(dom.container, "Open"));
      const items = [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')];
      const item = (label: string) => {
        const found = items.find((candidate) => candidate.textContent === label);
        if (!found) throw new Error(`No menu item ${label} in ${items.map((candidate) => candidate.textContent).join(", ")}`);
        return found;
      };
      const describedBy = (element: HTMLElement) => document.getElementById(element.getAttribute("aria-describedby") ?? "");
      // Pinned Run 3 is the only other Run: the item is disabled at (0) and says why.
      const others = item("Close Other Run Tabs (0)");
      expect(others.getAttribute("aria-disabled")).toBe("true");
      expect(others.title).toBe("Kept open: Run 3");
      expect(describedBy(others)?.textContent).toBe("Kept open: Run 3");
      expect(describedBy(others)?.hidden).toBe(true);
      // The words are the item's description, not part of its name.
      expect(others.textContent).toBe("Close Other Run Tabs (0)");
      expect(describedBy(item("Close All"))?.textContent).toBe("Kept open: Run 3");
      // An item that leaves nothing open has no description.
      expect(item("Close").hasAttribute("aria-describedby")).toBe(false);
      expect(item("Copy SQL").hasAttribute("aria-describedby")).toBe(false);
    } finally { await dom.dispose(); }
  });

  test("disables what a Pane of one Tab cannot do, as upstream's preconditions do", () => {
    const alone = tabMenu({ tab: tabs[0], tabs: [tabs[0]], otherPaneId: null });
    expect(action(alone.entries, "tab.close").enabled).toBe(true);
    expect(action(alone.entries, "tab.closeOthers").enabled).toBe(false);
    expect(action(alone.entries, "tab.closeToTheRight").enabled).toBe(false);
    expect(action(alone.entries, "tab.closeAll").enabled).toBe(true);
    expect(action(alone.entries, "tab.splitRight").enabled).toBe(false);
    expect(action(alone.entries, "tab.split.up").enabled).toBe(false);
    expect(labels(submenu(alone.entries, "tab.splitAndMove").entries)).toEqual([
      "Split Up", "Split Down", "Split Left", "Split Right",
    ]);
    const last = tabMenu({ tab: tabs[2] });
    expect(action(last.entries, "tab.closeToTheRight").enabled).toBe(false);
    expect(action(last.entries, "tab.closeOthers").enabled).toBe(true);
  });

  test("splits by moving the Tab, and moves it to the other column when there is one", () => {
    const menu = tabMenu();
    action(menu.entries, "tab.splitRight").run();
    action(menu.entries, "tab.split.up").run();
    action(menu.entries, "tab.moveToOtherColumn").run();
    expect(menu.calls).toEqual([
      "split b pane-1 right",
      "split b pane-1 up",
      "move b pane-2",
    ]);
  });

  test("copies the source path and offers none for an Open whose source has no path", () => {
    const menu = tabMenu();
    action(menu.entries, "tab.copyPath").run();
    action(menu.entries, "tab.copyName").run();
    expect(menu.copied).toEqual(["/warehouse/b.parquet", "b.parquet"]);
    const pending = openingTab("pending", null, true, null);
    const opening = tabMenu({ tab: pending, tabs: [...tabs, pending] });
    expect(labels(opening.entries)).not.toContain("Copy Path");
    expect(labels(opening.entries)).not.toContain("Copy Name");
  });

  test("reads each Tab kind's own source", () => {
    expect(workbenchTabSource(tabs[0]))
      .toEqual({ path: "/warehouse/a.parquet", name: "a.parquet" });
    expect(workbenchTabSource(openingTab("known", "/incoming/orders.parquet")))
      .toEqual({ path: "/incoming/orders.parquet", name: "orders.parquet" });
    expect(workbenchTabSource(openingTab("pending", null, true, null)))
      .toEqual({ path: null, name: null });
    expect(workbenchTabSource({
      tabId: "gen", kind: "generation", jobId: "job-1",
      snapshot: generationJob("completed"), hasError: false, closing: false,
    })).toEqual({
      path: "/Data/tpch-0.01-20260904-1711",
      name: "tpch-0.01-20260904-1711",
    });
  });

  test("reads the strip's own close rule", () => {
    // A Session's last Tab waits while its Query settles; any other closes.
    expect(workbenchTabCloseDisabled({ ...fileTab("a", "running"), closeHeld: true })).toBe(true);
    expect(workbenchTabCloseDisabled(fileTab("a", "idle"))).toBe(false);
    expect(workbenchTabCloseDisabled({ ...fileTab("a"), closing: true })).toBe(true);
    expect(workbenchTabCloseDisabled(openingTab("o", null, false))).toBe(true);
    expect(workbenchTabCloseDisabled(openingTab("o", null, true))).toBe(false);
    // A running Run's Tab can close: its Close asks first, a batch skips it.
    expect(workbenchTabCloseDisabled(runTab("r", "running"))).toBe(false);
    expect(workbenchTabRunPending(runTab("r", "running"))).toBe(true);
    expect(workbenchTabRunPending(runTab("r"))).toBe(false);
  });
});

describe("Route strip context menu", () => {
  function menu(over: Partial<Parameters<typeof routeBarContextMenuEntries>[0]> = {}) {
    const copied: string[] = [];
    const routes: InspectionRoute[] = [];
    const entries = routeBarContextMenuEntries({
      tab: tabs[0],
      route: { root: "file", file: { kind: "parquetFile", page: { page: "overview" } } },
      onNavigate: (route) => routes.push(route),
      copyText: (text) => copied.push(text),
      t,
      ...over,
    });
    return { entries, copied, routes };
  }

  test("names the source, then the Query root beside the file", () => {
    const { entries, copied, routes } = menu();
    expect(labels(entries)).toEqual(["Copy Path", "Copy Name", "—", "Open Query"]);
    action(entries, "routeBar.copyPath").run();
    action(entries, "routeBar.copyName").run();
    expect(copied).toEqual(["/warehouse/a.parquet", "a.parquet"]);
    action(entries, "routeBar.openQuery").run();
    expect(routes).toEqual([{ root: "query" }]);
  });

  test("will not send a Tab to the Query root it is already on", () => {
    expect(action(menu().entries, "routeBar.openQuery").enabled).toBe(true);
    expect(action(menu({ route: { root: "query" } }).entries, "routeBar.openQuery").enabled)
      .toBe(false);
  });

  test("offers Query only to a Tab that owns a File Route", () => {
    const run = menu({ tab: runTab("r"), route: { root: "run", view: "results", part: "rows" } });
    expect(labels(run.entries)).toEqual(["Copy Path", "Copy Name"]);
    const generation = menu({
      tab: {
        tabId: "gen", kind: "generation", jobId: "job-1",
        snapshot: generationJob("completed"), hasError: false, closing: false,
      },
      route: null,
      onNavigate: null,
    });
    expect(labels(generation.entries)).toEqual(["Copy Path", "Copy Name"]);
    action(generation.entries, "routeBar.copyPath").run();
    expect(generation.copied).toEqual(["/Data/tpch-0.01-20260904-1711"]);
  });

  test("offers nothing for an Open that cannot yet name its source", () => {
    const pending = menu({
      tab: openingTab("pending", null, true, null),
      route: null,
      onNavigate: null,
    });
    expect(pending.entries).toEqual([]);
    expect(contextMenuHasActions(pending.entries)).toBe(false);
  });
});

describe("Route strip text selection", () => {
  const strip = { left: 100, right: 300, top: 50, bottom: 72 };

  test("stops the repeat click that would reach past a marked strip", () => {
    const at = (detail: number, clientX: number, clientY: number) => (
      repeatClickReachesPastRegion({ detail, clientX, clientY }, [strip])
    );
    // The first press still focuses and activates whatever is under it.
    expect(at(1, 200, 60)).toBe(false);
    expect(at(2, 200, 60)).toBe(true);
    expect(at(3, 200, 60)).toBe(true);
    // The strip's own edges are inside it; a pixel past them is not.
    expect(at(2, 100, 50)).toBe(true);
    expect(at(2, 300, 72)).toBe(true);
    expect(at(2, 99, 60)).toBe(false);
    expect(at(2, 200, 73)).toBe(false);
    // Evidence keeps its selection: no marked strip, nothing to prevent.
    expect(repeatClickReachesPastRegion({ detail: 2, clientX: 200, clientY: 60 }, []))
      .toBe(false);
  });

  test("carries the refusal and the guard on one marker", () => {
    expect(NO_TEXT_SELECTION_ATTRIBUTE).toBe("data-no-text-selection");
    expect(styles).toContain("[data-no-text-selection] { -webkit-user-select: none; user-select: none; }");
  });
});

describe("Editor Window Tab commands", () => {
  test("a Tab's menu offers the two single-Tab window moves the window provides", () => {
    const moved: string[] = [];
    const main = tabMenu({ actions: { ...recorder().actions, moveTabToNewWindow: (tabId) => moved.push(`new ${tabId}`) } });
    expect(labels(main.entries).slice(-3)).toEqual(["Split & Move", "—", "Move into New Window"]);
    action(main.entries, "tab.moveToNewWindow").run();
    expect(moved).toEqual(["new b"]);

    const child = tabMenu({ actions: {
      ...recorder().actions,
      moveTabToNewWindow: (tabId) => moved.push(`new ${tabId}`),
      moveTabToMainWindow: (tabId) => moved.push(`main ${tabId}`),
    } });
    expect(labels(child.entries).slice(-2)).toEqual(["Move into New Window", "Move into Main Window"]);
    action(child.entries, "tab.moveToMainWindow").run();
    expect(moved).toEqual(["new b", "main b"]);
    // Moving the whole group belongs to the strip, not to any one Tab.
    expect(labels(child.entries)).not.toContain("Move All Tabs Back to Main Window");
    // A Tab already closing is moved nowhere.
    const closing = tabMenu({
      tab: { ...tabs[1], closing: true },
      actions: { ...recorder().actions, moveTabToNewWindow() {}, moveTabToMainWindow() {} },
    });
    expect(action(closing.entries, "tab.moveToNewWindow").enabled).toBe(false);
    expect(action(closing.entries, "tab.moveToMainWindow").enabled).toBe(false);
  });

  test("the strip's own menu carries the command that moves every Tab back", () => {
    const { actions } = recorder();
    let returned = 0;
    const entries = tabBarContextMenuEntries({
      activeTab: tabs[0], tabs, paneId: "pane-1",
      actions: { ...actions, returnToMainWindow: () => { returned += 1; } }, t,
    });
    expect(labels(entries)).toEqual([
      "Split Up", "Split Down", "Split Left", "Split Right",
      "—", "Move All Tabs Back to Main Window",
    ]);
    action(entries, "tabBar.returnToMainWindow").run();
    expect(returned).toBe(1);
    // An Editor Window whose Pane is momentarily empty still offers the way back.
    expect(labels(tabBarContextMenuEntries({
      activeTab: null, tabs: [], paneId: "pane-1",
      actions: { ...actions, returnToMainWindow: () => { returned += 1; } }, t,
    }))).toEqual(["Move All Tabs Back to Main Window"]);
  });
});

describe("Tab strip context menu", () => {
  test("splits the active Tab in upstream's four directions and offers nothing without one", () => {
    const { calls, actions } = recorder();
    const entries = tabBarContextMenuEntries({
      activeTab: tabs[0], tabs, paneId: "pane-1", actions, t,
    });
    expect(labels(entries)).toEqual(["Split Up", "Split Down", "Split Left", "Split Right"]);
    action(entries, "tabBar.split.down").run();
    expect(calls).toEqual(["split a pane-1 down"]);
    expect(tabBarContextMenuEntries({
      activeTab: null, tabs: [], paneId: "pane-1", actions, t,
    })).toEqual([]);
    const alone = tabBarContextMenuEntries({
      activeTab: tabs[0], tabs: [tabs[0]], paneId: "pane-1", actions, t,
    });
    expect(flatten(alone).every((entry) => entry.enabled === false)).toBe(true);
  });
});

describe("Activity Bar context menu", () => {
  function menu(over: Partial<Parameters<typeof activityBarContextMenuEntries>[0]> = {}) {
    const selected: string[] = [];
    let toggles = 0;
    const entries = activityBarContextMenuEntries({
      activeActivity: "connections",
      explorerVisible: true,
      primarySidebarVisible: true,
      onSelectActivity: (activity) => selected.push(activity),
      onTogglePrimarySidebar: () => { toggles += 1; },
      t,
      ...over,
    });
    return { entries, selected, toggles: () => toggles };
  }

  test("checks the showing Activity and switches on choosing another", () => {
    const { entries, selected } = menu();
    expect(labels(entries)).toEqual([
      "Explorer", "Connections", "Data generator", "—", "Primary Side Bar",
    ]);
    expect(flatten(entries).filter((entry) => entry.checked).map((entry) => entry.id))
      .toEqual(["activityBar.connections", "activityBar.primarySidebar"]);
    action(entries, "activityBar.generator").run();
    expect(selected).toEqual(["generator"]);
  });

  test("counts the Explorer as showing only while its view is", () => {
    const hidden = menu({ activeActivity: "explorer", explorerVisible: false });
    expect(action(hidden.entries, "activityBar.explorer").checked).toBe(false);
    const showing = menu({ activeActivity: "explorer", explorerVisible: true });
    expect(action(showing.entries, "activityBar.explorer").checked).toBe(true);
  });

  test("toggles the Primary Side Bar and reports its requested state", () => {
    const { entries, toggles } = menu({ primarySidebarVisible: false });
    const sidebar = action(entries, "activityBar.primarySidebar");
    expect(sidebar.checked).toBe(false);
    sidebar.run();
    expect(toggles()).toBe(1);
  });
});

describe("Bottom Panel context menu", () => {
  const available = ["workspaceExplorer", "activeTabOutline", "properties", "preview"] as const;

  function menu(state: WorkbenchLayoutState) {
    const projection = projectLayout(state, undefined, available);
    const transitions: WorkbenchLayoutTransition[] = [];
    const entries = panelContextMenuEntries({
      projection,
      views: projection.regions.bottomPanel.views.map(({ id, collapsed }) => ({
        id, label: id, visible: !collapsed,
      })),
      onTransition: (transition) => transitions.push(transition),
      t,
    });
    return { entries, transitions, projection };
  }

  test("lists the Panel's views as toggles, then upstream's Panel title actions", () => {
    const { entries, transitions } = menu(propertiesInPanelLayout());
    expect(labels(entries)).toEqual([
      "properties", "preview", "—", "Panel Position", "Align Panel", "Maximize Panel", "Close Panel",
    ]);
    expect(action(entries, "panel.view.properties").checked).toBe(true);
    action(entries, "panel.view.properties").run();
    action(entries, "panel.toggleMaximized").run();
    action(entries, "panel.close").run();
    expect(transitions).toEqual([
      { type: "view.toggleCollapsed", view: "properties" },
      { type: "panel.toggleMaximized" },
      { type: "region.toggle", region: "bottomPanel" },
    ]);
  });

  test("will not hide the last showing view, as upstream keeps one composite pinned", () => {
    const state = applyLayout(propertiesInPanelLayout(), { type: "view.collapse", view: "preview" });
    const { entries } = menu(state);
    expect(action(entries, "panel.view.preview").checked).toBe(false);
    expect(action(entries, "panel.view.preview").enabled).toBe(true);
    expect(action(entries, "panel.view.properties").checked).toBe(true);
    expect(action(entries, "panel.view.properties").enabled).toBe(false);
  });

  test("checks the current position and alignment and moves through the layout module", () => {
    const { entries, transitions, projection } = menu(createWorkbenchLayout());
    const position = submenu(entries, "panel.position");
    expect(labels(position.entries)).toEqual(["Left", "Right", "Bottom"]);
    expect(flatten(position.entries).filter((entry) => entry.checked).map((entry) => entry.id))
      .toEqual([`panel.position.${projection.panelPosition}`]);
    const align = submenu(entries, "panel.align");
    expect(labels(align.entries)).toEqual(["Left", "Right", "Center", "Justify"]);
    expect(flatten(align.entries).filter((entry) => entry.checked).map((entry) => entry.id))
      .toEqual([`panel.align.${projection.panelAlignment}`]);
    action(entries, "panel.position.left").run();
    action(entries, "panel.align.justify").run();
    expect(transitions).toEqual([
      { type: "panel.move", position: "left" },
      { type: "panel.align", alignment: "justify" },
    ]);
  });

  test("offers Restore once the Panel is maximized", () => {
    const maximized = applyLayout(createWorkbenchLayout(), { type: "panel.toggleMaximized" });
    expect(labels(menu(maximized).entries)).toContain("Restore Panel Size");
    expect(labels(menu(maximized).entries)).not.toContain("Maximize Panel");
  });
});

describe("Context menu stylesheet", () => {
  test("refuses text selection and keeps its anchor out of hit testing", () => {
    // Read through `src/styles.css`'s imports, which is what proves the menu's
    // own sheet is loaded at all. WKWebView still needs the prefixed property.
    expect(styles).toContain(".context-menu { -webkit-user-select: none; }");
    // The anchor stands over the surface that asked for the menu, and must
    // never take the pointer from it.
    expect(styles).toMatch(/\.context-menu-anchor \{[^}]*position: fixed;[^}]*pointer-events: none;/);
  });
});
