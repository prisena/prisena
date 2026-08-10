import type { InspectionSessionBinding, QueryResult } from "../../types";

export type ActiveRunContext =
  | {
      readonly kind: "fileLatest";
      readonly sessionId: string;
      readonly tabId: string;
      readonly sourceName: string;
      readonly query: QueryResult;
    }
  | {
      readonly kind: "runSnapshot";
      readonly sessionId: string;
      readonly tabId: string;
      readonly sourceName: string;
      readonly query: QueryResult;
    };

/**
 * Projects the Run that belongs to the active Tab without weakening Run
 * immutability. A File Tab may point at its Session's Latest successful Run;
 * a Run Tab may use only the snapshot bound to that Tab and never falls back
 * to a newer Session result.
 */
export function projectActiveRunContext(
  session: InspectionSessionBinding | null,
): ActiveRunContext | null {
  if (!session) return null;
  if (session.tab.kind === "file") {
    return session.latestRun ? {
      kind: "fileLatest",
      sessionId: session.tab.sessionId,
      tabId: session.tab.tabId,
      sourceName: session.tab.sourceName,
      query: session.latestRun,
    } : null;
  }
  return session.data.query ? {
    kind: "runSnapshot",
    sessionId: session.tab.sessionId,
    tabId: session.tab.tabId,
    sourceName: session.tab.sourceName,
    query: session.data.query,
  } : null;
}
