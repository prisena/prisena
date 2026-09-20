import type { ReactNode } from "react";
import { useI18n } from "../../i18n";
import { BUILD_QUERY } from "../../buildSelection";
import type {
  BoundedPage,
  HudiArenaRoot,
  HudiInspectorActions,
  HudiInspectorData,
  HudiPageItem,
  HudiPageRequest,
  HudiResourceAccount,
  HudiTableOverview,
  HudiTableRoute,
  InspectionRoute,
} from "../../types";
import { evidenceWindowRows } from "../../evidenceWindow";
import { AccountAction } from "../primitives/AccountAction";
import { AccountCard } from "../primitives/AccountCard";
import {
  AccountBoundary,
  AccountGridPage,
  AccountSubjectBar,
} from "../primitives/AccountGridPage";
import { AccountFacts } from "../primitives/StructureLedger";
import { DrillLink } from "../primitives/DrillLink";
import { RetainedValueCard } from "../primitives/RetainedValueCard";
import { Spinner } from "../primitives/Spinner";
import { TargetHeader } from "../primitives/TargetHeader";
import type { AccountClaim, AccountCoverage } from "../primitives/accountEvidence";
import type { EvidenceRow, EvidenceValue } from "../primitives/structureEvidence";
import { Tag } from "../primitives/Tag";
import {
  AccountCollection,
  collectionCut,
  pageCoverage,
  pageHasRows,
} from "../table/AccountCollection";
import {
  accountLedgerColumns,
  numericReading,
  type AccountRow,
} from "../table/AccountLedger";
import type { VirtualColumn } from "../table/VirtualTable";
import { hudiDestinationForPage, hudiPageKindForRoute } from "./hudiInformationArchitecture";

/**
 * The Hudi table's own pages under the Account Grid (ADR-0075).
 *
 * Hudi's committed state is one completed Timeline Instant and the File Slices
 * live at it, and these pages state it in those nouns. The card grammar, the
 * ledger's derived columns and the retained-value viewer are shared mechanics;
 * a File Slice is not a Paimon bucket and never becomes one by being reachable
 * through the same frame (ADR-0082).
 */

type Translate = ReturnType<typeof useI18n>["t"];
type Formats = ReturnType<typeof useI18n>["formats"];

/** The stable destinations a claim or a landing row can open. */
export type HudiOverviewDestination =
  | "boundInstant"
  | "contract"
  | "timeline"
  | "instantMetadata"
  | "partitions"
  | "fileGroups"
  | "fileSlices"
  | "artifacts"
  | "logBlocks"
  | "activeBaseFiles"
  | "operations"
  | "capabilities"
  | "providerInventory"
  | "resourceAccount"
  | "rawValues";

/** The window every listing opens with, so no call site invents a bound. */
function listingRequest(kind: HudiPageRequest["kind"]): HudiPageRequest {
  return { kind, parentRef: null, offset: 0, limit: evidenceWindowRows() };
}

function destinationRoute(destination: HudiOverviewDestination): HudiTableRoute {
  switch (destination) {
    case "boundInstant": return { page: "bound-instant" };
    case "contract": return { page: "table-contract" };
    case "operations": return { page: "operations" };
    case "capabilities": return { page: "capabilities" };
    case "providerInventory": return { page: "provider-inventory" };
    case "resourceAccount": return { page: "resource-account" };
    case "timeline": return { page: "timeline", request: listingRequest("timelineOccurrences") };
    case "instantMetadata":
      return { page: "instant-metadata", request: listingRequest("instantMetadata") };
    case "partitions": return { page: "partitions", request: listingRequest("partitions") };
    case "fileGroups": return { page: "file-groups", request: listingRequest("fileGroups") };
    case "fileSlices": return { page: "file-slices", request: listingRequest("fileSlices") };
    case "artifacts": return { page: "artifacts", request: listingRequest("artifacts") };
    case "logBlocks": return { page: "log-blocks", request: listingRequest("logBlocks") };
    case "activeBaseFiles":
      return { page: "active-base-files", request: listingRequest("activeBaseFiles") };
    case "rawValues": return { page: "raw-values", request: listingRequest("rawValues") };
  }
}

/**
 * What the bound Instant declares, as the wholes its listings are parts of.
 *
 * Drawn from the arena's own remeasured resource vector, which is the only
 * count that does not change with the reader's position in a listing.
 */
export function hudiTableClaims({
  root,
  formats,
  t,
  destination = () => undefined,
}: {
  root: HudiArenaRoot;
  formats: Formats;
  t: Translate;
  destination?(value: HudiOverviewDestination): (() => void) | undefined;
}): AccountClaim[] {
  const numeric = root.resourceAccount.numeric;
  const claim = (
    id: string,
    icon: AccountClaim["icon"],
    tone: AccountClaim["tone"],
    label: string,
    value: number,
    detail: string,
    target: HudiOverviewDestination,
    section: string,
  ): AccountClaim => {
    const onActivate = destination(target);
    return {
      id,
      icon,
      tone,
      label,
      value: formats.compact(value),
      of: detail,
      action: onActivate && {
        label: t("hudi.openAccountSection", { section }),
        onActivate,
      },
    };
  };
  return [
    claim(
      "file-slices",
      "dataFile",
      "data-file",
      t("hudi.fileSlicesClaim"),
      numeric.fileSlices,
      t("hudi.fileSlicesDetail", { count: formats.number(numeric.fileSlices) }),
      "fileSlices",
      t("hudi.fileSlicesTitle"),
    ),
    claim(
      "active-base-files",
      "dataFile",
      "data",
      t("hudi.activeBaseFilesClaim"),
      numeric.activeBaseFiles,
      t("hudi.activeBaseFilesDetail", { count: formats.number(numeric.activeBaseFiles) }),
      "activeBaseFiles",
      t("hudi.activeBaseFilesTitle"),
    ),
    claim(
      "timeline",
      "snapshot",
      "snapshot",
      t("hudi.timelineClaim"),
      numeric.timelineOccurrences,
      t("hudi.timelineDetail", { count: formats.number(numeric.timelineOccurrences) }),
      "timeline",
      t("hudi.timelineTitle"),
    ),
    claim(
      "log-blocks",
      "manifest",
      "manifest",
      t("hudi.logBlocksClaim"),
      numeric.logBlocks,
      t("hudi.logBlocksDetail", { count: formats.number(numeric.logBlocks) }),
      "logBlocks",
      t("hudi.logBlocksTitle"),
    ),
  ];
}

/**
 * One member base file's own declared size, as the whole its physical listings
 * are parts of.
 *
 * A row group inside a Hudi base file is measured by that file's declared
 * bytes — not by the Instant's File Slice count, which is not a whole any row
 * group is part of. Hudi's arena declares no per-file record count, so this
 * band states one reading rather than inventing a second.
 */
export function hudiMemberClaims({
  item,
  formats,
  t,
}: {
  item: HudiPageItem | null;
  formats: Formats;
  t: Translate;
}): AccountClaim[] | undefined {
  if (item?.kind !== "activeBaseFile") return undefined;
  return [{
    id: "hudi-member-bytes",
    icon: "dataFile",
    tone: "file",
    label: t("hudi.bytes"),
    value: bytesDisplay(item.bytes, formats),
    of: t("hudi.memberBytesDetail"),
  }];
}

/**
 * What the Instant is and what each of its sections holds, as two sets of typed
 * destinations. One projection, so no two pages name the same account twice.
 */
export function projectHudiRevisionDirectory(
  root: HudiArenaRoot,
  drill: (destination: HudiOverviewDestination) => (() => void) | undefined,
  t: Translate,
  formats: Formats,
): { metadataLineage: EvidenceRow[]; currentState: EvidenceRow[] } {
  const sectionCount = (kind: HudiPageRequest["kind"]): string | null => (
    root.sections.find((section) => section.kind === kind)?.count ?? null
  );
  const row = (
    term: string,
    reading: string,
    destination: HudiOverviewDestination,
  ): EvidenceRow => {
    const onActivate = drill(destination);
    if (!onActivate) return { term, value: { kind: "text", value: reading } };
    return {
      term,
      value: {
        kind: "rendered",
        label: reading,
        content: (
          <DrillLink
            aria-label={t("hudi.openAccountSection", { section: term })}
            onClick={onActivate}
          >
            <span>{reading}</span>
          </DrillLink>
        ),
      },
    };
  };
  return {
    metadataLineage: [
      row(t("hudi.boundInstantTitle"), root.boundInstant.requestedTime, "boundInstant"),
      row(
        t("hudi.timelineTitle"),
        decimalDisplay(sectionCount("timelineOccurrences"), formats),
        "timeline",
      ),
      row(
        t("hudi.instantMetadataTitle"),
        decimalDisplay(sectionCount("instantMetadata"), formats),
        "instantMetadata",
      ),
      row(t("hudi.contractTitle"), root.tableContract.tableType, "contract"),
    ],
    currentState: [
      row(
        t("hudi.partitionsTitle"),
        decimalDisplay(sectionCount("partitions"), formats),
        "partitions",
      ),
      row(
        t("hudi.fileGroupsTitle"),
        decimalDisplay(sectionCount("fileGroups"), formats),
        "fileGroups",
      ),
      row(
        t("hudi.fileSlicesTitle"),
        decimalDisplay(sectionCount("fileSlices"), formats),
        "fileSlices",
      ),
      row(
        t("hudi.activeBaseFilesTitle"),
        decimalDisplay(sectionCount("activeBaseFiles"), formats),
        "activeBaseFiles",
      ),
    ],
  };
}

export function HudiOverviewPage({
  data,
  picture,
  onNavigate,
}: {
  data: HudiInspectorData;
  /**
   * This page's Quick Look picture, already built by the Route host (ADR-0087).
   *
   * The Overview is the only Hudi page that draws one: every other page of the
   * table is a reading of the same Instant and states its own, and a second
   * matrix of the same account would be a second answer to one question. The
   * Route warms the account for those pages all the same, so a reader who walks
   * back to the Overview finds the picture already there.
   */
  picture?: ReactNode;
  onNavigate(route: InspectionRoute): void;
}) {
  const { formats, t } = useI18n();
  const overview = data.overview;
  if (!overview) {
    return <HudiPendingPage title={t("hudi.overviewTitle")} error={data.revisionRootError} />;
  }
  const drill = (destination: HudiOverviewDestination) => () => onNavigate({
    root: "file",
    file: { kind: "hudiTable", page: destinationRoute(destination) },
  });
  const directory = projectHudiRevisionDirectory(overview, drill, t, formats);
  const binding = boundInstantRows(overview, t);

  return (
    <AccountGridPage
      className="hudi-overview-page"
      // Readiness, not Query: an arena whose independent remeasurement
      // disagrees with what it retained is the one open-time finding this band
      // exists for. Query availability closes the page below.
      identity={(
        <TargetHeader
          overview={overview}
          status={overview.resourceAccount.agrees
            ? undefined
            : { tone: "warning", label: t("hudi.remeasurementDisagrees") }}
        />
      )}
      claims={hudiTableClaims({ root: overview, formats, t, destination: drill })}
      boundary={<HudiBoundary root={overview} t={t} />}
    >
      {picture}
      <AccountCard
        id="hudi-bound-instant"
        icon="snapshot"
        tone="snapshot"
        title={t("hudi.boundInstantTitle")}
        bodyKind="facts"
        question={t("hudi.boundInstantSubtitle")}
        coverage={{ kind: "complete", retained: binding.length }}
        provenance="sourceArtifact"
        drill={{
          label: t("hudi.openAccountSection", { section: t("hudi.boundInstantTitle") }),
          onActivate: drill("boundInstant"),
        }}
      >
        <AccountFacts label={t("hudi.boundInstantTitle")} rows={binding} />
      </AccountCard>

      {/* Landing cards. ADR-0073 keeps section provenance on the evidence page
        * each destination opens, so these two state how many accounts there are
        * to reach and claim nothing about who established them. */}
      <AccountCard
        id="hudi-metadata-lineage"
        icon="snapshot"
        tone="snapshot"
        title={t("hudi.metadataLineageTitle")}
        bodyKind="facts"
        question={t("hudi.metadataLineageSubtitle")}
        coverage={{ kind: "complete", retained: directory.metadataLineage.length }}
      >
        <AccountFacts label={t("hudi.metadataLineageTitle")} rows={directory.metadataLineage} />
      </AccountCard>

      <AccountCard
        id="hudi-current-state"
        icon="dataFile"
        tone="data"
        title={t("hudi.currentStateTitle")}
        bodyKind="facts"
        question={t("hudi.currentStateSubtitle")}
        coverage={{ kind: "complete", retained: directory.currentState.length }}
      >
        <AccountFacts label={t("hudi.currentStateTitle")} rows={directory.currentState} />
      </AccountCard>

      {/* The key contract is what makes two writes the same record, which is the
        * one conclusion every listing below the Overview depends on. */}
      <AccountCard
        id="hudi-contract"
        icon="schema"
        tone="schema"
        title={t("hudi.contractTitle")}
        bodyKind="facts"
        question={t("hudi.contractSubtitle")}
        coverage={{ kind: "complete", retained: 6 }}
        provenance="sourceArtifact"
        drill={{
          label: t("hudi.openAccountSection", { section: t("hudi.contractTitle") }),
          onActivate: drill("contract"),
        }}
      >
        <AccountFacts label={t("hudi.contractTitle")} rows={contractRows(overview, t)} />
      </AccountCard>
    </AccountGridPage>
  );
}

export function HudiRoutePage({
  data,
  actions,
  route,
  onNavigate,
}: {
  data: HudiInspectorData;
  actions: HudiInspectorActions;
  route: HudiTableRoute;
  onNavigate(route: InspectionRoute): void;
}) {
  const { formats, t } = useI18n();
  if (route.page === "overview") return <HudiOverviewPage data={data} onNavigate={onNavigate} />;
  const root = data.revisionRoot ?? data.overview;
  const kind = hudiPageKindForRoute(route);
  if (!kind) return <HudiConclusionPage data={data} route={route} />;
  const request = "request" in route && route.request
    ? route.request
    : listingRequest(kind);
  const page = data.currentPageRequest && sameRequest(request, data.currentPageRequest)
    ? data.currentPage
    : null;
  const pending = data.currentPagePending !== null;
  const title = hudiRouteTitle(route, t);
  const emblem = routeEmblem(route);
  const projected: BoundedPage<HudiPageItem> | null = page
    ? {
        offset: safeDecimal(page.offset) ?? 0,
        limit: request.limit,
        total: safeDecimal(page.total) ?? page.items.length,
        items: page.items,
      }
    : null;
  const coverage = pageCoverage(
    projected,
    data.currentPageError
      ? { kind: "notRetained", reason: data.currentPageError }
      : pending
        ? { kind: "pending" }
        : { kind: "notApplicable", reason: t("hudi.collectionEmpty") },
  );
  const rows = projected
    ? hudiAccountRows(projected.items, request, { t, formats, onNavigate })
    : [];
  const rowPage: BoundedPage<AccountRow> | null = projected
    ? { ...projected, items: rows }
    : null;
  const selected = projected?.items.find(
    (item) => itemReference(item) === selectedReference(route),
  ) ?? null;
  const addressesMissingRow = selectedReference(route) !== null && selected === null;
  const activeRawReference = data.retainedRaw?.valueRef ?? null;
  const activeRawRow = rows.find((row) => row.rawReference === activeRawReference) ?? null;

  return (
    <AccountGridPage
      className={`hudi-account-page is-${route.page}`}
      identity={(
        <AccountSubjectBar
          icon={emblem.icon}
          tone={emblem.tone}
          kind={t("hudi.boundInstantKind")}
          name={selected ? itemEvidence(selected, t) : title}
          address={selected ? itemReference(selected) : root?.boundInstant.requestedTime}
        />
      )}
      claims={root ? hudiTableClaims({ root, formats, t }) : undefined}
      boundary={root
        ? (
            <HudiBoundary
              root={root}
              t={t}
              error={data.currentPageError
                ?? (addressesMissingRow ? t("hudi.addressedOutsideWindow") : null)}
            />
          )
        : undefined}
    >
      {selected && (
        <AccountCard
          id="hudi-selected"
          icon={emblem.icon}
          tone={emblem.tone}
          className="is-wide"
          title={itemEvidence(selected, t)}
          bodyKind="facts"
          coverage={{ kind: "complete", retained: 1 }}
          provenance="decoderNative"
        >
          <AccountFacts
            label={itemEvidence(selected, t)}
            rows={itemFacts(selected, t, formats)}
          />
        </AccountCard>
      )}

      <AccountCard
        id={`hudi-${route.page}-collection`}
        wide={!selected}
        className={selected ? "is-wide" : undefined}
        icon={emblem.icon}
        tone={emblem.tone}
        title={title}
        bodyKind="collection"
        question={t("hudi.accountQuestion")}
        coverage={coverage}
        cut={collectionCut(coverage, rowPage)}
        provenance="decoderNative"
        actions={pending
          ? (
              <span className="loading-label" role="status" aria-busy="true">
                <Spinner /> {t("hudi.accountPageReplacing")}
              </span>
            )
          : data.currentPageError
            ? <span className="visually-hidden" role="alert">{data.currentPageError}</span>
            : undefined}
      >
        {pageHasRows(rowPage)
          ? (
              <AccountCollection
                ariaLabel={title}
                page={rowPage}
                columns={accountLedgerColumns(rows, {
                  copy: {
                    evidence: t("hudi.ledgerEvidence"),
                    provenance: t("hudi.ledgerProvenance"),
                    actions: t("hudi.ledgerActions"),
                    openEvidence: (evidence) => t("hudi.openLedgerEvidence", { evidence }),
                    notReported: t("inspector.notReported"),
                    rawValue: {
                      label: t("hudi.rawValueAction"),
                      title: (evidence) => t("hudi.openRawValue", { evidence }),
                    },
                  },
                  formats,
                  disabled: pending,
                  activeRawReference,
                  onOpenRawValue: (valueRef) => void actions.loadRetainedRaw({
                    valueRef,
                    offset: 0,
                    length: RETAINED_RAW_WINDOW_BYTES,
                  }),
                })}
                rowKey={(row) => row.key}
                emptyLabel={t("hudi.noEvidence")}
                busy={pending}
                onPageChange={(offset) => void actions.loadRevisionPage({ ...request, offset })}
              />
            )
          : undefined}
      </AccountCard>

      <HudiRetainedRawView
        data={data}
        actions={actions}
        expectedReference={route.page === "raw-value"
          ? route.valueRef
          : activeRawRow?.rawReference ?? null}
        evidenceLabel={activeRawRow?.evidence}
      />
    </AccountGridPage>
  );
}

export function HudiActiveBaseFilePage({
  data,
  route,
  onNavigate,
  onOpenMember,
  children,
}: {
  data: HudiInspectorData;
  route: Extract<HudiTableRoute, { page: "active-base-file" }>;
  onNavigate?(route: InspectionRoute): void;
  onOpenMember?(): void;
  children?: ReactNode;
}) {
  const { formats, t } = useI18n();
  const root = data.revisionRoot ?? data.overview;
  const item = data.currentPage?.items.find((candidate) => (
    candidate.kind === "activeBaseFile" && candidate.fileRef === route.fileRef
  )) ?? null;
  return (
    <AccountGridPage
      className="hudi-active-base-file-page"
      identity={(
        <AccountSubjectBar
          icon="dataFile"
          tone="data-file"
          kind={t("hudi.activeParquetBaseFileKind")}
          name={route.fileName ?? route.fileRef}
          address={route.fileRef}
        />
      )}
      actions={(
        <>
          {onOpenMember && (
            <AccountAction
              kind="openTab"
              label={t("hudi.openMemberAsTarget")}
              onInvoke={onOpenMember}
            />
          )}
          {onNavigate && (
            <AccountAction
              kind="reveal"
              label={t("hudi.inspectBaseFile")}
              onInvoke={() => onNavigate({
                root: "file",
                file: {
                  kind: "hudiTable",
                  page: { ...route, within: { page: "row-groups" } },
                },
              })}
            />
          )}
        </>
      )}
      claims={hudiMemberClaims({ item, formats, t })}
    >
      <AccountCard
        id="hudi-active-base-file"
        icon="dataFile"
        tone="data"
        wide
        title={t("hudi.activeBaseFileTitle")}
        bodyKind="facts"
        coverage={item
          ? { kind: "complete", retained: 1 }
          : { kind: "notRetained", reason: t("hudi.baseFileOutsideWindow") }}
        provenance="decoderNative"
      >
        {item ? (
          <AccountFacts
            label={t("hudi.activeBaseFileTitle")}
            rows={itemFacts(item, t, formats)}
          />
        ) : undefined}
      </AccountCard>
      {children}
    </AccountGridPage>
  );
}

/**
 * The pages that state conclusions rather than list evidence: the Instant, the
 * key contract, the operation dispositions, the build's capabilities, the
 * provider inventory and the remeasured resource vector.
 */
function HudiConclusionPage({
  data,
  route,
}: {
  data: HudiInspectorData;
  route: HudiTableRoute;
}) {
  const { formats, t } = useI18n();
  const root = data.revisionRoot ?? data.overview;
  if (!root) return <HudiPendingPage title={hudiRouteTitle(route, t)} error={data.revisionRootError} />;
  const title = hudiRouteTitle(route, t);
  // Capabilities, operations, the provider inventory and the resource vector are
  // each however many rows the arena happens to hold under keys this build never
  // fixed — a listing behind the conclusions rather than another conclusion
  // (ADR-0076), which is what makes each of them its page's deepest account.
  const listing = conclusionListing(root, route, t, formats);
  // The digest that identifies a remeasurement, and the closure digest that
  // binds an inventory into one set: each names the thing its listing is of.
  const identityRows = route.page === "resource-account"
    ? resourceIdentityRows(root, t, formats)
    : route.page === "provider-inventory"
      ? [{
          term: t("hudi.closureSha256"),
          rank: "lead" as const,
          value: { kind: "code" as const, value: root.providerInventory.closureSha256 },
        }]
      : [];
  return (
    <AccountGridPage
      className={`hudi-${route.page}-page`}
      identity={(
        <AccountSubjectBar
          icon="hudi"
          tone="snapshot"
          kind={t("hudi.boundInstantKind")}
          name={title}
          address={root.boundInstant.requestedTime}
        />
      )}
      claims={hudiTableClaims({ root, formats, t })}
      boundary={route.page === "resource-account"
        ? <HudiBoundary root={root} t={t} />
        : undefined}
    >
      {identityRows.length > 0 && (
        <AccountCard
          id={`hudi-${route.page}-identity`}
          className="is-wide"
          icon="evidence"
          tone="file"
          title={title}
          bodyKind="facts"
          question={routeSubtitle(route, t)}
          coverage={{ kind: "complete", retained: identityRows.length }}
          provenance="decoderNative"
        >
          <AccountFacts label={title} rows={identityRows} />
        </AccountCard>
      )}

      {listing
        ? (
            <AccountCard
              id={`hudi-${route.page}`}
              wide={identityRows.length === 0}
              className={identityRows.length > 0 ? "is-wide" : undefined}
              icon="evidence"
              tone="data"
              title={title}
              bodyKind="collection"
              question={routeSubtitle(route, t)}
              coverage={listing.rows.length > 0
                ? { kind: "complete", retained: listing.rows.length }
                : { kind: "notApplicable", reason: t("hudi.collectionEmpty") }}
              provenance={route.page === "capabilities" ? "accountDerived" : "sourceArtifact"}
            >
              {listing.rows.length > 0
                ? (
                    <AccountCollection
                      ariaLabel={title}
                      page={{
                        offset: 0,
                        limit: listing.rows.length,
                        total: listing.rows.length,
                        items: listing.rows,
                      }}
                      columns={listing.columns}
                      rowKey={(row) => row.id}
                      emptyLabel={t("hudi.noEvidence")}
                    />
                  )
                : undefined}
            </AccountCard>
          )
        : (
            <AccountCard
              id={`hudi-${route.page}`}
              wide
              icon="evidence"
              tone="data"
              title={title}
              bodyKind="facts"
              question={routeSubtitle(route, t)}
              coverage={{ kind: "complete", retained: conclusionRows(root, route, t).length }}
              provenance="sourceArtifact"
            >
              <AccountFacts label={title} rows={conclusionRows(root, route, t)} />
            </AccountCard>
          )}
    </AccountGridPage>
  );
}

function HudiPendingPage({ title, error }: { title: string; error: string | null }) {
  const { t } = useI18n();
  return (
    <AccountGridPage
      className="hudi-pending-page"
      identity={(
        <AccountSubjectBar icon="hudi" tone="snapshot" kind={t("hudi.tableKind")} name={title} />
      )}
    >
      <AccountCard
        id="hudi-pending"
        icon="snapshot"
        tone="snapshot"
        wide
        title={title}
        bodyKind="none"
        coverage={error ? { kind: "notRetained", reason: error } : { kind: "pending" }}
      />
    </AccountGridPage>
  );
}

/** The bounded byte window behind one retained value. */
function HudiRetainedRawView({
  data,
  actions,
  expectedReference,
  evidenceLabel,
}: {
  data: HudiInspectorData;
  actions: HudiInspectorActions;
  expectedReference: string | null;
  evidenceLabel?: string;
}) {
  const { formats, t } = useI18n();
  const retained = data.retainedRaw;
  if (!expectedReference) return null;
  if (retained && retained.valueRef !== expectedReference) return null;
  if (!retained && !data.retainedRawPending && !data.retainedRawError) return null;
  const subject = evidenceLabel ?? retained?.label ?? expectedReference;
  // Hudi's raw window arrives already decoded as UTF-8 text, so the shared card
  // is handed the bytes it would have produced rather than a second decision
  // about what they are.
  const bytes = retained
    ? {
        kind: "text/plain",
        bytesBase64: encodeUtf8Base64(retained.utf8),
        offset: safeDecimal(retained.offset) ?? 0,
        total: safeDecimal(retained.sourceBytes) ?? 0,
      }
    : null;
  const detail = retained
    ? t("hudi.retainedRawWindow", {
        start: decimalDisplay(retained.offset, formats),
        end: decimalDisplay(retained.nextOffset ?? retained.sourceBytes, formats),
        total: decimalDisplay(retained.sourceBytes, formats),
      })
    : subject;
  return (
    <RetainedValueCard
      id="hudi-retained-raw"
      copy={{
        title: t("hudi.rawValueTitle"),
        question: t("hudi.retainedRawSubject", { evidence: subject, detail }),
        ariaLabel: t("hudi.retainedRawPayload", { evidence: subject }),
        loading: t("hudi.retainedRawLoading"),
        retry: t("hudi.retryRetainedProjection"),
        unavailable: t("hudi.retainedRawUnavailable"),
      }}
      bytes={bytes}
      pending={data.retainedRawPending}
      error={data.retainedRawError}
      onRetry={() => void actions.loadRetainedRaw({
        valueRef: expectedReference,
        offset: 0,
        length: RETAINED_RAW_WINDOW_BYTES,
      })}
    />
  );
}

/** Table-provider eligibility, public Query selection and remeasurement. */
function HudiBoundary({
  root,
  t,
  error = null,
}: {
  root: HudiArenaRoot;
  t: Translate;
  error?: string | null;
}) {
  const agrees = root.resourceAccount.agrees;
  return (
    <AccountBoundary
      scope={t("hudi.queryAvailabilityScope")}
      reads={[{
        term: t("hudi.queryState"),
        rank: "lead",
        value: {
          kind: "status",
          label: root.query.status === "available"
            ? t("hudi.queryEnabled")
            : t("hudi.queryDisabled"),
          tone: root.query.status === "available" ? "positive" : "warning",
        },
      }, {
        term: t("hudi.resourceAgreement"),
        value: {
          kind: "status",
          label: agrees ? t("hudi.resourceAgrees") : t("hudi.resourceDisagrees"),
          tone: agrees ? "positive" : "warning",
        },
      }, ...(!BUILD_QUERY ? [{
        term: t("query.publicBuildState"),
        value: {
          kind: "status" as const,
          label: t("query.publicBuildOmitted"),
          tone: "warning" as const,
        },
      }] : []), ...(root.query.status === "disabled"
        ? [{
            term: t("hudi.dependencyGate"),
            value: { kind: "text" as const, value: root.query.reason },
          }]
        : [])]}
      warnings={[
        ...(agrees ? [] : [t("hudi.resourceDisagrees")]),
        ...(error ? [error] : []),
      ]}
      warningsOpen={!agrees || Boolean(error)}
    />
  );
}

const RETAINED_RAW_WINDOW_BYTES = 65_536;

/** One row of a conclusion page's listing, keyed for the shared collection. */
interface HudiConclusionRow {
  id: string;
  term: string;
  reading: string;
  detail: string;
  tone?: "positive" | "warning" | "neutral" | "accent";
}

function conclusionListing(
  root: HudiArenaRoot,
  route: HudiTableRoute,
  t: Translate,
  formats: Formats,
): { rows: HudiConclusionRow[]; columns: VirtualColumn<HudiConclusionRow>[] } | null {
  // A listing whose rows carry no third reading states two columns. An empty
  // heading over an empty column is a reading the reader keeps looking for.
  const columns = (
    termLabel: string,
    readingLabel: string,
    detailLabel?: string,
  ): VirtualColumn<HudiConclusionRow>[] => [
    {
      key: "term",
      label: termLabel,
      width: 280,
      minWidth: 160,
      maxWidth: 560,
      grow: 1,
      sortValue: (row) => row.term,
      render: (row) => <span title={row.term}>{row.term}</span>,
    },
    {
      key: "reading",
      label: readingLabel,
      width: 180,
      minWidth: 120,
      maxWidth: 320,
      sortValue: (row) => row.reading,
      render: (row) => (
        row.tone
          ? <Tag tone={row.tone}>{row.reading}</Tag>
          : <code title={row.reading}>{row.reading}</code>
      ),
    },
    ...(detailLabel === undefined
      ? []
      : [{
          key: "detail",
          label: detailLabel,
          width: 320,
          minWidth: 160,
          maxWidth: 900,
          grow: 2,
          sortValue: (row: HudiConclusionRow) => row.detail,
          render: (row: HudiConclusionRow) => <span title={row.detail}>{row.detail}</span>,
        } satisfies VirtualColumn<HudiConclusionRow>]),
  ];
  if (route.page === "capabilities") {
    return {
      rows: root.capabilities.map((capability) => ({
        id: capability.family,
        term: capability.family,
        reading: t(`hudi.disposition.${capability.disposition}` as const),
        detail: capability.reason,
        tone: capability.disposition === "supported"
          ? "positive"
          : capability.disposition === "unsupported"
            ? "warning"
            : "neutral",
      })),
      columns: columns(
        t("hudi.capabilityFamily"),
        t("hudi.capabilityDisposition"),
        t("hudi.capabilityReason"),
      ),
    };
  }
  if (route.page === "operations") {
    return {
      rows: Object.entries(root.operations).map(([key, value]) => ({
        id: key,
        term: key,
        reading: value,
        detail: "",
      })),
      columns: columns(t("hudi.operationName"), t("hudi.operationValue")),
    };
  }
  if (route.page === "provider-inventory") {
    return {
      rows: root.providerInventory.entries.map((entry) => ({
        id: entry.relativePath,
        term: entry.relativePath,
        reading: decimalDisplay(entry.bytes, formats),
        detail: entry.revision,
      })),
      columns: columns(t("hudi.relativePath"), t("hudi.bytes"), t("hudi.revision")),
    };
  }
  if (route.page === "resource-account") {
    return {
      rows: resourceMeasures(root.resourceAccount, t, formats),
      columns: columns(t("hudi.resourceMeasure"), t("hudi.resourceReading")),
    };
  }
  return null;
}

/**
 * The remeasured resource vector, in words.
 *
 * The Overview used to print these under the decoder's own field names —
 * `retainedStringBytes`, `collectionAllocationBytes` — which shows an internal
 * identifier as if it were a reading. They belong on their own page, named.
 */
function resourceMeasures(
  account: HudiResourceAccount,
  t: Translate,
  formats: Formats,
): HudiConclusionRow[] {
  return (Object.keys(account.numeric) as Array<keyof HudiResourceAccount["numeric"]>)
    .map((measure) => ({
      id: measure,
      term: t(`hudi.measure.${measure}` as const),
      reading: formats.number(account.numeric[measure]),
      detail: account.values[measure] ?? "",
    }));
}

/** The vector's own identity, beside the measures it holds. */
function resourceIdentityRows(root: HudiArenaRoot, t: Translate, formats: Formats): EvidenceRow[] {
  return [
    {
      term: t("hudi.vectorSha256"),
      rank: "lead",
      value: { kind: "code", value: root.resourceAccount.vectorSha256 },
    },
    {
      term: t("hudi.metadataSourceReadBytes"),
      value: numericReading(root.metadataSourceReadBytes, "bytes", t("inspector.notReported")),
    },
    { term: t("hudi.arenaId"), rank: "trace", value: { kind: "code", value: root.arenaId } },
    {
      term: t("hudi.closureSha256"),
      rank: "trace",
      value: { kind: "code", value: root.providerInventory.closureSha256 },
    },
  ];
  void formats;
}

function conclusionRows(
  root: HudiArenaRoot,
  route: HudiTableRoute,
  t: Translate,
): EvidenceRow[] {
  if (route.page === "table-contract") return contractRows(root, t);
  return boundInstantRows(root, t);
}

function boundInstantRows(root: HudiArenaRoot, t: Translate): EvidenceRow[] {
  return [
    {
      term: t("hudi.requestedTime"),
      rank: "lead",
      value: { kind: "code", value: root.boundInstant.requestedTime },
    },
    {
      term: t("hudi.completionTime"),
      value: root.boundInstant.completionTime
        ? { kind: "code", value: root.boundInstant.completionTime }
        : { kind: "missing", label: t("hudi.noCompletionTime") },
    },
    { term: t("hudi.action"), value: { kind: "chips", values: [root.boundInstant.action] } },
    {
      term: t("hudi.tableVersion"),
      rank: "trace",
      value: { kind: "code", value: root.boundInstant.tableVersion },
    },
    {
      term: t("hudi.timelineLayoutVersion"),
      rank: "trace",
      value: { kind: "code", value: root.boundInstant.timelineLayoutVersion },
    },
    // The digests the decoder validates the arena against. A reader who cannot
    // see them cannot check the thing the open already checked.
    {
      term: t("hudi.propertiesSha256"),
      rank: "trace",
      value: { kind: "code", value: root.fingerprints.propertiesSha256 },
    },
    {
      term: t("hudi.timelineSha256"),
      rank: "trace",
      value: { kind: "code", value: root.fingerprints.timelineSha256 },
    },
    {
      term: t("hudi.logSha256"),
      rank: "trace",
      value: { kind: "code", value: root.fingerprints.logSha256 },
    },
    {
      term: t("hudi.closureSha256"),
      rank: "trace",
      value: { kind: "code", value: root.fingerprints.closureSha256 },
    },
  ];
}

function contractRows(root: HudiArenaRoot, t: Translate): EvidenceRow[] {
  const contract = root.tableContract;
  return [
    {
      term: t("hudi.tableType"),
      rank: "lead",
      value: { kind: "chips", values: [contract.tableType] },
    },
    { term: t("hudi.baseFormat"), value: { kind: "chips", values: [contract.baseFileFormat] } },
    {
      term: t("hudi.recordKeys"),
      value: contract.recordKeys.length > 0
        ? { kind: "code", value: contract.recordKeys.join(", ") }
        : { kind: "missing", label: t("inspector.notReported") },
    },
    {
      term: t("hudi.partitionFields"),
      value: contract.partitionFields.length > 0
        ? { kind: "code", value: contract.partitionFields.join(", ") }
        : { kind: "missing", label: t("hudi.unpartitioned") },
    },
    {
      term: t("hudi.precombineField"),
      rank: "trace",
      value: contract.precombineField
        ? { kind: "code", value: contract.precombineField }
        : { kind: "missing", label: t("hudi.noPrecombine") },
    },
    {
      term: t("hudi.keyGenerator"),
      rank: "trace",
      value: contract.keyGenerator
        ? { kind: "code", value: contract.keyGenerator }
        : { kind: "missing", label: t("hudi.noKeyGenerator") },
    },
    // How two writes of the same key resolve is the contract's whole subject.
    ...(contract.recordMergeMode
      ? [{
          term: t("hudi.recordMergeMode"),
          value: { kind: "chips" as const, values: [contract.recordMergeMode] },
        }]
      : []),
    { term: t("hudi.tableName"), rank: "trace" as const, value: { kind: "text" as const, value: contract.tableName } },
    ...(contract.databaseName
      ? [{
          term: t("hudi.databaseName"),
          rank: "trace" as const,
          value: { kind: "text" as const, value: contract.databaseName },
        }]
      : []),
    ...(contract.createSchemaSha256
      ? [{
          term: t("hudi.createSchemaSha256"),
          rank: "trace" as const,
          value: { kind: "code" as const, value: contract.createSchemaSha256 },
        }]
      : []),
  ];
}

function hudiAccountRows(
  items: readonly HudiPageItem[],
  request: HudiPageRequest,
  {
    t,
    formats,
    onNavigate,
  }: {
    t: Translate;
    formats: Formats;
    onNavigate(route: InspectionRoute): void;
  },
): AccountRow[] {
  const absent = t("inspector.notReported");
  const count = (raw: string | null): EvidenceValue => numericReading(raw, "count", absent);
  const bytes = (raw: string | null): EvidenceValue => numericReading(raw, "bytes", absent);
  return items.map((item): AccountRow => {
    const shared = {
      key: itemReference(item),
      evidence: itemEvidence(item, t),
      // Only these three item kinds have distinct detail Routes. The other
      // listings are already their deepest account; a drill would reopen the
      // same list and advertise an action that does nothing.
      onActivate: item.kind === "activeBaseFile"
        || item.kind === "artifact"
        || item.kind === "rawValue"
        ? () => onNavigate(itemRoute(item, request))
        : undefined,
    };
    switch (item.kind) {
      case "timelineOccurrence":
        return {
          ...shared,
          readings: [
            {
              term: t("hudi.state"),
              rank: "lead",
              value: {
                kind: "rendered",
                label: t(`hudi.state.${item.state}` as const),
                content: (
                  <Tag tone={item.state === "completed" ? "positive" : "neutral"}>
                    {t(`hudi.state.${item.state}` as const)}
                  </Tag>
                ),
              },
            },
            { term: t("hudi.action"), value: { kind: "chips", values: [item.action] } },
            {
              term: t("hudi.source"),
              value: { kind: "chips", values: [t(`hudi.source.${item.source}` as const)] },
            },
            { term: t("hudi.bytes"), value: bytes(item.bytes) },
          ],
        };
      case "instantMetadata":
        return {
          ...shared,
          readings: [
            {
              term: t("hudi.operationType"),
              rank: "lead",
              value: item.operationType
                ? { kind: "chips", values: [item.operationType] }
                : { kind: "missing", label: absent },
            },
            { term: t("hudi.recordsWritten"), value: count(item.totalRecordsWritten) },
            { term: t("hudi.recordsDeleted"), value: count(item.totalRecordsDeleted) },
            {
              term: t("hudi.writeStatGroups"),
              rank: "trace",
              value: count(item.partitionWriteStatGroups),
            },
          ],
          rawReference: item.rawValueRef ?? undefined,
        };
      case "partition":
        return {
          ...shared,
          readings: [{
            term: t("hudi.fileGroupCount"),
            rank: "lead",
            value: count(item.fileGroupCount),
          }],
        };
      case "fileGroup":
        return {
          ...shared,
          readings: [
            {
              term: t("hudi.partitionPath"),
              rank: "lead",
              value: { kind: "code", value: item.partitionPath },
            },
            { term: t("hudi.fileId"), rank: "trace", value: { kind: "code", value: item.fileId } },
          ],
        };
      case "fileSlice":
        return {
          ...shared,
          readings: [
            {
              term: t("hudi.creationInstant"),
              rank: "lead",
              value: { kind: "code", value: item.creationInstant },
            },
            {
              term: t("hudi.baseArtifact"),
              value: item.baseArtifactRef
                ? { kind: "code", value: item.baseArtifactRef }
                : { kind: "missing", label: t("hudi.noBaseArtifact") },
            },
            {
              term: t("hudi.logArtifacts"),
              value: { kind: "count", value: item.logArtifactRefs.length },
            },
          ],
        };
      case "artifact":
        return {
          ...shared,
          readings: [
            {
              term: t("hudi.artifactKind"),
              rank: "lead",
              value: {
                kind: "chips",
                values: [t(`hudi.artifactKind.${item.artifactKind}` as const)],
              },
            },
            { term: t("hudi.bytes"), value: bytes(item.bytes) },
            { term: t("hudi.fileId"), rank: "trace", value: { kind: "code", value: item.fileId } },
          ],
        };
      case "logBlock":
        return {
          ...shared,
          readings: [
            {
              term: t("hudi.blockType"),
              rank: "lead",
              value: { kind: "chips", values: [item.blockType] },
            },
            { term: t("hudi.ordinal"), value: count(item.ordinal) },
            { term: t("hudi.contentBytes"), value: bytes(item.contentBytes) },
            {
              term: t("hudi.instantTime"),
              rank: "trace",
              value: item.instantTime
                ? { kind: "code", value: item.instantTime }
                : { kind: "missing", label: absent },
            },
          ],
        };
      case "activeBaseFile":
        return {
          ...shared,
          readings: [
            { term: t("hudi.bytes"), rank: "lead", value: bytes(item.bytes) },
            { term: t("hudi.format"), value: { kind: "chips", values: [item.format] } },
          ],
        };
      case "rawValue":
        return {
          ...shared,
          readings: [
            { term: t("hudi.retainedBytes"), rank: "lead", value: bytes(item.retainedBytes) },
            { term: t("hudi.sourceBytes"), value: bytes(item.sourceBytes) },
            {
              term: t("hudi.truncated"),
              rank: "trace",
              value: { kind: "text", value: String(item.truncated) },
            },
          ],
          rawReference: item.valueRef,
        };
    }
    void formats;
  });
}

function itemFacts(item: HudiPageItem, t: Translate, formats: Formats): EvidenceRow[] {
  const absent = t("inspector.notReported");
  const count = (raw: string | null): EvidenceValue => numericReading(raw, "count", absent);
  const bytes = (raw: string | null): EvidenceValue => numericReading(raw, "bytes", absent);
  switch (item.kind) {
    case "timelineOccurrence":
      return [
        { term: t("hudi.relativePath"), rank: "lead", value: { kind: "code", value: item.relativePath } },
        { term: t("hudi.requestedTime"), value: { kind: "code", value: item.requestedTime } },
        {
          term: t("hudi.completionTime"),
          value: item.completionTime
            ? { kind: "code", value: item.completionTime }
            : { kind: "missing", label: t("hudi.noCompletionTime") },
        },
        { term: t("hudi.action"), value: { kind: "chips", values: [item.action] } },
        { term: t("hudi.bytes"), value: bytes(item.bytes) },
        { term: t("hudi.state"), value: { kind: "chips", values: [t(`hudi.state.${item.state}` as const)] } },
        { term: t("hudi.sha256"), rank: "trace", value: { kind: "code", value: item.sha256 } },
      ];
    case "instantMetadata":
      return [
        {
          term: t("hudi.operationType"),
          rank: "lead",
          value: item.operationType
            ? { kind: "chips", values: [item.operationType] }
            : { kind: "missing", label: absent },
        },
        { term: t("hudi.recordsWritten"), value: count(item.totalRecordsWritten) },
        { term: t("hudi.recordsDeleted"), value: count(item.totalRecordsDeleted) },
      ];
    case "partition":
      return [
        { term: t("hudi.relativePath"), rank: "lead", value: { kind: "code", value: item.path } },
        { term: t("hudi.fileGroupCount"), value: count(item.fileGroupCount) },
      ];
    case "fileGroup":
      return [
        { term: t("hudi.fileId"), rank: "lead", value: { kind: "code", value: item.fileId } },
        { term: t("hudi.partitionPath"), value: { kind: "code", value: item.partitionPath } },
      ];
    case "fileSlice":
      return [
        { term: t("hudi.fileId"), rank: "lead", value: { kind: "code", value: item.fileId } },
        { term: t("hudi.creationInstant"), value: { kind: "code", value: item.creationInstant } },
        {
          term: t("hudi.baseArtifact"),
          value: item.baseArtifactRef
            ? { kind: "code", value: item.baseArtifactRef }
            : { kind: "missing", label: t("hudi.noBaseArtifact") },
        },
        { term: t("hudi.logArtifacts"), value: { kind: "count", value: item.logArtifactRefs.length } },
      ];
    case "artifact":
      return [
        { term: t("hudi.relativePath"), rank: "lead", value: { kind: "code", value: item.relativePath } },
        {
          term: t("hudi.artifactKind"),
          value: { kind: "chips", values: [t(`hudi.artifactKind.${item.artifactKind}` as const)] },
        },
        { term: t("hudi.bytes"), value: bytes(item.bytes) },
        { term: t("hudi.revision"), rank: "trace", value: { kind: "code", value: item.revision } },
      ];
    case "logBlock":
      return [
        { term: t("hudi.blockType"), rank: "lead", value: { kind: "chips", values: [item.blockType] } },
        { term: t("hudi.ordinal"), value: count(item.ordinal) },
        { term: t("hudi.contentBytes"), value: bytes(item.contentBytes) },
        // A block whose header and footer arity is hidden reads the same as an
        // empty one, and the compacted instants are the only evidence tying a
        // compacted block to what it absorbed.
        { term: t("hudi.headerEntries"), value: count(item.headerEntries) },
        { term: t("hudi.footerEntries"), value: count(item.footerEntries) },
        {
          term: t("hudi.compactedBlockTimes"),
          value: item.compactedBlockTimes.length > 0
            ? { kind: "chips", values: item.compactedBlockTimes }
            : { kind: "missing", label: absent },
        },
        { term: t("hudi.fileFormatVersion"), rank: "trace", value: { kind: "code", value: item.fileFormatVersion } },
        {
          term: t("hudi.targetInstantTime"),
          rank: "trace",
          value: item.targetInstantTime
            ? { kind: "code", value: item.targetInstantTime }
            : { kind: "missing", label: absent },
        },
        {
          term: t("hudi.blockIdentifier"),
          rank: "trace",
          value: item.blockIdentifier
            ? { kind: "code", value: item.blockIdentifier }
            : { kind: "missing", label: absent },
        },
        {
          term: t("hudi.isPartial"),
          rank: "trace",
          value: item.isPartial
            ? { kind: "text", value: item.isPartial }
            : { kind: "missing", label: absent },
        },
      ];
    case "activeBaseFile":
      return [
        { term: t("hudi.relativePath"), rank: "lead", value: { kind: "code", value: item.relativePath } },
        { term: t("hudi.bytes"), value: bytes(item.bytes) },
        { term: t("hudi.format"), value: { kind: "chips", values: [item.format] } },
      ];
    case "rawValue":
      return [
        { term: t("hudi.label"), rank: "lead", value: { kind: "text", value: item.label } },
        { term: t("hudi.retainedBytes"), value: bytes(item.retainedBytes) },
        { term: t("hudi.sourceBytes"), value: bytes(item.sourceBytes) },
        { term: t("hudi.utf8Prefix"), value: { kind: "code", value: item.utf8Prefix } },
        { term: t("hudi.sha256"), rank: "trace", value: { kind: "code", value: item.sha256 } },
      ];
  }
  void formats;
}

function itemReference(item: HudiPageItem): string {
  if ("fileRef" in item) return item.fileRef;
  if ("valueRef" in item) return item.valueRef;
  if ("nodeRef" in item) return item.nodeRef;
  if ("occurrenceRef" in item) return item.occurrenceRef;
  return "hudi-item";
}

/** What a row is evidence of, in Hudi's own nouns. */
function itemEvidence(item: HudiPageItem, t: Translate): string {
  switch (item.kind) {
    case "timelineOccurrence": return item.relativePath;
    case "instantMetadata": return item.operationType ?? item.occurrenceRef;
    case "partition": return item.path;
    case "fileGroup": return item.fileId;
    case "fileSlice": return `${item.fileId} · ${item.creationInstant}`;
    case "artifact": return item.relativePath;
    case "logBlock": return `${t("hudi.ordinal")} ${item.ordinal} · ${item.blockType}`;
    case "activeBaseFile": return item.relativePath;
    case "rawValue": return item.label;
  }
}

function selectedReference(route: HudiTableRoute): string | null {
  if (route.page === "artifact") return route.artifactRef;
  if (route.page === "raw-value") return route.valueRef;
  if (route.page === "active-base-file") return route.fileRef;
  return null;
}

function itemRoute(item: HudiPageItem, request: HudiPageRequest): InspectionRoute {
  if (item.kind === "activeBaseFile") {
    return {
      root: "file",
      file: {
        kind: "hudiTable",
        page: {
          page: "active-base-file",
          fileRef: item.fileRef,
          fileName: item.relativePath.split("/").pop(),
          within: null,
          request,
        },
      },
    };
  }
  if (item.kind === "rawValue") {
    return {
      root: "file",
      file: { kind: "hudiTable", page: { page: "raw-value", valueRef: item.valueRef, request } },
    };
  }
  if (item.kind === "artifact") {
    return {
      root: "file",
      file: { kind: "hudiTable", page: { page: "artifact", artifactRef: item.nodeRef, request } },
    };
  }
  const listRoutes: Record<HudiPageRequest["kind"], Extract<
    HudiTableRoute,
    { page: "timeline" | "instant-metadata" | "partitions" | "file-groups" | "file-slices"
      | "artifacts" | "log-blocks" | "active-base-files" | "raw-values" }
  >["page"]> = {
    timelineOccurrences: "timeline",
    instantMetadata: "instant-metadata",
    partitions: "partitions",
    fileGroups: "file-groups",
    fileSlices: "file-slices",
    artifacts: "artifacts",
    logBlocks: "log-blocks",
    activeBaseFiles: "active-base-files",
    rawValues: "raw-values",
  };
  return {
    root: "file",
    file: { kind: "hudiTable", page: { page: listRoutes[request.kind], request } },
  };
}

function sameRequest(left: HudiPageRequest, right: HudiPageRequest): boolean {
  return left.kind === right.kind
    && left.offset === right.offset
    && left.limit === right.limit;
}

function safeDecimal(value: string): number | null {
  const parsed = Number(value);
  return Number.isSafeInteger(parsed) && parsed >= 0 ? parsed : null;
}

/**
 * A 64-bit decimal as the reader should see it. One that cannot cross into a
 * JavaScript number keeps its exact digits rather than a rounded lie.
 */
function bytesDisplay(value: string | null, formats: Formats): string {
  if (value === null) return "—";
  const parsed = Number(value);
  return Number.isSafeInteger(parsed) ? formats.bytes(parsed) : value;
}

function decimalDisplay(value: string | null, formats: Formats): string {
  if (value === null) return "—";
  const parsed = Number(value);
  return Number.isSafeInteger(parsed) ? formats.number(parsed) : value;
}

/** Hudi hands over already-decoded text; the shared card takes bytes. */
function encodeUtf8Base64(value: string): string {
  const bytes = new TextEncoder().encode(value);
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary);
}

export function hudiRouteTitle(route: HudiTableRoute, t: Translate): string {
  switch (route.page) {
    case "overview": return t("hudi.overviewTitle");
    case "bound-instant": return t("hudi.boundInstantTitle");
    case "table-contract": return t("hudi.contractTitle");
    case "operations": return t("hudi.operationsTitle");
    case "capabilities": return t("hudi.capabilitiesTitle");
    case "provider-inventory": return t("hudi.providerInventoryTitle");
    case "resource-account": return t("hudi.resourceAccountTitle");
    case "timeline": return t("hudi.timelineTitle");
    case "instant-metadata": return t("hudi.instantMetadataTitle");
    case "partitions": return t("hudi.partitionsTitle");
    case "file-groups": return t("hudi.fileGroupsTitle");
    case "file-slices": return t("hudi.fileSlicesTitle");
    case "artifacts": return t("hudi.artifactsTitle");
    case "artifact": return t("hudi.artifactTitle");
    case "log-blocks": return t("hudi.logBlocksTitle");
    case "active-base-files": return t("hudi.activeBaseFilesTitle");
    case "active-base-file": return t("hudi.activeBaseFileTitle");
    case "raw-values": return t("hudi.rawValuesTitle");
    case "raw-value": return t("hudi.rawValueTitle");
  }
}

function routeSubtitle(route: HudiTableRoute, t: Translate): string | undefined {
  switch (route.page) {
    case "bound-instant": return t("hudi.boundInstantSubtitle");
    case "table-contract": return t("hudi.contractSubtitle");
    case "capabilities": return t("hudi.capabilitiesSubtitle");
    case "resource-account": return t("hudi.resourceAccountSubtitle");
    default: return undefined;
  }
}

function routeEmblem(route: HudiTableRoute): {
  icon: "snapshot" | "schema" | "manifest" | "dataFile" | "evidence";
  tone: "snapshot" | "schema" | "manifest" | "data" | "file";
} {
  switch (hudiDestinationForPage(route)) {
    case "hudi-active":
    case "hudi-slices":
    case "hudi-groups":
    case "hudi-partitions": return { icon: "dataFile", tone: "data" };
    case "hudi-artifacts":
    case "hudi-blocks": return { icon: "manifest", tone: "manifest" };
    case "hudi-contract": return { icon: "schema", tone: "schema" };
    case "hudi-raw": return { icon: "evidence", tone: "file" };
    default: return { icon: "snapshot", tone: "snapshot" };
  }
}

export type { AccountCoverage };
export type { HudiTableOverview };
