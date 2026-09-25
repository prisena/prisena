import { getSessionState, getTabState } from "./workspaceState";
export { getSessionState, getTabState } from "./workspaceState";
import { bundledFormatFrontendModule, type FormatCapabilities } from "../formats/frontend";
import type { LegacyFormatFrontendModule } from "../formats/frontend/legacySessionIO";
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
  QueryResult,
  RetainedRun,
  SectionKey,
  TargetKind,
  WorkspaceEntryBinding,
  WorkspaceEntryCollectionBinding,
  WorkspacePaneBinding,
  WorkspaceRootBinding,
  WorkspaceTabBinding
} from "../types";
import { workspacePaneIds } from "./editorWindowState";
import {
  addressedParquetPage,
  addressedParquetSubjectKey,
  icebergRoutePage,
  inspectionRouteKey,
  paimonRoutePage
} from "./inspectionRoute";
import { getLeafPaneIds } from "./layoutTree";
import { readFilePageDetail, readFilePreview, readFileQuickLookUi } from "./pluginFileSlot";
import { projectParquetLevels, readSessionQuickLook, readSessionStructure } from "./pluginSessionSlot";
import { isPluginRunSnapshot } from "./pluginRunSlot";
import {
  createEmptyWorkspaceEntryCollection,
  isSessionTab,
  tabSessionId,
  workspaceCollectionKey,
  type GenerationTabState,
  type InspectionMetadataRequest,
  type InspectionSessionBusy,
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
  data: InspectorData;
  runSnapshot: RetainedRun | null;
  runPages: readonly string[] | null;
  producer: InspectionSessionBinding["producer"];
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
  formatCapabilities?: FormatCapabilities,
): ProjectedInspectionSession | null {
  const tab = state.tabs[tabId];
  if (!tab || !isSessionTab(tab)) return null;
  const session = state.sessions[tab.sessionId];
  if (!session) return null;
  const structure = readSessionStructure(session);
  const selectedRowGroup = selectedRowGroupFromRoute(tab.route);
  const selectedColumn = selectedColumnFromRoute(session, tab.route);
  const preview = tab.kind === "file" ? readFilePreview(tab) : null;
  const pageDetail = tab.kind === "file" ? readFilePageDetail(tab) : null;
  const quickLookUi = tab.kind === "file" ? readFileQuickLookUi(tab) : {
    expanded: tab.quickLookExpanded,
    hoverKey: tab.quickLookHover,
    rowFilter: tab.quickLookRowFilter,
  };
  const query = tab.kind === "run" && !isPluginRunSnapshot(tab.run) ? tab.run : null;
  const outlineSubjectKey = session.overview.targetKind === "parquetFile"
    ? "session"
    : session.overview.targetKind === "paimonTable"
      ? addressedParquetSubjectKey(tab.route)
      : null;
  const pendingOutlinePage = structure.pendingOutlinePage;
  const outline = outlineSubjectKey !== null
    && structure.metadata.parquetSubjectKey === outlineSubjectKey
      ? {
        pages: structure.metadata.outlinePages,
        pendingColumn: structure.pendingOutlineColumn?.subjectKey === outlineSubjectKey
          ? {
              rowGroup: structure.pendingOutlineColumn.rowGroup,
              offset: structure.pendingOutlineColumn.offset,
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
  const quickLook = readSessionQuickLook(session);
  let data: InspectorData;
  const scoped = session.overview.worker && formatCapabilities
    ? formatCapabilities.forProvider(session.overview.worker) : formatCapabilities;
  const module = scoped?.frontendModule(session.overview.targetKind)
    ?? bundledFormatFrontendModule(session.overview.targetKind, session.overview.worker);
  const projection = {
    overview: session.overview,
    quickLook,
    preview,
    pageDetail,
    query,
  };
  const moduleData = module.descriptor.pluginId !== undefined
    ? module.projectData?.({ ...projection, parquet: projectParquetLevels(structure.metadata) })
    : (module as LegacyFormatFrontendModule).projectLegacyData?.({
        ...projection, session, route: tab.route, metadata: structure.metadata,
      });
  if (!moduleData) {
    throw new Error(`Selected ${session.overview.targetKind} frontend has no Session data projector`);
  }
  data = moduleData;
  return {
    tab: projectInspectionTab(tab, session),
    route: tab.route,
    data,
    runSnapshot: tab.kind === "run" ? tab.run : null,
    runPages: tab.kind === "run" ? tab.offeredRunPageKeys : null,
    producer: tab.kind === "run" ? tab.producer : session.overview.worker,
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
      quickLookExpanded: quickLookUi.expanded as string[],
      quickLookHover: quickLookUi.hoverKey,
      quickLookRowFilter: quickLookUi.rowFilter as Record<string, string>,
    },
  };
}

export function projectPaneState(
  state: InspectorWorkspaceState,
  paneId: PaneId,
  formatCapabilities?: FormatCapabilities,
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
      ? projectSessionState(state, pane.activeTabId, formatCapabilities)
      : null,
    activeGeneration: activeTab?.kind === "generation"
      ? projectGenerationTab(activeTab)
      : null,
  };
}

export function projectWorkspacePanes(
  state: InspectorWorkspaceState,
  formatCapabilities?: FormatCapabilities,
): ProjectedWorkspacePane[] {
  return getLeafPaneIds(state.layout)
    .map((paneId) => projectPaneState(state, paneId, formatCapabilities))
    .filter((pane): pane is ProjectedWorkspacePane => Boolean(pane));
}

export function projectWorkspacePaneBindings(
  state: InspectorWorkspaceState,
  actionsForTab: (
    sessionId: string,
    tabId: string,
    targetKind: TargetKind,
  ) => InspectorActions,
  formatCapabilities?: FormatCapabilities,
): WorkspacePaneBinding[] {
  return projectWorkspacePanes(state, formatCapabilities).map((pane) => ({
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
  const structure = readSessionStructure(session);
  // Outline uses an independent request lane. It must disable conflicting
  // Session actions without replacing the ready Editor Route with a loader.
  if (
    structure.pendingOutlineColumn
    || structure.pendingOutlinePage
    || Object.keys(session.paimonOutlineStructure.pending).length > 0
  ) {
    return "outline-pages";
  }
  return tab.kind === "file" && readFilePreview(tab)?.loading ? "preview" : null;
}

function routeMetadataBusy(
  session: InspectionSessionState,
  route: InspectionRoute,
): InspectionSessionBusy {
  const structure = readSessionStructure(session);
  const request = structure.pendingMetadata;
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
        const initialWindowMissing = structure.metadata.parquetSubjectKey
            !== request.subjectKey
          || structure.metadata.rowGroups.length === 0;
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
  const structure = session ? readSessionStructure(session) : null;
  if (
    structure?.pendingMetadata
    || structure?.pendingOutlineColumn
    || structure?.pendingOutlinePage
    || Object.keys(session?.paimonOutlineStructure.pending ?? {}).length > 0
    || session?.closeRequest
  ) return true;
  return Object.values(state.tabs).some(
    (tab) => tab.kind === "file"
      && tab.sessionId === sessionId
      && (readFilePreview(tab)?.loading || readFilePageDetail(tab)?.loading),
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
        // A Run Tab is immutable delivered evidence. A later Query failure or
        // cancellation belongs to the Session's File Tab, not this Run.
        hasError: false,
        closing,
        tabId: tab.id,
        kind: "run",
        route: tab.route,
        runId: tab.run.runId,
        producer: tab.producer,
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
  const { metadata } = readSessionStructure(session);
  if (
    metadata.parquetSubjectKey !== addressedParquetSubjectKey(route)
  ) return null;
  return metadata.columnChunks[filePage.rowGroup]?.items.find(
    (column) => column.ordinal === filePage.column,
  ) ?? null;
}

const EMPTY_SESSION_ID_SET: ReadonlySet<string> = new Set();
