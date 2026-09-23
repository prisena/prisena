import type { QueryExecutionReading } from "../types";
import type { FormatJobSnapshot } from "./formatOperation";

/** Status callbacks are observations of one accepted Query, not new Jobs. */
export interface QueryOperationObserver {
  readonly attemptId: string;
  onProgress(reading: QueryExecutionReading): void;
}

export type QueryCancelDisposition = "accepted" | "tooLate" | "notRegistered";

export function queryJobReading(snapshot: FormatJobSnapshot): QueryExecutionReading | null {
  if (snapshot.state === "succeeded" || snapshot.state === "failed" || snapshot.state === "canceled") return null;
  return {
    state: snapshot.state,
    phase: snapshot.phase ?? null,
    completed: snapshot.completed ?? null,
    total: snapshot.total ?? null,
  };
}

export class QueryCanceledError extends Error {
  constructor() {
    super("The Query was canceled");
    this.name = "QueryCanceledError";
  }
}
