import type { RefObject } from "react";
import { inspectorApi } from "../api";
import { errorMessage } from "../shared/errors";
import type { InspectorWorkspaceState } from "./workspaceState";
import type { WorkspaceDispatch } from "./useWorkspaceReducer";
import { getSessionState, getTabState } from "./workspaceSelectors";

export const SELECT_ALL_SQL = "SELECT * FROM data";
export type QueryExecutionOutcome = "succeeded" | "failed" | "busy" | "unavailable" | "closed";

/** Shared by the SQL editor and Explorer; the reducer owns Run admission/publication. */
export async function executeSessionQuery(
  workspaceRef: RefObject<InspectorWorkspaceState>,
  dispatch: WorkspaceDispatch,
  sessionId: string,
  tabId: string,
  sql: string,
): Promise<QueryExecutionOutcome> {
  const session = getSessionState(workspaceRef.current, sessionId);
  const tab = getTabState(workspaceRef.current, tabId);
  if (!session || session.closeRequest || tab?.kind !== "file" || tab.sessionId !== sessionId) return "closed";
  const overview = session.overview;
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
