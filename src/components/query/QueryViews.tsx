import { Fragment, useId, useRef, useState, type FocusEvent, type RefObject } from "react";
import { useI18n, type MessageKey } from "../../i18n";
import type {
  InspectorErrorCategory,
  WorkbenchFailure,
  RunRecord,
  RunTabCloseCandidate,
  RuntimeMetricsCapture,
  SessionQueryState,
} from "../../types";
import { runStateIsPending, sqlDiffersBeyondWhitespace } from "../../workbench/runRecords";
import { runTabCloseScope, runTabCloseTargets, type RunTabCloseSelection } from "../../workbench/runTabActions";
import { runTabsKeptDescription } from "../run/runTabMenuPresentation";
import { QueryFailureAlert } from "./QueryFailureAlert";
import { failureHeadline } from "../workbench/FailureDetails";
import { Panel } from "../primitives/Panel";
import { DataActionButton } from "../primitives/DataActionButton";
import { SqlEditor, SqlHighlightedCode } from "../sql-editor/SqlEditor";
import { sqlBindingLabels, type SqlCompletionSchema } from "../sql-editor/sqlCompletionModel";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { Popover } from "../overlays/Popover";
import { cx } from "../../shared/classNames";
import { RunCancelButton, RunStateLight, RunStatusFacts, runStateLabel } from "../run/RunStatus";
import { useRefusalForm, useRunLineGiveWay, type RefusalForm } from "./editorGiveWay";
import { queryControlShortcut } from "./queryShortcuts";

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
  const failureTables = sqlBindingLabels(completion);
  const current = query.currentRun;
  const pending = current !== null && runStateIsPending(current.state);
  const pageRef = useRef<HTMLDivElement>(null);
  const refusal = useRefusalPresentation(pageRef, query.refusal, error);
  return (
    <div ref={pageRef} className="query-editor-page">
      <div className="query-editor-page__content">
        <Panel
          title={t("query.title")}
          className="query-editor-panel"
          presentation="editorSection"
          collapsible={false}
          actions={
            <span className="query-editor-head-actions">
              <QueryBinding sourceLabel={sourceLabel} completion={completion} />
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
                      // ⌘↩ runs from anywhere on this page, the SQL editor included (#658 Q1).
                      shortcut={queryControlShortcut("run", t)}
                      onInvoke={() => void onRun(sql)}
                    />
                  )}
              </span>
            </span>
          }
        >
          {/* A refused submission is not a Run: its reason stays beside Run. */}
          {query.refusal && <QueryRefusal failure={query.refusal} tables={failureTables} presentation={refusal} />}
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
          {/* After the SQL in the reading order, as it is on the page: the
            * compact refusal's details sit in the run line, beside its reason. */}
          {query.refusal && <QueryRefusalDetails failure={query.refusal} tables={failureTables} presentation={refusal} />}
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
function QueryBinding({ sourceLabel, completion }: { sourceLabel: string; completion: SqlCompletionSchema }) {
  const { t, formats } = useI18n();
  const catalog = completion.catalog !== undefined;
  const tables = catalog ? sqlBindingLabels(completion) : completion.tables.map((table) => table.name);
  const [page, setPage] = useState(0);
  const pageCount = Math.ceil(tables.length / 32);
  const currentPage = Math.min(page, Math.max(0, pageCount - 1));
  const visibleTables = catalog ? tables.slice(currentPage * 32, (currentPage + 1) * 32) : tables;
  const bindingAria = catalog
    ? t("query.catalogBindingAria", { sourceName: sourceLabel, count: formats.number(tables.length) })
    : t("query.bindingAria", { sourceName: sourceLabel });
  const description = !catalog && tables.length > 0
    ? `${bindingAria}. ${t("query.metadataTablesAria", { tables: tables.join(", ") })}`
    : bindingAria;
  return (
    <span className="query-editor-binding">
      <span className="query-editor-binding__summary" title={bindingAria} aria-hidden="true">
        {catalog ? <span>{t("query.catalogTables", { count: formats.number(tables.length) })}</span> : <code>data</code>}
        <WorkbenchIcon name="flow" />
        <span>{sourceLabel}</span>
      </span>
      <Popover
        contentClassName={cx("query-binding-popover", catalog && "query-binding-popover--catalog")}
        ariaLabel={t("query.bindingHelp")}
        trigger={(
          <button type="button" className="control-button query-binding-help"
            aria-label={t("query.bindingHelp")} aria-description={description} title={description}>
            <WorkbenchIcon name="more" />
          </button>
        )}
      >
        <div className={cx("query-source-binding", catalog && "query-source-binding--catalog")} role="note" aria-label={description}>
          <span className="query-source-binding__label">{t("query.tableBinding")}</span>
          {catalog ? <span>{t("query.catalogTables", { count: formats.number(tables.length) })}</span> : <code>data</code>}
          <span className="query-source-binding__arrow" aria-hidden="true"><WorkbenchIcon name="flow" /></span>
          <span className="query-source-binding__target"><strong title={sourceLabel}>{sourceLabel}</strong></span>
          {tables.length > 0 && <>
            <span className="query-source-binding__label">{t(catalog ? "query.catalogLabel" : "query.metadataTables")}</span>
            <span className="query-source-binding__tables" data-query-tables={visibleTables.join(" ")}>
              {visibleTables.map((table) => <code key={table} title={catalog ? table : undefined}>{table}</code>)}
            </span>
          </>}
          {catalog && tables.length === 0 && <span className="query-source-binding__tables">{t("query.catalogEmpty")}</span>}
          {catalog && pageCount > 1 && <div className="query-source-binding__pagination">
            <button type="button" className="control-button" disabled={currentPage === 0}
              onClick={() => setPage(currentPage - 1)}>{t("query.catalogPrevious")}</button>
            <span>{t("query.catalogPage", {
              start: formats.number(currentPage * 32 + 1),
              end: formats.number(Math.min((currentPage + 1) * 32, tables.length)),
              total: formats.number(tables.length),
            })}</span>
            <button type="button" className="control-button" disabled={currentPage + 1 === pageCount}
              onClick={() => setPage(currentPage + 1)}>{t("query.catalogNext")}</button>
          </div>}
        </div>
      </Popover>
    </span>
  );
}

/** A refusal's whole reason: its headline and, when there is one, the native diagnostic. */
function refusalReason(failure: WorkbenchFailure, t: ReturnType<typeof useI18n>["t"]): string {
  const headline = failure.code === "queryPlanningFailed" ? t("query.failurePlanningHeadline")
    : failure.code === "workerLost" ? t("query.refusedWorkerLostHeadline") : failureHeadline(failure, t);
  return failure.diagnostic ? `${headline}\n${failure.diagnostic.message}` : headline;
}

/**
 * One refusal in one of two forms (#659 Q3, Q4): the full alert above the
 * SQL, or one line in the run line with its details behind a button. Its
 * alert is drawn once and moves between the two, so it is announced once; the
 * crossing between the forms keeps keyboard focus on whichever of the two
 * controls is drawn, and closes details that lost their button.
 */
interface RefusalPresentation {
  readonly form: RefusalForm;
  readonly open: boolean;
  setOpen(open: boolean): void;
  readonly alertRef: RefObject<HTMLDivElement | null>;
  readonly triggerRef: RefObject<HTMLButtonElement | null>;
  /** Keyboard focus entered one form's controls. */
  focusIn(form: RefusalForm): void;
  focusOut(event: FocusEvent<HTMLElement>): void;
}

function useRefusalPresentation(
  pageRef: RefObject<HTMLDivElement | null>,
  failure: WorkbenchFailure | null,
  error: string | null,
): RefusalPresentation {
  const [form, setForm] = useState<RefusalForm>("full");
  const [open, setOpen] = useState(false);
  const openRef = useRef(open);
  openRef.current = open;
  const alertRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  // The form whose controls last held focus. A control a crossing hides can
  // drop focus to the document before this page hears of the crossing.
  const focused = useRef<RefusalForm | null>(null);
  useRefusalForm(pageRef, failure, error, (next, previous) => {
    setForm(next);
    if (previous === null || previous === next) return;
    const active = document.activeElement;
    const dropped = active === null || active === document.body;
    const alert = alertRef.current;
    if (next === "compact") {
      // Failure details went with the full alert; its button now stands for it.
      if (alert !== null && (alert.contains(active) || (dropped && focused.current === "full"))) {
        triggerRef.current?.focus({ preventScroll: true });
      }
      return;
    }
    // The button went with the compact form, so its details close, and the
    // full alert that now shows everything they did takes the focus.
    const held = openRef.current || active === triggerRef.current
      || (active instanceof Element && active.closest(".query-refusal-popover") !== null)
      || (dropped && focused.current === "compact");
    if (openRef.current) setOpen(false);
    if (held) {
      (alert?.querySelector<HTMLElement>(".failure-details > summary") ?? alert)?.focus({ preventScroll: true });
    }
  });
  return {
    form,
    open,
    setOpen,
    alertRef,
    triggerRef,
    focusIn(next) { focused.current = next; },
    focusOut(event) {
      // Moving elsewhere, or blurring a control that is still drawn, is the
      // reader's own move; a control hidden under the focus is not.
      if (event.relatedTarget !== null || event.target.getClientRects().length > 0) focused.current = null;
    },
  };
}

function QueryRefusal({ failure, tables, presentation }: {
  failure: WorkbenchFailure;
  tables: readonly string[];
  presentation: RefusalPresentation;
}) {
  const { t } = useI18n();
  return (
    <div
      ref={presentation.alertRef}
      className="query-refusal"
      // Focus lands here when a crossing hides the details button and the
      // full alert has no Failure details of its own to take it.
      tabIndex={-1}
      // Only the one-line form shortens the reason; the full alert shows it all.
      title={presentation.form === "compact" ? refusalReason(failure, t) : undefined}
      onFocus={() => presentation.focusIn("full")}
      onBlur={presentation.focusOut}
    >
      <QueryFailureAlert failure={failure} tables={tables} refused />
    </div>
  );
}

function QueryRefusalDetails({ failure, tables, presentation }: {
  failure: WorkbenchFailure;
  tables: readonly string[];
  presentation: RefusalPresentation;
}) {
  const { t } = useI18n();
  return (
    <span className="query-refusal__details" onFocus={() => presentation.focusIn("compact")} onBlur={presentation.focusOut}>
      <Popover open={presentation.open} onOpenChange={presentation.setOpen} contentClassName="query-refusal-popover"
        ariaLabel={t("query.failureDetails")} trigger={(
          <button ref={presentation.triggerRef} type="button" className="control-button query-refusal__trigger"
            aria-label={t("query.failureDetails")} title={refusalReason(failure, t)}>
            <WorkbenchIcon name="more" />
          </button>
        )}>
        {/* The page's own alert already announced this refusal. */}
        <QueryFailureAlert failure={failure} tables={tables} refused announce={false} />
      </Popover>
    </span>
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
 * is open, whether the draft moved on from it, and the Runs menu. The line
 * never wraps and never clips: it gives way in #659 D1's order
 * (`editorGiveWay.ts`), and its state is the one part that never does.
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
  const lineRef = useRef<HTMLDivElement>(null);
  const goTo = current !== null && current.tabId !== null && onGoToRun !== undefined;
  const sqlChanged = current !== null && sqlDiffersBeyondWhitespace(draft, current.input.sql);
  useRunLineGiveWay(lineRef, current === null
    ? `idle ${runs.length}`
    : [current.displayOrdinal, current.state, current.durationMs, goTo, sqlChanged, runs.length].join(" "));
  const name = current === null ? "" : t("run.ordinalName", { ordinal: formats.number(current.displayOrdinal) });
  const state = current === null ? "" : t(runStateLabel(current.state));
  const goLabel = current === null ? "" : t("query.goToRun", { ordinal: formats.number(current.displayOrdinal) });
  return (
    <div ref={lineRef} className={cx("query-run-line", refused && "has-refusal")} role="group" aria-label={t("query.runLineAria")}>
      {current === null ? (
        <span className="query-run-line__idle">
          <span>{t("query.noRunYet")}</span>
          <span className="query-run-line__idle-help">{t("query.noRunYetHelp")}</span>
        </span>
      ) : (
        <>
          {/* A name or duration that gives way stays in the live region's
            * words and in the title: the status always names its Run. */}
          <span className={cx("query-run-line__status", `is-${current.state}`)} role="status" aria-live="polite"
            title={current.durationMs === null
              ? t("query.runStatusTitle", { name, state })
              : t("query.runStatusTitleWithDuration", { name, state, duration: formats.duration(current.durationMs) })}>
            <RunStateLight state={current.state} />
            <strong className="query-run-line__name">{name}</strong>
            <span className="query-run-line__state">{state}</span>
            <RunStatusFacts durationMs={current.durationMs} />
          </span>
          {goTo && (
            <button type="button" className="control-button query-run-line__go" title={goLabel}
              onClick={() => onGoToRun?.(current.runId)}>
              <WorkbenchIcon name="navigate" />
              <span className="query-run-line__go-label">{goLabel}</span>
            </button>
          )}
          {sqlChanged && (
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
  const sqlId = useId();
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
  const label = t("query.runsMenu", { count: formats.number(runs.length) });
  return (
    <Popover
      open={open}
      onOpenChange={changeOpen}
      contentClassName="query-runs-menu"
      ariaLabel={t("query.runsMenuAria")}
      trigger={
        <button type="button" className="control-button query-runs-menu__trigger" aria-haspopup="dialog"
          aria-label={label} title={label}>
          <span className="codicon codicon-history" aria-hidden="true" />
          <span className="query-runs-menu__label" aria-hidden="true">{label}</span>
          {/* What a narrow line keeps of the label (#659 review). */}
          <span className="query-runs-menu__count" aria-hidden="true">{formats.number(runs.length)}</span>
          <WorkbenchIcon name="chevronDown" />
        </button>
      }
    >
      <p className="query-runs-menu__caption">{t("query.runsMenuCaption")}</p>
      <ol className="query-runs-menu__list">
        {newestFirst.map((run, index) => (
          <li key={run.runId} className={cx("query-runs-menu__row", run.tabId === null && "is-closed")}>
            <span className={cx("query-runs-menu__run", `is-${run.state}`)}>
              <RunStateLight state={run.state} />
              <strong>{t("run.ordinalName", { ordinal: formats.number(run.displayOrdinal) })}</strong>
              <span className="query-runs-menu__state">{t(runStateLabel(run.state))}</span>
              <RunStatusFacts durationMs={run.durationMs} />
              <span className={cx("query-runs-menu__metrics", run.input.captureProfile.runtimeMetrics === "off" && "is-off")}>
                {t(run.input.captureProfile.runtimeMetrics === "collect" ? "query.metricsCollected" : "query.metricsOff")}
              </span>
            </span>
            {/* Its first line, whole while a row's action holds keyboard focus. */}
            <code id={`${sqlId}-${index}`} className="query-runs-menu__sql" title={run.input.sql}>{firstLine(run.input.sql)}</code>
            <span className="query-runs-menu__actions control-row">
              {run.tabId !== null && onGoToRun && (
                <button type="button" aria-describedby={`${sqlId}-${index}`}
                  onClick={() => { changeOpen(false); onGoToRun(run.runId); }}>
                  {t("query.goTo")}
                </button>
              )}
              {onUseRunSql && (
                <button type="button" aria-describedby={`${sqlId}-${index}`}
                  onClick={() => { changeOpen(false); onUseRunSql(run.runId); }}>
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
