import type { LegacyFormatSessionIORuntime } from "./legacySessionIO";
import type { InspectionRoute } from "../../types";
import { getSessionState } from "../../workbench/workspaceSelectors";
import { sessionIsLive } from "../../workbench/workspaceState";
import type {
  FormatSessionIOContribution,
} from "./types";

/**
 * Temporary Step-4 adapter over the existing fenced Paimon request runtime.
 * The module owns target/Route selection; the host retains correlation,
 * Current Revision fencing, member authority and private child admission.
 */
export interface PaimonSessionIORuntime extends LegacyFormatSessionIORuntime {
  delegatePaimonRouteData(
    sessionId: string,
    route: InspectionRoute,
  ): Promise<void>;
}

export type PaimonSessionIO = FormatSessionIOContribution;

export function createPaimonSessionIO(
  runtime: PaimonSessionIORuntime,
): PaimonSessionIO {
  const ensureRouteData = async (sessionId: string, route: InspectionRoute) => {
    const session = getSessionState(runtime.getWorkspace(), sessionId);
    if (
      !session
      || !sessionIsLive(session)
      || session.overview.targetKind !== "paimonTable"
      || route.root !== "file"
      || route.file.kind !== "paimonTable"
      || !runtime.routeIsOpen(sessionId, route)
    ) return;
    await runtime.delegatePaimonRouteData(sessionId, route);
  };

  return {
    ensureRouteData,
    initializeSession: ensureRouteData,
  };
}
