import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { isTauri } from "@tauri-apps/api/core";
import {
  formatIdOfFunction,
  useFormatCapabilityRealm,
  useFormatCapabilityStore,
  type AdmittedWorkerEntry,
  type FormatCapabilityRealmState,
  type FormatCapabilityStore,
  type WorkerAvailabilityStatus,
} from "../../formats/frontend";
import { useI18n, type MessageKey } from "../../i18n";
import { failureMessageKey } from "../../i18n/failureCopy";
import type { StartupAdmissionDiagnostic } from "../../generated/wire/types";
import { Popover } from "../overlays/Popover";
import { Tag, type TagTone } from "../primitives/Tag";
import { useWorkerAvailabilityPanel, type WorkerLogTarget } from "./workerAvailabilityPanel";
import { WorkerLogPane } from "./WorkerLogPane";

function WorkerDiagnostic({ diagnostic, pluginId }: {
  diagnostic: StartupAdmissionDiagnostic;
  pluginId?: string;
}) {
  const { t } = useI18n();
  const key = failureMessageKey(diagnostic.code, pluginId);
  return (
    <p className="worker-availability__entry-explanation">
      {key !== undefined && <>{t(key)}<br /></>}
      <code>{t("workerAvailability.diagnostic", { code: diagnostic.code, subject: diagnostic.subject })}</code>
    </p>
  );
}

export type WorkerAvailabilityTone = "ready" | "busy" | "failed" | "fault" | "muted";

export interface WorkerAvailabilitySummaryProjection {
  readonly tone: WorkerAvailabilityTone;
  readonly key: MessageKey;
  readonly params?: Record<string, string | number>;
}

const REQUESTABLE = new Set<WorkerAvailabilityStatus>(["notStarted", "starting", "ready"]);

/** Every Function is `<formatId>.<name>`, so its owning format is its prefix. */
function affectedFormats(worker: AdmittedWorkerEntry): number {
  return new Set(worker.entry.expectedFunctionIds.map(formatIdOfFunction)).size;
}

function workerIsFailed(worker: AdmittedWorkerEntry): boolean {
  return worker.entry.status === "failed" || worker.rejection !== null;
}

/**
 * The one ambient sentence the Status Bar shows (ADR-0145): ready is quiet,
 * unstarted says on-demand, starting shows activity without a percentage,
 * failure counts Workers and formats, and root/sync failure leads with
 * installation/protocol state.
 */
export function summarizeWorkerAvailability(
  realm: FormatCapabilityRealmState,
  count: (value: number) => string = String,
): WorkerAvailabilitySummaryProjection {
  if (realm.phase === "faulted") return { tone: "fault", key: "workerAvailability.summarySyncFault" };
  const admitted = realm.admitted;
  if (realm.phase === "syncing" || admitted === null) {
    return { tone: "busy", key: "workerAvailability.summarySyncing" };
  }
  if (admitted.directory.root.status === "failed") {
    return { tone: "failed", key: "workerAvailability.summaryRootFailed" };
  }
  if (admitted.directory.root.status === "stopping") {
    return { tone: "muted", key: "workerAvailability.summaryStopping" };
  }
  const workers = admitted.workers;
  if (workers.length === 0) return { tone: "muted", key: "workerAvailability.noWorkers" };
  const failed = workers.filter(workerIsFailed);
  if (failed.length > 0) {
    const formats = failed.reduce((sum, worker) => sum + affectedFormats(worker), 0);
    return {
      tone: "failed",
      key: "workerAvailability.summaryFailed",
      params: {
        workers: failed.length === 1 ? "1 Worker" : `${count(failed.length)} Workers`,
        formats: formats === 1 ? "1 format" : `${count(formats)} formats`,
      },
    };
  }
  if (workers.some((worker) => worker.entry.status === "stopping")) {
    return { tone: "muted", key: "workerAvailability.summaryStopping" };
  }
  if (workers.some((worker) => worker.entry.status === "starting")) {
    return { tone: "busy", key: "workerAvailability.summaryStarting" };
  }
  const ready = workers.filter((worker) => worker.entry.status === "ready").length;
  if (ready === 0) return { tone: "muted", key: "workerAvailability.summaryNotStarted" };
  return ready === 1
    ? { tone: "ready", key: "workerAvailability.summaryReadyOne" }
    : { tone: "ready", key: "workerAvailability.summaryReadyMany", params: { count: count(ready) } };
}

function statusTone(status: WorkerAvailabilityStatus, rejected: boolean): TagTone {
  if (rejected || status === "failed") return "warning";
  if (status === "ready") return "positive";
  if (status === "starting") return "accent";
  return "neutral";
}

function statusKey(status: WorkerAvailabilityStatus): MessageKey {
  switch (status) {
    case "notStarted": return "workerAvailability.status.notStarted";
    case "starting": return "workerAvailability.status.starting";
    case "ready": return "workerAvailability.status.ready";
    case "failed": return "workerAvailability.status.failed";
    case "stopping": return "workerAvailability.status.stopping";
  }
}

interface Announcement {
  readonly text: string;
  readonly alert: boolean;
  readonly serial: number;
}

/**
 * Turn one directory transition into at most one live announcement: an alert
 * only when a previously requestable Worker fails, polite otherwise.
 */
export function announceWorkerTransition(
  previous: FormatCapabilityRealmState | null,
  next: FormatCapabilityRealmState,
  t: (key: MessageKey, params?: Record<string, string | number>) => string,
): { text: string; alert: boolean } | null {
  if (next.phase === "faulted" && previous?.phase !== "faulted") {
    return { text: t("workerAvailability.announceSyncFault"), alert: false };
  }
  if (next.admitted === null || next.admitted === previous?.admitted) return null;
  const before = new Map(
    (previous?.admitted?.workers ?? []).map((worker) => [worker.entry.entryReference, worker]),
  );
  for (const worker of next.admitted.workers) {
    const earlier = before.get(worker.entry.entryReference);
    const status = worker.entry.status;
    const name = worker.entry.displayName;
    if (earlier === undefined || earlier.entry.status === status) continue;
    if (status === "failed") {
      return {
        text: t("workerAvailability.announceFailed", { name }),
        alert: REQUESTABLE.has(earlier.entry.status),
      };
    }
    if (status === "ready") return { text: t("workerAvailability.announceReady", { name }), alert: false };
    return {
      text: t("workerAvailability.announceChanged", { name, status: t(statusKey(status)) }),
      alert: false,
    };
  }
  return null;
}

/** The persistent Status Bar item and its anchored, non-modal panel. */
export function WorkerAvailabilitySummary() {
  const { t, formats } = useI18n();
  const realm = useFormatCapabilityRealm();
  const store = useFormatCapabilityStore();
  const panel = useWorkerAvailabilityPanel();
  const [open, setOpen] = useState(false);
  const [log, setLog] = useState<(WorkerLogTarget & { serial: number }) | null>(null);
  const [focusEntry, setFocusEntry] = useState<{ reference: string | null; serial: number } | null>(null);
  const [announcement, setAnnouncement] = useState<Announcement | null>(null);
  const previousRealm = useRef<FormatCapabilityRealmState | null>(null);
  const announcementSerial = useRef(0);

  const summary = useMemo(() => summarizeWorkerAvailability(realm, formats.number), [formats, realm]);
  const summaryText = t(summary.key, summary.params);

  useEffect(() => {
    const request = panel.request;
    if (request === null) return;
    setOpen(true);
    setLog(request.log ? { ...request.log, serial: request.serial } : null);
    setFocusEntry({ reference: request.entryReference, serial: request.serial });
  }, [panel.request]);

  useEffect(() => {
    const spoken = announceWorkerTransition(previousRealm.current, realm, t);
    previousRealm.current = realm;
    if (spoken === null) return;
    announcementSerial.current += 1;
    setAnnouncement({ ...spoken, serial: announcementSerial.current });
  }, [realm, t]);

  return (
    <>
      <Popover
        open={open}
        onOpenChange={(next) => {
          setOpen(next);
          if (!next) setLog(null);
        }}
        side="top"
        align="end"
        sideOffset={6}
        contentClassName="worker-availability"
        ariaLabelledBy="worker-availability-title"
        trigger={(
          <button
            type="button"
            className="status-bar__workers"
            data-tone={summary.tone}
            aria-label={t("workerAvailability.summaryLabel")}
            aria-expanded={open}
            title={summaryText}
          >
            <span className="status-bar__workers-dot" aria-hidden="true" />
            <span className="truncate">{summaryText}</span>
          </button>
        )}
      >
        {log
          ? <WorkerLogPane key={log.serial} target={log}
              name={realm.admitted?.workers.find((worker) => worker.entry.entryReference === log.entryReference)?.entry.displayName}
              onBack={() => panel.open(log.entryReference)} />
          : <WorkerAvailabilityPanel realm={realm} store={store} focusEntry={focusEntry} />}
      </Popover>
      <span
        className="visually-hidden"
        role={announcement === null ? undefined : announcement.alert ? "alert" : "status"}
        aria-live={announcement?.alert ? "assertive" : "polite"}
        aria-atomic="true"
      >
        {announcement?.text ?? ""}
      </span>
    </>
  );
}

export function WorkerAvailabilityPanel({
  realm,
  store,
  focusEntry,
}: {
  realm: FormatCapabilityRealmState;
  store: FormatCapabilityStore;
  focusEntry: { reference: string | null; serial: number } | null;
}) {
  const { t, formats } = useI18n();
  const [retryNotice, setRetryNotice] = useState<{ reference: string; code: string | null } | null>(null);
  const listRef = useRef<HTMLUListElement>(null);
  const admitted = realm.admitted;

  useEffect(() => {
    if (focusEntry === null) return;
    const list = listRef.current;
    if (list === null) return;
    const target = focusEntry.reference === null
      ? list.querySelector<HTMLElement>("[data-entry-reference]")
      : list.querySelector<HTMLElement>(`[data-entry-reference="${CSS.escape(focusEntry.reference)}"]`);
    target?.focus();
  }, [focusEntry]);

  useEffect(() => {
    // A newer directory supersedes any retry outcome shown for an older one.
    setRetryNotice(null);
  }, [admitted]);

  const retry = useCallback(async (worker: AdmittedWorkerEntry, row: HTMLElement | null) => {
    const outcome = await store.retryWorker(worker.entry.entryReference, worker.entry.stateRevision);
    if (outcome.kind === "rejected") {
      setRetryNotice({ reference: worker.entry.entryReference, code: outcome.code });
    }
    // The Retry control leaves with the failed state; keep focus on the row.
    row?.focus();
  }, [store]);

  const root = admitted?.directory.root ?? null;
  const rootNotice = realm.phase === "faulted"
    ? { title: t("workerAvailability.syncFaultTitle"), body: t("workerAvailability.syncFaultBody"), refresh: true }
    : root?.status === "failed"
      ? { title: t("workerAvailability.rootFailedTitle"), body: t("workerAvailability.rootFailedBody"), refresh: false }
      : root?.status === "stopping"
        ? { title: t("workerAvailability.summaryStopping"), body: t("workerAvailability.rootStoppingBody"), refresh: false }
        : null;

  return (
    <div className="worker-availability__frame">
      <div className="worker-availability__header">
        <h2 id="worker-availability-title" className="worker-availability__title">
          {t("workerAvailability.panelTitle")}
        </h2>
        <p className="worker-availability__description">{t("workerAvailability.panelDescription")}</p>
        {admitted !== null && (
          <span className="worker-availability__revision">
            {t("workerAvailability.streamRevision", { revision: admitted.directory.revision })}
          </span>
        )}
      </div>
      <div className="worker-availability__body">
        {rootNotice !== null && (
          <div className="worker-availability__notice" role="status" data-root-notice={realm.phase === "faulted" ? "syncFault" : root?.status}>
            <h3>{rootNotice.title}</h3>
            <p>{rootNotice.body}</p>
            {root?.diagnostics.slice(0, 3).map((diagnostic) => (
              <WorkerDiagnostic key={diagnostic.code + ":" + diagnostic.subject} diagnostic={diagnostic} />
            ))}
            {rootNotice.refresh && (
              <div className="worker-availability__entry-actions">
                <button
                  type="button"
                  className="worker-availability__button"
                  onClick={() => { void store.refresh(); }}
                >
                  {t("workerAvailability.refresh")}
                </button>
              </div>
            )}
          </div>
        )}
        {realm.phase === "syncing" && admitted === null && (
          <p className="worker-availability__entry-explanation" role="status">
            {t("workerAvailability.summarySyncing")}
          </p>
        )}
        {admitted !== null && admitted.workers.length === 0 && (
          <p className="worker-availability__entry-explanation">{t("workerAvailability.noWorkers")}</p>
        )}
        {admitted !== null && admitted.workers.length > 0 && (
          <ul className="worker-availability__list" ref={listRef} aria-label={t("workerAvailability.panelTitle")}>
            {admitted.workers.map((worker) => (
              <WorkerAvailabilityRow
                key={worker.entry.entryReference}
                worker={worker}
                retrying={realm.retryingEntryReference === worker.entry.entryReference}
                syncFault={realm.phase === "faulted"}
                retryNotice={retryNotice?.reference === worker.entry.entryReference ? retryNotice.code : undefined}
                onRetry={retry}
                count={formats.number}
              />
            ))}
          </ul>
        )}
      </div>
    </div>
  );
}

function WorkerAvailabilityRow({
  worker,
  retrying,
  syncFault,
  retryNotice,
  onRetry,
  count,
}: {
  worker: AdmittedWorkerEntry;
  retrying: boolean;
  syncFault: boolean;
  retryNotice: string | null | undefined;
  onRetry(worker: AdmittedWorkerEntry, row: HTMLElement | null): Promise<void>;
  count(value: number): string;
}) {
  const { t, formats } = useI18n();
  const panel = useWorkerAvailabilityPanel();
  const rowRef = useRef<HTMLLIElement>(null);
  const [showFunctions, setShowFunctions] = useState(false);
  const entry = worker.entry;
  const memory = entry.memoryCeiling;
  const rejected = worker.rejection !== null;
  const formatCount = affectedFormats(worker);
  const functionCount = entry.expectedFunctionIds.length;
  const retryable = entry.status === "failed" && entry.recovery === "retryable" && !rejected && !syncFault;
  const cleanup = entry.status === "failed" && entry.recovery === "cleanupPending";
  const repair = entry.status === "failed" && entry.recovery === "repairRequired";
  const explanation = rejected
    ? t("workerAvailability.recovery.rejected", { code: worker.rejection?.code ?? "" })
    : cleanup
      ? t("workerAvailability.recovery.cleanupPending")
      : retryable
        ? t("workerAvailability.recovery.retryable")
        : repair
          ? t("workerAvailability.recovery.repairRequired")
          : null;
  const byFormat = useMemo(() => {
    const counts = new Map<string, number>();
    for (const id of entry.expectedFunctionIds) {
      const owner = formatIdOfFunction(id);
      counts.set(owner, (counts.get(owner) ?? 0) + 1);
    }
    return [...counts].sort(([left], [right]) => left.localeCompare(right));
  }, [entry.expectedFunctionIds]);

  return (
    <li
      ref={rowRef}
      className="worker-availability__entry"
      tabIndex={-1}
      data-entry-reference={entry.entryReference}
      data-status={entry.status}
      data-recovery={entry.recovery}
      data-rejected={rejected || undefined}
      aria-label={entry.displayName}
    >
      <div className="worker-availability__entry-head">
        <h3 className="worker-availability__entry-name">{entry.displayName}</h3>
        <Tag tone={statusTone(entry.status, rejected)}>{t(statusKey(entry.status))}</Tag>
      </div>
      <p className="worker-availability__entry-facts">
        <span>{formatCount === 1 ? t("workerAvailability.formatsOne") : t("workerAvailability.formatsMany", { count: count(formatCount) })}</span>
        <span>{t("workerAvailability.functionsMany", { count: count(functionCount) })}</span>
        <span>{entry.epochReference === undefined ? t("workerAvailability.noEpoch") : t("workerAvailability.epoch", { epoch: entry.epochReference })}</span>
      </p>
      {memory !== undefined && (
        <p className="worker-availability__entry-facts">
          <span>{t("workerAvailability.rustMemoryLimit", { limit: formats.bytes(memory.rustRequestLimitBytes) })}</span>
          {memory.rustRequestPeakBytes !== undefined && (
            <span>{t("workerAvailability.rustMemoryPeak", { peak: formats.bytes(memory.rustRequestPeakBytes) })}</span>
          )}
          <span>{t("workerAvailability.footprintTrigger", { limit: formats.bytes(memory.footprintTriggerBytes) })}</span>
          {memory.footprintPeakBytes !== undefined && (
            <span>{t("workerAvailability.footprintPeak", { peak: formats.bytes(memory.footprintPeakBytes) })}</span>
          )}
        </p>
      )}
      {entry.diagnostics.slice(0, 3).map((diagnostic) => (
        <WorkerDiagnostic key={diagnostic.code + ":" + diagnostic.subject} diagnostic={diagnostic} pluginId={entry.pluginId} />
      ))}
      {explanation !== null && (
        <p className="worker-availability__entry-explanation">{explanation}</p>
      )}
      {retryNotice !== undefined && (
        <p className="worker-availability__entry-explanation" role="status">
          {t("workerAvailability.retryRejected", { code: retryNotice ?? "unknown" })}
        </p>
      )}
      <div className="worker-availability__entry-actions">
        {isTauri() && !rejected && entry.status !== "notStarted" && (
          <button type="button" className="worker-availability__button"
            onClick={() => panel.openLog(entry.entryReference)}>{t("workerLog.open")}</button>
        )}
        {(retryable || cleanup) && (
          <button
            type="button"
            className="worker-availability__button"
            aria-disabled={!retryable || retrying || undefined}
            data-retry={retryable ? "retryable" : "cleanupPending"}
            onClick={() => {
              if (!retryable || retrying) return;
              void onRetry(worker, rowRef.current);
            }}
          >
            {retrying ? t("workerAvailability.retrying") : t("workerAvailability.retry")}
          </button>
        )}
        {functionCount > 0 && (
          <button
            type="button"
            className="worker-availability__toggle"
            aria-expanded={showFunctions}
            onClick={() => setShowFunctions((value) => !value)}
          >
            {showFunctions ? t("workerAvailability.hideFunctions") : t("workerAvailability.showFunctions")}
          </button>
        )}
      </div>
      {showFunctions && (
        <ul className="worker-availability__functions">
          {byFormat.map(([format, total]) => (
            <li key={format}>
              <code>{format}</code>
              <span>{t("workerAvailability.functionsByFormat", { format, count: count(total) })}</span>
            </li>
          ))}
        </ul>
      )}
    </li>
  );
}
