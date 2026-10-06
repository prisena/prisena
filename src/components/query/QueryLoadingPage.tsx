import { measureUiAction } from "../../performance/uiActionPerformance";
import { useEffect, useLayoutEffect, useState, type ComponentType } from "react";
import { pluginRenderPerformance } from "../../api/pluginRenderPerformance";
import { useI18n } from "../../i18n";
import type { InspectionTabBinding, QueryExecutionProgress } from "../../types";
import { AccountGridPage, AccountSubjectBar } from "../primitives/AccountGridPage";
import { AccountCard } from "../primitives/AccountCard";
import { Spinner } from "../primitives/Spinner";
import { SqlHighlightedCode } from "../sql-editor/SqlEditor";

/** One File Tab's pending query. Successful Run evidence remains separate. */
export function QueryLoadingPage({ tab, progress, StatusContent, onCancel }: {
  tab: Extract<InspectionTabBinding, { kind: "file" }>;
  progress: QueryExecutionProgress;
  StatusContent?: ComponentType<{ progress: QueryExecutionProgress }>;
  onCancel?: () => void;
}) {
  const { t } = useI18n();
  const feedbackKey = progress.attemptId ? `feedback:${progress.attemptId}` : undefined;
  useLayoutEffect(() => feedbackKey
    ? pluginRenderPerformance.committed(feedbackKey) : undefined, [feedbackKey]);
  const cancelFeedbackKey = progress.cancelRequested && progress.attemptId
    ? `cancel-feedback:${progress.attemptId}` : undefined;
  useLayoutEffect(() => cancelFeedbackKey
    ? pluginRenderPerformance.committed(cancelFeedbackKey) : undefined, [cancelFeedbackKey]);
  return (
    <div className="opening-page query-loading-page session-page-scroll is-flow" aria-busy="true">
      <div className="session-page-content is-flow">
        <AccountGridPage
          className="opening-page__account"
          identity={<AccountSubjectBar
            icon="run"
            tone="data"
            kind={t("query.executionTitle")}
            name={tab.sourceName}
            address={tab.sourcePath}
          />}
        >
          <QueryStatusCard progress={progress} sourceRevision={tab.sourceRevision}
            StatusContent={StatusContent} onCancel={onCancel} />
          <AccountCard
            id="pending-query-statement"
            icon="query"
            tone="data"
            wide
            title={t("run.statementTitle")}
            bodyKind="raw"
            coverage={progress.sql === null
              ? { kind: "notRetained", reason: t("query.statementUnavailable") }
              : { kind: "complete", retained: 1 }}
            provenance="sourceArtifact"
          >
            {progress.sql === null ? <p>{t("query.statementUnavailable")}</p>
              : <SqlHighlightedCode className="run-sql-evidence" value={progress.sql} />}
          </AccountCard>
        </AccountGridPage>
      </div>
    </div>
  );
}

function QueryStatusCard({ progress, sourceRevision, StatusContent, onCancel }: {
  progress: QueryExecutionProgress;
  sourceRevision: string;
  StatusContent?: ComponentType<{ progress: QueryExecutionProgress }>;
  onCancel?: () => void;
}) {
  const { t } = useI18n();
  return (
    <section className="opening-page__status" aria-label={t("query.executionStatus")}>
      <div role="status" aria-live="polite" aria-atomic="true">
        {StatusContent ? <StatusContent progress={progress} /> : <>
          <div className="opening-page__status-heading">
            <span className="opening-page__indicator" aria-hidden="true"><Spinner /></span>
            <strong>{t("query.executing")}</strong>
            <span className="opening-page__live" aria-hidden="true">{t("workspace.openInProgress")}</span>
          </div>
          <div className="opening-page__activity" aria-hidden="true"><span /></div>
          <p>{t("query.executingHelp")}</p>
        </>}
      </div>
      {/* Clock updates never re-announce the status or redraw the SQL. */}
      <dl className="opening-page__details">
        <div>
          <dt>{t("workspace.openElapsed")}</dt>
          <dd title={t("query.elapsedHelp")}><QueryElapsedTime startedAtMillis={progress.startedAtMillis} /></dd>
        </div>
        <div>
          <dt>{t("workspace.targetRevision")}</dt>
          <dd>{sourceRevision}</dd>
        </div>
      </dl>
      {onCancel && <button type="button" className="opening-page__cancel"
        disabled={progress.cancelRequested === true}
        onClick={(event) => measureUiAction("cancel",event.nativeEvent,onCancel)}>{t(progress.cancelRequested ? "query.cancelRequested" : "query.cancel")}</button>}
    </section>
  );
}
// Status observations lead the Statement in the Account Grid's reading order.
QueryStatusCard.accountBody = "facts" as const;

export function queryElapsedMillis(startedAtMillis: number | null, now: number): number | null {
  return startedAtMillis === null ? null : Math.max(0, now - startedAtMillis);
}

function QueryElapsedTime({ startedAtMillis }: { startedAtMillis: number | null }) {
  const { formats } = useI18n();
  const [elapsed, setElapsed] = useState(() => queryElapsedMillis(startedAtMillis, performance.now()));
  useEffect(() => {
    const update = () => setElapsed(queryElapsedMillis(startedAtMillis, performance.now()));
    update();
    if (startedAtMillis === null) return;
    const timer = window.setInterval(update, 1000);
    return () => window.clearInterval(timer);
  }, [startedAtMillis]);
  return <>{elapsed === null ? "—" : formats.duration(Math.floor(elapsed / 1000) * 1000)}</>;
}
