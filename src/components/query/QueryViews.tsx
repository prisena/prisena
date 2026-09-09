import { useI18n } from "../../i18n";
import type {
  ArrowBatchSummary,
  InspectorErrorCategory,
  QueryResult,
} from "../../types";
import { Panel } from "../primitives/Panel";
import { EvidenceCellValue } from "../table/EvidenceCellValue";
import { DataActionButton } from "../primitives/DataActionButton";
import { Tag } from "../primitives/Tag";
import { SqlEditor } from "../sql-editor/SqlEditor";
import { evidenceColumns } from "../table/columns";
import { TABLE_HEIGHT } from "../table/tableGeometry";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import {
  VirtualTable,
  type ViewportHeight,
  type VirtualColumn,
} from "../table/VirtualTable";

export function QueryEditor({
  sessionId,
  query,
  sql,
  running,
  disabled = false,
  sourceName,
  completionFields,
  onSqlChange,
  onRun,
  compact = false,
  error = null,
  errorCategory = null,
  unavailableReason = null,
  blockedReason = null,
}: {
  sessionId: string;
  query: QueryResult | null;
  sql: string;
  /** True only while this editor's SQL is executing. */
  running: boolean;
  /** Disabled by work outside this editor, without claiming this query runs. */
  disabled?: boolean;
  /**
   * Why work outside this editor is holding the Run button, when something is.
   *
   * Distinct from `unavailableReason`, which says this target cannot be
   * queried at all: this one always clears on its own. Without it the button
   * simply went dead — the one state a reader cannot wait out is the one they
   * are given no reason for.
   */
  blockedReason?: string | null;
  sourceName?: string;
  /** Column paths this target's query surface exposes, for completion. */
  completionFields: readonly string[];
  onSqlChange(sql: string): void;
  onRun(sql: string): Promise<void>;
  compact?: boolean;
  error?: string | null;
  errorCategory?: InspectorErrorCategory | null;
  /**
   * Why this target cannot be read at all. It is a property of what was
   * opened, known before any SQL is written, so it disables the run control
   * instead of waiting to fail one query.
   */
  unavailableReason?: string | null;
}) {
  const { formats, t } = useI18n();
  const sourceLabel = sourceName?.trim() || t("query.currentFile");
  return (
    <Panel
      title={t("query.title")}
      subtitle={t("query.subtitle")}
      className="query-editor-panel"
      presentation="editorSection"
      actions={
        <DataActionButton
          kind="run"
          busy={running}
          disabled={disabled || !sql.trim() || Boolean(unavailableReason)}
          title={unavailableReason ?? blockedReason ?? undefined}
          onInvoke={() => void onRun(sql)}
        />
      }
    >
      <div
        className="query-source-binding"
        role="note"
        aria-label={t("query.bindingAria", { sourceName: sourceLabel })}
      >
        <span className="query-source-binding__label">{t("query.tableBinding")}</span>
        <code>data</code>
        <span className="query-source-binding__arrow" aria-hidden="true"><WorkbenchIcon name="flow" /></span>
        <span className="query-source-binding__target">
          <strong title={sourceLabel}>{sourceLabel}</strong>
          <small>{t("query.currentFileRevision")}</small>
        </span>
      </div>
      {unavailableReason && (
        <div className="query-error" role="note">{unavailableReason}</div>
      )}
      <SqlEditor
        documentId={sessionId}
        ariaLabel={t("query.ariaLabel")}
        compact={compact}
        value={sql}
        completionFields={completionFields}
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
      {query && (
        <div className="run-summary" role="status">
          <span className="status-light is-complete" aria-hidden="true" />
          <strong>{query.runId}</strong>
          <span>{formats.duration(query.durationMs)}</span>
          <span>{t("query.resultRowsRetained", {
            captured: formats.number(query.rows.length),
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

/** The bounded data grid without route-level Panel chrome. */
export function ResultGrid({
  query,
  height = TABLE_HEIGHT.runResult,
  scrollTop,
  onScrollTopChange,
}: {
  query: QueryResult;
  height?: ViewportHeight;
  scrollTop?: number;
  onScrollTopChange?(scrollTop: number): void;
}) {
  const { formats, t } = useI18n();
  const columns: VirtualColumn<Array<string | number | boolean | null>>[] = query.columns.map((column, columnIndex) => ({
    key: `${columnIndex}-${column.name}`,
    label: <span className="result-header"><span>{column.name}</span><small>{column.type}</small></span>,
    width: columnIndex === 0 ? "160px" : "190px",
    minWidth: 96,
    maxWidth: columnIndex === 0
      ? query.columns.length === 1 ? 1600 : 360
      : 320,
    grow: columnIndex === 0 ? 1 : undefined,
    sortValue: (row) => row[columnIndex],
    accessibilityLabel: column.name,
    render: (row) => (
      <EvidenceCellValue value={row[columnIndex]} formatNumber={formats.number} />
    ),
  }));
  return (
    <VirtualTable
      ariaLabel={t("results.ariaLabel")}
      columns={columns}
      rows={query.rows}
      rowKey={(_, index) => index}
      height={height}
      scrollTop={scrollTop}
      onScrollTopChange={onScrollTopChange}
    />
  );
}


