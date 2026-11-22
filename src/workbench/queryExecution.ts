import type { RefObject } from "react";
import { inspectorApi } from "../api";
import { BUILD_QUERY } from "../buildSelection";
import { operationFailureFromError } from "../api/operationFailure";
import { sessionIsLive, type InspectorWorkspaceState } from "./workspaceState";
import type { WorkspaceDispatch } from "./useWorkspaceReducer";
import { getSessionState, getTabState } from "./workspaceSelectors";
import {
  FormatFrontendError,
  type FormatCapabilities,
} from "../formats/frontend";
import { QueryCanceledError, QueryFailedWithEvidence, QueryReleasedError } from "../api/queryOperation";
import {
  enabledPluginPerformanceContext,
  observePluginPerformance,
  pluginPerformanceNow,
} from "../api/pluginPerformance";
import { armPluginGridPerformance, pluginRenderPerformance } from "../api/pluginRenderPerformance";
import type { RunInput } from "../types";

export const SELECT_ALL_SQL = "SELECT * FROM data";
export type QueryExecutionOutcome = "succeeded" | "failed" | "canceled" | "busy" | "unavailable" | "closed";
let nextQueryAttempt = 0;

/** Each Session's unfinished Query settles once; closing its last Tab waits on it. */
const settling = new Map<string, Promise<QueryExecutionOutcome>>();

/** Resolves when this Session's unfinished Query has settled, at once when there is none. */
export function sessionQuerySettled(sessionId: string): Promise<QueryExecutionOutcome | null> {
  return settling.get(sessionId) ?? Promise.resolve(null);
}

/**
 * Submit the editor page's SQL (ADR-0180 decision 4). Shared by Run and the
 * Explorer's Query Current File; the reducer owns admission. The Run Input
 * freezes here: the SQL and the Session's metrics choice. The submission
 * becomes a Run when the Job's `submitted` arrives, and only then gets its
 * Run Tab and number; a refusal before that stays on the editor page.
 */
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
  const attemptId = `query-attempt-${++nextQueryAttempt}`;
  const cancelFeedbackKey = `cancel-feedback:${attemptId}`;
  const performanceContext = enabledPluginPerformanceContext(
    "query", overview.worker?.workerGroupId, attemptId, overview.worker?.epochReference,
  );
  const queryStartedAt = pluginPerformanceNow(performanceContext);
  const feedbackKey = `feedback:${attemptId}`;
  pluginRenderPerformance.arm(performanceContext,
    { key: feedbackKey, kind: "feedback" }, queryStartedAt);
  const input: RunInput = Object.freeze({
    sql,
    captureProfile: Object.freeze({ runtimeMetrics: session.runtimeMetrics }),
  });
  if (!dispatch({
    type: "run/submitted", sessionId, tabId, attemptId, input, submittedAtMillis: performance.now(),
  })) {
    pluginRenderPerformance.expire(feedbackKey, "admissionRejected", "failed");
    return "busy";
  }
  let resolveSettled!: (outcome: QueryExecutionOutcome) => void;
  const settled = new Promise<QueryExecutionOutcome>((resolve) => { resolveSettled = resolve; });
  settling.set(sessionId, settled);
  const settle = (outcome: QueryExecutionOutcome): QueryExecutionOutcome => {
    if (settling.get(sessionId) === settled) settling.delete(sessionId);
    resolveSettled(outcome);
    return outcome;
  };
  try {
    const query = await inspectorApi.runQuery(sessionId, input, {
      attemptId,
      onAccepted(runId) {
        dispatch({ type: "run/accepted", sessionId, attemptId, runId, acceptedAtMillis: performance.now() });
      },
      onProgress(reading) {
        dispatch({ type: "run/progress", sessionId, attemptId, reading });
      },
      // The Run ended and its claim passed the point of no return: Worker
      // loss no longer fails it (ADR-0181 decision 5, #654 Q5).
      onDelivering() {
        dispatch({ type: "run/delivering", sessionId, attemptId });
      },
    });
    pluginRenderPerformance.expire(feedbackKey, "feedbackSuperseded", "canceled");
    pluginRenderPerformance.expire(cancelFeedbackKey, "feedbackSuperseded", "canceled");
    const publishStartedAt = pluginPerformanceNow(performanceContext);
    pluginRenderPerformance.arm(performanceContext,
      { key: query.runId, jobId: query.runId }, queryStartedAt);
    armPluginGridPerformance(performanceContext,
      { key: query.runId, jobId: query.runId }, queryStartedAt, query.table);
    const published = dispatch({ type: "run/succeeded", sessionId, attemptId, query });
    observePluginPerformance(performanceContext, "statePublish", publishStartedAt,
      { jobId: query.runId, outcome: published ? "observed" : "failed" });
    if (!published) {
      pluginRenderPerformance.expire(query.runId, "publicationRejected", "failed");
      pluginRenderPerformance.expire(query.runId, "publicationRejected", "failed", "grid");
      // A stale attempt is already settled and refuses this too; an exact
      // attempt whose Run was not admitted must not keep its Tab running.
      dispatch({ type: "run/failed", sessionId, attemptId, endedAtMillis: performance.now(),
        error: operationFailureFromError("The producing plugin did not admit this Run for its Session.") });
      return settle("failed");
    }
    return settle("succeeded");
  } catch (error) {
    pluginRenderPerformance.expire(feedbackKey, "requestFailed", "failed");
    // Its Tab closed while its result was claimed: the Run ends Succeeded,
    // a record only, and nothing of it is published (#654 D9).
    if (error instanceof QueryReleasedError) {
      pluginRenderPerformance.expire(cancelFeedbackKey, "feedbackSuperseded", "canceled");
      dispatch({ type: "run/released", sessionId, attemptId, runId: error.runId, durationMs: error.durationMs });
      return settle("closed");
    }
    // A failed or canceled Run carries the partial Run Evidence it left.
    if (error instanceof QueryCanceledError) {
      pluginRenderPerformance.expire(cancelFeedbackKey, "feedbackSuperseded", "canceled");
      dispatch({ type: "run/canceled", sessionId, attemptId, endedAtMillis: performance.now(), evidence: error.evidence });
      return settle("canceled");
    }
    pluginRenderPerformance.expire(cancelFeedbackKey, "requestFailed", "failed");
    dispatch({
      type: "run/failed", sessionId, attemptId, endedAtMillis: performance.now(), error: operationFailureFromError(error, overview.worker ?? undefined),
      evidence: error instanceof QueryFailedWithEvidence ? error.evidence : null,
    });
    return settle("failed");
  }
}

/**
 * Cancel the Session's accepted, unfinished Run (ADR-0180 decision 4). From a
 * Run Tab only that Tab's own Run; a submission not yet accepted has no
 * Cancel. A late cancel leaves the Run to end as it would have; one during
 * its evidence's delivery stops the delivery and keeps what arrived, the
 * capture not kept as canceled (ADR-0181 decision 5).
 */
export async function cancelSessionQuery(
  workspaceRef: RefObject<InspectorWorkspaceState>,
  dispatch: WorkspaceDispatch,
  sessionId: string,
  tabId: string,
): Promise<void> {
  const session = getSessionState(workspaceRef.current, sessionId);
  const inFlight = session?.inFlight;
  const tab = getTabState(workspaceRef.current, tabId);
  if (!inFlight || inFlight.runId === null || !tab) return;
  if (tab.kind === "run" && (tab.sessionId !== sessionId || tab.execution.runId !== inFlight.runId)) return;
  if (tab.kind !== "run" && (tab.kind !== "file" || tab.sessionId !== sessionId)) return;
  const attemptId = inFlight.attemptId;
  const performanceContext = enabledPluginPerformanceContext(
    "query", session.overview.worker?.workerGroupId, attemptId,
    session.overview.worker?.epochReference,
  );
  const cancelFeedbackKey = `cancel-feedback:${attemptId}`;
  pluginRenderPerformance.arm(performanceContext,
    { key: cancelFeedbackKey, kind: "cancelFeedback" },
    pluginPerformanceNow(performanceContext));
  if (!dispatch({ type: "run/cancel-requested", sessionId, attemptId })) {
    pluginRenderPerformance.expire(cancelFeedbackKey, "admissionRejected", "failed");
    return;
  }
  try {
    if (await inspectorApi.cancelQuery(sessionId, attemptId) === "accepted") return;
  } catch {
    // A failed control call never manufactures a canceled Query.
  }
  pluginRenderPerformance.expire(cancelFeedbackKey, "controlRefused", "failed");
  dispatch({ type: "run/cancel-refused", sessionId, attemptId });
}

/**
 * The Session's unfinished Run lost its Tab (ADR-0180 decision 6): whatever
 * its phase, its claim fetches nothing more and releases the Job instead of
 * acknowledging it, and nothing of it is published (ADR-0181 decision 5,
 * #654 D9). Call it before the Tab's cancel, so the cancel cannot keep what
 * nobody will read.
 */
export function releaseSessionQuery(workspace: InspectorWorkspaceState, sessionId: string, runId: string): void {
  const inFlight = getSessionState(workspace, sessionId)?.inFlight;
  if (!inFlight || inFlight.runId !== runId) return;
  inspectorApi.releaseQuery(sessionId, inFlight.attemptId);
}
