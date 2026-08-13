import { Fragment, type MouseEvent } from "react";
import { useI18n } from "../../i18n";
import { pageWindow } from "../../shared/paging";
import type {
  InspectionPreviewState,
  InspectorActions,
  InspectorUiState,
  ParquetPage,
  ParquetPagePage,
  ParquetRowsPreview,
} from "../../types";
import { EvidenceCellValue } from "../EvidenceCellValue";
import { Panel } from "../Panel";
import { Pager } from "../Pager";
import { DrillLink } from "../primitives/DrillLink";
import { Spinner } from "../primitives/Spinner";
import {
  WorkbenchIcon,
  type WorkbenchIconName,
} from "../primitives/WorkbenchIcon";
import { TABLE_HEIGHT } from "../tableGeometry";
import { StorageEncodingTag } from "../StorageSemantics";
import {
  VirtualTable,
  type ViewportHeight,
  type VirtualColumn,
} from "../VirtualTable";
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
  actions: InspectorActions;
  height?: ViewportHeight;
  scrollTop?: number;
  onScrollTopChange?(scrollTop: number): void;
}) {
  const { formats, t } = useI18n();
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
      accessibilityLabel: t("pages.physicalPage"),
      render: (item) => (
        <button
          type="button"
          className="parquet-page-link"
          aria-label={t("pages.openPage", { ordinal: item.ordinal })}
          onClick={(event) => {
            event.stopPropagation();
            actions.selectParquetPage(item);
          }}
        >
          #{item.ordinal} <span aria-hidden="true">›</span>
        </button>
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
      accessibilityLabel: t("pages.kind"),
      render: (item) => <ParquetPageKindBadge kind={item.kind} />,
    },
    {
      key: "dataOrdinal",
      label: t("pages.dataPageOrdinal"),
      width: "112px",
      minWidth: 96,
      maxWidth: 180,
      align: "end",
      sortValue: (item) => item.dataPageOrdinal,
      accessibilityLabel: t("pages.dataPageOrdinal"),
      render: (item) => item.dataPageOrdinal === undefined
        ? "—"
        : formats.number(item.dataPageOrdinal),
    },
    {
      key: "encoding",
      label: t("pages.encoding"),
      width: "132px",
      minWidth: 100,
      maxWidth: 220,
      sortValue: (item) => item.encoding,
      accessibilityLabel: t("pages.encoding"),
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
      accessibilityLabel: t("pages.logicalRows"),
      render: (item) => <PageRowRange page={item} />,
    },
    {
      key: "values",
      label: t("pages.values"),
      width: "96px",
      minWidth: 76,
      maxWidth: 160,
      align: "end",
      sortValue: (item) => item.numValues,
      accessibilityLabel: t("pages.values"),
      render: (item) => item.numValues === undefined
        ? "—"
        : formats.number(item.numValues),
    },
    {
      key: "compressed",
      label: t("pages.compressedBytes"),
      width: "116px",
      minWidth: 94,
      maxWidth: 180,
      align: "end",
      sortValue: (item) => item.compressedBytes,
      accessibilityLabel: t("pages.compressedBytes"),
      render: (item) => formats.bytes(item.compressedBytes),
    },
    {
      key: "uncompressed",
      label: t("pages.uncompressedBytes"),
      width: "124px",
      minWidth: 100,
      maxWidth: 190,
      align: "end",
      sortValue: (item) => item.uncompressedBytes,
      accessibilityLabel: t("pages.uncompressedBytes"),
      render: (item) => formats.bytes(item.uncompressedBytes),
    },
    {
      key: "header",
      label: t("pages.headerBytes"),
      width: "104px",
      minWidth: 84,
      maxWidth: 170,
      align: "end",
      sortValue: (item) => item.headerBytes,
      accessibilityLabel: t("pages.headerBytes"),
      render: (item) => formats.bytes(item.headerBytes),
    },
    {
      key: "offset",
      label: t("pages.fileOffset"),
      width: "118px",
      minWidth: 92,
      maxWidth: 180,
      align: "end",
      sortValue: (item) => item.offset,
      accessibilityLabel: t("pages.fileOffset"),
      render: (item) => formats.bytes(item.offset),
    },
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
      actions={
        <Fragment>
          {ui.busy === "pages" && (
            <span className="loading-label"><Spinner /> {t("pages.reading")}</span>
          )}
          {page && page.total > page.limit && (
            <Pager
              offset={page.offset}
              limit={page.limit}
              total={page.total}
              itemCount={page.items.length}
              disabled={ui.busy === "pages"}
              previousLabel={t("pages.previousPage")}
              nextLabel={t("pages.nextPage")}
              onPageChange={(offset) => void actions.loadParquetPagePage(
                page.rowGroup,
                page.column,
                offset,
              )}
            />
          )}
        </Fragment>
      }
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
      />
      {page && page.warnings.length > 0 && (
        <EvidenceWarnings warnings={page.warnings} />
      )}
    </Panel>
  );
}

export function ParquetInlinePreview({
  state,
  actions,
  height = TABLE_HEIGHT.inlinePreview,
  showRowGroupColumn = false,
  showMetadataColumns = true,
}: {
  state: InspectionPreviewState;
  actions: InspectorActions;
  height?: ViewportHeight;
  showRowGroupColumn?: boolean;
  showMetadataColumns?: boolean;
}) {
  const { formats, t } = useI18n();
  const data = state.data;
  const scope = state.scope;

  if (state.loading) {
    return (
      <section className="parquet-inline-preview parquet-inline-preview--tool is-state">
        <div className="parquet-inline-preview__state" role="status">
          <Spinner /> <span>{t("preview.loading")}</span>
        </div>
      </section>
    );
  }

  if (state.error) {
    return (
      <section className="parquet-inline-preview parquet-inline-preview--tool is-state">
        <div
          className="parquet-inline-preview__state is-error"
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
      <section className="parquet-inline-preview parquet-inline-preview--tool is-state">
        <div className="parquet-inline-preview__state is-unavailable" role="status">
          <span aria-hidden="true">∅</span>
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
          {
            key: "column-chunk-row-offset",
            label: (
              <PreviewStructuralColumnLabel
                icon="columnChunk"
                label={t("preview.columnChunkRowOffset")}
              />
            ),
            width: "154px",
            minWidth: 118,
            maxWidth: 240,
            align: "end",
            tone: "column-chunk",
            sortValue: (row) => row.scopeOffset,
            accessibilityLabel: t("preview.columnChunkRowOffset"),
            render: (row) => formats.number(row.scopeOffset),
          },
          {
            key: "page-row-offset",
            label: (
              <PreviewStructuralColumnLabel
                icon="range"
                label={t("preview.pageRowOffset")}
              />
            ),
            width: "130px",
            minWidth: 106,
            maxWidth: 210,
            align: "end",
            tone: "page",
            sortValue: (row) => row.pageRowOffset,
            accessibilityLabel: t("preview.pageRowOffset"),
            render: (row) => row.pageRowOffset === undefined
              ? (
                  <span className="muted" title={t("preview.pageRowOffsetNotMapped")}>—</span>
                )
              : formats.number(row.pageRowOffset),
          },
        ]
    : scope.kind === "page"
      ? [{
          key: "page-row-offset",
          label: (
            <PreviewStructuralColumnLabel
              icon="range"
              label={t("preview.pageRowOffset")}
            />
          ),
          width: "130px",
          minWidth: 106,
          maxWidth: 210,
          align: "end",
          tone: "page",
          sortValue: (row) => row.pageRowOffset,
          accessibilityLabel: t("preview.pageRowOffset"),
          render: (row) => row.pageRowOffset === undefined
            ? (
                <span className="muted" title={t("preview.pageRowOffsetNotMapped")}>—</span>
              )
            : formats.number(row.pageRowOffset),
        }]
      : [];
  const rowGroupColumn: VirtualColumn<PreviewTableRow>[] = showRowGroupColumn
    ? [{
        key: "row-group",
        label: t("preview.rowGroup"),
        width: "82px",
        minWidth: 74,
        maxWidth: 112,
        sortValue: (row) => row.rowGroup,
        accessibilityLabel: t("preview.rowGroup"),
        render: (row) => {
          const rowGroup = row.rowGroup;
          if (rowGroup === undefined) return null;
          return (
            <DrillLink
              aria-label={t("preview.openRowGroup", { rowGroup })}
              onClick={(event) => openRowGroupMetadata(event, rowGroup, actions)}
            >
              <code>#{rowGroup}</code>
            </DrillLink>
          );
        },
      }]
    : [];
  const columns = showMetadataColumns
    ? [...rowGroupColumn, ...structuralColumns, ...dataColumns]
    : dataColumns;
  return (
    <section className="parquet-inline-preview parquet-inline-preview--tool">
      {data.semantics === "physicalFileRows" && (
        <div className="parquet-inline-preview__bands">
          <div className="physical-rows-notice">
            <strong>{t("paimon.physicalFileRows")}</strong>
            <span>{t("paimon.physicalFileRowsDetail")}</span>
          </div>
        </div>
      )}
      <div className="parquet-inline-preview__data">
        <VirtualTable
          ariaLabel={t("preview.ariaLabel")}
          columns={columns}
          rows={rows}
          rowKey={(row) => row.scopeOffset}
          height={height}
          emptyLabel={t("preview.empty")}
        />
      </div>
      {data.warnings.length > 0 && <EvidenceWarnings warnings={data.warnings} />}
    </section>
  );
}

interface PreviewTableRow {
  readonly values: ParquetRowsPreview["rows"][number];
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
  actions: InspectorActions,
) {
  const scrollOwner = event.currentTarget.closest<HTMLElement>(".session-page-scroll");
  actions.dismissPreview();
  void actions.selectRowGroup(rowGroup);
  requestAnimationFrame(() => scrollOwner?.scrollTo({ top: 0 }));
}

function PageRowRange({ page }: { page: ParquetPage }) {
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
  const { t } = useI18n();
  return (
    <details className="parquet-evidence-warnings">
      <summary>{t("preview.warnings", { count: warnings.length })}</summary>
      <ul>
        {warnings.map((warning, index) => (
          <li key={`${index}-${warning}`}>{warning}</li>
        ))}
      </ul>
    </details>
  );
}
