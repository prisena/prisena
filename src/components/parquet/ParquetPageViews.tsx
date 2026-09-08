import { Fragment, type MouseEvent } from "react";
import { useI18n } from "../../i18n";
import { pageWindow } from "../../shared/paging";
import { inspectionPreviewNextOffset } from "../../workbench/previewScope";
import type {
  AvroInspectorActions,
  CsvInspectorActions,
  IcebergInspectorActions,
  DeltaInspectorActions,
  HudiInspectorActions,
  InspectionPreviewState,
  OrcInspectorActions,
  ParquetInspectorActions,
  PaimonInspectorActions,
  InspectorUiState,
  ParquetPage,
  ParquetPagePage,
  InspectionRowsPreview,
} from "../../types";
import { EvidenceCellValue } from "../table/EvidenceCellValue";
import { Panel } from "../primitives/Panel";
import { Pager } from "../table/Pager";
import { DrillLink } from "../primitives/DrillLink";
import { Spinner } from "../primitives/Spinner";
import {
  WorkbenchIcon,
  type WorkbenchIconName,
} from "../primitives/WorkbenchIcon";
import { evidenceColumns } from "../table/columns";
import { TABLE_HEIGHT } from "../table/tableGeometry";
import { StorageEncodingTag } from "../primitives/StorageSemantics";
import {
  VirtualTable,
  type ViewportHeight,
  type VirtualColumn,
} from "../table/VirtualTable";
import {
  parquetPageKindLabel,
  parquetRowRangeSourceLabel,
} from "./ParquetDetailInspector";
import { ParquetPageKindBadge } from "./ParquetPageKindBadge";

export function ParquetPageTable({
  page,
  selectedOrdinal,
  ui,
  actions,
  height = TABLE_HEIGHT.parquetPages,
  scrollTop,
  onScrollTopChange,
}: {
  page: ParquetPagePage | undefined;
  selectedOrdinal?: number | null;
  ui: InspectorUiState;
  actions: ParquetInspectorActions | PaimonInspectorActions | IcebergInspectorActions | DeltaInspectorActions | HudiInspectorActions;
  height?: ViewportHeight;
  scrollTop?: number;
  onScrollTopChange?(scrollTop: number): void;
}) {
  const { formats, t } = useI18n();
  const column = evidenceColumns(formats);
  const items = page?.items ?? [];
  const window = page
    ? pageWindow({
        offset: page.offset,
        limit: page.limit,
        total: page.total,
        itemCount: page.items.length,
      })
    : null;
  const columns: VirtualColumn<ParquetPage>[] = [
    {
      key: "ordinal",
      label: t("pages.physicalPage"),
      width: "118px",
      minWidth: 96,
      maxWidth: 180,
      sortValue: (item) => item.ordinal,
      render: (item) => (
        <DrillLink
          aria-label={t("pages.openPage", { ordinal: item.ordinal })}
          onClick={(event) => {
            event.stopPropagation();
            actions.selectParquetPage(item);
          }}
        >
          <code>#{item.ordinal}</code>
        </DrillLink>
      ),
    },
    {
      key: "kind",
      label: t("pages.kind"),
      width: "150px",
      minWidth: 112,
      maxWidth: 220,
      grow: 1,
      sortValue: (item) => item.kind,
      render: (item) => <ParquetPageKindBadge kind={item.kind} />,
    },
    column.number({
      key: "dataOrdinal",
      label: t("pages.dataPageOrdinal"),
      width: "112px",
      minWidth: 96,
      maxWidth: 180,
      value: (item) => item.dataPageOrdinal,
    }),
    {
      key: "encoding",
      label: t("pages.encoding"),
      width: "132px",
      minWidth: 100,
      maxWidth: 220,
      sortValue: (item) => item.encoding,
      render: (item) => item.encoding
        ? <StorageEncodingTag encoding={item.encoding} />
        : "—",
    },
    {
      key: "rowRange",
      label: t("pages.logicalRows"),
      width: "160px",
      minWidth: 124,
      maxWidth: 280,
      grow: 2,
      sortValue: (item) => item.firstRowIndex,
      render: (item) => <PageRowRange page={item} />,
    },
    column.number({
      key: "values",
      label: t("pages.values"),
      width: "96px",
      minWidth: 76,
      maxWidth: 160,
      value: (item) => item.numValues,
    }),
    column.bytes({
      key: "compressed",
      label: t("pages.compressedBytes"),
      width: "116px",
      minWidth: 94,
      maxWidth: 180,
      value: (item) => item.compressedBytes,
    }),
    column.bytes({
      key: "uncompressed",
      label: t("pages.uncompressedBytes"),
      width: "124px",
      minWidth: 100,
      maxWidth: 190,
      value: (item) => item.uncompressedBytes,
    }),
    column.bytes({
      key: "header",
      label: t("pages.headerBytes"),
      width: "104px",
      minWidth: 84,
      maxWidth: 170,
      value: (item) => item.headerBytes,
    }),
    column.bytes({
      key: "offset",
      label: t("pages.fileOffset"),
      width: "118px",
      minWidth: 92,
      maxWidth: 180,
      value: (item) => item.offset,
    }),
  ];

  return (
    <Panel
      title={t("pages.title")}
      subtitle={page
        ? t("pages.pageRange", {
            first: formats.number(window?.first ?? 0),
            last: formats.number(window?.last ?? 0),
            total: formats.number(page.total),
          })
        : t("pages.reading")}
      flush
      surface="metadata"
      className={height === "fill" ? "adaptive-data-panel" : ""}
      actions={ui.busy === "pages"
        ? <span className="loading-label" role="status"><Spinner /> {t("pages.reading")}</span>
        : undefined}
    >
      <VirtualTable
        ariaLabel={t("pages.ariaLabel", {
          rowGroup: page?.rowGroup ?? "…",
          column: page?.column ?? "…",
        })}
        columns={columns}
        rows={items}
        rowKey={(item) => `${item.rowGroup}-${item.column}-${item.ordinal}`}
        selectedKey={page && selectedOrdinal !== null && selectedOrdinal !== undefined
          ? `${page.rowGroup}-${page.column}-${selectedOrdinal}`
          : null}
        onSelect={actions.selectParquetPage}
        scrollTop={scrollTop}
        onScrollTopChange={onScrollTopChange}
        height={height}
        emptyLabel={ui.busy === "pages" ? t("pages.reading") : t("pages.empty")}
        windowControls={page && (
          <Pager
            offset={page.offset}
            limit={page.limit}
            total={page.total}
            itemCount={page.items.length}
            disabled={ui.busy === "pages"}
            subject={t("pages.title")}
            onPageChange={(offset) => void actions.loadParquetPagePage(
              page.rowGroup,
              page.column,
              offset,
            )}
          />
        )}
      />
      {page && page.warnings.length > 0 && (
        <EvidenceWarnings warnings={page.warnings} />
      )}
    </Panel>
  );
}

/**
 * The one Preview surface, for every target kind.
 *
 * It reads rows a Parquet, Paimon, ORC, Avro or CSV Session already fetched, so
 * its name and its class family carry no format: a `parquet-` prefix on the
 * grid that lays out a CSV preview claimed an ownership that never existed, and
 * the prefix was load-bearing CSS rather than namespacing. Scope-specific
 * columns are opted into by the caller instead of being inferred from a format.
 */
const PHYSICAL_ROWS_NOTICE_DISMISS_ID = "physical-rows-notice-dismiss";
const PHYSICAL_ROWS_NOTICE_RESTORE_ID = "physical-rows-notice-restore";
const LOGICAL_ROWS_NOTICE_DISMISS_ID = "logical-rows-notice-dismiss";
const LOGICAL_ROWS_NOTICE_RESTORE_ID = "logical-rows-notice-restore";

/**
 * The notice and its collapsed label swap in one commit, so the control that
 * replaces the clicked one is found by id on the next frame — the same hand-off
 * the metadata rail's own hide/restore pair makes.
 */
function focusRowsNoticeControl(id: string) {
  requestAnimationFrame(() => document.getElementById(id)?.focus());
}

export function DataInlinePreview({
  state,
  actions,
  height = TABLE_HEIGHT.inlinePreview,
  showRowGroupColumn = false,
  showMetadataColumns = true,
  physicalRowsNoticeDismissed = false,
  onTogglePhysicalRowsNotice,
  logicalRowsNoticeDismissed = false,
  onToggleLogicalRowsNotice,
  onPageChange,
}: {
  state: InspectionPreviewState;
  actions: ParquetInspectorActions | PaimonInspectorActions | IcebergInspectorActions | DeltaInspectorActions | HudiInspectorActions | OrcInspectorActions | AvroInspectorActions | CsvInspectorActions;
  height?: ViewportHeight;
  showRowGroupColumn?: boolean;
  showMetadataColumns?: boolean;
  /**
   * Collapses the Physical File Rows explainer to its bare label.
   *
   * ADR-0025 makes the *label* unavoidable, not the paragraph beside it — the
   * danger it guards against is a reader taking pre-merge rows for the table's
   * rows, and the noun is what prevents that. So dismissing takes the prose and
   * leaves the name, still clickable to bring the prose back. Only a host that
   * can toggle it back may pass this, so the collapsed label is never a dead
   * end.
   */
  physicalRowsNoticeDismissed?: boolean;
  onTogglePhysicalRowsNotice?(): void;
  /** Logical and physical explanations have independent presentation preferences. */
  logicalRowsNoticeDismissed?: boolean;
  onToggleLogicalRowsNotice?(): void;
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

  const rows: PreviewTableRow[] = data.rows.map((values, sourceIndex) => ({
    values,
    scopeOffset: data.offset + sourceIndex,
    rowGroup: data.rowGroupOrdinals[sourceIndex],
    physicalPage: data.pageOrdinals[sourceIndex] ?? undefined,
    pageRowOffset: data.pageRowOffsets[sourceIndex] ?? undefined,
  }));
  const dataColumns: VirtualColumn<PreviewTableRow>[] =
    data.columns.map((column, columnIndex) => ({
      key: `${columnIndex}-${column.name}`,
      label: (
        <span className="result-header">
          <span>{column.name}</span>
          <small>{column.type}</small>
        </span>
      ),
      width: columnIndex === 0 ? "170px" : "190px",
      minWidth: 96,
      maxWidth: columnIndex === 0
        ? data.columns.length === 1 ? 1600 : 360
        : 320,
      grow: columnIndex === 0 ? 1 : undefined,
      sortValue: (row) => row.values[columnIndex],
      accessibilityLabel: column.name,
      render: (row) => (
        <EvidenceCellValue
          value={row.values[columnIndex]}
          formatNumber={formats.number}
        />
      ),
    }));
  // Both the Column Chunk and the Page scope offer this same column, so it is
  // declared once. Two copies of one column is how a tone or a width starts
  // meaning something different depending on which scope you arrived from.
  const pageRowOffsetColumn = column.number<PreviewTableRow>({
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
    value: (row) => row.pageRowOffset,
    absent: <span className="muted" title={t("preview.pageRowOffsetNotMapped")}>—</span>,
  });
  const structuralColumns: VirtualColumn<PreviewTableRow>[] = scope.kind === "columnChunk"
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
            sortValue: (row) => row.physicalPage,
            accessibilityLabel: t("pages.physicalPage"),
            render: (row) => row.physicalPage === undefined
              ? (
                  <span className="muted" title={t("preview.pageNotMapped")}>—</span>
                )
              : <code>#{formats.number(row.physicalPage)}</code>,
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
            value: (row) => row.scopeOffset,
          }),
          pageRowOffsetColumn,
        ]
    : scope.kind === "page"
      ? [pageRowOffsetColumn]
      : [];
  const rowGroupColumn: VirtualColumn<PreviewTableRow>[] = showRowGroupColumn
    ? [{
        key: "row-group",
        label: <PreviewStructuralColumnLabel icon="rowGroup" label={t("preview.rowGroup")} />,
        accessibilityLabel: t("preview.rowGroup"),
        width: "124px",
        minWidth: 106,
        maxWidth: 180,
        tone: "row-group",
        sortValue: (row) => row.rowGroup,
        render: (row) => {
          const rowGroup = row.rowGroup;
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
  const columns = showMetadataColumns
    ? [...rowGroupColumn, ...structuralColumns, ...dataColumns]
    : dataColumns;
  return (
    <section className="data-inline-preview data-inline-preview--tool">
      {data.semantics === "paimonLogicalRows" && (
        <div className="data-inline-preview__bands">
          {logicalRowsNoticeDismissed && onToggleLogicalRowsNotice ? (
            <button
              id={LOGICAL_ROWS_NOTICE_RESTORE_ID}
              type="button"
              className="rows-label"
              aria-label={t("preview.showLogicalRowsNotice")}
              title={t("preview.showLogicalRowsNotice")}
              onClick={() => {
                onToggleLogicalRowsNotice();
                focusRowsNoticeControl(LOGICAL_ROWS_NOTICE_DISMISS_ID);
              }}
            >
              <strong>{t("preview.logicalRowsLabel")}</strong>
            </button>
          ) : (
            <div className="rows-notice" role="note">
              <div>
                <strong>{t("preview.logicalRowsLabel")}</strong>
                <span>{t("preview.paimonLogicalNotice")}</span>
              </div>
              {onToggleLogicalRowsNotice && (
                <button
                  id={LOGICAL_ROWS_NOTICE_DISMISS_ID}
                  type="button"
                  className="rows-notice__dismiss"
                  aria-label={t("preview.dismissLogicalRowsNotice")}
                  title={t("preview.dismissLogicalRowsNotice")}
                  onClick={() => {
                    onToggleLogicalRowsNotice();
                    focusRowsNoticeControl(LOGICAL_ROWS_NOTICE_RESTORE_ID);
                  }}
                >
                  <WorkbenchIcon name="close" />
                </button>
              )}
            </div>
          )}
        </div>
      )}
      {data.semantics === "physicalFileRows" && (
        <div className="data-inline-preview__bands">
          {physicalRowsNoticeDismissed && onTogglePhysicalRowsNotice ? (
            <button
              id={PHYSICAL_ROWS_NOTICE_RESTORE_ID}
              type="button"
              className="rows-label"
              aria-label={t("paimon.showPhysicalFileRowsNotice")}
              title={t("paimon.showPhysicalFileRowsNotice")}
              onClick={() => {
                onTogglePhysicalRowsNotice();
                focusRowsNoticeControl(PHYSICAL_ROWS_NOTICE_DISMISS_ID);
              }}
            >
              <strong>{t("paimon.physicalFileRows")}</strong>
            </button>
          ) : (
            <div className="rows-notice" role="note">
              <div>
                <strong>{t("paimon.physicalFileRows")}</strong>
                <span>{t("paimon.physicalFileRowsDetail")}</span>
              </div>
              {onTogglePhysicalRowsNotice && (
                <button
                  id={PHYSICAL_ROWS_NOTICE_DISMISS_ID}
                  type="button"
                  className="rows-notice__dismiss"
                  aria-label={t("paimon.dismissPhysicalFileRowsNotice")}
                  title={t("paimon.dismissPhysicalFileRowsNotice")}
                  onClick={() => {
                    onTogglePhysicalRowsNotice();
                    focusRowsNoticeControl(
                      PHYSICAL_ROWS_NOTICE_RESTORE_ID,
                    );
                  }}
                >
                  <WorkbenchIcon name="close" />
                </button>
              )}
            </div>
          )}
        </div>
      )}
      <div className="data-inline-preview__data">
        <VirtualTable
          ariaLabel={t("preview.ariaLabel")}
          columns={columns}
          rows={rows}
          rowKey={(row) => row.scopeOffset}
          height={height}
          emptyLabel={t("preview.empty")}
          windowControls={onPageChange && (
            <Pager
              offset={data.offset}
              limit={data.limit}
              total={data.total}
              totalIsExact={data.totalIsExact}
              itemCount={data.rows.length}
              nextOffset={inspectionPreviewNextOffset(state)}
              nextUnavailableReason={data.totalIsExact === false && inspectionPreviewNextOffset(state) === null
                ? t("preview.limitReached") : undefined}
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

interface PreviewTableRow {
  readonly values: InspectionRowsPreview["rows"][number];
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
  actions: ParquetInspectorActions | PaimonInspectorActions | IcebergInspectorActions | DeltaInspectorActions | HudiInspectorActions | OrcInspectorActions | AvroInspectorActions | CsvInspectorActions,
) {
  const scrollOwner = event.currentTarget.closest<HTMLElement>(".session-page-scroll");
  openPreviewRowGroup(rowGroup, actions);
  requestAnimationFrame(() => scrollOwner?.scrollTo({ top: 0 }));
}

/** Row ownership links use the existing Session route and retire its Preview slot. */
export function openPreviewRowGroup(
  rowGroup: number,
  actions: Parameters<typeof DataInlinePreview>[0]["actions"],
) {
  if (!("selectRowGroup" in actions)) return;
  actions.dismissPreview();
  void actions.selectRowGroup(rowGroup);
}

/**
 * One Page's logical row range, with the evidence that established it.
 *
 * Shared by the Page collection in the Account Grid and the legacy table a
 * Paimon-nested Parquet file still renders, because a row range that reads two
 * ways in one window is how a Page's provenance quietly stops meaning anything.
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
