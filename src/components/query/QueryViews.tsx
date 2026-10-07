import { useI18n } from "../../i18n";
import type { InspectorErrorCategory, QueryRun, QueryFailure } from "../../types";
import { runDisplayName } from "../../workbench/runDisplayName";
import { QueryFailureAlert } from "./QueryFailureAlert";
import { Panel } from "../primitives/Panel";
import { DataActionButton } from "../primitives/DataActionButton";
import { SqlEditor } from "../sql-editor/SqlEditor";
import type { SqlCompletionSchema } from "../sql-editor/sqlCompletionModel";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";

export function QueryEditor({
  sessionId,
  query,
  sql,
  running,
  disabled = false,
  sourceName,
  completion,
  onSqlChange,
  onRun,
  compact = false,
  failure = null,
  error = null,
  errorCategory = null,
  blockedReason = null,
}: {
  sessionId: string;
  query: QueryRun | null;
  sql: string;
  /** True only while this editor's SQL is executing. */
  running: boolean;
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
  compact?: boolean;
  failure?: QueryFailure | null;
  error?: string | null;
  errorCategory?: InspectorErrorCategory | null;
}) {
  const { formats, t } = useI18n();
  const sourceLabel = sourceName?.trim() || t("query.currentFile");
  const tables = completion.tables.map((table) => table.name);
  const bindingAria = t("query.bindingAria", { sourceName: sourceLabel });
  return (
    <Panel
      title={t("query.title")}
      subtitle={t("query.subtitle")}
      className="query-editor-panel"
      presentation="editorSection"
      collapsible={false}
      actions={
        // The page's one action, drawn as every page's actions are.
        <span className="query-editor-actions control-row">
          <DataActionButton
            kind="run"
            busy={running}
            disabled={disabled || !sql.trim()}
            title={blockedReason ?? undefined}
            onInvoke={() => void onRun(sql)}
          />
        </span>
      }
    >
      <div
        className="query-source-binding"
        role="note"
        aria-label={tables.length > 0
          ? `${bindingAria}. ${t("query.metadataTablesAria", { tables: tables.join(", ") })}`
          : bindingAria}
      >
        <span className="query-source-binding__label">{t("query.tableBinding")}</span>
        <code>data</code>
        <span className="query-source-binding__arrow" aria-hidden="true"><WorkbenchIcon name="flow" /></span>
        <span className="query-source-binding__target">
          <strong title={sourceLabel}>{sourceLabel}</strong>
          <small>{t("query.currentFileRevision")}</small>
        </span>
        {tables.length > 0 && (
          <>
            <span className="query-source-binding__label">{t("query.metadataTables")}</span>
            <span className="query-source-binding__tables" data-query-tables={tables.join(" ")}>
              {tables.map((table) => <code key={table}>{table}</code>)}
            </span>
          </>
        )}
      </div>
      {failure && <QueryFailureAlert failure={failure} tables={["data", ...tables]} />}
      <SqlEditor
        documentId={sessionId}
        ariaLabel={t("query.ariaLabel")}
        compact={compact}
        value={sql}
        completion={completion}
        onChange={onSqlChange}
      />
      {!failure && error && (
        <div
          className="query-error"
          role="alert"
          data-error-category={errorCategory ?? undefined}
        >
          {error}
        </div>
      )}
      {query && (
        <div className="run-summary" role="status">
          <span className="status-light is-complete" aria-hidden="true" />
          <strong title={query.runId}>{runDisplayName(query, t)}</strong>
          <span>{formats.duration(query.durationMs)}</span>
          <span>{t("query.resultRowsRetained", {
            captured: formats.number(query.coverage.retainedRows),
            total: formats.number(query.totalRows),
          })}</span>
          <span>{t("query.batchObservations", {
            captured: formats.number(query.batches.length),
            total: formats.number(query.totalBatches),
          })}</span>
        </div>
      )}
    </Panel>
  );
}
