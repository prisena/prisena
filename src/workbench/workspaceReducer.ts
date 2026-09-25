import { contractEditorPanes, detachEditorTab, focusEditorWindow, layoutForPane, mapEditorLayouts, moveEditorTab, rememberEditorFocus, returnEditorWindow, workspacePaneIds } from "./editorWindowState";
import { defaultQueryForOverview } from "../queryDraft";
import type {
  FileOverview,
  GenerationSnapshot,
  InspectionRoute,
  InspectorData,
  OpenAttemptSnapshot,
  OpeningPhaseUnits,
  PaneId,
  RetainedRun,
  QuickLookRequest,
  QuickLookState,
  SchemaField,
  WorkspaceSplitDirection,
  WorkspaceSplitNode,
} from "../types";
import {
  addressedAvroBlock,
  addressedAvroSubjectKey,
  addressedOrcStream,
  addressedOrcSubjectKey,
  addressedParquetPage,
  addressedParquetSubjectKey,
  inspectionRouteKey,
  normalizeFileTabRoute,
  avroRoute,
  csvRoute,
  icebergRoute,
  deltaRoute,
  hudiRoute,
  orcRoute,
  paimonRoute,
  parquetRoute,
} from "./inspectionRoute";
import {
  getLeafPaneIds,
  setSplitRatio,
  splitPaneNode,
} from "./layoutTree";
import {
  parquetPageCollectionKey,
  inspectionPreviewScopeKeyForRoute,
  recordInspectionPreviewOffset,
} from "./previewScope";
import { mergeParquetColumnPaths } from "./parquetColumnPaths";
import {
  createPluginFileSlot,
  discardPendingFileReadings,
  pluginFileRouteIsAdmitted,
  transitionPluginQuickLookUi,
  readFilePageDetail,
  readFilePreview,
  transitionPluginPageDetail,
  transitionPluginPreview,
  withFilePageDetail,
  withFilePreview,
} from "./pluginFileSlot";
import { admitRunPublication, pluginRunRouteIsAdmitted, type RunPublicationAdmission } from "./pluginRunRoute";
import { reduceLegacyTableParquetPageDetail } from "./legacyTableParquetPageDetail";
import {
  createPluginSessionSlot,
  discardPendingPluginSession,
  navigatePluginStructure,
  readSessionStructure,
  retainPluginRowGroups,
  transitionPluginColumns,
  transitionPluginPages,
  transitionPluginQuickLook,
  transitionPluginStructure,
} from "./pluginSessionSlot";
import { MAX_WINDOW_PENDING_OPENS } from "../shared/openPolicy";
import {
  findSessionPaneId,
  findTabPaneId,
  sessionHasPendingActivity,
  sessionTabReferenceCount,
} from "./workspaceSelectors";
import {
  EMPTY_OPENING_TARGET,
  EMPTY_QUICK_LOOK,
  EMPTY_QUICK_LOOK_EXPANDED,
  EMPTY_QUICK_LOOK_ROW_FILTER,
  isSessionTab,
  phaseUnitsAreMeaningful,
  tabSessionId,
  type GenerationTabState,
  type InspectionMetadataRequest,
  type InspectionOutlineColumnRequest,
  type InspectionOutlinePageRequest,
  type InspectionSessionMetadataState,
  type InspectionSessionState,
  type InspectionTabState,
  type InspectorPaneState,
  type InspectorWorkspaceState,
  type OpeningTabState,
  type SessionOpenPlacement,
  sessionIsLive,
} from "./workspaceState";
import type { InspectorWorkspaceAction } from "./workspaceActions";
import {
  createPaimonCurrentRevisionState,
  retainPaimonOutlinePage,
  retainPaimonRawValueWindow,
  samePaimonAccountPageRequest,
} from "./paimonCurrentRevisionState";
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
import {
  createPaimonOutlineStructureState,
  failPaimonOutlineStructureRequest,
  finishPaimonOutlineStructureRequest,
  retainPaimonOutlineStructureObservation,
  retainPaimonOutlineRoute,
  startPaimonOutlineStructureRequest,
} from "./paimonOutlineStructureState";
import { structureWindowRows } from "./inspectionPaging";
import { generationIsActive } from "../generator/generationModel";
import {
  createIcebergRevisionState,
  retainIcebergOutlinePage,
  retainIcebergRawValue,
  sameIcebergPageRequest,
} from "./icebergRevisionState";
import { createDeltaRevisionState, retainDeltaOutlinePage, sameDeltaPageRequest } from "./deltaRevisionState";
import { createHudiRevisionState, retainHudiOutlinePage, sameHudiPageRequest } from "./hudiRevisionState";

const INITIAL_PANE_ID = "pane-1";
const OUTLINE_PAGE_WINDOW_LIMIT = 4;

export type { InspectorWorkspaceAction } from "./workspaceActions";

export function createInspectorWorkspaceState(
  initialData?: InspectorData,
  /** A retained Run shape the seeded Session's producer admits, if not `initialData.query`. */
  initialRun?: RetainedRun,
): InspectorWorkspaceState {
  const empty: InspectorWorkspaceState = {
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
    runningSessionId: null,
    error: null,
    errorCategory: null,
    nextPaneOrdinal: 2,
    nextSplitOrdinal: 1,
    nextTabOrdinal: 1,
  };
  // Seeding initial Workspace state from an Inspector Data snapshot is only
  // implemented for a Parquet target; a Paimon snapshot falls back to empty.
  if (!initialData?.overview || initialData.targetKind !== "parquetFile") {
    return empty;
  }

  const seededRun = initialRun ?? initialData.query;
  const opened = openSession(empty, {
    type: "session/opened",
    placement: "current",
    session: {
      overview: initialData.overview,
      openedAt: initialData.overview.modifiedAt,
      queryDraft: seededRun?.sql
        ?? defaultQueryForOverview(initialData.overview),
      metadata: {
        ...emptyMetadata(),
        parquetSubjectKey: "session",
        rowGroups: initialData.rowGroups,
        rowGroupOffset: initialData.rowGroupOffset,
        rowGroupLimit: initialData.rowGroupLimit,
        rowGroupTotal: initialData.rowGroupTotal,
        columnPaths: initialData.columnPaths,
        columnChunks: initialData.columnChunks,
        pages: initialData.pages ?? {},
      },
    },
  });
  if (!seededRun) return opened;
  // A seeded Run obeys the same admission as a published one: a refused Run
  // becomes neither the Latest Run nor a Run Tab.
  const sessionId = initialData.overview.sessionId;
  const admission = runPublicationAdmission(opened, sessionId, seededRun);
  if (admission.kind === "refused") return opened;
  const withLatest = updateSession(opened, sessionId, (session) => ({ ...session, latestRun: seededRun }));
  return createRunTab(withLatest, sessionId, seededRun, admission, false);
}

export function inspectorWorkspaceReducer(
  state: InspectorWorkspaceState,
  action: InspectorWorkspaceAction,
): InspectorWorkspaceState {
  return rememberEditorFocus(reduceInspectorWorkspace(state, action));
}

function reduceInspectorWorkspace(
  state: InspectorWorkspaceState,
  action: InspectorWorkspaceAction,
): InspectorWorkspaceState {
  if (
    action.type === "quick-look/expand"
    || action.type === "quick-look/hover"
    || action.type === "quick-look/row-filter"
  ) {
    const tab = state.tabs[action.tabId];
    if (tab?.kind === "file") {
      const next = transitionPluginQuickLookUi(tab, action);
      if (next !== null) return next === tab ? state
        : updateTab(state, action.tabId, () => next);
    }
  }
  if (
    action.type === "quick-look/started"
    || action.type === "quick-look/loaded"
    || action.type === "quick-look/failed"
  ) {
    const session = state.sessions[action.sessionId];
    if (session) {
      const next = transitionPluginQuickLook(session, action);
      if (next !== null) return next === session ? state
        : updateSession(state, action.sessionId, () => next);
    }
  }
  if (
    "sessionId" in action
    && typeof action.sessionId === "string"
    && action.type.startsWith("metadata/")
  ) {
    const session = state.sessions[action.sessionId];
    if (session) {
      const route = "route" in action && action.route && typeof action.route === "object"
        ? action.route as InspectionRoute : null;
      const routeIsOpen = route !== null && Object.values(state.tabs).some(
        (tab) => isSessionTab(tab) && tab.sessionId === action.sessionId
          && inspectionRouteKey(tab.route) === inspectionRouteKey(route),
      );
      const outcome = transitionPluginStructure(session, action, {
        closing: !sessionIsLive(session),
        running: state.runningSessionId === action.sessionId,
        previewBusy: Object.values(state.tabs).some(
          (tab) => tab.kind === "file" && tab.sessionId === action.sessionId
            && readFilePreview(tab)?.loading === true,
        ),
        routeIsOpen,
      });
      if (outcome !== null) {
        const next = outcome.error === "clear"
          ? { ...outcome.session, error: null, errorCategory: null }
          : outcome.error
            ? { ...outcome.session, error: outcome.error.message, errorCategory: "metadata" as const }
            : outcome.session;
        return next === session ? state : updateSession(state, action.sessionId, () => next);
      }
    }
  }
  if (
    action.type === "preview/started"
    || action.type === "preview/loaded"
    || action.type === "preview/failed"
    || action.type === "preview/dismissed"
  ) {
    const parquet = reduceStandaloneParquetPreview(state, action);
    if (parquet !== null) return parquet;
  }
  switch (action.type) {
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
    case "orc/schema-loaded":
      return updateSession(state, action.sessionId, (session) => ({
        ...session,
        paimonOutlineStructure: retainPaimonOutlineStructureObservation(
          session.paimonOutlineStructure,
          action.subjectKey,
          { kind: "orcSchema", page: action.page },
        ),
        error: null,
        errorCategory: null,
        metadata: { ...formatMetadataForSubject(session.metadata, action.subjectKey), orcSchema: action.page },
      }));
    case "orc/stripes-loaded":
      return updateSession(state, action.sessionId, (session) => ({
        ...session,
        paimonOutlineStructure: retainPaimonOutlineStructureObservation(
          session.paimonOutlineStructure,
          action.subjectKey,
          { kind: "orcStripes", page: action.page },
        ),
        error: null,
        errorCategory: null,
        metadata: { ...formatMetadataForSubject(session.metadata, action.subjectKey), orcStripes: action.page },
      }));
    case "orc/columns-loaded":
      return updateSession(state, action.sessionId, (session) => ({
        ...session,
        paimonOutlineStructure: retainPaimonOutlineStructureObservation(
          session.paimonOutlineStructure,
          action.subjectKey,
          { kind: "orcColumns", stripe: action.stripe, page: action.page },
        ),
        error: null,
        errorCategory: null,
        metadata: {
          ...formatMetadataForSubject(session.metadata, action.subjectKey),
          orcColumns: {
            ...formatMetadataForSubject(session.metadata, action.subjectKey).orcColumns,
            [action.stripe]: action.page,
          },
        },
      }));
    case "orc/streams-loaded":
      return updateSession(state, action.sessionId, (session) => ({
        ...session,
        paimonOutlineStructure: retainPaimonOutlineStructureObservation(
          session.paimonOutlineStructure,
          action.subjectKey,
          {
            kind: "orcStreams",
            stripe: Number(action.key.split(":")[0]),
            column: null,
            page: action.page,
          },
        ),
        error: null,
        errorCategory: null,
        metadata: {
          ...formatMetadataForSubject(session.metadata, action.subjectKey),
          orcStreams: {
            ...formatMetadataForSubject(session.metadata, action.subjectKey).orcStreams,
            [action.key]: action.page,
          },
        },
      }));
    case "orc/metadata-failed":
    case "avro/metadata-failed":
      return updateSession(state, action.sessionId, (session) => ({
        ...session,
        error: action.error,
        errorCategory: "metadata",
      }));
    case "orc/stream-detail-started":
      if (!orcStreamDetailRouteMatches(
        state,
        action.sessionId,
        action.tabId,
        action.subjectKey,
        action.stripe,
        action.stream,
      )) return state;
      return updateSession(state, action.sessionId, (session) => {
        const metadata = formatMetadataForSubject(session.metadata, action.subjectKey);
        return {
          ...session,
          error: null,
          errorCategory: null,
          metadata: {
            ...metadata,
            orcStreamDetail: {
              requestId: action.requestId,
              subjectKey: action.subjectKey,
              stripe: action.stripe,
              stream: action.stream,
              offset: action.offset,
              limit: action.limit,
              data: null,
              loading: true,
              error: null,
            },
          },
        };
      });
    case "orc/stream-detail-loaded":
      if (!orcPendingRouteMatches(state, action)) return state;
      return updateSession(state, action.sessionId, (session) => (
        session.metadata.orcStreamDetail?.requestId === action.requestId
          && session.metadata.orcStreamDetail.subjectKey === action.subjectKey
          && action.detail.stream.stripeOrdinal
            === session.metadata.orcStreamDetail.stripe
          && action.detail.stream.streamOrdinal
            === session.metadata.orcStreamDetail.stream
          && action.detail.storageEntries.offset
            === Math.min(
              session.metadata.orcStreamDetail.offset,
              action.detail.storageEntries.total,
            )
          && action.detail.storageEntries.limit
            === session.metadata.orcStreamDetail.limit
          ? {
              ...session,
              error: null,
              errorCategory: null,
              metadata: {
                ...session.metadata,
                orcStreamDetails: {
                  ...session.metadata.orcStreamDetails,
                  [action.key]: action.detail,
                },
                orcStreamDetail: {
                  ...session.metadata.orcStreamDetail,
                  data: action.detail,
                  loading: false,
                  error: null,
                },
              },
            }
          : session
      ));
    case "orc/stream-detail-failed":
      if (!orcStreamDetailRouteMatches(
        state,
        action.sessionId,
        action.tabId,
        action.subjectKey,
        action.stripe,
        action.stream,
      )) return state;
      return updateSession(state, action.sessionId, (session) => (
        session.metadata.orcStreamDetail?.requestId === action.requestId
          && session.metadata.orcStreamDetail.subjectKey === action.subjectKey
          ? {
              ...session,
              metadata: {
                ...session.metadata,
                orcStreamDetail: {
                  ...session.metadata.orcStreamDetail,
                  data: null,
                  loading: false,
                  error: action.error,
                },
              },
            }
          : session
      ));
    case "orc/stream-detail-dismissed":
      if (!orcStreamDetailRouteMatches(
        state,
        action.sessionId,
        action.tabId,
        action.subjectKey,
        action.stripe,
        action.stream,
      )) return state;
      return updateSession(state, action.sessionId, (session) => (
        session.metadata.orcStreamDetail?.subjectKey === action.subjectKey
          && session.metadata.orcStreamDetail.stripe === action.stripe
          && session.metadata.orcStreamDetail.stream === action.stream
          ? {
              ...session,
              metadata: {
                ...session.metadata,
                orcStreamDetail: null,
              },
            }
          : session
      ));
    case "format/file-evidence-loaded":
      return updateSession(state, action.sessionId, (session) => ({
        ...session,
        metadata: {
          ...formatMetadataForSubject(session.metadata, action.subjectKey),
          ...(action.evidence.kind === "orcFile"
            ? { orcFileEvidence: action.evidence.value }
            : { avroFileEvidence: action.evidence.value }),
        },
      }));
    case "avro/structure-loaded":
      return updateSession(state, action.sessionId, (session) => ({
        ...session,
        paimonOutlineStructure: retainPaimonOutlineStructureObservation(
          retainPaimonOutlineStructureObservation(
            session.paimonOutlineStructure,
            action.subjectKey,
            { kind: "avroSchema", page: action.schema },
          ),
          action.subjectKey,
          { kind: "avroBlocks", page: action.blocks },
        ),
        error: null,
        errorCategory: null,
        metadata: {
          ...formatMetadataForSubject(session.metadata, action.subjectKey),
          avroHeader: action.header,
          avroSchema: action.schema,
          avroBlocks: action.blocks,
        },
      }));
    case "avro/header-loaded":
      return updateSession(state, action.sessionId, (session) => ({
        ...session,
        error: null,
        errorCategory: null,
        metadata: {
          ...formatMetadataForSubject(session.metadata, action.subjectKey),
          avroHeader: action.header,
        },
      }));
    case "avro/schema-loaded":
      return updateSession(state, action.sessionId, (session) => ({
        ...session,
        paimonOutlineStructure: retainPaimonOutlineStructureObservation(
          session.paimonOutlineStructure,
          action.subjectKey,
          { kind: "avroSchema", page: action.page },
        ),
        error: null,
        errorCategory: null,
        metadata: {
          ...formatMetadataForSubject(session.metadata, action.subjectKey),
          avroSchema: action.page,
        },
      }));
    case "avro/blocks-loaded":
      return updateSession(state, action.sessionId, (session) => ({
        ...session,
        paimonOutlineStructure: retainPaimonOutlineStructureObservation(
          session.paimonOutlineStructure,
          action.subjectKey,
          { kind: "avroBlocks", page: action.page },
        ),
        error: null,
        errorCategory: null,
        metadata: {
          ...formatMetadataForSubject(session.metadata, action.subjectKey),
          avroBlocks: action.page,
        },
      }));
    case "avro/block-detail-started":
      if (!avroBlockDetailRouteMatches(
        state,
        action.sessionId,
        action.tabId,
        action.subjectKey,
        action.block,
      )) return state;
      return updateSession(state, action.sessionId, (session) => {
        const metadata = formatMetadataForSubject(session.metadata, action.subjectKey);
        return {
          ...session,
          error: null,
          errorCategory: null,
          metadata: {
            ...metadata,
            avroBlockDetail: {
              requestId: action.requestId,
              subjectKey: action.subjectKey,
              block: action.block,
              data: null,
              loading: true,
              error: null,
            },
          },
        };
      });
    case "avro/block-detail-loaded":
      if (!avroPendingRouteMatches(state, action)) return state;
      return updateSession(state, action.sessionId, (session) => (
        session.metadata.avroBlockDetail?.requestId === action.requestId
          && session.metadata.avroBlockDetail.subjectKey === action.subjectKey
          && session.metadata.avroBlockDetail.block === action.block
          && action.detail.block.ordinal === action.block
          ? {
              ...session,
              error: null,
              errorCategory: null,
              metadata: {
                ...session.metadata,
                avroBlockDetails: {
                  ...session.metadata.avroBlockDetails,
                  [action.block]: action.detail,
                },
                avroBlockDetail: {
                  ...session.metadata.avroBlockDetail,
                  data: action.detail,
                  loading: false,
                  error: null,
                },
              },
            }
          : session
      ));
    case "avro/block-detail-failed":
      if (!avroBlockDetailRouteMatches(
        state,
        action.sessionId,
        action.tabId,
        action.subjectKey,
        action.block,
      )) return state;
      return updateSession(state, action.sessionId, (session) => (
        session.metadata.avroBlockDetail?.requestId === action.requestId
          && session.metadata.avroBlockDetail.subjectKey === action.subjectKey
          && session.metadata.avroBlockDetail.block === action.block
          ? {
              ...session,
              metadata: {
                ...session.metadata,
                avroBlockDetail: {
                  ...session.metadata.avroBlockDetail,
                  data: null,
                  loading: false,
                  error: action.error,
                },
              },
            }
          : session
      ));
    case "paimon-current/root-started":
      return updateSession(state, action.sessionId, (session) => {
        if (
          session.overview.targetKind !== "paimonTable"
          || session.overview.sourceRevision !== action.targetRevision
          || session.closeRequest
        ) return session;
        return {
          ...session,
          paimonCurrentRevision: {
            ...session.paimonCurrentRevision,
            rootPending: {
              requestId: action.requestId,
              targetRevision: action.targetRevision,
            },
            rootError: null,
          },
        };
      });
    case "paimon-current/root-loaded":
      return updateSession(state, action.sessionId, (session) => {
        const pending = session.paimonCurrentRevision.rootPending;
        if (
          session.overview.targetKind !== "paimonTable"
          || session.overview.sourceRevision !== action.targetRevision
          || session.closeRequest !== null
          || pending?.requestId !== action.requestId
          || pending.targetRevision !== action.targetRevision
          || action.root.targetRevision.sourceRevision !== action.targetRevision
        ) return session;
        return {
          ...session,
          paimonCurrentRevision: {
            ...session.paimonCurrentRevision,
            root: action.root,
            rootPending: null,
            rootError: null,
          },
        };
      });
    case "paimon-current/root-failed":
      return updateSession(state, action.sessionId, (session) => {
        const pending = session.paimonCurrentRevision.rootPending;
        if (
          session.overview.targetKind !== "paimonTable"
          || session.overview.sourceRevision !== action.targetRevision
          || session.closeRequest !== null
          || pending?.requestId !== action.requestId
          || pending.targetRevision !== action.targetRevision
        ) return session;
        return {
          ...session,
          paimonCurrentRevision: {
            ...session.paimonCurrentRevision,
            rootPending: null,
            rootError: action.error,
          },
        };
      });
    // One Quick Look Account, under exactly the key the request minted
    // (ADR-0087). Every case writes one entry of the map and copies the rest:
    // a picture is a projection of one subject, and a completion that replaced
    // the map would erase the accounts a reader already walked past.
    case "quick-look/started":
      return updateSession(state, action.sessionId, (session) => {
        if (
          session.overview.sourceRevision !== action.targetRevision
          || session.closeRequest !== null
        ) return session;
        return {
          ...session,
          quickLook: {
            ...quickLookWithinCap(session.quickLook, action.key),
            [action.key]: {
              requestId: action.requestId,
              request: action.request,
              data: null,
              loading: true,
              error: null,
            },
          },
        };
      });
    case "quick-look/loaded":
      return updateSession(state, action.sessionId, (session) => {
        const pending = session.quickLook[action.key];
        if (
          session.overview.sourceRevision !== action.targetRevision
          || session.closeRequest !== null
          || pending?.requestId !== action.requestId
          || !pending.loading
        ) return session;
        return {
          ...session,
          quickLook: {
            ...session.quickLook,
            [action.key]: {
              ...pending,
              data: action.account,
              loading: false,
              error: null,
            },
          },
        };
      });
    case "quick-look/failed":
      return updateSession(state, action.sessionId, (session) => {
        const pending = session.quickLook[action.key];
        if (
          session.overview.sourceRevision !== action.targetRevision
          || session.closeRequest !== null
          || pending?.requestId !== action.requestId
          || !pending.loading
        ) return session;
        return {
          ...session,
          quickLook: {
            ...session.quickLook,
            [action.key]: {
              ...pending,
              data: null,
              loading: false,
              error: action.error,
            },
          },
        };
      });
    // The two Tab-owned readings. Both refuse a no-op rather than rebuild the
    // Tab: a pointer crossing one picture fires dozens of hovers, and a state
    // object per move would rerender the whole Workbench for nothing.
    case "quick-look/expand": {
      const expandingTab = state.tabs[action.tabId];
      if (
        !expandingTab
        || !isSessionTab(expandingTab)
        || expandingTab.quickLookExpanded.includes(action.key)
      ) {
        return state;
      }
      return {
        ...state,
        tabs: {
          ...state.tabs,
          [action.tabId]: {
            ...expandingTab,
            quickLookExpanded: [...expandingTab.quickLookExpanded, action.key],
          },
        },
      };
    }
    case "quick-look/hover": {
      const hoveringTab = state.tabs[action.tabId];
      if (
        !hoveringTab
        || !isSessionTab(hoveringTab)
        || hoveringTab.quickLookHover === action.key
      ) return state;
      return {
        ...state,
        tabs: {
          ...state.tabs,
          [action.tabId]: { ...hoveringTab, quickLookHover: action.key },
        },
      };
    }
    // Which rows of one subject the reader is looking for (Phase 13, V4). The
    // Tab holds the text and nothing else: the filtered subject it names is
    // asked for by the host, so an account is still written once per key and
    // this is still a reading posture.
    case "quick-look/row-filter": {
      const filteringTab = state.tabs[action.tabId];
      if (!filteringTab || !isSessionTab(filteringTab)) return state;
      const filters = quickLookRowFilters(
        filteringTab.quickLookRowFilter,
        action.key,
        action.text,
      );
      if (filters === filteringTab.quickLookRowFilter) return state;
      return {
        ...state,
        tabs: {
          ...state.tabs,
          [action.tabId]: { ...filteringTab, quickLookRowFilter: filters },
        },
      };
    }
    case "paimon-current/page-started":
      return updateSession(state, action.sessionId, (session) => {
        if (
          session.overview.targetKind !== "paimonTable"
          || session.overview.sourceRevision !== action.targetRevision
          || session.closeRequest
        ) return session;
        const pending = {
          requestId: action.requestId,
          targetRevision: action.targetRevision,
          request: action.request,
        };
        return {
          ...session,
          paimonCurrentRevision: action.owner === "route"
            ? {
                ...session.paimonCurrentRevision,
                routePage: {
                  ...session.paimonCurrentRevision.routePage,
                  pending,
                  error: null,
                },
              }
            : {
                ...session.paimonCurrentRevision,
                outlinePending: pending,
                outlineError: null,
              },
        };
      });
    case "paimon-current/page-loaded":
      return updateSession(state, action.sessionId, (session) => {
        const pending = action.owner === "route"
          ? session.paimonCurrentRevision.routePage.pending
          : session.paimonCurrentRevision.outlinePending;
        if (
          session.overview.targetKind !== "paimonTable"
          || session.overview.sourceRevision !== action.targetRevision
          || session.closeRequest !== null
          || pending?.requestId !== action.requestId
          || pending.targetRevision !== action.targetRevision
          || !samePaimonAccountPageRequest(pending.request, action.request)
        ) return session;
        return {
          ...session,
          paimonCurrentRevision: action.owner === "route"
            ? {
                ...session.paimonCurrentRevision,
                routePage: {
                  committed: action.page,
                  pending: null,
                  error: null,
                },
                // Every visited route page is also an address-graph input for
                // Outline. Keeping it in the bounded Outline window lets a
                // later Route add its branch without erasing the paths already
                // disclosed in this Tab.
                outlinePages: retainPaimonOutlinePage(
                  session.paimonCurrentRevision.outlinePages,
                  action.request,
                  action.page,
                ),
              }
            : {
                ...session.paimonCurrentRevision,
                outlinePages: retainPaimonOutlinePage(
                  session.paimonCurrentRevision.outlinePages,
                  action.request,
                  action.page,
                ),
                outlinePending: null,
                outlineError: null,
              },
        };
      });
    case "paimon-current/page-failed":
      return updateSession(state, action.sessionId, (session) => {
        const pending = action.owner === "route"
          ? session.paimonCurrentRevision.routePage.pending
          : session.paimonCurrentRevision.outlinePending;
        if (
          session.overview.targetKind !== "paimonTable"
          || session.overview.sourceRevision !== action.targetRevision
          || session.closeRequest !== null
          || pending?.requestId !== action.requestId
          || pending.targetRevision !== action.targetRevision
          || !samePaimonAccountPageRequest(pending.request, action.request)
        ) return session;
        return {
          ...session,
          paimonCurrentRevision: action.owner === "route"
            ? {
                ...session.paimonCurrentRevision,
                routePage: {
                  ...session.paimonCurrentRevision.routePage,
                  pending: null,
                  error: { request: action.request, message: action.error },
                },
              }
            : {
                ...session.paimonCurrentRevision,
                outlinePending: null,
                outlineError: action.error,
              },
        };
      });
    case "paimon-current/retained-text-started":
      return updateSession(state, action.sessionId, (session) => {
        const root = session.paimonCurrentRevision.root;
        const summary = action.kind === "snapshotJson"
          ? root?.targetRevision.snapshotValue
          : root?.targetRevision.schemaValue;
        if (
          session.overview.targetKind !== "paimonTable"
          || session.overview.sourceRevision !== action.targetRevision
          || session.closeRequest !== null
          || summary?.retainedValueReference !== action.retainedValueReference
        ) return session;
        return {
          ...session,
          paimonCurrentRevision: {
            ...session.paimonCurrentRevision,
            retainedText: {
              ...session.paimonCurrentRevision.retainedText,
              [action.kind]: {
                ...session.paimonCurrentRevision.retainedText[action.kind],
                pending: {
                  requestId: action.requestId,
                  targetRevision: action.targetRevision,
                  retainedValueReference: action.retainedValueReference,
                },
                error: null,
              },
            },
          },
        };
      });
    case "paimon-current/retained-text-loaded":
    case "paimon-current/retained-text-failed":
      return updateSession(state, action.sessionId, (session) => {
        const root = session.paimonCurrentRevision.root;
        const summary = action.kind === "snapshotJson"
          ? root?.targetRevision.snapshotValue
          : root?.targetRevision.schemaValue;
        const slot = session.paimonCurrentRevision.retainedText[action.kind];
        if (
          session.overview.targetKind !== "paimonTable"
          || session.overview.sourceRevision !== action.targetRevision
          || session.closeRequest !== null
          || summary?.retainedValueReference !== action.retainedValueReference
          || slot.pending?.requestId !== action.requestId
          || slot.pending.targetRevision !== action.targetRevision
          || slot.pending.retainedValueReference !== action.retainedValueReference
        ) return session;
        return {
          ...session,
          paimonCurrentRevision: {
            ...session.paimonCurrentRevision,
            retainedText: {
              ...session.paimonCurrentRevision.retainedText,
              [action.kind]: action.type === "paimon-current/retained-text-loaded"
                ? { committed: action.text, pending: null, error: null }
                : { ...slot, pending: null, error: action.error },
            },
          },
        };
      });
    case "paimon-current/raw-value-started":
      return updateSession(state, action.sessionId, (session) => {
        if (
          session.overview.targetKind !== "paimonTable"
          || session.overview.sourceRevision !== action.targetRevision
          || session.closeRequest
        ) return session;
        return {
          ...session,
          paimonCurrentRevision: {
            ...session.paimonCurrentRevision,
            activeRawValueReference: action.retainedValueReference,
            rawValuePending: {
              requestId: action.requestId,
              targetRevision: action.targetRevision,
              retainedValueReference: action.retainedValueReference,
            },
            rawValueError: null,
          },
        };
      });
    case "paimon-current/raw-value-loaded":
    case "paimon-current/raw-value-failed":
      return updateSession(state, action.sessionId, (session) => {
        const pending = session.paimonCurrentRevision.rawValuePending;
        if (
          session.overview.targetKind !== "paimonTable"
          || session.overview.sourceRevision !== action.targetRevision
          || session.closeRequest
          || pending?.requestId !== action.requestId
          || pending.targetRevision !== action.targetRevision
          || pending.retainedValueReference !== action.retainedValueReference
        ) return session;
        if (action.type === "paimon-current/raw-value-failed") {
          return {
            ...session,
            paimonCurrentRevision: {
              ...session.paimonCurrentRevision,
              rawValuePending: null,
              rawValueError: action.error,
            },
          };
        }
        if (
          action.window.reference !== action.retainedValueReference
          || action.window.offset !== 0
        ) return session;
        return {
          ...session,
          paimonCurrentRevision: {
            ...session.paimonCurrentRevision,
            rawValueWindows: retainPaimonRawValueWindow(
              session.paimonCurrentRevision.rawValueWindows,
              action.window,
            ),
            rawValuePending: null,
            rawValueError: null,
          },
        };
      });
    case "paimon-outline/structure-started":
      return updateSession(state, action.sessionId, (session) => {
        if (
          session.overview.targetKind !== "paimonTable"
          || session.overview.sourceRevision !== action.targetRevision
          || session.closeRequest
        ) return session;
        const next = startPaimonOutlineStructureRequest(
          session.paimonOutlineStructure,
          action.requestId,
          action.request,
        );
        return next === session.paimonOutlineStructure
          ? session
          : {
              ...session,
              paimonOutlineStructure: next,
              error: null,
              errorCategory: null,
            };
      });
    case "paimon-outline/structure-loaded":
      return updateSession(state, action.sessionId, (session) => {
        if (
          session.overview.targetKind !== "paimonTable"
          || session.overview.sourceRevision !== action.targetRevision
          || session.closeRequest
        ) return session;
        const next = finishPaimonOutlineStructureRequest(
          session.paimonOutlineStructure,
          action.requestId,
          action.request,
          action.result,
        );
        return next === session.paimonOutlineStructure
          ? session
          : {
              ...session,
              paimonOutlineStructure: next,
              error: null,
              errorCategory: null,
            };
      });
    case "paimon-outline/structure-failed":
      return updateSession(state, action.sessionId, (session) => {
        if (
          session.overview.targetKind !== "paimonTable"
          || session.overview.sourceRevision !== action.targetRevision
          || session.closeRequest
        ) return session;
        const next = failPaimonOutlineStructureRequest(
          session.paimonOutlineStructure,
          action.requestId,
          action.request,
          action.error,
        );
        return next === session.paimonOutlineStructure
          ? session
          : {
              ...session,
              paimonOutlineStructure: next,
              error: action.error,
              errorCategory: "metadata",
            };
      });
    case "iceberg/root-started":
      return updateSession(state, action.sessionId, (session) => {
        if (
          session.overview.targetKind !== "icebergTable"
          || session.overview.sourceRevision !== action.targetRevision
          || session.closeRequest
        ) return session;
        return {
          ...session,
          icebergRevision: {
            ...session.icebergRevision,
            rootPending: { requestId: action.requestId },
            rootError: null,
          },
        };
      });
    case "delta/root-started":
      return updateSession(state, action.sessionId, (session) => {
        if (session.overview.targetKind !== "deltaTable" || session.overview.sourceRevision !== action.targetRevision || session.closeRequest) return session;
        return { ...session, deltaRevision: { ...session.deltaRevision, rootPending: { requestId: action.requestId }, rootError: null } };
      });
    case "delta/root-loaded":
      return updateSession(state, action.sessionId, (session) => {
        if (session.overview.targetKind !== "deltaTable" || session.overview.sourceRevision !== action.targetRevision || session.closeRequest || session.deltaRevision.rootPending?.requestId !== action.requestId || action.root.boundVersion.version !== session.overview.boundVersion.version || action.root.boundVersion.logFingerprint !== session.overview.boundVersion.logFingerprint) return session;
        return { ...session, deltaRevision: { ...session.deltaRevision, root: action.root, rootPending: null, rootError: null } };
      });
    case "delta/root-failed":
      return updateSession(state, action.sessionId, (session) => {
        if (session.overview.targetKind !== "deltaTable" || session.overview.sourceRevision !== action.targetRevision || session.closeRequest || session.deltaRevision.rootPending?.requestId !== action.requestId) return session;
        return { ...session, deltaRevision: { ...session.deltaRevision, rootPending: null, rootError: action.error } };
      });
    case "delta/page-started":
      return updateSession(state, action.sessionId, (session) => {
        if (session.overview.targetKind !== "deltaTable" || session.overview.sourceRevision !== action.targetRevision || session.closeRequest) return session;
        const pending = { requestId: action.requestId, request: action.request };
        return { ...session, deltaRevision: action.owner === "route" ? { ...session.deltaRevision, routePage: { ...session.deltaRevision.routePage, pending, error: null } } : { ...session.deltaRevision, outlinePending: pending, outlineError: null } };
      });
    case "delta/page-loaded":
      return updateSession(state, action.sessionId, (session) => {
        const pending = action.owner === "route" ? session.deltaRevision.routePage.pending : session.deltaRevision.outlinePending;
        if (session.overview.targetKind !== "deltaTable" || session.overview.sourceRevision !== action.targetRevision || session.closeRequest || pending?.requestId !== action.requestId || !sameDeltaPageRequest(pending.request, action.request)) return session;
        const outlinePages = retainDeltaOutlinePage(session.deltaRevision.outlinePages, action.request, action.page);
        return { ...session, deltaRevision: action.owner === "route" ? { ...session.deltaRevision, routePage: { committed: action.page, committedRequest: action.request, pending: null, error: null }, outlinePages } : { ...session.deltaRevision, outlinePages, outlinePending: null, outlineError: null } };
      });
    case "delta/page-failed":
      return updateSession(state, action.sessionId, (session) => {
        const pending = action.owner === "route" ? session.deltaRevision.routePage.pending : session.deltaRevision.outlinePending;
        if (session.overview.targetKind !== "deltaTable" || session.overview.sourceRevision !== action.targetRevision || session.closeRequest || pending?.requestId !== action.requestId || !sameDeltaPageRequest(pending.request, action.request)) return session;
        return { ...session, deltaRevision: action.owner === "route" ? { ...session.deltaRevision, routePage: { ...session.deltaRevision.routePage, pending: null, error: action.error } } : { ...session.deltaRevision, outlinePending: null, outlineError: action.error } };
      });
    case "delta/raw-started": return updateSession(state, action.sessionId, (session) => session.overview.targetKind !== "deltaTable" || session.overview.sourceRevision !== action.targetRevision || session.closeRequest ? session : { ...session, deltaRevision: { ...session.deltaRevision, retainedRaw: null, retainedRawPending: { requestId: action.requestId, request: action.request }, retainedRawError: null } });
    case "delta/raw-loaded": return updateSession(state, action.sessionId, (session) => session.overview.targetKind !== "deltaTable" || session.overview.sourceRevision !== action.targetRevision || session.deltaRevision.retainedRawPending?.requestId !== action.requestId ? session : { ...session, deltaRevision: { ...session.deltaRevision, retainedRaw: action.window, retainedRawPending: null, retainedRawError: null } });
    case "delta/raw-failed": return updateSession(state, action.sessionId, (session) => session.overview.targetKind !== "deltaTable" || session.overview.sourceRevision !== action.targetRevision || session.deltaRevision.retainedRawPending?.requestId !== action.requestId ? session : { ...session, deltaRevision: { ...session.deltaRevision, retainedRaw: null, retainedRawPending: null, retainedRawError: { request: action.request, message: action.error } } });
    case "hudi/root-started":
      return updateSession(state, action.sessionId, (session) => {
        if (session.overview.targetKind !== "hudiTable"
          || session.overview.sourceRevision !== action.targetRevision
          || session.closeRequest) return session;
        return { ...session, hudiRevision: { ...session.hudiRevision, rootPending: { requestId: action.requestId }, rootError: null } };
      });
    case "hudi/root-loaded":
      return updateSession(state, action.sessionId, (session) => {
        if (session.overview.targetKind !== "hudiTable"
          || session.overview.sourceRevision !== action.targetRevision
          || session.hudiRevision.rootPending?.requestId !== action.requestId
          || action.root.arenaId !== session.overview.arenaId) return session;
        return { ...session, hudiRevision: { ...session.hudiRevision, root: action.root, rootPending: null, rootError: null } };
      });
    case "hudi/root-failed":
      return updateSession(state, action.sessionId, (session) => session.overview.targetKind !== "hudiTable"
        || session.hudiRevision.rootPending?.requestId !== action.requestId
        ? session
        : { ...session, hudiRevision: { ...session.hudiRevision, rootPending: null, rootError: action.error } });
    case "hudi/page-started":
      return updateSession(state, action.sessionId, (session) => {
        if (session.overview.targetKind !== "hudiTable"
          || session.overview.sourceRevision !== action.targetRevision) return session;
        const pending = { requestId: action.requestId, request: action.request };
        return { ...session, hudiRevision: action.owner === "route"
          ? { ...session.hudiRevision, routePage: { ...session.hudiRevision.routePage, pending, error: null } }
          : { ...session.hudiRevision, outlinePending: pending, outlineError: null } };
      });
    case "hudi/page-loaded":
      return updateSession(state, action.sessionId, (session) => {
        const pending = action.owner === "route"
          ? session.hudiRevision.routePage.pending
          : session.hudiRevision.outlinePending;
        if (session.overview.targetKind !== "hudiTable"
          || session.overview.sourceRevision !== action.targetRevision
          || pending?.requestId !== action.requestId
          || !sameHudiPageRequest(pending.request, action.request)) return session;
        const outlinePages = retainHudiOutlinePage(session.hudiRevision.outlinePages, action.request, action.page);
        return { ...session, hudiRevision: action.owner === "route"
          ? { ...session.hudiRevision, routePage: { committed: action.page, committedRequest: action.request, pending: null, error: null }, outlinePages }
          : { ...session.hudiRevision, outlinePages, outlinePending: null, outlineError: null } };
      });
    case "hudi/page-failed":
      return updateSession(state, action.sessionId, (session) => {
        const pending = action.owner === "route"
          ? session.hudiRevision.routePage.pending
          : session.hudiRevision.outlinePending;
        if (session.overview.targetKind !== "hudiTable"
          || pending?.requestId !== action.requestId) return session;
        return { ...session, hudiRevision: action.owner === "route"
          ? { ...session.hudiRevision, routePage: { ...session.hudiRevision.routePage, pending: null, error: action.error } }
          : { ...session.hudiRevision, outlinePending: null, outlineError: action.error } };
      });
    case "hudi/raw-started":
      return updateSession(state, action.sessionId, (session) => session.overview.targetKind !== "hudiTable"
        ? session
        : { ...session, hudiRevision: { ...session.hudiRevision, raw: null, rawPending: { requestId: action.requestId, request: action.request }, rawError: null } });
    case "hudi/raw-loaded":
      return updateSession(state, action.sessionId, (session) => session.overview.targetKind !== "hudiTable"
        || session.hudiRevision.rawPending?.requestId !== action.requestId
        ? session
        : { ...session, hudiRevision: { ...session.hudiRevision, raw: action.window, rawPending: null, rawError: null } });
    case "hudi/raw-failed":
      return updateSession(state, action.sessionId, (session) => session.overview.targetKind !== "hudiTable"
        || session.hudiRevision.rawPending?.requestId !== action.requestId
        ? session
        : { ...session, hudiRevision: { ...session.hudiRevision, raw: null, rawPending: null, rawError: { request: action.request, message: action.error } } });
    case "iceberg/root-loaded":
      return updateSession(state, action.sessionId, (session) => {
        const pending = session.icebergRevision.rootPending;
        if (
          session.overview.targetKind !== "icebergTable"
          || session.overview.sourceRevision !== action.targetRevision
          || session.closeRequest
          || pending?.requestId !== action.requestId
          || action.root.boundSnapshot.metadataSha256
            !== session.overview.boundSnapshot.metadataSha256
          || action.root.boundSnapshot.snapshotId !== session.overview.boundSnapshot.snapshotId
        ) return session;
        return {
          ...session,
          icebergRevision: {
            ...session.icebergRevision,
            root: action.root,
            rootPending: null,
            rootError: null,
          },
        };
      });
    case "iceberg/root-failed":
      return updateSession(state, action.sessionId, (session) => {
        if (
          session.overview.targetKind !== "icebergTable"
          || session.overview.sourceRevision !== action.targetRevision
          || session.closeRequest
          || session.icebergRevision.rootPending?.requestId !== action.requestId
        ) return session;
        return {
          ...session,
          icebergRevision: {
            ...session.icebergRevision,
            rootPending: null,
            rootError: action.error,
          },
        };
      });
    case "iceberg/page-started":
      return updateSession(state, action.sessionId, (session) => {
        if (
          session.overview.targetKind !== "icebergTable"
          || session.overview.sourceRevision !== action.targetRevision
          || session.closeRequest
        ) return session;
        const pending = { requestId: action.requestId, request: action.request };
        return {
          ...session,
          icebergRevision: action.owner === "route"
            ? {
                ...session.icebergRevision,
                routePage: {
                  ...session.icebergRevision.routePage,
                  pending,
                  error: null,
                },
              }
            : {
                ...session.icebergRevision,
                outlinePending: pending,
                outlineError: null,
              },
        };
      });
    case "iceberg/page-loaded":
      return updateSession(state, action.sessionId, (session) => {
        const pending = action.owner === "route"
          ? session.icebergRevision.routePage.pending
          : session.icebergRevision.outlinePending;
        if (
          session.overview.targetKind !== "icebergTable"
          || session.overview.sourceRevision !== action.targetRevision
          || session.closeRequest
          || pending?.requestId !== action.requestId
          || !sameIcebergPageRequest(pending.request, action.request)
        ) return session;
        const outlinePages = retainIcebergOutlinePage(
          session.icebergRevision.outlinePages,
          action.request,
          action.page,
        );
        return {
          ...session,
          icebergRevision: action.owner === "route"
            ? {
                ...session.icebergRevision,
                routePage: { committed: action.page, pending: null, error: null },
                outlinePages,
              }
            : {
                ...session.icebergRevision,
                outlinePages,
                outlinePending: null,
                outlineError: null,
              },
        };
      });
    case "iceberg/page-failed":
      return updateSession(state, action.sessionId, (session) => {
        const pending = action.owner === "route"
          ? session.icebergRevision.routePage.pending
          : session.icebergRevision.outlinePending;
        if (
          session.overview.targetKind !== "icebergTable"
          || session.overview.sourceRevision !== action.targetRevision
          || session.closeRequest
          || pending?.requestId !== action.requestId
          || !sameIcebergPageRequest(pending.request, action.request)
        ) return session;
        return {
          ...session,
          icebergRevision: action.owner === "route"
            ? {
                ...session.icebergRevision,
                routePage: {
                  ...session.icebergRevision.routePage,
                  pending: null,
                  error: action.error,
                },
              }
            : {
                ...session.icebergRevision,
                outlinePending: null,
                outlineError: action.error,
              },
        };
      });
    case "iceberg/raw-started":
      return updateSession(state, action.sessionId, (session) => {
        if (
          session.overview.targetKind !== "icebergTable"
          || session.overview.sourceRevision !== action.targetRevision
          || session.closeRequest
        ) return session;
        return {
          ...session,
          icebergRevision: {
            ...session.icebergRevision,
            activeRawValueRef: action.request.valueRef,
            rawValuePending: { requestId: action.requestId, ...action.request },
            rawValueError: null,
          },
        };
      });
    case "iceberg/raw-loaded":
    case "iceberg/raw-failed":
      return updateSession(state, action.sessionId, (session) => {
        const pending = session.icebergRevision.rawValuePending;
        if (
          session.overview.targetKind !== "icebergTable"
          || session.overview.sourceRevision !== action.targetRevision
          || session.closeRequest
          || pending?.requestId !== action.requestId
          || pending.valueRef !== action.request.valueRef
          || pending.offset !== action.request.offset
          || pending.length !== action.request.length
        ) return session;
        if (action.type === "iceberg/raw-failed") {
          return {
            ...session,
            icebergRevision: {
              ...session.icebergRevision,
              rawValuePending: null,
              rawValueError: action.error,
            },
          };
        }
        return {
          ...session,
          icebergRevision: {
            ...session.icebergRevision,
            rawValueWindows: retainIcebergRawValue(
              session.icebergRevision.rawValueWindows,
              action.window,
            ),
            rawValuePending: null,
            rawValueError: null,
          },
        };
      });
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
      return startMetadataRequest(state, action.sessionId, {
        kind: "rowGroups",
        requestId: action.requestId,
        subjectKey: action.subjectKey,
        offset: action.offset,
        limit: action.limit,
      });
    case "metadata/row-groups-loaded":
      return updateSession(state, action.sessionId, (session) => {
        if (!metadataRequestMatches(session.pendingMetadata, {
          kind: "rowGroups",
          requestId: action.requestId,
          subjectKey: action.subjectKey,
          offset: action.page.offset,
          limit: action.page.limit,
        })) return session;
        const sameSubject = session.metadata.parquetSubjectKey === action.subjectKey;
        const pluginSession = retainPluginRowGroups(session, action.page);
        const columnSession = transitionPluginColumns(pluginSession ?? session, {
          kind: "rowGroupsLoaded", sameSubject,
        });
        const pageSession = transitionPluginPages(
          columnSession ?? pluginSession ?? session,
          { kind: "rowGroupsLoaded" },
        );
        const privateWindow = pluginSession !== null;
        const privateColumns = columnSession !== null;
        return {
          ...(pageSession ?? columnSession ?? pluginSession ?? session),
          paimonOutlineStructure: retainPaimonOutlineStructureObservation(
            session.paimonOutlineStructure,
            action.subjectKey,
            { kind: "parquetRowGroups", page: action.page },
          ),
          pendingMetadata: null,
          pendingOutlineColumn: sameSubject
            ? session.pendingOutlineColumn
            : null,
          pendingOutlinePage: null,
          error: null,
          errorCategory: null,
          metadata: {
            ...session.metadata,
            parquetSubjectKey: action.subjectKey,
            rowGroups: privateWindow ? [] : action.page.items,
            rowGroupOffset: privateWindow ? 0 : action.page.offset,
            rowGroupLimit: privateWindow ? 0 : action.page.limit,
            rowGroupTotal: privateWindow ? 0 : action.page.total,
            columnPaths: privateColumns ? {} : sameSubject ? session.metadata.columnPaths : {},
            columnChunks: {},
            pages: {},
            outlinePages: {},
          },
        };
      });
    case "metadata/row-groups-failed":
      return updateSession(state, action.sessionId, (session) => (
        metadataRequestMatches(session.pendingMetadata, {
          kind: "rowGroups",
          requestId: action.requestId,
          subjectKey: action.subjectKey,
          offset: action.offset,
          limit: action.limit,
        })
          ? {
              ...session,
              pendingMetadata: null,
              error: action.error,
              errorCategory: "metadata",
            }
          : session
      ));
    case "metadata/manifests-started":
      return startMetadataRequest(state, action.sessionId, {
        kind: "manifests",
        requestId: action.requestId,
        offset: action.offset,
        limit: action.limit,
      });
    case "metadata/manifests-loaded":
      return updateSession(state, action.sessionId, (session) => {
        if (!metadataRequestMatches(session.pendingMetadata, {
          kind: "manifests",
          requestId: action.requestId,
          offset: action.page.offset,
          limit: action.page.limit,
        })) return session;
        return {
          ...session,
          pendingMetadata: null,
          error: null,
          errorCategory: null,
          metadata: {
            ...session.metadata,
            manifests: action.page,
            // A different manifest window can only reach different manifests,
            // so entries cached for the previous window are unreachable.
            manifestEntries: {},
          },
        };
      });
    case "metadata/manifests-failed":
      return updateSession(state, action.sessionId, (session) => (
        metadataRequestMatches(session.pendingMetadata, {
          kind: "manifests",
          requestId: action.requestId,
          offset: action.offset,
          limit: action.limit,
        })
          ? {
              ...session,
              pendingMetadata: null,
              error: action.error,
              errorCategory: "metadata",
            }
          : session
      ));
    case "metadata/manifest-entries-started":
      return startMetadataRequest(state, action.sessionId, {
        kind: "manifestEntries",
        requestId: action.requestId,
        manifest: action.manifest,
        offset: action.offset,
        limit: action.limit,
      });
    case "metadata/manifest-entries-loaded":
      return updateSession(state, action.sessionId, (session) => {
        if (!metadataRequestMatches(session.pendingMetadata, {
          kind: "manifestEntries",
          requestId: action.requestId,
          manifest: action.manifest,
          offset: action.page.offset,
          limit: action.page.limit,
        })) return session;
        return {
          ...session,
          pendingMetadata: null,
          error: null,
          errorCategory: null,
          metadata: {
            ...session.metadata,
            manifestEntries: { [action.manifest]: action.page },
          },
        };
      });
    case "metadata/manifest-entries-failed":
      return updateSession(state, action.sessionId, (session) => (
        metadataRequestMatches(session.pendingMetadata, {
          kind: "manifestEntries",
          requestId: action.requestId,
          manifest: action.manifest,
          offset: action.offset,
          limit: action.limit,
        })
          ? {
              ...session,
              pendingMetadata: null,
              error: action.error,
              errorCategory: "metadata",
            }
          : session
      ));
    case "metadata/column-chunks-started":
      if (
        state.sessions[action.sessionId]?.metadata.parquetSubjectKey
          !== action.subjectKey
      ) return state;
      return startMetadataRequest(state, action.sessionId, {
        kind: "columnChunks",
        requestId: action.requestId,
        subjectKey: action.subjectKey,
        rowGroup: action.rowGroup,
        offset: action.offset,
        limit: action.limit,
      });
    case "metadata/column-chunks-loaded":
      return updateSession(state, action.sessionId, (session) => {
        if (!metadataRequestMatches(session.pendingMetadata, {
          kind: "columnChunks",
          requestId: action.requestId,
          subjectKey: action.subjectKey,
          rowGroup: action.rowGroup,
          offset: action.page.offset,
          limit: action.page.limit,
        })) return session;
        const pluginSession = transitionPluginColumns(session, {
          kind: "routeLoaded", rowGroup: action.rowGroup, page: action.page,
        });
        const pageSession = transitionPluginPages(pluginSession ?? session, {
          kind: "columnsLoaded",
        });
        return {
          ...(pageSession ?? pluginSession ?? session),
          paimonOutlineStructure: retainPaimonOutlineStructureObservation(
            session.paimonOutlineStructure,
            action.subjectKey,
            {
              kind: "parquetColumnChunks",
              rowGroup: action.rowGroup,
              page: action.page,
            },
          ),
          pendingMetadata: null,
          error: null,
          errorCategory: null,
          metadata: {
            ...session.metadata,
            columnPaths: pluginSession ? {} : mergeParquetColumnPaths(
              session.metadata.columnPaths,
              action.page,
            ),
            columnChunks: pluginSession ? {} : { [action.rowGroup]: action.page },
            pages: {},
          },
        };
      });
    case "metadata/column-chunks-failed":
      return updateSession(state, action.sessionId, (session) => (
        metadataRequestMatches(session.pendingMetadata, {
          kind: "columnChunks",
          requestId: action.requestId,
          subjectKey: action.subjectKey,
          rowGroup: action.rowGroup,
          offset: action.offset,
          limit: action.limit,
        })
          ? {
              ...session,
              pendingMetadata: null,
              error: action.error,
              errorCategory: "metadata",
            }
          : session
      ));
    case "metadata/outline-column-chunks-started":
      if (
        state.sessions[action.sessionId]?.metadata.parquetSubjectKey
          !== action.subjectKey
      ) return state;
      return startOutlineColumnRequest(state, action.sessionId, {
        requestId: action.requestId,
        subjectKey: action.subjectKey,
        rowGroup: action.rowGroup,
        offset: action.offset,
        limit: action.limit,
      });
    case "metadata/outline-column-chunks-loaded":
      return updateSession(state, action.sessionId, (session) => {
        if (
          session.metadata.parquetSubjectKey !== action.subjectKey
          || !outlineColumnRequestMatches(session.pendingOutlineColumn, {
            requestId: action.requestId,
            subjectKey: action.subjectKey,
            rowGroup: action.rowGroup,
            offset: action.page.offset,
            limit: action.page.limit,
          })
        ) return session;
        const pluginSession = transitionPluginColumns(session, {
          kind: "outlineLoaded", page: action.page,
        });
        return {
          ...(pluginSession ?? session),
          pendingOutlineColumn: null,
          error: null,
          errorCategory: null,
          metadata: {
            ...session.metadata,
            columnPaths: pluginSession ? {} : mergeParquetColumnPaths(
              session.metadata.columnPaths,
              action.page,
            ),
          },
        };
      });
    case "metadata/outline-column-chunks-failed":
      return updateSession(state, action.sessionId, (session) => (
        session.metadata.parquetSubjectKey === action.subjectKey
        && outlineColumnRequestMatches(session.pendingOutlineColumn, {
          requestId: action.requestId,
          subjectKey: action.subjectKey,
          rowGroup: action.rowGroup,
          offset: action.offset,
          limit: action.limit,
        })
          ? {
              ...session,
              pendingOutlineColumn: null,
              error: action.error,
              errorCategory: "metadata",
            }
          : session
      ));
    case "metadata/pages-started":
      if (
        state.sessions[action.sessionId]?.metadata.parquetSubjectKey
          !== addressedParquetSubjectKey(action.route)
      ) return state;
      return startMetadataRequest(state, action.sessionId, {
        kind: "pages",
        requestId: action.requestId,
        route: action.route,
        rowGroup: action.rowGroup,
        column: action.column,
        offset: action.offset,
        limit: action.limit,
      });
    case "metadata/pages-loaded":
      return updateSession(state, action.sessionId, (session) => {
        const request = session.pendingMetadata;
        if (!metadataRequestMatches(request, {
          kind: "pages",
          requestId: action.requestId,
          route: action.route,
          rowGroup: action.page.rowGroup,
          column: action.page.column,
          offset: action.page.offset,
          limit: action.page.limit,
        })) return session;
        const route = request.route;
        const routeIsOpen = Object.values(state.tabs).some(
          (tab) => isSessionTab(tab)
            && tab.sessionId === action.sessionId
            && inspectionRouteKey(tab.route) === inspectionRouteKey(route),
        );
        const routeFilePage = addressedParquetPage(route);
        const isCurrentColumn = routeFilePage !== null
          && (
            routeFilePage.page === "column-chunk"
            || isPhysicalPageRoute(routeFilePage)
          )
          && routeFilePage.rowGroup === action.page.rowGroup
          && routeFilePage.column === action.page.column;
        let containsCurrentPage = true;
        if (isPhysicalPageRoute(routeFilePage)) {
          const currentPage = routeFilePage.parquetPage;
          containsCurrentPage = action.page.items.some(
            (page) => page.ordinal === currentPage,
          );
        }
        const retainWindow = routeIsOpen
          && isCurrentColumn
          && containsCurrentPage;
        const pluginSession = retainWindow
          ? transitionPluginPages(session, { kind: "routeLoaded", page: action.page })
          : null;
        return {
          ...(pluginSession ?? session),
          paimonOutlineStructure: retainPaimonOutlineStructureObservation(
            session.paimonOutlineStructure,
            addressedParquetSubjectKey(action.route) ?? "",
            { kind: "parquetPages", page: action.page },
          ),
          pendingMetadata: null,
          error: null,
          errorCategory: null,
          metadata: retainWindow
            ? {
                ...session.metadata,
                pages: pluginSession ? {} : {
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
        const request = session.pendingMetadata;
        if (!metadataRequestMatches(request, {
          kind: "pages",
          requestId: action.requestId,
          route: action.route,
          rowGroup: action.rowGroup,
          column: action.column,
          offset: action.offset,
          limit: action.limit,
        })) return session;
        const routeIsOpen = Object.values(state.tabs).some(
          (tab) => isSessionTab(tab)
            && tab.sessionId === action.sessionId
            && inspectionRouteKey(tab.route) === inspectionRouteKey(request.route),
        );
        return {
          ...session,
          pendingMetadata: null,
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
    case "metadata/outline-pages-started":
      if (
        state.sessions[action.sessionId]?.metadata.parquetSubjectKey
          !== action.subjectKey
      ) return state;
      return startOutlinePageRequest(state, action.sessionId, {
        requestId: action.requestId,
        subjectKey: action.subjectKey,
        rowGroup: action.rowGroup,
        column: action.column,
        offset: action.offset,
        limit: action.limit,
      });
    case "metadata/outline-pages-loaded":
      return updateSession(state, action.sessionId, (session) => {
        if (
          session.metadata.parquetSubjectKey !== action.subjectKey
          || !outlinePageRequestMatches(session.pendingOutlinePage, {
            requestId: action.requestId,
            subjectKey: action.subjectKey,
            rowGroup: action.page.rowGroup,
            column: action.page.column,
            offset: action.page.offset,
            limit: action.page.limit,
          })
        ) return session;
        const key = parquetPageCollectionKey(
          action.page.rowGroup,
          action.page.column,
        );
        const pluginSession = transitionPluginPages(session, {
          kind: "outlineLoaded", page: action.page,
        });
        return {
          ...(pluginSession ?? session),
          pendingOutlinePage: null,
          error: null,
          errorCategory: null,
          metadata: {
            ...session.metadata,
            outlinePages: pluginSession ? {} : retainOutlinePageWindow(
              session.metadata.outlinePages,
              key,
              action.page,
            ),
          },
        };
      });
    case "metadata/outline-pages-failed":
      return updateSession(state, action.sessionId, (session) => (
        session.metadata.parquetSubjectKey === action.subjectKey
        && outlinePageRequestMatches(session.pendingOutlinePage, {
          requestId: action.requestId,
          subjectKey: action.subjectKey,
          rowGroup: action.rowGroup,
          column: action.column,
          offset: action.offset,
          limit: action.limit,
        })
          ? {
              ...session,
              pendingOutlinePage: null,
              error: action.error,
              errorCategory: "metadata",
            }
          : session
      ));
    case "preview/started": {
      const previewTab = fileTabRecord(state, action.tabId);
      if (
        !previewTab
        || previewTab.sessionId !== action.sessionId
        || state.runningSessionId !== null
        || state.sessions[action.sessionId]?.pendingMetadata !== null
        || state.sessions[action.sessionId]?.closeRequest !== null
        || inspectionPreviewScopeKeyForRoute(previewTab.route) !== action.scopeKey
        || previewRequestHasTarget(previewTab.preview, action)
      ) return state;
      return updateTab(
        updateSession(state, action.sessionId, (session) => ({
          ...session,
          error: null,
          errorCategory: null,
        })),
        action.tabId,
        (tab) => tab.kind === "file" ? ({
          ...tab,
          preview: {
            requestId: action.requestId,
            scope: action.scope,
            scopeKey: action.scopeKey,
            scopeDisplay: action.scopeDisplay,
            navigationOffsets: previewTab.preview?.scopeKey === action.scopeKey
              ? previewTab.preview.navigationOffsets ?? [] : [],
            offset: action.offset,
            limit: action.limit,
            data: null,
            loading: true,
            error: null,
          },
        }) : tab,
      );
    }
    case "preview/loaded": {
      const previewTab = fileTabRecord(state, action.tabId);
      if (
        !previewTab
        || previewTab.sessionId !== action.sessionId
        || !previewRequestMatches(previewTab.preview, action)
      ) return state;
      return updateTab(
        updateSession(state, action.sessionId, (session) => ({
          ...session,
        })),
        action.tabId,
        (tab) => tab.kind === "file" ? ({
          ...tab,
          preview: {
            requestId: action.requestId,
            scope: action.scope,
            scopeKey: action.scopeKey,
            offset: action.offset,
            limit: action.limit,
            data: action.data,
            loading: false,
            error: null,
            scopeDisplay: previewTab.preview?.scopeDisplay,
            navigationOffsets: action.data.kind === "rows"
              ? recordInspectionPreviewOffset(previewTab.preview?.navigationOffsets ?? [], action.data.offset)
              : previewTab.preview?.navigationOffsets ?? [],
          },
        }) : tab,
      );
    }
    case "preview/failed": {
      const previewTab = fileTabRecord(state, action.tabId);
      if (
        !previewTab
        || previewTab.sessionId !== action.sessionId
        || !previewRequestMatches(previewTab.preview, action)
      ) return state;
      return updateTab(
        updateSession(state, action.sessionId, (session) => ({
          ...session,
        })),
        action.tabId,
        (tab) => tab.kind === "file" ? ({
          ...tab,
          preview: {
            requestId: action.requestId,
            scope: action.scope,
            scopeKey: action.scopeKey,
            offset: action.offset,
            limit: action.limit,
            data: null,
            loading: false,
            error: action.error,
            scopeDisplay: previewTab.preview?.scopeDisplay,
            navigationOffsets: previewTab.preview?.navigationOffsets ?? [],
          },
        }) : tab,
      );
    }
    case "preview/dismissed":
      if (
        tabSessionId(state.tabs[action.tabId]) !== action.sessionId
        || state.tabs[action.tabId].kind !== "file"
      ) return state;
      return updateTab(
        state,
        action.tabId,
        (tab) => ({ ...tab, preview: null }),
      );
    case "page-detail/dismissed":
    case "page-detail/started":
    case "page-detail/loaded":
    case "page-detail/failed": {
      const tab = state.tabs[action.tabId];
      if (tab?.kind !== "file" || tab.sessionId !== action.sessionId) return state;
      const session = state.sessions[action.sessionId];
      const closing = !session || session.closeRequest !== null;
      const pluginTab = transitionPluginPageDetail(tab, action, closing);
      if (pluginTab !== null) {
        return pluginTab === tab ? state
          : updateTab(state, action.tabId, () => pluginTab);
      }
      const previous = readFilePageDetail(tab);
      const next = reduceLegacyTableParquetPageDetail(
        previous,
        tab.route,
        action,
        closing,
      );
      if (next === previous) return state;
      return updateTab(state, action.tabId, (current) => current.kind === "file"
        ? withFilePageDetail(current, next) : current);
    }
    case "run/started": {
      if (
        tabSessionId(state.tabs[action.tabId]) !== action.sessionId
        || state.tabs[action.tabId].kind !== "file"
      ) return state;
      const session = state.sessions[action.sessionId];
      if (
        state.runningSessionId !== null
        || Object.values(state.openAttempts).some(({ snapshot }) => snapshot?.status === "running" || snapshot?.status === "canceling")
        || !session
        || !sessionIsLive(session)
        || sessionHasPendingActivity(state, action.sessionId)
        || (session.overview.targetKind === "icebergTable"
          && session.overview.query.status === "disabled")
        || (session.overview.targetKind === "deltaTable"
          && session.overview.capabilities.query !== "available")
        ||(session.overview.targetKind==="hudiTable"&&session.overview.query.status!=="available")
      ) return state;
      return updateTab(updateSession(
        { ...state, runningSessionId: action.sessionId },
        action.sessionId,
        (session) => ({
          ...session,
          error: null,
          errorCategory: null,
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
      if (state.runningSessionId !== action.sessionId
        || action.attemptId && !queryAttemptMatches(state, action.sessionId, action.tabId, action.attemptId)) return state;
      // Admission precedes every mutation: a refused Run replaces no Latest Run.
      const admission = runPublicationAdmission(state, action.sessionId, action.query);
      if (admission.kind === "refused") return state;
      const updated = updateSession(
        { ...state, runningSessionId: null },
        action.sessionId,
        (session) => ({
          ...session,
          latestRun: action.query,
          error: null,
          errorCategory: null,
        }),
      );
      return createRunTab(clearQueryProgress(updated, action.tabId), action.sessionId, action.query,
        admission, true, action.tabId);
    }
    case "run/failed":
      if (state.runningSessionId !== action.sessionId
        || action.attemptId && !queryAttemptMatches(state, action.sessionId, action.tabId, action.attemptId)) return state;
      return clearQueryProgress(updateTab(updateSession(
        { ...state, runningSessionId: null },
        action.sessionId,
        (session) => ({
          ...session,
          error: action.error,
          errorCategory: "query",
        }),
      ), action.tabId, (tab) => tab.kind === "file"
        ? { ...withFilePreview(withFilePageDetail(tab, null), null), route: { root: "query" } }
        : tab), action.tabId);
    case "run/canceled":
      if (!queryAttemptMatches(state, action.sessionId, action.tabId, action.attemptId)) return state;
      return clearQueryProgress(updateTab(updateSession(
        { ...state, runningSessionId: null },
        action.sessionId,
        (session) => ({ ...session, error: "Query canceled.", errorCategory: "query" }),
      ), action.tabId, (tab) => tab.kind === "file"
        ? { ...withFilePreview(withFilePageDetail(tab, null), null), route: { root: "query" } }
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
      return state.runningSessionId === tab.sessionId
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
  return state.runningSessionId === sessionId
    && tab?.kind === "file"
    && tab.sessionId === sessionId
    && tab.queryProgress?.attemptId === attemptId;
}

function openSession(
  state: InspectorWorkspaceState,
  action: Extract<InspectorWorkspaceAction, { type: "session/opened" }>,
): InspectorWorkspaceState {
  if (action.openRequestId && !state.openAttempts[action.openRequestId]) return state;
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
  const candidateRoute = action.session.route
    ?? copiedFileTab?.route
    ?? {
      root: "file",
      file: action.session.overview.targetKind === "paimonTable"
        ? paimonRoute({ page: "overview" })
        : action.session.overview.targetKind === "icebergTable"
          ? icebergRoute({ page: "overview" })
        : action.session.overview.targetKind === "deltaTable"
          ? deltaRoute({ page: "overview" })
        : action.session.overview.targetKind === "hudiTable"
          ? hudiRoute({page:"overview"})
        : action.session.overview.targetKind === "orcFile"
          ? orcRoute({ page: "overview" })
          : action.session.overview.targetKind === "avroFile"
            ? avroRoute({ page: "overview" })
            : action.session.overview.targetKind === "csvFile"
              ? csvRoute({ page: "overview" })
          : parquetRoute({ page: "overview" }),
    };
  const admittedRoute = candidateRoute.root === "file"
    && candidateRoute.file.kind === "parquetFile"
    && candidateRoute.file.page.page === "plugin"
    && !pluginFileRouteIsAdmitted(action.session.overview, candidateRoute.file.page)
      ? { root: "file" as const, file: parquetRoute({ page: "overview" }) }
      : candidateRoute;
  const metadata = cloneMetadata(action.session.metadata ?? emptyMetadata());
  if (
    action.session.overview.targetKind === "parquetFile"
    && metadata.parquetSubjectKey === null
  ) metadata.parquetSubjectKey = "session";
  const session: InspectionSessionState = {
    id: sessionId,
    overview: cloneOverview(action.session.overview),
    pluginSessionState: createPluginSessionSlot(action.session.overview),
    metadata,
    queryDraft: action.session.queryDraft
      ?? copied?.queryDraft
      ?? latestRun?.sql
      ?? defaultQueryForOverview(action.session.overview),
    latestRun,
    quickLook: EMPTY_QUICK_LOOK,
    paimonCurrentRevision: createPaimonCurrentRevisionState(),
    paimonOutlineStructure: retainPaimonOutlineRoute(
      createPaimonOutlineStructureState(),
      normalizeFileTabRoute(admittedRoute, action.session.overview),
    ),
    icebergRevision: createIcebergRevisionState(),
    deltaRevision: createDeltaRevisionState(),
    hudiRevision: createHudiRevisionState(),
    pendingMetadata: null,
    pendingOutlineColumn: null,
    pendingOutlinePage: null,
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
    quickLookExpanded: EMPTY_QUICK_LOOK_EXPANDED,
    quickLookHover: null,
    quickLookRowFilter: EMPTY_QUICK_LOOK_ROW_FILTER,
    kind: "file",
    pluginFileState: createPluginFileSlot(action.session.overview),
    route: normalizeFileTabRoute(
      admittedRoute,
      action.session.overview,
    ),
    preview: null,
    pageDetail: null,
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
 * `rowGroups` is recorded with the count because only a local standalone
 * Parquet capture's metadata phase counts Row Groups, and the band names them;
 * a held reading that forgot which one it was would relabel itself when the
 * next phase arrived.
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
    rowGroups: !tab.target.remote
      && tab.target.targetKind === "parquetFile"
      && progress.phase === "capturingMetadata",
  };
  const previous = tab.heldPhaseUnits;
  return previous
    && previous.completedUnits === held.completedUnits
    && previous.totalUnits === held.totalUnits
    && previous.rowGroups === held.rowGroups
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
  if (requestedRoute.root === "file"
    && requestedRoute.file.kind === "parquetFile"
    && requestedRoute.file.page.page === "plugin"
    && !pluginFileRouteIsAdmitted(session.overview, requestedRoute.file.page)) return state;

  if (requestedRoute.root === "run") {
    if (sourceTab.kind === "run") {
      if (sourceTab.offeredRunPageKeys !== null) {
        if (requestedRoute.page !== "plugin"
          || !pluginRunRouteIsAdmitted(sourceTab.producer, requestedRoute,
            sourceTab.offeredRunPageKeys)) return state;
      } else if (requestedRoute.page === "plugin") return state;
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
  const previousScope = inspectionPreviewScopeKeyForRoute(fileTab.route);
  const nextScope = inspectionPreviewScopeKeyForRoute(route);
  const currentDetail = readFilePageDetail(fileTab);
  const retainedDetail = pageDetailRoutesMatch(fileTab.route, route)
    && (currentDetail?.loading !== true
      || inspectionRouteKey(fileTab.route) === inspectionRouteKey(route))
    ? currentDetail : null;
  const withNavigatedTab = updateAndActivateTab(state, fileTab.id, {
    ...withFilePreview(
      withFilePageDetail(fileTab, retainedDetail),
      previousScope === nextScope ? readFilePreview(fileTab) : null,
    ),
    route,
  });
  const navigated = session.overview.targetKind === "paimonTable"
    ? updateSession(withNavigatedTab, session.id, (current) => {
        const next = retainPaimonOutlineRoute(current.paimonOutlineStructure, route);
        return next === current.paimonOutlineStructure
          ? current
          : { ...current, paimonOutlineStructure: next };
      })
    : withNavigatedTab;
  const structure = readSessionStructure(session);
  const cancelRoutePages = structure.pendingMetadata?.kind === "pages"
    && inspectionRouteKey(structure.pendingMetadata.route) !== inspectionRouteKey(route);
  const nextSubjectKey = session.overview.targetKind === "parquetFile"
    ? "session"
    : addressedParquetSubjectKey(route);
  const changeOutlineSubject = nextSubjectKey !== null
    && structure.metadata.parquetSubjectKey !== nextSubjectKey;
  if (!cancelRoutePages && !changeOutlineSubject) return navigated;
  return updateSession(navigated, session.id, (current) => ({
    ...navigatePluginStructure(current, route),
    pendingMetadata: cancelRoutePages && current.pendingMetadata?.kind === "pages"
      ? null
      : current.pendingMetadata,
    pendingOutlineColumn: changeOutlineSubject
      ? null
      : current.pendingOutlineColumn,
    pendingOutlinePage: changeOutlineSubject ? null : current.pendingOutlinePage,
    metadata: changeOutlineSubject
      ? { ...current.metadata, columnPaths: {}, outlinePages: {} }
      : current.metadata,
  }));
}

/** The Session's frozen producer, never the new-request default, decides a Run's admission. */
function runPublicationAdmission(
  state: InspectorWorkspaceState,
  sessionId: string,
  run: RetainedRun,
): RunPublicationAdmission {
  const session = state.sessions[sessionId];
  if (!session) return { kind: "refused" };
  return admitRunPublication(session.overview.worker ?? null, run, session.overview.targetKind);
}

function createRunTab(
  state: InspectorWorkspaceState,
  sessionId: string,
  run: RetainedRun,
  admission: Exclude<RunPublicationAdmission, { kind: "refused" }>,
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

  const producer = session.overview.worker
    ? Object.freeze({ ...session.overview.worker }) : null;
  const offered = admission.kind === "plugin" ? admission : null;
  const tabId = `run-tab-${state.nextTabOrdinal}`;
  const tab: InspectionTabState = {
    id: tabId,
    sessionId,
    quickLookExpanded: EMPTY_QUICK_LOOK_EXPANDED,
    quickLookHover: null,
    quickLookRowFilter: EMPTY_QUICK_LOOK_ROW_FILTER,
    kind: "run",
    route: offered?.route ?? { root: "run", page: "summary" },
    run,
    producer,
    offeredRunPageKeys: offered?.keys ?? null,
    preview: null,
    pageDetail: null,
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
 * How many narrowed target accounts one Session keeps (Phase 13, V4).
 *
 * A filter is typed, so a reader who is looking for something mints subjects
 * the way they mint keystrokes; the unfiltered subjects a Route asked for are
 * finite and are what every page draws, so only the narrowed ones are capped.
 * Eight is enough to hold the filters of a reading session — each of them both
 * states of detail — and few enough that a Session's map cannot grow with the
 * reader's typing.
 */
export const QUICK_LOOK_FILTERED_ACCOUNT_CAP = 8;

/**
 * The accounts a Session keeps when one more arrives under `arriving`.
 *
 * Narrowed target accounts only, oldest first: a record's string keys are held
 * in insertion order, so the oldest narrowed subject is the first one the walk
 * meets. An unfiltered subject is never evicted — it is what a Route asked for
 * and what a page draws — and the map is returned unchanged when nothing has to
 * go, so a Session that asks twice re-renders nothing.
 */
export function quickLookWithinCap(
  accounts: Readonly<Record<string, QuickLookState>>,
  arriving: string,
): Readonly<Record<string, QuickLookState>> {
  const narrowed = Object.keys(accounts).filter((key) => (
    key !== arriving && isFilteredQuickLookSubject(accounts[key].request)
  ));
  const held = narrowed.length + (arriving in accounts ? 0 : 1);
  const evict = held - QUICK_LOOK_FILTERED_ACCOUNT_CAP;
  if (evict <= 0) return accounts;
  const dropped = new Set(narrowed.slice(0, evict));
  return Object.fromEntries(
    Object.entries(accounts).filter(([key]) => !dropped.has(key)),
  );
}

/** Whether a request asked for a target narrowed by the reader's own text. */
function isFilteredQuickLookSubject(request: QuickLookRequest): boolean {
  return request.subject.kind === "target" && request.subject.rowFilter !== undefined;
}

/**
 * One Tab's row filters with `key` set to `text`.
 *
 * An empty filter removes the entry rather than storing one: an empty filter is
 * not a narrower subject — the contract refuses it — and a Tab holding `""`
 * would key an ask nothing could answer. Unchanged text returns the same
 * object, because a filter is typed and a fresh Tab per keystroke re-renders
 * the whole Workbench.
 */
export function quickLookRowFilters(
  filters: Readonly<Record<string, string>>,
  key: string,
  text: string,
): Readonly<Record<string, string>> {
  const held = filters[key];
  if (text.trim() === "") {
    if (held === undefined) return filters;
    const { [key]: _removed, ...rest } = filters;
    return rest;
  }
  if (held === text) return filters;
  return { ...filters, [key]: text };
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
      runningSessionId: next.runningSessionId === session.id ? null : next.runningSessionId,
    };
    for (const tab of Object.values(next.tabs)) {
      if (tab.kind !== "file" || tab.sessionId !== session.id) continue;
      next = updateTab(clearQueryProgress(next, tab.id), tab.id, (current) => (
        current.kind === "file" ? discardPendingFileReadings(current) : current
      ));
    }
  }
  return next;
}

function invalidateSessionRequests(session: InspectionSessionState): InspectionSessionState {
  const pluginSession = discardPendingPluginSession(session);
  const quickLook = Object.fromEntries(
    Object.entries(session.quickLook).filter(([, value]) => !value.loading),
  );
  const paimon = session.paimonCurrentRevision;
  const iceberg = session.icebergRevision;
  const delta = session.deltaRevision;
  const hudi = session.hudiRevision;
  return {
    ...pluginSession,
    pendingMetadata: null,
    pendingOutlineColumn: null,
    pendingOutlinePage: null,
    quickLook: Object.keys(quickLook).length === Object.keys(session.quickLook).length
      ? session.quickLook
      : quickLook,
    metadata: {
      ...session.metadata,
      orcStreamDetail: session.metadata.orcStreamDetail?.loading ? null : session.metadata.orcStreamDetail,
      avroBlockDetail: session.metadata.avroBlockDetail?.loading ? null : session.metadata.avroBlockDetail,
    },
    paimonCurrentRevision: {
      ...paimon,
      rootPending: null,
      routePage: { ...paimon.routePage, pending: null },
      outlinePending: null,
      rawValuePending: null,
      retainedText: {
        snapshotJson: { ...paimon.retainedText.snapshotJson, pending: null },
        schemaJson: { ...paimon.retainedText.schemaJson, pending: null },
      },
    },
    paimonOutlineStructure: { ...session.paimonOutlineStructure, pending: {} },
    icebergRevision: {
      ...iceberg,
      rootPending: null,
      routePage: { ...iceberg.routePage, pending: null },
      outlinePending: null,
      rawValuePending: null,
    },
    deltaRevision: {
      ...delta,
      rootPending: null,
      routePage: { ...delta.routePage, pending: null },
      outlinePending: null,
      retainedRawPending: null,
    },
    hudiRevision: {
      ...hudi,
      rootPending: null,
      routePage: { ...hudi.routePage, pending: null },
      outlinePending: null,
      rawPending: null,
    },
  };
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
  if (overview.targetKind === "parquetFile") {
    if (overview.openEvidence === "minimum") {
      return { ...overview, warnings: [...overview.warnings] };
    }
    return {
      ...overview,
      codecSummary: [...overview.codecSummary],
      schema: overview.schema.map(cloneSchemaField),
      warnings: [...overview.warnings],
    };
  }
  return { ...overview, warnings: [...overview.warnings] };
}

function cloneSchemaField(field: SchemaField): SchemaField {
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
    columnPaths: { ...metadata.columnPaths },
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
    outlinePages: Object.fromEntries(
      Object.entries(metadata.outlinePages ?? {}).map(([key, page]) => [
        key,
        { ...page, items: page.items.map((item) => ({ ...item })), warnings: [...page.warnings] },
      ]),
    ),
    orcSchema: metadata.orcSchema
      ? { ...metadata.orcSchema, items: metadata.orcSchema.items.map((item) => ({ ...item })) }
      : null,
    orcStripes: metadata.orcStripes
      ? { ...metadata.orcStripes, items: metadata.orcStripes.items.map((item) => ({ ...item })) }
      : null,
    orcColumns: Object.fromEntries(Object.entries(metadata.orcColumns ?? {}).map(([key, page]) => [
      key,
      { ...page, items: page.items.map((item) => ({ ...item })) },
    ])),
    orcStreams: Object.fromEntries(Object.entries(metadata.orcStreams ?? {}).map(([key, page]) => [
      key,
      { ...page, items: page.items.map((item) => ({ ...item })) },
    ])),
    orcStreamDetails: { ...(metadata.orcStreamDetails ?? {}) },
    orcStreamDetail: metadata.orcStreamDetail
      ? { ...metadata.orcStreamDetail }
      : null,
    orcFileEvidence: metadata.orcFileEvidence
      ? { ...metadata.orcFileEvidence, formatVersion: [...metadata.orcFileEvidence.formatVersion] }
      : null,
    avroFileEvidence: metadata.avroFileEvidence ? { ...metadata.avroFileEvidence } : null,
    avroHeader: metadata.avroHeader ? { ...metadata.avroHeader } : null,
    avroSchema: metadata.avroSchema
      ? { ...metadata.avroSchema, items: metadata.avroSchema.items.map((item) => ({ ...item })) }
      : null,
    avroBlocks: metadata.avroBlocks
      ? { ...metadata.avroBlocks, items: metadata.avroBlocks.items.map((item) => ({ ...item })) }
      : null,
    avroBlockDetails: { ...metadata.avroBlockDetails },
    avroBlockDetail: metadata.avroBlockDetail
      ? { ...metadata.avroBlockDetail }
      : null,
  };
}

function formatMetadataForSubject(
  metadata: InspectionSessionMetadataState,
  subjectKey: string,
): InspectionSessionMetadataState {
  if (metadata.formatSubjectKey === subjectKey) return metadata;
  return {
    ...metadata,
    formatSubjectKey: subjectKey,
    orcFileEvidence: null,
    orcSchema: null,
    orcStripes: null,
    orcColumns: {},
    orcStreams: {},
    orcStreamDetails: {},
    orcStreamDetail: null,
    avroFileEvidence: null,
    avroHeader: null,
    avroSchema: null,
    avroBlocks: null,
    avroBlockDetails: {},
    avroBlockDetail: null,
  };
}

/**
 * A Session's metadata arenas before any read. Exported because a fixture that
 * hand-lists these fields is a second copy of this shape, and the copy is what
 * silently stopped covering the ORC, Avro, and Paimon arenas as they landed.
 */
export function emptyMetadata(): InspectionSessionMetadataState {
  return {
    parquetSubjectKey: null,
    formatSubjectKey: null,
    rowGroups: [],
    rowGroupOffset: 0,
    rowGroupLimit: structureWindowRows(),
    rowGroupTotal: 0,
    columnPaths: {},
    columnChunks: {},
    pages: {},
    outlinePages: {},
    manifests: null,
    manifestEntries: {},
    orcFileEvidence: null,
    orcSchema: null,
    orcStripes: null,
    orcColumns: {},
    orcStreams: {},
    orcStreamDetails: {},
    orcStreamDetail: null,
    avroFileEvidence: null,
    avroHeader: null,
    avroSchema: null,
    avroBlocks: null,
    avroBlockDetails: {},
    avroBlockDetail: null,
  };
}

function orcStreamDetailRouteMatches(
  state: InspectorWorkspaceState,
  sessionId: string,
  tabId: string,
  subjectKey: string,
  stripe: number,
  stream: number,
): boolean {
  const tab = state.tabs[tabId];
  if (tab?.kind !== "file" || tab.sessionId !== sessionId) return false;
  const addressed = addressedOrcStream(tab.route);
  return addressedOrcSubjectKey(tab.route) === subjectKey
    && addressed?.stripe === stripe
    && addressed.stream === stream;
}

function orcPendingRouteMatches(
  state: InspectorWorkspaceState,
  action: Extract<InspectorWorkspaceAction, { type: "orc/stream-detail-loaded" }>,
): boolean {
  const pending = state.sessions[action.sessionId]?.metadata.orcStreamDetail;
  return Boolean(pending)
    && orcStreamDetailRouteMatches(
      state,
      action.sessionId,
      action.tabId,
      action.subjectKey,
      pending!.stripe,
      pending!.stream,
    );
}

function avroBlockDetailRouteMatches(
  state: InspectorWorkspaceState,
  sessionId: string,
  tabId: string,
  subjectKey: string,
  block: number,
): boolean {
  const tab = state.tabs[tabId];
  return tab?.kind === "file"
    && tab.sessionId === sessionId
    && addressedAvroSubjectKey(tab.route) === subjectKey
    && addressedAvroBlock(tab.route) === block;
}

function avroPendingRouteMatches(
  state: InspectorWorkspaceState,
  action: Extract<InspectorWorkspaceAction, { type: "avro/block-detail-loaded" }>,
): boolean {
  const pending = state.sessions[action.sessionId]?.metadata.avroBlockDetail;
  return Boolean(pending)
    && avroBlockDetailRouteMatches(
      state,
      action.sessionId,
      action.tabId,
      action.subjectKey,
      pending!.block,
    );
}

function pageRequestMatchesRoute(
  request: Extract<InspectionMetadataRequest, { kind: "pages" }>,
  route: InspectionRoute,
): boolean {
  if (route.root !== "file") return false;
  const filePage = addressedParquetPage(route);
  return filePage !== null
    && (filePage.page === "column-chunk" || isPhysicalPageRoute(filePage))
    && filePage.rowGroup === request.rowGroup
    && filePage.column === request.column;
}

function startMetadataRequest(
  state: InspectorWorkspaceState,
  sessionId: string,
  request: InspectionMetadataRequest,
): InspectorWorkspaceState {
  const session = state.sessions[sessionId];
  if (
    !session
    || session.closeRequest !== null
    || state.runningSessionId === sessionId
    || Object.values(state.tabs).some(
      (tab) => tab.kind === "file"
        && tab.sessionId === sessionId
        && readFilePreview(tab)?.loading,
    )
    || sameMetadataTarget(readSessionStructure(session).pendingMetadata, request)
  ) return state;
  return updateSession(state, sessionId, (current) => ({
    ...current,
    pendingMetadata: request,
    error: null,
    errorCategory: null,
  }));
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
    || state.runningSessionId === action.sessionId
    || sessionTabReferenceCount(state, action.sessionId) !== 1
  ) return state;
  const withoutPreview = updateTab(state, action.tabId, (current) => (
    current.kind === "file"
      ? withFilePreview(withFilePageDetail(current, null), null)
      : current
  ));
  return updateSession(withoutPreview, action.sessionId, (current) => ({
    ...discardPendingPluginSession(current),
    pendingMetadata: null,
    pendingOutlineColumn: null,
    pendingOutlinePage: null,
    paimonCurrentRevision: {
      ...current.paimonCurrentRevision,
      rootPending: null,
      routePage: {
        ...current.paimonCurrentRevision.routePage,
        pending: null,
      },
      outlinePending: null,
      retainedText: {
        snapshotJson: {
          ...current.paimonCurrentRevision.retainedText.snapshotJson,
          pending: null,
        },
        schemaJson: {
          ...current.paimonCurrentRevision.retainedText.schemaJson,
          pending: null,
        },
      },
    },
    closeRequest: { requestId: action.requestId, tabId: action.tabId },
    error: null,
    errorCategory: null,
  }));
}

function metadataRequestMatches<Request extends InspectionMetadataRequest>(
  current: InspectionMetadataRequest | null,
  terminal: Request,
): current is Request {
  return current?.requestId === terminal.requestId
    && sameMetadataTarget(current, terminal);
}

function sameMetadataTarget(
  left: InspectionMetadataRequest | null,
  right: InspectionMetadataRequest,
): boolean {
  if (!left || left.kind !== right.kind) return false;
  switch (left.kind) {
    case "rowGroups":
      return right.kind === "rowGroups"
        && left.subjectKey === right.subjectKey
        && left.offset === right.offset
        && left.limit === right.limit;
    case "columnChunks":
      return right.kind === "columnChunks"
        && left.subjectKey === right.subjectKey
        && left.rowGroup === right.rowGroup
        && left.offset === right.offset
        && left.limit === right.limit;
    case "pages":
      return right.kind === "pages"
        && inspectionRouteKey(left.route) === inspectionRouteKey(right.route)
        && left.rowGroup === right.rowGroup
        && left.column === right.column
        && left.offset === right.offset
        && left.limit === right.limit;
    case "manifests":
      return right.kind === "manifests"
        && left.offset === right.offset
        && left.limit === right.limit;
    case "manifestEntries":
      return right.kind === "manifestEntries"
        && left.manifest === right.manifest
        && left.offset === right.offset
        && left.limit === right.limit;
  }
}

function retainOutlinePageWindow(
  current: InspectionSessionMetadataState["outlinePages"],
  key: string,
  page: InspectionSessionMetadataState["outlinePages"][string],
): InspectionSessionMetadataState["outlinePages"] {
  const entries = Object.entries(current).filter(([candidate]) => candidate !== key);
  return Object.fromEntries([
    ...entries,
    [key, page] as const,
  ].slice(-OUTLINE_PAGE_WINDOW_LIMIT));
}

function startOutlineColumnRequest(
  state: InspectorWorkspaceState,
  sessionId: string,
  request: InspectionOutlineColumnRequest,
): InspectorWorkspaceState {
  const session = state.sessions[sessionId];
  if (
    !session
    || session.closeRequest !== null
    || state.runningSessionId === sessionId
    || outlineColumnRequestHasTarget(readSessionStructure(session).pendingOutlineColumn, request)
  ) return state;
  return updateSession(state, sessionId, (current) => ({
    ...current,
    pendingOutlineColumn: request,
    error: null,
    errorCategory: null,
  }));
}

function outlineColumnRequestMatches(
  current: InspectionOutlineColumnRequest | null,
  terminal: InspectionOutlineColumnRequest,
): boolean {
  return current?.requestId === terminal.requestId
    && outlineColumnRequestHasTarget(current, terminal);
}

function outlineColumnRequestHasTarget(
  left: InspectionOutlineColumnRequest | null,
  right: InspectionOutlineColumnRequest,
): boolean {
  return left !== null
    && left.subjectKey === right.subjectKey
    && left.rowGroup === right.rowGroup
    && left.offset === right.offset
    && left.limit === right.limit;
}

function startOutlinePageRequest(
  state: InspectorWorkspaceState,
  sessionId: string,
  request: InspectionOutlinePageRequest,
): InspectorWorkspaceState {
  const session = state.sessions[sessionId];
  if (
    !session
    || session.closeRequest !== null
    || state.runningSessionId === sessionId
    || outlinePageRequestHasTarget(readSessionStructure(session).pendingOutlinePage, request)
  ) return state;
  return updateSession(state, sessionId, (current) => ({
    ...current,
    pendingOutlinePage: request,
    error: null,
    errorCategory: null,
  }));
}

function outlinePageRequestMatches(
  current: InspectionOutlinePageRequest | null,
  terminal: InspectionOutlinePageRequest,
): boolean {
  return current?.requestId === terminal.requestId
    && outlinePageRequestHasTarget(current, terminal);
}

function outlinePageRequestHasTarget(
  left: InspectionOutlinePageRequest | null,
  right: InspectionOutlinePageRequest,
): boolean {
  return left !== null
    && left.subjectKey === right.subjectKey
    && left.rowGroup === right.rowGroup
    && left.column === right.column
    && left.offset === right.offset
    && left.limit === right.limit;
}

type PreviewAction = Extract<
  InspectorWorkspaceAction,
  { type: "preview/started" | "preview/loaded" | "preview/failed" | "preview/dismissed" }
>;

/** The owner keeps the File-Tab slot; standalone Parquet owns its transition. */
function reduceStandaloneParquetPreview(
  state: InspectorWorkspaceState,
  action: PreviewAction,
): InspectorWorkspaceState | null {
  const session = state.sessions[action.sessionId];
  if (!session) return null;
  const tab = state.tabs[action.tabId];
  if (tab?.kind !== "file" || tab.sessionId !== action.sessionId) return null;
  const transition = transitionPluginPreview(
    tab,
    action,
    state.runningSessionId !== null
      || readSessionStructure(session).pendingMetadata !== null
      || session.closeRequest !== null,
  );
  if (transition === null) return null;
  const { nextTab } = transition;
  if (nextTab === undefined || nextTab === tab) return state;
  const accepted = action.type === "preview/started"
    ? updateSession(state, action.sessionId, (current) => ({
        ...current,
        error: null,
        errorCategory: null,
      })) : state;
  return updateTab(accepted, action.tabId, () => nextTab);
}

type PreviewRequestAction = Extract<
  InspectorWorkspaceAction,
  { type: "preview/started" | "preview/loaded" | "preview/failed" }
>;

function previewRequestHasTarget(
  current: InspectorData["preview"],
  target: PreviewRequestAction,
): boolean {
  return current?.loading === true
    && current.scopeKey === target.scopeKey
    && current.offset === target.offset
    && current.limit === target.limit;
}

function previewRequestMatches(
  current: InspectorData["preview"],
  terminal: PreviewRequestAction,
): boolean {
  return current?.requestId === terminal.requestId
    && current.scopeKey === terminal.scopeKey
    && current.offset === terminal.offset
    && current.limit === terminal.limit;
}

function pageDetailRoutesMatch(
  left: InspectionRoute,
  right: InspectionRoute,
): boolean {
  const leftPage = addressedParquetPage(left);
  const rightPage = addressedParquetPage(right);
  return addressedParquetSubjectKey(left) === addressedParquetSubjectKey(right)
    && isPhysicalPageRoute(leftPage)
    && isPhysicalPageRoute(rightPage)
    && leftPage.rowGroup === rightPage.rowGroup
    && leftPage.column === rightPage.column
    && leftPage.parquetPage === rightPage.parquetPage;
}

function isPhysicalPageRoute(
  page: ReturnType<typeof addressedParquetPage>,
): page is Extract<NonNullable<typeof page>, {
  page: "page" | "page-stored-payload";
}> {
  return page?.page === "page"
    || page?.page === "page-stored-payload";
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
