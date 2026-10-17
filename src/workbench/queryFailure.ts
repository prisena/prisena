import { FormatJobFailure } from "../api/formatOperation";
import { QueryFailedWithEvidence } from "../api/queryOperation";
import { errorMessage } from "../shared/errors";
import type { QueryFailure } from "../types";

/** Keep native detail structured; never recover it by parsing an Error's text. */
export function queryFailureFromError(error: unknown): QueryFailure {
  // A failed Run that left partial evidence fails as its Worker reported.
  const failure = error instanceof QueryFailedWithEvidence ? error.failure : error;
  if (failure instanceof FormatJobFailure) return {
    message: failure.summary,
    // The Job watch can report epoch loss before the Worker directory does.
    // Both paths use the Run's workerLost failure code; native detail stays verbatim.
    code: failure.code === "workerEpochFailed" ? "workerLost" : failure.code,
    subject: failure.subject,
    diagnostic: failure.diagnostic,
    detailOmitted: failure.detailOmitted,
  };
  return { message: errorMessage(failure), code: null, subject: null, detailOmitted: false };
}
