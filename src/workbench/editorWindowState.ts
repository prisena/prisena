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

/**
 * Which window the reader is working in. `activePaneId` is the whole
 * Workspace's last-active Pane, so a new Tab would otherwise land in whichever
 * window was touched last rather than the one that asked for it. Upstream
 * opens a new editor in the active group of the *focused* window; this action
 * is how that focus reaches the reducer.
 */
export function focusEditorWindow(
  state: InspectorWorkspaceState, windowId: string | null,
): InspectorWorkspaceState {
  const activePaneId = windowId === null
    ? state.mainActivePaneId
    : state.editorWindows[windowId]?.activePaneId;
  return activePaneId === undefined || activePaneId === state.activePaneId
    ? state
    : { ...state, activePaneId };
}

/** Where a window's next Tab goes, and the Pane a moved Tab joins. */
function windowActivePane(state: InspectorWorkspaceState, windowId: string | null) {
  const window = windowId === null ? null : state.editorWindows[windowId];
  if (windowId !== null && !window) return null;
  const paneIds = getLeafPaneIds(window?.layout ?? state.layout);
  const preferred = window ? window.activePaneId : state.mainActivePaneId;
  return state.panes[paneIds.includes(preferred) ? preferred : paneIds[0]] ?? null;
}

/**
 * The one live Pane a Tab may be moved out of. Ambiguous membership cannot
 * authorize a move, and a closing Session is already on its way out.
 */
function movableTabSource(state: InspectorWorkspaceState, tabId: string) {
  const tab = state.tabs[tabId];
  if (!tab) return null;
  if (tab.kind === "file" || tab.kind === "run") {
    const session = state.sessions[tab.sessionId];
    if (!session || session.closeRequest) return null;
  }
  let source: InspectorWorkspaceState["panes"][string] | null = null;
  for (const [paneId, pane] of Object.entries(state.panes)) {
    for (const id of pane.tabIds) {
      if (id !== tabId) continue;
      if (source || pane.id !== paneId) return null;
      source = pane;
    }
  }
  if (!source || workspacePaneIds(state).filter((id) => id === source.id).length !== 1) return null;
  return source;
}

/**
 * Capture before an asynchronous window operation and compare before moving.
 * Focus and ordering do not change this placement; a move or close does.
 */
export function editorTabPlacement(state: InspectorWorkspaceState, tabId: string): string | null {
  return movableTabSource(state, tabId)?.id ?? null;
}

/** The Pane the source keeps once this Tab leaves it. */
function paneWithoutTab(
  source: InspectorWorkspaceState["panes"][string], tabId: string,
) {
  const tabIds = source.tabIds.filter((id) => id !== tabId);
  return {
    ...source,
    tabIds,
    activeTabId: source.activeTabId === tabId
      ? tabIds[Math.min(source.tabIds.indexOf(tabId), tabIds.length - 1)] ?? null
      : source.activeTabId,
  };
}

/**
 * Move one open Tab into another window of this Workspace, the way upstream's
 * `multiEditorTabsControl` moves an editor into an existing auxiliary part
 * rather than opening a third window. Dropping a Tab back onto the window it
 * already belongs to is no move at all.
 */
export function moveEditorTab(
  state: InspectorWorkspaceState, tabId: string, windowId: string | null,
): InspectorWorkspaceState {
  const source = movableTabSource(state, tabId);
  const target = windowActivePane(state, windowId);
  if (!source || !target) return state;
  const targetPaneIds = getLeafPaneIds(
    windowId === null ? state.layout : state.editorWindows[windowId].layout,
  );
  if (targetPaneIds.includes(source.id)) return state;
  return contractEditorPanes({
    ...state,
    panes: {
      ...state.panes,
      [source.id]: paneWithoutTab(source, tabId),
      [target.id]: { ...target, tabIds: [...target.tabIds, tabId], activeTabId: tabId },
    },
    activePaneId: target.id,
  });
}

export function detachEditorTab(
  state: InspectorWorkspaceState, tabId: string, windowId: string,
): InspectorWorkspaceState {
  const source = movableTabSource(state, tabId);
  if (!source || state.editorWindows[windowId]) return state;
  const paneId = `pane-${state.nextPaneOrdinal}`;
  return contractEditorPanes({
    ...state,
    panes: {
      ...state.panes,
      [source.id]: paneWithoutTab(source, tabId),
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

/** The Tabs a window holds, Pane by Pane in layout order; none for an unknown window. */
export function editorWindowTabIds(state: InspectorWorkspaceState, windowId: string): string[] {
  const window = state.editorWindows[windowId];
  return window ? getLeafPaneIds(window.layout).flatMap((id) => state.panes[id]?.tabIds ?? []) : [];
}

/**
 * Releasing the presentation returns whatever Tabs it still holds to the main
 * window without closing a Session: an explicit return, or what a reader's
 * close could not close (ADR-0172).
 */
export function returnEditorWindow(state: InspectorWorkspaceState, windowId: string): InspectorWorkspaceState {
  const window = state.editorWindows[windowId];
  if (!window) return state;
  const sourceIds = getLeafPaneIds(window.layout);
  const tabIds = sourceIds.flatMap((id) => state.panes[id]?.tabIds ?? []);
  const target = state.panes[state.mainActivePaneId] ?? state.panes[getLeafPaneIds(state.layout)[0]];
  if (tabIds.length === 0) {
    // A last-Tab move has already focused its destination. Releasing the empty
    // presentation must not redirect the Workspace's next Open back to main.
    const panes = { ...state.panes };
    for (const id of sourceIds) delete panes[id];
    const editorWindows = { ...state.editorWindows };
    delete editorWindows[windowId];
    const activePaneId = sourceIds.includes(state.activePaneId) ? target.id : state.activePaneId;
    return { ...state, panes, editorWindows, activePaneId };
  }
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
