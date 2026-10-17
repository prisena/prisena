import type { QueryExecutionReading } from "../types";
import type { FormatJobReading } from "./formatOperation";

/** Status callbacks are observations of one submitted Query, not new Jobs. */
export interface QueryOperationObserver {
  readonly attemptId: string;
  /**
   * The Host and Worker accepted the submission: the Job's `submitted`, which
   * names the Run (ADR-0180 decision 1). Called at most once, before any
   * reading and before the Query settles.
   */
  onAccepted?(runId: string): void;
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
