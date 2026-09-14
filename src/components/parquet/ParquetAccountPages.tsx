import { useEffect, useMemo, useState, type ReactNode } from "react";
import { quickLookKey } from "../../api/quickLookDecode";
import { useI18n } from "../../i18n";
import { findSchemaTrace, summarizeParquetSchema } from "../../workbench/schemaTrace";
import type {
  BoundedPage,
  ColumnChunk,
  InspectionPageDetailState,
  ParquetFileOverview,
  ParquetFileRoute,
  ParquetInspectorActions,
  ParquetInspectorData,
  ParquetPage,
  ParquetPageLayoutSection,
  QuickLookIdentity,
  QuickLookState,
  QuickLookSubject,
  RowGroup,
  SchemaField,
} from "../../types";
import { AccountAction } from "../primitives/AccountAction";
import { AccountCard, useAccountCardOwnsPage } from "../primitives/AccountCard";
import {
  AccountBoundary,
  AccountGridPage,
  AccountSubjectBar,
} from "../primitives/AccountGridPage";
import {
  coverageDeclaredItems,
  coverageHasEvidence,
  type AccountClaim,
  type AccountCoverage,
} from "../primitives/accountEvidence";
import { DrillLink } from "../primitives/DrillLink";
import { Spinner } from "../primitives/Spinner";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { QuickLookCard } from "../quicklook/QuickLookCard";
import { quickLookMountRequest } from "../quicklook/quickLookModel";
import { AccountFacts } from "../primitives/StructureLedger";
import {
  CompressionRatioIndicator,
  SortingDirectionLabel,
} from "../primitives/StorageEvidenceSemantics";
import {
  StorageCodecTag,
  StorageEncodingTag,
  StorageTypePair,
  StorageTypeTag,
} from "../primitives/StorageSemantics";
import type { EvidenceRow } from "../primitives/structureEvidence";
import { Tag } from "../primitives/Tag";
import { TargetHeader } from "../primitives/TargetHeader";
import {
  AccountCollection,
  accountRowHeight,
  collectionCut,
  pageCoverage,
  pageHasRows,
  GRID_CELL_ROWS,
} from "../table/AccountCollection";
import { evidenceColumns } from "../table/columns";
import {
  VirtualTable,
  type ViewportHeight,
  type VirtualColumn,
} from "../table/VirtualTable";
import { ByteSampleView } from "./ByteSampleView";
import { ParquetRepetitionBadge } from "./ParquetRepetitionBadge";
import {
  columnChunkIdentityRows,
  columnChunkIndexRows,
  columnChunkLayoutRows,
  columnChunkStatisticRows,
  matchingParquetPageDetailState,
  pagePayloadLayoutColumns,
  pageHeaderRows,
  pageStoredBytesTriggerId,
  PagePayloadHexEvidence,
  parquetPageDetailIdentity,
  parquetPageIdentityRows,
  parquetPageKindLabel,
  parquetPageLayoutRows,
  parquetPageRowRows,
  parquetPageStorageRows,
  rowGroupIndexCoverageRows,
  rowGroupLayoutRows,
  rowGroupStructureRows,
  storedByteSample,
} from "./ParquetDetailInspector";
import { ParquetPageKindBadge } from "./ParquetPageKindBadge";
import { PageRowRange } from "./ParquetPageViews";
import {
  CoverageBar,
  parquetFormatRows,
  parquetIndexRows,
  parquetRevisionBindingRow,
  parquetSourceAccessRows,
  parquetStoredBytesRows,
} from "./ParquetStructureViews";
import { compressionRatio } from "./parquetModel";
import {
  parquetIdentityLabel,
  parquetQuickLookRoute,
  parquetQuickLookSubject,
} from "./quickLookParquet";

/**
 * Parquet under the Account Grid (ADR-0075).
 *
 * Parquet is the reference containment chain — file, Row Group, Column Chunk,
 * physical Page, plus the schema tree and one stored-payload leaf — and it was
 * the one format whose page composition lived inside `SessionRoute` rather than
 * in a module of its own, which is precisely why its containers drifted from
 * every other format's. This module is that missing seam: the Workbench hands
 * over data, the addressed level, and where each drill leads, and every route
 * answers with exactly one Account Grid page.
 *
 * Two Parquet-specific readings shape the cards. A Column Chunk's
 * `columnIndex`/`offsetIndex`/`bloomFilter` triple is availability, not health:
 * `NotPresent` means the writer wrote no such structure, so it reads as an
 * absent value and never as a warning. And Page Detail is admitted by one
 * Introspect call that fills four accounts at once, so the control stays
 * page-scoped and each gated card states `onDemand` instead of repeating it.
 */

type ParquetStructureActions = Pick<
  ParquetInspectorActions,
  | "loadRowGroupPage"
  | "selectRowGroup"
  | "loadColumnChunkPage"
  | "selectColumn"
  | "loadParquetPagePage"
  | "selectParquetPage"
  // The operation the Page and Stored payload accounts name while they wait.
  // The identity bar's control invokes the same one (ADR-0081).
  | "loadParquetPageDetail"
  // The picture's three intents (ADR-0087). Only a range opened in place asks
  // for anything; the Route asked for the page's own account before this
  // module was rendered at all.
  | "loadQuickLook"
  | "expandQuickLook"
  | "setQuickLookHover"
>;

type Translate = ReturnType<typeof useI18n>["t"];

/**
 * What the Session's own read of one bounded Parquet arena is doing.
 *
 * These three states leave the *same hole* in the evidence: a Row Group the
 * window does not hold looks exactly like one whose read failed and exactly
 * like one whose read has not landed. Only the Session can tell them apart, so
 * it says which — without this the views had to guess, and guessing "still
 * reading" made a failure and a settled absence both read `pending` forever.
 */
export type ParquetArenaRead =
  /** A bounded window for this arena is genuinely in flight. */
  | { kind: "reading" }
  /** The read failed, with the reason it gave and the way to ask again. */
  | { kind: "failed"; error: string; retry(): void }
  /** Nothing in flight, nothing failed: what is retained is all there is. */
  | { kind: "settled" };

/** The three bounded arenas a Parquet Route addresses a subject through. */
export interface ParquetArenaReads {
  rowGroups: ParquetArenaRead;
  columnChunks: ParquetArenaRead;
  pages: ParquetArenaRead;
}

/**
 * What a caller that says nothing means.
 *
 * Silence is `settled`, never `reading`: an open-time arena either holds the
 * subject or has a typed reason it does not, and "still reading" is not one of
 * them (ADR-0075). A caller that has a read in flight must say so.
 */
const SETTLED_ARENA_READS: ParquetArenaReads = {
  rowGroups: { kind: "settled" },
  columnChunks: { kind: "settled" },
  pages: { kind: "settled" },
};

/** A host that owns no Tab has nothing expanded, and the same empty every time. */
const NO_QUICK_LOOK_EXPANDED: readonly string[] = Object.freeze([]);
const ALL_PARQUET_ROUTES_AVAILABLE = () => true;

/** The three intents a leaf's picture has no use for. */
const noQuickLookIntent = () => undefined;

/**
 * The picture a physical Page does not have, and why.
 *
 * The subject named here is the Column Chunk that wrote the Page, because it
 * is the deepest node the contract can name and the card never prints it: an
 * account with no picture renders its reason and no body at all. The reason is
 * the honest one — a leaf has nothing beneath it to cross.
 */
function absentPagePicture(
  rowGroup: number,
  column: number,
  t: Translate,
): QuickLookState {
  const subject: QuickLookSubject = { kind: "parquetColumnChunk", rowGroup, column };
  return {
    requestId: "quick-look-page-absent",
    request: { subject, detail: "folded" },
    data: {
      subject,
      detail: "folded",
      rowKind: "column",
      columnKind: "pagePosition",
      rowsNative: true,
      columnsNative: true,
      leafKind: "page",
      recordWord: "values",
      rows: [],
      columns: [],
      cells: [],
      ribbon: null,
      coverage: {
        kind: "notApplicable",
        reason: t("quickLook.reasonNoMembers", { kind: t("quickLook.axis.page") }),
      },
      provenance: "accountDerived",
      notes: [],
    },
    loading: false,
    error: null,
  };
}

export function ParquetStructureView({
  hostClaims,
  data,
  route,
  actions,
  ownerKey,
  subjectKey,
  fileReference,
  quickLookExpanded = NO_QUICK_LOOK_EXPANDED,
  quickLookHover = null,
  quickLookAvailable = true,
  canOpenRoute = ALL_PARQUET_ROUTES_AVAILABLE,
  onOpenQuickLookIdentity,
  reads = SETTLED_ARENA_READS,
  scrollTop,
  onScrollTopChange,
  onOpenSchema,
  onOpenRowGroups,
  onOpenSchemaField,
  onOpenStoredPayload,
}: {
  data: ParquetInspectorData;
  route: ParquetFileRoute;
  actions: ParquetStructureActions;
  /** Keeps two Tabs on the same Page from sharing a return-focus target. */
  ownerKey: string;
  /** Keeps two data files at the same coordinates from sharing Page Detail. */
  subjectKey: string;
  /**
   * The member file this Route addresses, when it addresses one. It is half of
   * every Quick Look key, so a data file inside a table and a standalone file
   * at the same coordinates keep separate pictures (ADR-0087).
   */
  fileReference?: string;
  /** The Tab's expanded picture subjects and its one hovered node. */
  quickLookExpanded?: readonly string[];
  quickLookHover?: string | null;
  /** Whether the owning target admitted its format-native Quick Look function. */
  quickLookAvailable?: boolean;
  /** Which format-native destination the startup snapshot admitted. */
  canOpenRoute?(route: ParquetFileRoute): boolean;
  /**
   * Where a picture node goes. The identity is typed and route-free, so the
   * host composes it with the Route it is already on — which is what lets the
   * same picture drill inside a table member and in a standalone file.
   */
  onOpenQuickLookIdentity?(identity: QuickLookIdentity): void;
  /**
   * What the Session's read of each arena is doing, for the subject this Route
   * addresses. The retained evidence cannot distinguish a hole a bound left
   * from one a failure left, so the Workbench declares it.
   */
  reads?: ParquetArenaReads;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
  onOpenSchema?(): void;
  onOpenRowGroups?(): void;
  onOpenSchemaField?(fieldId: string): void;
  onOpenStoredPayload?(): void;
  /**
   * The wholes a nested listing's rows are parts of, when the file itself
   * declares none. A data file inside a Paimon table is not a Target and
   * carries no overview, so whatever holds the file supplies the totals.
   */
  hostClaims?: readonly AccountClaim[];
}) {
  const { formats, t } = useI18n();

  // The page's own picture. The Route asks the Session for the folded account
  // before this module renders, so the card only ever reads: an entry that is
  // not here yet is a request in flight, which the card states as `pending`
  // rather than as an absence.
  //
  // The folded account's key is the subject's key: it is what the Route asks
  // for, what the Tab remembers a choice against, and what every page looks up.
  const subject = quickLookAvailable ? parquetQuickLookSubject(route) : null;
  const foldedKey = subject === null
    ? null
    : quickLookKey({ subject, detail: "folded" }, fileReference);
  const allKey = subject === null
    ? null
    : quickLookKey({ subject, detail: "all" }, fileReference);
  const expanded = foldedKey !== null && quickLookExpanded.includes(foldedKey);
  // The one Route the Session IO never saw is the Route a Session was already
  // open on when this workbench mounted, so an entry that is still absent once
  // the page is on screen is asked for here. The `all` account is asked for on
  // the same terms and for a second reason: the Route never asks for it at all,
  // so a page returned to with the Tab's choice still remembered has to. Asking
  // is idempotent for the Session's life (a held or landed account returns at
  // once), which is what lets a page ask on mount without ever asking twice.
  const owedFolded = foldedKey === null
    ? null
    : quickLookMountRequest(subject, "folded", data.quickLook[foldedKey]);
  const owedAll = allKey === null || !expanded
    ? null
    : quickLookMountRequest(subject, "all", data.quickLook[allKey]);
  useEffect(() => {
    if (owedFolded !== null) void actions.loadQuickLook(owedFolded);
    if (owedAll !== null) void actions.loadQuickLook(owedAll);
  }, [actions, owedFolded, owedAll]);
  const picture = subject === null || foldedKey === null || allKey === null
    ? null
    : (
        <QuickLookCard
          folded={data.quickLook[foldedKey] ?? null}
          all={data.quickLook[allKey] ?? null}
          expanded={expanded}
          onExpand={() => {
            actions.expandQuickLook(foldedKey);
            void actions.loadQuickLook({ subject, detail: "all" });
          }}
          hoverKey={quickLookHover}
          onHover={actions.setQuickLookHover}
          onDrill={onOpenQuickLookIdentity}
          canDrill={(identity) => {
            const destination = parquetQuickLookRoute(identity);
            return destination !== null && canOpenRoute(destination);
          }}
          identityLabel={(identity) => parquetIdentityLabel(identity, t, formats)}
        />
      );

  if (route.page === "overview") {
    return data.overview
      ? (
          <ParquetOverviewPage
            overview={data.overview}
            picture={picture}
            onOpenSchema={canOpenRoute({ page: "schema" }) ? onOpenSchema : undefined}
            onOpenRowGroups={canOpenRoute({ page: "row-groups" })
              ? onOpenRowGroups
              : undefined}
          />
        )
      : null;
  }
  if (route.page === "schema") {
    return data.overview
      ? (
          <ParquetSchemaPage
            overview={data.overview}
            onOpenField={canOpenRoute({ page: "schema-field", fieldId: "" })
              ? onOpenSchemaField
              : undefined}
            scrollTop={scrollTop}
            onScrollTopChange={onScrollTopChange}
          />
        )
      : null;
  }
  if (route.page === "schema-field") {
    return data.overview
      ? (
          <ParquetSchemaFieldPage
            schema={data.overview.schema}
            fieldId={route.fieldId}
            onOpenField={canOpenRoute({ page: "schema-field", fieldId: route.fieldId })
              ? onOpenSchemaField
              : undefined}
          />
        )
      : null;
  }
  if (route.page === "row-groups") {
    return (
      <ParquetRowGroupsPage
        hostClaims={hostClaims}
        page={rowGroupWindow(data)}
        overview={data.overview}
        declared={data.overview?.rowGroupCount}
        read={reads.rowGroups}
        onSelect={actions.selectRowGroup}
        onPageChange={actions.loadRowGroupPage}
        scrollTop={scrollTop}
        onScrollTopChange={onScrollTopChange}
      />
    );
  }

  const group = data.rowGroups.find((item) => item.ordinal === route.rowGroup);
  if (route.page === "row-group") {
    const columnsAvailable = canOpenRoute({
      page: "column-chunk",
      rowGroup: route.rowGroup,
      column: 0,
    });
    return (
      <ParquetRowGroupPage
        ordinal={route.rowGroup}
        group={group}
        picture={picture}
        columns={data.columnChunks[route.rowGroup] ?? null}
        reads={reads}
        onSelect={columnsAvailable ? actions.selectColumn : undefined}
        onPageChange={columnsAvailable
          ? (offset) => actions.loadColumnChunkPage(route.rowGroup, offset)
          : undefined}
        scrollTop={scrollTop}
        onScrollTopChange={onScrollTopChange}
      />
    );
  }

  const chunk = data.columnChunks[route.rowGroup]?.items.find(
    (item) => item.ordinal === route.column,
  );
  const pages = data.pages[`${route.rowGroup}:${route.column}`] ?? null;
  if (route.page === "column-chunk") {
    const pagesAvailable = canOpenRoute({
      page: "page",
      rowGroup: route.rowGroup,
      column: route.column,
      parquetPage: 0,
    });
    return (
      <ParquetColumnChunkPage
        rowGroup={route.rowGroup}
        column={route.column}
        chunk={chunk}
        picture={picture}
        pages={pages}
        reads={reads}
        onSelect={pagesAvailable ? actions.selectParquetPage : undefined}
        onPageChange={pagesAvailable
          ? (offset) => actions.loadParquetPagePage(
              route.rowGroup,
              route.column,
              offset,
            )
          : undefined}
        scrollTop={scrollTop}
        onScrollTopChange={onScrollTopChange}
      />
    );
  }

  const parquetPage = pages?.items.find((item) => item.ordinal === route.parquetPage);
  if (route.page === "page-stored-payload") {
    return (
      <ParquetStoredPayloadPage
        ordinal={route.parquetPage}
        rowGroup={route.rowGroup}
        column={route.column}
        page={parquetPage}
        read={reads.pages}
        subjectKey={subjectKey}
        detailState={data.pageDetail}
        onIntrospect={() => void actions.loadParquetPageDetail(
          route.rowGroup,
          route.column,
          route.parquetPage,
        )}
      />
    );
  }

  return (
    <ParquetPagePage
      ordinal={route.parquetPage}
      rowGroup={route.rowGroup}
      column={route.column}
      page={parquetPage}
      columnPath={chunk?.path}
      hoverKey={quickLookHover}
      onHover={actions.setQuickLookHover}
      read={reads.pages}
      ownerKey={ownerKey}
      subjectKey={subjectKey}
      detailState={data.pageDetail}
      onIntrospect={canOpenRoute({
        page: "page-stored-payload",
        rowGroup: route.rowGroup,
        column: route.column,
        parquetPage: route.parquetPage,
      })
        ? () => void actions.loadParquetPageDetail(
            route.rowGroup,
            route.column,
            route.parquetPage,
          )
        : undefined}
      onOpenStoredPayload={onOpenStoredPayload}
    />
  );
}

/**
 * What the whole file declares, as the wholes its listings are parts of.
 *
 * The overview states these because they are its subject. A listing states
 * them because they are its denominators: a Row Group reading `401,315 rows ·
 * 29.2 MiB` is a quantity with no size until the reader knows the file holds
 * 128.4M rows in 9.14 GiB, and a page that opens straight into a table of
 * fifty of them asks every reader to hold that context from memory.
 *
 * Shared rather than restated so the two can never disagree — the same four
 * numbers, formatted the same way, from the same footer read. A listing passes
 * no action for its own level: a Row Groups page linking to Row Groups offers
 * a journey the reader has already made.
 */
function parquetFileClaims({
  overview,
  formats,
  t,
  onOpenSchema,
  onOpenRowGroups,
}: {
  overview: ParquetFileOverview;
  formats: ReturnType<typeof useI18n>["formats"];
  t: ReturnType<typeof useI18n>["t"];
  onOpenSchema?(): void;
  onOpenRowGroups?(): void;
}): AccountClaim[] {
  return [
    {
      id: "rows",
      icon: "results",
      tone: "data",
      label: t("overview.rows"),
      value: formats.compact(overview.rowCount),
      of: t("overview.rowsDetail", { count: formats.number(overview.rowCount) }),
    },
    {
      id: "row-groups",
      icon: "rowGroup",
      tone: "row-group",
      label: t("overview.rowGroups"),
      value: formats.number(overview.rowGroupCount),
      of: t("overview.footerMetadata"),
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
      of: t("overview.physicalLeaves"),
      action: onOpenSchema && {
        label: t("overview.openSchema", {
          count: formats.number(overview.leafColumnCount),
        }),
        onActivate: onOpenSchema,
      },
    },
    // The one Parquet headline that genuinely is a share: stored bytes are a
    // part of the bytes the writer encoded, and the ratio is that relation.
    {
      id: "compressed",
      icon: "parquet",
      tone: "file",
      label: t("overview.compressed"),
      value: formats.bytes(overview.compressedBytes),
      of: t("overview.compressedOf", {
        total: formats.bytes(overview.uncompressedBytes),
        ratio: formats.ratio(overview.uncompressedBytes, overview.compressedBytes),
      }),
      // The ratio is a band, not just a number: "3.21×" and "elevated" are two
      // readings of one fact, and flattening the denominator to text drops the
      // one a reader takes in at a glance.
      ofContent: (
        <span className="overview-metric__compression-detail">
          <span>{t("overview.compressionRatio")}</span>
          <CompressionRatioIndicator
            ratio={compressionRatio(overview.uncompressedBytes, overview.compressedBytes)}
            value={formats.ratio(overview.uncompressedBytes, overview.compressedBytes)}
          />
        </span>
      ),
    },
  ];
}

function ParquetOverviewPage({
  overview,
  picture,
  onOpenSchema,
  onOpenRowGroups,
}: {
  overview: ParquetFileOverview;
  /** The file's own picture, stated first because the rest reads against it. */
  picture?: ReactNode;
  onOpenSchema?(): void;
  onOpenRowGroups?(): void;
}) {
  const { formats, t } = useI18n();
  const format = parquetFormatRows(overview, t);
  const indexes = parquetIndexRows(overview, t);
  const storage: EvidenceRow[] = [
    ...parquetStoredBytesRows(overview, t, formats),
    { term: t("overview.fileSize"), value: { kind: "bytes", value: overview.fileSize } },
    parquetRevisionBindingRow(t),
  ];
  const access = parquetSourceAccessRows(overview, t);
  const remoteAccess = overview.sourceAccess?.kind === "remote"
    ? overview.sourceAccess
    : null;

  const claims = parquetFileClaims({
    overview,
    formats,
    t,
    onOpenSchema,
    onOpenRowGroups,
  });

  return (
    <AccountGridPage
      className="parquet-overview-page"
      identity={<TargetHeader overview={overview} />}
      claims={claims}
      boundary={(
        <AccountBoundary
          scope={t("account.scopeOpenAttempt")}
          // The cleartext-HTTP tag on the identity band says the transport was
          // allowed; the caveat itself belongs with what the read could not
          // settle, beside every other notice the Open Attempt reported.
          warnings={[
            ...(remoteAccess?.httpWarning ? [t("overview.httpWarningDetail")] : []),
            ...overview.warnings,
          ]}
        />
      )}
    >
      {picture}

      <AccountCard
        id="parquet-format"
        icon="parquet"
        tone="file"
        title={t("overview.format")}
        bodyKind="facts"
        question={t("overview.observedFromFooter")}
        coverage={{ kind: "complete", retained: format.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("overview.format")} rows={format} />
      </AccountCard>

      <AccountCard
        id="parquet-indexes"
        icon="columnChunk"
        tone="column"
        title={t("overview.encodingIndexes")}
        bodyKind="facts"
        question={t("overview.availabilityNotLoadState")}
        coverage={{ kind: "complete", retained: indexes.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("overview.encodingIndexes")} rows={indexes} />
      </AccountCard>

      <AccountCard
        id="parquet-storage"
        icon="dataFile"
        tone="data"
        title={t("overview.storage")}
        bodyKind="facts"
        question={t("overview.distinctByteSemantics")}
        coverage={{ kind: "complete", retained: storage.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("overview.storage")} rows={storage} />
      </AccountCard>

      {/* Where the bytes came from is a reading of the Open Attempt rather than
        * of the footer, so it is its own account with its own origin: a guarded
        * remote read observed request and byte counts no decoder declared. */}
      <AccountCard
        id="parquet-source-access"
        icon="evidence"
        tone="file"
        title={t("overview.sourceAccess")}
        bodyKind="facts"
        coverage={{ kind: "complete", retained: access.length }}
        provenance={overview.remoteReadSummary ? "observedRead" : "decoderNative"}
      >
        <AccountFacts label={t("overview.sourceAccess")} rows={access} />
      </AccountCard>
    </AccountGridPage>
  );
}

function ParquetSchemaPage({
  overview,
  onOpenField,
  scrollTop,
  onScrollTopChange,
}: {
  overview: ParquetFileOverview;
  onOpenField?(fieldId: string): void;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
}) {
  const { formats, t } = useI18n();
  const schema = overview.schema;
  const [expanded, setExpanded] = useState<Set<string>>(() =>
    new Set(schema.filter((field) => field.children?.length).map((field) => field.id)),
  );
  const rows = useMemo(() => flattenSchema(schema, expanded), [schema, expanded]);
  const metrics = useMemo(() => summarizeParquetSchema(schema), [schema]);
  const declared = metrics.nodes;

  return (
    <AccountGridPage
      className="parquet-schema-page"
      identity={(
        <AccountSubjectBar
          icon="schema"
          tone="schema"
          kind={t("schema.kind")}
          name={t("schema.title")}
          address={t("schema.declaredNodes", { count: formats.number(declared) })}
        />
      )}
      claims={[
        { id: "top-level-fields", icon: "schema", tone: "schema", label: t("schema.topLevelFields"), value: formats.number(metrics.topLevelFields), of: t("schema.declaredNodes", { count: formats.number(declared) }) },
        { id: "leaf-fields", icon: "columnChunk", tone: "schema", label: t("schema.leafFields"), value: formats.number(metrics.leafFields), of: t("schema.leafFieldsDetail") },
        { id: "schema-groups", icon: "tabGroup", tone: "schema", label: t("schema.groups"), value: formats.number(metrics.groups), of: t("schema.groupsDetail") },
        { id: "schema-depth", icon: "outline", tone: "schema", label: t("schema.maxDepth"), value: formats.number(metrics.maxDepth), of: t("schema.depthDetail") },
      ]}
    >
      {/* A collapsed subtree is evidence the reader put away, not evidence the
        * account lost: the tree keeps every node it was given, and the header
        * states how many of them the current disclosure shows. */}
      <AccountCard
        id="parquet-schema"
        wide
        icon="schema"
        tone="schema"
        title={t("schema.title")}
        bodyKind="collection"
        question={t("schema.subtitle", { count: formats.number(rows.length) })}
        coverage={{ kind: "complete", retained: rows.length, of: declared }}
        provenance="decoderNative"
      >
        <SchemaFieldTree
          rows={rows}
          expanded={expanded}
          onToggleField={(fieldId) => setExpanded((current) => {
            const next = new Set(current);
            if (next.has(fieldId)) next.delete(fieldId);
            else next.add(fieldId);
            return next;
          })}
          onOpenField={onOpenField}
          scrollTop={scrollTop}
          onScrollTopChange={onScrollTopChange}
        />
      </AccountCard>
    </AccountGridPage>
  );
}

function ParquetSchemaFieldPage({
  schema,
  fieldId,
  onOpenField,
}: {
  schema: SchemaField[];
  fieldId: string;
  onOpenField?(fieldId: string): void;
}) {
  const { formats, t } = useI18n();
  const trace = findSchemaTrace(schema, fieldId);
  if (!trace) {
    return (
      <AccountGridPage
        className="parquet-schema-field-page"
        identity={(
          <AccountSubjectBar
            icon="schema"
            tone="schema"
            kind={t("schema.fieldKind")}
            name={fieldId}
          />
        )}
      >
        {/* The Route addresses a field the bound Revision's footer never
          * declared. Nothing was omitted, refused, or lost — this Revision has
          * no such field — so it reads neutral: `unavailable` is reserved for a
          * footer read that actually failed. And a card with no body and no
          * reading names no origin, which would credit the decoder with
          * evidence it never gave. */}
        <AccountCard
          id="parquet-schema-field"
          wide
          icon="schema"
          tone="schema"
          title={t("route.fieldMissingTitle")}
          bodyKind="none"
          question={t("route.fieldMissing")}
          coverage={{ kind: "notApplicable", reason: t("schema.fieldNotInRevision") }}
        />
      </AccountGridPage>
    );
  }

  const field = trace[trace.length - 1];
  const path = trace.map((item) => item.name).join(".");
  const children = field.children ?? [];
  const identity = schemaFieldRows(field, path, t);

  return (
    <AccountGridPage
      className="parquet-schema-field-page"
      identity={(
        <AccountSubjectBar
          icon="schema"
          tone="schema"
          kind={t("schema.fieldKind")}
          name={field.name}
          address={path}
        />
      )}
    >
      <AccountCard
        id="parquet-schema-field"
        icon="schema"
        tone="schema"
        title={field.name}
        bodyKind="facts"
        question={t("file.schemaFieldNative")}
        coverage={{ kind: "complete", retained: identity.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("schema.fieldLedger", { path })} rows={identity} />
      </AccountCard>

      <AccountCard
        id="parquet-schema-children"
        icon="schema"
        tone="schema"
        title={t("file.childFields")}
        bodyKind="fields"
        question={children.length
          ? t("file.childFieldsSummary", { count: formats.number(children.length) })
          : undefined}
        // A leaf has no children to omit: the schema declares none, which is
        // what the field IS rather than something a bound kept back.
        coverage={children.length
          ? { kind: "complete", retained: children.length }
          : { kind: "notApplicable", reason: t("schema.leafField") }}
        provenance="decoderNative"
      >
        {children.length
          ? (
              <div className="child-field-list">
                {children.map((child) => (
                  <DrillLink
                    key={child.id}
                    aria-label={t("schema.openField", { path: `${path}.${child.name}` })}
                    onClick={() => onOpenField?.(child.id)}
                  >
                    <span>{child.name}</span>
                    <StorageTypeTag value={child.logicalType} family={child.logicalTypeFamily} layer="logical" />
                  </DrillLink>
                ))}
              </div>
            )
          : undefined}
      </AccountCard>
    </AccountGridPage>
  );
}

function ParquetRowGroupsPage({
  hostClaims,
  page,
  overview,
  declared,
  read,
  onSelect,
  onPageChange,
  scrollTop,
  onScrollTopChange,
}: {
  page: BoundedPage<RowGroup> | null;
  /**
   * The file's own totals, as the wholes this listing's rows are parts of.
   * Absent until the footer read lands, and a strip of blanks would be worse
   * than none — the page opens on its table until the numbers exist.
   */
  overview: ParquetFileOverview | null;
  /** What the footer declared, which decides what an empty window means. */
  declared?: number;
  read: ParquetArenaRead;
  onSelect(ordinal: number): void | Promise<void>;
  onPageChange(offset: number): void | Promise<void>;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
  /** Stands in for `overview` when the file is not a Target of its own. */
  hostClaims?: readonly AccountClaim[];
}) {
  const { formats, t } = useI18n();
  const measured = evidenceColumns(formats);
  const columns: VirtualColumn<RowGroup>[] = [
    { key: "ordinal", label: t("rowGroups.ordinal"), width: 92, minWidth: 78, maxWidth: 140, tone: "row-group", sortValue: (row) => row.ordinal, render: (row) => <DrillLink aria-label={t("rowGroups.open", { rowGroup: row.ordinal })} onClick={() => void onSelect(row.ordinal)}><code>#{row.ordinal}</code></DrillLink> },
    measured.number({ key: "rows", label: t("rowGroups.rows"), width: 116, minWidth: 88, maxWidth: 180, value: (row) => row.rows }),
    measured.bytes({ key: "compressed", label: t("rowGroups.compressed"), width: 112, minWidth: 92, maxWidth: 180, value: (row) => row.compressedBytes }),
    measured.bytes({ key: "uncompressed", label: t("rowGroups.uncompressed"), width: 120, minWidth: 96, maxWidth: 190, value: (row) => row.uncompressedBytes }),
    { key: "ratio", label: t("rowGroups.ratio"), width: 80, minWidth: 68, maxWidth: 130, align: "end", sortValue: (row) => compressionRatio(row.uncompressedBytes, row.compressedBytes), render: (row) => <CompressionRatioIndicator ratio={compressionRatio(row.uncompressedBytes, row.compressedBytes)} value={formats.ratio(row.uncompressedBytes, row.compressedBytes)} /> },
    measured.bytes({ key: "offset", label: t("rowGroups.fileOffset"), width: 128, minWidth: 96, maxWidth: 190, value: (row) => row.offset }),
    { key: "index", label: t("rowGroups.pageIndexes"), width: 116, minWidth: 96, maxWidth: 190, sortValue: (row) => row.indexCoverage, render: (row) => <CoverageBar value={row.indexCoverage} /> },
    { key: "bloom", label: t("rowGroups.bloom"), width: 104, minWidth: 88, maxWidth: 180, sortValue: (row) => row.bloomCoverage, render: (row) => row.bloomCoverage ? <CoverageBar value={row.bloomCoverage} /> : <span className="muted">{t("overview.notPresent")}</span> },
    { key: "sort", label: t("rowGroups.sorting"), width: 160, minWidth: 120, maxWidth: 320, grow: 1, sortValue: (row) => row.sortKey, render: (row) => row.sortKey ? <SortingDirectionLabel value={row.sortKey} /> : "—" },
  ];
  const noRowGroups = declared === 0;
  const coverage = collectionCoverage(
    page,
    // A footer that declares no Row Groups has no read that could be in flight
    // and none that could fail: the absence is what the file IS.
    noRowGroups ? { kind: "settled" } : read,
    noRowGroups
      ? { kind: "notApplicable", reason: t("rowGroups.noneDeclared") }
      : { kind: "notRetained", reason: t("rowGroups.windowNotRetained") },
  );

  return (
    <AccountGridPage
      className="parquet-row-groups-page"
      identity={(
        <AccountSubjectBar
          icon="rowGroup"
          tone="row-group"
          kind={t("overview.rowGroups")}
          name={t("rowGroups.title")}
          address={t("overview.footerMetadata")}
        />
      )}
      claims={overview ? parquetFileClaims({ overview, formats, t }) : hostClaims}
    >
      <AccountCard
        id="parquet-row-groups"
        wide
        icon="rowGroup"
        tone="row-group"
        title={t("rowGroups.title")}
        bodyKind="collection"
        // The declared count belongs to a read that produced rows. Printing
        // it under a chip that says the read failed, or retained none, states
        // a population beside a reason that denies it.
        question={coverageHasEvidence(coverage) && page
          ? t("file.rowGroupSummary", { count: formats.number(page.total) })
          : undefined}
        coverage={coverage}
        cut={collectionCut(coverage, page)}
        actions={retryReadAction(read, t)}
        provenance={coverageHasEvidence(coverage) ? "decoderNative" : undefined}
      >
        {/* The ordinal is the only way in, so the table keeps `table`
          * semantics rather than claiming a selectable grid the reader cannot
          * activate from anywhere but that one link. */}
        {pageHasRows(page) ? (
          <AccountCollection
            ariaLabel={t("rowGroups.ariaLabel")}
            page={page}
            columns={columns}
            rowKey={(row) => row.ordinal}
            emptyLabel={t("rowGroups.empty")}
            onPageChange={onPageChange}
            scrollTop={scrollTop}
            onScrollTopChange={onScrollTopChange}
          />
        ) : undefined}
      </AccountCard>
    </AccountGridPage>
  );
}

function ParquetRowGroupPage({
  ordinal,
  group,
  picture,
  columns,
  reads,
  onSelect,
  onPageChange,
  scrollTop,
  onScrollTopChange,
}: {
  ordinal: number;
  group?: RowGroup;
  /** This Row Group's own picture: its Column Chunks crossed with page positions. */
  picture?: ReactNode;
  columns: BoundedPage<ColumnChunk> | null;
  reads: ParquetArenaReads;
  onSelect?(chunk: ColumnChunk): void;
  onPageChange?(offset: number): void | Promise<void>;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
}) {
  const { formats, t } = useI18n();
  const identity = (
    <AccountSubjectBar
      icon="rowGroup"
      tone="row-group"
      kind={t("rowGroups.kind")}
      name={t("inspector.rowGroup", { rowGroup: ordinal })}
      address={group
        ? t("rowGroups.address", {
            ordinal: formats.number(group.ordinal),
            offset: formats.bytes(group.offset),
          })
        : undefined}
    />
  );

  if (!group) {
    return (
      <ParquetAbsentSubject
        className="parquet-row-group-page"
        cardId="parquet-row-group-structure"
        icon="rowGroup"
        tone="row-group"
        identity={identity}
        read={reads.rowGroups}
        subject={t("rowGroups.kind")}
        absentTitle={t("rowGroups.missingTitle")}
        outsideWindow={t("rowGroups.outsideWindow")}
        readingQuestion={t("route.readingRowGroup")}
        settledQuestion={t("rowGroups.missing")}
      />
    );
  }

  const structure = rowGroupStructureRows(group, t);
  const layout = rowGroupLayoutRows(group, t, formats);
  const coverageRows = rowGroupIndexCoverageRows(group, t);
  const columnsCoverage = collectionCoverage(columns, reads.columnChunks, {
    kind: "notRetained",
    reason: t("columns.windowNotRetained"),
  });

  return (
    <AccountGridPage
      className="parquet-row-group-page"
      identity={identity}
    >
      {picture}

      <AccountCard
        id="parquet-row-group-structure"
        icon="rowGroup"
        tone="row-group"
        title={t("inspector.structure")}
        bodyKind="facts"
        question={t("inspector.nativeRowGroup")}
        coverage={{ kind: "complete", retained: structure.length }}
        provenance="decoderNative"
      >
        <AccountFacts
          label={t("inspector.rowGroupLedgerLabel", { rowGroup: group.ordinal })}
          rows={structure}
        />
      </AccountCard>

      <AccountCard
        id="parquet-row-group-layout"
        icon="dataFile"
        tone="file"
        title={t("inspector.physicalLayout")}
        bodyKind="facts"
        question={t("overview.distinctByteSemantics")}
        coverage={{ kind: "complete", retained: layout.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("inspector.physicalLayout")} rows={layout} />
      </AccountCard>

      <AccountCard
        id="parquet-row-group-indexes"
        icon="schema"
        tone="schema"
        title={t("inspector.auxiliaryStructures")}
        bodyKind="facts"
        question={t("inspector.rowGroupCoverage")}
        coverage={{ kind: "complete", retained: coverageRows.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("inspector.auxiliaryStructures")} rows={coverageRows} />
      </AccountCard>

      {/* Column Chunks are a bounded sequence, so they read as a table beside
        * every other level's table. A card grid inside a card would be a second
        * grammar for the same containment step. */}
      <AccountCard
        id="parquet-row-group-columns"
        icon="columnChunk"
        tone="column"
        title={t("columns.title")}
        bodyKind="collection"
        question={columns
          ? t("columns.subtitle", {
              rowGroup: ordinal,
              count: formats.number(columns.total),
            })
          : undefined}
        coverage={columnsCoverage}
        cut={collectionCut(columnsCoverage, columns)}
        actions={retryReadAction(reads.columnChunks, t)}
        provenance={coverageHasEvidence(columnsCoverage) ? "decoderNative" : undefined}
      >
        {pageHasRows(columns) ? (
          <ParquetColumnChunkCollection
            page={columns}
            rowGroup={ordinal}
            onSelect={onSelect}
            onPageChange={onPageChange}
            scrollTop={scrollTop}
            onScrollTopChange={onScrollTopChange}
          />
        ) : undefined}
      </AccountCard>
    </AccountGridPage>
  );
}

function ParquetColumnChunkPage({
  rowGroup,
  column,
  chunk,
  picture,
  pages,
  reads,
  onSelect,
  onPageChange,
  scrollTop,
  onScrollTopChange,
}: {
  rowGroup: number;
  column: number;
  chunk?: ColumnChunk;
  /** This chunk's own picture: one row, crossed with the page positions it wrote. */
  picture?: ReactNode;
  pages: BoundedPage<ParquetPage> & { warnings: string[] } | null;
  reads: ParquetArenaReads;
  onSelect?(page: ParquetPage): void;
  onPageChange?(offset: number): void | Promise<void>;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
}) {
  const { formats, t } = useI18n();
  const identity = (
    <AccountSubjectBar
      icon="columnChunk"
      tone="column"
      kind={t("columns.kind")}
      name={chunk?.path ?? t("pages.columnOrdinal", { column })}
      address={t("inspector.rowGroupColumnKicker", { rowGroup, column })}
    />
  );

  if (!chunk) {
    return (
      <ParquetAbsentSubject
        className="parquet-column-chunk-page"
        cardId="parquet-column-chunk-identity"
        icon="columnChunk"
        tone="column"
        identity={identity}
        read={reads.columnChunks}
        subject={t("columns.kind")}
        absentTitle={t("columns.missingTitle")}
        outsideWindow={t("columns.outsideWindow")}
        readingQuestion={t("route.readingColumnChunk")}
        settledQuestion={t("columns.missing")}
      />
    );
  }

  const identityRows = columnChunkIdentityRows(chunk, t);
  // Statistics and index availability are both footer readings about this one
  // Chunk, and the card title says so rather than filing an availability under
  // a heading that promises statistics.
  const statistics = [
    ...columnChunkStatisticRows(chunk, t),
    ...columnChunkIndexRows(chunk, t),
  ];
  const layout = columnChunkLayoutRows(chunk, t, formats);
  const pagesCoverage = collectionCoverage(pages, reads.pages, {
    kind: "notRetained",
    reason: t("pages.windowNotRetained"),
  });

  return (
    <AccountGridPage
      className="parquet-column-chunk-page"
      identity={identity}
      boundary={(
        <AccountBoundary
          scope={t("pages.scopePageMetadataRead")}
          warnings={pages?.warnings ?? []}
        />
      )}
    >
      {picture}

      <AccountCard
        id="parquet-column-chunk-identity"
        icon="columnChunk"
        tone="column"
        title={t("inspector.identityEncoding")}
        bodyKind="facts"
        question={t("inspector.nativeColumnChunk")}
        coverage={{ kind: "complete", retained: identityRows.length }}
        provenance="decoderNative"
      >
        <AccountFacts
          label={t("inspector.columnChunkLedgerLabel", { path: chunk.path })}
          rows={identityRows}
        />
      </AccountCard>

      <AccountCard
        id="parquet-column-chunk-statistics"
        icon="results"
        tone="data"
        title={t("columns.statisticsIndexes")}
        bodyKind="facts"
        question={t("inspector.footerStatistics")}
        coverage={{ kind: "complete", retained: statistics.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("columns.statisticsIndexes")} rows={statistics} />
      </AccountCard>

      <AccountCard
        id="parquet-column-chunk-layout"
        icon="dataFile"
        tone="file"
        title={t("inspector.physicalLayout")}
        bodyKind="facts"
        question={t("overview.distinctByteSemantics")}
        coverage={{ kind: "complete", retained: layout.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("inspector.physicalLayout")} rows={layout} />
      </AccountCard>

      <AccountCard
        id="parquet-column-chunk-pages"
        icon="page"
        tone="page"
        title={t("pages.title")}
        bodyKind="collection"
        question={t("pages.physicalOrdinalNote")}
        coverage={pagesCoverage}
        cut={collectionCut(pagesCoverage, pages)}
        actions={retryReadAction(reads.pages, t)}
        provenance={coverageHasEvidence(pagesCoverage) ? "decoderNative" : undefined}
      >
        {pageHasRows(pages) ? (
          <ParquetPageCollection
            page={pages}
            rowGroup={rowGroup}
            column={column}
            onSelect={onSelect}
            onPageChange={onPageChange}
            scrollTop={scrollTop}
            onScrollTopChange={onScrollTopChange}
          />
        ) : undefined}
      </AccountCard>
    </AccountGridPage>
  );
}

function ParquetPagePage({
  ordinal,
  rowGroup,
  column,
  page,
  columnPath,
  read,
  hoverKey,
  onHover,
  ownerKey,
  subjectKey,
  detailState,
  onIntrospect,
  onOpenStoredPayload,
}: {
  ordinal: number;
  rowGroup: number;
  column: number;
  page?: ParquetPage;
  columnPath?: string;
  read: ParquetArenaRead;
  /** The Tab's hovered node, which this page's picture only ever reports absent. */
  hoverKey: string | null;
  onHover(key: string | null): void;
  ownerKey: string;
  subjectKey: string;
  detailState: InspectionPageDetailState | null;
  /** The Page Introspect these accounts wait on; the bar invokes the same one. */
  onIntrospect?(): void;
  onOpenStoredPayload?(): void;
}) {
  const { formats, t } = useI18n();
  if (!page) {
    return (
      <ParquetAbsentSubject
        className="parquet-page-page"
        cardId="parquet-page-identity"
        icon="page"
        tone="page"
        identity={(
          <AccountSubjectBar
            icon="page"
            tone="page"
            kind={t("pages.physicalPage")}
            name={t("pages.pageLabel", { ordinal })}
          />
        )}
        read={read}
        subject={t("pages.physicalPage")}
        absentTitle={t("pages.missingTitle")}
        outsideWindow={t("pages.outsideWindow")}
        readingQuestion={t("route.readingPage")}
        settledQuestion={t("pages.missing")}
      />
    );
  }

  const pageIdentity = parquetPageDetailIdentity(ownerKey, subjectKey, page);
  const state = matchingParquetPageDetailState(detailState, page, subjectKey);
  const detail = state?.data ?? null;
  const busy = Boolean(state?.loading);
  const failure = state?.error ?? null;
  /**
   * What a Detail-backed account says before it has been admitted. Introspect
   * is a Live operation, so `pending` is honest here in a way it never is for
   * open-time evidence, and only a failed read warns.
   */
  const unadmitted = (): AccountCoverage => {
    if (busy) return { kind: "pending" };
    if (failure) return { kind: "unavailable", reason: t("pages.detailFailed") };
    // A chip that names the operation it is waiting on can be that operation
    // (ADR-0081). The bar still holds the page's one primary control; this is
    // the same offer, restated where the wait is stated.
    return {
      kind: "onDemand",
      reason: t("pages.introspectToAdmit"),
      admit: onIntrospect && {
        operation: t("pages.introspectOperation"),
        onActivate: onIntrospect,
      },
    };
  };

  const identityRows = parquetPageIdentityRows(page, columnPath, t);
  const layoutRows = parquetPageLayoutRows(page, t, formats);
  const rowRows = parquetPageRowRows(page, t, formats);
  const sections: BoundedPage<ParquetPageLayoutSection> | null = detail
    ? {
        offset: 0,
        limit: detail.layout.sections.length,
        total: detail.layout.sections.length,
        items: detail.layout.sections,
      }
    : null;
  const sectionsCoverage = detail
    ? pageCoverage(sections, {
        kind: "notRetained",
        reason: t("pages.layoutNotRetained"),
      })
    : unadmitted();

  return (
    <AccountGridPage
      className="parquet-page-page"
      identity={(
        <AccountSubjectBar
          icon="page"
          tone="page"
          kind={parquetPageKindLabel(page.kind, t)}
          name={t("pages.pageLabel", { ordinal: page.ordinal })}
          address={t("pages.pageAddress", {
            rowGroup,
            column,
            offset: formats.bytes(page.offset),
          })}
          tags={<ParquetPageKindBadge kind={page.kind} />}
        />
      )}
      // One Introspect fills four accounts at once, so its progress and its
      // failure are page-scoped announcements rather than four repeated ones.
      actions={busy
        ? (
            <span className="loading-label" role="status">
              <Spinner /> {t("introspect.loadingMessage")}
            </span>
          )
        : failure
          ? (
              <span className="loading-label" role="alert">
                <Tag tone="warning">{t("pages.detailFailed")}</Tag>
              </span>
            )
          : undefined}
      boundary={(
        <AccountBoundary
          scope={t("pages.scopePageIntrospect")}
          warnings={[
            ...(failure ? [failure] : []),
            ...(detail?.warnings ?? []),
          ]}
        />
      )}
    >
      {/* A Page is a leaf: it has no members to cross, so its picture states
        * that and asks the Session for nothing. Composed here rather than
        * fetched because "there is no such account" is not a reading a
        * projection can return — the request would name a subject the
        * contract does not have. */}
      <QuickLookCard
        folded={absentPagePicture(rowGroup, column, t)}
        all={null}
        expanded={false}
        onExpand={noQuickLookIntent}
        hoverKey={hoverKey}
        onHover={onHover}
      />

      <AccountCard
        id="parquet-page-identity"
        icon="page"
        tone="page"
        title={t("pages.identity")}
        bodyKind="facts"
        question={t("pages.physicalOrdinalNote")}
        coverage={{ kind: "complete", retained: identityRows.length }}
        provenance="decoderNative"
      >
        <AccountFacts
          label={t("pages.pageLedgerLabel", { ordinal: page.ordinal })}
          rows={identityRows}
        />
      </AccountCard>

      <AccountCard
        id="parquet-page-layout"
        icon="dataFile"
        tone="file"
        title={t("pages.physicalLayout")}
        bodyKind="facts"
        question={t("pages.pageHeaderEvidence")}
        coverage={{ kind: "complete", retained: layoutRows.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("pages.physicalLayout")} rows={layoutRows} />
      </AccountCard>

      <AccountCard
        id="parquet-page-rows"
        icon="results"
        tone="data"
        title={t("pages.rowEvidence")}
        bodyKind="facts"
        question={t("pages.rowEvidenceNote")}
        coverage={{ kind: "complete", retained: rowRows.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("pages.rowEvidence")} rows={rowRows} />
      </AccountCard>

      {/* Preview is the only home of logical rows, so this account states
        * whether this Page can yield them and never shows one. */}
      <AccountCard
        id="parquet-page-preview"
        icon="preview"
        tone="data"
        title={t("pages.inlinePreview")}
        bodyKind="none"
        question={t("preview.pageEvidenceSubtitle")}
        coverage={page.previewAvailable
          ? { kind: "onDemand", reason: t("pages.previewOnDemand") }
          : {
              kind: "notApplicable",
              reason: page.previewUnavailableReason ?? t("pages.previewUnavailable"),
            }}
        provenance="decoderNative"
      />

      <AccountCard
        id="parquet-page-header"
        icon="pageData"
        tone="page"
        title={t("pages.detailHeader")}
        bodyKind="facts"
        question={t("pages.detailHeaderNote")}
        coverage={detail
          ? { kind: "complete", retained: pageHeaderRows(detail, formats, t).length }
          : unadmitted()}
        provenance="decoderNative"
      >
        {detail
          ? (
              <AccountFacts
                label={t("pages.detailLedgerLabel", { ordinal: detail.page })}
                rows={pageHeaderRows(detail, formats, t)}
              />
            )
          : undefined}
      </AccountCard>

      <AccountCard
        id="parquet-page-storage"
        icon="dataFile"
        tone="file"
        title={t("pages.detailStorage")}
        bodyKind="facts"
        question={t("pages.detailStorageNote")}
        coverage={detail
          ? {
              kind: "sample",
              sampledBytes: detail.storage.sampledBytes,
              totalBytes: detail.header.compressedBytes,
              truncated: detail.storage.sampleTruncated,
            }
          : unadmitted()}
        provenance="decoderNative"
      >
        {detail
          ? (
              <AccountFacts
                label={t("pages.detailStorage")}
                rows={parquetPageStorageRows(detail, t, formats)}
              />
            )
          : undefined}
      </AccountCard>

      {/* The stored bytes as written, and the one control that opens them full
        * width. The trigger keeps its id so the child route can return focus
        * to exactly the control the reader left from. */}
      <AccountCard
        id="parquet-page-on-disk"
        wide
        icon="pageData"
        tone="data"
        title={t("pages.detailOnDiskPayload")}
        bodyKind="bytes"
        question={t("pages.detailOnDiskPayloadNote")}
        coverage={detail
          ? {
              kind: "sample",
              sampledBytes: detail.storage.sampledBytes,
              totalBytes: detail.header.compressedBytes,
              truncated: detail.storage.sampleTruncated,
            }
          : unadmitted()}
        provenance="sourceArtifact"
      >
        {/* The retained hex is the sample the header declares, so it renders
          * whenever the Introspect landed; only the way into the full viewer
          * depends on a child route existing. */}
        {detail
          ? (
              <PagePayloadHexEvidence
                detail={detail}
                inspectButtonId={pageStoredBytesTriggerId(pageIdentity)}
                onInspect={onOpenStoredPayload}
              />
            )
          : undefined}
      </AccountCard>

      <AccountCard
        id="parquet-page-payload-layout"
        wide
        icon="page"
        tone="page"
        title={t("pages.detailLayoutTitle")}
        bodyKind="collection"
        question={t("pages.detailLayoutSubtitle")}
        coverage={sectionsCoverage}
        cut={collectionCut(sectionsCoverage, sections)}
        provenance="decoderNative"
      >
        {detail && pageHasRows(sections)
          ? <ParquetPayloadLayoutCollection page={sections} />
          : undefined}
      </AccountCard>
    </AccountGridPage>
  );
}

/**
 * The retained byte sample of one physical Page, re-presented without a read.
 *
 * One bytes card owning its page: the sample is already in hand, so this route
 * performs no I/O and accepts no file offset. It carries no way back either —
 * the breadcrumb and the Outline both hold the Page this payload belongs to,
 * and a third control saying the same thing was the page's own chrome arguing
 * with the shell's.
 */
function ParquetStoredPayloadPage({
  ordinal,
  rowGroup,
  column,
  page,
  read,
  subjectKey,
  detailState,
  onIntrospect,
}: {
  ordinal: number;
  rowGroup: number;
  column: number;
  page?: ParquetPage;
  read: ParquetArenaRead;
  subjectKey: string;
  detailState: InspectionPageDetailState | null;
  /** The Page Introspect that admits this sample, as the chip's own control. */
  onIntrospect?(): void;
}) {
  const { formats, t } = useI18n();
  const detail = page
    ? matchingParquetPageDetailState(detailState, page, subjectKey)?.data ?? null
    : null;
  const identity = (
    <AccountSubjectBar
      icon="dataFile"
      tone="data"
      kind={t("pages.detailStorage")}
      name={t("pages.pageLabel", { ordinal })}
      address={page
        ? t("pages.pageAddress", {
            rowGroup,
            column,
            offset: formats.bytes(page.offset),
          })
        : undefined}
    />
  );

  if (!detail) {
    // A Page the retained window does not hold cannot be introspected, so this
    // absence belongs to the Page arena rather than to an Introspect nobody can
    // invoke — the title says which of the two the reader is looking at.
    const absent = !page;
    return (
      <AccountGridPage
        className="parquet-stored-payload-page"
        identity={identity}
      >
        {/* With the Page retained, nothing failed: the bounded sample is
          * admitted by Page Introspect and this reader has not invoked it. */}
        <AccountCard
          id="parquet-page-stored-payload"
          wide
          icon="dataFile"
          tone="data"
          title={absent
            // Same rule as `ParquetAbsentSubject`: while the Page arena is
            // still reading, the title names the Page rather than declaring it
            // unavailable over a chip that has not settled.
            ? read.kind === "reading"
              ? t("pages.physicalPage")
              : t("pages.missingTitle")
            : t("introspect.bytesUnavailableTitle")}
          bodyKind="none"
          question={absent
            ? absentSubjectQuestion(read, t("route.readingPage"), t("pages.missing"), t)
            : t("introspect.bytesUnavailableMessage")}
          coverage={absent
            ? absenceCoverage(read, {
                kind: "notRetained",
                reason: t("pages.outsideWindow"),
              })
            : {
                kind: "onDemand",
                reason: t("pages.introspectToAdmit"),
                admit: onIntrospect && {
                  operation: t("pages.introspectOperation"),
                  onActivate: onIntrospect,
                },
                // The sample is admitted by the parent Page's Introspect, and
                // this card is the only account here waiting on it — so the
                // operation its chip names is the way to run it (ADR-0081).
              }}
          actions={absent ? retryReadAction(read, t) : undefined}
        />
      </AccountGridPage>
    );
  }

  return (
    <AccountGridPage
      className="parquet-stored-payload-page"
      identity={identity}
    >
      <AccountCard
        id="parquet-page-stored-payload"
        wide
        icon="dataFile"
        tone="data"
        title={t("pages.detailOnDiskPayload")}
        bodyKind="bytes"
        question={t("pages.detailOnDiskPayloadNote")}
        coverage={{
          kind: "sample",
          sampledBytes: detail.storage.sampledBytes,
          totalBytes: detail.header.compressedBytes,
          truncated: detail.storage.sampleTruncated,
        }}
        provenance="sourceArtifact"
      >
        <ByteSampleView evidence={storedByteSample(detail, t)} />
      </AccountCard>
    </AccountGridPage>
  );
}

/**
 * What an addressed Row Group, Column Chunk, or physical Page the retained
 * window does not hold reads as.
 *
 * The three arena states are three different absences and the grammar names
 * them differently: a read still moving is `pending`, a read that failed is a
 * warning carrying the reason the source gave, and a settled window that simply
 * does not reach this ordinal is a bound the Session did not cross — the system
 * working, so it reads neutral.
 */
function absenceCoverage(
  read: ParquetArenaRead,
  settled: AccountCoverage,
): AccountCoverage {
  switch (read.kind) {
    case "reading":
      return { kind: "pending" };
    case "failed":
      return { kind: "unavailable", reason: read.error };
    case "settled":
      return settled;
  }
}

/** The reader question that goes with each of those three absences. */
function absentSubjectQuestion(
  read: ParquetArenaRead,
  reading: string,
  settled: string,
  t: Translate,
): string {
  switch (read.kind) {
    case "reading":
      return reading;
    case "failed":
      return t("route.structureReadFailed");
    case "settled":
      return settled;
  }
}

/**
 * A bounded window's coverage, with the arena's read state deciding what an
 * absent or empty one means.
 *
 * `pageCoverage` answers `pending` for a window it was never handed, which is
 * true only while a read is in flight; a failed read and a settled window that
 * retained nothing leave exactly the same hole. Reading either of those as
 * "still reading" is the lie this wrapper exists to stop.
 */
function collectionCoverage(
  page: BoundedPage<unknown> | null,
  read: ParquetArenaRead,
  settled: AccountCoverage,
): AccountCoverage {
  const absence = absenceCoverage(read, settled);
  return page ? pageCoverage(page, absence) : absence;
}

/**
 * The way to ask again, on the card whose account the failure emptied.
 *
 * A failed structural read is the one absence a reader can act on from here,
 * and the coverage chip already carries the reason the source gave — so this is
 * the control, not a second copy of the message. Every other read state offers
 * nothing, because there is nothing to retry.
 */
function retryReadAction(read: ParquetArenaRead, t: Translate) {
  if (read.kind !== "failed") return undefined;
  return (
    <AccountAction
      kind="retry"
      label={t("route.retryStructureRead")}
      onInvoke={read.retry}
    />
  );
}

/**
 * A Route addressing a level the Session does not hold, as one page.
 *
 * It carries no provenance chip: the card renders no body and reports no
 * reading, and naming an origin for an absence would credit a decoder with
 * evidence it never gave.
 */
function ParquetAbsentSubject({
  className,
  cardId,
  icon,
  tone,
  identity,
  read,
  subject,
  absentTitle,
  outsideWindow,
  readingQuestion,
  settledQuestion,
}: {
  className: string;
  cardId: string;
  icon: "rowGroup" | "columnChunk" | "page";
  tone: "row-group" | "column" | "page";
  identity: ReactNode;
  read: ParquetArenaRead;
  /** What this level is called, for a read that has not answered yet. */
  subject: string;
  /** What it is called once the read settled without it. */
  absentTitle: string;
  /** Why a settled window does not reach this ordinal. */
  outsideWindow: string;
  readingQuestion: string;
  settledQuestion: string;
}) {
  const { t } = useI18n();
  return (
    <AccountGridPage className={className} identity={identity}>
      <AccountCard
        id={cardId}
        wide
        icon={icon}
        tone={tone}
        // A title may not settle a question the coverage chip beside it is
        // still asking. "Column Chunk unavailable" over a chip reading
        // "reading…" states an outcome the read has not reached, so a read in
        // flight gets the level's own name and the chip carries the state
        // alone.
        title={read.kind === "reading" ? subject : absentTitle}
        bodyKind="none"
        question={absentSubjectQuestion(read, readingQuestion, settledQuestion, t)}
        coverage={absenceCoverage(read, {
          kind: "notRetained",
          reason: outsideWindow,
        })}
        actions={retryReadAction(read, t)}
      />
    </AccountGridPage>
  );
}

function ParquetColumnChunkCollection({
  page,
  rowGroup,
  onSelect,
  onPageChange,
  scrollTop,
  onScrollTopChange,
}: {
  page: BoundedPage<ColumnChunk> | null;
  rowGroup: number;
  onSelect?(chunk: ColumnChunk): void;
  onPageChange?(offset: number): void | Promise<void>;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
}) {
  const { formats, t } = useI18n();
  const measured = evidenceColumns(formats);
  const columns: VirtualColumn<ColumnChunk>[] = [
    { key: "ordinal", label: t("columns.ordinal"), width: 84, minWidth: 70, maxWidth: 120, align: "end", tone: "column-chunk", sortValue: (chunk) => chunk.ordinal, render: (chunk) => <code>#{chunk.ordinal}</code> },
    { key: "path", label: t("columns.path"), width: 220, minWidth: 150, maxWidth: 460, grow: 2, sortValue: (chunk) => chunk.path, render: (chunk) => onSelect ? <DrillLink aria-label={t("columns.open", { path: chunk.path })} onClick={() => onSelect(chunk)}><span className="field-symbol">F</span><span>{chunk.path}</span></DrillLink> : <><span className="field-symbol">F</span><span>{chunk.path}</span></> },
    { key: "type", label: t("columns.physicalLogical"), width: 220, minWidth: 150, maxWidth: 420, grow: 1, sortValue: (chunk) => chunk.physicalType, render: (chunk) => <StorageTypePair physical={chunk.physicalType} physicalFamily={chunk.physicalTypeFamily} logical={chunk.logicalType} logicalFamily={chunk.logicalTypeFamily} scrollable /> },
    measured.number({ key: "values", label: t("columns.values"), width: 116, minWidth: 90, maxWidth: 180, value: (chunk) => chunk.values }),
    { key: "codec", label: t("columns.codec"), width: 130, minWidth: 100, maxWidth: 200, sortValue: (chunk) => chunk.codec, render: (chunk) => <StorageCodecTag codec={chunk.codec} /> },
    measured.bytes({ key: "compressed", label: t("columns.compressed"), width: 118, minWidth: 94, maxWidth: 180, value: (chunk) => chunk.compressedBytes }),
    { key: "ratio", label: t("columns.ratio"), width: 84, minWidth: 68, maxWidth: 130, align: "end", sortValue: (chunk) => compressionRatio(chunk.uncompressedBytes, chunk.compressedBytes), render: (chunk) => <CompressionRatioIndicator ratio={compressionRatio(chunk.uncompressedBytes, chunk.compressedBytes)} value={formats.ratio(chunk.uncompressedBytes, chunk.compressedBytes)} /> },
    { key: "range", label: t("columns.minMax"), width: 200, minWidth: 140, maxWidth: 400, grow: 1, sortValue: (chunk) => chunk.min, render: (chunk) => <ColumnChunkRange chunk={chunk} /> },
    { key: "index", label: t("columns.index"), width: 118, minWidth: 96, maxWidth: 180, sortValue: (chunk) => chunk.columnIndex, render: (chunk) => <AvailabilityReading value={chunk.columnIndex} /> },
    measured.bytes({ key: "data-offset", label: t("columns.dataOffset"), width: 128, minWidth: 96, maxWidth: 190, value: (chunk) => chunk.dataOffset }),
  ];
  return (
    <AccountCollection
      ariaLabel={t("columns.ariaLabel", { rowGroup })}
      page={page}
      columns={columns}
      rowKey={(chunk) => `${chunk.rowGroup}-${chunk.ordinal}`}
      emptyLabel={t("columns.empty")}
      onPageChange={onPageChange}
      scrollTop={scrollTop}
      onScrollTopChange={onScrollTopChange}
    />
  );
}

function ParquetPageCollection({
  page,
  rowGroup,
  column,
  onSelect,
  onPageChange,
  scrollTop,
  onScrollTopChange,
}: {
  page: BoundedPage<ParquetPage> | null;
  rowGroup: number;
  column: number;
  onSelect?(item: ParquetPage): void;
  onPageChange?(offset: number): void | Promise<void>;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
}) {
  const { formats, t } = useI18n();
  const measured = evidenceColumns(formats);
  const columns: VirtualColumn<ParquetPage>[] = [
    { key: "ordinal", label: t("pages.physicalPage"), width: 118, minWidth: 96, maxWidth: 180, tone: "page", sortValue: (item) => item.ordinal, render: (item) => onSelect ? <DrillLink aria-label={t("pages.openPage", { ordinal: item.ordinal })} onClick={() => onSelect(item)}><code>#{item.ordinal}</code></DrillLink> : <code>#{item.ordinal}</code> },
    { key: "kind", label: t("pages.kind"), width: 150, minWidth: 112, maxWidth: 220, grow: 1, sortValue: (item) => item.kind, render: (item) => <ParquetPageKindBadge kind={item.kind} /> },
    measured.number({ key: "dataOrdinal", label: t("pages.dataPageOrdinal"), width: 112, minWidth: 96, maxWidth: 180, value: (item) => item.dataPageOrdinal }),
    { key: "encoding", label: t("pages.encoding"), width: 132, minWidth: 100, maxWidth: 220, sortValue: (item) => item.encoding, render: (item) => item.encoding ? <StorageEncodingTag encoding={item.encoding} /> : "—" },
    { key: "rowRange", label: t("pages.logicalRows"), width: 160, minWidth: 124, maxWidth: 280, grow: 2, sortValue: (item) => item.firstRowIndex, render: (item) => <PageRowRange page={item} /> },
    measured.number({ key: "values", label: t("pages.values"), width: 96, minWidth: 76, maxWidth: 160, value: (item) => item.numValues }),
    measured.bytes({ key: "compressed", label: t("pages.compressedBytes"), width: 116, minWidth: 94, maxWidth: 180, value: (item) => item.compressedBytes }),
    measured.bytes({ key: "uncompressed", label: t("pages.uncompressedBytes"), width: 124, minWidth: 100, maxWidth: 190, value: (item) => item.uncompressedBytes }),
    measured.bytes({ key: "header", label: t("pages.headerBytes"), width: 104, minWidth: 84, maxWidth: 170, value: (item) => item.headerBytes }),
    measured.bytes({ key: "offset", label: t("pages.fileOffset"), width: 118, minWidth: 92, maxWidth: 180, value: (item) => item.offset }),
  ];
  return (
    <AccountCollection
      ariaLabel={t("pages.ariaLabel", { rowGroup, column })}
      page={page}
      columns={columns}
      rowKey={(item) => `${item.rowGroup}-${item.column}-${item.ordinal}`}
      onSelect={onSelect}
      emptyLabel={t("pages.empty")}
      onPageChange={onPageChange}
      scrollTop={scrollTop}
      onScrollTopChange={onScrollTopChange}
    />
  );
}

function ParquetPayloadLayoutCollection({
  page,
}: {
  page: BoundedPage<ParquetPageLayoutSection> | null;
}) {
  const { formats, t } = useI18n();
  return (
    <AccountCollection
      ariaLabel={t("pages.detailLayoutAria")}
      page={page}
      columns={pagePayloadLayoutColumns(formats, t)}
      rowKey={(section) => `${section.kind}-${section.decompressedOffset}`}
      emptyLabel={t("pages.detailLayoutEmpty")}
    />
  );
}

interface FlatSchemaField {
  field: SchemaField;
  depth: number;
  path: string;
  parentId: string | null;
  hasChildren: boolean;
}

/**
 * The schema disclosure tree, inside the one card that IS the schema page.
 *
 * The tree keeps its own keyboard contract — a disclosure button per group with
 * its expanded state, a drill on every field name, and the table's sibling sort
 * that keeps each visible subtree contiguous — and takes its height from the
 * card rather than from a route-level oracle.
 */
function SchemaFieldTree({
  rows,
  expanded,
  onToggleField,
  onOpenField,
  scrollTop,
  onScrollTopChange,
}: {
  rows: FlatSchemaField[];
  expanded: Set<string>;
  onToggleField(fieldId: string): void;
  onOpenField?(fieldId: string): void;
  scrollTop?: number;
  onScrollTopChange?(value: number): void;
}) {
  const { t } = useI18n();
  const focused = useAccountCardOwnsPage();
  const height: ViewportHeight = focused
    ? "fill"
    : GRID_CELL_ROWS * accountRowHeight();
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
                onToggleField(item.field.id);
              }}
            >
              <WorkbenchIcon
                name={expanded.has(item.field.id) ? "chevronDown" : "chevron"}
              />
            </button>
          ) : <span className="disclosure is-leaf">·</span>}
          {onOpenField ? (
            <DrillLink
              className="schema-field__open"
              aria-label={t("schema.openField", { path: item.path })}
              onClick={() => onOpenField(item.field.id)}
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
    { key: "logical", label: t("schema.logicalType"), width: "240px", minWidth: 150, maxWidth: 420, grow: 1, sortValue: (item) => item.field.logicalType, render: (item) => <StorageTypeTag value={item.field.logicalType} family={item.field.logicalTypeFamily} layer="logical" /> },
    { key: "physical", label: t("schema.physicalType"), width: "190px", minWidth: 130, maxWidth: 280, sortValue: (item) => item.field.physicalType, render: (item) => <StorageTypeTag value={item.field.physicalType} family={item.field.physicalTypeFamily} layer="physical" /> },
    { key: "repetition", label: t("schema.repetition"), width: "136px", minWidth: 116, maxWidth: 190, sortValue: (item) => item.field.repetition, render: (item) => <ParquetRepetitionBadge value={item.field.repetition} /> },
    { key: "id", label: t("schema.fieldId"), width: "80px", minWidth: 64, maxWidth: 120, align: "end", sortValue: (item) => item.field.fieldId, render: (item) => item.field.fieldId ?? "—" },
  ];

  return (
    <VirtualTable
      ariaLabel={t("schema.ariaLabel")}
      columns={columns}
      rows={rows}
      rowKey={(item) => item.field.id}
      hierarchicalSort={{ parentKey: (item) => item.parentId }}
      onSelect={onOpenField ? (item) => onOpenField(item.field.id) : undefined}
      scrollTop={scrollTop}
      onScrollTopChange={onScrollTopChange}
      height={height}
      rowHeight={30}
    />
  );
}

function ColumnChunkRange({ chunk }: { chunk: ColumnChunk }) {
  const label = `${chunk.min} … ${chunk.max}`;
  return <span title={label}>{label}</span>;
}

/**
 * One auxiliary structure's availability inside a table cell.
 *
 * `NotPresent` says the writer wrote no such structure, so it reads as an
 * absent value rather than as a missing read.
 */
function AvailabilityReading({ value }: { value: ColumnChunk["columnIndex"] }) {
  const { t } = useI18n();
  if (value === "NotPresent") {
    return <span className="muted">{t("availability.notPresent")}</span>;
  }
  if (value === "Loaded") {
    return <Tag tone="positive">{t("availability.loaded")}</Tag>;
  }
  return <span>{t("availability.notLoaded")}</span>;
}

/**
 * The retained Row Group window as a bounded page.
 *
 * The Parquet Session keeps the window as four sibling fields rather than as a
 * `BoundedPage`; folding them together here is what lets the card state its
 * coverage with the same function every other format's collection uses.
 */
function rowGroupWindow(data: ParquetInspectorData): BoundedPage<RowGroup> | null {
  // Without an Overview this arena has not been read at all, and an empty
  // window would state a file that declares no Row Groups.
  const retained = data.rowGroups.length > 0 || data.rowGroupTotal > 0;
  if (!retained && !data.overview) return null;
  return {
    offset: data.rowGroupOffset,
    limit: data.rowGroupLimit,
    total: data.rowGroupTotal,
    items: data.rowGroups,
  };
}

function schemaFieldRows(
  field: SchemaField,
  path: string,
  t: Translate,
): EvidenceRow[] {
  return [
    { term: t("schema.fieldPath"), rank: "lead", value: { kind: "code", value: path } },
    {
      term: t("schema.logicalType"),
      value: {
        kind: "rendered",
        label: field.logicalType,
        content: <StorageTypeTag value={field.logicalType} family={field.logicalTypeFamily} layer="logical" />,
      },
    },
    {
      term: t("schema.physicalType"),
      value: {
        kind: "rendered",
        label: field.physicalType,
        content: <StorageTypeTag value={field.physicalType} family={field.physicalTypeFamily} layer="physical" />,
      },
    },
    // Repetition is a declared property of the field, not a judgement about it.
    { term: t("schema.repetition"), value: { kind: "rendered", label: field.repetition, content: <ParquetRepetitionBadge value={field.repetition} /> } },
    {
      term: t("schema.fieldId"),
      rank: "trace",
      value: field.fieldId === undefined
        ? { kind: "missing", label: t("schema.fieldIdNotReported") }
        : { kind: "code", value: String(field.fieldId) },
    },
  ];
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

/** Every node the footer declared, including the ones a collapsed group hides. */
function countSchemaNodes(fields: readonly SchemaField[]): number {
  return fields.reduce(
    (total, field) => total + 1 + countSchemaNodes(field.children ?? []),
    0,
  );
}
