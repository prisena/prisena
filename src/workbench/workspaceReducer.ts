import { defaultQueryForSchema } from "../queryDraft";
import type {
  FileOverview,
  InspectionRoute,
  InspectorData,
  PaneId,
  QueryResult,
  RunTabRoute,
  WorkspaceSplitNode,
} from "../types";
import {
  inspectionRouteKey,
  normalizeFileTabRoute,
} from "./inspectionRoute";
import {
  getLeafPaneIds,
  removePaneNode,
  setSplitRatio,
  splitPaneNode,
} from "./layoutTree";
import {
  parquetPageCollectionKey,
  parquetPreviewScopeKeyForRoute,
} from "./previewScope";
import {
  findSessionPaneId,
  findTabPaneId,
} from "./workspaceSelectors";
import {
  type InspectionSessionMetadataState,
  type InspectionSessionState,
  type InspectionTabState,
  type InspectorPaneState,
  type InspectorWorkspaceState,
} from "./workspaceState";
import type { InspectorWorkspaceAction } from "./workspaceActions";
import {
  addWorkspaceRoot,
  failWorkspaceEntryLoad,
  finishWorkspaceEntryLoad,
  focusExistingWorkspaceSession,
  removeWorkspaceRoot,
  startWorkspaceEntryLoad,
} from "./workspaceRootReducer";

const INITIAL_PANE_ID = "pane-1";
const DEFAULT_PAGE_SIZE = 100;
const MAX_VISIBLE_PANES = 2;

export type { InspectorWorkspaceAction } from "./workspaceActions";

export function createInspectorWorkspaceState(
  initialData?: InspectorData,
): InspectorWorkspaceState {
  const empty: InspectorWorkspaceState = {
    workspaceRoots: {},
    workspaceRootOrder: [],
    sessions: {},
    tabs: {},
    panes: {
      [INITIAL_PANE_ID]: {
        id: INITIAL_PANE_ID,
        tabIds: [],
        activeTabId: null,
      },
    },
    layout: { kind: "pane", paneId: INITIAL_PANE_ID },
    activePaneId: INITIAL_PANE_ID,
    opening: false,
    runningSessionId: null,
    error: null,
    errorCategory: null,
    nextPaneOrdinal: 2,
    nextSplitOrdinal: 1,
    nextTabOrdinal: 1,
  };
  if (!initialData?.overview) return empty;

  const opened = openSession(empty, {
    type: "session/opened",
    placement: "current",
    session: {
      overview: initialData.overview,
      openedAt: initialData.overview.modifiedAt,
      queryDraft: initialData.query?.sql
        ?? defaultQueryForSchema(initialData.overview.schema),
      latestRun: initialData.query,
      metadata: {
        rowGroups: initialData.rowGroups,
        rowGroupOffset: initialData.rowGroupOffset,
        rowGroupLimit: initialData.rowGroupLimit,
        rowGroupTotal: initialData.rowGroupTotal,
        columnChunks: initialData.columnChunks,
        pages: initialData.pages ?? {},
      },
    },
  });
  return initialData.query
    ? createRunTab(opened, initialData.overview.sessionId, initialData.query, false)
    : opened;
}

export function inspectorWorkspaceReducer(
  state: InspectorWorkspaceState,
  action: InspectorWorkspaceAction,
): InspectorWorkspaceState {
  switch (action.type) {
    case "workspace/open-started":
      if (state.opening || state.runningSessionId !== null) return state;
      return { ...state, opening: true, error: null, errorCategory: null };
    case "workspace/open-cancelled":
      return { ...state, opening: false };
    case "workspace/open-failed":
      return {
        ...state,
        opening: false,
        error: action.error,
        errorCategory: "sourceOpen",
      };
    case "workspace/set-error":
      return {
        ...state,
        error: action.error,
        errorCategory: action.error ? action.category ?? "sessionLifecycle" : null,
      };
    case "session/dismiss-error":
      return updateSession(state, action.sessionId, (session) => ({
        ...session,
        error: null,
        errorCategory: null,
      }));
    case "workspace-root/added":
      return addWorkspaceRoot(state, action.root);
    case "workspace-root/removed":
      return removeWorkspaceRoot(state, action.rootId);
    case "workspace-entry/load-started":
      return startWorkspaceEntryLoad(state, action);
    case "workspace-entry/load-succeeded":
      return finishWorkspaceEntryLoad(state, action);
    case "workspace-entry/load-failed":
      return failWorkspaceEntryLoad(state, action);
    case "workspace-entry/focus-existing":
      return focusExistingWorkspaceSession(
        state,
        action.sessionIds,
        action.sourceRevision,
        action.preferredPaneId,
      );
    case "session/opened":
      return openSession(state, action);
    case "pane/activate":
      return state.panes[action.paneId]
        ? { ...state, activePaneId: action.paneId }
        : state;
    case "tab/activate":
      return activateWorkspaceTab(state, action.paneId, action.tabId);
    case "tab/navigate":
      return navigateWorkspaceTab(state, action.sourceTabId, action.route);
    case "session/set-query-draft":
      return updateSession(state, action.sessionId, (session) => ({
        ...session,
        queryDraft: action.sql,
      }));
    case "session/set-scroll":
      return updateSession(state, action.sessionId, (session) => ({
        ...session,
        scrollByRoute: {
          ...session.scrollByRoute,
          [inspectionRouteKey(action.route)]: {
            top: nonNegativeFinite(action.top),
            left: nonNegativeFinite(action.left),
          },
        },
      }));
    case "metadata/row-groups-started":
      return updateSession(state, action.sessionId, (session) => ({
        ...session,
        pageRequest: null,
        busy: "row-groups",
        error: null,
        errorCategory: null,
      }));
    case "metadata/row-groups-loaded":
      return updateSession(state, action.sessionId, (session) => ({
        ...session,
        busy: session.busy === "row-groups" ? null : session.busy,
        error: null,
        errorCategory: null,
        metadata: {
          rowGroups: action.page.items,
          rowGroupOffset: action.page.offset,
          rowGroupLimit: action.page.limit,
          rowGroupTotal: action.page.total,
          columnChunks: {},
          pages: {},
        },
        pageRequest: null,
      }));
    case "metadata/column-chunks-started":
      return updateSession(state, action.sessionId, (session) => ({
        ...session,
        pageRequest: null,
        busy: "columns",
        error: null,
        errorCategory: null,
      }));
    case "metadata/column-chunks-loaded":
      return updateSession(state, action.sessionId, (session) => ({
        ...session,
        busy: session.busy === "columns" ? null : session.busy,
        error: null,
        errorCategory: null,
        metadata: {
          ...session.metadata,
          columnChunks: { [action.rowGroup]: action.page },
          pages: {},
        },
        pageRequest: null,
      }));
    case "metadata/pages-started":
      return updateSession(state, action.sessionId, (session) => ({
        ...session,
        pageRequest: {
          requestId: action.requestId,
          route: action.route,
          rowGroup: action.rowGroup,
          column: action.column,
          offset: action.offset,
        },
        busy: "pages",
        error: null,
        errorCategory: null,
      }));
    case "metadata/pages-loaded":
      return updateSession(state, action.sessionId, (session) => {
        const request = session.pageRequest;
        if (!request || request.requestId !== action.requestId) return session;
        const responseMatchesRequest = request.rowGroup === action.page.rowGroup
          && request.column === action.page.column;
        const route = request.route;
        const routeIsOpen = Object.values(state.tabs).some(
          (tab) => tab.sessionId === action.sessionId
            && inspectionRouteKey(tab.route) === inspectionRouteKey(route),
        );
        const isCurrentColumn = route.root === "file"
          && (route.file.page === "column-chunk" || route.file.page === "page")
          && route.file.rowGroup === action.page.rowGroup
          && route.file.column === action.page.column;
        let containsCurrentPage = true;
        if (route.root === "file" && route.file.page === "page") {
          const currentPage = route.file.parquetPage;
          containsCurrentPage = action.page.items.some(
            (page) => page.ordinal === currentPage,
          );
        }
        const retainWindow = routeIsOpen
          && responseMatchesRequest
          && isCurrentColumn
          && containsCurrentPage;
        return {
          ...session,
          busy: session.busy === "pages" ? null : session.busy,
          pageRequest: null,
          error: responseMatchesRequest ? null : session.error,
          errorCategory: responseMatchesRequest ? null : session.errorCategory,
          metadata: retainWindow
            ? {
                ...session.metadata,
                pages: {
                  [parquetPageCollectionKey(
                    action.page.rowGroup,
                    action.page.column,
                  )]: action.page,
                },
              }
            : session.metadata,
        };
      });
    case "metadata/pages-failed":
      return updateSession(state, action.sessionId, (session) => {
        const request = session.pageRequest;
        if (!request || request.requestId !== action.requestId) return session;
        const routeIsOpen = Object.values(state.tabs).some(
          (tab) => tab.sessionId === action.sessionId
            && inspectionRouteKey(tab.route) === inspectionRouteKey(request.route),
        );
        return {
          ...session,
          busy: session.busy === "pages" ? null : session.busy,
          pageRequest: null,
          error: routeIsOpen && pageRequestMatchesRoute(
            request,
            request.route,
          )
            ? action.error
            : session.error,
          errorCategory: routeIsOpen && pageRequestMatchesRoute(
            request,
            request.route,
          )
            ? "metadata"
            : session.errorCategory,
        };
      });
    case "preview/started":
      if (
        state.tabs[action.tabId]?.sessionId !== action.sessionId
        || state.tabs[action.tabId].kind !== "file"
        || parquetPreviewScopeKeyForRoute(state.tabs[action.tabId].route)
          !== action.scopeKey
      ) return state;
      return updateTab(
        updateSession(state, action.sessionId, (session) => ({
          ...session,
          busy: "preview",
          error: null,
          errorCategory: null,
        })),
        action.tabId,
        (tab) => tab.kind === "file" ? ({
          ...tab,
          preview: {
            requestId: action.requestId,
            scopeKey: action.scopeKey,
            data: null,
            loading: true,
            error: null,
          },
        }) : tab,
      );
    case "preview/loaded":
      if (
        state.tabs[action.tabId]?.sessionId !== action.sessionId
        || state.tabs[action.tabId].kind !== "file"
        || state.tabs[action.tabId].preview?.scopeKey !== action.scopeKey
        || state.tabs[action.tabId].preview?.requestId !== action.requestId
      ) return state;
      return updateTab(
        updateSession(state, action.sessionId, (session) => ({
          ...session,
          busy: session.busy === "preview" ? null : session.busy,
        })),
        action.tabId,
        (tab) => tab.kind === "file" ? ({
          ...tab,
          preview: {
            requestId: action.requestId,
            scopeKey: action.scopeKey,
            data: action.data,
            loading: false,
            error: null,
          },
        }) : tab,
      );
    case "preview/failed":
      if (
        state.tabs[action.tabId]?.sessionId !== action.sessionId
        || state.tabs[action.tabId].kind !== "file"
        || state.tabs[action.tabId].preview?.scopeKey !== action.scopeKey
        || state.tabs[action.tabId].preview?.requestId !== action.requestId
      ) return state;
      return updateTab(
        updateSession(state, action.sessionId, (session) => ({
          ...session,
          busy: session.busy === "preview" ? null : session.busy,
        })),
        action.tabId,
        (tab) => tab.kind === "file" ? ({
          ...tab,
          preview: {
            requestId: action.requestId,
            scopeKey: action.scopeKey,
            data: null,
            loading: false,
            error: action.error,
          },
        }) : tab,
      );
    case "preview/dismissed":
      if (
        state.tabs[action.tabId]?.sessionId !== action.sessionId
        || state.tabs[action.tabId].kind !== "file"
      ) return state;
      return updateTab(
        updateSession(state, action.sessionId, (session) => ({
          ...session,
          busy: session.busy === "preview" ? null : session.busy,
        })),
        action.tabId,
        (tab) => ({ ...tab, preview: null }),
      );
    case "session/request-failed":
      return updateSession(state, action.sessionId, (session) => ({
        ...session,
        busy: session.busy === action.busy ? null : session.busy,
        error: action.error,
        errorCategory: action.busy === "row-groups" || action.busy === "columns"
          ? "metadata"
          : session.errorCategory,
      }));
    case "run/started": {
      if (
        state.tabs[action.tabId]?.sessionId !== action.sessionId
        || state.tabs[action.tabId].kind !== "file"
      ) return state;
      const session = state.sessions[action.sessionId];
      if (
        state.opening
        || state.runningSessionId !== null
        || !session
        || session.busy !== null
      ) return state;
      return updateSession(
        { ...state, runningSessionId: action.sessionId },
        action.sessionId,
        (session) => ({
          ...session,
          busy: "query",
          error: null,
          errorCategory: null,
        }),
      );
    }
    case "run/succeeded": {
      if (state.runningSessionId !== action.sessionId) return state;
      const updated = updateSession(
        { ...state, runningSessionId: null },
        action.sessionId,
        (session) => ({
          ...session,
          latestRun: action.query,
          busy: null,
          error: null,
          errorCategory: null,
        }),
      );
      return createRunTab(updated, action.sessionId, action.query, true, action.tabId);
    }
    case "run/failed":
      if (state.runningSessionId !== action.sessionId) return state;
      return updateTab(updateSession(
        { ...state, runningSessionId: null },
        action.sessionId,
        (session) => ({
          ...session,
          busy: null,
          error: action.error,
          errorCategory: "query",
        }),
      ), action.tabId, (tab) => tab.kind === "file"
        ? { ...tab, route: { root: "query" }, preview: null }
        : tab);
    case "tab/move":
      return moveExistingTab(
        state,
        action.tabId,
        action.targetPaneId,
        action.targetIndex,
      );
    case "tab/move-to-new-column":
      return moveTabToNewColumn(state, action.tabId);
    case "tab/close": {
      const tab = state.tabs[action.tabId];
      if (!tab) return state;
      return state.runningSessionId === tab.sessionId
        ? state
        : closeWorkspaceTab(state, action.tabId);
    }
    case "layout/set-split-ratio":
      return {
        ...state,
        layout: setSplitRatio(state.layout, action.splitId, action.ratio),
      };
  }
}

function openSession(
  state: InspectorWorkspaceState,
  action: Extract<InspectorWorkspaceAction, { type: "session/opened" }>,
): InspectorWorkspaceState {
  const sessionId = action.session.overview.sessionId;
  if (!sessionId || state.sessions[sessionId]) {
    return { ...state, opening: false };
  }

  const copied = action.copyFromSessionId
    ? state.sessions[action.copyFromSessionId] ?? null
    : null;
  const latestRun = action.session.latestRun ?? null;
  const copiedFileTab = copied ? preferredFileTabForSession(state, copied.id) : null;
  const candidateRoute = action.session.route
    ?? copiedFileTab?.route
    ?? { root: "file", file: { page: "overview" } };
  const session: InspectionSessionState = {
    id: sessionId,
    overview: cloneOverview(action.session.overview),
    metadata: cloneMetadata(action.session.metadata ?? emptyMetadata()),
    queryDraft: action.session.queryDraft
      ?? copied?.queryDraft
      ?? latestRun?.sql
      ?? defaultQueryForSchema(action.session.overview.schema),
    latestRun,
    pageRequest: null,
    busy: null,
    error: null,
    errorCategory: null,
    openedAt: action.session.openedAt,
    duplicateOrdinal: nextDuplicateOrdinal(state, action.session.overview),
    scrollByRoute: {},
  };
  const page: InspectionTabState = {
    id: sessionId,
    sessionId,
    kind: "file",
    route: normalizeFileTabRoute(
      candidateRoute,
      action.session.overview,
    ),
    preview: null,
  };
  const withSession: InspectorWorkspaceState = {
    ...state,
    sessions: { ...state.sessions, [sessionId]: session },
    tabs: { ...state.tabs, [page.id]: page },
    opening: false,
    error: null,
    errorCategory: null,
  };

  const legacyOriginPaneId = copied
    ? findSessionPaneId(state, copied.id) ?? state.activePaneId
    : state.activePaneId;
  const directPlacement = typeof action.placement === "object"
    && action.placement.kind === "pane"
    ? action.placement
    : null;
  if (action.placement === "current" || directPlacement) {
    return appendTabToPane(
      withSession,
      directPlacement
        ? stablePaneFallback(state, directPlacement.paneId)
        : stablePaneFallback(state, legacyOriginPaneId),
      page.id,
    );
  }

  const originPaneId = typeof action.placement === "object"
    && action.placement.kind === "other-column"
    ? stablePaneFallback(state, action.placement.originPaneId)
    : stablePaneFallback(state, legacyOriginPaneId);

  const otherPaneId = getLeafPaneIds(state.layout).find(
    (paneId) => paneId !== originPaneId,
  );
  if (otherPaneId) return appendTabToPane(withSession, otherPaneId, page.id);
  if (getLeafPaneIds(state.layout).length >= MAX_VISIBLE_PANES) {
    return appendTabToPane(withSession, originPaneId, page.id);
  }

  const newPaneId = `pane-${state.nextPaneOrdinal}`;
  const splitId = `split-${state.nextSplitOrdinal}`;
  return {
    ...withSession,
    panes: {
      ...withSession.panes,
      [newPaneId]: {
        id: newPaneId,
        tabIds: [page.id],
        activeTabId: page.id,
      },
    },
    layout: splitPaneNode(
      state.layout,
      originPaneId,
      newPaneId,
      splitId,
      "vertical",
      50,
    ),
    activePaneId: newPaneId,
    nextPaneOrdinal: state.nextPaneOrdinal + 1,
    nextSplitOrdinal: state.nextSplitOrdinal + 1,
  };
}

function stablePaneFallback(
  state: InspectorWorkspaceState,
  preferredPaneId: PaneId,
): PaneId {
  return state.panes[preferredPaneId]
    ? preferredPaneId
    : getLeafPaneIds(state.layout)[0];
}

function appendTabToPane(
  state: InspectorWorkspaceState,
  paneId: PaneId,
  tabId: string,
): InspectorWorkspaceState {
  const originalPane = state.panes[paneId];
  const tab = state.tabs[tabId];
  if (!originalPane || !tab) return state;
  const tabIds = [
    ...originalPane.tabIds.filter((id) => id !== tabId),
    tabId,
  ];
  return {
    ...state,
    activePaneId: paneId,
    panes: {
      ...state.panes,
      [paneId]: {
        ...originalPane,
        tabIds,
        activeTabId: tabId,
      },
    },
  };
}

function activateWorkspaceTab(
  state: InspectorWorkspaceState,
  paneId: PaneId,
  tabId: string,
): InspectorWorkspaceState {
  const pane = state.panes[paneId];
  if (!state.tabs[tabId] || !pane?.tabIds.includes(tabId)) return state;
  return {
    ...state,
    activePaneId: paneId,
    panes: {
      ...state.panes,
      [paneId]: { ...pane, activeTabId: tabId },
    },
  };
}

function navigateWorkspaceTab(
  state: InspectorWorkspaceState,
  sourceTabId: string,
  requestedRoute: InspectionRoute,
): InspectorWorkspaceState {
  const sourceTab = state.tabs[sourceTabId];
  const session = sourceTab ? state.sessions[sourceTab.sessionId] : null;
  if (!sourceTab || !session) return state;

  if (requestedRoute.root === "run") {
    if (sourceTab.kind === "run") {
      return updateAndActivateTab(state, sourceTab.id, {
        ...sourceTab,
        route: requestedRoute,
      });
    }
    return state;
  }

  const fileTab = sourceTab.kind === "file"
    ? sourceTab
    : fileTabForSession(state, sourceTab.sessionId);
  if (!fileTab) return state;
  const route = normalizeFileTabRoute(requestedRoute, session.overview);
  const previousScope = parquetPreviewScopeKeyForRoute(fileTab.route);
  const nextScope = parquetPreviewScopeKeyForRoute(route);
  const navigated = updateAndActivateTab(state, fileTab.id, {
    ...fileTab,
    route,
    preview: previousScope === nextScope ? fileTab.preview : null,
  });
  return previousScope !== nextScope && session.busy === "preview"
    ? updateSession(navigated, session.id, (current) => ({
        ...current,
        busy: current.busy === "preview" ? null : current.busy,
      }))
    : navigated;
}

function createRunTab(
  state: InspectorWorkspaceState,
  sessionId: string,
  run: QueryResult,
  activate: boolean,
  sourceTabId?: string,
  route: RunTabRoute = { root: "run", page: "summary" },
): InspectorWorkspaceState {
  const session = state.sessions[sessionId];
  const sourceTab = sourceTabId ? state.tabs[sourceTabId] : null;
  const fileTab = sourceTab?.kind === "file"
    ? sourceTab
    : fileTabForSession(state, sessionId);
  const paneId = fileTab
    ? findTabPaneId(state, fileTab.id)
    : findSessionPaneId(state, sessionId);
  if (!session || !paneId) return state;

  const tabId = `run-tab-${state.nextTabOrdinal}`;
  const tab: InspectionTabState = {
    id: tabId,
    sessionId,
    kind: "run",
    route,
    run,
    preview: null,
  };
  const previousActivePaneId = state.activePaneId;
  const previousActiveTabId = state.panes[paneId]?.activeTabId ?? null;
  const appended = appendTabToPane({
    ...state,
    tabs: { ...state.tabs, [tabId]: tab },
    nextTabOrdinal: state.nextTabOrdinal + 1,
  }, paneId, tabId);
  if (activate) return appended;
  return {
    ...appended,
    activePaneId: previousActivePaneId,
    panes: {
      ...appended.panes,
      [paneId]: {
        ...appended.panes[paneId],
        activeTabId: previousActiveTabId,
      },
    },
  };
}

function updateAndActivateTab(
  state: InspectorWorkspaceState,
  tabId: string,
  tab: InspectionTabState,
): InspectorWorkspaceState {
  const paneId = findTabPaneId(state, tabId);
  if (!paneId) return state;
  return activateWorkspaceTab(updateTab(state, tabId, () => tab), paneId, tabId);
}

function fileTabForSession(
  state: InspectorWorkspaceState,
  sessionId: string,
): Extract<InspectionTabState, { kind: "file" }> | null {
  return Object.values(state.tabs).find(
    (tab): tab is Extract<InspectionTabState, { kind: "file" }> => (
      tab.sessionId === sessionId && tab.kind === "file"
    ),
  ) ?? null;
}

function moveTabToNewColumn(
  state: InspectorWorkspaceState,
  tabId: string,
): InspectorWorkspaceState {
  const sourcePaneId = findTabPaneId(state, tabId);
  if (
    !sourcePaneId
    || (state.panes[sourcePaneId]?.tabIds.length ?? 0) <= 1
    || getLeafPaneIds(state.layout).length >= MAX_VISIBLE_PANES
  ) return state;
  const newPaneId = `pane-${state.nextPaneOrdinal}`;
  const splitId = `split-${state.nextSplitOrdinal}`;
  const splitState: InspectorWorkspaceState = {
    ...state,
    panes: {
      ...state.panes,
      [newPaneId]: {
        id: newPaneId,
        tabIds: [],
        activeTabId: null,
      },
    },
    layout: splitPaneNode(
      state.layout,
      sourcePaneId,
      newPaneId,
      splitId,
      "vertical",
      50,
    ),
    nextPaneOrdinal: state.nextPaneOrdinal + 1,
    nextSplitOrdinal: state.nextSplitOrdinal + 1,
  };
  return moveExistingTab(splitState, tabId, newPaneId);
}

function moveExistingTab(
  state: InspectorWorkspaceState,
  tabId: string,
  targetPaneId: PaneId,
  targetIndex?: number,
): InspectorWorkspaceState {
  const tab = state.tabs[tabId];
  if (!tab || !state.panes[targetPaneId]) return state;
  const sourcePaneId = findTabPaneId(state, tabId);
  if (!sourcePaneId) return state;
  const source = state.panes[sourcePaneId];
  const target = state.panes[targetPaneId];
  const sourceIndex = source.tabIds.indexOf(tabId);
  const sourceTabs = source.tabIds.filter((id) => id !== tabId);
  const targetWithoutTab = sourcePaneId === targetPaneId
    ? sourceTabs
    : target.tabIds.filter((id) => id !== tabId);
  const insertionIndex = clampInsertionIndex(targetIndex, targetWithoutTab.length);
  const inserted = [
    ...targetWithoutTab.slice(0, insertionIndex),
    tabId,
    ...targetWithoutTab.slice(insertionIndex),
  ];
  let panes = { ...state.panes };
  if (sourcePaneId !== targetPaneId) {
    panes[sourcePaneId] = {
      ...source,
      tabIds: sourceTabs,
      activeTabId: nextActiveTab(source, sourceTabs, sourceIndex),
    };
  }
  panes[targetPaneId] = {
    ...target,
    tabIds: inserted,
    activeTabId: tabId,
  };
  return contractEmptyPanes({
    ...state,
    panes,
    activePaneId: targetPaneId,
  });
}

function closeWorkspaceTab(
  state: InspectorWorkspaceState,
  tabId: string,
): InspectorWorkspaceState {
  const tab = state.tabs[tabId];
  if (!tab) return state;
  const sourcePaneId = findTabPaneId(state, tabId);
  if (!sourcePaneId) {
    return removeTabRecord(state, tabId);
  }
  const source = state.panes[sourcePaneId];
  const sourceIndex = source.tabIds.indexOf(tabId);
  const tabIds = source.tabIds.filter((id) => id !== tabId);
  const ready = tab.preview?.loading
    ? updateSession(state, tab.sessionId, (session) => ({
        ...session,
        busy: session.busy === "preview" ? null : session.busy,
      }))
    : state;
  return contractEmptyPanes(removeTabRecord({
    ...ready,
    panes: {
      ...ready.panes,
      [sourcePaneId]: {
        ...source,
        tabIds,
        activeTabId: nextActiveTab(source, tabIds, sourceIndex),
      },
    },
  }, tabId));
}

function removeTabRecord(
  state: InspectorWorkspaceState,
  tabId: string,
): InspectorWorkspaceState {
  const tab = state.tabs[tabId];
  if (!tab) return state;
  const tabs = { ...state.tabs };
  delete tabs[tabId];
  const hasSessionReference = Object.values(tabs).some(
    (candidate) => candidate.sessionId === tab.sessionId,
  );
  if (hasSessionReference) return { ...state, tabs };
  const sessions = { ...state.sessions };
  delete sessions[tab.sessionId];
  return {
    ...state,
    tabs,
    sessions,
    runningSessionId: state.runningSessionId === tab.sessionId
      ? null
      : state.runningSessionId,
  };
}

function preferredFileTabForSession(
  state: InspectorWorkspaceState,
  sessionId: string,
): Extract<InspectionTabState, { kind: "file" }> | null {
  const activePane = state.panes[state.activePaneId];
  const activeTab = activePane?.activeTabId
    ? state.tabs[activePane.activeTabId]
    : null;
  if (activeTab?.sessionId === sessionId && activeTab.kind === "file") {
    return activeTab;
  }
  for (const paneId of getLeafPaneIds(state.layout)) {
    for (const tabId of state.panes[paneId]?.tabIds ?? []) {
      const tab = state.tabs[tabId];
      if (tab?.sessionId === sessionId && tab.kind === "file") return tab;
    }
  }
  return null;
}

function contractEmptyPanes(
  state: InspectorWorkspaceState,
): InspectorWorkspaceState {
  let layout = state.layout;
  let panes = state.panes;
  for (const paneId of getLeafPaneIds(layout)) {
    if (getLeafPaneIds(layout).length <= 1) break;
    if ((panes[paneId]?.tabIds.length ?? 0) > 0) continue;
    const contracted = removePaneNode(layout, paneId);
    if (!contracted) continue;
    layout = contracted;
    panes = { ...panes };
    delete panes[paneId];
  }
  const leafIds = getLeafPaneIds(layout);
  const activePaneId = leafIds.includes(state.activePaneId)
    ? state.activePaneId
    : leafIds[0];
  return { ...state, layout, panes, activePaneId };
}

function updateSession(
  state: InspectorWorkspaceState,
  sessionId: string,
  update: (session: InspectionSessionState) => InspectionSessionState,
): InspectorWorkspaceState {
  const session = state.sessions[sessionId];
  if (!session) return state;
  return {
    ...state,
    sessions: { ...state.sessions, [sessionId]: update(session) },
  };
}

function updateTab(
  state: InspectorWorkspaceState,
  tabId: string,
  update: (tab: InspectionTabState) => InspectionTabState,
): InspectorWorkspaceState {
  const tab = state.tabs[tabId];
  if (!tab) return state;
  return {
    ...state,
    tabs: { ...state.tabs, [tabId]: update(tab) },
  };
}

function nextDuplicateOrdinal(
  state: InspectorWorkspaceState,
  overview: FileOverview,
) {
  return Object.values(state.sessions).reduce(
    (maximum, session) => (
      session.overview.sourcePath === overview.sourcePath
      && session.overview.sourceRevision === overview.sourceRevision
        ? Math.max(maximum, session.duplicateOrdinal)
        : maximum
    ),
    0,
  ) + 1;
}

function cloneOverview(overview: FileOverview): FileOverview {
  return {
    ...overview,
    codecSummary: [...overview.codecSummary],
    schema: overview.schema.map(cloneSchemaField),
    warnings: [...overview.warnings],
  };
}

function cloneSchemaField(field: FileOverview["schema"][number]): FileOverview["schema"][number] {
  return {
    ...field,
    children: field.children?.map(cloneSchemaField),
  };
}

function cloneMetadata(
  metadata: InspectionSessionMetadataState,
): InspectionSessionMetadataState {
  return {
    ...metadata,
    rowGroups: [...metadata.rowGroups],
    columnChunks: Object.fromEntries(
      Object.entries(metadata.columnChunks).map(([rowGroup, page]) => [
        rowGroup,
        { ...page, items: [...page.items] },
      ]),
    ),
    pages: Object.fromEntries(
      Object.entries(metadata.pages ?? {}).map(([key, page]) => [
        key,
        { ...page, items: page.items.map((item) => ({ ...item })), warnings: [...page.warnings] },
      ]),
    ),
  };
}

function emptyMetadata(): InspectionSessionMetadataState {
  return {
    rowGroups: [],
    rowGroupOffset: 0,
    rowGroupLimit: DEFAULT_PAGE_SIZE,
    rowGroupTotal: 0,
    columnChunks: {},
    pages: {},
  };
}

function pageRequestMatchesRoute(
  request: NonNullable<InspectionSessionState["pageRequest"]>,
  route: InspectionRoute,
): boolean {
  return route.root === "file"
    && (route.file.page === "column-chunk" || route.file.page === "page")
    && route.file.rowGroup === request.rowGroup
    && route.file.column === request.column;
}

function nextActiveTab(
  previousPane: InspectorPaneState,
  remainingTabIds: string[],
  removedIndex: number,
) {
  if (
    previousPane.activeTabId
    && previousPane.activeTabId !== previousPane.tabIds[removedIndex]
    && remainingTabIds.includes(previousPane.activeTabId)
  ) return previousPane.activeTabId;
  return remainingTabIds[
    Math.min(removedIndex, remainingTabIds.length - 1)
  ] ?? null;
}

function clampInsertionIndex(index: number | undefined, length: number) {
  if (index === undefined || !Number.isFinite(index)) return length;
  return Math.min(length, Math.max(0, Math.round(index)));
}

function nonNegativeFinite(value: number) {
  return Number.isFinite(value) ? Math.max(0, value) : 0;
}
