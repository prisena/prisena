import { useI18n } from "../../i18n";
import type { WorkbenchFailure } from "../../types";
import { FailureDetails, failureHeadline } from "../workbench/FailureDetails";

export function queryFailureHeadline(failure: WorkbenchFailure, t: ReturnType<typeof useI18n>["t"], refused: boolean): string {
  if (failure.code === "queryPlanningFailed") {
    switch (failure.diagnostic?.planningCategory) {
      case "unknownTable": return t("query.failureUnknownTableHeadline");
      case "readOnlyRequired": return t("query.failureReadOnlyHeadline");
      default: return t("query.failurePlanningHeadline");
    }
  }
  if (failure.code === "workerLost") return t(refused ? "query.refusedWorkerLostHeadline" : "query.failureWorkerLostHeadline");
  return failureHeadline(failure, t);
}

/**
 * A Query's failure, said once where it belongs (ADR-0180): a failed Run's on
 * its own Run page, a refused submission's beside Run on the editor page.
 * Properties describes delivered evidence, never a failure.
 */
export function QueryFailureAlert({ failure, tables, refused = false, announce = true }: {
  failure: WorkbenchFailure;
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
  const category = failure.diagnostic?.planningCategory;
  const workerLost = failure.code === "workerLost";
  return (
    <div className="query-error" role={announce ? "alert" : undefined} data-error-category="query" data-query-refused={refused || undefined}>
      {refused && <span className="query-error__kicker">{t("query.refusedKicker")}</span>}
      <strong>{queryFailureHeadline(failure, t, refused)}</strong>
      {planning && category !== "readOnlyRequired" && (
        <>
          {category == null && <p>{t("query.failurePlanningGuidance")}</p>}
          <p className="query-error__tables">
            <span>{t("query.failureTables")}</span>
            {tables.length === 0 ? <span>{t("query.catalogEmpty")}</span>
              : tables.map((name) => <code key={name} title={name.length > 64 ? name : undefined}>{name}</code>)}
          </p>
        </>
      )}
      {workerLost && <p>{t("query.failureWorkerLostGuidance")}</p>}
      <FailureDetails failure={failure} />
    </div>
  );
}
