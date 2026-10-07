import { useI18n } from "../../i18n";
import type { QueryFailure } from "../../types";

/** Query owns its failure announcement; Properties describes delivered evidence. */
export function QueryFailureAlert({ failure, tables }: { failure: QueryFailure; tables: readonly string[] }) {
  const { t } = useI18n();
  const planning = failure.code === "queryPlanningFailed";
  const detail = failure.code !== null || failure.diagnostic || failure.detailOmitted;
  return (
    <div className="query-error" role="alert" data-error-category="query">
      <strong>{planning ? t("query.failurePlanningHeadline") : failure.message}</strong>
      {planning && (
        <>
          <p>{t("query.failurePlanningGuidance")}</p>
          <p className="query-error__tables">
            <span>{t("query.failureTables")}</span>
            {tables.map((name) => <code key={name}>{name}</code>)}
          </p>
        </>
      )}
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
