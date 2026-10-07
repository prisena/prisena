import { useState, type ReactNode } from "react";
import { useI18n } from "../../i18n";
import type { ApplicationSettingsView } from "../../applicationSettings";
import type { WorkerQueryResourceProjection } from "../../generated/wire/types";

const readingKey = (reading: WorkerQueryResourceProjection) => JSON.stringify([
  reading.worker.workerGroupId, reading.worker.entryReference, reading.worker.epochReference,
]);

/** Capacity and last-ACK use are distinct; exact identities stay in disclosure. */
export function WorkerQueryResources({ view, onRefresh, policyNotice }: {
  view: ApplicationSettingsView;
  onRefresh(): Promise<void>;
  policyNotice?: ReactNode;
}) {
  const { formats, t } = useI18n();
  const [refreshing, setRefreshing] = useState(false);
  const [unavailable, setUnavailable] = useState(false);
  const capacity = (memory: number | null, units: number | null) => t("settings.workerJobs.capacitySummary", {
    memory: memory === null ? t("settings.workerJobs.unlimitedCapacity") : t("settings.workerJobs.memoryCapacity", { value: formats.number(memory) }),
    units: units === null ? t("settings.workerJobs.unlimitedCapacity") : formats.number(units),
  });
  const readings = unavailable ? [] : view.workerJobs.queryResources;
  const refresh = async () => {
    if (refreshing) return;
    setRefreshing(true);
    try { await onRefresh(); setUnavailable(false); }
    catch { setUnavailable(true); }
    finally { setRefreshing(false); }
  };
  return <section className="settings-resources" data-query-resource-reading aria-label={t("settings.workerJobs.resourceSummary")}>
    <div className="settings-resources__header">
      <h3>{t("settings.workerJobs.resourceSummary")}</h3>
      <button type="button" disabled={refreshing} onClick={() => { void refresh(); }}>{t("settings.workerJobs.refreshResources")}</button>
    </div>
    <dl className="settings-resources__facts" data-resource-summary>
      <dt>{t("settings.workerJobs.configuredCapacity")}</dt>
      <dd>{capacity(view.workerJobs.queryMemoryMib.value, view.workerJobs.queryExecutionUnits.value)}</dd>
      {readings.length === 0 && <>
        <dt>{t("settings.workerJobs.currentUse")}</dt><dd>{t("settings.workerJobs.resourceUseUnknown")}</dd>
        <dt>{t("settings.workerJobs.resourceStatus")}</dt><dd role="status">{t("settings.workerJobs.resourceUnavailable")}</dd>
      </>}
    </dl>
    {readings.map((reading, index) => <div key={readingKey(reading)} className="settings-resources__worker">
      <h4>{t("settings.workerJobs.workerNumber", { number: formats.number(index + 1) })}</h4>
      <dl className="settings-resources__facts" data-resource-summary>
        {reading.status !== null && <><dt>{t("settings.workerJobs.effectiveCapacity")}</dt><dd>{capacity(reading.status.effectiveMemoryMib, reading.status.effectiveExecutionUnits)}</dd></>}
        <dt>{t("settings.workerJobs.currentUse")}</dt>
        <dd>{reading.status === null ? t("settings.workerJobs.resourceUseUnknown") : t("settings.workerJobs.useSummary", {
          reserved: formats.bytes(reading.status.memoryReservedBytes), units: formats.number(reading.status.executionUnitsInUse),
        })}</dd>
        <dt>{t("settings.workerJobs.resourceStatus")}</dt>
        <dd role="status">{reading.status === null ? t("settings.workerJobs.resourceUnavailable") : <>
          {t(reading.status.drainingQueries > 0 ? "settings.workerJobs.statusDraining" : reading.status.overcommitted ? "settings.workerJobs.statusOvercommitted" : "settings.workerJobs.statusApplied")}
          {reading.status.drainingQueries > 0 && reading.status.overcommitted && <> · {t("settings.workerJobs.statusOvercommitted")}</>}
        </>}</dd>
      </dl>
    </div>)}
    <p className="settings-resources__note">{t("settings.workerJobs.resourceSummaryMeaning")}</p>
    {view.workerJobs.application.policyState !== "applied" && policyNotice}
    <details className="settings-resources__details">
      <summary>{t("settings.workerJobs.resourceDetails")}</summary>
      {view.workerJobs.application.policyState === "applied" && policyNotice}
      <p>{t("settings.workerJobs.resourceReading")}</p>
      {readings.map(reading => <ResourceDetails key={readingKey(reading)} reading={reading} />)}
      <p>{t("settings.workerJobs.resultReservationFormula")}</p>
    </details>
  </section>;
}

function ResourceDetails({ reading }: { reading: WorkerQueryResourceProjection }) {
  const { formats, t } = useI18n();
  const status = reading.status;
  const limit = (value: number | null) => value === null ? t("settings.workerJobs.unlimitedCapacity") : formats.number(value);
  return <section className="settings-resources__identity" aria-label={reading.worker.workerGroupId}>
    <dl className="settings-resources__facts">
      <dt>{t("settings.workerJobs.producerIdentity")}</dt><dd><code>{reading.worker.workerGroupId}</code></dd>
      <dt>{t("settings.workerJobs.entryIdentity")}</dt><dd><code>{reading.worker.entryReference}</code></dd>
      <dt>{t("settings.workerJobs.epochIdentity")}</dt><dd><code>{reading.worker.epochReference}</code></dd>
      {status !== null && <>
        <dt>{t("settings.workerJobs.cohortIdentity")}</dt><dd><code>{status.cohortId}</code></dd>
        <dt>{t("settings.workerJobs.ackSequence")}</dt><dd><code>{status.readingSequence}</code></dd>
        <dt>{t("settings.workerJobs.readRevision")}</dt><dd><code>{reading.readDocumentRevision}</code></dd>
        <dt>{t("settings.workerJobs.targetRevision")}</dt><dd><code>{status.targetRevision}</code></dd>
        <dt>{t("settings.workerJobs.effectiveRevision")}</dt><dd><code>{status.effectiveRevision}</code></dd>
        <dt>{t("settings.workerJobs.targetCapacity")}</dt><dd>{t("settings.workerJobs.capacityDetails", { memory: limit(status.targetMemoryMib), units: limit(status.targetExecutionUnits) })}</dd>
        <dt>{t("settings.workerJobs.effectiveCapacity")}</dt><dd>{t("settings.workerJobs.capacityDetails", { memory: limit(status.effectiveMemoryMib), units: limit(status.effectiveExecutionUnits) })}</dd>
        <dt>{t("settings.workerJobs.reservedBytes")}</dt><dd><code>{status.memoryReservedBytes}</code></dd>
        <dt>{t("settings.workerJobs.peakBytes")}</dt><dd><code>{status.memoryPeakBytes}</code></dd>
        <dt>{t("settings.workerJobs.unitsInUse")}</dt><dd>{formats.number(status.executionUnitsInUse)}</dd>
        <dt>{t("settings.workerJobs.drainingCount")}</dt><dd>{formats.number(status.drainingQueries)}</dd>
        <dt>{t("settings.workerJobs.overcommittedFlag")}</dt><dd><code>{String(status.overcommitted)}</code></dd>
        <dt>{t("settings.workerJobs.accountingFaultFlag")}</dt><dd><code>{String(status.accountingFault)}</code></dd>
      </>}
    </dl>
    {status === null ? <p>{t("settings.workerJobs.resourceUnavailable")}</p> : <>
      {status.drainingQueries > 0 && <p>{t("settings.workerJobs.resourceDraining", { count: formats.number(status.drainingQueries) })}</p>}
      {status.overcommitted && <p>{t("settings.workerJobs.resourceOvercommitted")}</p>}
    </>}
  </section>;
}
