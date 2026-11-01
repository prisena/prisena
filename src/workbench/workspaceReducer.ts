import { contractEditorPanes, detachEditorTab, focusEditorWindow, layoutForPane, mapEditorLayouts, moveEditorTab, rememberEditorFocus, returnEditorWindow, workspacePaneIds } from "./editorWindowState";
import { defaultQueryForOverview } from "../queryDraft";
import type {
  DocumentOverview,
  GenerationSnapshot,
  InspectionRoute,
  OpenAttemptSnapshot,
  OpeningPhaseUnits,
  PaneId,
  QueryFailure,
  QueryRun,
  RunEvidence,
  QueryRunExecution,
  RunInput,
  RunRecord,
  RunState,
  WorkspaceSplitDirection,
} from "../types";
import {
  appendRunRecord,
  closeRunRecord,
  DEFAULT_RUNTIME_METRICS,
  runStateIsPending,
  updateRunRecord,
} from "./runRecords";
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
import {
  admitRunPublication,
  chooseRunRoute,
  DEFAULT_RUN_PAGE_CHOICE,
  initialRunRoute,
  resolveRunRoute,
  runRouteIsOffered,
  runViewRouteFor,
  runViewsSelectable,
} from "./runPages";
import { MAX_WINDOW_PENDING_OPENS } from "../shared/openPolicy";
import {
  editorSessionFor,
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
  type SessionQueryInFlight,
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

/**
 * A Run seeded after the first, as its Query settled: succeeded with its
 * Results and evidence, or failed with its Worker's failure and the evidence
 * it left.
 */
export type SeededRun = { readonly input: RunInput; readonly runId: string } & (
  | { readonly query: QueryRun }
  | { readonly failure: QueryFailure; readonly evidence: RunEvidence | null }
);

export function createInspectorWorkspaceState(
  /** A Session to seed, as the Browser Mock publishes its recorded Open. */
  initialOverview?: DocumentOverview | null,
  /** A retained Run the seeded Session's producer admits. */
  initialRun?: QueryRun,
  /** Runs seeded after `initialRun`, in order, each as its Query settled. */
  furtherRuns: readonly SeededRun[] = [],
  /** The seed publication time, independent of source filesystem facts. */
  initialOpenedAt?: string,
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
    runPage: DEFAULT_RUN_PAGE_CHOICE,
  };
  if (!initialOverview) return empty;
  if (!initialOpenedAt) throw new Error("A seeded Session requires its opening time");

  const opened = inspectorWorkspaceReducer(empty, {
    type: "session/opened",
    placement: "current",
    session: {
      overview: initialOverview,
      openedAt: initialOpenedAt,
      queryDraft: initialRun?.sql ?? defaultQueryForOverview(initialOverview),
    },
  });
  if (!initialRun) return opened;
  // A seeded Run obeys the same admission as a published one: a refused Run
  // gets no Run Tab. It is an accepted, succeeded Run like any other.
  const sessionId = initialOverview.sessionId;
  if (!runPublicationAdmitted(opened, sessionId, initialRun)) return opened;
  const seeded = inspectorWorkspaceReducer(opened, {
    type: "run/submitted", sessionId, tabId: sessionId, attemptId: "seeded-run",
    input: { sql: initialRun.sql, captureProfile: { runtimeMetrics: DEFAULT_RUNTIME_METRICS } },
    submittedAtMillis: null,
  });
  const accepted = inspectorWorkspaceReducer(seeded, {
    type: "run/accepted", sessionId, attemptId: "seeded-run", runId: initialRun.runId, acceptedAtMillis: null,
  });
  const succeeded = inspectorWorkspaceReducer(accepted, {
    type: "run/succeeded", sessionId, attemptId: "seeded-run", query: initialRun,
  });
  const allSeeded = furtherRuns.reduce((state, run, index) => (
    seedFurtherRun(state, sessionId, `seeded-run-${index + 2}`, run)
  ), succeeded);
  // The seed lands on the File Tab, as a reader who has not looked yet, and
  // seeding visits nothing: the history keeps the File Tab's one anchor.
  const fileTab = allSeeded.tabs[sessionId];
  const landed = fileTab ? activateWorkspaceTab(allSeeded, INITIAL_PANE_ID, fileTab.id) : allSeeded;
  return { ...landed, navigation: opened.navigation };
}

/**
 * One further seeded Run, through the actions a live Run dispatches:
 * submitted, accepted, then succeeded, or failed with the evidence it left.
 * A Run the producer does not admit gets no Run Tab.
 */
function seedFurtherRun(
  state: InspectorWorkspaceState,
  sessionId: string,
  attemptId: string,
  run: SeededRun,
): InspectorWorkspaceState {
  if ("query" in run && !runPublicationAdmitted(state, sessionId, run.query)) return state;
  const submitted = inspectorWorkspaceReducer(state, {
    type: "run/submitted", sessionId, tabId: sessionId, attemptId, input: run.input, submittedAtMillis: null,
  });
  const accepted = inspectorWorkspaceReducer(submitted, {
    type: "run/accepted", sessionId, attemptId, runId: run.runId, acceptedAtMillis: null,
  });
  return "query" in run
    ? inspectorWorkspaceReducer(accepted, { type: "run/succeeded", sessionId, attemptId, query: run.query })
    : inspectorWorkspaceReducer(accepted, {
      type: "run/failed", sessionId, attemptId, endedAtMillis: null, error: run.failure, evidence: run.evidence,
    });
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
      const snapshot = retainCopyReading(attempt.snapshot, action.snapshot);
      const tab = currentOpeningTab(state, action.openRequestId);
      const advanced = tab ? advanceOpeningTab(tab, snapshot) : undefined;
      return {
        ...state,
        openAttempts: { ...state.openAttempts, [action.openRequestId]: {
          ...attempt, snapshot,
          cancelRequest: snapshot.status === "canceling"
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
    case "workspace/open-resolved-run-only": {
      const request = state.openAttempts[action.openRequestId];
      const opening = currentOpeningTab(state, action.openRequestId);
      const session = state.sessions[action.sessionId];
      const paneId = opening ? findTabPaneId(state, opening.id) : null;
      if (!request || !opening || !paneId || !session || session.closeRequest
        || fileTabForSession(state, session.id) || state.tabs[session.id]) return state;
      const ended = finishOpenRequest(state, action.openRequestId);
      // A canceled or closed Open reopens nothing.
      if (request.closeRequested || request.cancelRequest !== "idle") return closeWorkspaceTab(ended, opening.id);
      const present = openMayPresent(state, action.openRequestId)
        && state.panes[state.activePaneId]?.activeTabId === opening.id;
      const at = state.panes[paneId]?.tabIds.indexOf(opening.id) ?? -1;
      const reopened = reopenSessionFileTab(ended, session.id, paneId, at < 0 ? undefined : at, action.route, present);
      const closed = closeWorkspaceTab(reopened, opening.id);
      return present ? activateWorkspaceTab(closed, paneId, session.id) : closed;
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
        refusal: null,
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
    case "run/view-selected": {
      // One of the Run page's three views, by its evidence Tab, ⌘1–⌘3 (#658) or
      // the Query menu: the same navigation as its toggle or Outline row.
      const tab = state.tabs[action.tabId];
      if (tab?.kind !== "run" || !runViewsSelectable(tab.run, tab.evidence)) return state;
      return navigateWorkspaceTab(state, tab.id,
        runViewRouteFor(tab.run, tab.evidence, tab.route, state.runPage, action.view));
    }
    case "session/set-query-draft":
      if (state.sessions[action.sessionId]?.closeRequest) return state;
      return updateSession(state, action.sessionId, (session) => (
        session.queryDraft === action.sql ? session : { ...session, queryDraft: action.sql }
      ));
    case "session/set-runtime-metrics":
      if (state.sessions[action.sessionId]?.closeRequest) return state;
      return updateSession(state, action.sessionId, (session) => (
        session.runtimeMetrics === action.runtimeMetrics
          ? session : { ...session, runtimeMetrics: action.runtimeMetrics }
      ));
    case "session/editor-requested":
      return requestSessionEditor(state, action);
    case "session/file-tab-reopened":
      return reopenSessionFileTab(state, action.sessionId, action.paneId, undefined, action.route, true);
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
    case "run/submitted":
      return submitRun(state, action);
    case "run/accepted": {
      const session = state.sessions[action.sessionId];
      const inFlight = session?.inFlight;
      if (!session || inFlight?.attemptId !== action.attemptId || inFlight.runId !== null) return state;
      return acceptRun(state, session.id, inFlight, action.runId, action.acceptedAtMillis);
    }
    case "run/progress":
      return reduceSubmissionOrRun(state, action.sessionId, action.attemptId, (inFlight) => ({
        ...inFlight, reading: action.reading,
      }), (execution) => {
        const runState: RunState = action.reading.state === "queued" || action.reading.state === "awaitingCredentials"
          ? "queued" : "running";
        return execution.reading === action.reading && execution.state === runState
          ? execution : { ...execution, reading: action.reading, state: runState };
      });
    case "run/delivering": {
      const inFlight = state.sessions[action.sessionId]?.inFlight;
      // Only an accepted Run delivers what it left.
      if (inFlight?.attemptId !== action.attemptId || inFlight.runId === null || inFlight.delivering) return state;
      return updateSession(state, action.sessionId, (current) => ({
        ...current, inFlight: { ...inFlight, delivering: true },
      }));
    }
    case "run/cancel-requested":
    case "run/cancel-refused": {
      const requested = action.type === "run/cancel-requested";
      const inFlight = state.sessions[action.sessionId]?.inFlight;
      // A submission has no Cancel until it is accepted (identity rules D1).
      if (inFlight?.attemptId !== action.attemptId || inFlight.runId === null) return state;
      const marked = Boolean(inFlight.cancelRequested) === requested ? state
        : updateSession(state, action.sessionId, (current) => ({
            ...current, inFlight: { ...inFlight, cancelRequested: requested },
          }));
      return reduceSubmissionOrRun(marked, action.sessionId, action.attemptId, null, (execution) => (
        Boolean(execution.cancelRequested) === requested ? execution : { ...execution, cancelRequested: requested }
      ));
    }
    case "run/succeeded": {
      const session = state.sessions[action.sessionId];
      let inFlight = session?.inFlight;
      if (!session || inFlight?.attemptId !== action.attemptId) return state;
      let next = state;
      // A Job is accepted before it completes; a completion that outran its
      // own acceptance is accepted here first, so it still gets its number.
      if (inFlight.runId === null) {
        next = acceptRun(state, session.id, inFlight, action.query.runId, null);
        inFlight = next.sessions[session.id]?.inFlight;
        if (!inFlight) return state;
      }
      if (action.query.runId !== inFlight.runId) return next === state ? state : next;
      // Admission precedes every mutation: a refused Run keeps no evidence.
      if (!runPublicationAdmitted(next, session.id, action.query)) return next === state ? state : next;
      return endRun(next, session.id, "succeeded", action.query.durationMs, null, action.query, action.query.evidence);
    }
    case "run/released": {
      const session = state.sessions[action.sessionId];
      let inFlight = session?.inFlight;
      if (!session || inFlight?.attemptId !== action.attemptId) return state;
      let next = state;
      if (inFlight.runId === null) {
        next = acceptRun(state, session.id, inFlight, action.runId, null);
        inFlight = next.sessions[session.id]?.inFlight;
        if (!inFlight) return state;
      }
      if (action.runId !== inFlight.runId) return next === state ? state : next;
      // Nothing of a released Job is published: no Results, no evidence.
      return endRun(next, session.id, "succeeded", action.durationMs, null, null, null);
    }
    case "run/failed": {
      const session = state.sessions[action.sessionId];
      const inFlight = session?.inFlight;
      if (!session || inFlight?.attemptId !== action.attemptId) return state;
      if (inFlight.runId === null) return refuseSubmission(state, session.id, action.error);
      return endRun(state, session.id, "failed", elapsedSince(inFlight, action.endedAtMillis), action.error, null,
        action.evidence ?? null);
    }
    case "run/canceled": {
      const session = state.sessions[action.sessionId];
      const inFlight = session?.inFlight;
      if (!session || inFlight?.attemptId !== action.attemptId) return state;
      if (inFlight.runId === null) {
        return refuseSubmission(state, session.id, {
          message: "The submission was canceled before it was accepted.",
          code: "submissionCanceled", subject: null, detailOmitted: false,
        });
      }
      return endRun(state, session.id, "canceled", elapsedSince(inFlight, action.endedAtMillis), null, null,
        action.evidence ?? null);
    }
    case "tab/set-run-pinned": {
      const tab = state.tabs[action.tabId];
      if (tab?.kind !== "run" || tab.pinned === action.pinned || tabSessionClosing(state, action.tabId)) return state;
      return { ...state, tabs: { ...state.tabs, [tab.id]: { ...tab, pinned: action.pinned } } };
    }
    case "run/profile-disclosure": {
      // Presentation of the Tab's own Profile (#655 D1): kept with the Tab, gone when it closes.
      const tab = state.tabs[action.tabId];
      if (tab?.kind !== "run") return state;
      const current = tab.profileDisclosure;
      const next = action.disclosure;
      if (next.inspector !== "metrics" && next.inspector !== "observations") return state;
      if (next.table !== "metrics" && next.table !== "observations") return state;
      if (current?.inspector === next.inspector && current.table === next.table) return state;
      if (current === undefined && next.inspector === "metrics" && next.table === "metrics") return state;
      return {
        ...state,
        tabs: {
          ...state.tabs,
          [tab.id]: { ...tab, profileDisclosure: Object.freeze({ inspector: next.inspector, table: next.table }) },
        },
      };
    }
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
      // A queued or running Run's Tab closes only once its cancel was asked
      // for, after the reader confirmed (ADR-0180 decision 6). Any other Tab
      // of a Session with more than one closes even while its Run runs; the
      // last one needs the native close, which waits for the Run to settle.
      if (runTabIsPending(tab) && action.cancelingRun !== true) return state;
      return state.sessions[tab.sessionId]?.closeRequest !== null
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
  }
}

function withoutRunningQuery(
  state: InspectorWorkspaceState,
  sessionId: string,
): InspectorWorkspaceState {
  return { ...state, runningSessionIds: state.runningSessionIds.filter(id => id !== sessionId) };
}

/**
 * The editor page submitted a Query (ADR-0180 decision 4). One unfinished
 * Query per Session, started only from its File Tab, and only while the
 * Session is live and reads nothing else.
 */
function submitRun(
  state: InspectorWorkspaceState,
  action: Extract<InspectorWorkspaceAction, { type: "run/submitted" }>,
): InspectorWorkspaceState {
  const tab = state.tabs[action.tabId];
  if (tab?.kind !== "file" || tab.sessionId !== action.sessionId) return state;
  const session = state.sessions[action.sessionId];
  if (
    !session
    || session.inFlight !== null
    || state.runningSessionIds.includes(action.sessionId)
    || Object.values(state.openAttempts).some(({ snapshot }) => snapshot?.status === "running" || snapshot?.status === "canceling")
    || !sessionIsLive(session)
    || sessionHasPendingActivity(state, action.sessionId)
  ) return state;
  const inFlight: SessionQueryInFlight = {
    attemptId: action.attemptId,
    input: action.input,
    submittedAtMillis: action.submittedAtMillis,
    fileTabId: action.tabId,
    runId: null,
    acceptedAtMillis: null,
  };
  return updateSession(
    { ...state, runningSessionIds: [...state.runningSessionIds, action.sessionId] },
    action.sessionId,
    (current) => ({ ...current, inFlight, refusal: null, error: null, errorCategory: null }),
  );
}

/**
 * The Job's `submitted` made the submission a Run (ADR-0180 decisions 1–3):
 * it gets the next Run number, its own Run Tab in the Pane of the File Tab
 * that submitted it, and becomes the Current Run. Focus follows only when
 * the reader has not moved since pressing Run (`queryMayPresent`).
 */
function acceptRun(
  state: InspectorWorkspaceState,
  sessionId: string,
  inFlight: SessionQueryInFlight,
  runId: string,
  acceptedAtMillis: number | null,
): InspectorWorkspaceState {
  const session = state.sessions[sessionId];
  if (!session || !runId) return state;
  const submittingTab = fileTabRecord(state, inFlight.fileTabId);
  const fileTab = submittingTab?.sessionId === sessionId ? submittingTab : fileTabForSession(state, sessionId);
  const paneId = (fileTab ? findTabPaneId(state, fileTab.id) : null)
    ?? findSessionPaneId(state, sessionId)
    ?? stablePaneFallback(state, state.activePaneId);
  const displayOrdinal = state.nextRunOrdinal;
  const tabId = `run-tab-${state.nextTabOrdinal}`;
  const execution: QueryRunExecution = Object.freeze({
    runId,
    displayOrdinal,
    input: inFlight.input,
    state: "queued",
    attemptId: inFlight.attemptId,
    acceptedAtMillis,
    durationMs: null,
    failure: null,
  });
  const record: RunRecord = Object.freeze({
    runId,
    displayOrdinal,
    input: inFlight.input,
    state: "queued",
    durationMs: null,
    tabId,
    closedSequence: null,
  });
  const producer = session.overview.worker ? Object.freeze({ ...session.overview.worker }) : null;
  const tab: InspectionTabState = {
    id: tabId,
    sessionId,
    kind: "run",
    // The view the reader last chose carries to the next Run's page (ADR-0182).
    route: initialRunRoute(state.runPage),
    pinned: false,
    execution,
    run: null,
    evidence: null,
    producer,
  };
  const previousActivePaneId = state.activePaneId;
  const previousActiveTabId = state.panes[paneId]?.activeTabId ?? null;
  const appended = appendTabToPane({
    ...state,
    sessions: {
      ...state.sessions,
      [sessionId]: {
        ...session,
        inFlight: { ...inFlight, runId, acceptedAtMillis },
        currentRun: record,
        runs: appendRunRecord(session.runs, record),
        refusal: null,
      },
    },
    tabs: { ...state.tabs, [tabId]: tab },
    nextTabOrdinal: state.nextTabOrdinal + 1,
    nextRunOrdinal: state.nextRunOrdinal + 1,
  }, paneId, tabId, runTabInsertionIndex(state, paneId, sessionId, fileTab?.id));
  if (queryMayPresent(state, inFlight.fileTabId)) return appended;
  return {
    ...appended,
    activePaneId: previousActivePaneId,
    panes: {
      ...appended.panes,
      [paneId]: { ...appended.panes[paneId], activeTabId: previousActiveTabId },
    },
  };
}

/**
 * Fold one observation into the Session's unfinished Query: the submission's
 * own record before acceptance, the Run Tab (when it is still open) after.
 */
function reduceSubmissionOrRun(
  state: InspectorWorkspaceState,
  sessionId: string,
  attemptId: string,
  submission: ((inFlight: SessionQueryInFlight) => SessionQueryInFlight) | null,
  run: (execution: QueryRunExecution) => QueryRunExecution,
): InspectorWorkspaceState {
  const session = state.sessions[sessionId];
  const inFlight = session?.inFlight;
  if (!session || inFlight?.attemptId !== attemptId) return state;
  if (inFlight.runId === null) {
    return submission ? updateSession(state, sessionId, (current) => ({ ...current, inFlight: submission(inFlight) })) : state;
  }
  const runId = inFlight.runId;
  const tab = runTabForRun(state, sessionId, runId);
  let next = state;
  if (tab) {
    const execution = run(tab.execution);
    if (execution !== tab.execution) {
      next = updateTab(next, tab.id, (current) => current.kind === "run" ? { ...current, execution: Object.freeze(execution) } : current);
    }
  }
  const nextTab = runTabForRun(next, sessionId, runId);
  const runState = nextTab?.execution.state;
  if (runState !== undefined) {
    next = updateSession(next, sessionId, (current) => updateSessionRunRecord(current, runId, (record) => (
      record.state === runState ? record : { ...record, state: runState }
    )));
  }
  return next;
}

/**
 * The accepted Run ended (ADR-0180 decision 11): its Tab, when still open,
 * holds the outcome from now on — a succeeded Run's Results and every Run's
 * delivered evidence, in one terminal publication (#654 D1) — its record
 * keeps the state and duration, and the Session can start another Run.
 */
function endRun(
  state: InspectorWorkspaceState,
  sessionId: string,
  runState: Exclude<RunState, "queued" | "running">,
  durationMs: number | null,
  failure: QueryFailure | null,
  result: QueryRun | null,
  evidence: RunEvidence | null,
): InspectorWorkspaceState {
  const session = state.sessions[sessionId];
  const runId = session?.inFlight?.runId;
  if (!session || !runId) return state;
  const tab = runTabForRun(state, sessionId, runId);
  let next = withoutRunningQuery(updateSession(state, sessionId, (current) => ({
    ...updateSessionRunRecord(current, runId, (record) => ({ ...record, state: runState, durationMs })),
    inFlight: null,
  })), sessionId);
  if (tab) {
    const execution: QueryRunExecution = Object.freeze({
      ...tab.execution,
      state: runState,
      durationMs,
      failure,
      cancelRequested: false,
      reading: undefined,
    });
    const run = result ? Object.freeze({ ...result, displayOrdinal: tab.execution.displayOrdinal }) : null;
    // The view chosen at acceptance stays; an address this Run's evidence
    // does not have becomes its nearest one (ADR-0182).
    next = updateTab(next, tab.id, (current) => current.kind === "run"
      ? { ...current, execution, run, evidence, route: resolveRunRoute(run, evidence, current.route) }
      : current);
  }
  return next;
}

/** Update both the bounded menu record and the independently retained Current Run. */
function updateSessionRunRecord(
  session: InspectionSessionState,
  runId: string,
  update: (record: RunRecord) => RunRecord,
): InspectionSessionState {
  const runs = updateRunRecord(session.runs, runId, update);
  const currentRun = session.currentRun?.runId === runId
    ? runs.find((record) => record.runId === runId) ?? update(session.currentRun)
    : session.currentRun;
  return runs === session.runs && currentRun === session.currentRun ? session : { ...session, runs, currentRun };
}

/** A submission refused before acceptance is not a Run: no Tab, no number (ADR-0180 decision 1). */
function refuseSubmission(
  state: InspectorWorkspaceState,
  sessionId: string,
  refusal: QueryFailure,
): InspectorWorkspaceState {
  return withoutRunningQuery(updateSession(state, sessionId, (current) => ({
    ...current, inFlight: null, refusal,
  })), sessionId);
}

function elapsedSince(inFlight: SessionQueryInFlight, endedAtMillis: number | null): number | null {
  if (inFlight.acceptedAtMillis === null || endedAtMillis === null) return null;
  return Math.max(0, Math.round(endedAtMillis - inFlight.acceptedAtMillis));
}

/** The open Run Tab of one of a Session's Runs, if any. */
function runTabForRun(
  state: InspectorWorkspaceState,
  sessionId: string,
  runId: string,
): Extract<InspectionTabState, { kind: "run" }> | null {
  const tabId = state.sessions[sessionId]?.runs.find((record) => record.runId === runId)?.tabId;
  const tab = tabId ? state.tabs[tabId] : undefined;
  return tab?.kind === "run" && tab.sessionId === sessionId && tab.execution.runId === runId ? tab : null;
}

/** Whether a Run Tab holds a Run that is still queued or running. */
export function runTabIsPending(tab: InspectionTabState | undefined): boolean {
  return tab?.kind === "run" && runStateIsPending(tab.execution.state);
}

/**
 * Edit SQL and Use this SQL (ADR-0180): the editor page of the Session that
 * ran the Tab's Run, or of its successor; a closed File Tab reopens beside
 * the asking Tab. Use this SQL replaces the draft; nothing runs.
 */
function requestSessionEditor(
  state: InspectorWorkspaceState,
  action: Extract<InspectorWorkspaceAction, { type: "session/editor-requested" }>,
): InspectorWorkspaceState {
  const source = state.tabs[action.sourceTabId];
  if (!source || !isSessionTab(source)) return state;
  const sessionId = editorSessionFor(state, source.sessionId);
  const session = sessionId ? state.sessions[sessionId] : null;
  if (!session) return state;
  let next = state;
  if (action.sql !== undefined && action.sql !== session.queryDraft) {
    next = updateSession(next, session.id, (current) => ({ ...current, queryDraft: action.sql! }));
  }
  if (action.collectMetrics && session.runtimeMetrics !== "collect") {
    next = updateSession(next, session.id, (current) => ({ ...current, runtimeMetrics: "collect" }));
  }
  const fileTab = fileTabForSession(next, session.id);
  if (fileTab) return navigateWorkspaceTab(next, fileTab.id, { root: "query" });
  const paneId = findTabPaneId(next, source.id) ?? findSessionPaneId(next, session.id);
  if (!paneId) return next;
  const sourceIndex = next.panes[paneId]?.tabIds.indexOf(source.id) ?? -1;
  return reopenSessionFileTab(next, session.id, paneId, sourceIndex < 0 ? undefined : sourceIndex + 1, { root: "query" }, true);
}

/**
 * Open a File Tab for a Session only Run Tabs still reference (ADR-0180
 * decision 4 and Q14 of the identity rules). The File Tab is the Session's
 * one editor, so it takes the Session's id as every File Tab does.
 */
function reopenSessionFileTab(
  state: InspectorWorkspaceState,
  sessionId: string,
  paneId: PaneId,
  index: number | undefined,
  route: InspectionRoute,
  activate: boolean,
): InspectorWorkspaceState {
  const session = state.sessions[sessionId];
  const pane = state.panes[paneId];
  if (!session || session.closeRequest || !pane || fileTabForSession(state, sessionId) || state.tabs[sessionId]) return state;
  const tab: InspectionTabState = {
    id: sessionId,
    sessionId,
    kind: "file",
    route: normalizeFileTabRoute(route, session.overview, session.document.descriptors),
    rows: EMPTY_TAB_ROWS,
    preview: null,
  };
  const at = index === undefined ? pane.tabIds.length : Math.max(0, Math.min(index, pane.tabIds.length));
  return {
    ...state,
    tabs: { ...state.tabs, [tab.id]: tab },
    activePaneId: activate ? paneId : state.activePaneId,
    panes: {
      ...state.panes,
      [paneId]: {
        ...pane,
        tabIds: [...pane.tabIds.slice(0, at), tab.id, ...pane.tabIds.slice(at)],
        activeTabId: activate ? tab.id : pane.activeTabId,
      },
    },
  };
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
    queryDraft: action.session.queryDraft
      ?? copied?.queryDraft
      ?? defaultQueryForOverview(action.session.overview),
    // Reopen and Open Latest carry the metrics choice; a new file collects.
    runtimeMetrics: action.session.runtimeMetrics
      ?? copied?.runtimeMetrics
      ?? DEFAULT_RUNTIME_METRICS,
    inFlight: null,
    refusal: null,
    // A new Session starts with an empty Runs menu and no Current Run.
    currentRun: null,
    runs: [],
    successorSessionId: null,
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
  const predecessor = action.succeedsSessionId ? state.sessions[action.succeedsSessionId] : undefined;
  const withSession: InspectorWorkspaceState = {
    ...finishOpenRequest(state, action.openRequestId),
    sessions: {
      ...state.sessions,
      ...(predecessor ? { [predecessor.id]: { ...predecessor, successorSessionId: sessionId } } : {}),
      [sessionId]: session,
    },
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

/** Later Worker snapshots cannot erase bytes already reported by the copy stage. */
function retainCopyReading(previous: OpenAttemptSnapshot | null, snapshot: OpenAttemptSnapshot): OpenAttemptSnapshot {
  const last = previous?.sourceCopyProgress;
  if (!last) return snapshot;
  const current = snapshot.sourceCopyProgress;
  const completed = current?.completed ?? last.completed;
  const total = current?.total ?? last.total;
  if (current && completed === current.completed && total === current.total) return snapshot;
  return { ...snapshot, sourceCopyProgress: {
    state: current?.state ?? (snapshot.status === "queued" ? "queued" : snapshot.status === "canceling" ? "canceling" : "running"),
    completed, total,
  } };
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

/**
 * A new Run follows its file's last Run in this Pane, or its File Tab (#657
 * Q1), so a file's Runs read in number order beside it. A file's Runs are
 * every Run Tab whose editor is the submitting Session: its own, and after
 * Reopen the replaced Session's too, which `editorSessionFor` hands to this
 * one. The successor's File Tab takes the lost one's slot, so counting only
 * its own Runs put its first Run before the earlier ones.
 */
function runTabInsertionIndex(
  state: InspectorWorkspaceState,
  paneId: PaneId,
  sessionId: string,
  fileTabId: string | undefined,
): number {
  const tabIds = state.panes[paneId]?.tabIds ?? [];
  for (let index = tabIds.length - 1; index >= 0; index--) {
    const tab = state.tabs[tabIds[index]];
    if (tab?.kind === "run" && (tab.sessionId === sessionId || editorSessionFor(state, tab.sessionId) === sessionId)) {
      return index + 1;
    }
  }
  const fileIndex = fileTabId ? tabIds.indexOf(fileTabId) : -1;
  return fileIndex === -1 ? tabIds.length : fileIndex + 1;
}

function appendTabToPane(
  state: InspectorWorkspaceState,
  paneId: PaneId,
  tabId: string,
  targetIndex?: number,
): InspectorWorkspaceState {
  const originalPane = state.panes[paneId];
  const tab = state.tabs[tabId];
  if (!originalPane || !tab) return state;
  const tabIds = originalPane.tabIds.filter((id) => id !== tabId);
  tabIds.splice(targetIndex ?? tabIds.length, 0, tabId);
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
      // A Run Tab addresses only what its own immutable Run offers, and a
      // Run with no evidence yet has no view to choose (ADR-0182).
      if (!runViewsSelectable(sourceTab.run, sourceTab.evidence)
        || !runRouteIsOffered(sourceTab.run, sourceTab.evidence, requestedRoute)) return state;
      const activated = updateAndActivateTab(state, sourceTab.id, {
        ...sourceTab,
        route: requestedRoute,
        evidenceViews: {
          results: requestedRoute.view === "results" ? requestedRoute.part
            : sourceTab.evidenceViews?.results
              ?? (sourceTab.route.view === "results" ? sourceTab.route.part : "rows"),
          editor: requestedRoute.view !== "results" ? requestedRoute
            : sourceTab.evidenceViews?.editor
              ?? (sourceTab.route.view !== "results" ? sourceTab.route : null),
        },
      });
      const runPage = chooseRunRoute(state.runPage, requestedRoute);
      return runPage === state.runPage ? activated : { ...activated, runPage };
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
  // A closed Run Tab releases its evidence; its record stays in the Runs
  // menu and the Tab is not reopened (ADR-0180 decision 6).
  if (hasSessionReference) {
    return tab.kind === "run"
      ? updateSession({ ...state, tabs }, tab.sessionId, (session) => {
          const runs = closeRunRecord(session.runs, tab.id);
          const currentRun = session.currentRun === null ? null
            : runs.find((record) => record.runId === session.currentRun?.runId) ?? session.currentRun;
          return runs === session.runs ? session : { ...session, runs, currentRun };
        })
      : { ...state, tabs };
  }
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
    next = { ...next, sessions: { ...next.sessions, [session.id]: lost } };
    // The unfinished Query went with the Worker (ADR-0180 decision 7): an
    // accepted Run fails as `workerLost` on its own Run Tab; a submission is
    // refused. Ended Runs stay readable as delivered. A Run whose claim is
    // under way already ended: its claim settles it as its Worker reported
    // it, with what was delivered (ADR-0181 decision 5, #654 Q5).
    const inFlight = session.inFlight;
    if (inFlight?.delivering !== true) {
      if (inFlight?.runId) {
        next = endRun(next, session.id, "failed", null, WORKER_LOST_FAILURE, null, null);
      } else if (inFlight) {
        next = refuseSubmission(next, session.id, WORKER_LOST_FAILURE);
      }
      next = withoutRunningQuery(next, session.id);
    }
    for (const tab of Object.values(next.tabs)) {
      if (tab.kind !== "file" || tab.sessionId !== session.id) continue;
      next = updateTab(next, tab.id, (current) => (
        current.kind === "file"
          ? { ...current, rows: discardPendingRows(current.rows), preview: discardPendingPreview(current.preview) }
          : current
      ));
    }
  }
  return next;
}

/**
 * The failure a Run records when its Worker stopped under it: the Worker's,
 * not the statement's (ADR-0180 decision 7). The page states it in the
 * catalog's words; this message is the evidence's own.
 */
export const WORKER_LOST_FAILURE: QueryFailure = Object.freeze({
  message: "The Worker stopped before this Run finished.",
  code: "workerLost",
  subject: null,
  detailOmitted: false,
});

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
