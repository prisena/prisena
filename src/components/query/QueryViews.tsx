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
}: {
  sessionId: string;
  query: QueryResult | null;
  sql: string;
  /** True only while this editor's SQL is executing. */
  running: boolean;
  /** Disabled by work outside this editor, without claiming this query runs. */
  disabled?: boolean;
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
          title={unavailableReason ?? undefined}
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
        <span className="query-source-binding__arrow" aria-hidden="true">→</span>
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

export function ResultTable({
  query,
  height = TABLE_HEIGHT.runResult,
}: {
  query: QueryResult | null;
  height?: ViewportHeight;
}) {
  const { formats, t } = useI18n();
  if (!query) {
    return (
      <UnavailablePanel
        title={t("results.title")}
        message={t("results.unavailableMessage")}
        surface="data"
      />
    );
  }
  return (
    <Panel
      title={t("results.title")}
      subtitle={t("results.captureSummary", { captured: formats.number(query.rows.length), total: formats.number(query.totalRows) })}
      flush
      surface="data"
      className={height === "fill" ? "adaptive-data-panel" : ""}
      actions={<Tag tone="accent">{t("results.boundedPreview")}</Tag>}
    >
      <ResultGrid query={query} height={height} />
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

export function ArrowPanel({
  query,
  height = TABLE_HEIGHT.arrowBatches,
}: {
  query: QueryResult | null;
  height?: ViewportHeight;
}) {
  const { formats, t } = useI18n();
  if (!query) {
    return (
      <UnavailablePanel
        title={t("arrow.unavailableTitle")}
        message={t("arrow.unavailableMessage")}
        surface="metadata"
      />
    );
  }
  const column = evidenceColumns(formats);
  const columns: VirtualColumn<ArrowBatchSummary>[] = [
    { key: "id", label: t("arrow.batch"), width: "150px", minWidth: 110, maxWidth: 280, grow: 2, sortValue: (batch) => batch.id, render: (batch) => <code>{batch.id}</code> },
    column.number({ key: "partition", label: t("arrow.partition"), width: "88px", minWidth: 72, maxWidth: 130, value: (batch) => batch.partition }),
    column.number({ key: "sequence", label: t("arrow.sequence"), width: "64px", minWidth: 56, maxWidth: 110, value: (batch) => batch.sequence }),
    column.number({ key: "rows", label: t("arrow.rows"), width: "96px", minWidth: 74, maxWidth: 150, value: (batch) => batch.rows }),
    column.number({ key: "columns", label: t("arrow.columns"), width: "96px", minWidth: 80, maxWidth: 160, value: (batch) => batch.columns }),
    column.bytes({ key: "span", label: t("arrow.logicalSpan"), width: "118px", minWidth: 92, maxWidth: 180, value: (batch) => batch.logicalBytes }),
    column.bytes({ key: "allocation", label: t("arrow.knownAllocation"), width: "138px", minWidth: 104, maxWidth: 210, value: (batch) => batch.allocationBytes }),
    column.number({ key: "nulls", label: t("arrow.physicalNulls"), width: "116px", minWidth: 92, maxWidth: 180, value: (batch) => batch.nullCount }),
    { key: "schema", label: t("arrow.schemaFingerprint"), width: "166px", minWidth: 120, maxWidth: 260, grow: 1, sortValue: (batch) => batch.schemaFingerprint, render: (batch) => <code>{batch.schemaFingerprint}</code> },
    { key: "layout", label: t("arrow.layoutSignature"), width: "154px", minWidth: 120, maxWidth: 260, sortValue: (batch) => batch.layoutSignature, render: (batch) => <code>{batch.layoutSignature}</code> },
  ];
  return (
    <Panel
      title={t("arrow.observationsTitle")}
      subtitle={t("arrow.subtitle")}
      flush
      surface="metadata"
      className={height === "fill" ? "adaptive-data-panel" : ""}
      actions={<Tag tone="accent">{t("arrow.boundedCapture", {
        captured: formats.number(query.batches.length),
        total: formats.number(query.totalBatches),
      })}</Tag>}
    >
      <VirtualTable
        ariaLabel={t("arrow.ariaLabel")}
        columns={columns}
        rows={query.batches}
        rowKey={(batch) => batch.id}
        height={height}
        emptyLabel={t("arrow.empty")}
      />
    </Panel>
  );
}

/**
 * Stands in for a panel whose reading does not exist yet, on the surface that
 * panel will occupy — the placeholder is labelled as the same kind of evidence
 * so the surface does not change identity once a run fills it.
 */
function UnavailablePanel({
  title,
  message,
  surface,
}: {
  title: string;
  message: string;
  surface: "metadata" | "data";
}) {
  return (
    <Panel title={title} surface={surface}>
      <div className="unavailable-panel" role="status">
        <span aria-hidden="true">∅</span>
        <p>{message}</p>
      </div>
    </Panel>
  );
}
