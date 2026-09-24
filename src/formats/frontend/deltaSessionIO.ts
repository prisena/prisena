import type { LegacyFormatSessionIORuntime } from "./legacySessionIO";
import { inspectorApi } from "../../api";
import { errorMessage } from "../../shared/errors";
import type { DeltaPageRequest, DeltaRetainedRawRequest, InspectionRoute } from "../../types";
import { deltaPageKey, sameDeltaPageRequest } from "../../workbench/deltaRevisionState";
import { deltaPageRequestForRoute } from "../../workbench/inspectionRoute";
import { getSessionState } from "../../workbench/workspaceSelectors";
import { sessionIsLive } from "../../workbench/workspaceState";
import { deltaAccountFunctionId } from "./deltaAccess";
import { formatFileRouteIsRequestable, formatFunctionIsRequestable, type FormatSessionIOContribution } from "./types";

export interface DeltaSessionIO extends FormatSessionIOContribution {
  loadRevisionRoot(sessionId: string): Promise<void>;
  loadRevisionPage(sessionId: string, request: DeltaPageRequest, owner?: "route" | "outline"): Promise<void>;
  loadRetainedRaw(sessionId: string, request: DeltaRetainedRawRequest): Promise<void>;
}

/** Owns the table's retained reads and private-member read plan; the host owns lifetime and publication. */
export function createDeltaSessionIO(runtime: LegacyFormatSessionIORuntime): DeltaSessionIO {
  const { dispatch, formatFunctions, metadataRequests, nextMetadataRequestId } = runtime;
  const liveSession = (sessionId: string) => {
    const session = getSessionState(runtime.getWorkspace(), sessionId);
    return session?.overview.targetKind === "deltaTable" && sessionIsLive(session) ? session : null;
  };
  const loadRevisionRoot = async (sessionId: string) => {
    const session = liveSession(sessionId);
    if (!session || !formatFunctionIsRequestable(formatFunctions, "delta.revision")) return;
    const targetRevision = session.overview.sourceRevision;
    return metadataRequests.run(
      `${sessionId}:delta-root`, JSON.stringify([sessionId, targetRevision]),
      () => liveSession(sessionId)?.deltaRevision.rootPending != null,
      async () => {
        const requestId = nextMetadataRequestId();
        if (!dispatch({ type: "delta/root-started", sessionId, targetRevision, requestId })) return;
        try {
          const root = await inspectorApi.getDeltaRevisionAccount(sessionId);
          if (liveSession(sessionId)?.overview.sourceRevision !== targetRevision) return;
          dispatch({ type: "delta/root-loaded", sessionId, targetRevision, requestId, root });
        } catch (error) {
          if (liveSession(sessionId)?.overview.sourceRevision !== targetRevision) return;
          dispatch({ type: "delta/root-failed", sessionId, targetRevision, requestId, error: errorMessage(error) });
        }
      },
    );
  };
  const loadRevisionPage = async (sessionId: string, request: DeltaPageRequest, owner: "route" | "outline" = "route") => {
    const session = liveSession(sessionId);
    if (!session || !formatFunctionIsRequestable(formatFunctions, deltaAccountFunctionId(request))) return;
    const targetRevision = session.overview.sourceRevision;
    return metadataRequests.run(
      `${sessionId}:delta-page:${owner}`, JSON.stringify([sessionId, targetRevision, deltaPageKey(request)]),
      () => {
        const current = liveSession(sessionId)?.deltaRevision;
        const pending = owner === "route" ? current?.routePage.pending : current?.outlinePending;
        return pending != null && sameDeltaPageRequest(pending.request, request);
      },
      async () => {
        const requestId = nextMetadataRequestId();
        if (!dispatch({ type: "delta/page-started", sessionId, targetRevision, owner, requestId, request })) return;
        try {
          const page = await inspectorApi.getDeltaAccountPage(sessionId, request);
          if (liveSession(sessionId)?.overview.sourceRevision !== targetRevision) return;
          dispatch({ type: "delta/page-loaded", sessionId, targetRevision, owner, requestId, request, page });
        } catch (error) {
          if (liveSession(sessionId)?.overview.sourceRevision !== targetRevision) return;
          dispatch({ type: "delta/page-failed", sessionId, targetRevision, owner, requestId, request, error: errorMessage(error) });
        }
      },
    );
  };
  const loadRetainedRaw = async (sessionId: string, request: DeltaRetainedRawRequest) => {
    const session = liveSession(sessionId);
    if (!session || !formatFunctionIsRequestable(formatFunctions, "delta.log")) return;
    const targetRevision = session.overview.sourceRevision;
    const requestId = nextMetadataRequestId();
    if (!dispatch({ type: "delta/raw-started", sessionId, targetRevision, requestId, request })) return;
    try {
      const window = await inspectorApi.getDeltaRetainedRaw(sessionId, request);
      if (liveSession(sessionId)?.overview.sourceRevision !== targetRevision) return;
      dispatch({ type: "delta/raw-loaded", sessionId, targetRevision, requestId, request, window });
    } catch (error) {
      if (liveSession(sessionId)?.overview.sourceRevision !== targetRevision) return;
      dispatch({ type: "delta/raw-failed", sessionId, targetRevision, requestId, request, error: errorMessage(error) });
    }
  };
  const ensureRouteData = async (sessionId: string, route: InspectionRoute) => {
    const session = liveSession(sessionId);
    if (!session || route.root !== "file" || route.file.kind !== "deltaTable"
      || !runtime.routeIsOpen(sessionId, route)
      || !formatFileRouteIsRequestable(formatFunctions, route.file)) return;
    const targetRevision = session.overview.sourceRevision;
    const stillCurrent = () => liveSession(sessionId)?.overview.sourceRevision === targetRevision
      && runtime.routeIsOpen(sessionId, route);
    await runtime.ensureQuickLook(sessionId, route);
    if (!stillCurrent()) return;
    if (!liveSession(sessionId)?.deltaRevision.root) await loadRevisionRoot(sessionId);
    if (!stillCurrent()) return;
    const held = liveSession(sessionId);
    if (!held || held.overview.targetKind !== "deltaTable") return;
    const request = deltaPageRequestForRoute(route, held.deltaRevision.root?.sections ?? held.overview.sections);
    const committed = held.deltaRevision.routePage.committedRequest;
    if (request && (!committed || !sameDeltaPageRequest(committed, request))) {
      await loadRevisionPage(sessionId, request);
      if (!stillCurrent()) return;
    }
    const page = route.file.page;
    if (page.page === "retained-raw") {
      await loadRetainedRaw(sessionId, { artifactRef: page.artifactRef, offset: 0, length: 65_536 });
      return;
    }
    if ((page.page === "active-file" || page.page === "cdf-file") && formatFunctionIsRequestable(formatFunctions, "delta.child.parquet.structure")) {
      await runtime.ensurePrivateParquetRoute(sessionId, route);
    }
  };
  return { loadRevisionRoot, loadRevisionPage, loadRetainedRaw, ensureRouteData, initializeSession: ensureRouteData };
}
