import type { ReactNode } from "react";
import { useI18n, type MessageKey } from "../../i18n";
import type {
  ColumnChunk,
  InspectorActions,
  InspectorData,
  InspectorUiState,
  ParquetInspectorData,
  ParquetPage,
  RowGroup,
} from "../../types";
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
                [t("pages.kind"), pageKind],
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
            icon="query"
            tone="data"
            title={t("pages.inlinePreview")}
            subtitle={t("preview.notRunShort")}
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
