import { runExecutionDisplayName } from "./runDisplayName";
import { BUILD_QUERY } from "../buildSelection";
import { formatActionIsRequestable, formatFileRouteIsRequestable, type FormatCapabilities } from "../formats/frontend";
import { documentPageIdOfRoute } from "../formats/frontend/documentModel";
import type { MessageKey } from "../i18n";
import type { NavigationLocation } from "../types";
import type { InspectorWorkspaceState } from "./workspaceState";
import type { WorkspaceDispatch } from "./useWorkspaceReducer";
import { sameNavigationLocation } from "./navigationHistory";
import { activeWorkspaceNavigationLocation, pendingWorkspaceNavigationReplay, workspaceNavigationLocation, workspaceNavigationTarget } from "./workspaceNavigation";

type Translate = (key: MessageKey, values?: Record<string, string | number>) => string;
export type NavigationDirection = "back" | "forward";
export type NavigationInputSource = "keyboard" | "pointer";
export interface NavigationChoice {
  readonly index: number;
  readonly target: NavigationLocation;
  readonly windowId: string | null;
}

/** Exact identity plus the same live route gates as ordinary navigation. */
export function navigationTargetIsReachable(state: InspectorWorkspaceState, location: NavigationLocation, capabilities: FormatCapabilities): boolean {
  if (workspaceNavigationTarget(state, location).status !== "ready") return false;
  // Activating an already displayed page does not require a new route/read.
  if (sameNavigationLocation(workspaceNavigationLocation(state, location.tabId), location)) return true;
  if (location.kind !== "file") return true;
  const session = state.sessions[location.sessionId];
  const scoped = session.worker ? capabilities.forProvider(session.worker) : capabilities;
  if (location.route.root === "query") return BUILD_QUERY && formatActionIsRequestable(scoped.projectQuery(session.overview.targetKind));
  if (location.route.root === "file") return formatFileRouteIsRequestable(scoped, location.route.file);
  return true;
}

/** Buttons and execution scan the same bounded history; missing entries never fall back to Overview. */
export function nextNavigationChoice(state: InspectorWorkspaceState, direction: NavigationDirection, capabilities: FormatCapabilities): NavigationChoice | null {
  const { entries, cursor } = state.navigation.history;
  const current = activeWorkspaceNavigationLocation(state);
  const step = direction === "back" ? -1 : 1;
  let index = cursor + step;
  // An empty main Window can still return to the last visited Editor Window.
  if (direction === "back" && current === null) index = cursor;
  for (; index >= 0 && index < entries.length; index += step) {
    const target = entries[index];
    if (sameNavigationLocation(current, target) || !navigationTargetIsReachable(state, target, capabilities)) continue;
    const resolved = workspaceNavigationTarget(state, target);
    if (resolved.status === "ready") return { index, target, windowId: resolved.windowId };
  }
  return null;
}

/** No stored title/path can acquire authority; labels are projected from the currently retained identity. */
export function navigationChoiceLabel(state: InspectorWorkspaceState, choice: NavigationChoice | null, t: Translate): string | null {
  if (!choice) return null;
  const location = choice.target;
  const tab = state.tabs[location.tabId];
  if (!tab) return null;
  if (tab.kind === "opening") return tab.target.sourceName ?? t("workspace.openingTab");
  if (tab.kind === "generation") return tab.snapshot.directoryName;
  const session = state.sessions[tab.sessionId];
  if (!session) return null;
  const { overview } = session;
  let page: string;
  if (location.kind === "run" && tab.kind === "run") {
    const key = { summary: "navigation.summary", plans: "nav.plans", results: "nav.results", arrow: "nav.arrow" } as const;
    page = `${runExecutionDisplayName(tab.execution, t)} · ${t(key[location.route.page])}`;
  } else if (location.kind === "file" && location.route.root === "file") {
    const id = documentPageIdOfRoute(location.route.file, overview, session.document.descriptors);
    page = overview.document.pages.find(item => item.id === id)?.title
      ?? (id ? session.document.descriptors[id]?.title : undefined) ?? t("nav.overview");
    if (location.route.file.view === "bytes") page = `${page} · ${t("document.bytesPage")}`;
  } else page = t(location.kind === "file" && location.route.root === "query" ? "nav.query" : "nav.revision");
  return `${overview.sourceName} · ${page}\n${overview.sourcePath}`;
}

export function createNavigationController(dependencies: {
  getState(): InspectorWorkspaceState;
  getCapabilities(): FormatCapabilities;
  dispatch: WorkspaceDispatch;
  focusWindow(id: string | null, isCurrent: () => boolean): Promise<boolean>;
  ensureRouteData(sessionId: string, route: Extract<NavigationLocation, {kind: "file" | "run"}>["route"]): Promise<void>;
  committed(target: NavigationLocation, intent: number, source: NavigationInputSource): void;
  failed(): void;
}) {
  return async (direction: NavigationDirection, source: NavigationInputSource, presentingWindowId: string | null): Promise<void> => {
    const { getState, dispatch, getCapabilities } = dependencies;
    // An input in a Window is itself an authoritative observation of its current presentation.
    dispatch({ type: "editor-window/focus", windowId: presentingWindowId });
    const choice = nextNavigationChoice(getState(), direction, getCapabilities());
    if (!choice || !dispatch({ type: "navigation/replay-started", targetIndex: choice.index, target: choice.target })) return;
    const pending = getState().navigation.pendingReplay;
    if (!pending) return;
    const { intent } = pending;
    const isCurrent = () => {
      const state = getState();
      const target = workspaceNavigationTarget(state, choice.target);
      return pendingWorkspaceNavigationReplay(state, intent) !== null && target.status === "ready"
        && target.windowId === choice.windowId && navigationTargetIsReachable(state, choice.target, getCapabilities());
    };
    try {
      const focused = choice.windowId === presentingWindowId || await dependencies.focusWindow(choice.windowId, isCurrent);
      if (!isCurrent()) { dispatch({ type: "navigation/replay-aborted", intent }); return; }
      if (!focused) { dispatch({ type: "navigation/replay-aborted", intent }); dependencies.failed(); return; }
      if (!dispatch({ type: "navigation/replay-committed", intent })) {
        dispatch({ type: "navigation/replay-aborted", intent }); return;
      }
      const state = getState();
      if (state.navigation.intentVersion !== intent || !sameNavigationLocation(activeWorkspaceNavigationLocation(state), choice.target)) return;
      dependencies.committed(choice.target, intent, source);
      if (choice.target.kind === "file" || choice.target.kind === "run") {
        // Only the existing retained-projection path. Never replay an explicit live-read link or Query.
        await dependencies.ensureRouteData(choice.target.sessionId, choice.target.route);
      }
    } catch {
      const current = getState().navigation.intentVersion === intent;
      dispatch({ type: "navigation/replay-aborted", intent });
      if (current) dependencies.failed();
    }
  };
}
