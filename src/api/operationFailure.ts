import { FormatJobFailure, formatFailureIdentity, formatHostErrorMessage, hostRefusal } from "./formatOperation";
import { QueryFailedWithEvidence } from "./queryOperation";
import { errorMessage } from "../shared/errors";
import type { WorkbenchFailure, WorkerPresentationBinding } from "../types";

/** Preserve a validated refusal or terminal event through Workbench state. */
export function operationFailureFromError(
  error: unknown,
  worker?: WorkerPresentationBinding,
): WorkbenchFailure {
  // Partial Run Evidence stays on its own claim path.
  const failure = error instanceof QueryFailedWithEvidence ? error.failure : error;
  if (failure instanceof FormatJobFailure) return {
    message: failure.summary,
    code: failure.state === "canceled" ? "canceled"
      : failure.code === "workerEpochFailed" ? "workerLost" : failure.code,
    subject: failure.subject,
    diagnostic: failure.diagnostic,
    detailOmitted: failure.detailOmitted,
    origin: failure.origin,
    developerDetail: failure.developerDetail,
    developerDetailOmitted: failure.developerDetailOmitted,
    jobId: failure.jobId,
    worker: failure.worker ?? worker,
  };
  const refusal = hostRefusal(failure);
  if (refusal !== null) {
    const domain = refusal.operationFailure;
    const code = domain?.code ?? refusal.code;
    const subject = domain?.subject ?? refusal.subject;
    return {
      message: formatFailureIdentity(code, subject),
      code: code === "workerEpochFailed" ? "workerLost" : code,
      subject,
      diagnostic: domain?.diagnostic,
      detailOmitted: domain?.detailOmitted ?? false,
      origin: domain?.origin,
      developerDetail: domain?.developerDetail,
      developerDetailOmitted: domain?.developerDetailOmitted,
      worker,
    };
  }
  const message = errorMessage(failure);
  return {
    message: message.trimStart().startsWith("{") ? formatHostErrorMessage(message) : message,
    code: null,
    subject: null,
    detailOmitted: false,
    worker,
  };
}
