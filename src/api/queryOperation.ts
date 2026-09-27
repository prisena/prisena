import type { QueryExecutionReading } from "../types";
import type { FormatJobReading } from "./formatOperation";

/** Status callbacks are observations of one accepted Query, not new Jobs. */
export interface QueryOperationObserver {
  readonly attemptId: string;
  onProgress(reading: QueryExecutionReading): void;
}

export type QueryCancelDisposition = "accepted" | "tooLate" | "notRegistered";

/** The observer's reading of one pushed Job reading; `null` once the Job is terminal. */
export function queryJobReading(reading: FormatJobReading): QueryExecutionReading | null {
  if (reading.state === "succeeded" || reading.state === "failed" || reading.state === "canceled") return null;
  return {
    state: reading.state,
    phase: reading.phase ?? null,
    completed: reading.completed ?? null,
    total: reading.total ?? null,
  };
}

export class QueryCanceledError extends Error {
  constructor() {
    super("The Query was canceled");
    this.name = "QueryCanceledError";
  }
}
