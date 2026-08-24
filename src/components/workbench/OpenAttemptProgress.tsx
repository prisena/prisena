import { useI18n } from "../../i18n";
import type {
  OpenAttemptProgress as OpenAttemptProgressValue,
  OpenAttemptPhase,
  RemoteReadProgressCounter,
  WorkspaceOpenAttempt,
} from "../../types";
import { Spinner } from "../primitives/Spinner";

export function OpenAttemptProgress({
  attempt,
  variant,
  onCancel,
}: {
  attempt: WorkspaceOpenAttempt;
  variant: "card" | "bar";
  onCancel(): void;
}) {
  const { t, formats } = useI18n();
  const snapshot = attempt.snapshot;
  const progress = snapshot?.progress ?? null;
  const remote = snapshot?.remoteReadProgress;
  const cancellationPending = attempt.cancelRequest === "requesting"
    || attempt.cancelRequest === "accepted"
    || progress?.cancelRequested === true
    || snapshot?.status === "canceling";
  const canCancel = snapshot?.status === "running" && !cancellationPending;
  const phase = progress
    ? openAttemptPhaseLabel(progress.phase, t)
    : t("workspace.openingTitle");
  const message = cancellationPending
    ? t("workspace.openCancelDraining")
    : attempt.cancelRequest === "rejected"
      ? t("workspace.openCancelRejected")
      : progress
        ? t("workspace.openProgressCurrent")
        : t("workspace.openingMessage");
  const content = (
    <>
      <div className="open-attempt-progress__heading">
        <span className="open-attempt-progress__spinner"><Spinner /></span>
        <div>
          <strong>{phase}</strong>
          <p>{message}</p>
        </div>
        {snapshot?.status === "running" || snapshot?.status === "canceling" ? (
          <button
            type="button"
            disabled={!canCancel}
            onClick={onCancel}
          >
            {attempt.cancelRequest === "requesting"
              ? t("workspace.openCancelRequesting")
              : cancellationPending
                ? t("workspace.openCanceling")
                : t("workspace.openCancel")}
          </button>
        ) : null}
      </div>
      {progress ? (
        <dl className="open-attempt-progress__metrics">
          <Metric
            label={t("workspace.openUnits")}
            value={progress.totalUnits === undefined
              ? formats.number(progress.completedUnits)
              : `${formats.number(progress.completedUnits)} / ${formats.number(progress.totalUnits)}`}
          />
          {remote ? (
            <>
              <Metric
                label={t("workspace.openRequests")}
                value={formatCounter(remote.logicalRequests, formats.number)}
              />
              <Metric
                label={t("workspace.openSourceBytes")}
                value={formatByteCounter(remote.admittedSourceBytes, formats.bytes)}
              />
              <Metric
                label={t("workspace.openWireBytes")}
                value={formatByteCounter(remote.wireBodyBytes, formats.bytes)}
              />
              <Metric
                label={t("workspace.openCacheHits")}
                value={formats.number(remote.cacheHitRequests)}
              />
            </>
          ) : (
            <>
              <Metric
                label={t("workspace.openRetainedBytes")}
                value={formats.bytes(progress.retainedBytes)}
              />
              <Metric
                label={t("workspace.openWorkingBytes")}
                value={formats.bytes(progress.workingBytes)}
              />
            </>
          )}
          <Metric
            label={t("workspace.openElapsed")}
            value={formats.duration(progress.elapsedMillis)}
          />
          {hasPaimonProgress(progress) ? (
            <>
              <PaimonByteMetric
                label={t("workspace.openPaimonCurrentRevision")}
                retained={progress.paimonRetained.currentRevisionRetainedBytes}
                reserved={progress.paimonReserved.currentRevisionRetainedBytes}
              />
              <PaimonByteMetric
                label={t("workspace.openPaimonHistory")}
                retained={progress.paimonRetained.historyRetainedBytes}
                reserved={progress.paimonReserved.historyRetainedBytes}
              />
              <PaimonByteMetric
                label={t("workspace.openPaimonClosure")}
                retained={progress.paimonRetained.remoteClosureRetainedBytes}
                reserved={progress.paimonReserved.remoteClosureRetainedBytes}
              />
              <PaimonByteMetric
                label={t("workspace.openPaimonPhysicalStructure")}
                retained={progress.paimonRetained.physicalStructureRetainedBytes}
                reserved={progress.paimonReserved.physicalStructureRetainedBytes}
              />
              {progress.paimonPhysicalWorkingBytes > 0 ? (
                <Metric
                  label={t("workspace.openPaimonPhysicalWorking")}
                  value={formats.bytes(progress.paimonPhysicalWorkingBytes)}
                />
              ) : null}
            </>
          ) : null}
        </dl>
      ) : null}
    </>
  );

  if (variant === "bar") {
    return (
      <div
        className="open-attempt-bar"
        role="status"
        aria-live="polite"
        aria-busy="true"
        data-open-request-id={attempt.openRequestId}
      >
        {content}
      </div>
    );
  }
  return (
    <div
      className="workbench-loading-state is-opening-local"
      role="status"
      aria-live="polite"
      aria-busy="true"
      data-open-request-id={attempt.openRequestId}
    >
      <div className="workbench-loading-state__card open-attempt-progress">
        {content}
      </div>
    </div>
  );
}

function Metric({ label, value }: { label: string; value: string }) {
  return <div><dt>{label}</dt><dd>{value}</dd></div>;
}

function PaimonByteMetric({
  label,
  retained,
  reserved,
}: {
  label: string;
  retained: number;
  reserved: number;
}) {
  const { t, formats } = useI18n();
  if (retained === 0 && reserved === 0) return null;
  return (
    <Metric
      label={label}
      value={t("workspace.openPaimonRetainedReserved", {
        retained: formats.bytes(retained),
        reserved: formats.bytes(reserved),
      })}
    />
  );
}

function hasPaimonProgress(progress: OpenAttemptProgressValue): boolean {
  return progress.paimonPhysicalWorkingBytes > 0
    || Object.values(progress.paimonRetained).some((value) => value > 0)
    || Object.values(progress.paimonReserved).some((value) => value > 0);
}

function formatCounter(
  counter: RemoteReadProgressCounter,
  format: (value: number) => string,
) {
  const completed = format(counter.completed);
  return counter.limit === undefined
    ? completed
    : `${completed} / ${format(counter.limit)}`;
}

function formatByteCounter(
  counter: RemoteReadProgressCounter,
  format: (value: number) => string,
) {
  const completed = format(counter.completed);
  return counter.limit === undefined
    ? completed
    : `${completed} / ${format(counter.limit)}`;
}

function openAttemptPhaseLabel(
  phase: OpenAttemptPhase,
  t: ReturnType<typeof useI18n>["t"],
) {
  switch (phase) {
    case "bindingRevision": return t("workspace.openPhaseBinding");
    case "capturingMetadata": return t("workspace.openPhaseMetadata");
    case "capturingChildren": return t("workspace.openPhaseChildren");
    case "finalValidation": return t("workspace.openPhaseValidation");
    case "admission": return t("workspace.openPhaseAdmission");
    case "publishing": return t("workspace.openPhasePublishing");
    case "canceling": return t("workspace.openPhaseCanceling");
  }
}
