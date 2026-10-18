import { useEffect, useState } from "react";
import { measureUiAction } from "../../performance/uiActionPerformance";
import { useI18n, type MessageKey } from "../../i18n";
import type { QueryCaptureOutcomeV1, QueryExecutionReading, RunState } from "../../types";
import { runStateIsPending } from "../../workbench/runRecords";
import { cx } from "../../shared/classNames";
import { titleWithShortcut } from "../primitives/controlShortcut";
import { Spinner } from "../primitives/Spinner";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { queryControlShortcut } from "../query/queryShortcuts";

/**
 * A Run's state, the same everywhere it is drawn: its Run Tab, its page, the
 * editor page's run line and the Runs menu. A Run that waits or runs spins;
 * an ended one shows its outcome as a light.
 */
export function RunStateLight({ state }: { state: RunState }) {
  if (runStateIsPending(state)) return <Spinner />;
  return <span className={cx("run-state-light", `is-${state}`)} aria-hidden="true" />;
}

const STATE_LABELS: Record<RunState, MessageKey> = {
  queued: "run.stateQueued",
  running: "run.stateRunning",
  succeeded: "run.stateSucceeded",
  failed: "run.stateFailed",
  canceled: "run.stateCanceled",
};

export function runStateLabel(state: RunState): MessageKey {
  return STATE_LABELS[state];
}

/**
 * The one word a Run's head says of its Capture Outcome (#655 Q6), apart
 * from its state, which it never changes (ADR-0180 decision 11): partial
 * metrics, or metrics not kept — a warning when keeping them failed,
 * neutral when the reader canceled it (#653 Q12). A complete or incomplete
 * capture is the rest state here (its Profile states an incomplete one's
 * reason), and metrics off is the Run's SQL line's.
 */
export function runCaptureWord(
  capture: QueryCaptureOutcomeV1,
): { readonly label: MessageKey; readonly tone: "neutral" | "warning" } | null {
  switch (capture.outcome) {
    case "partial":
      return { label: "run.capturePartialWord", tone: "neutral" };
    case "notKept":
      return { label: "run.captureNotKeptWord", tone: capture.reason === "canceledWhileKeeping" ? "neutral" : "warning" };
    default:
      return null;
  }
}

/** The words for a pending Run's latest native reading, never a percentage. */
export function runReadingLabel(
  state: RunState,
  reading: QueryExecutionReading | undefined,
  cancelRequested: boolean,
): MessageKey {
  if (cancelRequested) return "query.cancelRequested";
  if (reading?.state === "canceling") return "query.canceling";
  if (reading?.state === "awaitingCredentials") return "query.awaitingCredentials";
  if (state === "queued" || reading?.state === "queued") return "query.queued";
  return "query.executing";
}

/** An ended Run's duration; a pending one's Window-local elapsed time. */
export function RunStatusFacts({ durationMs, startedAtMillis = null }: {
  durationMs: number | null;
  /** `performance.now()` at acceptance, for a Run still pending. */
  startedAtMillis?: number | null;
}) {
  const { formats } = useI18n();
  if (durationMs !== null) {
    return <span className="run-status-fact">{formats.duration(durationMs)}</span>;
  }
  if (startedAtMillis === null) return null;
  return <span className="run-status-fact"><RunElapsedTime startedAtMillis={startedAtMillis} /></span>;
}

export function runElapsedMillis(startedAtMillis: number | null, now: number): number | null {
  return startedAtMillis === null ? null : Math.max(0, now - startedAtMillis);
}

/** Whole seconds since acceptance on this Window's clock; not engine time. */
export function RunElapsedTime({ startedAtMillis }: { startedAtMillis: number | null }) {
  const { formats } = useI18n();
  const [elapsed, setElapsed] = useState(() => runElapsedMillis(startedAtMillis, performance.now()));
  useEffect(() => {
    const update = () => setElapsed(runElapsedMillis(startedAtMillis, performance.now()));
    update();
    if (startedAtMillis === null) return;
    const timer = window.setInterval(update, 1000);
    return () => window.clearInterval(timer);
  }, [startedAtMillis]);
  return <>{elapsed === null ? "—" : formats.duration(Math.floor(elapsed / 1000) * 1000)}</>;
}

/**
 * Cancel a queued or running Run; a requested cancel waits for its answer.
 * Its mark is the stop square that answers Run's triangle, never Close: in a
 * narrow editor the mark is all that is drawn, and the Run's Tab stays open.
 * ⌘. cancels the same Run (#658 Q2), and the tooltip says so while it would.
 */
export function RunCancelButton({ onCancel, requested = false }: {
  onCancel(): void;
  requested?: boolean;
}) {
  const { t } = useI18n();
  const shortcut = queryControlShortcut("cancelRun", t);
  return (
    <button
      type="button"
      className="run-cancel-button"
      disabled={requested}
      aria-keyshortcuts={shortcut.ariaKeyShortcuts}
      title={requested ? t("query.cancelHint") : titleWithShortcut(t("query.cancelHint"), shortcut, t)}
      onClick={(event) => measureUiAction("cancel", event.nativeEvent, onCancel)}
    >
      <WorkbenchIcon name="stop" />
      <span>{t(requested ? "query.cancelRequested" : "query.cancel")}</span>
    </button>
  );
}
