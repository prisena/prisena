import { contractEditorPanes, detachEditorTab, focusEditorWindow, layoutForPane, mapEditorLayouts, moveEditorTab, rememberEditorFocus, returnEditorWindow, workspacePaneIds } from "./editorWindowState";
import { defaultQueryForOverview } from "../queryDraft";
import type {
  DocumentOverview,
  GenerationSnapshot,
  InspectionRoute,
  OpenAttemptSnapshot,
  OpeningPhaseUnits,
  PaneId,
  QueryRun,
  WorkspaceSplitDirection,
} from "../types";
import {
  documentPageIdOfRoute,
} from "../formats/frontend/documentModel";
import {
  inspectionRouteKey,
  normalizeFileTabRoute,
  overviewFileRoute,
} from "./inspectionRoute";
import {
  getLeafPaneIds,
  setSplitRatio,
  splitPaneNode,
} from "./layoutTree";
import {
  EMPTY_DOCUMENT_SESSION,
  EMPTY_TAB_ROWS,
  discardPendingDocument,
  discardPendingPreview,
  discardPendingRows,
  failOutline,
  failPage,
  failPreview,
  failRows,
  finishOutline,
  finishPage,
  finishPreview,
  finishRows,
  recordDescriptor,
  retainRowsForPage,
  startOutline,
  startPage,
  startPreview,
  startRows,
} from "./documentState";
import { admitRunPublication, runRouteIsOffered } from "./runPages";
import { MAX_WINDOW_PENDING_OPENS } from "../shared/openPolicy";
import {
  findSessionPaneId,
  findTabPaneId,
  sessionHasPendingActivity,
  sessionTabReferenceCount,
} from "./workspaceSelectors";
import {
  EMPTY_OPENING_TARGET,
  isSessionTab,
  phaseUnitsAreMeaningful,
  tabSessionId,
  type GenerationTabState,
  type InspectionSessionState,
  type InspectionTabState,
  type InspectorPaneState,
  type InspectorWorkspaceState,
  type OpeningTabState,
  type SessionOpenPlacement,
  sessionIsLive,
} from "./workspaceState";
import type { DocumentAction, InspectorWorkspaceAction } from "./workspaceActions";
import {
  addWorkspaceRoot,
  failWorkspaceEntryLoad,
  applyWorkspaceEntryRecognition,
  finishWorkspaceEntryLoad,
  failWorkspaceRootRemoval,
  finishWorkspaceRootRemoval,
  startWorkspaceRootRemoval,
  startWorkspaceEntryLoad,
  synchronizeNativeWorkspaceRoot,
} from "./workspaceRootReducer";
import { generationIsActive } from "../generator/generationModel";
import {
  EMPTY_WORKSPACE_NAVIGATION,
  abortWorkspaceNavigationReplay,
  beginWorkspaceNavigationReplay,
  commitWorkspaceNavigationReplay,
  navigationOriginIsCurrent,
  openMayPresent,
  pendingWorkspaceNavigationReplay,
  queryMayPresent,
  reconcileWorkspaceNavigation,
  workspaceNavigationTarget,
} from "./workspaceNavigation";


const INITIAL_PANE_ID = "pane-1";

export type { InspectorWorkspaceAction } from "./workspaceActions";

export function createInspectorWorkspaceState(
  /** A Session to seed, as the Browser Mock publishes its recorded Open. */
  initialOverview?: DocumentOverview | null,
  /** A retained Run the seeded Session's producer admits. */
  initialRun?: QueryRun,
): InspectorWorkspaceState {
  const empty: InspectorWorkspaceState = {
    navigation: EMPTY_WORKSPACE_NAVIGATION,
    workspaceRoot: null,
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
    mainActivePaneId: INITIAL_PANE_ID,
    editorWindows: {},
    rootSelectionInFlight: false,
    openAttempts: {},
    runningSessionIds: [],
    error: null,
    errorCategory: null,
    nextPaneOrdinal: 2,
    nextSplitOrdinal: 1,
    nextTabOrdinal: 1,
    nextRunOrdinal: 1,
  };
  if (!initialOverview) return empty;

  const opened = inspectorWorkspaceReducer(empty, {
    type: "session/opened",
    placement: "current",
    session: {
      overview: initialOverview,
      openedAt: initialOverview.modifiedAt,
      queryDraft: initialRun?.sql ?? defaultQueryForOverview(initialOverview),
    },
  });
  if (!initialRun) return opened;
  // A seeded Run obeys the same admission as a published one: a refused Run
  // becomes neither the Latest Run nor a Run Tab.
  const sessionId = initialOverview.sessionId;
  if (!runPublicationAdmitted(opened, sessionId, initialRun)) return opened;
  const withLatest = updateSession(opened, sessionId, (session) => ({ ...session, latestRun: initialRun }));
  return createRunTab(withLatest, sessionId, initialRun, false);
}

export function inspectorWorkspaceReducer(
  state: InspectorWorkspaceState,
  action: InspectorWorkspaceAction,
): InspectorWorkspaceState {
  if (!navigationOriginIsCurrent(state, action)) return state;
  if (action.type === "navigation/replay-started") {
    return beginWorkspaceNavigationReplay(state, action.targetIndex, action.target);
  }
  if (action.type === "navigation/replay-aborted") return abortWorkspaceNavigationReplay(state, action.intent);
  if (action.type === "navigation/replay-committed") {
    const replay = pendingWorkspaceNavigationReplay(state, action.intent);
    if (!replay) return state;
    const target = workspaceNavigationTarget(state, replay.target);
    if (target.status !== "ready") return state;
    const activated = replay.target.kind === "file" || replay.target.kind === "run"
      ? navigateWorkspaceTab(state, replay.target.tabId, replay.target.route)
      : activateWorkspaceTab(state, target.paneId, replay.target.tabId);
    const committed = commitWorkspaceNavigationReplay(rememberEditorFocus(activated), action.intent);
    return committed.navigation.pendingReplay === null ? committed : state;
  }
  const next = rememberEditorFocus(reduceInspectorWorkspace(state, action));
  return reconcileWorkspaceNavigation(state, next, action);
}

function reduceInspectorWorkspace(
  state: InspectorWorkspaceState,
  action: InspectorWorkspaceAction,
): InspectorWorkspaceState {
  switch (action.type) {
    case "navigation/replay-started":
    case "navigation/replay-committed":
    case "navigation/replay-aborted":
      return state;
    case "document/page-started":
    case "document/page-loaded":
    case "document/page-failed":
    case "document/descriptor-recorded":
    case "document/outline-started":
    case "document/outline-loaded":
    case "document/outline-failed":
    case "document/rows-started":
    case "document/rows-loaded":
    case "document/rows-failed":
    case "document/preview-started":
    case "document/preview-loaded":
    case "document/preview-failed":
    case "document/preview-dismissed":
      return reduceDocument(state, action);
    case "editor-window/detach":
      return detachEditorTab(state, action.tabId, action.windowId);
    case "editor-window/return":
      return returnEditorWindow(state, action.windowId);
    case "editor-window/move-tab":
      return moveEditorTab(state, action.tabId, action.windowId);
    case "editor-window/focus":
      return focusEditorWindow(state, action.windowId);
    case "workspace-root/selection-started":
      return state.rootSelectionInFlight
        ? state
        : { ...state, rootSelectionInFlight: true, error: null, errorCategory: null };
    case "workspace-root/selection-cancelled":
      return { ...state, rootSelectionInFlight: false };
    case "workspace-root/selection-failed":
      // Discovery, so it is filed under discovery. Sharing the source-Open
      // action left a folder that could not be read reported as a failed
      // source Open, which is not what the reader was doing.
      return {
        ...state,
        rootSelectionInFlight: false,
        error: action.error,
        errorCategory: "workspaceDiscovery",
      };
    case "workspace/open-started": {
      if (state.openAttempts[action.openRequestId]) return state;
      // Refuse, and leave saying so to the caller: this is the only admission
      // rule in the reducer whose outcome is a sentence, and the reducer is the
      // one layer here that cannot translate one. `startTrackedOpen` reads this
      // refusal from the dispatch result and reports it.
      if (Object.keys(state.openAttempts).length >= MAX_WINDOW_PENDING_OPENS) return state;
      const replacement = action.replaceTabId ? state.tabs[action.replaceTabId] : null;
      const replacingFailedOpen = replacement?.kind === "opening" && replacement.failure !== null;
      // A lost File Tab hands its exact slot to the Reopen attempt (ADR-0145).
      const replacingLostFile = replacement?.kind === "file"
        && state.sessions[replacement.sessionId]?.presentation.state === "lost";
      const tabId = replacingFailedOpen
        ? replacement.id : `opening-${action.openRequestId}`;
      const started: InspectorWorkspaceState = {
        ...state,
        openAttempts: { ...state.openAttempts, [action.openRequestId]: {
          openRequestId: action.openRequestId, snapshot: null, cancelRequest: "idle",
        } },
        tabs: { ...state.tabs, [tabId]: {
          id: tabId, kind: "opening", openRequestId: action.openRequestId,
          target: action.target ?? EMPTY_OPENING_TARGET, deadlineSeconds: null,
          heldPhaseUnits: null, failure: null,
        } },
      };
      if (replacingFailedOpen) return started;
      if (replacingLostFile) return replaceTabInSlot(started, replacement.id, tabId);
      return placeNewTab(started, tabId, action.placement ?? "current", state.activePaneId);
    }
    case "workspace/open-progress": {
      const attempt = state.openAttempts[action.openRequestId];
      if (!attempt || action.snapshot.openRequestId !== action.openRequestId) return state;
      const tab = currentOpeningTab(state, action.openRequestId);
      const advanced = tab ? advanceOpeningTab(tab, action.snapshot) : undefined;
      return {
        ...state,
        openAttempts: { ...state.openAttempts, [action.openRequestId]: {
          ...attempt, snapshot: action.snapshot,
          cancelRequest: action.snapshot.status === "canceling"
            ? "accepted" : attempt.cancelRequest,
        } },
        tabs: advanced && advanced !== tab
          ? { ...state.tabs, [advanced.id]: advanced }
          : state.tabs,
      };
    }
    case "workspace/open-cancel-requested": {
      const attempt = state.openAttempts[action.openRequestId];
      if (!attempt || (!action.close && attempt.snapshot
        && ["succeeded", "failed", "canceled"].includes(attempt.snapshot.status))) return state;
      return { ...state, openAttempts: { ...state.openAttempts, [action.openRequestId]: {
        ...attempt, closeRequested: attempt.closeRequested || action.close,
        cancelRequest: attempt.cancelRequest === "accepted" ? "accepted" : "requesting",
      } } };
    }
    case "workspace/open-cancel-result": {
      const attempt = state.openAttempts[action.openRequestId];
      if (!attempt || attempt.cancelRequest !== "requesting") return state;
      return { ...state, openAttempts: { ...state.openAttempts, [action.openRequestId]: {
        ...attempt, cancelRequest: action.accepted ? "accepted" : "rejected",
      } } };
    }
    case "workspace/open-resolved-existing": {
      const request = state.openAttempts[action.openRequestId];
      const opening = currentOpeningTab(state, action.openRequestId);
      const target = state.tabs[action.targetTabId];
      const paneId = target ? findTabPaneId(state, target.id) : null;
      if (!request || !opening || target?.kind !== "file" || paneId === null
        || !state.sessions[target.sessionId] || tabSessionClosing(state, target.id)) return state;
      const present = request.cancelRequest === "idle" && !request.closeRequested
        && openMayPresent(state, action.openRequestId)
        && state.panes[state.activePaneId]?.activeTabId === opening.id;
      const ended = closeWorkspaceTab(finishOpenRequest(state, action.openRequestId), opening.id);
      return present ? activateWorkspaceTab(ended, paneId, target.id) : ended;
    }
    case "workspace/open-cancelled": {
      if (!state.openAttempts[action.openRequestId]) return state;
      const tab = currentOpeningTab(state, action.openRequestId);
      const ended = finishOpenRequest(state, action.openRequestId);
      return tab ? closeWorkspaceTab(ended, tab.id) : ended;
    }
    case "workspace/open-failed": {
      if (!state.openAttempts[action.openRequestId]) return state;
      const tab = currentOpeningTab(state, action.openRequestId);
      const ended = finishOpenRequest(state, action.openRequestId);
      return tab ? { ...ended, tabs: { ...ended.tabs, [tab.id]: { ...tab, failure: action.error } } } : ended;
    }
    case "workspace/set-error":
      return {
        ...state,
        error: action.error,
        errorCategory: action.error ? action.category ?? "sessionLifecycle" : null,
      };
    case "session/dismiss-error":
      return updateSession(state, action.sessionId, (session) => ({
        ...session,
        queryFailure: null,
        error: null,
        errorCategory: null,
      }));
    case "session/close-started":
      return startSessionClose(state, action);
    case "session/close-succeeded": {
      const session = state.sessions[action.sessionId];
      if (
        session?.closeRequest?.requestId !== action.requestId
        || session.closeRequest.tabId !== action.tabId
      ) return state;
      return closeWorkspaceTab(state, action.tabId);
    }
    case "session/close-failed":
      return updateSession(state, action.sessionId, (session) => (
        session.closeRequest?.requestId === action.requestId
          && session.closeRequest.tabId === action.tabId
          ? {
              ...session,
              closeRequest: null,
              error: action.error,
              errorCategory: "sessionLifecycle",
            }
          : session
      ));
    case "workspace-root/added":
      return addWorkspaceRoot(state, action.root);
    case "workspace-root/native-synchronized":
      return synchronizeNativeWorkspaceRoot(state, action.root);
    case "workspace-root/removal-started":
      return startWorkspaceRootRemoval(state, action.rootId, action.requestId);
    case "workspace-root/removal-succeeded":
      return finishWorkspaceRootRemoval(state, action.rootId, action.requestId);
    case "workspace-root/removal-failed":
      return failWorkspaceRootRemoval(
        state,
        action.rootId,
        action.requestId,
        action.error,
      );
    case "workspace-entry/load-started":
      return startWorkspaceEntryLoad(state, action);
    case "workspace-entry/load-succeeded":
      return finishWorkspaceEntryLoad(state, action);
    case "workspace-entry/load-failed":
      return failWorkspaceEntryLoad(state, action);
    case "workspace-entry/recognition-succeeded":
      return applyWorkspaceEntryRecognition(state, action.batch);
    case "session/opened":
      return openSession(state, action);
    case "workers/directory-applied":
      return applyWorkerDirectory(state, action);
    case "pane/activate":
      return state.panes[action.paneId]
        ? { ...state, activePaneId: action.paneId }
        : state;
    case "tab/activate":
      return activateWorkspaceTab(state, action.paneId, action.tabId);
    case "tab/navigate":
      return navigateWorkspaceTab(state, action.sourceTabId, action.route);
    case "session/set-query-draft":
      if (state.sessions[action.sessionId]?.closeRequest) return state;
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
    case "run/started": {
      if (
        tabSessionId(state.tabs[action.tabId]) !== action.sessionId
        || state.tabs[action.tabId].kind !== "file"
      ) return state;
      const session = state.sessions[action.sessionId];
      if (
        state.runningSessionIds.includes(action.sessionId)
        || Object.values(state.openAttempts).some(({ snapshot }) => snapshot?.status === "running" || snapshot?.status === "canceling")
        || !session
        || !sessionIsLive(session)
        || sessionHasPendingActivity(state, action.sessionId)
      ) return state;
      return updateTab(updateSession(
        { ...state, runningSessionIds: [...state.runningSessionIds, action.sessionId] },
        action.sessionId,
        (session) => ({
          ...session,
          error: null,
          errorCategory: null,
          queryFailure: null,
        }),
      ), action.tabId, (tab) => tab.kind === "file" ? {
        ...tab,
        queryProgress: action.execution
          ? { ...action.execution }
          : { sql: null, startedAtMillis: null },
      } : tab);
    }
    case "run/progress":
      if (!queryAttemptMatches(state, action.sessionId, action.tabId, action.attemptId)) return state;
      return updateTab(state, action.tabId, (tab) => tab.kind === "file" && tab.queryProgress
        ? { ...tab, queryProgress: { ...tab.queryProgress, reading: action.reading } }
        : tab);
    case "run/cancel-requested":
    case "run/cancel-refused":
      if (!queryAttemptMatches(state, action.sessionId, action.tabId, action.attemptId)) return state;
      return updateTab(state, action.tabId, (tab) => tab.kind === "file" && tab.queryProgress
        ? { ...tab, queryProgress: {
            ...tab.queryProgress,
            cancelRequested: action.type === "run/cancel-requested",
          } }
        : tab);
    case "run/succeeded": {
      if (!state.runningSessionIds.includes(action.sessionId)
        || action.attemptId && !queryAttemptMatches(state, action.sessionId, action.tabId, action.attemptId)) return state;
      // Admission precedes every mutation: a refused Run replaces no Latest Run.
      if (!runPublicationAdmitted(state, action.sessionId, action.query)) return state;
      const updated = updateSession(
        withoutRunningQuery(state, action.sessionId),
        action.sessionId,
        (session) => ({
          ...session,
          latestRun: action.query,
          queryFailure: null,
          error: null,
          errorCategory: null,
        }),
      );
      return createRunTab(clearQueryProgress(updated, action.tabId), action.sessionId, action.query,
        queryMayPresent(state, action.tabId), action.tabId);
    }
    case "run/failed":
      if (!state.runningSessionIds.includes(action.sessionId)
        || action.attemptId && !queryAttemptMatches(state, action.sessionId, action.tabId, action.attemptId)) return state;
      return clearQueryProgress(updateTab(updateSession(
        withoutRunningQuery(state, action.sessionId),
        action.sessionId,
        (session) => ({
          ...session,
          error: null,
          errorCategory: null,
          queryFailure: action.error,
        }),
      ), action.tabId, (tab) => tab.kind === "file" && queryMayPresent(state, action.tabId)
        ? { ...tab, preview: null, route: { root: "query" } }
        : tab), action.tabId);
    case "run/canceled":
      if (!queryAttemptMatches(state, action.sessionId, action.tabId, action.attemptId)) return state;
      return clearQueryProgress(updateTab(updateSession(
        withoutRunningQuery(state, action.sessionId),
        action.sessionId,
        (session) => ({ ...session, error: "Query canceled.", errorCategory: "query" }),
      ), action.tabId, (tab) => tab.kind === "file" && queryMayPresent(state, action.tabId)
        ? { ...tab, preview: null, route: { root: "query" } }
        : tab), action.tabId);
    case "tab/move":
      if (tabSessionClosing(state, action.tabId)) return state;
      return moveExistingTab(
        state,
        action.tabId,
        action.targetPaneId,
        action.targetIndex,
      );
    case "tab/split":
      if (tabSessionClosing(state, action.tabId)) return state;
      return moveTabToSplit(
        state,
        action.tabId,
        action.targetPaneId,
        action.direction,
      );
    case "tab/close": {
      const tab = state.tabs[action.tabId];
      if (!tab) return state;
      // A generation Tab holds nothing native, so closing it is only a
      // Workspace transition; the generation itself keeps running.
      if (tab.kind === "opening") {
        return tab.failure !== null ? closeWorkspaceTab(state, action.tabId) : state;
      }
      if (tab.kind === "generation") return closeWorkspaceTab(state, action.tabId);
      return state.runningSessionIds.includes(tab.sessionId)
        || state.sessions[tab.sessionId]?.closeRequest !== null
        || sessionTabReferenceCount(state, tab.sessionId) <= 1
        ? state
        : closeWorkspaceTab(state, action.tabId);
    }
    case "generation/tab-opened":
      return openGenerationTab(state, action.snapshot, action.paneId);
    case "generation/tab-synced":
      return syncGenerationTabs(state, action.snapshot);
    case "pane/move":
      return movePaneGroup(state, action.sourcePaneId, action.targetPaneId);
    case "pane/split":
      return splitPaneGroup(
        state,
        action.sourcePaneId,
        action.targetPaneId,
        action.direction,
      );
    case "layout/set-split-ratio":
      return {
        ...state,
        ...mapEditorLayouts(state, (layout) => setSplitRatio(layout, action.splitId, action.ratio)),
      };
  }
}

/** The ids of the pages this Session's Tabs are showing, which a bound keeps. */
function openPageIds(state: InspectorWorkspaceState, session: InspectionSessionState): Set<string> {
  const ids = new Set<string>();
  for (const tab of Object.values(state.tabs)) {
    if (tab.kind !== "file" || tab.sessionId !== session.id || tab.route.root !== "file") continue;
    const pageId = documentPageIdOfRoute(tab.route.file, session.overview, session.document.descriptors);
    if (pageId !== null) ids.add(pageId);
  }
  return ids;
}

/**
 * The Inspection Document's reads (ADR-0155 decision 5). Session evidence is
 * admitted only for a live Session; a File-Tab window only for one of the
 * Session's own File Tabs; every completion only for its own request.
 */
function reduceDocument(state: InspectorWorkspaceState, action: DocumentAction): InspectorWorkspaceState {
  const session = state.sessions[action.sessionId];
  if (!session) return state;
  const live = sessionIsLive(session);
  const writeDocument = (document: InspectionSessionState["document"]) => (
    document === session.document ? state : updateSession(state, session.id, (current) => ({ ...current, document }))
  );
  switch (action.type) {
    case "document/page-started": {
      if (!live) return state;
      if (action.detail !== true) return writeDocument(startPage(session.document, action.pageId, action.requestId));
      // A detail read completes the page drawn now: its projection, or the
      // page its document lists whole.
      const listed = session.overview.document.pages.find((page) => page.id === action.pageId);
      const drawn = session.document.pages[action.pageId]?.page ?? (listed?.load === undefined ? listed : undefined);
      return drawn ? writeDocument(startPage(session.document, action.pageId, action.requestId, drawn)) : state;
    }
    case "document/page-loaded": {
      const document = finishPage(session.document, action.pageId, action.requestId, action.page);
      if (document === session.document) return state;
      const previous = session.document.pages[action.pageId]?.page
        ?? session.overview.document.pages.find((page) => page.id === action.pageId && page.load === undefined);
      let next = writeDocument(document);
      for (const tab of Object.values(state.tabs)) {
        if (tab.kind !== "file" || tab.sessionId !== session.id) continue;
        const rows = retainRowsForPage(tab.rows, previous, action.page);
        if (rows !== tab.rows) next = updateTab(next, tab.id, () => ({ ...tab, rows }));
      }
      return next;
    }
    case "document/page-failed":
      return writeDocument(failPage(session.document, action.pageId, action.requestId, action.error, action.refusal));
    case "document/descriptor-recorded":
      return live
        ? writeDocument(recordDescriptor(session.document, action.descriptor, openPageIds(state, session)))
        : state;
    case "document/outline-started":
      return live ? writeDocument(startOutline(session.document, action.nodeId, action.requestId)) : state;
    case "document/outline-loaded":
      return writeDocument(finishOutline(session.document, action.nodeId, action.requestId, action.listing));
    case "document/outline-failed":
      return writeDocument(failOutline(session.document, action.nodeId, action.requestId, action.error));
    default:
      break;
  }
  const tab = state.tabs[action.tabId];
  if (tab?.kind !== "file" || tab.sessionId !== session.id) return state;
  const writeTab = (next: typeof tab) => (next === tab ? state : updateTab(state, tab.id, () => next));
  switch (action.type) {
    case "document/rows-started":
      return live
        ? writeTab({ ...tab, rows: startRows(tab.rows, action.key, action.requestId, action.offset, action.limit) })
        : state;
    case "document/rows-loaded": {
      const rows = finishRows(tab.rows, action.key, action.requestId, action.data);
      return rows === tab.rows ? state : writeTab({ ...tab, rows });
    }
    case "document/rows-failed": {
      const rows = failRows(tab.rows, action.key, action.requestId, action.error, action.refusal);
      return rows === tab.rows ? state : writeTab({ ...tab, rows });
    }
    case "document/preview-started": {
      if (!live) return state;
      const preview = startPreview(tab.preview, action.pageId, action.title, action.operation,
        action.requestId, action.offset, action.limit);
      return preview === tab.preview ? state : writeTab({ ...tab, preview });
    }
    case "document/preview-loaded": {
      const preview = finishPreview(tab.preview, action.requestId, action.data);
      return preview === tab.preview ? state : writeTab({ ...tab, preview });
    }
    case "document/preview-failed": {
      const preview = failPreview(tab.preview, action.requestId, action.error, action.refusal);
      return preview === tab.preview ? state : writeTab({ ...tab, preview });
    }
    case "document/preview-dismissed":
      return tab.preview === null ? state : writeTab({ ...tab, preview: null });
  }
}

function withoutRunningQuery(
  state: InspectorWorkspaceState,
  sessionId: string,
): InspectorWorkspaceState {
  return { ...state, runningSessionIds: state.runningSessionIds.filter(id => id !== sessionId) };
}

function clearQueryProgress(state: InspectorWorkspaceState, tabId: string): InspectorWorkspaceState {
  return updateTab(state, tabId, (tab) => {
    if (tab.kind !== "file" || !tab.queryProgress) return tab;
    const { queryProgress: _queryProgress, ...rest } = tab;
    return rest;
  });
}

function queryAttemptMatches(
  state: InspectorWorkspaceState,
  sessionId: string,
  tabId: string,
  attemptId: string,
): boolean {
  const tab = state.tabs[tabId];
  return state.runningSessionIds.includes(sessionId)
    && tab?.kind === "file"
    && tab.sessionId === sessionId
    && tab.queryProgress?.attemptId === attemptId;
}

function openSession(
  state: InspectorWorkspaceState,
  action: Extract<InspectorWorkspaceAction, { type: "session/opened" }>,
): InspectorWorkspaceState {
  if (action.openRequestId && (!state.openAttempts[action.openRequestId]
    || !currentOpeningTab(state, action.openRequestId))) return state;
  const sessionId = action.session.overview.sessionId;
  if (!sessionId || state.sessions[sessionId]) {
    // Publication that names a Session this Workspace already holds ends the
    // attempt without minting a Tab — and so has to release the placeholder
    // itself. Leaving it would strand a Tab no later transition can reach:
    // The exact request must release its placeholder without touching peers.
    const stranded = currentOpeningTab(state, action.openRequestId);
    const ended = finishOpenRequest(state, action.openRequestId);
    return stranded ? closeWorkspaceTab(ended, stranded.id) : ended;
  }

  const copied = action.copyFromSessionId
    ? state.sessions[action.copyFromSessionId] ?? null
    : null;
  const latestRun = action.session.latestRun ?? null;
  const copiedFileTab = copied ? preferredFileTabForSession(state, copied.id) : null;
  const landingRoute: InspectionRoute = {
    root: "file",
    file: overviewFileRoute(action.session.overview.targetKind),
  };
  const candidateRoute = action.session.route
    ?? copiedFileTab?.route
    ?? landingRoute;
  const session: InspectionSessionState = {
    id: sessionId,
    overview: cloneOverview(action.session.overview),
    document: EMPTY_DOCUMENT_SESSION,
    queryFailure: null,
    queryDraft: action.session.queryDraft
      ?? copied?.queryDraft
      ?? latestRun?.sql
      ?? defaultQueryForOverview(action.session.overview),
    latestRun,
    closeRequest: null,
    error: null,
    errorCategory: null,
    openedAt: action.session.openedAt,
    duplicateOrdinal: nextDuplicateOrdinal(state, action.session.overview),
    scrollByRoute: {},
    worker: action.session.overview.worker ?? null,
    presentation: { state: "live" },
    resourceReport: "notReported",
  };
  const page: InspectionTabState = {
    id: sessionId,
    sessionId,
    kind: "file",
    // Route intent carries over only where it names a page this Session knows.
    route: normalizeFileTabRoute(candidateRoute, action.session.overview),
    rows: EMPTY_TAB_ROWS,
    preview: null,
  };
  const withSession: InspectorWorkspaceState = {
    ...finishOpenRequest(state, action.openRequestId),
    sessions: { ...state.sessions, [sessionId]: session },
    tabs: { ...state.tabs, [page.id]: page },

  };

  const pending = currentOpeningTab(state, action.openRequestId);
  if (pending) {
    // Replace the exact slot, including any move or focus change made during Open.
    const tabs = { ...withSession.tabs };
    delete tabs[pending.id];
    return {
      ...withSession,
      tabs,
      panes: Object.fromEntries(Object.entries(state.panes).map(([id, pane]) => [id, {
        ...pane,
        tabIds: pane.tabIds.map((id) => id === pending.id ? page.id : id),
        activeTabId: pane.activeTabId === pending.id ? page.id : pane.activeTabId,
      }])),
    };
  }
  const originPaneId = copied
    ? findSessionPaneId(state, copied.id) ?? state.activePaneId
    : state.activePaneId;
  return placeNewTab(withSession, page.id, action.placement, originPaneId);
}

function currentOpeningTab(state: InspectorWorkspaceState, id?: string) {
  if (!id) return undefined;
  return Object.values(state.tabs).find(
    (tab): tab is OpeningTabState => (
      tab.kind === "opening" && tab.openRequestId === id && tab.failure === null
    ),
  );
}

/**
 * Fold one progress snapshot into the Tab facts that outlive it.
 *
 * Returns the same Tab when nothing it holds changed, so a reading that repeats
 * four times a second does not invalidate this Pane's memoised binding.
 */
function advanceOpeningTab(
  tab: OpeningTabState,
  snapshot: OpenAttemptSnapshot,
): OpeningTabState {
  const target = snapshot.sourceName && snapshot.sourceName !== tab.target.sourceName
    ? { ...tab.target, sourceName: snapshot.sourceName }
    : tab.target;
  const deadlineSeconds = snapshot.deadlineMillis === undefined
    ? tab.deadlineSeconds
    : snapshot.deadlineMillis / 1000;
  const heldPhaseUnits = holdPhaseUnits(tab, snapshot);
  return target === tab.target
    && deadlineSeconds === tab.deadlineSeconds
    && heldPhaseUnits === tab.heldPhaseUnits
    ? tab
    : { ...tab, target, deadlineSeconds, heldPhaseUnits };
}

/**
 * ADR-0116's "hold the last count that meant something", applied where the
 * count arrives rather than where it is drawn.
 *
 * Whether the count was a local metadata capture's is held with it: only
 * that count is in the unit a plugin declares for its Open, and a held
 * reading that forgot which one it was would relabel itself when the next
 * phase arrived.
 */
function holdPhaseUnits(
  tab: OpeningTabState,
  snapshot: OpenAttemptSnapshot,
): OpeningPhaseUnits | null {
  const progress = snapshot.progress;
  if (!progress || !phaseUnitsAreMeaningful(progress.completedUnits, progress.totalUnits)) {
    return tab.heldPhaseUnits;
  }
  const held: OpeningPhaseUnits = {
    completedUnits: progress.completedUnits,
    totalUnits: progress.totalUnits ?? null,
    metadataCapture: !tab.target.remote && progress.phase === "capturingMetadata",
  };
  const previous = tab.heldPhaseUnits;
  return previous
    && previous.completedUnits === held.completedUnits
    && previous.totalUnits === held.totalUnits
    && previous.metadataCapture === held.metadataCapture
    ? previous
    : held;
}

function finishOpenRequest(state: InspectorWorkspaceState, id?: string): InspectorWorkspaceState {
  if (!id) return state;
  const openAttempts = { ...state.openAttempts };
  delete openAttempts[id];
  return { ...state, openAttempts };
}

function placeNewTab(
  state: InspectorWorkspaceState,
  tabId: string,
  placement: SessionOpenPlacement,
  originPaneIdHint: string,
): InspectorWorkspaceState {
  const directPlacement = typeof placement === "object"
    && placement.kind === "pane"
    ? placement
    : null;
  if (placement === "current" || directPlacement) {
    return appendTabToPane(
      state,
      directPlacement
        ? stablePaneFallback(state, directPlacement.paneId)
        : stablePaneFallback(state, originPaneIdHint),
      tabId,
    );
  }

  const originPaneId = typeof placement === "object"
    && placement.kind === "other-column"
    ? stablePaneFallback(state, placement.originPaneId)
    : stablePaneFallback(state, originPaneIdHint);

  const otherPaneId = getLeafPaneIds(layoutForPane(state, originPaneId)).find(
    (paneId) => paneId !== originPaneId,
  );
  if (otherPaneId) return appendTabToPane(state, otherPaneId, tabId);
  const newPaneId = `pane-${state.nextPaneOrdinal}`;
  const splitId = `split-${state.nextSplitOrdinal}`;
  return {
    ...state,
    panes: {
      ...state.panes,
      [newPaneId]: {
        id: newPaneId,
        tabIds: [tabId],
        activeTabId: tabId,
      },
    },
    ...mapEditorLayouts(state, (layout) => splitPaneNode(
      layout,
      originPaneId,
      newPaneId,
      splitId,
      "right",
      50,
    )),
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
  // A generation Tab has no Route: there is nowhere inside it to go.
  if (!sourceTab || !isSessionTab(sourceTab)) return state;
  const session = state.sessions[sourceTab.sessionId];
  if (!session || session.closeRequest) return state;

  if (requestedRoute.root === "run") {
    if (sourceTab.kind === "run") {
      // A Run Tab addresses only the pages its own immutable Run offers.
      if (!runRouteIsOffered(sourceTab.run, requestedRoute.page)) return state;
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
  const route = normalizeFileTabRoute(requestedRoute, session.overview, session.document.descriptors);
  // The Preview Tool's window is page-local: another page clears it.
  const previewPage = fileTab.preview?.pageId ?? null;
  const nextPage = route.root === "file"
    ? documentPageIdOfRoute(route.file, session.overview, session.document.descriptors)
    : null;
  return updateAndActivateTab(state, fileTab.id, {
    ...fileTab,
    preview: previewPage !== null && previewPage === nextPage ? fileTab.preview : null,
    route,
  });
}

/** The Session's frozen producer, never the new-request default, decides a Run's admission. */
function runPublicationAdmitted(
  state: InspectorWorkspaceState,
  sessionId: string,
  run: QueryRun,
): boolean {
  const session = state.sessions[sessionId];
  return session !== undefined
    && admitRunPublication(session.overview.worker ?? null, run, session.overview.targetKind);
}

function createRunTab(
  state: InspectorWorkspaceState,
  sessionId: string,
  run: QueryRun,
  activate: boolean,
  sourceTabId?: string,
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

  const namedRun: QueryRun = { ...run, displayOrdinal: state.nextRunOrdinal };
  const producer = session.overview.worker
    ? Object.freeze({ ...session.overview.worker }) : null;
  const tabId = `run-tab-${state.nextTabOrdinal}`;
  const tab: InspectionTabState = {
    id: tabId,
    sessionId,
    kind: "run",
    route: { root: "run", page: "summary" },
    run: namedRun,
    producer,
  };
  const previousActivePaneId = state.activePaneId;
  const previousActiveTabId = state.panes[paneId]?.activeTabId ?? null;
  const appended = appendTabToPane({
    ...updateSession(state, sessionId, current => ({ ...current, latestRun: namedRun })),
    tabs: { ...state.tabs, [tabId]: tab },
    nextTabOrdinal: state.nextTabOrdinal + 1,
    nextRunOrdinal: state.nextRunOrdinal + 1,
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

/**
 * Whether a Tab's Session is in the middle of a native close, which freezes
 * every Workspace move of that Tab. A generation Tab has no Session to wait on.
 */
function tabSessionClosing(
  state: InspectorWorkspaceState,
  tabId: string,
): boolean {
  const sessionId = tabSessionId(state.tabs[tabId]);
  return sessionId !== null && Boolean(state.sessions[sessionId]?.closeRequest);
}

function generationTabForJob(
  state: InspectorWorkspaceState,
  jobId: string,
): GenerationTabState | null {
  return Object.values(state.tabs).find(
    (tab): tab is GenerationTabState => tab.kind === "generation" && tab.jobId === jobId,
  ) ?? null;
}

/**
 * One job is one Tab (ADR-0092). Showing a job that already has a Tab
 * activates that Tab wherever it sits, so "Show generation" from the sidebar
 * can never litter Panes with copies of the same batch.
 */
function openGenerationTab(
  state: InspectorWorkspaceState,
  snapshot: GenerationSnapshot,
  preferredPaneId: PaneId,
): InspectorWorkspaceState {
  const existing = generationTabForJob(state, snapshot.jobId);
  if (existing) {
    const paneId = findTabPaneId(state, existing.id);
    const synced = syncGenerationTabs(state, snapshot);
    return paneId ? activateWorkspaceTab(synced, paneId, existing.id) : synced;
  }
  const paneId = stablePaneFallback(state, preferredPaneId);
  const tabId = `generation-tab-${state.nextTabOrdinal}`;
  const tab: GenerationTabState = {
    id: tabId,
    kind: "generation",
    jobId: snapshot.jobId,
    snapshot,
  };
  return appendTabToPane({
    ...state,
    tabs: { ...state.tabs, [tabId]: tab },
    nextTabOrdinal: state.nextTabOrdinal + 1,
  }, paneId, tabId);
}

/**
 * A Tab follows its job only while the job is running. Once the Tab holds a
 * terminal snapshot it is that batch's record, and no later reading — not even
 * a stray poll of the same job — may rewrite it.
 */
function syncGenerationTabs(
  state: InspectorWorkspaceState,
  snapshot: GenerationSnapshot,
): InspectorWorkspaceState {
  let tabs = state.tabs;
  for (const tab of Object.values(state.tabs)) {
    if (
      tab.kind !== "generation"
      || tab.jobId !== snapshot.jobId
      || tab.snapshot === snapshot
      || !generationIsActive(tab.snapshot.phase)
    ) continue;
    if (tabs === state.tabs) tabs = { ...state.tabs };
    tabs[tab.id] = { ...tab, snapshot };
  }
  return tabs === state.tabs ? state : { ...state, tabs };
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

/** The File Tab under this id, or null when the id names any other kind. */
function fileTabRecord(
  state: InspectorWorkspaceState,
  tabId: string,
): Extract<InspectionTabState, { kind: "file" }> | null {
  const tab = state.tabs[tabId];
  return tab?.kind === "file" ? tab : null;
}

function fileTabForSession(
  state: InspectorWorkspaceState,
  sessionId: string,
): Extract<InspectionTabState, { kind: "file" }> | null {
  return Object.values(state.tabs).find(
    (tab): tab is Extract<InspectionTabState, { kind: "file" }> => (
      tab.kind === "file" && tab.sessionId === sessionId
    ),
  ) ?? null;
}

function moveTabToSplit(
  state: InspectorWorkspaceState,
  tabId: string,
  targetPaneId: PaneId,
  direction: WorkspaceSplitDirection,
): InspectorWorkspaceState {
  const sourcePaneId = findTabPaneId(state, tabId);
  if (
    !sourcePaneId
    || !state.panes[targetPaneId]
    || (sourcePaneId === targetPaneId
      && (state.panes[sourcePaneId]?.tabIds.length ?? 0) <= 1)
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
    ...mapEditorLayouts(state, (layout) => splitPaneNode(
      layout,
      targetPaneId,
      newPaneId,
      splitId,
      direction,
      50,
    )),
    nextPaneOrdinal: state.nextPaneOrdinal + 1,
    nextSplitOrdinal: state.nextSplitOrdinal + 1,
  };
  return moveExistingTab(splitState, tabId, newPaneId);
}

/**
 * Merge every Tab of one Pane into another and let the emptied Pane contract
 * out of the Split Tree. This is the group-level counterpart to moving a single
 * Tab, so dragging a Pane's Tab strip relocates the whole group at once.
 */
function movePaneGroup(
  state: InspectorWorkspaceState,
  sourcePaneId: PaneId,
  targetPaneId: PaneId,
): InspectorWorkspaceState {
  const source = state.panes[sourcePaneId];
  const target = state.panes[targetPaneId];
  if (!source || !target || sourcePaneId === targetPaneId) return state;
  const moved = source.tabIds.filter((id) => !target.tabIds.includes(id));
  if (moved.length === 0) return state;
  return contractEmptyPanes({
    ...state,
    panes: {
      ...state.panes,
      [sourcePaneId]: { ...source, tabIds: [], activeTabId: null },
      [targetPaneId]: {
        ...target,
        tabIds: [...target.tabIds, ...moved],
        // The group keeps the Tab the user was looking at, not the last one
        // that happened to be appended.
        activeTabId: source.activeTabId ?? moved[moved.length - 1],
      },
    },
    activePaneId: targetPaneId,
  });
}

/** Open a Pane beside the target and land the whole source group in it. */
function splitPaneGroup(
  state: InspectorWorkspaceState,
  sourcePaneId: PaneId,
  targetPaneId: PaneId,
  direction: WorkspaceSplitDirection,
): InspectorWorkspaceState {
  const source = state.panes[sourcePaneId];
  // Splitting a Pane away from itself would just rebuild the same Pane beside
  // an empty one, which contracts straight back.
  if (!source || !state.panes[targetPaneId] || sourcePaneId === targetPaneId) {
    return state;
  }
  const newPaneId = `pane-${state.nextPaneOrdinal}`;
  const splitId = `split-${state.nextSplitOrdinal}`;
  return movePaneGroup({
    ...state,
    panes: {
      ...state.panes,
      [newPaneId]: { id: newPaneId, tabIds: [], activeTabId: null },
    },
    ...mapEditorLayouts(state, (layout) => splitPaneNode(
      layout,
      targetPaneId,
      newPaneId,
      splitId,
      direction,
      50,
    )),
    nextPaneOrdinal: state.nextPaneOrdinal + 1,
    nextSplitOrdinal: state.nextSplitOrdinal + 1,
  }, sourcePaneId, newPaneId);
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
  return contractEmptyPanes(removeTabRecord({
    ...state,
    panes: {
      ...state.panes,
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
  // A Session-less Tab releases no native Session.
  if (!isSessionTab(tab)) return { ...state, tabs };
  const hasSessionReference = Object.values(tabs).some(
    (candidate) => tabSessionId(candidate) === tab.sessionId,
  );
  if (hasSessionReference) return { ...state, tabs };
  const sessions = { ...state.sessions };
  delete sessions[tab.sessionId];
  return {
    ...state,
    tabs,
    sessions,
    runningSessionIds: state.runningSessionIds.filter(id => id !== tab.sessionId),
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
  if (activeTab?.kind === "file" && activeTab.sessionId === sessionId) {
    return activeTab;
  }
  for (const paneId of workspacePaneIds(state)) {
    for (const tabId of state.panes[paneId]?.tabIds ?? []) {
      const tab = state.tabs[tabId];
      if (tab?.kind === "file" && tab.sessionId === sessionId) return tab;
    }
  }
  return null;
}

function contractEmptyPanes(
  state: InspectorWorkspaceState,
): InspectorWorkspaceState {
  return contractEditorPanes(state);
}

/**
 * One atomic epoch-loss transition for every matching Session (ADR-0145). A
 * Session stays live only while its exact entry is ready on the same epoch.
 * Loss keeps identity, SQL, route intent, retained evidence and Tab placement,
 * invalidates every pending request so late old-epoch replies are rejected,
 * and turns a current resource report into a last-reported one.
 */
function applyWorkerDirectory(
  state: InspectorWorkspaceState,
  action: Extract<InspectorWorkspaceAction, { type: "workers/directory-applied" }>,
): InspectorWorkspaceState {
  const entries = new Map(action.workers.map((worker) => [worker.entryReference, worker]));
  let next = state;
  for (const session of Object.values(state.sessions)) {
    if (session.worker === null || session.presentation.state !== "live") continue;
    const entry = entries.get(session.worker.entryReference);
    if (
      entry !== undefined
      && entry.status === "ready"
      && entry.epochReference === session.worker.epochReference
    ) continue;
    const lost: InspectionSessionState = {
      ...invalidateSessionRequests(session),
      presentation: {
        state: "lost",
        entryReference: session.worker.entryReference,
        epochReference: session.worker.epochReference,
        directoryRevision: action.directoryRevision,
      },
      resourceReport: session.resourceReport === "current"
        ? "lastReported"
        : session.resourceReport,
    };
    next = {
      ...next,
      sessions: { ...next.sessions, [session.id]: lost },
      runningSessionIds: next.runningSessionIds.filter(id => id !== session.id),
    };
    for (const tab of Object.values(next.tabs)) {
      if (tab.kind !== "file" || tab.sessionId !== session.id) continue;
      next = updateTab(clearQueryProgress(next, tab.id), tab.id, (current) => (
        current.kind === "file"
          ? { ...current, rows: discardPendingRows(current.rows), preview: discardPendingPreview(current.preview) }
          : current
      ));
    }
  }
  return next;
}

function invalidateSessionRequests(session: InspectionSessionState): InspectionSessionState {
  const document = discardPendingDocument(session.document);
  return document === session.document ? session : { ...session, document };
}

/** Hand one Tab's exact slot to another Tab and release the old record. */
function replaceTabInSlot(
  state: InspectorWorkspaceState,
  oldTabId: string,
  newTabId: string,
): InspectorWorkspaceState {
  const paneId = findTabPaneId(state, oldTabId);
  if (!paneId) return placeNewTab(state, newTabId, "current", state.activePaneId);
  const pane = state.panes[paneId];
  const swapped: InspectorWorkspaceState = {
    ...state,
    panes: {
      ...state.panes,
      [paneId]: {
        ...pane,
        tabIds: pane.tabIds.map((id) => (id === oldTabId ? newTabId : id)),
        activeTabId: pane.activeTabId === oldTabId ? newTabId : pane.activeTabId,
      },
    },
  };
  return removeTabRecord(swapped, oldTabId);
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
  overview: DocumentOverview,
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

function cloneOverview(overview: DocumentOverview): DocumentOverview {
  // A decoded Inspection Document is frozen; only the warnings list is copied.
  return { ...overview, warnings: [...overview.warnings] };
}

function startSessionClose(
  state: InspectorWorkspaceState,
  action: Extract<InspectorWorkspaceAction, { type: "session/close-started" }>,
): InspectorWorkspaceState {
  const tab = state.tabs[action.tabId];
  const session = state.sessions[action.sessionId];
  if (
    !tab
    || tabSessionId(tab) !== action.sessionId
    || !session
    || session.closeRequest !== null
    || state.runningSessionIds.includes(action.sessionId)
    || sessionTabReferenceCount(state, action.sessionId) !== 1
  ) return state;
  const withoutPreview = updateTab(state, action.tabId, (current) => (
    current.kind === "file"
      ? { ...current, rows: discardPendingRows(current.rows), preview: null }
      : current
  ));
  return updateSession(withoutPreview, action.sessionId, (current) => ({
    ...invalidateSessionRequests(current),
    closeRequest: { requestId: action.requestId, tabId: action.tabId },
    error: null,
    errorCategory: null,
  }));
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
