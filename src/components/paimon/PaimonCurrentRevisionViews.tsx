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
import { cx } from "../../shared/classNames";
import { paimonRoute } from "../../workbench/inspectionRoute";
import {
  formatPaimonPartitionValues,
  PAIMON_ACCOUNT_PAGE_LIMIT,
} from "../../workbench/paimonCurrentRevisionState";
import { Panel } from "../primitives/Panel";
import { Pager } from "../table/Pager";
import { Tag } from "../primitives/Tag";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { ReadonlyJsonCodeViewer } from "../code/ReadonlyJsonCodeViewer";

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
              <code role="cell">{capability.dependencyRevision}</code>
            </div>
          ))}
        </div>
      </Panel>

      <section className="paimon-causal-limits" aria-label={t("paimon.causalLimitsTitle")}>
        <strong>{t("paimon.causalLimitsTitle")}</strong>
        <ul>{root.causalLimits.map((limit) => (
          <li key={limit}>{t(`paimon.causalLimit.${limit}` as const)}</li>
        ))}</ul>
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
  const { formats, t } = useI18n();
  const projection = data.sessionProjection;
  const page = projection.currentRevisionPage;
  const pending = projection.currentRevisionPagePending;
  if (!page) {
    return (
      <div className="native-detail-page paimon-account-page">
        <Panel title={t("paimon.accountLedgerTitle")} surface="metadata">
          <div className="paimon-current-empty" role="status" aria-busy={pending !== null}>
            <WorkbenchIcon name="evidence" />
            <strong>{pending ? t("paimon.accountPageLoading") : t("paimon.accountPageEmpty")}</strong>
            {projection.currentRevisionPageError && <p>{projection.currentRevisionPageError}</p>}
          </div>
        </Panel>
      </div>
    );
  }

  const rows = rowsForPaimonAccountPage(page);
  const activeRawReference = projection.currentRevisionRawValue?.reference ?? null;
  const activeRawRow = rows.find((row) => row.rawReference === activeRawReference) ?? null;
  return (
    <div className="native-detail-page paimon-account-page">
      <Panel
        className="paimon-account-page__ledger"
        title={pageTitle(page, t)}
        subtitle={t("paimon.accountPageSubtitle", {
          count: formats.number(page.total),
          status: page.coverage.status,
          origin: page.origin,
        })}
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
            <span role="columnheader">{t("paimon.ledgerActions")}</span>
          </div>
          {rows.map((row) => (
            <div
              role="row"
              key={row.key}
              className={cx(
                "paimon-account-ledger__row",
                activeRawReference === row.rawReference && "is-raw-active",
              )}
            >
              <span className="paimon-account-ledger__evidence" role="cell">
                {row.onActivate ? (
                  <button
                    type="button"
                    disabled={pending !== null}
                    aria-label={t("paimon.openLedgerEvidence", {
                      evidence: row.evidence,
                    })}
                    onClick={() => row.onActivate?.(actions, onNavigate)}
                  >
                    <strong>{row.evidence}</strong>
                    <WorkbenchIcon name="navigate" />
                  </button>
                ) : <strong>{row.evidence}</strong>}
              </span>
              <code
                className="paimon-account-ledger__value"
                role="cell"
                data-label={t("paimon.ledgerValue")}
                title={row.value}
              >{row.value}</code>
              <span
                className="paimon-account-ledger__provenance"
                role="cell"
                data-label={t("paimon.ledgerProvenance")}
              ><Tag>{row.provenance}</Tag></span>
              <span
                className="paimon-account-ledger__coverage"
                role="cell"
                data-label={t("paimon.ledgerCoverage")}
              >
                <Tag tone={page.coverage.status === "complete" ? "positive" : "warning"}>
                  {page.coverage.status}
                </Tag>
              </span>
              <span className="paimon-account-ledger__actions" role="cell">
                {row.rawReference && (
                  <button
                    type="button"
                    className="paimon-account-ledger__raw"
                    disabled={pending !== null}
                    aria-pressed={activeRawReference === row.rawReference}
                    aria-label={t("paimon.openRawValue", { evidence: row.evidence })}
                    title={t("paimon.openRawValue", { evidence: row.evidence })}
                    onClick={() => void actions.loadCurrentRevisionRawValue(row.rawReference!)}
                  >
                    <WorkbenchIcon name="evidence" />
                    <span>{t("paimon.rawValueAction")}</span>
                  </button>
                )}
              </span>
            </div>
          ))}
          {rows.length === 0 && (
            <p className="paimon-account-ledger__empty">{emptyClaim(page.kind, t)}</p>
          )}
          {page.reason && (
            <p className="paimon-account-error" role="alert">{page.reason}</p>
          )}
        </div>
        {pending && (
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
      <PaimonRawValueWindowView
        data={data}
        expectedReference={activeRawRow?.rawReference ?? null}
        evidenceLabel={activeRawRow?.evidence}
      />
    </div>
  );
}

export function PaimonDataFileIdentityPanel({
  identity,
  actions,
}: {
  identity: PaimonDataFileIdentityItem;
  actions?: PaimonInspectorActions;
}) {
  const { t } = useI18n();
  const rawStatisticsReference = "rawRetainedValueReference" in identity.statistics
    ? identity.statistics.rawRetainedValueReference
    : null;
  const canOpenStandalone = Boolean(actions && identity.fileReference);
  return (
    <Panel
      title={t("paimon.dataFileTitle")}
      subtitle={t("paimon.dataFileIdentitySubtitle")}
      surface="metadata"
      actions={canOpenStandalone && (
        <button
          type="button"
          className="ghost-button paimon-open-standalone"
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
      <dl className="paimon-data-identity">
        <div><dt>{t("paimon.entryFile")}</dt><dd><code>{identity.fileName}</code></dd></div>
        <div><dt>{t("paimon.membership")}</dt><dd>{identity.membership}</dd></div>
        <div><dt>{t("paimon.entryFormat")}</dt><dd>{identity.fileFormat}</dd></div>
        <div><dt>{t("paimon.entryRows")}</dt><dd>{identity.physicalRecords
          ?? t("inspector.notReported")}</dd></div>
        <div><dt>{t("paimon.entrySize")}</dt><dd>{identity.fileBytes
          ?? t("inspector.notReported")}</dd></div>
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
        {rawStatisticsReference && (
          <div>
            <dt>{t("paimon.statisticsRawReference")}</dt>
            <dd><code>{rawStatisticsReference}</code></dd>
          </div>
        )}
      </dl>
      {actions && rawStatisticsReference && (
        <button
          type="button"
          onClick={() => void actions.loadCurrentRevisionRawValue(
            rawStatisticsReference,
          )}
        >
          {t("paimon.openRawStatistics")}
        </button>
      )}
      <p className="paimon-account-limit">{t("paimon.physicalRecordsNotLogical")}</p>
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
  const { t } = useI18n();
  const raw = data.sessionProjection?.currentRevisionRawValue;
  if (!raw || (expectedReference !== undefined && raw.reference !== expectedReference)) {
    return null;
  }
  const payload = raw.data
    ? projectPaimonRawValuePresentation(raw.data.bytesBase64)
    : null;
  return (
    <section className="paimon-raw-window" aria-live="polite">
      <header>
        <span className="paimon-raw-window__icon"><WorkbenchIcon name="evidence" /></span>
        <span>
          <strong>{t("paimon.rawValuesTitle")}</strong>
          {evidenceLabel && <small>{evidenceLabel}</small>}
        </span>
        <Tag tone="accent">{t("paimon.rawValueBounded")}</Tag>
      </header>
      <div className="paimon-raw-window__reference">
        <span>{t("paimon.rawValueReference")}</span>
        <code title={raw.reference}>{raw.reference}</code>
      </div>
      {raw.pending && <span role="status">{t("paimon.rawValueLoading")}</span>}
      {raw.error && <span role="alert">{raw.error}</span>}
      {raw.data && (
        <div className="paimon-raw-window__payload">
          <small>
            {t("paimon.rawValueWindow", {
              kind: raw.data.kind,
              start: raw.data.offset,
              end: Math.min(raw.data.total, raw.data.offset + (payload?.byteLength ?? 0)),
              total: raw.data.total,
              encoding: payload?.encoding === "utf8"
                ? t("paimon.rawValueUtf8")
                : t("paimon.rawValueBase64"),
            })}
          </small>
          {payload?.encoding === "utf8" && raw.data.kind.toLowerCase().includes("json") ? (
            <ReadonlyJsonCodeViewer
              value={payload.value}
              ariaLabel={t("paimon.rawValuePayload", {
                evidence: evidenceLabel ?? raw.reference,
              })}
              compact
            />
          ) : (
            <pre aria-label={t("paimon.rawValuePayload", {
              evidence: evidenceLabel ?? raw.reference,
            })}>{payload?.value ?? raw.data.bytesBase64}</pre>
          )}
        </div>
      )}
    </section>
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
  evidence: string;
  value: string;
  provenance: string;
  rawReference?: string;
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
        rawReference: item.retainedValueReference,
        onActivate: (_actions, navigate) => navigate({
          root: "file",
          file: paimonRoute({
            page: "manifest",
            manifest: item.manifestFileName,
            manifestOccurrenceReference: item.manifestOccurrenceReference,
            accountRequest: {
              kind: "manifestEntries",
              parent: {
                kind: "manifestArtifact",
                manifestArtifactReference: item.manifestArtifactReference,
              },
              offset: 0,
              limit: PAIMON_ACCOUNT_PAGE_LIMIT,
            },
          }),
        }),
      }));
    case "manifestArtifacts":
      return page.items.map((item) => ({
        key: item.manifestArtifactReference,
        evidence: item.manifestFileName,
        value: `${item.entryCount} entries · ${item.observedBytes ?? "bytes not reported"}`,
        provenance: item.provenance.class,
        rawReference: item.retainedValueReference,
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
        rawReference: item.retainedValueReference,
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
        value: item.physicalRecords === null
          ? `${item.membership} · metadata conflict`
          : `${item.membership} · ${item.physicalRecords} physical records`,
        provenance: item.provenance.class,
        rawReference: "rawRetainedValueReference" in item.statistics
          ? item.statistics.rawRetainedValueReference
          : undefined,
        onActivate: (_actions, navigate) => navigate({
          root: "file",
          file: paimonRoute({
            page: "data-file",
            dataFileIdentityReference: item.dataFileIdentityReference,
            fileReference: item.fileReference,
            within: null,
            accountRequest,
          }),
        }),
      }));
    case "partitions":
      return page.items.map((item) => ({
        key: item.partitionReference,
        evidence: item.typedValues.status === "available"
          ? formatPaimonPartitionValues(item.typedValues.values)
          : item.rawBinaryRowHex,
        value: `${item.activeFiles} files · ${item.physicalRecords} physical records · raw ${item.rawBinaryRowHex}`,
        provenance: item.provenance.class,
        rawReference: item.retainedValueReference,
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
        rawReference: item.retainedValueReference,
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
