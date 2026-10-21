import { getSessionState, getTabState } from "./workspaceState";
export { getSessionState, getTabState } from "./workspaceState";
import type {
  DocumentPreviewSlot,
  DocumentRowsState,
  DocumentSessionView,
  GenerationTabBinding,
  InspectionRoute,
  InspectionSessionBinding,
  InspectionSessionReference,
  InspectionTabBinding,
  PaneId,
  QueryRun,
  QueryRunExecution,
  RunAddresses,
  RunEvidence,
  RunTabCloseCandidate,
  SessionActions,
  SessionBusy,
  SessionQueryState,
  SessionUiState,
  WorkspaceEntryBinding,
  WorkspaceEntryCollectionBinding,
  WorkspacePaneBinding,
  WorkspaceRootBinding,
  WorkspaceTabBinding,
} from "../types";
import { workspacePaneIds } from "./editorWindowState";
import { documentPageIdOfRoute } from "../formats/frontend/documentModel";
import { documentHasPendingReads, EMPTY_TAB_ROWS, type DocumentSessionState } from "./documentState";
import { getLeafPaneIds } from "./layoutTree";
import { offeredRunAddresses } from "./runPages";
import { runStateIsPending } from "./runRecords";
import { canBulkCloseRunTab } from "./runTabActions";
import {
  createEmptyWorkspaceEntryCollection,
  isSessionTab,
  sessionIsLive,
  tabSessionId,
  workspaceCollectionKey,
  type GenerationTabState,
  type InspectionSessionState,
  type InspectionSessionTabState,
  type InspectionTabState,
  type InspectorPaneState,
  type InspectorWorkspaceState,
  type SessionOpenPlacement,
  type WorkspaceRootState,
} from "./workspaceState";

export interface ProjectedInspectionSession {
  tab: InspectionTabBinding;
  route: InspectionRoute;
  document: DocumentSessionView;
  runSnapshot: QueryRun | null;
  runEvidence: RunEvidence | null;
  runExecution: QueryRunExecution | null;
  runAddresses: RunAddresses | null;
  producer: InspectionSessionBinding["producer"];
  query: SessionQueryState;
  ui: SessionUiState;
}

export interface ProjectedWorkspacePane {
  id: PaneId;
  tabs: WorkspaceTabBinding[];
  activeTabId: string | null;
  activeSession: ProjectedInspectionSession | null;
  activeGeneration: GenerationTabBinding | null;
}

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

/**
 * A live Session of this exact Revision that only Run Tabs still reference:
 * an ordinary Explorer open gives it its File Tab back (ADR-0180 decision 4).
 */
export function findRunOnlyActivationSession(
  state: InspectorWorkspaceState,
  sessionIds: readonly string[],
  sourceRevision: string,
): string | null {
  for (const sessionId of sessionIds) {
    const session = state.sessions[sessionId];
    if (!session || session.closeRequest || !sessionIsLive(session)
      || session.overview.sourceRevision !== sourceRevision) continue;
    const tabs = Object.values(state.tabs).filter((tab) => tabSessionId(tab) === sessionId);
    if (tabs.length > 0 && tabs.every((tab) => tab.kind === "run")) return sessionId;
  }
  return null;
}

export function getPaneState(
  state: InspectorWorkspaceState,
  paneId: PaneId,
): InspectorPaneState | null {
  return state.panes[paneId] ?? null;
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

const sessionTabCounts = new WeakMap<InspectorWorkspaceState["tabs"], ReadonlyMap<string, number>>();

export function sessionTabReferenceCount(
  state: InspectorWorkspaceState,
  sessionId: string,
): number {
  let counts = sessionTabCounts.get(state.tabs);
  if (!counts) {
    const next = new Map<string, number>();
    for (const tab of Object.values(state.tabs)) {
      const id = tabSessionId(tab);
      if (id !== null) next.set(id, (next.get(id) ?? 0) + 1);
    }
    // Reducer-owned Tab maps are immutable. Moves reuse this count; adding,
    // replacing or closing a Tab supplies a new map and cannot reuse stale counts.
    counts = next;
    sessionTabCounts.set(state.tabs, counts);
  }
  return counts.get(sessionId) ?? 0;
}

/**
 * The Session whose editor a Tab's Edit SQL and Use this SQL reach: its own,
 * or after Reopen the Session that replaced it (ADR-0180 decision 7).
 */
export function editorSessionFor(state: InspectorWorkspaceState, sessionId: string): string | null {
  let current = state.sessions[sessionId];
  const seen = new Set<string>();
  while (current && current.successorSessionId !== null && !seen.has(current.id)) {
    seen.add(current.id);
    const successor = state.sessions[current.successorSessionId];
    if (!successor || successor.closeRequest) break;
    current = successor;
  }
  return current && !current.closeRequest ? current.id : null;
}

export function getActiveSessionState(
  state: InspectorWorkspaceState,
): InspectionSessionState | null {
  const pane = state.panes[state.activePaneId];
  const sessionId = tabSessionId(pane?.activeTabId ? state.tabs[pane.activeTabId] : null);
  return sessionId ? state.sessions[sessionId] ?? null : null;
}

const documentViews = new WeakMap<
  InspectionSessionState["overview"],
  WeakMap<DocumentSessionState, WeakMap<Readonly<Record<string, DocumentRowsState>>, Map<DocumentPreviewSlot | null, DocumentSessionView>>>
>();

/**
 * One stable view per overview, Session document, Tab rows and Preview slot,
 * so an unchanged Session projects the identical object and the Workbench's
 * memo holds.
 */
function documentView(
  session: InspectionSessionState,
  rows: Readonly<Record<string, DocumentRowsState>>,
  preview: DocumentPreviewSlot | null,
): DocumentSessionView {
  let byDocument = documentViews.get(session.overview);
  if (!byDocument) documentViews.set(session.overview, byDocument = new WeakMap());
  let byRows = byDocument.get(session.document);
  if (!byRows) byDocument.set(session.document, byRows = new WeakMap());
  let byPreview = byRows.get(rows);
  if (!byPreview) byRows.set(rows, byPreview = new Map());
  let view = byPreview.get(preview);
  if (!view) {
    view = Object.freeze({
      overview: session.overview,
      pages: session.document.pages,
      descriptors: session.document.descriptors,
      outline: session.document.outline,
      rows,
      preview,
    });
    // Only the current Preview slot is ever read again.
    byPreview.clear();
    byPreview.set(preview, view);
  }
  return view;
}

export function projectSessionState(
  state: InspectorWorkspaceState,
  tabId: string,
): ProjectedInspectionSession | null {
  const tab = state.tabs[tabId];
  if (!tab || !isSessionTab(tab)) return null;
  const session = state.sessions[tab.sessionId];
  if (!session) return null;
  const document = tab.kind === "file"
    ? documentView(session, tab.rows, tab.preview)
    : documentView(session, EMPTY_TAB_ROWS, null);
  return {
    tab: projectInspectionTab(tab, session, tabCloseHeld(state, tab)),
    route: tab.route,
    document,
    runSnapshot: tab.kind === "run" ? tab.run : null,
    runEvidence: tab.kind === "run" ? tab.evidence : null,
    runExecution: tab.kind === "run" ? tab.execution : null,
    runAddresses: tab.kind === "run" ? offeredRunAddresses(tab.run, tab.evidence) : null,
    producer: tab.kind === "run" ? tab.producer : session.overview.worker,
    query: projectSessionQuery(state, session),
    ui: {
      // A Run page compares its SQL with the editor its Use this SQL reaches.
      queryDraft: tab.kind === "run"
        ? state.sessions[editorSessionFor(state, session.id) ?? session.id]?.queryDraft ?? session.queryDraft
        : session.queryDraft,
      busy: inspectionSessionBusy(state, tabId),
      error: session.error,
      errorCategory: session.errorCategory,
    },
  };
}

const sessionQueries = new WeakMap<InspectionSessionState["runs"], Map<string, SessionQueryState>>();

/**
 * One stable view of a Session's Query per records list and editor state, so
 * an unchanged Session projects the identical object.
 */
export function projectSessionQuery(state: InspectorWorkspaceState, session: InspectionSessionState): SessionQueryState {
  let byState = sessionQueries.get(session.runs);
  if (!byState) sessionQueries.set(session.runs, byState = new Map());
  const submitting = session.inFlight !== null && session.inFlight.runId === null;
  const cancelRequested = session.inFlight !== null && session.inFlight.runId !== null
    && session.inFlight.cancelRequested === true;
  // Count references once for this projection, even while a new Query runs
  // beside many ended Runs. A per-Run live guard would repeat this scan.
  const sessionCloseHeld = state.runningSessionIds.includes(session.id) && sessionTabReferenceCount(state, session.id) <= 1;
  const closing = session.closeRequest !== null;
  const openTabs = session.runs.flatMap((run) => {
    const tab = run.tabId === null ? undefined : state.tabs[run.tabId];
    // As `tabCloseHeld`: a pending Run's own Tab never waits on its Session.
    return tab?.kind === "run" && tab.sessionId === session.id
      ? [{ tab, closeHeld: sessionCloseHeld && !runStateIsPending(tab.execution.state) }] : [];
  });
  const key = `${session.runtimeMetrics}:${submitting}:${cancelRequested}:${closing}:${openTabs.map(({ tab, closeHeld }) => (
    `${tab.id}/${tab.execution.state}/${tab.pinned}/${closeHeld}`
  )).join(",")}`;
  const cached = byState.get(key);
  if (cached && cached.refusal === session.refusal && cached.currentRun === session.currentRun) return cached;
  const openRunTabs: readonly RunTabCloseCandidate[] = Object.freeze(openTabs.map(({ tab, closeHeld }) => Object.freeze({
    kind: "run" as const,
    tabId: tab.id,
    sessionId: session.id,
    displayOrdinal: tab.execution.displayOrdinal,
    pinned: tab.pinned,
    closing,
    closeHeld,
    execution: Object.freeze({ state: tab.execution.state }),
  })));
  const view: SessionQueryState = Object.freeze({
    runtimeMetrics: session.runtimeMetrics,
    submitting,
    cancelRequested,
    refusal: session.refusal,
    currentRun: session.currentRun,
    runs: session.runs,
    openRunTabs,
  });
  // Pinning or a Session close changes what a batch may close without
  // replacing the Run Records. Keep the latest projection only, rather than
  // every historical one.
  byState.clear();
  byState.set(key, view);
  return view;
}

/**
 * Whether closing a Session's Tab has to wait: it is the Session's last Tab
 * while the Session's Query still settles, and the native close waits for it.
 * A queued or running Run's own Tab never waits here: its Close asks, then
 * cancels the Run and waits for it to settle (ADR-0180 decision 6).
 */
function tabCloseHeld(state: InspectorWorkspaceState, tab: InspectionSessionTabState): boolean {
  if (tab.kind === "run" && runStateIsPending(tab.execution.state)) return false;
  return state.runningSessionIds.includes(tab.sessionId) && sessionTabReferenceCount(state, tab.sessionId) <= 1;
}

/** Recheck a menu's Run Tab snapshot against the owner's current state before closing it. */
export function runTabCanBulkClose(state: InspectorWorkspaceState, tabId: string): boolean {
  const tab = state.tabs[tabId];
  if (tab?.kind !== "run") return false;
  const session = state.sessions[tab.sessionId];
  return session !== undefined && canBulkCloseRunTab({
    pinned: tab.pinned,
    execution: tab.execution,
    closing: session.closeRequest !== null,
    closeHeld: tabCloseHeld(state, tab),
  });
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
      return session ? [projectInspectionTab(tab, session, tabCloseHeld(state, tab))] : [];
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
  actionsForTab: (sessionId: string, tabId: string) => SessionActions,
): WorkspacePaneBinding[] {
  return projectWorkspacePanes(state).map((pane) => ({
    ...pane,
    activeSession: pane.activeSession
      ? {
          ...pane.activeSession,
          actions: actionsForTab(pane.activeSession.tab.sessionId, pane.activeSession.tab.tabId),
        } satisfies InspectionSessionBinding
      : null,
  }));
}

export function workspaceBusy(state: InspectorWorkspaceState): SessionBusy {
  if (state.rootSelectionInFlight) return "opening";
  const pane = state.panes[state.activePaneId];
  return pane?.activeTabId
    ? inspectionSessionBusy(state, pane.activeTabId)
    : null;
}

/**
 * The one native activity a Tab waits on: its Query, the projection of the
 * page its route shows, its Preview or inline rows, or an Outline listing.
 */
export function inspectionSessionBusy(
  state: InspectorWorkspaceState,
  tabId: string,
): SessionBusy {
  const tab = state.tabs[tabId];
  if (!tab || !isSessionTab(tab)) return null;
  if (state.runningSessionIds.includes(tab.sessionId)) return "query";
  const session = state.sessions[tab.sessionId];
  if (!session) return null;
  if (tab.kind === "file") {
    if (tab.route.root === "file") {
      const pageId = documentPageIdOfRoute(tab.route.file, session.overview, session.document.descriptors);
      if (pageId !== null && session.document.pages[pageId]?.status === "loading") return "page";
    }
    if (tab.preview?.rows.loading) return "preview";
    if (Object.values(tab.rows).some((rows) => rows.loading)) return "rows";
  }
  return Object.values(session.document.outline).some((children) => children.status === "loading")
    ? "outline" : null;
}

/** Whether a Session waits on any native read or close; Query then waits. */
export function sessionHasPendingActivity(
  state: InspectorWorkspaceState,
  sessionId: string,
): boolean {
  if (state.runningSessionIds.includes(sessionId)) return true;
  const session = state.sessions[sessionId];
  if (!session || session.closeRequest || documentHasPendingReads(session.document)) return true;
  return Object.values(state.tabs).some(
    (tab) => tab.kind === "file"
      && tab.sessionId === sessionId
      && (tab.preview?.rows.loading === true || Object.values(tab.rows).some((rows) => rows.loading)),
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
  closeHeld = false,
): InspectionTabBinding {
  const reference = projectInspectionSessionReference(session);
  const closing = session.closeRequest !== null;
  return tab.kind === "file"
    ? {
        ...reference,
        // A refused submission is the editor's own error; a Run's failure is
        // its Run Tab's.
        hasError: session.error !== null || session.refusal !== null,
        closing,
        tabId: tab.id,
        kind: "file",
        route: tab.route,
        producer: session.worker ?? session.overview.worker ?? null,
        closeHeld,
      }
    : {
        ...reference,
        // Each Run Tab states its own Run's outcome, never another's.
        hasError: tab.execution.state === "failed",
        closing,
        tabId: tab.id,
        kind: "run",
        route: tab.route,
        runId: tab.execution.runId,
        displayOrdinal: tab.execution.displayOrdinal,
        pinned: tab.pinned,
        ...(tab.profileDisclosure ? { profileDisclosure: tab.profileDisclosure } : {}),
        ...(tab.evidenceViews ? { evidenceViews: tab.evidenceViews } : {}),
        execution: tab.execution,
        producer: tab.producer,
        closeHeld,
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

const EMPTY_SESSION_ID_SET: ReadonlySet<string> = new Set();
