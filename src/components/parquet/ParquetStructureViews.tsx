import {
  Fragment,
  useEffect,
  useMemo,
  useRef,
  useState,
  type RefObject,
} from "react";
import { useI18n, type MessageKey } from "../../i18n";
import { pageWindow } from "../../shared/paging";
import type {
  ColumnChunk,
  ParquetInspectorActions,
  PaimonInspectorActions,
  InspectorUiState,
  ParquetFileOverview,
  ParquetInspectorData,
  RowGroup,
  SchemaField,
} from "../../types";
import { Panel } from "../primitives/Panel";
import { Pager } from "../table/Pager";
import { compressionRatio } from "./parquetModel";
import { DrillLink } from "../primitives/DrillLink";
import { WarningGlyph } from "../primitives/Glyphs";
import { Spinner } from "../primitives/Spinner";
import { StructureLedger } from "../primitives/StructureLedger";
import { TargetHeader } from "../primitives/TargetHeader";
import type { EvidenceRow } from "../primitives/structureEvidence";
import { OverviewMetricStrip } from "../primitives/OverviewMetrics";
import { evidenceColumns } from "../table/columns";
import { TABLE_HEIGHT } from "../table/tableGeometry";
import { cx } from "../../shared/classNames";
import {
  CompressionRatioIndicator,
  SortingDirectionLabel,
} from "../primitives/StorageEvidenceSemantics";
import {
  StorageCodecEncodingSummary,
  StorageCodecTag,
  StorageTypePair,
  StorageTypeTag,
} from "../primitives/StorageSemantics";
import {
  VirtualTable,
  type ViewportHeight,
  type VirtualColumn,
} from "../table/VirtualTable";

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
              // Each transport reading is its own row rather than a composed
              // "a / b" string: a separator baked into the value escapes
              // translation, and a typed count or byte reading is what lets the
              // ledger format and align it. Neither pair carries `of`, because
              // neither reading contains the other — a cache hit is a logical
              // request with no HTTP attempt and admitted bytes with no wire
              // bytes, so the part can legitimately exceed the supposed whole.
              ...(remoteSummary
                ? [
                    {
                      term: t("overview.remoteLogicalRequests"),
                      value: {
                        kind: "count" as const,
                        value: remoteSummary.logicalRequests,
                      },
                    },
                    {
                      term: t("overview.remoteHttpAttempts"),
                      value: {
                        kind: "count" as const,
                        value: remoteSummary.httpAttempts,
                      },
                    },
                    {
                      term: t("overview.remoteAdmittedBytes"),
                      value: {
                        kind: "bytes" as const,
                        value: remoteSummary.admittedSourceBytes,
                      },
                    },
                    {
                      term: t("overview.remoteWireBytes"),
                      value: {
                        kind: "bytes" as const,
                        value: remoteSummary.wireBodyBytes,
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
        <Fragment>
          <div className="notice-row">
            <WarningGlyph />
            <div>
              <strong>{t(overview.warnings.length === 1 ? "overview.structureNotice" : "overview.structureNotices", { count: formats.number(overview.warnings.length) })}</strong>
              <span>{overview.warnings[0]}</span>
            </div>
          </div>
          {/* The headline can only carry one notice, and a count of the rest is
            * not a home for them: every warning the source reported is readable
            * here, the same way a stream's warnings are. The disclosure keeps
            * the headline's word for the list rather than introducing a second
            * name for the same evidence one line below it. */}
          {overview.warnings.length > 1 && (
            <details className="evidence-warnings is-standalone">
              <summary>{t("overview.allStructureNotices", { count: formats.number(overview.warnings.length) })}</summary>
              <ul>
                {overview.warnings.map((warning, index) => (
                  <li key={`${index}-${warning}`}>{warning}</li>
                ))}
              </ul>
            </details>
          )}
        </Fragment>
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
  const { formats, t } = useI18n();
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
    { key: "logical", label: t("schema.logicalType"), width: "240px", minWidth: 150, maxWidth: 420, grow: 1, sortValue: (item) => item.field.logicalType, render: (item) => <StorageTypeTag value={item.field.logicalType} layer="logical" /> },
    { key: "physical", label: t("schema.physicalType"), width: "190px", minWidth: 130, maxWidth: 280, sortValue: (item) => item.field.physicalType, render: (item) => <StorageTypeTag value={item.field.physicalType} layer="physical" /> },
    // Repetition is a declared property of the field, not a judgement about it,
    // so it reads as text here exactly as it does in the field ledger. A Tag
    // toned off the value said REQUIRED and OPTIONAL differ in standing, when
    // they only differ in what the schema declares.
    { key: "repetition", label: t("schema.repetition"), width: "112px", minWidth: 92, maxWidth: 180, sortValue: (item) => item.field.repetition, render: (item) => item.field.repetition },
    { key: "id", label: t("schema.fieldId"), width: "80px", minWidth: 64, maxWidth: 120, align: "end", sortValue: (item) => item.field.fieldId, render: (item) => item.field.fieldId ?? "—" },
  ];
  return (
    <Panel
      title={t("schema.title")}
      subtitle={t("schema.subtitle", { count: formats.number(rows.length) })}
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
  actions: ParquetInspectorActions | PaimonInspectorActions;
  height?: ViewportHeight;
  scrollTop?: number;
  onScrollTopChange?(scrollTop: number): void;
}) {
  const { formats, t } = useI18n();
  const column = evidenceColumns(formats);
  const columns: VirtualColumn<RowGroup>[] = [
    { key: "ordinal", label: t("rowGroups.ordinal"), width: "92px", minWidth: 78, maxWidth: 140, sortValue: (row) => row.ordinal, render: (row) => <DrillLink aria-label={t("rowGroups.open", { rowGroup: row.ordinal })} onClick={() => void actions.selectRowGroup(row.ordinal)}><code>#{row.ordinal}</code></DrillLink> },
    column.number({ key: "rows", label: t("rowGroups.rows"), width: "116px", minWidth: 88, maxWidth: 180, value: (row) => row.rows }),
    column.bytes({ key: "compressed", label: t("rowGroups.compressed"), width: "112px", minWidth: 92, maxWidth: 180, value: (row) => row.compressedBytes }),
    column.bytes({ key: "uncompressed", label: t("rowGroups.uncompressed"), width: "120px", minWidth: 96, maxWidth: 190, value: (row) => row.uncompressedBytes }),
    { key: "ratio", label: t("rowGroups.ratio"), width: "80px", minWidth: 68, maxWidth: 130, align: "end", sortValue: (row) => compressionRatio(row.uncompressedBytes, row.compressedBytes), render: (row) => <CompressionRatioIndicator ratio={compressionRatio(row.uncompressedBytes, row.compressedBytes)} value={formats.ratio(row.uncompressedBytes, row.compressedBytes)} /> },
    column.bytes({ key: "offset", label: t("rowGroups.fileOffset"), width: "128px", minWidth: 96, maxWidth: 190, value: (row) => row.offset }),
    { key: "index", label: t("rowGroups.pageIndexes"), width: "116px", minWidth: 96, maxWidth: 190, sortValue: (row) => row.indexCoverage, render: (row) => <Coverage value={row.indexCoverage} /> },
    { key: "bloom", label: t("rowGroups.bloom"), width: "104px", minWidth: 88, maxWidth: 180, sortValue: (row) => row.bloomCoverage, render: (row) => row.bloomCoverage ? <Coverage value={row.bloomCoverage} /> : <span className="muted">{t("overview.notPresent")}</span> },
    { key: "sort", label: t("rowGroups.sorting"), width: "160px", minWidth: 120, maxWidth: 320, grow: 1, sortValue: (row) => row.sortKey, render: (row) => row.sortKey ? <SortingDirectionLabel value={row.sortKey} /> : "—" },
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
  actions: ParquetInspectorActions | PaimonInspectorActions;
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
          {ui.busy === "columns" && <span className="loading-label" role="status"><Spinner /> {t("columns.readingMetadata")}</span>}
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
          className={cx("column-chunk-card", sameColumnChunk(selected, chunk) && "is-selected")}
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
