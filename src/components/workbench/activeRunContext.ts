import type { InspectionSessionBinding, QueryRun, WorkerPresentationBinding } from "../../types";

export interface ActiveRunContext {
  readonly kind: "runSnapshot";
  readonly sessionId: string;
  readonly tabId: string;
  readonly sourceName: string;
  readonly producer: WorkerPresentationBinding | null;
  readonly run: QueryRun;
}

/**
 * Projects only the immutable result snapshot bound to the active Run Tab.
 * The explicit runId equality check fails closed when a binding is malformed
 * instead of showing a newer Session result under an older Run Tab.
 */
export function projectActiveRunContext(
  session: InspectionSessionBinding | null,
): ActiveRunContext | null {
  const run = session?.runSnapshot ?? null;
  if (
    session?.tab.kind !== "run"
    || run === null
    || run.runId !== session.tab.runId
    || run.providerId !== (session.tab.producer?.workerGroupId ?? null)
  ) return null;
  return {
    kind: "runSnapshot",
    sessionId: session.tab.sessionId,
    tabId: session.tab.tabId,
    sourceName: session.tab.sourceName,
    producer: session.tab.producer,
    run,
  };
}
