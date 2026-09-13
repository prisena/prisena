import type { ReactNode } from "react";
import { useI18n } from "../../i18n";
import { base64ToHex } from "../../shared/bytes";
import type {
  BoundedPage,
  OrcBloomEntry,
  OrcColumn,
  OrcFileEvidence,
  OrcFileOverview,
  OrcFileRoute,
  OrcInspectorActions,
  OrcInspectorData,
  OrcRowIndexEntry,
  OrcSchemaNode,
  OrcStorageEntry,
  OrcStream,
  OrcStreamEntryFamily,
  OrcStreamDetail,
  OrcStripe,
} from "../../types";
import { AccountCard } from "../primitives/AccountCard";
import {
  AccountBoundary,
  AccountGridPage,
  AccountSubjectBar,
} from "../primitives/AccountGridPage";
import {
  coverageHasEvidence,
  readCoverage,
  SETTLED_READ,
  type AccountClaim,
  type AccountCoverage,
  type AccountProvenance,
  type AccountRead,
} from "../primitives/accountEvidence";
import { DataActionButton } from "../primitives/DataActionButton";
import { DrillLink } from "../primitives/DrillLink";
import { AccountFacts } from "../primitives/StructureLedger";
import {
  StorageCodecTag,
  StorageEncodingTag,
  StorageTypeTag,
} from "../primitives/StorageSemantics";
import type { EvidenceRow } from "../primitives/structureEvidence";
import { TargetHeader } from "../primitives/TargetHeader";
import { ByteSampleView } from "../parquet/ByteSampleView";
import {
  AccountCollection,
  collectionCut,
  pageCoverage,
  pageHasRows,
} from "../table/AccountCollection";
import { evidenceColumns } from "../table/columns";
import type { VirtualColumn } from "../table/VirtualTable";
import { OrcStorageKindBadge } from "./OrcStorageKindBadge";
import {
  OrcStreamKindBadge,
  orcStreamKindLabel,
  orcStreamSectionLabel,
} from "./OrcStreamKindBadge";

/**
 * ORC under the Account Grid (ADR-0075).
 *
 * ORC is the format whose evidence is about *where* bytes live: a Stream
 * declares the plane it was written on — index or data — and Introspect
 * reframes its stored extent into exact entries. Both readings are coverage
 * questions, so the grammar carries them in the card header rather than in
 * prose: a Stream that is not a Row Index Stream has no positional postings to
 * omit, which is `notApplicable` and not a failure, while postings that exist
 * but were never admitted are `onDemand` until the reader invokes Introspect.
 */

type OrcStructureActions = Pick<
  OrcInspectorActions,
  | "loadSchemaPage"
  | "loadStripePage"
  | "selectStripe"
  | "selectOrcColumn"
  | "selectOrcStream"
  // Stream detail is admitted, and paged, by the same explicit operation. The
  // Stream page owns one control for it and every gated card states `onDemand`
  // beside that one control, rather than each card carrying a button of its own
  // for a request they all share.
  | "introspectOrcStream"
>;

type Translate = ReturnType<typeof useI18n>["t"];
type Formats = ReturnType<typeof useI18n>["formats"];

export function OrcStructureView({
  hostClaims,
  data,
  read = SETTLED_READ,
  actions,
  route,
  picture,
  scrollTop,
  onScrollTopChange,
  onOpenSchema,
  onOpenStripes,
  onOpenStoredPayload,
  onOpenStripeStreams,
  onOpenStreamEntries,
  streamIntrospectAvailable = true,
}: {
  data: OrcInspectorData;
  /** What the Session's structure read is doing, so an absence can say why. */
  read?: AccountRead;
  actions: OrcStructureActions;
  route: OrcFileRoute;
  /**
   * This page's Quick Look picture, already built by the Route host (ADR-0087).
   *
   * Handed in rather than composed here because the account's key is half the
   * Route's — a member ORC file inside a table reads under its own File
   * Reference — and only the host that owns the Route knows which of the two it
   * is. A page that states no picture drops it.
   */
  picture?: ReactNode;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
  onOpenSchema?(): void;
  onOpenStripes?(): void;
  onOpenStoredPayload?(): void;
  onOpenStripeStreams?(): void;
  onOpenStreamEntries?(family: OrcStreamEntryFamily): void;
  /** A Paimon host can omit its child Stream Introspect function. */
  streamIntrospectAvailable?: boolean;
  /**
   * The wholes a nested listing's rows are parts of, when the file itself
   * declares none. A data file inside a Paimon table is not a Target and
   * carries no overview, so whatever holds the file supplies the totals.
   */
  hostClaims?: readonly AccountClaim[];
}) {
  if (route.page === "overview") {
    // A Target's Overview is its own page. A Paimon-owned child has no Overview
    // Route of its own: the data file page IS that file's page, and it draws
    // `OrcFileAccounts` beside what the Revision declares rather than sending
    // the reader one level deeper to read the same file twice.
    return data.overview
      ? (
          <OrcOverviewPage
            overview={data.overview}
            picture={picture}
            onOpenSchema={onOpenSchema}
            onOpenStripes={onOpenStripes}
          />
        )
      : null;
  }
  if (route.page === "schema") {
    return (
      <OrcSchemaPage
        hostClaims={hostClaims}
        page={data.schema}
        overview={data.overview}
        onPageChange={actions.loadSchemaPage}
        scrollTop={scrollTop}
        onScrollTopChange={onScrollTopChange}
      />
    );
  }
  if (route.page === "stripes") {
    return (
      <OrcStripesPage
        hostClaims={hostClaims}
        page={data.stripes}
        overview={data.overview}
        onSelect={actions.selectStripe}
        onPageChange={actions.loadStripePage}
        scrollTop={scrollTop}
        onScrollTopChange={onScrollTopChange}
      />
    );
  }
  // Stored payload is a typed child Route with its own view; the caller sends
  // it there rather than through the structure switch.
  if (route.page === "stream-stored-payload") return null;

  if (route.page === "column") {
    return (
      <OrcColumnPage
        stripe={route.stripe}
        read={read}
        picture={picture}
        columnId={route.column}
        column={data.columns[route.stripe]?.items.find((item) => item.columnId === route.column)}
        field={data.schema?.items.find((node) => node.columnId === route.column)}
        exact={data.streams[`${route.stripe}:${route.column}`] ?? null}
        withinStripe={data.streams[`${route.stripe}:all`] ?? null}
        onSelect={actions.selectOrcStream}
        scrollTop={scrollTop}
        onScrollTopChange={onScrollTopChange}
      />
    );
  }
  if (route.page === "stripe-streams") {
    return (
      <OrcStripeStreamsPage
        stripe={route.stripe}
        read={read}
        evidence={data.stripes?.items.find((item) => item.ordinal === route.stripe)}
        streams={data.streams[`${route.stripe}:all`] ?? null}
        onSelect={actions.selectOrcStream}
        scrollTop={scrollTop}
        onScrollTopChange={onScrollTopChange}
      />
    );
  }
  if (route.page === "stream-entries") {
    const detail = data.streamDetails[`${route.stripe}:${route.stream}`];
    return (
      <OrcStreamEntriesPage
        stripe={route.stripe}
        streamOrdinal={route.stream}
        family={route.family}
        read={read}
        stream={findStream(data, route.stripe, route.stream) ?? detail?.stream}
        detail={detail}
        actions={actions}
      />
    );
  }
  if (route.page === "stream") {
    const key = `${route.stripe}:${route.stream}`;
    const detail = data.streamDetails[key];
    return (
      <OrcStreamPage
        stripe={route.stripe}
        read={read}
        streamOrdinal={route.stream}
        // The admitted detail carries the Stream descriptor the Session read,
        // so an addressed Stream outside every retained window is still named
        // rather than reported absent.
        stream={findStream(data, route.stripe, route.stream) ?? detail?.stream}
        detail={detail}
        detailState={data.streamDetail?.stripe === route.stripe
          && data.streamDetail.stream === route.stream
          ? data.streamDetail
          : null}
        actions={actions}
        streamIntrospectAvailable={streamIntrospectAvailable}
        onOpenStoredPayload={streamIntrospectAvailable ? onOpenStoredPayload : undefined}
        onOpenStreamEntries={streamIntrospectAvailable ? onOpenStreamEntries : undefined}
      />
    );
  }

  return (
    <OrcStripePage
      stripe={route.stripe}
      read={read}
      picture={picture}
      evidence={data.stripes?.items.find((item) => item.ordinal === route.stripe)}
      columns={data.columns[route.stripe] ?? null}
      streams={data.streams[`${route.stripe}:all`] ?? null}
      onSelectColumn={actions.selectOrcColumn}
      onOpenStripeStreams={onOpenStripeStreams}
      scrollTop={scrollTop}
      onScrollTopChange={onScrollTopChange}
    />
  );
}

/**
 * The retained byte sample of one Stream, re-presented without another read.
 *
 * One bytes card holding the existing viewer, in permanent focus: the page has
 * exactly one account, so a focus affordance would promise a change that cannot
 * happen.
 */
export function OrcStoredPayloadView({
  data,
  stripe,
  stream,
}: {
  data: OrcInspectorData;
  stripe: number;
  stream: number;
}) {
  const { t } = useI18n();
  const state = data.streamDetail;
  const detail = state?.stripe === stripe
    && state.stream === stream
    && state.data
    ? state.data
    : data.streamDetails[`${stripe}:${stream}`];
  const identity = (
    <AccountSubjectBar
      icon="dataFile"
      tone="data"
      kind={t("orc.storedPayload")}
      name={t("orc.streamLabel", { stream })}
      address={detail
        ? t("orc.streamScope", { stripe, column: detail.stream.columnId, stream })
        : t("orc.streamScopeWithoutColumn", { stripe, stream })}
    />
  );

  if (!detail) {
    return (
      <AccountGridPage
        className="orc-stored-payload-page"
        identity={identity}
      >
        <AccountCard
          id="orc-stored-payload"
          wide
          icon="dataFile"
          tone="data"
          title={t("orc.storedPayloadUnavailable")}
          bodyKind="none"
          coverage={{
            kind: "onDemand",
            reason: t("orc.storedPayloadUnavailableDetail"),
          }}
        />
      </AccountGridPage>
    );
  }

  return (
    <AccountGridPage
      className="orc-stored-payload-page"
      identity={identity}
    >
      <AccountCard
        id="orc-stored-payload"
        wide
        icon="dataFile"
        tone="data"
        title={t("orc.storedPayload")}
        bodyKind="bytes"
        question={t("orc.storedPayloadSubtitle")}
        coverage={{
          kind: "sample",
          sampledBytes: detail.sampledBytes,
          totalBytes: detail.stream.length,
          truncated: detail.sampleTruncated,
        }}
        provenance="sourceArtifact"
      >
        <ByteSampleView
          evidence={{
            subject: t("orc.streamPayloadSubject", { kind: detail.stream.kind }),
            hex: base64ToHex(detail.storedSampleBase64),
            retainedBytes: detail.sampledBytes,
            codec: data.overview?.compression,
          }}
        />
      </AccountCard>
    </AccountGridPage>
  );
}

/**
 * What the whole ORC file declares, as the wholes its listings are parts of.
 *
 * See `parquetFileClaims` for why a listing states these at all: a Stripe
 * reading `200,000 rows · 32 MiB` is a quantity with no size until the reader
 * knows what the file holds, and a page that opens straight into a table asks
 * every reader to carry that from memory. Shared so the overview and the
 * listings can never disagree about the same four numbers.
 */
export function orcFileEvidenceClaims({
  evidence: overview,
  formats,
  t,
  onOpenSchema,
  onOpenStripes,
}: {
  evidence: OrcFileEvidence;
  formats: ReturnType<typeof useI18n>["formats"];
  t: ReturnType<typeof useI18n>["t"];
  onOpenSchema?(): void;
  onOpenStripes?(): void;
}): AccountClaim[] {
  return [
    {
      id: "rows",
      icon: "results",
      tone: "data",
      label: t("orc.rows"),
      value: formats.compact(overview.rowCount),
      of: t("orc.rowsDetail", { count: formats.number(overview.rowCount) }),
    },
    {
      id: "stripes",
      icon: "rowGroup",
      tone: "row-group",
      label: t("orc.stripes"),
      value: formats.number(overview.stripeCount),
      of: t("orc.stripesDetail"),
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
      of: t("orc.typesDetail"),
      action: onOpenSchema && {
        label: t("orc.openSchema", { count: formats.number(overview.typeCount) }),
        onActivate: onOpenSchema,
      },
    },
  ];
}

/**
 * The same three readings plus the one only a Target has.
 *
 * Byte size is a stat of the file rather than anything the postscript records,
 * so a file that is not a Target — a Paimon-owned child — states the three the
 * decoder read and leaves the fourth to whoever holds it.
 */
function orcFileClaims(options: {
  overview: OrcFileOverview;
  formats: ReturnType<typeof useI18n>["formats"];
  t: ReturnType<typeof useI18n>["t"];
  onOpenSchema?(): void;
  onOpenStripes?(): void;
}): AccountClaim[] {
  const { overview, formats, t } = options;
  return [
    ...orcFileEvidenceClaims({ ...options, evidence: overview }),
    {
      id: "file-size",
      icon: "dataFile",
      tone: "file",
      label: t("overview.fileSize"),
      value: formats.bytes(overview.fileSize),
      of: t("orc.fileSizeDetail", { codec: overview.compression }),
    },
  ];
}

/**
 * What one ORC file is, as four accounts, for whoever the file belongs to.
 *
 * Shared because the reading does not change with the frame: a standalone
 * Target and a Paimon-owned child are the same postscript, decoded once. What
 * differs is the identity band above them and whether there is an Open Attempt
 * to draw a boundary for — so the two shells own those and nothing else.
 */
export function OrcFileAccounts({ evidence }: { evidence: OrcFileEvidence }) {
  const { t } = useI18n();
  const container = containerRows(evidence, t);
  const structure = nativeStructureRows(evidence, t);
  const index = indexCoverageRows(evidence, t);
  const retention = retentionRows(evidence, t);
  return (
    <>
      <AccountCard
        id="orc-container"
        icon="dataFile"
        tone="file"
        title={t("orc.container")}
        bodyKind="facts"
        question={t("orc.containerSubtitle")}
        coverage={{ kind: "complete", retained: container.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("orc.container")} rows={container} />
      </AccountCard>

      <AccountCard
        id="orc-native-structure"
        icon="rowGroup"
        tone="row-group"
        title={t("orc.nativeStructure")}
        bodyKind="facts"
        question={t("orc.nativeStructureSubtitle")}
        coverage={{ kind: "complete", retained: structure.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("orc.nativeStructure")} rows={structure} />
      </AccountCard>

      <AccountCard
        id="orc-index-coverage"
        icon="columnChunk"
        tone="column"
        title={t("orc.indexCoverage")}
        bodyKind="facts"
        question={t("orc.indexCoverageSubtitle")}
        coverage={{ kind: "complete", retained: index.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("orc.indexCoverage")} rows={index} />
      </AccountCard>

      <AccountCard
        id="orc-retention"
        icon="evidence"
        tone="file"
        title={t("orc.retention")}
        bodyKind="facts"
        question={t("orc.retentionSubtitle")}
        coverage={{ kind: "complete", retained: retention.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("orc.retention")} rows={retention} />
      </AccountCard>
    </>
  );
}

function OrcOverviewPage({
  overview,
  picture,
  onOpenSchema,
  onOpenStripes,
}: {
  overview: OrcFileOverview;
  picture?: ReactNode;
  onOpenSchema?(): void;
  onOpenStripes?(): void;
}) {
  const { formats, t } = useI18n();
  return (
    <AccountGridPage
      className="orc-overview-page"
      identity={<TargetHeader overview={overview} />}
      claims={orcFileClaims({ overview, formats, t, onOpenSchema, onOpenStripes })}
      boundary={(
        <AccountBoundary
          scope={t("account.scopeOpenAttempt")}
          warnings={overview.warnings}
        />
      )}
    >
      {picture}
      <OrcFileAccounts evidence={overview} />
    </AccountGridPage>
  );
}

function OrcSchemaPage({
  hostClaims,
  page,
  overview,
  onPageChange,
  scrollTop,
  onScrollTopChange,
}: {
  page: BoundedPage<OrcSchemaNode> | null;
  /** The file's own totals, as the wholes this listing's rows are parts of. */
  overview: OrcFileOverview | null;
  onPageChange(offset: number): Promise<void>;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
  /** Stands in for `overview` when the file is not a Target of its own. */
  hostClaims?: readonly AccountClaim[];
}) {
  const { formats, t } = useI18n();
  const coverage = pageCoverage(page, {
    kind: "notRetained",
    reason: t("orc.typesNotRetained"),
  });
  const columns: VirtualColumn<OrcSchemaNode>[] = [
    { key: "column", label: t("orc.column"), width: 96, minWidth: 78, maxWidth: 140, align: "end", tone: "encoded", sortValue: (node) => node.columnId, render: (node) => <code>#{node.columnId}</code> },
    { key: "field", label: t("orc.field"), width: 220, minWidth: 150, maxWidth: 420, grow: 2, sortValue: (node) => node.fieldName, render: (node) => node.fieldName ?? <span className="muted">{t("orc.rootType")}</span> },
    { key: "kind", label: t("orc.kind"), width: 170, minWidth: 120, maxWidth: 280, sortValue: (node) => node.kind, render: (node) => <StorageTypeTag value={node.kind} family={node.typeFamily} layer="physical" /> },
    { key: "children", label: t("orc.children"), width: 190, minWidth: 120, maxWidth: 360, grow: 1, render: (node) => node.children.length ? node.children.map((child) => `#${child}`).join(", ") : "—" },
    { key: "shape", label: t("orc.typeShape"), width: 170, minWidth: 120, maxWidth: 280, render: (node) => typeShape(node, formats, t) },
  ];

  return (
    <AccountGridPage
      className="orc-schema-page"
      identity={(
        <AccountSubjectBar
          icon="schema"
          tone="schema"
          kind={t("orc.types")}
          name={t("orc.schemaTitle")}
          address={t("orc.typesDetail")}
        />
      )}
      claims={overview ? orcFileClaims({ overview, formats, t }) : hostClaims}
    >
      <AccountCard
        id="orc-schema"
        wide
        icon="schema"
        tone="schema"
        title={t("orc.schemaTitle")}
        bodyKind="collection"
        question={t("orc.typesDetail")}
        coverage={coverage}
        cut={collectionCut(coverage, page)}
        provenance={readingOrigin(coverage, "decoderNative")}
      >
        {pageHasRows(page) ? (
          <AccountCollection
            ariaLabel={t("orc.schemaAria")}
            page={page}
            columns={columns}
            rowKey={(node) => node.columnId}
            emptyLabel={t("orc.schemaEmpty")}
            onPageChange={onPageChange}
            scrollTop={scrollTop}
            onScrollTopChange={onScrollTopChange}
          />
        ) : undefined}
      </AccountCard>
    </AccountGridPage>
  );
}

function OrcStripesPage({
  hostClaims,
  page,
  overview,
  onSelect,
  onPageChange,
  scrollTop,
  onScrollTopChange,
}: {
  page: BoundedPage<OrcStripe> | null;
  /** The file's own totals, as the wholes this listing's rows are parts of. */
  overview: OrcFileOverview | null;
  onSelect(stripe: OrcStripe): void | Promise<void>;
  onPageChange(offset: number): Promise<void>;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
  /** Stands in for `overview` when the file is not a Target of its own. */
  hostClaims?: readonly AccountClaim[];
}) {
  const { formats, t } = useI18n();
  const coverage = pageCoverage(page, {
    kind: "notApplicable",
    reason: t("orc.noStripes"),
  });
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
    <AccountGridPage
      className="orc-stripes-page"
      identity={(
        <AccountSubjectBar
          icon="rowGroup"
          tone="row-group"
          kind={t("orc.stripes")}
          name={t("orc.stripesTitle")}
          address={t("orc.stripesDetail")}
        />
      )}
      claims={overview ? orcFileClaims({ overview, formats, t }) : hostClaims}
    >
      <AccountCard
        id="orc-stripes"
        wide
        icon="rowGroup"
        tone="row-group"
        title={t("orc.stripesTitle")}
        bodyKind="collection"
        question={t("orc.stripesDetail")}
        coverage={coverage}
        cut={collectionCut(coverage, page)}
        provenance={readingOrigin(coverage, "decoderNative")}
      >
        {pageHasRows(page) ? (
          <AccountCollection
            ariaLabel={t("orc.stripesAria")}
            page={page}
            columns={columns}
            rowKey={(stripe) => stripe.stripeReference}
            onSelect={onSelect}
            emptyLabel={t("orc.stripesEmpty")}
            onPageChange={onPageChange}
            scrollTop={scrollTop}
            onScrollTopChange={onScrollTopChange}
          />
        ) : undefined}
      </AccountCard>
    </AccountGridPage>
  );
}

function OrcStripePage({
  stripe,
  evidence,
  read,
  picture,
  columns,
  streams,
  onSelectColumn,
  onOpenStripeStreams,
  scrollTop,
  onScrollTopChange,
}: {
  stripe: number;
  evidence?: OrcStripe;
  read: AccountRead;
  picture?: ReactNode;
  columns: BoundedPage<OrcColumn> | null;
  streams: BoundedPage<OrcStream> | null;
  onSelectColumn(column: OrcColumn): void | Promise<void>;
  onOpenStripeStreams?(): void;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
}) {
  const { formats, t } = useI18n();
  if (!evidence) {
    return (
      <OrcAbsentSubject
        icon="rowGroup"
        tone="row-group"
        kind={t("orc.stripe")}
        name={t("orc.stripeLabel", { stripe })}
        title={t("orc.stripeMissingTitle")}
        read={read}
        reason={t("orc.stripeOutsideWindow")}
        question={t("orc.stripeMissing")}
      />
    );
  }
  const identity = stripeIdentityRows(evidence, t);
  const layout = stripeLayoutRows(evidence, t);
  const columnListing = retainedListing(
    columns,
    { kind: "notRetained", reason: t("orc.stripeColumnsNotRetained") },
    evidence.columnCount,
    read,
  );
  const streamListing = retainedListing(
    streams,
    { kind: "notRetained", reason: t("orc.stripeStreamsNotRetained") },
    evidence.streamCount,
    read,
  );

  return (
    <AccountGridPage
      className="orc-stripe-page"
      identity={(
        <AccountSubjectBar
          icon="rowGroup"
          tone="row-group"
          kind={t("orc.stripe")}
          name={t("orc.stripeLabel", { stripe })}
          address={t("orc.stripeAddress", {
            ordinal: evidence.ordinal,
            offset: formats.bytes(evidence.offset),
          })}
        />
      )}
    >
      {picture}
      <AccountCard
        id="orc-stripe-identity"
        icon="rowGroup"
        tone="row-group"
        title={t("orc.stripeIdentity")}
        bodyKind="facts"
        question={t("orc.stripeIdentitySubtitle")}
        coverage={{ kind: "complete", retained: identity.length }}
        provenance="decoderNative"
      >
        <AccountFacts
          label={t("orc.stripeLedger", { stripe: evidence.ordinal })}
          rows={identity}
        />
      </AccountCard>

      {/* The stored extent and its three shares are summed here, not read from
        * the Stripe Footer, so the account names itself as their origin rather
        * than borrowing the decoder's. */}
      <AccountCard
        id="orc-stripe-layout"
        icon="page"
        tone="page"
        title={t("orc.storedLayout")}
        bodyKind="facts"
        question={t("orc.storedLayoutSubtitle")}
        coverage={{ kind: "complete", retained: layout.length }}
        provenance="accountDerived"
      >
        <AccountFacts label={t("orc.storedLayout")} rows={layout} />
      </AccountCard>

      <AccountCard
        id="orc-stripe-columns"
        icon="columnChunk"
        tone="column"
        title={t("orc.columnsTitle")}
        bodyKind="collection"
        // A window still opening has no retained count to state; saying zero
        // would report an empty Stripe rather than an unfinished read.
        question={columns
          ? t("orc.columnsForStripe", {
              stripe,
              count: formats.number(evidence.columnCount),
            })
          : t("orc.columnsSubtitle")}
        coverage={columnListing.coverage}
        cut={columnListing.cut}
        provenance={readingOrigin(columnListing.coverage, "decoderNative")}
      >
        {pageHasRows(columns)
          ? <OrcColumnCollection page={columns} onSelect={onSelectColumn} />
          : undefined}
      </AccountCard>

      {/* Columns are this Stripe's one most-detailed account. Its Streams are
        * a second listing of the same depth, so they became a Route of their
        * own; what stays here is the count and the way in. */}
      <AccountCard
        id="orc-stripe-streams"
        icon="page"
        tone="page"
        title={t("orc.streamsTitle")}
        bodyKind="none"
        question={streams
          ? t("orc.streamsForStripe", {
              stripe,
              count: formats.number(evidence.streamCount),
            })
          : t("orc.streamsSubtitle")}
        coverage={streamListing.coverage}
        drill={onOpenStripeStreams && pageHasRows(streams)
          ? { label: t("orc.openStripeStreams"), onActivate: onOpenStripeStreams }
          : undefined}
      />
    </AccountGridPage>
  );
}

function OrcColumnPage({
  stripe,
  read,
  picture,
  columnId,
  column,
  field,
  exact,
  withinStripe,
  onSelect,
  scrollTop,
  onScrollTopChange,
}: {
  stripe: number;
  read: AccountRead;
  picture?: ReactNode;
  columnId: number;
  column?: OrcColumn;
  field?: OrcSchemaNode;
  /** The Column's own retained Stream window, when the Session read one. */
  exact: BoundedPage<OrcStream> | null;
  withinStripe: BoundedPage<OrcStream> | null;
  onSelect(stream: OrcStream): void;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
}) {
  const { formats, t } = useI18n();
  if (!column) {
    return (
      <OrcAbsentSubject
        icon="columnChunk"
        tone="column"
        kind={t("orc.column")}
        name={t("orc.columnLabel", { column: columnId })}
        title={t("orc.columnMissingTitle")}
        read={read}
        reason={t("orc.columnOutsideWindow")}
        question={t("orc.columnMissing")}
      />
    );
  }
  const identity = columnIdentityRows(column, field, t);
  const encoding = columnEncodingRows(column, t);
  // Without a Stream window read for this exact Column, the listing is derived
  // by narrowing the Stripe's window — a different reading with a different
  // origin, so it says so rather than borrowing the decoder's name.
  const derived = exact ? null : deriveColumnStreams(withinStripe, columnId);
  const streams = exact ?? derived;
  const streamListing: RetainedListing = exact
    // Unlike a Stripe, an ORC Column declares no Stream count of its own, so
    // the retained window's total is the only population there is to state.
    ? retainedListing(
        exact,
        { kind: "notApplicable", reason: t("orc.columnCarriesNoStreams") },
        exact.total,
      )
    : { coverage: derivedListingCoverage(withinStripe, derived?.items.length ?? 0, t) };
  // A narrowed listing is an account of the source window, so the question
  // names that window. Without it the reader has a count on screen and no way
  // to tell which read it is a count of.
  const streamsQuestion = exact || !withinStripe
    ? t("orc.streamsForColumn", { stripe, column: column.columnId })
    : t("orc.streamsNarrowedFromStripeWindow", {
        stripe,
        column: column.columnId,
        retained: formats.number(withinStripe.items.length),
        total: formats.number(withinStripe.total),
      });

  return (
    <AccountGridPage
      className="orc-column-page"
      identity={(
        <AccountSubjectBar
          icon="columnChunk"
          tone="column"
          kind={t("orc.column")}
          name={t("orc.columnLabel", { column: column.columnId })}
          address={t("orc.streamsForColumn", { stripe, column: column.columnId })}
        />
      )}
    >
      {picture}
      <AccountCard
        id="orc-column-identity"
        icon="columnChunk"
        tone="column"
        title={t("orc.columnIdentity", { column: column.columnId })}
        bodyKind="facts"
        question={t("orc.columnIdentitySubtitle", { stripe: column.stripeOrdinal })}
        coverage={{ kind: "complete", retained: identity.length }}
        provenance="decoderNative"
      >
        <AccountFacts
          label={t("orc.columnLedger", { column: column.columnId })}
          rows={identity}
        />
      </AccountCard>

      <AccountCard
        id="orc-column-encoding"
        icon="page"
        tone="page"
        title={t("orc.columnEncoding")}
        bodyKind="facts"
        question={t("orc.columnEncodingSubtitle")}
        coverage={{ kind: "complete", retained: encoding.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("orc.columnEncoding")} rows={encoding} />
      </AccountCard>

      <AccountCard
        id="orc-column-streams"
        icon="page"
        tone="page"
        title={t("orc.streamsTitle")}
        bodyKind="collection"
        question={streamsQuestion}
        coverage={streamListing.coverage}
        cut={streamListing.cut}
        provenance={readingOrigin(
          streamListing.coverage,
          !exact && streams ? "accountDerived" : "decoderNative",
        )}
      >
        {pageHasRows(streams) ? (
          <OrcStreamCollection
            page={streams}
            onSelect={onSelect}
            scrollTop={scrollTop}
            onScrollTopChange={onScrollTopChange}
          />
        ) : undefined}
      </AccountCard>
    </AccountGridPage>
  );
}

function OrcStreamPage({
  stripe,
  read,
  streamOrdinal,
  stream,
  detail,
  detailState,
  actions,
  streamIntrospectAvailable,
  onOpenStoredPayload,
  onOpenStreamEntries,
}: {
  stripe: number;
  read: AccountRead;
  streamOrdinal: number;
  stream?: OrcStream;
  detail?: OrcStreamDetail;
  detailState: OrcInspectorData["streamDetail"];
  actions: Pick<OrcStructureActions, "introspectOrcStream">;
  streamIntrospectAvailable: boolean;
  onOpenStoredPayload?(): void;
  onOpenStreamEntries?(family: OrcStreamEntryFamily): void;
}) {
  const { t } = useI18n();
  if (!stream) {
    return (
      <OrcAbsentSubject
        icon="page"
        tone="page"
        kind={t("orc.stream")}
        name={t("orc.streamLabel", { stream: streamOrdinal })}
        title={t("orc.streamMissingTitle")}
        read={read}
        reason={t("orc.streamOutsideWindow")}
        question={t("orc.streamMissing")}
      />
    );
  }

  const busy = streamIntrospectAvailable && Boolean(detailState?.loading);
  const failure = streamIntrospectAvailable ? detailState?.error ?? null : null;
  /**
   * What a Detail-backed account says before it has been admitted. Introspect
   * is a Live operation, so `pending` is honest here in a way it never is for
   * open-time evidence, and a refused or failed read warns where a
   * not-yet-invoked one stays neutral.
   */
  const unadmitted = (): AccountCoverage => {
    if (!streamIntrospectAvailable) {
      return { kind: "notImplemented", reason: t("orc.streamIntrospectNotIncluded") };
    }
    if (busy) return { kind: "pending" };
    if (failure) return { kind: "unavailable", reason: t("orc.streamDetailFailed") };
    // A chip that names the operation it is waiting on can be that operation.
    // Four accounts state this one wait — the sample, the framing and the two
    // posting families are all decodings of a single read — so naming it four
    // times is a statement, where four buttons were four offers of one request.
    return {
      kind: "onDemand",
      reason: t("orc.introspectToAdmit"),
      admit: {
        operation: t("orc.introspectOperation"),
        onActivate: () => void actions.introspectOrcStream(stripe, streamOrdinal),
      },
    };
  };
  /**
   * One primary control for one operation, sited in the identity bar
   * (ADR-0075 as amended by ADR-0081, which superseded ADR-0080's card siting).
   *
   * The payload sample, the framing entries, the Row Index postings and the
   * Bloom postings are all admitted by the same Stream Introspect, so this is
   * the page's operation rather than any one card's, and it sits beside
   * Preview in the strip the shell keeps for frame. Each account that is
   * actually waiting restates the same offer where its wait is stated — the
   * `admit` inside `unadmitted()` above — so a reader who has found any
   * waiting card has found the way to admit it without a button box per card.
   *
   * It survives admission because a re-page can fail. Computing it from
   * `!detail` alone withdrew the control the moment the first read landed, so
   * a failed move to another window left the reader with the last window that
   * succeeded and nothing to retry with.
   */
  const introspect = streamIntrospectAvailable && (!detail || failure)
    ? (
        <DataActionButton
          kind="introspect"
          busy={busy}
          onInvoke={() => void actions.introspectOrcStream(stripe, streamOrdinal)}
        />
      )
    : undefined;
  // Every window of one Introspect result moves together, because one request
  // offset produced all three.
  const repage = (offset: number) => void actions.introspectOrcStream(
    stripe,
    streamOrdinal,
    offset,
  );

  const descriptor = streamDescriptorRows(stream, t);
  const payload: AccountCoverage = detail
    ? {
        kind: "sample",
        sampledBytes: detail.sampledBytes,
        totalBytes: stream.length,
        truncated: detail.sampleTruncated,
      }
    : unadmitted();
  const framing: AccountCoverage = detail
    ? jointWindowCoverage(detail.storageEntries, t("orc.storageEntriesNotRetained"))
    : unadmitted();
  // Which posting family this Stream can yield at all is decided by its kind,
  // not by whether anyone has introspected it yet — so a Stream of the wrong
  // family is never offered a way in that could not produce anything.
  const carriesRowIndex = stream.kind === "ROW_INDEX";
  const carriesBloom = stream.kind.startsWith("BLOOM_FILTER");
  const rowIndex = postingCoverage(
    carriesRowIndex,
    detail?.rowIndexEntries,
    unadmitted,
    t("orc.rowIndexNotApplicable"),
    t("orc.rowIndexNotRetained"),
  );
  const bloom = postingCoverage(
    carriesBloom,
    detail?.bloomEntries,
    unadmitted,
    t("orc.bloomNotApplicable"),
    t("orc.bloomNotRetained"),
  );

  return (
    <AccountGridPage
      className="orc-stream-page"
      identity={(
        <AccountSubjectBar
          icon="page"
          tone="page"
          kind={t("orc.stream")}
          name={t("orc.streamLabel", { stream: streamOrdinal })}
          address={t("orc.streamScope", {
            stripe,
            column: stream.columnId,
            stream: streamOrdinal,
          })}
          tags={<OrcStreamKindBadge kind={stream.kind} />}
        />
      )}
      actions={introspect}
      boundary={(
        <>
          {busy && (
            <span className="loading-label" role="status" aria-busy="true">
              {t("orc.streamDetailLoadingMessage")}
            </span>
          )}
          {/* A failed read is this operation's headline, not one line inside a
            * collapsed caveat list: filed there, a re-page could fail in
            * silence while the window it did not replace stayed on screen
            * looking current. The stale note says which window that is. */}
          {failure && (
            <div className="evidence-warnings is-standalone" role="alert">
              <strong>{t("orc.streamDetailFailed")}</strong>
              <span>{failure}</span>
              {detail && <span>{t("orc.streamDetailStaleWindow")}</span>}
            </div>
          )}
          <AccountBoundary
            scope={t("orc.scopeStreamIntrospect")}
            warnings={detail?.warnings ?? []}
          />
        </>
      )}
    >
      <AccountCard
        id="orc-stream-descriptor"
        icon="page"
        tone="page"
        title={t("orc.streamDescriptor")}
        bodyKind="facts"
        question={t("orc.streamIdentitySubtitle", { stripe })}
        coverage={{ kind: "complete", retained: descriptor.length }}
        provenance="decoderNative"
      >
        <AccountFacts
          label={t("orc.streamLedger", { stream: streamOrdinal })}
          rows={descriptor}
        />
      </AccountCard>

      <AccountCard
        id="orc-stored-payload"
        icon="dataFile"
        tone="data"
        title={t("orc.storedPayload")}
        bodyKind="facts"
        question={t("orc.storedPayloadSubtitle")}
        coverage={payload}
        provenance={readingOrigin(payload, "sourceArtifact")}
        // Opening the retained bytes is a route, not the operation, so it is
        // the one affordance that stays on a card of its own.
        drill={detail && detail.sampledBytes > 0 && onOpenStoredPayload
          ? { label: t("pages.byteViewerInspect"), onActivate: onOpenStoredPayload }
          : undefined}
      >
        {detail && coverageHasEvidence(payload)
          ? (
              <AccountFacts
                label={t("orc.storedPayload")}
                rows={storedPayloadRows(detail, stream, t)}
              />
            )
          : undefined}
      </AccountCard>

      {/* The exact per-entry framing is the Physical entries Tool's account
        * (ADR-0043, ADR-0044); this card is the page's own inventory of what
        * the same Introspect admitted, and it is named apart from the Tool so
        * two identically-named tables never share a screen. */}
      <AccountCard
        id="orc-storage-entries"
        icon="dataFile"
        tone="data"
        title={t("orc.storageFramingInventory")}
        bodyKind="collection"
        question={t("orc.storageFramingInventorySubtitle")}
        coverage={framing}
        provenance={readingOrigin(framing, "decoderNative")}
      >
        {detail && rendersWindow(framing)
          ? <OrcStorageCollection page={detail.storageEntries} onPageChange={repage} />
          : undefined}
      </AccountCard>

      {/* An entry point, not an account: a page states one most-detailed
        * account and states it last (ADR-0077), and Storage framing is this
        * page's. The posting families keep their coverage here — a reader still
        * learns from the chip whether there is anything to go and see — and the
        * table itself lives on the Route the chevron opens. */}
      <AccountCard
        id="orc-row-index-entries"
        icon="pageIndex"
        tone="column"
        // A Stream of the wrong family has no postings to decode, so promising
        // that Introspect would decode them contradicts its own coverage.
        question={carriesRowIndex ? t("orc.indexDetailSubtitle") : undefined}
        title={t("orc.rowIndexEntries")}
        bodyKind="none"
        coverage={rowIndex}
        drill={onOpenStreamEntries && rendersWindow(rowIndex)
          ? {
              label: t("orc.openRowIndexEntries"),
              onActivate: () => onOpenStreamEntries("rowIndex"),
            }
          : undefined}
      />

      <AccountCard
        id="orc-bloom-entries"
        icon="pageIndex"
        tone="column"
        title={t("orc.bloomEntries")}
        bodyKind="none"
        question={carriesBloom ? t("orc.indexDetailSubtitle") : undefined}
        coverage={bloom}
        drill={onOpenStreamEntries && rendersWindow(bloom)
          ? {
              label: t("orc.openBloomEntries"),
              onActivate: () => onOpenStreamEntries("bloom"),
            }
          : undefined}
      />
    </AccountGridPage>
  );
}

/**
 * What one Stripe declares, as the wholes its own listings are parts of.
 *
 * The file's totals would be the wrong whole here: a Stream belongs to its
 * Stripe, not to the file, and a listing of the Stripe's Streams measured
 * against the file's rows would invite a share nobody computed.
 */
function orcStripeClaims({
  stripe,
  formats,
  t,
}: {
  stripe: OrcStripe;
  formats: ReturnType<typeof useI18n>["formats"];
  t: ReturnType<typeof useI18n>["t"];
}): AccountClaim[] {
  return [
    {
      id: "stripe-rows",
      icon: "results",
      tone: "data",
      label: t("orc.rows"),
      value: formats.compact(stripe.rows),
      of: t("orc.stripeRowsDetail", { count: formats.number(stripe.rows) }),
    },
    {
      id: "stripe-streams",
      icon: "page",
      // The strip's tone vocabulary has no Page level; a Stream is the Stripe's
      // stored child, which is what `data-file` names in every other strip.
      tone: "data-file",
      label: t("orc.streams"),
      value: formats.number(stripe.streamCount),
      of: t("orc.stripeStreamsDetail"),
    },
    {
      id: "stripe-columns",
      icon: "schema",
      tone: "schema",
      label: t("orc.columns"),
      value: formats.number(stripe.columnCount),
      of: t("orc.stripeColumnsDetail"),
    },
    {
      id: "stripe-bytes",
      icon: "rowGroup",
      tone: "row-group",
      label: t("orc.stripe"),
      value: formats.bytes(stripe.indexBytes + stripe.dataBytes + stripe.footerBytes),
      of: t("orc.stripeBytesDetail"),
    },
  ];
}

/**
 * A Stripe's Streams, as their own Route.
 *
 * They left the Stripe page because Columns are that page's one most-detailed
 * account (ADR-0077). Nothing about the listing changed — the same collection,
 * the same window, the same selection — only where it is addressed, so the
 * Structural Breadcrumb carries the step instead of the page carrying two
 * tables.
 */
function OrcStripeStreamsPage({
  stripe,
  evidence,
  read,
  streams,
  onSelect,
  scrollTop,
  onScrollTopChange,
}: {
  stripe: number;
  evidence?: OrcStripe;
  read: AccountRead;
  streams: BoundedPage<OrcStream> | null;
  onSelect(stream: OrcStream): void;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
}) {
  const { formats, t } = useI18n();
  if (!evidence) {
    return (
      <OrcAbsentSubject
        icon="rowGroup"
        tone="row-group"
        kind={t("orc.stripe")}
        name={t("orc.stripeLabel", { stripe })}
        title={t("orc.streamsTitle")}
        read={read}
        reason={t("orc.stripeOutsideWindow")}
        question={t("orc.stripeMissing")}
      />
    );
  }
  const listing = retainedListing(
    streams,
    { kind: "notRetained", reason: t("orc.stripeStreamsNotRetained") },
    evidence.streamCount,
    read,
  );
  return (
    <AccountGridPage
      className="orc-stripe-streams-page"
      identity={(
        <AccountSubjectBar
          icon="page"
          tone="page"
          kind={t("orc.stripeLabel", { stripe })}
          name={t("orc.streamsTitle")}
          address={t("orc.streamsForStripe", {
            stripe,
            count: formats.number(evidence.streamCount),
          })}
        />
      )}
      claims={orcStripeClaims({ stripe: evidence, formats, t })}
    >
      <AccountCard
        id="orc-stripe-streams"
        icon="page"
        tone="page"
        title={t("orc.streamsTitle")}
        bodyKind="collection"
        coverage={listing.coverage}
        cut={listing.cut}
        provenance={readingOrigin(listing.coverage, "decoderNative")}
        wide
      >
        {pageHasRows(streams) ? (
          <OrcStreamCollection
            page={streams}
            onSelect={onSelect}
            scrollTop={scrollTop}
            onScrollTopChange={onScrollTopChange}
          />
        ) : undefined}
      </AccountCard>
    </AccountGridPage>
  );
}

/**
 * One posting family of one Stream, as its own Route.
 *
 * Row Index and Bloom postings left the Stream page for the same reason its
 * Storage framing stayed: a page states one most-detailed account. Both are
 * windows of the same Introspect result, so re-paging here re-pages that one
 * request exactly as it did on the Stream page.
 */
function OrcStreamEntriesPage({
  stripe,
  streamOrdinal,
  family,
  read,
  stream,
  detail,
  actions,
}: {
  stripe: number;
  streamOrdinal: number;
  family: OrcStreamEntryFamily;
  read: AccountRead;
  stream?: OrcStream;
  detail?: OrcStreamDetail;
  actions: Pick<OrcStructureActions, "introspectOrcStream">;
}) {
  const { t } = useI18n();
  const title = t(family === "rowIndex" ? "orc.rowIndexEntries" : "orc.bloomEntries");
  if (!stream) {
    return (
      <OrcAbsentSubject
        icon="page"
        tone="page"
        kind={t("orc.stream")}
        name={t("orc.streamLabel", { stream: streamOrdinal })}
        title={title}
        read={read}
        reason={t("orc.streamOutsideWindow")}
        question={t("orc.streamMissing")}
      />
    );
  }
  const repage = (offset: number) => void actions.introspectOrcStream(
    stripe,
    streamOrdinal,
    offset,
  );
  const carries = family === "rowIndex"
    ? stream.kind === "ROW_INDEX"
    : stream.kind.startsWith("BLOOM_FILTER");
  const coverage = postingCoverage(
    carries,
    family === "rowIndex" ? detail?.rowIndexEntries : detail?.bloomEntries,
    // The one account on this page, waiting on the Stream Introspect its own
    // chip names — so the name is the way to run it (ADR-0081).
    () => ({
      kind: "onDemand",
      reason: t("orc.introspectToAdmit"),
      admit: {
        operation: t("orc.introspectOperation"),
        onActivate: () => void actions.introspectOrcStream(stripe, streamOrdinal),
      },
    }),
    t(family === "rowIndex" ? "orc.rowIndexNotApplicable" : "orc.bloomNotApplicable"),
    t(family === "rowIndex" ? "orc.rowIndexNotRetained" : "orc.bloomNotRetained"),
  );
  return (
    <AccountGridPage
      className="orc-stream-entries-page"
      identity={(
        <AccountSubjectBar
          icon="pageIndex"
          tone="column"
          kind={t("orc.streamLabel", { stream: streamOrdinal })}
          name={title}
          address={t("orc.streamScope", {
            stripe,
            column: stream.columnId,
            stream: streamOrdinal,
          })}
          tags={<OrcStreamKindBadge kind={stream.kind} />}
        />
      )}
      boundary={(
        <AccountBoundary
          scope={t("orc.scopeStreamIntrospect")}
          warnings={detail?.warnings ?? []}
        />
      )}
    >
      <AccountCard
        id={family === "rowIndex" ? "orc-row-index-entries" : "orc-bloom-entries"}
        icon="pageIndex"
        tone="column"
        title={title}
        bodyKind="collection"
        question={carries ? t("orc.indexDetailSubtitle") : undefined}
        coverage={coverage}
        provenance={readingOrigin(coverage, "decoderNative")}
        wide
      >
        {detail && rendersWindow(coverage)
          ? family === "rowIndex"
            ? <OrcRowIndexCollection page={detail.rowIndexEntries} onPageChange={repage} />
            : <OrcBloomCollection page={detail.bloomEntries} onPageChange={repage} />
          : undefined}
      </AccountCard>
    </AccountGridPage>
  );
}

/**
 * An addressed Stripe, Column, or Stream the retained window does not hold.
 *
 * Nothing failed and nothing was refused — the Session simply retained a
 * different window — so the account states that reason and reads neutral. It
 * carries no provenance chip: the card reports no reading, and naming an
 * origin for an absence would credit a decoder with evidence it never gave.
 */
function OrcAbsentSubject({
  icon,
  tone,
  kind,
  name,
  title,
  read,
  reason,
  question,
}: {
  icon: "rowGroup" | "columnChunk" | "page";
  tone: "row-group" | "column" | "page";
  kind: string;
  name: string;
  title: string;
  /**
   * What the Session's read of this level was doing. Without it every absence
   * here claimed the same cause — that a settled window does not reach this
   * ordinal — which is a statement about a read that completed, and it was
   * being made about reads that had failed.
   */
  read: AccountRead;
  reason: string;
  question: string;
}) {
  const { t } = useI18n();
  const coverage = readCoverage(read, { kind: "notRetained", reason });
  return (
    <AccountGridPage
      className="orc-absent-page"
      identity={<AccountSubjectBar icon={icon} tone={tone} kind={kind} name={name} />}
    >
      <AccountCard
        id="orc-absent-subject"
        wide
        icon={icon}
        tone={tone}
        title={title}
        bodyKind="none"
        // Telling a reader to load the window that holds this level is good
        // advice only when there is one; after a failed read it sends them
        // back for a reading that already stopped.
        question={read.kind === "failed" ? t("route.structureReadFailed") : question}
        coverage={coverage}
        actions={read.kind === "failed"
          ? <span className="visually-hidden" role="alert">{read.error}</span>
          : undefined}
      />
    </AccountGridPage>
  );
}

function OrcColumnCollection({
  page,
  onSelect,
}: {
  page: BoundedPage<OrcColumn> | null;
  onSelect(column: OrcColumn): void | Promise<void>;
}) {
  const { formats, t } = useI18n();
  const measured = evidenceColumns(formats);
  const columns: VirtualColumn<OrcColumn>[] = [
    { key: "column", label: t("orc.column"), width: 108, minWidth: 88, maxWidth: 160, tone: "encoded", sortValue: (column) => column.columnId, render: (column) => <DrillLink aria-label={t("orc.openColumn", { column: column.columnId })} onClick={() => void onSelect(column)}><code>#{column.columnId}</code></DrillLink> },
    { key: "encoding", label: t("orc.encoding"), width: 200, minWidth: 140, maxWidth: 320, grow: 1, sortValue: (column) => column.encoding, render: (column) => <StorageEncodingTag encoding={column.encoding} /> },
    measured.number({ key: "dictionary", label: t("orc.dictionarySize"), width: 140, value: (column) => column.dictionarySize }),
    measured.number({ key: "bloom", label: t("orc.bloomEncoding"), width: 140, value: (column) => column.bloomEncoding }),
  ];
  return (
    <AccountCollection
      ariaLabel={t("orc.columnsAria")}
      page={page}
      columns={columns}
      rowKey={(column) => column.columnReference}
      onSelect={onSelect}
      emptyLabel={t("orc.columnsEmpty")}
    />
  );
}

function OrcStreamCollection({
  page,
  onSelect,
  scrollTop,
  onScrollTopChange,
}: {
  page: BoundedPage<OrcStream> | null;
  onSelect(stream: OrcStream): void;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
}) {
  const { formats, t } = useI18n();
  const measured = evidenceColumns(formats);
  const columns: VirtualColumn<OrcStream>[] = [
    { key: "stream", label: t("orc.stream"), width: 106, minWidth: 86, maxWidth: 160, tone: "page", sortValue: (stream) => stream.streamOrdinal, render: (stream) => <DrillLink aria-label={t("orc.openStream", { stream: stream.streamOrdinal })} onClick={() => onSelect(stream)}><code>#{stream.streamOrdinal}</code></DrillLink> },
    measured.number({ key: "column", label: t("orc.column"), width: 100, value: (stream) => stream.columnId }),
    { key: "kind", label: t("orc.kind"), width: 180, minWidth: 130, maxWidth: 300, grow: 1, sortValue: (stream) => stream.kind, render: (stream) => <OrcStreamKindBadge kind={stream.kind} /> },
    { key: "section", label: t("orc.section"), width: 110, sortValue: (stream) => stream.section, render: (stream) => orcStreamSectionLabel(stream.section, t) },
    measured.bytes({ key: "offset", label: t("orc.fileOffset"), width: 128, value: (stream) => stream.offset }),
    measured.bytes({ key: "bytes", label: t("orc.storedBytes"), width: 116, value: (stream) => stream.length }),
    measured.number({ key: "entries", label: t("orc.retainedEntries"), width: 134, value: (stream) => stream.retainedEntryCount }),
  ];
  return (
    <AccountCollection
      ariaLabel={t("orc.streamsAria")}
      page={page}
      columns={columns}
      rowKey={(stream) => stream.streamReference}
      onSelect={onSelect}
      emptyLabel={t("orc.streamsEmpty")}
      scrollTop={scrollTop}
      onScrollTopChange={onScrollTopChange}
    />
  );
}

function OrcStorageCollection({
  page,
  onPageChange,
}: {
  page: BoundedPage<OrcStorageEntry>;
  onPageChange(offset: number): void;
}) {
  const { formats, t } = useI18n();
  const measured = evidenceColumns(formats);
  const columns: VirtualColumn<OrcStorageEntry>[] = [
    { key: "entry", label: t("orc.storageEntry"), width: 100, align: "end", sortValue: (entry) => entry.ordinal, render: (entry) => <code>#{entry.ordinal}</code> },
    { key: "framing", label: t("orc.storageKind"), width: 176, minWidth: 148, maxWidth: 260, grow: 1, sortValue: (entry) => entry.kind, render: (entry) => <OrcStorageKindBadge kind={entry.kind} /> },
    measured.bytes({ key: "relative", label: t("orc.streamRelativeOffset"), width: 142, value: (entry) => entry.streamRelativeOffset }),
    measured.bytes({ key: "file", label: t("orc.fileOffset"), width: 130, value: (entry) => entry.fileOffset }),
    measured.bytes({ key: "header", label: t("orc.headerBytes"), width: 118, value: (entry) => entry.headerBytes }),
    measured.bytes({ key: "payload", label: t("orc.payloadBytes"), width: 124, value: (entry) => entry.payloadBytes }),
    measured.bytes({ key: "stored", label: t("orc.storedBytes"), width: 120, value: (entry) => entry.storedBytes }),
    measured.bytes({ key: "decoded", label: t("orc.decodedBytes"), width: 130, value: (entry) => entry.decodedBytes }),
  ];
  return (
    <AccountCollection
      // Distinct from the Physical entries Tool's own table, which carries
      // `orc.storageEntriesAria`: both can be on screen at once, and two tables
      // sharing one accessible name is indistinguishable to a screen reader.
      ariaLabel={t("orc.storageFramingInventoryAria")}
      page={page}
      columns={columns}
      rowKey={(entry) => entry.ordinal}
      emptyLabel={t("orc.storageFramingInventoryEmpty")}
      onPageChange={onPageChange}
    />
  );
}

function OrcRowIndexCollection({
  page,
  onPageChange,
}: {
  page: BoundedPage<OrcRowIndexEntry>;
  onPageChange(offset: number): void;
}) {
  const { formats, t } = useI18n();
  const measured = evidenceColumns(formats);
  const columns: VirtualColumn<OrcRowIndexEntry>[] = [
    { key: "entry", label: t("orc.entry"), width: 100, align: "end", sortValue: (entry) => entry.ordinal, render: (entry) => <code>#{entry.ordinal}</code> },
    { key: "positions", label: t("orc.positions"), width: 220, minWidth: 150, maxWidth: 420, grow: 1, render: (entry) => <code>{entry.positions.join(", ")}</code> },
    measured.number({ key: "values", label: t("orc.values"), width: 120, value: (entry) => entry.valueCount }),
    { key: "null", label: t("orc.hasNull"), width: 110, render: (entry) => entry.hasNull === undefined ? "—" : t(entry.hasNull ? "pages.detailYes" : "pages.detailNo") },
    measured.bytes({ key: "disk", label: t("orc.storedBytes"), width: 128, value: (entry) => entry.bytesOnDisk }),
  ];
  return (
    <AccountCollection
      ariaLabel={t("orc.rowIndexAria")}
      page={page}
      columns={columns}
      rowKey={(entry) => entry.ordinal}
      emptyLabel={t("orc.rowIndexEmpty")}
      onPageChange={onPageChange}
    />
  );
}

function OrcBloomCollection({
  page,
  onPageChange,
}: {
  page: BoundedPage<OrcBloomEntry>;
  onPageChange(offset: number): void;
}) {
  const { formats, t } = useI18n();
  const measured = evidenceColumns(formats);
  const columns: VirtualColumn<OrcBloomEntry>[] = [
    { key: "entry", label: t("orc.entry"), width: 100, align: "end", sortValue: (entry) => entry.ordinal, render: (entry) => <code>#{entry.ordinal}</code> },
    measured.number({ key: "hash", label: t("orc.hashFunctions"), width: 150, value: (entry) => entry.hashFunctions }),
    measured.number({ key: "words", label: t("orc.bitsetWords"), width: 150, grow: 1, value: (entry) => entry.bitsetWords }),
    measured.bytes({ key: "utf8", label: t("orc.utf8BitsetBytes"), width: 168, value: (entry) => entry.utf8BitsetBytes }),
  ];
  return (
    <AccountCollection
      ariaLabel={t("orc.bloomAria")}
      page={page}
      columns={columns}
      rowKey={(entry) => entry.ordinal}
      emptyLabel={t("orc.bloomEmpty")}
      onPageChange={onPageChange}
    />
  );
}

/**
 * A posting family's coverage.
 *
 * ORC decodes Row Index postings only from a Row Index Stream and Bloom
 * postings only from a Bloom Filter Stream, so a Data Stream has no such
 * account to give — which is `notApplicable`, not a read that failed. Only a
 * Stream of the right family can be empty *after* a decode, and that is a
 * retention statement.
 */
function postingCoverage(
  applies: boolean,
  page: BoundedPage<unknown> | undefined,
  unadmitted: () => AccountCoverage,
  notApplicable: string,
  notRetained: string,
): AccountCoverage {
  if (!applies) return { kind: "notApplicable", reason: notApplicable };
  if (!page) return unadmitted();
  return jointWindowCoverage(page, notRetained);
}

/**
 * One family's coverage inside a *shared* Introspect window.
 *
 * A single request offset produces the framing entries, the Row Index postings
 * and the Bloom postings together, so moving one card's window moves all three.
 * A family can therefore hold nothing here while holding plenty overall, and
 * calling that `notRetained` would report a bound the Introspect never hit —
 * blaming the evidence for a window the reader moved. An empty window over a
 * non-empty total stays a window and keeps that total on screen, which is both
 * honest and reversible.
 */
function jointWindowCoverage(
  page: BoundedPage<unknown>,
  notRetained: string,
): AccountCoverage {
  if (page.total === 0) return { kind: "notRetained", reason: notRetained };
  if (page.items.length === 0) {
    return { kind: "window", offset: page.offset, limit: page.limit, total: page.total };
  }
  return pageCoverage(page, { kind: "notRetained", reason: notRetained });
}

/**
 * The origin of a reading, for accounts that may not have one yet.
 *
 * A card carries a provenance chip because it reports something. Before
 * Introspect runs — and after it failed — a Detail-backed account reports
 * nothing, so naming an origin would credit a decoder that was never asked.
 * A Stream kind that rules a posting family out is itself a decoder-native
 * reading, which is why `notApplicable` keeps its origin.
 */
function readingOrigin(
  coverage: AccountCoverage,
  provenance: AccountProvenance,
): AccountProvenance | undefined {
  switch (coverage.kind) {
    case "pending":
    case "onDemand":
    case "unavailable":
      return undefined;
    default:
      return provenance;
  }
}

/**
 * Whether an account renders its collection.
 *
 * Rows to show is the ordinary case. An empty window is the other one: it is
 * the only body that must still render, because its Pager is the way back out
 * of a shared window the reader moved past this family's entries.
 */
function rendersWindow(coverage: AccountCoverage): boolean {
  return coverage.kind === "complete" || coverage.kind === "window";
}

/**
 * What a retained listing declares, and what it leaves off the card.
 *
 * The two travel together because neither is honest alone: a coverage that
 * names a population larger than the rows beneath it owes the reader the
 * difference, and a difference with no declared population to be a part of is
 * a number with no meaning.
 */
interface RetainedListing {
  coverage: AccountCoverage;
  /** Absent when every declared item is on screen. */
  cut?: { hidden: number };
}

/**
 * A retained listing no typed action can page.
 *
 * A Stripe's Columns and Streams are read once, when the Stripe is selected,
 * and ORC exposes no action that moves either window — so declaring them a
 * `window` would offer a movement the page cannot make and leave the Pager
 * permanently disabled beneath it. What is true is that every retained item is
 * on screen out of a larger population.
 *
 * `declared` is that population as the Stripe Footer itself states it, and it
 * is the only honest denominator here: the retained window's own total is a
 * property of the read, not of the Stripe. Without it the page would print the
 * Footer's count on one card and the window's on another and call both the
 * Stripe's Streams.
 *
 * When the read stopped short of that declaration the remainder is counted as
 * a cut. A Stripe declaring 160 Streams whose read returned 100 is not a
 * settled account of 160; it is a settled account of the 100 it holds, and the
 * 60 it does not hold have to be on screen as a number rather than as the gap
 * between two figures the reader is left to subtract.
 */
function retainedListing(
  page: BoundedPage<unknown> | null,
  empty: AccountCoverage,
  declared: number,
  read: AccountRead = SETTLED_READ,
): RetainedListing {
  // An absent listing is three states, not one: in flight, failed, or simply
  // never asked for on this route. Defaulting to `pending` told a reader to
  // keep waiting for a read that may already have stopped.
  if (!page) return { coverage: readCoverage(read, empty) };
  const retained = page.items.length;
  if (page.total === 0 || retained === 0) return { coverage: empty };
  // A read that returned at least the declaration states what is on screen,
  // never the declaration: the two agree in every ordinary case, and where a
  // Footer undercounts its own children the rows are the evidence and the
  // count above them has to match them.
  if (retained >= declared) {
    return { coverage: { kind: "complete", retained } };
  }
  return {
    coverage: { kind: "complete", retained, of: declared },
    cut: { hidden: declared - retained },
  };
}

/**
 * A Column's Stream listing narrowed out of the Stripe's retained window.
 *
 * The Stripe's total counts every Column's Streams, so borrowing it as this
 * Column's denominator states a whole this Column never declared — and under a
 * Pager that cannot move it, the reader is pointed at a remainder that was
 * never this account's to reach. What the narrowing can account for is itself:
 * every Stream of this Column the source window held is on screen, and the
 * card's question names that window so its scope is not read as the Column's.
 *
 * A narrowing that matched nothing is `notApplicable` only when the source
 * window held the whole Stripe. Out of a partial window it is a bound that was
 * hit, which is a statement about the read and not about the Column.
 */
function derivedListingCoverage(
  source: BoundedPage<OrcStream> | null,
  derivedCount: number,
  t: Translate,
): AccountCoverage {
  if (!source) return { kind: "pending" };
  if (derivedCount > 0) return { kind: "complete", retained: derivedCount };
  return source.offset === 0 && source.items.length >= source.total
    ? { kind: "notApplicable", reason: t("orc.columnCarriesNoStreams") }
    : { kind: "notRetained", reason: t("orc.columnStreamsOutsideStripeWindow") };
}

function findStream(
  data: OrcInspectorData,
  stripe: number,
  stream: number,
): OrcStream | undefined {
  const withinStripe = data.streams[`${stripe}:all`]?.items
    .find((item) => item.streamOrdinal === stream);
  if (withinStripe) return withinStripe;
  return Object.values(data.streams)
    .flatMap((page) => page.items)
    .find((item) => item.stripeOrdinal === stripe && item.streamOrdinal === stream);
}

function deriveColumnStreams(
  withinStripe: BoundedPage<OrcStream> | null,
  columnId: number,
): BoundedPage<OrcStream> | null {
  if (!withinStripe) return null;
  const items = withinStripe.items.filter((item) => item.columnId === columnId);
  return { offset: 0, limit: items.length, total: items.length, items };
}

function containerRows(overview: OrcFileEvidence, t: Translate): EvidenceRow[] {
  return [
    {
      term: t("orc.formatVersion"),
      rank: "lead",
      value: overview.formatVersion.length
        ? { kind: "code", value: overview.formatVersion.join(".") }
        : { kind: "missing", label: t("inspector.notReported") },
    },
    {
      term: t("overview.codec"),
      value: {
        kind: "rendered",
        label: overview.compression,
        content: <StorageCodecTag codec={overview.compression} />,
      },
    },
    { term: t("orc.compressionBlock"), value: { kind: "bytes", value: overview.compressionBlockSize } },
    { term: t("overview.revisionBinding"), rank: "trace", value: { kind: "text", value: t("overview.verified") } },
  ];
}

function nativeStructureRows(overview: OrcFileEvidence, t: Translate): EvidenceRow[] {
  return [
    { term: t("orc.stripes"), rank: "lead", value: { kind: "count", value: overview.stripeCount } },
    { term: t("orc.streams"), value: { kind: "count", value: overview.streamCount } },
    { term: t("orc.statistics"), value: { kind: "count", value: overview.statisticRecords } },
    { term: t("orc.normalizedRecords"), rank: "trace", value: { kind: "count", value: overview.normalizedRecords } },
  ];
}

function indexCoverageRows(overview: OrcFileEvidence, t: Translate): EvidenceRow[] {
  // Index Streams are a share of every Stream in the file, and that share is
  // the reading — how much of this ORC file is index rather than data.
  return [
    { term: t("orc.rowIndexStreams"), rank: "lead", value: { kind: "count", value: overview.rowIndexStreams, of: overview.streamCount } },
    { term: t("orc.rowIndexCoverage"), value: { kind: "count", value: overview.rowIndexCoverageRecords } },
    { term: t("orc.bloomStreams"), value: { kind: "count", value: overview.bloomStreams, of: overview.streamCount } },
    { term: t("orc.bloomCoverage"), value: { kind: "count", value: overview.bloomCoverageRecords } },
  ];
}

function retentionRows(overview: OrcFileEvidence, t: Translate): EvidenceRow[] {
  return [
    { term: t("orc.userMetadata"), rank: "lead", value: { kind: "count", value: overview.userMetadataEntries } },
    { term: t("orc.ownedStrings"), value: { kind: "bytes", value: overview.ownedStringBytes } },
  ];
}

function stripeIdentityRows(stripe: OrcStripe, t: Translate): EvidenceRow[] {
  return [
    { term: t("orc.stripe"), rank: "lead", value: { kind: "code", value: `#${stripe.ordinal}` } },
    { term: t("orc.rows"), value: { kind: "count", value: stripe.rows } },
    // The Stripe Footer's own declarations, and the population its two child
    // listings are drawn from: without them a bounded Column or Stream window
    // has no declared whole to be a part of.
    { term: t("orc.columns"), value: { kind: "count", value: stripe.columnCount } },
    { term: t("orc.streams"), value: { kind: "count", value: stripe.streamCount } },
    { term: t("orc.fileOffset"), rank: "trace", value: { kind: "bytes", value: stripe.offset } },
  ];
}

function stripeLayoutRows(stripe: OrcStripe, t: Translate): EvidenceRow[] {
  // Index, data, and Footer are the whole of a Stripe's stored extent, so each
  // part names that extent as its whole: the marks then read as ORC's own
  // index/data split rather than as three unrelated sizes. The extent itself is
  // summed here rather than declared by ORC, which is why the card that carries
  // these rows is `accountDerived`; it denominates nothing, because a value
  // that is its own whole states only that it is 100% of itself.
  const stored = stripe.indexBytes + stripe.dataBytes + stripe.footerBytes;
  return [
    { term: t("orc.storedBytes"), rank: "lead", value: { kind: "bytes", value: stored } },
    { term: t("orc.indexBytes"), value: { kind: "bytes", value: stripe.indexBytes, of: stored } },
    { term: t("orc.dataBytes"), value: { kind: "bytes", value: stripe.dataBytes, of: stored } },
    { term: t("orc.footerBytes"), value: { kind: "bytes", value: stripe.footerBytes, of: stored } },
  ];
}

function columnIdentityRows(
  column: OrcColumn,
  field: OrcSchemaNode | undefined,
  t: Translate,
): EvidenceRow[] {
  return [
    { term: t("orc.column"), rank: "lead", value: { kind: "code", value: `#${column.columnId}` } },
    {
      term: t("orc.field"),
      value: field?.fieldName
        ? { kind: "code", value: field.fieldName }
        : { kind: "missing", label: t("inspector.notReported") },
    },
    {
      term: t("orc.kind"),
      value: field
        ? { kind: "rendered", label: field.kind, content: <StorageTypeTag value={field.kind} family={field.typeFamily} layer="physical" /> }
        : { kind: "missing", label: t("inspector.notReported") },
    },
  ];
}

function columnEncodingRows(column: OrcColumn, t: Translate): EvidenceRow[] {
  return [
    {
      term: t("orc.encoding"),
      rank: "lead",
      value: { kind: "rendered", label: column.encoding, content: <StorageEncodingTag encoding={column.encoding} /> },
    },
    {
      term: t("orc.dictionarySize"),
      value: column.dictionarySize === undefined
        ? { kind: "missing", label: t("overview.notPresent") }
        : { kind: "count", value: column.dictionarySize },
    },
    {
      term: t("orc.bloomEncoding"),
      value: column.bloomEncoding === undefined
        ? { kind: "missing", label: t("overview.notPresent") }
        : { kind: "count", value: column.bloomEncoding },
    },
  ];
}

function streamDescriptorRows(stream: OrcStream, t: Translate): EvidenceRow[] {
  return [
    {
      term: t("orc.kind"),
      rank: "lead",
      value: { kind: "rendered", label: orcStreamKindLabel(stream.kind, t), content: <OrcStreamKindBadge kind={stream.kind} /> },
    },
    { term: t("orc.streamKindToken"), rank: "trace", value: { kind: "code", value: stream.kind } },
    { term: t("orc.column"), value: { kind: "code", value: `#${stream.columnId}` } },
    // The plane this Stream was written on. ORC keeps index and data extents
    // apart inside a Stripe, and which side a Stream sits on decides what it
    // can be decoded into at all.
    { term: t("orc.section"), value: { kind: "text", value: orcStreamSectionLabel(stream.section, t) } },
    { term: t("orc.fileOffset"), value: { kind: "bytes", value: stream.offset } },
    { term: t("orc.storedBytes"), value: { kind: "bytes", value: stream.length } },
    {
      term: t("orc.retainedEntries"),
      value: stream.retainedEntryCount === undefined
        ? { kind: "missing", label: t("inspector.notReported") }
        : { kind: "count", value: stream.retainedEntryCount },
    },
  ];
}

function storedPayloadRows(
  detail: OrcStreamDetail,
  stream: OrcStream,
  t: Translate,
): EvidenceRow[] {
  return [
    { term: t("orc.sampledBytes"), rank: "lead", value: { kind: "bytes", value: detail.sampledBytes, of: stream.length } },
    { term: t("orc.storedBytes"), value: { kind: "bytes", value: stream.length, of: stream.length } },
    {
      term: t("orc.sampleStatus"),
      value: {
        kind: "status",
        label: detail.sampleTruncated
          ? t("pages.detailSampleTruncated")
          : t("pages.detailSampleComplete"),
        tone: detail.sampleTruncated ? "warning" : "positive",
      },
    },
  ];
}

function typeShape(node: OrcSchemaNode, formats: Formats, t: Translate): ReactNode {
  if (node.precision !== undefined) {
    return t("orc.typeShapePrecision", {
      precision: formats.number(node.precision),
      scale: formats.number(node.scale ?? 0),
    });
  }
  if (node.maximumLength !== undefined) return formats.number(node.maximumLength);
  return "—";
}
