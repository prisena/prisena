import type { InspectionRoute } from "../../types";
import { getSessionState } from "../../workbench/workspaceSelectors";
import { sessionIsLive } from "../../workbench/workspaceState";
import {
  FormatFrontendError,
  type FormatSessionIOContribution,
  type FormatSessionIORuntime,
} from "./types";

function ownsLiveSession(runtime: FormatSessionIORuntime, sessionId: string): boolean {
  const session = getSessionState(runtime.getWorkspace(), sessionId);
  return Boolean(
    session
    && sessionIsLive(session)
    && session.overview.targetKind === "csvFile",
  );
}

function requireRoute(
  runtime: FormatSessionIORuntime,
  route: Extract<InspectionRoute, { root: "file" }>,
): boolean {
  try {
    runtime.formatFunctions.requireRequestable(
      runtime.formatFunctions.projectRoute(route.file).required.functionId,
    );
    return true;
  } catch (error) {
    if (error instanceof FormatFrontendError && error.code === "functionUnavailable") {
      return false;
    }
    throw error;
  }
}

/** CSV has no structure reads; its Session plan owns only Route Quick Look. */
export function createCsvSessionIO(
  runtime: FormatSessionIORuntime,
): FormatSessionIOContribution {
  const ensureRouteData = async (sessionId: string, route: InspectionRoute) => {
    if (
      route.root !== "file"
      || route.file.kind !== "csvFile"
      || !ownsLiveSession(runtime, sessionId)
      || !runtime.routeIsOpen(sessionId, route)
      || !requireRoute(runtime, route)
    ) return;
    await runtime.ensureQuickLook(sessionId, route);
  };
  return {
    ensureRouteData,
    initializeSession: ensureRouteData,
  };
}
