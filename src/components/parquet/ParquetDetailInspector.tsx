import { Fragment, type ReactNode } from "react";
import { useI18n, type MessageKey } from "../../i18n";
import type {
  ColumnChunk,
  InspectorActions,
  InspectorData,
  InspectorUiState,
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
  const Surface = embedded ? "section" : "aside";
  return (
    <Surface className={`detail-inspector parquet-detail-inspector ${embedded ? "is-page" : ""}`}>
      <InspectorHeader
        kicker={t("inspector.rowGroupColumnKicker", {
          rowGroup: chunk.rowGroup,
          column: chunk.ordinal,
        })}
        title={chunk.path}
      />
      <InspectorSection
        title={t("inspector.identityEncoding")}
        note={t("inspector.nativeColumnChunk")}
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
      <InspectorSection
        title={t("inspector.statistics")}
        note={t("inspector.footerStatistics")}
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
      <InspectorSection
        title={t("inspector.physicalLayout")}
        note={t("overview.distinctByteSemantics")}
        rows={[
          [t("inspector.compressed"), formats.bytes(chunk.compressedBytes)],
          [t("inspector.uncompressed"), formats.bytes(chunk.uncompressedBytes)],
          [
            t("inspector.compression"),
            <CompressionRatioIndicator
              ratio={chunk.compressedBytes === 0
                ? null
                : chunk.uncompressedBytes / chunk.compressedBytes}
              value={formats.ratio(chunk.uncompressedBytes, chunk.compressedBytes)}
            />,
          ],
          [t("inspector.dataOffset"), formats.bytes(chunk.dataOffset)],
        ]}
      />
      <InspectorSection
        title={t("inspector.auxiliaryStructures")}
        note={t("overview.availabilityNotLoadState")}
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
      <EvidencePath
        items={[
          t("evidence.parquetFooter"),
          t("inspector.rowGroup", { rowGroup: chunk.rowGroup }),
          t("evidence.columnChunk", { path: chunk.path }),
        ]}
      />
    </Surface>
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
  const Surface = embedded ? "section" : "aside";
  return (
    <Surface className={`detail-inspector parquet-detail-inspector ${embedded ? "is-page" : ""}`}>
      <InspectorHeader
        kicker={t("inspector.parquetStructure")}
        title={t("inspector.rowGroup", { rowGroup: group.ordinal })}
      />
      <InspectorSection
        title={t("inspector.structure")}
        note={t("inspector.nativeRowGroup")}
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
      <InspectorSection
        title={t("inspector.physicalLayout")}
        note={t("overview.distinctByteSemantics")}
        rows={[
          [t("inspector.compressed"), formats.bytes(group.compressedBytes)],
          [t("inspector.uncompressed"), formats.bytes(group.uncompressedBytes)],
          [
            t("inspector.compression"),
            <CompressionRatioIndicator
              ratio={group.compressedBytes === 0
                ? null
                : group.uncompressedBytes / group.compressedBytes}
              value={formats.ratio(group.uncompressedBytes, group.compressedBytes)}
            />,
          ],
          [t("inspector.totalByteSize"), formats.bytes(group.totalByteSize)],
          [t("inspector.fileOffset"), formats.bytes(group.offset)],
        ]}
      />
      <InspectorSection
        title={t("inspector.auxiliaryStructures")}
        note={t("inspector.rowGroupCoverage")}
        rows={[
          [t("inspector.indexCoverage"), formatCoverage(group.indexCoverage)],
          [t("inspector.bloomCoverage"), formatCoverage(group.bloomCoverage)],
        ]}
      />
      {showColumnsAction && (
        <div className="detail-inspector__actions">
          <button
            type="button"
            onClick={() => actions.selectSection("columns")}
          >
            {t("inspector.inspectColumnChunks")}
          </button>
        </div>
      )}
      <EvidencePath
        items={[
          t("evidence.parquetFooter"),
          t("inspector.rowGroup", { rowGroup: group.ordinal }),
        ]}
      />
    </Surface>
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
  const Surface = embedded ? "section" : "aside";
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
    <Surface className={`detail-inspector parquet-detail-inspector ${embedded ? "is-page" : ""}`}>
      <InspectorHeader
        kicker={t("pages.pageKicker", {
          rowGroup: page.rowGroup,
          column: page.column,
        })}
        title={t("pages.pageTitle", {
          ordinal: page.ordinal,
          kind: pageKind,
        })}
      />
      <InspectorSection
        title={t("pages.identity")}
        note={t("pages.physicalOrdinalNote")}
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
      <InspectorSection
        title={t("pages.physicalLayout")}
        note={t("pages.pageHeaderEvidence")}
        rows={[
          [t("pages.fileOffset"), formats.bytes(page.offset)],
          [t("pages.headerBytes"), formats.bytes(page.headerBytes)],
          [t("pages.compressedBytes"), formats.bytes(page.compressedBytes)],
          [t("pages.uncompressedBytes"), formats.bytes(page.uncompressedBytes)],
        ]}
      />
      <InspectorSection
        title={t("pages.rowEvidence")}
        note={t("pages.rowEvidenceNote")}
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
      <InspectorSection
        title={t("pages.inlinePreview")}
        note={t("preview.notRunShort")}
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
      <EvidencePath
        items={[
          t("evidence.sourceRevision"),
          t("inspector.rowGroup", { rowGroup: page.rowGroup }),
          t("evidence.columnChunk", { path: columnPath ?? t("pages.columnOrdinal", { column: page.column }) }),
          t("evidence.parquetPageHeader", { ordinal: page.ordinal }),
        ]}
      />
    </Surface>
  );
}

function DocumentDetails({ data }: { data: InspectorData }) {
  const { formats, t } = useI18n();
  const overview = data.overview;
  return (
    <aside className="detail-inspector parquet-detail-inspector">
      <InspectorHeader
        kicker={t("inspector.inspectionAnchor")}
        title={overview?.sourceName ?? t("inspector.nothingSelected")}
      />
      {overview ? (
        <>
          <InspectorSection
            title={t("inspector.targetIdentity")}
            note={t("inspector.revisionScope")}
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
          <InspectorSection
            title={t("inspector.structure")}
            note={t("inspector.parquetFooterEvidence")}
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
          <EvidencePath
            items={[
              t("evidence.sourceRevision"),
              t("evidence.parquetFooter"),
            ]}
          />
        </>
      ) : (
        <p className="muted inspector-empty">{t("inspector.emptyMessage")}</p>
      )}
    </aside>
  );
}

function InspectorHeader({ kicker, title }: { kicker: string; title: string }) {
  const { t } = useI18n();
  return (
    <div className="inspector-header">
      <div className="inspector-header__copy">
        <span className="inspector-header__kicker">{kicker}</span>
        <h2>{title}</h2>
      </div>
      <span className="panel__semantic-label panel__semantic-label--metadata">
        {t("surface.metadata")}
      </span>
    </div>
  );
}

function InspectorSection({
  title,
  note,
  rows,
}: {
  title: string;
  note: string;
  rows: Array<[string, ReactNode]>;
}) {
  return (
    <section className="detail-inspector__section">
      <div className="detail-inspector__section-heading">
        <h3>{title}</h3>
        <span>{note}</span>
      </div>
      <dl className="definition-rows">
        {rows.map(([term, value]) => (
          <Fragment key={term}>
            <dt>{term}</dt>
            <dd>{value}</dd>
          </Fragment>
        ))}
      </dl>
    </section>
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

function formatCoverage(value: number) {
  return `${Math.round(value * 100)}%`;
}

export function parquetPageKindLabel(
  kind: ParquetPage["kind"],
  t: ReturnType<typeof useI18n>["t"],
) {
  const keys: Record<ParquetPage["kind"], MessageKey> = {
    dictionary: "pages.kindDictionary",
    dataPageV1: "pages.kindDataV1",
    dataPageV2: "pages.kindDataV2",
    index: "pages.kindIndex",
    unknown: "pages.kindUnknown",
  };
  return t(keys[kind]);
}

export function parquetRowRangeSourceLabel(
  source: ParquetPage["rowRangeSource"],
  t: ReturnType<typeof useI18n>["t"],
) {
  const keys: Record<ParquetPage["rowRangeSource"], MessageKey> = {
    offsetIndex: "pages.rowSourceOffsetIndex",
    pageHeader: "pages.rowSourcePageHeader",
    flatValueCount: "pages.rowSourceFlatValueCount",
    unknown: "pages.rowSourceUnknown",
  };
  return t(keys[source]);
}
