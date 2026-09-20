import type { ReactNode } from "react";
import { useI18n } from "../../i18n";
import { BUILD_QUERY } from "../../buildSelection";
import type {
  BoundedPage,
  IcebergFileIdentityItem,
  IcebergInspectorActions,
  IcebergMetricSummary,
  IcebergPartitionValue,
  IcebergTypedValue,
  IcebergInspectorData,
  IcebergPage,
  IcebergPageItem,
  IcebergPageRequest,
  IcebergRevisionRoot,
  IcebergTableOverview,
  IcebergTableRoute,
  InspectionRoute,
} from "../../types";
import {
  icebergPageRequestForRoute,
  icebergRoute,
  routeForIcebergFileIdentity,
  routeForIcebergManifestArtifact,
  routeForIcebergManifestEntry,
  routeForIcebergManifestOccurrence,
  routeForIcebergRetainedValue,
} from "../../workbench/inspectionRoute";
import { AccountAction } from "../primitives/AccountAction";
import { AccountCard } from "../primitives/AccountCard";
import {
  AccountBoundary,
  AccountGridPage,
  AccountSubjectBar,
} from "../primitives/AccountGridPage";
import { AccountFacts } from "../primitives/StructureLedger";
import { DrillLink } from "../primitives/DrillLink";
import {
  projectRetainedValuePresentation,
  RetainedValueCard,
} from "../primitives/RetainedValueCard";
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
import { icebergDestinationForPage } from "./icebergInformationArchitecture";

/**
 * The Iceberg table's own pages under the Account Grid (ADR-0075).
 *
 * Iceberg's committed state is a metadata authority resolved to one Snapshot and
 * an immutable Manifest graph, and these pages state it in those nouns. The card
 * grammar, the ledger's derived columns and the retained-value viewer are shared
 * mechanics; the Manifest occurrence, the Manifest artifact and the File
 * identity are not, and never become a Paimon Manifest by being reachable
 * through the same frame (ADR-0082).
 *
 * The Overview keeps ADR-0073's landing clause: its two directory cards route
 * rather than report, so they carry coverage — how many accounts there are to
 * reach — and no provenance chip, which stays on the evidence pages those
 * destinations open.
 */

type Translate = ReturnType<typeof useI18n>["t"];
type Formats = ReturnType<typeof useI18n>["formats"];

/** The stable destinations a claim or a landing row can open. */
export type IcebergOverviewDestination =
  | "boundSnapshot"
  | "schema"
  | "partitionSpecs"
  | "sortOrders"
  | "manifestOccurrences"
  | "manifestArtifacts"
  | "fileIdentities";

const DESTINATION_PAGE: Record<IcebergOverviewDestination, IcebergTableRoute> = {
  boundSnapshot: { page: "bound-snapshot" },
  schema: { page: "schema" },
  partitionSpecs: { page: "partition-specs" },
  sortOrders: { page: "sort-orders" },
  manifestOccurrences: { page: "manifest-occurrences" },
  manifestArtifacts: { page: "manifest-artifacts" },
  fileIdentities: { page: "file-identities" },
};

/**
 * What the bound Snapshot declares, as the wholes its listings are parts of.
 *
 * A listing states these because they are the denominators of every row under
 * it: `Entry 1 · 3 records` says nothing until the reader knows the Snapshot
 * holds three file identities across one Manifest.
 */
export function icebergTableClaims({
  overview,
  formats,
  t,
  destination = () => undefined,
}: {
  overview: IcebergTableOverview;
  formats: Formats;
  t: Translate;
  destination?(value: IcebergOverviewDestination): (() => void) | undefined;
}): AccountClaim[] {
  const openSnapshot = destination("boundSnapshot");
  const openManifests = destination("manifestOccurrences");
  const openIdentities = destination("fileIdentities");
  return [
    {
      id: "snapshot",
      icon: "snapshot",
      tone: "snapshot",
      label: t("iceberg.snapshot"),
      value: `#${decimalDisplay(overview.boundSnapshot.snapshotId, formats)}`,
      of: t("iceberg.snapshotClaimDetail", {
        sequence: decimalDisplay(overview.boundSnapshot.sequenceNumber, formats),
        schema: formats.number(overview.boundSnapshot.schemaId),
      }),
      action: openSnapshot && {
        label: t("iceberg.openAccountSection", {
          section: t("iceberg.boundSnapshotTitle"),
        }),
        onActivate: openSnapshot,
      },
    },
    {
      id: "manifests",
      icon: "manifest",
      tone: "manifest",
      label: t("iceberg.manifestOccurrencesClaim"),
      value: decimalDisplay(overview.manifestOccurrences, formats),
      of: t("iceberg.manifestOccurrencesDetail", {
        count: decimalDisplay(overview.manifestOccurrences, formats),
      }),
      action: openManifests && {
        label: t("iceberg.openAccountSection", {
          section: t("iceberg.manifestOccurrencesTitle"),
        }),
        onActivate: openManifests,
      },
    },
    {
      id: "data",
      icon: "dataFile",
      tone: "data-file",
      label: t("iceberg.activeDataFiles"),
      value: decimalDisplay(overview.activeDataFiles, formats),
      of: t("iceberg.activeDataFilesDetail", {
        count: decimalDisplay(overview.activeDataFiles, formats),
      }),
      action: openIdentities && {
        label: t("iceberg.openAccountSection", {
          section: t("iceberg.fileIdentitiesTitle"),
        }),
        onActivate: openIdentities,
      },
    },
    {
      id: "deletes",
      icon: "evidence",
      tone: "snapshot",
      label: t("iceberg.activeDeleteFiles"),
      value: decimalDisplay(overview.activeDeleteFiles, formats),
      of: t("iceberg.activeDeleteFilesDetail", {
        count: decimalDisplay(overview.activeDeleteFiles, formats),
      }),
      action: openIdentities && {
        label: t("iceberg.openAccountSection", {
          section: t("iceberg.fileIdentitiesTitle"),
        }),
        onActivate: openIdentities,
      },
    },
  ];
}

/**
 * One member file's own declared totals, as the wholes its physical listings
 * are parts of.
 *
 * A row group inside an Iceberg data file is measured by that file's declared
 * records and bytes — not by the Snapshot's active-file count, which is not a
 * whole any row group is part of. Absent when the identity is outside the
 * retained window: a claims band is the wrong place to report an absence.
 */
export function icebergMemberClaims({
  identity,
  formats,
  t,
}: {
  identity: IcebergFileIdentityItem | null;
  formats: Formats;
  t: Translate;
}): AccountClaim[] | undefined {
  if (!identity) return undefined;
  return [
    {
      id: "iceberg-member-records",
      icon: "results",
      tone: "data",
      label: t("iceberg.recordCount"),
      value: decimalDisplay(identity.recordCount, formats),
      of: t("iceberg.memberRecordsDetail"),
    },
    {
      id: "iceberg-member-bytes",
      icon: "dataFile",
      tone: "file",
      label: t("iceberg.fileBytes"),
      value: bytesDisplay(identity.fileSizeInBytes, formats),
      of: t("iceberg.memberBytesDetail"),
    },
  ];
}

/**
 * What the bound Snapshot is and what each of its accounts holds, as two sets of
 * typed destinations.
 *
 * One projection so the Overview's landing cards and any later Bound Snapshot
 * page cannot drift into naming the same account two ways.
 */
export function projectIcebergRevisionDirectory(
  overview: IcebergTableOverview,
  root: IcebergRevisionRoot | null,
  drill: (destination: IcebergOverviewDestination) => (() => void) | undefined,
  t: Translate,
  formats: Formats,
): { metadataLineage: EvidenceRow[]; currentState: EvidenceRow[] } {
  const row = (
    term: string,
    reading: string,
    destination: IcebergOverviewDestination | null,
  ): EvidenceRow => {
    const onActivate = destination ? drill(destination) : undefined;
    // A destination with no entry offers no link: a drill into nothing is worse
    // than no drill.
    if (!onActivate) return { term, value: { kind: "text", value: reading } };
    return {
      term,
      value: {
        kind: "rendered",
        label: reading,
        content: (
          <DrillLink
            aria-label={t("iceberg.openAccountSection", { section: term })}
            onClick={onActivate}
          >
            <span>{reading}</span>
          </DrillLink>
        ),
      },
    };
  };
  const sectionCount = (kind: IcebergPageRequest["kind"]): string | null => (
    root?.sections.find((section) => section.kind === kind)?.count ?? null
  );
  return {
    metadataLineage: [
      row(
        t("iceberg.boundSnapshotTitle"),
        decimalDisplay(overview.boundSnapshot.snapshotId, formats),
        "boundSnapshot",
      ),
      row(
        t("iceberg.schemaTitle"),
        root
          ? `${formats.number(root.selectedSchema.schemaId)} · ${
            t("iceberg.fields")} ${decimalDisplay(root.selectedSchema.fieldCount, formats)} · ${
            t("iceberg.identifierFields")} ${
            decimalDisplay(root.selectedSchema.identifierFieldCount, formats)}`
          : formats.number(overview.boundSnapshot.schemaId),
        "schema",
      ),
      row(
        t("iceberg.manifestArtifactsTitle"),
        decimalDisplay(
          sectionCount("manifestArtifacts") ?? overview.manifestArtifacts,
          formats,
        ),
        "manifestArtifacts",
      ),
      // The Partition Spec count lives only on the Revision root. A route that
      // never read it has no such row to state, which is not the same as a
      // table with no specs.
      ...(root
        ? [
            row(
              t("iceberg.partitionSpecsTitle"),
              decimalDisplay(root.partitionSpecCount, formats),
              "partitionSpecs",
            ),
            row(
              t("iceberg.sortOrdersTitle"),
              decimalDisplay(root.sortOrderCount, formats),
              "sortOrders",
            ),
          ]
        : []),
    ],
    currentState: [
      row(
        t("iceberg.manifestOccurrencesTitle"),
        decimalDisplay(overview.manifestOccurrences, formats),
        "manifestOccurrences",
      ),
      row(
        t("iceberg.fileIdentitiesTitle"),
        decimalDisplay(overview.fileIdentities, formats),
        "fileIdentities",
      ),
      row(
        t("iceberg.activeDataFiles"),
        decimalDisplay(overview.activeDataFiles, formats),
        "fileIdentities",
      ),
      row(
        t("iceberg.activeDeleteFiles"),
        decimalDisplay(overview.activeDeleteFiles, formats),
        "fileIdentities",
      ),
    ],
  };
}

export function IcebergOverviewPage({
  data,
  picture,
  onNavigate,
}: {
  data: IcebergInspectorData;
  /**
   * This page's Quick Look picture, already built by the Route host (ADR-0087).
   *
   * The Overview is the only Iceberg page that draws one: every other page of
   * the table is a reading of the same Snapshot and states its own, and a
   * second matrix of the same account would be a second answer to one question.
   * The Route warms the account for those pages all the same, so a reader who
   * walks back to the Overview finds the picture already there.
   */
  picture?: ReactNode;
  onNavigate(route: InspectionRoute): void;
}) {
  const { formats, t } = useI18n();
  const { overview } = data;
  if (!overview) {
    return <IcebergPendingPage title={t("iceberg.overviewTitle")} data={data} />;
  }
  const drill = (destination: IcebergOverviewDestination) => () => onNavigate({
    root: "file",
    file: icebergRoute(DESTINATION_PAGE[destination]),
  });
  const directory = projectIcebergRevisionDirectory(
    overview,
    data.revisionRoot,
    drill,
    t,
    formats,
  );
  const binding = boundSnapshotRows(overview, t, formats);
  const authority = metadataAuthorityRows(overview, t);

  return (
    <AccountGridPage
      className="iceberg-overview-page"
      // No readiness override. An Iceberg open either resolved its metadata
      // authority exactly or failed, so the metadata IS ready — and Query
      // availability is a different claim, stated by the boundary account below
      // where its reason fits.
      identity={<TargetHeader overview={overview} />}
      claims={icebergTableClaims({ overview, formats, t, destination: drill })}
      boundary={<IcebergQueryBoundary query={overview.query} />}
    >
      {picture}
      <AccountCard
        id="iceberg-bound-snapshot"
        icon="snapshot"
        tone="snapshot"
        title={t("iceberg.boundSnapshotTitle")}
        bodyKind="facts"
        question={t("iceberg.boundSnapshotSubtitle")}
        coverage={{ kind: "complete", retained: binding.length }}
        provenance="decoderNative"
        drill={{
          label: t("iceberg.openAccountSection", {
            section: t("iceberg.boundSnapshotTitle"),
          }),
          onActivate: drill("boundSnapshot"),
        }}
      >
        <AccountFacts label={t("iceberg.boundSnapshotTitle")} rows={binding} />
      </AccountCard>

      {/* Landing cards. ADR-0073 keeps section provenance on the evidence page
        * each destination opens, so these two state how many accounts there are
        * to reach and claim nothing about who established them. */}
      <AccountCard
        id="iceberg-metadata-lineage"
        icon="snapshot"
        tone="snapshot"
        title={t("iceberg.metadataLineageTitle")}
        bodyKind="facts"
        question={t("iceberg.metadataLineageSubtitle")}
        coverage={{ kind: "complete", retained: directory.metadataLineage.length }}
      >
        <AccountFacts
          label={t("iceberg.metadataLineageTitle")}
          rows={directory.metadataLineage}
        />
      </AccountCard>

      <AccountCard
        id="iceberg-current-state"
        icon="dataFile"
        tone="data"
        title={t("iceberg.currentStateTitle")}
        bodyKind="facts"
        question={t("iceberg.currentStateSubtitle")}
        coverage={{ kind: "complete", retained: directory.currentState.length }}
      >
        <AccountFacts
          label={t("iceberg.currentStateTitle")}
          rows={directory.currentState}
        />
      </AccountCard>

      {/* The metadata file is the authority every reading above descends from,
        * which is a source reading rather than a decoded one. */}
      <AccountCard
        id="iceberg-metadata-authority"
        icon="evidence"
        tone="file"
        title={t("iceberg.metadataAuthorityTitle")}
        bodyKind="facts"
        question={t("iceberg.metadataAuthoritySubtitle")}
        coverage={{ kind: "complete", retained: authority.length }}
        provenance="sourceArtifact"
      >
        <AccountFacts label={t("iceberg.metadataAuthorityTitle")} rows={authority} />
      </AccountCard>
    </AccountGridPage>
  );
}

export function IcebergAccountRoutePage({
  data,
  actions,
  route,
  onNavigate,
}: {
  data: IcebergInspectorData;
  actions: IcebergInspectorActions;
  route: IcebergTableRoute;
  onNavigate(route: InspectionRoute): void;
}) {
  const { formats, t } = useI18n();
  const request = icebergPageRequestForRoute({
    root: "file",
    file: { kind: "icebergTable", page: route },
  });
  if (!request) return <IcebergOverviewPage data={data} onNavigate={onNavigate} />;
  const page = pageMatches(data.currentPage, request) ? data.currentPage : null;
  const projected = projectedPage(page, request);
  const selected = selectedItem(route, page);
  const title = icebergRouteTitle(route, t);
  const purpose = routePurpose(route, t);
  const emblem = routeEmblem(route);
  const pending = data.currentPagePending !== null;
  const coverage = pageCoverage(
    projected,
    data.currentPageError
      ? { kind: "notRetained", reason: data.currentPageError }
      : pending
        ? { kind: "pending" }
        : { kind: "notApplicable", reason: t("iceberg.collectionEmpty") },
  );
  const rows = projected
    ? icebergAccountRows(projected.items, request, { t, formats, onNavigate })
    : [];
  const rowPage: BoundedPage<AccountRow> | null = projected
    ? { ...projected, items: rows }
    : null;
  // A Route can name a row the retained window does not hold — after a re-bind,
  // or on a deep link into a later window. Falling back to the generic listing
  // subject silently answered a question nobody asked.
  const addressesMissingRow = selectedReference(route) !== null && selected === null;
  const activeRawReference = data.retainedValue?.valueRef ?? null;
  const activeRawRow = rows.find((row) => row.rawReference === activeRawReference) ?? null;

  return (
    <AccountGridPage
      className={`iceberg-account-page is-${request.kind}`}
      identity={selected
        ? (
            <AccountSubjectBar
              icon={emblem.icon}
              tone={emblem.tone}
              kind={t("iceberg.boundSnapshotKind")}
              name={itemEvidence(selected, t, formats)}
              address={itemKey(selected)}
            />
          )
        : (
            <AccountSubjectBar
              icon={emblem.icon}
              tone={emblem.tone}
              kind={t("iceberg.boundSnapshotKind")}
              name={title}
              address={purpose}
            />
          )}
      // The Snapshot's own totals, as the wholes this listing's rows are parts
      // of. Absent until the Overview lands, because a strip of blanks would
      // say less than no strip at all.
      claims={data.overview
        ? icebergTableClaims({ overview: data.overview, formats, t })
        : undefined}
      boundary={data.overview
        ? (
            <IcebergQueryBoundary
              query={data.overview.query}
              error={data.currentPageError
                ?? (addressesMissingRow ? t("iceberg.addressedOutsideWindow") : null)}
            />
          )
        : undefined}
    >
      {selected && (
        <AccountCard
          id="iceberg-selected-item"
          icon={emblem.icon}
          tone={emblem.tone}
          className="is-wide"
          title={itemEvidence(selected, t, formats)}
          bodyKind="facts"
          coverage={{ kind: "complete", retained: 1 }}
          provenance="decoderNative"
        >
          <AccountFacts
            label={itemEvidence(selected, t, formats)}
            rows={itemFacts(selected, t, formats)}
          />
        </AccountCard>
      )}

      {/* The collection stays a peer of the addressed item and keeps every
        * row's drill: the card above is the page's subject, and a subject is
        * not a member of its own collection's coverage. */}
      <AccountCard
        id={`iceberg-${request.kind}-collection`}
        wide={!selected}
        className={selected ? "is-wide" : undefined}
        icon={emblem.icon}
        tone={emblem.tone}
        title={title}
        bodyKind="collection"
        question={t("iceberg.accountQuestion")}
        coverage={coverage}
        cut={collectionCut(coverage, rowPage)}
        provenance="decoderNative"
        actions={pending
          ? (
              <span className="loading-label" role="status" aria-busy="true">
                <Spinner /> {t("iceberg.accountPageReplacing")}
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
                    evidence: t("iceberg.ledgerEvidence"),
                    provenance: t("iceberg.ledgerProvenance"),
                    actions: t("iceberg.ledgerActions"),
                    openEvidence: (evidence) => t("iceberg.openLedgerEvidence", { evidence }),
                    notReported: t("inspector.notReported"),
                    rawValue: {
                      label: t("iceberg.rawValueAction"),
                      title: (evidence) => t("iceberg.openRawValue", { evidence }),
                    },
                  },
                  formats,
                  disabled: pending,
                  activeRawReference,
                  onOpenRawValue: (valueRef) => void actions.loadRetainedValue({
                    valueRef,
                    offset: 0,
                    length: RETAINED_VALUE_WINDOW_BYTES,
                  }),
                })}
                rowKey={(row) => row.key}
                emptyLabel={t("iceberg.noEvidence")}
                // A window being replaced offers no second move until the first
                // one lands, so the Pager disables itself rather than queueing.
                busy={pending}
                onPageChange={(offset) => void actions.loadRevisionPage({ ...request, offset })}
              />
            )
          : undefined}
      </AccountCard>

      <IcebergRetainedValueView
        data={data}
        actions={actions}
        // On the retained-value Route the window IS the page's subject; on a
        // listing it belongs to whichever row the reader opened, and null
        // deliberately hides bytes retained for another page.
        expectedReference={route.page === "retained-value"
          ? route.valueRef
          : activeRawRow?.rawReference ?? null}
        evidenceLabel={route.page === "retained-value"
          ? data.retainedValue?.label
          : activeRawRow?.evidence}
      />
    </AccountGridPage>
  );
}

export function IcebergFileIdentityPage({
  data,
  route,
  children,
  onOpenMember,
  onInspectMember,
}: {
  data: IcebergInspectorData;
  route: Extract<IcebergTableRoute, { page: "file-identity" }>;
  children?: ReactNode;
  onOpenMember?(): void;
  onInspectMember?(): void;
}) {
  const { formats, t } = useI18n();
  const identity = data.currentPage?.kind === "fileIdentities"
    ? data.currentPage.items.find((item): item is IcebergFileIdentityItem => (
        item.kind === "fileIdentity" && item.fileIdentityRef === route.identityRef
      ))
    : undefined;
  const content = identity?.content ?? route.content;
  return (
    <AccountGridPage
      className="iceberg-file-identity-page"
      identity={(
        <AccountSubjectBar
          icon="dataFile"
          tone="data-file"
          kind={content === "data" ? t("iceberg.dataFileKind") : t("iceberg.deleteFileKind")}
          name={route.fileName ?? route.identityRef}
          address={route.identityRef}
          tags={content && content !== "data"
            ? <Tag tone="warning">{t("iceberg.physicalDeleteRows")}</Tag>
            : undefined}
        />
      )}
      actions={route.fileRef ? (
        <>
          {onInspectMember && (
            <AccountAction
              kind="reveal"
              label={t("iceberg.inspectMember")}
              onInvoke={onInspectMember}
            />
          )}
          {onOpenMember && (
            <AccountAction
              kind="openTab"
              label={t("iceberg.openMemberAsTarget")}
              onInvoke={onOpenMember}
            />
          )}
        </>
      ) : undefined}
      claims={icebergMemberClaims({ identity: identity ?? null, formats, t })}
    >
      <AccountCard
        id="iceberg-file-identity"
        icon="dataFile"
        tone="data"
        wide
        title={t("iceberg.fileIdentityTitle")}
        bodyKind="facts"
        coverage={identity
          ? { kind: "complete", retained: 1 }
          : {
              kind: "notRetained",
              reason: data.currentPageError ?? t("iceberg.identityOutsideWindow"),
            }}
        provenance="decoderNative"
      >
        {identity ? (
          <AccountFacts
            label={t("iceberg.fileIdentityTitle")}
            rows={itemFacts(identity, t, formats)}
          />
        ) : undefined}
      </AccountCard>
      {children}
    </AccountGridPage>
  );
}

function IcebergPendingPage({ title, data }: { title: string; data: IcebergInspectorData }) {
  const { t } = useI18n();
  return (
    <AccountGridPage
      className="iceberg-pending-page"
      identity={(
        <AccountSubjectBar
          icon="iceberg"
          tone="snapshot"
          kind={t("iceberg.tableKind")}
          name={title}
        />
      )}
    >
      <AccountCard
        id="iceberg-pending"
        icon="snapshot"
        tone="snapshot"
        wide
        title={title}
        bodyKind="none"
        coverage={data.revisionRootError
          ? { kind: "notRetained", reason: data.revisionRootError }
          : { kind: "pending" }}
      />
    </AccountGridPage>
  );
}

/** The bounded byte window behind whichever retained value the page addresses. */
function IcebergRetainedValueView({
  data,
  actions,
  expectedReference,
  evidenceLabel,
}: {
  data: IcebergInspectorData;
  actions: IcebergInspectorActions;
  expectedReference: string | null;
  evidenceLabel?: string;
}) {
  const { formats, t } = useI18n();
  const retained = data.retainedValue;
  if (!expectedReference) return null;
  if (retained && retained.valueRef !== expectedReference) return null;
  if (!retained && !data.retainedValuePending && !data.retainedValueError) return null;
  const subject = evidenceLabel ?? retained?.label ?? expectedReference;
  const bytes = retained
    ? {
        kind: retained.mediaType,
        bytesBase64: retained.bytesBase64,
        offset: safeDecimal(retained.offset) ?? 0,
        total: safeDecimal(retained.totalBytes) ?? 0,
      }
    : null;
  // The encoding the window line states must be the one the card actually
  // rendered. Deciding it twice is how a header came to say UTF-8 over a
  // Base64 payload.
  const payload = bytes ? projectRetainedValuePresentation(bytes.bytesBase64) : null;
  const detail = retained
    ? t("iceberg.retainedValueWindow", {
        kind: retained.mediaType,
        start: decimalDisplay(retained.offset, formats),
        end: decimalDisplay(retained.nextOffset ?? retained.totalBytes, formats),
        total: decimalDisplay(retained.totalBytes, formats),
        encoding: payload?.encoding === "utf8"
          ? t("iceberg.retainedValueUtf8")
          : t("iceberg.retainedValueBase64"),
      })
    : subject;
  return (
    <RetainedValueCard
      id="iceberg-retained-value"
      copy={{
        title: t("iceberg.retainedValueCardTitle"),
        question: t("iceberg.retainedValueSubject", { evidence: subject, detail }),
        ariaLabel: t("iceberg.retainedValuePayload", { evidence: subject }),
        loading: t("iceberg.retainedValueLoading"),
        retry: t("iceberg.retryRetainedProjection"),
        unavailable: t("iceberg.retainedValueUnavailable"),
      }}
      bytes={bytes}
      pending={data.retainedValuePending}
      error={data.retainedValueError}
      onRetry={() => void actions.loadRetainedValue({
        valueRef: expectedReference,
        offset: 0,
        length: RETAINED_VALUE_WINDOW_BYTES,
      })}
    />
  );
}

/** Table-provider eligibility and public Query selection are separate facts. */
function IcebergQueryBoundary({
  query,
  error = null,
}: {
  query: IcebergTableOverview["query"];
  error?: string | null;
}) {
  const { t } = useI18n();
  return (
    <AccountBoundary
      scope={t("iceberg.queryAvailabilityScope")}
      reads={[{
        term: t("iceberg.queryState"),
        rank: "lead",
        value: {
          kind: "status",
          label: query.status === "disabled"
            ? t("iceberg.queryDisabled")
            : t("iceberg.queryEnabled"),
          tone: query.status === "disabled" ? "warning" : "positive",
        },
      }, ...(!BUILD_QUERY ? [{
        term: t("query.publicBuildState"),
        value: {
          kind: "status" as const,
          label: t("query.publicBuildOmitted"),
          tone: "warning" as const,
        },
      }] : []), ...(query.status === "disabled"
        ? [{
            term: t("iceberg.dependencyGate"),
            value: { kind: "text" as const, value: query.reason },
          }]
        : [])]}
      warnings={error ? [error] : []}
      warningsOpen={Boolean(error)}
    />
  );
}

/** The window the retained-value Route already reads, restated for row actions. */
const RETAINED_VALUE_WINDOW_BYTES = 65_536;

function boundSnapshotRows(
  overview: IcebergTableOverview,
  t: Translate,
  formats: Formats,
): EvidenceRow[] {
  const snapshot = overview.boundSnapshot;
  return [
    {
      term: t("iceberg.snapshotId"),
      rank: "lead",
      value: { kind: "code", value: snapshot.snapshotId },
    },
    { term: t("iceberg.sequenceNumber"), value: { kind: "code", value: snapshot.sequenceNumber } },
    { term: t("iceberg.schemaId"), value: { kind: "count", value: snapshot.schemaId } },
    { term: t("iceberg.operation"), value: { kind: "chips", values: [snapshot.operation] } },
    {
      term: t("iceberg.parentSnapshot"),
      rank: "trace",
      value: snapshot.parentSnapshotId === null
        ? { kind: "missing", label: t("iceberg.noParentSnapshot") }
        : { kind: "code", value: snapshot.parentSnapshotId },
    },
    {
      term: t("iceberg.reference"),
      rank: "trace",
      value: { kind: "code", value: snapshot.reference },
    },
    {
      term: t("iceberg.committedAt"),
      rank: "trace",
      value: timestampValue(snapshot.timestampMs, formats, t),
    },
    {
      term: t("iceberg.manifestListLocation"),
      rank: "trace",
      value: { kind: "code", value: snapshot.manifestListLocation },
    },
    {
      term: t("iceberg.summaryEntries"),
      rank: "trace",
      value: numericReading(snapshot.summaryEntries, "count", t("inspector.notReported")),
    },
  ];
}

function metadataAuthorityRows(
  overview: IcebergTableOverview,
  t: Translate,
): EvidenceRow[] {
  return [
    {
      term: t("iceberg.metadataJson"),
      rank: "lead",
      value: { kind: "code", value: overview.metadataLocation },
    },
    { term: t("iceberg.tableLocation"), value: { kind: "code", value: overview.tableLocation } },
    {
      term: t("iceberg.formatVersion"),
      value: {
        kind: "text",
        value: t("iceberg.formatVersionValue", { version: String(overview.formatVersion) }),
      },
    },
    {
      term: t("iceberg.tableUuid"),
      rank: "trace",
      value: { kind: "code", value: overview.boundSnapshot.tableUuid },
    },
    {
      term: t("iceberg.metadataSha256"),
      rank: "trace",
      value: { kind: "code", value: overview.boundSnapshot.metadataSha256 },
    },
  ];
}

/**
 * One retained item as a ledger row: what it is evidence of, every reading it
 * reports, and where the reader can go from it.
 */
function icebergAccountRows(
  items: readonly IcebergPageItem[],
  request: IcebergPageRequest,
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
    const evidence = itemEvidence(item, t, formats);
    switch (item.kind) {
      case "snapshotSummary":
        return {
          key: itemKey(item),
          evidence,
          readings: [{
            term: t("iceberg.value"),
            rank: "lead",
            value: { kind: "code", value: item.value },
          }],
        };
      case "schemaField":
        return {
          key: itemKey(item),
          evidence,
          readings: [
            {
              term: t("iceberg.fieldType"),
              rank: "lead",
              value: { kind: "code", value: describeFieldType(item.fieldType) },
            },
            {
              term: t("iceberg.fieldRole"),
              value: {
                kind: "rendered",
                label: item.identifier
                  ? t("iceberg.identifierField")
                  : item.required
                    ? t("iceberg.fieldRequired")
                    : t("iceberg.fieldOptional"),
                content: (
                  <Tag tone={item.identifier ? "accent" : item.required ? "positive" : "neutral"}>
                    {item.identifier
                      ? t("iceberg.identifierField")
                      : item.required
                        ? t("iceberg.fieldRequired")
                        : t("iceberg.fieldOptional")}
                  </Tag>
                ),
              },
            },
          ],
        };
      case "partitionSpec":
        return {
          key: itemKey(item),
          evidence,
          readings: [
            {
              term: t("iceberg.fieldCount"),
              rank: "lead",
              value: { kind: "count", value: item.fields.length },
            },
            {
              term: t("iceberg.transforms"),
              value: item.fields.length > 0
                ? { kind: "chips", values: item.fields.map((field) => field.transform) }
                : { kind: "missing", label: absent },
            },
            {
              term: t("iceberg.defaultSpec"),
              rank: "trace",
              value: { kind: "text", value: String(item.isDefault) },
            },
          ],
        };
      case "sortOrder":
        return {
          key: itemKey(item),
          evidence,
          readings: [
            {
              term: t("iceberg.fieldCount"),
              rank: "lead",
              value: { kind: "count", value: item.fields.length },
            },
            {
              term: t("iceberg.transforms"),
              value: item.fields.length > 0
                ? {
                    kind: "chips",
                    values: item.fields.map((field) => `${field.transform} ${field.direction}`),
                  }
                : { kind: "missing", label: absent },
            },
            {
              term: t("iceberg.defaultSpec"),
              rank: "trace",
              value: { kind: "text", value: String(item.isDefault) },
            },
          ],
        };
      case "manifestOccurrence":
        return {
          key: itemKey(item),
          evidence,
          readings: [
            { term: t("iceberg.content"), rank: "lead", value: contentValue(item.content, t) },
            { term: t("iceberg.manifestBytes"), value: bytes(item.manifestLength) },
            {
              term: t("iceberg.addedSnapshot"),
              rank: "trace",
              value: { kind: "code", value: item.addedSnapshotId },
            },
            {
              term: t("iceberg.sequenceNumber"),
              rank: "trace",
              value: { kind: "code", value: item.sequenceNumber },
            },
          ],
          onActivate: () => onNavigate(routeForIcebergManifestOccurrence(item, request)),
        };
      case "manifestArtifact":
        return {
          key: itemKey(item),
          evidence,
          readings: [
            { term: t("iceberg.entryCount"), rank: "lead", value: count(item.entryCount) },
            { term: t("iceberg.content"), value: contentValue(item.content, t) },
            { term: t("iceberg.manifestBytes"), value: bytes(item.byteLength) },
          ],
          rawReference: item.retainedValueRef,
          onActivate: () => onNavigate(routeForIcebergManifestArtifact(item, request)),
        };
      case "manifestEntry":
        return {
          key: itemKey(item),
          evidence,
          readings: [
            { term: t("iceberg.status"), rank: "lead", value: statusValue(item.status, t) },
            { term: t("iceberg.content"), value: contentValue(item.content, t) },
            { term: t("iceberg.fileFormat"), value: formatValue(item.fileFormat, t) },
            { term: t("iceberg.recordCount"), value: count(item.recordCount) },
            { term: t("iceberg.fileBytes"), value: bytes(item.fileSizeInBytes) },
          ],
          onActivate: () => onNavigate(routeForIcebergManifestEntry(item, request)),
          // The entry names an identity; reaching it from here is the whole
          // reason the reference is on the row.
          actions: [{
            key: "reveal-identity",
            label: t("iceberg.revealIdentity"),
            onInvoke: () => onNavigate({
              root: "file",
              file: icebergRoute({
                page: "file-identity",
                identityRef: item.fileIdentityRef,
                fileRef: null,
                fileFormat: item.fileFormat,
                content: item.content,
                within: null,
                physical: null,
              }),
            }),
          }],
        };
      case "fileIdentity":
        return {
          key: itemKey(item),
          evidence,
          readings: [
            {
              term: t("iceberg.membership"),
              rank: "lead",
              value: membershipValue(item.membership, t),
            },
            { term: t("iceberg.content"), value: contentValue(item.content, t) },
            { term: t("iceberg.fileFormat"), value: formatValue(item.fileFormat, t) },
            { term: t("iceberg.recordCount"), value: count(item.recordCount) },
            { term: t("iceberg.fileBytes"), value: bytes(item.fileSizeInBytes) },
            {
              term: t("iceberg.liveOccurrences"),
              rank: "trace",
              value: count(item.liveOccurrences),
            },
          ],
          onActivate: () => onNavigate(routeForIcebergFileIdentity(item, request)),
        };
      case "retainedValue":
        return {
          key: itemKey(item),
          evidence,
          readings: [
            { term: t("iceberg.byteLength"), rank: "lead", value: bytes(item.byteLength) },
            { term: t("iceberg.mediaType"), value: { kind: "code", value: item.mediaType } },
          ],
          rawReference: item.valueRef,
          onActivate: () => onNavigate(routeForIcebergRetainedValue(item, request)),
        };
    }
  });
}

function projectedPage(
  page: IcebergPage | null,
  request: IcebergPageRequest,
): BoundedPage<IcebergPageItem> | null {
  if (!page) return null;
  const offset = safeDecimal(page.offset);
  const total = safeDecimal(page.total);
  if (offset === null || total === null) return null;
  return { offset, total, limit: request.limit, items: page.items };
}

function pageMatches(page: IcebergPage | null, request: IcebergPageRequest): boolean {
  return Boolean(page
    && page.kind === request.kind
    && page.parentRef === request.parentRef
    && BigInt(page.offset) === (
      BigInt(request.offset) > BigInt(page.total) ? BigInt(page.total) : BigInt(request.offset)
    ));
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

function timestampValue(
  timestampMs: string,
  formats: Formats,
  t: Translate,
): EvidenceValue {
  const parsed = Number(timestampMs);
  if (!Number.isSafeInteger(parsed)) {
    return { kind: "missing", label: t("inspector.notReported") };
  }
  return { kind: "text", value: formats.sourceDateTime(new Date(parsed).toISOString()) };
}

/** The retained row a Route names, or null when the Route names none. */
function selectedReference(route: IcebergTableRoute): string | null {
  if (route.page === "manifest-occurrence") return route.occurrenceRef;
  if (route.page === "manifest-entry") return route.entryRef;
  if (route.page === "file-identity") return route.identityRef;
  if (route.page === "retained-value") return route.valueRef;
  return null;
}

function selectedItem(route: IcebergTableRoute, page: IcebergPage | null): IcebergPageItem | null {
  if (!page) return null;
  return page.items.find((item) => (
    (route.page === "manifest-occurrence" && item.kind === "manifestOccurrence"
      && item.occurrenceRef === route.occurrenceRef)
    || (route.page === "manifest-entry" && item.kind === "manifestEntry"
      && item.entryRef === route.entryRef)
    || (route.page === "file-identity" && item.kind === "fileIdentity"
      && item.fileIdentityRef === route.identityRef)
    || (route.page === "retained-value" && item.kind === "retainedValue"
      && item.valueRef === route.valueRef)
  )) ?? null;
}

/**
 * One typed partition value, exactly as the metadata recorded it.
 *
 * A bound that reads "above max" is a real reading from the Iceberg spec, not
 * a missing value, so it is stated in words rather than collapsed into an em
 * dash. Binary keeps its length instead of a decoded guess.
 */
function typedValueLabel(value: IcebergTypedValue, t: Translate): string {
  switch (value.kind) {
    case "null": return t("iceberg.value.null");
    case "boolean": return String(value.value);
    case "decimal":
    case "float":
    case "text": return value.value;
    case "binaryBase64":
      return t("iceberg.value.binary", { bytes: String(value.value.length) });
    case "aboveMax": return t("iceberg.value.aboveMax");
    case "belowMin": return t("iceberg.value.belowMin");
    case "unsupported": return t("iceberg.value.unsupported", { value: value.value });
  }
}

/**
 * The per-column metrics a Manifest entry carries.
 *
 * Stated as arity rather than as the bounds themselves: a lower bound is
 * per-column binary this page has no schema to decode against, and printing
 * base64 beside a column id would be evidence nobody can read. The counts say
 * how much of the summary the writer recorded, which is the reading a reader
 * can act on.
 */
function metricRows(metrics: IcebergMetricSummary, t: Translate): EvidenceRow[] {
  const declared: Array<[string, number]> = [
    [t("iceberg.metricColumnSizes"), metrics.columnSizes.length],
    [t("iceberg.metricValueCounts"), metrics.valueCounts.length],
    [t("iceberg.metricNullCounts"), metrics.nullValueCounts.length],
    [t("iceberg.metricBounds"), metrics.lowerBounds.length + metrics.upperBounds.length],
  ];
  const rows: EvidenceRow[] = declared
    .filter(([, value]) => value > 0)
    .map(([term, value]) => ({ term, rank: "trace", value: { kind: "count", value } }));
  if (metrics.equalityIds.length > 0) {
    rows.push({
      term: t("iceberg.metricEqualityIds"),
      rank: "trace",
      value: { kind: "chips", values: metrics.equalityIds.map(String) },
    });
  }
  if (metrics.sortOrderId !== null) {
    rows.push({
      term: t("iceberg.sortOrdersTitle"),
      rank: "trace",
      value: { kind: "count", value: metrics.sortOrderId },
    });
  }
  return rows;
}

function partitionLabel(
  partition: readonly IcebergPartitionValue[],
  t: Translate,
): EvidenceValue {
  if (partition.length === 0) {
    return { kind: "missing", label: t("iceberg.unpartitionedEntry") };
  }
  return {
    kind: "chips",
    values: partition.map((field) => `${field.name}=${typedValueLabel(field.value, t)}`),
  };
}

function itemKey(item: IcebergPageItem): string {
  switch (item.kind) {
    case "snapshotSummary": return item.key;
    case "schemaField": return `schema:${item.fieldId}`;
    case "partitionSpec": return `spec:${item.specId}`;
    case "sortOrder": return `sort:${item.orderId}`;
    case "manifestOccurrence": return item.occurrenceRef;
    case "manifestArtifact": return item.manifestRef;
    case "manifestEntry": return item.entryRef;
    case "fileIdentity": return item.fileIdentityRef;
    case "retainedValue": return item.valueRef;
  }
}

/** What a row is evidence of, in the nouns the format actually uses. */
function itemEvidence(item: IcebergPageItem, t: Translate, formats: Formats): string {
  switch (item.kind) {
    case "snapshotSummary": return item.key;
    case "schemaField": return `${formats.number(item.fieldId)} · ${item.name}`;
    case "partitionSpec": return `${t("iceberg.partitionSpecsTitle")} ${formats.number(item.specId)}`;
    case "sortOrder": return `${t("iceberg.sortOrdersTitle")} ${item.orderId}`;
    case "manifestOccurrence": return t("iceberg.occurrenceLabel", { ordinal: item.ordinal });
    case "manifestArtifact":
      return item.manifestLocation.split("/").pop() ?? item.manifestRef;
    case "manifestEntry": return t("iceberg.entryLabel", { ordinal: item.ordinal });
    case "fileIdentity": return item.location.split("/").pop() ?? item.fileIdentityRef;
    case "retainedValue": return item.label;
  }
}

function itemFacts(item: IcebergPageItem, t: Translate, formats: Formats): EvidenceRow[] {
  const absent = t("inspector.notReported");
  const count = (raw: string | null): EvidenceValue => numericReading(raw, "count", absent);
  const bytes = (raw: string | null): EvidenceValue => numericReading(raw, "bytes", absent);
  switch (item.kind) {
    case "snapshotSummary":
      return [{ term: item.key, rank: "lead", value: { kind: "code", value: item.value } }];
    case "schemaField":
      return [
        { term: t("iceberg.fieldType"), rank: "lead", value: { kind: "code", value: describeFieldType(item.fieldType) } },
        { term: t("iceberg.fieldRole"), value: { kind: "text", value: item.identifier ? t("iceberg.identifierField") : item.required ? t("iceberg.fieldRequired") : t("iceberg.fieldOptional") } },
        {
          term: t("iceberg.fieldDoc"),
          value: item.doc
            ? { kind: "text", value: item.doc }
            : { kind: "missing", label: absent },
        },
      ];
    case "partitionSpec":
      return [
        { term: t("iceberg.fieldCount"), rank: "lead", value: { kind: "count", value: item.fields.length } },
        {
          term: t("iceberg.sourceField"),
          value: item.fields.length > 0
            ? {
                kind: "chips",
                values: item.fields.map((field) => `${field.name}: ${field.transform}(${field.sourceId})`),
              }
            : { kind: "missing", label: absent },
        },
        { term: t("iceberg.defaultSpec"), rank: "trace", value: { kind: "text", value: String(item.isDefault) } },
      ];
    case "sortOrder":
      return [
        { term: t("iceberg.fieldCount"), rank: "lead", value: { kind: "count", value: item.fields.length } },
        {
          term: t("iceberg.sourceField"),
          value: item.fields.length > 0
            ? {
                kind: "chips",
                values: item.fields.map((field) => (
                  `${field.sourceId} · ${field.transform} ${field.direction} ${field.nullOrder}`
                )),
              }
            : { kind: "missing", label: absent },
        },
        { term: t("iceberg.defaultSpec"), rank: "trace", value: { kind: "text", value: String(item.isDefault) } },
      ];
    case "manifestOccurrence":
      return [
        { term: t("iceberg.manifestLocation"), rank: "lead", value: { kind: "code", value: item.manifestLocation } },
        { term: t("iceberg.content"), value: contentValue(item.content, t) },
        { term: t("iceberg.manifestBytes"), value: bytes(item.manifestLength) },
        { term: t("iceberg.addedFiles"), value: count(item.addedFilesCount) },
        { term: t("iceberg.existingFiles"), value: count(item.existingFilesCount) },
        { term: t("iceberg.deletedFiles"), value: count(item.deletedFilesCount) },
        { term: t("iceberg.addedRows"), value: count(item.addedRowsCount) },
        { term: t("iceberg.existingRows"), value: count(item.existingRowsCount) },
        { term: t("iceberg.deletedRows"), value: count(item.deletedRowsCount) },
        {
          term: t("iceberg.partitionSummaries"),
          value: { kind: "count", value: item.partitions.length },
        },
        { term: t("iceberg.partitionSpecId"), rank: "trace", value: { kind: "count", value: item.partitionSpecId } },
        { term: t("iceberg.sequenceNumber"), rank: "trace", value: { kind: "code", value: item.sequenceNumber } },
        { term: t("iceberg.minSequenceNumber"), rank: "trace", value: { kind: "code", value: item.minSequenceNumber } },
        { term: t("iceberg.addedSnapshot"), rank: "trace", value: { kind: "code", value: item.addedSnapshotId } },
        { term: t("iceberg.manifestRef"), rank: "trace", value: { kind: "code", value: item.manifestRef } },
      ];
    case "manifestArtifact":
      return [
        { term: t("iceberg.entryCount"), rank: "lead", value: count(item.entryCount) },
        { term: t("iceberg.manifestLocation"), value: { kind: "code", value: item.manifestLocation } },
        { term: t("iceberg.content"), value: contentValue(item.content, t) },
        { term: t("iceberg.manifestBytes"), value: bytes(item.byteLength) },
        { term: t("iceberg.schemaOfArtifact"), rank: "trace", value: { kind: "count", value: item.schemaId } },
        { term: t("iceberg.partitionSpecId"), rank: "trace", value: { kind: "count", value: item.partitionSpecId } },
        { term: t("iceberg.sha256"), rank: "trace", value: { kind: "code", value: item.sha256 } },
      ];
    case "manifestEntry":
      return [
        { term: t("iceberg.status"), rank: "lead", value: statusValue(item.status, t) },
        { term: t("iceberg.partitionValues"), value: partitionLabel(item.partition, t) },
        { term: t("iceberg.content"), value: contentValue(item.content, t) },
        { term: t("iceberg.fileFormat"), value: formatValue(item.fileFormat, t) },
        { term: t("iceberg.recordCount"), value: count(item.recordCount) },
        { term: t("iceberg.fileBytes"), value: bytes(item.fileSizeInBytes) },
        ...metricRows(item.metrics, t),
        {
          term: t("iceberg.snapshotOfEntry"),
          rank: "trace",
          value: item.snapshotId
            ? { kind: "code", value: item.snapshotId }
            : { kind: "missing", label: absent },
        },
        {
          term: t("iceberg.sequenceNumber"),
          rank: "trace",
          value: item.sequenceNumber
            ? { kind: "code", value: item.sequenceNumber }
            : { kind: "missing", label: absent },
        },
        {
          term: t("iceberg.fileSequenceNumber"),
          rank: "trace",
          value: item.fileSequenceNumber
            ? { kind: "code", value: item.fileSequenceNumber }
            : { kind: "missing", label: absent },
        },
      ];
    case "fileIdentity":
      return [
        { term: t("iceberg.membership"), rank: "lead", value: membershipValue(item.membership, t) },
        { term: t("iceberg.location"), value: { kind: "code", value: item.location } },
        { term: t("iceberg.content"), value: contentValue(item.content, t) },
        { term: t("iceberg.fileFormat"), value: formatValue(item.fileFormat, t) },
        { term: t("iceberg.recordCount"), value: count(item.recordCount) },
        { term: t("iceberg.fileBytes"), value: bytes(item.fileSizeInBytes) },
        // A delete file that never names the data file it deletes from cannot
        // be acted on, which is exactly what the "physical delete rows" tag
        // above it invites the reader to do.
        {
          term: t("iceberg.referencedDataFile"),
          value: item.referencedDataFile
            ? { kind: "code", value: item.referencedDataFile }
            : { kind: "missing", label: t("iceberg.noReferencedDataFile") },
        },
        { term: t("iceberg.contentOffset"), rank: "trace", value: bytes(item.contentOffset) },
        { term: t("iceberg.contentSize"), rank: "trace", value: bytes(item.contentSizeInBytes) },
        { term: t("iceberg.liveOccurrences"), rank: "trace", value: count(item.liveOccurrences) },
        { term: t("iceberg.deletedOccurrences"), rank: "trace", value: count(item.deletedOccurrences) },
      ];
    case "retainedValue":
      return [
        { term: t("iceberg.byteLength"), rank: "lead", value: bytes(item.byteLength) },
        { term: t("iceberg.mediaType"), value: { kind: "code", value: item.mediaType } },
        { term: t("iceberg.sha256"), rank: "trace", value: { kind: "code", value: item.sha256 } },
      ];
  }
  void formats;
}

/**
 * A field type exactly as the metadata declared it. Primitives arrive as their
 * own name; a nested type arrives as its structure, and restating that
 * structure verbatim is the only honest rendering of it here.
 */
function describeFieldType(fieldType: unknown): string {
  return typeof fieldType === "string" ? fieldType : JSON.stringify(fieldType);
}

function contentValue(
  content: "data" | "deletes" | "positionDeletes" | "equalityDeletes",
  t: Translate,
): EvidenceValue {
  return { kind: "chips", values: [t(`iceberg.content.${content}` as const)] };
}

function formatValue(
  fileFormat: "parquet" | "orc" | "avro" | "puffin",
  t: Translate,
): EvidenceValue {
  return { kind: "chips", values: [t(`iceberg.format.${fileFormat}` as const)] };
}

/**
 * Status and membership carry a judgement about the evidence rather than naming
 * a thing, so they keep a tone: an entry the Snapshot deleted and an identity
 * two Manifests disagree about are not neutral readings.
 */
function statusValue(
  status: "added" | "existing" | "deleted",
  t: Translate,
): EvidenceValue {
  const label = t(`iceberg.status.${status}` as const);
  return {
    kind: "rendered",
    label,
    content: (
      <Tag tone={status === "deleted" ? "warning" : status === "added" ? "positive" : "neutral"}>
        {label}
      </Tag>
    ),
  };
}

function membershipValue(
  membership: "active" | "deletedOnly" | "conflict",
  t: Translate,
): EvidenceValue {
  const label = t(`iceberg.membership.${membership}` as const);
  return {
    kind: "rendered",
    label,
    content: (
      <Tag tone={membership === "conflict" ? "warning" : membership === "active" ? "positive" : "neutral"}>
        {label}
      </Tag>
    ),
  };
}

export function icebergRouteTitle(route: IcebergTableRoute, t: Translate): string {
  switch (route.page) {
    case "bound-snapshot": return t("iceberg.snapshotSummaryTitle");
    case "schema": return t("iceberg.schemaTitle");
    case "partition-specs": return t("iceberg.partitionSpecsTitle");
    case "sort-orders": return t("iceberg.sortOrdersTitle");
    case "manifest-occurrences": return t("iceberg.manifestOccurrencesTitle");
    case "manifest-artifacts": return t("iceberg.manifestArtifactsTitle");
    case "manifest-occurrence": return t("iceberg.manifestOccurrenceTitle");
    case "manifest": return t("iceberg.manifestEntriesTitle");
    case "manifest-entry": return t("iceberg.manifestEntryTitle");
    case "file-identities": return t("iceberg.fileIdentitiesTitle");
    case "file-identity": return t("iceberg.fileIdentityTitle");
    case "retained-value": return t("iceberg.retainedValuesTitle");
    case "overview": return t("iceberg.overviewTitle");
  }
}

/** Which stable account this route's listing sits under, in words. */
function routePurpose(route: IcebergTableRoute, t: Translate): string | undefined {
  const destination = icebergDestinationForPage(route);
  if (!destination) return undefined;
  switch (destination) {
    case "iceberg-snapshot": return t("iceberg.boundSnapshotSubtitle");
    case "iceberg-schema": return t("iceberg.metadataLineageSubtitle");
    case "iceberg-partition-specs":
    case "iceberg-sort-orders": return t("iceberg.metadataLineageSubtitle");
    case "iceberg-occurrences":
    case "iceberg-artifacts": return t("iceberg.metadataLineageSubtitle");
    case "iceberg-files": return t("iceberg.currentStateSubtitle");
    case "iceberg-retained-values": return t("iceberg.metadataAuthoritySubtitle");
  }
}

function routeEmblem(route: IcebergTableRoute): {
  icon: "snapshot" | "schema" | "manifest" | "dataFile" | "evidence";
  tone: "snapshot" | "schema" | "manifest" | "data" | "file";
} {
  if (route.page === "schema" || route.page === "partition-specs" || route.page === "sort-orders") {
    return { icon: "schema", tone: "schema" };
  }
  if (route.page.startsWith("manifest")) return { icon: "manifest", tone: "manifest" };
  if (route.page === "file-identities" || route.page === "file-identity") {
    return { icon: "dataFile", tone: "data" };
  }
  if (route.page === "retained-value") return { icon: "evidence", tone: "file" };
  return { icon: "snapshot", tone: "snapshot" };
}

/** Kept for the coverage the pending Overview declares. */
export type { AccountCoverage };
