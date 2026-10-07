import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { useI18n } from "../../i18n";
import type { PerformanceCaptureControlRequestV1, PerformanceCapturePreviewV1 } from "../../generated/wire/types";
import { performanceCaptureClient, type PerformanceCaptureClient } from "../../api/performanceCapture";
import { CAPTURE_AUTO_PREVIEW, CAPTURE_END_MESSAGES, PERFORMANCE_CODE_LABELS, PERFORMANCE_OPERATION_LABELS, PERFORMANCE_REALM_LABELS, PERFORMANCE_STAGE_LABELS } from "./performanceCapturePresentation";

/** Ordinary-build controls; Host state and native panels own all authority. */
export function PerformanceCaptureButton({ client = performanceCaptureClient }: { client?: PerformanceCaptureClient }) {
  const { t, formats } = useI18n();
  const state = useSyncExternalStore(client.subscribe, client.snapshot, client.snapshot);
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [preview, setPreview] = useState<PerformanceCapturePreviewV1 | null>(null);
  const [page, setPage] = useState(0);
  const [message, setMessage] = useState<"failed" | "saved" | "canceled" | "expired" | "copied" | null>(null);
  const dialog = useRef<HTMLDialogElement>(null);
  const token = state.captureToken;
  const endReason = state.endReason;
  const currentToken = useRef(token);
  currentToken.current = token;
  const showMessage = (captureToken: typeof token, next: NonNullable<typeof message>) => {
    if (currentToken.current === captureToken) setMessage(next);
  };
  useEffect(() => {
    if (open && !dialog.current?.open) dialog.current?.showModal();
    if (!open && dialog.current?.open) dialog.current.close();
  }, [open]);
  useEffect(() => {
    let live = true;
    setPreview(null); setPage(0); setMessage(null);
    if (token) {
      if (endReason && CAPTURE_AUTO_PREVIEW[endReason]) setOpen(true);
      void client.preview(token).then(value => { if (live && currentToken.current === token) setPreview(value); })
        .catch(() => { if (live && currentToken.current === token) setMessage("expired"); });
    }
    return () => { live = false; };
  }, [client, token, endReason]);
  const control = async (request: PerformanceCaptureControlRequestV1) => {
    setBusy(true); setMessage(null);
    try { await client.control(request); } catch { showMessage(token, "failed"); }
    finally { setBusy(false); }
  };
  const status = state.phase === "recording" ? t("performance.recording")
    : state.phase === "watching" ? t("performance.watching")
      : state.phase === "stopping" ? t("performance.stopping") : t("performance.off");
  const activeHere = state.recordedHere && state.phase !== "off";
  const canStart = !busy && state.recordingAvailable && (state.phase === "off" || (state.recordedHere && state.phase === "watching"));
  const duration = (value: number | undefined) => value === undefined ? t("performance.unavailable") : formats.duration(value / 1000);
  return <>
    <p className="visually-hidden" aria-live="polite" aria-atomic="true">
      {token && endReason && !CAPTURE_AUTO_PREVIEW[endReason] ? t(CAPTURE_END_MESSAGES[endReason]) : ""}
    </p>
    <button type="button" className="status-bar__performance" aria-haspopup="dialog" aria-expanded={open}
      onClick={() => { setMessage(null); setOpen(true); }} title={t("performance.title")}>
      {t("performance.title")}{activeHere ? ` · ${status}` : token ? ` · ${t("performance.ready")}` : ""}
    </button>
    <dialog className="performance-capture" ref={dialog} aria-labelledby="performance-capture-title"
      onCancel={() => setOpen(false)} onClose={() => setOpen(false)}>
      <header><h2 id="performance-capture-title">{t("performance.title")}</h2>
        <button type="button" onClick={() => setOpen(false)}>{t("performance.close")}</button></header>
      <div className="performance-capture__body">
        <details className="performance-capture__semantics">
          <summary>{t("performance.aboutCapture")}</summary>
          <p>{t("performance.description")}</p>
          <p>{t("performance.semantics")}</p>
        </details>
        <p className="performance-capture__state">{t("performance.status", { status })}</p>
        {!state.recordingAvailable && <p>{t("performance.nativeRequired")}</p>}
        <div className="performance-capture__actions">
          <button type="button" disabled={!canStart} onClick={() => void control({ action: "record", extendUntilJobsSettle: false })}>{t("performance.record60")}</button>
          <button type="button" disabled={!canStart} onClick={() => void control({ action: "record", extendUntilJobsSettle: true })}>{t("performance.recordJobs")}</button>
          <button type="button" disabled={!canStart || !state.watchingAvailable} onClick={() => void control({ action: "watch" })}>{t("performance.watch")}</button>
          <button type="button" disabled={busy || !activeHere || state.phase === "stopping"} onClick={() => void control({ action: "stop" })}>{t("performance.stop")}</button>
          <button type="button" disabled={busy || !state.recordedHere || state.phase !== "watching"} onClick={() => void control({ action: "saveWatch", captureGeneration: state.captureGeneration })}>{t("performance.saveWatch")}</button>
        </div>
        <section className="performance-capture__preview" aria-label={t("performance.preview")}>
          <h3>{t("performance.preview")}</h3>
          {preview ? <>
            <p>{t("performance.counts", { records: formats.number(preview.recordCount), unplaced: formats.number(preview.unplacedCount), unaligned: formats.number(preview.unalignedCount), before: formats.number(preview.beforeCaptureCount) })}</p>
            {preview.unavailable && <p>{t("performance.unavailableMeasurements", { measurements: preview.unavailable.join(", ") })}</p>}
            <p>{t("performance.coverage", { dropped: formats.number(preview.coverage.quotaExceeded + preview.coverage.rateLimited + preview.coverage.invalid + preview.coverage.afterCutoff + preview.coverage.localOverflow + preview.coverage.otherOwnerRecords + preview.coverage.outsideWindow), missing: formats.number(preview.coverage.missingSegments + preview.coverage.missingFinal), identities: formats.number(preview.coverage.identityOverflow) })}</p>
            <p>{t(preview.coverage.skippedEntriesSaturated ? "performance.collectorCoverageLowerBound" : "performance.collectorCoverage", { entries: formats.number(preview.coverage.skippedEntries), report: formats.number(preview.coverage.reportOmittedRows), summary: formats.number(preview.coverage.summaryOmittedRows) })}</p>
            <div className="performance-capture__report" role="region" aria-label={t("performance.report")} tabIndex={0}><table><thead><tr>
              <th>{t("performance.stage")}</th><th>{t("performance.samples")}</th><th>{t("performance.partialSamples")}</th><th>{t("performance.maxBytes")}</th><th>{t("performance.maxCount")}</th><th>{t("performance.failedSamples")}</th><th>{t("performance.canceledSamples")}</th><th>{t("performance.median")}</th><th>{t("performance.p95")}</th><th>{t("performance.max")}</th>
            </tr></thead><tbody>{preview.report.slice(page * 40, (page + 1) * 40).map((row, index) => <tr key={`${page}-${index}`}>
              <td className="performance-capture__stage">
                <strong>{t(PERFORMANCE_STAGE_LABELS[row.stage])}</strong>
                <span>{t(PERFORMANCE_REALM_LABELS[row.realm])} · {t(PERFORMANCE_OPERATION_LABELS[row.operation])}{row.code ? ` · ${t(PERFORMANCE_CODE_LABELS[row.code])}` : ""}</span>
                {row.variant === "withVaultWait" && <span>{t("performance.withVaultWait")}</span>}
                <code>{`${row.realm}/${row.operation}/${row.stage}${row.code ? ` · ${row.code}` : ""}${row.variant === "withVaultWait" ? " · withVaultWait" : ""}`}</code>
              </td>
              <td>{formats.number(row.count)}</td><td>{formats.number(row.partial ?? 0)}</td><td>{row.maxBytes === undefined ? t("performance.unavailable") : formats.bytes(row.maxBytes)}</td><td>{row.maxCalls !== undefined ? formats.number(row.maxCalls) : row.maxCallsLog2 !== undefined ? t("performance.cardinalityBucket", { bucket: formats.number(row.maxCallsLog2) }) : t("performance.unavailable")}</td><td>{formats.number(row.failed)}</td><td>{formats.number(row.canceled)}</td><td>{duration(row.medianUs)}</td><td>{duration(row.p95Us)}</td><td>{duration(row.maxUs)}</td>
            </tr>)}</tbody></table></div>
            {preview.report.length > 40 && <div className="performance-capture__actions">
              <button type="button" disabled={page === 0} onClick={() => setPage(value => value - 1)}>{t("performance.previous")}</button>
              <span>{t("performance.page", { page: formats.number(page + 1), pages: formats.number(Math.ceil(preview.report.length / 40)) })}</span>
              <button type="button" disabled={(page + 1) * 40 >= preview.report.length} onClick={() => setPage(value => value + 1)}>{t("performance.next")}</button>
            </div>}
          </> : <p>{token ? t("performance.loading") : t("performance.noCapture")}</p>}
        </section>
      </div>
      <footer className="performance-capture__footer">
        <div className="performance-capture__actions">
          <button type="button" disabled={busy || !token || !preview} onClick={() => {
            if (!token) return;
            setBusy(true); setMessage(null);
            void client.export(token).then(value => showMessage(token, value)).catch(() => showMessage(token, "failed")).finally(() => setBusy(false));
          }}>{t("performance.export")}</button>
          <button type="button" disabled={busy || !preview} onClick={() => {
            if (!token || !preview) return;
            setMessage(null);
            // The prefetched text reaches the clipboard during this user gesture.
            if (!navigator.clipboard) { showMessage(token, "failed"); return; }
            void navigator.clipboard.writeText(preview.summary).then(() => showMessage(token, "copied")).catch(() => showMessage(token, "failed"));
          }}>{t("performance.copy")}</button>
          <button type="button" disabled={busy || !token} onClick={() => { if (token) void control({ action: "discard", captureToken: token }); }}>{t("performance.discard")}</button>
        </div>
        {message && <p role="status">{message === "failed" ? t("performance.failed") : message === "saved" ? t("performance.saved")
          : message === "canceled" ? t("performance.canceled") : message === "expired" ? t("performance.expired")
            : message === "copied" ? t("performance.copied") : ""}</p>}
      </footer>
    </dialog>
  </>;
}
