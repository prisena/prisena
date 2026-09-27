import { useMemo, type ReactNode } from "react";
import { useI18n } from "../../i18n";
import type { DocumentRowsWindow } from "../../types";
import { ArrowGrid } from "../table/ArrowGrid";
import type { ViewportHeight, VirtualColumn } from "../table/VirtualTable";

/**
 * One `rows` window in the one Arrow grid, inline on a page or in the
 * Preview Tool. The plugin's per-row annotations lead the data as metadata
 * columns under their own labels, and an unproven value stays absent: a
 * position is never relabelled as a logical row.
 */
export function DocumentRowsGrid({
  window,
  ariaLabel,
  height,
  showAnnotations = true,
  windowControls,
}: {
  window: DocumentRowsWindow;
  ariaLabel: string;
  height: ViewportHeight;
  showAnnotations?: boolean;
  windowControls?: ReactNode;
}) {
  const { t, formats } = useI18n();
  const leadingColumns = useMemo((): VirtualColumn<number>[] => (
    showAnnotations
      ? window.annotations.map((annotation) => ({
          key: `annotation:${annotation.id}`,
          label: annotation.label,
          width: "132px",
          minWidth: 72,
          maxWidth: 240,
          align: "end",
          sortValue: (row: number) => annotation.values[row] ?? null,
          accessibilityLabel: annotation.label,
          render: (row: number) => {
            const value = annotation.values[row];
            return value === null || value === undefined
              ? <span className="document-cell is-absent">{t("document.annotationAbsent")}</span>
              : <span className="document-cell is-number">{formats.number(value)}</span>;
          },
        }))
      : []
  ), [formats, showAnnotations, t, window.annotations]);
  return (
    <ArrowGrid
      ariaLabel={ariaLabel}
      table={window.table}
      columns={window.columns}
      cellCharacterLimit={window.cellCharacterLimit}
      leadingColumns={leadingColumns}
      rowKey={(row) => window.offset + row}
      height={height}
      emptyLabel={t("document.rowsEmpty")}
      windowControls={windowControls}
    />
  );
}

/** What bounded one window, and what the plugin says about its rows, in words. */
export function documentRowsNotes(
  window: DocumentRowsWindow,
  t: ReturnType<typeof useI18n>["t"],
  formatNumber: (value: number) => string,
): readonly string[] {
  return [
    ...window.notes,
    ...(window.capturedColumns < window.totalColumns
      ? [t("document.rowsColumnsCut", {
          captured: formatNumber(window.capturedColumns),
          total: formatNumber(window.totalColumns),
        })]
      : []),
    ...(window.byteLimited ? [t("document.rowsByteLimited")] : []),
    ...(window.truncatedCells > 0
      ? [t("document.rowsCellsCut", {
          count: formatNumber(window.truncatedCells),
          limit: formatNumber(window.cellCharacterLimit),
        })]
      : []),
    ...(window.evidenceOrigin === "browserMock" ? [t("document.rowsBrowserMock")] : []),
    ...window.warnings,
  ];
}

export function DocumentRowsNotes({ window }: { window: DocumentRowsWindow }) {
  const { t, formats } = useI18n();
  const notes = documentRowsNotes(window, t, formats.number);
  if (notes.length === 0) return null;
  return (
    <ul className="document-rows__notes">
      {notes.map((note, index) => <li key={index}>{note}</li>)}
    </ul>
  );
}
