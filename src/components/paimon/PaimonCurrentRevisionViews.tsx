import type {
  PaimonAccountDrills,
  PaimonAccountPage,
  PaimonAccountCoverage,
  PaimonCurrentRevisionSectionKey,
  PaimonCurrentRevisionRoot,
  PaimonCausalLimit,
  PaimonChangelogEntryItem,
  PaimonInspectorActions,
  PaimonInspectorData,
  PaimonDataFileIdentityItem,
  PaimonDeletionVectorItem,
  PaimonManifestEntryItem,
  PhysicalArtifactCapability,
} from "../../types";
import { useI18n } from "../../i18n";
import { pageWindow } from "../../shared/paging";
import { formatPaimonPartitionValues } from "../../workbench/paimonCurrentRevisionState";
import { Panel } from "../primitives/Panel";
import { Pager } from "../table/Pager";
import { DrillLink } from "../primitives/DrillLink";
import { WarningGlyph } from "../primitives/Glyphs";
import { Spinner } from "../primitives/Spinner";
import {
  EvidenceValueView,
  StructureLedger,
} from "../primitives/StructureLedger";
import type {
  EvidenceGroup,
  EvidenceRank,
  EvidenceRow,
  EvidenceValue,
} from "../primitives/structureEvidence";
import { Tag, type TagTone } from "../primitives/Tag";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { OverviewDetailCard } from "../primitives/OverviewDetailCard";
import { VirtualTable, type VirtualColumn } from "../table/VirtualTable";
import { evidenceColumns } from "../table/columns";
import { TABLE_HEIGHT } from "../table/tableGeometry";
import { ReadonlyJsonCodeViewer } from "../code/ReadonlyJsonCodeViewer";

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
  if (!root) {
    return (
      <Panel title={t("paimon.boundRevisionTitle")} surface="metadata">
        {projection.currentRevisionRootPending
          ? (
            <div className="page-detail-state" role="status" aria-busy="true">
              <Spinner />
              <strong>{t("paimon.currentRevisionLoading")}</strong>
            </div>
          )
          : (
            <div className="page-detail-state is-error" role="alert">
              <WorkbenchIcon name="snapshot" />
              <strong>{t("paimon.currentRevisionUnavailable")}</strong>
              {projection.currentRevisionRootError && (
                <p>{projection.currentRevisionRootError}</p>
              )}
              <button
                type="button"
                className="ghost-button"
                onClick={() => void actions.loadCurrentRevisionRoot()}
              >
                {t("paimon.retryRetainedProjection")}
              </button>
            </div>
          )}
      </Panel>
    );
  }

  return (
    <div className="native-detail-page paimon-current-revision">
      <OverviewDetailCard
        icon="snapshot"
        tone="snapshot"
        title={t("paimon.boundRevisionTitle")}
        subtitle={root.targetRevision.sourceRevision}
      >
        <div className="tag-row">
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
        </div>
      </OverviewDetailCard>
      <StructureLedger
        // The page's question is the ledger's own name: everything below it is
        // an answer to one half of it or the other.
        label={t("paimon.currentRevisionQuestion")}
        groups={currentRevisionGroups(root, sectionDrill, {
          onOpenSnapshot,
          onOpenSchema,
        }, t, formats)}
      />

      <PaimonCausalLimitsNotice limits={root.causalLimits} />
    </div>
  );
}

/** Build-level Paimon support, deliberately separate from one bound Revision. */
export function PaimonCapabilitiesView({
  data,
  actions,
}: {
  data: PaimonInspectorData;
  actions: PaimonInspectorActions;
}) {
  const { t } = useI18n();
  const projection = data.sessionProjection;
  const root = projection.currentRevision;
  if (!root) {
    return (
      <Panel title={t("paimon.readerSupportTitle")} surface="metadata">
        {projection.currentRevisionRootPending
          ? (
              <div className="page-detail-state" role="status" aria-busy="true">
                <Spinner />
                <strong>{t("paimon.currentRevisionLoading")}</strong>
              </div>
            )
          : (
              <div className="page-detail-state is-error" role="alert">
                <WorkbenchIcon name="paimon" />
                <strong>{t("paimon.currentRevisionUnavailable")}</strong>
                <button
                  type="button"
                  className="ghost-button"
                  onClick={() => void actions.loadCurrentRevisionRoot()}
                >
                  {t("paimon.retryRetainedProjection")}
                </button>
              </div>
            )}
      </Panel>
    );
  }
  return (
    <div className="native-detail-page paimon-capabilities-page">
      <OverviewDetailCard
        icon="paimon"
        tone="file"
        title={t("paimon.readerSupportTitle")}
        subtitle={t("paimon.formatCapabilitiesSubtitle")}
      >
        <div className="tag-row">
          <Tag tone="neutral">{root.policyVersion}</Tag>
          <Tag tone="accent">{root.capabilities.length}</Tag>
        </div>
      </OverviewDetailCard>
      <Panel
        title={t("paimon.capabilitiesTitle")}
        subtitle={t("paimon.capabilitiesSubtitle")}
        surface="metadata"
        flush
      >
        <PaimonCapabilityTable capabilities={root.capabilities} />
      </Panel>
    </div>
  );
}

/**
 * What the Revision is bound to, why its evidence is admitted, and what each
 * section holds.
 *
 * The three-step "evidence spine" that used to stand beside this page said the
 * same three things in prose and then printed the facts again below it. Its
 * steps survive as the group subtitles, which is where a claim about how a
 * reading was derived belongs — attached to the readings it governs.
 */
export function projectPaimonCurrentRevisionDirectoryGroups(
  root: PaimonCurrentRevisionRoot,
  sectionDrill: Record<PaimonCurrentRevisionSectionKey, (() => void) | undefined>,
  roots: {
    onOpenSnapshot?: () => void;
    onOpenSchema?: () => void;
  },
  t: ReturnType<typeof useI18n>["t"],
  formats: ReturnType<typeof useI18n>["formats"],
): EvidenceGroup[] {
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

  return [
    {
      id: "paimon-current-state",
      icon: "dataFile",
      tone: "data",
      title: t("paimon.currentStateTitle"),
      subtitle: t("paimon.currentStateSubtitle"),
      rows: CURRENT_STATE_SECTION_ORDER.map(sectionRow),
    },
    {
      id: "paimon-metadata-lineage",
      icon: "snapshot",
      tone: "snapshot",
      title: t("paimon.metadataLineageTitle"),
      subtitle: t("paimon.metadataLineageSubtitle"),
      rows: [
        rootRow(
          t("paimon.snapshotMetadataTitle"),
          root.targetRevision.snapshotId,
          roots.onOpenSnapshot,
          t("paimon.openSnapshotRoot", { id: root.targetRevision.snapshotId ?? "" }),
        ),
        rootRow(
          t("paimon.boundSchemaTitle"),
          root.targetRevision.schemaId,
          roots.onOpenSchema,
          t("paimon.openSchemaRoot", { id: root.targetRevision.schemaId }),
        ),
        sectionRow("manifestLedger"),
      ],
    },
  ];
}

export function formatPaimonLayoutPopulationSummary(
  root: PaimonCurrentRevisionRoot,
  t: ReturnType<typeof useI18n>["t"],
  formats: ReturnType<typeof useI18n>["formats"],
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

function currentRevisionGroups(
  root: PaimonCurrentRevisionRoot,
  sectionDrill: Record<PaimonCurrentRevisionSectionKey, (() => void) | undefined>,
  roots: {
    onOpenSnapshot?: () => void;
    onOpenSchema?: () => void;
  },
  t: ReturnType<typeof useI18n>["t"],
  formats: ReturnType<typeof useI18n>["formats"],
): EvidenceGroup[] {
  return [
    ...projectPaimonCurrentRevisionDirectoryGroups(
      root,
      sectionDrill,
      roots,
      t,
      formats,
    ),
    {
      id: "paimon-revision-qualifications",
      icon: "evidence",
      tone: "data",
      title: t("paimon.revisionQualificationsTitle"),
      subtitle: t("paimon.revisionQualificationsSubtitle"),
      rows: QUALIFICATION_SECTION_ORDER.map((key) => ({
        term: t(sectionLabel(key)),
        value: sectionReading(root.sections[key], t, formats),
      })),
    },
  ];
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
      height={TABLE_HEIGHT.virtual}
    />
  );
}

/**
 * What this account cannot establish, stated once for the whole page. Each
 * limit is a bound on every reading above it, so it is a qualification on the
 * evidence rather than an error in it.
 */
function PaimonCausalLimitsNotice({
  limits,
}: {
  limits: readonly PaimonCausalLimit[];
}) {
  const { formats, t } = useI18n();
  if (limits.length === 0) return null;
  return (
    <>
      <div className="notice-row">
        <WarningGlyph />
        <div>
          <strong>{t("paimon.causalLimitsTitle")}</strong>
          <span>{t("paimon.causalLimitsSubtitle")}</span>
        </div>
      </div>
      {/*
        Open by default, and collapsible only afterwards. Each limit bounds
        every reading on the page above it, so a reader who never thought to
        click would take those readings as unqualified — which is the one
        misreading this notice exists to prevent. The disclosure survives so a
        reader who has taken the point can fold it away.
      */}
      <details className="evidence-warnings is-standalone" open>
        <summary>
          {t("paimon.causalLimitList", { count: formats.number(limits.length) })}
        </summary>
        <ul>
          {limits.map((limit) => (
            <li key={limit}>{t(`paimon.causalLimit.${limit}` as const)}</li>
          ))}
        </ul>
      </details>
    </>
  );
}

export function PaimonAccountPageView({
  data,
  actions,
  drills,
  selectedManifestEntryReference = null,
  selectedChangelogEntryReference = null,
  selectedDeletionVectorReference = null,
}: {
  data: PaimonInspectorData;
  actions: PaimonInspectorActions;
  drills: PaimonAccountDrills;
  /**
   * Which retained occurrence the reader addressed, resolved by the navigation
   * layer. The page holds the collection; only the Route knows which member of
   * it the reader asked to see beside it.
   */
  selectedManifestEntryReference?: string | null;
  selectedChangelogEntryReference?: string | null;
  selectedDeletionVectorReference?: string | null;
}) {
  const { formats, t } = useI18n();
  const projection = data.sessionProjection;
  const page = projection.currentRevisionPage;
  const pending = projection.currentRevisionPagePending;
  if (!page) {
    return (
      <div className="native-detail-page paimon-account-page">
        <Panel title={t("paimon.accountLedgerTitle")} surface="metadata">
          {pending
            ? (
              <div className="page-detail-state" role="status" aria-busy="true">
                <Spinner />
                <strong>{t("paimon.accountPageLoading")}</strong>
              </div>
            )
            // A page that failed to load is not a collection that turned out to
            // be empty, so it never borrows the empty claim.
            : projection.currentRevisionPageError
              ? (
                <div className="page-detail-state is-error" role="alert">
                  <WorkbenchIcon name="evidence" />
                  <p>{projection.currentRevisionPageError}</p>
                </div>
              )
              : (
                <div className="page-detail-state" role="status">
                  <WorkbenchIcon name="evidence" />
                  <strong>{t("paimon.accountPageEmpty")}</strong>
                </div>
              )}
        </Panel>
      </div>
    );
  }

  const selectedManifestEntry = page.kind === "manifestEntries"
    ? page.items.find((item) => (
        item.manifestEntryReference === selectedManifestEntryReference
      )) ?? null
    : null;
  const selectedChangelogEntry = page.kind === "changelogEntries"
    ? page.items.find((item) => (
        item.manifestEntryReference === selectedChangelogEntryReference
      )) ?? null
    : null;
  const selectedDeletionVector = page.kind === "deletionVectors"
    ? page.items.find((item) => (
        item.declarationReference === selectedDeletionVectorReference
      )) ?? null
    : null;
  const selectedDetailKey = selectedManifestEntry?.manifestEntryReference
    ?? selectedChangelogEntry?.manifestEntryReference
    ?? selectedDeletionVector?.declarationReference
    ?? null;
  const projectedRows = rowsForPaimonAccountPage(page, { t, formats, drills });
  // Once a retained item's detail is already projected above its collection,
  // retaining the same row's chevron promises a deeper destination but only
  // re-enters the current Route. Keep peer rows navigable and make the selected
  // selected item an honest plain reading.
  const rows = selectedDetailKey
    ? projectedRows.map((row) => row.key === selectedDetailKey
      ? { ...row, onActivate: undefined }
      : row)
    : projectedRows;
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
  const slice = pageWindow({
    offset: page.offset,
    limit: page.limit,
    total: page.total,
    itemCount: page.items.length,
  });
  // The page-level coverage and origin qualify every row equally, so they are
  // stated once beside the window rather than repeated down a column.
  const range = t("paimon.accountPageRange", {
    first: formats.number(slice.first),
    last: formats.number(slice.last),
    total: formats.number(page.total),
    coverage: coverageDetail(page.coverage, t, formats),
    origin: t(`paimon.origin.${page.origin}` as const),
  });
  // A collection that fits in one page is not a window over anything, so it is
  // offered no pager; a page being replaced still says so.
  const paged = page.total > page.limit;
  const framed = pending !== null || paged;
  return (
    <div className="native-detail-page paimon-account-page">
      {selectedManifestEntry && (
        <PaimonManifestEntryOccurrenceView
          entry={selectedManifestEntry}
          drills={drills}
        />
      )}
      {selectedChangelogEntry && (
        <PaimonChangelogOccurrenceView entry={selectedChangelogEntry} />
      )}
      {selectedDeletionVector && (
        <PaimonDeletionVectorDeclarationView
          declaration={selectedDeletionVector}
          drills={drills}
        />
      )}
      <Panel
        title={pageTitle(page, t)}
        subtitle={purpose
          ? t("paimon.accountPagePurposeSubtitle", { purpose, summary: range })
          : range}
        surface="metadata"
        flush
        actions={framed && (
          <span className="tag-row">
            {pending && (
              <span className="loading-label" role="status">
                <Spinner /> {t("paimon.accountPageReplacing")}
              </span>
            )}
            {paged && (
              <Pager
                offset={page.offset}
                limit={page.limit}
                total={page.total}
                itemCount={page.items.length}
                disabled={pending !== null}
                previousLabel={t("paimon.previousPage")}
                nextLabel={t("paimon.nextPage")}
                onPageChange={(offset) => void actions.loadCurrentRevisionPage({
                  kind: page.kind,
                  parent: page.parent,
                  offset,
                  limit: page.limit,
                })}
              />
            )}
          </span>
        )}
      >
        <VirtualTable
          ariaLabel={pageTitle(page, t)}
          columns={accountColumns(rows, {
            t,
            formats,
            disabled: pending !== null,
            activeRawReference,
            onOpenRawValue: (reference) => void actions.loadCurrentRevisionRawValue(
              reference,
            ),
          })}
          rows={rows}
          rowKey={(row) => row.key}
          selectedKey={activeRawRow?.key ?? selectedDetailKey}
          emptyLabel={emptyClaim(page.kind, t)}
          height={TABLE_HEIGHT.virtual}
        />
        {page.reason && (
          <div className="page-detail-state is-error" role="alert">
            <p>{page.reason}</p>
          </div>
        )}
        {projection.currentRevisionPageError && (
          <div className="page-detail-state is-error" role="alert">
            <p>{projection.currentRevisionPageError}</p>
          </div>
        )}
      </Panel>
      <PaimonRawValueWindowView
        data={data}
        expectedReference={activeRawRow?.rawReference ?? null}
        evidenceLabel={activeRawRow?.evidence}
      />
    </div>
  );
}

function PaimonManifestEntryOccurrenceView({
  entry,
  drills,
}: {
  entry: PaimonManifestEntryItem;
  drills: PaimonAccountDrills;
}) {
  const { t } = useI18n();
  const changeKind = t(`paimon.changeKind.${entry.changeKind}` as const);
  const identityReference = entry.dataFileIdentityReference;
  return (
    <>
      <StructureLedger
        label={t("paimon.manifestOccurrenceLedger", { file: entry.fileName })}
        groups={[{
          id: "paimon-manifest-occurrence",
          icon: "manifest",
          tone: "manifest",
          title: t("paimon.manifestOccurrenceTitle"),
          subtitle: t("paimon.manifestOccurrenceSubtitle"),
          rows: [
            {
              term: t("paimon.entryFile"),
              rank: "lead",
              value: { kind: "code", value: entry.fileName },
            },
            {
              term: t("paimon.entryFormat"),
              value: { kind: "chips", values: [entry.fileFormat] },
            },
            {
              term: t("paimon.manifestRole"),
              value: { kind: "text", value: t(`paimon.manifestRole.${entry.role}` as const) },
            },
            {
              term: t("paimon.entryKind"),
              value: changeKindValue(entry.changeKind, changeKind),
            },
            {
              term: t("paimon.membership"),
              value: membershipValue(entry.membership, t),
            },
            {
              term: t("paimon.sourceOrdinal"),
              value: { kind: "count", value: entry.sourceOrdinal },
            },
            {
              term: t("paimon.manifestEntryReference"),
              rank: "trace",
              value: { kind: "code", value: entry.manifestEntryReference },
            },
            {
              term: t("paimon.dataIdentityReference"),
              rank: "trace",
              // The drill sits on the reference it opens, so the reader can see
              // which identity the claim resolves to before following it.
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
          ],
        }]}
      />
      <div className="physical-rows-notice">
        <strong>{t("paimon.manifestClaim")}</strong>
        <span>{t("paimon.manifestClaimLimit")}</span>
      </div>
    </>
  );
}

function PaimonChangelogOccurrenceView({
  entry,
}: {
  entry: PaimonChangelogEntryItem;
}) {
  const { t } = useI18n();
  const changeKind = t(`paimon.changeKind.${entry.changeKind}` as const);
  return (
    <>
      <StructureLedger
        label={t("paimon.changelogOccurrenceLedger", { file: entry.fileName })}
        groups={[{
          id: "paimon-changelog-occurrence",
          icon: "manifest",
          tone: "manifest",
          title: t("paimon.changelogOccurrenceTitle"),
          subtitle: t("paimon.changelogOccurrenceSubtitle"),
          rows: [
            {
              term: t("paimon.changelogFile"),
              rank: "lead",
              value: { kind: "code", value: entry.fileName },
            },
            {
              term: t("paimon.entryFormat"),
              value: { kind: "chips", values: [entry.fileFormat] },
            },
            {
              term: t("paimon.entryKind"),
              value: changeKindValue(entry.changeKind, changeKind),
            },
            {
              term: t("paimon.physicalRecords"),
              value: numericValue(entry.physicalRecords, "count", t),
            },
            {
              term: t("paimon.sourceOrdinal"),
              value: { kind: "count", value: entry.sourceOrdinal },
            },
            {
              term: t("paimon.ledgerProvenance"),
              rank: "trace",
              value: { kind: "code", value: entry.provenance.class },
            },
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
          ],
        }]}
      />
      <div className="physical-rows-notice">
        <strong>{t("paimon.changelogClaim")}</strong>
        <span>{t("paimon.changelogOccurrenceLimit")}</span>
      </div>
    </>
  );
}

function PaimonDeletionVectorDeclarationView({
  declaration,
  drills,
}: {
  declaration: PaimonDeletionVectorItem;
  drills: PaimonAccountDrills;
}) {
  const { t } = useI18n();
  const identityReference = declaration.association === "exact"
    ? declaration.dataFileIdentityReference
    : null;
  return (
    <>
      <StructureLedger
        label={t("paimon.deletionVectorLedger", { file: declaration.declaredFileName })}
        groups={[{
          id: "paimon-deletion-vector-declaration",
          icon: "manifest",
          tone: "manifest",
          title: t("paimon.deletionVectorDeclarationTitle"),
          subtitle: t("paimon.deletionVectorDeclarationSubtitle"),
          rows: [
            {
              term: t("paimon.entryFile"),
              rank: "lead",
              value: { kind: "code", value: declaration.declaredFileName },
            },
            {
              term: t("paimon.deletionVectorAssociation"),
              value: {
                kind: "rendered",
                label: t(`paimon.deletionVectorAssociation.${declaration.association}` as const),
                content: (
                  <Tag tone={declaration.association === "exact"
                    ? "positive"
                    : declaration.association === "conflict"
                      ? "warning"
                      : "neutral"}
                  >
                    {t(`paimon.deletionVectorAssociation.${declaration.association}` as const)}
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
            {
              term: t("paimon.cardinality"),
              value: numericValue(declaration.cardinality, "count", t),
            },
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
          ],
        }]}
      />
      <div className="physical-rows-notice">
        <strong>{t("paimon.deletionVectorClaim")}</strong>
        <span>{t("paimon.deletionVectorClaimLimit")}</span>
      </div>
    </>
  );
}

export function PaimonDataFileIdentityPanel({
  identity,
  actions,
}: {
  identity: PaimonDataFileIdentityItem;
  actions?: PaimonInspectorActions;
}) {
  const { formats, t } = useI18n();
  const rawStatisticsReference = "rawRetainedValueReference" in identity.statistics
    ? identity.statistics.rawRetainedValueReference
    : null;
  const structure = dataFileStructurePresentation(identity, t);
  const canOpenStandalone = Boolean(
    actions
    && identity.membership === "active"
    && identity.fileReference
    && identity.structureAvailability.status === "available",
  );
  return (
    <Panel
      title={t("paimon.dataFileIdentityTitle")}
      subtitle={t("paimon.dataFileIdentitySubtitle")}
      surface="metadata"
      actions={canOpenStandalone && (
        <button
          type="button"
          className="ghost-button"
          title={t("paimon.openDataFileNewTabHelp")}
          onClick={() => void actions!.openDataFileReferenceAsTarget(
            identity.fileReference!,
          )}
        >
          <WorkbenchIcon name="duplicate" />
          <span>{t("paimon.openDataFileNewTab")}</span>
        </button>
      )}
    >
      <StructureLedger
        label={t("paimon.dataFileIdentityLedger", { file: identity.fileName })}
        groups={[
          {
            id: "paimon-identity-facts",
            icon: "dataFile",
            tone: "data",
            title: t("paimon.identityFacts"),
            subtitle: t("paimon.identityFactsSubtitle"),
            rows: [
              {
                term: t("paimon.entryFile"),
                rank: "lead",
                value: { kind: "code", value: identity.fileName },
              },
              {
                term: t("paimon.entryFormat"),
                value: { kind: "chips", values: [identity.fileFormat] },
              },
              {
                term: t("paimon.entryRows"),
                value: numericValue(identity.physicalRecords, "count", t),
              },
              {
                term: t("paimon.entrySize"),
                value: numericValue(identity.fileBytes, "bytes", t),
              },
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
            ],
          },
          {
            id: "paimon-identity-admission",
            icon: "evidence",
            tone: "file",
            title: t("paimon.admission"),
            subtitle: t("paimon.admissionSubtitle"),
            rows: [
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
                value: {
                  kind: "count",
                  value: identity.manifestEntryReferences.length,
                },
              },
            ],
          },
          {
            id: "paimon-identity-statistics",
            icon: "results",
            tone: "schema",
            title: t("paimon.statistics"),
            subtitle: t("paimon.statisticsSubtitle"),
            rows: [
              {
                term: t("paimon.statistics"),
                rank: "lead",
                value: {
                  kind: "text",
                  value: statisticsDisposition(identity.statistics, t, formats),
                },
              },
              {
                term: t("paimon.statisticsRawReference"),
                rank: "trace",
                // The typed disposition above is decoder output; these are the
                // bytes it was decoded from, so opening them is a drill into
                // the same reading one layer down.
                value: rawStatisticsReference === null
                  ? { kind: "missing", label: t("inspector.notReported") }
                  : actions
                    ? {
                        kind: "rendered",
                        label: rawStatisticsReference,
                        content: (
                          <DrillLink
                            aria-label={t("paimon.openRawStatistics")}
                            onClick={() => void actions.loadCurrentRevisionRawValue(
                              rawStatisticsReference,
                            )}
                          >
                            <code>{rawStatisticsReference}</code>
                          </DrillLink>
                        ),
                      }
                    : { kind: "code", value: rawStatisticsReference },
              },
            ],
          },
        ]}
      />
      <div className="physical-rows-notice">
        <strong>{t("paimon.physicalRecords")}</strong>
        <span>{t("paimon.physicalRecordsNotLogical")}</span>
      </div>
    </Panel>
  );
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
  return (
    <Panel
      title={t("paimon.rawValuesTitle")}
      subtitle={subject}
      surface="metadata"
    >
      <StructureLedger
        label={t("paimon.rawValueLedger", { evidence: subject })}
        groups={[{
          id: "paimon-raw-window",
          icon: "evidence",
          tone: "file",
          title: t("paimon.rawValueBounded"),
          subtitle: t("paimon.rawValueBoundedSubtitle"),
          rows: [
            {
              term: t("paimon.rawValueReference"),
              rank: "trace",
              value: { kind: "code", value: raw.reference },
            },
            // A window row appears only once bytes have arrived: a window that
            // has not opened yet is not a window the source failed to report.
            ...(raw.data
              ? [{
                  term: t("paimon.rawValueRetained"),
                  value: {
                    kind: "text" as const,
                    value: t("paimon.rawValueWindow", {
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
                    }),
                  },
                }]
              : []),
          ],
        }]}
      />
      {raw.pending && (
        <span className="loading-label" role="status">
          <Spinner /> {t("paimon.rawValueLoading")}
        </span>
      )}
      {raw.error && (
        <div className="page-detail-state is-error" role="alert">
          <p>{raw.error}</p>
        </div>
      )}
      {raw.data && (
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
      )}
    </Panel>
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
  t: ReturnType<typeof useI18n>["t"];
  formats: ReturnType<typeof useI18n>["formats"];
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
    t: ReturnType<typeof useI18n>["t"];
    formats: ReturnType<typeof useI18n>["formats"];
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
              <button
                key={action.key}
                type="button"
                className="ghost-button"
                disabled={disabled}
                title={action.label}
                onClick={action.onInvoke}
              >
                <WorkbenchIcon name="dataFile" />
                <span>{action.label}</span>
              </button>
            ))}
            {rawReference && (
              <button
                type="button"
                className="ghost-button"
                disabled={disabled}
                aria-pressed={activeRawReference === rawReference}
                aria-label={t("paimon.openRawValue", { evidence: row.evidence })}
                title={t("paimon.openRawValue", { evidence: row.evidence })}
                onClick={() => onOpenRawValue(rawReference)}
              >
                <WorkbenchIcon name="evidence" />
                <span>{t("paimon.rawValueAction")}</span>
              </button>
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
  t: ReturnType<typeof useI18n>["t"],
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
  t: ReturnType<typeof useI18n>["t"],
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
  t: ReturnType<typeof useI18n>["t"],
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
  t: ReturnType<typeof useI18n>["t"],
  formats: ReturnType<typeof useI18n>["formats"],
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
  t: ReturnType<typeof useI18n>["t"],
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
  t: ReturnType<typeof useI18n>["t"],
): string | null {
  if (kind === "manifestEntries") return t("paimon.manifestEntriesPurpose");
  if (kind === "bucketCoordinates") return t("paimon.bucketCoordinatesPurpose");
  if (kind === "deletionVectors") return t("paimon.deletionVectorsPurpose");
  return null;
}

function dataFileIdentityPurpose(
  page: Extract<PaimonAccountPage, { kind: "dataFileIdentities" }>,
  t: ReturnType<typeof useI18n>["t"],
  formats: ReturnType<typeof useI18n>["formats"],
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
  t: ReturnType<typeof useI18n>["t"],
  formats: ReturnType<typeof useI18n>["formats"],
): EvidenceValue {
  if (section.status === "available") {
    return { kind: "count", value: section.total };
  }
  return { kind: "missing", label: coverageDetail(section.coverage, t, formats) };
}

function coverageDetail(
  coverage: PaimonAccountCoverage,
  t: ReturnType<typeof useI18n>["t"],
  formats: ReturnType<typeof useI18n>["formats"],
): string {
  if (coverage.status === "notRetained") {
    return coverage.axis !== null && coverage.limit !== null
      ? t("paimon.coverageBound", {
          axis: coverage.axis,
          attempted: formats.number(coverage.attempted),
          limit: formats.number(coverage.limit),
        })
      : t("paimon.coverage.notRetained");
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

function pageTitle(
  page: PaimonAccountPage,
  t: ReturnType<typeof useI18n>["t"],
) {
  if (
    page.kind === "dataFileIdentities"
    && page.parent?.kind === "bucketCoordinate"
  ) return t("paimon.page.bucketDataFileIdentities");
  return t(`paimon.page.${page.kind}` as const);
}

function emptyClaim(
  kind: PaimonAccountPage["kind"],
  t: ReturnType<typeof useI18n>["t"],
) {
  if (kind === "changelogEntries") return t("paimon.noDeclaredChangelog");
  if (kind === "deletionVectors") return t("paimon.noDeclaredDeletionVectors");
  return t("paimon.accountPageEmpty");
}
