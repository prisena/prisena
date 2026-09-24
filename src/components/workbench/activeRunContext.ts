import type { InspectionSessionBinding, QueryResult, WorkerPresentationBinding } from "../../types";

export interface ActiveRunContext {
  readonly kind: "runSnapshot";
  readonly sessionId: string;
  readonly tabId: string;
  readonly sourceName: string;
  readonly producer: WorkerPresentationBinding | null;
  readonly query: QueryResult;
}

/**
 * Projects only the immutable result snapshot bound to the active Run Tab.
 * The explicit runId equality check fails closed when a binding is malformed
 * instead of showing a newer Session result under an older Run Tab.
 */
export function projectActiveRunContext(
  session: InspectionSessionBinding | null,
): ActiveRunContext | null {
  if (
    session?.tab.kind !== "run"
    || session.runSnapshot == null
    || session.runSnapshot.runId !== session.tab.runId
  ) return null;
  return {
    kind: "runSnapshot",
    sessionId: session.tab.sessionId,
    tabId: session.tab.tabId,
    sourceName: session.tab.sourceName,
    producer: session.tab.producer,
    query: session.runSnapshot,
  };
}
