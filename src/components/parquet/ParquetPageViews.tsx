import { Fragment, type ReactNode } from "react";
import { useI18n, type MessageKey } from "../../i18n";
import type {
  InspectionPreviewState,
  InspectorActions,
  InspectorUiState,
  ParquetPage,
  ParquetPagePage,
  ParquetPreviewScope,
  ParquetRowsPreview,
} from "../../types";
import { Panel, Spinner, Tag } from "../InspectorViews";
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

export function ParquetPageTable({
  page,
  selectedOrdinal,
  ui,
  actions,
  height = 320,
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
  const first = !page || page.total === 0 ? 0 : page.offset + 1;
  const last = page ? Math.min(page.offset + page.items.length, page.total) : 0;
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
      render: (item) => (
        <Tag tone="neutral">
          {parquetPageKindLabel(item.kind, t)}
        </Tag>
      ),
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
            first: formats.number(first),
            last: formats.number(last),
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
            <div className="pager">
              <button
                type="button"
                aria-label={t("pages.previousPage")}
                disabled={page.offset === 0 || ui.busy === "pages"}
                onClick={() => void actions.loadParquetPagePage(
                  page.rowGroup,
                  page.column,
                  Math.max(0, page.offset - page.limit),
                )}
              >
                ‹
              </button>
              <span>
                {Math.floor(page.offset / page.limit) + 1} / {Math.max(1, Math.ceil(page.total / page.limit))}
              </span>
              <button
                type="button"
                aria-label={t("pages.nextPage")}
                disabled={last >= page.total || ui.busy === "pages"}
                onClick={() => void actions.loadParquetPagePage(
                  page.rowGroup,
                  page.column,
                  page.offset + page.limit,
                )}
              >
                ›
              </button>
            </div>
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
  scope,
  actions,
  height = 300,
}: {
  state: InspectionPreviewState;
  scope: ParquetPreviewScope;
  actions: InspectorActions;
  height?: ViewportHeight;
}) {
  const { formats, t } = useI18n();
  const data = state.data;

  if (state.loading) {
    return (
      <Panel
        title={t("preview.title")}
        subtitle={t("preview.notRun")}
        className="parquet-inline-preview"
        surface="data"
        actions={<ClosePreviewButton onClose={actions.dismissPreview} />}
      >
        <div className="parquet-inline-preview__state" role="status">
          <Spinner /> <span>{t("preview.loading")}</span>
        </div>
      </Panel>
    );
  }

  if (state.error) {
    return (
      <Panel
        title={t("preview.title")}
        subtitle={t("preview.notRun")}
        className="parquet-inline-preview"
        surface="data"
        actions={<ClosePreviewButton onClose={actions.dismissPreview} />}
      >
        <div className="parquet-inline-preview__state is-error" role="alert">
          <strong>{t("preview.failed")}</strong>
          <span>{state.error}</span>
        </div>
      </Panel>
    );
  }

  if (!data) return null;
  if (data.kind === "unavailable") {
    return (
      <Panel
        title={t("preview.title")}
        subtitle={t("preview.notRun")}
        className="parquet-inline-preview"
        surface="data"
        actions={
          <Fragment>
            <OriginTag origin={data.evidenceOrigin} />
            <ClosePreviewButton onClose={actions.dismissPreview} />
          </Fragment>
        }
      >
        <div className="parquet-inline-preview__state is-unavailable" role="status">
          <span aria-hidden="true">∅</span>
          <div>
            <strong>{t("preview.unavailable")}</strong>
            <p>{data.message}</p>
            <code>{data.code}</code>
          </div>
        </div>
        {data.warnings.length > 0 && <EvidenceWarnings warnings={data.warnings} />}
      </Panel>
    );
  }

  const first = data.total === 0 ? 0 : data.offset + 1;
  const last = Math.min(data.offset + data.rows.length, data.total);
  const columns: VirtualColumn<ParquetRowsPreview["rows"][number]>[] =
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
      maxWidth: columnIndex === 0 ? 360 : 320,
      grow: columnIndex === 0 ? 1 : undefined,
      sortValue: (row) => row[columnIndex],
      accessibilityLabel: column.name,
      render: (row) => formatPreviewCell(row[columnIndex], formats.number),
    }));
  const semanticsKey: Record<ParquetRowsPreview["semantics"], MessageKey> = {
    logicalRows: "preview.semanticsLogicalRows",
    columnValues: "preview.semanticsColumnValues",
    pageRows: "preview.semanticsPageRows",
  };

  return (
    <Panel
      title={t("preview.title")}
      subtitle={t("preview.range", {
        first: formats.number(first),
        last: formats.number(last),
        total: formats.number(data.total),
        semantics: t(semanticsKey[data.semantics]),
      })}
      flush
      className="parquet-inline-preview"
      surface="data"
      actions={
        <Fragment>
          <OriginTag origin={data.evidenceOrigin} />
          <div className="pager">
            <button
              type="button"
              aria-label={t("preview.previousPage")}
              disabled={data.offset === 0}
              onClick={() => void actions.loadPreview(
                scope,
                Math.max(0, data.offset - data.limit),
              )}
            >
              ‹
            </button>
            <span>
              {t("preview.pagerRange", {
                first: formats.number(first),
                last: formats.number(last),
                total: formats.number(data.total),
              })}
            </span>
            <button
              type="button"
              aria-label={t("preview.nextPage")}
              disabled={last >= data.total || data.rows.length === 0}
              onClick={() => void actions.loadPreview(
                scope,
                data.offset + data.rows.length,
              )}
            >
              ›
            </button>
          </div>
          <ClosePreviewButton onClose={actions.dismissPreview} />
        </Fragment>
      }
    >
      <div className="parquet-inline-preview__evidence" role="note">
        <span>{t("preview.notRun")}</span>
        <span>{t("preview.columnCapture", {
          captured: formats.number(data.capturedLeafColumns),
          total: formats.number(data.totalLeafColumns),
        })}</span>
        {data.rowRangeSource && (
          <span>{t("preview.rowRangeSource", {
            source: parquetRowRangeSourceLabel(data.rowRangeSource, t),
          })}</span>
        )}
        {data.byteLimited && <Tag tone="warning">{t("preview.byteLimited")}</Tag>}
      </div>
      <VirtualTable
        ariaLabel={t("preview.ariaLabel")}
        columns={columns}
        rows={data.rows}
        rowKey={(_, index) => data.offset + index}
        height={height}
        emptyLabel={t("preview.empty")}
      />
      {data.warnings.length > 0 && <EvidenceWarnings warnings={data.warnings} />}
    </Panel>
  );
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

function OriginTag({ origin }: { origin: "native" | "browserMock" }) {
  const { t } = useI18n();
  return (
    <Tag tone={origin === "native" ? "neutral" : "warning"}>
      {t(origin === "native" ? "preview.nativeEvidence" : "preview.browserMock")}
    </Tag>
  );
}

function ClosePreviewButton({ onClose }: { onClose(): void }) {
  const { t } = useI18n();
  return (
    <button
      type="button"
      className="parquet-inline-preview__close"
      aria-label={t("preview.close")}
      title={t("preview.close")}
      onClick={onClose}
    >
      ×
    </button>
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

function formatPreviewCell(
  value: string | number | boolean | null | undefined,
  formatNumber: (value: number) => string,
): ReactNode {
  if (value === null) return <span className="null-value">NULL</span>;
  if (value === undefined) return "—";
  if (typeof value === "number") return formatNumber(value);
  return String(value);
}
