import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { ContextMenuProvider } from "../src/components/overlays/ContextMenu";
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
import { workbenchTabCloseDisabled } from "../src/components/workbench/PaneNavigation";
import {
  NO_TEXT_SELECTION_ATTRIBUTE,
  repeatClickReachesPastRegion,
} from "../src/shared/textSelection";
import type { MessageKey } from "../src/i18n";
import { en } from "../src/i18n/en";
import type {
  InspectionRoute,
  InspectorWorkspaceActions,
  WorkspaceTabBinding,
} from "../src/types";
import { generationJob } from "./generationFixtures";
import {
  createWorkbenchLayout,
  projectWorkbenchLayout,
  transitionWorkbenchLayout,
  type WorkbenchLayoutState,
  type WorkbenchLayoutTransition,
} from "../src/workbenchLayout";
import { stylesheet as styles } from "./stylesheet";

const t = (key: MessageKey, params?: Record<string, string | number>) => (
  en[key].replace(/\{(\w+)\}/g, (match, name: string) => String(params?.[name] ?? match))
);

type FileTab = Extract<WorkspaceTabBinding, { kind: "file" }>;

function fileTab(tabId: string, sessionId = `session-${tabId}`): FileTab {
  return {
    tabId,
    kind: "file",
    route: { root: "query" },
    sessionId,
    targetKind: "parquetFile",
    sourceName: `${tabId}.parquet`,
    sourcePath: `/warehouse/${tabId}.parquet`,
    sourceRevision: "rev-1",
    fileSize: 4096,
    modifiedAt: "2026-09-01T08:00:00Z",
    openedAt: "2026-09-09T08:00:00Z",
    duplicateOrdinal: 1,
    presentation: { state: "live" as const },
    resourceReport: "notReported" as const,
    producer: null,
    hasError: false,
    closing: false,
  };
}

function runTab(tabId: string): WorkspaceTabBinding {
  return {
    ...fileTab(tabId),
    kind: "run",
    route: { root: "run", page: "summary" },
    runId: "01JQ4Q7B",
    producer: null,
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
  const actions: Pick<InspectorWorkspaceActions, "closeTab" | "moveTab" | "splitTab"> = {
    async closeTab(tabId) { calls.push(`close ${tabId}`); },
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
    expect(workbenchTabCloseDisabled(fileTab("a", "running"), ["running"])).toBe(true);
    expect(workbenchTabCloseDisabled(fileTab("a", "idle"), ["running"])).toBe(false);
    expect(workbenchTabCloseDisabled({ ...fileTab("a"), closing: true }, [])).toBe(true);
    expect(workbenchTabCloseDisabled(openingTab("o", null, false), [])).toBe(true);
    expect(workbenchTabCloseDisabled(openingTab("o", null, true), [])).toBe(false);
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
    const run = menu({ tab: runTab("r"), route: { root: "run", page: "summary" } });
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
    // The strip keeps its own geometry rule; the marker adds the refusal.
    expect(styles).toContain(
      ".session-navigation { min-width: 0; height: 22px; background: var(--surface-workbench); }",
    );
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
  const available = ["workspaceExplorer", "activeTabOutline", "evidence", "preview"] as const;

  function apply(state: WorkbenchLayoutState, transition: WorkbenchLayoutTransition) {
    const outcome = transitionWorkbenchLayout(state, transition);
    if (!outcome.ok) throw new Error(`rejected ${transition.type}`);
    return outcome.state;
  }

  function menu(state: WorkbenchLayoutState) {
    const projected = projectWorkbenchLayout(state, { width: 1440, height: 920 }, [...available]);
    if (!projected.ok) throw new Error("expected projection to succeed");
    const transitions: WorkbenchLayoutTransition[] = [];
    const entries = panelContextMenuEntries({
      projection: projected.projection,
      views: projected.projection.regions.bottomPanel.views.map(({ id, collapsed }) => ({
        id, label: id, visible: !collapsed,
      })),
      onTransition: (transition) => transitions.push(transition),
      t,
    });
    return { entries, transitions, projection: projected.projection };
  }

  test("lists the Panel's views as toggles, then upstream's Panel title actions", () => {
    const { entries, transitions } = menu(createWorkbenchLayout());
    expect(labels(entries)).toEqual([
      "evidence", "preview", "—", "Panel Position", "Align Panel", "Maximize Panel", "Close Panel",
    ]);
    expect(action(entries, "panel.view.evidence").checked).toBe(true);
    action(entries, "panel.view.evidence").run();
    action(entries, "panel.toggleMaximized").run();
    action(entries, "panel.close").run();
    expect(transitions).toEqual([
      { type: "view.toggleCollapsed", view: "evidence" },
      { type: "panel.toggleMaximized" },
      { type: "region.toggle", region: "bottomPanel" },
    ]);
  });

  test("will not hide the last showing view, as upstream keeps one composite pinned", () => {
    const state = apply(createWorkbenchLayout(), { type: "view.collapse", view: "preview" });
    const { entries } = menu(state);
    expect(action(entries, "panel.view.preview").checked).toBe(false);
    expect(action(entries, "panel.view.preview").enabled).toBe(true);
    expect(action(entries, "panel.view.evidence").checked).toBe(true);
    expect(action(entries, "panel.view.evidence").enabled).toBe(false);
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
    const maximized = apply(createWorkbenchLayout(), { type: "panel.toggleMaximized" });
    expect(labels(menu(maximized).entries)).toContain("Restore Panel Size");
    expect(labels(menu(maximized).entries)).not.toContain("Maximize Panel");
  });
});

describe("Context menu stylesheet", () => {
  const darkTheme = styles.match(/:root\s*\{([^}]*)\}/)?.[1] ?? "";
  const lightTheme = styles.match(/\[data-theme="light"\]\s*\{([^}]*)\}/)?.[1] ?? "";

  test("is imported with the other transient Action-plane surfaces", async () => {
    const manifest = await Bun.file(new URL("../src/styles.css", import.meta.url)).text();
    expect(manifest).toMatch(
      /@import "\.\/styles\/quick-input\.css";\n@import "\.\/styles\/context-menu\.css";/,
    );
  });

  test("keeps upstream's menu geometry", () => {
    expect(styles).toContain(".context-menu { -webkit-user-select: none; }");
    expect(styles).toMatch(
      /\.context-menu \{[^}]*z-index: 1300;[^}]*min-width: 160px;[^}]*padding: 4px 0;[^}]*border-radius: var\(--radius-outer\);[^}]*font-size: 13px;/,
    );
    expect(styles).toMatch(
      /\.context-menu__item \{[^}]*height: 24px;[^}]*margin: 0 4px;[^}]*border-radius: var\(--radius-inner\);/,
    );
    expect(styles).toMatch(/\.context-menu__label \{[^}]*padding: 0 2em;/);
    expect(styles).toMatch(/\.context-menu__check \{[^}]*width: 2em;/);
    expect(styles).toMatch(/\.context-menu__separator \{[^}]*height: 1px;[^}]*margin: 5px 0;/);
    expect(styles).toMatch(/\.context-menu-anchor \{[^}]*position: fixed;[^}]*pointer-events: none;/);
    expect(styles).toContain(".context-menu__item:focus-visible { outline: 1px solid var(--menu-selection-border); outline-offset: -1px; }");
  });

  test("reads the 2026 themes' menu colours in both themes", () => {
    expect(darkTheme).toContain("--menu-fg: #bfbfbf;");
    expect(darkTheme).toContain("--menu-selection-bg: rgba(57, 148, 188, .15);");
    expect(darkTheme).toContain("--menu-selection-border: #3994bc;");
    expect(darkTheme).toContain("--menu-separator: #2a2b2c;");
    expect(darkTheme).toContain("--menu-disabled-fg: #555555;");
    expect(lightTheme).toContain("--menu-fg: #202020;");
    expect(lightTheme).toContain("--menu-selection-bg: rgba(0, 105, 204, .1);");
    expect(lightTheme).toContain("--menu-selection-border: #0069cc;");
    expect(lightTheme).toContain("--menu-separator: #eeeef1;");
    expect(lightTheme).toContain("--menu-disabled-fg: #bbbbbb;");
    for (const theme of [darkTheme, lightTheme]) {
      expect(theme).toContain("--shadow-menu: 0 0 12px rgba(0, 0, 0, .14);");
    }
    expect(styles).toMatch(/\.context-menu \{[^}]*background: var\(--surface-action\);/);
  });
});
