import type { ReactNode } from "react";
import type {
  InspectionRoute,
  PaimonAccountPage,
  PaimonAccountPageRequest,
  PaimonCurrentRevisionSectionKey,
  PaimonCurrentRevisionRoot,
  PaimonInspectorActions,
  PaimonInspectorData,
  PaimonDataFileIdentityItem,
} from "../../types";
import { useI18n } from "../../i18n";
import { paimonRoute } from "../../workbench/inspectionRoute";
import { PAIMON_ACCOUNT_PAGE_LIMIT } from "../../workbench/paimonCurrentRevisionState";
import { Panel } from "../primitives/Panel";
import { Pager } from "../table/Pager";
import { Tag } from "../primitives/Tag";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";

const SECTION_ORDER: readonly PaimonCurrentRevisionSectionKey[] = [
  "revisionRoots",
  "manifestLedger",
  "activeFiles",
  "layout",
  "changelog",
  "indexes",
  "deletionVectors",
  "providerInventory",
];

export function PaimonCurrentRevisionView({
  data,
  actions,
  onNavigate,
}: {
  data: PaimonInspectorData;
  actions: PaimonInspectorActions;
  onNavigate(route: InspectionRoute): void;
}) {
  const { t } = useI18n();
  const projection = data.sessionProjection;
  const root = projection.currentRevision;
  if (!root) {
    return (
      <Panel title={t("paimon.currentRevisionTitle")} surface="metadata">
        <div
          className="paimon-current-empty"
          role={projection.currentRevisionRootPending ? "status" : "alert"}
          aria-busy={projection.currentRevisionRootPending}
        >
          <WorkbenchIcon name="snapshot" />
          <strong>
            {projection.currentRevisionRootPending
              ? t("paimon.currentRevisionLoading")
              : t("paimon.currentRevisionUnavailable")}
          </strong>
          {projection.currentRevisionRootError && <p>{projection.currentRevisionRootError}</p>}
          {!projection.currentRevisionRootPending && (
            <button type="button" onClick={() => void actions.loadCurrentRevisionRoot()}>
              {t("paimon.retryRetainedProjection")}
            </button>
          )}
        </div>
      </Panel>
    );
  }

  return (
    <div className="paimon-current-revision">
      <header className="paimon-current-heading">
        <div>
          <span className="paimon-current-kicker">{t("paimon.revisionBoundStructure")}</span>
          <h1>{t("paimon.currentRevisionTitle")}</h1>
          <p>{t("paimon.currentRevisionQuestion")}</p>
        </div>
        <div className="paimon-current-heading__badges">
          <Tag tone={root.origin === "browserMock" ? "warning" : "positive"}>
            {root.origin}
          </Tag>
          <Tag tone={root.providerInventory.status === "agrees" ? "positive" : "warning"}>
            {t("paimon.providerInventoryBadge", {
              status: root.providerInventory.status,
            })}
          </Tag>
          <code>{root.targetRevision.sourceRevision}</code>
        </div>
      </header>

      <aside className="paimon-evidence-spine" aria-label={t("paimon.evidenceSpineAria")}>
        <EvidenceStep number={1} title={t("paimon.spineBindRevision")}>
          {root.targetRevision.branch} · Snapshot {root.targetRevision.snapshotId ?? "∅"}
          {" · Schema "}{root.targetRevision.schemaId}
        </EvidenceStep>
        <EvidenceStep number={2} title={t("paimon.spineReplayLedgers")}>
          {t("paimon.spineReplayLedgersDetail")}
        </EvidenceStep>
        <EvidenceStep number={3} title={t("paimon.spineExplainAdmission")}>
          {t("paimon.spineExplainAdmissionDetail")}
        </EvidenceStep>
      </aside>

      <section className="paimon-account-sections" aria-label={t("paimon.accountSectionsAria")}>
        {SECTION_ORDER.map((key) => {
          const section = root.sections[key];
          const destination = paimonCurrentRevisionSectionRoute(key);
          return (
            <article key={key} className={`paimon-account-section is-${section.status}`}>
              <Tag tone={section.status === "available" ? "positive" : "warning"}>
                {section.status}
              </Tag>
              <div>
                <strong>{t(sectionLabel(key))}</strong>
                <p>{sectionSummary(section)}</p>
                <small>
                  {section.provenance
                    ? `${section.provenance.class} · ${section.provenance.producer}`
                    : t("paimon.provenanceNotReported")}
                  {" · "}{section.coverage.status} · {root.policyVersion}
                </small>
              </div>
              {destination && section.status === "available" && (
                <button
                  type="button"
                  aria-label={t("paimon.openAccountSection", {
                    section: t(sectionLabel(key)),
                  })}
                  onClick={() => onNavigate(destination)}
                >
                  →
                </button>
              )}
            </article>
          );
        })}
      </section>

      <Panel
        title={t("paimon.capabilitiesTitle")}
        subtitle={t("paimon.capabilitiesSubtitle")}
        surface="metadata"
      >
        <div className="paimon-capability-ledger" role="table" aria-label={t("paimon.capabilitiesTitle")}>
          {root.capabilities.map((capability) => (
            <div role="row" key={`${capability.family}:${capability.surface}`}>
              <code role="cell">{capability.family}</code>
              <span role="cell">{capability.surface}</span>
              <Tag tone={capability.support === "implemented" ? "positive" : "warning"}>
                {capability.support}
              </Tag>
              <span role="cell">{capability.reason ?? capability.basis}</span>
            </div>
          ))}
        </div>
      </Panel>

      <section className="paimon-causal-limits" aria-label={t("paimon.causalLimitsTitle")}>
        <strong>{t("paimon.causalLimitsTitle")}</strong>
        <ul>{root.causalLimits.map((limit) => <li key={limit}>{limit}</li>)}</ul>
      </section>
    </div>
  );
}

function EvidenceStep({
  number,
  title,
  children,
}: {
  number: number;
  title: string;
  children: ReactNode;
}) {
  return (
    <div className="paimon-evidence-step">
      <span>{number}</span>
      <div><strong>{title}</strong><small>{children}</small></div>
    </div>
  );
}

export function PaimonAccountPageView({
  data,
  actions,
  onNavigate,
}: {
  data: PaimonInspectorData;
  actions: PaimonInspectorActions;
  onNavigate(route: InspectionRoute): void;
}) {
  const { t } = useI18n();
  const projection = data.sessionProjection;
  const page = projection.currentRevisionPage;
  const pending = projection.currentRevisionPagePending;
  if (!page) {
    return (
      <Panel title={t("paimon.accountLedgerTitle")} surface="metadata">
        <div className="paimon-current-empty" role="status" aria-busy={pending !== null}>
          <WorkbenchIcon name="evidence" />
          <strong>{pending ? t("paimon.accountPageLoading") : t("paimon.accountPageEmpty")}</strong>
          {projection.currentRevisionPageError && <p>{projection.currentRevisionPageError}</p>}
        </div>
      </Panel>
    );
  }

  const rows = rowsForPaimonAccountPage(page);
  return (
    <Panel
      title={pageTitle(page, t)}
      subtitle={`${page.origin} · ${page.coverage.status}`}
      surface="metadata"
      flush
      actions={(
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
    >
      <div
        className="paimon-account-ledger"
        role="table"
        aria-label={pageTitle(page, t)}
        aria-busy={pending !== null}
      >
        <div className="paimon-account-ledger__header" role="row">
          <span role="columnheader">{t("paimon.ledgerEvidence")}</span>
          <span role="columnheader">{t("paimon.ledgerValue")}</span>
          <span role="columnheader">{t("paimon.ledgerProvenance")}</span>
          <span role="columnheader">{t("paimon.ledgerCoverage")}</span>
        </div>
        {rows.map((row) => (
          <button
            type="button"
            role="row"
            key={row.key}
            disabled={!row.onActivate || pending !== null}
            onClick={() => row.onActivate?.(actions, onNavigate)}
          >
            <strong role="cell">{row.evidence}</strong>
            <code role="cell">{row.value}</code>
            <span role="cell">{row.provenance}</span>
            <span role="cell">{page.coverage.status}</span>
          </button>
        ))}
        {rows.length === 0 && (
          <p className="paimon-account-ledger__empty">{emptyClaim(page.kind, t)}</p>
        )}
      </div>
      {pending && page && (
        <p className="paimon-account-replacement" role="status">
          {t("paimon.accountPageReplacing")}
        </p>
      )}
      {projection.currentRevisionPageError && (
        <p className="paimon-account-error" role="alert">
          {projection.currentRevisionPageError}
        </p>
      )}
    </Panel>
  );
}

export function PaimonDataFileIdentityPanel({
  identity,
  onOpenAsTarget,
}: {
  identity: PaimonDataFileIdentityItem;
  onOpenAsTarget?(): void;
}) {
  const { t } = useI18n();
  return (
    <Panel
      title={t("paimon.dataFileTitle")}
      subtitle={t("paimon.dataFileIdentitySubtitle")}
      surface="metadata"
    >
      <dl className="paimon-data-identity">
        <div><dt>{t("paimon.entryFile")}</dt><dd><code>{identity.fileName}</code></dd></div>
        <div><dt>{t("paimon.membership")}</dt><dd>{identity.membership}</dd></div>
        <div><dt>{t("paimon.entryFormat")}</dt><dd>{identity.fileFormat}</dd></div>
        <div><dt>{t("paimon.entryRows")}</dt><dd>{identity.physicalRecords}</dd></div>
        <div><dt>{t("paimon.entrySize")}</dt><dd>{identity.fileBytes}</dd></div>
        <div><dt>{t("paimon.entrySequence")}</dt><dd>{identity.minSequenceNumber === null
          ? t("inspector.notReported")
          : `${identity.minSequenceNumber}–${identity.maxSequenceNumber}`}</dd></div>
        <div>
          <dt>{t("paimon.dataIdentityReference")}</dt>
          <dd><code>{identity.dataFileIdentityReference}</code></dd>
        </div>
        <div>
          <dt>{t("paimon.dataFileStructure")}</dt>
          <dd>{identity.structureAvailability.status}</dd>
        </div>
        <div>
          <dt>{t("paimon.statistics")}</dt>
          <dd>{identity.statistics.status}{identity.statistics.status === "available"
            ? ` · ${identity.statistics.typedFieldCount} typed fields`
            : "reason" in identity.statistics
              ? ` · ${identity.statistics.reason}`
              : ""}</dd>
        </div>
        <div>
          <dt>{t("paimon.statisticsRawReference")}</dt>
          <dd><code>{identity.statistics.rawRetainedValueReference}</code></dd>
        </div>
      </dl>
      <p className="paimon-account-limit">{t("paimon.physicalRecordsNotLogical")}</p>
      {identity.structureAvailability.status === "available"
        && onOpenAsTarget && (
        <div className="drill-in-state is-available">
          <Tag tone="positive">{t("paimon.drillInAvailable")}</Tag>
          <p>{t("paimon.drillInAvailableDetail")}</p>
          <button type="button" className="ghost-button" onClick={onOpenAsTarget}>
            {t("paimon.openAsStandaloneFormat", {
              format: identity.fileFormat.toUpperCase(),
            })}
          </button>
          <p className="muted">{t("paimon.openAsStandaloneDetail")}</p>
        </div>
      )}
    </Panel>
  );
}

export interface AccountRow {
  key: string;
  evidence: string;
  value: string;
  provenance: string;
  onActivate?: (
    actions: PaimonInspectorActions,
    onNavigate: (route: InspectionRoute) => void,
  ) => void;
}

export function rowsForPaimonAccountPage(page: PaimonAccountPage): AccountRow[] {
  const accountRequest = {
    kind: page.kind,
    parent: page.parent,
    offset: page.offset,
    limit: page.limit,
  } as PaimonAccountPageRequest;
  switch (page.kind) {
    case "manifestOccurrences":
      return page.items.map((item) => ({
        key: item.manifestOccurrenceReference,
        evidence: `${item.role} · ${item.manifestFileName}`,
        value: `${item.entryCount} entries · ${item.declaringManifestList}`,
        provenance: item.provenance.class,
        onActivate: (_actions, navigate) => navigate({
          root: "file",
          file: paimonRoute({
            page: "manifest",
            manifest: item.manifestFileName,
            manifestOccurrenceReference: item.manifestOccurrenceReference,
            accountRequest,
          }),
        }),
      }));
    case "manifestArtifacts":
      return page.items.map((item) => ({
        key: item.manifestArtifactReference,
        evidence: item.manifestFileName,
        value: `${item.entryCount} entries · ${item.observedBytes ?? "bytes not reported"}`,
        provenance: item.provenance.class,
        onActivate: (actions) => void actions.loadCurrentRevisionPage({
          kind: "manifestEntries",
          parent: {
            kind: "manifestArtifact",
            manifestArtifactReference: item.manifestArtifactReference,
          },
          offset: 0,
          limit: PAIMON_ACCOUNT_PAGE_LIMIT,
        }),
      }));
    case "manifestEntries":
      return page.items.map((item) => ({
        key: item.manifestEntryReference,
        evidence: `${item.changeKind} · ${item.fileName}`,
        value: `${item.membership ?? "no identity"}${item.retainedValueReference
          ? ` · raw ${item.retainedValueReference}`
          : ""}`,
        provenance: item.provenance.class,
        onActivate: (actions, navigate) => {
          if (item.dataFileIdentityReference) {
            void actions.revealDataFileIdentity(item.dataFileIdentityReference);
            return;
          }
          navigate({
            root: "file",
            file: paimonRoute({
              page: "manifest-entry",
              manifestEntryReference: item.manifestEntryReference,
              accountRequest,
            }),
          });
        },
      }));
    case "dataFileIdentities":
      return page.items.map((item) => ({
        key: item.dataFileIdentityReference,
        evidence: item.fileName,
        value: `${item.membership} · ${item.physicalRecords} physical records`,
        provenance: item.provenance.class,
        onActivate: (actions) => {
          void actions.revealDataFileIdentity(item.dataFileIdentityReference);
        },
      }));
    case "partitions":
      return page.items.map((item) => ({
        key: item.partitionReference,
        evidence: item.typedValues.status === "available"
          ? item.typedValues.values.join(" / ")
          : item.rawBinaryRowHex,
        value: `${item.activeFiles} files · ${item.physicalRecords} physical records · raw ${item.rawBinaryRowHex}`,
        provenance: item.provenance.class,
        onActivate: (actions, navigate) => {
          navigate({
            root: "file",
            file: paimonRoute({
              page: "layout",
              partitionReference: item.partitionReference,
              accountRequest: {
                kind: "bucketCoordinates",
                parent: { kind: "partition", partitionReference: item.partitionReference },
                offset: 0,
                limit: PAIMON_ACCOUNT_PAGE_LIMIT,
              },
            }),
          });
        },
      }));
    case "bucketCoordinates":
      return page.items.map((item) => ({
        key: item.bucketCoordinateReference,
        evidence: `${item.mode} · bucket ${item.bucketId}`,
        value: `${item.activeFiles} files · total ${item.fileWrittenTotalBuckets}`,
        provenance: item.provenance.class,
        onActivate: (_actions, navigate) => navigate({
          root: "file",
          file: paimonRoute({
            page: "layout",
            partitionReference: item.partitionReference,
            bucketReference: item.bucketCoordinateReference,
            accountRequest,
          }),
        }),
      }));
    case "changelogEntries":
      return page.items.map((item) => ({
        key: item.manifestEntryReference,
        evidence: `${item.changeKind} · ${item.fileName}`,
        value: `${item.physicalRecords} physical changelog records`,
        provenance: item.provenance.class,
        onActivate: (_actions, navigate) => navigate({
          root: "file",
          file: paimonRoute({
            page: "changelog",
            manifestEntryReference: item.manifestEntryReference,
            accountRequest,
          }),
        }),
      }));
    case "indexEntries":
      return page.items.map((item) => ({
        key: item.indexEntryReference,
        evidence: `${item.changeKind} · ${item.indexType}`,
        value: `${item.providerVisible ? "provider-visible ADD" : "not provider-visible"}${item.retainedValueReference
          ? ` · raw ${item.retainedValueReference}`
          : ""}`,
        provenance: item.provenance.class,
        onActivate: (_actions, navigate) => {
          const deletionVectorsRequest: PaimonAccountPageRequest = {
            kind: "deletionVectors",
            parent: { kind: "indexEntry", indexEntryReference: item.indexEntryReference },
            offset: 0,
            limit: PAIMON_ACCOUNT_PAGE_LIMIT,
          };
          navigate({
            root: "file",
            file: paimonRoute({
              page: "index",
              indexEntryReference: item.indexEntryReference,
              accountRequest: deletionVectorsRequest,
            }),
          });
        },
      }));
    case "deletionVectors":
      return page.items.map((item) => ({
        key: item.declarationReference,
        evidence: item.declaredFileName,
        value: `${item.offset}+${item.length} · cardinality ${item.cardinality ?? "not reported"}`,
        provenance: item.provenance.class,
        onActivate: (_actions, navigate) => navigate({
          root: "file",
          file: paimonRoute({
            page: "deletion-vector",
            declarationReference: item.declarationReference,
            accountRequest,
          }),
        }),
      }));
  }
}

export function paimonCurrentRevisionSectionRoute(
  key: PaimonCurrentRevisionSectionKey,
): InspectionRoute | null {
  if (key === "manifestLedger") {
    return { root: "file", file: paimonRoute({ page: "manifests" }) };
  }
  if (key === "activeFiles") {
    return { root: "file", file: paimonRoute({ page: "data-files" }) };
  }
  if (key === "layout") return { root: "file", file: paimonRoute({ page: "layout" }) };
  if (key === "changelog") {
    return { root: "file", file: paimonRoute({ page: "changelog" }) };
  }
  if (key === "indexes" || key === "deletionVectors") {
    return { root: "file", file: paimonRoute({ page: "index" }) };
  }
  return null;
}

function sectionLabel(key: PaimonCurrentRevisionSectionKey) {
  return `paimon.section.${key}` as const;
}

function sectionSummary(section: PaimonCurrentRevisionRoot["sections"][PaimonCurrentRevisionSectionKey]) {
  if (section.status === "available") return `${section.total} · complete`;
  return section.coverage.status === "notRetained"
    ? `${section.coverage.axis}: ${section.coverage.attempted} / ${section.coverage.limit}`
    : section.coverage.reason ?? section.coverage.status;
}

function pageTitle(
  page: PaimonAccountPage,
  t: ReturnType<typeof useI18n>["t"],
) {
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
