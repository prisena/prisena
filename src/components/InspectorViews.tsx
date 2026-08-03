import {
  Fragment,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import { defaultSql } from "../mockData";
import { useI18n, type MessageKey } from "../i18n";
import type {
  ArrowBatchSummary,
  ColumnChunk,
  FileOverview,
  InspectorActions,
  InspectorData,
  InspectorUiState,
  QueryResult,
  RowGroup,
  SchemaField,
  SectionKey,
} from "../types";
import { AppearanceMenu } from "./AppearanceMenu";
import { PrisenaMark } from "./PrisenaMark";
import { VirtualLines, VirtualTable, type VirtualColumn } from "./VirtualTable";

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
  data,
  ui,
  actions,
  compact = false,
}: {
  data: InspectorData;
  ui: InspectorUiState;
  actions: InspectorActions;
  compact?: boolean;
}) {
  const { t } = useI18n();
  return (
    <header className={`app-chrome ${compact ? "is-compact" : ""}`}>
      <div className="traffic-lights" aria-hidden="true">
        <i />
        <i />
        <i />
      </div>
      <div className="app-chrome__identity">
        <PrisenaMark />
        <div>
          <strong>{t("app.title")}</strong>
          <span className="prototype-label">{t("app.prototypeLabel")}</span>
        </div>
      </div>
      <div className="app-chrome__source">
        <span className="source-dot" />
        <span className="truncate">
          {data.overview?.sourceName ?? t("app.noSourceSelected")}
        </span>
        {data.overview && <Tag tone="neutral">{t("app.guarded")}</Tag>}
      </div>
      <div className="app-chrome__actions">
        <AppearanceMenu />
        <button className="toolbar-button" onClick={() => void actions.pickFile()} disabled={ui.busy !== null}>
          {ui.busy === "opening" ? <Spinner /> : <FolderGlyph />}
          {compact ? t("app.open") : t("app.openParquet")}
        </button>
      </div>
    </header>
  );
}

export function SourceHero({
  overview,
  onOpen,
  busy,
}: {
  overview: FileOverview | null;
  onOpen(): void;
  busy: boolean;
}) {
  const { t } = useI18n();
  if (!overview) {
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

  return (
    <div className="source-heading">
      <div className="file-emblem"><FileGlyph /></div>
      <div className="source-heading__copy">
        <div className="eyebrow">{t("source.revision")}</div>
        <h1>{overview.sourceName}</h1>
        <div className="source-path" title={overview.sourcePath}>{overview.sourcePath}</div>
      </div>
      <div className="source-heading__status">
        <Tag tone="positive">{t("source.metadataReady")}</Tag>
        <span>{overview.sourceRevision}</span>
      </div>
    </div>
  );
}

export function OverviewPanel({ overview }: { overview: FileOverview }) {
  const { formats, t } = useI18n();
  const compression = overview.uncompressedBytes
    ? overview.uncompressedBytes / Math.max(overview.compressedBytes, 1)
    : 0;
  return (
    <div className="overview-panel">
      <SourceHero overview={overview} onOpen={() => undefined} busy={false} />
      <div className="kpi-strip">
        <Kpi label={t("overview.rows")} value={formats.compact(overview.rowCount)} detail={formats.number(overview.rowCount)} />
        <Kpi label={t("overview.rowGroups")} value={formats.number(overview.rowGroupCount)} detail={t("overview.footerMetadata")} />
        <Kpi label={t("overview.leafColumns")} value={formats.number(overview.leafColumnCount)} detail={t("overview.physicalLeaves")} />
        <Kpi label={t("overview.fileSize")} value={formats.bytes(overview.fileSize)} detail={t("overview.compressedDetail", { ratio: formats.decimal(compression, 2) })} />
      </div>
      <div className="overview-details">
        <section>
          <SectionTitle title={t("overview.format")} subtitle={t("overview.observedFromFooter")} />
          <DefinitionRows
            rows={[
              [t("overview.parquetVersion"), overview.parquetVersion],
              [t("overview.createdBy"), overview.createdBy],
              [t("overview.footer"), overview.footerBytes ? formats.bytes(overview.footerBytes) : t("overview.available")],
              [t("overview.observed"), overview.modifiedAt],
            ]}
          />
        </section>
        <section>
          <SectionTitle title={t("overview.encodingIndexes")} subtitle={t("overview.availabilityNotLoadState")} />
          <DefinitionRows
            rows={[
              [t("overview.codec"), overview.codecSummary.length ? overview.codecSummary.join(" · ") : t("overview.fromChunks")],
              [t("overview.columnIndex"), overview.hasColumnIndex ? t("overview.present") : t("overview.notPresent")],
              [t("overview.offsetIndex"), overview.hasOffsetIndex ? t("overview.present") : t("overview.notPresent")],
              [t("overview.bloomFilter"), overview.hasBloomFilter ? t("overview.present") : t("overview.notPresent")],
            ]}
          />
        </section>
        <section>
          <SectionTitle title={t("overview.storage")} subtitle={t("overview.distinctByteSemantics")} />
          <DefinitionRows
            rows={[
              [t("overview.compressed"), formats.bytes(overview.compressedBytes)],
              [t("overview.uncompressed"), formats.bytes(overview.uncompressedBytes)],
              [t("overview.compressionRatio"), formats.ratio(overview.uncompressedBytes, overview.compressedBytes)],
              [t("overview.revisionBinding"), t("overview.verified")],
            ]}
          />
        </section>
      </div>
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

interface FlatSchemaField {
  field: SchemaField;
  depth: number;
  path: string;
  hasChildren: boolean;
}

export function SchemaTree({ schema, height = 380 }: { schema: SchemaField[]; height?: number }) {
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
      render: (item) => (
        <button
          className="schema-field"
          style={{ paddingLeft: 8 + item.depth * 18 }}
          onClick={(event) => {
            event.stopPropagation();
            if (!item.hasChildren) return;
            setExpanded((current) => {
              const next = new Set(current);
              next.has(item.field.id) ? next.delete(item.field.id) : next.add(item.field.id);
              return next;
            });
          }}
        >
          <span className={`disclosure ${item.hasChildren ? "" : "is-leaf"}`}>
            {item.hasChildren ? (expanded.has(item.field.id) ? "⌄" : "›") : "·"}
          </span>
          <span className="field-symbol">{item.hasChildren ? "G" : "F"}</span>
          <span>{item.field.name}</span>
        </button>
      ),
    },
    { key: "logical", label: t("schema.logicalType"), width: "240px", render: (item) => <code>{item.field.logicalType}</code> },
    { key: "physical", label: t("schema.physicalType"), width: "190px", render: (item) => <code>{item.field.physicalType}</code> },
    { key: "repetition", label: t("schema.repetition"), width: "112px", render: (item) => <Tag tone={item.field.repetition === "REQUIRED" ? "neutral" : "accent"}>{item.field.repetition}</Tag> },
    { key: "id", label: t("schema.fieldId"), width: "80px", align: "end", render: (item) => item.field.fieldId ?? "—" },
  ];
  return (
    <Panel title={t("schema.title")} subtitle={t("schema.subtitle", { count: rows.length })} flush>
      <VirtualTable
        ariaLabel={t("schema.ariaLabel")}
        columns={columns}
        rows={rows}
        rowKey={(item) => item.path}
        height={height}
        rowHeight={30}
      />
    </Panel>
  );
}

function flattenSchema(schema: SchemaField[], expanded: Set<string>) {
  const result: FlatSchemaField[] = [];
  const walk = (fields: SchemaField[], depth: number, prefix: string) => {
    fields.forEach((field) => {
      const path = prefix ? `${prefix}.${field.name}` : field.name;
      const hasChildren = Boolean(field.children?.length);
      result.push({ field, depth, path, hasChildren });
      if (hasChildren && expanded.has(field.id)) walk(field.children ?? [], depth + 1, path);
    });
  };
  walk(schema, 0, "");
  return result;
}

export function RowGroupTable({
  data,
  ui,
  actions,
  height = 354,
}: {
  data: InspectorData;
  ui: InspectorUiState;
  actions: InspectorActions;
  height?: number;
}) {
  const { formats, t } = useI18n();
  const columns: VirtualColumn<RowGroup>[] = [
    { key: "ordinal", label: t("rowGroups.ordinal"), width: "64px", align: "end", render: (row) => <code>#{row.ordinal}</code> },
    { key: "rows", label: t("rowGroups.rows"), width: "116px", align: "end", render: (row) => formats.number(row.rows) },
    { key: "compressed", label: t("rowGroups.compressed"), width: "112px", align: "end", render: (row) => formats.bytes(row.compressedBytes) },
    { key: "uncompressed", label: t("rowGroups.uncompressed"), width: "120px", align: "end", render: (row) => formats.bytes(row.uncompressedBytes) },
    { key: "ratio", label: t("rowGroups.ratio"), width: "80px", align: "end", render: (row) => formats.ratio(row.uncompressedBytes, row.compressedBytes) },
    { key: "offset", label: t("rowGroups.fileOffset"), width: "128px", align: "end", render: (row) => formats.bytes(row.offset) },
    { key: "index", label: t("rowGroups.pageIndexes"), width: "116px", render: (row) => <Coverage value={row.indexCoverage} /> },
    { key: "bloom", label: t("rowGroups.bloom"), width: "104px", render: (row) => row.bloomCoverage ? <Coverage value={row.bloomCoverage} /> : <span className="muted">{t("overview.notPresent")}</span> },
    { key: "sort", label: t("rowGroups.sorting"), width: "160px", render: (row) => row.sortKey ?? "—" },
  ];
  const first = data.rowGroupTotal === 0 ? 0 : data.rowGroupOffset + 1;
  const last = Math.min(data.rowGroupOffset + data.rowGroups.length, data.rowGroupTotal);
  return (
    <Panel
      title={t("rowGroups.title")}
      subtitle={t("rowGroups.pageRange", { first: formats.number(first), last: formats.number(last), total: formats.number(data.rowGroupTotal) })}
      flush
      actions={
        <div className="pager">
          <button
            aria-label={t("rowGroups.previousPage")}
            disabled={data.rowGroupOffset === 0 || ui.busy === "row-groups"}
            onClick={() => void actions.loadRowGroupPage(Math.max(0, data.rowGroupOffset - data.rowGroupLimit))}
          >
            ‹
          </button>
          <span>{Math.floor(data.rowGroupOffset / data.rowGroupLimit) + 1} / {Math.max(1, Math.ceil(data.rowGroupTotal / data.rowGroupLimit))}</span>
          <button
            aria-label={t("rowGroups.nextPage")}
            disabled={last >= data.rowGroupTotal || ui.busy === "row-groups"}
            onClick={() => void actions.loadRowGroupPage(data.rowGroupOffset + data.rowGroupLimit)}
          >
            ›
          </button>
        </div>
      }
    >
      <VirtualTable
        ariaLabel={t("rowGroups.ariaLabel")}
        columns={columns}
        rows={data.rowGroups}
        rowKey={(row) => row.ordinal}
        selectedKey={ui.selectedRowGroup}
        onSelect={(row) => void actions.selectRowGroup(row.ordinal)}
        height={height}
      />
    </Panel>
  );
}

export function ColumnChunkTable({
  data,
  ui,
  actions,
  height = 354,
}: {
  data: InspectorData;
  ui: InspectorUiState;
  actions: InspectorActions;
  height?: number;
}) {
  const { formats, t } = useI18n();
  const rowGroup = ui.selectedRowGroup ?? data.rowGroups[0]?.ordinal ?? 0;
  const page = data.columnChunks[rowGroup];
  const rows = page?.items ?? [];
  const first = !page || page.total === 0 ? 0 : page.offset + 1;
  const last = page ? Math.min(page.offset + page.items.length, page.total) : 0;
  const columns: VirtualColumn<ColumnChunk>[] = [
    { key: "path", label: t("columns.path"), width: "240px", render: (row) => <span className="path-cell"><span className="field-symbol">F</span>{row.path}</span> },
    { key: "type", label: t("columns.physicalLogical"), width: "220px", render: (row) => <code>{row.physicalType} → {row.logicalType}</code> },
    { key: "codec", label: t("columns.codec"), width: "90px", render: (row) => <Tag tone="neutral">{row.codec}</Tag> },
    { key: "values", label: t("columns.values"), width: "112px", align: "end", render: (row) => formats.number(row.values) },
    { key: "compressed", label: t("columns.compressed"), width: "112px", align: "end", render: (row) => formats.bytes(row.compressedBytes) },
    { key: "ratio", label: t("columns.ratio"), width: "78px", align: "end", render: (row) => formats.ratio(row.uncompressedBytes, row.compressedBytes) },
    { key: "stats", label: t("columns.minMax"), width: "250px", render: (row) => <span className="stats-range"><span>{row.min}</span><i>…</i><span>{row.max}</span></span> },
    { key: "index", label: t("columns.index"), width: "108px", render: (row) => <Availability value={row.columnIndex} /> },
    { key: "offset", label: t("columns.dataOffset"), width: "116px", align: "end", render: (row) => formats.bytes(row.dataOffset) },
  ];
  return (
    <Panel
      title={t("columns.title")}
      subtitle={page
        ? t("columns.pageRange", {
            rowGroup,
            first: formats.number(first),
            last: formats.number(last),
            total: formats.number(page.total),
          })
        : t("columns.subtitle", { rowGroup, count: "…" })}
      flush
      actions={
        <Fragment>
          {ui.busy === "columns" && <span className="loading-label"><Spinner /> {t("columns.readingMetadata")}</span>}
          {page && page.total > page.limit && (
            <div className="pager">
              <button
                aria-label={t("columns.previousPage")}
                disabled={page.offset === 0 || ui.busy === "columns"}
                onClick={() => void actions.loadColumnChunkPage(rowGroup, Math.max(0, page.offset - page.limit))}
              >
                ‹
              </button>
              <span>{Math.floor(page.offset / page.limit) + 1} / {Math.max(1, Math.ceil(page.total / page.limit))}</span>
              <button
                aria-label={t("columns.nextPage")}
                disabled={last >= page.total || ui.busy === "columns"}
                onClick={() => void actions.loadColumnChunkPage(rowGroup, page.offset + page.limit)}
              >
                ›
              </button>
            </div>
          )}
        </Fragment>
      }
    >
      <VirtualTable
        ariaLabel={t("columns.ariaLabel", { rowGroup })}
        columns={columns}
        rows={rows}
        rowKey={(row) => `${row.rowGroup}-${row.ordinal}`}
        selectedKey={ui.selectedColumn ? `${ui.selectedColumn.rowGroup}-${ui.selectedColumn.ordinal}` : null}
        onSelect={actions.selectColumn}
        height={height}
        emptyLabel={t("columns.empty")}
      />
    </Panel>
  );
}

export function QueryEditor({
  query,
  busy,
  onRun,
  compact = false,
}: {
  query: QueryResult | null;
  busy: boolean;
  onRun(sql: string): Promise<void>;
  compact?: boolean;
}) {
  const { formats, t } = useI18n();
  const [sql, setSql] = useState(query?.sql ?? defaultSql);
  useEffect(() => {
    if (query?.sql) setSql(query.sql);
  }, [query?.runId]);
  return (
    <Panel
      title={t("query.title")}
      subtitle={t("query.subtitle")}
      className="query-editor-panel"
      actions={
        <button className="run-button" disabled={busy || !sql.trim()} onClick={() => void onRun(sql)}>
          {busy ? <Spinner /> : <PlayGlyph />} {busy ? t("query.running") : t("query.runObserve")}
        </button>
      }
    >
      <div className={`sql-editor ${compact ? "is-compact" : ""}`}>
        <div className="sql-gutter" aria-hidden="true">
          {sql.split("\n").map((_, index) => <span key={index}>{index + 1}</span>)}
        </div>
        <textarea
          aria-label={t("query.ariaLabel")}
          spellCheck={false}
          value={sql}
          onChange={(event) => setSql(event.target.value)}
        />
      </div>
      {query && (
        <div className="run-summary">
          <span className="status-light is-complete" />
          <strong>{query.runId}</strong>
          <span>{formats.duration(query.durationMs)}</span>
          <span>{t("query.previewRowsReported", {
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

export function PlanPanel({ query, height = 350 }: { query: QueryResult | null; height?: number }) {
  const { t } = useI18n();
  const [mode, setMode] = useState<"logical" | "physical" | "metrics">("metrics");
  if (!query) return <UnavailablePanel title={t("plan.unavailableTitle")} message={t("plan.unavailableMessage")} />;
  const plan = mode === "logical" ? query.logicalPlan : mode === "physical" ? query.physicalPlan : query.metricsPlan;
  return (
    <Panel
      title={t("plan.executedTitle")}
      subtitle={mode === "metrics" ? t("plan.terminalMetricsSubtitle") : t("plan.structuredSnapshotSubtitle")}
      flush
      actions={<Segmented
        value={mode}
        items={[
          ["logical", t("plan.logical")],
          ["physical", t("plan.physical")],
          ["metrics", t("plan.metrics")],
        ]}
        onChange={(value) => setMode(value as typeof mode)}
      />}
    >
      <VirtualLines text={plan} height={height} />
      <div className="evidence-legend">
        <span><i className="evidence-dot observed" />{t("plan.observedBinding")}</span>
        <span><i className="evidence-dot declared" />{t("plan.declaredTarget")}</span>
        <span><i className="evidence-dot suggestion" />{t("plan.suggestionOnly")}</span>
      </div>
    </Panel>
  );
}

export function ResultTable({ query, height = 340 }: { query: QueryResult | null; height?: number }) {
  const { formats, t } = useI18n();
  if (!query) return <UnavailablePanel title={t("results.title")} message={t("results.unavailableMessage")} />;
  const columns: VirtualColumn<Array<string | number | boolean | null>>[] = query.columns.map((column, columnIndex) => ({
    key: `${columnIndex}-${column.name}`,
    label: <span className="result-header"><span>{column.name}</span><small>{column.type}</small></span>,
    width: columnIndex === 0 ? "160px" : "190px",
    align: columnIndex > 1 ? "end" : "start",
    render: (row) => formatCell(row[columnIndex], formats.number),
  }));
  return (
    <Panel
      title={t("results.title")}
      subtitle={t("results.captureSummary", { captured: formats.number(query.rows.length), total: formats.number(query.totalRows) })}
      flush
      actions={<Tag tone="accent">{t("results.boundedPreview")}</Tag>}
    >
      <VirtualTable
        ariaLabel={t("results.ariaLabel")}
        columns={columns}
        rows={query.rows}
        rowKey={(_, index) => index}
        height={height}
      />
    </Panel>
  );
}

function formatCell(value: string | number | boolean | null, formatNumber: (value: number) => string) {
  if (value === null) return <span className="null-value">NULL</span>;
  if (typeof value === "number") return formatNumber(value);
  return String(value);
}

export function ArrowPanel({ query, height = 338 }: { query: QueryResult | null; height?: number }) {
  const { formats, t } = useI18n();
  if (!query) return <UnavailablePanel title={t("arrow.unavailableTitle")} message={t("arrow.unavailableMessage")} />;
  const columns: VirtualColumn<ArrowBatchSummary>[] = [
    { key: "id", label: t("arrow.batch"), width: "150px", render: (batch) => <code>{batch.id}</code> },
    { key: "partition", label: t("arrow.partition"), width: "88px", align: "end", render: (batch) => batch.partition },
    { key: "sequence", label: t("arrow.sequence"), width: "64px", align: "end", render: (batch) => batch.sequence },
    { key: "rows", label: t("arrow.rows"), width: "96px", align: "end", render: (batch) => formats.number(batch.rows) },
    { key: "shape", label: t("arrow.shape"), width: "96px", render: (batch) => `${batch.rows} × ${batch.columns}` },
    { key: "span", label: t("arrow.logicalSpan"), width: "118px", align: "end", render: (batch) => formats.bytes(batch.logicalBytes) },
    { key: "allocation", label: t("arrow.knownAllocation"), width: "138px", align: "end", render: (batch) => formats.bytes(batch.allocationBytes) },
    { key: "nulls", label: t("arrow.physicalNulls"), width: "116px", align: "end", render: (batch) => batch.nullCount },
    { key: "schema", label: t("arrow.schemaFingerprint"), width: "166px", render: (batch) => <code>{batch.schemaFingerprint}</code> },
    { key: "layout", label: t("arrow.layoutSignature"), width: "154px", render: (batch) => <code>{batch.layoutSignature}</code> },
  ];
  return (
    <Panel
      title={t("arrow.observationsTitle")}
      subtitle={t("arrow.subtitle")}
      flush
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

export function DetailInspector({ data, ui }: { data: InspectorData; ui: InspectorUiState }) {
  const { formats, t } = useI18n();
  const selectedGroup = data.rowGroups.find((group) => group.ordinal === ui.selectedRowGroup);
  if (ui.selectedColumn) {
    const chunk = ui.selectedColumn;
    return (
      <aside className="detail-inspector">
        <InspectorHeader kicker={t("inspector.rowGroupColumnKicker", { rowGroup: chunk.rowGroup, column: chunk.ordinal })} title={chunk.path} />
        <DefinitionRows rows={[
          [t("inspector.physical"), chunk.physicalType],
          [t("inspector.logical"), chunk.logicalType],
          [t("inspector.codec"), chunk.codec],
          [t("inspector.encodings"), chunk.encodings.join(" · ")],
          [t("inspector.values"), formats.number(chunk.values)],
          [t("inspector.nulls"), chunk.nullCount === null ? t("inspector.unknown") : formats.number(chunk.nullCount)],
          [t("inspector.compressed"), formats.bytes(chunk.compressedBytes)],
          [t("inspector.uncompressed"), formats.bytes(chunk.uncompressedBytes)],
          [t("inspector.dataOffset"), formats.bytes(chunk.dataOffset)],
        ]} />
        <EvidencePath items={[t("evidence.columnChunk", { path: chunk.path }), t("inspector.rowGroup", { rowGroup: chunk.rowGroup }), t("evidence.sourceRevision")]} />
      </aside>
    );
  }
  if (selectedGroup) {
    return (
      <aside className="detail-inspector">
        <InspectorHeader kicker={t("inspector.parquetStructure")} title={t("inspector.rowGroup", { rowGroup: selectedGroup.ordinal })} />
        <DefinitionRows rows={[
          [t("inspector.rows"), formats.number(selectedGroup.rows)],
          [t("inspector.columns"), formats.number(selectedGroup.columns)],
          [t("inspector.compressed"), formats.bytes(selectedGroup.compressedBytes)],
          [t("inspector.uncompressed"), formats.bytes(selectedGroup.uncompressedBytes)],
          [t("inspector.compression"), formats.ratio(selectedGroup.uncompressedBytes, selectedGroup.compressedBytes)],
          [t("inspector.fileOffset"), formats.bytes(selectedGroup.offset)],
          [t("inspector.indexCoverage"), `${Math.round(selectedGroup.indexCoverage * 100)}%`],
        ]} />
        <EvidencePath items={[t("inspector.rowGroup", { rowGroup: selectedGroup.ordinal }), t("evidence.parquetObject"), t("evidence.sourceRevision")]} />
      </aside>
    );
  }
  const overview = data.overview;
  return (
    <aside className="detail-inspector">
      <InspectorHeader kicker={t("inspector.inspectionAnchor")} title={overview?.sourceName ?? t("inspector.nothingSelected")} />
      {overview ? <DefinitionRows rows={[
        [t("inspector.revision"), overview.sourceRevision],
        [t("inspector.manifestObject"), "#0"],
        [t("inspector.binding"), t("overview.verified")],
        [t("inspector.rows"), formats.number(overview.rowCount)],
        [t("inspector.footer"), t("inspector.loaded")],
      ]} /> : <p className="muted inspector-empty">{t("inspector.emptyMessage")}</p>}
      {overview && <EvidencePath items={[t("evidence.sourceRevision"), t("evidence.object"), t("evidence.parquetFooter")]} />}
    </aside>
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
  const overview = data.overview;
  if (!overview) return <SourceHero overview={null} onOpen={() => void actions.pickFile()} busy={ui.busy === "opening"} />;
  switch (section) {
    case "overview": return <OverviewPanel overview={overview} />;
    case "schema": return <SchemaTree schema={overview.schema} />;
    case "row-groups": return <RowGroupTable data={data} ui={ui} actions={actions} />;
    case "columns": return <ColumnChunkTable data={data} ui={ui} actions={actions} />;
    case "query": return <QueryEditor query={data.query} busy={ui.busy === "query"} onRun={actions.runQuery} />;
    case "plan": return <PlanPanel query={data.query} />;
    case "results": return <ResultTable query={data.query} />;
    case "arrow": return <ArrowPanel query={data.query} />;
  }
}

export function SideNavigator({
  active,
  onSelect,
  query,
}: {
  active: SectionKey;
  onSelect(section: SectionKey): void;
  query: QueryResult | null;
}) {
  const { formats, t } = useI18n();
  return (
    <nav className="side-navigator" aria-label={t("nav.ariaLabel")}>
      <NavGroup label={t("nav.parquet")}>
        {sections.slice(0, 4).map((section) => (
          <NavButton key={section.key} section={section.key} active={active === section.key} onSelect={onSelect} />
        ))}
      </NavGroup>
      <NavGroup label={t("nav.dataFusion")}>
        {sections.slice(4).map((section) => (
          <NavButton key={section.key} section={section.key} active={active === section.key} onSelect={onSelect} disabled={!query && section.key !== "query"} />
        ))}
      </NavGroup>
      {query && (
        <div className="run-cell">
          <span className="status-light is-complete" />
          <div><strong>{query.runId}</strong><span>{t("nav.completed", { duration: formats.duration(query.durationMs) })}</span></div>
        </div>
      )}
    </nav>
  );
}

function NavGroup({ label, children }: { label: string; children: ReactNode }) {
  return <div className="nav-group"><div className="nav-group__label">{label}</div>{children}</div>;
}

function NavButton({ section, active, onSelect, disabled = false }: { section: SectionKey; active: boolean; onSelect(section: SectionKey): void; disabled?: boolean }) {
  const { t } = useI18n();
  const config = sections.find((item) => item.key === section)!;
  return (
    <button className={`nav-button ${active ? "is-active" : ""}`} onClick={() => onSelect(section)} disabled={disabled}>
      <SectionGlyph section={section} />
      <span>{t(config.shortKey)}</span>
      {section === "row-groups" && <kbd>⌘2</kbd>}
    </button>
  );
}

export function Panel({
  title,
  subtitle,
  actions,
  children,
  flush = false,
  className = "",
}: {
  title: string;
  subtitle?: string;
  actions?: ReactNode;
  children: ReactNode;
  flush?: boolean;
  className?: string;
}) {
  return (
    <section className={`panel ${flush ? "is-flush" : ""} ${className}`}>
      <div className="panel__header">
        <div><h2>{title}</h2>{subtitle && <p>{subtitle}</p>}</div>
        {actions && <div className="panel__actions">{actions}</div>}
      </div>
      <div className="panel__body">{children}</div>
    </section>
  );
}

export function SectionTitle({ title, subtitle }: { title: string; subtitle?: string }) {
  return <div className="section-title"><h3>{title}</h3>{subtitle && <span>{subtitle}</span>}</div>;
}

export function DefinitionRows({ rows }: { rows: Array<[string, ReactNode]> }) {
  return (
    <dl className="definition-rows">
      {rows.map(([term, value]) => (
        <Fragment key={term}><dt>{term}</dt><dd>{value}</dd></Fragment>
      ))}
    </dl>
  );
}

export function Tag({ children, tone = "neutral" }: { children: ReactNode; tone?: "neutral" | "positive" | "accent" | "warning" }) {
  return <span className={`tag tag--${tone}`}>{children}</span>;
}

export function Segmented({ value, items, onChange }: { value: string; items: Array<[string, string]>; onChange(value: string): void }) {
  return <div className="segmented">{items.map(([key, label]) => <button key={key} className={value === key ? "is-active" : ""} onClick={() => onChange(key)}>{label}</button>)}</div>;
}

export function EvidencePath({ items }: { items: string[] }) {
  const { t } = useI18n();
  return (
    <div className="evidence-path">
      <div className="eyebrow">{t("evidence.title")}</div>
      {items.map((item, index) => (
        <Fragment key={item}>
          <button>{item}</button>
          {index < items.length - 1 && <span>←</span>}
        </Fragment>
      ))}
      <p><i className="evidence-dot observed" /> {t("evidence.disclaimer")}</p>
    </div>
  );
}

export function ErrorBanner({ error, onDismiss }: { error: string | null; onDismiss?(): void }) {
  const { t } = useI18n();
  if (!error) return null;
  return <div className="error-banner" role="alert"><WarningGlyph /><span>{error}</span>{onDismiss && <button onClick={onDismiss}>{t("error.dismiss")}</button>}</div>;
}

function Kpi({ label, value, detail }: { label: string; value: string; detail: string }) {
  return <div className="kpi"><span>{label}</span><strong>{value}</strong><small title={detail}>{detail}</small></div>;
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

function InspectorHeader({ kicker, title }: { kicker: string; title: string }) {
  const { t } = useI18n();
  return <div className="inspector-header"><span>{kicker}</span><h2>{title}</h2><button aria-label={t("inspector.moreActions")}>•••</button></div>;
}

function UnavailablePanel({ title, message }: { title: string; message: string }) {
  return <Panel title={title}><div className="unavailable-panel"><span>∅</span><p>{message}</p></div></Panel>;
}

export function Spinner() {
  return <span className="spinner" aria-hidden="true" />;
}

export function FolderGlyph() {
  return <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M1.5 4.25h5l1.3 1.5h6.7v6.5a1.5 1.5 0 0 1-1.5 1.5H3a1.5 1.5 0 0 1-1.5-1.5v-8Z"/><path d="M1.5 5.75v-2A1.5 1.5 0 0 1 3 2.25h3l1.3 1.5H13a1.5 1.5 0 0 1 1.5 1.5v.5"/></svg>;
}

function FileGlyph() {
  return <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 2.5h8l4 4V21.5H6z"/><path d="M14 2.5v4h4M9 11.5h6M9 15h6M9 18.5h4"/></svg>;
}

function PlayGlyph() {
  return <svg viewBox="0 0 16 16" aria-hidden="true"><path d="m4.5 2.8 8 5.2-8 5.2z"/></svg>;
}

function WarningGlyph() {
  return <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 1.8 15 14H1z"/><path d="M8 5.4v4.3M8 12.1v.1"/></svg>;
}

function SectionGlyph({ section }: { section: SectionKey }) {
  const paths: Record<SectionKey, ReactNode> = {
    overview: <><rect x="2" y="2" width="12" height="12" rx="2"/><path d="M5 6h6M5 9h6"/></>,
    schema: <><path d="M3 2.5h4v3H3zM9 10.5h4v3H9zM9 2.5h4v3H9zM3 10.5h4v3H3zM7 4h2M5 5.5v5M11 5.5v5M7 12h2"/></>,
    "row-groups": <><path d="M2 2.5h12v3H2zM2 6.5h12v3H2zM2 10.5h12v3H2z"/></>,
    columns: <><path d="M2 2.5h3v11H2zM6.5 2.5h3v11h-3zM11 2.5h3v11h-3z"/></>,
    query: <><path d="M2 3h12v9H2zM4 6l2 2-2 2M8 10h3"/></>,
    plan: <><circle cx="4" cy="4" r="1.5"/><circle cx="12" cy="4" r="1.5"/><circle cx="8" cy="12" r="1.5"/><path d="M5.5 4h5M4.8 5.3 7.3 10.7M11.2 5.3 8.7 10.7"/></>,
    results: <><rect x="2" y="2.5" width="12" height="11" rx="1"/><path d="M2 6h12M6 2.5v11M10 2.5v11"/></>,
    arrow: <><path d="M2 8h10M9 4.5 12.5 8 9 11.5"/><circle cx="3" cy="8" r="1.5"/></>,
  };
  return <svg className="section-glyph" viewBox="0 0 16 16" aria-hidden="true">{paths[section]}</svg>;
}
