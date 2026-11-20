import { useEffect, useRef, useState } from "react";
import { exportWorkerLog, readWorkerLog } from "../../api/workerLogs";
import type { WorkerLogExportOutcomeV1, WorkerLogReadRequest, WorkerLogWindowV1 } from "../../generated/wire/types";
import { useI18n, type MessageKey } from "../../i18n";
import type { WorkerLogTarget } from "./workerAvailabilityPanel";

const exportMessages = {
  saved: "workerLog.saved",
  canceled: "workerLog.saveCanceled",
  unavailable: "workerLog.unavailable",
  failed: "workerLog.saveFailed",
} satisfies Record<WorkerLogExportOutcomeV1, MessageKey>;

export function WorkerLogPane({ target, name, onBack }: {
  target: WorkerLogTarget;
  name?: string;
  onBack(): void;
}) {
  const { t, formats } = useI18n();
  const [request, setRequest] = useState<WorkerLogReadRequest>({
    entryReference: target.entryReference,
    epochReference: target.epochReference,
  });
  const [reading, setReading] = useState<{
    request: WorkerLogReadRequest;
    value: WorkerLogWindowV1 | null;
    expiredEpoch?: boolean;
  } | null>(null);
  const [exporting, setExporting] = useState(false);
  const [exportOutcome, setExportOutcome] = useState<WorkerLogExportOutcomeV1 | null>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const load = useRef<{ request: WorkerLogReadRequest; pending: Promise<WorkerLogWindowV1> } | null>(null);
  const page = reading?.request === request ? reading.value : null;
  const pending = reading?.request !== request;

  useEffect(() => {
    let current = true;
    heading.current?.focus();
    if (load.current?.request !== request) load.current = { request, pending: readWorkerLog(request) };
    void load.current.pending.then(
      (value) => { if (current) setReading({ request, value }); },
      (error: unknown) => {
        if (current) setReading({ request, value: null,
          expiredEpoch: request.epochReference !== undefined && error === "workerLogUnavailable" });
      },
    );
    return () => { current = false; };
  }, [request]);

  function select(attempt?: string, afterSequence?: string, epochReference?: string) {
    setExportOutcome(null);
    setRequest({ entryReference: target.entryReference, attempt, afterSequence, epochReference });
  }

  async function save(value: WorkerLogWindowV1) {
    setExporting(true);
    setExportOutcome(null);
    try {
      setExportOutcome(await exportWorkerLog({
        entryReference: target.entryReference,
        attempt: value.attempt,
        epochReference: value.epochReference,
      }));
    } catch {
      setExportOutcome("failed");
    } finally {
      setExporting(false);
    }
  }

  return (
    <div className="worker-availability__frame worker-log">
      <div className="worker-availability__header">
        <button type="button" className="worker-availability__button" onClick={onBack}>
          {t("workerLog.back")}
        </button>
        <h2 id="worker-availability-title" ref={heading} tabIndex={-1} className="worker-availability__title">
          {t("workerLog.title")}
        </h2>
        {name && <p className="worker-availability__description">{name}</p>}
        {page && <>
          <p className="worker-log__attempt">
            {t("workerLog.attempt", { number: formats.wholeNumber(BigInt(page.attempt)) })}
            {page.attempt !== page.latestAttempt && <> · {t("workerLog.previous")}</>}
          </p>
          {page.epochReference
            ? <p className="worker-log__epoch">{t("workerLog.epoch")} <code>{page.epochReference}</code></p>
            : <p>{t("workerLog.epochUnavailable")}</p>}
        </>}
      </div>
      <div className="worker-availability__body" aria-busy={pending || undefined}>
        {pending ? <p role="status">{t("workerLog.loading")}</p>
          : page === null ? <p role="status">{t(reading?.expiredEpoch ? "workerLog.expiredEpoch" : "workerLog.unavailable")}</p>
            : <>
              {page.coverageGap && <p role="status">{t("workerLog.gap")}</p>}
              {page.transportUnavailable && <p role="status">{t("workerLog.transportUnavailable")}</p>}
              {target.jobId && <p className="worker-log__epoch">{t("workerLog.requestedJob")} <code>{target.jobId}</code></p>}
              {page.records.length === 0 ? <p>{t("workerLog.empty")}</p>
                : <ol className="worker-log__records">
                  {page.records.map((record) => (
                    <li key={record.sequence} data-related-job={record.jobId !== undefined && record.jobId === target.jobId || undefined}>
                      <strong>{t(`workerLog.kind.${record.kind}`)}</strong>
                      {record.code && <code>{record.code}{record.subject ? ` (${record.subject})` : ""}</code>}
                      {!record.code && record.subject && <code>{record.subject}</code>}
                      {record.operation && <code>{record.operation}</code>}
                      {record.jobId && <code>{record.jobId}</code>}
                      {record.origin && <code>{record.origin}</code>}
                      {record.hostKillRequested && <span>{t("workerLog.hostKill")}</span>}
                      {record.developerDetail && <div>
                        {record.kind !== "developmentNote" && <strong>{t(record.developerDetail.unclassified
                          ? "operationFailure.unclassifiedDeveloperDetail" : "operationFailure.developerDetail")}</strong>}
                        <pre>{record.developerDetail.message}</pre>
                        {record.developerDetail.truncated && <p>{t("operationFailure.developerDetailTruncated")}</p>}
                      </div>}
                    </li>
                  ))}
                </ol>}
            </>}
      </div>
      <div className="worker-log__controls worker-availability__entry-actions">
        {(request.attempt !== undefined || request.epochReference !== undefined) &&
          <button type="button" className="worker-availability__button" disabled={exporting}
            onClick={() => select()}>{t("workerLog.latest")}</button>}
        {page?.previousAttempt !== undefined && page.attempt !== page.previousAttempt &&
          <button type="button" className="worker-availability__button" disabled={exporting}
            onClick={() => select(page.previousAttempt)}>{t("workerLog.previous")}</button>}
        {page?.hasMore && <button type="button" className="worker-availability__button" disabled={exporting}
          onClick={() => select(page.attempt, page.nextSequence, page.epochReference)}>{t("workerLog.more")}</button>}
        {page && <button type="button" className="worker-availability__button" disabled={exporting}
          onClick={() => void save(page)}>{t(exporting ? "workerLog.exporting" : "workerLog.export")}</button>}
        {exportOutcome && <p role="status">{t(exportMessages[exportOutcome])}</p>}
      </div>
    </div>
  );
}
