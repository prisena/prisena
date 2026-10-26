import { useI18n } from "../../i18n";
import type { QueryFailure } from "../../types";

/**
 * A Query's failure, said once where it belongs (ADR-0180): a failed Run's on
 * its own Run page, a refused submission's beside Run on the editor page.
 * Properties describes delivered evidence, never a failure.
 */
export function QueryFailureAlert({ failure, tables, refused = false, announce = true }: {
  failure: QueryFailure;
  tables: readonly string[];
  /** The submission never became a Run: no Tab, no number. */
  refused?: boolean;
  /**
   * Whether this copy is the failure's alert. A second copy that only shows
   * it again (the editor's refusal details) must not announce it twice.
   */
  announce?: boolean;
}) {
  const { t } = useI18n();
  const planning = failure.code === "queryPlanningFailed";
  const workerLost = failure.code === "workerLost";
  const detail = failure.code !== null || failure.diagnostic || failure.detailOmitted;
  return (
    <div className="query-error" role={announce ? "alert" : undefined} data-error-category="query" data-query-refused={refused || undefined}>
      {refused && <span className="query-error__kicker">{t("query.refusedKicker")}</span>}
      <strong>
        {planning ? t("query.failurePlanningHeadline")
          : workerLost ? t(refused ? "query.refusedWorkerLostHeadline" : "query.failureWorkerLostHeadline")
            : failure.message}
      </strong>
      {planning && (
        <>
          <p>{t("query.failurePlanningGuidance")}</p>
          <p className="query-error__tables">
            <span>{t("query.failureTables")}</span>
            {tables.length === 0 ? <span>{t("query.catalogEmpty")}</span>
              : tables.map((name) => <code key={name} title={name.length > 64 ? name : undefined}>{name}</code>)}
          </p>
        </>
      )}
      {workerLost && <p>{t("query.failureWorkerLostGuidance")}</p>}
      {detail && (
        <details className="query-error__detail">
          <summary>{t("query.failureDetails")}</summary>
          {failure.code !== null && <code>{failure.code}{failure.subject === null ? "" : ` (${failure.subject})`}</code>}
          {failure.diagnostic && <pre>{failure.diagnostic.message}</pre>}
          {failure.diagnostic?.truncated && <p>{t("operationFailure.diagnosticTruncated")}</p>}
          {failure.detailOmitted && <p>{t("operationFailure.detailOmitted")}</p>}
        </details>
      )}
    </div>
  );
}
