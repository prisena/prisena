import type { WorkbenchFailure, QueryRun, RuntimeMetricsCapture } from "../src/types";
import { inspectorWorkspaceReducer } from "../src/workbench/workspaceReducer";
import type { InspectionTabState, InspectorWorkspaceState } from "../src/workbench/workspaceState";

/**
 * The Run lifecycle the Workbench reducer admits (ADR-0180), step by step:
 * a submission from the File Tab's editor, its acceptance (the Job's
 * `submitted`), then its end. Each helper applies one action and returns the
 * reducer's state, unchanged when the reducer refused it.
 */

export interface RunStep {
  readonly attemptId?: string;
}

export function submitRun(
  state: InspectorWorkspaceState,
  sessionId: string,
  options: RunStep & {
    readonly tabId?: string;
    readonly sql?: string;
    readonly runtimeMetrics?: RuntimeMetricsCapture;
    readonly submittedAtMillis?: number | null;
  } = {},
): InspectorWorkspaceState {
  return inspectorWorkspaceReducer(state, {
    type: "run/submitted",
    sessionId,
    tabId: options.tabId ?? sessionId,
    attemptId: options.attemptId ?? "attempt-1",
    input: {
      sql: options.sql ?? "SELECT * FROM data",
      captureProfile: { runtimeMetrics: options.runtimeMetrics ?? "collect" },
    },
    submittedAtMillis: options.submittedAtMillis ?? null,
  });
}

export function acceptRun(
  state: InspectorWorkspaceState,
  sessionId: string,
  options: RunStep & { readonly runId?: string; readonly acceptedAtMillis?: number | null } = {},
): InspectorWorkspaceState {
  return inspectorWorkspaceReducer(state, {
    type: "run/accepted",
    sessionId,
    attemptId: options.attemptId ?? "attempt-1",
    runId: options.runId ?? "run-1",
    acceptedAtMillis: options.acceptedAtMillis ?? null,
  });
}

export function succeedRun(
  state: InspectorWorkspaceState,
  sessionId: string,
  query: QueryRun,
  options: RunStep = {},
): InspectorWorkspaceState {
  return inspectorWorkspaceReducer(state, {
    type: "run/succeeded",
    sessionId,
    attemptId: options.attemptId ?? "attempt-1",
    query,
  });
}

export function failRun(
  state: InspectorWorkspaceState,
  sessionId: string,
  error: WorkbenchFailure,
  options: RunStep & { readonly endedAtMillis?: number | null } = {},
): InspectorWorkspaceState {
  return inspectorWorkspaceReducer(state, {
    type: "run/failed",
    sessionId,
    attemptId: options.attemptId ?? "attempt-1",
    error,
    endedAtMillis: options.endedAtMillis ?? null,
  });
}

export function cancelRun(
  state: InspectorWorkspaceState,
  sessionId: string,
  options: RunStep & { readonly endedAtMillis?: number | null } = {},
): InspectorWorkspaceState {
  return inspectorWorkspaceReducer(state, {
    type: "run/canceled",
    sessionId,
    attemptId: options.attemptId ?? "attempt-1",
    endedAtMillis: options.endedAtMillis ?? null,
  });
}

/**
 * One Run from submission to success: its Run Tab opens at acceptance and
 * holds the Run's Results once it succeeds. The Run's id is the query's.
 */
export function completeRun(
  state: InspectorWorkspaceState,
  sessionId: string,
  query: QueryRun,
  options: RunStep & { readonly tabId?: string; readonly runtimeMetrics?: RuntimeMetricsCapture } = {},
): InspectorWorkspaceState {
  const submitted = submitRun(state, sessionId, { ...options, sql: query.sql });
  const accepted = acceptRun(submitted, sessionId, { attemptId: options.attemptId, runId: query.runId });
  return succeedRun(accepted, sessionId, query, options);
}

/** The Run Tab holding one Run, by its Run id. */
export function runTabOf(state: InspectorWorkspaceState, runId: string): Extract<InspectionTabState, { kind: "run" }> | null {
  return Object.values(state.tabs).find(
    (tab): tab is Extract<InspectionTabState, { kind: "run" }> => tab.kind === "run" && tab.execution.runId === runId,
  ) ?? null;
}

export const PLANNING_FAILURE: WorkbenchFailure = {
  message: "The Worker Job failed: queryPlanningFailed (sql)",
  code: "queryPlanningFailed",
  subject: "sql",
  detailOmitted: false,
};

/** A Run Input as the editor freezes it: the SQL with metrics collected. */
export function runInput(sql: string, runtimeMetrics: RuntimeMetricsCapture = "collect") {
  return { sql, captureProfile: { runtimeMetrics } } as const;
}
