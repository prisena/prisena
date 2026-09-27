import { useI18n } from "../../i18n";
import type { QueryExecutionProgress } from "../../types";
import { Spinner } from "../primitives/Spinner";

/**
 * The shared Query status: only Worker-observed stages of the runtime Query
 * service (execute, validate); none implies a percentage.
 */
export function QueryLoadingStatus({ progress }: { progress: QueryExecutionProgress }) {
  const { t } = useI18n();
  const state = progress.reading?.state;
  const title = progress.cancelRequested
    ? "query.cancelRequested"
    : state === "canceling" ? "query.canceling"
      : state === "queued" ? "query.queued"
        : state === "awaitingCredentials" ? "query.awaitingCredentials"
          : state === "unseen" ? "query.verifyingSubmission"
            : state === "running" ? "query.executing" : "query.preparing";
  const phase = progress.reading?.phase;
  const phaseCopy = phase === "execute" ? "query.phaseExecute"
    : phase === "validate" ? "query.phaseValidate" : null;
  const completed = progress.reading?.completed;
  const total = progress.reading?.total;
  return <>
    <div className="opening-page__status-heading">
      <span className="opening-page__indicator" aria-hidden="true"><Spinner /></span>
      <strong>{t(title)}</strong>
      <span className="opening-page__live" aria-hidden="true">{t("workspace.openInProgress")}</span>
    </div>
    <div className="opening-page__activity" aria-hidden="true"><span /></div>
    <p>{phaseCopy ? t(phaseCopy) : t("query.executingHelp")}</p>
    {completed !== null && completed !== undefined && total !== null && total !== undefined
      && <p>{t("query.workerSteps", { completed, total })}</p>}
  </>;
}
