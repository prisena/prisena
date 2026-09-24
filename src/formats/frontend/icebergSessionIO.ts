import type { LegacyFormatSessionIORuntime } from "./legacySessionIO";
import type { InspectionRoute } from "../../types";
import { getSessionState } from "../../workbench/workspaceSelectors";
import { sessionIsLive } from "../../workbench/workspaceState";
import type {
  FormatSessionIOContribution,
} from "./types";

/** Temporary adapter over the existing revision/member-fenced Iceberg runtime. */
export interface IcebergSessionIORuntime extends LegacyFormatSessionIORuntime {
  delegateIcebergRouteData(
    sessionId: string,
    route: InspectionRoute,
  ): Promise<void>;
}

export function createIcebergSessionIO(
  runtime: IcebergSessionIORuntime,
): FormatSessionIOContribution {
  const ensureRouteData = async (sessionId: string, route: InspectionRoute) => {
    const session = getSessionState(runtime.getWorkspace(), sessionId);
    if (
      !session
      || !sessionIsLive(session)
      || session.overview.targetKind !== "icebergTable"
      || route.root !== "file"
      || route.file.kind !== "icebergTable"
      || !runtime.routeIsOpen(sessionId, route)
    ) return;
    await runtime.delegateIcebergRouteData(sessionId, route);
  };
  return {
    ensureRouteData,
    initializeSession: ensureRouteData,
  };
}
