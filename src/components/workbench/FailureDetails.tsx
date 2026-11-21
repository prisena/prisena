import { isTauri } from "@tauri-apps/api/core";
import { SELECTED_PLUGIN_MANIFESTS } from "../../buildSelection";
import { isMessageKey, useI18n } from "../../i18n";
import { copyTextToClipboard } from "../../shared/clipboard";
import type { WorkbenchFailure } from "../../types";
import { useWorkerAvailabilityPanel } from "./workerAvailabilityPanel";

export function failureHeadline(failure: WorkbenchFailure, t: ReturnType<typeof useI18n>["t"], pluginId?: string): string {
  const code = failure.originalCode ?? failure.code;
  if (code === null) return failure.message;
  const workerGroupId = failure.worker?.workerGroupId;
  const producer = workerGroupId === undefined ? undefined
    : SELECTED_PLUGIN_MANIFESTS.find((manifest) => manifest.providerId === workerGroupId)?.id;
  const plugin = producer ?? pluginId
    ?? (SELECTED_PLUGIN_MANIFESTS.length === 1 ? SELECTED_PLUGIN_MANIFESTS[0]?.id : undefined);
  const own = plugin === undefined ? "" : `failure.${plugin}.${code}`;
  const shared = `failure.shared.${code}`;
  return isMessageKey(own) ? t(own) : isMessageKey(shared) ? t(shared) : failure.message;
}

/** The same disclosure follows a failure across Tabs, Tools and Editor Windows. */
export function FailureDetails({ failure }: { failure: WorkbenchFailure }) {
  const { t } = useI18n();
  const panel = useWorkerAvailabilityPanel();
  const fields = [
    [t("operationFailure.identity"), failure.originalCode ?? failure.code],
    [t("operationFailure.subject"), failure.subject],
    [t("operationFailure.job"), failure.jobId],
    [t("operationFailure.origin"), failure.origin],
  ].flatMap(([label, value]) => label && value ? [{ label, value }] : []);
  const diagnosticNotice = failure.diagnostic?.truncated ? t("operationFailure.diagnosticTruncated")
    : failure.detailOmitted ? t("operationFailure.detailOmitted") : null;
  const developerNotice = failure.developerDetail?.truncated ? t("operationFailure.developerDetailTruncated")
    : failure.developerDetailOmitted ? t("operationFailure.developerDetailOmitted") : null;
  const developerLabel = t(failure.developerDetail?.unclassified
    ? "operationFailure.unclassifiedDeveloperDetail" : "operationFailure.developerDetail");
  const worker = failure.worker;
  const log = worker !== undefined && isTauri();
  if (fields.length === 0 && !failure.diagnostic && !failure.developerDetail && !diagnosticNotice && !developerNotice && !log) {
    return null;
  }

  return (
    <details className="failure-details" data-operation-failure-details>
      <summary>{t("query.failureDetails")}</summary>
      {fields.length > 0 && <dl>
        {fields.map(({ label, value }) => <div key={label}><dt>{label}</dt><dd><code>{value}</code></dd></div>)}
      </dl>}
      {failure.diagnostic && <div>
        <strong>{t("operationFailure.diagnostic")}</strong>
        <pre>{failure.diagnostic.message}</pre>
      </div>}
      {diagnosticNotice && <p>{diagnosticNotice}</p>}
      {failure.developerDetail && <div>
        <strong>{developerLabel}</strong>
        <pre>{failure.developerDetail.message}</pre>
      </div>}
      {developerNotice && <p>{developerNotice}</p>}
      <div className="failure-details__actions">
        <button type="button" className="control-button" onClick={() => copyTextToClipboard([
          failure.message,
          ...fields.map(({ label, value }) => `${label}: ${value}`),
          ...(failure.diagnostic ? [t("operationFailure.diagnostic"), failure.diagnostic.message] : []),
          ...(diagnosticNotice ? [diagnosticNotice] : []),
          ...(failure.developerDetail ? [developerLabel, failure.developerDetail.message] : []),
          ...(developerNotice ? [developerNotice] : []),
        ].join("\n"))}>{t("operationFailure.copy")}</button>
        {log && <button type="button" className="control-button"
          onClick={() => panel.openLog(worker.entryReference, worker.epochReference, failure.jobId)}>
          {t("workerLog.open")}
        </button>}
      </div>
    </details>
  );
}
