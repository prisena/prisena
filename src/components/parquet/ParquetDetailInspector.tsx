import { useI18n, type MessageKey } from "../../i18n";
import type {
  ColumnChunk,
  InspectionPageDetailState,
  InspectorActions,
  InspectorData,
  InspectorUiState,
  ParquetInspectorData,
  ParquetPage,
  ParquetPageDecodedEntry,
  ParquetPageDetail,
  ParquetPageLayoutKind,
  ParquetPageLayoutSection,
  RowGroup,
} from "../../types";
import { Panel } from "../primitives/Panel";
import {
  StorageCodecTag,
  StorageEncodingTag,
  StorageTypeTag,
} from "../primitives/StorageSemantics";
import {
  CompressionRatioIndicator,
  SortingDirectionLabel,
} from "../primitives/StorageEvidenceSemantics";
import type { EvidenceRow } from "../primitives/structureEvidence";
import { Tag } from "../primitives/Tag";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import {
  VirtualTable,
  type VirtualColumn,
} from "../table/VirtualTable";
import {
  compressionRatio,
  formatCoverage,
  parquetPageKindMessageKey,
  parquetRowRangeSourceMessageKey,
} from "./parquetModel";
import {
  ParquetDetailCard,
  ParquetDetailSurface,
} from "./ParquetDetailPresentation";
import { ParquetPageKindBadge } from "./ParquetPageKindBadge";
import type { ByteSampleEvidence } from "./ByteSampleView";
import { cx } from "../../shared/classNames";

/**
 * Concrete Parquet presentation module. It renders only evidence already
 * carried by the current native contracts; it is not a cross-format schema.
 */
export function ParquetDetailInspector({
  data,
  ui,
  actions,
}: {
  data: InspectorData;
  ui: InspectorUiState;
  actions: InspectorActions;
}) {
  // This detail rail only renders Parquet-target evidence; a Paimon target
  // (not produced by any current runtime path) has no detail view here yet.
  if (data.targetKind !== "parquetFile") return null;
  const selectedGroup = data.rowGroups.find(
    (group) => group.ordinal === ui.selectedRowGroup,
  );

  if (ui.activeSection === "columns" && ui.selectedColumn) {
    return <ColumnChunkDetails chunk={ui.selectedColumn} />;
  }
  if (
    (ui.activeSection === "row-groups" || ui.activeSection === "columns")
    && selectedGroup
  ) {
    return (
      <RowGroupDetails
        group={selectedGroup}
        showColumnsAction={ui.activeSection === "row-groups"}
        actions={actions}
      />
    );
  }
  return <DocumentDetails data={data} />;
}

export function ColumnChunkDetails({
  chunk,
  embedded = false,
}: {
  chunk: ColumnChunk;
  embedded?: boolean;
}) {
  const { formats, t } = useI18n();
  return (
    <ParquetDetailSurface
      embedded={embedded}
      icon="columnChunk"
      tone="column"
      semanticLabel={t("surface.metadata")}
      kicker={t("inspector.rowGroupColumnKicker", {
        rowGroup: chunk.rowGroup,
        column: chunk.ordinal,
      })}
      title={chunk.path}
      ledgerLabel={t("inspector.columnChunkLedgerLabel", { path: chunk.path })}
      groups={[
        {
          id: "chunk-identity",
          icon: "columnChunk",
          tone: "column",
          title: t("inspector.identityEncoding"),
          subtitle: t("inspector.nativeColumnChunk"),
          rows: columnChunkIdentityRows(chunk, t),
        },
        {
          id: "chunk-statistics",
          icon: "results",
          tone: "data",
          title: t("inspector.statistics"),
          subtitle: t("inspector.footerStatistics"),
          rows: columnChunkStatisticRows(chunk, t),
        },
        {
          id: "chunk-layout",
          icon: "dataFile",
          tone: "file",
          title: t("inspector.physicalLayout"),
          subtitle: t("overview.distinctByteSemantics"),
          rows: columnChunkLayoutRows(chunk, t, formats),
        },
        {
          id: "chunk-auxiliary",
          icon: "schema",
          tone: "schema",
          title: t("inspector.auxiliaryStructures"),
          subtitle: t("overview.availabilityNotLoadState"),
          rows: columnChunkIndexRows(chunk, t),
        },
      ]}
      evidence={(
        <EvidencePath
          items={[
            t("evidence.parquetFooter"),
            t("inspector.rowGroup", { rowGroup: chunk.rowGroup }),
            t("evidence.columnChunk", { path: chunk.path }),
          ]}
        />
      )}
    />
  );
}

export function RowGroupDetails({
  group,
  showColumnsAction,
  actions,
  embedded = false,
}: {
  group: RowGroup;
  showColumnsAction: boolean;
  actions: InspectorActions;
  embedded?: boolean;
}) {
  const { formats, t } = useI18n();
  return (
    <ParquetDetailSurface
      embedded={embedded}
      icon="rowGroup"
      tone="row-group"
      semanticLabel={t("surface.metadata")}
      kicker={t("inspector.parquetStructure")}
      title={t("inspector.rowGroup", { rowGroup: group.ordinal })}
      ledgerLabel={t("inspector.rowGroupLedgerLabel", { rowGroup: group.ordinal })}
      groups={[
        {
          id: "group-structure",
          icon: "rowGroup",
          tone: "row-group",
          title: t("inspector.structure"),
          subtitle: t("inspector.nativeRowGroup"),
          rows: rowGroupStructureRows(group, t),
        },
        {
          id: "group-layout",
          icon: "dataFile",
          tone: "file",
          title: t("inspector.physicalLayout"),
          subtitle: t("overview.distinctByteSemantics"),
          rows: rowGroupLayoutRows(group, t, formats),
        },
        {
          id: "group-auxiliary",
          icon: "schema",
          tone: "schema",
          title: t("inspector.auxiliaryStructures"),
          subtitle: t("inspector.rowGroupCoverage"),
          rows: rowGroupIndexCoverageRows(group, t),
        },
      ]}
      actions={showColumnsAction
        ? (
            <div className="detail-inspector__actions">
              <button
                type="button"
                onClick={() => actions.selectSection("columns")}
              >
                {t("inspector.inspectColumnChunks")}
              </button>
            </div>
          )
        : undefined}
      evidence={(
        <EvidencePath
          items={[
            t("evidence.parquetFooter"),
            t("inspector.rowGroup", { rowGroup: group.ordinal }),
          ]}
        />
      )}
    />
  );
}

export function ParquetPageDetails({
  ownerKey,
  subjectKey,
  page,
  columnPath,
  embedded = false,
}: {
  ownerKey: string;
  subjectKey: string;
  page: ParquetPage;
  columnPath?: string;
  embedded?: boolean;
}) {
  const pageIdentity = parquetPageDetailIdentity(ownerKey, subjectKey, page);

  return (
    <section className="parquet-page-local-view" data-page-identity={pageIdentity}>
      <ParquetPageOverview
        key={pageIdentity}
        page={page}
        columnPath={columnPath}
        embedded={embedded}
      />
    </section>
  );
}

/** Never project a prior Page's asynchronously retained Detail evidence. */
export function matchingParquetPageDetailState(
  state: InspectionPageDetailState | null,
  page: ParquetPage,
  subjectKey: string,
) {
  return state
    && state.subjectKey === subjectKey
    && state.rowGroup === page.rowGroup
    && state.column === page.column
    && state.page === page.ordinal
    ? state
    : null;
}

export function parquetPageDetailIdentity(
  ownerKey: string,
  subjectKey: string,
  page: ParquetPage,
) {
  return `${ownerKey}:${subjectKey}:${page.rowGroup}:${page.column}:${page.ordinal}`;
}

export function pageStoredBytesTriggerId(pageIdentity: string) {
  return `page-stored-bytes-${pageIdentity.replace(/[^a-zA-Z0-9_-]/g, "-")}`;
}

function ParquetPageOverview({
  page,
  columnPath,
  embedded = false,
}: {
  page: ParquetPage;
  columnPath?: string;
  embedded?: boolean;
}) {
  const { formats, t } = useI18n();
  const pageKind = parquetPageKindLabel(page.kind, t);

  return (
    <ParquetDetailSurface
      embedded={embedded}
      icon="page"
      tone="page"
      semanticLabel={t("surface.metadata")}
      kicker={t("pages.pageKicker", {
        rowGroup: page.rowGroup,
        column: page.column,
      })}
      title={t("pages.pageTitle", {
        ordinal: page.ordinal,
        kind: pageKind,
      })}
      ledgerLabel={t("pages.pageLedgerLabel", { ordinal: page.ordinal })}
      groups={[
        {
          id: "page-identity",
          icon: "page",
          tone: "page",
          title: t("pages.identity"),
          subtitle: t("pages.physicalOrdinalNote"),
          rows: parquetPageIdentityRows(page, columnPath, t),
        },
        {
          id: "page-layout",
          icon: "dataFile",
          tone: "file",
          title: t("pages.physicalLayout"),
          subtitle: t("pages.pageHeaderEvidence"),
          rows: parquetPageLayoutRows(page, t, formats),
        },
        {
          id: "page-rows",
          icon: "results",
          tone: "data",
          title: t("pages.rowEvidence"),
          subtitle: t("pages.rowEvidenceNote"),
          rows: parquetPageRowRows(page, t, formats),
        },
        {
          id: "page-preview",
          icon: "preview",
          tone: "data",
          title: t("pages.inlinePreview"),
          subtitle: t("preview.pageEvidenceSubtitle"),
          rows: [
            {
              term: t("pages.previewAvailability"),
              rank: "lead",
              value: {
                kind: "text",
                value: page.previewAvailable
                  ? t("pages.previewAvailable")
                  : t("pages.previewUnavailable"),
              },
            },
            ...(page.previewUnavailableReason
              ? [{
                  term: t("pages.previewUnavailableReason"),
                  value: { kind: "text" as const, value: page.previewUnavailableReason },
                }]
              : []),
          ],
        },
      ]}
      evidence={(
        <EvidencePath
          items={[
            t("evidence.sourceRevision"),
            t("inspector.rowGroup", { rowGroup: page.rowGroup }),
            t("evidence.columnChunk", { path: columnPath ?? t("pages.columnOrdinal", { column: page.column }) }),
            t("evidence.parquetPageHeader", { ordinal: page.ordinal }),
          ]}
        />
      )}
    />
  );
}

export function pagePayloadLayoutColumns(
  formats: ReturnType<typeof useI18n>["formats"],
  t: ReturnType<typeof useI18n>["t"],
): VirtualColumn<ParquetPageLayoutSection>[] {
  return [
    {
      key: "layer",
      label: t("pages.detailLayer"),
      width: 176,
      minWidth: 138,
      maxWidth: 260,
      tone: "page",
      sortValue: (section) => section.kind,
      render: (section) => pageLayoutKindLabel(section.kind, t),
    },
    {
      key: "encoding",
      label: t("pages.detailEncoding"),
      width: 150,
      minWidth: 110,
      maxWidth: 220,
      sortValue: (section) => section.encoding,
      render: (section) => section.encoding
        ? <StorageEncodingTag encoding={section.encoding} />
        : t("pages.notApplicable"),
    },
    {
      key: "payload-offset",
      label: t("pages.detailPayloadOffset"),
      width: 184,
      minWidth: 144,
      maxWidth: 270,
      align: "end",
      tone: "page",
      sortValue: (section) => section.decompressedOffset,
      render: (section) => formats.bytes(section.decompressedOffset),
    },
    {
      key: "bytes",
      label: t("pages.detailByteLength"),
      width: 118,
      minWidth: 90,
      maxWidth: 180,
      align: "end",
      sortValue: (section) => section.byteLength,
      render: (section) => formats.bytes(section.byteLength),
    },
    {
      key: "encoded-prefix",
      label: t("pages.detailEncodedPrefix"),
      width: 290,
      minWidth: 180,
      maxWidth: 560,
      grow: 1,
      render: (section) => section.encodedPrefixHex
        ? <code className={`parquet-page-detail__hex-inline ${pagePayloadSectionClass(section.kind)}`}>{section.encodedPrefixHex}</code>
        : t("inspector.notReported"),
    },
  ];
}

export function ParquetPageDecodedEntriesView({
  detail,
  height,
  showMetadataColumns = true,
}: {
  detail: ParquetPageDetail;
  height?: number | "fill";
  showMetadataColumns?: boolean;
}) {
  const { formats, t } = useI18n();
  const decoded = detail.decodedEntries;
  const columns = decodedEntryColumns(detail, formats, t, showMetadataColumns);
  return (
    <section className="parquet-page-decoded-entries">
      <header>
        <div>
          <strong>{t("pages.detailDecodedTitle")}</strong>
          <span>{decoded.status === "available"
            ? t("pages.detailDecodedSubtitle", {
                captured: formats.number(decoded.items.length),
                total: formats.number(decoded.total),
              })
            : t("pages.detailDecodedUnavailable")}</span>
        </div>
        {decoded.status === "available" && (
          <span className="page-detail-capture-tags">
            {decoded.truncated && (
              <Tag tone="warning">{t("pages.detailItemsTruncated")}</Tag>
            )}
            {decoded.byteLimited && (
              <Tag tone="warning">{t("preview.byteLimited")}</Tag>
            )}
          </span>
        )}
      </header>
      {decoded.status === "available"
        ? (
            <VirtualTable
              ariaLabel={t("pages.detailDecodedAria")}
              columns={columns}
              rows={decoded.items}
              rowKey={(entry) => entry.position}
              height={height ?? boundedDetailTableHeight(decoded.items.length)}
              emptyLabel={t("pages.detailDecodedEmpty")}
            />
          )
        : (
            <div className="parquet-page-detail__unavailable" role="status">
              <strong>{t("pages.detailDecodedUnavailable")}</strong>
              <span>{decoded.message}</span>
              <code>{decoded.code}</code>
            </div>
          )}
    </section>
  );
}

/**
 * Page-level stream provenance belongs to the Physical entries metadata rail,
 * not to every decoded row or to the table's primary content surface.
 */
export function ParquetPhysicalValueProvenance({
  detail,
  compact = false,
}: {
  detail: ParquetPageDetail;
  compact?: boolean;
}) {
  const { t } = useI18n();
  const valueEncoding = detail.header.valueEncoding ?? t("inspector.notReported");
  return (
    <div
      className={cx(
        "parquet-page-detail__value-provenance",
        compact && "is-context-rail",
      )}
      role="note"
      aria-label={t("pages.detailValueProvenance")}
    >
      <strong>{t("pages.detailValueProvenance")}</strong>
      <div className="parquet-page-detail__value-flow">
        {detail.maxRepetitionLevel > 0 && (
          <>
            <span className="is-levels">
              <small>{t("pages.detailLayerRepetition")}</small>
              {detail.header.repetitionLevelEncoding
                ? <StorageEncodingTag encoding={detail.header.repetitionLevelEncoding} />
                : <code>{t("inspector.notReported")}</code>}
            </span>
            <i aria-hidden="true"><WorkbenchIcon name="flow" /></i>
          </>
        )}
        {detail.maxDefinitionLevel > 0 && (
          <>
            <span className="is-levels">
              <small>{t("pages.detailLayerDefinition")}</small>
              {detail.header.definitionLevelEncoding
                ? <StorageEncodingTag encoding={detail.header.definitionLevelEncoding} />
                : <code>{t("inspector.notReported")}</code>}
            </span>
            <i aria-hidden="true"><WorkbenchIcon name="flow" /></i>
            <span className="is-decision">
              <small>{t("pages.detailValueDecision")}</small>
              <code>{t("pages.detailValueProvenanceDefinitions")}</code>
            </span>
            <i aria-hidden="true"><WorkbenchIcon name="flow" /></i>
          </>
        )}
        <span className="is-values">
          <small>{t("pages.detailValueStream")}</small>
          <StorageEncodingTag encoding={valueEncoding} />
        </span>
        <i aria-hidden="true"><WorkbenchIcon name="flow" /></i>
        {/* The chain reads encoding → encoding → type. The terminal link is
          * where the stream stops being encoded bytes and becomes a Parquet
          * physical type, so it wears the storage type semantics rather than
          * dropping to an unclassified span of code. */}
        <span className="is-decoded">
          <small>{t("pages.detailDecodedOutput")}</small>
          <StorageTypeTag value={detail.physicalType} family={detail.physicalTypeFamily} layer="physical" />
        </span>
      </div>
      <p>{t("pages.detailValueProvenanceStream")}</p>
    </div>
  );
}

function decodedEntryColumns(
  detail: ParquetPageDetail,
  formats: ReturnType<typeof useI18n>["formats"],
  t: ReturnType<typeof useI18n>["t"],
  showMetadataColumns = true,
): VirtualColumn<ParquetPageDecodedEntry>[] {
  const columns: VirtualColumn<ParquetPageDecodedEntry>[] = [{
      key: "position",
      label: t("pages.detailLevelPosition"),
      width: 126,
      minWidth: 96,
      maxWidth: 190,
      align: "end",
      tone: "page",
      sortValue: (entry) => entry.position,
      render: (entry) => formats.number(entry.position),
    }];
  if (detail.maxRepetitionLevel > 0) {
    columns.push({
      key: "repetition-level",
      label: t("pages.detailRepetitionLevel"),
      width: 154,
      minWidth: 118,
      maxWidth: 220,
      align: "end",
      tone: "metadata",
      sortValue: (entry) => entry.repetitionLevel,
      render: (entry) => entry.repetitionLevel === undefined
        ? t("pages.notApplicable")
        : formats.number(entry.repetitionLevel),
    });
  }
  if (detail.maxDefinitionLevel > 0) {
    columns.push({
      key: "definition-level",
      label: t("pages.detailDefinitionLevel"),
      width: 154,
      minWidth: 118,
      maxWidth: 220,
      align: "end",
      tone: "metadata",
      sortValue: (entry) => entry.definitionLevel,
      render: (entry) => entry.definitionLevel === undefined
        ? t("pages.notApplicable")
        : formats.number(entry.definitionLevel),
    });
  }
  columns.push(
    {
      key: "physical-value-ordinal",
      label: t("pages.detailPhysicalValueOrdinal"),
      width: 210,
      minWidth: 170,
      maxWidth: 320,
      tone: "metadata",
      sortValue: (entry) => entry.physicalValueOrdinal,
      render: (entry) => {
        if (!entry.physicalValuePresent) {
          const absentLabel = [
            t("pages.detailNoPhysicalValueOrdinal"),
            t("pages.detailNoPhysicalValueOrdinalNote"),
          ].join(" · ");
          return (
            <span
              className="parquet-page-detail__encoded-source is-absent"
              aria-label={absentLabel}
              title={absentLabel}
              tabIndex={0}
            >
              <strong aria-hidden="true">{t("pages.detailNoPhysicalValueOrdinal")}</strong>
            </span>
          );
        }
        const valueLabel = entry.physicalValueOrdinal === undefined
          ? t("inspector.notReported")
          : t("pages.detailPhysicalValueOrdinalValue", {
              ordinal: formats.number(entry.physicalValueOrdinal),
            });
        const accessibleValueLabel = [
          t("pages.detailPhysicalValueOrdinal"),
          valueLabel,
        ].join(" ");
        const encoding = detail.header.valueEncoding
          ?? t("inspector.notReported");
        const sourceDetail = [
          accessibleValueLabel,
          encoding,
          t("pages.detailPhysicalValueOrdinalNote"),
        ].join(" · ");
        return (
          <span
            className="parquet-page-detail__encoded-source"
            aria-label={sourceDetail}
            title={sourceDetail}
            tabIndex={0}
          >
            <span aria-hidden="true">
              <strong>{valueLabel}</strong>
            </span>
          </span>
        );
      },
    },
    {
      key: "physical-value",
      label: t("pages.detailDecodedPhysicalValue"),
      width: 280,
      minWidth: 160,
      maxWidth: 720,
      grow: 1,
      tone: "derived",
      sortValue: (entry) => entry.decodedPhysicalValue,
      render: (entry) => entry.physicalValuePresent
        ? (
            <span className="parquet-page-detail__decoded-value">
              <EvidenceCode
                value={entry.decodedPhysicalValue ?? t("inspector.notReported")}
              />
              {entry.displayTruncated && (
                <Tag tone="warning">{t("pages.detailValueTruncated")}</Tag>
              )}
            </span>
          )
        : <span className="muted">{t("pages.detailNoPhysicalValue")}</span>,
    },
  );
  return showMetadataColumns
    ? columns
    : columns.filter((column) => column.key === "physical-value");
}

export function ParquetPageDetailEvidence({
  ownerKey,
  subjectKey,
  detail,
  page,
  onInspectStoredBytes,
  showDecodedEntries = true,
  embedded = false,
}: {
  ownerKey: string;
  subjectKey: string;
  detail: ParquetPageDetail;
  page: ParquetPage;
  onInspectStoredBytes(): void;
  showDecodedEntries?: boolean;
  embedded?: boolean;
}) {
  const pageIdentity = parquetPageDetailIdentity(ownerKey, subjectKey, page);
  return (
    <ParquetPageDetailEvidenceForIdentity
      key={pageIdentity}
      pageIdentity={pageIdentity}
      detail={detail}
      page={page}
      onInspectStoredBytes={onInspectStoredBytes}
      showDecodedEntries={showDecodedEntries}
      embedded={embedded}
    />
  );
}

function ParquetPageDetailEvidenceForIdentity({
  pageIdentity,
  detail,
  page,
  onInspectStoredBytes,
  showDecodedEntries,
  embedded,
}: {
  pageIdentity: string;
  detail: ParquetPageDetail;
  page: ParquetPage;
  onInspectStoredBytes(): void;
  showDecodedEntries: boolean;
  embedded: boolean;
}) {
  const { formats, t } = useI18n();
  const byteTriggerId = pageStoredBytesTriggerId(pageIdentity);
  const header = detail.header;
  const layoutColumns = pagePayloadLayoutColumns(formats, t);
  const decodedColumns = decodedEntryColumns(detail, formats, t);
  const decoded = detail.decodedEntries;

  return (
    <ParquetDetailSurface
      embedded={embedded}
      icon="pageData"
      tone="page"
      semanticLabel={t("surface.metadata")}
      kicker={t("pages.detailKicker", {
        rowGroup: detail.rowGroup,
        column: detail.column,
      })}
      title={t("pages.detailTitle", {
        ordinal: detail.page,
        kind: parquetPageKindLabel(header.kind, t),
      })}
      ledgerLabel={t("pages.detailLedgerLabel", { ordinal: detail.page })}
      groups={[
        {
          id: "detail-identity",
          icon: "pageData",
          tone: "page",
          title: t("pages.detailIdentity"),
          subtitle: t("pages.detailIdentityNote"),
          rows: [
            {
              term: t("pages.kind"),
              value: {
                kind: "rendered",
                label: parquetPageKindLabel(header.kind, t),
                content: <ParquetPageKindBadge kind={header.kind} />,
              },
            },
            {
              term: t("pages.columnPath"),
              rank: "lead",
              value: {
                kind: "rendered",
                label: detail.columnPath,
                content: <EvidenceCode value={detail.columnPath} />,
              },
            },
            {
              term: t("inspector.physical"),
              value: {
                kind: "rendered",
                label: detail.physicalType,
                content: <StorageTypeTag value={detail.physicalType} family={detail.physicalTypeFamily} layer="physical" />,
              },
            },
            {
              term: t("pages.detailMaxRepetitionLevel"),
              rank: "trace",
              value: { kind: "count", value: detail.maxRepetitionLevel },
            },
            {
              term: t("pages.detailMaxDefinitionLevel"),
              rank: "trace",
              value: { kind: "count", value: detail.maxDefinitionLevel },
            },
          ],
        },
        {
          id: "detail-header",
          icon: "page",
          tone: "page",
          title: t("pages.detailHeader"),
          subtitle: t("pages.detailHeaderNote"),
          rows: pageHeaderRows(detail, formats, t),
        },
        {
          id: "detail-storage",
          icon: "dataFile",
          tone: "file",
          title: t("pages.detailStorage"),
          subtitle: t("pages.detailStorageNote"),
          rows: parquetPageStorageRows(detail, t, formats),
        },
      ]}
      cards={(
        <ParquetDetailCard
          icon="pageData"
          tone="data"
          title={t("pages.detailOnDiskPayload")}
          subtitle={t("pages.detailOnDiskPayloadNote")}
        >
          <PagePayloadHexEvidence
            detail={detail}
            inspectButtonId={byteTriggerId}
            onInspect={onInspectStoredBytes}
          />
        </ParquetDetailCard>
      )}
      details={(
        <div className="parquet-page-detail__tables">
          <Panel
            title={t("pages.detailLayoutTitle")}
            subtitle={t("pages.detailLayoutSubtitle")}
            surface="metadata"
            flush
          >
            <VirtualTable
              ariaLabel={t("pages.detailLayoutAria")}
              columns={layoutColumns}
              rows={detail.layout.sections}
              rowKey={(section, index) => `${section.kind}-${section.decompressedOffset}-${index}`}
              height={boundedDetailTableHeight(detail.layout.sections.length)}
              emptyLabel={t("pages.detailLayoutEmpty")}
            />
          </Panel>
          {showDecodedEntries && <Panel
            title={t("pages.detailDecodedTitle")}
            subtitle={decoded.status === "available"
              ? t("pages.detailDecodedSubtitle", {
                  captured: formats.number(decoded.items.length),
                  total: formats.number(decoded.total),
                })
              : t("pages.detailDecodedUnavailable")}
            actions={decoded.status === "available"
              ? (
                  <span className="page-detail-capture-tags">
                    {decoded.truncated && (
                      <Tag tone="warning">{t("pages.detailItemsTruncated")}</Tag>
                    )}
                    {decoded.byteLimited && (
                      <Tag tone="warning">{t("preview.byteLimited")}</Tag>
                    )}
                  </span>
                )
              : undefined}
            surface="data"
            flush
          >
            {decoded.status === "available"
              ? (
                  <div className="parquet-page-detail__decoded-editor-evidence">
                    <VirtualTable
                      ariaLabel={t("pages.detailDecodedAria")}
                      columns={decodedColumns}
                      rows={decoded.items}
                      rowKey={(entry) => entry.position}
                      height={boundedDetailTableHeight(decoded.items.length)}
                      emptyLabel={t("pages.detailDecodedEmpty")}
                    />
                  </div>
                )
              : (
                  <div className="parquet-page-detail__unavailable" role="status">
                    <strong>{t("pages.detailDecodedUnavailable")}</strong>
                    <span>{decoded.message}</span>
                    <code>{decoded.code}</code>
                  </div>
                )}
          </Panel>}
          {detail.warnings.length > 0 && (
            <details className="evidence-warnings is-standalone">
              <summary>{t("preview.warnings", { count: formats.number(detail.warnings.length) })}</summary>
              <ul>
                {detail.warnings.map((warning, index) => (
                  <li key={`${index}-${warning}`}>{warning}</li>
                ))}
              </ul>
            </details>
          )}
        </div>
      )}
      evidence={(
        <EvidencePath
          items={[
            t("evidence.sourceRevision"),
            t("inspector.rowGroup", { rowGroup: detail.rowGroup }),
            t("evidence.columnChunk", { path: detail.columnPath }),
            t("evidence.parquetPageHeader", { ordinal: detail.page }),
          ]}
        />
      )}
    />
  );
}

/**
 * Only the header fields this page actually reported. An absent encoding or CRC
 * is omitted rather than shown as empty, because the header not carrying a field
 * is different evidence from the field being blank.
 */
export function pageHeaderRows(
  detail: ParquetPageDetail,
  formats: ReturnType<typeof useI18n>["formats"],
  t: ReturnType<typeof useI18n>["t"],
): EvidenceRow[] {
  const header = detail.header;
  const encoding = (term: string, value: string | undefined): EvidenceRow[] =>
    value === undefined
      ? []
      : [{
          term,
          value: {
            kind: "rendered",
            label: value,
            content: <StorageEncodingTag encoding={value} />,
          },
        }];
  const count = (term: string, value: number | undefined): EvidenceRow[] =>
    value === undefined ? [] : [{ term, value: { kind: "count", value } }];

  return [
    {
      term: t("pages.fileOffset"),
      rank: "lead",
      value: {
        kind: "rendered",
        label: formats.bytes(header.fileOffset),
        content: <EvidenceCode value={formats.bytes(header.fileOffset)} />,
      },
    },
    { term: t("pages.headerBytes"), value: { kind: "bytes", value: header.headerBytes } },
    ...encoding(t("pages.detailValueEncoding"), header.valueEncoding),
    ...encoding(t("pages.detailRepetitionEncoding"), header.repetitionLevelEncoding),
    ...encoding(t("pages.detailDefinitionEncoding"), header.definitionLevelEncoding),
    ...count(t("pages.values"), header.numValues),
    ...count(t("pages.rows"), header.numRows),
    ...count(t("pages.nulls"), header.numNulls),
    ...(header.crc === undefined
      ? []
      : [{
          term: t("pages.detailCrc"),
          rank: "trace" as const,
          value: {
            kind: "rendered" as const,
            label: formats.number(header.crc),
            content: <EvidenceCode value={formats.number(header.crc)} />,
          },
        }]),
  ];
}

function pageLayoutKindLabel(
  kind: ParquetPageLayoutKind,
  t: ReturnType<typeof useI18n>["t"],
) {
  const key: Record<ParquetPageLayoutKind, MessageKey> = {
    repetitionLevels: "pages.detailLayerRepetition",
    definitionLevels: "pages.detailLayerDefinition",
    encodedValues: "pages.detailLayerEncodedValues",
    dictionaryValues: "pages.detailLayerDictionaryValues",
  };
  return t(key[kind]);
}

export function storedByteSample(
  detail: ParquetPageDetail,
  t: ReturnType<typeof useI18n>["t"],
): ByteSampleEvidence {
  return {
    subject: t("pages.detailOnDiskPayload"),
    hex: detail.storage.onDiskPrefixHex,
    retainedBytes: detail.storage.sampledBytes,
    codec: detail.storage.codec,
  };
}

type PagePayloadSegmentKind = ParquetPageLayoutKind | "compressed" | "unmapped";

interface PagePayloadHexSegment {
  kind: PagePayloadSegmentKind;
  value: string;
}

export function PagePayloadHexEvidence({
  detail,
  inspectButtonId,
  onInspect,
}: {
  detail: ParquetPageDetail;
  inspectButtonId: string;
  /**
   * Where the full byte viewer lives. Optional because the retained hex IS the
   * evidence: a caller with no child route to offer still shows the sample it
   * declared, rather than withholding a body its coverage chip promised.
   */
  onInspect?(): void;
}) {
  const { t } = useI18n();
  const segments = pagePayloadHexSegments(detail);
  const kinds = [...new Set(segments.map((segment) => segment.kind))];
  if (segments.length === 0) {
    return <span className="muted">—</span>;
  }
  return (
    <div className="parquet-page-detail__hex-evidence">
      <div className="parquet-page-detail__hex-toolbar">
        <span>
          <strong>{t("pages.byteViewerStoredLayer")}</strong>
          <small>{t("pages.byteViewerRepresentation")}</small>
        </span>
        {onInspect && (
          <button id={inspectButtonId} type="button" onClick={onInspect}>
            {t("pages.byteViewerInspect")}
            <WorkbenchIcon name="chevron" />
          </button>
        )}
      </div>
      <pre
        className="parquet-page-detail__hex"
        role="region"
        aria-label={t("pages.detailOnDiskPayloadAria")}
        tabIndex={0}
      >
        <code>{segments.map((segment, index) => (
          <span
            className={`parquet-page-detail__hex-segment ${pagePayloadSectionClass(segment.kind)}`}
            data-payload-section={segment.kind}
            title={pagePayloadSegmentLabel(segment.kind, detail, t)}
            key={`${segment.kind}-${index}`}
          >
            {segment.value}
          </span>
        ))}</code>
      </pre>
      <div className="parquet-page-detail__hex-legend">
        {detail.storage.compressionApplied
          ? (
              <span>
                <i className={pagePayloadSectionClass("compressed")} aria-hidden="true" />
                {t("pages.detailOnDiskCompressedNote", { codec: detail.storage.codec })}
              </span>
            )
          : kinds.map((kind) => (
              <span key={kind}>
                <i className={pagePayloadSectionClass(kind)} aria-hidden="true" />
                {pagePayloadSegmentLabel(kind, detail, t)}
              </span>
            ))}
      </div>
      {!detail.storage.compressionApplied && (
        <p className="parquet-page-detail__hex-note">
          {t("pages.detailOnDiskUncompressedNote")}
        </p>
      )}
    </div>
  );
}

function pagePayloadHexSegments(detail: ParquetPageDetail): PagePayloadHexSegment[] {
  const value = detail.storage.onDiskPrefixHex;
  if (!value) return [];
  if (detail.storage.compressionApplied) {
    return [{ kind: "compressed", value }];
  }
  const compact = value.replace(/\s+/g, "");
  if (!/^[0-9a-f]*$/i.test(compact) || compact.length % 2 !== 0) {
    return [{ kind: "unmapped", value }];
  }
  const byteCount = Math.min(
    detail.storage.sampledBytes,
    compact.length / 2,
  );
  const sections = [...detail.layout.sections].sort(
    (left, right) => left.decompressedOffset - right.decompressedOffset,
  );
  const segments: PagePayloadHexSegment[] = [];
  let cursor = 0;
  for (const section of sections) {
    const start = Math.max(cursor, Math.min(byteCount, section.decompressedOffset));
    if (start > cursor) {
      segments.push({
        kind: "unmapped",
        value: compact.slice(cursor * 2, start * 2),
      });
      cursor = start;
    }
    const end = Math.min(byteCount, section.decompressedOffset + section.byteLength);
    if (end > start) {
      segments.push({
        kind: section.kind,
        value: compact.slice(start * 2, end * 2),
      });
      cursor = end;
    }
  }
  if (cursor < byteCount) {
    segments.push({
      kind: "unmapped",
      value: compact.slice(cursor * 2, byteCount * 2),
    });
  }
  return segments.filter((segment) => segment.value.length > 0);
}

function pagePayloadSectionClass(kind: PagePayloadSegmentKind) {
  return `is-payload-${kind.replace(/([A-Z])/g, "-$1").toLowerCase()}`;
}

function pagePayloadSegmentLabel(
  kind: PagePayloadSegmentKind,
  detail: ParquetPageDetail,
  t: ReturnType<typeof useI18n>["t"],
) {
  if (kind === "compressed") {
    return t("pages.detailOnDiskCompressedNote", { codec: detail.storage.codec });
  }
  if (kind === "unmapped") return t("pages.detailOnDiskUnmapped");
  return pageLayoutKindLabel(kind, t);
}

function boundedDetailTableHeight(itemCount: number) {
  return Math.min(260, Math.max(96, 61 + itemCount * 32));
}

function DocumentDetails({ data }: { data: ParquetInspectorData }) {
  const { formats, t } = useI18n();
  const overview = data.overview;
  return (
    <ParquetDetailSurface
      icon="parquet"
      tone="file"
      semanticLabel={t("surface.metadata")}
      kicker={t("inspector.inspectionAnchor")}
      title={overview?.sourceName ?? t("inspector.nothingSelected")}
      ledgerLabel={t("overview.ledgerLabel", {
        source: overview?.sourceName ?? t("inspector.nothingSelected"),
      })}
      groups={overview
        ? [
            {
              id: "document-identity",
              icon: "parquet",
              tone: "file",
              title: t("inspector.targetIdentity"),
              subtitle: t("inspector.revisionScope"),
              rows: [
                {
                  term: t("inspector.revision"),
                  rank: "lead",
                  value: {
                    kind: "rendered",
                    label: overview.sourceRevision,
                    content: <EvidenceCode value={overview.sourceRevision} />,
                  },
                },
                { term: t("inspector.binding"), value: { kind: "text", value: t("overview.verified") } },
                { term: t("overview.parquetVersion"), value: { kind: "text", value: overview.parquetVersion } },
                { term: t("overview.createdBy"), rank: "trace", value: { kind: "code", value: overview.createdBy } },
              ],
            },
            {
              id: "document-structure",
              icon: "rowGroup",
              tone: "row-group",
              title: t("inspector.structure"),
              subtitle: t("inspector.parquetFooterEvidence"),
              rows: [
                { term: t("inspector.rows"), rank: "lead", value: { kind: "count", value: overview.rowCount } },
                { term: t("overview.rowGroups"), value: { kind: "count", value: overview.rowGroupCount } },
                { term: t("overview.leafColumns"), value: { kind: "count", value: overview.leafColumnCount } },
                { term: t("inspector.footer"), rank: "trace", value: { kind: "bytes", value: overview.footerBytes } },
              ],
            },
          ]
        : []}
      cards={overview
        ? undefined
        : <p className="muted inspector-empty">{t("inspector.emptyMessage")}</p>}
      evidence={overview
        ? (
            <EvidencePath
              items={[
                t("evidence.sourceRevision"),
                t("evidence.parquetFooter"),
              ]}
            />
          )
        : undefined}
    />
  );
}

function EvidenceCode({ value }: { value: string }) {
  return (
    <code className="inspector-evidence-value" title={value}>
      {value}
    </code>
  );
}

function ReportedEvidence({ value }: { value: string }) {
  const { t } = useI18n();
  const reported = value.trim();
  return reported && reported !== "—"
    ? <EvidenceCode value={reported} />
    : <>{t("inspector.notReported")}</>;
}

const availabilityKey: Record<ColumnChunk["columnIndex"], MessageKey> = {
  Loaded: "availability.loaded",
  NotLoaded: "availability.notLoaded",
  NotPresent: "availability.notPresent",
};

/**
 * The compressed / uncompressed / ratio triple every Parquet level repeats.
 *
 * Declaring it once is what keeps the marks honest: the uncompressed total is
 * the whole, compressed is its part, and the ratio is neither — it is already a
 * compressed scalar, so a bar against an invented ceiling would encode the
 * ceiling rather than the evidence.
 */
function byteLayoutRows({
  compressed,
  uncompressed,
  t,
  formats,
  compressedTerm,
  uncompressedTerm,
  ratioTerm,
  leading = [],
  trailing = [],
}: {
  compressed: number;
  uncompressed: number;
  t: ReturnType<typeof useI18n>["t"];
  formats: ReturnType<typeof useI18n>["formats"];
  /** Levels name the same three readings differently; the shape is identical. */
  compressedTerm?: string;
  uncompressedTerm?: string;
  ratioTerm?: string;
  leading?: EvidenceRow[];
  trailing?: EvidenceRow[];
}): EvidenceRow[] {
  const ratioValue = formats.ratio(uncompressed, compressed);
  return [
    ...leading,
    {
      term: compressedTerm ?? t("inspector.compressed"),
      rank: "lead",
      value: { kind: "bytes", value: compressed, of: uncompressed },
    },
    {
      term: uncompressedTerm ?? t("inspector.uncompressed"),
      value: { kind: "bytes", value: uncompressed, of: uncompressed },
    },
    {
      term: ratioTerm ?? t("inspector.compression"),
      value: {
        kind: "rendered",
        label: ratioValue,
        content: (
          <CompressionRatioIndicator
            ratio={compressionRatio(uncompressed, compressed)}
            value={ratioValue}
          />
        ),
      },
    },
    ...trailing,
  ];
}

/**
 * Every Parquet level's readings, declared once for both presentations.
 *
 * The Account Grid pages and the legacy detail surface report the same footer,
 * so each level's rows live here rather than being written twice. Splitting
 * them by scope — identity, statistics, layout — is not incidental: a card is
 * one declared scope, so these are the units a page groups.
 */
export function rowGroupStructureRows(
  group: RowGroup,
  t: ReturnType<typeof useI18n>["t"],
): EvidenceRow[] {
  return [
    { term: t("inspector.rows"), rank: "lead", value: { kind: "count", value: group.rows } },
    { term: t("inspector.columns"), value: { kind: "count", value: group.columns } },
    {
      term: t("inspector.sorting"),
      value: group.sortKey
        ? {
            kind: "rendered",
            label: group.sortKey,
            content: <SortingDirectionLabel value={group.sortKey} />,
          }
        : { kind: "missing", label: t("inspector.notReported") },
    },
  ];
}

export function rowGroupLayoutRows(
  group: RowGroup,
  t: ReturnType<typeof useI18n>["t"],
  formats: ReturnType<typeof useI18n>["formats"],
): EvidenceRow[] {
  return byteLayoutRows({
    compressed: group.compressedBytes,
    uncompressed: group.uncompressedBytes,
    t,
    formats,
    trailing: [
      {
        term: t("inspector.totalByteSize"),
        rank: "trace",
        value: { kind: "bytes", value: group.totalByteSize },
      },
      {
        term: t("inspector.fileOffset"),
        rank: "trace",
        value: { kind: "bytes", value: group.offset },
      },
    ],
  });
}

export function rowGroupIndexCoverageRows(
  group: RowGroup,
  t: ReturnType<typeof useI18n>["t"],
): EvidenceRow[] {
  return [
    {
      term: t("inspector.indexCoverage"),
      rank: "lead",
      value: { kind: "coverage", value: group.indexCoverage },
    },
    {
      term: t("inspector.bloomCoverage"),
      value: { kind: "coverage", value: group.bloomCoverage },
    },
  ];
}

export function columnChunkIdentityRows(
  chunk: ColumnChunk,
  t: ReturnType<typeof useI18n>["t"],
): EvidenceRow[] {
  return [
    {
      term: t("inspector.physical"),
      value: {
        kind: "rendered",
        label: chunk.physicalType,
        content: <StorageTypeTag value={chunk.physicalType} family={chunk.physicalTypeFamily} layer="physical" />,
      },
    },
    {
      term: t("inspector.logical"),
      rank: "lead",
      value: {
        kind: "rendered",
        label: chunk.logicalType,
        content: <StorageTypeTag value={chunk.logicalType} family={chunk.logicalTypeFamily} layer="logical" />,
      },
    },
    {
      term: t("inspector.codec"),
      value: {
        kind: "rendered",
        label: chunk.codec,
        content: <StorageCodecTag codec={chunk.codec} />,
      },
    },
    {
      term: t("inspector.encodings"),
      value: chunk.encodings.length
        ? {
            kind: "rendered",
            label: chunk.encodings.join(", "),
            content: (
              <span className="storage-encoding-list">
                {chunk.encodings.map((encoding) => (
                  <StorageEncodingTag key={encoding} encoding={encoding} />
                ))}
              </span>
            ),
          }
        : { kind: "missing", label: t("inspector.notReported") },
    },
  ];
}

export function columnChunkStatisticRows(
  chunk: ColumnChunk,
  t: ReturnType<typeof useI18n>["t"],
): EvidenceRow[] {
  return [
    {
      term: t("inspector.values"),
      rank: "lead",
      value: { kind: "count", value: chunk.values },
    },
    {
      term: t("inspector.nulls"),
      value: chunk.nullCount === null
        ? { kind: "missing", label: t("inspector.notReported") }
        : { kind: "count", value: chunk.nullCount, of: chunk.values },
    },
    {
      term: t("inspector.minimum"),
      value: {
        kind: "rendered",
        label: chunk.min,
        content: <ReportedEvidence value={chunk.min} />,
      },
    },
    {
      term: t("inspector.maximum"),
      value: {
        kind: "rendered",
        label: chunk.max,
        content: <ReportedEvidence value={chunk.max} />,
      },
    },
  ];
}

export function columnChunkLayoutRows(
  chunk: ColumnChunk,
  t: ReturnType<typeof useI18n>["t"],
  formats: ReturnType<typeof useI18n>["formats"],
): EvidenceRow[] {
  return byteLayoutRows({
    compressed: chunk.compressedBytes,
    uncompressed: chunk.uncompressedBytes,
    t,
    formats,
    trailing: [
      {
        term: t("inspector.dataOffset"),
        rank: "trace",
        value: { kind: "bytes", value: chunk.dataOffset },
      },
    ],
  });
}

export function columnChunkIndexRows(
  chunk: ColumnChunk,
  t: ReturnType<typeof useI18n>["t"],
): EvidenceRow[] {
  return [
    availabilityRow(t("overview.columnIndex"), chunk.columnIndex, t),
    availabilityRow(t("overview.offsetIndex"), chunk.offsetIndex, t),
    availabilityRow(t("overview.bloomFilter"), chunk.bloomFilter, t),
  ];
}

export function parquetPageIdentityRows(
  page: ParquetPage,
  columnPath: string | undefined,
  t: ReturnType<typeof useI18n>["t"],
): EvidenceRow[] {
  const path = columnPath ?? t("pages.columnOrdinal", { column: page.column });
  return [
    {
      term: t("pages.columnPath"),
      rank: "lead",
      value: { kind: "rendered", label: path, content: <EvidenceCode value={path} /> },
    },
    { term: t("pages.physicalOrdinal"), value: { kind: "count", value: page.ordinal } },
    {
      term: t("pages.dataPageOrdinal"),
      value: page.dataPageOrdinal === undefined
        ? { kind: "missing", label: t("pages.notApplicable") }
        : { kind: "count", value: page.dataPageOrdinal },
    },
    {
      term: t("pages.kind"),
      value: {
        kind: "rendered",
        label: parquetPageKindLabel(page.kind, t),
        content: <ParquetPageKindBadge kind={page.kind} />,
      },
    },
    {
      term: t("pages.encoding"),
      value: page.encoding
        ? {
            kind: "rendered",
            label: page.encoding,
            content: <StorageEncodingTag encoding={page.encoding} />,
          }
        : { kind: "missing", label: t("inspector.notReported") },
    },
  ];
}

export function parquetPageLayoutRows(
  page: ParquetPage,
  t: ReturnType<typeof useI18n>["t"],
  formats: ReturnType<typeof useI18n>["formats"],
): EvidenceRow[] {
  return byteLayoutRows({
    compressed: page.compressedBytes,
    uncompressed: page.uncompressedBytes,
    t,
    formats,
    compressedTerm: t("pages.compressedBytes"),
    uncompressedTerm: t("pages.uncompressedBytes"),
    ratioTerm: t("overview.compressionRatio"),
    leading: [
      { term: t("pages.headerBytes"), value: { kind: "bytes", value: page.headerBytes } },
    ],
    trailing: [
      {
        term: t("pages.fileOffset"),
        rank: "trace",
        value: { kind: "bytes", value: page.offset },
      },
    ],
  });
}

export function parquetPageRowRows(
  page: ParquetPage,
  t: ReturnType<typeof useI18n>["t"],
  formats: ReturnType<typeof useI18n>["formats"],
): EvidenceRow[] {
  // An empty Page has no last row to name, and "100–100" would claim one row
  // where the header declared none.
  const rowRange = page.rowCount === 0
    ? t("pages.zeroRows")
    : page.firstRowIndex !== undefined && page.rowCount !== undefined
      ? t("pages.rowRangeValue", {
          first: formats.number(page.firstRowIndex),
          last: formats.number(page.firstRowIndex + page.rowCount - 1),
        })
      : t("pages.notApplicable");
  return [
    {
      term: t("pages.values"),
      rank: "lead",
      value: page.numValues === undefined
        ? { kind: "missing", label: t("inspector.notReported") }
        : { kind: "count", value: page.numValues },
    },
    {
      term: t("pages.rows"),
      value: page.numRows === undefined
        ? { kind: "missing", label: t("inspector.notReported") }
        : { kind: "count", value: page.numRows },
    },
    {
      term: t("pages.nulls"),
      value: page.numNulls === undefined
        ? { kind: "missing", label: t("inspector.notReported") }
        : { kind: "count", value: page.numNulls, of: page.numValues },
    },
    { term: t("pages.logicalRowRange"), value: { kind: "text", value: rowRange } },
    {
      term: t("pages.rowRangeSource"),
      rank: "trace",
      value: { kind: "text", value: parquetRowRangeSourceLabel(page.rowRangeSource, t) },
    },
  ];
}

export function parquetPageStorageRows(
  detail: ParquetPageDetail,
  t: ReturnType<typeof useI18n>["t"],
  formats: ReturnType<typeof useI18n>["formats"],
): EvidenceRow[] {
  const storage = detail.storage;
  const header = detail.header;
  const detailRatio = storage.compressionRatio
    ?? compressionRatio(header.uncompressedBytes, header.compressedBytes);
  const ratioValue = detailRatio === null || detailRatio === undefined
    ? t("inspector.notReported")
    : formats.ratio(header.uncompressedBytes, header.compressedBytes);
  return [
    {
      term: t("inspector.codec"),
      rank: "lead",
      value: {
        kind: "rendered",
        label: storage.codec,
        content: <StorageCodecTag codec={storage.codec} />,
      },
    },
    {
      term: t("pages.detailCompressionApplied"),
      value: {
        kind: "text",
        value: t(storage.compressionApplied ? "pages.detailYes" : "pages.detailNo"),
      },
    },
    {
      term: t("overview.compressionRatio"),
      value: {
        kind: "rendered",
        label: ratioValue,
        content: <CompressionRatioIndicator ratio={detailRatio} value={ratioValue} />,
      },
    },
    {
      term: t("pages.detailSampledBytes"),
      value: { kind: "bytes", value: storage.sampledBytes },
    },
    {
      term: t("pages.detailSampleStatus"),
      rank: "trace",
      value: {
        kind: "text",
        value: t(storage.sampleTruncated
          ? "pages.detailSampleTruncated"
          : "pages.detailSampleComplete"),
      },
    },
  ];
}

/**
 * One auxiliary structure's availability, read as evidence rather than as an
 * alarm.
 *
 * `NotPresent` is the format saying it wrote no such structure — nothing was
 * refused, lost, or left unread — so it renders as an absent reading. Only
 * `Loaded` is a positive state; `NotLoaded` is a bound this Session has not
 * crossed, which is the system working and therefore plain text.
 */
function availabilityRow(
  term: string,
  state: ColumnChunk["columnIndex"],
  t: ReturnType<typeof useI18n>["t"],
): EvidenceRow {
  if (state === "NotPresent") {
    return { term, value: { kind: "missing", label: t(availabilityKey[state]) } };
  }
  if (state === "Loaded") {
    return {
      term,
      value: { kind: "status", tone: "positive", label: t(availabilityKey[state]) },
    };
  }
  return { term, value: { kind: "text", value: t(availabilityKey[state]) } };
}

function EvidencePath({ items }: { items: string[] }) {
  const { t } = useI18n();
  return (
    <div className="evidence-path">
      <div className="eyebrow">{t("evidence.title")}</div>
      <ol className="evidence-path__trail">
        {items.map((item, index) => (
          <li key={`${index}-${item}`}>
            <span aria-hidden="true">{index + 1}</span>
            <strong>{item}</strong>
          </li>
        ))}
      </ol>
      <p>
        <i className="evidence-dot observed" />
        {t("evidence.disclaimer")}
      </p>
    </div>
  );
}

export function parquetPageKindLabel(
  kind: ParquetPage["kind"],
  t: ReturnType<typeof useI18n>["t"],
) {
  return t(parquetPageKindMessageKey(kind));
}

export function parquetRowRangeSourceLabel(
  source: ParquetPage["rowRangeSource"],
  t: ReturnType<typeof useI18n>["t"],
) {
  return t(parquetRowRangeSourceMessageKey(source));
}
