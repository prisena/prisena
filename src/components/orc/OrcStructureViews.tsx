import type { ReactNode } from "react";
import { useI18n } from "../../i18n";
import { pageWindow } from "../../shared/paging";
import type {
  OrcColumn,
  OrcFileOverview,
  OrcFileRoute,
  OrcInspectorActions,
  OrcInspectorData,
  OrcPage,
  OrcSchemaNode,
  OrcStream,
  OrcStripe,
} from "../../types";
import { DrillLink } from "../primitives/DrillLink";
import { OverviewMetricStrip } from "../primitives/OverviewMetrics";
import { Panel } from "../primitives/Panel";
import { StructureLedger } from "../primitives/StructureLedger";
import type { EvidenceGroup } from "../primitives/structureEvidence";
import { Tag } from "../primitives/Tag";
import { TargetHeader } from "../primitives/TargetHeader";
import { StorageTypeTag } from "../primitives/StorageSemantics";
import { ByteSampleView } from "../parquet/ByteSampleView";
import { Pager } from "../table/Pager";
import { evidenceColumns } from "../table/columns";
import { TABLE_HEIGHT } from "../table/tableGeometry";
import {
  VirtualTable,
  type ViewportHeight,
  type VirtualColumn,
} from "../table/VirtualTable";

type OrcStructureActions = Pick<
  OrcInspectorActions,
  | "loadSchemaPage"
  | "loadStripePage"
  | "selectStripe"
  | "selectOrcColumn"
  | "selectOrcStream"
>;

export function OrcStructureView({
  data,
  actions,
  route,
  height = TABLE_HEIGHT.parquetMetadata,
  scrollTop,
  onScrollTopChange,
  onOpenSchema,
  onOpenStripes,
  onOpenStoredPayload,
}: {
  data: OrcInspectorData;
  actions: OrcStructureActions;
  route: OrcFileRoute;
  height?: ViewportHeight;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
  onOpenSchema?(): void;
  onOpenStripes?(): void;
  onOpenStoredPayload?(): void;
}) {
  const { formats, t } = useI18n();
  if (route.page === "overview") {
    return data.overview
      ? (
          <OrcOverviewPanel
            overview={data.overview}
            onOpenSchema={onOpenSchema}
            onOpenStripes={onOpenStripes}
          />
        )
      : null;
  }
  if (route.page === "schema") {
    return (
      <OrcSchemaTable
        page={data.schema}
        onPageChange={actions.loadSchemaPage}
        height={height}
        scrollTop={scrollTop}
        onScrollTopChange={onScrollTopChange}
      />
    );
  }
  if (route.page === "stripes") {
    return (
      <OrcStripeTable
        page={data.stripes}
        onSelect={actions.selectStripe}
        onPageChange={actions.loadStripePage}
        height={height}
        scrollTop={scrollTop}
        onScrollTopChange={onScrollTopChange}
      />
    );
  }

  const stripe = data.stripes?.items.find((item) => item.ordinal === route.stripe);
  const columns = data.columns[route.stripe]?.items ?? [];
  const allStreams = data.streams[`${route.stripe}:all`]?.items ?? [];
  if (route.page === "column") {
    const column = columns.find((item) => item.columnId === route.column);
    const streams = data.streams[`${route.stripe}:${route.column}`]?.items
      ?? allStreams.filter((item) => item.columnId === route.column);
    return column
      ? (
          <div className="native-detail-page is-table-stack orc-column-page">
            <OrcColumnEvidence
              column={column}
              field={data.schema?.items.find((node) => node.columnId === column.columnId)}
              streamCount={streams.length}
            />
            <OrcStreamTable
              title={t("orc.streamsTitle")}
              subtitle={t("orc.streamsForColumn", {
                stripe: route.stripe,
                column: route.column,
              })}
              rows={streams}
              onSelect={actions.selectOrcStream}
              height={height}
              scrollTop={scrollTop}
              onScrollTopChange={onScrollTopChange}
            />
          </div>
        )
      : <OrcMissingEvidence kind="column" />;
  }
  if (route.page === "stream") {
    const stream = allStreams.find((item) => item.streamOrdinal === route.stream)
      ?? Object.values(data.streams)
        .flatMap((page) => page.items)
        .find((item) => (
          item.stripeOrdinal === route.stripe
          && item.streamOrdinal === route.stream
        ));
    return (
      <OrcStreamEvidence
        stripe={route.stripe}
        streamOrdinal={route.stream}
        stream={stream}
        detail={data.streamDetails[`${route.stripe}:${route.stream}`]}
        detailState={data.streamDetail?.stripe === route.stripe
          && data.streamDetail.stream === route.stream
          ? data.streamDetail
          : null}
        onOpenStoredPayload={onOpenStoredPayload}
      />
    );
  }

  return stripe
    ? (
        <div className="native-detail-page is-table-stack orc-stripe-page">
          <OrcStripeEvidence stripe={stripe} />
          <OrcColumnTable
            rows={columns}
            onSelect={actions.selectOrcColumn}
            height={height}
          />
          <OrcStreamTable
            title={t("orc.streamsTitle")}
            subtitle={t("orc.streamsForStripe", {
              stripe: route.stripe,
              count: formats.number(allStreams.length),
            })}
            rows={allStreams}
            onSelect={actions.selectOrcStream}
            height={height}
            scrollTop={scrollTop}
            onScrollTopChange={onScrollTopChange}
          />
        </div>
      )
    : <OrcMissingEvidence kind="stripe" />;
}

export function OrcOverviewPanel({
  overview,
  onOpenSchema,
  onOpenStripes,
}: {
  overview: OrcFileOverview;
  onOpenSchema?(): void;
  onOpenStripes?(): void;
}) {
  const { formats, t } = useI18n();
  return (
    <div className="overview-panel orc-overview-panel">
      <TargetHeader overview={overview} />
      <OverviewMetricStrip
        metrics={[
          {
            id: "rows",
            icon: "results",
            tone: "data",
            label: t("orc.rows"),
            value: formats.compact(overview.rowCount),
            detail: t("orc.rowsDetail"),
          },
          {
            id: "stripes",
            icon: "rowGroup",
            tone: "row-group",
            label: t("orc.stripes"),
            value: formats.number(overview.stripeCount),
            detail: t("orc.stripesDetail"),
            action: onOpenStripes && {
              label: t("orc.openStripes", { count: formats.number(overview.stripeCount) }),
              onActivate: onOpenStripes,
            },
          },
          {
            id: "types",
            icon: "schema",
            tone: "schema",
            label: t("orc.types"),
            value: formats.number(overview.typeCount),
            detail: t("orc.typesDetail"),
            action: onOpenSchema && {
              label: t("orc.openSchema", { count: formats.number(overview.typeCount) }),
              onActivate: onOpenSchema,
            },
          },
          {
            id: "file-size",
            icon: "dataFile",
            tone: "file",
            label: t("overview.fileSize"),
            value: formats.bytes(overview.fileSize),
            detail: t("orc.fileSizeDetail", { codec: overview.compression }),
          },
        ]}
      />
      <StructureLedger
        label={t("orc.overviewLedger", { source: overview.sourceName })}
        groups={orcOverviewGroups(overview, t)}
      />
    </div>
  );
}

export function OrcStoredPayloadView({
  data,
  stripe,
  stream,
  onBack,
}: {
  data: OrcInspectorData;
  stripe: number;
  stream: number;
  onBack(): void;
}) {
  const { t } = useI18n();
  const state = data.streamDetail;
  const detail = state?.stripe === stripe
    && state.stream === stream
    && state.data
    ? state.data
    : data.streamDetails[`${stripe}:${stream}`];
  if (!detail) {
    return (
      <div className="page-detail-state" role="status">
        <strong>{t("orc.storedPayloadUnavailable")}</strong>
        <p>{t("orc.storedPayloadUnavailableDetail")}</p>
        <button type="button" onClick={onBack}>{t("orc.backToStream")}</button>
      </div>
    );
  }
  return (
    <ByteSampleView
      evidence={{
        subject: t("orc.streamPayloadSubject", { kind: detail.stream.kind }),
        hex: base64ToHex(detail.storedSampleBase64),
        retainedBytes: detail.sampledBytes,
        totalBytes: detail.stream.length,
        sampleTruncated: detail.sampleTruncated,
        codec: data.overview?.compression,
      }}
      backLabel={t("orc.backToStream")}
      onBack={onBack}
    />
  );
}

function orcOverviewGroups(
  overview: OrcFileOverview,
  t: ReturnType<typeof useI18n>["t"],
): EvidenceGroup[] {
  return [
    {
      id: "orc-container",
      icon: "dataFile",
      tone: "file",
      title: t("orc.container"),
      subtitle: t("orc.containerSubtitle"),
      rows: [
        {
          term: t("orc.formatVersion"),
          rank: "lead",
          value: { kind: "code", value: overview.formatVersion.join(".") || t("inspector.notReported") },
        },
        { term: t("overview.codec"), value: { kind: "chips", values: [overview.compression] } },
        { term: t("orc.compressionBlock"), value: { kind: "bytes", value: overview.compressionBlockSize } },
        { term: t("overview.revisionBinding"), rank: "trace", value: { kind: "text", value: t("overview.verified") } },
      ],
    },
    {
      id: "orc-native-structure",
      icon: "rowGroup",
      tone: "row-group",
      title: t("orc.nativeStructure"),
      subtitle: t("orc.nativeStructureSubtitle"),
      rows: [
        { term: t("orc.stripes"), rank: "lead", value: { kind: "count", value: overview.stripeCount } },
        { term: t("orc.streams"), value: { kind: "count", value: overview.streamCount } },
        { term: t("orc.statistics"), value: { kind: "count", value: overview.statisticRecords } },
        { term: t("orc.normalizedRecords"), rank: "trace", value: { kind: "count", value: overview.normalizedRecords } },
      ],
    },
    {
      id: "orc-index-coverage",
      icon: "columnChunk",
      tone: "column",
      title: t("orc.indexCoverage"),
      subtitle: t("orc.indexCoverageSubtitle"),
      rows: [
        { term: t("orc.rowIndexStreams"), rank: "lead", value: { kind: "count", value: overview.rowIndexStreams } },
        { term: t("orc.rowIndexCoverage"), value: { kind: "count", value: overview.rowIndexCoverageRecords } },
        { term: t("orc.bloomStreams"), value: { kind: "count", value: overview.bloomStreams } },
        { term: t("orc.bloomCoverage"), value: { kind: "count", value: overview.bloomCoverageRecords } },
      ],
    },
    {
      id: "orc-retention",
      icon: "evidence",
      tone: "file",
      title: t("orc.retention"),
      subtitle: t("orc.retentionSubtitle"),
      rows: [
        { term: t("orc.userMetadata"), rank: "lead", value: { kind: "count", value: overview.userMetadataEntries } },
        { term: t("orc.ownedStrings"), value: { kind: "bytes", value: overview.ownedStringBytes } },
      ],
    },
  ];
}

function OrcSchemaTable({
  page,
  onPageChange,
  height,
  scrollTop,
  onScrollTopChange,
}: {
  page: OrcPage<OrcSchemaNode> | null;
  onPageChange(offset: number): Promise<void>;
  height: ViewportHeight;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
}) {
  const { formats, t } = useI18n();
  const columns: VirtualColumn<OrcSchemaNode>[] = [
    { key: "column", label: t("orc.column"), width: 96, minWidth: 78, maxWidth: 140, align: "end", tone: "encoded", sortValue: (node) => node.columnId, render: (node) => <code>#{node.columnId}</code> },
    { key: "field", label: t("orc.field"), width: 220, minWidth: 150, maxWidth: 420, grow: 2, sortValue: (node) => node.fieldName, render: (node) => node.fieldName ?? <span className="muted">{t("orc.rootType")}</span> },
    { key: "kind", label: t("orc.kind"), width: 170, minWidth: 120, maxWidth: 280, sortValue: (node) => node.kind, render: (node) => <StorageTypeTag value={node.kind} layer="physical" /> },
    { key: "children", label: t("orc.children"), width: 190, minWidth: 120, maxWidth: 360, grow: 1, render: (node) => node.children.length ? node.children.map((child) => `#${child}`).join(", ") : "—" },
    { key: "shape", label: t("orc.typeShape"), width: 170, minWidth: 120, maxWidth: 280, render: (node) => typeShape(node) },
  ];
  return (
    <OrcPagedTable
      title={t("orc.schemaTitle")}
      ariaLabel={t("orc.schemaAria")}
      page={page}
      columns={columns}
      rowKey={(node) => node.columnId}
      emptyLabel={t("orc.schemaEmpty")}
      previousLabel={t("orc.previousSchemaPage")}
      nextLabel={t("orc.nextSchemaPage")}
      onPageChange={onPageChange}
      height={height}
      scrollTop={scrollTop}
      onScrollTopChange={onScrollTopChange}
      formatRange={(window) => t("orc.pageRange", { first: formats.number(window.first), last: formats.number(window.last), total: formats.number(page?.total ?? 0) })}
    />
  );
}

function OrcStripeTable({
  page,
  onSelect,
  onPageChange,
  height,
  scrollTop,
  onScrollTopChange,
}: {
  page: OrcPage<OrcStripe> | null;
  onSelect(stripe: OrcStripe): void | Promise<void>;
  onPageChange(offset: number): Promise<void>;
  height: ViewportHeight;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
}) {
  const { formats, t } = useI18n();
  const measured = evidenceColumns(formats);
  const columns: VirtualColumn<OrcStripe>[] = [
    { key: "stripe", label: t("orc.stripe"), width: 106, minWidth: 88, maxWidth: 160, tone: "row-group", sortValue: (stripe) => stripe.ordinal, render: (stripe) => <DrillLink aria-label={t("orc.openStripe", { stripe: stripe.ordinal })} onClick={() => void onSelect(stripe)}><code>#{stripe.ordinal}</code></DrillLink> },
    measured.number({ key: "rows", label: t("orc.rows"), width: 116, value: (stripe) => stripe.rows }),
    measured.bytes({ key: "offset", label: t("orc.fileOffset"), width: 128, value: (stripe) => stripe.offset }),
    measured.bytes({ key: "index", label: t("orc.indexBytes"), width: 112, value: (stripe) => stripe.indexBytes }),
    measured.bytes({ key: "data", label: t("orc.dataBytes"), width: 112, value: (stripe) => stripe.dataBytes }),
    measured.bytes({ key: "footer", label: t("orc.footerBytes"), width: 112, value: (stripe) => stripe.footerBytes }),
    measured.number({ key: "columns", label: t("orc.columns"), width: 104, value: (stripe) => stripe.columnCount }),
    measured.number({ key: "streams", label: t("orc.streams"), width: 104, value: (stripe) => stripe.streamCount }),
  ];
  return (
    <OrcPagedTable
      title={t("orc.stripesTitle")}
      ariaLabel={t("orc.stripesAria")}
      page={page}
      columns={columns}
      rowKey={(stripe) => stripe.stripeReference}
      onSelect={onSelect}
      emptyLabel={t("orc.stripesEmpty")}
      previousLabel={t("orc.previousStripePage")}
      nextLabel={t("orc.nextStripePage")}
      onPageChange={onPageChange}
      height={height}
      scrollTop={scrollTop}
      onScrollTopChange={onScrollTopChange}
      formatRange={(window) => t("orc.pageRange", { first: formats.number(window.first), last: formats.number(window.last), total: formats.number(page?.total ?? 0) })}
    />
  );
}

function OrcStripeEvidence({ stripe }: { stripe: OrcStripe }) {
  const { t } = useI18n();
  return (
    <StructureLedger
      label={t("orc.stripeLedger", { stripe: stripe.ordinal })}
      groups={[
        { id: "orc-stripe-identity", icon: "rowGroup", tone: "row-group", title: t("orc.stripeIdentity"), subtitle: t("orc.stripeIdentitySubtitle"), rows: [
          { term: t("orc.stripe"), rank: "lead", value: { kind: "code", value: `#${stripe.ordinal}` } },
          { term: t("orc.rows"), value: { kind: "count", value: stripe.rows } },
          { term: t("orc.fileOffset"), rank: "trace", value: { kind: "bytes", value: stripe.offset } },
        ] },
        { id: "orc-stripe-layout", icon: "page", tone: "page", title: t("orc.storedLayout"), subtitle: t("orc.storedLayoutSubtitle"), rows: [
          { term: t("orc.indexBytes"), rank: "lead", value: { kind: "bytes", value: stripe.indexBytes } },
          { term: t("orc.dataBytes"), value: { kind: "bytes", value: stripe.dataBytes } },
          { term: t("orc.footerBytes"), value: { kind: "bytes", value: stripe.footerBytes } },
        ] },
        { id: "orc-stripe-children", icon: "columnChunk", tone: "column", title: t("orc.childDirectory"), subtitle: t("orc.childDirectorySubtitle"), rows: [
          { term: t("orc.columns"), rank: "lead", value: { kind: "count", value: stripe.columnCount } },
          { term: t("orc.streams"), value: { kind: "count", value: stripe.streamCount } },
        ] },
      ]}
    />
  );
}

function OrcColumnTable({ rows, onSelect, height }: { rows: OrcColumn[]; onSelect(column: OrcColumn): void | Promise<void>; height: ViewportHeight }) {
  const { formats, t } = useI18n();
  const measured = evidenceColumns(formats);
  const columns: VirtualColumn<OrcColumn>[] = [
    { key: "column", label: t("orc.column"), width: 108, minWidth: 88, maxWidth: 160, tone: "encoded", sortValue: (column) => column.columnId, render: (column) => <DrillLink aria-label={t("orc.openColumn", { column: column.columnId })} onClick={() => void onSelect(column)}><code>#{column.columnId}</code></DrillLink> },
    { key: "encoding", label: t("orc.encoding"), width: 200, minWidth: 140, maxWidth: 320, grow: 1, sortValue: (column) => column.encoding, render: (column) => <Tag tone="accent">{column.encoding}</Tag> },
    measured.number({ key: "dictionary", label: t("orc.dictionarySize"), width: 140, value: (column) => column.dictionarySize }),
    measured.number({ key: "bloom", label: t("orc.bloomEncoding"), width: 140, value: (column) => column.bloomEncoding }),
  ];
  return <OrcFlatTable title={t("orc.columnsTitle")} subtitle={t("orc.retainedRecords", { count: formats.number(rows.length) })} ariaLabel={t("orc.columnsAria")} columns={columns} rows={rows} rowKey={(column) => column.columnReference} onSelect={onSelect} emptyLabel={t("orc.columnsEmpty")} height={height} />;
}

function OrcColumnEvidence({ column, field, streamCount }: { column: OrcColumn; field?: OrcSchemaNode; streamCount: number }) {
  const { t } = useI18n();
  return (
    <StructureLedger
      label={t("orc.columnLedger", { column: column.columnId })}
      groups={[
        { id: "orc-column-identity", icon: "columnChunk", tone: "column", title: t("orc.columnIdentity", { column: column.columnId }), subtitle: t("orc.columnIdentitySubtitle", { stripe: column.stripeOrdinal }), rows: [
          { term: t("orc.column"), rank: "lead", value: { kind: "code", value: `#${column.columnId}` } },
          { term: t("orc.field"), value: field?.fieldName ? { kind: "code", value: field.fieldName } : { kind: "missing", label: t("inspector.notReported") } },
          { term: t("orc.kind"), value: field ? { kind: "chips", values: [field.kind] } : { kind: "missing", label: t("inspector.notReported") } },
        ] },
        { id: "orc-column-encoding", icon: "page", tone: "page", title: t("orc.columnEncoding"), subtitle: t("orc.columnEncodingSubtitle"), rows: [
          { term: t("orc.encoding"), rank: "lead", value: { kind: "chips", values: [column.encoding] } },
          { term: t("orc.dictionarySize"), value: column.dictionarySize === undefined ? { kind: "missing", label: t("overview.notPresent") } : { kind: "count", value: column.dictionarySize } },
          { term: t("orc.bloomEncoding"), value: column.bloomEncoding === undefined ? { kind: "missing", label: t("overview.notPresent") } : { kind: "count", value: column.bloomEncoding } },
          { term: t("orc.streams"), value: { kind: "count", value: streamCount } },
        ] },
      ]}
    />
  );
}

function OrcStreamTable({ title, subtitle, rows, onSelect, height, scrollTop, onScrollTopChange }: { title: string; subtitle: string; rows: OrcStream[]; onSelect(stream: OrcStream): void; height: ViewportHeight; scrollTop?: number; onScrollTopChange?(value: number): void }) {
  const { formats, t } = useI18n();
  const measured = evidenceColumns(formats);
  const columns: VirtualColumn<OrcStream>[] = [
    { key: "stream", label: t("orc.stream"), width: 106, minWidth: 86, maxWidth: 160, tone: "page", sortValue: (stream) => stream.streamOrdinal, render: (stream) => <DrillLink aria-label={t("orc.openStream", { stream: stream.streamOrdinal })} onClick={() => onSelect(stream)}><code>#{stream.streamOrdinal}</code></DrillLink> },
    measured.number({ key: "column", label: t("orc.column"), width: 100, value: (stream) => stream.columnId }),
    { key: "kind", label: t("orc.kind"), width: 180, minWidth: 130, maxWidth: 300, grow: 1, sortValue: (stream) => stream.kind, render: (stream) => <Tag tone={stream.section === "index" ? "accent" : "neutral"}>{stream.kind}</Tag> },
    { key: "section", label: t("orc.section"), width: 110, sortValue: (stream) => stream.section, render: (stream) => stream.section },
    measured.bytes({ key: "offset", label: t("orc.fileOffset"), width: 128, value: (stream) => stream.offset }),
    measured.bytes({ key: "bytes", label: t("orc.storedBytes"), width: 116, value: (stream) => stream.length }),
    measured.number({ key: "entries", label: t("orc.retainedEntries"), width: 134, value: (stream) => stream.retainedEntryCount }),
  ];
  return <OrcFlatTable title={title} subtitle={subtitle} ariaLabel={t("orc.streamsAria")} columns={columns} rows={rows} rowKey={(stream) => stream.streamReference} onSelect={onSelect} emptyLabel={t("orc.streamsEmpty")} height={height} scrollTop={scrollTop} onScrollTopChange={onScrollTopChange} />;
}

function OrcStreamEvidence({ stripe, streamOrdinal, stream, detail, detailState, onOpenStoredPayload }: { stripe: number; streamOrdinal: number; stream?: OrcStream; detail?: OrcInspectorData["streamDetails"][string]; detailState: OrcInspectorData["streamDetail"]; onOpenStoredPayload?(): void }) {
  const { t } = useI18n();
  if (!stream) return <OrcMissingEvidence kind="stream" />;
  return (
    <div className="native-detail-page orc-stream-page">
      <StructureLedger label={t("orc.streamLedger", { stream: streamOrdinal })} groups={[
        { id: "orc-stream-identity", icon: "page", tone: "page", title: t("orc.streamIdentity", { stream: streamOrdinal }), subtitle: t("orc.streamIdentitySubtitle", { stripe }), rows: [
          { term: t("orc.kind"), rank: "lead", value: { kind: "chips", values: [stream.kind] } },
          { term: t("orc.column"), value: { kind: "code", value: `#${stream.columnId}` } },
          { term: t("orc.section"), value: { kind: "text", value: stream.section } },
        ] },
        { id: "orc-stream-storage", icon: "dataFile", tone: "data", title: t("orc.storedLayout"), subtitle: t("orc.streamStorageSubtitle"), rows: [
          { term: t("orc.fileOffset"), rank: "lead", value: { kind: "bytes", value: stream.offset } },
          { term: t("orc.storedBytes"), value: { kind: "bytes", value: stream.length } },
          { term: t("orc.retainedEntries"), value: stream.retainedEntryCount === undefined ? { kind: "missing", label: t("inspector.notReported") } : { kind: "count", value: stream.retainedEntryCount } },
        ] },
      ]} />
      {detailState?.error && (
        <div className="page-detail-state is-error" role="alert">
          <strong>{t("orc.streamDetailFailed")}</strong>
          <p>{detailState.error}</p>
        </div>
      )}
      {detail && (
        <div className="native-detail-page is-table-stack orc-stream-detail">
          <StructureLedger label={t("orc.streamDetailLedger", { stream: streamOrdinal })} groups={[
            { id: "orc-stored-payload", icon: "dataFile", tone: "data", title: t("orc.storedPayload"), subtitle: t("orc.storedPayloadSubtitle"), rows: [
              { term: t("orc.sampledBytes"), rank: "lead", value: { kind: "bytes", value: detail.sampledBytes } },
              { term: t("orc.sampleStatus"), value: { kind: "status", label: detail.sampleTruncated ? t("pages.detailSampleTruncated") : t("pages.detailSampleComplete"), tone: detail.sampleTruncated ? "warning" : "positive" } },
            ] },
            { id: "orc-index-detail", icon: "columnChunk", tone: "column", title: t("orc.indexDetail"), subtitle: t("orc.indexDetailSubtitle"), rows: [
              { term: t("orc.rowIndexEntries"), rank: "lead", value: { kind: "count", value: detail.rowIndexEntries.total } },
              { term: t("orc.bloomEntries"), value: { kind: "count", value: detail.bloomEntries.total } },
              { term: t("orc.warnings"), value: { kind: "count", value: detail.warnings.length } },
            ] },
          ]} />
          {detail.sampledBytes > 0 && onOpenStoredPayload && (
            <button
              type="button"
              className="ghost-button orc-stream-detail__stored-payload"
              onClick={onOpenStoredPayload}
            >
              {t("pages.byteViewerInspect")}
            </button>
          )}
        </div>
      )}
    </div>
  );
}

function OrcPagedTable<T>({ title, ariaLabel, page, columns, rowKey, onSelect, emptyLabel, previousLabel, nextLabel, onPageChange, height, scrollTop, onScrollTopChange, formatRange }: {
  title: string; ariaLabel: string; page: OrcPage<T> | null; columns: VirtualColumn<T>[]; rowKey(item: T): string | number; onSelect?(item: T): void | Promise<void>; emptyLabel: string; previousLabel: string; nextLabel: string; onPageChange(offset: number): Promise<void>; height: ViewportHeight; scrollTop?: number; onScrollTopChange?(value: number): void; formatRange(window: ReturnType<typeof pageWindow>): string;
}) {
  const window = pageWindow({ offset: page?.offset ?? 0, limit: page?.limit ?? 100, total: page?.total ?? 0, itemCount: page?.items.length ?? 0 });
  return (
    <Panel title={title} subtitle={formatRange(window)} flush surface="metadata" className={height === "fill" ? "adaptive-data-panel" : ""} actions={<Pager offset={page?.offset ?? 0} limit={page?.limit ?? 100} total={page?.total ?? 0} itemCount={page?.items.length ?? 0} disabled={page === null} previousLabel={previousLabel} nextLabel={nextLabel} onPageChange={(offset) => void onPageChange(offset)} />}>
      <VirtualTable ariaLabel={ariaLabel} columns={columns} rows={page?.items ?? []} rowKey={rowKey} onSelect={onSelect ? (item) => void onSelect(item) : undefined} emptyLabel={emptyLabel} height={height} scrollTop={scrollTop} onScrollTopChange={onScrollTopChange} />
    </Panel>
  );
}

function OrcFlatTable<T>({ title, subtitle, ariaLabel, columns, rows, rowKey, onSelect, emptyLabel, height, scrollTop, onScrollTopChange }: {
  title: string; subtitle: string; ariaLabel: string; columns: VirtualColumn<T>[]; rows: T[]; rowKey(item: T): string | number; onSelect?(item: T): void | Promise<void>; emptyLabel: string; height: ViewportHeight; scrollTop?: number; onScrollTopChange?(value: number): void;
}) {
  return (
    <Panel title={title} subtitle={subtitle} flush surface="metadata" className={height === "fill" ? "adaptive-data-panel" : ""}>
      <VirtualTable ariaLabel={ariaLabel} columns={columns} rows={rows} rowKey={rowKey} onSelect={onSelect ? (item) => void onSelect(item) : undefined} emptyLabel={emptyLabel} height={height} scrollTop={scrollTop} onScrollTopChange={onScrollTopChange} />
    </Panel>
  );
}

function OrcMissingEvidence({ kind }: { kind: "stripe" | "column" | "stream" }) {
  const { t } = useI18n();
  const title = kind === "stripe" ? t("orc.stripeMissingTitle") : kind === "column" ? t("orc.columnMissingTitle") : t("orc.streamMissingTitle");
  const message = kind === "stripe" ? t("orc.stripeMissing") : kind === "column" ? t("orc.columnMissing") : t("orc.streamMissing");
  return <Panel title={title} surface="metadata"><div className="preview-tool-surface__state is-error" role="status"><strong>{message}</strong></div></Panel>;
}

function typeShape(node: OrcSchemaNode): ReactNode {
  if (node.precision !== undefined) return `${node.precision} / ${node.scale ?? 0}`;
  if (node.maximumLength !== undefined) return node.maximumLength.toLocaleString();
  return "—";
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
