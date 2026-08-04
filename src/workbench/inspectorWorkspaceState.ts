import { defaultQueryForSchema } from "../queryDraft";
import type {
  ColumnChunk,
  ColumnChunkPage,
  FileOverview,
  InspectionRoute,
  InspectionSessionBinding,
  InspectionTabBinding,
  InspectorActions,
  InspectorData,
  InspectorUiState,
  PaneId,
  ParquetDataPreview,
  ParquetPagePage,
  ParquetPreviewScope,
  QueryResult,
  RowGroup,
  SectionKey,
  WorkspacePaneBinding,
  WorkspaceEntry,
  WorkspaceEntryBinding,
  WorkspaceEntryCollectionBinding,
  WorkspaceEntryLoadStatus,
  WorkspaceEntryPage,
  WorkspaceRoot,
  WorkspaceRootBinding,
  WorkspaceSplitNode,
} from "../types";

const INITIAL_PANE_ID = "pane-1";
const DEFAULT_PAGE_SIZE = 100;
const MAX_VISIBLE_PANES = 2;
const MAX_WORKSPACE_ENTRIES_PER_PARENT = 500;
const MAX_WORKSPACE_ENTRIES_PER_ROOT = 2_000;
const ROOT_COLLECTION_KEY = "@root";

export interface ScrollPosition {
  top: number;
  left: number;
}

export interface InspectionSessionMetadataState {
  rowGroups: RowGroup[];
  rowGroupOffset: number;
  rowGroupLimit: number;
  rowGroupTotal: number;
  /** Retains only the currently reachable bounded Column Chunk page. */
  columnChunks: Record<number, ColumnChunkPage>;
  /** Retains only the currently reachable bounded physical Page window. */
  pages: Record<string, ParquetPagePage>;
}

export type InspectionSessionBusy =
  | "row-groups"
  | "columns"
  | "pages"
  | "preview"
  | "query"
  | null;

export interface InspectionSessionState {
  id: string;
  overview: FileOverview;
  metadata: InspectionSessionMetadataState;
  route: InspectionRoute;
  queryDraft: string;
  latestRun: QueryResult | null;
  preview: InspectorData["preview"];
  /** Identifies the only Page inventory request allowed to mutate this Session. */
  pageRequest: {
    requestId: string;
    rowGroup: number;
    column: number;
    offset: number;
  } | null;
  busy: InspectionSessionBusy;
  error: string | null;
  openedAt: string;
  duplicateOrdinal: number;
  scrollByRoute: Record<string, ScrollPosition>;
}

export interface InspectorPaneState {
  id: PaneId;
  tabIds: string[];
  activeTabId: string | null;
}

export interface WorkspaceEntryCollectionState {
  status: WorkspaceEntryLoadStatus;
  items: WorkspaceEntry[];
  nextCursor: string | null;
  truncated: boolean;
  error: string | null;
  requestId: string | null;
  requestedCursor: string | null;
  generation: number | null;
}

export interface WorkspaceRootState {
  root: WorkspaceRoot;
  generation: number | null;
  collections: Record<string, WorkspaceEntryCollectionState>;
}

export interface InspectorWorkspaceState {
  workspaceRoots: Record<string, WorkspaceRootState>;
  workspaceRootOrder: string[];
  sessions: Record<string, InspectionSessionState>;
  panes: Record<PaneId, InspectorPaneState>;
  layout: WorkspaceSplitNode;
  activePaneId: PaneId;
  opening: boolean;
  runningSessionId: string | null;
  error: string | null;
  /** Monotonic identifiers keep reducer-created layout deterministic. */
  nextPaneOrdinal: number;
  nextSplitOrdinal: number;
}

export interface InspectionSessionSeed {
  overview: FileOverview;
  openedAt: string;
  metadata?: InspectionSessionMetadataState;
  route?: InspectionRoute;
  queryDraft?: string;
  latestRun?: QueryResult | null;
}

export type SessionOpenPlacement =
  | "current"
  | "other-column"
  | { kind: "pane"; paneId: PaneId }
  | { kind: "other-column"; originPaneId: PaneId };

export function resolveWorkspaceEntryPlacement(
  state: InspectorWorkspaceState,
  preferredPaneId: PaneId,
  openToSide: boolean,
): { targetPaneId: PaneId; placement: SessionOpenPlacement } {
  const targetPaneId = state.panes[preferredPaneId]
    ? preferredPaneId
    : getLeafPaneIds(state.layout)[0];
  const placement = openToSide
    && (state.panes[targetPaneId]?.tabIds.length ?? 0) > 0
    ? { kind: "other-column" as const, originPaneId: targetPaneId }
    : { kind: "pane" as const, paneId: targetPaneId };
  return { targetPaneId, placement };
}

export type InspectorWorkspaceAction =
  | { type: "workspace/open-started" }
  | { type: "workspace/open-cancelled" }
  | { type: "workspace/open-failed"; error: string }
  | { type: "workspace/set-error"; error: string | null }
  | {
      type: "session/opened";
      session: InspectionSessionSeed;
      placement: SessionOpenPlacement;
      /** Copies only draft and route; evidence and Run remain session-local. */
      copyFromSessionId?: string;
    }
  | { type: "workspace-root/added"; root: WorkspaceRoot }
  | { type: "workspace-root/removed"; rootId: string }
  | {
      type: "workspace-entry/load-started";
      rootId: string;
      parentEntryId?: string;
      cursor?: string;
      requestId: string;
    }
  | {
      type: "workspace-entry/load-succeeded";
      rootId: string;
      parentEntryId?: string;
      cursor?: string;
      requestId: string;
      page: WorkspaceEntryPage;
    }
  | {
      type: "workspace-entry/load-failed";
      rootId: string;
      parentEntryId?: string;
      requestId: string;
      error: string;
    }
  | {
      type: "workspace-entry/focus-existing";
      sessionIds: string[];
      sourceRevision: string;
      preferredPaneId: PaneId;
    }
  | { type: "pane/activate"; paneId: PaneId }
  | { type: "tab/activate"; paneId: PaneId; sessionId: string }
  | { type: "session/navigate"; sessionId: string; route: InspectionRoute }
  | { type: "session/set-query-draft"; sessionId: string; sql: string }
  | {
      type: "session/set-scroll";
      sessionId: string;
      route: InspectionRoute;
      top: number;
      left: number;
    }
  | { type: "metadata/row-groups-started"; sessionId: string }
  | {
      type: "metadata/row-groups-loaded";
      sessionId: string;
      page: {
        items: RowGroup[];
        offset: number;
        limit: number;
        total: number;
      };
    }
  | {
      type: "metadata/column-chunks-started";
      sessionId: string;
    }
  | {
      type: "metadata/column-chunks-loaded";
      sessionId: string;
      rowGroup: number;
      page: ColumnChunkPage;
    }
  | {
      type: "metadata/pages-started";
      sessionId: string;
      requestId: string;
      rowGroup: number;
      column: number;
      offset: number;
    }
  | {
      type: "metadata/pages-loaded";
      sessionId: string;
      requestId: string;
      page: ParquetPagePage;
    }
  | {
      type: "metadata/pages-failed";
      sessionId: string;
      requestId: string;
      error: string;
    }
  | {
      type: "preview/started";
      sessionId: string;
      requestId: string;
      scopeKey: string;
    }
  | {
      type: "preview/loaded";
      sessionId: string;
      requestId: string;
      scopeKey: string;
      data: ParquetDataPreview;
    }
  | {
      type: "preview/failed";
      sessionId: string;
      requestId: string;
      scopeKey: string;
      error: string;
    }
  | { type: "preview/dismissed"; sessionId: string }
  | {
      type: "session/request-failed";
      sessionId: string;
      busy: Extract<InspectionSessionBusy, "row-groups" | "columns">;
      error: string;
    }
  | { type: "run/started"; sessionId: string }
  | { type: "run/succeeded"; sessionId: string; query: QueryResult }
  | { type: "run/failed"; sessionId: string; error: string }
  | {
      type: "tab/move";
      sessionId: string;
      targetPaneId: PaneId;
      targetIndex?: number;
    }
  | { type: "tab/move-to-new-column"; sessionId: string }
  | { type: "tab/close"; sessionId: string }
  | { type: "layout/set-split-ratio"; splitId: string; ratio: number };

export interface ProjectedInspectionSession {
  tab: InspectionTabBinding;
  route: InspectionRoute;
  data: InspectorData;
  ui: InspectorUiState;
}

export interface ProjectedWorkspacePane {
  id: PaneId;
  tabs: InspectionTabBinding[];
  activeTabId: string | null;
  activeSession: ProjectedInspectionSession | null;
}

export function createInspectorWorkspaceState(
  initialData?: InspectorData,
): InspectorWorkspaceState {
  const empty: InspectorWorkspaceState = {
    workspaceRoots: {},
    workspaceRootOrder: [],
    sessions: {},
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
    nextPaneOrdinal: 2,
    nextSplitOrdinal: 1,
  };
  if (!initialData?.overview) return empty;

  return openSession(empty, {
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
}

export function inspectorWorkspaceReducer(
  state: InspectorWorkspaceState,
  action: InspectorWorkspaceAction,
): InspectorWorkspaceState {
  switch (action.type) {
    case "workspace/open-started":
      return { ...state, opening: true, error: null };
    case "workspace/open-cancelled":
      return { ...state, opening: false };
    case "workspace/open-failed":
      return { ...state, opening: false, error: action.error };
    case "workspace/set-error":
      return { ...state, error: action.error };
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
    case "tab/activate": {
      const pane = state.panes[action.paneId];
      if (!pane?.tabIds.includes(action.sessionId)) return state;
      return {
        ...state,
        activePaneId: action.paneId,
        panes: {
          ...state.panes,
          [action.paneId]: { ...pane, activeTabId: action.sessionId },
        },
      };
    }
    case "session/navigate":
      return updateSession(state, action.sessionId, (session) => {
        const route = normalizeInspectionRoute(
          action.route,
          session.overview,
          session.latestRun,
        );
        const routeChanged = inspectionRouteKey(route)
          !== inspectionRouteKey(session.route);
        return {
          ...session,
          route,
          preview: routeChanged ? null : session.preview,
          busy: routeChanged && session.busy === "preview" ? null : session.busy,
        };
      });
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
      }));
    case "metadata/row-groups-loaded":
      return updateSession(state, action.sessionId, (session) => ({
        ...session,
        busy: session.busy === "row-groups" ? null : session.busy,
        error: null,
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
      }));
    case "metadata/column-chunks-loaded":
      return updateSession(state, action.sessionId, (session) => ({
        ...session,
        busy: session.busy === "columns" ? null : session.busy,
        error: null,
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
          rowGroup: action.rowGroup,
          column: action.column,
          offset: action.offset,
        },
        busy: "pages",
        error: null,
      }));
    case "metadata/pages-loaded":
      return updateSession(state, action.sessionId, (session) => {
        const request = session.pageRequest;
        if (!request || request.requestId !== action.requestId) return session;
        const responseMatchesRequest = request.rowGroup === action.page.rowGroup
          && request.column === action.page.column;
        const route = session.route;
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
        const retainWindow = responseMatchesRequest
          && isCurrentColumn
          && containsCurrentPage;
        return {
          ...session,
          busy: session.busy === "pages" ? null : session.busy,
          pageRequest: null,
          error: responseMatchesRequest ? null : session.error,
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
        return {
          ...session,
          busy: session.busy === "pages" ? null : session.busy,
          pageRequest: null,
          error: pageRequestMatchesRoute(request, session.route)
            ? action.error
            : session.error,
        };
      });
    case "preview/started":
      return updateSession(state, action.sessionId, (session) => {
        if (parquetPreviewScopeKeyForRoute(session.route) !== action.scopeKey) {
          return session;
        }
        return {
          ...session,
          busy: "preview",
          error: null,
          preview: {
            requestId: action.requestId,
            scopeKey: action.scopeKey,
            data: null,
            loading: true,
            error: null,
          },
        };
      });
    case "preview/loaded":
      return updateSession(state, action.sessionId, (session) => {
        if (
          session.preview?.scopeKey !== action.scopeKey
          || session.preview.requestId !== action.requestId
        ) return session;
        return {
          ...session,
          busy: session.busy === "preview" ? null : session.busy,
          preview: {
            requestId: action.requestId,
            scopeKey: action.scopeKey,
            data: action.data,
            loading: false,
            error: null,
          },
        };
      });
    case "preview/failed":
      return updateSession(state, action.sessionId, (session) => {
        if (
          session.preview?.scopeKey !== action.scopeKey
          || session.preview.requestId !== action.requestId
        ) return session;
        return {
          ...session,
          busy: session.busy === "preview" ? null : session.busy,
          preview: {
            requestId: action.requestId,
            scopeKey: action.scopeKey,
            data: null,
            loading: false,
            error: action.error,
          },
        };
      });
    case "preview/dismissed":
      return updateSession(state, action.sessionId, (session) => ({
        ...session,
        busy: session.busy === "preview" ? null : session.busy,
        preview: null,
      }));
    case "session/request-failed":
      return updateSession(state, action.sessionId, (session) => ({
        ...session,
        busy: session.busy === action.busy ? null : session.busy,
        error: action.error,
      }));
    case "run/started": {
      if (!state.sessions[action.sessionId]) return state;
      if (
        state.runningSessionId !== null
        && state.runningSessionId !== action.sessionId
      ) return state;
      return updateSession(
        { ...state, runningSessionId: action.sessionId },
        action.sessionId,
        (session) => ({
          ...session,
          preview: null,
          busy: "query",
          error: null,
        }),
      );
    }
    case "run/succeeded":
      if (state.runningSessionId !== action.sessionId) return state;
      return updateSession(
        { ...state, runningSessionId: null },
        action.sessionId,
        (session) => ({
          ...session,
          latestRun: action.query,
          route: { root: "run", page: "summary" },
          preview: null,
          busy: null,
          error: null,
        }),
      );
    case "run/failed":
      if (state.runningSessionId !== action.sessionId) return state;
      return updateSession(
        { ...state, runningSessionId: null },
        action.sessionId,
        (session) => ({
          ...session,
          route: { root: "query" },
          preview: null,
          busy: null,
          error: action.error,
        }),
      );
    case "tab/move":
      return moveExistingTab(
        state,
        action.sessionId,
        action.targetPaneId,
        action.targetIndex,
      );
    case "tab/move-to-new-column":
      return moveTabToNewColumn(state, action.sessionId);
    case "tab/close":
      return state.runningSessionId === action.sessionId
        ? state
        : closeSession(state, action.sessionId);
    case "layout/set-split-ratio":
      return {
        ...state,
        layout: setSplitRatio(state.layout, action.splitId, action.ratio),
      };
  }
}

export function getWorkspaceRootState(
  state: InspectorWorkspaceState,
  rootId: string,
): WorkspaceRootState | null {
  return state.workspaceRoots[rootId] ?? null;
}

export function projectWorkspaceRootBindings(
  state: InspectorWorkspaceState,
): WorkspaceRootBinding[] {
  return state.workspaceRootOrder
    .map((rootId) => state.workspaceRoots[rootId])
    .filter((root): root is WorkspaceRootState => Boolean(root))
    .map((root) => ({
      ...root.root,
      entries: projectWorkspaceEntryCollection(root, undefined, new Set()),
    }));
}

/**
 * Chooses an exact-revision Session without relying on native result order.
 * The preferred Pane wins; remaining candidates follow Split/Tab order.
 */
export function findWorkspaceActivationSession(
  state: InspectorWorkspaceState,
  sessionIds: readonly string[],
  sourceRevision: string,
  preferredPaneId: PaneId,
  excludedSessionIds: ReadonlySet<string> = EMPTY_SESSION_ID_SET,
): { paneId: PaneId; sessionId: string } | null {
  const candidates = new Set(
    sessionIds.filter((sessionId) => !excludedSessionIds.has(sessionId)),
  );
  const paneOrder = getLeafPaneIds(state.layout);
  const orderedPaneIds = state.panes[preferredPaneId]
    ? [preferredPaneId, ...paneOrder.filter((paneId) => paneId !== preferredPaneId)]
    : paneOrder;
  for (const paneId of orderedPaneIds) {
    const pane = state.panes[paneId];
    if (!pane) continue;
    if (paneId === preferredPaneId && pane.activeTabId) {
      const activeSession = state.sessions[pane.activeTabId];
      if (
        candidates.has(pane.activeTabId)
        && activeSession?.overview.sourceRevision === sourceRevision
      ) {
        return { paneId, sessionId: pane.activeTabId };
      }
    }
    for (const sessionId of pane.tabIds) {
      const session = state.sessions[sessionId];
      if (
        candidates.has(sessionId)
        && session?.overview.sourceRevision === sourceRevision
      ) {
        return { paneId, sessionId };
      }
    }
  }
  return null;
}

export function getSessionState(
  state: InspectorWorkspaceState,
  sessionId: string,
): InspectionSessionState | null {
  return state.sessions[sessionId] ?? null;
}

export function getPaneState(
  state: InspectorWorkspaceState,
  paneId: PaneId,
): InspectorPaneState | null {
  return state.panes[paneId] ?? null;
}

export function findSessionPaneId(
  state: InspectorWorkspaceState,
  sessionId: string,
): PaneId | null {
  return getLeafPaneIds(state.layout).find(
    (paneId) => state.panes[paneId]?.tabIds.includes(sessionId),
  ) ?? null;
}

export function getActiveSessionState(
  state: InspectorWorkspaceState,
): InspectionSessionState | null {
  const pane = state.panes[state.activePaneId];
  return pane?.activeTabId ? state.sessions[pane.activeTabId] ?? null : null;
}

export function projectSessionState(
  state: InspectorWorkspaceState,
  sessionId: string,
): ProjectedInspectionSession | null {
  const session = state.sessions[sessionId];
  if (!session) return null;
  const selectedRowGroup = selectedRowGroupFromRoute(session.route);
  const selectedColumn = selectedColumnFromRoute(session, session.route);
  return {
    tab: projectInspectionTab(session),
    route: session.route,
    data: {
      overview: session.overview,
      rowGroups: session.metadata.rowGroups,
      rowGroupOffset: session.metadata.rowGroupOffset,
      rowGroupLimit: session.metadata.rowGroupLimit,
      rowGroupTotal: session.metadata.rowGroupTotal,
      columnChunks: session.metadata.columnChunks,
      pages: session.metadata.pages,
      preview: session.preview,
      query: session.latestRun,
    },
    ui: {
      activeSection: sectionFromRoute(session.route),
      selectedRowGroup,
      selectedColumn,
      queryDraft: session.queryDraft,
      busy: session.busy,
      error: session.error,
    },
  };
}

export function projectPaneState(
  state: InspectorWorkspaceState,
  paneId: PaneId,
): ProjectedWorkspacePane | null {
  const pane = state.panes[paneId];
  if (!pane) return null;
  return {
    id: pane.id,
    tabs: pane.tabIds
      .map((sessionId) => state.sessions[sessionId])
      .filter((session): session is InspectionSessionState => Boolean(session))
      .map(projectInspectionTab),
    activeTabId: pane.activeTabId,
    activeSession: pane.activeTabId
      ? projectSessionState(state, pane.activeTabId)
      : null,
  };
}

export function projectWorkspacePanes(
  state: InspectorWorkspaceState,
): ProjectedWorkspacePane[] {
  return getLeafPaneIds(state.layout)
    .map((paneId) => projectPaneState(state, paneId))
    .filter((pane): pane is ProjectedWorkspacePane => Boolean(pane));
}

export function projectWorkspacePaneBindings(
  state: InspectorWorkspaceState,
  actionsForSession: (sessionId: string) => InspectorActions,
): WorkspacePaneBinding[] {
  return projectWorkspacePanes(state).map((pane) => ({
    ...pane,
    activeSession: pane.activeSession
      ? {
          ...pane.activeSession,
          actions: actionsForSession(pane.activeSession.tab.sessionId),
        } satisfies InspectionSessionBinding
      : null,
  }));
}

export function workspaceBusy(
  state: InspectorWorkspaceState,
): InspectorUiState["busy"] {
  if (state.opening) return "opening";
  if (state.runningSessionId) return "query";
  return getActiveSessionState(state)?.busy ?? null;
}

export function projectInspectionTab(
  session: InspectionSessionState,
): InspectionTabBinding {
  return {
    sessionId: session.id,
    sourceName: session.overview.sourceName,
    sourcePath: session.overview.sourcePath,
    sourceRevision: session.overview.sourceRevision,
    fileSize: session.overview.fileSize,
    modifiedAt: session.overview.modifiedAt,
    openedAt: session.openedAt,
    duplicateOrdinal: session.duplicateOrdinal,
  };
}

export function inspectionRouteKey(route: InspectionRoute): string {
  if (route.root === "query") return "query";
  if (route.root === "run") return `run/${route.page}`;
  switch (route.file.page) {
    case "schema-field":
      return `file/schema/${route.file.fieldId}`;
    case "row-group":
      return `file/row-groups/${route.file.rowGroup}`;
    case "column-chunk":
      return `file/row-groups/${route.file.rowGroup}/columns/${route.file.column}`;
    case "page":
      return `file/row-groups/${route.file.rowGroup}/columns/${route.file.column}/pages/${route.file.parquetPage}`;
    default:
      return `file/${route.file.page}`;
  }
}

export function normalizeInspectionRoute(
  route: InspectionRoute,
  overview: FileOverview,
  latestRun: QueryResult | null,
): InspectionRoute {
  if (route.root === "query") return route;
  if (route.root === "run") return latestRun ? route : { root: "query" };

  switch (route.file.page) {
    case "schema-field":
      return schemaContainsField(overview.schema, route.file.fieldId)
        ? route
        : { root: "file", file: { page: "schema" } };
    case "row-group":
      return validOrdinal(route.file.rowGroup, overview.rowGroupCount)
        ? route
        : { root: "file", file: { page: "row-groups" } };
    case "column-chunk":
      if (!validOrdinal(route.file.rowGroup, overview.rowGroupCount)) {
        return { root: "file", file: { page: "row-groups" } };
      }
      return validOrdinal(route.file.column, overview.leafColumnCount)
        ? route
        : {
            root: "file",
            file: { page: "row-group", rowGroup: route.file.rowGroup },
          };
    case "page":
      if (!validOrdinal(route.file.rowGroup, overview.rowGroupCount)) {
        return { root: "file", file: { page: "row-groups" } };
      }
      if (!validOrdinal(route.file.column, overview.leafColumnCount)) {
        return {
          root: "file",
          file: { page: "row-group", rowGroup: route.file.rowGroup },
        };
      }
      return Number.isSafeInteger(route.file.parquetPage)
        && route.file.parquetPage >= 0
        ? route
        : {
            root: "file",
            file: {
              page: "column-chunk",
              rowGroup: route.file.rowGroup,
              column: route.file.column,
            },
          };
    default:
      return route;
  }
}

/**
 * A physical Page ordinal is Revision-scoped. A fresh read may preserve the
 * Column Chunk coordinate, but it must not claim the old Revision's Page.
 */
export function routeForLatestRevision(
  sourceRoute: InspectionRoute,
  overview: FileOverview,
): InspectionRoute {
  if (sourceRoute.root === "file" && sourceRoute.file.page === "page") {
    return normalizeInspectionRoute({
      root: "file",
      file: {
        page: "column-chunk",
        rowGroup: sourceRoute.file.rowGroup,
        column: sourceRoute.file.column,
      },
    }, overview, null);
  }
  return normalizeInspectionRoute(sourceRoute, overview, null);
}

/** Generic tree helper; the reducer separately enforces its current two-leaf cap. */
export function splitPaneNode(
  node: WorkspaceSplitNode,
  targetPaneId: PaneId,
  newPaneId: PaneId,
  splitId: string,
  orientation: "horizontal" | "vertical" = "vertical",
  ratio = 50,
): WorkspaceSplitNode {
  if (node.kind === "pane") {
    if (node.paneId !== targetPaneId) return node;
    return {
      kind: "split",
      id: splitId,
      orientation,
      ratio: clampSplitRatio(ratio),
      first: node,
      second: { kind: "pane", paneId: newPaneId },
    };
  }
  return {
    ...node,
    first: splitPaneNode(
      node.first,
      targetPaneId,
      newPaneId,
      splitId,
      orientation,
      ratio,
    ),
    second: splitPaneNode(
      node.second,
      targetPaneId,
      newPaneId,
      splitId,
      orientation,
      ratio,
    ),
  };
}

export function removePaneNode(
  node: WorkspaceSplitNode,
  paneId: PaneId,
): WorkspaceSplitNode | null {
  if (node.kind === "pane") return node.paneId === paneId ? null : node;
  const first = removePaneNode(node.first, paneId);
  const second = removePaneNode(node.second, paneId);
  if (!first) return second;
  if (!second) return first;
  return { ...node, first, second };
}

export function getLeafPaneIds(node: WorkspaceSplitNode): PaneId[] {
  return node.kind === "pane"
    ? [node.paneId]
    : [...getLeafPaneIds(node.first), ...getLeafPaneIds(node.second)];
}

export function setSplitRatio(
  node: WorkspaceSplitNode,
  splitId: string,
  ratio: number,
): WorkspaceSplitNode {
  if (node.kind === "pane") return node;
  if (node.id === splitId) return { ...node, ratio: clampSplitRatio(ratio) };
  return {
    ...node,
    first: setSplitRatio(node.first, splitId, ratio),
    second: setSplitRatio(node.second, splitId, ratio),
  };
}

function addWorkspaceRoot(
  state: InspectorWorkspaceState,
  root: WorkspaceRoot,
): InspectorWorkspaceState {
  if (!root.rootId) return state;
  const current = state.workspaceRoots[root.rootId];
  if (current) {
    return {
      ...state,
      workspaceRoots: {
        ...state.workspaceRoots,
        [root.rootId]: { ...current, root: { ...root } },
      },
      opening: false,
      error: null,
    };
  }
  return {
    ...state,
    workspaceRoots: {
      ...state.workspaceRoots,
      [root.rootId]: {
        root: { ...root },
        generation: null,
        collections: {},
      },
    },
    workspaceRootOrder: [...state.workspaceRootOrder, root.rootId],
    opening: false,
    error: null,
  };
}

function removeWorkspaceRoot(
  state: InspectorWorkspaceState,
  rootId: string,
): InspectorWorkspaceState {
  if (!state.workspaceRoots[rootId]) return state;
  const workspaceRoots = { ...state.workspaceRoots };
  delete workspaceRoots[rootId];
  return {
    ...state,
    workspaceRoots,
    workspaceRootOrder: state.workspaceRootOrder.filter((id) => id !== rootId),
  };
}

function startWorkspaceEntryLoad(
  state: InspectorWorkspaceState,
  action: Extract<
    InspectorWorkspaceAction,
    { type: "workspace-entry/load-started" }
  >,
): InspectorWorkspaceState {
  const root = state.workspaceRoots[action.rootId];
  if (!root) return state;
  const key = workspaceCollectionKey(action.parentEntryId);
  const previous = root.collections[key] ?? emptyWorkspaceEntryCollection();
  if (action.cursor !== undefined && previous.nextCursor !== action.cursor) {
    return state;
  }
  const refreshesRoot = action.parentEntryId === undefined
    && action.cursor === undefined;
  const loadingCollection = refreshesRoot
    ? emptyWorkspaceEntryCollection()
    : previous;
  return updateWorkspaceRoot(state, action.rootId, {
    ...root,
    generation: refreshesRoot ? null : root.generation,
    collections: {
      ...(refreshesRoot ? {} : root.collections),
      [key]: {
        ...loadingCollection,
        status: "loading",
        error: null,
        requestId: action.requestId,
        requestedCursor: action.cursor ?? null,
      },
    },
  });
}

function finishWorkspaceEntryLoad(
  state: InspectorWorkspaceState,
  action: Extract<
    InspectorWorkspaceAction,
    { type: "workspace-entry/load-succeeded" }
  >,
): InspectorWorkspaceState {
  const root = state.workspaceRoots[action.rootId];
  if (
    !root
    || action.page.rootId !== action.rootId
    || action.page.parentEntryId !== action.parentEntryId
  ) return state;
  const key = workspaceCollectionKey(action.parentEntryId);
  const previous = root.collections[key];
  if (
    !previous
    || previous.requestId !== action.requestId
    || previous.requestedCursor !== (action.cursor ?? null)
  ) return state;

  const generationChanged = root.generation !== null
    && root.generation !== action.page.generation;
  if (generationChanged && action.parentEntryId !== undefined) {
    return updateWorkspaceRoot(state, action.rootId, {
      ...root,
      generation: action.page.generation,
      collections: {},
    });
  }
  if (generationChanged && action.cursor !== undefined) {
    return updateWorkspaceRoot(state, action.rootId, {
      ...root,
      generation: action.page.generation,
      collections: {},
    });
  }

  const replacesRootTree = action.parentEntryId === undefined
    && action.cursor === undefined;
  let collections = replacesRootTree ? {} : { ...root.collections };
  if (!replacesRootTree && action.cursor === undefined) {
    collections = removeLoadedDescendants(collections, previous.items);
  }

  const existingItems = action.cursor === undefined ? [] : previous.items;
  const uniqueItems = appendUniqueWorkspaceEntries(existingItems, action.page.items);
  const entriesOutsideCollection = Object.entries(collections).reduce(
    (count, [collectionKey, collection]) => (
      collectionKey === key ? count : count + collection.items.length
    ),
    0,
  );
  const availableForRoot = Math.max(
    0,
    MAX_WORKSPACE_ENTRIES_PER_ROOT - entriesOutsideCollection,
  );
  const retainedItems = uniqueItems.slice(
    0,
    Math.min(MAX_WORKSPACE_ENTRIES_PER_PARENT, availableForRoot),
  );
  const reachedFrontendBound = retainedItems.length < uniqueItems.length;
  collections[key] = {
    status: "loaded",
    items: retainedItems,
    nextCursor: reachedFrontendBound ? null : action.page.nextCursor ?? null,
    truncated: action.page.truncated || reachedFrontendBound,
    error: null,
    requestId: null,
    requestedCursor: null,
    generation: action.page.generation,
  };
  return updateWorkspaceRoot(state, action.rootId, {
    ...root,
    generation: action.page.generation,
    collections,
  });
}

function failWorkspaceEntryLoad(
  state: InspectorWorkspaceState,
  action: Extract<
    InspectorWorkspaceAction,
    { type: "workspace-entry/load-failed" }
  >,
): InspectorWorkspaceState {
  const root = state.workspaceRoots[action.rootId];
  if (!root) return state;
  const key = workspaceCollectionKey(action.parentEntryId);
  const collection = root.collections[key];
  if (!collection || collection.requestId !== action.requestId) return state;
  return updateWorkspaceRoot(state, action.rootId, {
    ...root,
    collections: {
      ...root.collections,
      [key]: {
        ...collection,
        status: "error",
        error: action.error,
        requestId: null,
        requestedCursor: null,
      },
    },
  });
}

function focusExistingWorkspaceSession(
  state: InspectorWorkspaceState,
  sessionIds: readonly string[],
  sourceRevision: string,
  preferredPaneId: PaneId,
): InspectorWorkspaceState {
  const target = findWorkspaceActivationSession(
    state,
    sessionIds,
    sourceRevision,
    preferredPaneId,
  );
  if (!target) return state;
  const pane = state.panes[target.paneId];
  return {
    ...state,
    activePaneId: target.paneId,
    panes: {
      ...state.panes,
      [target.paneId]: { ...pane, activeTabId: target.sessionId },
    },
  };
}

function projectWorkspaceEntryCollection(
  root: WorkspaceRootState,
  parentEntryId: string | undefined,
  ancestry: ReadonlySet<string>,
): WorkspaceEntryCollectionBinding {
  const collection = root.collections[workspaceCollectionKey(parentEntryId)]
    ?? emptyWorkspaceEntryCollection();
  return {
    status: collection.status,
    items: collection.items.map((entry) => {
      const entryAncestry = new Set(ancestry);
      entryAncestry.add(entry.entryId);
      let children: WorkspaceEntryCollectionBinding | null = null;
      if (entry.kind === "directory") {
        children = ancestry.has(entry.entryId)
          ? {
              status: "error",
              items: [],
              truncated: false,
              error: "Workspace entry cycle was rejected",
            }
          : projectWorkspaceEntryCollection(root, entry.entryId, entryAncestry);
      }
      return { ...entry, children } satisfies WorkspaceEntryBinding;
    }),
    nextCursor: collection.nextCursor ?? undefined,
    truncated: collection.truncated,
    error: collection.error,
  };
}

function updateWorkspaceRoot(
  state: InspectorWorkspaceState,
  rootId: string,
  root: WorkspaceRootState,
): InspectorWorkspaceState {
  return {
    ...state,
    workspaceRoots: { ...state.workspaceRoots, [rootId]: root },
  };
}

function workspaceCollectionKey(parentEntryId: string | undefined): string {
  return parentEntryId === undefined
    ? ROOT_COLLECTION_KEY
    : `@entry:${parentEntryId}`;
}

function emptyWorkspaceEntryCollection(): WorkspaceEntryCollectionState {
  return {
    status: "idle",
    items: [],
    nextCursor: null,
    truncated: false,
    error: null,
    requestId: null,
    requestedCursor: null,
    generation: null,
  };
}

function appendUniqueWorkspaceEntries(
  existing: readonly WorkspaceEntry[],
  incoming: readonly WorkspaceEntry[],
): WorkspaceEntry[] {
  const seen = new Set<string>();
  const result: WorkspaceEntry[] = [];
  for (const entry of [...existing, ...incoming]) {
    if (seen.has(entry.entryId)) continue;
    seen.add(entry.entryId);
    result.push({ ...entry });
  }
  return result;
}

function removeLoadedDescendants(
  collections: Record<string, WorkspaceEntryCollectionState>,
  entries: readonly WorkspaceEntry[],
): Record<string, WorkspaceEntryCollectionState> {
  const next = { ...collections };
  const pending = entries
    .filter((entry) => entry.kind === "directory")
    .map((entry) => entry.entryId);
  const visited = new Set<string>();
  while (pending.length > 0) {
    const entryId = pending.pop();
    if (!entryId || visited.has(entryId)) continue;
    visited.add(entryId);
    const key = workspaceCollectionKey(entryId);
    const collection = next[key];
    if (collection) {
      pending.push(...collection.items
        .filter((entry) => entry.kind === "directory")
        .map((entry) => entry.entryId));
      delete next[key];
    }
  }
  return next;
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
  const candidateRoute = action.session.route
    ?? copied?.route
    ?? { root: "file", file: { page: "overview" } };
  const session: InspectionSessionState = {
    id: sessionId,
    overview: cloneOverview(action.session.overview),
    metadata: cloneMetadata(action.session.metadata ?? emptyMetadata()),
    route: normalizeInspectionRoute(
      candidateRoute,
      action.session.overview,
      latestRun,
    ),
    queryDraft: action.session.queryDraft
      ?? copied?.queryDraft
      ?? latestRun?.sql
      ?? defaultQueryForSchema(action.session.overview.schema),
    latestRun,
    preview: null,
    pageRequest: null,
    busy: null,
    error: null,
    openedAt: action.session.openedAt,
    duplicateOrdinal: nextDuplicateOrdinal(state, action.session.overview),
    scrollByRoute: {},
  };
  const withSession: InspectorWorkspaceState = {
    ...state,
    sessions: { ...state.sessions, [sessionId]: session },
    opening: false,
    error: null,
  };

  const legacyOriginPaneId = copied
    ? findSessionPaneId(state, copied.id) ?? state.activePaneId
    : state.activePaneId;
  const directPlacement = typeof action.placement === "object"
    && action.placement.kind === "pane"
    ? action.placement
    : null;
  if (action.placement === "current" || directPlacement) {
    return appendSessionToPane(
      withSession,
      directPlacement
        ? stablePaneFallback(state, directPlacement.paneId)
        : stablePaneFallback(state, legacyOriginPaneId),
      sessionId,
    );
  }

  const originPaneId = typeof action.placement === "object"
    && action.placement.kind === "other-column"
    ? stablePaneFallback(state, action.placement.originPaneId)
    : stablePaneFallback(state, legacyOriginPaneId);

  const otherPaneId = getLeafPaneIds(state.layout).find(
    (paneId) => paneId !== originPaneId,
  );
  if (otherPaneId) return appendSessionToPane(withSession, otherPaneId, sessionId);
  if (getLeafPaneIds(state.layout).length >= MAX_VISIBLE_PANES) {
    return appendSessionToPane(withSession, originPaneId, sessionId);
  }

  const newPaneId = `pane-${state.nextPaneOrdinal}`;
  const splitId = `split-${state.nextSplitOrdinal}`;
  return {
    ...withSession,
    panes: {
      ...withSession.panes,
      [newPaneId]: { id: newPaneId, tabIds: [sessionId], activeTabId: sessionId },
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

function appendSessionToPane(
  state: InspectorWorkspaceState,
  paneId: PaneId,
  sessionId: string,
): InspectorWorkspaceState {
  const pane = state.panes[paneId];
  if (!pane) return state;
  return {
    ...state,
    activePaneId: paneId,
    panes: {
      ...state.panes,
      [paneId]: {
        ...pane,
        tabIds: [...pane.tabIds, sessionId],
        activeTabId: sessionId,
      },
    },
  };
}

function moveTabToNewColumn(
  state: InspectorWorkspaceState,
  sessionId: string,
): InspectorWorkspaceState {
  const sourcePaneId = findSessionPaneId(state, sessionId);
  if (!sourcePaneId || getLeafPaneIds(state.layout).length >= MAX_VISIBLE_PANES) {
    return state;
  }
  const newPaneId = `pane-${state.nextPaneOrdinal}`;
  const splitId = `split-${state.nextSplitOrdinal}`;
  const splitState: InspectorWorkspaceState = {
    ...state,
    panes: {
      ...state.panes,
      [newPaneId]: { id: newPaneId, tabIds: [], activeTabId: null },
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
  return moveExistingTab(splitState, sessionId, newPaneId);
}

function moveExistingTab(
  state: InspectorWorkspaceState,
  sessionId: string,
  targetPaneId: PaneId,
  targetIndex?: number,
): InspectorWorkspaceState {
  if (!state.sessions[sessionId] || !state.panes[targetPaneId]) return state;
  const sourcePaneId = findSessionPaneId(state, sessionId);
  if (!sourcePaneId) return state;
  const source = state.panes[sourcePaneId];
  const target = state.panes[targetPaneId];
  const sourceIndex = source.tabIds.indexOf(sessionId);
  const sourceTabs = source.tabIds.filter((id) => id !== sessionId);
  const targetWithoutSession = sourcePaneId === targetPaneId
    ? sourceTabs
    : target.tabIds.filter((id) => id !== sessionId);
  const insertionIndex = clampInsertionIndex(targetIndex, targetWithoutSession.length);
  const targetTabs = [
    ...targetWithoutSession.slice(0, insertionIndex),
    sessionId,
    ...targetWithoutSession.slice(insertionIndex),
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
    tabIds: targetTabs,
    activeTabId: sessionId,
  };
  return contractEmptyPanes({
    ...state,
    panes,
    activePaneId: targetPaneId,
  });
}

function closeSession(
  state: InspectorWorkspaceState,
  sessionId: string,
): InspectorWorkspaceState {
  const session = state.sessions[sessionId];
  if (!session) return state;
  const sourcePaneId = findSessionPaneId(state, sessionId);
  const sessions = { ...state.sessions };
  delete sessions[sessionId];
  if (!sourcePaneId) {
    return {
      ...state,
      sessions,
      runningSessionId: state.runningSessionId === sessionId
        ? null
        : state.runningSessionId,
    };
  }
  const source = state.panes[sourcePaneId];
  const sourceIndex = source.tabIds.indexOf(sessionId);
  const tabIds = source.tabIds.filter((id) => id !== sessionId);
  return contractEmptyPanes({
    ...state,
    sessions,
    panes: {
      ...state.panes,
      [sourcePaneId]: {
        ...source,
        tabIds,
        activeTabId: nextActiveTab(source, tabIds, sourceIndex),
      },
    },
    runningSessionId: state.runningSessionId === sessionId
      ? null
      : state.runningSessionId,
  });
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

function sectionFromRoute(route: InspectionRoute): SectionKey {
  if (route.root === "query") return "query";
  if (route.root === "run") {
    if (route.page === "results") return "results";
    if (route.page === "arrow") return "arrow";
    return "plan";
  }
  switch (route.file.page) {
    case "overview":
      return "overview";
    case "schema":
    case "schema-field":
      return "schema";
    case "row-groups":
    case "row-group":
      return "row-groups";
    case "column-chunk":
    case "page":
      return "columns";
  }
}

function selectedRowGroupFromRoute(route: InspectionRoute): number | null {
  if (route.root !== "file") return null;
  if (
    route.file.page === "row-group"
    || route.file.page === "column-chunk"
    || route.file.page === "page"
  ) {
    return route.file.rowGroup;
  }
  return null;
}

function selectedColumnFromRoute(
  session: InspectionSessionState,
  route: InspectionRoute,
): ColumnChunk | null {
  if (
    route.root !== "file"
    || (route.file.page !== "column-chunk" && route.file.page !== "page")
  ) return null;
  const fileRoute = route.file;
  return session.metadata.columnChunks[fileRoute.rowGroup]?.items.find(
    (column) => column.ordinal === fileRoute.column,
  ) ?? null;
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

export function parquetPageCollectionKey(rowGroup: number, column: number) {
  return `${rowGroup}:${column}`;
}

export function parquetPreviewScopeKey(scope: ParquetPreviewScope): string {
  switch (scope.kind) {
    case "file":
      return "file";
    case "schemaField":
      return `schema:${scope.fieldPath}`;
    case "rowGroup":
      return `row-group:${scope.rowGroup}`;
    case "columnChunk":
      return `column:${scope.rowGroup}:${scope.column}`;
    case "page":
      return `page:${scope.rowGroup}:${scope.column}:${scope.page}`;
  }
}

export function parquetPreviewScopeKeyForRoute(
  route: InspectionRoute,
): string | null {
  if (route.root !== "file") return null;
  switch (route.file.page) {
    case "overview":
    case "schema":
    case "row-groups":
      return parquetPreviewScopeKey({ kind: "file" });
    case "schema-field":
      return parquetPreviewScopeKey({
        kind: "schemaField",
        fieldPath: route.file.fieldId,
      });
    case "row-group":
      return parquetPreviewScopeKey({
        kind: "rowGroup",
        rowGroup: route.file.rowGroup,
      });
    case "column-chunk":
      return parquetPreviewScopeKey({
        kind: "columnChunk",
        rowGroup: route.file.rowGroup,
        column: route.file.column,
      });
    case "page":
      return parquetPreviewScopeKey({
        kind: "page",
        rowGroup: route.file.rowGroup,
        column: route.file.column,
        page: route.file.parquetPage,
      });
  }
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

function schemaContainsField(
  fields: FileOverview["schema"],
  fieldId: string,
): boolean {
  return fields.some(
    (field) => field.id === fieldId
      || schemaContainsField(field.children ?? [], fieldId),
  );
}

function validOrdinal(value: number, count: number) {
  return Number.isSafeInteger(value) && value >= 0 && value < count;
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
  return remainingTabIds[Math.min(removedIndex, remainingTabIds.length - 1)] ?? null;
}

function clampInsertionIndex(index: number | undefined, length: number) {
  if (index === undefined || !Number.isFinite(index)) return length;
  return Math.min(length, Math.max(0, Math.round(index)));
}

function clampSplitRatio(ratio: number) {
  if (!Number.isFinite(ratio)) return 50;
  return Math.min(70, Math.max(30, Math.round(ratio)));
}

function nonNegativeFinite(value: number) {
  return Number.isFinite(value) ? Math.max(0, value) : 0;
}

const EMPTY_SESSION_ID_SET: ReadonlySet<string> = new Set();
