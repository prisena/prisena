import type { PaneId, WorkspaceSplitNode } from "../types";
import type { InspectorWorkspaceState } from "./workspaceState";
import { getLeafPaneIds, removePaneNode } from "./layoutTree";

/** All Editor Groups belong to the same Workspace, including its other windows. */
export function workspacePaneIds(state: InspectorWorkspaceState): PaneId[] {
  return [getLeafPaneIds(state.layout), ...Object.values(state.editorWindows).map(
    (window) => getLeafPaneIds(window.layout),
  )].flat();
}

export function layoutForPane(state: InspectorWorkspaceState, paneId: PaneId): WorkspaceSplitNode {
  return Object.values(state.editorWindows).find(
    (window) => getLeafPaneIds(window.layout).includes(paneId),
  )?.layout ?? state.layout;
}

export function mapEditorLayouts(
  state: InspectorWorkspaceState,
  transform: (layout: WorkspaceSplitNode) => WorkspaceSplitNode,
): Pick<InspectorWorkspaceState, "layout" | "editorWindows"> {
  return {
    layout: transform(state.layout),
    editorWindows: Object.fromEntries(Object.entries(state.editorWindows).map(([id, window]) => [
      id, { ...window, layout: transform(window.layout) },
    ])),
  };
}

export function contractEditorPanes(state: InspectorWorkspaceState): InspectorWorkspaceState {
  const panes = { ...state.panes };
  const layouts = mapEditorLayouts(state, (initial) => {
    let layout = initial;
    for (const paneId of getLeafPaneIds(initial)) {
      if (getLeafPaneIds(layout).length <= 1) break;
      if ((panes[paneId]?.tabIds.length ?? 0) > 0) continue;
      const next = removePaneNode(layout, paneId);
      if (!next) continue;
      layout = next;
      delete panes[paneId];
    }
    return layout;
  });
  return { ...state, ...layouts, panes };
}

export function rememberEditorFocus(state: InspectorWorkspaceState): InspectorWorkspaceState {
  const mainPanes = getLeafPaneIds(state.layout);
  const allPanes = workspacePaneIds(state);
  const activePaneId = allPanes.includes(state.activePaneId) ? state.activePaneId : mainPanes[0];
  const mainActivePaneId = mainPanes.includes(activePaneId) ? activePaneId
    : mainPanes.includes(state.mainActivePaneId) ? state.mainActivePaneId : mainPanes[0];
  let editorWindows = state.editorWindows;
  for (const [id, window] of Object.entries(editorWindows)) {
    const ids = getLeafPaneIds(window.layout);
    const active = ids.includes(activePaneId) ? activePaneId
      : ids.includes(window.activePaneId) ? window.activePaneId : ids[0];
    if (active === window.activePaneId) continue;
    editorWindows = { ...editorWindows, [id]: { ...window, activePaneId: active } };
  }
  return activePaneId === state.activePaneId && mainActivePaneId === state.mainActivePaneId
    && editorWindows === state.editorWindows ? state
    : { ...state, activePaneId, mainActivePaneId, editorWindows };
}

export function detachEditorTab(
  state: InspectorWorkspaceState, tabId: string, windowId: string,
): InspectorWorkspaceState {
  const tab = state.tabs[tabId];
  const source = Object.values(state.panes).find((pane) => pane.tabIds.includes(tabId));
  if (!tab || !source || state.editorWindows[windowId]
    || ((tab.kind === "file" || tab.kind === "run") && state.sessions[tab.sessionId]?.closeRequest)) return state;
  const paneId = `pane-${state.nextPaneOrdinal}`;
  const remaining = source.tabIds.filter((id) => id !== tabId);
  const sourceActive = source.activeTabId === tabId
    ? remaining[Math.min(source.tabIds.indexOf(tabId), remaining.length - 1)] ?? null
    : source.activeTabId;
  return contractEditorPanes({
    ...state,
    panes: {
      ...state.panes,
      [source.id]: { ...source, tabIds: remaining, activeTabId: sourceActive },
      [paneId]: { id: paneId, tabIds: [tabId], activeTabId: tabId },
    },
    editorWindows: {
      ...state.editorWindows,
      [windowId]: { layout: { kind: "pane", paneId }, activePaneId: paneId },
    },
    activePaneId: paneId,
    nextPaneOrdinal: state.nextPaneOrdinal + 1,
  });
}

/** Closing the presentation window returns its Tabs; it does not close Sessions. */
export function returnEditorWindow(state: InspectorWorkspaceState, windowId: string): InspectorWorkspaceState {
  const window = state.editorWindows[windowId];
  if (!window) return state;
  const sourceIds = getLeafPaneIds(window.layout);
  const tabIds = sourceIds.flatMap((id) => state.panes[id]?.tabIds ?? []);
  const target = state.panes[state.mainActivePaneId] ?? state.panes[getLeafPaneIds(state.layout)[0]];
  const activeTabId = state.panes[window.activePaneId]?.activeTabId ?? tabIds[0] ?? target.activeTabId;
  const panes = { ...state.panes, [target.id]: {
    ...target, tabIds: [...target.tabIds, ...tabIds], activeTabId,
  } };
  for (const id of sourceIds) delete panes[id];
  const editorWindows = { ...state.editorWindows };
  delete editorWindows[windowId];
  return { ...state, panes, editorWindows, activePaneId: target.id };
}

/** A window receives a view of the same Tab and Session records, never a copy. */
export function projectEditorWindowState(state: InspectorWorkspaceState, id: string | null): InspectorWorkspaceState {
  const window = id === null ? null : state.editorWindows[id];
  return {
    ...state,
    layout: window?.layout ?? state.layout,
    activePaneId: window?.activePaneId ?? state.mainActivePaneId,
  };
}
