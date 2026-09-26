import { createLegacySessionIO, type LegacyFormatSessionIORuntime } from "../formats/frontend/legacySessionIO";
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
  BUILD_FORMAT_AVRO,
  BUILD_FORMAT_CSV,
  BUILD_FORMAT_DELTA,
  BUILD_FORMAT_HUDI,
  BUILD_FORMAT_ICEBERG,
  BUILD_FORMAT_ORC,
  BUILD_FORMAT_PAIMON,
  BUILD_FORMAT_PARQUET,
} from "../buildSelection";
import {
  bundledFormatFrontendModule,
  FormatFrontendError,
  paimonAccountFunctionId,
  paimonChildStructureAdmission,
  projectPaimonAvroBlockDetail,
  projectPaimonOrcStreamIntrospect,
  projectPaimonParquetPageIntrospect,
  projectPaimonPreview,
  resolveRetainedPaimonChildFormat,
  type FormatCapabilities,
  type FormatNativeActionProjection,
  type ParquetScopedSessionIORuntime,
  type PaimonChildStructureFunctionId,
  type PaimonTableAccountFunctionId,
} from "../formats/frontend";
import type { AvroSessionIO } from "../formats/frontend/avroSessionIO";
import type { DeltaSessionIO } from "../formats/frontend/deltaSessionIO";
import type { HudiSessionIO } from "../formats/frontend/hudiSessionIO";
import type { IcebergSessionIORuntime } from "../formats/frontend/icebergSessionIO";
import type { OrcSessionIO } from "../formats/frontend/orcSessionIO";
import type {
  PaimonSessionIO,
  PaimonSessionIORuntime,
} from "../formats/frontend/paimonSessionIO";
import {
  createParquetSessionIO,
  type ParquetSessionIO,
} from "../formats/frontend/parquetSessionIO";
import { errorMessage } from "../shared/errors";
import { windowOffsetFor } from "../shared/paging";
import type {
  FileOverview,
  DeltaPageRequest,
  DeltaRetainedRawRequest,
  HudiPageRequest,
  HudiRawRequest,
  IcebergPageRequest,
  IcebergRetainedValueRequest,
  InspectionPreviewScope,
  InspectionRoute,
  PaimonAccountPage,
  PaimonAccountPageRequest,
  PaimonDataFileFormat,
  PaimonMetadataNavigationTarget,
  PaimonOutlineStructureRequest,
  PaimonTableRoute,
  QuickLookRequest,
  WorkerPresentationBinding,
} from "../types";
import { sameIcebergPageRequest } from "./icebergRevisionState";
import {
  INLINE_PREVIEW_PAGE_SIZE,
  structureWindowRows,
} from "./inspectionPaging";
import {
  addressedFileReference,
  addressedParquetPage,
  icebergPageRequestForRoute,
  inspectionRouteKey,
  paimonAccountRequestForRoute
} from "./inspectionRoute";
import { createMetadataRequestCoordinator } from "./metadataRequestCoordinator";
import {
  PAIMON_ACCOUNT_PAGE_MAX_LIMIT,
  samePaimonAccountPageRequest,
} from "./paimonCurrentRevisionState";
import { resolvePaimonMetadataDestination } from "./paimonMetadataNavigation";
import { paimonOutlineStructureRequestKey } from "./paimonOutlineStructureState";
import {
  inspectionPreviewScopeDisplayForRoute,
  inspectionPreviewScopeKey,
  inspectionPreviewScopeKeyForRoute,
  parquetPageCollectionKey,
} from "./previewScope";
import type { WorkspaceDispatch } from "./useWorkspaceReducer";
import {
  getSessionState,
  getTabState,
  projectSessionState,
  sessionTabRoute,
} from "./workspaceSelectors";
import { sessionIsLive, type InspectorWorkspaceState } from "./workspaceState";
import { WorkbenchPluginLifetimes } from "./pluginLifetimeScope";
import { readFilePageDetail, readFilePreview } from "./pluginFileSlot";
import { readSessionQuickLook, readSessionStructure } from "./pluginSessionSlot";
import { createParquetActionPublisher } from "./parquetActionPublisher";

type PaimonDataFileRoute = Extract<PaimonTableRoute, { page: "data-file" }>;
type KnownPaimonChildFormat = Exclude<PaimonDataFileFormat, "unknown">;
type PaimonTableRuntimeFunctionId =
  | "paimon.snapshot"
  | "paimon.schema"
  | PaimonTableAccountFunctionId;

const EMPTY_PARQUET_SESSION_IO: ParquetSessionIO = Object.freeze({
  loadRowGroupPage: async () => {},
  loadColumnChunkPage: async () => {},
  loadParquetPagePage: async () => {},
  loadParquetPageDetail: async () => {},
  ensureRouteData: async () => {},
  initializeSession: async () => {},
});

/** Matches the backend's own manifest and entry page defaults. */

function metadataRequestKey(
  ...parts: readonly (string | number | undefined)[]
): string {
  return JSON.stringify(parts.map((part) => part ?? null));
}

function parquetSubjectKey(fileReference?: string): string {
  return fileReference === undefined ? "session" : `file:${fileReference}`;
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
  readonly formatFunctions: FormatCapabilities;
  readonly lifetimes: WorkbenchPluginLifetimes;
  readonly metadataRequests: ReturnType<typeof createMetadataRequestCoordinator>;
  readonly sequences: InspectionSessionIOSequences;
  readonly targetKind?: FileOverview["targetKind"];
  readonly producer?: WorkerPresentationBinding;
  readonly scopedSessionId?: string;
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

function requirePaimonChildStructureForSession(
  formatFunctions: FormatCapabilities,
  state: InspectorWorkspaceState,
  sessionId: string,
  functionId: PaimonChildStructureFunctionId,
): boolean {
  const session = getSessionState(state, sessionId);
  if (!session || !sessionIsLive(session)) return false;
  return session.overview.targetKind !== "paimonTable"
    || requireSelectedFormatFunction(formatFunctions, functionId);
}

function requirePaimonTableFunctionForSession(
  formatFunctions: FormatCapabilities,
  state: InspectorWorkspaceState,
  sessionId: string,
  functionId: PaimonTableRuntimeFunctionId,
): boolean {
  const session = getSessionState(state, sessionId);
  return Boolean(
    session
    && sessionIsLive(session)
    && session.overview.targetKind === "paimonTable"
    && requireSelectedFormatFunction(formatFunctions, functionId),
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
    workspaceRef, dispatch, formatFunctions, metadataRequests, sequences,
    lifetimes: lifetimes ?? new WorkbenchPluginLifetimes(() => workspaceRef.current),
  };
  const callbacks = createInspectionSessionIOCallbacks(dependencies);
  type Callbacks = typeof callbacks;
  const byProducer = new Map<string, { binding: string; callbacks: Callbacks }>();
  const byParquetSession = new Map<string, { binding: string; callbacks: Callbacks }>();

  function forSession(sessionId: string): Callbacks {
    const owner = getSessionState(workspaceRef.current, sessionId);
    const producer = owner?.overview.worker;
    if (owner?.overview.targetKind === "parquetFile") {
      for (const id of byParquetSession.keys()) {
        if (!workspaceRef.current.sessions[id]) byParquetSession.delete(id);
      }
      const binding = JSON.stringify([producer?.workerGroupId,
        producer?.entryReference, producer?.epochReference]);
      const held = byParquetSession.get(sessionId);
      if (held?.binding === binding) return held.callbacks;
      const scoped = createInspectionSessionIOCallbacks({
        ...dependencies,
        formatFunctions: producer ? formatFunctions.forProvider(producer) : formatFunctions,
        targetKind: "parquetFile",
        producer: producer ?? undefined,
        scopedSessionId: sessionId,
      });
      byParquetSession.set(sessionId, { binding, callbacks: scoped });
      return scoped;
    }
    if (!producer) return callbacks;
    const binding = JSON.stringify([producer.entryReference, producer.epochReference]);
    let scoped = byProducer.get(producer.workerGroupId);
    if (!scoped || scoped.binding !== binding) {
      scoped = {
        binding,
        callbacks: createInspectionSessionIOCallbacks({
          ...dependencies,
          formatFunctions: formatFunctions.forProvider(producer),
          targetKind: owner!.overview.targetKind,
          producer,
        }),
      };
      // Keep one cached closure per admitted provider, not one for every retry
      // epoch. An in-flight call retains the closure it already selected.
      byProducer.set(producer.workerGroupId, scoped);
    }
    return scoped.callbacks;
  }

  function bind<Args extends unknown[], Result>(
    select: (scoped: Callbacks) => (sessionId: string, ...args: Args) => Result,
  ): (sessionId: string, ...args: Args) => Result {
    return (sessionId, ...args) => select(forSession(sessionId))(sessionId, ...args);
  }

  return {
    loadRowGroupPage: bind((scoped) => scoped.loadRowGroupPage),
    loadColumnChunkPage: bind((scoped) => scoped.loadColumnChunkPage),
    loadParquetPagePage: bind((scoped) => scoped.loadParquetPagePage),
    loadParquetPageDetail: bind((scoped) => scoped.loadParquetPageDetail),
    loadPreview: bind((scoped) => scoped.loadPreview),
    ensureRouteData: bind((scoped) => scoped.ensureRouteData),
    loadQuickLook: bind((scoped) => scoped.loadQuickLook),
    loadManifestPage: bind((scoped) => scoped.loadManifestPage),
    loadManifestEntryPage: bind((scoped) => scoped.loadManifestEntryPage),
    loadPaimonCurrentRevisionRoot: bind((scoped) => scoped.loadPaimonCurrentRevisionRoot),
    loadPaimonAccountPage: bind((scoped) => scoped.loadPaimonAccountPage),
    findPaimonMetadataDestination: bind((scoped) => scoped.findPaimonMetadataDestination),
    findPaimonDataFileIdentityPage: bind((scoped) => scoped.findPaimonDataFileIdentityPage),
    findPaimonDataFileIdentityByFileReference: bind((scoped) => scoped.findPaimonDataFileIdentityByFileReference),
    loadPaimonCurrentRevisionRawValue: bind((scoped) => scoped.loadPaimonCurrentRevisionRawValue),
    loadPaimonCurrentRevisionText: bind((scoped) => scoped.loadPaimonCurrentRevisionText),
    loadPaimonOutlineStructure: bind((scoped) => scoped.loadPaimonOutlineStructure),
    loadIcebergRevisionRoot: bind((scoped) => scoped.loadIcebergRevisionRoot),
    loadIcebergPage: bind((scoped) => scoped.loadIcebergPage),
    loadIcebergRetainedValue: bind((scoped) => scoped.loadIcebergRetainedValue),
    loadDeltaRevisionRoot: bind((scoped) => scoped.loadDeltaRevisionRoot),
    loadDeltaPage: bind((scoped) => scoped.loadDeltaPage),
    loadDeltaRetainedRaw: bind((scoped) => scoped.loadDeltaRetainedRaw),
    loadHudiRevisionRoot: bind((scoped) => scoped.loadHudiRevisionRoot),
    loadHudiPage: bind((scoped) => scoped.loadHudiPage),
    loadHudiRaw: bind((scoped) => scoped.loadHudiRaw),
    loadOrcSchemaPage: bind((scoped) => scoped.loadOrcSchemaPage),
    loadOrcStripePage: bind((scoped) => scoped.loadOrcStripePage),
    loadOrcColumnPage: bind((scoped) => scoped.loadOrcColumnPage),
    loadOrcStreamPage: bind((scoped) => scoped.loadOrcStreamPage),
    loadAvroSchemaPage: bind((scoped) => scoped.loadAvroSchemaPage),
    loadAvroBlockPage: bind((scoped) => scoped.loadAvroBlockPage),
    initializeSession: bind((scoped) => scoped.initializeSession),
    introspectOrcStream: bind((scoped) => scoped.introspectOrcStream),
    introspectAvroBlock: bind((scoped) => scoped.introspectAvroBlock),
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

function createInspectionSessionIOCallbacks({
  workspaceRef,
  dispatch,
  formatFunctions,
  lifetimes,
  metadataRequests,
  sequences,
  targetKind,
  producer,
  scopedSessionId,
}: InspectionSessionIOCallbackDependencies) {
  let nextPreviewAdmissionToken = 0;
  const previewAdmissionTokenByTab = new WeakMap<object, number>();

  /**
   * One bounded, zero-I/O Quick Look Account for one subject (ADR-0087).
   *
   * Idempotent per key for the Session's whole life, not per Route: the
   * account is a projection of what this Session already retained, so once it
   * has landed there is nothing a second call could learn. A failed one is
   * asked again, because a failure is the one state a reader can act on by
   * coming back.
   */
  const loadQuickLook = (
    sessionId: string,
    request: QuickLookRequest,
    fileReference?: string,
  ) => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (!session || !sessionIsLive(session)) return Promise.resolve();
    const quickLookFunctionId = session.overview.targetKind === "parquetFile"
      ? "parquet.quick-look"
      : session.overview.targetKind === "paimonTable"
        ? "paimon.quick-look"
      : session.overview.targetKind === "deltaTable"
        ? fileReference === undefined ? "delta.quick-look" : "delta.child.parquet.structure"
      : session.overview.targetKind === "hudiTable"
        ? fileReference === undefined ? "hudi.quick-look" : "hudi.child.parquet.structure"
        : null;
    if (
      quickLookFunctionId
      && !requireSelectedFormatFunction(formatFunctions, quickLookFunctionId)
    ) return Promise.resolve();
    const targetRevision = session.overview.sourceRevision;
    const key = quickLookKey(request, fileReference);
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
          const account = await inspectorApi.getQuickLookAccount(
            sessionId,
            request,
            fileReference,
          );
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
   * subject comes from the format's own adapter so the key requested here is
   * character-for-character the key the page looks up.
   *
   * Dispatched on the Route's file kind rather than on the Session's target
   * kind, because a Paimon Route addresses two different things: the table's
   * own layers, whose subjects only the Paimon adapter can name, and a member
   * data file's Parquet levels, which the Paimon adapter delegates and whose
   * File Reference it carries back so both halves of the key are minted once.
   */
  const ensureQuickLook = async (sessionId: string, route: InspectionRoute) => {
    if (route.root === "file") {
      const projected = formatFunctions.frontendModule(route.file.kind)
        .projectQuickLook?.(route.file, formatFunctions);
      if (projected) {
        if (!requireProjectedFormatAction(formatFunctions, projected.action)) {
          return Promise.resolve();
        }
        if (projected.privateFileFormat !== undefined) {
          if (
            route.file.kind !== "paimonTable"
            || route.file.page.page !== "data-file"
            || !await admitPaimonChildSource(
              sessionId,
              route.file.page,
              projected.privateFileFormat,
            )
          ) return Promise.resolve();
        }
        return projected.request
          ? loadQuickLook(sessionId, projected.request, projected.fileReference)
          : Promise.resolve();
      }
    }
  };

  const loadIcebergRevisionRoot = (sessionId: string) => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (session?.overview.targetKind !== "icebergTable") return Promise.resolve();
    const targetRevision = session.overview.sourceRevision;
    return metadataRequests.run(
      `${sessionId}:iceberg-root`,
      metadataRequestKey("icebergRoot", sessionId, targetRevision),
      () => getSessionState(workspaceRef.current, sessionId)
        ?.icebergRevision.rootPending !== null,
      async () => {
        sequences.metadata += 1;
        const requestId = `iceberg-root-${sequences.metadata}`;
        if (!dispatch({
          type: "iceberg/root-started",
          sessionId,
          targetRevision,
          requestId,
        })) return;
        try {
          const root = await inspectorApi.getIcebergRevisionAccount(sessionId);
          dispatch({
            type: "iceberg/root-loaded",
            sessionId,
            targetRevision,
            requestId,
            root,
          });
        } catch (error) {
          dispatch({
            type: "iceberg/root-failed",
            sessionId,
            targetRevision,
            requestId,
            error: errorMessage(error),
          });
        }
      },
    );
  };

  const loadIcebergPage = (
    sessionId: string,
    request: IcebergPageRequest,
    owner: "route" | "outline" = "route",
  ) => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (session?.overview.targetKind !== "icebergTable") return Promise.resolve();
    const targetRevision = session.overview.sourceRevision;
    return metadataRequests.run(
      `${sessionId}:iceberg-page:${owner}`,
      metadataRequestKey(
        "icebergPage",
        sessionId,
        targetRevision,
        owner,
        request.kind,
        request.parentRef ?? undefined,
        request.offset,
        request.limit,
      ),
      () => {
        const current = getSessionState(workspaceRef.current, sessionId)?.icebergRevision;
        const pending = owner === "route" ? current?.routePage.pending : current?.outlinePending;
        return pending != null && sameIcebergPageRequest(pending.request, request);
      },
      async () => {
        sequences.metadata += 1;
        const requestId = `iceberg-page-${owner}-${sequences.metadata}`;
        if (!dispatch({
          type: "iceberg/page-started",
          sessionId,
          targetRevision,
          owner,
          requestId,
          request,
        })) return;
        try {
          const page = await inspectorApi.getIcebergAccountPage(sessionId, request);
          dispatch({
            type: "iceberg/page-loaded",
            sessionId,
            targetRevision,
            owner,
            requestId,
            request,
            page,
          });
        } catch (error) {
          dispatch({
            type: "iceberg/page-failed",
            sessionId,
            targetRevision,
            owner,
            requestId,
            request,
            error: errorMessage(error),
          });
        }
      },
    );
  };

  const loadIcebergRetainedValue = async (
    sessionId: string,
    request: IcebergRetainedValueRequest,
  ) => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (session?.overview.targetKind !== "icebergTable" || !sessionIsLive(session)) return;
    const targetRevision = session.overview.sourceRevision;
    sequences.metadata += 1;
    const requestId = `iceberg-raw-${sequences.metadata}`;
    if (!dispatch({
      type: "iceberg/raw-started",
      sessionId,
      targetRevision,
      requestId,
      request,
    })) return;
    try {
      const window = await inspectorApi.getIcebergRetainedValue(sessionId, request);
      dispatch({
        type: "iceberg/raw-loaded",
        sessionId,
        targetRevision,
        requestId,
        request,
        window,
      });
    } catch (error) {
      dispatch({
        type: "iceberg/raw-failed",
        sessionId,
        targetRevision,
        requestId,
        request,
        error: errorMessage(error),
      });
    }
  };

  const loadPaimonCurrentRevisionRoot = (sessionId: string) => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (!BUILD_FORMAT_PAIMON || session?.overview.targetKind !== "paimonTable") return Promise.resolve();
    const targetRevision = session.overview.sourceRevision;
    const key = metadataRequestKey("paimonCurrentRoot", sessionId, targetRevision);
    return metadataRequests.run(
      `${sessionId}:paimon-current-root`,
      key,
      () => {
        const current = getSessionState(workspaceRef.current, sessionId)
          ?.paimonCurrentRevision.rootPending;
        return current?.targetRevision === targetRevision;
      },
      async () => {
        sequences.metadata += 1;
        const requestId = `paimon-current-root-${sequences.metadata}`;
        if (!dispatch({
          type: "paimon-current/root-started",
          sessionId,
          targetRevision,
          requestId,
        })) return;
        try {
          const root = await inspectorApi.getPaimonCurrentRevisionAccount(sessionId);
          dispatch({
            type: "paimon-current/root-loaded",
            sessionId,
            targetRevision,
            requestId,
            root,
          });
        } catch (error) {
          dispatch({
            type: "paimon-current/root-failed",
            sessionId,
            targetRevision,
            requestId,
            error: errorMessage(error),
          });
        }
      },
    );
  };

  const loadPaimonAccountPage = (
    sessionId: string,
    request: PaimonAccountPageRequest,
    owner: "route" | "outline" = "route",
  ) => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (!BUILD_FORMAT_PAIMON || session?.overview.targetKind !== "paimonTable") return Promise.resolve();
    if (!requirePaimonTableFunctionForSession(
      formatFunctions,
      workspaceRef.current,
      sessionId,
      paimonAccountFunctionId(request.kind),
    )) return Promise.resolve();
    const targetRevision = session.overview.sourceRevision;
    const key = metadataRequestKey("paimonCurrentPage", owner, request.kind,
      JSON.stringify(request.parent),
      request.offset, request.limit);
    return metadataRequests.run(
      `${sessionId}:paimon-current-${owner}`,
      key,
      () => {
        const account = getSessionState(workspaceRef.current, sessionId)
          ?.paimonCurrentRevision;
        const current = owner === "route"
          ? account?.routePage.pending
          : account?.outlinePending;
        return current?.targetRevision === targetRevision
          && JSON.stringify(current.request) === JSON.stringify(request);
      },
      async () => {
        sequences.metadata += 1;
        const requestId = `paimon-current-page-${sequences.metadata}`;
        if (!dispatch({
          type: "paimon-current/page-started",
          sessionId,
          targetRevision,
          owner,
          requestId,
          request,
        })) return;
        try {
          const page = await inspectorApi.getPaimonAccountPage(sessionId, request);
          dispatch({
            type: "paimon-current/page-loaded",
            sessionId,
            targetRevision,
            owner,
            requestId,
            request,
            page,
          });
        } catch (error) {
          dispatch({
            type: "paimon-current/page-failed",
            sessionId,
            targetRevision,
            owner,
            requestId,
            request,
            error: errorMessage(error),
          });
        }
      },
    );
  };

  const loadPaimonCurrentRevisionText = (
    sessionId: string,
    kind: "snapshotJson" | "schemaJson",
  ) => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (!BUILD_FORMAT_PAIMON || session?.overview.targetKind !== "paimonTable") return Promise.resolve();
    if (!requirePaimonTableFunctionForSession(
      formatFunctions,
      workspaceRef.current,
      sessionId,
      kind === "snapshotJson" ? "paimon.snapshot" : "paimon.schema",
    )) return Promise.resolve();
    const root = session.paimonCurrentRevision.root;
    const summary = kind === "snapshotJson"
      ? root?.targetRevision.snapshotValue
      : root?.targetRevision.schemaValue;
    if (!summary) return Promise.resolve();
    const retained = session.paimonCurrentRevision.retainedText[kind];
    if (retained.committed !== null) return Promise.resolve();
    const targetRevision = session.overview.sourceRevision;
    const key = metadataRequestKey(
      "paimonCurrentRetainedText",
      sessionId,
      targetRevision,
      kind,
      summary.retainedValueReference,
    );
    return metadataRequests.run(
      `${sessionId}:paimon-current-${kind}`,
      key,
      () => {
        const pending = getSessionState(workspaceRef.current, sessionId)
          ?.paimonCurrentRevision.retainedText[kind].pending;
        return pending?.targetRevision === targetRevision
          && pending.retainedValueReference === summary.retainedValueReference;
      },
      async () => {
        sequences.metadata += 1;
        const requestId = `paimon-current-text-${sequences.metadata}`;
        if (!dispatch({
          type: "paimon-current/retained-text-started",
          sessionId,
          targetRevision,
          kind,
          retainedValueReference: summary.retainedValueReference,
          requestId,
        })) return;
        try {
          const window = await inspectorApi.getPaimonRetainedValue(
            sessionId,
            summary.retainedValueReference,
            0,
            0,
          );
          if (
            window.kind !== kind
            || window.reference !== summary.retainedValueReference
            || window.total !== summary.totalBytes
            || window.offset !== 0
          ) throw new Error("Retained text window does not match its root summary");
          const bytes = decodeBase64Bytes(window.bytesBase64);
          if (bytes.length === 0 || bytes.length > window.limit) {
            throw new Error("Retained text window made invalid progress");
          }
          const text = new TextDecoder("utf-8").decode(bytes);
          dispatch({
            type: "paimon-current/retained-text-loaded",
            sessionId,
            targetRevision,
            kind,
            retainedValueReference: summary.retainedValueReference,
            requestId,
            text,
          });
        } catch (error) {
          dispatch({
            type: "paimon-current/retained-text-failed",
            sessionId,
            targetRevision,
            kind,
            retainedValueReference: summary.retainedValueReference,
            requestId,
            error: errorMessage(error),
          });
        }
      },
    );
  };

  const findPaimonMetadataDestination = async (
    sessionId: string,
    target: PaimonMetadataNavigationTarget,
    canContinue: () => boolean,
  ) => {
    const initial = getSessionState(workspaceRef.current, sessionId);
    if (initial?.overview.targetKind !== "paimonTable" || !sessionIsLive(initial)) return null;
    if (!requirePaimonTableFunctionForSession(
      formatFunctions,
      workspaceRef.current,
      sessionId,
      target.kind === "manifestOccurrence" ? "paimon.manifests" : "paimon.indexes",
    )) return null;
    const targetRevision = initial.overview.sourceRevision;
    const isCurrent = () => {
      const session = getSessionState(workspaceRef.current, sessionId);
      return canContinue() && session?.overview.targetKind === "paimonTable"
        && session.overview.sourceRevision === targetRevision && sessionIsLive(session);
    };
    const section = initial.paimonCurrentRevision.root?.sections[
      target.kind === "manifestOccurrence" ? "manifestLedger" : "indexes"
    ];
    if (section && section.status !== "available") return null;
    const found = await resolvePaimonMetadataDestination({
      target,
      cachedPages: [
        initial.paimonCurrentRevision.routePage.committed,
        ...Object.values(initial.paimonCurrentRevision.outlinePages),
      ],
      knownTotal: section?.status === "available" ? section.total : undefined,
      locateItem: (request) => inspectorApi.locatePaimonAccountItem(sessionId, request),
      canContinue: isCurrent,
    });
    if (!found || !isCurrent()) return null;
    // The destination needs its exact parent in the bounded Outline cache.
    // Publish only the matched window; intermediate search pages stay local.
    const requestId = `paimon-metadata-reveal-${++sequences.metadata}`;
    if (!dispatch({
      type: "paimon-current/page-started", sessionId, targetRevision,
      owner: "outline", requestId, request: found.request,
    })) return null;
    if (!dispatch({
      type: "paimon-current/page-loaded", sessionId, targetRevision,
      owner: "outline", requestId, request: found.request, page: found.page,
    })) return null;
    return found.route;
  };

  const retainedPaimonDataFileIdentityPageBy = (
    sessionId: string,
    matches: (item: import("../types").PaimonDataFileIdentityItem) => boolean,
  ) => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (session?.overview.targetKind !== "paimonTable" || !sessionIsLive(session)) return null;
    const cachedPages = [
      session.paimonCurrentRevision.routePage.committed,
      ...Object.values(session.paimonCurrentRevision.outlinePages),
    ];
    for (const page of cachedPages) {
      if (page?.kind !== "dataFileIdentities") continue;
      const item = page.items.find(matches);
      if (item) {
        return {
          request: {
            kind: page.kind,
            parent: page.parent,
            offset: page.offset,
            limit: page.limit,
          } satisfies PaimonAccountPageRequest,
          item,
        };
      }
    }
    return null;
  };

  const findPaimonDataFileIdentityPageBy = async (
    sessionId: string,
    matches: (item: import("../types").PaimonDataFileIdentityItem) => boolean,
    canContinue: () => boolean = () => true,
    publication: "publish" | "validateOnly" = "publish",
  ) => {
    const initial = getSessionState(workspaceRef.current, sessionId);
    if (initial?.overview.targetKind !== "paimonTable" || !sessionIsLive(initial)) return null;
    if (!requirePaimonTableFunctionForSession(
      formatFunctions,
      workspaceRef.current,
      sessionId,
      "paimon.membership",
    )) return null;
    const cached = retainedPaimonDataFileIdentityPageBy(sessionId, matches);
    if (cached) return cached;
    const targetRevision = initial.overview.sourceRevision;

    let offset = 0;
    let total = Number.POSITIVE_INFINITY;
    while (offset < total && canContinue()) {
      const session = getSessionState(workspaceRef.current, sessionId);
      if (session?.overview.targetKind !== "paimonTable" || !sessionIsLive(session)) return null;
      const request: PaimonAccountPageRequest = {
        kind: "dataFileIdentities",
        parent: null,
        offset,
        limit: PAIMON_ACCOUNT_PAGE_MAX_LIMIT,
      };
      let page;
      try {
        page = await inspectorApi.getPaimonAccountPage(sessionId, request);
      } catch {
        throw new Error("Current Revision data identity page could not be loaded.");
      }
      if (!canContinue()) return null;
      const current = getSessionState(workspaceRef.current, sessionId);
      if (
        current?.overview.targetKind !== "paimonTable"
        || current.overview.sourceRevision !== targetRevision
        || !sessionIsLive(current)
        || page.kind !== "dataFileIdentities"
      ) return null;
      const item = page.items.find(matches);
      if (item) {
        if (publication === "publish") {
          sequences.metadata += 1;
          const requestId = `paimon-current-reveal-${sequences.metadata}`;
          if (!dispatch({
            type: "paimon-current/page-started",
            sessionId,
            targetRevision,
            owner: "route",
            requestId,
            request,
          })) return null;
          dispatch({
            type: "paimon-current/page-loaded",
            sessionId,
            targetRevision,
            owner: "route",
            requestId,
            request,
            page,
          });
        }
        return { request, item };
      }
      total = page.total;
      const nextOffset = page.offset + page.limit;
      if (nextOffset <= offset) return null;
      offset = nextOffset;
    }
    return null;
  };

  type PaimonPreviewIdentityResult = Awaited<
    ReturnType<typeof findPaimonDataFileIdentityPageBy>
  >;
  interface PaimonPreviewIdentityFlight {
    readonly routeKey: string;
    readonly tabSnapshot: object;
    readonly promise: Promise<PaimonPreviewIdentityResult>;
  }
  const paimonPreviewIdentityFlights = new Map<
    string,
    PaimonPreviewIdentityFlight
  >();

  const projectedPaimonSession = (sessionId: string) => {
    const state = workspaceRef.current;
    const tabId = Object.entries(state.tabs).find(([, tab]) => (
      (tab.kind === "file" || tab.kind === "run")
      && tab.sessionId === sessionId
    ))?.[0];
    return tabId ? projectSessionState(state, tabId, formatFunctions) : null;
  };

  const paimonDataFileRouteForReference = (
    sessionId: string,
    fileReference: string,
  ): PaimonDataFileRoute | null => {
    const state = workspaceRef.current;
    for (const tab of Object.values(state.tabs)) {
      if (
        tab.kind === "file"
        && tab.sessionId === sessionId
        && tab.route.root === "file"
        && tab.route.file.kind === "paimonTable"
        && tab.route.file.page.page === "data-file"
        && tab.route.file.page.fileReference === fileReference
      ) return tab.route.file.page;
    }
    const session = getSessionState(state, sessionId);
    const outlined = session && Object.values(session.paimonOutlineStructure.files)
      .find((candidate) => candidate.dataFile.fileReference === fileReference);
    if (outlined) return outlined.dataFile;
    const retained = retainedPaimonDataFileIdentityPageBy(
      sessionId,
      (candidate) => candidate.fileReference === fileReference,
    );
    return retained
      ? {
          page: "data-file",
          dataFileIdentityReference: retained.item.dataFileIdentityReference,
          fileReference,
          within: null,
        }
      : null;
  };

  const resolveRuntimePaimonChildFormat = async (
    sessionId: string,
    route: PaimonDataFileRoute,
    canContinue: () => boolean = () => true,
  ): Promise<PaimonDataFileFormat | null> => {
    if (!BUILD_FORMAT_PAIMON) return null;
    const projected = projectedPaimonSession(sessionId);
    const retained = projected
      ? resolveRetainedPaimonChildFormat(projected, route)
      : null;
    if (retained !== null) return retained;
    if (route.fileReference === null) return null;
    const identityReference = route.dataFileIdentityReference;
    const resolved = await findPaimonDataFileIdentityPageBy(
      sessionId,
      (candidate) => candidate.fileReference === route.fileReference
        && (!identityReference
          || candidate.dataFileIdentityReference === identityReference),
      canContinue,
      "validateOnly",
    );
    if (!resolved) return null;
    // The format projector is also the module-owned contradiction check. Its
    // decision is not consumed here; the caller gates the structure/detail
    // function independently.
    projectPaimonPreview(formatFunctions, route, resolved.item.fileFormat);
    return resolved.item.fileFormat;
  };

  const admitPaimonChildSource = async (
    sessionId: string,
    route: PaimonDataFileRoute,
    expected: KnownPaimonChildFormat,
    canContinue: () => boolean = () => true,
  ): Promise<boolean> => {
    let resolved: PaimonDataFileFormat | null;
    try {
      resolved = await resolveRuntimePaimonChildFormat(
        sessionId,
        route,
        canContinue,
      );
    } catch (error) {
      if (error instanceof FormatFrontendError) throw error;
      return false;
    }
    if (resolved === null || resolved === "unknown") return false;
    if (resolved !== expected) {
      throw new FormatFrontendError(
        "resolvedChildFormatMismatch",
        `Paimon ${expected} operation targets a retained ${resolved} child`,
      );
    }
    return true;
  };

  const admitPaimonChildReference = async (
    sessionId: string,
    fileReference: string | undefined,
    expected: KnownPaimonChildFormat,
  ): Promise<boolean> => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (session?.overview.targetKind !== "paimonTable") return true;
    if (!fileReference) return false;
    const route = paimonDataFileRouteForReference(sessionId, fileReference);
    return route
      ? admitPaimonChildSource(sessionId, route, expected)
      : false;
  };

  const scopedParquetSession = (sessionId: string) => {
    if (scopedSessionId && sessionId !== scopedSessionId) return null;
    const session = getSessionState(workspaceRef.current, sessionId);
    if (!session || !sessionIsLive(session)) return null;
    const binding = session.worker ?? session.overview.worker;
    if (producer && (!binding
      || binding.workerGroupId !== producer.workerGroupId
      || binding.entryReference !== producer.entryReference
      || binding.epochReference !== producer.epochReference)) return null;
    return session;
  };
  const parquetReadAllowed = (
    sessionId: string,
    fileReference: string | undefined,
    tabId?: string,
  ): boolean => {
    const session = scopedParquetSession(sessionId);
    if (!session) return false;
    if (session.overview.targetKind === "parquetFile") {
      if (sessionId !== scopedSessionId || fileReference !== undefined) return false;
    } else if (fileReference === undefined) return false;
    if (tabId !== undefined) {
      const tab = getTabState(workspaceRef.current, tabId);
      if (tab?.kind !== "file" || tab.sessionId !== sessionId) return false;
    }
    return true;
  };
  const requireParquetRead = (
    sessionId: string,
    fileReference: string | undefined,
    tabId?: string,
  ) => {
    if (!parquetReadAllowed(sessionId, fileReference, tabId)) {
      throw new Error("Parquet native read scope expired");
    }
  };
  const parquetPublisher = scopedSessionId
    ? createParquetActionPublisher({
        sessionId: scopedSessionId,
        producer: producer ?? null,
        readWorkspace: () => workspaceRef.current,
        dispatch,
      }) : null;
  const formatIORuntime: LegacyFormatSessionIORuntime = {
    getWorkspace: () => workspaceRef.current,
    readSession: (sessionId) => {
      const session = scopedParquetSession(sessionId);
      if (!session) return null;
      const structure = readSessionStructure(session);
      const pending = structure.pendingMetadata;
      return {
        overview: session.overview,
        metadata: {
          parquetSubjectKey: structure.metadata.parquetSubjectKey,
          rowGroups: structure.metadata.rowGroups,
          columnChunks: structure.metadata.columnChunks,
          pages: structure.metadata.pages,
        },
        pendingMetadata: pending?.kind === "rowGroups"
          || pending?.kind === "columnChunks"
          || pending?.kind === "pages" ? pending : null,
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
    dispatch,
    publishParquet: (action) => {
      if (!("sessionId" in action) || typeof action.sessionId !== "string") return false;
      const owner = getSessionState(workspaceRef.current, action.sessionId);
      if (owner?.overview.targetKind === "parquetFile") {
        return parquetPublisher?.(action) ?? false;
      }
      return dispatch(action);
    },
    readParquetRowGroups: (sessionId, offset, limit, fileReference) => {
      requireParquetRead(sessionId, fileReference);
      return inspectorApi.getRowGroups(sessionId, offset, limit, fileReference);
    },
    readParquetColumnChunks: (sessionId, rowGroup, offset, limit, fileReference) => {
      requireParquetRead(sessionId, fileReference);
      return inspectorApi.getColumnChunks(sessionId, rowGroup, offset, limit, fileReference);
    },
    readParquetPages: (sessionId, rowGroup, column, offset, limit, fileReference) => {
      requireParquetRead(sessionId, fileReference);
      return inspectorApi.getParquetPages(
        sessionId, rowGroup, column, offset, limit, fileReference,
      );
    },
    readParquetPageDetail: (sessionId, tabId, rowGroup, column, page, fileReference) => {
      requireParquetRead(sessionId, fileReference, tabId);
      return inspectorApi.getParquetPageDetail(
        sessionId, rowGroup, column, page, fileReference,
      );
    },
    formatFunctions,
    metadataRequests,
    nextMetadataRequestId: () => `metadata-${++sequences.metadata}`,
    nextDetailRequestId: () => `page-detail-${++sequences.pageDetail}`,
    acquireParquetSessionLease: (sessionId) => lifetimes.acquireSession(sessionId),
    acquireParquetTabLease: (sessionId, tabId) => lifetimes.acquireTab(sessionId, tabId),
    routeIsOpen: (sessionId, route) => inspectionRouteIsOpen(
      workspaceRef.current,
      sessionId,
      route,
    ),
    ensureQuickLook,
    ensurePrivateParquetRoute,
    admitPrivateFileReference: (sessionId, fileReference) => admitPaimonChildReference(
      sessionId,
      fileReference,
      "parquet",
    ),
    admitNestedDetail: (sessionId, route) => {
      if (
        route.root === "file"
        && route.file.kind !== "paimonTable"
      ) {
        const action = formatFunctions.frontendModule(route.file.kind)
          .projectPageIntrospect?.(route.file, formatFunctions);
        return Promise.resolve(Boolean(
          action && requireProjectedFormatAction(formatFunctions, action),
        ));
      }
      if (
        !BUILD_FORMAT_PAIMON
        || route.root !== "file"
        || route.file.kind !== "paimonTable"
        || route.file.page.page !== "data-file"
      ) return Promise.resolve(true);
      if (!requireProjectedFormatAction(
        formatFunctions,
        projectPaimonParquetPageIntrospect(formatFunctions, route.file.page),
      )) return Promise.resolve(false);
      return admitPaimonChildSource(
        sessionId,
        route.file.page,
        "parquet",
      );
    },
  };
  const parquetScopedRuntime = Object.freeze({
    readSession: formatIORuntime.readSession,
    readFileTab: formatIORuntime.readFileTab,
    publishParquet: formatIORuntime.publishParquet,
    readParquetRowGroups: formatIORuntime.readParquetRowGroups,
    readParquetColumnChunks: formatIORuntime.readParquetColumnChunks,
    readParquetPages: formatIORuntime.readParquetPages,
    readParquetPageDetail: formatIORuntime.readParquetPageDetail,
    formatFunctions: formatIORuntime.formatFunctions,
    metadataRequests: formatIORuntime.metadataRequests,
    nextMetadataRequestId: formatIORuntime.nextMetadataRequestId,
    nextDetailRequestId: formatIORuntime.nextDetailRequestId,
    acquireParquetSessionLease: (sessionId) => scopedSessionId === sessionId
      ? formatIORuntime.acquireParquetSessionLease(sessionId) : null,
    acquireParquetTabLease: (sessionId, tabId) => scopedSessionId === sessionId
      ? formatIORuntime.acquireParquetTabLease(sessionId, tabId) : null,
    routeIsOpen: (sessionId, route) => scopedSessionId === sessionId
      && formatIORuntime.routeIsOpen(sessionId, route),
    ensureQuickLook: (sessionId, route) => scopedSessionId === sessionId
      ? formatIORuntime.ensureQuickLook(sessionId, route) : Promise.resolve(),
    admitPrivateFileReference: (sessionId, fileReference) => scopedSessionId === sessionId
      ? formatIORuntime.admitPrivateFileReference(sessionId, fileReference) : Promise.resolve(false),
    admitNestedDetail: (sessionId, route) => scopedSessionId === sessionId
      ? formatIORuntime.admitNestedDetail(sessionId, route) : Promise.resolve(false),
  } satisfies ParquetScopedSessionIORuntime);
  const selectedParquetModule = BUILD_FORMAT_PARQUET && targetKind === "parquetFile"
    ? formatFunctions.frontendModule("parquetFile") : null;
  const selectedParquetIO = selectedParquetModule?.createScopedSessionIO?.(parquetScopedRuntime);
  const privateParquetIO = !selectedParquetModule && (
    BUILD_FORMAT_PAIMON
    || BUILD_FORMAT_ICEBERG
    || BUILD_FORMAT_DELTA
    || BUILD_FORMAT_HUDI
  )
    ? createParquetSessionIO(formatIORuntime)
    : undefined;
  const parquetIO = (selectedParquetIO
    ?? privateParquetIO
    ?? EMPTY_PARQUET_SESSION_IO) as ParquetSessionIO;
  const {
    loadRowGroupPage,
    loadColumnChunkPage,
    loadParquetPagePage,
    loadParquetPageDetail,
  } = parquetIO;
  const selectedOrcIO = (BUILD_FORMAT_ORC
    ? createLegacySessionIO(bundledFormatFrontendModule("orcFile"), formatIORuntime)
    : undefined) as OrcSessionIO | undefined;
  const selectedAvroIO = (BUILD_FORMAT_AVRO
    ? createLegacySessionIO(bundledFormatFrontendModule("avroFile"), formatIORuntime)
    : undefined) as AvroSessionIO | undefined;
  const selectedCsvIO = BUILD_FORMAT_CSV
    ? createLegacySessionIO(bundledFormatFrontendModule("csvFile"), formatIORuntime)
    : undefined;

  const findPaimonDataFileIdentityPage = (
    sessionId: string,
    dataFileIdentityReference: string,
    canContinue: () => boolean = () => true,
  ) => findPaimonDataFileIdentityPageBy(
    sessionId,
    (candidate) => candidate.dataFileIdentityReference === dataFileIdentityReference,
    canContinue,
  );

  const findPaimonDataFileIdentityByFileReference = (
    sessionId: string,
    fileReference: string,
  ) => findPaimonDataFileIdentityPageBy(
    sessionId,
    (candidate) => candidate.fileReference === fileReference,
  );

  const standaloneOrcIOFor = (sessionId: string): OrcSessionIO | null => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (session?.overview.targetKind !== "orcFile") return null;
    if (!selectedOrcIO) {
      throw new FormatFrontendError(
        "incompleteModuleOwnership",
        "Selected ORC frontend has no Session I/O contribution",
      );
    }
    return selectedOrcIO;
  };

  const standaloneAvroIOFor = (sessionId: string): AvroSessionIO | null => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (session?.overview.targetKind !== "avroFile") return null;
    if (!selectedAvroIO) {
      throw new FormatFrontendError(
        "incompleteModuleOwnership",
        "Selected Avro frontend has no Session I/O contribution",
      );
    }
    return selectedAvroIO;
  };

  const standaloneCsvIOFor = (sessionId: string) => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (session?.overview.targetKind !== "csvFile") return null;
    if (!selectedCsvIO) {
      throw new FormatFrontendError(
        "incompleteModuleOwnership",
        "Selected CSV frontend has no Session I/O contribution",
      );
    }
    return selectedCsvIO;
  };

  const loadOrcSchemaPage = async (
    sessionId: string,
    offset: number,
    fileReference?: string,
  ) => {
    const standalone = standaloneOrcIOFor(sessionId);
    if (standalone) {
      if (fileReference !== undefined) {
        throw new FormatFrontendError(
          "projectionTargetMismatch",
          "Standalone ORC structure cannot use a private file reference",
        );
      }
      return standalone.loadOrcSchemaPage(sessionId, offset);
    }
    if (!requirePaimonChildStructureForSession(
      formatFunctions,
      workspaceRef.current,
      sessionId,
      "paimon.child.orc.structure",
    )) return;
    if (!await admitPaimonChildReference(sessionId, fileReference, "orc")) return;
    try {
      const page = await inspectorApi.getOrcSchema(
        sessionId,
        offset,
        structureWindowRows(),
        fileReference,
      );
      const current = getSessionState(workspaceRef.current, sessionId);
      if (!current || !sessionIsLive(current)) return;
      if (fileReference) {
        const stillAddressed = Object.values(workspaceRef.current.tabs).some((tab) => (
          tab.kind === "file"
          && tab.sessionId === sessionId
          && addressedFileReference(tab.route) === fileReference
        ));
        if (!stillAddressed) return;
      }
      dispatch({
        type: "orc/schema-loaded",
        sessionId,
        subjectKey: parquetSubjectKey(fileReference),
        page,
      });
    } catch (error) {
      dispatch({ type: "orc/metadata-failed", sessionId, error: errorMessage(error) });
    }
  };

  const loadOrcStripePage = async (
    sessionId: string,
    offset: number,
    fileReference?: string,
  ) => {
    const standalone = standaloneOrcIOFor(sessionId);
    if (standalone) {
      if (fileReference !== undefined) {
        throw new FormatFrontendError(
          "projectionTargetMismatch",
          "Standalone ORC structure cannot use a private file reference",
        );
      }
      return standalone.loadOrcStripePage(sessionId, offset);
    }
    if (!requirePaimonChildStructureForSession(
      formatFunctions,
      workspaceRef.current,
      sessionId,
      "paimon.child.orc.structure",
    )) return;
    if (!await admitPaimonChildReference(sessionId, fileReference, "orc")) return;
    try {
      const page = await inspectorApi.getOrcStripes(
        sessionId,
        offset,
        structureWindowRows(),
        fileReference,
      );
      const current = getSessionState(workspaceRef.current, sessionId);
      if (!current || !sessionIsLive(current)) return;
      if (fileReference) {
        const stillAddressed = Object.values(workspaceRef.current.tabs).some((tab) => (
          tab.kind === "file"
          && tab.sessionId === sessionId
          && addressedFileReference(tab.route) === fileReference
        ));
        if (!stillAddressed) return;
      }
      dispatch({
        type: "orc/stripes-loaded",
        sessionId,
        subjectKey: parquetSubjectKey(fileReference),
        page,
      });
    } catch (error) {
      dispatch({ type: "orc/metadata-failed", sessionId, error: errorMessage(error) });
    }
  };

  /**
   * One Stripe's Columns, and one Column's Streams, without moving the Route.
   *
   * The Outline expands an address tree in place; `selectStripe` navigates. The
   * standalone Target had neither, so its Stripes node listed nothing at all.
   */
  const loadOrcColumnPage = async (
    sessionId: string,
    stripe: number,
    offset: number,
    fileReference?: string,
  ) => {
    const standalone = standaloneOrcIOFor(sessionId);
    if (standalone) {
      if (fileReference !== undefined) {
        throw new FormatFrontendError(
          "projectionTargetMismatch",
          "Standalone ORC structure cannot use a private file reference",
        );
      }
      return standalone.loadOrcColumnPage(sessionId, stripe, offset);
    }
    if (!requirePaimonChildStructureForSession(
      formatFunctions,
      workspaceRef.current,
      sessionId,
      "paimon.child.orc.structure",
    )) return;
    if (!await admitPaimonChildReference(sessionId, fileReference, "orc")) return;
    try {
      const page = await inspectorApi.getOrcStripeColumns(
        sessionId,
        stripe,
        offset,
        structureWindowRows(),
        fileReference,
      );
      const current = getSessionState(workspaceRef.current, sessionId);
      if (!current || !sessionIsLive(current)) return;
      dispatch({
        type: "orc/columns-loaded",
        sessionId,
        subjectKey: parquetSubjectKey(fileReference),
        stripe,
        page,
      });
    } catch (error) {
      dispatch({ type: "orc/metadata-failed", sessionId, error: errorMessage(error) });
    }
  };

  const loadOrcStreamPage = async (
    sessionId: string,
    stripe: number,
    column: number,
    fileReference?: string,
  ) => {
    const standalone = standaloneOrcIOFor(sessionId);
    if (standalone) {
      if (fileReference !== undefined) {
        throw new FormatFrontendError(
          "projectionTargetMismatch",
          "Standalone ORC structure cannot use a private file reference",
        );
      }
      return standalone.loadOrcStreamPage(sessionId, stripe, column);
    }
    if (!requirePaimonChildStructureForSession(
      formatFunctions,
      workspaceRef.current,
      sessionId,
      "paimon.child.orc.structure",
    )) return;
    if (!await admitPaimonChildReference(sessionId, fileReference, "orc")) return;
    try {
      const page = await inspectorApi.getOrcStreams(
        sessionId,
        stripe,
        column,
        0,
        structureWindowRows(),
        fileReference,
      );
      const current = getSessionState(workspaceRef.current, sessionId);
      if (!current || !sessionIsLive(current)) return;
      dispatch({
        type: "orc/streams-loaded",
        sessionId,
        subjectKey: parquetSubjectKey(fileReference),
        key: `${stripe}:${column}`,
        page,
      });
    } catch (error) {
      dispatch({ type: "orc/metadata-failed", sessionId, error: errorMessage(error) });
    }
  };

  const loadAvroSchemaPage = async (
    sessionId: string,
    offset: number,
    fileReference?: string,
  ) => {
    const standalone = standaloneAvroIOFor(sessionId);
    if (standalone) {
      if (fileReference !== undefined) {
        throw new FormatFrontendError(
          "projectionTargetMismatch",
          "Standalone Avro structure cannot use a private file reference",
        );
      }
      return standalone.loadAvroSchemaPage(sessionId, offset);
    }
    if (!requirePaimonChildStructureForSession(
      formatFunctions,
      workspaceRef.current,
      sessionId,
      "paimon.child.avro.structure",
    )) return;
    if (!await admitPaimonChildReference(sessionId, fileReference, "avro")) return;
    try {
      const page = await inspectorApi.getAvroSchema(
        sessionId,
        offset,
        structureWindowRows(),
        fileReference,
      );
      const current = getSessionState(workspaceRef.current, sessionId);
      if (!current || !sessionIsLive(current)) return;
      if (fileReference) {
        const stillAddressed = Object.values(workspaceRef.current.tabs).some((tab) => (
          tab.kind === "file"
          && tab.sessionId === sessionId
          && addressedFileReference(tab.route) === fileReference
        ));
        if (!stillAddressed) return;
      }
      dispatch({
        type: "avro/schema-loaded",
        sessionId,
        subjectKey: parquetSubjectKey(fileReference),
        page,
      });
    } catch (error) {
      dispatch({ type: "orc/metadata-failed", sessionId, error: errorMessage(error) });
    }
  };

  const loadAvroBlockPage = async (
    sessionId: string,
    offset: number,
    fileReference?: string,
  ) => {
    const standalone = standaloneAvroIOFor(sessionId);
    if (standalone) {
      if (fileReference !== undefined) {
        throw new FormatFrontendError(
          "projectionTargetMismatch",
          "Standalone Avro structure cannot use a private file reference",
        );
      }
      return standalone.loadAvroBlockPage(sessionId, offset);
    }
    if (!requirePaimonChildStructureForSession(
      formatFunctions,
      workspaceRef.current,
      sessionId,
      "paimon.child.avro.structure",
    )) return;
    if (!await admitPaimonChildReference(sessionId, fileReference, "avro")) return;
    try {
      const page = await inspectorApi.getAvroBlocks(
        sessionId,
        offset,
        structureWindowRows(),
        fileReference,
      );
      const current = getSessionState(workspaceRef.current, sessionId);
      if (!current || !sessionIsLive(current)) return;
      if (fileReference) {
        const stillAddressed = Object.values(workspaceRef.current.tabs).some((tab) => (
          tab.kind === "file"
          && tab.sessionId === sessionId
          && addressedFileReference(tab.route) === fileReference
        ));
        if (!stillAddressed) return;
      }
      dispatch({
        type: "avro/blocks-loaded",
        sessionId,
        subjectKey: parquetSubjectKey(fileReference),
        page,
      });
    } catch (error) {
      dispatch({ type: "orc/metadata-failed", sessionId, error: errorMessage(error) });
    }
  };

  const paimonPageRetainsRawValue = (
    page: PaimonAccountPage,
    retainedValueReference: string,
  ): boolean => {
    if (page.items.some((item) => (
      item.retainedValueReference === retainedValueReference
    ))) return true;
    return page.kind === "dataFileIdentities"
      && page.items.some((item) => (
        "rawRetainedValueReference" in item.statistics
        && item.statistics.rawRetainedValueReference === retainedValueReference
      ));
  };

  const paimonRawValueOwner = (
    sessionId: string,
    retainedValueReference: string,
  ): PaimonTableRuntimeFunctionId | null => {
    const state = workspaceRef.current;
    const session = getSessionState(state, sessionId);
    if (!BUILD_FORMAT_PAIMON || session?.overview.targetKind !== "paimonTable" || !sessionIsLive(session)) {
      return null;
    }
    const currentRouteFunctions = new Set(
      Object.values(state.tabs).flatMap((tab) => {
        if (
          tab.kind !== "file"
          || tab.sessionId !== sessionId
          || tab.route.root !== "file"
          || tab.route.file.kind !== "paimonTable"
        ) return [];
        return [formatFunctions.projectRoute(tab.route.file).required.functionId];
      }),
    );
    const pages = [
      session.paimonCurrentRevision.routePage.committed,
      ...Object.values(session.paimonCurrentRevision.outlinePages),
    ];
    for (const page of pages) {
      if (!page || !paimonPageRetainsRawValue(page, retainedValueReference)) continue;
      const owner = paimonAccountFunctionId(page.kind);
      if (currentRouteFunctions.has(owner)) return owner;
    }
    return null;
  };

  const loadPaimonCurrentRevisionRawValue = async (
    sessionId: string,
    retainedValueReference: string,
  ) => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (session?.overview.targetKind !== "paimonTable" || !sessionIsLive(session)) return;
    const ownerFunctionId = paimonRawValueOwner(sessionId, retainedValueReference);
    if (
      ownerFunctionId === null
      || !requireSelectedFormatFunction(formatFunctions, ownerFunctionId)
    ) return;
    const targetRevision = session.overview.sourceRevision;
    sequences.metadata += 1;
    const requestId = `paimon-current-raw-${sequences.metadata}`;
    if (!dispatch({
      type: "paimon-current/raw-value-started",
      sessionId,
      targetRevision,
      retainedValueReference,
      requestId,
    })) return;
    const cached = session.paimonCurrentRevision.rawValueWindows[retainedValueReference];
    if (cached) {
      dispatch({
        type: "paimon-current/raw-value-loaded",
        sessionId,
        targetRevision,
        retainedValueReference,
        requestId,
        window: cached,
      });
      return;
    }
    try {
      const window = await inspectorApi.getPaimonRetainedValue(
        sessionId,
        retainedValueReference,
        0,
        0,
      );
      if (window.reference !== retainedValueReference || window.offset !== 0) {
        throw new Error("Retained raw window does not match its reference");
      }
      dispatch({
        type: "paimon-current/raw-value-loaded",
        sessionId,
        targetRevision,
        retainedValueReference,
        requestId,
        window,
      });
    } catch (error) {
      dispatch({
        type: "paimon-current/raw-value-failed",
        sessionId,
        targetRevision,
        retainedValueReference,
        requestId,
        error: errorMessage(error),
      });
    }
  };

  const loadPaimonOutlineStructure = async (
    sessionId: string,
    request: PaimonOutlineStructureRequest,
  ) => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (!BUILD_FORMAT_PAIMON || session?.overview.targetKind !== "paimonTable" || !sessionIsLive(session)) {
      return Promise.resolve();
    }
    const admission = paimonChildStructureAdmission(request.kind);
    if (!requireSelectedFormatFunction(
      formatFunctions,
      admission.functionId,
    )) return Promise.resolve();
    const targetRevision = session.overview.sourceRevision;
    const stillCurrent = () => {
      const current = getSessionState(workspaceRef.current, sessionId);
      return current?.overview.targetKind === "paimonTable"
        && current.overview.sourceRevision === targetRevision
        && sessionIsLive(current);
    };
    if (!await admitPaimonChildSource(
      sessionId,
      request.dataFile,
      admission.format,
      stillCurrent,
    )) return;
    if (!stillCurrent()) return;
    const requestKey = paimonOutlineStructureRequestKey(request);
    const coordinatorKey = metadataRequestKey(
      "paimonOutlineStructure",
      sessionId,
      targetRevision,
      requestKey,
    );
    return metadataRequests.run(
      `${sessionId}:paimon-outline-structure`,
      coordinatorKey,
      () => Boolean(getSessionState(workspaceRef.current, sessionId)
        ?.paimonOutlineStructure.pending[requestKey]),
      async () => {
        sequences.metadata += 1;
        const requestId = `paimon-outline-structure-${sequences.metadata}`;
        if (!dispatch({
          type: "paimon-outline/structure-started",
          sessionId,
          targetRevision,
          requestId,
          request,
        })) return;
        const fileReference = request.dataFile.fileReference;
        try {
          const result = await (async () => {
            switch (request.kind) {
              case "parquetRowGroups":
                return {
                  kind: request.kind,
                  page: await inspectorApi.getRowGroups(
                    sessionId,
                    request.offset,
                    structureWindowRows(),
                    fileReference,
                  ),
                };
              case "parquetColumnChunks":
                return {
                  kind: request.kind,
                  page: await inspectorApi.getColumnChunks(
                    sessionId,
                    request.rowGroup,
                    request.offset,
                    structureWindowRows(),
                    fileReference,
                  ),
                };
              case "parquetPages":
                return {
                  kind: request.kind,
                  page: await inspectorApi.getParquetPages(
                    sessionId,
                    request.rowGroup,
                    request.column,
                    request.offset,
                    structureWindowRows(),
                    fileReference,
                  ),
                };
              case "orcSchema":
                return {
                  kind: request.kind,
                  page: await inspectorApi.getOrcSchema(
                    sessionId,
                    request.offset,
                    structureWindowRows(),
                    fileReference,
                  ),
                };
              case "orcStripes":
                return {
                  kind: request.kind,
                  page: await inspectorApi.getOrcStripes(
                    sessionId,
                    request.offset,
                    structureWindowRows(),
                    fileReference,
                  ),
                };
              case "orcColumns":
                return {
                  kind: request.kind,
                  page: await inspectorApi.getOrcStripeColumns(
                    sessionId,
                    request.stripe,
                    request.offset,
                    structureWindowRows(),
                    fileReference,
                  ),
                };
              case "orcStreams":
                return {
                  kind: request.kind,
                  page: await inspectorApi.getOrcStreams(
                    sessionId,
                    request.stripe,
                    request.column,
                    request.offset,
                    structureWindowRows(),
                    fileReference,
                  ),
                };
              case "avroSchema":
                return {
                  kind: request.kind,
                  page: await inspectorApi.getAvroSchema(
                    sessionId,
                    request.offset,
                    structureWindowRows(),
                    fileReference,
                  ),
                };
              case "avroBlocks":
                return {
                  kind: request.kind,
                  page: await inspectorApi.getAvroBlocks(
                    sessionId,
                    request.offset,
                    structureWindowRows(),
                    fileReference,
                  ),
                };
            }
          })();
          dispatch({
            type: "paimon-outline/structure-loaded",
            sessionId,
            targetRevision,
            requestId,
            request,
            result,
          });
        } catch (error) {
          dispatch({
            type: "paimon-outline/structure-failed",
            sessionId,
            targetRevision,
            requestId,
            request,
            error: errorMessage(error),
          });
        }
      },
    );
  };

  const loadManifestPage = (
    sessionId: string,
    offset: number,
  ) => {
    if (!requirePaimonTableFunctionForSession(
      formatFunctions,
      workspaceRef.current,
      sessionId,
      "paimon.manifests",
    )) return Promise.resolve();
    const key = metadataRequestKey(
      "manifests",
      offset,
      structureWindowRows(),
    );
    return metadataRequests.run(
      sessionId,
      key,
      () => {
        const pending = getSessionState(workspaceRef.current, sessionId)
          ?.pendingMetadata;
        return pending?.kind === "manifests"
          && pending.offset === offset
          && pending.limit === structureWindowRows();
      },
      async () => {
        sequences.metadata += 1;
        const requestId = `metadata-${sequences.metadata}`;
        if (!dispatch({
          type: "metadata/manifests-started",
          sessionId,
          requestId,
          offset,
          limit: structureWindowRows(),
        })) return;
        try {
          const page = await inspectorApi.getPaimonManifests(
            sessionId,
            offset,
            structureWindowRows(),
          );
          dispatch({
            type: "metadata/manifests-loaded",
            sessionId,
            requestId,
            page,
          });
        } catch (error) {
          dispatch({
            type: "metadata/manifests-failed",
            sessionId,
            requestId,
            offset,
            limit: structureWindowRows(),
            error: errorMessage(error),
          });
        }
      },
    );
  };

  const loadManifestEntryPage = (
    sessionId: string,
    manifest: string,
    offset: number,
  ) => {
    if (!requirePaimonTableFunctionForSession(
      formatFunctions,
      workspaceRef.current,
      sessionId,
      "paimon.manifests",
    )) return Promise.resolve();
    const key = metadataRequestKey(
      "manifestEntries",
      manifest,
      offset,
      structureWindowRows(),
    );
    return metadataRequests.run(
      sessionId,
      key,
      () => {
        const pending = getSessionState(workspaceRef.current, sessionId)
          ?.pendingMetadata;
        return pending?.kind === "manifestEntries"
          && pending.manifest === manifest
          && pending.offset === offset
          && pending.limit === structureWindowRows();
      },
      async () => {
        sequences.metadata += 1;
        const requestId = `metadata-${sequences.metadata}`;
        if (!dispatch({
          type: "metadata/manifest-entries-started",
          sessionId,
          requestId,
          manifest,
          offset,
          limit: structureWindowRows(),
        })) return;
        try {
          const page = await inspectorApi.getPaimonManifestEntries(
            sessionId,
            manifest,
            offset,
            structureWindowRows(),
          );
          dispatch({
            type: "metadata/manifest-entries-loaded",
            sessionId,
            requestId,
            manifest,
            page,
          });
        } catch (error) {
          dispatch({
            type: "metadata/manifest-entries-failed",
            sessionId,
            requestId,
            manifest,
            offset,
            limit: structureWindowRows(),
            error: errorMessage(error),
          });
        }
      },
    );
  };

  const loadPreview = async (
    sessionId: string,
    tabId: string,
    scope: InspectionPreviewScope,
    offset: number,
  ) => {
    // Freeze the address and its display ancestry together. Table/layout scopes
    // read logical Paimon rows; admitted member files keep physical semantics.
    const workspace = workspaceRef.current;
    const tab = getTabState(workspace, tabId);
    const route = sessionTabRoute(tab);
    if (tab?.kind !== "file" || tab.sessionId !== sessionId || !route) return;
    const session = getSessionState(workspace, sessionId);
    if (
      !session
      || !sessionIsLive(session)
      || workspace.runningSessionIds.includes(sessionId)
      || readSessionStructure(session).pendingMetadata !== null
    ) return;
    const targetKind = session.overview.targetKind;
    const previewModule = route.root === "file"
      ? formatFunctions.frontendModule(route.file.kind)
      : null;
    const fileReference = addressedFileReference(route);
    const scopeKey = inspectionPreviewScopeKey(scope, fileReference);
    if (inspectionPreviewScopeKeyForRoute(route) !== scopeKey) return;
    const retainedPreview = readFilePreview(tab);
    if (
      retainedPreview?.loading
      && retainedPreview.scopeKey === scopeKey
      && retainedPreview.offset === offset
      && retainedPreview.limit === INLINE_PREVIEW_PAGE_SIZE
    ) return;
    const admissionToken = ++nextPreviewAdmissionToken;
    previewAdmissionTokenByTab.set(tab, admissionToken);
    const requestedRouteKey = inspectionRouteKey(route);
    const stillAdmitted = () => {
      const currentTab = getTabState(workspaceRef.current, tabId);
      return previewAdmissionTokenByTab.get(tab) === admissionToken
        && currentTab === tab
        && currentTab.kind === "file"
        && currentTab.sessionId === sessionId
        && inspectionRouteKey(currentTab.route) === requestedRouteKey;
    };
    if (!requireProjectedFormatRoute(formatFunctions, route)) return;
    const paimonDataFileRoute = BUILD_FORMAT_PAIMON && route.root === "file"
      && route.file.kind === "paimonTable"
      && route.file.page.page === "data-file"
      ? route.file.page
      : null;
    let resolvedPaimonChildFormat: PaimonDataFileFormat | null = null;
    let childResolutionError: unknown = null;
    if (paimonDataFileRoute) {
      // A route's nested shape is presentation state, not evidence of the
      // retained member format. Resolve every Paimon child against the Current
      // Revision pages first (the resolver checks route and Outline caches),
      // falling back to one membership read only when needed. Passing that
      // format into the Paimon projector makes a stale Parquet/ORC/Avro route a
      // contract failure before any Preview state or reader call.
      const projectedSession = projectSessionState(workspace, tabId, formatFunctions);
      if (projectedSession) {
        resolvedPaimonChildFormat = resolveRetainedPaimonChildFormat(
          projectedSession,
          paimonDataFileRoute,
        );
      }
      const identityReference = paimonDataFileRoute.dataFileIdentityReference;
      const matchesIdentity = (
        item: import("../types").PaimonDataFileIdentityItem,
      ) => item.fileReference === fileReference
        && (!identityReference
          || item.dataFileIdentityReference === identityReference);
      if (fileReference && resolvedPaimonChildFormat === null) {
        let resolved: PaimonPreviewIdentityResult = null;
        const candidate = projectPaimonPreview(
          formatFunctions,
          paimonDataFileRoute,
          null,
        );
        if (candidate.kind === "function") {
          if (!requireProjectedFormatAction(formatFunctions, candidate)) return;
        } else if (candidate.kind !== "unresolved") {
          return;
        }

        let flight = paimonPreviewIdentityFlights.get(tabId);
        if (
          !flight
          || flight.routeKey !== requestedRouteKey
          || flight.tabSnapshot !== tab
        ) {
          const flightStillRelevant = () => {
            const currentTab = getTabState(workspaceRef.current, tabId);
            return currentTab === tab
              && currentTab.kind === "file"
              && currentTab.sessionId === sessionId
              && inspectionRouteKey(currentTab.route) === requestedRouteKey;
          };
          const promise = findPaimonDataFileIdentityPageBy(
            sessionId,
            matchesIdentity,
            flightStillRelevant,
            "validateOnly",
          );
          flight = { routeKey: requestedRouteKey, tabSnapshot: tab, promise };
          paimonPreviewIdentityFlights.set(tabId, flight);
          const clearFlight = () => {
            if (paimonPreviewIdentityFlights.get(tabId) === flight) {
              paimonPreviewIdentityFlights.delete(tabId);
            }
          };
          void promise.then(clearFlight, clearFlight);
        }
        try {
          resolved = await flight.promise;
        } catch (error) {
          childResolutionError = error;
        }
        if (!stillAdmitted()) return;
        if (resolved) {
          resolvedPaimonChildFormat = resolved.item.fileFormat;
        }
      }
    }

    const modulePreviewProjection = route.root === "file"
      ? previewModule?.projectPreview?.(route.file, formatFunctions)
      : undefined;
    const previewProjection = modulePreviewProjection ?? (route.root !== "file"
      ? null
      : BUILD_FORMAT_PAIMON && route.file.kind === "paimonTable"
          ? projectPaimonPreview(
              formatFunctions,
              route.file.page,
              resolvedPaimonChildFormat,
            )
          : null);
    if (previewProjection?.kind === "function") {
      if (!requireProjectedFormatAction(formatFunctions, previewProjection)) return;
    } else if (previewProjection && previewProjection.kind !== "unresolved") {
      return;
    }
    if (!stillAdmitted()) return;

    // The standalone plugin's frontend lease fences late publication. Native
    // Job cancellation and the table-owned child adapters keep their owners.
    const lifetime = targetKind === "parquetFile"
      ? lifetimes.acquireTab(sessionId, tabId) : null;
    if (targetKind === "parquetFile" && !lifetime) return;
    sequences.preview += 1;
    const requestId = `preview-${sequences.preview}`;
    const feedbackContext = targetKind === "parquetFile"
      ? enabledPluginPerformanceContext("dataPreview", session.overview.worker?.workerGroupId,
        requestId, session.overview.worker?.epochReference)
      : undefined;
    const feedbackKey = `feedback:${requestId}`;
    pluginRenderPerformance.arm(feedbackContext,
      { key: feedbackKey, kind: "feedback" }, pluginPerformanceNow(feedbackContext));
    if (!dispatch({
      type: "preview/started",
      sessionId,
      tabId,
      requestId,
      scope,
      scopeKey,
      scopeDisplay: inspectionPreviewScopeDisplayForRoute(route),
      offset,
      limit: INLINE_PREVIEW_PAGE_SIZE,
    })) {
      pluginRenderPerformance.expire(feedbackKey, "admissionRejected", "failed");
      lifetime?.release();
      return;
    }
    try {
      if (childResolutionError) throw childResolutionError;
      if (
        paimonDataFileRoute
        && (
          resolvedPaimonChildFormat === null
          || resolvedPaimonChildFormat === "unknown"
        )
      ) {
        throw new Error("This data file has no retained readable format for Preview.");
      }
      const paimonPhysical = route.root === "file"
        && route.file.kind === "paimonTable"
        && route.file.page.page === "data-file"
        ? route.file.page.physical
        : null;
      const icebergPhysical = route.root === "file"
        && route.file.kind === "icebergTable"
        && route.file.page.page === "file-identity"
        ? route.file.page.physical
        : null;
      let tablePhysicalKind = (paimonPhysical ?? icebergPhysical)?.kind;
      if (resolvedPaimonChildFormat === "orc") tablePhysicalKind = "orcFile";
      else if (resolvedPaimonChildFormat === "avro") tablePhysicalKind = "avroFile";
      if (targetKind === "csvFile" && !previewModule?.readPreview) {
        throw new FormatFrontendError(
          "incompleteModuleOwnership",
          "Selected CSV frontend has no Preview reader",
        );
      }
      if (targetKind === "parquetFile" && !previewModule?.readScopedPreview) {
        throw new FormatFrontendError(
          "incompleteModuleOwnership",
          "Selected Parquet frontend has no scoped Preview reader",
        );
      }
      if (targetKind === "parquetFile" && route.root !== "file") {
        throw new FormatFrontendError("projectionTargetMismatch", "Parquet Preview needs a File route");
      }
      let readRowsIssued = false;
      const data = targetKind === "parquetFile" && previewModule?.readScopedPreview
        && route.root === "file" && lifetime
        ? await previewModule.readScopedPreview({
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
              if (scope.kind === "paimon") {
                throw new FormatFrontendError("projectionTargetMismatch", "Parquet Preview scope is invalid");
              }
              return inspectorApi.previewParquetData(
                sessionId, scope, offset, INLINE_PREVIEW_PAGE_SIZE, undefined, requestId,
              );
            },
          })
        : previewModule?.readPreview && route.root === "file"
        ? await previewModule.readPreview({
            sessionId,
            route: route.file,
            scope,
            offset,
            limit: INLINE_PREVIEW_PAGE_SIZE,
            diagnosticAttemptId: requestId,
          })
        : scope.kind === "paimon"
        ? await inspectorApi.previewPaimonRows(sessionId, scope.scope, offset, INLINE_PREVIEW_PAGE_SIZE)
        : targetKind === "orcFile" || tablePhysicalKind === "orcFile"
        ? await inspectorApi.previewOrcData(
            sessionId,
            offset,
            INLINE_PREVIEW_PAGE_SIZE,
            fileReference,
          )
        : targetKind === "avroFile" || tablePhysicalKind === "avroFile"
          ? await inspectorApi.previewAvroData(
              sessionId,
              offset,
              INLINE_PREVIEW_PAGE_SIZE,
              fileReference,
            )
          : fileReference && scope.kind === "file" && targetKind === "paimonTable"
              ? await inspectorApi.previewPaimonFileRows(
                  sessionId,
                  fileReference,
                  offset,
                  INLINE_PREVIEW_PAGE_SIZE,
                )
              : await inspectorApi.previewParquetData(
                  sessionId,
                  scope,
                  offset,
                  INLINE_PREVIEW_PAGE_SIZE,
                  fileReference,
                  requestId,
                );
      if (lifetime && !lifetime.current()) {
        pluginRenderPerformance.expire(feedbackKey, "leaseRevoked", "canceled");
        return;
      }
      pluginRenderPerformance.expire(feedbackKey, "feedbackSuperseded", "canceled");
      const performanceContext = targetKind === "parquetFile"
        ? enabledPluginPerformanceContext("dataPreview", session.overview.worker?.workerGroupId,
          requestId, session.overview.worker?.epochReference)
        : undefined;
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
        data: data.kind === "rows" && targetKind === "paimonTable"
          && fileReference && (tablePhysicalKind === "orcFile" || tablePhysicalKind === "avroFile")
          ? { ...data, semantics: "physicalFileRows" }
          : data,
      });
      observePluginPerformance(performanceContext, "statePublish", publishStartedAt,
        { outcome: published ? "observed" : "failed" });
      if (!published) pluginRenderPerformance.expire(requestId, "publicationRejected", "failed");
    } catch (error) {
      if (lifetime && !lifetime.current()) {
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
      lifetime?.release();
    }
  };

  /**
   * The decoder's own file-level reading for a nested subject, fetched once.
   *
   * It costs an IPC round trip and no I/O — the child was staged whole at table
   * open — but a nested Route changes on every drill, so this is guarded on the
   * metadata already held for that subject rather than re-asked per page.
   */
  const ensureNestedFileEvidence = async (
    sessionId: string,
    subjectKey: string,
    fileReference: string,
    kind: "orcFile" | "avroFile",
  ) => {
    if (!requirePaimonChildStructureForSession(
      formatFunctions,
      workspaceRef.current,
      sessionId,
      kind === "orcFile"
        ? "paimon.child.orc.structure"
        : "paimon.child.avro.structure",
    )) return false;
    if (!await admitPaimonChildReference(
      sessionId,
      fileReference,
      kind === "orcFile" ? "orc" : "avro",
    )) return false;
    const metadata = getSessionState(workspaceRef.current, sessionId)?.metadata;
    if (metadata?.formatSubjectKey === subjectKey) {
      const held = kind === "orcFile" ? metadata.orcFileEvidence : metadata.avroFileEvidence;
      if (held) return true;
    }
    const value = kind === "orcFile"
      ? await inspectorApi.getOrcFileEvidence(sessionId, fileReference)
      : await inspectorApi.getAvroFileEvidence(sessionId, fileReference);
    // The same staleness guard every loader in this file applies after its
    // await, and here it is load-bearing twice over: the reducer keys a
    // `formatMetadataForSubject` reset on this subjectKey, so a response
    // landing after the reader moved to another data file would not merely be
    // ignored — it would wipe the newer subject's evidence and windows, and
    // nothing refetches them until the next navigation.
    const current = getSessionState(workspaceRef.current, sessionId);
    if (!current || !sessionIsLive(current)) return false;
    const stillAddressed = Object.values(workspaceRef.current.tabs).some((tab) => (
      tab.kind === "file"
      && tab.sessionId === sessionId
      && addressedFileReference(tab.route) === fileReference
    ));
    if (!stillAddressed) return false;
    return dispatch({
      type: "format/file-evidence-loaded",
      sessionId,
      subjectKey,
      evidence: kind === "orcFile"
        ? { kind: "orcFile", value: value as Awaited<ReturnType<typeof inspectorApi.getOrcFileEvidence>> }
        : { kind: "avroFile", value: value as Awaited<ReturnType<typeof inspectorApi.getAvroFileEvidence>> },
    });
  };

  const ensureLegacyRouteData = async (
    sessionId: string,
    route: InspectionRoute,
  ) => {
    if (route.root !== "file") return;
    if (route.file.kind === "parquetFile") {
      await parquetIO.ensureRouteData(sessionId, route);
      return;
    }
    if (route.file.kind === "orcFile") {
      const standalone = standaloneOrcIOFor(sessionId);
      if (standalone) await standalone.ensureRouteData(sessionId, route);
      return;
    }
    if (route.file.kind === "avroFile") {
      const standalone = standaloneAvroIOFor(sessionId);
      if (standalone) await standalone.ensureRouteData(sessionId, route);
      return;
    }
    if (route.file.kind === "csvFile") {
      const standalone = standaloneCsvIOFor(sessionId);
      if (standalone) await standalone.ensureRouteData(sessionId, route);
      return;
    }
    if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
    if (!requireProjectedFormatRoute(formatFunctions, route)) return;
    // Before the level windows, because the picture is what the page states
    // first. Await the admission step so a Paimon member cannot start a
    // Quick Look read from stale Route shape before retained-format validation.
    await ensureQuickLook(sessionId, route);
    if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
    const icebergPage = BUILD_FORMAT_ICEBERG && route.file.kind === "icebergTable" ? route.file.page : null;
    if (icebergPage) {
      const session = getSessionState(workspaceRef.current, sessionId);
      if (!session?.icebergRevision.root) await loadIcebergRevisionRoot(sessionId);
      const request = icebergPageRequestForRoute(route);
      const current = getSessionState(workspaceRef.current, sessionId)
        ?.icebergRevision.routePage.committed;
      if (
        request
        && (
          !current
          || current.kind !== request.kind
          || current.parentRef !== request.parentRef
          || BigInt(current.offset) !== (
            BigInt(request.offset) > BigInt(current.total)
              ? BigInt(current.total)
              : BigInt(request.offset)
          )
        )
      ) await loadIcebergPage(sessionId, request);
      if (icebergPage.page === "retained-value") {
        await loadIcebergRetainedValue(sessionId, {
          valueRef: icebergPage.valueRef,
          offset: 0,
          length: 65_536,
        });
        return;
      }
      if (icebergPage.page !== "file-identity") return;
      if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
      const fileReference = icebergPage.fileRef ?? undefined;
      if (!fileReference) return;
      const identityPage = getSessionState(workspaceRef.current, sessionId)
        ?.icebergRevision.routePage.committed;
      const identity = identityPage?.kind === "fileIdentities"
        ? identityPage.items.find((item) => (
            item.kind === "fileIdentity" && item.fileIdentityRef === icebergPage.identityRef
          ))
        : null;
      const fileFormat = icebergPage.fileFormat
        ?? (identity?.kind === "fileIdentity" ? identity.fileFormat : undefined);
      const physical = icebergPage.physical;
      if (physical?.kind === "avroFile") {
        try {
          await ensureNestedFileEvidence(
            sessionId,
            parquetSubjectKey(fileReference),
            fileReference,
            "avroFile",
          );
          if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
          const [header, schema, blocks] = await Promise.all([
            inspectorApi.getAvroHeader(sessionId, fileReference),
            inspectorApi.getAvroSchema(sessionId, 0, structureWindowRows(), fileReference),
            inspectorApi.getAvroBlocks(sessionId, 0, structureWindowRows(), fileReference),
          ]);
          if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
          dispatch({
            type: "avro/structure-loaded",
            sessionId,
            subjectKey: parquetSubjectKey(fileReference),
            header,
            schema,
            blocks,
          });
        } catch (error) {
          if (error instanceof FormatFrontendError) throw error;
          dispatch({ type: "orc/metadata-failed", sessionId, error: errorMessage(error) });
        }
        return;
      }
      if (physical?.kind === "orcFile") {
        const page = physical.page;
        const subjectKey = parquetSubjectKey(fileReference);
        try {
          await ensureNestedFileEvidence(sessionId, subjectKey, fileReference, "orcFile");
          if (page.page === "overview" || page.page === "schema") {
            await loadOrcSchemaPage(sessionId, 0, fileReference);
          }
          if (page.page === "overview" || page.page === "stripes") {
            await loadOrcStripePage(sessionId, 0, fileReference);
          } else if (page.page === "stripe") {
            const [columns, streams] = await Promise.all([
              inspectorApi.getOrcStripeColumns(
                sessionId,
                page.stripe,
                0,
                structureWindowRows(),
                fileReference,
              ),
              inspectorApi.getOrcStreams(
                sessionId,
                page.stripe,
                undefined,
                0,
                structureWindowRows(),
                fileReference,
              ),
            ]);
            if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
            dispatch({
              type: "orc/columns-loaded",
              sessionId,
              subjectKey,
              stripe: page.stripe,
              page: columns,
            });
            dispatch({
              type: "orc/streams-loaded",
              sessionId,
              subjectKey,
              key: `${page.stripe}:all`,
              page: streams,
            });
          } else if (page.page === "column") {
            await loadOrcStreamPage(
              sessionId,
              page.stripe,
              page.column,
              fileReference,
            );
          } else if (page.page === "stream" || page.page === "stream-stored-payload") {
            const streams = await inspectorApi.getOrcStreams(
              sessionId,
              page.stripe,
              undefined,
              0,
              structureWindowRows(),
              fileReference,
            );
            if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
            dispatch({
              type: "orc/streams-loaded",
              sessionId,
              subjectKey,
              key: `${page.stripe}:all`,
              page: streams,
            });
          }
        } catch (error) {
          dispatch({ type: "orc/metadata-failed", sessionId, error: errorMessage(error) });
        }
        return;
      }
      if (!physical && (fileFormat === "orc" || fileFormat === "avro")) {
        try {
          await ensureNestedFileEvidence(
            sessionId,
            parquetSubjectKey(fileReference),
            fileReference,
            fileFormat === "orc" ? "orcFile" : "avroFile",
          );
        } catch (error) {
          dispatch({ type: "orc/metadata-failed", sessionId, error: errorMessage(error) });
        }
        return;
      }
      if (!physical && fileFormat === "parquet" && icebergPage.within === null) {
        const currentSession = getSessionState(workspaceRef.current, sessionId);
        if (
          currentSession?.metadata.parquetSubjectKey !== parquetSubjectKey(fileReference)
          || currentSession.metadata.rowGroups.length === 0
        ) await loadRowGroupPage(sessionId, 0, fileReference);
        return;
      }
    }
    const paimonPage = route.file.kind === "paimonTable" ? route.file.page : null;
    if (paimonPage) {
      if (paimonPage.page === "snapshot" || paimonPage.page === "schema") {
        if (!getSessionState(workspaceRef.current, sessionId)?.paimonCurrentRevision.root) {
          await loadPaimonCurrentRevisionRoot(sessionId);
        }
        await loadPaimonCurrentRevisionText(
          sessionId,
          paimonPage.page === "snapshot" ? "snapshotJson" : "schemaJson",
        );
        return;
      }
      const current = getSessionState(workspaceRef.current, sessionId)
        ?.paimonCurrentRevision.routePage.committed;
      const requested = paimonAccountRequestForRoute(route);
      const currentRequest = current && {
        kind: current.kind,
        parent: current.parent,
        offset: current.offset,
        limit: current.limit,
      };
      const accountRequest = requested
        && (!currentRequest || !samePaimonAccountPageRequest(currentRequest, requested))
        ? requested
        : null;
      if (accountRequest) await loadPaimonAccountPage(sessionId, accountRequest);
      if (paimonPage.page !== "data-file") return;
      if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
      const fileReference = paimonPage.fileReference ?? undefined;
      const physical = paimonPage.physical;
      if (fileReference && physical?.kind === "avroFile") {
        try {
          if (!await ensureNestedFileEvidence(
            sessionId,
            parquetSubjectKey(fileReference),
            fileReference,
            "avroFile",
          )) return;
          if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
          const [header, schema, blocks] = await Promise.all([
            inspectorApi.getAvroHeader(sessionId, fileReference),
            inspectorApi.getAvroSchema(sessionId, 0, structureWindowRows(), fileReference),
            inspectorApi.getAvroBlocks(sessionId, 0, structureWindowRows(), fileReference),
          ]);
          if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
          dispatch({
            type: "avro/structure-loaded",
            sessionId,
            subjectKey: parquetSubjectKey(fileReference),
            header,
            schema,
            blocks,
          });
        } catch (error) {
          if (error instanceof FormatFrontendError) throw error;
          dispatch({ type: "orc/metadata-failed", sessionId, error: errorMessage(error) });
        }
        return;
      }
      if (fileReference && physical?.kind === "orcFile") {
        const page = physical.page;
        const subjectKey = parquetSubjectKey(fileReference);
        try {
          if (!await ensureNestedFileEvidence(
            sessionId,
            subjectKey,
            fileReference,
            "orcFile",
          )) return;
          if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
          if (page.page === "overview" || page.page === "schema") {
            await loadOrcSchemaPage(sessionId, 0, fileReference);
          }
          if (page.page === "overview" || page.page === "stripes") {
            await loadOrcStripePage(sessionId, 0, fileReference);
          } else if (page.page === "stripe") {
            const [columns, streams] = await Promise.all([
              inspectorApi.getOrcStripeColumns(sessionId, page.stripe, 0, structureWindowRows(), fileReference),
              inspectorApi.getOrcStreams(sessionId, page.stripe, undefined, 0, structureWindowRows(), fileReference),
            ]);
            if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
            dispatch({ type: "orc/columns-loaded", sessionId, subjectKey, stripe: page.stripe, page: columns });
            dispatch({ type: "orc/streams-loaded", sessionId, subjectKey, key: `${page.stripe}:all`, page: streams });
          } else if (page.page === "column") {
            const streams = await inspectorApi.getOrcStreams(
              sessionId,
              page.stripe,
              page.column,
              0,
              structureWindowRows(),
              fileReference,
            );
            if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
            dispatch({ type: "orc/streams-loaded", sessionId, subjectKey, key: `${page.stripe}:${page.column}`, page: streams });
          } else if (page.page === "stream" || page.page === "stream-stored-payload") {
            const streams = await inspectorApi.getOrcStreams(
              sessionId,
              page.stripe,
              undefined,
              0,
              structureWindowRows(),
              fileReference,
            );
            if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
            dispatch({ type: "orc/streams-loaded", sessionId, subjectKey, key: `${page.stripe}:all`, page: streams });
          }
        } catch (error) {
          if (error instanceof FormatFrontendError) throw error;
          dispatch({ type: "orc/metadata-failed", sessionId, error: errorMessage(error) });
        }
        return;
      }
      const identityPage = getSessionState(workspaceRef.current, sessionId)
        ?.paimonCurrentRevision.routePage.committed;
      const identity = identityPage?.kind === "dataFileIdentities"
        ? identityPage.items.find((item) => (
            item.dataFileIdentityReference === paimonPage.dataFileIdentityReference
          ))
        : undefined;
      // The data file page IS the file's page, so it states what the decoder
      // read beside what the Revision declares — and that needs fetching on
      // this Route, not only on the listings inside it.
      if (
        fileReference
        && !physical
        && (identity?.fileFormat === "orc" || identity?.fileFormat === "avro")
        && identity.structureAvailability.status === "available"
      ) {
        try {
          await ensureNestedFileEvidence(
            sessionId,
            parquetSubjectKey(fileReference),
            fileReference,
            identity.fileFormat === "orc" ? "orcFile" : "avroFile",
          );
        } catch (error) {
          if (error instanceof FormatFrontendError) throw error;
          dispatch({ type: "orc/metadata-failed", sessionId, error: errorMessage(error) });
        }
        return;
      }
      if (
        fileReference
        && !physical
        && identity?.fileFormat === "parquet"
        && identity.structureAvailability.status === "available"
        && paimonPage.within === null
      ) {
        const session = getSessionState(workspaceRef.current, sessionId);
        const metadata = session ? readSessionStructure(session).metadata : null;
        if (
          metadata?.parquetSubjectKey !== parquetSubjectKey(fileReference)
          || metadata.rowGroups.length === 0
        ) {
          await loadRowGroupPage(sessionId, 0, fileReference);
        }
        return;
      }
    }
    await ensurePrivateParquetRoute(sessionId, route);
  };

  async function ensurePrivateParquetRoute(sessionId: string, route: InspectionRoute): Promise<void> {
    const fileRoute = addressedParquetPage(route);
    const fileReference = addressedFileReference(route);
    if (!fileReference || !inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
    if (!fileRoute || fileRoute.page === "overview" || fileRoute.page === "schema"
      || fileRoute.page === "schema-field" || fileRoute.page === "row-groups") {
      const held = getSessionState(workspaceRef.current, sessionId);
      const metadata = held ? readSessionStructure(held).metadata : null;
      if (metadata?.parquetSubjectKey !== parquetSubjectKey(fileReference)
        || metadata.rowGroups.length === 0) {
        await loadRowGroupPage(sessionId, 0, fileReference);
      }
      return;
    }
    if (
      !fileRoute
      || (
        fileRoute.page !== "row-group"
        && fileRoute.page !== "column-chunk"
        && fileRoute.page !== "page"
        && fileRoute.page !== "page-stored-payload"
      )
    ) return;
    let session = getSessionState(workspaceRef.current, sessionId);
    if (!session) return;
    const subjectKey = parquetSubjectKey(fileReference);
    const offset = Math.floor(fileRoute.rowGroup / structureWindowRows())
      * structureWindowRows();
    let metadata = readSessionStructure(session).metadata;
    const groupLoaded = metadata.parquetSubjectKey === subjectKey
      && metadata.rowGroups.some(
        (group) => group.ordinal === fileRoute.rowGroup,
      );
    if (!groupLoaded) {
      await loadRowGroupPage(sessionId, offset, fileReference);
      if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
      session = getSessionState(workspaceRef.current, sessionId);
      if (
        !session
        || !readSessionStructure(session).metadata.rowGroups.some(
          (group) => group.ordinal === fileRoute.rowGroup,
        )
      ) return;
    }
    const requestedColumn = fileRoute.page === "column-chunk"
      || fileRoute.page === "page"
      || fileRoute.page === "page-stored-payload"
      ? fileRoute.column
      : null;
    metadata = readSessionStructure(session).metadata;
    const loadedColumns = metadata.parquetSubjectKey === subjectKey
      ? metadata.columnChunks[fileRoute.rowGroup]
      : undefined;
    const columnLoaded = requestedColumn === null
      ? Boolean(loadedColumns)
      : loadedColumns?.items.some(
          (column) => column.ordinal === requestedColumn,
        ) ?? false;
    if (!columnLoaded) {
      const columnOffset = requestedColumn === null
        ? 0
        : Math.floor(requestedColumn / structureWindowRows())
          * structureWindowRows();
      await loadColumnChunkPage(
        sessionId,
        fileRoute.rowGroup,
        columnOffset,
        fileReference,
      );
      if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
      const refreshedColumns = getSessionState(workspaceRef.current, sessionId)
        ?.metadata;
      if (
        refreshedColumns?.parquetSubjectKey !== subjectKey
        || (requestedColumn === null
          ? !refreshedColumns.columnChunks[fileRoute.rowGroup]
          : !refreshedColumns.columnChunks[fileRoute.rowGroup]?.items.some(
              (column) => column.ordinal === requestedColumn,
            ))
      ) return;
    }
    if (
      fileRoute.page === "column-chunk"
      || fileRoute.page === "page"
      || fileRoute.page === "page-stored-payload"
    ) {
      const pageKey = parquetPageCollectionKey(
        fileRoute.rowGroup,
        fileRoute.column,
      );
      const refreshedMetadata = getSessionState(workspaceRef.current, sessionId)
        ?.metadata;
      const loaded = refreshedMetadata?.parquetSubjectKey === subjectKey
        ? refreshedMetadata.pages[pageKey]
        : undefined;
      const requestedPage = fileRoute.page === "page"
        || fileRoute.page === "page-stored-payload"
        ? fileRoute.parquetPage
        : 0;
      const inWindow = loaded?.items.some((page) => page.ordinal === requestedPage);
      if (!inWindow) {
        await loadParquetPagePage(
          sessionId,
          route,
          fileRoute.rowGroup,
          fileRoute.column,
          windowOffsetFor(requestedPage, structureWindowRows()),
        );
      }
    }
  }

  const deltaIO = (BUILD_FORMAT_DELTA
    ? createLegacySessionIO(bundledFormatFrontendModule("deltaTable"), formatIORuntime)
    : undefined) as DeltaSessionIO | undefined;
  const hudiIO = (BUILD_FORMAT_HUDI
    ? createLegacySessionIO(bundledFormatFrontendModule("hudiTable"), formatIORuntime)
    : undefined) as HudiSessionIO | undefined;
  const loadDeltaRevisionRoot = (sessionId: string) => deltaIO?.loadRevisionRoot(sessionId) ?? Promise.resolve();
  const loadDeltaPage = (sessionId: string, request: DeltaPageRequest, owner: "route" | "outline" = "route") => deltaIO?.loadRevisionPage(sessionId, request, owner) ?? Promise.resolve();
  const loadDeltaRetainedRaw = (sessionId: string, request: DeltaRetainedRawRequest) => deltaIO?.loadRetainedRaw(sessionId, request) ?? Promise.resolve();
  const loadHudiRevisionRoot = (sessionId: string) => hudiIO?.loadRevisionRoot(sessionId) ?? Promise.resolve();
  const loadHudiPage = (sessionId: string, request: HudiPageRequest, owner: "route" | "outline" = "route") => hudiIO?.loadRevisionPage(sessionId, request, owner) ?? Promise.resolve();
  const loadHudiRaw = (sessionId: string, request: HudiRawRequest) => hudiIO?.loadRetainedRaw(sessionId, request) ?? Promise.resolve();

  const icebergIORuntime: IcebergSessionIORuntime = {
    ...formatIORuntime,
    delegateIcebergRouteData: ensureLegacyRouteData,
  };
  const selectedIcebergIO = BUILD_FORMAT_ICEBERG
    ? createLegacySessionIO(bundledFormatFrontendModule("icebergTable"), icebergIORuntime)
    : undefined;
  const icebergIOFor = (sessionId: string) => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (session?.overview.targetKind !== "icebergTable") return null;
    if (!selectedIcebergIO) {
      throw new FormatFrontendError(
        "incompleteModuleOwnership",
        "Selected Iceberg frontend has no Session I/O contribution",
      );
    }
    return selectedIcebergIO;
  };
  const paimonIORuntime: PaimonSessionIORuntime = {
    ...formatIORuntime,
    delegatePaimonRouteData: ensureLegacyRouteData,
  };
  const selectedPaimonIO = (BUILD_FORMAT_PAIMON
    ? createLegacySessionIO(bundledFormatFrontendModule("paimonTable"), paimonIORuntime)
    : undefined) as PaimonSessionIO | undefined;
  const paimonIOFor = (sessionId: string): PaimonSessionIO | null => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (session?.overview.targetKind !== "paimonTable") return null;
    if (!selectedPaimonIO) {
      throw new FormatFrontendError(
        "incompleteModuleOwnership",
        "Selected Paimon frontend has no Session I/O contribution",
      );
    }
    return selectedPaimonIO;
  };
  const ensureRouteData = async (
    sessionId: string,
    route: InspectionRoute,
  ) => {
    const target = getSessionState(workspaceRef.current, sessionId)?.overview.targetKind;
    if (target === "deltaTable" || target === "hudiTable") {
      const io = target === "deltaTable" ? deltaIO : hudiIO;
      if (!io) throw new FormatFrontendError("incompleteModuleOwnership", `Selected ${target} frontend has no Session I/O contribution`);
      return io.ensureRouteData(sessionId, route);
    }
    const iceberg = icebergIOFor(sessionId);
    if (iceberg) return iceberg.ensureRouteData(sessionId, route);
    const paimon = paimonIOFor(sessionId);
    if (paimon) return paimon.ensureRouteData(sessionId, route);
    return ensureLegacyRouteData(sessionId, route);
  };

  const initializeSession = async (
    sessionId: string,
    route: InspectionRoute,
  ) => {
    // Branch on what the Session is, not on what the Route claims to be. A
    // Route built for the wrong kind would otherwise send the whole
    // initialisation down the wrong path and leave the target looking empty.
    const targetKind = getSessionState(workspaceRef.current, sessionId)
      ?.overview.targetKind;
    if (targetKind === "parquetFile") {
      await parquetIO.initializeSession(sessionId, route);
      return;
    }
    if (
      route.root === "file"
      && targetKind === "paimonTable"
      && route.file.kind === "paimonTable"
      && !requireProjectedFormatRoute(formatFunctions, route)
    ) return;
    if (targetKind === "paimonTable") {
      const paimon = paimonIOFor(sessionId);
      if (paimon) await paimon.initializeSession(sessionId, route);
      return;
    }
    if (BUILD_FORMAT_ICEBERG && targetKind === "icebergTable") {
      const iceberg = icebergIOFor(sessionId);
      if (iceberg) await iceberg.initializeSession(sessionId, route);
      return;
    }
    if (targetKind === "deltaTable" || targetKind === "hudiTable") {
      await ensureRouteData(sessionId, route);
      return;
    }
    if (targetKind === "orcFile") {
      const standalone = standaloneOrcIOFor(sessionId);
      if (standalone) await standalone.initializeSession(sessionId, route);
      return;
    }
    if (targetKind === "avroFile") {
      const standalone = standaloneAvroIOFor(sessionId);
      if (standalone) await standalone.initializeSession(sessionId, route);
      return;
    }
    if (targetKind === "csvFile") {
      const standalone = standaloneCsvIOFor(sessionId);
      if (standalone) await standalone.initializeSession(sessionId, route);
      return;
    }
  };

  const introspectOrcStream = async (
    sessionId: string,
    tabId: string,
    stripe: number,
    stream: number,
    fileReference?: string,
    offset = 0,
  ) => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (!session || !sessionIsLive(session)) return;
    const standalone = standaloneOrcIOFor(sessionId);
    if (standalone) {
      if (fileReference !== undefined) {
        throw new FormatFrontendError(
          "projectionTargetMismatch",
          "Standalone ORC Introspect cannot use a private file reference",
        );
      }
      return standalone.introspectOrcStream(
        sessionId,
        tabId,
        stripe,
        stream,
        offset,
      );
    }
    if (session.overview.targetKind === "icebergTable") {
      const tab = getTabState(workspaceRef.current, tabId);
      if (
        tab?.kind !== "file"
        || tab.sessionId !== sessionId
        || tab.route.root !== "file"
        || tab.route.file.kind !== "icebergTable"
      ) return;
      const action = bundledFormatFrontendModule(
        "icebergTable",
      ).projectStreamIntrospect?.(tab.route.file, formatFunctions);
      if (!action || !requireProjectedFormatAction(formatFunctions, action)) return;
    }
    if (BUILD_FORMAT_PAIMON && session.overview.targetKind === "paimonTable") {
      const tab = getTabState(workspaceRef.current, tabId);
      if (
        tab?.kind !== "file"
        || tab.sessionId !== sessionId
        || tab.route.root !== "file"
        || tab.route.file.kind !== "paimonTable"
        || tab.route.file.page.page !== "data-file"
        || !requireProjectedFormatAction(
          formatFunctions,
          projectPaimonOrcStreamIntrospect(
            formatFunctions,
            tab.route.file.page,
          ),
        )
      ) return;
      if (!await admitPaimonChildSource(
        sessionId,
        tab.route.file.page,
        "orc",
      )) return;
    }
    const subjectKey = parquetSubjectKey(fileReference);
    const key = `${stripe}:${stream}`;
    const requestId = `orc-stream-detail-${++sequences.metadata}`;
    const retained = getSessionState(workspaceRef.current, sessionId)?.metadata;
    const retainedDetail = retained?.formatSubjectKey === subjectKey
      && retained.orcStreamDetails[key]?.storageEntries.offset === offset
      ? retained.orcStreamDetails[key]
      : undefined;
    const started = dispatch({
      type: "orc/stream-detail-started",
      sessionId,
      tabId,
      requestId,
      subjectKey,
      stripe,
      stream,
      offset,
      limit: structureWindowRows(),
    });
    if (!started) return;
    if (retainedDetail) {
      dispatch({
        type: "orc/stream-detail-loaded",
        sessionId,
        tabId,
        requestId,
        subjectKey,
        key,
        detail: retainedDetail,
      });
      return;
    }
    try {
      const detail = await inspectorApi.introspectOrcStream(
        sessionId,
        stripe,
        stream,
        fileReference,
        offset,
        structureWindowRows(),
      );
      dispatch({
        type: "orc/stream-detail-loaded",
        sessionId,
        tabId,
        requestId,
        subjectKey,
        key,
        detail,
      });
    } catch (error) {
      dispatch({
        type: "orc/stream-detail-failed",
        sessionId,
        tabId,
        requestId,
        subjectKey,
        stripe,
        stream,
        offset,
        limit: structureWindowRows(),
        error: errorMessage(error),
      });
    }
  };

  const introspectAvroBlock = async (
    sessionId: string,
    tabId: string,
    block: number,
    fileReference?: string,
  ) => {
    const standalone = standaloneAvroIOFor(sessionId);
    if (standalone) {
      if (fileReference !== undefined) {
        throw new FormatFrontendError(
          "projectionTargetMismatch",
          "Standalone Avro Block Detail cannot use a private file reference",
        );
      }
      return standalone.introspectAvroBlock(sessionId, tabId, block);
    }
    const session = getSessionState(workspaceRef.current, sessionId);
    if (!session || !sessionIsLive(session)) return;
    if (session.overview.targetKind === "icebergTable") {
      const tab = getTabState(workspaceRef.current, tabId);
      if (
        tab?.kind !== "file"
        || tab.sessionId !== sessionId
        || tab.route.root !== "file"
        || tab.route.file.kind !== "icebergTable"
      ) return;
      const action = bundledFormatFrontendModule(
        "icebergTable",
      ).projectBlockDetail?.(tab.route.file, formatFunctions);
      if (!action || !requireProjectedFormatAction(formatFunctions, action)) return;
    }
    if (BUILD_FORMAT_PAIMON && session.overview.targetKind === "paimonTable") {
      const tab = getTabState(workspaceRef.current, tabId);
      if (
        tab?.kind !== "file"
        || tab.sessionId !== sessionId
        || tab.route.root !== "file"
        || tab.route.file.kind !== "paimonTable"
        || tab.route.file.page.page !== "data-file"
        || !requireProjectedFormatAction(
          formatFunctions,
          projectPaimonAvroBlockDetail(
            formatFunctions,
            tab.route.file.page,
          ),
        )
      ) return;
      if (!await admitPaimonChildSource(
        sessionId,
        tab.route.file.page,
        "avro",
      )) return;
    }
    const subjectKey = parquetSubjectKey(fileReference);
    const requestId = `avro-block-detail-${++sequences.metadata}`;
    const retained = getSessionState(workspaceRef.current, sessionId)?.metadata;
    const retainedDetail = retained?.formatSubjectKey === subjectKey
      ? retained.avroBlockDetails[block]
      : undefined;
    const started = dispatch({
      type: "avro/block-detail-started",
      sessionId,
      tabId,
      requestId,
      subjectKey,
      block,
    });
    if (!started) return;
    if (retainedDetail) {
      dispatch({
        type: "avro/block-detail-loaded",
        sessionId,
        tabId,
        requestId,
        subjectKey,
        block,
        detail: retainedDetail,
      });
      return;
    }
    try {
      const detail = await inspectorApi.introspectAvroBlock(
        sessionId,
        block,
        fileReference,
      );
      dispatch({
        type: "avro/block-detail-loaded",
        sessionId,
        tabId,
        requestId,
        subjectKey,
        block,
        detail,
      });
    } catch (error) {
      dispatch({
        type: "avro/block-detail-failed",
        sessionId,
        tabId,
        requestId,
        subjectKey,
        block,
        error: errorMessage(error),
      });
    }
  };

  return {
    loadRowGroupPage,
    loadColumnChunkPage,
    loadParquetPagePage,
    loadParquetPageDetail,
    loadPreview,
    ensureRouteData,
    loadQuickLook,
    loadManifestPage,
    loadManifestEntryPage,
    loadPaimonCurrentRevisionRoot,
    loadPaimonAccountPage,
    findPaimonMetadataDestination,
    findPaimonDataFileIdentityPage,
    findPaimonDataFileIdentityByFileReference,
    loadPaimonCurrentRevisionRawValue,
    loadPaimonCurrentRevisionText,
    loadPaimonOutlineStructure,
    loadIcebergRevisionRoot,
    loadIcebergPage,
    loadIcebergRetainedValue,
    loadDeltaRevisionRoot,
    loadDeltaPage,
    loadDeltaRetainedRaw,
    loadHudiRevisionRoot,loadHudiPage,loadHudiRaw,
    loadOrcSchemaPage,
    loadOrcStripePage,
    loadOrcColumnPage,
    loadOrcStreamPage,
    loadAvroSchemaPage,
    loadAvroBlockPage,
    initializeSession,
    introspectOrcStream,
    introspectAvroBlock,
  };
}

function decodeBase64Bytes(value: string): Uint8Array {
  let binary: string;
  try {
    binary = atob(value);
  } catch {
    throw new Error("Retained text window returned invalid base64");
  }
  return Uint8Array.from(binary, (character) => character.charCodeAt(0));
}
