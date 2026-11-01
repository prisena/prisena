import type { QueryExecutionReading, RunEvidence } from "../types";
import type { FormatJobFailure, FormatJobReading } from "./formatOperation";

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
  /**
   * The Run ended and the Workbench is claiming what it left (ADR-0181
   * decision 5): a succeeded Run's Results decoded, or a failed or canceled
   * Run's evidence is about to be fetched. Called at most once; from here
   * the Query settles with its Run whatever happens to its Worker.
   */
  onDelivering?(): void;
}

export type QueryCancelDisposition = "accepted" | "tooLate" | "notRegistered";

/** The Query reading; Host-only Open progress and terminal states have none. */
export function queryJobReading(reading: FormatJobReading): QueryExecutionReading | null {
  if (reading.state === "copyingSource" || reading.state === "succeeded" || reading.state === "failed" || reading.state === "canceled") return null;
  return {
    state: reading.state,
    phase: reading.phase ?? null,
    completed: reading.completed ?? null,
    total: reading.total ?? null,
  };
}

/** The Query was canceled; a canceled Run carries the evidence it left, when it left any (ADR-0180 decision 10). */
export class QueryCanceledError extends Error {
  constructor(readonly evidence: RunEvidence | null = null) {
    super("The Query was canceled");
    this.name = "QueryCanceledError";
  }
}

/**
 * A succeeded Run whose Tab closed while its result was claimed (ADR-0181
 * decision 5, #654 D9): the Job was released and nothing it produced is
 * published. The Run ends as its Worker reported it — succeeded — a record
 * only, without Results or evidence; a release is never the reader's cancel.
 */
export class QueryReleasedError extends Error {
  constructor(readonly runId: string, readonly durationMs: number | null) {
    super("The Run's Tab closed before its result was claimed");
    this.name = "QueryReleasedError";
  }
}

/** A failed Run that left its partial Run Evidence: the Worker's failure, and what was delivered. */
export class QueryFailedWithEvidence extends Error {
  constructor(readonly failure: FormatJobFailure, readonly evidence: RunEvidence) {
    super(failure.message, { cause: failure });
    this.name = "QueryFailedWithEvidence";
  }
}
