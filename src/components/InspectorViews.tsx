import {
  Fragment,
  useEffect,
  useMemo,
  useRef,
  useState,
  type RefObject,
  type ReactNode,
} from "react";
import { useI18n, type MessageKey } from "../i18n";
import { pageWindow } from "../shared/paging";
import type {
  ArrowBatchSummary,
  ColumnChunk,
  FileOverview,
  InspectorActions,
  InspectorData,
  InspectorErrorCategory,
  InspectorUiState,
  ParquetFileOverview,
  ParquetInspectorData,
  QueryResult,
  RowGroup,
  SchemaField,
  SectionKey,
} from "../types";
import { EvidenceCellValue } from "./EvidenceCellValue";
import { Panel } from "./Panel";
import { Pager } from "./Pager";
import { compressionRatio } from "./parquet/parquetModel";
import { PlanPane } from "./plan/PlanPane";
import { DrillLink } from "./primitives/DrillLink";
import { FolderGlyph } from "./primitives/FolderGlyph";
import { StructureLedger } from "./primitives/StructureLedger";
import { TargetHeader } from "./primitives/TargetHeader";
import type { EvidenceRow } from "./primitives/structureEvidence";
import { OverviewMetricStrip } from "./primitives/OverviewMetrics";
import { DataActionButton } from "./primitives/DataActionButton";
import { Spinner } from "./primitives/Spinner";
import { WorkbenchIcon } from "./primitives/WorkbenchIcon";
import { Tag } from "./primitives/Tag";
import { SqlEditor, sqlCompletionFields } from "./SqlEditor";
import { TABLE_HEIGHT } from "./tableGeometry";
import {
  CompressionRatioIndicator,
  SortingDirectionLabel,
} from "./StorageEvidenceSemantics";
import {
  StorageCodecEncodingSummary,
  StorageCodecTag,
  StorageTypePair,
  StorageTypeTag,
} from "./StorageSemantics";
import {
  VirtualTable,
  type ViewportHeight,
  type VirtualColumn,
} from "./VirtualTable";

const sections: Array<{ key: SectionKey; shortKey: MessageKey }> = [
  { key: "overview", shortKey: "nav.overview" },
  { key: "schema", shortKey: "nav.schema" },
  { key: "row-groups", shortKey: "nav.rowGroups" },
  { key: "columns", shortKey: "nav.columns" },
  { key: "query", shortKey: "nav.query" },
  { key: "plan", shortKey: "nav.plans" },
  { key: "results", shortKey: "nav.results" },
  { key: "arrow", shortKey: "nav.arrow" },
];

export function AppChrome({
  compact = false,
  center,
  actions,
}: {
  compact?: boolean;
  center?: ReactNode;
  actions?: ReactNode;
}) {
  const { t } = useI18n();
  return (
    <header
      className={`app-chrome ${compact ? "is-compact" : ""}`}
      data-tauri-drag-region="deep"
    >
      <div className="app-chrome__native-controls" aria-hidden="true" />
      <div className="app-chrome__identity">
        <div>
          <strong>{t("app.title")}</strong>
          <span className="prototype-label">{t("app.prototypeLabel")}</span>
        </div>
      </div>
      <div className="app-chrome__center">{center}</div>
      <div className="app-chrome__actions" role="toolbar" aria-label={t("commandCenter.groupActions")}>
        {actions}
      </div>
    </header>
  );
}

/**
 * The state before any target exists. Split from the header it used to share a
 * component with: one is a picker for nothing-open-yet, the other is the
 * identity of something already open, and only the second is format-agnostic.
 */
export function EmptySource({
  onOpen,
  busy,
}: {
  onOpen(): void;
  busy: boolean;
}) {
  const { t } = useI18n();
  return (
    <div className="empty-source">
      <div className="empty-source__icon"><FileGlyph /></div>
      <h2>{t("source.emptyTitle")}</h2>
      <p>{t("source.emptyDescription")}</p>
      <button className="primary-button" onClick={onOpen} disabled={busy}>
        {busy ? <Spinner /> : <FolderGlyph />} {t("source.chooseParquet")}
      </button>
    </div>
  );
}

export function OverviewPanel({
  overview,
  onOpenSchema,
  onOpenRowGroups,
}: {
  overview: ParquetFileOverview;
  /**
   * Where the two structural readings lead. Callbacks rather than routes, so
   * this module keeps knowing nothing about routing.
   */
  onOpenSchema?(): void;
  onOpenRowGroups?(): void;
}) {
  const { formats, t } = useI18n();
  const remoteAccess = overview.sourceAccess?.kind === "remote"
    ? overview.sourceAccess
    : null;
  const remoteSummary = overview.remoteReadSummary;
  const compression = compressionRatio(
    overview.uncompressedBytes,
    overview.compressedBytes,
  );
  const compressionValue = formats.ratio(
    overview.uncompressedBytes,
    overview.compressedBytes,
  );
  const compressionDetail = t("overview.compressedDetail", {
    ratio: compressionValue,
  });
  return (
    <div className="overview-panel">
      <TargetHeader overview={overview} />
      <OverviewMetricStrip
        metrics={[
          {
            id: "rows",
            icon: "results",
            tone: "data",
            label: t("overview.rows"),
            value: formats.compact(overview.rowCount),
            detail: formats.number(overview.rowCount),
          },
          {
            id: "row-groups",
            icon: "rowGroup",
            tone: "row-group",
            label: t("overview.rowGroups"),
            value: formats.number(overview.rowGroupCount),
            detail: t("overview.footerMetadata"),
            action: onOpenRowGroups && {
              label: t("overview.openRowGroups", {
                count: formats.number(overview.rowGroupCount),
              }),
              onActivate: onOpenRowGroups,
            },
          },
          {
            id: "leaf-columns",
            icon: "schema",
            tone: "schema",
            label: t("overview.leafColumns"),
            value: formats.number(overview.leafColumnCount),
            detail: t("overview.physicalLeaves"),
            action: onOpenSchema && {
              label: t("overview.openSchema", {
                count: formats.number(overview.leafColumnCount),
              }),
              onActivate: onOpenSchema,
            },
          },
          {
            id: "file-size",
            icon: "parquet",
            tone: "file",
            label: t("overview.fileSize"),
            value: formats.bytes(overview.fileSize),
            detail: compressionDetail,
            detailContent: (
              <span className="overview-metric__compression-detail">
                <span>{t("overview.compressionRatio")}</span>
                <CompressionRatioIndicator
                  ratio={compression}
                  value={compressionValue}
                />
              </span>
            ),
          },
        ]}
      />
      <StructureLedger
        label={t("overview.ledgerLabel", { source: overview.sourceName })}
        groups={[
          {
            id: "overview-format",
            icon: "parquet",
            tone: "file",
            title: t("overview.format"),
            subtitle: t("overview.observedFromFooter"),
            rows: [
              {
                term: t("overview.parquetVersion"),
                rank: "lead",
                value: { kind: "text", value: overview.parquetVersion },
              },
              { term: t("overview.createdBy"), value: { kind: "code", value: overview.createdBy } },
              {
                term: t("overview.footer"),
                value: overview.footerBytes
                  ? { kind: "bytes", value: overview.footerBytes }
                  : { kind: "text", value: t("overview.available") },
              },
              {
                term: t("overview.observed"),
                rank: "trace",
                value: { kind: "text", value: overview.modifiedAt },
              },
            ],
          },
          {
            id: "overview-indexes",
            icon: "columnChunk",
            tone: "column",
            title: t("overview.encodingIndexes"),
            subtitle: t("overview.availabilityNotLoadState"),
            rows: [
              {
                term: t("overview.codec"),
                rank: "lead",
                value: overview.codecSummary.length
                  ? {
                      kind: "rendered",
                      label: overview.codecSummary.join(", "),
                      content: <StorageCodecEncodingSummary values={overview.codecSummary} />,
                    }
                  : { kind: "text", value: t("overview.fromChunks") },
              },
              // Presence of an index is not good or bad news, so it stays plain
              // text rather than borrowing success or warning semantics.
              presenceRow(t("overview.columnIndex"), overview.hasColumnIndex, t),
              presenceRow(t("overview.offsetIndex"), overview.hasOffsetIndex, t),
              presenceRow(t("overview.bloomFilter"), overview.hasBloomFilter, t),
            ],
          },
          {
            id: "overview-storage",
            icon: "dataFile",
            tone: "data",
            title: t("overview.storage"),
            subtitle: t("overview.distinctByteSemantics"),
            rows: [
              {
                term: t("overview.compressed"),
                rank: "lead",
                value: {
                  kind: "bytes",
                  value: overview.compressedBytes,
                  of: overview.uncompressedBytes,
                },
              },
              {
                term: t("overview.uncompressed"),
                value: {
                  kind: "bytes",
                  value: overview.uncompressedBytes,
                  of: overview.uncompressedBytes,
                },
              },
              {
                term: t("overview.compressionRatio"),
                value: {
                  kind: "rendered",
                  label: compressionValue,
                  content: (
                    <CompressionRatioIndicator ratio={compression} value={compressionValue} />
                  ),
                },
              },
              {
                term: t("overview.revisionBinding"),
                rank: "trace",
                value: { kind: "text", value: t("overview.verified") },
              },
              {
                term: t("overview.sourceAccess"),
                value: {
                  kind: "text",
                  value: remoteAccess?.connectionName ?? t("overview.localSource"),
                },
              },
              ...(remoteAccess
                ? [
                    {
                      term: t("overview.connectionRevision"),
                      value: { kind: "code" as const, value: remoteAccess.connectionRevision },
                    },
                    {
                      term: t("overview.guardStrength"),
                      value: {
                        kind: "text" as const,
                        value: t(
                          remoteAccess.guardStrength === "versionQualified"
                            ? "overview.versionQualified"
                            : "overview.etagConditioned",
                        ),
                      },
                    },
                    {
                      term: t("overview.revisionFingerprint"),
                      rank: "trace" as const,
                      value: { kind: "code" as const, value: remoteAccess.revisionFingerprint },
                    },
                  ]
                : []),
              ...(remoteSummary
                ? [
                    {
                      term: t("overview.remoteRequests"),
                      value: {
                        kind: "text" as const,
                        value: `${formats.number(remoteSummary.logicalRequests)} / ${formats.number(remoteSummary.httpAttempts)}`,
                      },
                    },
                    {
                      term: t("overview.remoteBytes"),
                      value: {
                        kind: "text" as const,
                        value: `${formats.bytes(remoteSummary.admittedSourceBytes)} / ${formats.bytes(remoteSummary.wireBodyBytes)}`,
                      },
                    },
                  ]
                : []),
            ],
          },
        ]}
      />
      {remoteAccess?.httpWarning && (
        <div className="notice-row" data-remote-http-warning="true">
          <WarningGlyph />
          <div>
            <strong>{t("overview.httpWarningTitle")}</strong>
            <span>{t("overview.httpWarningDetail")}</span>
          </div>
        </div>
      )}
      {overview.warnings.length > 0 && (
        <div className="notice-row">
          <WarningGlyph />
          <div>
            <strong>{t(overview.warnings.length === 1 ? "overview.structureNotice" : "overview.structureNotices", { count: overview.warnings.length })}</strong>
            <span>{overview.warnings[0]}</span>
          </div>
        </div>
      )}
    </div>
  );
}

function presenceRow(
  term: string,
  present: boolean,
  t: ReturnType<typeof useI18n>["t"],
): EvidenceRow {
  return {
    term,
    value: {
      kind: "text",
      value: present ? t("overview.present") : t("overview.notPresent"),
    },
  };
}

interface FlatSchemaField {
  field: SchemaField;
  depth: number;
  path: string;
  parentId: string | null;
  hasChildren: boolean;
}

export function SchemaTree({
  schema,
  height = TABLE_HEIGHT.schema,
  selectedFieldId,
  onOpenField,
  scrollTop,
  onScrollTopChange,
}: {
  schema: SchemaField[];
  height?: ViewportHeight;
  selectedFieldId?: string | null;
  onOpenField?(field: SchemaField, path: string): void;
  scrollTop?: number;
  onScrollTopChange?(scrollTop: number): void;
}) {
  const { t } = useI18n();
  const [expanded, setExpanded] = useState<Set<string>>(() =>
    new Set(schema.filter((field) => field.children?.length).map((field) => field.id)),
  );
  const rows = useMemo(() => flattenSchema(schema, expanded), [schema, expanded]);
  const columns: VirtualColumn<FlatSchemaField>[] = [
    {
      key: "field",
      label: t("schema.fieldPath"),
      width: "280px",
      minWidth: 200,
      maxWidth: 520,
      grow: 2,
      sortValue: (item) => item.path,
      accessibilityLabel: t("schema.fieldPath"),
      render: (item) => (
        <div
          className="schema-field"
          style={{ paddingLeft: 8 + item.depth * 18 }}
        >
          {item.hasChildren ? (
            <button
              type="button"
              className="disclosure"
              aria-label={t(expanded.has(item.field.id)
                ? "schema.collapseField"
                : "schema.expandField", { path: item.path })}
              aria-expanded={expanded.has(item.field.id)}
              onClick={(event) => {
                event.stopPropagation();
                setExpanded((current) => {
                  const next = new Set(current);
                  next.has(item.field.id) ? next.delete(item.field.id) : next.add(item.field.id);
                  return next;
                });
              }}
            >
              {expanded.has(item.field.id) ? "⌄" : "›"}
            </button>
          ) : <span className="disclosure is-leaf">·</span>}
          {onOpenField ? (
            <DrillLink
              className="schema-field__open"
              aria-label={t("schema.openField", { path: item.path })}
              onClick={() => onOpenField(item.field, item.path)}
            >
              <span className="field-symbol">{item.hasChildren ? "G" : "F"}</span>
              <span>{item.field.name}</span>
            </DrillLink>
          ) : (
            <>
              <span className="field-symbol">{item.hasChildren ? "G" : "F"}</span>
              <span>{item.field.name}</span>
            </>
          )}
        </div>
      ),
    },
    { key: "logical", label: t("schema.logicalType"), width: "240px", minWidth: 150, maxWidth: 420, grow: 1, sortValue: (item) => item.field.logicalType, accessibilityLabel: t("schema.logicalType"), render: (item) => <StorageTypeTag value={item.field.logicalType} layer="logical" /> },
    { key: "physical", label: t("schema.physicalType"), width: "190px", minWidth: 130, maxWidth: 280, sortValue: (item) => item.field.physicalType, accessibilityLabel: t("schema.physicalType"), render: (item) => <StorageTypeTag value={item.field.physicalType} layer="physical" /> },
    { key: "repetition", label: t("schema.repetition"), width: "112px", minWidth: 92, maxWidth: 180, sortValue: (item) => item.field.repetition, accessibilityLabel: t("schema.repetition"), render: (item) => <Tag tone={item.field.repetition === "REQUIRED" ? "neutral" : "accent"}>{item.field.repetition}</Tag> },
    { key: "id", label: t("schema.fieldId"), width: "80px", minWidth: 64, maxWidth: 120, align: "end", sortValue: (item) => item.field.fieldId, accessibilityLabel: t("schema.fieldId"), render: (item) => item.field.fieldId ?? "—" },
  ];
  return (
    <Panel
      title={t("schema.title")}
      subtitle={t("schema.subtitle", { count: rows.length })}
      flush
      surface="metadata"
      className={height === "fill" ? "adaptive-data-panel" : ""}
    >
      <VirtualTable
        ariaLabel={t("schema.ariaLabel")}
        columns={columns}
        rows={rows}
        rowKey={(item) => item.field.id}
        hierarchicalSort={{ parentKey: (item) => item.parentId }}
        selectedKey={selectedFieldId ?? null}
        onSelect={onOpenField
          ? (item) => onOpenField(item.field, item.path)
          : undefined}
        scrollTop={scrollTop}
        onScrollTopChange={onScrollTopChange}
        height={height}
        rowHeight={30}
      />
    </Panel>
  );
}

function flattenSchema(schema: SchemaField[], expanded: Set<string>) {
  const result: FlatSchemaField[] = [];
  const walk = (
    fields: SchemaField[],
    depth: number,
    prefix: string,
    parentId: string | null,
  ) => {
    fields.forEach((field) => {
      const path = prefix ? `${prefix}.${field.name}` : field.name;
      const hasChildren = Boolean(field.children?.length);
      result.push({ field, depth, path, parentId, hasChildren });
      if (hasChildren && expanded.has(field.id)) {
        walk(field.children ?? [], depth + 1, path, field.id);
      }
    });
  };
  walk(schema, 0, "", null);
  return result;
}

export function RowGroupTable({
  data,
  ui,
  actions,
  height = TABLE_HEIGHT.parquetMetadata,
  scrollTop,
  onScrollTopChange,
}: {
  data: ParquetInspectorData;
  ui: InspectorUiState;
  actions: InspectorActions;
  height?: ViewportHeight;
  scrollTop?: number;
  onScrollTopChange?(scrollTop: number): void;
}) {
  const { formats, t } = useI18n();
  const columns: VirtualColumn<RowGroup>[] = [
    { key: "ordinal", label: t("rowGroups.ordinal"), width: "92px", minWidth: 78, maxWidth: 140, sortValue: (row) => row.ordinal, accessibilityLabel: t("rowGroups.ordinal"), render: (row) => <DrillLink aria-label={t("rowGroups.open", { rowGroup: row.ordinal })} onClick={() => void actions.selectRowGroup(row.ordinal)}><code>#{row.ordinal}</code></DrillLink> },
    { key: "rows", label: t("rowGroups.rows"), width: "116px", minWidth: 88, maxWidth: 180, align: "end", sortValue: (row) => row.rows, accessibilityLabel: t("rowGroups.rows"), render: (row) => formats.number(row.rows) },
    { key: "compressed", label: t("rowGroups.compressed"), width: "112px", minWidth: 92, maxWidth: 180, align: "end", sortValue: (row) => row.compressedBytes, accessibilityLabel: t("rowGroups.compressed"), render: (row) => formats.bytes(row.compressedBytes) },
    { key: "uncompressed", label: t("rowGroups.uncompressed"), width: "120px", minWidth: 96, maxWidth: 190, align: "end", sortValue: (row) => row.uncompressedBytes, accessibilityLabel: t("rowGroups.uncompressed"), render: (row) => formats.bytes(row.uncompressedBytes) },
    { key: "ratio", label: t("rowGroups.ratio"), width: "80px", minWidth: 68, maxWidth: 130, align: "end", sortValue: (row) => compressionRatio(row.uncompressedBytes, row.compressedBytes), accessibilityLabel: t("rowGroups.ratio"), render: (row) => <CompressionRatioIndicator ratio={compressionRatio(row.uncompressedBytes, row.compressedBytes)} value={formats.ratio(row.uncompressedBytes, row.compressedBytes)} /> },
    { key: "offset", label: t("rowGroups.fileOffset"), width: "128px", minWidth: 96, maxWidth: 190, align: "end", sortValue: (row) => row.offset, accessibilityLabel: t("rowGroups.fileOffset"), render: (row) => formats.bytes(row.offset) },
    { key: "index", label: t("rowGroups.pageIndexes"), width: "116px", minWidth: 96, maxWidth: 190, sortValue: (row) => row.indexCoverage, accessibilityLabel: t("rowGroups.pageIndexes"), render: (row) => <Coverage value={row.indexCoverage} /> },
    { key: "bloom", label: t("rowGroups.bloom"), width: "104px", minWidth: 88, maxWidth: 180, sortValue: (row) => row.bloomCoverage, accessibilityLabel: t("rowGroups.bloom"), render: (row) => row.bloomCoverage ? <Coverage value={row.bloomCoverage} /> : <span className="muted">{t("overview.notPresent")}</span> },
    { key: "sort", label: t("rowGroups.sorting"), width: "160px", minWidth: 120, maxWidth: 320, grow: 1, sortValue: (row) => row.sortKey, accessibilityLabel: t("rowGroups.sorting"), render: (row) => row.sortKey ? <SortingDirectionLabel value={row.sortKey} /> : "—" },
  ];
  const page = pageWindow({
    offset: data.rowGroupOffset,
    limit: data.rowGroupLimit,
    total: data.rowGroupTotal,
    itemCount: data.rowGroups.length,
  });
  return (
    <Panel
      title={t("rowGroups.title")}
      subtitle={t("rowGroups.pageRange", { first: formats.number(page.first), last: formats.number(page.last), total: formats.number(data.rowGroupTotal) })}
      flush
      surface="metadata"
      className={height === "fill" ? "adaptive-data-panel" : ""}
      actions={
        <Pager
          offset={data.rowGroupOffset}
          limit={data.rowGroupLimit}
          total={data.rowGroupTotal}
          itemCount={data.rowGroups.length}
          disabled={ui.busy === "row-groups"}
          previousLabel={t("rowGroups.previousPage")}
          nextLabel={t("rowGroups.nextPage")}
          onPageChange={(offset) => void actions.loadRowGroupPage(offset)}
        />
      }
    >
      <VirtualTable
        ariaLabel={t("rowGroups.ariaLabel")}
        columns={columns}
        rows={data.rowGroups}
        rowKey={(row) => row.ordinal}
        scrollTop={scrollTop}
        onScrollTopChange={onScrollTopChange}
        height={height}
      />
    </Panel>
  );
}

export function ColumnChunkTable({
  data,
  ui,
  actions,
  height = TABLE_HEIGHT.parquetMetadata,
  scrollTop,
  onScrollTopChange,
}: {
  data: ParquetInspectorData;
  ui: InspectorUiState;
  actions: InspectorActions;
  height?: ViewportHeight;
  scrollTop?: number;
  onScrollTopChange?(scrollTop: number): void;
}) {
  const { formats, t } = useI18n();
  const rowGroup = ui.selectedRowGroup ?? data.rowGroups[0]?.ordinal ?? 0;
  const page = data.columnChunks[rowGroup];
  const rows = page?.items ?? [];
  const window = page
    ? pageWindow({
        offset: page.offset,
        limit: page.limit,
        total: page.total,
        itemCount: page.items.length,
      })
    : null;
  const collectionRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const collection = collectionRef.current;
    if (collection && scrollTop !== undefined) collection.scrollTop = scrollTop;
  }, [scrollTop]);
  return (
    <Panel
      title={t("columns.title")}
      subtitle={page
        ? t("columns.pageRange", {
            rowGroup,
            first: formats.number(window?.first ?? 0),
            last: formats.number(window?.last ?? 0),
            total: formats.number(page.total),
          })
        : t("columns.subtitle", { rowGroup, count: "…" })}
      flush
      surface="metadata"
      className={height === "fill" ? "adaptive-data-panel" : ""}
      actions={
        <Fragment>
          {ui.busy === "columns" && <span className="loading-label"><Spinner /> {t("columns.readingMetadata")}</span>}
          {page && page.total > page.limit && (
            <Pager
              offset={page.offset}
              limit={page.limit}
              total={page.total}
              itemCount={page.items.length}
              disabled={ui.busy === "columns"}
              previousLabel={t("columns.previousPage")}
              nextLabel={t("columns.nextPage")}
              onPageChange={(offset) => void actions.loadColumnChunkPage(rowGroup, offset)}
            />
          )}
        </Fragment>
      }
    >
      <ColumnChunkCards
        rows={rows}
        selected={ui.selectedColumn}
        height={height}
        collectionRef={collectionRef}
        onScrollTopChange={onScrollTopChange}
        onOpen={actions.selectColumn}
      />
    </Panel>
  );
}

function ColumnChunkCards({
  rows,
  selected,
  height,
  collectionRef,
  onScrollTopChange,
  onOpen,
}: ColumnChunkCardsProps) {
  const { formats, t } = useI18n();
  return (
    <div
      ref={collectionRef}
      className="column-chunk-grid"
      role="list"
      aria-label={t("columns.ariaLabel", { rowGroup: rows[0]?.rowGroup ?? 0 })}
      style={collectionHeightStyle(height)}
      onScroll={(event) => onScrollTopChange?.(event.currentTarget.scrollTop)}
    >
      {rows.map((chunk) => (
        <article
          role="listitem"
          className={`column-chunk-card ${sameColumnChunk(selected, chunk) ? "is-selected" : ""}`}
          key={`${chunk.rowGroup}-${chunk.ordinal}`}
        >
          <header>
            <span>{t("columns.columnOrdinal", { column: chunk.ordinal })}</span>
            <button type="button" onClick={() => onOpen(chunk)} aria-label={t("columns.open", { path: chunk.path })}>
              <span className="field-symbol">F</span><strong>{chunk.path}</strong><i aria-hidden="true">›</i>
            </button>
          </header>
          <div className="column-chunk-card__type">
            <StorageTypePair
              physical={chunk.physicalType}
              logical={chunk.logicalType}
              scrollable
            />
          </div>
          <dl>
            <div><dt>{t("columns.values")}</dt><dd>{formats.number(chunk.values)}</dd></div>
            <div><dt>{t("columns.codec")}</dt><dd><StorageCodecTag codec={chunk.codec} /></dd></div>
            <div><dt>{t("columns.compressed")}</dt><dd>{formats.bytes(chunk.compressedBytes)}</dd></div>
            <div><dt>{t("columns.ratio")}</dt><dd><CompressionRatioIndicator ratio={compressionRatio(chunk.uncompressedBytes, chunk.compressedBytes)} value={formats.ratio(chunk.uncompressedBytes, chunk.compressedBytes)} /></dd></div>
          </dl>
          <div className="column-chunk-card__range"><span>{chunk.min}</span><i>…</i><span>{chunk.max}</span></div>
          <footer>
            <span><small>{t("columns.index")}</small><Availability value={chunk.columnIndex} /></span>
            <span><small>{t("columns.dataOffset")}</small><code>{formats.bytes(chunk.dataOffset)}</code></span>
          </footer>
        </article>
      ))}
      {rows.length === 0 && <div className="empty-table">{t("columns.empty")}</div>}
    </div>
  );
}

interface ColumnChunkCardsProps {
  rows: ColumnChunk[];
  selected: ColumnChunk | null;
  height: ViewportHeight;
  collectionRef: RefObject<HTMLDivElement | null>;
  onScrollTopChange?(scrollTop: number): void;
  onOpen(chunk: ColumnChunk): void;
}

function collectionHeightStyle(height: ViewportHeight) {
  return height === "fill" ? undefined : { height };
}

function sameColumnChunk(left: ColumnChunk | null, right: ColumnChunk) {
  return left?.rowGroup === right.rowGroup && left.ordinal === right.ordinal;
}

export function QueryEditor({
  sessionId,
  query,
  sql,
  running,
  disabled = false,
  sourceName,
  completionFields,
  onSqlChange,
  onRun,
  compact = false,
  error = null,
  errorCategory = null,
  unavailableReason = null,
}: {
  sessionId: string;
  query: QueryResult | null;
  sql: string;
  /** True only while this editor's SQL is executing. */
  running: boolean;
  /** Disabled by work outside this editor, without claiming this query runs. */
  disabled?: boolean;
  sourceName?: string;
  /** Column paths this target's query surface exposes, for completion. */
  completionFields: readonly string[];
  onSqlChange(sql: string): void;
  onRun(sql: string): Promise<void>;
  compact?: boolean;
  error?: string | null;
  errorCategory?: InspectorErrorCategory | null;
  /**
   * Why this target cannot be read at all. It is a property of what was
   * opened, known before any SQL is written, so it disables the run control
   * instead of waiting to fail one query.
   */
  unavailableReason?: string | null;
}) {
  const { formats, t } = useI18n();
  const sourceLabel = sourceName?.trim() || t("query.currentFile");
  return (
    <Panel
      title={t("query.title")}
      subtitle={t("query.subtitle")}
      className="query-editor-panel"
      presentation="editorSection"
      actions={
        <DataActionButton
          kind="run"
          busy={running}
          disabled={disabled || !sql.trim() || Boolean(unavailableReason)}
          title={unavailableReason ?? undefined}
          onInvoke={() => void onRun(sql)}
        />
      }
    >
      <div
        className="query-source-binding"
        role="note"
        aria-label={t("query.bindingAria", { sourceName: sourceLabel })}
      >
        <span className="query-source-binding__label">{t("query.tableBinding")}</span>
        <code>data</code>
        <span className="query-source-binding__arrow" aria-hidden="true">→</span>
        <span className="query-source-binding__target">
          <strong title={sourceLabel}>{sourceLabel}</strong>
          <small>{t("query.currentFileRevision")}</small>
        </span>
      </div>
      {unavailableReason && (
        <div className="query-error" role="note">{unavailableReason}</div>
      )}
      <SqlEditor
        documentId={sessionId}
        ariaLabel={t("query.ariaLabel")}
        compact={compact}
        value={sql}
        completionFields={completionFields}
        onChange={onSqlChange}
      />
      {error && (
        <div
          className="query-error"
          role="alert"
          data-error-category={errorCategory ?? undefined}
        >
          {error}
        </div>
      )}
      {query && (
        <div className="run-summary">
          <span className="status-light is-complete" />
          <strong>{query.runId}</strong>
          <span>{formats.duration(query.durationMs)}</span>
          <span>{t("query.resultRowsRetained", {
            captured: formats.number(query.rows.length),
            total: formats.number(query.totalRows),
          })}</span>
          <span>{t("query.batchObservations", {
            captured: formats.number(query.batches.length),
            total: formats.number(query.totalBatches),
          })}</span>
        </div>
      )}
    </Panel>
  );
}

export function ResultTable({
  query,
  height = TABLE_HEIGHT.runResult,
}: {
  query: QueryResult | null;
  height?: ViewportHeight;
}) {
  const { formats, t } = useI18n();
  if (!query) return <UnavailablePanel title={t("results.title")} message={t("results.unavailableMessage")} />;
  return (
    <Panel
      title={t("results.title")}
      subtitle={t("results.captureSummary", { captured: formats.number(query.rows.length), total: formats.number(query.totalRows) })}
      flush
      surface="data"
      className={height === "fill" ? "adaptive-data-panel" : ""}
      actions={<Tag tone="accent">{t("results.boundedPreview")}</Tag>}
    >
      <ResultGrid query={query} height={height} />
    </Panel>
  );
}

/** The bounded data grid without route-level Panel chrome. */
export function ResultGrid({
  query,
  height = TABLE_HEIGHT.runResult,
  scrollTop,
  onScrollTopChange,
}: {
  query: QueryResult;
  height?: ViewportHeight;
  scrollTop?: number;
  onScrollTopChange?(scrollTop: number): void;
}) {
  const { formats, t } = useI18n();
  const columns: VirtualColumn<Array<string | number | boolean | null>>[] = query.columns.map((column, columnIndex) => ({
    key: `${columnIndex}-${column.name}`,
    label: <span className="result-header"><span>{column.name}</span><small>{column.type}</small></span>,
    width: columnIndex === 0 ? "160px" : "190px",
    minWidth: 96,
    maxWidth: columnIndex === 0
      ? query.columns.length === 1 ? 1600 : 360
      : 320,
    grow: columnIndex === 0 ? 1 : undefined,
    align: columnIndex > 1 ? "end" : "start",
    sortValue: (row) => row[columnIndex],
    accessibilityLabel: column.name,
    render: (row) => (
      <EvidenceCellValue value={row[columnIndex]} formatNumber={formats.number} />
    ),
  }));
  return (
    <VirtualTable
      ariaLabel={t("results.ariaLabel")}
      columns={columns}
      rows={query.rows}
      rowKey={(_, index) => index}
      height={height}
      scrollTop={scrollTop}
      onScrollTopChange={onScrollTopChange}
    />
  );
}

export function ArrowPanel({
  query,
  height = TABLE_HEIGHT.arrowBatches,
}: {
  query: QueryResult | null;
  height?: ViewportHeight;
}) {
  const { formats, t } = useI18n();
  if (!query) return <UnavailablePanel title={t("arrow.unavailableTitle")} message={t("arrow.unavailableMessage")} />;
  const columns: VirtualColumn<ArrowBatchSummary>[] = [
    { key: "id", label: t("arrow.batch"), width: "150px", minWidth: 110, maxWidth: 280, grow: 2, sortValue: (batch) => batch.id, accessibilityLabel: t("arrow.batch"), render: (batch) => <code>{batch.id}</code> },
    { key: "partition", label: t("arrow.partition"), width: "88px", minWidth: 72, maxWidth: 130, align: "end", sortValue: (batch) => batch.partition, accessibilityLabel: t("arrow.partition"), render: (batch) => batch.partition },
    { key: "sequence", label: t("arrow.sequence"), width: "64px", minWidth: 56, maxWidth: 110, align: "end", sortValue: (batch) => batch.sequence, accessibilityLabel: t("arrow.sequence"), render: (batch) => batch.sequence },
    { key: "rows", label: t("arrow.rows"), width: "96px", minWidth: 74, maxWidth: 150, align: "end", sortValue: (batch) => batch.rows, accessibilityLabel: t("arrow.rows"), render: (batch) => formats.number(batch.rows) },
    { key: "shape", label: t("arrow.shape"), width: "96px", minWidth: 80, maxWidth: 160, sortValue: (batch) => batch.rows * batch.columns, accessibilityLabel: t("arrow.shape"), render: (batch) => `${batch.rows} × ${batch.columns}` },
    { key: "span", label: t("arrow.logicalSpan"), width: "118px", minWidth: 92, maxWidth: 180, align: "end", sortValue: (batch) => batch.logicalBytes, accessibilityLabel: t("arrow.logicalSpan"), render: (batch) => formats.bytes(batch.logicalBytes) },
    { key: "allocation", label: t("arrow.knownAllocation"), width: "138px", minWidth: 104, maxWidth: 210, align: "end", sortValue: (batch) => batch.allocationBytes, accessibilityLabel: t("arrow.knownAllocation"), render: (batch) => formats.bytes(batch.allocationBytes) },
    { key: "nulls", label: t("arrow.physicalNulls"), width: "116px", minWidth: 92, maxWidth: 180, align: "end", sortValue: (batch) => batch.nullCount, accessibilityLabel: t("arrow.physicalNulls"), render: (batch) => batch.nullCount },
    { key: "schema", label: t("arrow.schemaFingerprint"), width: "166px", minWidth: 120, maxWidth: 260, grow: 1, sortValue: (batch) => batch.schemaFingerprint, accessibilityLabel: t("arrow.schemaFingerprint"), render: (batch) => <code>{batch.schemaFingerprint}</code> },
    { key: "layout", label: t("arrow.layoutSignature"), width: "154px", minWidth: 120, maxWidth: 260, sortValue: (batch) => batch.layoutSignature, accessibilityLabel: t("arrow.layoutSignature"), render: (batch) => <code>{batch.layoutSignature}</code> },
  ];
  return (
    <Panel
      title={t("arrow.observationsTitle")}
      subtitle={t("arrow.subtitle")}
      flush
      surface="metadata"
      className={height === "fill" ? "adaptive-data-panel" : ""}
      actions={<Tag tone="positive">{t("arrow.boundedCapture", {
        captured: formats.number(query.batches.length),
        total: formats.number(query.totalBatches),
      })}</Tag>}
    >
      <VirtualTable
        ariaLabel={t("arrow.ariaLabel")}
        columns={columns}
        rows={query.batches}
        rowKey={(batch) => batch.id}
        height={height}
        emptyLabel={t("arrow.empty")}
      />
    </Panel>
  );
}

export function SectionView({
  section,
  data,
  ui,
  actions,
}: {
  section: SectionKey;
  data: InspectorData;
  ui: InspectorUiState;
  actions: InspectorActions;
}) {
  // This view only implements the Parquet-target sections; a Paimon target
  // (not produced by any current runtime path) renders nothing here.
  if (data.targetKind !== "parquetFile" || actions.targetKind !== "parquetFile") {
    return null;
  }
  const overview = data.overview;
  if (!overview) return <EmptySource onOpen={() => void actions.pickFile()} busy={ui.busy === "opening"} />;
  switch (section) {
    case "overview": return <OverviewPanel overview={overview} />;
    case "schema": return <SchemaTree schema={overview.schema} />;
    case "row-groups": return <RowGroupTable data={data} ui={ui} actions={actions} />;
    case "columns": return <ColumnChunkTable data={data} ui={ui} actions={actions} />;
    case "query": return (
      <QueryEditor
        sessionId={overview.sessionId}
        query={data.query}
        sql={ui.queryDraft}
        running={ui.busy === "query"}
        disabled={ui.busy !== null && ui.busy !== "query"}
        sourceName={data.overview?.sourceName}
        completionFields={sqlCompletionFields(overview.schema)}
        onSqlChange={actions.updateQueryDraft}
        onRun={actions.runQuery}
      />
    );
    case "plan": return <PlanPane query={data.query} />;
    case "results": return <ResultTable query={data.query} />;
    case "arrow": return <ArrowPanel query={data.query} />;
    case "snapshot":
    case "manifests":
      return null;
  }
}

export function SectionTitle({ title, subtitle }: { title: string; subtitle?: string }) {
  return <div className="section-title"><h3>{title}</h3>{subtitle && <span>{subtitle}</span>}</div>;
}

function Coverage({ value }: { value: number }) {
  return <div className="coverage"><div><i style={{ width: `${Math.round(value * 100)}%` }} /></div><span>{Math.round(value * 100)}%</span></div>;
}

function Availability({ value }: { value: ColumnChunk["columnIndex"] }) {
  const { t } = useI18n();
  const key: Record<ColumnChunk["columnIndex"], MessageKey> = {
    Loaded: "availability.loaded",
    NotLoaded: "availability.notLoaded",
    NotPresent: "availability.notPresent",
  };
  return <span className={`availability availability--${value.toLowerCase()}`}><i />{t(key[value])}</span>;
}

function UnavailablePanel({ title, message }: { title: string; message: string }) {
  return <Panel title={title}><div className="unavailable-panel"><span>∅</span><p>{message}</p></div></Panel>;
}

function FileGlyph() {
  return <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 2.5h8l4 4V21.5H6z"/><path d="M14 2.5v4h4M9 11.5h6M9 15h6M9 18.5h4"/></svg>;
}

function WarningGlyph() {
  return <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 1.8 15 14H1z"/><path d="M8 5.4v4.3M8 12.1v.1"/></svg>;
}

function SectionGlyph({ section }: { section: SectionKey }) {
  // "snapshot"/"manifests" have no Nav Button (see `sections` above) and so
  // are never actually looked up here; they reuse the "overview" glyph only
  // to satisfy the exhaustive Record below.
  const overviewGlyph = <><rect x="2" y="2" width="12" height="12" rx="2"/><path d="M5 6h6M5 9h6"/></>;
  const paths: Record<SectionKey, ReactNode> = {
    overview: overviewGlyph,
    schema: <><path d="M3 2.5h4v3H3zM9 10.5h4v3H9zM9 2.5h4v3H9zM3 10.5h4v3H3zM7 4h2M5 5.5v5M11 5.5v5M7 12h2"/></>,
    "row-groups": <><path d="M2 2.5h12v3H2zM2 6.5h12v3H2zM2 10.5h12v3H2z"/></>,
    columns: <><path d="M2 2.5h3v11H2zM6.5 2.5h3v11h-3zM11 2.5h3v11h-3z"/></>,
    query: <><path d="M2 3h12v9H2zM4 6l2 2-2 2M8 10h3"/></>,
    plan: <><circle cx="4" cy="4" r="1.5"/><circle cx="12" cy="4" r="1.5"/><circle cx="8" cy="12" r="1.5"/><path d="M5.5 4h5M4.8 5.3 7.3 10.7M11.2 5.3 8.7 10.7"/></>,
    results: <><rect x="2" y="2.5" width="12" height="11" rx="1"/><path d="M2 6h12M6 2.5v11M10 2.5v11"/></>,
    arrow: <><path d="M2 8h10M9 4.5 12.5 8 9 11.5"/><circle cx="3" cy="8" r="1.5"/></>,
    snapshot: overviewGlyph,
    manifests: overviewGlyph,
  };
  return <svg className="section-glyph" viewBox="0 0 16 16" aria-hidden="true">{paths[section]}</svg>;
}
