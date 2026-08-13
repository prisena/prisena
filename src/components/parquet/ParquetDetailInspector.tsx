import type { ReactNode } from "react";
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
import { Panel } from "../Panel";
import {
  StorageCodecTag,
  StorageEncodingTag,
  StorageTypeTag,
} from "../StorageSemantics";
import {
  CompressionRatioIndicator,
  SortingDirectionLabel,
} from "../StorageEvidenceSemantics";
import { DefinitionRows } from "../primitives/DefinitionRows";
import { Tag } from "../primitives/Tag";
import {
  VirtualTable,
  type VirtualColumn,
} from "../VirtualTable";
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
      cardCount={4}
      kicker={t("inspector.rowGroupColumnKicker", {
        rowGroup: chunk.rowGroup,
        column: chunk.ordinal,
      })}
      title={chunk.path}
      cards={(
        <>
          <ParquetDetailCard
            icon="columnChunk"
            tone="column"
            title={t("inspector.identityEncoding")}
            subtitle={t("inspector.nativeColumnChunk")}
          >
            <DefinitionRows
              rows={[
                [t("inspector.physical"), <StorageTypeTag value={chunk.physicalType} layer="physical" />],
                [t("inspector.logical"), <StorageTypeTag value={chunk.logicalType} layer="logical" />],
                [t("inspector.codec"), <StorageCodecTag codec={chunk.codec} />],
                [
                  t("inspector.encodings"),
                  chunk.encodings.length
                    ? (
                        <span className="storage-encoding-list">
                          {chunk.encodings.map((encoding) => (
                            <StorageEncodingTag key={encoding} encoding={encoding} />
                          ))}
                        </span>
                      )
                    : t("inspector.notReported"),
                ],
              ]}
            />
          </ParquetDetailCard>
          <ParquetDetailCard
            icon="results"
            tone="data"
            title={t("inspector.statistics")}
            subtitle={t("inspector.footerStatistics")}
          >
            <DefinitionRows
              rows={[
                [t("inspector.values"), formats.number(chunk.values)],
                [
                  t("inspector.nulls"),
                  chunk.nullCount === null
                    ? t("inspector.notReported")
                    : formats.number(chunk.nullCount),
                ],
                [t("inspector.minimum"), <ReportedEvidence value={chunk.min} />],
                [t("inspector.maximum"), <ReportedEvidence value={chunk.max} />],
              ]}
            />
          </ParquetDetailCard>
          <ParquetDetailCard
            icon="dataFile"
            tone="file"
            title={t("inspector.physicalLayout")}
            subtitle={t("overview.distinctByteSemantics")}
          >
            <DefinitionRows
              rows={[
                [t("inspector.compressed"), formats.bytes(chunk.compressedBytes)],
                [t("inspector.uncompressed"), formats.bytes(chunk.uncompressedBytes)],
                [
                  t("inspector.compression"),
                  <CompressionRatioIndicator
                    ratio={compressionRatio(
                      chunk.uncompressedBytes,
                      chunk.compressedBytes,
                    )}
                    value={formats.ratio(chunk.uncompressedBytes, chunk.compressedBytes)}
                  />,
                ],
                [t("inspector.dataOffset"), formats.bytes(chunk.dataOffset)],
              ]}
            />
          </ParquetDetailCard>
          <ParquetDetailCard
            icon="schema"
            tone="schema"
            title={t("inspector.auxiliaryStructures")}
            subtitle={t("overview.availabilityNotLoadState")}
          >
            <DefinitionRows
              rows={[
                [
                  t("overview.columnIndex"),
                  <AvailabilityState value={chunk.columnIndex} />,
                ],
                [
                  t("overview.offsetIndex"),
                  <AvailabilityState value={chunk.offsetIndex} />,
                ],
                [
                  t("overview.bloomFilter"),
                  <AvailabilityState value={chunk.bloomFilter} />,
                ],
              ]}
            />
          </ParquetDetailCard>
        </>
      )}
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
      cardCount={3}
      kicker={t("inspector.parquetStructure")}
      title={t("inspector.rowGroup", { rowGroup: group.ordinal })}
      cards={(
        <>
          <ParquetDetailCard
            icon="rowGroup"
            tone="row-group"
            title={t("inspector.structure")}
            subtitle={t("inspector.nativeRowGroup")}
          >
            <DefinitionRows
              rows={[
                [t("inspector.rows"), formats.number(group.rows)],
                [t("inspector.columns"), formats.number(group.columns)],
                [
                  t("inspector.sorting"),
                  group.sortKey
                    ? <SortingDirectionLabel value={group.sortKey} />
                    : t("inspector.notReported"),
                ],
              ]}
            />
          </ParquetDetailCard>
          <ParquetDetailCard
            icon="dataFile"
            tone="file"
            title={t("inspector.physicalLayout")}
            subtitle={t("overview.distinctByteSemantics")}
          >
            <DefinitionRows
              rows={[
                [t("inspector.compressed"), formats.bytes(group.compressedBytes)],
                [t("inspector.uncompressed"), formats.bytes(group.uncompressedBytes)],
                [
                  t("inspector.compression"),
                  <CompressionRatioIndicator
                    ratio={compressionRatio(
                      group.uncompressedBytes,
                      group.compressedBytes,
                    )}
                    value={formats.ratio(group.uncompressedBytes, group.compressedBytes)}
                  />,
                ],
                [t("inspector.totalByteSize"), formats.bytes(group.totalByteSize)],
                [t("inspector.fileOffset"), formats.bytes(group.offset)],
              ]}
            />
          </ParquetDetailCard>
          <ParquetDetailCard
            icon="schema"
            tone="schema"
            title={t("inspector.auxiliaryStructures")}
            subtitle={t("inspector.rowGroupCoverage")}
          >
            <DefinitionRows
              rows={[
                [t("inspector.indexCoverage"), formatCoverage(group.indexCoverage)],
                [t("inspector.bloomCoverage"), formatCoverage(group.bloomCoverage)],
              ]}
            />
          </ParquetDetailCard>
        </>
      )}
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
  const rowRange = page.rowCount === 0
    ? t("pages.zeroRows")
    : page.firstRowIndex !== undefined && page.rowCount !== undefined
    ? t("pages.rowRangeValue", {
        first: formats.number(page.firstRowIndex),
        last: formats.number(page.firstRowIndex + page.rowCount - 1),
      })
    : t("pages.notApplicable");

  return (
    <ParquetDetailSurface
      embedded={embedded}
      icon="page"
      tone="page"
      semanticLabel={t("surface.metadata")}
      cardCount={4}
      kicker={t("pages.pageKicker", {
        rowGroup: page.rowGroup,
        column: page.column,
      })}
      title={t("pages.pageTitle", {
        ordinal: page.ordinal,
        kind: pageKind,
      })}
      cards={(
        <>
          <ParquetDetailCard
            icon="page"
            tone="page"
            title={t("pages.identity")}
            subtitle={t("pages.physicalOrdinalNote")}
          >
            <DefinitionRows
              rows={[
                [t("pages.columnPath"), <EvidenceCode value={columnPath ?? t("pages.columnOrdinal", { column: page.column })} />],
                [t("pages.physicalOrdinal"), formats.number(page.ordinal)],
                [
                  t("pages.dataPageOrdinal"),
                  page.dataPageOrdinal === undefined
                    ? t("pages.notApplicable")
                    : formats.number(page.dataPageOrdinal),
                ],
                [t("pages.kind"), <ParquetPageKindBadge kind={page.kind} />],
                [
                  t("pages.encoding"),
                  page.encoding
                    ? <StorageEncodingTag encoding={page.encoding} />
                    : t("inspector.notReported"),
                ],
              ]}
            />
          </ParquetDetailCard>
          <ParquetDetailCard
            icon="dataFile"
            tone="file"
            title={t("pages.physicalLayout")}
            subtitle={t("pages.pageHeaderEvidence")}
          >
            <DefinitionRows
              rows={[
                [t("pages.fileOffset"), formats.bytes(page.offset)],
                [t("pages.headerBytes"), formats.bytes(page.headerBytes)],
                [t("pages.compressedBytes"), formats.bytes(page.compressedBytes)],
                [t("pages.uncompressedBytes"), formats.bytes(page.uncompressedBytes)],
                [
                  t("overview.compressionRatio"),
                  <CompressionRatioIndicator
                    ratio={compressionRatio(
                      page.uncompressedBytes,
                      page.compressedBytes,
                    )}
                    value={formats.ratio(
                      page.uncompressedBytes,
                      page.compressedBytes,
                    )}
                  />,
                ],
              ]}
            />
          </ParquetDetailCard>
          <ParquetDetailCard
            icon="results"
            tone="data"
            title={t("pages.rowEvidence")}
            subtitle={t("pages.rowEvidenceNote")}
          >
            <DefinitionRows
              rows={[
                [
                  t("pages.values"),
                  page.numValues === undefined
                    ? t("inspector.notReported")
                    : formats.number(page.numValues),
                ],
                [
                  t("pages.rows"),
                  page.numRows === undefined
                    ? t("inspector.notReported")
                    : formats.number(page.numRows),
                ],
                [
                  t("pages.nulls"),
                  page.numNulls === undefined
                    ? t("inspector.notReported")
                    : formats.number(page.numNulls),
                ],
                [t("pages.logicalRowRange"), rowRange],
                [t("pages.rowRangeSource"), parquetRowRangeSourceLabel(page.rowRangeSource, t)],
              ]}
            />
          </ParquetDetailCard>
          <ParquetDetailCard
            icon="preview"
            tone="data"
            title={t("pages.inlinePreview")}
            subtitle={t("preview.pageEvidenceSubtitle")}
          >
            <DefinitionRows
              rows={[
                [
                  t("pages.previewAvailability"),
                  page.previewAvailable
                    ? t("pages.previewAvailable")
                    : t("pages.previewUnavailable"),
                ],
                ...(page.previewUnavailableReason
                  ? [[t("pages.previewUnavailableReason"), page.previewUnavailableReason] as [string, ReactNode]]
                  : []),
              ]}
            />
          </ParquetDetailCard>
        </>
      )}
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

function pagePayloadLayoutColumns(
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
      accessibilityLabel: t("pages.detailLayer"),
      render: (section) => pageLayoutKindLabel(section.kind, t),
    },
    {
      key: "encoding",
      label: t("pages.detailEncoding"),
      width: 150,
      minWidth: 110,
      maxWidth: 220,
      sortValue: (section) => section.encoding,
      accessibilityLabel: t("pages.detailEncoding"),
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
      accessibilityLabel: t("pages.detailPayloadOffset"),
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
      accessibilityLabel: t("pages.detailByteLength"),
      render: (section) => formats.bytes(section.byteLength),
    },
    {
      key: "encoded-prefix",
      label: t("pages.detailEncodedPrefix"),
      width: 290,
      minWidth: 180,
      maxWidth: 560,
      grow: 1,
      accessibilityLabel: t("pages.detailEncodedPrefix"),
      render: (section) => section.encodedPrefixHex
        ? <code className={`parquet-page-detail__hex-inline ${pagePayloadSectionClass(section.kind)}`}>{section.encodedPrefixHex}</code>
        : t("inspector.notReported"),
    },
  ];
}

function PageDetailWarnings({ detail }: { detail: ParquetPageDetail }) {
  const { t } = useI18n();
  return (
    <details className="parquet-evidence-warnings">
      <summary>{t("preview.warnings", { count: detail.warnings.length })}</summary>
      <ul>
        {detail.warnings.map((warning, index) => (
          <li key={`${index}-${warning}`}>{warning}</li>
        ))}
      </ul>
    </details>
  );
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
      className={[
        "parquet-page-detail__value-provenance",
        compact ? "is-context-rail" : "",
      ].filter(Boolean).join(" ")}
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
            <i aria-hidden="true">→</i>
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
            <i aria-hidden="true">→</i>
            <span className="is-decision">
              <small>{t("pages.detailValueDecision")}</small>
              <code>{t("pages.detailValueProvenanceDefinitions")}</code>
            </span>
            <i aria-hidden="true">→</i>
          </>
        )}
        <span className="is-values">
          <small>{t("pages.detailValueStream")}</small>
          <StorageEncodingTag encoding={valueEncoding} />
        </span>
        <i aria-hidden="true">→</i>
        <span className="is-decoded">
          <small>{t("pages.detailDecodedOutput")}</small>
          <code>{detail.physicalType}</code>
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
      accessibilityLabel: t("pages.detailLevelPosition"),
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
      accessibilityLabel: t("pages.detailRepetitionLevel"),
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
      accessibilityLabel: t("pages.detailDefinitionLevel"),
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
      accessibilityLabel: t("pages.detailPhysicalValueOrdinal"),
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
      accessibilityLabel: t("pages.detailDecodedPhysicalValue"),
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
  const storage = detail.storage;
  const layoutColumns = pagePayloadLayoutColumns(formats, t);
  const decodedColumns = decodedEntryColumns(detail, formats, t);
  const decoded = detail.decodedEntries;
  const detailRatio = storage.compressionRatio
    ?? compressionRatio(header.uncompressedBytes, header.compressedBytes);
  const ratioValue = detailRatio === null || detailRatio === undefined
    ? t("inspector.notReported")
    : formats.ratio(header.uncompressedBytes, header.compressedBytes);

  return (
    <ParquetDetailSurface
      embedded={embedded}
      icon="pageData"
      tone="page"
      semanticLabel={t("surface.metadata")}
      cardCount={4}
      kicker={t("pages.detailKicker", {
        rowGroup: detail.rowGroup,
        column: detail.column,
      })}
      title={t("pages.detailTitle", {
        ordinal: detail.page,
        kind: parquetPageKindLabel(header.kind, t),
      })}
      cards={(
        <>
          <ParquetDetailCard
            icon="pageData"
            tone="page"
            title={t("pages.detailIdentity")}
            subtitle={t("pages.detailIdentityNote")}
          >
            <DefinitionRows
              rows={[
                [t("pages.kind"), <ParquetPageKindBadge kind={header.kind} />],
                [t("pages.columnPath"), <EvidenceCode value={detail.columnPath} />],
                [t("inspector.physical"), <StorageTypeTag value={detail.physicalType} layer="physical" />],
                [t("pages.detailMaxRepetitionLevel"), formats.number(detail.maxRepetitionLevel)],
                [t("pages.detailMaxDefinitionLevel"), formats.number(detail.maxDefinitionLevel)],
              ]}
            />
          </ParquetDetailCard>
          <ParquetDetailCard
            icon="page"
            tone="page"
            title={t("pages.detailHeader")}
            subtitle={t("pages.detailHeaderNote")}
          >
            <DefinitionRows
              rows={pageHeaderRows(detail, formats.number, formats.bytes, t)}
            />
          </ParquetDetailCard>
          <ParquetDetailCard
            icon="dataFile"
            tone="file"
            title={t("pages.detailStorage")}
            subtitle={t("pages.detailStorageNote")}
          >
            <DefinitionRows
              rows={[
                [t("inspector.codec"), <StorageCodecTag codec={storage.codec} />],
                [
                  t("pages.detailCompressionApplied"),
                  t(storage.compressionApplied ? "pages.detailYes" : "pages.detailNo"),
                ],
                [
                  t("overview.compressionRatio"),
                  <CompressionRatioIndicator ratio={detailRatio} value={ratioValue} />,
                ],
                [t("pages.detailSampledBytes"), formats.bytes(storage.sampledBytes)],
                [
                  t("pages.detailSampleStatus"),
                  t(storage.sampleTruncated
                    ? "pages.detailSampleTruncated"
                    : "pages.detailSampleComplete"),
                ],
              ]}
            />
          </ParquetDetailCard>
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
        </>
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
            <details className="parquet-evidence-warnings">
              <summary>{t("preview.warnings", { count: detail.warnings.length })}</summary>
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

function pageHeaderRows(
  detail: ParquetPageDetail,
  formatNumber: (value: number) => string,
  formatBytes: (value: number) => string,
  t: ReturnType<typeof useI18n>["t"],
): Array<[string, ReactNode]> {
  const header = detail.header;
  return [
    [t("pages.fileOffset"), <EvidenceCode value={formatBytes(header.fileOffset)} />],
    [t("pages.headerBytes"), formatBytes(header.headerBytes)],
    ...(header.valueEncoding
      ? [[t("pages.detailValueEncoding"), <StorageEncodingTag encoding={header.valueEncoding} />] as [string, ReactNode]]
      : []),
    ...(header.repetitionLevelEncoding
      ? [[t("pages.detailRepetitionEncoding"), <StorageEncodingTag encoding={header.repetitionLevelEncoding} />] as [string, ReactNode]]
      : []),
    ...(header.definitionLevelEncoding
      ? [[t("pages.detailDefinitionEncoding"), <StorageEncodingTag encoding={header.definitionLevelEncoding} />] as [string, ReactNode]]
      : []),
    ...(header.numValues === undefined
      ? []
      : [[t("pages.values"), formatNumber(header.numValues)] as [string, ReactNode]]),
    ...(header.numRows === undefined
      ? []
      : [[t("pages.rows"), formatNumber(header.numRows)] as [string, ReactNode]]),
    ...(header.numNulls === undefined
      ? []
      : [[t("pages.nulls"), formatNumber(header.numNulls)] as [string, ReactNode]]),
    ...(header.crc === undefined
      ? []
      : [[t("pages.detailCrc"), <EvidenceCode value={formatNumber(header.crc)} />] as [string, ReactNode]]),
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
    totalBytes: detail.header.compressedBytes,
    sampleTruncated: detail.storage.sampleTruncated,
    codec: detail.storage.codec,
  };
}

type PagePayloadSegmentKind = ParquetPageLayoutKind | "compressed" | "unmapped";

interface PagePayloadHexSegment {
  kind: PagePayloadSegmentKind;
  value: string;
}

function PagePayloadHexEvidence({
  detail,
  inspectButtonId,
  onInspect,
}: {
  detail: ParquetPageDetail;
  inspectButtonId: string;
  onInspect(): void;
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
        <button id={inspectButtonId} type="button" onClick={onInspect}>
          {t("pages.byteViewerInspect")}
          <span aria-hidden="true">›</span>
        </button>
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
      cardCount={overview ? 2 : 1}
      kicker={t("inspector.inspectionAnchor")}
      title={overview?.sourceName ?? t("inspector.nothingSelected")}
      cards={overview
        ? (
            <>
              <ParquetDetailCard
                icon="parquet"
                tone="file"
                title={t("inspector.targetIdentity")}
                subtitle={t("inspector.revisionScope")}
              >
                <DefinitionRows
                  rows={[
                    [
                      t("inspector.revision"),
                      <EvidenceCode value={overview.sourceRevision} />,
                    ],
                    [t("inspector.binding"), t("overview.verified")],
                    [t("overview.parquetVersion"), overview.parquetVersion],
                    [t("overview.createdBy"), overview.createdBy],
                  ]}
                />
              </ParquetDetailCard>
              <ParquetDetailCard
                icon="rowGroup"
                tone="row-group"
                title={t("inspector.structure")}
                subtitle={t("inspector.parquetFooterEvidence")}
              >
                <DefinitionRows
                  rows={[
                    [t("inspector.rows"), formats.number(overview.rowCount)],
                    [t("overview.rowGroups"), formats.number(overview.rowGroupCount)],
                    [
                      t("overview.leafColumns"),
                      formats.number(overview.leafColumnCount),
                    ],
                    [t("inspector.footer"), formats.bytes(overview.footerBytes)],
                  ]}
                />
              </ParquetDetailCard>
            </>
          )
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

function AvailabilityState({ value }: { value: ColumnChunk["columnIndex"] }) {
  const { t } = useI18n();
  const key: Record<ColumnChunk["columnIndex"], MessageKey> = {
    Loaded: "availability.loaded",
    NotLoaded: "availability.notLoaded",
    NotPresent: "availability.notPresent",
  };
  return (
    <span className={`availability availability--${value.toLowerCase()}`}>
      <i aria-hidden="true" />
      {t(key[value])}
    </span>
  );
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
