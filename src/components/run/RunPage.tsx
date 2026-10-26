import { useLayoutEffect, useRef, useState } from "react";
import { pluginRenderPerformance } from "../../api/pluginRenderPerformance";
import { documentQueryTableLabels } from "../../queryCatalog";
import { useI18n } from "../../i18n";
import type {
  InspectionRoute,
  InspectionSessionBinding,
  QueryRun,
  QueryRunExecution,
  RunEvidence as RunEvidenceRecord,
  RunProfileDisclosure,
  RunRoute,
  RunView,
} from "../../types";
import { runStateIsPending, sqlDiffersBeyondWhitespace } from "../../workbench/runRecords";
import { cx } from "../../shared/classNames";
import { QueryFailureAlert } from "../query/QueryFailureAlert";
import { SqlHighlightedCode } from "../sql-editor/SqlEditor";
import { Spinner } from "../primitives/Spinner";
import { RunEvidence } from "./RunEvidence";
import {
  RunCancelButton,
  RunElapsedTime,
  RunStateLight,
  RunStatusFacts,
  runCaptureWord,
  runReadingLabel,
  runStateLabel,
} from "./RunStatus";
import { fitRunPage, useRunPageGiveWay } from "./runPageGiveWay";

/**
 * One accepted Run's page (ADR-0180, layout E of #651). It exists from the
 * moment the Run is accepted: queued or running with its Cancel, then its
 * own outcome, which never changes afterwards. Every Run page carries Edit
 * SQL; Use this SQL appears while the editor holds different SQL.
 *
 * The Run owns its Results, Plan and Profile. Results is presented in the
 * Tool Dock beside the Editor's Plan or Profile; the
 * Run's own facts the page does not state are its Properties. A short page
 * gives its heading and folded SQL to the evidence and keeps its actions
 * beside the Tabs; the Run's name and state stay on its Tab. Its head line
 * and its Tabs never wrap and never clip: they give way by its bands and
 * measures (`runPageGiveWay.ts`).
 */
export function RunPage({ session, execution, route, onNavigate, onSelectView, onProfileDisclosure }: {
  session: InspectionSessionBinding;
  execution: QueryRunExecution;
  route: RunRoute;
  onNavigate(route: InspectionRoute): void;
  onSelectView(view: RunView): void;
  /** Keep how this Run Tab's Profile lists fold, as the Tab's own state (#655 D1). */
  onProfileDisclosure?(disclosure: RunProfileDisclosure): void;
}) {
  const { t, formats } = useI18n();
  const name = t("run.ordinalName", { ordinal: formats.number(execution.displayOrdinal) });
  const pending = runStateIsPending(execution.state);
  const { actions } = session;
  const differs = sqlDiffersBeyondWhitespace(session.ui.queryDraft, execution.input.sql);
  const metricsOff = execution.input.captureProfile.runtimeMetrics === "off";
  const delivered = runEvidenceOf(session, execution);
  // What became of the Run's metrics, in one word beside its state (#655
  // Q6); the reason is Profile's to say. Metrics off is the SQL line's.
  const captureWord = delivered?.evidence ? runCaptureWord(delivered.evidence.capture) : null;
  const state = t(runStateLabel(execution.state));
  // Whatever the head gives way stays in its status's words and its title.
  const status = execution.durationMs === null
    ? t("query.runStatusTitle", { name, state })
    : t("query.runStatusTitleWithDuration", { name, state, duration: formats.duration(execution.durationMs) });
  const statusTitle = captureWord ? t("run.statusTitleWithCapture", { status, capture: t(captureWord.label) }) : status;
  const useSql = differs && actions.useRunSql !== undefined;
  const pageRef = useRef<HTMLElement>(null);
  useRunPageGiveWay(pageRef, [
    execution.runId, execution.displayOrdinal, execution.state, execution.durationMs, execution.cancelRequested === true,
    captureWord?.label, useSql, delivered?.run?.totalRows, delivered?.evidence?.capture.outcome, metricsOff,
  ].join(" "));
  // A failed or canceled Run states why first; partial evidence such a Run
  // delivers is read under it, as a succeeded Run's is (#653 D1).
  const outcome = execution.state === "failed" && execution.failure ? (
    <div className="run-page__outcome">
      <QueryFailureAlert
        failure={execution.failure}
        tables={documentQueryTableLabels(session.document.overview)}
      />
    </div>
  ) : execution.state === "canceled" ? (
    <div className="run-page__outcome run-page__note" role="status">
      <RunStateLight state="canceled" />
      {/* With evidence, its Results view says it has no rows. */}
      <p>{t(delivered?.evidence ? "run.canceledNoteWithEvidence" : "run.canceledNote", { name })}</p>
    </div>
  ) : null;
  return (
    <section
      ref={pageRef}
      className={cx("run-page", `is-${execution.state}`)}
      aria-label={name}
      data-run-state={execution.state}
    >
      <div className={cx("run-page__layout", delivered !== null && "has-evidence", outcome !== null && "has-outcome")}>
        <header className="run-page__head">
          <h2 className="run-page__title" title={execution.runId}>{name}</h2>
          <span className={cx("run-page__status", `is-${execution.state}`)} role="status" aria-live="polite" title={statusTitle}>
            <RunStateLight state={execution.state} />
            <span className="run-page__state">{state}</span>
            <RunStatusFacts durationMs={execution.durationMs} />
            {captureWord && (
              <span className={cx("run-page__capture", `is-${captureWord.tone}`)} data-capture-outcome={delivered?.evidence?.capture.outcome}>
                {t(captureWord.label)}
              </span>
            )}
          </span>
          {/* The clock ticks outside the live region, so it is never re-announced. */}
          {pending && (
            <span className="run-status-fact run-page__clock" aria-hidden="true">
              <RunElapsedTime startedAtMillis={execution.acceptedAtMillis} />
            </span>
          )}
        </header>
        <span className="run-page__actions control-row">
          {pending && actions.cancelQuery && (
            <RunCancelButton
              requested={execution.cancelRequested === true}
              onCancel={() => void actions.cancelQuery?.()}
            />
          )}
          {useSql && (
            <button type="button" className="run-page__use-sql" title={t("run.useThisSqlHint")}
              onClick={() => actions.useRunSql?.(execution.runId)}>
              {t("run.useThisSql")}
            </button>
          )}
          {actions.editSql && (
            <button type="button" className="run-page__edit-sql" title={t("run.editSqlHint")} onClick={() => actions.editSql?.()}>
              {t("run.editSql")}
            </button>
          )}
        </span>
        <RunSqlFold key={execution.runId} sql={execution.input.sql} metricsOff={metricsOff} />
        {pending ? (
          <div className="run-page__body"><RunWaiting execution={execution} /></div>
        ) : (
          <>
            {outcome}
            {delivered !== null && (
              <RunEvidence
                key={execution.runId}
                session={session}
                execution={execution}
                run={delivered.run}
                evidence={delivered.evidence}
                route={route}
                onNavigate={onNavigate}
                onSelectView={onSelectView}
                onProfileDisclosure={onProfileDisclosure}
              />
            )}
          </>
        )}
      </div>
    </section>
  );
}

/**
 * What this Run Tab's page reads: its own Run's delivered Results under the
 * producer its Tab froze, never a newer Session result, and the Run Evidence
 * its Tab holds (ADR-0181) — a succeeded Run's beside its Results (the same
 * object), or the partial evidence of a failed or canceled Run alone. `null`
 * while the Run waits or runs, and once it ended without leaving either.
 */
function runEvidenceOf(
  session: InspectionSessionBinding,
  execution: QueryRunExecution,
): { readonly run: QueryRun | null; readonly evidence: RunEvidenceRecord | null } | null {
  if (session.tab.kind !== "run" || runStateIsPending(execution.state)) return null;
  const snapshot = session.runSnapshot ?? null;
  const run = snapshot !== null && snapshot.runId === execution.runId
    && snapshot.providerId === (session.tab.producer?.workerGroupId ?? null) ? snapshot : null;
  // A Run's evidence travels with its Results when it has them.
  const evidence = run !== null ? run.evidence : session.runEvidence ?? null;
  return run === null && evidence === null ? null : { run, evidence };
}

/**
 * The frozen SQL, folded to its first line; Show SQL unfolds it. Where its
 * line cannot hold "SQL · metrics off" beside Show SQL, the label reads SQL,
 * its whole words kept for assistive technology and in its hover.
 */
function RunSqlFold({ sql, metricsOff }: { sql: string; metricsOff: boolean }) {
  const { t } = useI18n();
  const [open, setOpen] = useState(false);
  const foldRef = useRef<HTMLDivElement>(null);
  // Folding and unfolding change what the line holds, not the page's size.
  useLayoutEffect(() => {
    const page = foldRef.current?.closest<HTMLElement>(".run-page");
    if (page) fitRunPage(page);
  }, [open]);
  const first = sql.trim().split(/\r?\n/u)[0] ?? "";
  const label = t(metricsOff ? "run.ranWithoutMetrics" : "run.ranThisSql");
  return (
    <div ref={foldRef} className={cx("run-page__sql", open && "is-open")} role="group" aria-label={t("run.statementTitle")}>
      <div className="run-page__sql-head">
        <span className="run-page__sql-label" title={metricsOff ? label : undefined}>
          <span className="run-page__sql-label-full">{label}</span>
          {metricsOff && <span className="run-page__sql-label-short" aria-hidden="true">{t("run.ranThisSql")}</span>}
        </span>
        {!open && <code className="run-page__sql-line" title={sql}>{first}</code>}
        <button type="button" className="control-button" aria-expanded={open} onClick={() => setOpen((value) => !value)}>
          {t(open ? "run.hideSql" : "run.showSql")}
        </button>
      </div>
      {open && <SqlHighlightedCode className="run-page__sql-code run-sql-evidence" value={sql} />}
    </div>
  );
}

/**
 * A Run that is queued or running: what the Worker last said, and for how
 * long. The file and Revision it reads are its Properties (ADR-0182).
 */
function RunWaiting({ execution }: { execution: QueryRunExecution }) {
  const { t } = useI18n();
  // The Run's first feedback, and its cancel's, is this page (development
  // performance probes; a no-op when none is armed).
  const feedbackKey = `feedback:${execution.attemptId}`;
  useLayoutEffect(() => pluginRenderPerformance.committed(feedbackKey), [feedbackKey]);
  const cancelFeedbackKey = execution.cancelRequested ? `cancel-feedback:${execution.attemptId}` : undefined;
  useLayoutEffect(() => cancelFeedbackKey
    ? pluginRenderPerformance.committed(cancelFeedbackKey) : undefined, [cancelFeedbackKey]);
  const reading = execution.reading;
  const phase = reading?.phase;
  const phaseCopy = phase === "execute" ? "query.phaseExecute"
    : phase === "validate" ? "query.phaseValidate" : null;
  const completed = reading?.completed;
  const total = reading?.total;
  return (
    <section className="run-page__waiting" aria-label={t("query.executionStatus")}>
      <div role="status" aria-live="polite" aria-atomic="true">
        <div className="run-page__waiting-heading">
          <span aria-hidden="true"><Spinner /></span>
          <strong>{t(runReadingLabel(execution.state, reading, execution.cancelRequested === true))}</strong>
        </div>
        <p>{phaseCopy ? t(phaseCopy) : t("run.waitingHelp")}</p>
        {completed !== null && completed !== undefined && total !== null && total !== undefined
          && <p>{t("query.workerSteps", { completed, total })}</p>}
      </div>
      <dl className="run-page__facts">
        <div>
          <dt>{t("workspace.openElapsed")}</dt>
          <dd title={t("query.elapsedHelp")}><RunElapsedTime startedAtMillis={execution.acceptedAtMillis} /></dd>
        </div>
      </dl>
    </section>
  );
}
