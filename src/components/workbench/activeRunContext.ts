import type { InspectionSessionBinding, QueryResult } from "../../types";

export interface ActiveRunContext {
  readonly kind: "runSnapshot";
  readonly sessionId: string;
  readonly tabId: string;
  readonly sourceName: string;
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
    || session.data.query === null
    || session.data.query.runId !== session.tab.runId
  ) return null;
  return {
    kind: "runSnapshot",
    sessionId: session.tab.sessionId,
    tabId: session.tab.tabId,
    sourceName: session.tab.sourceName,
    query: session.data.query,
  };
}
