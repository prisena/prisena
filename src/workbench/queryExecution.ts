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
import { QueryCanceledError } from "../api/queryOperation";
import {
  enabledPluginPerformanceContext,
  observePluginPerformance,
  pluginPerformanceNow,
} from "../api/pluginPerformance";
import { pluginRenderPerformance } from "../api/pluginRenderPerformance";

export const SELECT_ALL_SQL = "SELECT * FROM data";
export type QueryExecutionOutcome = "succeeded" | "failed" | "canceled" | "busy" | "unavailable" | "closed";
let nextQueryAttempt = 0;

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
  const attemptId = `query-attempt-${++nextQueryAttempt}`;
  const cancelFeedbackKey = `cancel-feedback:${attemptId}`;
  const performanceContext = enabledPluginPerformanceContext(
    "query", overview.worker?.workerGroupId, attemptId, overview.worker?.epochReference,
  );
  const queryStartedAt = pluginPerformanceNow(performanceContext);
  const feedbackKey = `feedback:${attemptId}`;
  pluginRenderPerformance.arm(performanceContext,
    { key: feedbackKey, kind: "feedback" }, queryStartedAt);
  if (!dispatch({ type: "run/started", sessionId, tabId,
    execution: { sql, startedAtMillis: performance.now(), attemptId },
  })) {
    pluginRenderPerformance.expire(feedbackKey, "admissionRejected", "failed");
    return "busy";
  }
  try {
    const query = await inspectorApi.runQuery(sessionId, sql, icebergQuery, deltaQuery, hudiQuery, {
      attemptId,
      onProgress(reading) {
        dispatch({ type: "run/progress", sessionId, tabId, attemptId, reading });
      },
    });
    pluginRenderPerformance.expire(feedbackKey, "feedbackSuperseded", "canceled");
    pluginRenderPerformance.expire(cancelFeedbackKey, "feedbackSuperseded", "canceled");
    const publishStartedAt = pluginPerformanceNow(performanceContext);
    pluginRenderPerformance.arm(performanceContext,
      { key: query.runId, jobId: query.runId }, queryStartedAt);
    const published = dispatch({ type: "run/succeeded", sessionId, tabId, attemptId, query });
    observePluginPerformance(performanceContext, "statePublish", publishStartedAt,
      { jobId: query.runId, outcome: published ? "observed" : "failed" });
    if (!published) {
      pluginRenderPerformance.expire(query.runId, "publicationRejected", "failed");
      // A stale attempt is already settled and refuses this too; an exact
      // attempt whose Run was not admitted must not keep its Tab running.
      dispatch({ type: "run/failed", sessionId, tabId, attemptId,
        error: "The producing plugin did not admit this Run for its Session." });
      return "failed";
    }
    return "succeeded";
  } catch (error) {
    pluginRenderPerformance.expire(feedbackKey, "requestFailed", "failed");
    if (error instanceof QueryCanceledError) {
      pluginRenderPerformance.expire(cancelFeedbackKey, "feedbackSuperseded", "canceled");
      dispatch({ type: "run/canceled", sessionId, tabId, attemptId });
      return "canceled";
    }
    pluginRenderPerformance.expire(cancelFeedbackKey, "requestFailed", "failed");
    dispatch({ type: "run/failed", sessionId, tabId, attemptId, error: errorMessage(error) });
    return "failed";
  }
}

/** The exact running File Tab owns cancellation; another Tab cannot borrow it. */
export async function cancelSessionQuery(
  workspaceRef: RefObject<InspectorWorkspaceState>,
  dispatch: WorkspaceDispatch,
  sessionId: string,
  tabId: string,
): Promise<void> {
  const tab = getTabState(workspaceRef.current, tabId);
  const attemptId = tab?.kind === "file" && tab.sessionId === sessionId
    ? tab.queryProgress?.attemptId : undefined;
  if (!attemptId) return;
  const session = getSessionState(workspaceRef.current, sessionId);
  const performanceContext = enabledPluginPerformanceContext(
    "query", session?.overview.worker?.workerGroupId, attemptId,
    session?.overview.worker?.epochReference,
  );
  const cancelFeedbackKey = `cancel-feedback:${attemptId}`;
  pluginRenderPerformance.arm(performanceContext,
    { key: cancelFeedbackKey, kind: "cancelFeedback" },
    pluginPerformanceNow(performanceContext));
  if (!dispatch({ type: "run/cancel-requested", sessionId, tabId, attemptId })) {
    pluginRenderPerformance.expire(cancelFeedbackKey, "admissionRejected", "failed");
    return;
  }
  try {
    if (await inspectorApi.cancelQuery(sessionId, attemptId) === "accepted") return;
  } catch {
    // A failed control call never manufactures a canceled Query.
  }
  pluginRenderPerformance.expire(cancelFeedbackKey, "controlRefused", "failed");
  dispatch({ type: "run/cancel-refused", sessionId, tabId, attemptId });
}
