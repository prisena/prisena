import type {
  BoundedPage,
  PaimonAccountDrills,
  PaimonAccountPage,
  PaimonAccountPageKind,
  PaimonAccountCoverage,
  PaimonCurrentRevisionSectionKey,
  PaimonCurrentRevisionRoot,
  PaimonCausalLimit,
  PaimonChangelogEntryItem,
  PaimonEvidenceProvenance,
  PaimonInspectorActions,
  PaimonInspectorData,
  PaimonDataFileIdentityItem,
  PaimonDeletionVectorItem,
  PaimonManifestEntryItem,
  PhysicalArtifactCapability,
} from "../../types";
import type { ReactNode } from "react";
import { useI18n } from "../../i18n";
import { formatPaimonPartitionValues } from "../../workbench/paimonCurrentRevisionState";
import { AccountAction } from "../primitives/AccountAction";
import { AccountCard, useAccountCardOwnsPage } from "../primitives/AccountCard";
import {
  AccountBoundary,
  AccountGridPage,
  AccountSubjectBar,
} from "../primitives/AccountGridPage";
import {
  coverageHasEvidence,
  type AccountClaim,
  type AccountCoverage,
  type AccountProvenance,
} from "../primitives/accountEvidence";
import type { OverviewDetailTone } from "../primitives/OverviewDetailCard";
import { DrillLink } from "../primitives/DrillLink";
import { Spinner } from "../primitives/Spinner";
import {
  AccountFacts,
  EvidenceValueView,
} from "../primitives/StructureLedger";
import type {
  EvidenceRank,
  EvidenceRow,
  EvidenceValue,
} from "../primitives/structureEvidence";
import { Tag, type TagTone } from "../primitives/Tag";
import { WorkbenchIcon, type WorkbenchIconName } from "../primitives/WorkbenchIcon";
import { VirtualTable, type VirtualColumn } from "../table/VirtualTable";
import {
  AccountCollection,
  GRID_CELL_ROWS,
  accountRowHeight,
  collectionCut,
  pageCoverage,
  pageHasRows,
} from "../table/AccountCollection";
import { evidenceColumns } from "../table/columns";
import { ReadonlyJsonCodeViewer } from "../code/ReadonlyJsonCodeViewer";
import {
  paimonTableClaims,
  revisionTotal,
} from "./PaimonStructureViews";

/**
 * The bound Revision's pages under the Account Grid (ADR-0075).
 *
 * Paimon's account vocabulary is where the grammar's coverage union came from,
 * so the mapping here is a translation rather than an interpretation: a section
 * the walk stopped short of is `notRetained` carrying the axis that stopped it,
 * a source that could not be read is `unavailable`, and two sources that
 * disagree are `conflict` — the one state that is dangerous rather than merely
 * incomplete.
 *
 * The account pages stop inverting master and detail. A route that addresses
 * one retained occurrence renders that occurrence as the page's subject and
 * keeps its parent collection below as an ordinary peer card, with every row's
 * drill intact: a card that IS the subject is simply not a member of the
 * collection's coverage, so nothing has to be stripped to avoid a self-link.
 */

const CURRENT_STATE_SECTION_ORDER: readonly PaimonCurrentRevisionSectionKey[] = [
  "activeFiles",
  "layout",
  "changelog",
  "indexes",
];

const QUALIFICATION_SECTION_ORDER: readonly PaimonCurrentRevisionSectionKey[] = [
  "deletionVectors",
  "providerInventory",
];

type Translate = ReturnType<typeof useI18n>["t"];
type Formats = ReturnType<typeof useI18n>["formats"];

export function PaimonCurrentRevisionView({
  data,
  actions,
  onOpenSnapshot,
  onOpenSchema,
  onOpenManifests,
  onOpenDataFiles,
  onOpenLayout,
  onOpenChangelog,
  onOpenIndexes,
}: {
  data: PaimonInspectorData;
  actions: PaimonInspectorActions;
  onOpenSnapshot?(): void;
  onOpenSchema?(): void;
  /** Each callback opens only the Account its own section names. */
  onOpenManifests?(): void;
  onOpenDataFiles?(): void;
  onOpenLayout?(): void;
  onOpenChangelog?(): void;
  onOpenIndexes?(): void;
}) {
  const { formats, t } = useI18n();
  const projection = data.sessionProjection;
  const root = projection.currentRevision;
  if (!root) {
    return (
      <PaimonRootPendingPage
        className="paimon-current-revision-page"
        icon="snapshot"
        tone="snapshot"
        kind={t("paimon.snapshot")}
        title={t("paimon.boundRevisionTitle")}
        pending={projection.currentRevisionRootPending}
        error={projection.currentRevisionRootError}
        onRetry={() => void actions.loadCurrentRevisionRoot()}
      />
    );
  }

  // A section reaches its account through the callback its own reading names.
  // Deletion-vector declarations belong to the Index account but are not a
  // second direct child beside Indexes. They stay visible below as a
  // qualification and are reached through the canonical Indexes child.
  const sectionDrill: Record<
    PaimonCurrentRevisionSectionKey,
    (() => void) | undefined
  > = {
    revisionRoots: undefined,
    manifestLedger: onOpenManifests,
    activeFiles: onOpenDataFiles,
    layout: onOpenLayout,
    changelog: onOpenChangelog,
    indexes: onOpenIndexes,
    deletionVectors: undefined,
    providerInventory: undefined,
  };
  const directory = projectPaimonRevisionDirectory(
    root,
    sectionDrill,
    { onOpenSnapshot, onOpenSchema },
    t,
    formats,
  );
  const qualifications = QUALIFICATION_SECTION_ORDER.map((key) => ({
    term: t(sectionLabel(key)),
    value: sectionReading(root.sections[key], t, formats),
  }));

  return (
    <AccountGridPage
      className="paimon-current-revision-page"
      identity={(
        <AccountSubjectBar
          icon="snapshot"
          tone="snapshot"
          kind={t("paimon.boundRevisionTitle")}
          name={root.targetRevision.sourceRevision}
          address={t("paimon.snapshotClaimDetail", {
            branch: root.targetRevision.branch,
            schema: root.targetRevision.schemaId,
          })}
          tags={(
            <>
              <Tag tone="accent">{t("paimon.boundAtOpen")}</Tag>
              <Tag tone={root.origin === "browserMock" ? "warning" : "positive"}>
                {t(`paimon.origin.${root.origin}` as const)}
              </Tag>
              <Tag tone={root.providerInventory.status === "agrees" ? "positive" : "warning"}>
                {t("paimon.providerInventoryBadge", {
                  status: t(`paimon.inventoryStatus.${root.providerInventory.status}` as const),
                })}
              </Tag>
              <Tag tone={data.overview?.query.status === "enabled" ? "positive" : "warning"}>
                {data.overview?.query.status === "enabled"
                  ? t("paimon.queryEnabledBadge")
                  : t("paimon.queryDisabledBadge")}
              </Tag>
            </>
          )}
        />
      )}
      boundary={<PaimonRevisionBoundary root={root} t={t} />}
    >
      {/* Landing cards: they route, and ADR-0073 keeps the provenance of a
        * section on the page that section opens. */}
      <AccountCard
        id="paimon-current-state"
        icon="dataFile"
        tone="data"
        title={t("paimon.currentStateTitle")}
        bodyKind="facts"
        question={t("paimon.currentStateSubtitle")}
        coverage={{ kind: "complete", retained: directory.currentState.length }}
      >
        <AccountFacts
          label={t("paimon.currentRevisionQuestion")}
          rows={directory.currentState}
        />
      </AccountCard>

      <AccountCard
        id="paimon-metadata-lineage"
        icon="snapshot"
        tone="snapshot"
        title={t("paimon.metadataLineageTitle")}
        bodyKind="facts"
        question={t("paimon.metadataLineageSubtitle")}
        coverage={{ kind: "complete", retained: directory.metadataLineage.length }}
      >
        <AccountFacts
          label={t("paimon.metadataLineageTitle")}
          rows={directory.metadataLineage}
        />
      </AccountCard>

      {/* Qualifications report rather than route, so this one does carry its
        * provenance: these are readings the account established itself. */}
      <AccountCard
        id="paimon-revision-qualifications"
        icon="evidence"
        tone="file"
        title={t("paimon.revisionQualificationsTitle")}
        bodyKind="facts"
        question={t("paimon.revisionQualificationsSubtitle")}
        coverage={{ kind: "complete", retained: qualifications.length }}
        provenance={uniformProvenance(
          QUALIFICATION_SECTION_ORDER.map((key) => root.sections[key].provenance),
        )}
      >
        <AccountFacts
          label={t("paimon.revisionQualificationsTitle")}
          rows={qualifications}
        />
      </AccountCard>
    </AccountGridPage>
  );
}

/**
 * What the bound Revision account cannot establish, stated where a boundary
 * belongs and always visible.
 *
 * Each causal limit bounds every reading on the page, so it is a reading of the
 * account's own scope rather than a warning about it — which is why the limits
 * are `reads` and not `warnings`: a reader who never opened a disclosure would
 * take the page's readings as unqualified, and that is the one misreading these
 * exist to prevent.
 */
function PaimonRevisionBoundary({
  root,
  t,
}: {
  root: PaimonCurrentRevisionRoot;
  t: Translate;
}) {
  const reads: EvidenceRow[] = [
    {
      term: t("paimon.evidenceOrigin"),
      rank: "lead",
      value: { kind: "text", value: t(`paimon.origin.${root.origin}` as const) },
    },
    {
      term: t("paimon.policyVersion"),
      value: { kind: "code", value: root.policyVersion },
    },
    ...root.causalLimits.map((limit: PaimonCausalLimit): EvidenceRow => ({
      term: t(`paimon.causalLimitTerm.${limit}` as const),
      rank: "trace",
      value: { kind: "text", value: t(`paimon.causalLimit.${limit}` as const) },
    })),
  ];
  return <AccountBoundary scope={t("paimon.scopeBoundRevision")} reads={reads} />;
}

/** Build-level Paimon support, deliberately separate from one bound Revision. */
export function PaimonCapabilitiesView({
  data,
  actions,
}: {
  data: PaimonInspectorData;
  actions: PaimonInspectorActions;
}) {
  const { formats, t } = useI18n();
  const projection = data.sessionProjection;
  const root = projection.currentRevision;
  if (!root) {
    return (
      <PaimonRootPendingPage
        className="paimon-capabilities-page"
        icon="paimon"
        tone="file"
        kind={t("paimon.readerBuildKind")}
        title={t("paimon.readerSupportTitle")}
        pending={projection.currentRevisionRootPending}
        error={projection.currentRevisionRootError}
        onRetry={() => void actions.loadCurrentRevisionRoot()}
      />
    );
  }
  return (
    <AccountGridPage
      className="paimon-capabilities-page"
      identity={(
        // The subject of this page is the reader build, not the Revision the
        // Session is bound to. Naming the Revision here would make a build fact
        // look like table metadata, which is the exact confusion ADR-0059 split
        // these pages to end.
        <AccountSubjectBar
          icon="paimon"
          tone="file"
          kind={t("paimon.readerBuildKind")}
          name={t("paimon.readerSupportTitle")}
          address={root.policyVersion}
          tags={(
            <Tag tone="neutral">
              {t("paimon.capabilityCount", {
                count: formats.number(root.capabilities.length),
              })}
            </Tag>
          )}
        />
      )}
    >
      {/* No provenance chip: the shared vocabulary describes where a *reading*
        * came from, and this table is not a reading of the target at all — it
        * is what this build was compiled able to decode. Stamping it
        * `decoderNative` would claim the file said something about itself. */}
      <AccountCard
        id="paimon-capabilities"
        wide
        icon="paimon"
        tone="file"
        title={t("paimon.capabilitiesTitle")}
        bodyKind="collection"
        question={t("paimon.capabilitiesSubtitle")}
        coverage={root.capabilities.length > 0
          ? { kind: "complete", retained: root.capabilities.length }
          : { kind: "notApplicable", reason: t("paimon.noCapabilities") }}
      >
        {root.capabilities.length > 0
          ? <PaimonCapabilityTable capabilities={root.capabilities} />
          : undefined}
      </AccountCard>
    </AccountGridPage>
  );
}

/**
 * A page whose subject exists but whose retained projection has not arrived.
 *
 * The identity bar never vanishes during hydration, so the page keeps its shape
 * and the single card carries the state: `pending` while the projection is in
 * flight — route hydration, which is the one place that state is honest — and
 * `unavailable` with the reason the projection gave once it has failed.
 */
function PaimonRootPendingPage({
  className,
  icon,
  tone,
  kind,
  title,
  pending,
  error,
  onRetry,
}: {
  className: string;
  icon: WorkbenchIconName;
  tone: OverviewDetailTone;
  kind: string;
  title: string;
  pending: boolean;
  error: string | null;
  onRetry(): void;
}) {
  const { t } = useI18n();
  return (
    <AccountGridPage
      className={className}
      identity={(
        <AccountSubjectBar icon={icon} tone={tone} kind={kind} name={title} />
      )}
    >
      <AccountCard
        id="paimon-retained-projection"
        wide
        icon={icon}
        tone={tone}
        title={title}
        bodyKind="none"
        coverage={pending
          ? { kind: "pending" }
          : {
              kind: "unavailable",
              reason: error ?? t("paimon.currentRevisionUnavailable"),
            }}
        actions={pending
          ? (
              <span className="loading-label" role="status" aria-busy="true">
                <Spinner /> {t("paimon.currentRevisionLoading")}
              </span>
            )
          : (
              <>
                {error && <span className="visually-hidden" role="alert">{error}</span>}
                <AccountAction
                  kind="retry"
                  label={t("paimon.retryRetainedProjection")}
                  onInvoke={onRetry}
                />
              </>
            )}
      />
    </AccountGridPage>
  );
}

/**
 * What the Revision is bound to and what each of its sections holds, as two
 * sets of typed destinations.
 *
 * One projection serves both the Overview's landing cards and the Bound
 * Revision page, so the two cannot drift into naming the same account two ways.
 */
export function projectPaimonRevisionDirectory(
  root: PaimonCurrentRevisionRoot,
  sectionDrill: Record<PaimonCurrentRevisionSectionKey, (() => void) | undefined>,
  roots: {
    onOpenSnapshot?: () => void;
    onOpenSchema?: () => void;
  },
  t: Translate,
  formats: Formats,
): { currentState: EvidenceRow[]; metadataLineage: EvidenceRow[] } {
  const sectionRow = (key: PaimonCurrentRevisionSectionKey): EvidenceRow => {
    const section = root.sections[key];
    const term = t(directorySectionLabel(key));
    const reading = key === "layout" && section.status === "available"
      ? {
          kind: "text" as const,
          value: formatPaimonLayoutPopulationSummary(root, t, formats),
        }
      : sectionReading(section, t, formats);
    const onActivate = sectionDrill[key];
    // A section the walk never retained offers no entry: there is no account
    // behind the link, and a drill into nothing is worse than no drill.
    if (
      (reading.kind !== "count" && reading.kind !== "text")
      || !onActivate
    ) return { term, value: reading };
    const display = reading.kind === "count"
      ? formats.number(reading.value)
      : reading.value;
    return {
      term,
      value: {
        kind: "rendered",
        label: display,
        content: (
          <DrillLink
            aria-label={t("paimon.openAccountSection", { section: term })}
            onClick={onActivate}
          >
            <span>{display}</span>
          </DrillLink>
        ),
      },
    };
  };
  const rootRow = (
    term: string,
    value: string | null,
    onActivate: (() => void) | undefined,
    label: string,
  ): EvidenceRow => ({
    term,
    value: value === null
      ? { kind: "missing", label: t("paimon.noSnapshot") }
      : onActivate
        ? {
            kind: "rendered",
            label: value,
            content: (
              <DrillLink aria-label={label} onClick={onActivate}>
                <code>{value}</code>
              </DrillLink>
            ),
          }
        : { kind: "code", value },
  });

  return {
    currentState: CURRENT_STATE_SECTION_ORDER.map(sectionRow),
    metadataLineage: [
      // Both destination families take the same "Open {section}" name: one
      // projection now serves the Overview's landing card and the Bound
      // Revision page, and a Route that reads two ways depending on which page
      // opened it is the drift this projection exists to prevent.
      rootRow(
        t("paimon.snapshotMetadataTitle"),
        root.targetRevision.snapshotId,
        roots.onOpenSnapshot,
        t("paimon.openAccountSection", { section: t("paimon.snapshotMetadataTitle") }),
      ),
      rootRow(
        t("paimon.boundSchemaTitle"),
        root.targetRevision.schemaId,
        roots.onOpenSchema,
        t("paimon.openAccountSection", { section: t("paimon.boundSchemaTitle") }),
      ),
      sectionRow("manifestLedger"),
    ],
  };
}

export function formatPaimonLayoutPopulationSummary(
  root: PaimonCurrentRevisionRoot,
  t: Translate,
  formats: Formats,
): string {
  const partitions = root.layoutPopulations.partitionIdentities;
  const buckets = root.layoutPopulations.bucketCoordinates;
  if (partitions === null || buckets === null) {
    return t("paimon.layoutPopulationsUnavailable");
  }
  const partitionLabel = partitions === 1
    ? t("paimon.partitionIdentityCountOne")
    : t("paimon.partitionIdentityCount", { count: formats.number(partitions) });
  const bucketLabel = buckets === 1
    ? t("paimon.bucketCoordinateCountOne")
    : t("paimon.bucketCoordinateCount", { count: formats.number(buckets) });
  return t("paimon.layoutPopulationSummary", {
    partitions: partitionLabel,
    buckets: bucketLabel,
  });
}

/**
 * What this build can decode, per physical artifact family and surface. Five
 * independent facts per row that mean the same thing at the same column, which
 * is a table rather than a ledger of one-off terms.
 */
function PaimonCapabilityTable({
  capabilities,
}: {
  capabilities: readonly PhysicalArtifactCapability[];
}) {
  const { t } = useI18n();
  const focused = useAccountCardOwnsPage();
  const columns: VirtualColumn<PhysicalArtifactCapability>[] = [
    {
      key: "family",
      label: t("paimon.capabilityFamily"),
      width: 210,
      minWidth: 150,
      maxWidth: 340,
      sortValue: (capability) => capability.family,
      render: (capability) => (
        <code title={capability.family}>{capability.family}</code>
      ),
    },
    {
      key: "surface",
      label: t("paimon.capabilitySurface"),
      width: 170,
      minWidth: 120,
      maxWidth: 260,
      sortValue: (capability) => capability.surface,
      render: (capability) => (
        <span title={capability.surface}>{capability.surface}</span>
      ),
    },
    {
      key: "support",
      label: t("paimon.capabilitySupport"),
      width: 150,
      minWidth: 110,
      maxWidth: 220,
      sortValue: (capability) => capability.support === "implemented" ? 0 : 1,
      render: (capability) => (
        <Tag tone={capability.support === "implemented" ? "positive" : "warning"}>
          {t(`paimon.support.${capability.support}` as const)}
        </Tag>
      ),
    },
    {
      key: "reason",
      label: t("paimon.capabilityReason"),
      width: 220,
      minWidth: 150,
      maxWidth: 420,
      grow: 1,
      // A family with no stated reason is supported on its declared basis, so
      // the basis is the reading rather than an absent value.
      sortValue: (capability) => capability.reason ?? capability.basis,
      render: (capability) => {
        const reason = capability.reason ?? capability.basis;
        return <span title={reason}>{reason}</span>;
      },
    },
    {
      key: "dependency",
      label: t("paimon.capabilityDependency"),
      width: 240,
      minWidth: 150,
      maxWidth: 480,
      grow: 1,
      tone: "metadata",
      sortValue: (capability) => capability.dependencyRevision,
      render: (capability) => (
        <code title={capability.dependencyRevision}>
          {capability.dependencyRevision}
        </code>
      ),
    },
  ];
  return (
    <VirtualTable
      ariaLabel={t("paimon.capabilitiesTitle")}
      columns={columns}
      rows={[...capabilities]}
      rowKey={(capability) => `${capability.family}:${capability.surface}`}
      emptyLabel={t("paimon.noCapabilities")}
      height={focused ? "fill" : GRID_CELL_ROWS * accountRowHeight()}
    />
  );
}

export function PaimonAccountPageView({
  data,
  actions,
  drills,
  selectedManifestEntryReference = null,
  selectedChangelogEntryReference = null,
  selectedDeletionVectorReference = null,
  routePageStale = false,
}: {
  data: PaimonInspectorData;
  actions: PaimonInspectorActions;
  drills: PaimonAccountDrills;
  /**
   * Which retained occurrence the reader addressed, resolved by the navigation
   * layer. The page holds the collection; only the Route knows which member of
   * it the reader asked to see as the page's own subject.
   */
  selectedManifestEntryReference?: string | null;
  selectedChangelogEntryReference?: string | null;
  selectedDeletionVectorReference?: string | null;
  /**
   * Whether the retained page answers a different request than the Route asks
   * for. Only the Route layer can tell, and from here it is the same absence as
   * holding no page at all: rendering the stale one would answer a question
   * nobody asked under a heading that says otherwise.
   */
  routePageStale?: boolean;
}) {
  const { formats, t } = useI18n();
  const projection = data.sessionProjection;
  const page = routePageStale ? null : projection.currentRevisionPage;
  const pending = projection.currentRevisionPagePending;
  const failure = projection.currentRevisionPageError;
  if (!page) {
    return (
      <AccountGridPage
        className="paimon-account-page"
        // The identity band never vanishes while a page hydrates, and it must
        // not name a state the card is about to contradict: the subject is the
        // Revision's evidence either way.
        identity={(
          <AccountSubjectBar
            icon="evidence"
            tone="file"
            kind={t("paimon.boundRevisionTitle")}
            name={t("paimon.accountLedgerTitle")}
          />
        )}
      >
        <AccountCard
          id="paimon-account-collection"
          wide
          icon="evidence"
          tone="file"
          title={t("paimon.accountLedgerTitle")}
          bodyKind="none"
          coverage={pending
            ? { kind: "pending" }
            : failure
              // A page that failed to load is not a collection that turned out
              // to be empty, so it never borrows the empty claim.
              ? { kind: "unavailable", reason: failure }
              : routePageStale
                // Navigation asked for a page other than the retained one, so
                // the request that answers it is on its way out. `notRetained`
                // would settle an account that has not been opened.
                ? { kind: "pending" }
                : { kind: "notRetained", reason: t("paimon.accountPageAbsent") }}
          actions={failure
            ? <span className="visually-hidden" role="alert">{failure}</span>
            : undefined}
        />
      </AccountGridPage>
    );
  }

  const selection = selectedOccurrence(
    page,
    {
      manifestEntry: selectedManifestEntryReference,
      changelogEntry: selectedChangelogEntryReference,
      deletionVector: selectedDeletionVectorReference,
    },
    { t, drills },
  );
  const rows = rowsForPaimonAccountPage(page, { t, formats, drills });
  const rowPage: BoundedPage<AccountRow> = {
    offset: page.offset,
    limit: page.limit,
    total: page.total,
    items: rows,
  };
  const activeRawReference = projection.currentRevisionRawValue?.reference ?? null;
  const activeRawRow = rows.find((row) => row.rawReference === activeRawReference) ?? null;
  const purpose = page.kind === "dataFileIdentities"
    ? dataFileIdentityPurpose(page, t, formats)
    : page.kind === "partitions" && projection.currentRevision
      ? t("paimon.layoutPagePurpose", {
          populations: formatPaimonLayoutPopulationSummary(
            projection.currentRevision,
            t,
            formats,
          ),
        })
      : pagePurpose(page.kind, t);
  const emblem = ACCOUNT_PAGE_EMBLEM[page.kind];
  const title = pageTitle(page, t);
  const coverage = accountPageCoverage(page, rowPage, t, formats);

  return (
    <AccountGridPage
      className="paimon-account-page"
      identity={selection
        ? (
            <AccountSubjectBar
              icon="manifest"
              tone="manifest"
              kind={selection.kind}
              name={selection.name}
              address={selection.address}
            />
          )
        : (
            <AccountSubjectBar
              icon={emblem.icon}
              tone={emblem.tone}
              kind={t("paimon.accountLedgerTitle")}
              name={title}
              address={purpose ?? undefined}
            />
          )}
      // The Revision's own totals, as the wholes this listing's rows are parts
      // of. Absent until the Table overview lands, because a strip of blanks
      // would say less than no strip at all.
      claims={data.overview
        ? paimonTableClaims({
            overview: data.overview,
            activeFiles: revisionTotal(projection.currentRevision, "activeFiles", data.overview.dataFileCount),
            manifests: revisionTotal(projection.currentRevision, "manifestLedger", data.overview.manifestCount),
            formats,
            t,
          })
        : undefined}
      boundary={(
        <AccountBoundary
          scope={t("paimon.scopeRetainedAccount")}
          reads={[
            {
              term: t("paimon.evidenceOrigin"),
              rank: "lead",
              value: { kind: "text", value: t(`paimon.origin.${page.origin}` as const) },
            },
            {
              term: t("paimon.coverageTerm"),
              value: { kind: "text", value: coverageDetail(page.coverage, t, formats) },
            },
          ]}
          warnings={[
            ...(page.reason ? [page.reason] : []),
            ...(failure ? [failure] : []),
            ...(selection ? [selection.limit] : []),
          ]}
        />
      )}
    >
      {selection?.cards}

      {/* The collection stays a peer of the addressed occurrence and keeps
        * every row's drill: the card above is the page's subject, and a subject
        * is not a member of its own collection's coverage. */}
      <AccountCard
        id="paimon-account-collection"
        wide={!selection}
        className={selection ? "is-wide" : undefined}
        icon={emblem.icon}
        tone={emblem.tone}
        title={title}
        bodyKind="collection"
        question={purpose ?? undefined}
        coverage={coverage}
        cut={collectionCut(coverage, rowPage)}
        provenance={pageProvenance(page)}
        actions={pending
          ? (
              <span className="loading-label" role="status" aria-busy="true">
                <Spinner /> {t("paimon.accountPageReplacing")}
              </span>
            )
          : failure
            ? <span className="visually-hidden" role="alert">{failure}</span>
            : undefined}
      >
        {pageHasRows(rowPage)
          ? (
              <AccountCollection
                ariaLabel={title}
                page={rowPage}
                columns={accountColumns(rows, {
                  t,
                  formats,
                  disabled: pending !== null,
                  activeRawReference,
                  onOpenRawValue: (reference) => void actions.loadCurrentRevisionRawValue(
                    reference,
                  ),
                })}
                rowKey={(row) => row.key}
                emptyLabel={emptyClaim(page.kind, t)}
                // A window being replaced offers no second move until the first
                // one lands, so the Pager disables itself rather than queueing.
                // `busy`, not an absent handler: dropping the handler is how a
                // collection says it has no offset action at all, and the
                // control would vanish and reappear on every page turn.
                busy={pending !== null}
                onPageChange={(offset) => void actions.loadCurrentRevisionPage({
                  kind: page.kind,
                  parent: page.parent,
                  offset,
                  limit: page.limit,
                })}
              />
            )
          : undefined}
      </AccountCard>

      <PaimonRawValueWindowView
        data={data}
        expectedReference={activeRawRow?.rawReference ?? null}
        evidenceLabel={activeRawRow?.evidence}
      />
    </AccountGridPage>
  );
}

const ACCOUNT_PAGE_EMBLEM: Record<
  PaimonAccountPageKind,
  { icon: WorkbenchIconName; tone: OverviewDetailTone }
> = {
  manifestOccurrences: { icon: "manifest", tone: "manifest" },
  manifestArtifacts: { icon: "manifest", tone: "manifest" },
  manifestEntries: { icon: "manifest", tone: "manifest" },
  dataFileIdentities: { icon: "dataFile", tone: "data" },
  partitions: { icon: "columns", tone: "file" },
  bucketCoordinates: { icon: "columns", tone: "file" },
  changelogEntries: { icon: "manifest", tone: "manifest" },
  indexEntries: { icon: "evidence", tone: "file" },
  deletionVectors: { icon: "evidence", tone: "file" },
};

/**
 * The retained occurrence a Route addressed, as this page's own subject.
 *
 * Only the Route knows which member the reader asked for, and only the page
 * holds the collection it came out of — so the resolution happens here and the
 * result is a subject bar plus its facts cards, never a detail block wedged
 * above a collection with its own row's drill removed.
 */
function selectedOccurrence(
  page: PaimonAccountPage,
  references: {
    manifestEntry: string | null;
    changelogEntry: string | null;
    deletionVector: string | null;
  },
  { t, drills }: { t: Translate; drills: PaimonAccountDrills },
): SelectedOccurrence | null {
  if (page.kind === "manifestEntries" && references.manifestEntry !== null) {
    const entry = page.items.find((item) => (
      item.manifestEntryReference === references.manifestEntry
    ));
    return entry ? manifestEntryOccurrence(entry, t, drills) : null;
  }
  if (page.kind === "changelogEntries" && references.changelogEntry !== null) {
    const entry = page.items.find((item) => (
      item.manifestEntryReference === references.changelogEntry
    ));
    return entry ? changelogOccurrence(entry, t) : null;
  }
  if (page.kind === "deletionVectors" && references.deletionVector !== null) {
    const declaration = page.items.find((item) => (
      item.declarationReference === references.deletionVector
    ));
    return declaration ? deletionVectorOccurrence(declaration, t, drills) : null;
  }
  return null;
}

interface SelectedOccurrence {
  reference: string;
  kind: string;
  name: string;
  address: string;
  /** What this occurrence is *not* evidence of, for the page's boundary. */
  limit: string;
  cards: ReactNode;
}

function manifestEntryOccurrence(
  entry: PaimonManifestEntryItem,
  t: Translate,
  drills: PaimonAccountDrills,
): SelectedOccurrence {
  const changeKind = t(`paimon.changeKind.${entry.changeKind}` as const);
  const identityReference = entry.dataFileIdentityReference;
  const facts: EvidenceRow[] = [
    { term: t("paimon.entryFile"), rank: "lead", value: { kind: "code", value: entry.fileName } },
    { term: t("paimon.entryFormat"), value: { kind: "chips", values: [entry.fileFormat] } },
    {
      term: t("paimon.manifestRole"),
      value: { kind: "text", value: t(`paimon.manifestRole.${entry.role}` as const) },
    },
    { term: t("paimon.entryKind"), value: changeKindValue(entry.changeKind, changeKind) },
    { term: t("paimon.membership"), value: membershipValue(entry.membership, t) },
    { term: t("paimon.sourceOrdinal"), value: { kind: "count", value: entry.sourceOrdinal } },
  ];
  const handles: EvidenceRow[] = [
    {
      term: t("paimon.manifestEntryReference"),
      rank: "trace",
      value: { kind: "code", value: entry.manifestEntryReference },
    },
    {
      term: t("paimon.dataIdentityReference"),
      rank: "trace",
      // The drill sits on the reference it opens, so the reader can see which
      // identity the claim resolves to before following it.
      value: identityReference
        ? {
            kind: "rendered",
            label: identityReference,
            content: (
              <DrillLink
                aria-label={t("paimon.revealCurrentIdentity")}
                onClick={() => drills.revealDataFileIdentity(
                  identityReference,
                  { kind: "manifestEntry", item: entry },
                )}
              >
                <code>{identityReference}</code>
              </DrillLink>
            ),
          }
        : { kind: "missing", label: t("paimon.noOrdinaryIdentity") },
    },
  ];
  return {
    reference: entry.manifestEntryReference,
    kind: t("paimon.manifestOccurrenceTitle"),
    name: entry.fileName,
    address: t("paimon.occurrenceAddress", {
      primary: t(`paimon.manifestRole.${entry.role}` as const),
      secondary: changeKind,
    }),
    limit: t("paimon.manifestClaimLimit"),
    cards: (
      <>
        <AccountCard
          id="paimon-manifest-occurrence"
          icon="manifest"
          tone="manifest"
          title={t("paimon.manifestOccurrenceTitle")}
          bodyKind="facts"
          question={t("paimon.manifestOccurrenceSubtitle")}
          coverage={{ kind: "complete", retained: facts.length }}
          provenance={uniformProvenance([entry.provenance])}
        >
          <AccountFacts
            label={t("paimon.manifestOccurrenceLedger", { file: entry.fileName })}
            rows={facts}
          />
        </AccountCard>
        <OccurrenceReferencesCard id="paimon-manifest-occurrence-references" rows={handles} />
      </>
    ),
  };
}

function changelogOccurrence(
  entry: PaimonChangelogEntryItem,
  t: Translate,
): SelectedOccurrence {
  const changeKind = t(`paimon.changeKind.${entry.changeKind}` as const);
  const facts: EvidenceRow[] = [
    {
      term: t("paimon.changelogFile"),
      rank: "lead",
      value: { kind: "code", value: entry.fileName },
    },
    { term: t("paimon.entryFormat"), value: { kind: "chips", values: [entry.fileFormat] } },
    { term: t("paimon.entryKind"), value: changeKindValue(entry.changeKind, changeKind) },
    {
      term: t("paimon.physicalRecords"),
      value: numericValue(entry.physicalRecords, "count", t),
    },
    { term: t("paimon.sourceOrdinal"), value: { kind: "count", value: entry.sourceOrdinal } },
  ];
  const handles: EvidenceRow[] = [
    {
      term: t("paimon.manifestEntryReference"),
      rank: "trace",
      value: { kind: "code", value: entry.manifestEntryReference },
    },
    {
      term: t("paimon.manifestArtifactReference"),
      rank: "trace",
      value: { kind: "code", value: entry.manifestArtifactReference },
    },
    {
      term: t("paimon.artifactReference"),
      rank: "trace",
      value: entry.artifactReference
        ? { kind: "code", value: entry.artifactReference }
        : { kind: "missing", label: t("inspector.notReported") },
    },
  ];
  return {
    reference: entry.manifestEntryReference,
    kind: t("paimon.changelogOccurrenceTitle"),
    name: entry.fileName,
    address: t("paimon.occurrenceAddress", {
      primary: changeKind,
      secondary: entry.fileFormat,
    }),
    limit: t("paimon.changelogOccurrenceLimit"),
    cards: (
      <>
        <AccountCard
          id="paimon-changelog-occurrence"
          icon="manifest"
          tone="manifest"
          title={t("paimon.changelogOccurrenceTitle")}
          bodyKind="facts"
          question={t("paimon.changelogOccurrenceSubtitle")}
          coverage={{ kind: "complete", retained: facts.length }}
          provenance={uniformProvenance([entry.provenance])}
        >
          <AccountFacts
            label={t("paimon.changelogOccurrenceLedger", { file: entry.fileName })}
            rows={facts}
          />
        </AccountCard>
        <OccurrenceReferencesCard id="paimon-changelog-occurrence-references" rows={handles} />
      </>
    ),
  };
}

function deletionVectorOccurrence(
  declaration: PaimonDeletionVectorItem,
  t: Translate,
  drills: PaimonAccountDrills,
): SelectedOccurrence {
  const association = t(
    `paimon.deletionVectorAssociation.${declaration.association}` as const,
  );
  const identityReference = declaration.association === "exact"
    ? declaration.dataFileIdentityReference
    : null;
  const facts: EvidenceRow[] = [
    {
      term: t("paimon.entryFile"),
      rank: "lead",
      value: { kind: "code", value: declaration.declaredFileName },
    },
    {
      term: t("paimon.deletionVectorAssociation"),
      value: {
        kind: "rendered",
        label: association,
        content: (
          <Tag tone={declaration.association === "exact"
            ? "positive"
            : declaration.association === "conflict"
              ? "warning"
              : "neutral"}
          >
            {association}
          </Tag>
        ),
      },
    },
    {
      term: t("paimon.deletionVectorRangeOrdinal"),
      value: { kind: "count", value: declaration.rangeOrdinal },
    },
    {
      term: t("paimon.deletionVectorOffset"),
      value: numericValue(declaration.offset, "count", t),
    },
    {
      term: t("paimon.deletionVectorLength"),
      value: numericValue(declaration.length, "count", t),
    },
    { term: t("paimon.cardinality"), value: numericValue(declaration.cardinality, "count", t) },
  ];
  const handles: EvidenceRow[] = [
    {
      term: t("paimon.dataIdentityReference"),
      rank: "trace",
      value: identityReference
        ? {
            kind: "rendered",
            label: identityReference,
            content: (
              <DrillLink
                aria-label={t("paimon.revealCurrentIdentity")}
                onClick={() => drills.revealDataFileIdentity(
                  identityReference,
                  { kind: "deletionVector", item: declaration },
                )}
              >
                <code>{identityReference}</code>
              </DrillLink>
            ),
          }
        : { kind: "missing", label: t("paimon.noExactDataIdentity") },
    },
    {
      term: t("paimon.indexEntryReference"),
      rank: "trace",
      value: { kind: "code", value: declaration.indexEntryReference },
    },
    {
      term: t("paimon.deletionVectorReference"),
      rank: "trace",
      value: { kind: "code", value: declaration.declarationReference },
    },
    {
      term: t("paimon.artifactReference"),
      rank: "trace",
      value: declaration.artifactReference
        ? { kind: "code", value: declaration.artifactReference }
        : { kind: "missing", label: t("inspector.notReported") },
    },
  ];
  return {
    reference: declaration.declarationReference,
    kind: t("paimon.deletionVectorDeclarationTitle"),
    name: declaration.declaredFileName,
    address: t("paimon.occurrenceAddress", {
      primary: association,
      secondary: `#${declaration.rangeOrdinal}`,
    }),
    limit: t("paimon.deletionVectorClaimLimit"),
    cards: (
      <>
        <AccountCard
          id="paimon-deletion-vector-declaration"
          icon="manifest"
          tone="manifest"
          title={t("paimon.deletionVectorDeclarationTitle")}
          bodyKind="facts"
          question={t("paimon.deletionVectorDeclarationSubtitle")}
          coverage={{ kind: "complete", retained: facts.length }}
          provenance={uniformProvenance([declaration.provenance])}
        >
          <AccountFacts
            label={t("paimon.deletionVectorLedger", {
              file: declaration.declaredFileName,
            })}
            rows={facts}
          />
        </AccountCard>
        <OccurrenceReferencesCard id="paimon-deletion-vector-references" rows={handles} />
      </>
    ),
  };
}

/**
 * The opaque handles an occurrence resolves through.
 *
 * They are the account's own identifiers rather than anything the artifact
 * wrote, which is why they sit in their own card with `accountDerived`
 * provenance instead of borrowing the source's.
 */
function OccurrenceReferencesCard({
  id,
  rows,
}: {
  id: string;
  rows: readonly EvidenceRow[];
}) {
  const { t } = useI18n();
  return (
    <AccountCard
      id={id}
      icon="evidence"
      tone="file"
      title={t("paimon.referencesTitle")}
      bodyKind="facts"
      question={t("paimon.referencesSubtitle")}
      coverage={{ kind: "complete", retained: rows.length }}
      provenance="accountDerived"
    >
      <AccountFacts label={t("paimon.referencesTitle")} rows={rows} />
    </AccountCard>
  );
}

/**
 * A subject this Route addresses that the Session does not hold the body of.
 *
 * These are the routes hydration used to blank: a data file whose account page
 * has not arrived, and a nested format arena whose walk has not answered. What
 * is missing is the evidence, never the question — the Route still knows what
 * the reader asked for, so ADR-0075's rule applies unchanged. The band names
 * the subject and one card declares how absent the reading is, which is the
 * only part a caller can answer: only they know whether a bound was hit, a
 * read is in flight, or one failed.
 *
 * The name comes from the Route's retained display label, which is exactly
 * what that label is for — it is ancestry, never evidence identity, and using
 * it here commits the page to nothing it has not read.
 */
export function PaimonAbsentSubjectPage({
  className,
  icon,
  tone,
  kind,
  name,
  address,
  title,
  question,
  coverage,
}: {
  className: string;
  icon: WorkbenchIconName;
  tone: OverviewDetailTone;
  kind: string;
  name: string;
  address?: string;
  title: string;
  question?: string;
  coverage: AccountCoverage;
}) {
  const failure = coverage.kind === "unavailable" ? coverage.reason : null;
  return (
    <AccountGridPage
      className={className}
      identity={(
        <AccountSubjectBar
          icon={icon}
          tone={tone}
          kind={kind}
          name={name}
          address={address}
        />
      )}
    >
      <AccountCard
        id="paimon-absent-subject"
        wide
        icon={icon}
        tone={tone}
        title={title}
        bodyKind="none"
        question={question}
        coverage={coverage}
        // The chip carries the reason, but a read that failed while the reader
        // was waiting has to reach a screen reader too.
        actions={failure
          ? <span className="visually-hidden" role="alert">{failure}</span>
          : undefined}
      />
    </AccountGridPage>
  );
}

/**
 * The wholes a nested data file's own listings are parts of.
 *
 * A file inside a Paimon table is not an Inspection Target, so it carries no
 * file overview — `PaimonInspectorData` omits the field outright — and its
 * Stripe, Row Group and Block listings had nothing to state their rows against.
 * The Revision does hold declared totals for that file, and those are exactly
 * the denominators the listing was missing: the stripes below cover these
 * records, out of these bytes.
 *
 * Manifest-declared rather than decoder-observed, which is why each supporting
 * line says so and why this cannot simply be dressed up as an overview. The two
 * disagreeing is a finding this product exists to surface, and a claim that hid
 * which side of the file it came from would make the disagreement unreadable.
 *
 * Only the totals that survived the walk: a null is a number the Manifest did
 * not record, and a claim band is the wrong place to report an absence.
 */
export function paimonDataFileClaims({
  identity,
  formats,
  t,
}: {
  identity: PaimonDataFileIdentityItem;
  formats: ReturnType<typeof useI18n>["formats"];
  t: ReturnType<typeof useI18n>["t"];
}): AccountClaim[] {
  const claims: AccountClaim[] = [];
  const records = declaredTotal(identity.physicalRecords);
  const bytes = declaredTotal(identity.fileBytes);
  if (records !== null) {
    claims.push({
      id: "paimon-file-records",
      icon: "results",
      tone: "data",
      label: t("paimon.physicalRecords"),
      value: typeof records === "number" ? formats.compact(records) : records,
      of: t("paimon.declaredRecordsByRevision", {
        count: typeof records === "number" ? formats.number(records) : records,
      }),
    });
  }
  if (bytes !== null) {
    claims.push({
      id: "paimon-file-bytes",
      icon: "dataFile",
      tone: "file",
      label: t("paimon.entrySize"),
      value: typeof bytes === "number" ? formats.bytes(bytes) : bytes,
      of: t("paimon.declaredByRevision"),
    });
  }
  return claims;
}

/**
 * A Manifest total, as something a formatter can take.
 *
 * These arrive as strings because a Paimon record count can exceed what a
 * double holds exactly, and the same guard `numericValue` uses applies here:
 * past the safe range the digits themselves are the reading, so the raw string
 * is passed through rather than rounded into a prettier lie.
 */
function declaredTotal(raw: string | null): number | string | null {
  if (raw === null) return null;
  const parsed = Number(raw);
  return Number.isSafeInteger(parsed) ? parsed : raw;
}

/**
 * One retained Data File Identity, as three accounts.
 *
 * Identity is what the Manifests record, admission is what the account resolved
 * from them, and statistics is a separate reading with its own five-way
 * disposition — which lands on the coverage vocabulary exactly: absent is a
 * write schema that declares none, unknown and unavailable are readings that
 * could not be completed, and conflict is two identity records disagreeing.
 */
export function PaimonDataFileIdentityPanel({
  identity,
  actions,
  decodedAccounts,
  decodedClaims,
  onOpenStandalone,
  children,
}: {
  identity: PaimonDataFileIdentityItem;
  actions?: PaimonInspectorActions;
  /**
   * What the decoder read out of this same file, as further accounts.
   *
   * One file, one page. The Revision's record of a file and the file's own
   * postscript are two provenances about one subject, not two subjects — and a
   * second page under this one would have read "ORC file" beneath a node
   * already named after that ORC file.
   */
  decodedAccounts?: ReactNode;
  /** The decoder's own headline totals, when the format could be read. */
  decodedClaims?: readonly AccountClaim[];
  /** Promote this file to an Inspection Target of its own. */
  onOpenStandalone?(): void;
  /** Further accounts for this same data file, e.g. a retained raw value. */
  children?: ReactNode;
}) {
  const { formats, t } = useI18n();
  const rawStatisticsReference = "rawRetainedValueReference" in identity.statistics
    ? identity.statistics.rawRetainedValueReference
    : null;
  const structure = dataFileStructurePresentation(identity, t);
  const facts: EvidenceRow[] = [
    {
      term: t("paimon.entryFile"),
      rank: "lead",
      value: { kind: "code", value: identity.fileName },
    },
    { term: t("paimon.entryFormat"), value: { kind: "chips", values: [identity.fileFormat] } },
    { term: t("paimon.entryRows"), value: numericValue(identity.physicalRecords, "count", t) },
    { term: t("paimon.entrySize"), value: numericValue(identity.fileBytes, "bytes", t) },
    {
      term: t("paimon.entrySequence"),
      value: identity.minSequenceNumber === null
        ? { kind: "missing", label: t("inspector.notReported") }
        : {
            kind: "text",
            value: t("paimon.sequenceRange", {
              min: identity.minSequenceNumber,
              max: identity.maxSequenceNumber ?? identity.minSequenceNumber,
            }),
          },
    },
    {
      term: t("paimon.dataIdentityReference"),
      rank: "trace",
      value: { kind: "code", value: identity.dataFileIdentityReference },
    },
  ];
  const admission: EvidenceRow[] = [
    {
      term: t("paimon.revisionMembership"),
      rank: "lead",
      value: membershipValue(identity.membership, t),
    },
    {
      term: t("paimon.childReadCapability"),
      value: {
        kind: "rendered",
        label: structure.label,
        content: <Tag tone={structure.tone}>{structure.label}</Tag>,
      },
    },
    {
      term: t("paimon.structureReason"),
      value: structure.reason
        ? { kind: "text", value: structure.reason }
        : { kind: "missing", label: t("inspector.notReported") },
    },
    {
      term: t("paimon.providerReadability"),
      value: providerReadabilityValue(identity.providerReadability, t),
    },
    {
      term: t("paimon.manifestEntryClaims"),
      value: { kind: "count", value: identity.manifestEntryReferences.length },
    },
  ];
  const typed = identity.statistics;
  const statistics = paimonStatisticsCoverage(typed, t);
  const statisticsRows: EvidenceRow[] = typed.status === "available"
    ? [
        {
          term: t("paimon.statistics"),
          rank: "lead",
          value: { kind: "text", value: statisticsDisposition(typed, t, formats) },
        },
        { term: t("paimon.schemaId"), value: { kind: "code", value: typed.writeSchemaId } },
        {
          term: t("paimon.statisticsRawReference"),
          rank: "trace",
          // The typed disposition above is decoder output; these are the bytes
          // it was decoded from, so opening them is a drill into the same
          // reading one layer down.
          value: actions
            ? {
                kind: "rendered",
                label: typed.rawRetainedValueReference,
                content: (
                  <DrillLink
                    aria-label={t("paimon.openRawStatistics")}
                    onClick={() => void actions.loadCurrentRevisionRawValue(
                      typed.rawRetainedValueReference,
                    )}
                  >
                    <code>{typed.rawRetainedValueReference}</code>
                  </DrillLink>
                ),
              }
            : { kind: "code", value: typed.rawRetainedValueReference },
        },
      ]
    : [];

  return (
    <AccountGridPage
      className="paimon-data-file-page"
      identity={(
        <AccountSubjectBar
          icon="dataFile"
          tone="data"
          kind={t("paimon.dataFileKind")}
          name={identity.fileName}
          address={t("paimon.dataFileAddress", {
            format: identity.fileFormat.toUpperCase(),
          })}
        />
      )}
      claims={decodedClaims}
      // Opening this file as its own Target acts on the file the bar names,
      // which is this page's subject and no other page's.
      actions={onOpenStandalone && (
        <AccountAction
          kind="openTab"
          label={t("paimon.openDataFileNewTab")}
          title={t("paimon.openDataFileNewTabHelp")}
          onInvoke={onOpenStandalone}
        />
      )}
    >
      <AccountCard
        id="paimon-identity-facts"
        icon="dataFile"
        tone="data"
        title={t("paimon.identityFacts")}
        bodyKind="facts"
        // The one qualification a record count on this page always needs: it is
        // evidence about the file, not the table's logical row count.
        question={t("paimon.physicalRecordsNotLogical")}
        coverage={{ kind: "complete", retained: facts.length }}
        provenance={uniformProvenance([identity.provenance])}
      >
        <AccountFacts
          label={t("paimon.dataFileIdentityLedger", { file: identity.fileName })}
          rows={facts}
        />
      </AccountCard>

      <AccountCard
        id="paimon-identity-admission"
        icon="evidence"
        tone="file"
        title={t("paimon.admission")}
        bodyKind="facts"
        question={t("paimon.admissionSubtitle")}
        coverage={{ kind: "complete", retained: admission.length }}
        provenance="accountDerived"
      >
        <AccountFacts label={t("paimon.admission")} rows={admission} />
      </AccountCard>

      {/* A disposition with nothing typed to show still has bytes behind it.
        * The reading carries the drill when there is a body to carry it; when
        * there is not, the same destination becomes a card action so the bytes
        * stay reachable without the card printing an evidence row it does not
        * have. */}
      <AccountCard
        id="paimon-identity-statistics"
        icon="results"
        tone="schema"
        title={t("paimon.statistics")}
        bodyKind="facts"
        question={t("paimon.statisticsSubtitle")}
        coverage={statistics}
        provenance={uniformProvenance([identity.statistics.provenance])}
        actions={statisticsRows.length === 0 && rawStatisticsReference !== null && actions && (
          <AccountAction
            kind="reveal"
            label={t("paimon.statisticsRawReference")}
            title={rawStatisticsReference}
            onInvoke={() => void actions.loadCurrentRevisionRawValue(
              rawStatisticsReference,
            )}
          />
        )}
      >
        {coverageHasEvidence(statistics) && statisticsRows.length > 0
          ? <AccountFacts label={t("paimon.statistics")} rows={statisticsRows} />
          : undefined}
      </AccountCard>

      {/* The Revision's record of the file, then the file's own postscript.
        * Claim first, then the check against it — and the two disagreeing is
        * the finding this page exists to make visible. */}
      {decodedAccounts}
      {children}
    </AccountGridPage>
  );
}

/**
 * The five-way statistics disposition as coverage.
 *
 * `absent` is the one that matters: a write schema that declares no typed
 * bounds has no such account to give, and painting that as a failed read would
 * teach that the file is damaged rather than that it was written without
 * statistics.
 */
function paimonStatisticsCoverage(
  statistics: PaimonDataFileIdentityItem["statistics"],
  t: Translate,
): AccountCoverage {
  switch (statistics.status) {
    case "available":
      return { kind: "complete", retained: statistics.typedFieldCount };
    case "absent":
      return { kind: "notApplicable", reason: t("paimon.statisticsAbsentReason") };
    case "unknown":
    case "unavailable":
      return {
        kind: "unavailable",
        reason: t(`paimon.statisticsReason.${statistics.reason}` as const),
      };
    case "conflict":
      return {
        kind: "conflict",
        reason: t(`paimon.statisticsReason.${statistics.reason}` as const),
      };
  }
}

export function PaimonRawValueWindowView({
  data,
  expectedReference,
  evidenceLabel,
}: {
  data: PaimonInspectorData;
  /** Null deliberately hides a raw value retained for another Editor page. */
  expectedReference?: string | null;
  evidenceLabel?: string;
}) {
  const { formats, t } = useI18n();
  const raw = data.sessionProjection?.currentRevisionRawValue;
  if (!raw || (expectedReference !== undefined && raw.reference !== expectedReference)) {
    return null;
  }
  const payload = raw.data
    ? projectPaimonRawValuePresentation(raw.data.bytesBase64)
    : null;
  const subject = evidenceLabel ?? raw.reference;
  const window = raw.data
    ? t("paimon.rawValueWindow", {
        kind: raw.data.kind,
        start: formats.number(raw.data.offset),
        end: formats.number(Math.min(
          raw.data.total,
          raw.data.offset + (payload?.byteLength ?? 0),
        )),
        total: formats.number(raw.data.total),
        encoding: payload?.encoding === "utf8"
          ? t("paimon.rawValueUtf8")
          : t("paimon.rawValueBase64"),
      })
    : raw.reference;

  return (
    <AccountCard
      id="paimon-raw-value"
      className="is-wide"
      icon="evidence"
      tone="file"
      title={t("paimon.rawValuesTitle")}
      bodyKind="raw"
      question={t("paimon.rawValueSubject", { evidence: subject, detail: window })}
      coverage={raw.data
        ? {
            kind: "sample",
            sampledBytes: payload?.byteLength ?? 0,
            totalBytes: raw.data.total,
            truncated: raw.data.offset + (payload?.byteLength ?? 0) < raw.data.total,
          }
        : raw.pending
          ? { kind: "pending" }
          : { kind: "unavailable", reason: raw.error ?? t("paimon.rawValueUnavailable") }}
      provenance="sourceArtifact"
      // The coverage chip already carries the reason in words; the live region
      // only keeps the state announced for a reader who is not looking at the
      // header when it changes.
      actions={raw.pending
        ? (
            <span className="loading-label" role="status" aria-busy="true">
              <Spinner /> {t("paimon.rawValueLoading")}
            </span>
          )
        : raw.error
          ? <span className="visually-hidden" role="alert">{raw.error}</span>
          : undefined}
    >
      {raw.data
        ? (
            payload?.encoding === "utf8" && raw.data.kind.toLowerCase().includes("json")
              ? (
                  <ReadonlyJsonCodeViewer
                    value={payload.value}
                    ariaLabel={t("paimon.rawValuePayload", { evidence: subject })}
                    compact
                  />
                )
              : (
                  <pre
                    className="retained-payload"
                    aria-label={t("paimon.rawValuePayload", { evidence: subject })}
                  >{payload?.value ?? raw.data.bytesBase64}</pre>
                )
          )
        : undefined}
    </AccountCard>
  );
}

export interface PaimonRawValuePresentation {
  encoding: "utf8" | "base64";
  value: string;
  byteLength: number;
}

/**
 * Presents the exact retained bytes as readable text only when strict UTF-8
 * decoding succeeds and the value contains no binary control characters.
 * Everything else remains Base64, so presentation never guesses a format.
 */
export function projectPaimonRawValuePresentation(
  bytesBase64: string,
): PaimonRawValuePresentation {
  try {
    const binary = atob(bytesBase64);
    const bytes = Uint8Array.from(
      binary,
      (character) => character.charCodeAt(0),
    );
    const text = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
    if (!/[\u0000-\u0008\u000B\u000C\u000E-\u001F]/u.test(text)) {
      return { encoding: "utf8", value: text, byteLength: bytes.length };
    }
    return { encoding: "base64", value: bytesBase64, byteLength: bytes.length };
  } catch {
    return { encoding: "base64", value: bytesBase64, byteLength: 0 };
  }
}

export interface AccountRow {
  key: string;
  /** What the row is evidence of, in words: its heading and its drill's name. */
  evidence: string;
  /**
   * Every reading the row reports, each carrying its own kind. A single joined
   * string put a record count, a byte size and an opaque reference in one cell
   * with one weight, and no presentation downstream could tell them apart
   * again.
   */
  readings: readonly EvidenceRow[];
  /** Who produced the reading, spelled exactly as the account recorded it. */
  provenance: EvidenceValue;
  rawReference?: string;
  onActivate?(): void;
  actions?: readonly AccountRowAction[];
}

export interface AccountRowAction {
  key: "reveal-identity";
  label: string;
  onInvoke(): void;
}

export interface AccountRowContext {
  t: Translate;
  formats: Formats;
  drills: PaimonAccountDrills;
}

export function rowsForPaimonAccountPage(
  page: PaimonAccountPage,
  { t, formats, drills }: AccountRowContext,
): AccountRow[] {
  const provenanceOf = (
    item: { provenance: { class: string } },
  ): EvidenceValue => ({ kind: "code", value: item.provenance.class });
  const rawReferenceReadings = (reference?: string): EvidenceRow[] => (
    reference
      ? [{ term: t("paimon.rawValueReference"), value: { kind: "code", value: reference } }]
      : []
  );

  switch (page.kind) {
    case "manifestOccurrences":
      return page.items.map((item) => ({
        key: item.manifestOccurrenceReference,
        evidence: t("paimon.manifestOccurrenceEvidence", {
          role: t(`paimon.manifestRole.${item.role}` as const),
          manifest: item.manifestFileName,
        }),
        readings: [
          {
            term: t("paimon.manifestEntriesMetric"),
            rank: "lead",
            value: { kind: "count", value: item.entryCount },
          },
          {
            term: t("paimon.declaringManifestList"),
            value: { kind: "code", value: item.declaringManifestList },
          },
        ],
        provenance: provenanceOf(item),
        rawReference: item.retainedValueReference,
        onActivate: () => drills.openManifestOccurrence(item),
      }));
    case "manifestArtifacts":
      return page.items.map((item) => ({
        key: item.manifestArtifactReference,
        evidence: item.manifestFileName,
        readings: [
          {
            term: t("paimon.manifestEntriesMetric"),
            rank: "lead",
            value: { kind: "count", value: item.entryCount },
          },
          {
            term: t("paimon.observedBytes"),
            value: numericValue(item.observedBytes, "bytes", t),
          },
        ],
        provenance: provenanceOf(item),
        rawReference: item.retainedValueReference,
        onActivate: () => drills.openManifestArtifact(item),
      }));
    case "manifestEntries":
      return page.items.map((item) => ({
        key: item.manifestEntryReference,
        evidence: t("paimon.changeKindEvidence", {
          change: t(`paimon.changeKind.${item.changeKind}` as const),
          file: item.fileName,
        }),
        readings: [
          {
            term: t("paimon.membership"),
            rank: "lead",
            value: membershipValue(item.membership, t),
          },
          ...rawReferenceReadings(item.retainedValueReference),
        ],
        provenance: provenanceOf(item),
        rawReference: item.retainedValueReference,
        onActivate: () => drills.openManifestEntry(item),
        actions: item.dataFileIdentityReference
          ? [{
              key: "reveal-identity" as const,
              label: t("paimon.revealIdentityAction"),
              onInvoke: () => drills.revealDataFileIdentity(
                item.dataFileIdentityReference!,
                { kind: "manifestEntry", item },
              ),
            }]
          : undefined,
      }));
    case "dataFileIdentities":
      return page.items.map((item) => {
        const structure = dataFileStructurePresentation(item, t);
        return {
          key: item.dataFileIdentityReference,
          evidence: item.fileName,
          readings: [
            { term: t("paimon.entryFormat"), value: { kind: "chips", values: [item.fileFormat] } },
            {
              term: t("paimon.membership"),
              rank: "lead",
              value: membershipValue(item.membership, t),
            },
            {
              term: t("paimon.dataFileStructure"),
              value: {
                kind: "rendered",
                label: structure.label,
                content: <Tag tone={structure.tone}>{structure.label}</Tag>,
              },
            },
            {
              term: t("paimon.providerReadability"),
              value: providerReadabilityValue(item.providerReadability, t),
            },
            {
              term: t("paimon.physicalRecords"),
              // A null record count on an identity is not an unreported figure:
              // the Manifest claims disagreed, which is a different reading and
              // must not be spelled like a silent source.
              value: item.physicalRecords === null
                ? { kind: "missing", label: t("paimon.metadataConflict") }
                : numericValue(item.physicalRecords, "count", t),
            },
          ],
          provenance: provenanceOf(item),
          rawReference: "rawRetainedValueReference" in item.statistics
            ? item.statistics.rawRetainedValueReference
            : undefined,
          onActivate: () => drills.openDataFileIdentity(item),
        };
      });
    case "partitions":
      return page.items.map((item) => ({
        key: item.partitionReference,
        evidence: item.typedValues.status === "available"
          ? formatPaimonPartitionValues(item.typedValues.values)
            || t("paimon.unpartitioned")
          : item.rawBinaryRowHex,
        readings: [
          {
            term: t("paimon.activeFiles"),
            rank: "lead",
            value: { kind: "count", value: item.activeFiles },
          },
          {
            term: t("paimon.physicalRecords"),
            value: numericValue(item.physicalRecords, "count", t),
          },
          {
            term: t("paimon.rawBinaryRow"),
            rank: "trace",
            value: { kind: "code", value: item.rawBinaryRowHex },
          },
        ],
        provenance: provenanceOf(item),
        rawReference: item.retainedValueReference,
        onActivate: () => drills.openPartition(item),
      }));
    case "bucketCoordinates":
      return page.items.map((item) => ({
        key: item.bucketCoordinateReference,
        evidence: t("paimon.bucketCoordinate", {
          mode: t(`paimon.bucketMode.${item.mode}` as const),
          bucket: formats.number(item.bucketId),
        }),
        readings: [
          {
            term: t("paimon.activeFiles"),
            rank: "lead",
            value: { kind: "count", value: item.activeFiles },
          },
          {
            term: t("paimon.fileWrittenTotalBuckets"),
            value: { kind: "count", value: item.fileWrittenTotalBuckets },
          },
        ],
        provenance: provenanceOf(item),
        onActivate: () => drills.openBucketCoordinate(item),
      }));
    case "changelogEntries":
      return page.items.map((item) => ({
        key: item.manifestEntryReference,
        evidence: t("paimon.changeKindEvidence", {
          change: t(`paimon.changeKind.${item.changeKind}` as const),
          file: item.fileName,
        }),
        readings: [{
          term: t("paimon.physicalChangelogRecords"),
          rank: "lead",
          value: numericValue(item.physicalRecords, "count", t),
        }],
        provenance: provenanceOf(item),
        onActivate: () => drills.openChangelogEntry(item),
      }));
    case "indexEntries":
      return page.items.map((item) => ({
        key: item.indexEntryReference,
        evidence: t("paimon.indexEntryEvidence", {
          change: t(`paimon.changeKind.${item.changeKind}` as const),
          index: item.indexType,
        }),
        readings: [
          {
            term: t("paimon.providerVisibility"),
            rank: "lead",
            value: {
              kind: "text",
              value: item.providerVisible
                ? t("paimon.providerVisibleAdd")
                : t("paimon.notProviderVisible"),
            },
          },
          ...rawReferenceReadings(item.retainedValueReference),
        ],
        provenance: provenanceOf(item),
        rawReference: item.retainedValueReference,
        onActivate: () => drills.openIndexEntry(item),
      }));
    case "deletionVectors":
      return page.items.map((item) => {
        const identityReference = item.association === "exact"
          ? item.dataFileIdentityReference
          : null;
        return {
          key: item.declarationReference,
          evidence: item.declaredFileName,
          readings: [
            {
              term: t("paimon.deletionVectorOffset"),
              value: numericValue(item.offset, "count", t),
            },
            {
              // Offset and length are one byte range in one index artifact, and a
              // range is only usable if both ends are exact. Binary units round —
              // "1.0 MiB" beside an exact offset cannot be added back into an end
              // position — so the length keeps the digits the source declared.
              term: t("paimon.deletionVectorLength"),
              value: numericValue(item.length, "count", t),
            },
            {
              term: t("paimon.cardinality"),
              rank: "lead",
              value: numericValue(item.cardinality, "count", t),
            },
          ],
          provenance: provenanceOf(item),
          onActivate: () => drills.openDeletionVector(item),
          actions: identityReference
            ? [{
                key: "reveal-identity" as const,
                label: t("paimon.revealIdentityAction"),
                onInvoke: () => drills.revealDataFileIdentity(
                  identityReference,
                  { kind: "deletionVector", item },
                ),
              }]
            : undefined,
        };
      });
  }
}

/**
 * The columns one account page's rows share.
 *
 * Every row on a page is the same kind of item, so a reading's term names a
 * column rather than a label to be repeated in every cell. That is the whole
 * reason this page can be a table: the old single "Value" cell held a count, a
 * byte size and an opaque reference side by side with one weight, and nothing
 * downstream could align, sort, or right-edge them again.
 */
function accountColumns(
  rows: readonly AccountRow[],
  {
    t,
    formats,
    disabled,
    activeRawReference,
    onOpenRawValue,
  }: {
    t: Translate;
    formats: Formats;
    disabled: boolean;
    activeRawReference: string | null;
    onOpenRawValue(reference: string): void;
  },
): VirtualColumn<AccountRow>[] {
  const measured = evidenceColumns(formats);
  const readingColumns = accountReadingColumns(rows).map((reading): VirtualColumn<AccountRow> => {
    const geometry = readingGeometry(reading.kind);
    const absent = reading.absent === null
      ? undefined
      : <EvidenceValueView value={{ kind: "missing", label: reading.absent }} />;
    if (reading.kind === "count" || reading.kind === "bytes") {
      const kind = reading.kind;
      const spec = {
        key: `reading:${reading.term}`,
        label: reading.term,
        ...geometry,
        // Safe only because this branch is reached when the term's reported
        // readings all share `kind`: the sole thing a non-matching value could
        // become here is `undefined`, and `undefined` is spelled with another
        // row's absent label.
        value: (row: AccountRow) => {
          const value = readingOf(row, reading.term);
          return value?.kind === kind ? value.value : undefined;
        },
        absent,
      };
      return kind === "count" ? measured.number(spec) : measured.bytes(spec);
    }
    return {
      key: `reading:${reading.term}`,
      label: reading.term,
      ...geometry,
      sortValue: (row) => {
        const value = readingOf(row, reading.term);
        return value === null ? null : sortableReading(value);
      },
      render: (row) => (
        <EvidenceValueView
          value={readingOf(row, reading.term) ?? {
            kind: "missing",
            label: reading.absent ?? t("inspector.notReported"),
          }}
        />
      ),
    };
  });

  return [
    {
      key: "evidence",
      label: t("paimon.ledgerEvidence"),
      width: 300,
      minWidth: 200,
      maxWidth: 560,
      grow: 2,
      sortValue: (row) => row.evidence,
      render: (row) => row.onActivate
        ? (
          <DrillLink
            disabled={disabled}
            aria-label={t("paimon.openLedgerEvidence", { evidence: row.evidence })}
            onClick={row.onActivate}
          >
            <span title={row.evidence}>{row.evidence}</span>
          </DrillLink>
        )
        : <span title={row.evidence}>{row.evidence}</span>,
    },
    ...readingColumns,
    {
      key: "provenance",
      label: t("paimon.ledgerProvenance"),
      width: 170,
      minWidth: 120,
      maxWidth: 300,
      tone: "metadata",
      sortValue: (row) => sortableReading(row.provenance),
      render: (row) => <EvidenceValueView value={row.provenance} />,
    },
    {
      key: "actions",
      label: t("paimon.ledgerActions"),
      width: 210,
      minWidth: 150,
      maxWidth: 340,
      render: (row) => {
        const rawReference = row.rawReference;
        return (
          <span className="tag-row">
            {row.actions?.map((action) => (
              <AccountAction
                key={action.key}
                kind="reveal"
                label={action.label}
                disabled={disabled}
                onInvoke={action.onInvoke}
              />
            ))}
            {rawReference && (
              <AccountAction
                kind="reveal"
                label={t("paimon.rawValueAction")}
                title={t("paimon.openRawValue", { evidence: row.evidence })}
                disabled={disabled}
                pressed={activeRawReference === rawReference}
                onInvoke={() => onOpenRawValue(rawReference)}
              />
            )}
          </span>
        );
      },
    },
  ];
}

interface AccountReadingColumn {
  term: string;
  rank: EvidenceRank;
  /**
   * The one kind every reported reading of this term carries, or null when the
   * page's readings disagree about it.
   *
   * A term is not guaranteed one kind. A record count too large for a safe
   * integer keeps its exact digits as `code` while every neighbour stays a
   * `count`, so a column locked to the first kind it saw would have to render
   * that row as something other than what it holds — and a measured column's
   * only word for "not this kind" is its absent label, which belongs to a
   * different row's silence. Disagreement therefore costs the column its
   * measured alignment rather than costing a row its reading.
   */
  kind: EvidenceValue["kind"] | null;
  /**
   * What this page calls an item that reported no such reading at all, or null
   * when the page has more than one word for it: one shared stand-in cannot
   * speak for two different silences.
   */
  absent: string | null;
}

const READING_RANK_ORDER: Record<EvidenceRank, number> = {
  lead: 0,
  support: 1,
  trace: 2,
};

function accountReadingColumns(
  rows: readonly AccountRow[],
): AccountReadingColumn[] {
  const order: string[] = [];
  const ranks = new Map<string, EvidenceRank>();
  // Gathered rather than collapsed: what a term's readings look like as a whole
  // is only known once every row has been seen, and the first row is not
  // entitled to decide it for the rest.
  const kinds = new Map<string, Set<EvidenceValue["kind"]>>();
  const absences = new Map<string, Set<string>>();
  for (const row of rows) {
    for (const reading of row.readings) {
      if (!ranks.has(reading.term)) {
        order.push(reading.term);
        ranks.set(reading.term, reading.rank ?? "support");
        kinds.set(reading.term, new Set());
        absences.set(reading.term, new Set());
      }
      if (reading.value.kind === "missing") {
        absences.get(reading.term)!.add(reading.value.label);
      } else {
        kinds.get(reading.term)!.add(reading.value.kind);
      }
    }
  }
  const only = <T,>(values: Set<T>): T | null => (
    values.size === 1 ? [...values][0]! : null
  );
  // Rank says what a reader reaches for first, which in a table is column
  // order; without it the headline reading would sit wherever the row happened
  // to declare it.
  return order
    .map((term): AccountReadingColumn => ({
      term,
      rank: ranks.get(term)!,
      kind: only(kinds.get(term)!),
      absent: only(absences.get(term)!),
    }))
    .sort((left, right) => (
      READING_RANK_ORDER[left.rank] - READING_RANK_ORDER[right.rank]
    ));
}

function readingOf(row: AccountRow, term: string): EvidenceValue | null {
  return row.readings.find((reading) => reading.term === term)?.value ?? null;
}

function readingGeometry(kind: AccountReadingColumn["kind"]) {
  if (kind === "count") return { width: 132, minWidth: 96, maxWidth: 220 } as const;
  if (kind === "bytes") return { width: 140, minWidth: 104, maxWidth: 240 } as const;
  if (kind === "code") {
    return { width: 250, minWidth: 150, maxWidth: 520, grow: 1 } as const;
  }
  if (kind === "chips") return { width: 120, minWidth: 90, maxWidth: 200 } as const;
  return { width: 190, minWidth: 130, maxWidth: 340 } as const;
}

function sortableReading(value: EvidenceValue): string | number {
  switch (value.kind) {
    case "count":
    case "bytes":
    case "coverage":
      return value.value;
    case "text":
    case "code":
      return value.value;
    case "chips":
      return value.values.join(" ");
    case "status":
    case "rendered":
    case "missing":
      return value.label;
  }
}

/**
 * The account records magnitudes as decimal strings because the source declares
 * them as 64-bit integers. One that cannot cross into a JavaScript number keeps
 * its exact digits instead of being formatted into a rounded lie.
 */
function numericValue(
  raw: string | null,
  kind: "count" | "bytes",
  t: Translate,
): EvidenceValue {
  if (raw === null) return { kind: "missing", label: t("inspector.notReported") };
  const parsed = Number(raw);
  return Number.isSafeInteger(parsed)
    ? { kind, value: parsed }
    : { kind: "code", value: raw };
}

/**
 * Membership, child-read capability and provider readability each carry a
 * judgement about the evidence rather than naming a thing, so they keep the
 * tone the status band used to give them.
 */
function membershipValue(
  membership: PaimonDataFileIdentityItem["membership"] | null,
  t: Translate,
): EvidenceValue {
  if (membership === null) {
    return { kind: "missing", label: t("paimon.noOrdinaryIdentity") };
  }
  const label = t(`paimon.membership.${membership}` as const);
  return {
    kind: "rendered",
    label,
    content: <Tag tone={membershipTone(membership)}>{label}</Tag>,
  };
}

function providerReadabilityValue(
  readability: PaimonDataFileIdentityItem["providerReadability"],
  t: Translate,
): EvidenceValue {
  const label = t(`paimon.providerReadability.${readability}` as const);
  const tone: TagTone = readability === "readable"
    ? "positive"
    : readability === "unavailable"
      ? "warning"
      : "neutral";
  return { kind: "rendered", label, content: <Tag tone={tone}>{label}</Tag> };
}

function changeKindValue(
  changeKind: PaimonManifestEntryItem["changeKind"],
  label: string,
): EvidenceValue {
  return {
    kind: "rendered",
    label,
    content: (
      <Tag tone={changeKind === "unknown" ? "warning" : "neutral"}>{label}</Tag>
    ),
  };
}

function statisticsDisposition(
  statistics: PaimonDataFileIdentityItem["statistics"],
  t: Translate,
  formats: Formats,
): string {
  const status = t(`paimon.statisticsStatus.${statistics.status}` as const);
  if (statistics.status === "available") {
    return t("paimon.statisticsAvailable", {
      status,
      count: formats.number(statistics.typedFieldCount),
    });
  }
  if ("reason" in statistics) {
    return t("paimon.statisticsReasonLine", {
      status,
      reason: t(`paimon.statisticsReason.${statistics.reason}` as const),
    });
  }
  return status;
}

function membershipTone(
  membership: PaimonDataFileIdentityItem["membership"],
): TagTone {
  return membership === "active"
    ? "positive"
    : membership === "conflict"
      ? "warning"
      : "neutral";
}

function dataFileStructurePresentation(
  identity: PaimonDataFileIdentityItem,
  t: Translate,
): { label: string; reason: string | null; tone: TagTone } {
  const availability = identity.structureAvailability;
  switch (availability.status) {
    case "available":
      return { label: t("paimon.structureReady"), reason: null, tone: "positive" };
    case "notApplicable":
      return { label: t("paimon.metadataOnly"), reason: availability.reason, tone: "neutral" };
    case "unavailable":
      return { label: t("paimon.structureUnavailable"), reason: availability.reason, tone: "warning" };
    case "notImplemented":
      return { label: t("paimon.structureNotImplemented"), reason: availability.reason, tone: "warning" };
    case "rejected":
      return { label: t("paimon.structureRejected"), reason: availability.reason, tone: "warning" };
  }
}

function pagePurpose(
  kind: PaimonAccountPage["kind"],
  t: Translate,
): string | null {
  if (kind === "manifestEntries") return t("paimon.manifestEntriesPurpose");
  if (kind === "bucketCoordinates") return t("paimon.bucketCoordinatesPurpose");
  if (kind === "deletionVectors") return t("paimon.deletionVectorsPurpose");
  return null;
}

function dataFileIdentityPurpose(
  page: Extract<PaimonAccountPage, { kind: "dataFileIdentities" }>,
  t: Translate,
  formats: Formats,
): string {
  const count = (membership: PaimonDataFileIdentityItem["membership"]) => (
    page.items.filter((item) => item.membership === membership).length
  );
  const summary = t("paimon.dataFileIdentitySummary", {
    active: formats.number(count("active")),
    inactive: formats.number(count("inactive")),
    conflict: formats.number(count("conflict")),
  });
  const windowSummary = page.offset > 0 || page.items.length < page.total
    ? t("paimon.dataFileIdentityWindowSummary", { summary })
    : summary;
  const purpose = page.parent?.kind === "bucketCoordinate"
    ? t("paimon.bucketDataFileIdentitiesPurpose")
    : t("paimon.dataFileIdentitiesPurpose");
  return t("paimon.dataFileIdentityPurposeSummary", {
    purpose,
    summary: windowSummary,
  });
}

function sectionLabel(key: PaimonCurrentRevisionSectionKey) {
  return `paimon.section.${key}` as const;
}

function directorySectionLabel(key: PaimonCurrentRevisionSectionKey) {
  switch (key) {
    case "manifestLedger": return "paimon.manifestOccurrencesTitle" as const;
    case "activeFiles": return "paimon.dataFileMembershipTitle" as const;
    case "layout": return "paimon.physicalLayoutTitle" as const;
    case "changelog": return "paimon.changelogArtifactsTitle" as const;
    case "indexes": return "paimon.tableIndexesTitle" as const;
    default: return sectionLabel(key);
  }
}

/**
 * What one section holds. A retained section reports its total; a section the
 * walk stopped short of reports what it got to instead of a count it never
 * established, because a bound that was hit is not a collection of size zero.
 */
function sectionReading(
  section: PaimonCurrentRevisionRoot["sections"][PaimonCurrentRevisionSectionKey],
  t: Translate,
  formats: Formats,
): EvidenceValue {
  if (section.status === "available") {
    return { kind: "count", value: section.total };
  }
  return { kind: "missing", label: coverageDetail(section.coverage, t, formats) };
}

function coverageDetail(
  coverage: PaimonAccountCoverage,
  t: Translate,
  formats: Formats,
): string {
  if (coverage.status === "notRetained") {
    return coverageReason(coverage, t, formats);
  }
  if (coverage.status === "unavailable" || coverage.status === "conflict") {
    // The status leads and the reason follows, never the reason alone. A source
    // that could not be read and a source whose accounts disagree are different
    // judgements about the table — only the second is a data-integrity signal —
    // and both usually carry a reason, so a reason-only line collapses them
    // into one indistinguishable sentence.
    const status = t(`paimon.coverage.${coverage.status}` as const);
    return coverage.reason === null
      ? status
      : t("paimon.coverageStatusReason", { status, reason: coverage.reason });
  }
  return t("paimon.coverage.complete");
}

/**
 * The reason a Paimon coverage state gives, without the status word in front of
 * it: a coverage chip already states which state this is, so repeating it would
 * print the judgement twice.
 */
function coverageReason(
  coverage: PaimonAccountCoverage,
  t: Translate,
  formats: Formats,
): string {
  switch (coverage.status) {
    case "notRetained":
      return coverage.axis !== null && coverage.limit !== null
        ? t("paimon.coverageBound", {
            axis: coverage.axis,
            attempted: formats.number(coverage.attempted),
            limit: formats.number(coverage.limit),
          })
        : t("paimon.coverage.notRetained");
    case "unavailable":
    case "conflict":
      return coverage.reason ?? t(`paimon.coverage.${coverage.status}` as const);
    case "complete":
      return t("paimon.coverage.complete");
  }
}

/**
 * A retained account page's coverage, translated one state at a time.
 *
 * `notRetained` keeps the axis and limit that stopped the walk, because a bound
 * that was hit is a policy statement and reads neutral; `conflict` is the only
 * one of the four that is dangerous. A page that retained everything defers to
 * the shared window reading, and a genuinely empty one states what the format
 * has rather than a count of zero.
 */
function accountPageCoverage(
  page: PaimonAccountPage,
  rowPage: BoundedPage<AccountRow>,
  t: Translate,
  formats: Formats,
): AccountCoverage {
  const reason = coverageReason(page.coverage, t, formats);
  switch (page.status) {
    case "notRetained":
      return { kind: "notRetained", reason };
    case "unavailable":
      return { kind: "unavailable", reason: page.reason ?? reason };
    case "conflict":
      return { kind: "conflict", reason: page.reason ?? reason };
    case "available":
      return pageCoverage(rowPage, {
        kind: "notApplicable",
        reason: emptyClaim(page.kind, t),
      });
  }
}

/**
 * Where a page's readings came from, when every item agrees.
 *
 * A bounded page is a window the account assembled, so a page whose items were
 * established by different producers can only honestly claim the account itself
 * — the per-row Provenance column keeps each item's own answer either way.
 */
function pageProvenance(page: PaimonAccountPage): AccountProvenance | undefined {
  return uniformProvenance(page.items.map((item) => item.provenance));
}

function uniformProvenance(
  provenances: readonly PaimonEvidenceProvenance[],
): AccountProvenance | undefined {
  // No item, no origin. The fallback below reads "the producers disagree", and
  // an empty set does not disagree — a terminal or empty account would have
  // claimed `accountDerived` for a derivation nobody performed.
  if (provenances.length === 0) return undefined;
  const classes = new Set(provenances.map((provenance) => provenance.class));
  const only = classes.size === 1 ? [...classes][0]! : null;
  if (only === null) return "accountDerived";
  // `providerDerived` is Paimon's own class for a reading the query provider
  // established rather than the decoder, which the shared vocabulary calls an
  // observed read.
  return only === "providerDerived" ? "observedRead" : only;
}

function pageTitle(
  page: PaimonAccountPage,
  t: Translate,
) {
  if (
    page.kind === "dataFileIdentities"
    && page.parent?.kind === "bucketCoordinate"
  ) return t("paimon.page.bucketDataFileIdentities");
  return t(`paimon.page.${page.kind}` as const);
}

/**
 * What a retained collection with no members has to say for itself.
 *
 * This is the reason a card states instead of a body, so it names what the
 * Revision declares rather than counting to zero — and the two accounts whose
 * emptiness is a claim about the table keep their own exact wording.
 */
function emptyClaim(
  kind: PaimonAccountPage["kind"],
  t: Translate,
) {
  if (kind === "changelogEntries") return t("paimon.noDeclaredChangelog");
  if (kind === "deletionVectors") return t("paimon.noDeclaredDeletionVectors");
  return t("paimon.accountPageNoMembers");
}
