import { FormatJobFailure } from "../api/formatOperation";
import { errorMessage } from "../shared/errors";
import type { QueryFailure } from "../types";

/** Keep native detail structured; never recover it by parsing an Error's text. */
export function queryFailureFromError(error: unknown): QueryFailure {
  if (error instanceof FormatJobFailure) return {
    message: error.summary,
    code: error.code,
    subject: error.subject,
    diagnostic: error.diagnostic,
    detailOmitted: error.detailOmitted,
  };
  return { message: errorMessage(error), code: null, subject: null, detailOmitted: false };
}
