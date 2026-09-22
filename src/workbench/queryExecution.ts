import type { RefObject } from "react";
import { inspectorApi } from "../api";
import { BUILD_QUERY } from "../buildSelection";
import { errorMessage } from "../shared/errors";
import { sessionIsLive, type InspectorWorkspaceState } from "./workspaceState";
import type { WorkspaceDispatch } from "./useWorkspaceReducer";
import { getSessionState, getTabState } from "./workspaceSelectors";
import {
  FormatFrontendError,
  type FormatCapabilities,
} from "../formats/frontend";

export const SELECT_ALL_SQL = "SELECT * FROM data";
export type QueryExecutionOutcome = "succeeded" | "failed" | "busy" | "unavailable" | "closed";

/** Shared by the SQL editor and Explorer; the reducer owns Run admission/publication. */
export async function executeSessionQuery(
  workspaceRef: RefObject<InspectorWorkspaceState>,
  dispatch: WorkspaceDispatch,
  sessionId: string,
  tabId: string,
  sql: string,
  formatFunctions: FormatCapabilities,
): Promise<QueryExecutionOutcome> {
  if (!BUILD_QUERY) return "unavailable";
  const session = getSessionState(workspaceRef.current, sessionId);
  const tab = getTabState(workspaceRef.current, tabId);
  if (!session || !sessionIsLive(session) || tab?.kind !== "file" || tab.sessionId !== sessionId) return "closed";
  const overview = session.overview;
  if (overview.worker) formatFunctions = formatFunctions.forProvider(overview.worker);
  if (overview.targetKind === "parquetFile" || overview.targetKind === "paimonTable") {
    const action = formatFunctions.projectQuery(overview.targetKind);
    if (action.kind !== "function") return "unavailable";
    try {
      formatFunctions.requireRequestable(action.functionId);
    } catch (error) {
      if (error instanceof FormatFrontendError && error.code === "functionUnavailable") {
        return "unavailable";
      }
      throw error;
    }
  }
  const icebergQuery = overview.targetKind === "icebergTable" ? overview.query : undefined;
  const deltaQuery = overview.targetKind === "deltaTable" ? overview.capabilities.query : undefined;
  const hudiQuery = overview.targetKind === "hudiTable" ? overview.query : undefined;
  if (icebergQuery?.status === "disabled" || (deltaQuery !== undefined && deltaQuery !== "available")
    || (hudiQuery !== undefined && hudiQuery.status !== "available")) return "unavailable";
  if (!dispatch({ type: "run/started", sessionId, tabId,
    execution: { sql, startedAtMillis: performance.now() },
  })) return "busy";
  try {
    const query = await inspectorApi.runQuery(sessionId, sql, icebergQuery, deltaQuery, hudiQuery);
    dispatch({ type: "run/succeeded", sessionId, tabId, query });
    return "succeeded";
  } catch (error) {
    dispatch({ type: "run/failed", sessionId, tabId, error: errorMessage(error) });
    return "failed";
  }
}
