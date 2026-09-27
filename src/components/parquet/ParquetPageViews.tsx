import type { MouseEvent } from "react";
import { useI18n } from "../../i18n";
import { BUILD_QUERY } from "../../buildSelection";
import {
  inspectionPreviewNextOffset,
  inspectionPreviewPreviousOffset,
} from "../../workbench/previewScope";
import type {
  InspectionPreviewState,
  ParquetInspectorActions,
  ParquetPage,
} from "../../types";
import { ArrowGrid } from "../table/ArrowGrid";
import { Pager } from "../table/Pager";
import { DrillLink } from "../primitives/DrillLink";
import { Spinner } from "../primitives/Spinner";
import {
  WorkbenchIcon,
  type WorkbenchIconName,
} from "../primitives/WorkbenchIcon";
import { evidenceColumns } from "../table/columns";
import { TABLE_HEIGHT } from "../table/tableGeometry";
import type { ViewportHeight, VirtualColumn } from "../table/VirtualTable";
import { parquetRowRangeSourceLabel } from "./ParquetDetailInspector";

/**
 * The one Preview surface, for every target kind.
 *
 * Its name and its class family carry no format, because the rows it lays out
 * are whatever the Session already fetched. Scope-specific columns are opted
 * into by the caller instead of being inferred from a format.
 */
export function DataInlinePreview({
  state,
  actions,
  height = TABLE_HEIGHT.inlinePreview,
  showRowGroupColumn = false,
  showMetadataColumns = true,
  onPageChange,
}: {
  state: InspectionPreviewState;
  actions: ParquetInspectorActions;
  height?: ViewportHeight;
  showRowGroupColumn?: boolean;
  showMetadataColumns?: boolean;
  /**
   * Supplied only by a host that has stopped declaring this window itself.
   *
   * This section states no window of its own — no title, no subtitle, no
   * coverage chip — because the metadata rail beside it always did. The rail is
   * hideable, and when it goes it takes both the reading and the control with
   * it, which is the one place the Pager's premise that every host declares its
   * own window is false. The compact form is the exception the Pager documents
   * for exactly this: a surface with no declaration and no room for marks.
   */
  onPageChange?(offset: number): void;
}) {
  const { formats, t } = useI18n();
  const column = evidenceColumns(formats);
  const data = state.data;
  const scope = state.scope;

  if (state.loading) {
    return (
      <section className="data-inline-preview data-inline-preview--tool">
        <div className="data-inline-preview__state" role="status">
          <Spinner /> <span>{t("preview.loading")}</span>
        </div>
      </section>
    );
  }

  if (state.error) {
    return (
      <section className="data-inline-preview data-inline-preview--tool">
        <div
          className="data-inline-preview__state is-error"
          role="alert"
          data-error-category="preview"
        >
          <strong>{t("preview.failed")}</strong>
          <span>{state.error}</span>
        </div>
      </section>
    );
  }

  if (!data) return null;
  if (data.kind === "unavailable") {
    return (
      <section className="data-inline-preview data-inline-preview--tool">
        <div className="data-inline-preview__state is-unavailable" role="status">
          <WorkbenchIcon name="unavailable" />
          <div>
            <strong>{t("preview.unavailable")}</strong>
            <p>{data.message}</p>
            <code>{data.code}</code>
          </div>
        </div>
        {data.warnings.length > 0 && <EvidenceWarnings warnings={data.warnings} />}
      </section>
    );
  }

  // Rows are addressed by their index in the window's Arrow table; the row's
  // structural position comes from the same index of the positions arrays.
  const positions = data.positions.kind === "parquet" ? data.positions : null;
  const position = (row: number): PreviewRowPosition => ({
    scopeOffset: data.offset + row,
    rowGroup: positions?.rowGroupOrdinals[row],
    physicalPage: positions?.pageOrdinals[row] ?? undefined,
    pageRowOffset: positions?.pageRowOffsets[row] ?? undefined,
  });
  // Both the Column Chunk and the Page scope offer this same column, so it is
  // declared once. Two copies of one column is how a tone or a width starts
  // meaning something different depending on which scope you arrived from.
  const pageRowOffsetColumn = column.number<number>({
    key: "page-row-offset",
    label: (
      <PreviewStructuralColumnLabel
        icon="range"
        label={t("preview.pageRowOffset")}
      />
    ),
    accessibilityLabel: t("preview.pageRowOffset"),
    width: "130px",
    minWidth: 106,
    maxWidth: 210,
    tone: "page",
    value: (row) => position(row).pageRowOffset,
    absent: <span className="muted" title={t("preview.pageRowOffsetNotMapped")}>—</span>,
  });
  const structuralColumns: VirtualColumn<number>[] = !positions ? [] : scope.kind === "columnChunk"
    ? [
          {
            key: "physical-page",
            label: (
              <PreviewStructuralColumnLabel
                icon="page"
                label={t("pages.physicalPage")}
              />
            ),
            width: "112px",
            minWidth: 92,
            maxWidth: 180,
            tone: "page",
            sortValue: (row) => position(row).physicalPage,
            accessibilityLabel: t("pages.physicalPage"),
            render: (row) => {
              const physicalPage = position(row).physicalPage;
              return physicalPage === undefined
                ? <span className="muted" title={t("preview.pageNotMapped")}>—</span>
                : <code>#{formats.number(physicalPage)}</code>;
            },
          },
          column.number({
            key: "column-chunk-row-offset",
            label: (
              <PreviewStructuralColumnLabel
                icon="columnChunk"
                label={t("preview.columnChunkRowOffset")}
              />
            ),
            accessibilityLabel: t("preview.columnChunkRowOffset"),
            width: "154px",
            minWidth: 118,
            maxWidth: 240,
            tone: "column-chunk",
            value: (row) => position(row).scopeOffset,
          }),
          pageRowOffsetColumn,
        ]
    : scope.kind === "page"
      ? [pageRowOffsetColumn]
      : [];
  const rowGroupColumn: VirtualColumn<number>[] = showRowGroupColumn && positions
    ? [{
        key: "row-group",
        label: <PreviewStructuralColumnLabel icon="rowGroup" label={t("preview.rowGroup")} />,
        accessibilityLabel: t("preview.rowGroup"),
        width: "124px",
        minWidth: 106,
        maxWidth: 180,
        tone: "row-group",
        sortValue: (row) => position(row).rowGroup,
        render: (row) => {
          const rowGroup = position(row).rowGroup;
          if (rowGroup === undefined) return null;
          return (
            <DrillLink
              aria-label={t("preview.openRowGroup", { rowGroup })}
              onClick={(event) => openRowGroupMetadata(event, rowGroup, actions)}
            >
              <code>#{formats.number(rowGroup)}</code>
            </DrillLink>
          );
        },
      }]
    : [];
  const leadingColumns = showMetadataColumns ? [...rowGroupColumn, ...structuralColumns] : [];
  return (
    <section className="data-inline-preview data-inline-preview--tool">
      <div className="data-inline-preview__data">
        <ArrowGrid
          ariaLabel={t("preview.ariaLabel")}
          table={data.table}
          columns={data.columns}
          cellCharacterLimit={data.cellCharacterLimit}
          leadingColumns={leadingColumns}
          rowKey={(row) => data.offset + row}
          height={height}
          emptyLabel={t("preview.empty")}
          windowControls={onPageChange && (
            <Pager
              offset={data.offset}
              limit={data.limit}
              total={data.total}
              totalIsExact={data.totalIsExact}
              itemCount={data.table.numRows}
              previousOffset={inspectionPreviewPreviousOffset(state)}
              nextOffset={inspectionPreviewNextOffset(state)}
              nextUnavailableReason={data.totalIsExact === false && inspectionPreviewNextOffset(state) === null
                ? t(BUILD_QUERY ? "preview.limitReached" : "preview.limitReachedWithoutQuery") : undefined}
              subject={t("preview.title")}
              compact
              onPageChange={onPageChange}
            />
          )}
        />
      </div>
      {data.warnings.length > 0 && <EvidenceWarnings warnings={data.warnings} />}
    </section>
  );
}

/** Where one retained Preview row sits in its scope and physical layout. */
interface PreviewRowPosition {
  readonly scopeOffset: number;
  readonly rowGroup?: number;
  readonly physicalPage?: number;
  readonly pageRowOffset?: number;
}

function PreviewStructuralColumnLabel({
  icon,
  label,
}: {
  icon: WorkbenchIconName;
  label: string;
}) {
  return (
    <span className="preview-structural-column-label">
      <WorkbenchIcon name={icon} />
      <span>{label}</span>
    </span>
  );
}

function openRowGroupMetadata(
  event: MouseEvent<HTMLButtonElement>,
  rowGroup: number,
  actions: ParquetInspectorActions,
) {
  const scrollOwner = event.currentTarget.closest<HTMLElement>(".session-page-scroll");
  openPreviewRowGroup(rowGroup, actions);
  requestAnimationFrame(() => scrollOwner?.scrollTo({ top: 0 }));
}

/** Row ownership links use the existing Session route and retire its Preview slot. */
export function openPreviewRowGroup(
  rowGroup: number,
  actions: ParquetInspectorActions,
) {
  actions.dismissPreview();
  void actions.selectRowGroup(rowGroup);
}

/**
 * One Page's logical row range, with the evidence that established it, so the
 * range and its provenance always read together.
 */
export function PageRowRange({ page }: { page: ParquetPage }) {
  const { formats, t } = useI18n();
  if (page.rowCount === 0) {
    return <span className="muted">{t("pages.zeroRows")}</span>;
  }
  if (page.firstRowIndex === undefined || page.rowCount === undefined) {
    return <span className="muted">{t("pages.notApplicable")}</span>;
  }
  return (
    <span
      className="parquet-page-row-range"
      title={parquetRowRangeSourceLabel(page.rowRangeSource, t)}
    >
      {formats.number(page.firstRowIndex)}–{formats.number(
        page.firstRowIndex + page.rowCount - 1,
      )}
    </span>
  );
}

function EvidenceWarnings({ warnings }: { warnings: string[] }) {
  const { formats, t } = useI18n();
  return (
    <details className="evidence-warnings">
      <summary>{t("preview.warnings", { count: formats.number(warnings.length) })}</summary>
      <ul>
        {warnings.map((warning, index) => (
          <li key={`${index}-${warning}`}>{warning}</li>
        ))}
      </ul>
    </details>
  );
}
