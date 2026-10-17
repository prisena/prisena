import { Fragment, useId, useState } from "react";
import { useI18n, type MessageKey } from "../../i18n";
import type {
  InspectorErrorCategory,
  QueryFailure,
  RunRecord,
  RunTabCloseCandidate,
  RuntimeMetricsCapture,
  SessionQueryState,
} from "../../types";
import { runStateIsPending, sqlDiffersBeyondWhitespace } from "../../workbench/runRecords";
import { runTabCloseScope, runTabCloseTargets, type RunTabCloseSelection } from "../../workbench/runTabActions";
import { runTabsKeptDescription } from "../run/runTabMenuPresentation";
import { QueryFailureAlert } from "./QueryFailureAlert";
import { Panel } from "../primitives/Panel";
import { DataActionButton } from "../primitives/DataActionButton";
import { SqlEditor, SqlHighlightedCode } from "../sql-editor/SqlEditor";
import type { SqlCompletionSchema } from "../sql-editor/sqlCompletionModel";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { Popover } from "../overlays/Popover";
import { cx } from "../../shared/classNames";
import { RunCancelButton, RunStateLight, RunStatusFacts, runStateLabel } from "../run/RunStatus";

/**
 * The editor page of a File Tab (ADR-0180, layout E of #651): the Session's
 * one SQL editor, the metrics checkbox beside Run, and one line for the
 * Current Run. Only this page starts a Run; each accepted Run opens its own
 * Run Tab, and this page keeps the SQL.
 */
export function QueryEditor({
  sessionId,
  sql,
  query,
  disabled = false,
  sourceName,
  completion,
  onSqlChange,
  onRun,
  onCancel,
  onRuntimeMetrics,
  onGoToRun,
  onUseRunSql,
  onCloseRunTabs,
  compact = false,
  error = null,
  errorCategory = null,
  blockedReason = null,
}: {
  sessionId: string;
  sql: string;
  /** The Session's metrics choice, refusal and Run Records. */
  query: SessionQueryState;
  /** Disabled by work outside this editor, without claiming this query runs. */
  disabled?: boolean;
  /**
   * Why work outside this editor is holding the Run button, when something is.
   *
   * It always clears on its own. Without it the button simply went dead — the
   * one state a reader cannot wait out is the one they are given no reason for.
   */
  blockedReason?: string | null;
  sourceName?: string;
  /** The tables and columns this target's query surface exposes, for completion. */
  completion: SqlCompletionSchema;
  onSqlChange(sql: string): void;
  onRun(sql: string): Promise<void>;
  onCancel?(): void;
  onRuntimeMetrics?(choice: RuntimeMetricsCapture): void;
  onGoToRun?(runId: string): void;
  onUseRunSql?(runId: string): void;
  onCloseRunTabs?(tabIds: readonly string[]): Promise<void>;
  compact?: boolean;
  error?: string | null;
  errorCategory?: InspectorErrorCategory | null;
}) {
  const { t } = useI18n();
  const sourceLabel = sourceName?.trim() || t("query.currentFile");
  const tables = completion.tables.map((table) => table.name);
  const current = query.currentRun;
  const pending = current !== null && runStateIsPending(current.state);
  return (
    <div className="query-editor-page">
      <div className="query-editor-page__content">
        <Panel
          title={t("query.title")}
          className="query-editor-panel"
          presentation="editorSection"
          collapsible={false}
          actions={
            <span className="query-editor-head-actions">
              <QueryBinding sourceLabel={sourceLabel} tables={tables} />
              <MetricsCheckbox
                value={query.runtimeMetrics}
                onChange={onRuntimeMetrics}
              />
              {/* The page's one action, drawn as every page's actions are. */}
              <span className="query-editor-actions control-row">
                {/* One Run at a time per Session: while the Current Run waits or
                  * runs, Run is its Cancel, and the page has no other. */}
                {pending && onCancel
                  ? <RunCancelButton requested={query.cancelRequested} onCancel={onCancel} />
                  : (
                    <DataActionButton
                      kind="run"
                      busy={query.submitting}
                      disabled={disabled || pending || !sql.trim()}
                      title={blockedReason ?? undefined}
                      onInvoke={() => void onRun(sql)}
                    />
                  )}
              </span>
            </span>
          }
        >
          {/* A refused submission is not a Run: its reason stays beside Run. */}
          {query.refusal && <QueryRefusal failure={query.refusal} tables={["data", ...tables]} />}
          <SqlEditor
            documentId={sessionId}
            ariaLabel={t("query.ariaLabel")}
            compact={compact}
            value={sql}
            completion={completion}
            onChange={onSqlChange}
          />
          {error && (
            <div
              className="query-error"
              role="alert"
              data-error-category={errorCategory ?? undefined}
            >
              {error}
            </div>
          )}
          <QueryRunLine
            sessionId={sessionId}
            draft={sql}
            current={current}
            refused={query.refusal !== null}
            runs={query.runs}
            openRunTabs={query.openRunTabs}
            onGoToRun={onGoToRun}
            onUseRunSql={onUseRunSql}
            onCloseRunTabs={onCloseRunTabs}
          />
        </Panel>
      </div>
    </div>
  );
}

/** The binding can give up its header space without losing the Session's tables. */
function QueryBinding({ sourceLabel, tables }: { sourceLabel: string; tables: readonly string[] }) {
  const { t } = useI18n();
  const bindingAria = t("query.bindingAria", { sourceName: sourceLabel });
  const description = tables.length > 0
    ? `${bindingAria}. ${t("query.metadataTablesAria", { tables: tables.join(", ") })}`
    : bindingAria;
  return (
    <span className="query-editor-binding">
      <span className="query-editor-binding__summary" title={bindingAria} aria-hidden="true">
        <code>data</code>
        <WorkbenchIcon name="flow" />
        <span>{sourceLabel}</span>
      </span>
      <Popover
        contentClassName="query-binding-popover"
        ariaLabel={t("query.bindingHelp")}
        trigger={(
          <button type="button" className="control-button query-binding-help"
            aria-label={t("query.bindingHelp")} aria-description={description} title={description}>
            <WorkbenchIcon name="more" />
          </button>
        )}
      >
        <div className="query-source-binding" role="note" aria-label={description}>
          <span className="query-source-binding__label">{t("query.tableBinding")}</span>
          <code>data</code>
          <span className="query-source-binding__arrow" aria-hidden="true"><WorkbenchIcon name="flow" /></span>
          <span className="query-source-binding__target"><strong title={sourceLabel}>{sourceLabel}</strong></span>
          {tables.length > 0 && <>
            <span className="query-source-binding__label">{t("query.metadataTables")}</span>
            <span className="query-source-binding__tables" data-query-tables={tables.join(" ")}>
              {tables.map((table) => <code key={table}>{table}</code>)}
            </span>
          </>}
        </div>
      </Popover>
    </span>
  );
}

/** One alert moves into the run line at narrow widths; its details stay reachable. */
function QueryRefusal({ failure, tables }: { failure: QueryFailure; tables: readonly string[] }) {
  const { t } = useI18n();
  const [open, setOpen] = useState(false);
  const headline = failure.code === "queryPlanningFailed" ? t("query.failurePlanningHeadline")
    : failure.code === "workerLost" ? t("query.refusedWorkerLostHeadline") : failure.message;
  const fullReason = failure.diagnostic ? `${headline}\n${failure.diagnostic.message}` : headline;
  return (
    <div className="query-refusal" title={fullReason}>
      <div className="query-refusal__alert" aria-hidden={open || undefined}>
        <QueryFailureAlert failure={failure} tables={tables} refused />
      </div>
      <Popover open={open} onOpenChange={setOpen} contentClassName="query-refusal-popover"
        ariaLabel={t("query.failureDetails")} trigger={(
          <button type="button" className="control-button query-refusal__details"
            aria-label={t("query.failureDetails")} title={fullReason}>
            <WorkbenchIcon name="more" />
          </button>
        )}>
        <QueryFailureAlert failure={failure} tables={tables} refused />
      </Popover>
    </div>
  );
}

function MetricsCheckbox({ value, onChange }: {
  value: RuntimeMetricsCapture;
  onChange?(choice: RuntimeMetricsCapture): void;
}) {
  const { t } = useI18n();
  return (
    <label className="query-metrics-check" title={t("query.collectMetricsHelp")}>
      <input
        type="checkbox"
        checked={value === "collect"}
        disabled={!onChange}
        aria-label={t("query.collectMetrics")}
        onChange={(event) => onChange?.(event.target.checked ? "collect" : "off")}
      />
      <span className="query-metrics-check__full" aria-hidden="true">{t("query.collectMetrics")}</span>
      <span className="query-metrics-check__short" aria-hidden="true">{t("query.metricsShort")}</span>
    </label>
  );
}

/**
 * The Current Run on one line: its state, the way to its page while its Tab
 * is open, whether the draft moved on from it, and the Runs menu.
 */
function QueryRunLine({ sessionId, draft, current, refused, runs, openRunTabs, onGoToRun, onUseRunSql, onCloseRunTabs }: {
  sessionId: string;
  draft: string;
  current: RunRecord | null;
  refused: boolean;
  runs: readonly RunRecord[];
  openRunTabs: readonly RunTabCloseCandidate[];
  onGoToRun?(runId: string): void;
  onUseRunSql?(runId: string): void;
  onCloseRunTabs?(tabIds: readonly string[]): Promise<void>;
}) {
  const { t, formats } = useI18n();
  return (
    <div className={cx("query-run-line", refused && "has-refusal")} role="group" aria-label={t("query.runLineAria")}>
      {current === null ? (
        <span className="query-run-line__idle">{t("query.noRunYet")}</span>
      ) : (
        <>
          <span className={cx("query-run-line__status", `is-${current.state}`)} role="status" aria-live="polite">
            <RunStateLight state={current.state} />
            <strong className="query-run-line__name">{t("run.ordinalName", { ordinal: formats.number(current.displayOrdinal) })}</strong>
            <span className="query-run-line__state" title={t(runStateLabel(current.state))}>{t(runStateLabel(current.state))}</span>
            <RunStatusFacts durationMs={current.durationMs} />
          </span>
          {current.tabId !== null && onGoToRun && (
            <button type="button" className="control-button query-run-line__go" onClick={() => onGoToRun(current.runId)}>
              {t("query.goToRun", { ordinal: formats.number(current.displayOrdinal) })}
            </button>
          )}
          {sqlDiffersBeyondWhitespace(draft, current.input.sql) && (
            <SqlChangedChip run={current} onUseRunSql={onUseRunSql} />
          )}
        </>
      )}
      <RunsMenu sessionId={sessionId} runs={runs} openRunTabs={openRunTabs}
        onGoToRun={onGoToRun} onUseRunSql={onUseRunSql} onCloseRunTabs={onCloseRunTabs} />
    </div>
  );
}

/** The draft differs from the Current Run's SQL; the chip shows what that Run ran. */
function SqlChangedChip({ run, onUseRunSql }: { run: RunRecord; onUseRunSql?(runId: string): void }) {
  const { t, formats } = useI18n();
  const [open, setOpen] = useState(false);
  const label = t("query.sqlChanged", { ordinal: formats.number(run.displayOrdinal) });
  return (
    <Popover
      open={open}
      onOpenChange={setOpen}
      contentClassName="query-run-sql-popover"
      ariaLabel={t("query.runSqlAria", { ordinal: formats.number(run.displayOrdinal) })}
      align="start"
      trigger={
        <button type="button" className="query-sql-changed" aria-label={label} title={label}>
          <span className="codicon codicon-diff-modified" aria-hidden="true" />
          <span className="query-sql-changed__text">{label}</span>
        </button>
      }
    >
      <p className="query-run-sql-popover__caption">
        {t("query.runRanThisSql", { ordinal: formats.number(run.displayOrdinal) })}
      </p>
      <SqlHighlightedCode className="query-run-sql-popover__code" value={run.input.sql} />
      {onUseRunSql && (
        <span className="control-row">
          <button type="button" onClick={() => { setOpen(false); onUseRunSql(run.runId); }}>
            {t("run.useThisSql")}
          </button>
        </span>
      )}
    </Popover>
  );
}

/**
 * The Session's Runs, newest first (ADR-0180 decision 6): every Run whose
 * Tab is open and the 100 most recently closed. An open one can be gone to;
 * every one can give its SQL back to the editor.
 */
function RunsMenu({ sessionId, runs, openRunTabs, onGoToRun, onUseRunSql, onCloseRunTabs }: {
  sessionId: string;
  runs: readonly RunRecord[];
  openRunTabs: readonly RunTabCloseCandidate[];
  onGoToRun?(runId: string): void;
  onUseRunSql?(runId: string): void;
  onCloseRunTabs?(tabIds: readonly string[]): Promise<void>;
}) {
  const { t, formats } = useI18n();
  const descriptionIds = useId();
  const [open, setOpen] = useState(false);
  // Counts and candidate identities belong to the moment the menu opens.
  // The owner checks their live protection again before closing each Tab.
  const [closeSnapshot, setCloseSnapshot] = useState<readonly RunTabCloseCandidate[]>([]);
  const changeOpen = (nextOpen: boolean) => {
    setCloseSnapshot(nextOpen ? openRunTabs : []);
    setOpen(nextOpen);
  };
  if (runs.length === 0) return null;
  const newestFirst = [...runs].reverse();
  return (
    <Popover
      open={open}
      onOpenChange={changeOpen}
      contentClassName="query-runs-menu"
      ariaLabel={t("query.runsMenuAria")}
      trigger={
        <button type="button" className="control-button query-runs-menu__trigger" aria-haspopup="dialog"
          aria-label={t("query.runsMenu", { count: formats.number(runs.length) })}
          title={t("query.runsMenu", { count: formats.number(runs.length) })}>
          <span className="codicon codicon-history" aria-hidden="true" />
          <span className="query-runs-menu__label">{t("query.runsMenu", { count: formats.number(runs.length) })}</span>
          <WorkbenchIcon name="chevronDown" />
        </button>
      }
    >
      <p className="query-runs-menu__caption">{t("query.runsMenuCaption")}</p>
      <ol className="query-runs-menu__list">
        {newestFirst.map((run) => (
          <li key={run.runId} className={cx("query-runs-menu__row", run.tabId === null && "is-closed")}>
            <span className={cx("query-runs-menu__run", `is-${run.state}`)}>
              <RunStateLight state={run.state} />
              <strong>{t("run.ordinalName", { ordinal: formats.number(run.displayOrdinal) })}</strong>
              <span>{t(runStateLabel(run.state))}</span>
              <RunStatusFacts durationMs={run.durationMs} />
              <span className={cx("query-runs-menu__metrics", run.input.captureProfile.runtimeMetrics === "off" && "is-off")}>
                {t(run.input.captureProfile.runtimeMetrics === "collect" ? "query.metricsCollected" : "query.metricsOff")}
              </span>
              <code className="query-runs-menu__sql" title={run.input.sql}>{firstLine(run.input.sql)}</code>
            </span>
            <span className="query-runs-menu__actions control-row">
              {run.tabId !== null && onGoToRun && (
                <button type="button" onClick={() => { changeOpen(false); onGoToRun(run.runId); }}>
                  {t("query.goTo")}
                </button>
              )}
              {onUseRunSql && (
                <button type="button" onClick={() => { changeOpen(false); onUseRunSql(run.runId); }}>
                  {t("run.useThisSql")}
                </button>
              )}
            </span>
          </li>
        ))}
      </ol>
      {/* The batch closes come after the list in reading and focus order
        * and stay at the menu's foot while only the list scrolls. */}
      <div className="query-runs-menu__footer">
        {RUNS_MENU_BATCH_CLOSES.map(({ kind, label }) => {
          const selection: RunTabCloseSelection = { kind, sessionId };
          const targets = runTabCloseTargets(closeSnapshot, selection).map((tab) => tab.tabId);
          // Named for hover and, through the hidden description, for a
          // screen reader, which reaches it on a disabled button too.
          const kept = runTabsKeptDescription(runTabCloseScope(closeSnapshot, selection), t);
          const descriptionId = kept === undefined ? undefined : `${descriptionIds}-${kind}`;
          return (
            <Fragment key={kind}>
              <button type="button" className="query-runs-menu__close-action"
                disabled={!onCloseRunTabs || targets.length === 0}
                title={kept} aria-describedby={descriptionId} onClick={() => {
                  changeOpen(false);
                  void onCloseRunTabs?.(targets);
                }}>
                {t(label, { count: formats.number(targets.length) })}
              </button>
              {descriptionId !== undefined && <span id={descriptionId} hidden>{kept}</span>}
            </Fragment>
          );
        })}
      </div>
    </Popover>
  );
}

/** The Runs menu's batch closes, over the Session's every open Run Tab (#657 Q2). */
const RUNS_MENU_BATCH_CLOSES = [
  { kind: "failedCanceled", label: "run.closeFailedCanceledTabs" },
  { kind: "all", label: "run.closeAllTabs" },
] as const satisfies readonly { kind: RunTabCloseSelection["kind"]; label: MessageKey }[];

function firstLine(sql: string): string {
  return sql.trim().split(/\r?\n/u)[0] ?? "";
}
