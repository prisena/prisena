import type { ReactNode } from "react";
import { useI18n } from "../../i18n";
import { BUILD_QUERY } from "../../buildSelection";
import type {
  BoundedPage,
  DeltaArenaRoot,
  DeltaInspectorActions,
  DeltaInspectorData,
  DeltaKeyValue,
  DeltaPageItem,
  DeltaPageRequest,
  DeltaProviderRevision,
  DeltaTableOverview,
  DeltaTableRoute,
  InspectionRoute,
} from "../../types";
import { deltaRoute } from "../../workbench/inspectionRoute";
import { sameDeltaPageRequest } from "../../workbench/deltaRevisionState";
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
import type { VirtualColumn } from "../table/VirtualTable";
import { deltaDestinationForPage } from "./deltaInformationArchitecture";

/**
 * The Delta table's own pages under the Account Grid (ADR-0075).
 *
 * Delta's committed state is one Log Version reconciled from checkpoint and
 * action inputs, and these pages state it in those nouns: a Log artifact, an
 * Action occurrence, an Active file, a Tombstone. The card grammar, the ledger's
 * derived columns and the retained-value viewer are shared mechanics; the nouns
 * are not, and a Delta Action never becomes an Iceberg Manifest by being
 * reachable through the same frame (ADR-0082).
 */

type Translate = ReturnType<typeof useI18n>["t"];
type Formats = ReturnType<typeof useI18n>["formats"];

/** The stable destinations a claim or a landing row can open. */
export type DeltaOverviewDestination =
  | "boundVersion"
  | "protocol"
  | "metadata"
  | "capabilities"
  | "logArtifacts"
  | "actionOccurrences"
  | "cdf"
  | "activeFiles"
  | "tombstones"
  | "providerInventory";

/** The window every listing opens with, so no call site invents a bound. */
function sectionRequest(parentRef: string): DeltaPageRequest {
  return { parentRef, cursor: null, offset: 0, limit: evidenceWindowRows() };
}

function destinationRoute(
  destination: DeltaOverviewDestination,
  sections: DeltaArenaRoot["sections"],
): DeltaTableRoute {
  switch (destination) {
    case "boundVersion": return { page: "bound-version" };
    case "protocol": return { page: "protocol" };
    case "metadata": return { page: "metadata" };
    case "capabilities": return { page: "capabilities" };
    case "logArtifacts":
      return { page: "log-artifacts", request: sectionRequest(sections.logArtifacts) };
    case "actionOccurrences":
      return { page: "action-occurrences", request: sectionRequest(sections.actionOccurrences) };
    case "cdf":
      return { page: "cdf", request: sectionRequest(sections.actionOccurrences) };
    case "activeFiles":
      return { page: "active-files", request: sectionRequest(sections.activeFiles) };
    case "tombstones":
      return { page: "tombstones", request: sectionRequest(sections.tombstones) };
    case "providerInventory":
      return { page: "provider-inventory", request: sectionRequest(sections.providerInventory) };
  }
}

/**
 * What the bound Version declares, as the wholes its listings are parts of.
 *
 * Drawn from the retained audit rather than from whichever page happens to be
 * open, because a listing's denominator must not change with the reader's
 * position in it.
 */
export function deltaTableClaims({
  root,
  formats,
  t,
  destination = () => undefined,
}: {
  root: DeltaArenaRoot;
  formats: Formats;
  t: Translate;
  destination?(value: DeltaOverviewDestination): (() => void) | undefined;
}): AccountClaim[] {
  const claim = (
    id: string,
    icon: AccountClaim["icon"],
    tone: AccountClaim["tone"],
    label: string,
    raw: string,
    detail: string,
    target: DeltaOverviewDestination,
    section: string,
  ): AccountClaim => {
    const onActivate = destination(target);
    return {
      id,
      icon,
      tone,
      label,
      value: decimalDisplay(raw, formats),
      of: detail,
      action: onActivate && {
        label: t("delta.openAccountSection", { section }),
        onActivate,
      },
    };
  };
  return [
    claim(
      "active-files",
      "dataFile",
      "data-file",
      t("delta.activeFilesClaim"),
      root.audit.activeFiles,
      t("delta.activeFilesDetail", { count: decimalDisplay(root.audit.activeFiles, formats) }),
      "activeFiles",
      t("delta.activeFilesTitle"),
    ),
    claim(
      "actions",
      "manifest",
      "manifest",
      t("delta.actionOccurrencesClaim"),
      root.audit.actionOccurrences,
      t("delta.actionOccurrencesDetail", {
        count: decimalDisplay(root.audit.actionOccurrences, formats),
      }),
      "actionOccurrences",
      t("delta.actionOccurrencesTitle"),
    ),
    claim(
      "log-artifacts",
      "evidence",
      "snapshot",
      t("delta.logArtifactsClaim"),
      root.audit.logArtifacts,
      t("delta.logArtifactsDetail", { count: decimalDisplay(root.audit.logArtifacts, formats) }),
      "logArtifacts",
      t("delta.logArtifactsTitle"),
    ),
    claim(
      "tombstones",
      "results",
      "data",
      t("delta.tombstonesClaim"),
      root.audit.tombstones,
      t("delta.tombstonesDetail", { count: decimalDisplay(root.audit.tombstones, formats) }),
      "tombstones",
      t("delta.tombstonesTitle"),
    ),
  ];
}

/**
 * One member file's own declared totals, as the wholes its physical listings
 * are parts of.
 *
 * A row group inside a Delta active file is measured by that file's declared
 * records and bytes — not by the Version's active-file count, which is not a
 * whole any row group is part of. Absent when the file is outside the retained
 * window: a claims band is the wrong place to report an absence.
 */
export function deltaMemberClaims({
  item,
  formats,
  t,
}: {
  item: DeltaPageItem | null;
  formats: Formats;
  t: Translate;
}): AccountClaim[] | undefined {
  if (item?.kind !== "activeFile") return undefined;
  const claims: AccountClaim[] = [];
  if (item.value.numRecords !== null) {
    claims.push({
      id: "delta-member-records",
      icon: "results",
      tone: "data",
      label: t("delta.records"),
      value: decimalDisplay(item.value.numRecords, formats),
      of: t("delta.memberRecordsDetail"),
    });
  }
  claims.push({
    id: "delta-member-bytes",
    icon: "dataFile",
    tone: "file",
    label: t("delta.declaredBytes"),
    value: bytesDisplay(item.value.declaredBytes, formats),
    of: t("delta.memberBytesDetail"),
  });
  return claims;
}

/**
 * What the Version is bound to and what each of its sections holds, as two sets
 * of typed destinations. One projection, so the Overview's landing cards and any
 * later directory page cannot drift into naming the same account two ways.
 */
export function projectDeltaRevisionDirectory(
  root: DeltaArenaRoot,
  drill: (destination: DeltaOverviewDestination) => (() => void) | undefined,
  t: Translate,
  formats: Formats,
): { metadataLineage: EvidenceRow[]; currentState: EvidenceRow[] } {
  const row = (
    term: string,
    reading: string,
    destination: DeltaOverviewDestination,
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
            aria-label={t("delta.openAccountSection", { section: term })}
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
      row(t("delta.boundVersionTitle"), root.boundVersion.version, "boundVersion"),
      row(
        t("delta.protocolTitle"),
        `${root.protocol.minReaderVersion} / ${root.protocol.minWriterVersion}`,
        "protocol",
      ),
      row(t("delta.metadataTitle"), root.metadata.partitionColumns.length > 0
        ? root.metadata.partitionColumns.join(", ")
        : t("delta.unpartitioned"), "metadata"),
      row(
        t("delta.logArtifactsTitle"),
        decimalDisplay(root.audit.logArtifacts, formats),
        "logArtifacts",
      ),
    ],
    currentState: [
      row(
        t("delta.activeFilesTitle"),
        decimalDisplay(root.audit.activeFiles, formats),
        "activeFiles",
      ),
      row(
        t("delta.actionOccurrencesTitle"),
        decimalDisplay(root.audit.actionOccurrences, formats),
        "actionOccurrences",
      ),
      row(
        t("delta.tombstonesTitle"),
        decimalDisplay(root.audit.tombstones, formats),
        "tombstones",
      ),
      row(
        t("delta.providerInventoryTitle"),
        decimalDisplay(root.audit.providerInventoryEntries, formats),
        "providerInventory",
      ),
    ],
  };
}

export function DeltaOverviewPage({
  data,
  picture,
  onNavigate,
}: {
  data: DeltaInspectorData;
  /**
   * This page's Quick Look picture, already built by the Route host (ADR-0087).
   *
   * The Overview is the only Delta page that draws one: every other page of the
   * table is a reading of the same Version and states its own, and a second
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
    return <DeltaPendingPage title={t("delta.overviewTitle")} error={data.revisionRootError} />;
  }
  const drill = (destination: DeltaOverviewDestination) => () => onNavigate({
    root: "file",
    file: deltaRoute(destinationRoute(destination, overview.sections)),
  });
  const directory = projectDeltaRevisionDirectory(overview, drill, t, formats);
  const binding = boundVersionRows(overview, t, formats);

  return (
    <AccountGridPage
      className="delta-overview-page"
      // Readiness, not Query: a walk that could not enumerate every action
      // genuinely did not finish reading the Version, and that is what this
      // band reports. Query availability closes the page below.
      identity={(
        <TargetHeader
          overview={overview}
          status={overview.actionCoverage.status === "jsonComplete"
            ? undefined
            : { tone: "warning", label: t("delta.actionsIncomplete") }}
        />
      )}
      claims={deltaTableClaims({ root: overview, formats, t, destination: drill })}
      boundary={<DeltaCoverageBoundary root={overview} t={t} />}
    >
      {picture}
      <AccountCard
        id="delta-bound-version"
        icon="snapshot"
        tone="snapshot"
        title={t("delta.boundVersionTitle")}
        bodyKind="facts"
        question={t("delta.boundVersionSubtitle")}
        coverage={{ kind: "complete", retained: binding.length }}
        provenance="sourceArtifact"
        drill={{
          label: t("delta.openAccountSection", { section: t("delta.boundVersionTitle") }),
          onActivate: drill("boundVersion"),
        }}
      >
        <AccountFacts label={t("delta.boundVersionTitle")} rows={binding} />
      </AccountCard>

      {/* Landing cards. ADR-0073 keeps section provenance on the evidence page
        * each destination opens, so these two state how many accounts there are
        * to reach and claim nothing about who established them. */}
      <AccountCard
        id="delta-metadata-lineage"
        icon="snapshot"
        tone="snapshot"
        title={t("delta.metadataLineageTitle")}
        bodyKind="facts"
        question={t("delta.metadataLineageSubtitle")}
        coverage={{ kind: "complete", retained: directory.metadataLineage.length }}
      >
        <AccountFacts
          label={t("delta.metadataLineageTitle")}
          rows={directory.metadataLineage}
        />
      </AccountCard>

      <AccountCard
        id="delta-current-state"
        icon="dataFile"
        tone="data"
        title={t("delta.currentStateTitle")}
        bodyKind="facts"
        question={t("delta.currentStateSubtitle")}
        coverage={{ kind: "complete", retained: directory.currentState.length }}
      >
        <AccountFacts label={t("delta.currentStateTitle")} rows={directory.currentState} />
      </AccountCard>

      {/* Configuration is reproduced exactly as the bound Version wrote it, and
        * its arity is the table's rather than this build's — a listing behind
        * the conclusions, which is what makes it the page's deepest account
        * (ADR-0076). A table that set none has no such account to give. */}
      <AccountCard
        id="delta-configuration"
        icon="delta"
        tone="file"
        title={t("delta.configurationTitle")}
        bodyKind="collection"
        question={t("delta.configurationSubtitle")}
        coverage={overview.metadata.configuration.length > 0
          ? { kind: "complete", retained: overview.metadata.configuration.length }
          : { kind: "notApplicable", reason: t("delta.configurationNotDeclared") }}
        provenance="sourceArtifact"
      >
        {overview.metadata.configuration.length > 0
          ? <DeltaConfigurationTable configuration={overview.metadata.configuration} />
          : undefined}
      </AccountCard>
    </AccountGridPage>
  );
}

/**
 * Every configuration key and value the bound Version wrote.
 *
 * Declared columns rather than a ledger for the same reason Paimon's options
 * are: across a full row a two-column ledger strands each key most of a screen
 * from its value. The decoder hands over every entry at once, so the window IS
 * the sequence and there is no offset action to page with.
 */
function DeltaConfigurationTable({ configuration }: { configuration: readonly DeltaKeyValue[] }) {
  const { t } = useI18n();
  const columns: VirtualColumn<DeltaKeyValue>[] = [
    {
      key: "key",
      label: t("delta.configurationKey"),
      width: 320,
      minWidth: 160,
      maxWidth: 560,
      sortValue: (entry) => entry.key,
      render: (entry) => <span title={entry.key}>{entry.key}</span>,
    },
    {
      key: "value",
      label: t("delta.configurationValue"),
      width: 360,
      minWidth: 180,
      maxWidth: 2400,
      grow: 1,
      sortValue: (entry) => entry.value,
      render: (entry) => <code title={entry.value}>{entry.value}</code>,
    },
  ];
  return (
    <AccountCollection
      ariaLabel={t("delta.configurationTitle")}
      page={{
        offset: 0,
        limit: configuration.length,
        total: configuration.length,
        items: [...configuration],
      }}
      columns={columns}
      rowKey={(entry) => entry.key}
      emptyLabel={t("delta.noConfiguration")}
    />
  );
}

/** One field the bound Version's Metadata action declares. */
export interface DeltaSchemaField {
  name: string;
  dataType: string;
  nullable: boolean;
}

/**
 * The declared field list, read defensively out of the Metadata action.
 *
 * `metadata.schema` is whatever the reader's own schema parser serialized, and
 * this build does not own that shape. A payload that is not a struct with a
 * field array is reported as no readable field list rather than guessed at —
 * an invented column would be a reading the Version never made.
 */
export function projectDeltaSchemaFields(schema: unknown): DeltaSchemaField[] | null {
  if (typeof schema !== "object" || schema === null) return null;
  const fields = (schema as { fields?: unknown }).fields;
  if (!Array.isArray(fields)) return null;
  const projected: DeltaSchemaField[] = [];
  for (const candidate of fields) {
    if (typeof candidate !== "object" || candidate === null) return null;
    const field = candidate as { name?: unknown; dataType?: unknown; type?: unknown; nullable?: unknown };
    if (typeof field.name !== "string") return null;
    // Two spellings reach here across reader versions; neither is this build's
    // to normalise away, so the type is stated exactly as it arrived.
    const declared = field.dataType ?? field.type;
    projected.push({
      name: field.name,
      dataType: typeof declared === "string" ? declared : JSON.stringify(declared ?? null),
      nullable: field.nullable !== false,
    });
  }
  return projected;
}

/**
 * Field name, type and nullability mean the same thing at the same column, so
 * they stay a table. The Metadata action hands over every field at once, so the
 * window IS the sequence: no offset action, and so no Pager.
 */
function DeltaSchemaFieldTable({
  fields,
  partitionColumns,
}: {
  fields: readonly DeltaSchemaField[];
  partitionColumns: readonly string[];
}) {
  const { t } = useI18n();
  const columns: VirtualColumn<DeltaSchemaField>[] = [
    {
      key: "name",
      label: t("delta.fieldName"),
      width: 260,
      minWidth: 160,
      maxWidth: 480,
      grow: 1,
      sortValue: (field) => field.name,
      render: (field) => (
        <div className="schema-field">
          <span className="field-symbol">F</span>
          <span title={field.name}>{field.name}</span>
        </div>
      ),
    },
    {
      key: "type",
      label: t("delta.fieldType"),
      width: 220,
      minWidth: 150,
      maxWidth: 400,
      sortValue: (field) => field.dataType,
      render: (field) => <code title={field.dataType}>{field.dataType}</code>,
    },
    {
      key: "role",
      label: t("delta.fieldRole"),
      width: 140,
      minWidth: 100,
      maxWidth: 220,
      sortValue: (field) => (partitionColumns.includes(field.name) ? 0 : 1),
      render: (field) => partitionColumns.includes(field.name)
        ? <Tag tone="neutral">{t("delta.partitionKey")}</Tag>
        : <span className="muted">{t("delta.fieldRoleData")}</span>,
    },
    {
      key: "nullability",
      label: t("delta.fieldNullability"),
      width: 120,
      minWidth: 90,
      maxWidth: 180,
      sortValue: (field) => (field.nullable ? 1 : 0),
      render: (field) => field.nullable ? t("delta.nullable") : t("delta.notNullable"),
    },
  ];
  return (
    <AccountCollection
      ariaLabel={t("delta.schemaFieldsTitle")}
      page={{ offset: 0, limit: fields.length, total: fields.length, items: [...fields] }}
      columns={columns}
      rowKey={(field) => field.name}
      emptyLabel={t("delta.noSchemaFields")}
    />
  );
}

/** One measure of what the arena retained, and what it refused. */
interface DeltaAuditRow {
  id: string;
  measure: string;
  reading: string;
}

/**
 * The retained audit, in words.
 *
 * The claims band spends four of these fourteen counters as denominators. The
 * other ten — every byte total and every denial count — are the account of what
 * the walk actually did, and a page that dropped them let a refused mutation go
 * unreported entirely.
 */
export function projectDeltaRetainedAudit(
  root: DeltaArenaRoot,
  t: Translate,
  formats: Formats,
): DeltaAuditRow[] {
  const audit = root.audit;
  const measures: Array<[string, string, string]> = [
    ["retainedBytes", t("delta.retainedBytes"), bytesDisplay(audit.retainedBytes, formats)],
    ["deletionVectors", t("delta.deletionVectors"), decimalDisplay(audit.deletionVectors, formats)],
    ["providerInventoryBytes", t("delta.providerInventoryBytes"), bytesDisplay(audit.providerInventoryBytes, formats)],
    ["readOperations", t("delta.readOperations"), decimalDisplay(audit.readOperations, formats)],
    ["distinctReadPaths", t("delta.distinctReadPaths"), decimalDisplay(audit.distinctReadPaths, formats)],
    ["observedReadBytes", t("delta.observedReadBytes"), bytesDisplay(audit.observedReadBytes, formats)],
    ["deniedMutations", t("delta.deniedMutations"), decimalDisplay(audit.deniedMutations, formats)],
    ["deniedUnadmittedReads", t("delta.deniedUnadmittedReads"), decimalDisplay(audit.deniedUnadmittedReads, formats)],
    ["deniedRevisionDrifts", t("delta.deniedRevisionDrifts"), decimalDisplay(audit.deniedRevisionDrifts, formats)],
  ];
  return measures.map(([id, measure, reading]) => ({ id, measure, reading }));
}

function DeltaRetainedAuditTable({ rows }: { rows: readonly DeltaAuditRow[] }) {
  const { t } = useI18n();
  const columns: VirtualColumn<DeltaAuditRow>[] = [
    {
      key: "measure",
      label: t("delta.auditMeasure"),
      width: 320,
      minWidth: 180,
      maxWidth: 560,
      grow: 1,
      sortValue: (row) => row.measure,
      render: (row) => <span title={row.measure}>{row.measure}</span>,
    },
    {
      key: "reading",
      label: t("delta.auditReading"),
      width: 200,
      minWidth: 120,
      maxWidth: 360,
      sortValue: (row) => row.reading,
      render: (row) => <code title={row.reading}>{row.reading}</code>,
    },
  ];
  return (
    <AccountCollection
      ariaLabel={t("delta.retainedAuditTitle")}
      page={{ offset: 0, limit: rows.length, total: rows.length, items: [...rows] }}
      columns={columns}
      rowKey={(row) => row.id}
      emptyLabel={t("delta.noEvidence")}
    />
  );
}

export function DeltaAccountRoutePage({
  data,
  actions,
  route,
  onNavigate,
}: {
  data: DeltaInspectorData;
  actions: DeltaInspectorActions;
  route: DeltaTableRoute;
  onNavigate(route: InspectionRoute): void;
}) {
  const { formats, t } = useI18n();
  if (route.page === "overview") return <DeltaOverviewPage data={data} onNavigate={onNavigate} />;
  if (
    route.page === "bound-version"
    || route.page === "protocol"
    || route.page === "metadata"
    || route.page === "capabilities"
  ) {
    return <DeltaRootFactsPage data={data} route={route} />;
  }
  const root = data.revisionRoot ?? data.overview;
  const request = "request" in route ? route.request : undefined;
  const page = request
    && data.currentPage
    && data.currentPageRequest
    && sameDeltaPageRequest(request, data.currentPageRequest)
    ? data.currentPage
    : null;
  const pending = data.currentPagePending !== null;
  const title = deltaRouteTitle(route, t);
  const emblem = routeEmblem(route);

  // The whole window the arena returned, which is the population every coverage
  // reading on this page is measured against.
  const windowPage: BoundedPage<DeltaPageItem> | null = page
    ? {
        offset: safeDecimal(page.offset) ?? 0,
        limit: request?.limit ?? evidenceWindowRows(),
        total: safeDecimal(page.totalItems) ?? page.items.length,
        items: page.items,
      }
    : null;
  // Change Data Feed reads the Action occurrence section and keeps only the
  // occurrences that added a CDC file. The rows it drops are still part of the
  // window this card declares, so they are counted as a cut rather than quietly
  // shrinking the denominator — which is the card honesty law (ADR-0075), and
  // exactly what this page used to break.
  const visibleItems = route.page === "cdf"
    ? (page?.items ?? []).filter((item) => (
        item.kind === "actionOccurrence" && item.value.kind === "addCdcFile"
      ))
    : page?.items ?? [];
  const coverage = pageCoverage(
    windowPage,
    data.currentPageError
      ? { kind: "notRetained", reason: data.currentPageError }
      : pending
        ? { kind: "pending" }
        : { kind: "notApplicable", reason: t("delta.collectionEmpty") },
  );
  const rows = request
    ? deltaAccountRows(visibleItems, request, route, { t, formats, onNavigate })
    : [];
  const rowPage: BoundedPage<AccountRow> | null = windowPage
    ? { ...windowPage, items: rows }
    : null;
  const selected = visibleItems.find(
    (item) => itemReference(item) === selectedReference(route),
  ) ?? null;
  // A Route can name a row the retained window does not hold; falling back to
  // the generic listing subject answered a question nobody asked.
  const addressesMissingRow = selectedReference(route) !== null && selected === null;

  return (
    <AccountGridPage
      className={`delta-account-page is-${route.page}`}
      identity={(
        <AccountSubjectBar
          icon={emblem.icon}
          tone={emblem.tone}
          kind={t("delta.boundVersionKind")}
          name={selected ? itemEvidence(selected, t) : title}
          address={selected ? itemReference(selected) : root?.boundVersion.version}
        />
      )}
      claims={root ? deltaTableClaims({ root, formats, t }) : undefined}
      boundary={root
        ? (
            <DeltaCoverageBoundary
              root={root}
              t={t}
              error={data.currentPageError
                ?? (addressesMissingRow ? t("delta.addressedOutsideWindow") : null)}
            />
          )
        : undefined}
    >
      {selected && (
        <AccountCard
          id="delta-selected"
          icon="evidence"
          tone="data"
          className="is-wide"
          title={itemEvidence(selected, t)}
          bodyKind="facts"
          coverage={{ kind: "complete", retained: 1 }}
          provenance="decoderNative"
        >
          <AccountFacts
            label={itemEvidence(selected, t)}
            rows={selectedFacts(selected, route, t, formats)}
          />
        </AccountCard>
      )}

      <AccountCard
        id={`delta-${route.page}-collection`}
        wide={!selected}
        className={selected ? "is-wide" : undefined}
        icon={emblem.icon}
        tone={emblem.tone}
        title={title}
        bodyKind="collection"
        question={t("delta.accountQuestion")}
        coverage={coverage}
        cut={collectionCut(coverage, rowPage)}
        provenance="decoderNative"
        actions={pending
          ? (
              <span className="loading-label" role="status" aria-busy="true">
                <Spinner /> {t("delta.accountPageReplacing")}
              </span>
            )
          : data.currentPageError
            ? <span className="visually-hidden" role="alert">{data.currentPageError}</span>
            : undefined}
      >
        {pageHasRows(rowPage) && request
          ? (
              <AccountCollection
                ariaLabel={title}
                page={rowPage}
                columns={accountLedgerColumns(rows, {
                  copy: {
                    evidence: t("delta.ledgerEvidence"),
                    provenance: t("delta.ledgerProvenance"),
                    actions: t("delta.ledgerActions"),
                    openEvidence: (evidence) => t("delta.openLedgerEvidence", { evidence }),
                    notReported: t("inspector.notReported"),
                    rawValue: {
                      label: t("delta.rawValueAction"),
                      title: (evidence) => t("delta.openRawValue", { evidence }),
                    },
                  },
                  formats,
                  disabled: pending,
                  activeRawReference: data.retainedRaw?.artifactReference ?? null,
                  // A Log artifact is the one Delta row with bytes behind it,
                  // and its window is its own Route.
                  onOpenRawValue: (artifactRef) => onNavigate({
                    root: "file",
                    file: deltaRoute({ page: "retained-raw", artifactRef, request }),
                  }),
                })}
                rowKey={(row) => row.key}
                emptyLabel={t("delta.noEvidence")}
                busy={pending}
                // Offset paging, not the arena's cursor: a cursor only ever
                // walks forward, and a Pager that could not step back would be
                // a control whose left half never worked.
                onPageChange={(offset) => void actions.loadRevisionPage({
                  ...request,
                  cursor: null,
                  offset,
                })}
              />
            )
          : undefined}
      </AccountCard>

      {route.page === "retained-raw" && (
        <DeltaRetainedRawView data={data} actions={actions} route={route} />
      )}
    </AccountGridPage>
  );
}

export function DeltaActiveFilePage({
  data,
  route,
  children,
  onOpenMember,
  onNavigate,
}: {
  data: DeltaInspectorData;
  route:
    | Extract<DeltaTableRoute, { page: "active-file" }>
    | Extract<DeltaTableRoute, { page: "cdf-file" }>;
  children?: ReactNode;
  onOpenMember?(): void;
  onNavigate?(route: InspectionRoute): void;
}) {
  const { formats, t } = useI18n();
  const root = data.revisionRoot ?? data.overview;
  const item = data.currentPage?.items.find((candidate) => (
    route.page === "active-file"
      ? candidate.kind === "activeFile" && candidate.value.fileReference === route.fileReference
      : candidate.kind === "actionOccurrence"
        && candidate.value.reference === route.actionRef
        && candidate.value.logicalFileReference === route.fileReference
  )) ?? null;
  const memberDrill = (page: "partition-values" | "statistics" | "deletion-vector") => (
    onNavigate && route.page === "active-file"
      ? () => onNavigate({
          root: "file",
          file: deltaRoute({ page, fileReference: route.fileReference, request: route.request }),
        })
      : undefined
  );
  const drills: Array<{ page: "partition-values" | "statistics" | "deletion-vector"; label: string }> = [
    { page: "partition-values", label: t("delta.partitionValuesTitle") },
    { page: "statistics", label: t("delta.statisticsTitle") },
    ...(item?.kind === "activeFile" && item.value.deletionVector
      ? [{ page: "deletion-vector" as const, label: t("delta.deletionVectorTitle") }]
      : []),
  ];
  return (
    <AccountGridPage
      className="delta-active-file-page"
      identity={(
        <AccountSubjectBar
          icon="dataFile"
          tone="data-file"
          kind={route.page === "cdf-file"
            ? t("delta.cdfParquetFileKind")
            : t("delta.activeParquetFileKind")}
          name={route.fileName ?? route.fileReference}
          address={route.fileReference}
          tags={item?.kind === "activeFile" && item.value.deletionVector
            ? <Tag tone="warning">{t("delta.deletionVectorAssociated")}</Tag>
            : undefined}
        />
      )}
      actions={(
        <>
          {onOpenMember && (
            <AccountAction
              kind="openTab"
              label={t("delta.openMemberAsTarget")}
              onInvoke={onOpenMember}
            />
          )}
          {drills.map((drill) => {
            const onActivate = memberDrill(drill.page);
            return onActivate && (
              <AccountAction
                key={drill.page}
                kind="reveal"
                label={drill.label}
                onInvoke={onActivate}
              />
            );
          })}
        </>
      )}
      claims={deltaMemberClaims({ item, formats, t })}
    >
      <AccountCard
        id="delta-active-file"
        icon="dataFile"
        tone="data"
        wide
        title={t("delta.activeFileTitle")}
        bodyKind="facts"
        coverage={item
          ? { kind: "complete", retained: 1 }
          : { kind: "notRetained", reason: t("delta.activeFileOutsideWindow") }}
        provenance="decoderNative"
      >
        {item ? (
          <AccountFacts label={t("delta.activeFileTitle")} rows={itemFacts(item, t, formats)} />
        ) : undefined}
      </AccountCard>
      {children}
    </AccountGridPage>
  );
}

/** Bound Version, Protocol and Metadata: three conclusion pages. */
function DeltaRootFactsPage({
  data,
  route,
}: {
  data: DeltaInspectorData;
  route: DeltaTableRoute;
}) {
  const { formats, t } = useI18n();
  const root = data.revisionRoot ?? data.overview;
  if (!root) return <DeltaPendingPage title={deltaRouteTitle(route, t)} error={data.revisionRootError} />;
  if (route.page === "capabilities") return <DeltaCapabilitiesPage root={root} data={data} />;
  const title = deltaRouteTitle(route, t);
  const schemaFields = route.page === "metadata"
    ? projectDeltaSchemaFields(root.metadata.schema)
    : null;
  const rows = route.page === "bound-version"
    ? boundVersionRows(root, t, formats)
    : route.page === "protocol"
      ? protocolRows(root, t)
      : metadataRows(root, t, formats);
  return (
    <AccountGridPage
      className={`delta-${route.page}-page`}
      identity={(
        <AccountSubjectBar
          icon="delta"
          tone="snapshot"
          kind={t("delta.boundVersionKind")}
          name={title}
          address={root.boundVersion.version}
        />
      )}
      claims={deltaTableClaims({ root, formats, t })}
    >
      <AccountCard
        id={`delta-${route.page}`}
        icon="evidence"
        tone="data"
        wide={route.page !== "metadata"}
        className={route.page === "metadata" ? "is-wide" : undefined}
        title={title}
        bodyKind="facts"
        question={routeSubtitle(route, t)}
        coverage={{ kind: "complete", retained: rows.length }}
        provenance="sourceArtifact"
      >
        <AccountFacts label={title} rows={rows} />
      </AccountCard>

      {/* The field list is however many columns the table happens to declare,
        * under names this build has never heard of — a listing behind the
        * conclusions rather than another conclusion, which is what makes it
        * this page's deepest account (ADR-0076). */}
      {route.page === "metadata" && (
        <AccountCard
          id="delta-schema-fields"
          icon="schema"
          tone="schema"
          wide
          title={t("delta.schemaFieldsTitle")}
          bodyKind="collection"
          question={t("delta.schemaFieldsSubtitle")}
          coverage={schemaFields === null
            ? { kind: "unavailable", reason: t("delta.schemaNotDeclared") }
            : schemaFields.length > 0
              ? { kind: "complete", retained: schemaFields.length }
              : { kind: "notApplicable", reason: t("delta.noSchemaFields") }}
          provenance="sourceArtifact"
        >
          {schemaFields && schemaFields.length > 0
            ? (
                <DeltaSchemaFieldTable
                  fields={schemaFields}
                  partitionColumns={root.metadata.partitionColumns}
                />
              )
            : undefined}
        </AccountCard>
      )}
    </AccountGridPage>
  );
}

/**
 * What this build can do with the bound Version, and what its walk actually
 * did.
 *
 * Both are readings about this build's own access rather than about the table,
 * which is why they share a page — and why the audit is the deeper of the two:
 * the capability list is five terms this build fixed, the audit is every
 * measure and denial the walk recorded.
 */
function DeltaCapabilitiesPage({
  root,
  data,
}: {
  root: DeltaArenaRoot;
  data: DeltaInspectorData;
}) {
  const { formats, t } = useI18n();
  const title = t("delta.capabilitiesTitle");
  const rows = capabilityRows(root, t);
  const auditRows = projectDeltaRetainedAudit(root, t, formats);
  void data;
  return (
    <AccountGridPage
      className="delta-capabilities-page"
      identity={(
        <AccountSubjectBar
          icon="delta"
          tone="snapshot"
          kind={t("delta.boundVersionKind")}
          name={title}
          address={root.boundVersion.version}
        />
      )}
      claims={deltaTableClaims({ root, formats, t })}
    >
      <AccountCard
        id="delta-capabilities"
        icon="evidence"
        tone="data"
        className="is-wide"
        title={title}
        bodyKind="facts"
        question={t("delta.capabilitiesSubtitle")}
        coverage={{ kind: "complete", retained: rows.length }}
        provenance="accountDerived"
      >
        <AccountFacts label={title} rows={rows} />
      </AccountCard>

      {/* A denial that goes unreported is the one reading a retained-account
        * product cannot afford to drop. */}
      <AccountCard
        id="delta-retained-audit"
        icon="evidence"
        tone="file"
        wide
        title={t("delta.retainedAuditTitle")}
        bodyKind="collection"
        question={t("delta.retainedAuditSubtitle")}
        coverage={{ kind: "complete", retained: auditRows.length }}
        provenance="accountDerived"
      >
        <DeltaRetainedAuditTable rows={auditRows} />
      </AccountCard>
    </AccountGridPage>
  );
}

function DeltaPendingPage({ title, error }: { title: string; error: string | null }) {
  const { t } = useI18n();
  return (
    <AccountGridPage
      className="delta-pending-page"
      identity={(
        <AccountSubjectBar
          icon="delta"
          tone="snapshot"
          kind={t("delta.tableKind")}
          name={title}
        />
      )}
    >
      <AccountCard
        id="delta-pending"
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

/** The bounded byte window behind one Log artifact. */
function DeltaRetainedRawView({
  data,
  actions,
  route,
}: {
  data: DeltaInspectorData;
  actions: DeltaInspectorActions;
  route: Extract<DeltaTableRoute, { page: "retained-raw" }>;
}) {
  const { formats, t } = useI18n();
  const retained = data.retainedRaw ?? null;
  if (retained && retained.artifactReference !== route.artifactRef) return null;
  const bytes = retained
    ? {
        kind: retained.sourceEncoding,
        bytesBase64: retained.dataBase64,
        offset: safeDecimal(retained.offset) ?? 0,
        total: safeDecimal(retained.totalBytes) ?? 0,
      }
    : null;
  const payload = bytes ? projectRetainedValuePresentation(bytes.bytesBase64) : null;
  const subject = route.artifactRef;
  const detail = retained
    ? t("delta.retainedRawWindow", {
        kind: retained.sourceEncoding,
        start: decimalDisplay(retained.offset, formats),
        end: decimalDisplay(
          String(Number(retained.offset) + Number(retained.length)),
          formats,
        ),
        total: decimalDisplay(retained.totalBytes, formats),
        encoding: payload?.encoding === "utf8"
          ? t("delta.retainedRawUtf8")
          : t("delta.retainedRawBase64"),
      })
    : subject;
  return (
    <RetainedValueCard
      id="delta-retained-raw"
      copy={{
        title: t("delta.retainedRawTitle"),
        question: t("delta.retainedRawSubject", { evidence: subject, detail }),
        ariaLabel: t("delta.retainedRawPayload", { evidence: subject }),
        loading: t("delta.retainedRawLoading"),
        retry: t("delta.retryRetainedProjection"),
        unavailable: t("delta.retainedRawUnavailable"),
      }}
      bytes={bytes}
      pending={data.retainedRawPending ?? false}
      error={data.retainedRawError ?? null}
      onRetry={() => void actions.loadRetainedRaw({
        artifactRef: route.artifactRef,
        offset: 0,
        length: RETAINED_RAW_WINDOW_BYTES,
      })}
    />
  );
}

/**
 * What the reconciliation could and could not settle.
 *
 * A walk that could not enumerate checkpoint or log-compaction occurrences is
 * why this page's action counts are partial, so it opens with the page rather
 * than waiting to be asked.
 */
function DeltaCoverageBoundary({
  root,
  t,
  error = null,
}: {
  root: DeltaArenaRoot;
  t: Translate;
  error?: string | null;
}) {
  const complete = root.actionCoverage.status === "jsonComplete";
  return (
    <AccountBoundary
      scope={t("delta.actionCoverageScope")}
      reads={[{
        term: t("delta.actionCoverageTerm"),
        rank: "lead",
        value: {
          kind: "status",
          label: complete
            ? t("delta.actionCoverageComplete")
            : root.actionCoverage.status === "checkpointOccurrencesUnavailable"
              ? t("delta.checkpointTerminal")
              : t("delta.logCompactionTerminal"),
          tone: complete ? "positive" : "warning",
        },
      }, {
        term: t("delta.jsonVersions"),
        value: { kind: "text", value: root.actionCoverage.jsonVersions },
      }, {
        term: t("delta.checkpointArtifacts"),
        value: { kind: "text", value: root.actionCoverage.checkpointArtifacts },
      }, {
        term: t("delta.queryState"),
        value: {
          kind: "status",
          label: t(`delta.capabilityStatus.${root.capabilities.query}` as const),
          tone: root.capabilities.query === "available" ? "positive" : "warning",
        },
      }, ...(!BUILD_QUERY ? [{
        term: t("query.publicBuildState"),
        value: {
          kind: "status" as const,
          label: t("query.publicBuildOmitted"),
          tone: "warning" as const,
        },
      }] : [])]}
      warnings={[
        ...(root.actionCoverage.reason ? [root.actionCoverage.reason] : []),
        ...(error ? [error] : []),
      ]}
      warningsOpen={!complete || Boolean(error)}
    />
  );
}

const RETAINED_RAW_WINDOW_BYTES = 65_536;

function deltaAccountRows(
  items: readonly DeltaPageItem[],
  request: DeltaPageRequest,
  route: DeltaTableRoute,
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
  const cdf = route.page === "cdf";
  return items.map((item): AccountRow => {
    const shared = {
      key: itemReference(item),
      evidence: itemEvidence(item, t),
      onActivate: () => onNavigate(routeForItem(item, request, cdf)),
    };
    switch (item.kind) {
      case "logArtifact":
        return {
          ...shared,
          readings: [
            {
              term: t("delta.artifactKind"),
              rank: "lead",
              value: { kind: "chips", values: [item.value.kind] },
            },
            { term: t("delta.version"), value: count(item.value.version) },
            { term: t("delta.observedBytes"), value: bytes(item.value.observedBytes) },
          ],
          // A Log artifact is the one Delta row with bytes of its own behind it.
          rawReference: item.value.reference,
        };
      case "actionOccurrence":
        return {
          ...shared,
          readings: [
            {
              term: t("delta.actionKind"),
              rank: "lead",
              value: { kind: "chips", values: [item.value.kind] },
            },
            { term: t("delta.version"), value: count(item.value.version) },
            { term: t("delta.ordinal"), value: count(item.value.ordinal) },
            {
              term: t("delta.logicalFile"),
              rank: "trace",
              value: item.value.logicalFileReference
                ? { kind: "code", value: item.value.logicalFileReference }
                : { kind: "missing", label: t("delta.noLogicalFile") },
            },
          ],
        };
      case "activeFile":
        return {
          ...shared,
          readings: [
            { term: t("delta.records"), rank: "lead", value: count(item.value.numRecords) },
            { term: t("delta.declaredBytes"), value: bytes(item.value.declaredBytes) },
            {
              term: t("delta.deletionVectorTitle"),
              value: item.value.deletionVector
                ? {
                    kind: "rendered",
                    label: t("delta.deletionVectorRows", {
                      count: decimalDisplay(item.value.deletionVector.cardinality, formats),
                    }),
                    content: (
                      <Tag tone="warning">
                        {t("delta.deletionVectorRows", {
                          count: decimalDisplay(item.value.deletionVector.cardinality, formats),
                        })}
                      </Tag>
                    ),
                  }
                : { kind: "missing", label: t("delta.noDeletionVector") },
            },
          ],
        };
      case "tombstone":
        return {
          ...shared,
          readings: [
            {
              term: t("delta.deletedAt"),
              rank: "lead",
              value: timestampValue(item.value.deletionTimestampMs, formats, t),
            },
            { term: t("delta.declaredBytes"), value: bytes(item.value.declaredBytes) },
            {
              term: t("delta.dataChange"),
              rank: "trace",
              value: { kind: "text", value: String(item.value.dataChange) },
            },
          ],
        };
      case "providerInventory":
        return {
          ...shared,
          readings: [
            {
              term: t("delta.role"),
              rank: "lead",
              value: {
                kind: "chips",
                values: [t(`delta.role.${item.value.role}` as const)],
              },
            },
            { term: t("delta.observedBytes"), value: bytes(item.value.observedBytes) },
            {
              term: t("delta.revisionGuard"),
              rank: "trace",
              value: { kind: "code", value: inventoryRevisionLabel(item.value.revision, t) },
            },
          ],
        };
    }
  });
}

function boundVersionRows(
  root: DeltaArenaRoot,
  t: Translate,
  formats: Formats,
): EvidenceRow[] {
  return [
    {
      term: t("delta.version"),
      rank: "lead",
      value: { kind: "code", value: root.boundVersion.version },
    },
    {
      term: t("delta.logFingerprint"),
      value: { kind: "code", value: root.boundVersion.logFingerprint },
    },
    { term: t("delta.tableId"), rank: "trace", value: { kind: "code", value: root.boundVersion.tableId } },
    {
      term: t("delta.tableName"),
      rank: "trace",
      value: root.boundVersion.tableName
        ? { kind: "text", value: root.boundVersion.tableName }
        : { kind: "missing", label: t("inspector.notReported") },
    },
    {
      term: t("delta.createdAt"),
      rank: "trace",
      value: timestampValue(root.boundVersion.createdTimeMs, formats, t),
    },
  ];
}

function protocolRows(root: DeltaArenaRoot, t: Translate): EvidenceRow[] {
  const features = (values: readonly string[]): EvidenceValue => (
    values.length > 0
      ? { kind: "chips", values: [...values] }
      : { kind: "missing", label: t("delta.noFeatures") }
  );
  return [
    {
      term: t("delta.minimumReader"),
      rank: "lead",
      value: { kind: "code", value: root.protocol.minReaderVersion },
    },
    {
      term: t("delta.minimumWriter"),
      rank: "lead",
      value: { kind: "code", value: root.protocol.minWriterVersion },
    },
    { term: t("delta.readerFeatures"), value: features(root.protocol.readerFeatures) },
    { term: t("delta.writerFeatures"), value: features(root.protocol.writerFeatures) },
  ];
}

function metadataRows(root: DeltaArenaRoot, t: Translate, formats: Formats): EvidenceRow[] {
  return [
    {
      term: t("delta.description"),
      rank: "lead",
      value: root.metadata.description
        ? { kind: "text", value: root.metadata.description }
        : { kind: "missing", label: t("delta.noDescription") },
    },
    {
      term: t("delta.partitionColumns"),
      value: root.metadata.partitionColumns.length > 0
        ? { kind: "chips", values: root.metadata.partitionColumns }
        : { kind: "missing", label: t("delta.unpartitioned") },
    },
    {
      term: t("delta.configurationEntries"),
      value: { kind: "count", value: root.metadata.configuration.length },
    },
    {
      term: t("delta.tableId"),
      rank: "trace",
      value: { kind: "code", value: root.boundVersion.tableId },
    },
  ];
  void formats;
}

/**
 * What this build can do with the bound Version. Each capability carries a
 * judgement — readable versus refused — so each keeps a tone rather than
 * printing a bare enum name.
 */
function capabilityRows(root: DeltaArenaRoot, t: Translate): EvidenceRow[] {
  const keys = [
    "query",
    "deletionVectors",
    "columnMapping",
    "changeDataFeed",
    "catalogManaged",
  ] as const;
  return keys.map((key, index): EvidenceRow => {
    const status = root.capabilities[key];
    return {
      term: t(`delta.capability.${key}` as const),
      rank: index === 0 ? "lead" : undefined,
      value: {
        kind: "status",
        label: t(`delta.capabilityStatus.${status}` as const),
        tone: status === "available" ? "positive" : "warning",
      },
    };
  });
}

function itemReference(item: DeltaPageItem): string {
  return item.kind === "activeFile" ? item.value.fileReference : item.value.reference;
}

/** What a row is evidence of, in Delta's own nouns. */
function itemEvidence(item: DeltaPageItem, t: Translate): string {
  if (item.kind === "activeFile") return item.value.path;
  if (item.kind === "actionOccurrence") {
    return `${item.value.kind} · v${item.value.version}:${item.value.ordinal}`;
  }
  if (item.kind === "providerInventory") {
    return `${t(`delta.role.${item.value.role}` as const)} · ${item.value.path}`;
  }
  return item.value.path;
}

function itemFacts(item: DeltaPageItem, t: Translate, formats: Formats): EvidenceRow[] {
  const absent = t("inspector.notReported");
  const count = (raw: string | null): EvidenceValue => numericReading(raw, "count", absent);
  const bytes = (raw: string | null): EvidenceValue => numericReading(raw, "bytes", absent);
  switch (item.kind) {
    case "activeFile":
      return [
        { term: t("delta.path"), rank: "lead", value: { kind: "code", value: item.value.path } },
        { term: t("delta.declaredBytes"), value: bytes(item.value.declaredBytes) },
        { term: t("delta.records"), value: count(item.value.numRecords) },
        {
          term: t("delta.deletionVectorTitle"),
          value: item.value.deletionVector
            ? {
                kind: "text",
                value: t("delta.deletionVectorRows", {
                  count: decimalDisplay(item.value.deletionVector.cardinality, formats),
                }),
              }
            : { kind: "missing", label: t("delta.noDeletionVector") },
        },
        {
          term: t("delta.modifiedAt"),
          rank: "trace",
          value: timestampValue(item.value.modificationTimeMs, formats, t),
        },
      ];
    case "logArtifact":
      return [
        { term: t("delta.path"), rank: "lead", value: { kind: "code", value: item.value.path } },
        { term: t("delta.artifactKind"), value: { kind: "chips", values: [item.value.kind] } },
        { term: t("delta.version"), value: count(item.value.version) },
        { term: t("delta.observedBytes"), value: bytes(item.value.observedBytes) },
        // The encoding the artifact itself declares, which is what the byte
        // window below it will be read as.
        { term: t("delta.rawEncoding"), value: { kind: "chips", values: [item.value.rawEncoding] } },
        { term: t("delta.sha256"), rank: "trace", value: { kind: "code", value: item.value.sha256 } },
      ];
    case "actionOccurrence":
      return [
        {
          term: t("delta.actionKind"),
          rank: "lead",
          value: { kind: "chips", values: [item.value.kind] },
        },
        { term: t("delta.version"), value: count(item.value.version) },
        { term: t("delta.ordinal"), value: count(item.value.ordinal) },
        {
          term: t("delta.logicalFile"),
          rank: "trace",
          value: item.value.logicalFileReference
            ? { kind: "code", value: item.value.logicalFileReference }
            : { kind: "missing", label: t("delta.noLogicalFile") },
        },
      ];
    case "tombstone":
      return [
        { term: t("delta.path"), rank: "lead", value: { kind: "code", value: item.value.path } },
        {
          term: t("delta.deletedAt"),
          value: timestampValue(item.value.deletionTimestampMs, formats, t),
        },
        { term: t("delta.dataChange"), value: { kind: "text", value: String(item.value.dataChange) } },
      ];
    case "providerInventory":
      return [
        { term: t("delta.path"), rank: "lead", value: { kind: "code", value: item.value.path } },
        {
          term: t("delta.role"),
          value: { kind: "chips", values: [t(`delta.role.${item.value.role}` as const)] },
        },
        { term: t("delta.observedBytes"), value: bytes(item.value.observedBytes) },
        {
          term: t("delta.revisionGuard"),
          rank: "trace",
          value: { kind: "code", value: inventoryRevisionLabel(item.value.revision, t) },
        },
      ];
  }
}

/**
 * The addressed item's own facts, which on the three detail routes are a
 * narrower reading than the item's general ones.
 */
function selectedFacts(
  item: DeltaPageItem,
  route: DeltaTableRoute,
  t: Translate,
  formats: Formats,
): EvidenceRow[] {
  if (item.kind === "activeFile" && route.page === "partition-values") {
    return [{
      term: t("delta.partitionValuesTitle"),
      rank: "lead",
      value: { kind: "code", value: JSON.stringify(item.value.partitionValues) },
    }];
  }
  if (item.kind === "activeFile" && route.page === "statistics") {
    return [{
      term: t("delta.statisticsTitle"),
      rank: "lead",
      value: item.value.statistics === null
        ? { kind: "missing", label: t("inspector.notReported") }
        : { kind: "code", value: JSON.stringify(item.value.statistics) },
    }];
  }
  if (item.kind === "activeFile" && route.page === "deletion-vector") {
    const vector = item.value.deletionVector;
    if (!vector) {
      return [{
        term: t("delta.deletionVectorTitle"),
        value: { kind: "missing", label: t("delta.notPresent") },
      }];
    }
    return [
      { term: t("delta.storageType"), rank: "lead", value: { kind: "code", value: vector.storageType } },
      { term: t("delta.descriptor"), value: { kind: "code", value: vector.pathOrInlineDv } },
      { term: t("delta.offset"), value: numericReading(vector.offset, "bytes", t("delta.notPresent")) },
      { term: t("delta.size"), value: numericReading(vector.sizeInBytes, "bytes", t("inspector.notReported")) },
      { term: t("delta.cardinality"), value: numericReading(vector.cardinality, "count", t("inspector.notReported")) },
      {
        term: t("delta.inventoryPath"),
        rank: "trace",
        value: vector.inventoryPath
          ? { kind: "code", value: vector.inventoryPath }
          : { kind: "missing", label: t("delta.inlineDeletionVector") },
      },
    ];
  }
  return itemFacts(item, t, formats);
}

function routeForItem(
  item: DeltaPageItem,
  request: DeltaPageRequest,
  cdf: boolean,
): InspectionRoute {
  if (item.kind === "logArtifact") {
    return {
      root: "file",
      file: deltaRoute({ page: "log-artifact", artifactRef: item.value.reference, request }),
    };
  }
  if (item.kind === "actionOccurrence") {
    if (cdf && item.value.kind === "addCdcFile" && item.value.logicalFileReference) {
      return {
        root: "file",
        file: deltaRoute({
          page: "cdf-file",
          actionRef: item.value.reference,
          fileReference: item.value.logicalFileReference,
          fileName: item.value.path?.split("/").pop(),
          within: null,
          request,
        }),
      };
    }
    return {
      root: "file",
      file: deltaRoute({ page: "action-occurrence", actionRef: item.value.reference, request }),
    };
  }
  if (item.kind === "activeFile") {
    return {
      root: "file",
      file: deltaRoute({
        page: "active-file",
        fileReference: item.value.fileReference,
        fileName: item.value.path.split("/").pop(),
        within: null,
        request,
      }),
    };
  }
  if (item.kind === "tombstone") {
    return {
      root: "file",
      file: deltaRoute({ page: "tombstone", tombstoneRef: item.value.reference, request }),
    };
  }
  return { root: "file", file: deltaRoute({ page: "provider-inventory", request }) };
}

function selectedReference(route: DeltaTableRoute): string | null {
  if (route.page === "log-artifact" || route.page === "retained-raw") return route.artifactRef;
  if (route.page === "action-occurrence" || route.page === "cdf-file") return route.actionRef;
  if (
    route.page === "active-file"
    || route.page === "partition-values"
    || route.page === "statistics"
    || route.page === "deletion-vector"
  ) return route.fileReference;
  if (route.page === "tombstone") return route.tombstoneRef;
  return null;
}

function inventoryRevisionLabel(revision: DeltaProviderRevision, t: Translate): string {
  if (revision.kind === "contentSha256") return revision.sha256;
  if (revision.kind === "localFileStamp") return revision.modifiedNanos;
  return revision.version
    ? t("delta.guardVersion", { value: revision.version })
    : revision.eTag
      ? t("delta.guardETag", { value: revision.eTag })
      : t("delta.guardSha256", { value: revision.contentSha256 ?? "" });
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
  milliseconds: string | null,
  formats: Formats,
  t: Translate,
): EvidenceValue {
  if (milliseconds === null) return { kind: "missing", label: t("inspector.notReported") };
  const parsed = Number(milliseconds);
  if (!Number.isSafeInteger(parsed)) return { kind: "code", value: milliseconds };
  return { kind: "text", value: formats.sourceDateTime(new Date(parsed).toISOString()) };
}

export function deltaRouteTitle(route: DeltaTableRoute, t: Translate): string {
  switch (route.page) {
    case "overview": return t("delta.overviewTitle");
    case "bound-version": return t("delta.boundVersionTitle");
    case "protocol": return t("delta.protocolTitle");
    case "metadata": return t("delta.metadataTitle");
    case "capabilities": return t("delta.capabilitiesTitle");
    case "log-artifacts": return t("delta.logArtifactsTitle");
    case "log-artifact": return t("delta.logArtifactTitle");
    case "retained-raw": return t("delta.retainedRawTitle");
    case "action-occurrences": return t("delta.actionOccurrencesTitle");
    case "action-occurrence": return t("delta.actionOccurrenceTitle");
    case "cdf": return t("delta.cdfTitle");
    case "cdf-file": return t("delta.cdfFileTitle");
    case "active-files": return t("delta.activeFilesTitle");
    case "active-file": return t("delta.activeFileTitle");
    case "partition-values": return t("delta.partitionValuesTitle");
    case "statistics": return t("delta.statisticsTitle");
    case "deletion-vector": return t("delta.deletionVectorTitle");
    case "tombstones": return t("delta.tombstonesTitle");
    case "tombstone": return t("delta.tombstoneTitle");
    case "provider-inventory": return t("delta.providerInventoryTitle");
  }
}

function routeSubtitle(route: DeltaTableRoute, t: Translate): string | undefined {
  switch (route.page) {
    case "bound-version": return t("delta.boundVersionSubtitle");
    case "protocol": return t("delta.protocolSubtitle");
    case "metadata": return t("delta.metadataSubtitle");
    case "capabilities": return t("delta.capabilitiesSubtitle");
    default: return undefined;
  }
}

function routeEmblem(route: DeltaTableRoute): {
  icon: "snapshot" | "manifest" | "dataFile" | "evidence";
  tone: "snapshot" | "manifest" | "data" | "file";
} {
  switch (deltaDestinationForPage(route)) {
    case "delta-active":
    case "delta-cdf": return { icon: "dataFile", tone: "data" };
    case "delta-log": return { icon: "evidence", tone: "file" };
    case "delta-actions": return { icon: "manifest", tone: "manifest" };
    case "delta-tombstones":
    case "delta-inventory": return { icon: "evidence", tone: "file" };
    default: return { icon: "snapshot", tone: "snapshot" };
  }
}

export type { AccountCoverage };
export type { DeltaTableOverview };
