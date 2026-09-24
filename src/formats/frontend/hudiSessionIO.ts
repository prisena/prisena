import type { LegacyFormatSessionIORuntime } from "./legacySessionIO";
import { inspectorApi } from "../../api";
import { errorMessage } from "../../shared/errors";
import type { HudiPageRequest, HudiRawRequest, InspectionRoute } from "../../types";
import { hudiPageKey, sameHudiPageRequest } from "../../workbench/hudiRevisionState";
import { hudiPageRequestForRoute } from "../../workbench/inspectionRoute";
import { getSessionState } from "../../workbench/workspaceSelectors";
import { sessionIsLive } from "../../workbench/workspaceState";
import { hudiAccountFunctionId } from "./hudiAccess";
import { formatFileRouteIsRequestable, formatFunctionIsRequestable, type FormatSessionIOContribution } from "./types";

export interface HudiSessionIO extends FormatSessionIOContribution {
  loadRevisionRoot(sessionId: string): Promise<void>;
  loadRevisionPage(sessionId: string, request: HudiPageRequest, owner?: "route" | "outline"): Promise<void>;
  loadRetainedRaw(sessionId: string, request: HudiRawRequest): Promise<void>;
}

/** Owns the table's retained reads and private-member read plan; the host owns lifetime and publication. */
export function createHudiSessionIO(runtime: LegacyFormatSessionIORuntime): HudiSessionIO {
  const { dispatch, formatFunctions, metadataRequests, nextMetadataRequestId } = runtime;
  const liveSession = (sessionId: string) => {
    const session = getSessionState(runtime.getWorkspace(), sessionId);
    return session?.overview.targetKind === "hudiTable" && sessionIsLive(session) ? session : null;
  };
  const loadRevisionRoot = async (sessionId: string) => {
    const session = liveSession(sessionId);
    if (!session || !formatFunctionIsRequestable(formatFunctions, "hudi.instant")) return;
    const targetRevision = session.overview.sourceRevision;
    return metadataRequests.run(
      `${sessionId}:hudi-root`, JSON.stringify([sessionId, targetRevision]),
      () => liveSession(sessionId)?.hudiRevision.rootPending != null,
      async () => {
        const requestId = nextMetadataRequestId();
        if (!dispatch({ type: "hudi/root-started", sessionId, targetRevision, requestId })) return;
        try {
          const root = await inspectorApi.getHudiRevisionAccount(sessionId);
          if (liveSession(sessionId)?.overview.sourceRevision !== targetRevision) return;
          dispatch({ type: "hudi/root-loaded", sessionId, targetRevision, requestId, root });
        } catch (error) {
          if (liveSession(sessionId)?.overview.sourceRevision !== targetRevision) return;
          dispatch({ type: "hudi/root-failed", sessionId, targetRevision, requestId, error: errorMessage(error) });
        }
      },
    );
  };
  const loadRevisionPage = async (sessionId: string, request: HudiPageRequest, owner: "route" | "outline" = "route") => {
    const session = liveSession(sessionId);
    if (!session || !formatFunctionIsRequestable(formatFunctions, hudiAccountFunctionId(request))) return;
    const targetRevision = session.overview.sourceRevision;
    return metadataRequests.run(
      `${sessionId}:hudi-page:${owner}`, JSON.stringify([sessionId, targetRevision, hudiPageKey(request)]),
      () => {
        const current = liveSession(sessionId)?.hudiRevision;
        const pending = owner === "route" ? current?.routePage.pending : current?.outlinePending;
        return pending != null && sameHudiPageRequest(pending.request, request);
      },
      async () => {
        const requestId = nextMetadataRequestId();
        if (!dispatch({ type: "hudi/page-started", sessionId, targetRevision, owner, requestId, request })) return;
        try {
          const page = await inspectorApi.getHudiAccountPage(sessionId, request);
          if (liveSession(sessionId)?.overview.sourceRevision !== targetRevision) return;
          dispatch({ type: "hudi/page-loaded", sessionId, targetRevision, owner, requestId, request, page });
        } catch (error) {
          if (liveSession(sessionId)?.overview.sourceRevision !== targetRevision) return;
          dispatch({ type: "hudi/page-failed", sessionId, targetRevision, owner, requestId, request, error: errorMessage(error) });
        }
      },
    );
  };
  const loadRetainedRaw = async (sessionId: string, request: HudiRawRequest) => {
    const session = liveSession(sessionId);
    if (!session || !formatFunctionIsRequestable(formatFunctions, "hudi.raw-values")) return;
    const targetRevision = session.overview.sourceRevision;
    const requestId = nextMetadataRequestId();
    if (!dispatch({ type: "hudi/raw-started", sessionId, targetRevision, requestId, request })) return;
    try {
      const window = await inspectorApi.getHudiRetainedRaw(sessionId, request);
      if (liveSession(sessionId)?.overview.sourceRevision !== targetRevision) return;
      dispatch({ type: "hudi/raw-loaded", sessionId, targetRevision, requestId, request, window });
    } catch (error) {
      if (liveSession(sessionId)?.overview.sourceRevision !== targetRevision) return;
      dispatch({ type: "hudi/raw-failed", sessionId, targetRevision, requestId, request, error: errorMessage(error) });
    }
  };
  const ensureRouteData = async (sessionId: string, route: InspectionRoute) => {
    const session = liveSession(sessionId);
    if (!session || route.root !== "file" || route.file.kind !== "hudiTable"
      || !runtime.routeIsOpen(sessionId, route)
      || !formatFileRouteIsRequestable(formatFunctions, route.file)) return;
    const targetRevision = session.overview.sourceRevision;
    const stillCurrent = () => liveSession(sessionId)?.overview.sourceRevision === targetRevision
      && runtime.routeIsOpen(sessionId, route);
    await runtime.ensureQuickLook(sessionId, route);
    if (!stillCurrent()) return;
    if (!liveSession(sessionId)?.hudiRevision.root) await loadRevisionRoot(sessionId);
    if (!stillCurrent()) return;
    const held = liveSession(sessionId);
    if (!held || held.overview.targetKind !== "hudiTable") return;
    const request = hudiPageRequestForRoute(route);
    const committed = held.hudiRevision.routePage.committedRequest;
    if (request && (!committed || !sameHudiPageRequest(committed, request))) {
      await loadRevisionPage(sessionId, request);
      if (!stillCurrent()) return;
    }
    const page = route.file.page;
    if (page.page === "raw-value") {
      await loadRetainedRaw(sessionId, { valueRef: page.valueRef, offset: 0, length: 65_536 });
      return;
    }
    if (page.page === "active-base-file" && formatFunctionIsRequestable(formatFunctions, "hudi.child.parquet.structure")) {
      await runtime.ensurePrivateParquetRoute(sessionId, route);
    }
  };
  return { loadRevisionRoot, loadRevisionPage, loadRetainedRaw, ensureRouteData, initializeSession: ensureRouteData };
}
