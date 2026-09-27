import { useMemo, useRef, type RefObject } from "react";
import { inspectorApi } from "../api";
import {
  enabledPluginPerformanceContext,
  observePluginPerformance,
  pluginPerformanceNow,
} from "../api/pluginPerformance";
import { pluginRenderPerformance } from "../api/pluginRenderPerformance";
import { quickLookKey } from "../api/quickLookDecode";
import {
  FormatFrontendError,
  formatFunctionId,
  type FormatCapabilities,
  type FormatNativeActionProjection,
  type FormatSessionIOContribution,
  type ScopedSessionIORuntime,
} from "../formats/frontend";
import type { ParquetSessionIO } from "../formats/frontend/parquetSessionIO";
import { errorMessage } from "../shared/errors";
import type {
  InspectionPreviewScope,
  InspectionRoute,
  QuickLookRequest,
  TargetKind,
  WorkerPresentationBinding,
} from "../types";
import { INLINE_PREVIEW_PAGE_SIZE } from "./inspectionPaging";
import { inspectionRouteKey } from "./inspectionRoute";
import { createMetadataRequestCoordinator } from "./metadataRequestCoordinator";
import {
  inspectionPreviewScopeKey,
  inspectionPreviewScopeKeyForRoute,
} from "./previewScope";
import type { WorkspaceDispatch } from "./useWorkspaceReducer";
import {
  getSessionState,
  getTabState,
  sessionTabRoute,
} from "./workspaceSelectors";
import { sessionIsLive, type InspectorWorkspaceState } from "./workspaceState";
import { WorkbenchPluginLifetimes } from "./pluginLifetimeScope";
import { readFilePageDetail, readFilePreview } from "./pluginFileSlot";
import { readSessionQuickLook, readSessionStructure } from "./pluginSessionSlot";
import { createParquetActionPublisher } from "./parquetActionPublisher";
import { createDocumentEvidencePublisher } from "./documentEvidencePublisher";

/** The levels of a producer whose plugin contributes no structural reader. */
const EMPTY_PARQUET_SESSION_IO: ParquetSessionIO = Object.freeze({
  loadRowGroupPage: async () => {},
  loadColumnChunkPage: async () => {},
  loadParquetPagePage: async () => {},
  loadParquetPageDetail: async () => {},
  ensureRouteData: async () => {},
  initializeSession: async () => {},
});

/** A plugin's Session I/O carries the level loaders only when it reads structure. */
function isParquetSessionIO(io: FormatSessionIOContribution): io is ParquetSessionIO {
  return "loadRowGroupPage" in io
    && "loadColumnChunkPage" in io
    && "loadParquetPagePage" in io
    && "loadParquetPageDetail" in io;
}

function metadataRequestKey(
  ...parts: readonly (string | number | undefined)[]
): string {
  return JSON.stringify(parts.map((part) => part ?? null));
}

function inspectionRouteIsOpen(
  state: InspectorWorkspaceState,
  sessionId: string,
  route: InspectionRoute,
): boolean {
  const routeKey = inspectionRouteKey(route);
  return Object.values(state.tabs).some(
    (tab) => tab.kind === "file"
      && tab.sessionId === sessionId
      && inspectionRouteKey(tab.route) === routeKey,
  );
}

interface InspectionSessionIOSequences {
  metadata: number;
  preview: number;
  pageDetail: number;
}

interface InspectionSessionIODependencies {
  readonly workspaceRef: RefObject<InspectorWorkspaceState>;
  readonly dispatch: WorkspaceDispatch;
  readonly formatFunctions: FormatCapabilities;
  readonly lifetimes?: WorkbenchPluginLifetimes;
  readonly metadataRequests?: ReturnType<typeof createMetadataRequestCoordinator>;
  readonly sequences?: InspectionSessionIOSequences;
}

interface InspectionSessionIOCallbackDependencies {
  readonly workspaceRef: RefObject<InspectorWorkspaceState>;
  readonly dispatch: WorkspaceDispatch;
  /** Bound to the Session's producer whenever it has one; never a default plugin. */
  readonly formatFunctions: FormatCapabilities;
  readonly lifetimes: WorkbenchPluginLifetimes;
  readonly metadataRequests: ReturnType<typeof createMetadataRequestCoordinator>;
  readonly sequences: InspectionSessionIOSequences;
  readonly producer: WorkerPresentationBinding | null;
  readonly sessionId: string;
  /** The Session's own target; its producer's module presents and reads it. */
  readonly targetKind: TargetKind;
}

function requireSelectedFormatFunction(
  formatFunctions: FormatCapabilities,
  functionId: Parameters<FormatCapabilities["requireRequestable"]>[0],
): boolean {
  try {
    formatFunctions.requireRequestable(functionId);
    return true;
  } catch (error) {
    // Package selection is an expected negative admission result. Invalid
    // manifests, owner drift and malformed projections remain programmer or
    // bootstrap errors and must reach the caller instead of looking like an
    // unavailable source.
    if (error instanceof FormatFrontendError && error.code === "functionUnavailable") {
      return false;
    }
    throw error;
  }
}

function requireProjectedFormatAction(
  formatFunctions: FormatCapabilities,
  projection: FormatNativeActionProjection,
): boolean {
  return projection.kind === "function"
    && requireSelectedFormatFunction(formatFunctions, projection.functionId);
}

function requireProjectedFormatRoute(
  formatFunctions: FormatCapabilities,
  route: InspectionRoute,
): boolean {
  if (route.root !== "file") return true;
  return requireSelectedFormatFunction(
    formatFunctions,
    formatFunctions.projectRoute(route.file).required.functionId,
  );
}

/**
 * Builds the Session I/O adapter without requiring a React renderer. Keeping
 * the hooks wrapper below this seam lets lifecycle tests count native calls at
 * the actual admission boundary rather than only exercising reducer actions.
 */
export function createInspectionSessionIO({
  workspaceRef,
  dispatch,
  formatFunctions,
  lifetimes,
  metadataRequests = createMetadataRequestCoordinator(),
  sequences = { metadata: 0, preview: 0, pageDetail: 0 },
}: InspectionSessionIODependencies) {
  const dependencies = {
    workspaceRef, dispatch, metadataRequests, sequences,
    lifetimes: lifetimes ?? new WorkbenchPluginLifetimes(() => workspaceRef.current),
  };
  type Callbacks = ReturnType<typeof createInspectionSessionIOCallbacks>;
  const bySession = new Map<string, { binding: string; callbacks: Callbacks }>();

  /**
   * One set of callbacks per live Session and producer epoch. A request that
   * is already in flight keeps the callbacks it selected; a Session that no
   * longer exists has nothing to read.
   */
  function forSession(sessionId: string): Callbacks | null {
    const owner = getSessionState(workspaceRef.current, sessionId);
    if (!owner) return null;
    for (const id of bySession.keys()) {
      if (!workspaceRef.current.sessions[id]) bySession.delete(id);
    }
    const producer = owner.overview.worker ?? null;
    const binding = JSON.stringify([producer?.workerGroupId,
      producer?.entryReference, producer?.epochReference]);
    const held = bySession.get(sessionId);
    if (held?.binding === binding) return held.callbacks;
    const callbacks = createInspectionSessionIOCallbacks({
      ...dependencies,
      formatFunctions: producer ? formatFunctions.forProvider(producer) : formatFunctions,
      producer,
      sessionId,
      targetKind: owner.overview.targetKind,
    });
    bySession.set(sessionId, { binding, callbacks });
    return callbacks;
  }

  function bind<Args extends unknown[]>(
    select: (scoped: Callbacks) => (sessionId: string, ...args: Args) => Promise<void>,
  ): (sessionId: string, ...args: Args) => Promise<void> {
    return (sessionId, ...args) => {
      const scoped = forSession(sessionId);
      return scoped ? select(scoped)(sessionId, ...args) : Promise.resolve();
    };
  }

  return {
    loadRowGroupPage: bind((scoped) => scoped.loadRowGroupPage),
    loadColumnChunkPage: bind((scoped) => scoped.loadColumnChunkPage),
    loadParquetPagePage: bind((scoped) => scoped.loadParquetPagePage),
    loadParquetPageDetail: bind((scoped) => scoped.loadParquetPageDetail),
    loadPreview: bind((scoped) => scoped.loadPreview),
    ensureRouteData: bind((scoped) => scoped.ensureRouteData),
    loadQuickLook: bind((scoped) => scoped.loadQuickLook),
    initializeSession: bind((scoped) => scoped.initializeSession),
    loadDocumentPage: bind((scoped) => scoped.loadDocumentPage),
    loadDocumentRows: bind((scoped) => scoped.loadDocumentRows),
  } satisfies Callbacks;
}

export function useInspectionSessionIO({
  workspaceRef,
  dispatch,
  formatFunctions,
  lifetimes,
}: {
  workspaceRef: RefObject<InspectorWorkspaceState>;
  dispatch: WorkspaceDispatch;
  formatFunctions: FormatCapabilities;
  lifetimes: WorkbenchPluginLifetimes;
}) {
  const sequencesRef = useRef<InspectionSessionIOSequences>({
    metadata: 0,
    preview: 0,
    pageDetail: 0,
  });
  const metadataRequestsRef = useRef(createMetadataRequestCoordinator());

  return useMemo(() => createInspectionSessionIO({
    workspaceRef,
    dispatch,
    formatFunctions,
    lifetimes,
    metadataRequests: metadataRequestsRef.current,
    sequences: sequencesRef.current,
  }), [dispatch, formatFunctions, lifetimes, workspaceRef]);
}

/** The Session I/O of one Session, bound to the producer it had when selected. */
function createInspectionSessionIOCallbacks({
  workspaceRef,
  dispatch,
  formatFunctions,
  lifetimes,
  metadataRequests,
  sequences,
  producer,
  sessionId: scopedSessionId,
  targetKind,
}: InspectionSessionIOCallbackDependencies) {
  /** The Session producer's own compiled module presents and reads this Session. */
  const sessionModule = formatFunctions.frontendModule(targetKind);
  const quickLookFunction = formatFunctionId(sessionModule.descriptor.formatId, "quick-look");
  /**
   * One bounded, zero-I/O Quick Look Account for one subject (ADR-0087).
   *
   * Idempotent per key for the Session's whole life, not per Route: the
   * account is a projection of what this Session already retained, so once it
   * has landed there is nothing a second call could learn. A failed one is
   * asked again, because a failure is the one state a reader can act on by
   * coming back.
   */
  const loadQuickLook = (sessionId: string, request: QuickLookRequest) => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (!session || !sessionIsLive(session)) return Promise.resolve();
    if (quickLookFunction === null || !requireSelectedFormatFunction(formatFunctions, quickLookFunction)) {
      return Promise.resolve();
    }
    const targetRevision = session.overview.sourceRevision;
    const key = quickLookKey(request);
    const held = readSessionQuickLook(session)[key];
    if (held && (held.loading || held.data !== null)) return Promise.resolve();
    // A lane per key rather than per Session: the un-elided account is a second
    // account under its own key, and it must not displace the folded one the
    // reader is looking at while it loads.
    return metadataRequests.run(
      `${sessionId}:quick-look:${key}`,
      metadataRequestKey("quickLook", sessionId, targetRevision, key),
      () => {
        const current = getSessionState(workspaceRef.current, sessionId);
        const pending = current ? readSessionQuickLook(current)[key] : null;
        return pending?.loading === true;
      },
      async () => {
        sequences.metadata += 1;
        const requestId = `quick-look-${sequences.metadata}`;
        if (!dispatch({
          type: "quick-look/started",
          sessionId,
          targetRevision,
          key,
          requestId,
          request,
        })) return;
        try {
          const account = await inspectorApi.getQuickLookAccount(sessionId, request);
          dispatch({
            type: "quick-look/loaded",
            sessionId,
            targetRevision,
            key,
            requestId,
            account,
          });
        } catch (error) {
          dispatch({
            type: "quick-look/failed",
            sessionId,
            targetRevision,
            key,
            requestId,
            error: errorMessage(error),
          });
        }
      },
    );
  };

  /**
   * The picture the page this Route opens will draw, asked for by the Route
   * rather than by the card.
   *
   * Always the `folded` account: it is the whole layer in the form that fits a
   * page, and the un-elided one is the reader's own ask (ADR-0087, Phase 7). A
   * Route that fetched both would spend a projection on a picture nobody asked
   * to see.
   *
   * A card that fetched its own account would fetch it again on every mount,
   * and the Account Grid mounts a page whenever a Tab becomes active. The
   * subject comes from the producer's own module so the key requested here is
   * character-for-character the key the page looks up.
   */
  const ensureQuickLook = async (sessionId: string, route: InspectionRoute) => {
    if (route.root !== "file") return;
    const projected = formatFunctions.frontendModule(route.file.kind)
      .projectQuickLook?.(route.file, formatFunctions);
    if (!projected || !requireProjectedFormatAction(formatFunctions, projected.action)) return;
    if (projected.request) await loadQuickLook(sessionId, projected.request);
  };

  const scopedParquetSession = (sessionId: string) => {
    if (sessionId !== scopedSessionId) return null;
    const session = getSessionState(workspaceRef.current, sessionId);
    if (!session || !sessionIsLive(session)) return null;
    const binding = session.worker ?? session.overview.worker;
    if (producer && (!binding
      || binding.workerGroupId !== producer.workerGroupId
      || binding.entryReference !== producer.entryReference
      || binding.epochReference !== producer.epochReference)) return null;
    return session;
  };
  /** A native read is admitted only for this Session and, for Detail, its own File Tab. */
  const parquetReadAllowed = (sessionId: string, tabId?: string): boolean => {
    if (!scopedParquetSession(sessionId)) return false;
    if (tabId === undefined) return true;
    const tab = getTabState(workspaceRef.current, tabId);
    return tab?.kind === "file" && tab.sessionId === sessionId;
  };
  const requireParquetRead = (sessionId: string, tabId?: string) => {
    if (!parquetReadAllowed(sessionId, tabId)) {
      throw new Error("Parquet native read scope expired");
    }
  };
  const parquetPublisher = createParquetActionPublisher({
    sessionId: scopedSessionId,
    producer,
    readWorkspace: () => workspaceRef.current,
    dispatch,
  });
  const documentPublisher = createDocumentEvidencePublisher({
    sessionId: scopedSessionId,
    producer,
    readWorkspace: () => workspaceRef.current,
    dispatch,
  });
  /** The producer's own slot, never another plugin's. */
  const ownSlot = (slot: { readonly providerId: string; readonly value: unknown } | null | undefined) => (
    slot && (producer === null || slot.providerId === producer.workerGroupId) ? slot.value : null
  );
  const parquetScopedRuntime = Object.freeze({
    readSession: (sessionId) => {
      const session = scopedParquetSession(sessionId);
      if (!session) return null;
      const structure = readSessionStructure(session);
      return {
        overview: session.overview,
        metadata: {
          parquetSubjectKey: structure.metadata.parquetSubjectKey,
          rowGroups: structure.metadata.rowGroups,
          columnChunks: structure.metadata.columnChunks,
          pages: structure.metadata.pages,
        },
        pendingMetadata: structure.pendingMetadata,
        pendingOutlineColumn: structure.pendingOutlineColumn,
        pendingOutlinePage: structure.pendingOutlinePage,
      };
    },
    readFileTab: (sessionId, tabId) => {
      if (!scopedParquetSession(sessionId)) return null;
      const tab = getTabState(workspaceRef.current, tabId);
      if (tab?.kind !== "file" || tab.sessionId !== sessionId) return null;
      return { kind: tab.kind, sessionId: tab.sessionId,
        route: tab.route, pageDetail: readFilePageDetail(tab) };
    },
    publishParquet: parquetPublisher,
    readParquetRowGroups: (sessionId, offset, limit) => {
      requireParquetRead(sessionId);
      return inspectorApi.getRowGroups(sessionId, offset, limit);
    },
    readParquetColumnChunks: (sessionId, rowGroup, offset, limit) => {
      requireParquetRead(sessionId);
      return inspectorApi.getColumnChunks(sessionId, rowGroup, offset, limit);
    },
    readParquetPages: (sessionId, rowGroup, column, offset, limit) => {
      requireParquetRead(sessionId);
      return inspectorApi.getParquetPages(sessionId, rowGroup, column, offset, limit);
    },
    readParquetPageDetail: (sessionId, tabId, rowGroup, column, page) => {
      requireParquetRead(sessionId, tabId);
      return inspectorApi.getParquetPageDetail(sessionId, rowGroup, column, page);
    },
    formatFunctions,
    metadataRequests,
    nextMetadataRequestId: () => `metadata-${++sequences.metadata}`,
    nextDetailRequestId: () => `page-detail-${++sequences.pageDetail}`,
    acquireParquetSessionLease: (sessionId) => scopedSessionId === sessionId
      ? lifetimes.acquireSession(sessionId) : null,
    acquireParquetTabLease: (sessionId, tabId) => scopedSessionId === sessionId
      ? lifetimes.acquireTab(sessionId, tabId) : null,
    routeIsOpen: (sessionId, route) => scopedSessionId === sessionId
      && inspectionRouteIsOpen(workspaceRef.current, sessionId, route),
    ensureQuickLook: (sessionId, route) => scopedSessionId === sessionId
      ? ensureQuickLook(sessionId, route) : Promise.resolve(),
    readOverview: (sessionId) => scopedParquetSession(sessionId)?.overview ?? null,
    readPluginSession: (sessionId) => ownSlot(scopedParquetSession(sessionId)?.pluginSessionState),
    readPluginFile: (sessionId, tabId) => {
      if (!scopedParquetSession(sessionId)) return null;
      const tab = getTabState(workspaceRef.current, tabId);
      return tab?.kind === "file" && tab.sessionId === sessionId ? ownSlot(tab.pluginFileState) : null;
    },
    projectDocumentPage: (sessionId, operation) => {
      requireParquetRead(sessionId);
      return inspectorApi.projectDocumentPage(sessionId, operation);
    },
    readDocumentRows: (sessionId, tabId, operation, offset, limit) => {
      requireParquetRead(sessionId, tabId);
      return inspectorApi.readDocumentRows(sessionId, operation, offset, limit);
    },
    publishDocument: documentPublisher,
    nextDocumentRequestId: () => `document-${++sequences.metadata}`,
  } satisfies ScopedSessionIORuntime);
  const sessionIO: FormatSessionIOContribution = sessionModule.createScopedSessionIO?.(parquetScopedRuntime)
    ?? EMPTY_PARQUET_SESSION_IO;
  const levelIO = isParquetSessionIO(sessionIO) ? sessionIO : EMPTY_PARQUET_SESSION_IO;

  const loadPreview = async (
    sessionId: string,
    tabId: string,
    scope: InspectionPreviewScope,
    offset: number,
  ) => {
    // Freeze the address: the scope must be the one this Tab's Route owns.
    const workspace = workspaceRef.current;
    const tab = getTabState(workspace, tabId);
    const route = sessionTabRoute(tab);
    if (tab?.kind !== "file" || tab.sessionId !== sessionId || route?.root !== "file") return;
    const session = getSessionState(workspace, sessionId);
    if (
      !session
      || !sessionIsLive(session)
      || workspace.runningSessionIds.includes(sessionId)
      || readSessionStructure(session).pendingMetadata !== null
    ) return;
    const scopeKey = inspectionPreviewScopeKey(scope);
    if (inspectionPreviewScopeKeyForRoute(route) !== scopeKey) return;
    const retainedPreview = readFilePreview(tab);
    if (
      retainedPreview?.loading
      && retainedPreview.scopeKey === scopeKey
      && retainedPreview.offset === offset
      && retainedPreview.limit === INLINE_PREVIEW_PAGE_SIZE
    ) return;
    const requestedRouteKey = inspectionRouteKey(route);
    if (!requireProjectedFormatRoute(formatFunctions, route)) return;
    const previewModule = formatFunctions.frontendModule(route.file.kind);
    const previewProjection = previewModule.projectPreview?.(route.file, formatFunctions);
    if (previewProjection && !requireProjectedFormatAction(formatFunctions, previewProjection)) {
      return;
    }

    // The producing plugin's frontend lease fences late publication; native
    // Job cancellation keeps its own owner.
    const lifetime = lifetimes.acquireTab(sessionId, tabId);
    if (!lifetime) return;
    sequences.preview += 1;
    const requestId = `preview-${sequences.preview}`;
    const performanceContext = enabledPluginPerformanceContext("dataPreview",
      session.overview.worker?.workerGroupId, requestId, session.overview.worker?.epochReference);
    const feedbackKey = `feedback:${requestId}`;
    pluginRenderPerformance.arm(performanceContext,
      { key: feedbackKey, kind: "feedback" }, pluginPerformanceNow(performanceContext));
    if (!dispatch({
      type: "preview/started",
      sessionId,
      tabId,
      requestId,
      scope,
      scopeKey,
      offset,
      limit: INLINE_PREVIEW_PAGE_SIZE,
    })) {
      pluginRenderPerformance.expire(feedbackKey, "admissionRejected", "failed");
      lifetime.release();
      return;
    }
    try {
      if (!previewModule.readScopedPreview) {
        throw new FormatFrontendError(
          "incompleteModuleOwnership",
          "Selected Parquet frontend has no scoped Preview reader",
        );
      }
      let readRowsIssued = false;
      const data = await previewModule.readScopedPreview({
        route: route.file,
        scope,
        offset,
        limit: INLINE_PREVIEW_PAGE_SIZE,
        diagnosticAttemptId: requestId,
        readRows: () => {
          if (readRowsIssued) {
            throw new FormatFrontendError("invalidModule", "Parquet Preview read was repeated");
          }
          readRowsIssued = true;
          if (!lifetime.current()) throw new Error("Parquet Preview lease expired");
          const currentTab = getTabState(workspaceRef.current, tabId);
          if (currentTab?.kind !== "file" || currentTab.sessionId !== sessionId
            || inspectionRouteKey(currentTab.route) !== requestedRouteKey) {
            throw new Error("Parquet Preview route changed");
          }
          return inspectorApi.previewParquetData(
            sessionId, scope, offset, INLINE_PREVIEW_PAGE_SIZE, requestId,
          );
        },
      });
      if (!lifetime.current()) {
        pluginRenderPerformance.expire(feedbackKey, "leaseRevoked", "canceled");
        return;
      }
      pluginRenderPerformance.expire(feedbackKey, "feedbackSuperseded", "canceled");
      const publishStartedAt = pluginPerformanceNow(performanceContext);
      pluginRenderPerformance.arm(performanceContext, { key: requestId }, publishStartedAt);
      const published = dispatch({
        type: "preview/loaded",
        sessionId,
        tabId,
        requestId,
        scope,
        scopeKey,
        offset,
        limit: INLINE_PREVIEW_PAGE_SIZE,
        data,
      });
      observePluginPerformance(performanceContext, "statePublish", publishStartedAt,
        { outcome: published ? "observed" : "failed" });
      if (!published) pluginRenderPerformance.expire(requestId, "publicationRejected", "failed");
    } catch (error) {
      if (!lifetime.current()) {
        pluginRenderPerformance.expire(feedbackKey, "leaseRevoked", "canceled");
        return;
      }
      pluginRenderPerformance.expire(feedbackKey, "requestFailed", "failed");
      dispatch({
        type: "preview/failed",
        sessionId,
        tabId,
        requestId,
        scope,
        scopeKey,
        offset,
        limit: INLINE_PREVIEW_PAGE_SIZE,
        error: errorMessage(error),
      });
    } finally {
      lifetime.release();
    }
  };

  /** Only a File Route owns structural reads; Query, Revision and Run Routes read nothing. */
  const ensureRouteData = async (sessionId: string, route: InspectionRoute) => {
    if (route.root === "file") await sessionIO.ensureRouteData(sessionId, route);
  };

  const initializeSession = async (sessionId: string, route: InspectionRoute) => {
    await sessionIO.initializeSession(sessionId, route);
  };

  /** Inspection Document reads, when the Session's producer presents one. */
  const loadDocumentPage = (sessionId: string, pageId: string, blockIndex?: number) => (
    sessionIO.loadDocumentPage?.(sessionId, pageId, blockIndex) ?? Promise.resolve()
  );
  const loadDocumentRows = (
    sessionId: string, tabId: string, pageId: string, blockIndex: number, offset: number,
  ) => sessionIO.loadDocumentRows?.(sessionId, tabId, pageId, blockIndex, offset) ?? Promise.resolve();

  return {
    loadRowGroupPage: levelIO.loadRowGroupPage,
    loadColumnChunkPage: levelIO.loadColumnChunkPage,
    loadParquetPagePage: levelIO.loadParquetPagePage,
    loadParquetPageDetail: levelIO.loadParquetPageDetail,
    loadPreview,
    ensureRouteData,
    loadQuickLook,
    initializeSession,
    loadDocumentPage,
    loadDocumentRows,
  };
}
