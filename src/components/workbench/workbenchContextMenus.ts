import type { MessageKey } from "../../i18n";
import type {
  InspectionRoute,
  InspectorWorkspaceActions,
  PaneId,
  WorkspaceSplitDirection,
  WorkspaceTabBinding,
} from "../../types";
import type {
  WorkbenchLayoutProjection,
  WorkbenchLayoutTransition,
  WorkbenchPanelAlignment,
  WorkbenchPanelPosition,
  WorkbenchViewId,
} from "../../workbenchLayout";
import {
  joinContextMenuGroups,
  type ContextMenuAction,
  type ContextMenuEntry,
} from "../overlays/contextMenuModel";
import type { WorkbenchActivity } from "./ActivityBar";
import { BUILD_GENERATOR, BUILD_QUERY } from "../../buildSelection";
import { runTabCloseTargets } from "../../workbench/runTabActions";
import { runTabsKeptTitle } from "../run/runTabMenuPresentation";

/**
 * What the Shell's context menus offer.
 *
 * Each builder below is one of upstream's menu registrations read against
 * what Prisena can actually do: `MenuId.EditorTitleContext` for a Tab,
 * `EditorTabsBarContext` for the strip beside the Tabs, the composite bar's
 * menu for the Activity Bar and the Panel title's menu for the Bottom Panel
 * (`editor.contribution.ts`, `compositeBar.ts`, `activitybarPart.ts`,
 * `panelPart.ts`). Upstream's groups and their order are kept; an item whose
 * action Prisena does not own — Keep Open, Reveal in Finder, a new
 * Window — is left out rather than drawn dead, and one that exists only in
 * some states is disabled the way upstream's preconditions disable it.
 *
 * The builders are pure: they take the state they read and the actions they
 * run, and return entries, so a test can open every menu without a DOM.
 */
type Translate = (key: MessageKey, params?: Record<string, string | number>) => string;

const SPLIT_DIRECTIONS: readonly WorkspaceSplitDirection[] = ["up", "down", "left", "right"];

const SPLIT_LABEL: Record<WorkspaceSplitDirection, MessageKey> = {
  up: "contextMenu.splitUp",
  down: "contextMenu.splitDown",
  left: "contextMenu.splitLeft",
  right: "contextMenu.splitRight",
};

export interface TabContextMenuInput {
  readonly tab: WorkspaceTabBinding;
  /** The Pane's Tabs in strip order; `tab` is one of them. */
  readonly tabs: readonly WorkspaceTabBinding[];
  readonly paneId: PaneId;
  readonly otherPaneId: PaneId | null;
  /** The strip's own rule for which Tabs a batch close may close right now. */
  readonly canClose: (tab: WorkspaceTabBinding) => boolean;
  /**
   * This one Tab's own Close and whether it is offered: a queued or running
   * Run's Tab asks before it cancels the Run. Defaults to the plain close of
   * `canClose` Tabs.
   */
  readonly closeOne?: {
    readonly enabled: (tab: WorkspaceTabBinding) => boolean;
    readonly close: (tab: WorkspaceTabBinding) => void;
  };
  readonly actions: Pick<InspectorWorkspaceActions, "closeTab" | "closeRunTabs" | "setRunTabPinned" | "useRunSql" | "moveTab" | "splitTab" | "moveTabToNewWindow" | "moveTabToMainWindow">;
  readonly copyText: (text: string) => void;
  readonly number: (value: number) => string;
  readonly t: Translate;
}

/**
 * A Tab's menu: upstream's `1_close` group, the file `1_cutcopypaste` group,
 * then `5_split` — a top-level Split Right and the Split & Move submenu.
 *
 * Every split here moves the Tab, as the strip's own split button and a
 * drag to a Pane edge do (ADR-0096's `splitTab`); upstream's Split copies the
 * editor, which Prisena has no counterpart for. A Pane's last Tab cannot
 * split away from it, so those items are disabled rather than absent, as
 * upstream disables Close Others in a group of one.
 */
export function tabContextMenuEntries({
  tab,
  tabs,
  paneId,
  otherPaneId,
  canClose,
  closeOne,
  actions,
  copyText,
  number,
  t,
}: TabContextMenuInput): ContextMenuEntry[] {
  const index = tabs.findIndex((candidate) => candidate.tabId === tab.tabId);
  const others = tabs.filter((candidate) => candidate.tabId !== tab.tabId);
  const toTheRight = index === -1 ? [] : tabs.slice(index + 1);
  // Upstream closes the whole set at once; each close reads the Workspace as
  // it stands when it starts, so none of them waits on another.
  const closeEach = (targets: readonly WorkspaceTabBinding[]) => {
    for (const target of targets) {
      if (!canClose(target)) continue;
      // The owner rechecks a Run's pin and lifecycle even when they changed
      // after this menu opened. Its single Close deliberately permits pins.
      if (target.kind === "run") void actions.closeRunTabs([target.tabId]);
      else void actions.closeTab(target.tabId);
    }
  };
  const batchAction = (id: string, label: string, scope: readonly WorkspaceTabBinding[]): ContextMenuAction => ({
    ...action(id, label, scope.some(canClose), () => closeEach(scope)),
    title: runTabsKeptTitle(scope, t),
  });
  const closeGroup: ContextMenuEntry[] = [
    action("tab.close", t("contextMenu.close"), closeOne ? closeOne.enabled(tab) : canClose(tab), () => {
      if (closeOne) closeOne.close(tab);
      else void actions.closeTab(tab.tabId);
    }),
    batchAction("tab.closeOthers", t("contextMenu.closeOthers"), others),
    batchAction("tab.closeToTheRight", t("contextMenu.closeToTheRight"), toTheRight),
    batchAction("tab.closeAll", t("contextMenu.closeAll"), tabs),
  ];
  const runGroup: ContextMenuEntry[] = [];
  const pinGroup: ContextMenuEntry[] = [];
  const sqlGroup: ContextMenuEntry[] = [];
  if (tab.kind === "run") {
    const sessionTabs = tabs.filter((candidate) => candidate.kind === "run" && candidate.sessionId === tab.sessionId);
    const choices = [
      { id: "tab.closeOtherRuns", label: "run.closeOtherTabs", scope: sessionTabs.filter((candidate) => candidate.tabId !== tab.tabId),
        targets: runTabCloseTargets(tabs, { kind: "other", tabId: tab.tabId }) },
      { id: "tab.closeRunsToTheRight", label: "run.closeTabsToRight", scope: toTheRight.filter((candidate) => candidate.kind === "run" && candidate.sessionId === tab.sessionId),
        targets: runTabCloseTargets(tabs, { kind: "right", tabId: tab.tabId }) },
      { id: "tab.closeFailedCanceledRuns", label: "run.closeFailedCanceledTabs", scope: sessionTabs.filter((candidate) => candidate.kind === "run" && (candidate.execution.state === "failed" || candidate.execution.state === "canceled")),
        targets: runTabCloseTargets(tabs, { kind: "failedCanceled", sessionId: tab.sessionId }) },
    ] as const;
    for (const choice of choices) {
      // The menu freezes both its count and identities when it opens; the
      // action itself still uses ordinary closes against the current state.
      const targets = choice.targets.filter(canClose).map((candidate) => candidate.tabId);
      runGroup.push({
        ...action(choice.id, t(choice.label, { count: number(targets.length) }), targets.length > 0,
          () => { void actions.closeRunTabs(targets); }),
        title: runTabsKeptTitle(choice.scope, t),
      });
    }
    pinGroup.push(action("tab.toggleRunPinned", t(tab.pinned ? "run.unpinTab" : "run.pinTab"), !tab.closing,
      () => actions.setRunTabPinned(tab.tabId, !tab.pinned)));
    sqlGroup.push(
      action("tab.useRunSql", t("run.useThisSql"), !tab.closing, () => actions.useRunSql(tab.tabId)),
      action("tab.copySql", t("run.copySql"), true, () => copyText(tab.execution.input.sql)),
    );
  }
  const copyGroup = sourceCopyEntries("tab", tab, copyText, t);
  const canSplit = tabs.length > 1;
  const splitGroup: ContextMenuEntry[] = [
    action("tab.splitRight", t("contextMenu.splitRight"), canSplit, () => {
      actions.splitTab(tab.tabId, paneId, "right");
    }),
    {
      kind: "submenu",
      id: "tab.splitAndMove",
      label: t("contextMenu.splitAndMove"),
      entries: joinContextMenuGroups(
        SPLIT_DIRECTIONS.map((direction) => action(
          `tab.split.${direction}`,
          t(SPLIT_LABEL[direction]),
          canSplit,
          () => actions.splitTab(tab.tabId, paneId, direction),
        )),
        otherPaneId === null ? [] : [
          action("tab.moveToOtherColumn", t("workspace.moveToOtherColumn"), true, () => {
            actions.moveTab(tab.tabId, otherPaneId);
          }),
        ],
      ),
    },
  ];
  // Upstream's `moveEditorToNewWindow` sits beside `moveEditorToMainWindow`;
  // both act on this one Tab. Moving the *group* back belongs to the strip's
  // own menu, not to a Tab that is only one of the Tabs it would move.
  const windowGroup: ContextMenuEntry[] = [];
  if (actions.moveTabToNewWindow) windowGroup.push(action(
    "tab.moveToNewWindow", t("workspace.moveTabToNewWindow"), !tab.closing,
    () => actions.moveTabToNewWindow?.(tab.tabId),
  ));
  if (actions.moveTabToMainWindow) windowGroup.push(action(
    "tab.moveToMainWindow", t("workspace.moveTabToMainWindow"), !tab.closing,
    () => actions.moveTabToMainWindow?.(tab.tabId),
  ));
  return joinContextMenuGroups(closeGroup, runGroup, pinGroup, sqlGroup, copyGroup, splitGroup, windowGroup);
}

/**
 * The source a Tab stands for: a File or Run Tab's source, an Opening Tab's
 * requested source, a generation Tab's output folder. Either half is null when
 * the Tab cannot yet name it — an Open started from a picker knows neither
 * until native answers — and the menu then offers no way to copy it.
 */
export function workbenchTabSource(tab: WorkspaceTabBinding): {
  readonly path: string | null;
  readonly name: string | null;
} {
  switch (tab.kind) {
    case "file":
    case "run":
      return { path: tab.sourcePath, name: tab.sourceName };
    case "opening":
      return { path: tab.target.sourcePath, name: tab.target.sourceName };
    case "generation":
      return {
        path: tab.snapshot.destinationDisplayPath,
        name: tab.snapshot.directoryName,
      };
  }
}

/**
 * Upstream's `1_cutcopypaste` group on `EditorTitleContext`: Copy Path, and
 * beside it Copy Name.
 *
 * Upstream's second entry there is Copy Relative Path, which Prisena cannot
 * offer honestly — a Tab opened through the picker has no Workspace Root to be
 * relative to, and a Root can be closed while its Tabs stay open. The name is
 * the part of the path a reader actually asks for by hand, so it takes that
 * slot. Both menus that name a source share this group, so the Tab and its
 * Route strip cannot come to disagree about what can be copied.
 */
function sourceCopyEntries(
  scope: string,
  tab: WorkspaceTabBinding,
  copyText: (text: string) => void,
  t: Translate,
): ContextMenuEntry[] {
  const { path, name } = workbenchTabSource(tab);
  const entries: ContextMenuEntry[] = [];
  if (path !== null) {
    entries.push(action(`${scope}.copyPath`, t("contextMenu.copyPath"), true, () => copyText(path)));
  }
  if (name !== null) {
    entries.push(action(`${scope}.copyName`, t("contextMenu.copyName"), true, () => copyText(name)));
  }
  return entries;
}

export interface RouteBarContextMenuInput {
  readonly tab: WorkspaceTabBinding;
  /** The Tab's current Route; an Open and a generation have none. */
  readonly route: InspectionRoute | null;
  /** Absent for a Tab that owns no Route to change. */
  readonly onNavigate: ((route: InspectionRoute) => void) | null;
  readonly copyText: (text: string) => void;
  readonly t: Translate;
}

/**
 * The Route strip's own menu.
 *
 * Upstream gives the breadcrumb bar no menu of its own: `breadcrumbsControl.ts`
 * contributes one entry, Copy Breadcrumbs Path, into the Tab's
 * `EditorTitleContext`, and a right-click on the bar itself falls through to
 * the workbench's blanket suppression. This menu exists because the owner asked
 * for one on the Route strip; it keeps upstream's group and its Copy Path
 * label, and adds the two things the strip is the natural place to ask for —
 * the source's name, and the Query root that sits beside the file.
 *
 * Only a File Tab is offered Query: a Run Tab's Route addresses its own Run
 * evidence, which is exactly what the Quick Navigation the last crumb opens
 * offers it, and neither invents a destination the other lacks.
 */
export function routeBarContextMenuEntries({
  tab,
  route,
  onNavigate,
  copyText,
  t,
}: RouteBarContextMenuInput): ContextMenuEntry[] {
  const navigation: ContextMenuEntry[] = BUILD_QUERY && tab.kind === "file" && onNavigate !== null
    ? [action(
        "routeBar.openQuery",
        t("contextMenu.openQuery"),
        route?.root !== "query",
        () => onNavigate({ root: "query" }),
      )]
    : [];
  return joinContextMenuGroups(
    sourceCopyEntries("routeBar", tab, copyText, t),
    navigation,
  );
}

export interface TabBarContextMenuInput {
  readonly activeTab: WorkspaceTabBinding | null;
  readonly tabs: readonly WorkspaceTabBinding[];
  readonly paneId: PaneId;
  readonly actions: Pick<InspectorWorkspaceActions, "splitTab" | "returnToMainWindow">;
  readonly t: Translate;
}

/**
 * The strip beside the Tabs: upstream's `2_split` group, acting on the
 * Pane's active Tab as the strip's own split button does. Upstream's Tab Bar
 * and Editor Actions settings submenus have no Prisena setting behind them.
 *
 * In an Editor Window it also carries the one command that acts on every Tab
 * this window holds — upstream's Move Editor Group to Main Window, on the
 * group's own menu rather than on any single Tab's.
 */
export function tabBarContextMenuEntries({
  activeTab,
  tabs,
  paneId,
  actions,
  t,
}: TabBarContextMenuInput): ContextMenuEntry[] {
  const canSplit = tabs.length > 1;
  const splitGroup: ContextMenuEntry[] = activeTab === null ? [] : SPLIT_DIRECTIONS.map(
    (direction) => action(
      `tabBar.split.${direction}`,
      t(SPLIT_LABEL[direction]),
      canSplit,
      () => actions.splitTab(activeTab.tabId, paneId, direction),
    ),
  );
  const windowGroup: ContextMenuEntry[] = actions.returnToMainWindow
    ? [action("tabBar.returnToMainWindow", t("workspace.returnToMainWindow"), true, () => {
        actions.returnToMainWindow?.();
      })]
    : [];
  return joinContextMenuGroups(splitGroup, windowGroup);
}

export interface ActivityBarContextMenuInput {
  readonly activeActivity: WorkbenchActivity;
  readonly explorerVisible: boolean;
  readonly primarySidebarVisible: boolean;
  readonly onSelectActivity: (activity: WorkbenchActivity) => void;
  readonly onTogglePrimarySidebar: () => void;
  readonly t: Translate;
}

const ACTIVITIES: ReadonlyArray<{ readonly id: WorkbenchActivity; readonly label: MessageKey }> = [
  { id: "explorer", label: "shell.explorerActivity" },
  { id: "connections", label: "shell.connectionsActivity" },
  { id: "generator", label: "shell.generatorActivity" },
];

/**
 * The Activity Bar: upstream lists every view container with a check mark
 * for the pinned ones, then its layout actions. Prisena's three Activities
 * cannot be unpinned, so the check marks the one that is showing and
 * choosing another switches to it — the same check-marks-the-current idiom
 * upstream's Activity Bar Position submenu uses. Of the layout actions only
 * the Primary Side Bar toggle has a Prisena owner; Activity Bar position and
 * size and the side bar's side do not.
 */
export function activityBarContextMenuEntries({
  activeActivity,
  explorerVisible,
  primarySidebarVisible,
  onSelectActivity,
  onTogglePrimarySidebar,
  t,
}: ActivityBarContextMenuInput): ContextMenuEntry[] {
  const activities: ContextMenuEntry[] = ACTIVITIES.map(({ id, label }) => ({ ...toggle(
    `activityBar.${id}`,
    id === "generator" && !BUILD_GENERATOR ? `${t(label)} — ${t("plugins.capabilityMissing")}` : t(label),
    // The rail's own selected state: the Explorer counts only while its view
    // is showing, since selecting it again is what hides that view.
    id === "explorer" ? activeActivity === "explorer" && explorerVisible : activeActivity === id,
    () => { if (id !== "generator" || BUILD_GENERATOR) onSelectActivity(id); },
  ), enabled: id !== "generator" || BUILD_GENERATOR }));
  const layout: ContextMenuEntry[] = [
    toggle(
      "activityBar.primarySidebar",
      t("shell.primarySidebar"),
      primarySidebarVisible,
      onTogglePrimarySidebar,
    ),
  ];
  return joinContextMenuGroups(activities, layout);
}

export interface PanelContextMenuInput {
  readonly projection: Pick<
    WorkbenchLayoutProjection,
    "panelPosition" | "panelAlignment" | "panelMaximized"
  >;
  /** The Views the Panel can show, in strip order, with whether each is showing. */
  readonly views: ReadonlyArray<{
    readonly id: WorkbenchViewId;
    readonly label: string;
    readonly visible: boolean;
  }>;
  readonly onTransition: (transition: WorkbenchLayoutTransition) => void;
  readonly t: Translate;
}

const PANEL_POSITIONS: ReadonlyArray<{
  readonly position: WorkbenchPanelPosition;
  readonly label: MessageKey;
}> = [
  { position: "left", label: "contextMenu.panelPositionLeft" },
  { position: "right", label: "contextMenu.panelPositionRight" },
  { position: "bottom", label: "contextMenu.panelPositionBottom" },
];

const PANEL_ALIGNMENTS: ReadonlyArray<{
  readonly alignment: WorkbenchPanelAlignment;
  readonly label: MessageKey;
}> = [
  { alignment: "left", label: "layout.panelAlignLeft" },
  { alignment: "right", label: "layout.panelAlignRight" },
  { alignment: "center", label: "layout.panelAlignCenter" },
  { alignment: "justify", label: "layout.panelAlignJustify" },
];

/**
 * The Bottom Panel's tab strip: upstream's composite toggles — a check mark
 * per view, and the last showing one cannot be hidden — then Panel Position
 * and Align Panel with the current choice checked, the maximize toggle and
 * Close Panel. A hidden view here is a collapsed one in the Tool Dock Layout,
 * which is why the toggle is `view.toggleCollapsed`; the pure layout module
 * still decides which view the Panel shows next.
 */
export function panelContextMenuEntries({
  projection,
  views,
  onTransition,
  t,
}: PanelContextMenuInput): ContextMenuEntry[] {
  const showing = views.filter((view) => view.visible).length;
  const viewToggles: ContextMenuEntry[] = views.map((view) => ({
    ...toggle(
      `panel.view.${view.id}`,
      view.label,
      view.visible,
      () => onTransition({ type: "view.toggleCollapsed", view: view.id }),
    ),
    enabled: !view.visible || showing > 1,
  }));
  const layout: ContextMenuEntry[] = [
    {
      kind: "submenu",
      id: "panel.position",
      label: t("contextMenu.panelPosition"),
      entries: PANEL_POSITIONS.map(({ position, label }) => toggle(
        `panel.position.${position}`,
        t(label),
        projection.panelPosition === position,
        () => onTransition({ type: "panel.move", position }),
      )),
    },
    {
      kind: "submenu",
      id: "panel.align",
      label: t("contextMenu.alignPanel"),
      entries: PANEL_ALIGNMENTS.map(({ alignment, label }) => toggle(
        `panel.align.${alignment}`,
        t(label),
        projection.panelAlignment === alignment,
        () => onTransition({ type: "panel.align", alignment }),
      )),
    },
    action(
      "panel.toggleMaximized",
      t(projection.panelMaximized ? "shell.restorePanel" : "shell.maximizePanel"),
      true,
      () => onTransition({ type: "panel.toggleMaximized" }),
    ),
    action("panel.close", t("shell.closePanel"), true, () => {
      onTransition({ type: "region.toggle", region: "bottomPanel" });
    }),
  ];
  return joinContextMenuGroups(viewToggles, layout);
}

function action(id: string, label: string, enabled: boolean, run: () => void): ContextMenuAction {
  return { kind: "action", id, label, enabled, run };
}

function toggle(id: string, label: string, checked: boolean, run: () => void): ContextMenuAction {
  return { kind: "action", id, label, checked, run };
}
