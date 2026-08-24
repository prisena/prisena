import { useI18n } from "../../i18n";
import { pageWindow } from "../../shared/paging";
import type {
  AvroBlock,
  AvroFileOverview,
  AvroFileRoute,
  AvroInspectorActions,
  AvroInspectorData,
  AvroSchemaNode,
  OrcPage,
} from "../../types";
import { ByteSampleView } from "../parquet/ByteSampleView";
import { DrillLink } from "../primitives/DrillLink";
import { OverviewMetricStrip } from "../primitives/OverviewMetrics";
import { Panel } from "../primitives/Panel";
import { StructureLedger } from "../primitives/StructureLedger";
import { Tag } from "../primitives/Tag";
import { TargetHeader } from "../primitives/TargetHeader";
import { Pager } from "../table/Pager";
import { evidenceColumns } from "../table/columns";
import { TABLE_HEIGHT } from "../table/tableGeometry";
import {
  VirtualTable,
  type ViewportHeight,
  type VirtualColumn,
} from "../table/VirtualTable";

type AvroStructureActions = Pick<
  AvroInspectorActions,
  "selectAvroBlock"
>;

/**
 * Format-native Avro structure presentation.
 *
 * Navigation callbacks rather than routes keep this module at the presentation
 * seam: the Workbench owns typed Editor navigation and retained-structure
 * paging; this implementation owns Avro Header, Writer Schema, and Data Block
 * vocabulary and layout.
 */
export function AvroStructureView({
  data,
  actions,
  route,
  height = TABLE_HEIGHT.parquetMetadata,
  scrollTop,
  onScrollTopChange,
  onOpenSchema,
  onOpenBlocks,
  onOpenStoredPayload,
  onSchemaPageChange,
  onBlockPageChange,
}: {
  data: AvroInspectorData;
  actions: AvroStructureActions;
  route: AvroFileRoute;
  height?: ViewportHeight;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
  onOpenSchema?(): void;
  onOpenBlocks?(): void;
  onOpenStoredPayload?(): void;
  onSchemaPageChange?(offset: number): void | Promise<void>;
  onBlockPageChange?(offset: number): void | Promise<void>;
}) {
  if (route.page === "overview") {
    return data.overview
      ? (
          <AvroOverviewPanel
            overview={data.overview}
            onOpenSchema={onOpenSchema}
            onOpenBlocks={onOpenBlocks}
          />
        )
      : null;
  }
  if (route.page === "header") return <AvroHeaderView data={data} />;
  if (route.page === "schema") {
    return (
      <AvroSchemaTable
        page={data.schema}
        height={height}
        scrollTop={scrollTop}
        onScrollTopChange={onScrollTopChange}
        onPageChange={onSchemaPageChange}
      />
    );
  }
  if (route.page === "blocks") {
    return (
      <AvroBlockTable
        page={data.blocks}
        onSelect={actions.selectAvroBlock}
        height={height}
        scrollTop={scrollTop}
        onScrollTopChange={onScrollTopChange}
        onPageChange={onBlockPageChange}
      />
    );
  }

  const block = data.blocks?.items.find((item) => item.ordinal === route.block);
  return (
    <AvroBlockView
      key={route.block}
      overview={data.overview}
      blockOrdinal={route.block}
      block={block}
      detail={data.blockDetails[route.block]}
      detailState={data.blockDetail?.block === route.block
        ? data.blockDetail
        : null}
      onOpenStoredPayload={onOpenStoredPayload}
    />
  );
}

export function AvroOverviewPanel({
  overview,
  onOpenSchema,
  onOpenBlocks,
}: {
  overview: AvroFileOverview;
  onOpenSchema?(): void;
  onOpenBlocks?(): void;
}) {
  const { formats, t } = useI18n();
  return (
    <div className="overview-panel avro-overview-panel">
      <TargetHeader overview={overview} />
      <OverviewMetricStrip
        metrics={[
          {
            id: "objects",
            icon: "results",
            tone: "data",
            label: t("avro.objects"),
            value: formats.compact(overview.objectCount),
            detail: t("avro.objectsDetail", { count: formats.number(overview.objectCount) }),
          },
          {
            id: "blocks",
            icon: "rowGroup",
            tone: "row-group",
            label: t("avro.dataBlocks"),
            value: formats.number(overview.blockCount),
            detail: t("avro.blocksDetail"),
            action: onOpenBlocks && {
              label: t("avro.openBlocks", { count: formats.number(overview.blockCount) }),
              onActivate: onOpenBlocks,
            },
          },
          {
            id: "schema-nodes",
            icon: "schema",
            tone: "schema",
            label: t("avro.schemaNodes"),
            value: formats.number(overview.schemaNodeCount),
            detail: t("avro.schemaDetail"),
            action: onOpenSchema && {
              label: t("avro.openSchema", { count: formats.number(overview.schemaNodeCount) }),
              onActivate: onOpenSchema,
            },
          },
          {
            id: "file-size",
            icon: "avro",
            tone: "file",
            label: t("overview.fileSize"),
            value: formats.bytes(overview.fileSize),
            detail: t("avro.fileSizeDetail", { codec: overview.codec }),
          },
        ]}
      />
      <StructureLedger
        label={t("avro.overviewLedger", { source: overview.sourceName })}
        groups={[
          {
            id: "avro-container",
            icon: "avro",
            tone: "file",
            title: t("avro.container"),
            subtitle: t("avro.containerSubtitle"),
            rows: [
              { term: t("avro.containerTerm"), rank: "lead", value: { kind: "text", value: "Avro OCF" } },
              { term: t("overview.codec"), value: { kind: "chips", values: [overview.codec] } },
              { term: t("avro.header"), value: { kind: "bytes", value: overview.headerBytes } },
              { term: t("avro.metadataEntries"), value: { kind: "count", value: overview.metadataEntryCount } },
            ],
          },
          {
            id: "avro-writer-schema",
            icon: "schema",
            tone: "schema",
            title: t("avro.writerSchema"),
            subtitle: t("avro.writerSchemaSubtitle"),
            rows: [
              { term: t("avro.schemaNodes"), rank: "lead", value: { kind: "count", value: overview.schemaNodeCount } },
              { term: t("avro.ownedStrings"), value: { kind: "bytes", value: overview.ownedStringBytes } },
            ],
          },
          {
            id: "avro-data-blocks",
            icon: "rowGroup",
            tone: "row-group",
            title: t("avro.blockDirectory"),
            subtitle: t("avro.blockDirectorySubtitle"),
            rows: [
              { term: t("avro.dataBlocks"), rank: "lead", value: { kind: "count", value: overview.blockCount } },
              { term: t("avro.objects"), value: { kind: "count", value: overview.objectCount } },
              { term: t("overview.revisionBinding"), rank: "trace", value: { kind: "text", value: t("overview.verified") } },
            ],
          },
        ]}
      />
    </div>
  );
}

export function AvroStoredPayloadView({
  data,
  block,
  onBack,
}: {
  data: AvroInspectorData;
  block: number;
  onBack(): void;
}) {
  const { t } = useI18n();
  const detail = data.blockDetails[block];
  if (!detail) {
    return (
      <div className="page-detail-state" role="status">
        <strong>{t("avro.storedPayloadUnavailable")}</strong>
        <p>{t("avro.storedPayloadUnavailableDetail")}</p>
        <button type="button" onClick={onBack}>{t("avro.backToBlock")}</button>
      </div>
    );
  }
  return (
    <ByteSampleView
      evidence={{
        subject: t("avro.storedPayloadSubject", { block }),
        hex: base64ToHex(detail.storedSampleBase64),
        retainedBytes: detail.sampledBytes,
        totalBytes: detail.block.storedBytes,
        sampleTruncated: detail.sampleTruncated,
        codec: data.overview?.codec,
      }}
      backLabel={t("avro.backToBlock")}
      onBack={onBack}
    />
  );
}

function AvroHeaderView({ data }: { data: AvroInspectorData }) {
  const { t } = useI18n();
  const overview = data.overview;
  return (
    <div className="native-detail-page is-table-stack avro-header-page">
      <StructureLedger
        label={t("avro.headerLedger")}
        groups={[
          {
            id: "avro-header-framing",
            icon: "avro",
            tone: "file",
            title: t("avro.header"),
            subtitle: t("avro.headerSubtitle"),
            rows: [
              { term: t("avro.headerBytes"), rank: "lead", value: overview ? { kind: "bytes", value: overview.headerBytes } : { kind: "missing", label: t("inspector.notReported") } },
              { term: t("avro.metadataEntries"), value: overview ? { kind: "count", value: overview.metadataEntryCount } : { kind: "missing", label: t("inspector.notReported") } },
              { term: t("overview.codec"), value: overview ? { kind: "chips", values: [overview.codec] } : { kind: "missing", label: t("inspector.notReported") } },
            ],
          },
          {
            id: "avro-header-schema",
            icon: "schema",
            tone: "schema",
            title: t("avro.writerSchemaBinding"),
            subtitle: t("avro.writerSchemaBindingSubtitle"),
            rows: [
              { term: t("avro.schemaNodes"), rank: "lead", value: overview ? { kind: "count", value: overview.schemaNodeCount } : { kind: "missing", label: t("inspector.notReported") } },
              { term: t("avro.schemaJson"), value: data.header ? { kind: "status", label: t("avro.retained"), tone: "positive" } : { kind: "missing", label: t("avro.loading") } },
            ],
          },
        ]}
      />
      <Panel title={t("avro.writerSchemaJson")} subtitle={t("avro.writerSchemaJsonSubtitle")} surface="metadata">
        <pre className="raw-evidence-block">{data.header?.writerSchemaJson ?? t("avro.loadingHeader")}</pre>
      </Panel>
    </div>
  );
}

function AvroSchemaTable({ page, height, scrollTop, onScrollTopChange, onPageChange }: {
  page: OrcPage<AvroSchemaNode> | null;
  height: ViewportHeight;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
  onPageChange?(offset: number): void | Promise<void>;
}) {
  const { formats, t } = useI18n();
  const columns: VirtualColumn<AvroSchemaNode>[] = [
    { key: "pointer", label: t("avro.pointer"), width: 280, minWidth: 180, maxWidth: 520, grow: 2, sortValue: (node) => node.pointer, render: (node) => <code>{node.pointer}</code> },
    { key: "kind", label: t("avro.kind"), width: 190, minWidth: 130, maxWidth: 300, sortValue: (node) => node.kind, render: (node) => <Tag tone="accent">{node.kind}</Tag> },
    { key: "name", label: t("avro.name"), width: 240, minWidth: 150, maxWidth: 440, grow: 1, sortValue: (node) => node.name, render: (node) => node.name ? <code>{node.name}</code> : <span className="muted">—</span> },
  ];
  return (
    <AvroPagedTable
      title={t("avro.writerSchema")}
      ariaLabel={t("avro.schemaAria")}
      page={page}
      columns={columns}
      rowKey={(node) => node.pointer}
      emptyLabel={t("avro.schemaEmpty")}
      previousLabel={t("avro.previousSchemaPage")}
      nextLabel={t("avro.nextSchemaPage")}
      onPageChange={onPageChange}
      height={height}
      scrollTop={scrollTop}
      onScrollTopChange={onScrollTopChange}
      formatRange={(window) => t("avro.schemaRange", { first: formats.number(window.first), last: formats.number(window.last), total: formats.number(page?.total ?? 0) })}
    />
  );
}

function AvroBlockTable({ page, onSelect, height, scrollTop, onScrollTopChange, onPageChange }: {
  page: OrcPage<AvroBlock> | null;
  onSelect(block: AvroBlock): void | Promise<void>;
  height: ViewportHeight;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
  onPageChange?(offset: number): void | Promise<void>;
}) {
  const { formats, t } = useI18n();
  const measured = evidenceColumns(formats);
  const columns: VirtualColumn<AvroBlock>[] = [
    {
      key: "block",
      label: t("avro.dataBlock"),
      width: 126,
      minWidth: 104,
      maxWidth: 180,
      tone: "row-group",
      sortValue: (block) => block.ordinal,
      render: (block) => (
        <DrillLink aria-label={t("avro.openBlock", { block: block.ordinal })} onClick={() => void onSelect(block)}>
          <code>#{block.ordinal}</code>
        </DrillLink>
      ),
    },
    measured.number({ key: "objects", label: t("avro.objects"), width: 120, value: (block) => block.objectCount }),
    measured.bytes({ key: "stored", label: t("avro.storedPayload"), width: 142, value: (block) => block.storedBytes }),
    measured.bytes({ key: "framing", label: t("avro.framingOffset"), width: 142, value: (block) => block.framingOffset }),
    measured.bytes({ key: "payload", label: t("avro.payloadOffset"), width: 142, value: (block) => block.payloadOffset }),
    measured.bytes({ key: "sync", label: t("avro.syncOffset"), width: 132, value: (block) => block.syncOffset }),
  ];
  return (
    <AvroPagedTable
      title={t("avro.blocksTitle")}
      ariaLabel={t("avro.blocksAria")}
      page={page}
      columns={columns}
      rowKey={(block) => block.blockReference}
      onSelect={onSelect}
      emptyLabel={t("avro.blocksEmpty")}
      previousLabel={t("avro.previousBlockPage")}
      nextLabel={t("avro.nextBlockPage")}
      onPageChange={onPageChange}
      height={height}
      scrollTop={scrollTop}
      onScrollTopChange={onScrollTopChange}
      formatRange={(window) => t("avro.blocksRange", { first: formats.number(window.first), last: formats.number(window.last), total: formats.number(page?.total ?? 0) })}
    />
  );
}

function AvroBlockView({ overview, blockOrdinal, block, detail, detailState, onOpenStoredPayload }: {
  overview: AvroFileOverview | null;
  blockOrdinal: number;
  block?: AvroBlock;
  detail?: AvroInspectorData["blockDetails"][number];
  detailState: AvroInspectorData["blockDetail"];
  onOpenStoredPayload?(): void;
}) {
  const { t } = useI18n();
  if (!block) {
    return (
      <Panel title={t("avro.blockLabel", { block: blockOrdinal })} surface="metadata">
        <div className="preview-tool-surface__state is-error" role="status">
          <strong>{t("avro.blockMissing")}</strong>
        </div>
      </Panel>
    );
  }
  return (
    <div className="native-detail-page is-table-stack avro-block-page">
      <StructureLedger
        label={t("avro.blockLedger", { block: block.ordinal })}
        groups={[
          {
            id: "avro-block-identity",
            icon: "rowGroup",
            tone: "row-group",
            title: t("avro.blockLabel", { block: block.ordinal }),
            subtitle: t("avro.blockIdentitySubtitle"),
            rows: [
              { term: t("avro.dataBlock"), rank: "lead", value: { kind: "code", value: `#${block.ordinal}` } },
              { term: t("avro.objects"), value: { kind: "count", value: block.objectCount } },
              { term: t("overview.codec"), value: overview ? { kind: "chips", values: [overview.codec] } : { kind: "missing", label: t("inspector.notReported") } },
            ],
          },
          {
            id: "avro-block-layout",
            icon: "dataFile",
            tone: "data",
            title: t("avro.storedFraming"),
            subtitle: t("avro.storedFramingSubtitle"),
            rows: [
              { term: t("avro.storedPayload"), rank: "lead", value: { kind: "bytes", value: block.storedBytes } },
              { term: t("avro.framingOffset"), rank: "trace", value: { kind: "bytes", value: block.framingOffset } },
              { term: t("avro.payloadOffset"), rank: "trace", value: { kind: "bytes", value: block.payloadOffset } },
              { term: t("avro.syncOffset"), rank: "trace", value: { kind: "bytes", value: block.syncOffset } },
            ],
          },
        ]}
      />
      {detailState?.loading && (
        <div className="page-detail-state" role="status" aria-busy="true">
          <strong>{t("avro.detailLoadingTitle")}</strong>
          <p>{t("avro.detailLoadingMessage")}</p>
        </div>
      )}
      {detailState?.error && (
        <div className="page-detail-state is-error" role="alert">
          <strong>{t("avro.detailFailed")}</strong>
          <p>{detailState.error}</p>
        </div>
      )}
      {detail && (
        <StructureLedger
          label={t("avro.detailLedger", { block: block.ordinal })}
          className="avro-block-detail"
          groups={[
            {
              id: "avro-block-sample",
              icon: "dataFile",
              tone: "data",
              title: t("avro.boundedSample"),
              subtitle: t("avro.boundedSampleSubtitle"),
              rows: [
                { term: t("avro.sampledBytes"), rank: "lead", value: { kind: "bytes", value: detail.sampledBytes, of: block.storedBytes } },
                { term: t("avro.storedPayload"), value: { kind: "bytes", value: block.storedBytes, of: block.storedBytes } },
                { term: t("avro.sampleStatus"), value: { kind: "status", label: t(detail.sampleTruncated ? "avro.truncated" : "avro.complete"), tone: detail.sampleTruncated ? "warning" : "positive" } },
                { term: t("avro.payloadMeaning"), rank: "trace", value: { kind: "text", value: t("avro.payloadMeaningValue") } },
              ],
            },
          ]}
        />
      )}
      {detail && detail.sampledBytes > 0 && onOpenStoredPayload && (
        <button type="button" className="ghost-button avro-block-detail__stored-payload" onClick={onOpenStoredPayload}>
          {t("avro.inspectStoredPayload")}
        </button>
      )}
    </div>
  );
}

function AvroPagedTable<T>({ title, ariaLabel, page, columns, rowKey, onSelect, emptyLabel, previousLabel, nextLabel, onPageChange, height, scrollTop, onScrollTopChange, formatRange }: {
  title: string;
  ariaLabel: string;
  page: OrcPage<T> | null;
  columns: VirtualColumn<T>[];
  rowKey(item: T): string | number;
  onSelect?(item: T): void | Promise<void>;
  emptyLabel: string;
  previousLabel: string;
  nextLabel: string;
  onPageChange?(offset: number): void | Promise<void>;
  height: ViewportHeight;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
  formatRange(window: ReturnType<typeof pageWindow>): string;
}) {
  const window = pageWindow({
    offset: page?.offset ?? 0,
    limit: page?.limit ?? 100,
    total: page?.total ?? 0,
    itemCount: page?.items.length ?? 0,
  });
  return (
    <Panel
      title={title}
      subtitle={formatRange(window)}
      flush
      surface="metadata"
      className={height === "fill" ? "adaptive-data-panel" : ""}
      actions={(
        <Pager
          offset={page?.offset ?? 0}
          limit={page?.limit ?? 100}
          total={page?.total ?? 0}
          itemCount={page?.items.length ?? 0}
          disabled={page === null || !onPageChange}
          previousLabel={previousLabel}
          nextLabel={nextLabel}
          onPageChange={(offset) => void onPageChange?.(offset)}
        />
      )}
    >
      <VirtualTable
        ariaLabel={ariaLabel}
        columns={columns}
        rows={page?.items ?? []}
        rowKey={rowKey}
        onSelect={onSelect ? (item) => void onSelect(item) : undefined}
        emptyLabel={emptyLabel}
        height={height}
        scrollTop={scrollTop}
        onScrollTopChange={onScrollTopChange}
      />
    </Panel>
  );
}

function base64ToHex(value: string): string {
  try {
    return Array.from(atob(value), (character) => (
      character.charCodeAt(0).toString(16).padStart(2, "0")
    )).join("");
  } catch {
    return "";
  }
}
