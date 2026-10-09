import { PerformanceProfiler } from "../../performance/PerformanceProfiler";
import { useMemo, useState, type ReactNode } from "react";
import type { Table } from "apache-arrow";
import { useI18n } from "../../i18n";
import type { ResultColumn } from "../../types";
import { arrowColumnReaders, type ArrowColumnReader } from "./arrowCells";
import { TABLE_HEIGHT } from "./tableGeometry";
import { VirtualTable, type ViewportHeight, type VirtualColumn } from "./VirtualTable";
import { DocumentValueView } from "../document/documentValues";
import { pluginGridRenderKey, pluginRenderPerformance } from "../../api/pluginRenderPerformance";

/** The display bound of one cell when the payload states none. */
export const DEFAULT_CELL_CHARACTER_LIMIT = 4_096;

export interface ArrowGridProps {
  /** Rows as delivered: an Arrow table, possibly from another realm. */
  table: Table;
  /**
   * The engine's column labels and families, in schema order. The Arrow
   * schema stays authoritative for names and values; these only label them.
   */
  columns?: readonly ResultColumn[];
  ariaLabel: string;
  height?: ViewportHeight;
  scrollTop?: number;
  onScrollTopChange?(scrollTop: number): void;
  /** Rendered characters per cell; the payload header states the bound that applied. */
  cellCharacterLimit?: number;
  /** Structural columns laid out before the data, keyed by row index. */
  leadingColumns?: readonly VirtualColumn<number>[];
  rowKey?(row: number): string | number;
  emptyLabel?: string;
  windowControls?: ReactNode;
  /** Diagnostic correlation only; neither value changes the delivered rows. */
  gridRenderKey?: string;
  performanceKind?: "runResult" | "preview" | "document";
}

/**
 * The one grid for tabular results (ADR-0155): a Query Run's rows and a
 * Preview window both render here, straight from their Arrow table. Rows are
 * virtualized, columns come from the Arrow schema, values render through the
 * locale formatters without being rewritten, and the grid is keyboard
 * navigable (arrows, Page Up/Down, Home/End) with sortable headers.
 */
export function ArrowGrid({
  table,
  columns,
  ariaLabel,
  height = TABLE_HEIGHT.runResult,
  scrollTop,
  onScrollTopChange,
  cellCharacterLimit = DEFAULT_CELL_CHARACTER_LIMIT,
  leadingColumns = [],
  rowKey,
  emptyLabel,
  windowControls,
  gridRenderKey,
  performanceKind = "runResult",
}: ArrowGridProps) {
  const { formats } = useI18n();
  const [selected, setSelected] = useState<number | null>(null);
  const readers = useMemo(() => arrowColumnReaders(table, formats), [table, formats]);
  const rows = useMemo(() => Array.from({ length: table.numRows }, (_, row) => row), [table]);
  const limit = Math.max(1, cellCharacterLimit);
  const dataColumns = useMemo((): VirtualColumn<number>[] => readers.map((reader, index) => {
    const label = columns?.[index];
    return {
      key: `${index}-${reader.name}`,
      label: (
        <span className="result-header">
          <span>{reader.name}</span>
          {label
            ? <DocumentValueView value={{ kind: "type", value: label.type, family: label.typeFamily, layer: "logical" }} />
            : <small>{String(reader.type)}</small>}
        </span>
      ),
      width: index === 0 ? "160px" : "190px",
      minWidth: 96,
      maxWidth: index === 0 ? (readers.length === 1 ? 1600 : 360) : 320,
      grow: index === 0 ? 1 : undefined,
      align: reader.numeric ? "end" : undefined,
      sortValue: (row) => reader.sortValue(row),
      accessibilityLabel: reader.name,
      render: (row) => <ArrowCellValue reader={reader} row={row} limit={limit} />,
    };
  }), [columns, limit, readers]);
  const allColumns = useMemo(
    () => [...leadingColumns, ...dataColumns],
    [dataColumns, leadingColumns],
  );
  const candidateRenderKey = gridRenderKey ?? pluginGridRenderKey(table);
  const visibleRowsProbe = useMemo(() => candidateRenderKey === undefined ? undefined : {
    pending: () => pluginRenderPerformance.hasPendingGrid(candidateRenderKey),
    committed: () => pluginRenderPerformance.committed(candidateRenderKey, "grid"),
  }, [candidateRenderKey]);
  return (
    <PerformanceProfiler region="ResultGrid"><VirtualTable<number>
      ariaLabel={ariaLabel}
      columns={allColumns}
      rows={rows}
      rowKey={(row) => rowKey?.(row) ?? row}
      height={height}
      scrollTop={scrollTop}
      onScrollTopChange={onScrollTopChange}
      selectedKey={selected === null ? null : rowKey?.(selected) ?? selected}
      onSelect={(row) => setSelected(row)}
      emptyLabel={emptyLabel}
      windowControls={windowControls}
      performanceKind={performanceKind}
      visibleRowsProbe={visibleRowsProbe}
    /></PerformanceProfiler>
  );
}

function ArrowCellValue({ reader, row, limit }: {
  reader: ArrowColumnReader;
  row: number;
  limit: number;
}) {
  const { formats, t } = useI18n();
  if (reader.isNull(row)) return <span className="null-value">{t("common.nullValue")}</span>;
  const cell = reader.text(row, limit);
  // One line a cell (ADR-0175): a value wider than its column ends in an
  // ellipsis, its whole text its tooltip and what a selection copies.
  if (!cell.truncated) return <span className="arrow-cell" title={cell.text}>{cell.text}</span>;
  return (
    <span
      className="arrow-cell is-truncated"
      title={t("results.cellShownTo", { limit: formats.number(limit) })}
    >
      {cell.text}…
    </span>
  );
}
