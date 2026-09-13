import type { ReactNode } from "react";
import { useI18n } from "../../i18n";
import { base64ToHex } from "../../shared/bytes";
import type {
  AvroBlock,
  AvroBlockDetail,
  AvroFileEvidence,
  AvroFileOverview,
  AvroFileRoute,
  AvroInspectorActions,
  AvroInspectorData,
  AvroSchemaNode,
  InspectionAvroBlockDetailState,
} from "../../types";
import { ReadonlyJsonCodeViewer } from "../code/ReadonlyJsonCodeViewer";
import { ByteSampleView } from "../parquet/ByteSampleView";
import { AccountCard } from "../primitives/AccountCard";
import {
  AccountBoundary,
  AccountGridPage,
  AccountSubjectBar,
} from "../primitives/AccountGridPage";
import { DataActionButton } from "../primitives/DataActionButton";
import { DrillLink } from "../primitives/DrillLink";
import {
  StorageCodecTag,
  StorageTypeTag,
} from "../primitives/StorageSemantics";
import { AccountFacts } from "../primitives/StructureLedger";
import {
  readCoverage,
  SETTLED_READ,
  type AccountClaim,
  type AccountCoverage,
  type AccountRead,
} from "../primitives/accountEvidence";
import type {
  EvidenceRow,
  EvidenceValue,
} from "../primitives/structureEvidence";
import { TargetHeader } from "../primitives/TargetHeader";
import {
  AccountCollection,
  collectionCut,
  pageCoverage,
  pageHasRows,
} from "../table/AccountCollection";
import { evidenceColumns } from "../table/columns";
import type { VirtualColumn } from "../table/VirtualTable";

type AvroStructureActions = Pick<
  AvroInspectorActions,
  "selectAvroBlock" | "introspectAvroBlock"
>;

/**
 * Avro under the Account Grid (ADR-0075).
 *
 * Avro is the flattest container the grammar has to carry: a Header and a Block
 * directory, nothing between them. What it does own that no other format does
 * is the framing/payload/sync offset triple — three source-relative addresses
 * for one Block — and a Writer Schema that arrives as a single opaque JSON
 * string rather than a walked tree. The first is why the Block page keeps a
 * framing account of its own; the second is why the Header page ends in a raw
 * card instead of a fields one.
 *
 * Navigation stays callbacks rather than routes, keeping this module at the
 * presentation seam: the Workbench owns typed Editor navigation and
 * retained-structure paging.
 */
export function AvroStructureView({
  hostClaims,
  data,
  read = SETTLED_READ,
  actions,
  route,
  picture,
  scrollTop,
  onScrollTopChange,
  onOpenSchema,
  onOpenBlocks,
  onOpenStoredPayload,
  onSchemaPageChange,
  onBlockPageChange,
  blockDetailAvailable = true,
}: {
  data: AvroInspectorData;
  /** What the Session's structure read is doing, so an absence can say why. */
  read?: AccountRead;
  actions: AvroStructureActions;
  route: AvroFileRoute;
  /**
   * This page's Quick Look picture, already built by the Route host (ADR-0087).
   *
   * Handed in rather than composed here because the account's key is half the
   * Route's — a member Avro file inside a table reads under its own File
   * Reference — and only the host that owns the Route knows which of the two it
   * is. A page that states no picture drops it.
   */
  picture?: ReactNode;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
  onOpenSchema?(): void;
  onOpenBlocks?(): void;
  onOpenStoredPayload?(): void;
  /** A Paimon host can omit its child Block Detail function. */
  blockDetailAvailable?: boolean;
  onSchemaPageChange?(offset: number): void | Promise<void>;
  onBlockPageChange?(offset: number): void | Promise<void>;
  /**
   * The wholes a nested listing's rows are parts of, when the file itself
   * declares none. A data file inside a Paimon table is not a Target and
   * carries no overview, so whatever holds the file supplies the totals.
   */
  hostClaims?: readonly AccountClaim[];
}) {
  if (route.page === "overview") {
    // See `OrcStructureView`: a nested file's page is the data file page.
    return data.overview
      ? (
          <AvroOverviewPage
            overview={data.overview}
            picture={picture}
            onOpenSchema={onOpenSchema}
            onOpenBlocks={onOpenBlocks}
          />
        )
      : null;
  }
  if (route.page === "header") return <AvroHeaderPage data={data} read={read} />;
  if (route.page === "schema") {
    return (
      <AvroSchemaPage
        hostClaims={hostClaims}
        page={data.schema}
        overview={data.overview}
        scrollTop={scrollTop}
        onScrollTopChange={onScrollTopChange}
        onPageChange={onSchemaPageChange}
      />
    );
  }
  if (route.page === "blocks") {
    return (
      <AvroBlocksPage
        hostClaims={hostClaims}
        page={data.blocks}
        overview={data.overview}
        onSelect={actions.selectAvroBlock}
        scrollTop={scrollTop}
        onScrollTopChange={onScrollTopChange}
        onPageChange={onBlockPageChange}
      />
    );
  }

  return (
    <AvroBlockPage
      read={read}
      key={route.block}
      overview={data.overview}
      blockOrdinal={route.block}
      directoryLoaded={data.blocks !== null}
      block={data.blocks?.items.find((item) => item.ordinal === route.block)}
      detail={data.blockDetails[route.block]}
      detailState={data.blockDetail?.block === route.block
        ? data.blockDetail
        : null}
      onIntrospect={() => void actions.introspectAvroBlock(route.block)}
      blockDetailAvailable={blockDetailAvailable}
      onOpenStoredPayload={blockDetailAvailable ? onOpenStoredPayload : undefined}
    />
  );
}

/**
 * What the whole Avro file declares, as the wholes its listings are parts of.
 *
 * See `parquetFileClaims` for why a listing states these at all. Shared so the
 * overview and the listings can never disagree about the same four numbers.
 */
export function avroFileEvidenceClaims({
  evidence: overview,
  formats,
  t,
  onOpenSchema,
  onOpenBlocks,
}: {
  evidence: AvroFileEvidence;
  formats: ReturnType<typeof useI18n>["formats"];
  t: ReturnType<typeof useI18n>["t"];
  onOpenSchema?(): void;
  onOpenBlocks?(): void;
}): AccountClaim[] {
  return [
    {
      id: "objects",
      icon: "results",
      tone: "data",
      label: t("avro.objects"),
      value: formats.compact(overview.objectCount),
      of: t("avro.objectsDetail", { count: formats.number(overview.objectCount) }),
    },
    {
      id: "blocks",
      icon: "rowGroup",
      tone: "row-group",
      label: t("avro.dataBlocks"),
      value: formats.number(overview.blockCount),
      of: t("avro.blocksDetail"),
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
      of: t("avro.schemaDetail"),
      action: onOpenSchema && {
        label: t("avro.openSchema", { count: formats.number(overview.schemaNodeCount) }),
        onActivate: onOpenSchema,
      },
    },
  ];
}

/** The same three readings plus the one only a Target has. See `orcFileClaims`. */
function avroFileClaims(options: {
  overview: AvroFileOverview;
  formats: ReturnType<typeof useI18n>["formats"];
  t: ReturnType<typeof useI18n>["t"];
  onOpenSchema?(): void;
  onOpenBlocks?(): void;
}): AccountClaim[] {
  const { overview, formats, t } = options;
  return [
    ...avroFileEvidenceClaims({ ...options, evidence: overview }),
    {
      id: "file-size",
      icon: "avro",
      tone: "file",
      label: t("overview.fileSize"),
      value: formats.bytes(overview.fileSize),
      of: t("avro.fileSizeDetail", { codec: overview.codec }),
    },
  ];
}

/** What one Avro file is, as three accounts. See `OrcFileAccounts`. */
export function AvroFileAccounts({ evidence }: { evidence: AvroFileEvidence }) {
  const { t } = useI18n();
  const container = containerRows(evidence, t);
  const writerSchema = writerSchemaRows(evidence, t);
  const directory = blockDirectoryRows(evidence, t);
  return (
    <>
      <AccountCard
        id="avro-container"
        icon="avro"
        tone="file"
        title={t("avro.container")}
        bodyKind="facts"
        question={t("avro.containerSubtitle")}
        coverage={{ kind: "complete", retained: container.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("avro.container")} rows={container} />
      </AccountCard>

      <AccountCard
        id="avro-writer-schema"
        icon="schema"
        tone="schema"
        title={t("avro.writerSchema")}
        bodyKind="facts"
        question={t("avro.writerSchemaSubtitle")}
        coverage={{ kind: "complete", retained: writerSchema.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("avro.writerSchema")} rows={writerSchema} />
      </AccountCard>

      <AccountCard
        id="avro-data-blocks"
        icon="rowGroup"
        tone="row-group"
        title={t("avro.blockDirectory")}
        bodyKind="facts"
        question={t("avro.blockDirectorySubtitle")}
        coverage={{ kind: "complete", retained: directory.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("avro.blockDirectory")} rows={directory} />
      </AccountCard>
    </>
  );
}

function AvroOverviewPage({
  overview,
  picture,
  onOpenSchema,
  onOpenBlocks,
}: {
  overview: AvroFileOverview;
  picture?: ReactNode;
  onOpenSchema?(): void;
  onOpenBlocks?(): void;
}) {
  const { formats, t } = useI18n();
  return (
    <AccountGridPage
      className="avro-overview-page"
      identity={<TargetHeader overview={overview} />}
      claims={avroFileClaims({ overview, formats, t, onOpenSchema, onOpenBlocks })}
      boundary={
        <AccountBoundary
          scope={t("account.scopeOpenAttempt")}
          warnings={overview.warnings}
        />
      }
    >
      {picture}
      <AvroFileAccounts evidence={overview} />
    </AccountGridPage>
  );
}

function AvroHeaderPage({ data, read }: { data: AvroInspectorData; read: AccountRead }) {
  const { formats, t } = useI18n();
  const overview = data.overview;
  const framing = overview ? headerFramingRows(overview, t) : [];
  const binding = headerBindingRows(data, t);

  return (
    <AccountGridPage
      className="avro-header-page"
      identity={
        <AccountSubjectBar
          icon="avro"
          tone="file"
          kind={t("avro.headerKind")}
          name={t("avro.container")}
          address={overview
            ? t("avro.headerAddress", { bytes: formats.bytes(overview.headerBytes) })
            : undefined}
        />
      }
    >
      {/* Every framing reading on this card is an overview reading, so under a
        * Paimon table's nested Avro arena — which performs no overview read —
        * the card has nothing to show. It states where the reading is taken
        * instead of reporting the Header stayed silent: an OCF Header always
        * declares its codec and entry count, so `unavailable` would assert
        * something false about the file. */}
      <AccountCard
        id="avro-header-framing"
        icon="avro"
        tone="file"
        title={t("avro.header")}
        bodyKind="facts"
        question={t("avro.headerSubtitle")}
        coverage={overview
          ? { kind: "complete", retained: framing.length }
          : { kind: "notRetained", reason: t("avro.readOnAvroTarget") }}
        provenance="decoderNative"
      >
        {overview
          ? <AccountFacts label={t("avro.header")} rows={framing} />
          : undefined}
      </AccountCard>

      {/* Every term the binding owes a reader is on screen, including the one
        * whose value is a reason rather than a number, so the coverage counts
        * the ledger it actually renders. */}
      <AccountCard
        id="avro-header-schema"
        icon="schema"
        tone="schema"
        title={t("avro.writerSchemaBinding")}
        bodyKind="facts"
        question={t("avro.writerSchemaBindingSubtitle")}
        coverage={{ kind: "complete", retained: binding.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("avro.writerSchemaBinding")} rows={binding} />
      </AccountCard>

      {/* The Writer Schema is one opaque JSON string the Header declared, so
        * the card holds the source text itself rather than a walked tree, and
        * its coverage carries the read state the viewer used to spell as an
        * inline spinner. `pending` is admissible here precisely because this is
        * route hydration rather than an open-time reading. */}
      <AccountCard
        id="avro-writer-schema-json"
        wide
        icon="schema"
        tone="schema"
        title={t("avro.writerSchemaJson")}
        bodyKind="raw"
        question={t("avro.writerSchemaJsonSubtitle")}
        coverage={data.header
          ? { kind: "complete", retained: 1 }
          : readCoverage(read, {
              kind: "notRetained",
              reason: t("avro.headerNotRead"),
            })}
        provenance="sourceArtifact"
      >
        {data.header
          ? (
              <ReadonlyJsonCodeViewer
                value={data.header.writerSchemaJson}
                ariaLabel={t("avro.writerSchemaJsonLabel")}
              />
            )
          : undefined}
      </AccountCard>
    </AccountGridPage>
  );
}

function AvroSchemaPage({ page, overview, hostClaims, scrollTop, onScrollTopChange, onPageChange }: {
  page: AvroInspectorData["schema"];
  /** The file's own totals, as the wholes this listing's rows are parts of. */
  overview: AvroFileOverview | null;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
  onPageChange?(offset: number): void | Promise<void>;
  /** Stands in for `overview` when the file is not a Target of its own. */
  hostClaims?: readonly AccountClaim[];
}) {
  const { formats, t } = useI18n();
  const columns: VirtualColumn<AvroSchemaNode>[] = [
    { key: "pointer", label: t("avro.pointer"), width: 280, minWidth: 180, maxWidth: 520, grow: 2, sortValue: (node) => node.pointer, render: (node) => <code>{node.pointer}</code> },
    { key: "kind", label: t("avro.kind"), width: 190, minWidth: 130, maxWidth: 300, sortValue: (node) => node.kind, render: (node) => <StorageTypeTag value={node.kind} family={node.typeFamily} layer="physical" /> },
    { key: "name", label: t("avro.name"), width: 240, minWidth: 150, maxWidth: 440, grow: 1, sortValue: (node) => node.name, render: (node) => node.name ? <code>{node.name}</code> : <span className="muted">—</span> },
  ];
  const schemaCoverage = pageCoverage(page, {
    kind: "notRetained",
    reason: t("avro.schemaNodesNotRetained"),
  });

  return (
    <AccountGridPage
      className="avro-schema-page"
      identity={
        <AccountSubjectBar
          icon="schema"
          tone="schema"
          kind={t("avro.schemaNodes")}
          name={t("avro.writerSchema")}
        />
      }
      claims={overview ? avroFileClaims({ overview, formats, t }) : hostClaims}
    >
      <AccountCard
        id="avro-schema-nodes"
        wide
        icon="schema"
        tone="schema"
        title={t("avro.writerSchema")}
        bodyKind="collection"
        question={t("avro.writerSchemaSubtitle")}
        coverage={schemaCoverage}
        cut={collectionCut(schemaCoverage, page)}
        provenance="decoderNative"
      >
        {pageHasRows(page)
          ? (
              <AccountCollection
                ariaLabel={t("avro.schemaAria")}
                page={page}
                columns={columns}
                rowKey={(node) => node.pointer}
                emptyLabel={t("avro.schemaEmpty")}
                onPageChange={onPageChange}
                scrollTop={scrollTop}
                onScrollTopChange={onScrollTopChange}
              />
            )
          : undefined}
      </AccountCard>
    </AccountGridPage>
  );
}

function AvroBlocksPage({ page, overview, hostClaims, onSelect, scrollTop, onScrollTopChange, onPageChange }: {
  page: AvroInspectorData["blocks"];
  /** The file's own totals, as the wholes this listing's rows are parts of. */
  overview: AvroFileOverview | null;
  onSelect(block: AvroBlock): void | Promise<void>;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
  onPageChange?(offset: number): void | Promise<void>;
  /** Stands in for `overview` when the file is not a Target of its own. */
  hostClaims?: readonly AccountClaim[];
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
  const blockCoverage = pageCoverage(page, {
    kind: "notApplicable",
    reason: t("avro.noDataBlocks"),
  });

  return (
    <AccountGridPage
      className="avro-blocks-page"
      identity={
        <AccountSubjectBar
          icon="rowGroup"
          tone="row-group"
          kind={t("avro.dataBlocks")}
          name={t("avro.blockDirectory")}
        />
      }
      claims={overview ? avroFileClaims({ overview, formats, t }) : hostClaims}
    >
      <AccountCard
        id="avro-block-directory"
        wide
        icon="rowGroup"
        tone="row-group"
        title={t("avro.blocksTitle")}
        bodyKind="collection"
        question={t("avro.blockDirectorySubtitle")}
        coverage={blockCoverage}
        cut={collectionCut(blockCoverage, page)}
        provenance="decoderNative"
      >
        {pageHasRows(page)
          ? (
              <AccountCollection
                ariaLabel={t("avro.blocksAria")}
                page={page}
                columns={columns}
                rowKey={(block) => block.blockReference}
                onSelect={onSelect}
                emptyLabel={t("avro.blocksEmpty")}
                onPageChange={onPageChange}
                scrollTop={scrollTop}
                onScrollTopChange={onScrollTopChange}
              />
            )
          : undefined}
      </AccountCard>
    </AccountGridPage>
  );
}

function AvroBlockPage({
  overview,
  blockOrdinal,
  directoryLoaded,
  read,
  block,
  detail,
  detailState,
  onIntrospect,
  blockDetailAvailable,
  onOpenStoredPayload,
}: {
  overview: AvroFileOverview | null;
  blockOrdinal: number;
  directoryLoaded: boolean;
  read: AccountRead;
  block?: AvroBlock;
  detail?: AvroBlockDetail;
  detailState: InspectionAvroBlockDetailState | null;
  onIntrospect(): void;
  blockDetailAvailable: boolean;
  onOpenStoredPayload?(): void;
}) {
  const { formats, t } = useI18n();
  const identity = (
    <AccountSubjectBar
      icon="rowGroup"
      tone="row-group"
      kind={t("avro.dataBlock")}
      name={t("avro.blockLabel", { block: blockOrdinal })}
      address={block
        ? t("avro.blockAddress", {
            ordinal: formats.number(block.ordinal),
            offset: formats.bytes(block.framingOffset),
          })
        : undefined}
    />
  );

  if (!block) {
    return (
      <AccountGridPage
        className="avro-block-page"
        identity={identity}
      >
        {/* An unresolved Block is a directory the reader has not opened yet,
            not a failed read, so its reason stays in the neutral family: the
            evidence is out of the retained window, not lost. */}
        <AccountCard
          id="avro-block-identity"
          icon="rowGroup"
          tone="row-group"
          title={t("avro.blockIdentity")}
          bodyKind="none"
          coverage={directoryLoaded
            ? { kind: "notRetained", reason: t("avro.blockMissing") }
            : readCoverage(read, {
                kind: "notRetained",
                reason: t("avro.blockDirectoryNotRead"),
              })}
          provenance="decoderNative"
        />
      </AccountGridPage>
    );
  }

  const identityFacts = blockIdentityRows(block, overview, t);
  const framingFacts = blockFramingRows(block, t);

  return (
    <AccountGridPage
      className="avro-block-page"
      identity={identity}
      // A coverage chip is not announced: it is a passive label inside a card
      // header, so a reader who invoked Introspect and looked away learns
      // nothing when the read starts or fails. The Block's read state keeps its
      // own live regions — in-flight polite, failure assertive — beside the
      // chip rather than instead of it.
      boundary={(
        <>
          {blockDetailAvailable && detailState?.loading && (
            <span className="loading-label" role="status" aria-busy="true">
              {t("avro.detailLoadingMessage")}
            </span>
          )}
          {blockDetailAvailable && detailState?.error && (
            <div className="evidence-warnings is-standalone" role="alert">
              <strong>{t("avro.detailFailed")}</strong>
              <span>{detailState.error}</span>
            </div>
          )}
        </>
      )}
    >
      <AccountCard
        id="avro-block-identity"
        icon="rowGroup"
        tone="row-group"
        title={t("avro.blockIdentity")}
        bodyKind="facts"
        question={t("avro.blockIdentitySubtitle")}
        coverage={{ kind: "complete", retained: identityFacts.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("avro.blockIdentity")} rows={identityFacts} />
      </AccountCard>

      {/* Avro's own signature: one Block carries three source-relative
        * addresses, and only reading them together says where the framing ends,
        * where the codec's bytes begin, and where the sync marker closes it. */}
      <AccountCard
        id="avro-block-framing"
        icon="dataFile"
        tone="data"
        title={t("avro.storedFraming")}
        bodyKind="facts"
        question={t("avro.storedFramingSubtitle")}
        coverage={{ kind: "complete", retained: framingFacts.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("avro.storedFraming")} rows={framingFacts} />
      </AccountCard>

      {/* Detail-backed evidence renders only after explicit Introspect. Before
        * that the card is the offer, not a preview of what the offer would
        * return: coverage says what admits it and the action stands beside it,
        * with no body to imply the read already happened. */}
      <AccountCard
        id="avro-block-sample"
        icon="dataFile"
        tone="data"
        title={t("avro.boundedSample")}
        bodyKind="facts"
        coverage={sampleCoverage(block, detail, detailState, blockDetailAvailable, t)}
        provenance="observedRead"
        actions={detail || !blockDetailAvailable
          ? undefined
          : (
              <DataActionButton
                kind="introspect"
                busy={Boolean(detailState?.loading)}
                onInvoke={onIntrospect}
              />
            )}
        // Once the sample is admitted the only affordance left is a way to the
        // typed child route that re-presents those exact bytes, which is a
        // destination and not another read.
        drill={detail && detail.sampledBytes > 0 && onOpenStoredPayload
          ? { label: t("pages.byteViewerInspect"), onActivate: onOpenStoredPayload }
          : undefined}
      >
        {detail
          ? (
              <AccountFacts
                label={t("avro.boundedSample")}
                rows={blockSampleRows(block, detail, t)}
              />
            )
          : undefined}
      </AccountCard>
    </AccountGridPage>
  );
}

/**
 * The Stored payload child route: one bytes card that owns its page.
 *
 * The sample is already retained, so this route performs no read — it
 * re-presents bytes the Block Introspect admitted. The card is not focusable
 * because a page with one account has nothing to trade the viewport with.
 */
export function AvroStoredPayloadView({
  data,
  block,
}: {
  data: AvroInspectorData;
  block: number;
}) {
  const { formats, t } = useI18n();
  const detail = data.blockDetails[block];
  const framing = detail?.block ?? data.blocks?.items.find((item) => item.ordinal === block);
  // The one predicate for both the coverage and the body: a bounded read that
  // kept no bytes has a viewer with nothing to show, and rendering it anyway
  // put an empty hex grid under a header that says nothing was retained.
  const sample = detail && detail.sampledBytes > 0 ? detail : null;

  return (
    <AccountGridPage
      className="avro-stored-payload-page"
      identity={
        <AccountSubjectBar
          icon="dataFile"
          tone="data"
          kind={t("avro.storedPayload")}
          name={t("avro.blockLabel", { block })}
          address={framing
            ? t("avro.payloadAddress", { offset: formats.bytes(framing.payloadOffset) })
            : undefined}
        />
      }
    >
      <AccountCard
        id="avro-stored-payload"
        wide
        icon="dataFile"
        tone="data"
        title={t("avro.storedPayload")}
        bodyKind="bytes"
        coverage={storedPayloadCoverage(detail, t)}
        provenance="sourceArtifact"
      >
        {sample
          ? (
              <ByteSampleView
                evidence={{
                  subject: t("avro.storedPayloadSubject", { block }),
                  hex: base64ToHex(sample.storedSampleBase64),
                  retainedBytes: sample.sampledBytes,
                  codec: data.overview?.codec,
                }}
              />
            )
          : undefined}
      </AccountCard>
    </AccountGridPage>
  );
}

type Translate = ReturnType<typeof useI18n>["t"];

/**
 * What the Block sample account currently holds.
 *
 * The four states are the whole lifecycle of an Introspect-admitted reading, and
 * only one of them warns: a read that failed. Never having been invoked is the
 * product working, and a bounded sample that stopped at its budget is the bound
 * working, so both stay in the neutral family with the reason that produced
 * them.
 */
function sampleCoverage(
  block: AvroBlock,
  detail: AvroBlockDetail | undefined,
  state: InspectionAvroBlockDetailState | null,
  blockDetailAvailable: boolean,
  t: Translate,
): AccountCoverage {
  if (detail) {
    return {
      kind: "sample",
      sampledBytes: detail.sampledBytes,
      totalBytes: block.storedBytes,
      truncated: detail.sampleTruncated,
    };
  }
  if (!blockDetailAvailable) {
    return { kind: "notImplemented", reason: t("avro.blockDetailNotIncluded") };
  }
  if (state?.loading) return { kind: "pending" };
  if (state?.error) return { kind: "unavailable", reason: state.error };
  return { kind: "onDemand", reason: t("avro.boundedSampleSubtitle") };
}

/**
 * A stored payload the reader reached without a retained sample is not a
 * failure: either the Block was never introspected, or the bounded read was
 * admitted and its budget kept nothing. Both are declared states, and saying
 * "unavailable" would blame the source for a bound Prisena set.
 */
function storedPayloadCoverage(
  detail: AvroBlockDetail | undefined,
  t: Translate,
): AccountCoverage {
  if (!detail) {
    return { kind: "onDemand", reason: t("avro.storedPayloadUnavailableDetail") };
  }
  if (detail.sampledBytes === 0) {
    return { kind: "notRetained", reason: t("avro.storedSampleEmpty") };
  }
  return {
    kind: "sample",
    sampledBytes: detail.sampledBytes,
    totalBytes: detail.block.storedBytes,
    truncated: detail.sampleTruncated,
  };
}

function containerRows(overview: AvroFileEvidence, t: Translate): EvidenceRow[] {
  return [
    { term: t("avro.containerTerm"), rank: "lead", value: { kind: "text", value: t("avro.containerValue") } },
    { term: t("overview.codec"), value: codecEvidence(overview.codec) },
    { term: t("avro.header"), value: { kind: "bytes", value: overview.headerBytes } },
    { term: t("avro.metadataEntries"), value: { kind: "count", value: overview.metadataEntryCount } },
  ];
}

function writerSchemaRows(overview: AvroFileEvidence, t: Translate): EvidenceRow[] {
  return [
    { term: t("avro.schemaNodes"), rank: "lead", value: { kind: "count", value: overview.schemaNodeCount } },
    { term: t("avro.ownedStrings"), value: { kind: "bytes", value: overview.ownedStringBytes } },
  ];
}

function blockDirectoryRows(overview: AvroFileEvidence, t: Translate): EvidenceRow[] {
  return [
    { term: t("avro.dataBlocks"), rank: "lead", value: { kind: "count", value: overview.blockCount } },
    { term: t("avro.objects"), value: { kind: "count", value: overview.objectCount } },
    { term: t("overview.revisionBinding"), rank: "trace", value: { kind: "text", value: t("overview.verified") } },
  ];
}

function headerFramingRows(overview: AvroFileOverview, t: Translate): EvidenceRow[] {
  return [
    { term: t("avro.headerBytes"), rank: "lead", value: { kind: "bytes", value: overview.headerBytes } },
    { term: t("avro.metadataEntries"), value: { kind: "count", value: overview.metadataEntryCount } },
    { term: t("overview.codec"), value: codecEvidence(overview.codec) },
  ];
}

/**
 * The binding states only what this projection actually read. Retained JSON is
 * neutral presence rather than good news.
 *
 * The Schema-node reading is kept unconditionally, because dropping the row
 * under a nested Paimon arena left the card declaring `complete` over a ledger
 * one reading short — the absence disappeared instead of being accounted for.
 * `overviewFact` carries it as its own row, so the reason the count is not here
 * is on screen beside the terms that are.
 */
function headerBindingRows(data: AvroInspectorData, t: Translate): EvidenceRow[] {
  return [
    {
      term: t("avro.schemaNodes"),
      rank: "lead",
      value: overviewFact(data.overview, t, (overview) => ({
        kind: "count",
        value: overview.schemaNodeCount,
      })),
    },
    ...(data.header
      ? [{
          term: t("avro.schemaJson"),
          value: { kind: "text", value: t("avro.retained") },
        } satisfies EvidenceRow]
      : []),
  ];
}

function blockIdentityRows(
  block: AvroBlock,
  overview: AvroFileOverview | null,
  t: Translate,
): EvidenceRow[] {
  return [
    { term: t("avro.dataBlock"), rank: "lead", value: { kind: "code", value: `#${block.ordinal}` } },
    { term: t("avro.objects"), value: { kind: "count", value: block.objectCount } },
    { term: t("overview.codec"), value: overviewFact(overview, t, (it) => codecEvidence(it.codec)) },
  ];
}

function blockFramingRows(block: AvroBlock, t: Translate): EvidenceRow[] {
  return [
    { term: t("avro.storedPayload"), rank: "lead", value: { kind: "bytes", value: block.storedBytes } },
    { term: t("avro.framingOffset"), rank: "trace", value: { kind: "bytes", value: block.framingOffset } },
    { term: t("avro.payloadOffset"), rank: "trace", value: { kind: "bytes", value: block.payloadOffset } },
    { term: t("avro.syncOffset"), rank: "trace", value: { kind: "bytes", value: block.syncOffset } },
  ];
}

function blockSampleRows(
  block: AvroBlock,
  detail: AvroBlockDetail,
  t: Translate,
): EvidenceRow[] {
  return [
    { term: t("avro.sampledBytes"), rank: "lead", value: { kind: "bytes", value: detail.sampledBytes, of: block.storedBytes } },
    { term: t("avro.storedPayload"), value: { kind: "bytes", value: block.storedBytes, of: block.storedBytes } },
    { term: t("avro.sampleStatus"), value: { kind: "status", label: t(detail.sampleTruncated ? "avro.truncated" : "avro.complete"), tone: detail.sampleTruncated ? "warning" : "positive" } },
    { term: t("avro.payloadMeaning"), rank: "trace", value: { kind: "text", value: t("avro.payloadMeaningValue") } },
  ];
}

/**
 * A codec names how the bytes were stored, not whether that was a good idea,
 * so it renders through the shared storage vocabulary rather than as a bare
 * chip: the same codec has to read identically whether the reader arrived from
 * a Parquet chunk, an ORC stripe, or this Avro Block.
 */
function codecEvidence(codec: string): EvidenceValue {
  return { kind: "rendered", label: codec, content: <StorageCodecTag codec={codec} /> };
}

/**
 * Header-derived readings live on the overview, which only the standalone Avro
 * target carries: the same OCF opened as a Paimon table's nested arena is a
 * retained-structure projection with no overview read at all.
 *
 * The absent case therefore must not say "Not reported". An OCF header always
 * declares its codec, entry count, and writer schema, so claiming the source
 * stayed silent would assert something false about the file; what is true is
 * that this reading is taken on the Avro target.
 */
function overviewFact(
  overview: AvroFileOverview | null,
  t: Translate,
  read: (overview: AvroFileOverview) => EvidenceValue,
): EvidenceValue {
  return overview
    ? read(overview)
    : { kind: "missing", label: t("avro.readOnAvroTarget") };
}
