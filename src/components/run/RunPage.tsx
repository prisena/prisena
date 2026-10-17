import { useLayoutEffect, useState } from "react";
import { pluginRenderPerformance } from "../../api/pluginRenderPerformance";
import { useI18n } from "../../i18n";
import type {
  InspectionRoute,
  InspectionSessionBinding,
  QueryRun,
  QueryRunExecution,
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
  runReadingLabel,
  runStateLabel,
} from "./RunStatus";

/**
 * One accepted Run's page (ADR-0180, layout E of #651). It exists from the
 * moment the Run is accepted: queued or running with its Cancel, then its
 * own outcome, which never changes afterwards. Every Run page carries Edit
 * SQL; Use this SQL appears while the editor holds different SQL.
 *
 * Everything needed to read the Run is here (ADR-0182 decision 7): its
 * Results, Plan and Profile, one view at a time behind its evidence Tabs; the
 * Run's own facts the page does not state are its Properties. A short page
 * gives its heading and folded SQL to the evidence and keeps its actions
 * beside the Tabs; the Run's name and state stay on its Tab.
 */
export function RunPage({ session, execution, route, onNavigate, onSelectView }: {
  session: InspectionSessionBinding;
  execution: QueryRunExecution;
  route: RunRoute;
  onNavigate(route: InspectionRoute): void;
  onSelectView(view: RunView): void;
}) {
  const { t, formats } = useI18n();
  const name = t("run.ordinalName", { ordinal: formats.number(execution.displayOrdinal) });
  const pending = runStateIsPending(execution.state);
  const { actions } = session;
  const differs = sqlDiffersBeyondWhitespace(session.ui.queryDraft, execution.input.sql);
  const metricsOff = execution.input.captureProfile.runtimeMetrics === "off";
  const run = runEvidenceOf(session, execution);
  // A failed or canceled Run states why first; partial evidence such a Run
  // delivers is read under it, as a succeeded Run's is (#653 D1).
  const outcome = execution.state === "failed" && execution.failure ? (
    <div className="run-page__outcome">
      <QueryFailureAlert
        failure={execution.failure}
        tables={["data", ...(session.document.overview.queryTables ?? []).map((table) => table.name)]}
      />
    </div>
  ) : execution.state === "canceled" ? (
    <div className="run-page__outcome run-page__note" role="status">
      <RunStateLight state="canceled" />
      <p>{t("run.canceledNote", { name })}</p>
    </div>
  ) : null;
  return (
    <section
      className={cx("run-page", `is-${execution.state}`)}
      aria-label={name}
      data-run-state={execution.state}
    >
      <div className={cx("run-page__layout", run !== null && "has-evidence", outcome !== null && "has-outcome")}>
        <header className="run-page__head">
          <h2 className="run-page__title" title={execution.runId}>{name}</h2>
          <span className={cx("run-page__status", `is-${execution.state}`)} role="status" aria-live="polite">
            <RunStateLight state={execution.state} />
            <span className="run-page__state">{t(runStateLabel(execution.state))}</span>
            <RunStatusFacts durationMs={execution.durationMs} />
          </span>
          {/* The clock ticks outside the live region, so it is never re-announced. */}
          {pending && (
            <span className="run-status-fact" aria-hidden="true">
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
          {differs && actions.useRunSql && (
            <button type="button" title={t("run.useThisSqlHint")} onClick={() => actions.useRunSql?.(execution.runId)}>
              {t("run.useThisSql")}
            </button>
          )}
          {actions.editSql && (
            <button type="button" title={t("run.editSqlHint")} onClick={() => actions.editSql?.()}>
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
            {run !== null && (
              <RunEvidence
                key={run.runId}
                session={session}
                execution={execution}
                run={run}
                route={route}
                onNavigate={onNavigate}
                onSelectView={onSelectView}
              />
            )}
          </>
        )}
      </div>
    </section>
  );
}

/**
 * The evidence this Run Tab's page reads: its own Run's delivered snapshot
 * under the producer its Tab froze, never a newer Session result. Only a
 * succeeded Run delivers one today; the Run Evidence segment (ADR-0181) adds
 * the partial evidence of a failed or canceled Run, read through this seam.
 */
function runEvidenceOf(session: InspectionSessionBinding, execution: QueryRunExecution): QueryRun | null {
  const run = session.runSnapshot ?? null;
  if (run === null || session.tab.kind !== "run" || runStateIsPending(execution.state)) return null;
  return run.runId === execution.runId && run.providerId === (session.tab.producer?.workerGroupId ?? null)
    ? run : null;
}

/** The frozen SQL, folded to its first line; Show SQL unfolds it. */
function RunSqlFold({ sql, metricsOff }: { sql: string; metricsOff: boolean }) {
  const { t } = useI18n();
  const [open, setOpen] = useState(false);
  const first = sql.trim().split(/\r?\n/u)[0] ?? "";
  return (
    <div className={cx("run-page__sql", open && "is-open")} role="group" aria-label={t("run.statementTitle")}>
      <div className="run-page__sql-head">
        <span className="run-page__sql-label">
          {t(metricsOff ? "run.ranWithoutMetrics" : "run.ranThisSql")}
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
