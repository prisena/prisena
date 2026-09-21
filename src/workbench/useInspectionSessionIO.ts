import { useMemo, useRef, type RefObject } from "react";
import { BUILD_FORMAT_AVRO, BUILD_FORMAT_CSV, BUILD_FORMAT_DELTA, BUILD_FORMAT_HUDI, BUILD_FORMAT_ICEBERG, BUILD_FORMAT_ORC, BUILD_FORMAT_PAIMON } from "../buildSelection";
import { inspectorApi } from "../api";
import { deltaPageKindFromParentReference } from "../api/deltaDecode";
import { quickLookKey } from "../api/quickLookDecode";
// The one exception to this module's rule of importing no presentation: the
// Route-to-subject mapping is each format adapter's, and a second copy of it
// here would let the key this module requests drift from the key the page
// looks up — which reads as a picture that never arrives (ADR-0087).
import { avroQuickLookSubject } from "../components/avro/quickLookAvro";
import { csvQuickLookSubject } from "../components/csv/quickLookCsv";
import { deltaQuickLookSubject } from "../components/delta/quickLookDelta";
import { hudiQuickLookSubject } from "../components/hudi/quickLookHudi";
import { icebergQuickLookSubject } from "../components/iceberg/quickLookIceberg";
import { orcQuickLookSubject } from "../components/orc/quickLookOrc";
import { paimonQuickLookSubject } from "../components/paimon/quickLookPaimon";
import { parquetQuickLookSubject } from "../components/parquet/quickLookParquet";
import { errorMessage } from "../shared/errors";
import { windowOffsetFor } from "../shared/paging";
import {
  FormatFrontendError,
  projectPaimonAvroBlockDetail,
  projectPaimonOrcStreamIntrospect,
  projectPaimonParquetPageIntrospect,
  projectPaimonPreview,
  projectPaimonQuickLook,
  paimonAccountFunctionId,
  paimonChildStructureAdmission,
  projectParquetPageIntrospect,
  projectParquetPreview,
  projectParquetQuickLook,
  resolveRetainedPaimonChildFormat,
  type FormatCapabilities,
  type FormatNativeActionProjection,
  type PaimonChildStructureFunctionId,
  type PaimonTableAccountFunctionId,
} from "../formats/frontend";
import type {
  InspectionRoute,
  IcebergPageRequest,
  IcebergRetainedValueRequest,
  DeltaPageRequest,
  DeltaRetainedRawRequest,
  HudiPageRequest,
  HudiRawRequest,
  PaimonAccountPageRequest,
  PaimonAccountPage,
  PaimonOutlineStructureRequest,
  PaimonMetadataNavigationTarget,
  PaimonDataFileFormat,
  PaimonTableRoute,
  InspectionPreviewScope,
  QuickLookRequest,
} from "../types";
import {
  addressedFileReference,
  addressedParquetPage,
  icebergPageRequestForRoute,
  deltaPageRequestForRoute,
  hudiPageRequestForRoute,
  inspectionRouteKey,
  paimonAccountRequestForRoute,
  parquetRoutePage,
} from "./inspectionRoute";
import {
  PAIMON_ACCOUNT_PAGE_MAX_LIMIT,
  samePaimonAccountPageRequest,
} from "./paimonCurrentRevisionState";
import { sameIcebergPageRequest } from "./icebergRevisionState";
import { sameDeltaPageRequest } from "./deltaRevisionState";
import { sameHudiPageRequest } from "./hudiRevisionState";
import { createMetadataRequestCoordinator } from "./metadataRequestCoordinator";
import {
  parquetPageCollectionKey,
  inspectionPreviewScopeKey,
  inspectionPreviewScopeKeyForRoute,
  inspectionPreviewScopeDisplayForRoute,
} from "./previewScope";
import {
  getSessionState,
  getTabState,
  projectSessionState,
  sessionTabRoute,
} from "./workspaceSelectors";
import { sessionIsLive, type InspectorWorkspaceState } from "./workspaceState";
import type { WorkspaceDispatch } from "./useWorkspaceReducer";
import {
  INLINE_PREVIEW_PAGE_SIZE,
} from "./inspectionPaging";
import { paimonOutlineStructureRequestKey } from "./paimonOutlineStructureState";
import { structureWindowRows } from "./inspectionPaging";
import { resolvePaimonMetadataDestination } from "./paimonMetadataNavigation";

type PaimonDataFileRoute = Extract<PaimonTableRoute, { page: "data-file" }>;
type KnownPaimonChildFormat = Exclude<PaimonDataFileFormat, "unknown">;
type PaimonTableRuntimeFunctionId =
  | "paimon.snapshot"
  | "paimon.schema"
  | PaimonTableAccountFunctionId;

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
  readonly metadataRequests?: ReturnType<typeof createMetadataRequestCoordinator>;
  readonly sequences?: InspectionSessionIOSequences;
}

interface InspectionSessionIOCallbackDependencies {
  readonly workspaceRef: RefObject<InspectorWorkspaceState>;
  readonly dispatch: WorkspaceDispatch;
  readonly formatFunctions: FormatCapabilities;
  readonly metadataRequests: ReturnType<typeof createMetadataRequestCoordinator>;
  readonly sequences: InspectionSessionIOSequences;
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

function requireParquetStructureForSession(
  formatFunctions: FormatCapabilities,
  state: InspectorWorkspaceState,
  sessionId: string,
  standaloneFunctionId:
    | "parquet.row-groups"
    | "parquet.column-chunks"
    | "parquet.pages",
): boolean {
  const session = getSessionState(state, sessionId);
  if (!session || !sessionIsLive(session)) return false;
  if (session.overview.targetKind === "parquetFile") {
    return requireSelectedFormatFunction(formatFunctions, standaloneFunctionId);
  }
  if (BUILD_FORMAT_PAIMON && session.overview.targetKind === "paimonTable") {
    return requireSelectedFormatFunction(
      formatFunctions,
      "paimon.child.parquet.structure",
    );
  }
  return true;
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
  metadataRequests = createMetadataRequestCoordinator(),
  sequences = { metadata: 0, preview: 0, pageDetail: 0 },
}: InspectionSessionIODependencies) {
  return createInspectionSessionIOCallbacks({
    workspaceRef,
    dispatch,
    formatFunctions,
    metadataRequests,
    sequences,
  });
}

export function useInspectionSessionIO({
  workspaceRef,
  dispatch,
  formatFunctions,
}: {
  workspaceRef: RefObject<InspectorWorkspaceState>;
  dispatch: WorkspaceDispatch;
  formatFunctions: FormatCapabilities;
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
    metadataRequests: metadataRequestsRef.current,
    sequences: sequencesRef.current,
  }), [dispatch, formatFunctions, workspaceRef]);
}

function createInspectionSessionIOCallbacks({
  workspaceRef,
  dispatch,
  formatFunctions,
  metadataRequests,
  sequences,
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
        : null;
    if (
      quickLookFunctionId
      && !requireSelectedFormatFunction(formatFunctions, quickLookFunctionId)
    ) return Promise.resolve();
    const targetRevision = session.overview.sourceRevision;
    const key = quickLookKey(request, fileReference);
    const held = session.quickLook[key];
    if (held && (held.loading || held.data !== null)) return Promise.resolve();
    // A lane per key rather than per Session: the un-elided account is a second
    // account under its own key, and it must not displace the folded one the
    // reader is looking at while it loads.
    return metadataRequests.run(
      `${sessionId}:quick-look:${key}`,
      metadataRequestKey("quickLook", sessionId, targetRevision, key),
      () => {
        const pending = getSessionState(workspaceRef.current, sessionId)
          ?.quickLook[key];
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
    if (BUILD_FORMAT_PAIMON && route.root === "file" && route.file.kind === "paimonTable") {
      if (!requireProjectedFormatAction(
        formatFunctions,
        projectPaimonQuickLook(formatFunctions, route.file.page),
      )) return Promise.resolve();
      if (
        route.file.page.page === "data-file"
        && !await admitPaimonChildSource(
          sessionId,
          route.file.page,
          "parquet",
        )
      ) return;
      const asked = paimonQuickLookSubject(route.file.page);
      if (!asked) return Promise.resolve();
      return loadQuickLook(
        sessionId,
        { subject: asked.subject, detail: "folded" },
        asked.fileReference,
      );
    }
    // The three table formats whose own pictures carry no identity, and whose
    // member pages delegate to Parquet exactly as Paimon's do. Each adapter
    // carries the member's File Reference back, so the key this module requests
    // is the key the member page mints.
    if (BUILD_FORMAT_ICEBERG && route.root === "file" && route.file.kind === "icebergTable") {
      const asked = icebergQuickLookSubject(route.file.page);
      if (!asked) return Promise.resolve();
      return loadQuickLook(
        sessionId,
        { subject: asked.subject, detail: "folded" },
        asked.fileReference,
      );
    }
    if (BUILD_FORMAT_DELTA && route.root === "file" && route.file.kind === "deltaTable") {
      const asked = deltaQuickLookSubject(route.file.page);
      if (!asked) return Promise.resolve();
      return loadQuickLook(
        sessionId,
        { subject: asked.subject, detail: "folded" },
        asked.fileReference,
      );
    }
    if (BUILD_FORMAT_HUDI && route.root === "file" && route.file.kind === "hudiTable") {
      const asked = hudiQuickLookSubject(route.file.page);
      if (!asked) return Promise.resolve();
      return loadQuickLook(
        sessionId,
        { subject: asked.subject, detail: "folded" },
        asked.fileReference,
      );
    }
    // A standalone ORC, Avro or CSV Session, whose Route addresses the file
    // itself. A member ORC or Avro file is addressed by the *table's* Route, so
    // it never lands here — its picture is the owning format's phase to wire,
    // and asking for it under this Session's own key would mint a key for the
    // table that names a member's subject.
    if (BUILD_FORMAT_ORC && route.root === "file" && route.file.kind === "orcFile") {
      const subject = orcQuickLookSubject(route.file.page);
      if (!subject) return Promise.resolve();
      return loadQuickLook(sessionId, { subject, detail: "folded" });
    }
    if (BUILD_FORMAT_AVRO && route.root === "file" && route.file.kind === "avroFile") {
      const subject = avroQuickLookSubject(route.file.page);
      if (!subject) return Promise.resolve();
      return loadQuickLook(sessionId, { subject, detail: "folded" });
    }
    if (BUILD_FORMAT_CSV && route.root === "file" && route.file.kind === "csvFile") {
      return loadQuickLook(
        sessionId,
        { subject: csvQuickLookSubject(route.file.page), detail: "folded" },
      );
    }
    if (
      route.root === "file"
      && route.file.kind === "parquetFile"
      && !requireProjectedFormatAction(
        formatFunctions,
        projectParquetQuickLook(formatFunctions, route.file.page),
      )
    ) return Promise.resolve();
    const page = addressedParquetPage(route);
    if (!page) return Promise.resolve();
    const subject = parquetQuickLookSubject(page);
    if (!subject) return Promise.resolve();
    return loadQuickLook(
      sessionId,
      { subject, detail: "folded" },
      addressedFileReference(route),
    );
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

  const loadDeltaRevisionRoot = (sessionId: string) => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (session?.overview.targetKind !== "deltaTable") return Promise.resolve();
    const targetRevision = session.overview.sourceRevision;
    return metadataRequests.run(`${sessionId}:delta-root`, metadataRequestKey("deltaRoot", sessionId, targetRevision), () => getSessionState(workspaceRef.current, sessionId)?.deltaRevision.rootPending !== null, async () => {
      sequences.metadata += 1; const requestId = `delta-root-${sequences.metadata}`;
      if (!dispatch({ type: "delta/root-started", sessionId, targetRevision, requestId })) return;
      try { dispatch({ type: "delta/root-loaded", sessionId, targetRevision, requestId, root: await inspectorApi.getDeltaRevisionAccount(sessionId) }); }
      catch (error) { dispatch({ type: "delta/root-failed", sessionId, targetRevision, requestId, error: errorMessage(error) }); }
    });
  };

  const loadDeltaPage = (sessionId: string, request: DeltaPageRequest, owner: "route" | "outline" = "route") => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (session?.overview.targetKind !== "deltaTable") return Promise.resolve();
    const targetRevision = session.overview.sourceRevision;
    return metadataRequests.run(`${sessionId}:delta-page:${owner}`, metadataRequestKey("deltaPage", sessionId, targetRevision, owner, request.parentRef, request.cursor ?? undefined, request.limit), () => {
      const current = getSessionState(workspaceRef.current, sessionId)?.deltaRevision;
      const pending = owner === "route" ? current?.routePage.pending : current?.outlinePending;
      return pending != null && sameDeltaPageRequest(pending.request, request);
    }, async () => {
      sequences.metadata += 1; const requestId = `delta-page-${owner}-${sequences.metadata}`;
      if (!dispatch({ type: "delta/page-started", sessionId, targetRevision, owner, requestId, request })) return;
      try { dispatch({ type: "delta/page-loaded", sessionId, targetRevision, owner, requestId, request, page: await inspectorApi.getDeltaAccountPage(sessionId, request) }); }
      catch (error) { dispatch({ type: "delta/page-failed", sessionId, targetRevision, owner, requestId, request, error: errorMessage(error) }); }
    });
  };
  const loadDeltaRetainedRaw = async (sessionId: string, request: DeltaRetainedRawRequest) => { const session = getSessionState(workspaceRef.current, sessionId); if (session?.overview.targetKind !== "deltaTable" || !sessionIsLive(session)) return; const targetRevision = session.overview.sourceRevision; sequences.metadata += 1; const requestId = `delta-raw-${sequences.metadata}`; if (!dispatch({ type: "delta/raw-started", sessionId, targetRevision, requestId, request })) return; try { dispatch({ type: "delta/raw-loaded", sessionId, targetRevision, requestId, request, window: await inspectorApi.getDeltaRetainedRaw(sessionId, request) }); } catch (error) { dispatch({ type: "delta/raw-failed", sessionId, targetRevision, requestId, request, error: errorMessage(error) }); } };
  const loadHudiRevisionRoot = async (sessionId: string) => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (session?.overview.targetKind !== "hudiTable") return;
    const targetRevision = session.overview.sourceRevision;
    sequences.metadata += 1;
    const requestId = `hudi-root-${sequences.metadata}`;
    if (!dispatch({ type: "hudi/root-started", sessionId, targetRevision, requestId })) return;
    try {
      dispatch({ type: "hudi/root-loaded", sessionId, targetRevision, requestId, root: await inspectorApi.getHudiRevisionAccount(sessionId) });
    } catch (error) {
      dispatch({ type: "hudi/root-failed", sessionId, targetRevision, requestId, error: errorMessage(error) });
    }
  };
  const loadHudiPage = async (
    sessionId: string,
    request: HudiPageRequest,
    owner: "route" | "outline" = "route",
  ) => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (session?.overview.targetKind !== "hudiTable") return;
    const targetRevision = session.overview.sourceRevision;
    sequences.metadata += 1;
    const requestId = `hudi-page-${sequences.metadata}`;
    if (!dispatch({ type: "hudi/page-started", sessionId, targetRevision, owner, requestId, request })) return;
    try {
      dispatch({ type: "hudi/page-loaded", sessionId, targetRevision, owner, requestId, request, page: await inspectorApi.getHudiAccountPage(sessionId, request) });
    } catch (error) {
      dispatch({ type: "hudi/page-failed", sessionId, targetRevision, owner, requestId, request, error: errorMessage(error) });
    }
  };
  const loadHudiRaw = async (sessionId: string, request: HudiRawRequest) => {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (session?.overview.targetKind !== "hudiTable") return;
    const targetRevision = session.overview.sourceRevision;
    sequences.metadata += 1;
    const requestId = `hudi-raw-${sequences.metadata}`;
    if (!dispatch({ type: "hudi/raw-started", sessionId, targetRevision, requestId, request })) return;
    try {
      dispatch({ type: "hudi/raw-loaded", sessionId, targetRevision, requestId, request, window: await inspectorApi.getHudiRetainedRaw(sessionId, request) });
    } catch (error) {
      dispatch({ type: "hudi/raw-failed", sessionId, targetRevision, requestId, request, error: errorMessage(error) });
    }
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
    return tabId ? projectSessionState(state, tabId) : null;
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

  const loadOrcSchemaPage = async (
    sessionId: string,
    offset: number,
    fileReference?: string,
  ) => {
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

  const loadRowGroupPage = async (
    sessionId: string,
    offset: number,
    fileReference?: string,
  ) => {
    if (!requireParquetStructureForSession(
      formatFunctions,
      workspaceRef.current,
      sessionId,
      "parquet.row-groups",
    )) return Promise.resolve();
    if (!await admitPaimonChildReference(
      sessionId,
      fileReference,
      "parquet",
    )) return;
    const subjectKey = parquetSubjectKey(fileReference);
    const key = metadataRequestKey(
      "rowGroups",
      sessionId,
      subjectKey,
      offset,
      structureWindowRows(),
    );
    return metadataRequests.run(
      sessionId,
      key,
      () => {
        const pending = getSessionState(workspaceRef.current, sessionId)
          ?.pendingMetadata;
        return pending?.kind === "rowGroups"
          && pending.subjectKey === subjectKey
          && pending.offset === offset
          && pending.limit === structureWindowRows();
      },
      async () => {
        sequences.metadata += 1;
        const requestId = `metadata-${sequences.metadata}`;
        if (!dispatch({
          type: "metadata/row-groups-started",
          sessionId,
          requestId,
          subjectKey,
          offset,
          limit: structureWindowRows(),
        })) return;
        try {
          const page = await inspectorApi.getRowGroups(
            sessionId,
            offset,
            structureWindowRows(),
            fileReference,
          );
          dispatch({
            type: "metadata/row-groups-loaded",
            sessionId,
            requestId,
            subjectKey,
            page,
          });
        } catch (error) {
          dispatch({
            type: "metadata/row-groups-failed",
            sessionId,
            requestId,
            subjectKey,
            offset,
            limit: structureWindowRows(),
            error: errorMessage(error),
          });
        }
      },
    );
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

  const loadColumnChunkPage = async (
    sessionId: string,
    rowGroup: number,
    offset: number,
    fileReference?: string,
    owner: "route" | "outline" = "route",
  ) => {
    if (!requireParquetStructureForSession(
      formatFunctions,
      workspaceRef.current,
      sessionId,
      "parquet.column-chunks",
    )) return Promise.resolve();
    if (!await admitPaimonChildReference(
      sessionId,
      fileReference,
      "parquet",
    )) return;
    const subjectKey = parquetSubjectKey(fileReference);
    const routeOwned = owner === "route";
    if (
      !routeOwned
      && getSessionState(workspaceRef.current, sessionId)?.metadata.parquetSubjectKey
        !== subjectKey
    ) return Promise.resolve();
    const key = metadataRequestKey(
      routeOwned ? "columnChunks" : "outlineColumnChunks",
      sessionId,
      subjectKey,
      rowGroup,
      offset,
      structureWindowRows(),
    );
    return metadataRequests.run(
      routeOwned ? sessionId : `${sessionId}:outline-columns`,
      key,
      () => {
        const session = getSessionState(workspaceRef.current, sessionId);
        if (routeOwned) {
          const pending = session?.pendingMetadata;
          return pending?.kind === "columnChunks"
            && pending.subjectKey === subjectKey
            && pending.rowGroup === rowGroup
            && pending.offset === offset
            && pending.limit === structureWindowRows();
        }
        const pending = session?.pendingOutlineColumn;
        return pending?.subjectKey === subjectKey
          && pending.rowGroup === rowGroup
          && pending.offset === offset
          && pending.limit === structureWindowRows();
      },
      async () => {
        if (
          !routeOwned
          && getSessionState(workspaceRef.current, sessionId)?.metadata.parquetSubjectKey
            !== subjectKey
        ) return;
        sequences.metadata += 1;
        const requestId = `metadata-${sequences.metadata}`;
        const started = dispatch(routeOwned
          ? {
              type: "metadata/column-chunks-started",
              sessionId,
              requestId,
              subjectKey,
              rowGroup,
              offset,
              limit: structureWindowRows(),
            }
          : {
              type: "metadata/outline-column-chunks-started",
              sessionId,
              requestId,
              subjectKey,
              rowGroup,
              offset,
              limit: structureWindowRows(),
            });
        if (!started) return;
        try {
          const page = await inspectorApi.getColumnChunks(
            sessionId,
            rowGroup,
            offset,
            structureWindowRows(),
            fileReference,
          );
          dispatch(routeOwned
            ? {
                type: "metadata/column-chunks-loaded",
                sessionId,
                requestId,
                subjectKey,
                rowGroup,
                page,
              }
            : {
                type: "metadata/outline-column-chunks-loaded",
                sessionId,
                requestId,
                subjectKey,
                rowGroup,
                page,
              });
        } catch (error) {
          dispatch(routeOwned
            ? {
                type: "metadata/column-chunks-failed",
                sessionId,
                requestId,
                subjectKey,
                rowGroup,
                offset,
                limit: structureWindowRows(),
                error: errorMessage(error),
              }
            : {
                type: "metadata/outline-column-chunks-failed",
                sessionId,
                requestId,
                subjectKey,
                rowGroup,
                offset,
                limit: structureWindowRows(),
                error: errorMessage(error),
              });
        }
      },
    );
  };

  const loadParquetPagePage = async (
    sessionId: string,
    route: InspectionRoute,
    rowGroup: number,
    column: number,
    offset: number,
    owner: "route" | "outline" = "route",
  ) => {
    if (!requireParquetStructureForSession(
      formatFunctions,
      workspaceRef.current,
      sessionId,
      "parquet.pages",
    )) return Promise.resolve();
    const fileReference = addressedFileReference(route);
    if (!await admitPaimonChildReference(
      sessionId,
      fileReference,
      "parquet",
    )) return;
    const subjectKey = parquetSubjectKey(fileReference);
    const routeOwned = owner === "route";
    if (
      routeOwned
        ? !inspectionRouteIsOpen(workspaceRef.current, sessionId, route)
        : getSessionState(workspaceRef.current, sessionId)?.metadata.parquetSubjectKey
            !== subjectKey
    ) {
      return Promise.resolve();
    }
    const key = metadataRequestKey(
      routeOwned ? "pages" : "outlinePages",
      sessionId,
      subjectKey,
      routeOwned ? inspectionRouteKey(route) : undefined,
      rowGroup,
      column,
      offset,
      structureWindowRows(),
    );
    const routeKey = inspectionRouteKey(route);
    return metadataRequests.run(
      routeOwned ? sessionId : `${sessionId}:outline`,
      key,
      () => {
        const session = getSessionState(workspaceRef.current, sessionId);
        if (routeOwned) {
          const pending = session?.pendingMetadata;
          return pending?.kind === "pages"
            && inspectionRouteKey(pending.route) === routeKey
            && pending.rowGroup === rowGroup
            && pending.column === column
            && pending.offset === offset
            && pending.limit === structureWindowRows();
        }
        const pending = session?.pendingOutlinePage;
        return pending?.subjectKey === subjectKey
          && pending.rowGroup === rowGroup
          && pending.column === column
          && pending.offset === offset
          && pending.limit === structureWindowRows();
      },
      async () => {
        if (
          routeOwned
            ? !inspectionRouteIsOpen(workspaceRef.current, sessionId, route)
            : getSessionState(workspaceRef.current, sessionId)?.metadata.parquetSubjectKey
                !== subjectKey
        ) return;
        sequences.metadata += 1;
        const requestId = `metadata-${sequences.metadata}`;
        const started = routeOwned
          ? dispatch({
              type: "metadata/pages-started",
              sessionId,
              route,
              requestId,
              rowGroup,
              column,
              offset,
              limit: structureWindowRows(),
            })
          : dispatch({
              type: "metadata/outline-pages-started",
              sessionId,
              requestId,
              subjectKey,
              rowGroup,
              column,
              offset,
              limit: structureWindowRows(),
            });
        if (!started) return;
        try {
          const page = await inspectorApi.getParquetPages(
            sessionId,
            rowGroup,
            column,
            offset,
            structureWindowRows(),
            fileReference,
          );
          if (routeOwned) {
            dispatch({
              type: "metadata/pages-loaded",
              sessionId,
              requestId,
              route,
              page,
            });
          } else {
            dispatch({
              type: "metadata/outline-pages-loaded",
              sessionId,
              requestId,
              subjectKey,
              page,
            });
          }
        } catch (error) {
          if (routeOwned) {
            dispatch({
              type: "metadata/pages-failed",
              sessionId,
              requestId,
              route,
              rowGroup,
              column,
              offset,
              limit: structureWindowRows(),
              error: errorMessage(error),
            });
          } else {
            dispatch({
              type: "metadata/outline-pages-failed",
              sessionId,
              requestId,
              subjectKey,
              rowGroup,
              column,
              offset,
              limit: structureWindowRows(),
              error: errorMessage(error),
            });
          }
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
      || workspace.runningSessionId !== null
      || session.pendingMetadata !== null
    ) return;
    const targetKind = session.overview.targetKind;
    const fileReference = addressedFileReference(route);
    const scopeKey = inspectionPreviewScopeKey(scope, fileReference);
    if (inspectionPreviewScopeKeyForRoute(route) !== scopeKey) return;
    if (
      tab.preview?.loading
      && tab.preview.scopeKey === scopeKey
      && tab.preview.offset === offset
      && tab.preview.limit === INLINE_PREVIEW_PAGE_SIZE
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
      const projectedSession = projectSessionState(workspace, tabId);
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

    const previewProjection = route.root !== "file"
      ? null
      : route.file.kind === "parquetFile"
        ? projectParquetPreview(formatFunctions, route.file.page)
        : BUILD_FORMAT_PAIMON && route.file.kind === "paimonTable"
          ? projectPaimonPreview(
              formatFunctions,
              route.file.page,
              resolvedPaimonChildFormat,
            )
          : null;
    if (previewProjection?.kind === "function") {
      if (!requireProjectedFormatAction(formatFunctions, previewProjection)) return;
    } else if (previewProjection && previewProjection.kind !== "unresolved") {
      return;
    }
    if (!stillAdmitted()) return;

    sequences.preview += 1;
    const requestId = `preview-${sequences.preview}`;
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
    })) return;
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
      const data = scope.kind === "paimon"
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
          : targetKind === "csvFile"
            ? await inspectorApi.previewCsvData(
                sessionId,
                offset,
                INLINE_PREVIEW_PAGE_SIZE,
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
                );
      dispatch({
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
    } catch (error) {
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
    }
  };

  const loadParquetPageDetail = async (
    sessionId: string,
    tabId: string,
    rowGroup: number,
    column: number,
    page: number,
  ) => {
    const tab = getTabState(workspaceRef.current, tabId);
    if (tab?.kind !== "file" || tab.sessionId !== sessionId) return;
    const routePage = addressedParquetPage(tab.route);
    if (
      routePage?.page !== "page"
      || routePage.rowGroup !== rowGroup
      || routePage.column !== column
      || routePage.parquetPage !== page
    ) return;
    const introspect = tab.route.root === "file"
      && tab.route.file.kind === "parquetFile"
      ? projectParquetPageIntrospect(formatFunctions, tab.route.file.page)
      : BUILD_FORMAT_PAIMON && tab.route.root === "file" && tab.route.file.kind === "paimonTable"
        ? projectPaimonParquetPageIntrospect(formatFunctions, tab.route.file.page)
        : null;
    if (
      introspect !== null
      && !requireProjectedFormatAction(formatFunctions, introspect)
    ) return;
    if (
      tab.route.root === "file"
      && tab.route.file.kind === "paimonTable"
      && tab.route.file.page.page === "data-file"
      && !await admitPaimonChildSource(
        sessionId,
        tab.route.file.page,
        "parquet",
      )
    ) return;
    const fileReference = addressedFileReference(tab.route);
    const subjectKey = parquetSubjectKey(fileReference);
    const retained = tab.pageDetail;
    if (
      retained?.subjectKey === subjectKey
      && retained.rowGroup === rowGroup
      && retained.column === column
      && retained.page === page
    ) {
      if (retained.loading) return;
      if (retained.data !== null) {
        // Re-activate the Tool without another native read. A fresh request ID
        // is presentation-visible so clicking Introspect again can reveal the
        // retained Physical entries after the user switched back to Preview.
        sequences.pageDetail += 1;
        const requestId = `page-detail-${sequences.pageDetail}`;
        if (!dispatch({
          type: "page-detail/started",
          sessionId,
          tabId,
          requestId,
          subjectKey,
          rowGroup,
          column,
          page,
        })) return;
        dispatch({
          type: "page-detail/loaded",
          sessionId,
          tabId,
          requestId,
          subjectKey,
          rowGroup,
          column,
          page,
          data: retained.data,
        });
        return;
      }
    }
    sequences.pageDetail += 1;
    const requestId = `page-detail-${sequences.pageDetail}`;
    if (!dispatch({
      type: "page-detail/started",
      sessionId,
      tabId,
      requestId,
      subjectKey,
      rowGroup,
      column,
      page,
    })) return;
    try {
      const data = await inspectorApi.getParquetPageDetail(
        sessionId,
        rowGroup,
        column,
        page,
        fileReference,
      );
      dispatch({
        type: "page-detail/loaded",
        sessionId,
        tabId,
        requestId,
        subjectKey,
        rowGroup,
        column,
        page,
        data,
      });
    } catch (error) {
      dispatch({
        type: "page-detail/failed",
        sessionId,
        tabId,
        requestId,
        subjectKey,
        rowGroup,
        column,
        page,
        error: errorMessage(error),
      });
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

  const ensureRouteData = async (
    sessionId: string,
    route: InspectionRoute,
  ) => {
    if (route.root !== "file") return;
    if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
    if (!requireProjectedFormatRoute(formatFunctions, route)) return;
    // Before the level windows, because the picture is what the page states
    // first. Await the admission step so a Paimon member cannot start a
    // Quick Look read from stale Route shape before retained-format validation.
    await ensureQuickLook(sessionId, route);
    if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
    const standaloneFormatSubjectKey = "session";
    if (route.file.kind === "avroFile") {
      try {
        const [header, schema, blocks] = await Promise.all([
          inspectorApi.getAvroHeader(sessionId),
          inspectorApi.getAvroSchema(sessionId, 0, structureWindowRows()),
          inspectorApi.getAvroBlocks(sessionId, 0, structureWindowRows()),
        ]);
        dispatch({
          type: "avro/structure-loaded",
          sessionId,
          subjectKey: standaloneFormatSubjectKey,
          header,
          schema,
          blocks,
        });
      } catch (error) {
        dispatch({ type: "orc/metadata-failed", sessionId, error: errorMessage(error) });
      }
      return;
    }
    if (route.file.kind === "orcFile") {
      const page = route.file.page;
      try {
        if (page.page === "overview" || page.page === "schema") {
          await loadOrcSchemaPage(sessionId, 0);
        }
        if (page.page === "overview" || page.page === "stripes") {
          await loadOrcStripePage(sessionId, 0);
        } else if (page.page === "stripe") {
          const [columns, streams] = await Promise.all([
            inspectorApi.getOrcStripeColumns(sessionId, page.stripe, 0, structureWindowRows()),
            inspectorApi.getOrcStreams(sessionId, page.stripe, undefined, 0, structureWindowRows()),
          ]);
          dispatch({ type: "orc/columns-loaded", sessionId, subjectKey: standaloneFormatSubjectKey, stripe: page.stripe, page: columns });
          dispatch({ type: "orc/streams-loaded", sessionId, subjectKey: standaloneFormatSubjectKey, key: `${page.stripe}:all`, page: streams });
        } else if (page.page === "column") {
          const streams = await inspectorApi.getOrcStreams(
            sessionId,
            page.stripe,
            page.column,
            0,
            structureWindowRows(),
          );
          dispatch({ type: "orc/streams-loaded", sessionId, subjectKey: standaloneFormatSubjectKey, key: `${page.stripe}:${page.column}`, page: streams });
        } else if (page.page === "stream" || page.page === "stream-stored-payload") {
          const streams = await inspectorApi.getOrcStreams(
            sessionId,
            page.stripe,
            undefined,
            0,
            structureWindowRows(),
          );
          dispatch({ type: "orc/streams-loaded", sessionId, subjectKey: standaloneFormatSubjectKey, key: `${page.stripe}:all`, page: streams });
        }
      } catch (error) {
        dispatch({ type: "orc/metadata-failed", sessionId, error: errorMessage(error) });
      }
      return;
    }
    const deltaPage = BUILD_FORMAT_DELTA && route.file.kind === "deltaTable" ? route.file.page : null;
    const hudiPage=BUILD_FORMAT_HUDI&&route.file.kind==="hudiTable"?route.file.page:null;if(hudiPage){const s=getSessionState(workspaceRef.current,sessionId);if(!s?.hudiRevision.root)await loadHudiRevisionRoot(sessionId);const request=hudiPageRequestForRoute(route),current=getSessionState(workspaceRef.current,sessionId)?.hudiRevision.routePage;if(request&&(!current?.committedRequest||!sameHudiPageRequest(current.committedRequest,request)))await loadHudiPage(sessionId,request);if(hudiPage.page==="raw-value")await loadHudiRaw(sessionId,{valueRef:hudiPage.valueRef,offset:0,length:65536});if(hudiPage.page!=="active-base-file")return;
      if (
        !hudiPage.within
        || hudiPage.within.page === "schema"
        || hudiPage.within.page === "schema-field"
        || hudiPage.within.page === "row-groups"
      ) {
        const held = getSessionState(workspaceRef.current, sessionId);
        if (
          held?.metadata.parquetSubjectKey !== parquetSubjectKey(hudiPage.fileRef)
          || held.metadata.rowGroups.length === 0
        ) await loadRowGroupPage(sessionId, 0, hudiPage.fileRef);
        return;
      }
    }
    if (deltaPage) {
      const session = getSessionState(workspaceRef.current, sessionId);
      if (!session?.deltaRevision.root) await loadDeltaRevisionRoot(sessionId);
      const deltaSections = getSessionState(workspaceRef.current, sessionId)
        ?.deltaRevision.root?.sections;
      // The arena's own section references, which only the Session holds. A
      // Route with no window of its own resolves against them rather than
      // silently loading nothing.
      const request = deltaPageRequestForRoute(route, deltaSections);
      const deltaRevision = getSessionState(workspaceRef.current, sessionId)?.deltaRevision;
      const current = deltaRevision?.routePage.committed;
      if (request && (current?.kind !== deltaPageKindFromParentReference(request.parentRef) || !deltaRevision?.routePage.committedRequest || !sameDeltaPageRequest(deltaRevision.routePage.committedRequest, request))) {
        await loadDeltaPage(sessionId, request);
      }
      if (deltaPage.page === "retained-raw") await loadDeltaRetainedRaw(sessionId, { artifactRef: deltaPage.artifactRef, offset: 0, length: 65_536 });
      if (deltaPage.page !== "active-file" && deltaPage.page !== "cdf-file") return;
      // The member file's own Parquet metadata. Without this the shared nested
      // tail below bails for a Schema or Row Groups Route and the member page
      // states zero row groups — which reads as an empty file rather than as a
      // file nothing has read.
      if (
        !deltaPage.within
        || deltaPage.within.page === "schema"
        || deltaPage.within.page === "schema-field"
        || deltaPage.within.page === "row-groups"
      ) {
        const held = getSessionState(workspaceRef.current, sessionId);
        if (
          held?.metadata.parquetSubjectKey !== parquetSubjectKey(deltaPage.fileReference)
          || held.metadata.rowGroups.length === 0
        ) await loadRowGroupPage(sessionId, 0, deltaPage.fileReference);
        return;
      }
    }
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
        if (
          session?.metadata.parquetSubjectKey !== parquetSubjectKey(fileReference)
          || session.metadata.rowGroups.length === 0
        ) {
          await loadRowGroupPage(sessionId, 0, fileReference);
        }
        return;
      }
    }
    // The levels a Paimon Route addresses inside a data file need the same
    // windows filled as a standalone file's do; only the reference differs.
    const fileRoute = addressedParquetPage(route);
    const fileReference = addressedFileReference(route);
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
    const groupLoaded = session.metadata.parquetSubjectKey === subjectKey
      && session.metadata.rowGroups.some(
        (group) => group.ordinal === fileRoute.rowGroup,
      );
    if (!groupLoaded) {
      await loadRowGroupPage(sessionId, offset, fileReference);
      if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
      session = getSessionState(workspaceRef.current, sessionId);
      if (
        !session
        || !session.metadata.rowGroups.some(
          (group) => group.ordinal === fileRoute.rowGroup,
        )
      ) return;
    }
    const requestedColumn = fileRoute.page === "column-chunk"
      || fileRoute.page === "page"
      || fileRoute.page === "page-stored-payload"
      ? fileRoute.column
      : null;
    const loadedColumns = session.metadata.parquetSubjectKey === subjectKey
      ? session.metadata.columnChunks[fileRoute.rowGroup]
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
    if (
      route.root === "file"
      && (
        (targetKind === "parquetFile" && route.file.kind === "parquetFile")
        || (targetKind === "paimonTable" && route.file.kind === "paimonTable")
      )
      && !requireProjectedFormatRoute(formatFunctions, route)
    ) return;
    if (targetKind === "paimonTable") {
      await loadPaimonCurrentRevisionRoot(sessionId);
      await ensureRouteData(sessionId, route);
      return;
    }
    if (BUILD_FORMAT_ICEBERG && targetKind === "icebergTable") {
      await loadIcebergRevisionRoot(sessionId);
      await ensureRouteData(sessionId, route);
      return;
    }
    if (BUILD_FORMAT_DELTA && targetKind === "deltaTable") {
      await loadDeltaRevisionRoot(sessionId);
      await ensureRouteData(sessionId, route);
      return;
    }
    if(BUILD_FORMAT_HUDI&&targetKind==="hudiTable"){await loadHudiRevisionRoot(sessionId);await ensureRouteData(sessionId,route);return}
    if (targetKind === "orcFile") {
      await ensureRouteData(sessionId, route);
      return;
    }
    if (targetKind === "avroFile") {
      await ensureRouteData(sessionId, route);
      return;
    }
    if (targetKind === "csvFile") {
      // A CSV Session fills no structure windows, so it never reaches
      // `ensureRouteData` — and the opening Route's account is the one that
      // states why this format has no picture. Asked for here rather than left
      // to the page's mount, so the two asks stay in the same order for every
      // format: the Route first, the page only for what the Route never saw.
      await ensureQuickLook(sessionId, route);
      return;
    }
    // A Parquet Session fills its own windows below instead of going through
    // `ensureRouteData`, so the opening Route's picture is asked for here.
    await ensureQuickLook(sessionId, route);
    if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
    const filePage = route.root === "file" ? parquetRoutePage(route.file) : null;
    const rowGroup = filePage
      && (
        filePage.page === "row-group"
          || filePage.page === "column-chunk"
          || filePage.page === "page"
          || filePage.page === "page-stored-payload"
      )
      ? filePage.rowGroup
      : 0;
    const offset = Math.floor(rowGroup / structureWindowRows())
      * structureWindowRows();
    await loadRowGroupPage(sessionId, offset);
    if (
      !filePage
      || (
        filePage.page !== "row-group"
        && filePage.page !== "column-chunk"
        && filePage.page !== "page"
        && filePage.page !== "page-stored-payload"
      )
    ) return;
    const columnOffset = filePage.page === "column-chunk"
      || filePage.page === "page"
      || filePage.page === "page-stored-payload"
      ? Math.floor(filePage.column / structureWindowRows())
        * structureWindowRows()
      : 0;
    await loadColumnChunkPage(sessionId, filePage.rowGroup, columnOffset);
    if (
      filePage.page === "column-chunk"
      || filePage.page === "page"
      || filePage.page === "page-stored-payload"
    ) {
      const pageOffset = filePage.page === "page"
        || filePage.page === "page-stored-payload"
        ? Math.floor(filePage.parquetPage / structureWindowRows())
          * structureWindowRows()
        : 0;
      await loadParquetPagePage(
        sessionId,
        route,
        filePage.rowGroup,
        filePage.column,
        pageOffset,
      );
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
    const session = getSessionState(workspaceRef.current, sessionId);
    if (!session || !sessionIsLive(session)) return;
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
