import type { NavigationLocation, NavigationReplay, WorkspaceNavigationState } from "../types";
import type { InspectorWorkspaceAction } from "./workspaceActions";
import type { InspectorWorkspaceState, OpeningTabState } from "./workspaceState";
import { getLeafPaneIds } from "./layoutTree";
import { inspectionRouteKey } from "./inspectionRoute";
import { resolveRunRoute, runRouteIsOffered } from "./runPages";
import { findTabPaneId } from "./workspaceSelectors";
import {
  EMPTY_NAVIGATION_HISTORY,
  reconcileNavigationHistory,
  replayNavigationHistory,
  sameNavigationLocation,
  visitNavigationHistory,
} from "./navigationHistory";

export const EMPTY_WORKSPACE_NAVIGATION: WorkspaceNavigationState = Object.freeze({
  history: EMPTY_NAVIGATION_HISTORY,
  intentVersion: 0,
  pendingReplay: null,
  openIntents: Object.freeze({}),
  queryIntents: Object.freeze({}),
});

export function workspaceNavigationLocation(state: InspectorWorkspaceState, tabId: string): NavigationLocation | null {
  const tab = state.tabs[tabId];
  if (!tab) return null;
  switch (tab.kind) {
    case "opening": return { kind: "opening", tabId };
    case "generation": return { kind: "generation", tabId, jobId: tab.jobId };
    case "file": return { kind: "file", tabId, sessionId: tab.sessionId, route: tab.route };
    case "run": return { kind: "run", tabId, sessionId: tab.sessionId, runId: tab.execution.runId, route: tab.route };
  }
}

export function activeWorkspaceNavigationLocation(state: InspectorWorkspaceState): NavigationLocation | null {
  const id = state.panes[state.activePaneId]?.activeTabId;
  return id ? workspaceNavigationLocation(state, id) : null;
}

export type WorkspaceNavigationTarget =
  | { readonly status: "missing" }
  | { readonly status: "blocked" }
  | { readonly status: "ready"; readonly paneId: string; readonly windowId: string | null; readonly location: NavigationLocation };

/**
 * Exact identity and route admission shared by history and its eventual I/O
 * controller. Missing means permanent removal; closing/lost route refusal is
 * temporary. No normalizer may turn an unknown page into a successful replay.
 * Producer callability is an additional controller check, never inferred here.
 */
export function workspaceNavigationTarget(state: InspectorWorkspaceState, location: NavigationLocation): WorkspaceNavigationTarget {
  const tab = state.tabs[location.tabId];
  const paneId = tab ? findTabPaneId(state, tab.id) : null;
  if (!tab || tab.kind !== location.kind || paneId === null) return { status: "missing" };
  if (location.kind === "generation" && (tab.kind !== "generation" || tab.jobId !== location.jobId)) return { status: "missing" };
  if (location.kind === "file" || location.kind === "run") {
    if ((tab.kind !== "file" && tab.kind !== "run") || tab.sessionId !== location.sessionId) return { status: "missing" };
    const session = state.sessions[location.sessionId];
    if (!session) return { status: "missing" };
    if (location.kind === "run") {
      if (tab.kind !== "run" || tab.execution.runId !== location.runId
        || !runRouteIsOffered(tab.run, tab.evidence, location.route)) return { status: "missing" };
    } else {
      if (tab.kind !== "file") return { status: "missing" };
      if (location.route.root === "file") {
        const file = location.route.file;
        const pages = session.overview.document.pages;
        if (file.kind !== session.overview.targetKind) return { status: "missing" };
        if (file.page.page === "document") {
          const pageId = file.page.pageId;
          if (pageId === pages[0]?.id || (!pages.some(page => page.id === pageId)
            && session.document.descriptors[pageId] === undefined)) return { status: "missing" };
        }
      }
      if (session.presentation.state === "lost" && inspectionRouteKey(tab.route) !== inspectionRouteKey(location.route)) return { status: "blocked" };
    }
    if (session.closeRequest !== null) return { status: "blocked" };
  }
  const windowId = Object.entries(state.editorWindows).find(([, window]) => getLeafPaneIds(window.layout).includes(paneId))?.[0] ?? null;
  return { status: "ready", paneId, windowId, location };
}

export function navigationOriginIsCurrent(state: InspectorWorkspaceState, action: InspectorWorkspaceAction): boolean {
  if (!("navigationOrigin" in action) || typeof action.navigationOrigin !== "object") return true;
  return state.navigation.pendingReplay?.intent === action.navigationOrigin.replayIntent;
}

/** Start fences older asynchronous presentation even when the current location repeats. */
export function beginWorkspaceNavigationReplay(
  state: InspectorWorkspaceState, targetIndex: number, target: NavigationLocation,
): InspectorWorkspaceState {
  const navigation = state.navigation;
  if (!Number.isInteger(targetIndex) || targetIndex < 0 || targetIndex >= navigation.history.entries.length
    || !sameNavigationLocation(navigation.history.entries[targetIndex], target)
    || sameNavigationLocation(activeWorkspaceNavigationLocation(state), target)
    || workspaceNavigationTarget(state, target).status !== "ready") return state;
  const intent = navigation.intentVersion + 1;
  return { ...state, navigation: { ...navigation, intentVersion: intent, pendingReplay: { intent, targetIndex, target } } };
}

export function pendingWorkspaceNavigationReplay(state: InspectorWorkspaceState, intent: number): NavigationReplay | null {
  const pending = state.navigation.pendingReplay;
  if (!pending || pending.intent !== intent || state.navigation.intentVersion !== intent
    || !sameNavigationLocation(state.navigation.history.entries[pending.targetIndex], pending.target)
    || workspaceNavigationTarget(state, pending.target).status !== "ready") return null;
  return pending;
}

/** The reducer calls this only after atomically activating the exact target. */
export function commitWorkspaceNavigationReplay(state: InspectorWorkspaceState, intent: number): InspectorWorkspaceState {
  const pending = pendingWorkspaceNavigationReplay(state, intent);
  if (!pending || !sameNavigationLocation(activeWorkspaceNavigationLocation(state), pending.target)) return state;
  return { ...state, navigation: { ...state.navigation,
    history: replayNavigationHistory(state.navigation.history, pending.targetIndex, pending.target), pendingReplay: null,
  } };
}

export function abortWorkspaceNavigationReplay(state: InspectorWorkspaceState, intent: number): InspectorWorkspaceState {
  if (state.navigation.pendingReplay?.intent !== intent) return state;
  return { ...state, navigation: { ...state.navigation, pendingReplay: null,
    history: reconcileNavigationHistory(state.navigation.history, activeWorkspaceNavigationLocation(state)),
  } };
}

export function openMayPresent(state: InspectorWorkspaceState, requestId: string): boolean {
  return state.navigation.openIntents[requestId] === state.navigation.intentVersion;
}

export function queryMayPresent(state: InspectorWorkspaceState, tabId: string): boolean {
  const started = state.navigation.queryIntents[tabId];
  return started !== undefined && started.presented && started.intent === state.navigation.intentVersion;
}

/**
 * The one owner observation point. Visit, publication mapping and automatic
 * anchor correction are different events; only the first cuts a forward branch.
 */
export function reconcileWorkspaceNavigation(
  before: InspectorWorkspaceState,
  after: InspectorWorkspaceState,
  action: InspectorWorkspaceAction,
): InspectorWorkspaceState {
  const previous = before.navigation;
  // A rejected lifecycle action must stay rejected; reconciliation is not a
  // second mutation that can make a stale completion appear accepted.
  if (after === before && !(previous.pendingReplay && isUserNavigation(before, after, action))) return after;
  // The controller's requested focus may arrive before its promise resolves.
  // Keep its cursor uncommitted until the explicit atomic commit.
  if ("navigationOrigin" in action && typeof action.navigationOrigin === "object") return after;
  const from = activeWorkspaceNavigationLocation(before);
  const current = activeWorkspaceNavigationLocation(after);
  const moved = !sameNavigationLocation(from, current);
  const userAction = isUserNavigation(before, after, action);
  const visit = userAction && moved;
  const mapping = openingMapping(before, after, action);
  const map = (location: NavigationLocation): NavigationLocation | null => {
    const mapped = location.kind === "opening" && location.tabId === mapping?.tabId
      ? mapping.target : resolvedRunLocation(after, location);
    return workspaceNavigationTarget(after, mapped).status === "missing" ? null : mapped;
  };
  // During an awaited focus, its tagged report can change the active Pane
  // before replay commits. Passive data/progress must not record that interim
  // view as the anchor or cancel an otherwise current replay.
  const anchor = previous.pendingReplay && !moved && !userAction && !mapping
    ? previous.history.entries[previous.history.cursor] ?? current : current;
  const history = visit && current !== null
    ? visitNavigationHistory(previous.history, current, map)
    : reconcileNavigationHistory(previous.history, anchor, map);
  const pendingChanged = previous.pendingReplay !== null && (
    history !== previous.history || replayTargetWasMoved(before, after, previous.pendingReplay, action)
      || workspaceNavigationTarget(after, previous.pendingReplay.target).status !== "ready"
  );
  const invalidated = visit || (userAction && previous.pendingReplay !== null) || pendingChanged
    || (moved && !mapping && !isCompletion(action));
  const intentVersion = previous.intentVersion + (invalidated ? 1 : 0);
  let openIntents = retainRecord(previous.openIntents, (id) => after.openAttempts[id] !== undefined);
  // A submission's intent lasts until it is accepted or refused: acceptance
  // is when its Run Tab opens and may take focus (ADR-0180 decision 1).
  let queryIntents = retainRecord(previous.queryIntents, (id) => {
    const tab = after.tabs[id];
    const inFlight = tab?.kind === "file" ? after.sessions[tab.sessionId]?.inFlight : null;
    return inFlight?.fileTabId === id && inFlight.runId === null
      && inFlight.attemptId === previous.queryIntents[id]?.attemptId;
  });
  if (action.type === "workspace/open-started" && after !== before && after.openAttempts[action.openRequestId]) {
    openIntents = { ...openIntents, [action.openRequestId]: intentVersion };
  }
  if (action.type === "run/submitted" && after !== before) {
    const tab = after.tabs[action.tabId];
    if (tab?.kind === "file") queryIntents = { ...queryIntents, [action.tabId]: {
      intent: intentVersion, attemptId: action.attemptId, presented: current?.tabId === tab.id,
    } };
  }
  const pendingReplay = invalidated ? null : previous.pendingReplay;
  if (history === previous.history && intentVersion === previous.intentVersion && pendingReplay === previous.pendingReplay
    && openIntents === previous.openIntents && queryIntents === previous.queryIntents) return after;
  return { ...after, navigation: { history, intentVersion, pendingReplay, openIntents, queryIntents } };
}

function isUserNavigation(before: InspectorWorkspaceState, after: InspectorWorkspaceState, action: InspectorWorkspaceAction): boolean {
  if ("navigationOrigin" in action && action.navigationOrigin !== undefined) return false;
  switch (action.type) {
    case "tab/activate": return before.panes[action.paneId]?.tabIds.includes(action.tabId) === true;
    case "pane/activate": return before.panes[action.paneId] !== undefined;
    case "editor-window/focus": return action.windowId === null || before.editorWindows[action.windowId] !== undefined;
    case "tab/navigate":
    case "run/view-selected":
    case "workspace/open-started":
    case "generation/tab-opened": return after !== before;
    // A Run that ends on another address of the same Tab — a phase it did not
    // retain — corrects its anchor; only showing another Tab is a visit.
    case "run/succeeded":
      return activeWorkspaceNavigationLocation(before)?.tabId !== activeWorkspaceNavigationLocation(after)?.tabId;
    case "run/accepted":
    case "session/editor-requested":
    case "session/file-tab-reopened":
      return !sameNavigationLocation(activeWorkspaceNavigationLocation(before), activeWorkspaceNavigationLocation(after));
    case "session/opened": return !action.openRequestId && after !== before;
    default: return false;
  }
}

/**
 * A visit to a Run Tab made before its Run ended names the view chosen then;
 * once the Run's evidence arrives the visit is to the address that view takes
 * on this Run (ADR-0182), so Back still returns to it.
 */
function resolvedRunLocation(state: InspectorWorkspaceState, location: NavigationLocation): NavigationLocation {
  if (location.kind !== "run") return location;
  const tab = state.tabs[location.tabId];
  if (tab?.kind !== "run" || tab.execution.runId !== location.runId) return location;
  const route = resolveRunRoute(tab.run, tab.evidence, location.route);
  return route === location.route ? location : { ...location, route };
}

function isCompletion(action: InspectorWorkspaceAction): boolean {
  return action.type === "session/opened" || action.type === "workspace/open-resolved-existing"
    || action.type === "workspace/open-resolved-run-only"
    || action.type === "run/accepted" || action.type === "run/succeeded" || action.type === "run/failed"
    || action.type === "run/canceled";
}

function openingMapping(before: InspectorWorkspaceState, after: InspectorWorkspaceState, action: InspectorWorkspaceAction) {
  if ((action.type !== "session/opened" && action.type !== "workspace/open-resolved-existing"
    && action.type !== "workspace/open-resolved-run-only") || !action.openRequestId || before === after) return null;
  const tab = Object.values(before.tabs).find((tab): tab is OpeningTabState => tab.kind === "opening" && tab.openRequestId === action.openRequestId);
  if (!tab) return null;
  const request = before.openAttempts[action.openRequestId];
  if (action.type !== "session/opened" && (!request || request.closeRequested || request.cancelRequest !== "idle")) return null;
  const targetId = action.type === "session/opened" ? action.session.overview.sessionId
    : action.type === "workspace/open-resolved-run-only" ? action.sessionId : action.targetTabId;
  const target = workspaceNavigationLocation(after, targetId);
  return target?.kind === "file" ? { tabId: tab.id, target } : null;
}

function replayTargetWasMoved(before: InspectorWorkspaceState, after: InspectorWorkspaceState, replay: NavigationReplay, action: InspectorWorkspaceAction): boolean {
  if (before !== after && "tabId" in action && action.tabId === replay.target.tabId
    && ["tab/move", "tab/split", "editor-window/detach", "editor-window/move-tab"].includes(action.type)) return true;
  const previous = workspaceNavigationTarget(before, replay.target);
  const next = workspaceNavigationTarget(after, replay.target);
  return previous.status === "ready" && next.status === "ready"
    && (previous.paneId !== next.paneId || previous.windowId !== next.windowId);
}

function retainRecord<T>(record: Readonly<Record<string, T>>, keep: (key: string) => boolean): Readonly<Record<string, T>> {
  const entries = Object.entries(record);
  const retained = entries.filter(([key]) => keep(key));
  return retained.length === entries.length ? record : Object.fromEntries(retained);
}
