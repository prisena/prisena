import { FormatJobFailure, hostRefusal } from "../api/formatOperation";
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
  // A Host that refused a command of the Run because its Worker's epoch
  // ended — its Results fetch, say, before the Worker directory reported the
  // loss — names the same loss (#656 scenario 28).
  const refusal = hostRefusal(failure);
  if (refusal?.code === "workerEpochFailed") {
    return { message: errorMessage(failure), code: "workerLost", subject: refusal.subject, detailOmitted: false };
  }
  return { message: errorMessage(failure), code: null, subject: null, detailOmitted: false };
}
