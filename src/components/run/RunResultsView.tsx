import { useI18n } from "../../i18n";
import type {
  ArrowBatchSummary,
  QueryRun,
  RunResultsPart,
} from "../../types";
import { ArrowGrid } from "../table/ArrowGrid";
import { evidenceColumns } from "../table/columns";
import { VirtualTable, type VirtualColumn } from "../table/VirtualTable";
import { RunViewToolbar, RunViewToggle } from "./RunViewToolbar";

type Translate = ReturnType<typeof useI18n>["t"];
type Formats = ReturnType<typeof useI18n>["formats"];

/**
 * A Run page's Results view (ADR-0182 decision 2): its retained rows, or the
 * batch summaries it retained (the former Arrow page), one at a time. The
 * rows read from the Run's own Arrow table, the batches state their total,
 * and where no summaries were retained Batches is unavailable and says why.
 * The bounds that held the Results back are the Run's Properties.
 */
export function RunResultsView({
  run,
  part,
  scrollTop,
  onScrollTopChange,
  onSelectPart,
}: {
  /** The Run's delivered Results. */
  run: QueryRun;
  part: RunResultsPart;
  scrollTop?: number;
  onScrollTopChange?(part: RunResultsPart, top: number): void;
  onSelectPart(part: RunResultsPart): void;
}) {
  const { formats, t } = useI18n();
  const captured = run.batches.length;
  const batchesReason = captured > 0 ? null
    : run.totalBatches === 0 ? t("run.batchesNoneProduced")
      : run.totalBatches === 1 ? t("run.batchesNotRetainedOne")
        : t("run.batchesNotRetained", { total: formats.number(run.totalBatches) });
  const coverage = part === "rows"
    ? batchesReason === null ? rowsCoverage(run, formats, t)
      : `${rowsCoverage(run, formats, t)} · ${batchesReason}`
    : batchesCoverage(run, formats, t);
  return (
    <div className="run-view run-results-view">
      <RunViewToolbar>
        <RunViewToggle
          label={t("run.resultsPartAria")}
          value={part}
          options={[
            { id: "rows", label: t("run.partRows") },
            { id: "batches", label: t("run.partBatches"), unavailable: batchesReason },
          ]}
          onSelect={onSelectPart}
        />
        {/* The coverage line: what this second view holds of the Run's whole
          * result. Where Batches is unavailable, Rows says why, once. A narrow
          * view ellipsizes it, and its hover keeps it whole. */}
        <span className="run-view__coverage" title={coverage}>{coverage}</span>
      </RunViewToolbar>
      {part === "rows" ? (
        <div className="run-view__surface">
          <ArrowGrid
            key={run.runId}
            ariaLabel={t("results.ariaLabel")}
            table={run.table}
            gridRenderKey={run.runId}
            performanceKind="runResult"
            columns={run.columns}
            cellCharacterLimit={run.coverage.cellCharacterLimit}
            height="fill"
            scrollTop={scrollTop}
            onScrollTopChange={(top) => onScrollTopChange?.("rows", top)}
          />
        </div>
      ) : batchesReason !== null ? (
        <div className="run-view__surface run-view__surface--empty" role="status">
          <p>{batchesReason}</p>
        </div>
      ) : (
        <div className="run-view__surface">
          {/* A Run holds every batch summary it captured; there is no second
            * window to fetch, so the whole list scrolls in one virtual table
            * and the coverage line says how many of the total it holds. */}
          <VirtualTable
            ariaLabel={t("arrow.ariaLabel")}
            columns={batchColumns(formats, t)}
            rows={run.batches}
            rowKey={(batch) => batch.id}
            emptyLabel={t("arrow.empty")}
            height="fill"
            scrollTop={scrollTop}
            onScrollTopChange={(top) => onScrollTopChange?.("batches", top)}
          />
        </div>
      )}
    </div>
  );
}

/** The rows the view holds of the Run's whole result, and its columns. */
function rowsCoverage(run: QueryRun, formats: Formats, t: Translate): string {
  const columns = formats.number(run.columns.length);
  return run.coverage.retainedRows < run.totalRows
    ? t("run.rowsCoverageShort", {
        retained: formats.number(run.coverage.retainedRows),
        total: formats.number(run.totalRows),
        columns,
      })
    : t("run.rowsCoverage", { total: formats.number(run.totalRows), columns });
}

/** The batch total, and how many summaries of it the Run retained. */
function batchesCoverage(run: QueryRun, formats: Formats, t: Translate): string {
  const captured = run.batches.length;
  if (captured < run.totalBatches) {
    return t("run.batchesCoverageShort", { captured: formats.number(captured), total: formats.number(run.totalBatches) });
  }
  return run.totalBatches === 1 ? t("run.batchesCoverageOne") : t("run.batchesCoverage", { total: formats.number(run.totalBatches) });
}

function batchColumns(formats: Formats, t: Translate): VirtualColumn<ArrowBatchSummary>[] {
  const column = evidenceColumns(formats);
  return [
    { key: "id", label: t("arrow.batch"), width: "150px", minWidth: 110, maxWidth: 280, grow: 2, sortValue: (batch) => batch.id, render: (batch) => <code title={batch.id}>{batch.id}</code> },
    column.number({ key: "partition", label: t("arrow.partition"), width: "100px", minWidth: 72, maxWidth: 130, value: (batch) => batch.partition }),
    column.number({ key: "sequence", label: t("arrow.sequence"), width: "72px", minWidth: 56, maxWidth: 110, value: (batch) => batch.sequence }),
    column.number({ key: "rows", label: t("arrow.rows"), width: "96px", minWidth: 74, maxWidth: 150, value: (batch) => batch.rows }),
    column.number({ key: "columns", label: t("arrow.columns"), width: "96px", minWidth: 80, maxWidth: 160, value: (batch) => batch.columns }),
    column.bytes({ key: "span", label: t("arrow.logicalSpan"), width: "118px", minWidth: 92, maxWidth: 180, value: (batch) => batch.logicalBytes }),
    column.bytes({ key: "allocation", label: t("arrow.knownAllocation"), width: "138px", minWidth: 104, maxWidth: 210, value: (batch) => batch.allocationBytes }),
    column.number({ key: "nulls", label: t("arrow.physicalNulls"), width: "116px", minWidth: 92, maxWidth: 180, value: (batch) => batch.nullCount }),
    { key: "schema", label: t("arrow.schemaFingerprint"), width: "166px", minWidth: 120, maxWidth: 260, grow: 1, sortValue: (batch) => batch.schemaFingerprint, render: (batch) => <code title={batch.schemaFingerprint}>{batch.schemaFingerprint}</code> },
    { key: "layout", label: t("arrow.layoutSignature"), width: "154px", minWidth: 120, maxWidth: 260, sortValue: (batch) => batch.layoutSignature, render: (batch) => <code title={batch.layoutSignature}>{batch.layoutSignature}</code> },
  ];
}
