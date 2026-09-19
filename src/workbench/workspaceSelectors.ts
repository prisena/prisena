import { workspacePaneIds } from "./editorWindowState";
import type {
  ColumnChunk,
  GenerationTabBinding,
  InspectionRoute,
  InspectionSessionBinding,
  InspectionSessionReference,
  InspectionTabBinding,
  InspectorActions,
  InspectorData,
  InspectorUiState,
  PaneId,
  ParquetLevels,
  SectionKey,
  TargetKind,
  WorkspaceEntryBinding,
  WorkspaceEntryCollectionBinding,
  WorkspacePaneBinding,
  WorkspaceRootBinding,
  WorkspaceTabBinding,
} from "../types";
import {
  addressedFileReference,
  addressedParquetPage,
  addressedParquetSubjectKey,
  icebergRoutePage,
  inspectionRouteKey,
  paimonRoutePage,
} from "./inspectionRoute";
import { getLeafPaneIds } from "./layoutTree";
import {
  createEmptyWorkspaceEntryCollection,
  isSessionTab,
  tabSessionId,
  workspaceCollectionKey,
  type GenerationTabState,
  type InspectionMetadataRequest,
  type InspectionSessionState,
  type InspectionSessionBusy,
  type InspectionSessionTabState,
  type InspectionTabState,
  type InspectorPaneState,
  type InspectorWorkspaceState,
  type SessionOpenPlacement,
  type WorkspaceRootState,
} from "./workspaceState";
import { projectPaimonOutlineStructure } from "./paimonOutlineStructureState";

export interface ProjectedInspectionSession {
  tab: InspectionTabBinding;
  route: InspectionRoute;
  data: InspectorData;
  outline?: InspectionSessionBinding["outline"];
  latestRun: InspectionSessionBinding["latestRun"];
  ui: InspectorUiState;
}

export interface ProjectedWorkspacePane {
  id: PaneId;
  tabs: WorkspaceTabBinding[];
  activeTabId: string | null;
  activeSession: ProjectedInspectionSession | null;
  activeGeneration: GenerationTabBinding | null;
}

const EMPTY_PARQUET_LEVELS: ParquetLevels = {
  rowGroups: [],
  rowGroupOffset: 0,
  rowGroupLimit: 100,
  rowGroupTotal: 0,
  columnPaths: {},
  columnChunks: {},
  pages: {},
};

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

export function getWorkspaceRootState(
  state: InspectorWorkspaceState,
  rootId: string,
): WorkspaceRootState | null {
  const root = state.workspaceRoot;
  return root && root.root.rootId === rootId ? root : null;
}

export function projectWorkspaceRootBinding(
  state: InspectorWorkspaceState,
): WorkspaceRootBinding | null {
  const root = state.workspaceRoot;
  if (!root) return null;
  return {
    ...root.root,
    removing: root.removalRequestId !== null,
    entries: projectWorkspaceEntryCollection(root, undefined, new Set()),
  };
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
): { paneId: PaneId; tabId: string; sessionId: string } | null {
  const candidates = new Set(
    sessionIds.filter((sessionId) => !excludedSessionIds.has(sessionId)),
  );
  const paneOrder = workspacePaneIds(state);
  const orderedPaneIds = state.panes[preferredPaneId]
    ? [preferredPaneId, ...paneOrder.filter((paneId) => paneId !== preferredPaneId)]
    : paneOrder;
  for (const paneId of orderedPaneIds) {
    const pane = state.panes[paneId];
    if (!pane) continue;
    if (paneId === preferredPaneId && pane.activeTabId) {
      const activeTab = state.tabs[pane.activeTabId];
      const activeSession = activeTab?.kind === "file"
        ? state.sessions[activeTab.sessionId]
        : undefined;
      if (
        activeTab
        && activeTab.kind === "file"
        && candidates.has(activeTab.sessionId)
        && activeSession?.overview.sourceRevision === sourceRevision
        && activeSession.closeRequest === null
      ) {
        return { paneId, tabId: activeTab.id, sessionId: activeTab.sessionId };
      }
    }
    for (const tabId of pane.tabIds) {
      const tab = state.tabs[tabId];
      if (tab?.kind !== "file") continue;
      const session = state.sessions[tab.sessionId];
      if (
        candidates.has(tab.sessionId)
        && session?.overview.sourceRevision === sourceRevision
        && session.closeRequest === null
      ) {
        return { paneId, tabId, sessionId: tab.sessionId };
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

export function getTabState(
  state: InspectorWorkspaceState,
  tabId: string,
): InspectionTabState | null {
  return state.tabs[tabId] ?? null;
}

/** The Tab under this id when it is Session-bound; a generation Tab reads as absent. */
export function getSessionTabState(
  state: InspectorWorkspaceState,
  tabId: string,
): InspectionSessionTabState | null {
  const tab = state.tabs[tabId];
  return tab && isSessionTab(tab) ? tab : null;
}

/** A Session-bound Tab's Route. A generation Tab has no Route to give. */
export function sessionTabRoute(
  tab: InspectionTabState | null | undefined,
): InspectionRoute | undefined {
  return tab && isSessionTab(tab) ? tab.route : undefined;
}

export function findTabPaneId(
  state: InspectorWorkspaceState,
  tabId: string,
): PaneId | null {
  return workspacePaneIds(state).find(
    (paneId) => state.panes[paneId]?.tabIds.includes(tabId),
  ) ?? null;
}

export function findSessionPaneId(
  state: InspectorWorkspaceState,
  sessionId: string,
): PaneId | null {
  return workspacePaneIds(state).find(
    (paneId) => state.panes[paneId]?.tabIds.some(
      (tabId) => tabSessionId(state.tabs[tabId]) === sessionId,
    ),
  ) ?? null;
}

export function sessionTabReferenceCount(
  state: InspectorWorkspaceState,
  sessionId: string,
): number {
  return Object.values(state.tabs).filter(
    (tab) => tabSessionId(tab) === sessionId,
  ).length;
}

export function getActiveSessionState(
  state: InspectorWorkspaceState,
): InspectionSessionState | null {
  const pane = state.panes[state.activePaneId];
  const sessionId = tabSessionId(pane?.activeTabId ? state.tabs[pane.activeTabId] : null);
  return sessionId ? state.sessions[sessionId] ?? null : null;
}

export function projectSessionState(
  state: InspectorWorkspaceState,
  tabId: string,
): ProjectedInspectionSession | null {
  const tab = state.tabs[tabId];
  if (!tab || !isSessionTab(tab)) return null;
  const session = state.sessions[tab.sessionId];
  if (!session) return null;
  const selectedRowGroup = selectedRowGroupFromRoute(tab.route);
  const selectedColumn = selectedColumnFromRoute(session, tab.route);
  const preview = tab.kind === "file" ? tab.preview : null;
  const pageDetail = tab.kind === "file" ? tab.pageDetail : null;
  const query = tab.kind === "run" ? tab.run : null;
  const outlineSubjectKey = session.overview.targetKind === "parquetFile"
    ? "session"
    : session.overview.targetKind === "paimonTable"
      ? addressedParquetSubjectKey(tab.route)
      : null;
  const pendingOutlinePage = session.pendingOutlinePage;
  const outline = outlineSubjectKey !== null
    && session.metadata.parquetSubjectKey === outlineSubjectKey
      ? {
        pages: session.metadata.outlinePages,
        pendingColumn: session.pendingOutlineColumn?.subjectKey === outlineSubjectKey
          ? {
              rowGroup: session.pendingOutlineColumn.rowGroup,
              offset: session.pendingOutlineColumn.offset,
            }
          : null,
        pendingPage: pendingOutlinePage?.subjectKey === outlineSubjectKey
          ? {
              rowGroup: pendingOutlinePage.rowGroup,
              column: pendingOutlinePage.column,
              offset: pendingOutlinePage.offset,
            }
          : null,
      }
    : undefined;
  // The Session's own Quick Look accounts (ADR-0087), handed over by reference
  // rather than copied: `workspaceBindings` memoizes on identity, so rebuilding
  // the map here would make every Pane's projection look changed on every call
  // and defeat the memo for every surface downstream of it.
  const quickLook = session.quickLook;
  let data: InspectorData;
  if (session.overview.targetKind === "parquetFile") {
    data = {
        targetKind: "parquetFile",
        overview: session.overview,
        quickLook,
        rowGroups: session.metadata.rowGroups,
        rowGroupOffset: session.metadata.rowGroupOffset,
        rowGroupLimit: session.metadata.rowGroupLimit,
        rowGroupTotal: session.metadata.rowGroupTotal,
        columnPaths: session.metadata.columnPaths,
        columnChunks: session.metadata.columnChunks,
        pages: session.metadata.pages,
        preview,
        pageDetail,
        query,
      };
  } else if (session.overview.targetKind === "orcFile") {
    data = {
      targetKind: "orcFile",
      overview: session.overview,
      quickLook,
      schema: session.metadata.orcSchema,
      stripes: session.metadata.orcStripes,
      columns: session.metadata.orcColumns,
      streams: session.metadata.orcStreams,
      streamDetails: session.metadata.orcStreamDetails,
      streamDetail: session.metadata.orcStreamDetail,
      preview,
      pageDetail: null,
      query,
    };
  } else if (session.overview.targetKind === "avroFile") {
    data = {
      targetKind: "avroFile",
      overview: session.overview,
      quickLook,
      header: session.metadata.avroHeader,
      schema: session.metadata.avroSchema,
      blocks: session.metadata.avroBlocks,
      blockDetails: session.metadata.avroBlockDetails,
      blockDetail: session.metadata.avroBlockDetail,
      preview,
      pageDetail: null,
      query,
    };
  } else if (session.overview.targetKind === "csvFile") {
    data = {
      targetKind: "csvFile",
      overview: session.overview,
      quickLook,
      preview,
      pageDetail: null,
      query,
    };
  } else if (session.overview.targetKind === "icebergTable") {
    const icebergPage = tab.route.root === "file"
      && tab.route.file.kind === "icebergTable"
      ? tab.route.file.page
      : null;
    const fileReference = addressedFileReference(tab.route);
    const physical = icebergPage?.page === "file-identity" ? icebergPage.physical : null;
    const rawReference = session.icebergRevision.activeRawValueRef;
    data = {
      targetKind: "icebergTable",
      overview: session.overview,
      quickLook,
      revisionRoot: session.icebergRevision.root,
      revisionRootPending: session.icebergRevision.rootPending !== null,
      revisionRootError: session.icebergRevision.rootError,
      currentPage: session.icebergRevision.routePage.committed,
      currentPagePending: session.icebergRevision.routePage.pending,
      currentPageError: session.icebergRevision.routePage.error,
      outlinePages: session.icebergRevision.outlinePages,
      retainedValue: rawReference
        ? session.icebergRevision.rawValueWindows[rawReference] ?? null
        : null,
      retainedValuePending: rawReference !== null
        && session.icebergRevision.rawValuePending?.valueRef === rawReference,
      retainedValueError: session.icebergRevision.rawValueError,
      nested: fileReference && !physical
        ? session.metadata.parquetSubjectKey === addressedParquetSubjectKey(tab.route)
          ? {
              rowGroups: session.metadata.rowGroups,
              rowGroupOffset: session.metadata.rowGroupOffset,
              rowGroupLimit: session.metadata.rowGroupLimit,
              rowGroupTotal: session.metadata.rowGroupTotal,
              columnPaths: session.metadata.columnPaths,
              columnChunks: session.metadata.columnChunks,
              pages: session.metadata.pages,
            }
          : EMPTY_PARQUET_LEVELS
        : null,
      nestedOrc: fileReference
        && (physical?.kind === "orcFile" || physical === null)
        && session.metadata.formatSubjectKey === `file:${fileReference}`
        ? {
            fileEvidence: session.metadata.orcFileEvidence,
            schema: session.metadata.orcSchema,
            stripes: session.metadata.orcStripes,
            columns: session.metadata.orcColumns,
            streams: session.metadata.orcStreams,
            streamDetails: session.metadata.orcStreamDetails,
            streamDetail: session.metadata.orcStreamDetail,
            preview,
            pageDetail: null,
          }
        : null,
      nestedAvro: fileReference
        && (physical?.kind === "avroFile" || physical === null)
        && session.metadata.formatSubjectKey === `file:${fileReference}`
        ? {
            fileEvidence: session.metadata.avroFileEvidence,
            header: session.metadata.avroHeader,
            schema: session.metadata.avroSchema,
            blocks: session.metadata.avroBlocks,
            blockDetails: session.metadata.avroBlockDetails,
            blockDetail: session.metadata.avroBlockDetail,
            preview,
            pageDetail: null,
          }
        : null,
      preview,
      pageDetail,
      query,
    };
  } else if (session.overview.targetKind === "deltaTable") {
    const fileReference = addressedFileReference(tab.route);
    const rawArtifactRef = tab.route.root === "file"
      && tab.route.file.kind === "deltaTable"
      && tab.route.file.page.page === "retained-raw"
      ? tab.route.file.page.artifactRef
      : null;
    data = {
      targetKind: "deltaTable",
      overview: session.overview,
      quickLook,
      revisionRoot: session.deltaRevision.root,
      revisionRootPending: session.deltaRevision.rootPending !== null,
      revisionRootError: session.deltaRevision.rootError,
      currentPage: session.deltaRevision.routePage.committed,
      currentPageRequest: session.deltaRevision.routePage.committedRequest,
      currentPagePending: session.deltaRevision.routePage.pending,
      currentPageError: session.deltaRevision.routePage.error,
      outlinePages: session.deltaRevision.outlinePages,
      retainedRaw: rawArtifactRef !== null
        && session.deltaRevision.retainedRaw?.artifactReference === rawArtifactRef
        ? session.deltaRevision.retainedRaw
        : null,
      retainedRawPending: rawArtifactRef !== null
        && session.deltaRevision.retainedRawPending?.request.artifactRef === rawArtifactRef,
      retainedRawError: rawArtifactRef !== null
        && session.deltaRevision.retainedRawError?.request.artifactRef === rawArtifactRef
        ? session.deltaRevision.retainedRawError.message
        : null,
      nested: fileReference && session.metadata.parquetSubjectKey === addressedParquetSubjectKey(tab.route)
        ? { rowGroups: session.metadata.rowGroups, rowGroupOffset: session.metadata.rowGroupOffset, rowGroupLimit: session.metadata.rowGroupLimit, rowGroupTotal: session.metadata.rowGroupTotal, columnPaths: session.metadata.columnPaths, columnChunks: session.metadata.columnChunks, pages: session.metadata.pages }
        : fileReference ? EMPTY_PARQUET_LEVELS : null,
      preview,
      pageDetail,
      query,
    };
  } else if (session.overview.targetKind === "hudiTable") {
    const fileReference = addressedFileReference(tab.route);
    const rawValueRef = tab.route.root === "file"
      && tab.route.file.kind === "hudiTable"
      && tab.route.file.page.page === "raw-value"
      ? tab.route.file.page.valueRef
      : null;
    data = {
      targetKind: "hudiTable",
      overview: session.overview,
      quickLook,
      revisionRoot: session.hudiRevision.root,
      revisionRootPending: session.hudiRevision.rootPending !== null,
      revisionRootError: session.hudiRevision.rootError,
      currentPage: session.hudiRevision.routePage.committed,
      currentPageRequest: session.hudiRevision.routePage.committedRequest,
      currentPagePending: session.hudiRevision.routePage.pending,
      currentPageError: session.hudiRevision.routePage.error,
      outlinePages: session.hudiRevision.outlinePages,
      retainedRaw: rawValueRef !== null && session.hudiRevision.raw?.valueRef === rawValueRef
        ? session.hudiRevision.raw
        : null,
      retainedRawPending: rawValueRef !== null
        && session.hudiRevision.rawPending?.request.valueRef === rawValueRef,
      retainedRawError: rawValueRef !== null
        && session.hudiRevision.rawError?.request.valueRef === rawValueRef
        ? session.hudiRevision.rawError.message
        : null,
      nested: fileReference && session.metadata.parquetSubjectKey === addressedParquetSubjectKey(tab.route)
        ? { rowGroups: session.metadata.rowGroups, rowGroupOffset: session.metadata.rowGroupOffset, rowGroupLimit: session.metadata.rowGroupLimit, rowGroupTotal: session.metadata.rowGroupTotal, columnPaths: session.metadata.columnPaths, columnChunks: session.metadata.columnChunks, pages: session.metadata.pages }
        : fileReference ? EMPTY_PARQUET_LEVELS : null,
      preview,
      pageDetail,
      query,
    };
  } else {
    data = {
        targetKind: "paimonTable",
        overview: session.overview,
        quickLook,
        sessionProjection: {
          currentRevision: session.paimonCurrentRevision.root,
          currentRevisionRootPending:
            session.paimonCurrentRevision.rootPending !== null,
          currentRevisionRootError: session.paimonCurrentRevision.rootError,
          currentRevisionPage:
            session.paimonCurrentRevision.routePage.committed,
          currentRevisionPagePending:
            session.paimonCurrentRevision.routePage.pending === null
              ? null
              : {
                  requestId: session.paimonCurrentRevision.routePage.pending.requestId,
                  request: session.paimonCurrentRevision.routePage.pending.request,
                },
          currentRevisionPageError:
            session.paimonCurrentRevision.routePage.error,
          outlineAccountPages: session.paimonCurrentRevision.outlinePages,
          outlineStructure: projectPaimonOutlineStructure(
            session.paimonOutlineStructure,
          ),
          retainedText: {
            snapshotJson: {
              committed: session.paimonCurrentRevision.retainedText.snapshotJson.committed,
              pending: session.paimonCurrentRevision.retainedText.snapshotJson.pending !== null,
              error: session.paimonCurrentRevision.retainedText.snapshotJson.error,
            },
            schemaJson: {
              committed: session.paimonCurrentRevision.retainedText.schemaJson.committed,
              pending: session.paimonCurrentRevision.retainedText.schemaJson.pending !== null,
              error: session.paimonCurrentRevision.retainedText.schemaJson.error,
            },
          },
          currentRevisionRawValue:
            session.paimonCurrentRevision.activeRawValueReference === null
              ? null
              : {
                  reference: session.paimonCurrentRevision.activeRawValueReference,
                  data: session.paimonCurrentRevision.rawValueWindows[
                    session.paimonCurrentRevision.activeRawValueReference
                  ] ?? null,
                  pending: session.paimonCurrentRevision.rawValuePending
                    ?.retainedValueReference
                    === session.paimonCurrentRevision.activeRawValueReference,
                  error: session.paimonCurrentRevision.rawValueError,
                },
          history: null,
          nonParquetPhysicalStructure: null,
        },
        manifests: session.metadata.manifests,
        manifestEntries: session.metadata.manifestEntries,
        // The Parquet windows belong to whichever data file the Route has
        // reached, and they exist from the moment it reaches one. Gating them
        // on having already navigated deeper would leave nothing to navigate
        // deeper *from*.
        nested: addressedFileReference(tab.route)
          ? session.metadata.parquetSubjectKey
              === addressedParquetSubjectKey(tab.route)
            ? {
                rowGroups: session.metadata.rowGroups,
                rowGroupOffset: session.metadata.rowGroupOffset,
                rowGroupLimit: session.metadata.rowGroupLimit,
                rowGroupTotal: session.metadata.rowGroupTotal,
                columnPaths: session.metadata.columnPaths,
                columnChunks: session.metadata.columnChunks,
                pages: session.metadata.pages,
              }
            : EMPTY_PARQUET_LEVELS
          : null,
        nestedOrc: tab.route.root === "file"
          && tab.route.file.kind === "paimonTable"
          && tab.route.file.page.page === "data-file"
          && (tab.route.file.page.physical?.kind === "orcFile"
            || !tab.route.file.page.physical)
          && addressedFileReference(tab.route)
          && session.metadata.formatSubjectKey
            === `file:${addressedFileReference(tab.route)}`
          ? {
              fileEvidence: session.metadata.orcFileEvidence,
              schema: session.metadata.orcSchema,
              stripes: session.metadata.orcStripes,
              columns: session.metadata.orcColumns,
              streams: session.metadata.orcStreams,
              streamDetails: session.metadata.orcStreamDetails,
              streamDetail: session.metadata.orcStreamDetail,
              preview,
              pageDetail: null,
            }
          : null,
        nestedAvro: tab.route.root === "file"
          && tab.route.file.kind === "paimonTable"
          && tab.route.file.page.page === "data-file"
          && (tab.route.file.page.physical?.kind === "avroFile"
            || !tab.route.file.page.physical)
          && addressedFileReference(tab.route)
          && session.metadata.formatSubjectKey
            === `file:${addressedFileReference(tab.route)}`
          ? {
              fileEvidence: session.metadata.avroFileEvidence,
              header: session.metadata.avroHeader,
              schema: session.metadata.avroSchema,
              blocks: session.metadata.avroBlocks,
              blockDetails: session.metadata.avroBlockDetails,
              blockDetail: session.metadata.avroBlockDetail,
              preview,
              pageDetail: null,
            }
          : null,
        preview,
        pageDetail,
        query,
      };
  }
  return {
    tab: projectInspectionTab(tab, session),
    route: tab.route,
    data,
    outline,
    latestRun: session.latestRun,
    ui: {
      activeSection: sectionFromRoute(tab.route),
      selectedRowGroup,
      selectedColumn,
      queryDraft: session.queryDraft,
      busy: inspectionSessionBusy(state, tabId),
      error: session.error,
      errorCategory: session.errorCategory,
      quickLookExpanded: tab.quickLookExpanded,
      quickLookHover: tab.quickLookHover,
      quickLookRowFilter: tab.quickLookRowFilter,
    },
  };
}

export function projectPaneState(
  state: InspectorWorkspaceState,
  paneId: PaneId,
): ProjectedWorkspacePane | null {
  const pane = state.panes[paneId];
  if (!pane) return null;
  const activeTab = pane.activeTabId ? state.tabs[pane.activeTabId] : null;
  return {
    id: pane.id,
    tabs: pane.tabIds.flatMap((tabId): WorkspaceTabBinding[] => {
      const tab = state.tabs[tabId];
      if (!tab) return [];
      if (tab.kind === "generation") return [projectGenerationTab(tab)];
      if (tab.kind === "opening") {
        const attempt = state.openAttempts[tab.openRequestId] ?? null;
        const closing = attempt?.cancelRequest === "requesting"
          || attempt?.cancelRequest === "accepted";
        return [{
          tabId: tab.id,
          kind: "opening",
          openRequestId: tab.openRequestId,
          target: tab.target,
          deadlineSeconds: tab.deadlineSeconds,
          heldPhaseUnits: tab.heldPhaseUnits,
          failure: tab.failure,
          attempt,
          hasError: tab.failure !== null,
          closing,
          // The same condition `workspace/open-cancel-requested` admits, read
          // from the same two values, so a control this says is live is one the
          // reducer will act on. An absent snapshot is a live attempt that has
          // not been polled yet, not a terminal one.
          cancellable: attempt !== null
            && !closing
            && (attempt.snapshot === null || ["selecting", "queued", "running"].includes(attempt.snapshot.status)),
        }];
      }
      const session = state.sessions[tab.sessionId];
      return session ? [projectInspectionTab(tab, session)] : [];
    }),
    activeTabId: pane.activeTabId,
    activeSession: pane.activeTabId
      ? projectSessionState(state, pane.activeTabId)
      : null,
    activeGeneration: activeTab?.kind === "generation"
      ? projectGenerationTab(activeTab)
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
  actionsForTab: (
    sessionId: string,
    tabId: string,
    targetKind: TargetKind,
  ) => InspectorActions,
): WorkspacePaneBinding[] {
  return projectWorkspacePanes(state).map((pane) => ({
    ...pane,
    activeSession: pane.activeSession
      ? {
          ...pane.activeSession,
          actions: actionsForTab(
            pane.activeSession.tab.sessionId,
            pane.activeSession.tab.tabId,
            pane.activeSession.data.targetKind,
          ),
        } satisfies InspectionSessionBinding
      : null,
  }));
}

export function workspaceBusy(
  state: InspectorWorkspaceState,
): InspectorUiState["busy"] {
  if (state.rootSelectionInFlight) return "opening";
  if (state.runningSessionId) return "query";
  const pane = state.panes[state.activePaneId];
  return pane?.activeTabId
    ? inspectionSessionBusy(state, pane.activeTabId)
    : null;
}

export function inspectionSessionBusy(
  state: InspectorWorkspaceState,
  tabId: string,
): InspectionSessionBusy {
  const tab = state.tabs[tabId];
  if (!tab || !isSessionTab(tab)) return null;
  if (state.runningSessionId === tab.sessionId) return "query";
  const session = state.sessions[tab.sessionId];
  if (!session) return null;
  const metadataBusy = routeMetadataBusy(session, tab.route);
  if (metadataBusy !== null) return metadataBusy;
  // Outline uses an independent request lane. It must disable conflicting
  // Session actions without replacing the ready Editor Route with a loader.
  if (
    session.pendingOutlineColumn
    || session.pendingOutlinePage
    || Object.keys(session.paimonOutlineStructure.pending).length > 0
  ) {
    return "outline-pages";
  }
  return tab.kind === "file" && tab.preview?.loading ? "preview" : null;
}

function routeMetadataBusy(
  session: InspectionSessionState,
  route: InspectionRoute,
): InspectionSessionBusy {
  const request = session.pendingMetadata;
  if (!request) return null;
  if (route.root === "run") return null;
  if (route.root === "query") return metadataRequestBusyKind(request);
  // The Revision page projects the Session's own binding and asks for no
  // structure, so a structural read in flight elsewhere leaves it readable —
  // the opposite of Query, which is the surface that read is for (ADR-0109).
  if (route.root === "revision") return null;

  switch (request.kind) {
    case "rowGroups": {
      if (addressedParquetSubjectKey(route) !== request.subjectKey) return null;
      const page = addressedParquetPage(route);
      if (page === null) {
        return paimonRoutePage(route.file)?.page === "data-file"
          ? "row-groups"
          : null;
      }
      if (
        page.page === "overview"
        || page.page === "schema"
        || page.page === "schema-field"
      ) {
        const initialWindowMissing = session.metadata.parquetSubjectKey
            !== request.subjectKey
          || session.metadata.rowGroups.length === 0;
        return initialWindowMissing ? "row-groups" : null;
      }
      if (page.page === "row-groups") return "row-groups";
      return ordinalInWindow(page.rowGroup, request.offset, request.limit)
        ? "row-groups"
        : null;
    }
    case "columnChunks": {
      if (addressedParquetSubjectKey(route) !== request.subjectKey) return null;
      const page = addressedParquetPage(route);
      if (!page) return null;
      if (page.page === "row-group") {
        return page.rowGroup === request.rowGroup ? "columns" : null;
      }
      if (
        page.page === "column-chunk"
        || page.page === "page"
        || page.page === "page-stored-payload"
      ) {
        return page.rowGroup === request.rowGroup
          && ordinalInWindow(page.column, request.offset, request.limit)
          ? "columns"
          : null;
      }
      return null;
    }
    case "pages":
      return inspectionRouteKey(request.route) === inspectionRouteKey(route)
        ? "pages"
        : null;
    case "manifests": {
      const page = paimonRoutePage(route.file);
      if (!page) return null;
      if (page.page === "overview") {
        return session.metadata.manifests === null ? "manifests" : null;
      }
      return page.page === "manifests"
        || page.page === "manifest"
        || page.page === "data-file"
        ? "manifests"
        : null;
    }
    case "manifestEntries": {
      const page = paimonRoutePage(route.file);
      return page
        && (page.page === "manifest" || page.page === "data-file")
        && page.manifest === request.manifest
        ? "manifests"
        : null;
    }
  }
}

function metadataRequestBusyKind(
  request: InspectionMetadataRequest,
): Exclude<InspectionSessionBusy, "outline-pages" | "preview" | "query" | null> {
  switch (request.kind) {
    case "rowGroups": return "row-groups";
    case "columnChunks": return "columns";
    case "pages": return "pages";
    case "manifests":
    case "manifestEntries": return "manifests";
  }
}

function ordinalInWindow(ordinal: number, offset: number, limit: number): boolean {
  return ordinal >= offset && ordinal < offset + limit;
}

export function sessionHasPendingActivity(
  state: InspectorWorkspaceState,
  sessionId: string,
): boolean {
  if (state.runningSessionId === sessionId) return true;
  const session = state.sessions[sessionId];
  if (
    session?.pendingMetadata
    || session?.pendingOutlineColumn
    || session?.pendingOutlinePage
    || Object.keys(session?.paimonOutlineStructure.pending ?? {}).length > 0
    || session?.closeRequest
  ) return true;
  return Object.values(state.tabs).some(
    (tab) => tab.kind === "file"
      && tab.sessionId === sessionId
      && (tab.preview?.loading || tab.pageDetail?.loading),
  );
}

export function projectInspectionSessionReference(
  session: InspectionSessionState,
): InspectionSessionReference {
  return {
    sessionId: session.id,
    targetKind: session.overview.targetKind,
    sourceName: session.overview.sourceName,
    sourcePath: session.overview.sourcePath,
    sourceRevision: session.overview.sourceRevision,
    fileSize: session.overview.fileSize,
    modifiedAt: session.overview.modifiedAt,
    openedAt: session.openedAt,
    duplicateOrdinal: session.duplicateOrdinal,
    presentation: session.presentation,
    resourceReport: session.resourceReport,
  };
}

/**
 * A generation Tab's binding is its state plus the two flags every Tab in a
 * strip is drawn with. `snapshot` is handed over by reference: the reducer
 * replaces it on every accepted poll, so identity is exactly "did it change".
 */
export function projectGenerationTab(tab: GenerationTabState): GenerationTabBinding {
  return {
    tabId: tab.id,
    kind: "generation",
    jobId: tab.jobId,
    snapshot: tab.snapshot,
    hasError: tab.snapshot.phase === "failed",
    closing: false,
  };
}

export function projectInspectionTab(
  tab: InspectionSessionTabState,
  session: InspectionSessionState,
): InspectionTabBinding {
  const reference = projectInspectionSessionReference(session);
  const hasError = session.error !== null;
  const closing = session.closeRequest !== null;
  return tab.kind === "file"
    ? {
        ...reference,
        hasError,
        closing,
        tabId: tab.id,
        kind: "file",
        route: tab.route,
        ...(tab.queryProgress ? { queryProgress: tab.queryProgress } : {}),
      }
    : {
        ...reference,
        hasError,
        closing,
        tabId: tab.id,
        kind: "run",
        route: tab.route,
        runId: tab.run.runId,
      };
}

function projectWorkspaceEntryCollection(
  root: WorkspaceRootState,
  parentEntryId: string | undefined,
  ancestry: ReadonlySet<string>,
): WorkspaceEntryCollectionBinding {
  const collection = root.collections[workspaceCollectionKey(parentEntryId)]
    ?? createEmptyWorkspaceEntryCollection();
  return {
    status: collection.status,
    items: collection.items.map((entry) => {
      const entryAncestry = new Set(ancestry);
      entryAncestry.add(entry.entryId);
      // Structural containment is independent of target recognition. A
      // checking directory remains expandable; a file never owns children.
      let children: WorkspaceEntryCollectionBinding | null = null;
      if (entry.structuralKind === "directory") {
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

function sectionFromRoute(route: InspectionRoute): SectionKey {
  if (route.root === "query") return "query";
  // `SectionKey` is the Detail Inspector's vocabulary — which Row Group and
  // Column the reader is inside — and the Revision page is inside neither.
  // `overview` is this union's word for "no structural selection", so the page
  // gets no section of its own rather than a synthetic one that would have to
  // be answered everywhere a section becomes a Route (ADR-0109).
  if (route.root === "revision") return "overview";
  if (route.root === "run") {
    if (route.page === "results") return "results";
    if (route.page === "arrow") return "arrow";
    return "plan";
  }
  const paimonPage = paimonRoutePage(route.file);
  if (paimonPage) {
    if (paimonPage.page === "snapshot") return "snapshot";
    if (paimonPage.page === "schema") return "schema";
    if (paimonPage.page === "manifests" || paimonPage.page === "manifest") {
      return "manifests";
    }
  }
  const icebergPage = icebergRoutePage(route.file);
  if (icebergPage) {
    if (icebergPage.page === "schema") return "schema";
    if (icebergPage.page === "bound-snapshot") return "snapshot";
    if (
      icebergPage.page === "manifest-occurrences"
      || icebergPage.page === "manifest-artifacts"
      || icebergPage.page === "manifest-occurrence"
      || icebergPage.page === "manifest"
      || icebergPage.page === "manifest-entry"
    ) return "manifests";
    if (icebergPage.page === "file-identity" && icebergPage.within) {
      const nested = addressedParquetPage(route);
      if (nested?.page === "schema" || nested?.page === "schema-field") return "schema";
      if (nested?.page === "row-groups" || nested?.page === "row-group") return "row-groups";
      if (nested) return "columns";
    }
    return "overview";
  }
  const filePage = addressedParquetPage(route);
  if (!filePage) return "overview";
  switch (filePage.page) {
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
    case "page-stored-payload":
      return "columns";
  }
}

function selectedRowGroupFromRoute(route: InspectionRoute): number | null {
  if (route.root !== "file") return null;
  const filePage = addressedParquetPage(route);
  if (
    filePage
    && (filePage.page === "row-group"
      || filePage.page === "column-chunk"
      || filePage.page === "page"
      || filePage.page === "page-stored-payload")
  ) {
    return filePage.rowGroup;
  }
  return null;
}

function selectedColumnFromRoute(
  session: InspectionSessionState,
  route: InspectionRoute,
): ColumnChunk | null {
  if (route.root !== "file") return null;
  const filePage = addressedParquetPage(route);
  if (
    !filePage
    || (filePage.page !== "column-chunk"
      && filePage.page !== "page"
      && filePage.page !== "page-stored-payload")
  ) {
    return null;
  }
  if (
    session.metadata.parquetSubjectKey !== addressedParquetSubjectKey(route)
  ) return null;
  return session.metadata.columnChunks[filePage.rowGroup]?.items.find(
    (column) => column.ordinal === filePage.column,
  ) ?? null;
}

const EMPTY_SESSION_ID_SET: ReadonlySet<string> = new Set();
