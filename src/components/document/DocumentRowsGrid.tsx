import { useMemo, type ReactNode } from "react";
import { useI18n } from "../../i18n";
import type { DocumentBreadcrumb, DocumentRowsAnnotation, DocumentRowsWindow } from "../../types";
import { WorkbenchIcon, type WorkbenchIconName } from "../primitives/WorkbenchIcon";
import { ArrowGrid } from "../table/ArrowGrid";
import type { ViewportHeight, VirtualColumn, VirtualColumnTone } from "../table/VirtualTable";
import { boundIcon, crumbVisual, iconLevel } from "./documentIcons";

/**
 * The tone of an annotation column: the level its values count in. A Page
 * row offset (`range`) is a position inside a Page, so it takes the Page's
 * tone, as the structural Preview columns did.
 */
function annotationTone(icon: WorkbenchIconName | null): VirtualColumnTone | undefined {
  if (icon === "range") return "page";
  switch (iconLevel(icon)) {
    case "rowGroup": return "row-group";
    case "columnChunk": return "column-chunk";
    case "page": return "page";
    default: return undefined;
  }
}

/** An annotation column's header: its level's icon before its label, when it names one. */
function annotationLabel(annotation: DocumentRowsAnnotation, icon: WorkbenchIconName | null): ReactNode {
  if (icon === null) return annotation.label;
  return (
    <span className="preview-structural-column-label">
      <WorkbenchIcon name={icon} />
      <span>{annotation.label}</span>
    </span>
  );
}

/**
 * One `rows` window in the one Arrow grid, inline on a page or in the
 * Preview Tool. The plugin's per-row annotations lead the data as metadata
 * columns under their own labels, each headed by the icon and toned in the
 * level its values count in, and an unproven value stays absent: a position
 * is never relabelled as a logical row.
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
      ? window.annotations.map((annotation): VirtualColumn<number> => {
        const icon = boundIcon(annotation.icon);
        const tone = annotationTone(icon);
        return {
          key: `annotation:${annotation.id}`,
          label: annotationLabel(annotation, icon),
          ...(tone === undefined ? {} : { tone }),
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
        };
      })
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

/**
 * What a rows window is rows of, as a trail of the levels it was read from:
 * the source first, under the target's own icon, then each segment the
 * plugin names under its level's icon and in its level's tone, chevrons
 * between them. A segment names its level, never a route: the trail says
 * where the rows come from, the crumbs above the page say where it sits.
 */
export function DocumentScopeTrail({ sourceName, sourceIcon, scope, label }: {
  sourceName: string;
  sourceIcon: WorkbenchIconName;
  scope: readonly DocumentBreadcrumb[];
  label: string;
}) {
  const segments = [
    { key: "source", label: sourceName, icon: sourceIcon, tone: "file" as const },
    ...scope.map((segment, index) => {
      const visual = crumbVisual(segment.icon);
      return { key: `${index}:${segment.label}`, label: segment.label, icon: visual.icon, tone: visual.tone };
    }),
  ];
  return (
    <div className="preview-scope-trail" aria-label={label}>
      <ol className="preview-scope-trail__list">
        {segments.map((segment, index) => (
          <li key={segment.key} className="preview-scope-trail__part" data-scope-depth={index}>
            {index > 0 && <WorkbenchIcon name="chevron" />}
            <span className={`preview-scope-trail__segment is-${segment.tone}`} title={segment.label}>
              <WorkbenchIcon name={segment.icon} />
              <span>{segment.label}</span>
            </span>
          </li>
        ))}
      </ol>
    </div>
  );
}
