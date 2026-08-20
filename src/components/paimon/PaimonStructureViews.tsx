import { useI18n, type MessageKey } from "../../i18n";
import { Panel } from "../Panel";
import { Pager } from "../Pager";
import { SectionTitle } from "../InspectorViews";
import { DrillLink } from "../primitives/DrillLink";
import { OverviewMetricStrip } from "../primitives/OverviewMetrics";
import { StructureLedger } from "../primitives/StructureLedger";
import { TargetHeader } from "../primitives/TargetHeader";
import type {
  EvidenceGroup,
  EvidenceRow,
} from "../primitives/structureEvidence";
import { Tag } from "../primitives/Tag";
import { StorageTypeTag } from "../StorageSemantics";
import {
  VirtualTable,
  type VirtualColumn,
  type ViewportHeight,
} from "../VirtualTable";
import { TABLE_HEIGHT } from "../tableGeometry";
import type {
  ContainmentReport,
  PaimonInspectorActions,
  PaimonInspectorData,
  PaimonManifest,
  PaimonManifestEntry,
  PaimonManifestRole,
  PaimonTableOverview,
  InspectorUiState,
} from "../../types";

/**
 * Which snapshot this Session is bound to, and whether the table can be read at
 * all. Containment status belongs here rather than beside a query error,
 * because it is a property of the table decided when it was opened.
 */
export function PaimonOverviewPanel({
  overview,
  onOpenSnapshot,
  onOpenManifests,
}: {
  overview: PaimonTableOverview;
  /**
   * Where the two structural readings lead. Schema has no metric that names it,
   * so it keeps its Outline and Breadcrumb routes rather than borrowing a count
   * that means something else.
   */
  onOpenSnapshot?(): void;
  onOpenManifests?(): void;
}) {
  const { formats, t } = useI18n();
  return (
    <div className="overview-panel">
      <TargetHeader
        overview={overview}
        // A walk that refused an artifact did not finish reading the table, so
        // this header must not claim its metadata is ready. The rejected paths
        // themselves stay in ContainmentNotice below.
        status={overview.containment.status === "clean"
          ? undefined
          : { tone: "warning", label: t("paimon.metadataIncomplete") }}
      />
      <OverviewMetricStrip
        metrics={[
          {
            id: "snapshot",
            icon: "snapshot",
            tone: "snapshot",
            label: t("paimon.snapshot"),
            value: overview.snapshotId === undefined
              ? t("paimon.noSnapshot")
              : `#${formats.number(overview.snapshotId)}`,
            detail: t("paimon.branchDetail", { branch: overview.branch }),
            action: overview.snapshotId === undefined || !onOpenSnapshot
              ? undefined
              : {
                  label: t("paimon.openSnapshot", {
                    id: formats.number(overview.snapshotId),
                  }),
                  onActivate: onOpenSnapshot,
                },
          },
          {
            id: "records",
            icon: "results",
            tone: "data",
            label: t("paimon.records"),
            value: overview.totalRecordCount === undefined
              ? "—"
              : formats.compact(overview.totalRecordCount),
            detail: t("paimon.recordsDetail"),
          },
          {
            id: "data-files",
            icon: "dataFile",
            tone: "data-file",
            label: t("paimon.dataFiles"),
            value: formats.number(overview.dataFileCount),
            detail: t("paimon.dataFilesDetail", {
              manifests: formats.number(overview.manifestCount),
            }),
            // The data files are reached through the manifests that declare
            // them, which is exactly what this metric's detail already says.
            action: onOpenManifests && {
              label: t("paimon.openManifests", {
                count: formats.number(overview.manifestCount),
              }),
              onActivate: onOpenManifests,
            },
          },
          {
            id: "declared-bytes",
            icon: "manifest",
            tone: "manifest",
            label: t("paimon.declaredBytes"),
            value: formats.bytes(overview.fileSize),
            detail: t("paimon.declaredBytesDetail"),
          },
        ]}
      />

      <StructureLedger
        label={t("paimon.overviewLedgerLabel", { table: overview.sourceName })}
        groups={overviewEvidenceGroups(overview, t)}
      />


      <ContainmentNotice containment={overview.containment} />
    </div>
  );
}

/**
 * What this Session is bound to, what shape the table has, and what the
 * open-time walk actually decoded — the same four card-loads of evidence, in one
 * aligned grid so a term means the same thing at the same column.
 *
 * Nothing here declares a whole: validated bytes count the metadata the walk
 * read, and the table's declared size is a different total, so scaling one
 * against the other would invent a coverage figure.
 */
function overviewEvidenceGroups(
  overview: PaimonTableOverview,
  t: ReturnType<typeof useI18n>["t"],
): EvidenceGroup[] {
  const absent = { kind: "missing", label: t("inspector.notReported") } as const;

  const groups: EvidenceGroup[] = [
    {
      id: "paimon-binding",
      icon: "snapshot",
      tone: "snapshot",
      title: t("paimon.binding"),
      subtitle: t("paimon.bindingSubtitle"),
      rows: [
        {
          term: t("paimon.revision"),
          rank: "lead",
          value: { kind: "code", value: overview.sourceRevision },
        },
        { term: t("paimon.branch"), value: { kind: "text", value: overview.branch } },
        { term: t("paimon.schemaId"), value: { kind: "count", value: overview.schemaId } },
        {
          term: t("paimon.commitKind"),
          value: overview.commitKind
            ? { kind: "chips", values: [overview.commitKind] }
            : absent,
        },
        {
          term: t("paimon.commitUser"),
          rank: "trace",
          value: overview.commitUser ? { kind: "code", value: overview.commitUser } : absent,
        },
        {
          term: t("paimon.committedAt"),
          rank: "trace",
          value: overview.modifiedAt ? { kind: "text", value: overview.modifiedAt } : absent,
        },
      ],
    },
    {
      id: "paimon-shape",
      icon: "schema",
      tone: "schema",
      title: t("paimon.tableShape"),
      subtitle: t("paimon.tableShapeSubtitle"),
      rows: [
        {
          term: t("paimon.primaryKeys"),
          rank: "lead",
          value: overview.primaryKeys.length
            ? { kind: "code", value: overview.primaryKeys.join(", ") }
            : { kind: "missing", label: t("paimon.appendOnly") },
        },
        {
          term: t("paimon.partitionKeys"),
          value: overview.partitionKeys.length
            ? { kind: "code", value: overview.partitionKeys.join(", ") }
            : { kind: "missing", label: t("paimon.unpartitioned") },
        },
        { term: t("paimon.fields"), value: { kind: "count", value: overview.fields.length } },
        {
          term: t("paimon.indexFiles"),
          value: { kind: "count", value: overview.indexFileCount },
        },
      ],
    },
    {
      id: "paimon-walk",
      icon: "manifest",
      tone: "manifest",
      title: t("paimon.walk"),
      subtitle: t("paimon.walkSubtitle"),
      rows: [
        {
          term: t("paimon.validatedEntries"),
          rank: "lead",
          value: { kind: "count", value: overview.containment.validatedEntries },
        },
        {
          term: t("paimon.validatedBytes"),
          value: { kind: "bytes", value: overview.containment.validatedBytes },
        },
        {
          term: t("paimon.queryState"),
          value: overview.query.status === "enabled"
            ? { kind: "status", tone: "positive", label: t("paimon.queryEnabled") }
            : { kind: "status", tone: "warning", label: t("paimon.queryDisabled") },
        },
      ],
    },
  ];

  if (overview.options.length > 0) {
    groups.push({
      id: "paimon-options",
      icon: "paimon",
      tone: "file",
      title: t("paimon.options"),
      subtitle: t("paimon.optionsSubtitle"),
      rows: overview.options.map((option) => ({
        term: option.key,
        value: { kind: "code", value: option.value },
      })),
    });
  }

  return groups;
}

/**
 * What the validated walk refused to follow, with each path shown exactly as
 * the table wrote it. Paraphrasing a rejected path would hide the evidence the
 * reader came for.
 */
export function ContainmentNotice({
  containment,
}: {
  containment: ContainmentReport;
}) {
  const { formats, t } = useI18n();
  if (containment.status === "clean") return null;

  return (
    <Panel
      title={containment.status === "rejected"
        ? t("paimon.containmentRejected")
        : t("paimon.containmentBounded")}
      subtitle={containment.status === "rejected"
        ? t("paimon.containmentRejectedSubtitle")
        : t("paimon.containmentBoundedSubtitle", {
          entries: formats.number(containment.validatedEntries),
        })}
      surface="metadata"
    >
      {containment.rejections.length > 0 && (
        <ul className="containment-rejections">
          {containment.rejections.map((rejection, index) => (
            <li key={`${rejection.origin}-${index}`}>
              <div className="containment-rejections__origin">
                <Tag tone="warning">{rejection.scope}</Tag>
                <span>{rejection.origin}</span>
              </div>
              <code className="containment-rejections__path">
                {rejection.rejectedPath}
              </code>
              <p>{rejection.reason}</p>
            </li>
          ))}
        </ul>
      )}
      {containment.truncatedRejections && (
        <p className="muted">{t("paimon.containmentTruncated")}</p>
      )}
    </Panel>
  );
}

/**
 * The snapshot file's own JSON text. This is the authoritative raw evidence for
 * the binding, unlike the manifest numbers elsewhere, which are decoder output.
 */
export function PaimonSnapshotPanel({
  overview,
}: {
  overview: PaimonTableOverview;
}) {
  const { formats, t } = useI18n();
  if (overview.snapshotId === undefined) {
    return (
      <Panel title={t("paimon.snapshotTitle")}>
        <div className="unavailable-panel">
          <span>∅</span>
          <p>{t("paimon.noSnapshotDetail")}</p>
        </div>
      </Panel>
    );
  }
  return (
    <div className="snapshot-page">
      <OverviewMetricStrip
        metrics={[
          {
            id: "snapshot",
            icon: "snapshot",
            tone: "snapshot",
            label: t("paimon.snapshotId"),
            value: `#${formats.number(overview.snapshotId)}`,
            detail: t("paimon.branchDetail", { branch: overview.branch }),
          },
          {
            id: "commit-kind",
            icon: "evidence",
            tone: "file",
            label: t("paimon.commitKind"),
            value: overview.commitKind ?? "—",
            detail: overview.modifiedAt || "—",
          },
          {
            id: "records",
            icon: "results",
            tone: "data",
            label: t("paimon.records"),
            value: overview.totalRecordCount === undefined
              ? "—"
              : formats.compact(overview.totalRecordCount),
            detail: overview.deltaRecordCount === undefined
              ? t("paimon.recordsDetail")
              : t("paimon.deltaRecordsDetail", {
                count: formats.number(overview.deltaRecordCount),
              }),
          },
          {
            id: "manifests",
            icon: "manifest",
            tone: "manifest",
            label: t("paimon.manifestsTitle"),
            value: formats.number(overview.manifestCount),
            detail: t("paimon.manifestDataFilesDetail", {
              count: formats.number(overview.dataFileCount),
            }),
          },
        ]}
      />

      <Panel
        title={t("paimon.snapshotDeclares")}
        subtitle={t("paimon.snapshotDeclaresSubtitle")}
        surface="metadata"
      >
        <StructureLedger
          label={t("paimon.snapshotDeclaresLabel", {
            id: formats.number(overview.snapshotId),
          })}
          groups={snapshotEvidenceGroups(overview, t)}
        />
      </Panel>

      <RawJsonPanel
        title={t("paimon.snapshotFile")}
        subtitle={t("paimon.snapshotFileSubtitle")}
        ariaLabel={t("paimon.snapshotJsonLabel")}
        json={overview.snapshotJson}
        unavailable={t("paimon.snapshotJsonUnavailable")}
      />
    </div>
  );
}

/**
 * The three groups the flat ten-row list always implied.
 *
 * Grouping is what makes `Records` comparable at all: delta and changelog are
 * shares of total, and declaring `of` lets the ledger mark them against it.
 * Identity and Commit declare no whole, because none of their numbers are parts
 * of anything — a schema ID is not a share of a snapshot ID.
 */
function snapshotEvidenceGroups(
  overview: PaimonTableOverview,
  t: ReturnType<typeof useI18n>["t"],
): EvidenceGroup[] {
  const absent = { kind: "missing", label: t("inspector.notReported") } as const;
  const total = overview.totalRecordCount;

  const recordRow = (term: string, value: number | undefined, rank?: "lead"): EvidenceRow => ({
    term,
    rank,
    value: value === undefined ? absent : { kind: "count", value, of: total },
  });

  return [
    {
      id: "snapshot-identity",
      icon: "snapshot",
      tone: "snapshot",
      title: t("paimon.snapshotIdentity"),
      subtitle: t("paimon.snapshotIdentitySubtitle"),
      rows: [
        {
          term: t("paimon.snapshotId"),
          rank: "lead",
          value: overview.snapshotId === undefined
            ? absent
            : { kind: "count", value: overview.snapshotId },
        },
        { term: t("paimon.schemaId"), value: { kind: "count", value: overview.schemaId } },
        {
          term: t("paimon.snapshotVersion"),
          value: overview.snapshotVersion === undefined
            ? absent
            : { kind: "count", value: overview.snapshotVersion },
        },
      ],
    },
    {
      id: "snapshot-commit",
      icon: "evidence",
      tone: "file",
      title: t("paimon.snapshotCommit"),
      subtitle: t("paimon.snapshotCommitSubtitle"),
      rows: [
        {
          term: t("paimon.commitKind"),
          rank: "lead",
          value: overview.commitKind
            ? { kind: "chips", values: [overview.commitKind] }
            : absent,
        },
        {
          term: t("paimon.commitUser"),
          value: overview.commitUser ? { kind: "code", value: overview.commitUser } : absent,
        },
        {
          term: t("paimon.commitIdentifier"),
          rank: "trace",
          value: overview.commitIdentifier === undefined
            ? absent
            : { kind: "code", value: String(overview.commitIdentifier) },
        },
        {
          term: t("paimon.committedAt"),
          rank: "trace",
          value: overview.modifiedAt ? { kind: "text", value: overview.modifiedAt } : absent,
        },
      ],
    },
    {
      id: "snapshot-records",
      icon: "results",
      tone: "data",
      title: t("paimon.snapshotRecords"),
      subtitle: t("paimon.snapshotRecordsSubtitle"),
      rows: [
        recordRow(t("paimon.totalRecords"), overview.totalRecordCount, "lead"),
        recordRow(t("paimon.deltaRecords"), overview.deltaRecordCount),
        recordRow(t("paimon.changelogRecords"), overview.changelogRecordCount),
      ],
    },
  ];
}

/**
 * A file's own text, shown verbatim with line numbers.
 *
 * This is the one kind of evidence on these routes that is not decoder output,
 * so it is presented as the file rather than as fields: nothing is reordered,
 * renamed, or omitted, and the numbers make a specific line citable.
 */
function RawJsonPanel({
  title,
  subtitle,
  ariaLabel,
  json,
  unavailable,
}: {
  title: string;
  subtitle: string;
  ariaLabel: string;
  json: string | undefined;
  unavailable: string;
}) {
  const { formats, t } = useI18n();
  if (!json) {
    return (
      <Panel title={title} subtitle={subtitle} surface="metadata">
        <p className="muted">{unavailable}</p>
      </Panel>
    );
  }
  const lines = json.split("\n");
  return (
    <Panel
      title={title}
      subtitle={subtitle}
      surface="metadata"
      flush
      actions={<Tag tone="accent">{t("paimon.authoritativeRaw")}</Tag>}
    >
      <div className="raw-json" role="group" aria-label={ariaLabel}>
        <ol className="raw-json__lines">
          {lines.map((line, index) => (
            <li key={index}>
              <span className="raw-json__number" aria-hidden="true">
                {formats.number(index + 1)}
              </span>
              <code>{line || "\u00a0"}</code>
            </li>
          ))}
        </ol>
      </div>
    </Panel>
  );
}

/**
 * One card per column, laid out like the Column Chunk cards: the grid scrolls
 * inside a definite height rather than stretching the page, and each card
 * carries its identity, its type, and the facts a reader scans for.
 */
export function PaimonSchemaTable({
  overview,
}: {
  overview: PaimonTableOverview;
}) {
  const { formats, t } = useI18n();
  return (
    <div className="paimon-page">
    <Panel
      title={t("paimon.schemaTitle")}
      subtitle={t("paimon.schemaSubtitle", {
        id: formats.number(overview.schemaId),
      })}
      surface="metadata"
      flush
      actions={
        <span className="tag-row">
          {overview.primaryKeys.length > 0 && (
            <Tag tone="accent">
              {t("paimon.primaryKeyCount", {
                count: formats.number(overview.primaryKeys.length),
              })}
            </Tag>
          )}
          <Tag tone="neutral">
            {t("paimon.fieldCount", {
              count: formats.number(overview.fields.length),
            })}
          </Tag>
        </span>
      }
    >
      <div
        className="paimon-field-grid"
        role="list"
        aria-label={t("paimon.schemaAriaLabel")}
      >
        {overview.fields.map((field) => (
          <article
            role="listitem"
            key={field.id}
            className={`paimon-field-card${field.primaryKey ? " is-primary-key" : ""}`}
          >
            <header>
              <span>{t("paimon.fieldIdShort", { id: formats.number(field.id) })}</span>
              <div className="paimon-field-card__name">
                <span className="field-symbol">F</span>
                <strong title={field.name}>{field.name}</strong>
              </div>
            </header>
            <div className="paimon-field-card__type">
              <StorageTypeTag value={field.dataType} layer="logical" />
            </div>
            <dl>
              <div>
                <dt>{t("paimon.fieldRole")}</dt>
                <dd>
                  {field.primaryKey
                    ? t("paimon.primaryKey")
                    : field.partitionKey
                      ? t("paimon.partitionKey")
                      : t("paimon.fieldRoleData")}
                </dd>
              </div>
              <div>
                <dt>{t("paimon.fieldNullability")}</dt>
                <dd>
                  {field.nullable ? t("paimon.nullable") : t("paimon.notNullable")}
                </dd>
              </div>
            </dl>
            <footer>
              {field.primaryKey && (
                <Tag tone="accent">
                  {t("paimon.keyOrdinal", {
                    ordinal: formats.number(
                      overview.primaryKeys.indexOf(field.name) + 1,
                    ),
                  })}
                </Tag>
              )}
              {field.partitionKey && (
                <Tag tone="neutral">{t("paimon.partitionKey")}</Tag>
              )}
              {field.description && (
                <small title={field.description}>{field.description}</small>
              )}
            </footer>
          </article>
        ))}
        {overview.fields.length === 0 && (
          <div className="empty-table">{t("paimon.noFields")}</div>
        )}
      </div>
    </Panel>

    <RawJsonPanel
      title={t("paimon.schemaFile")}
      subtitle={t("paimon.schemaFileSubtitle")}
      ariaLabel={t("paimon.schemaJsonLabel")}
      json={overview.schemaJson}
      unavailable={t("paimon.schemaJsonUnavailable")}
    />
    </div>
  );
}

export function PaimonManifestTable({
  data,
  ui,
  actions,
  height = TABLE_HEIGHT.parquetMetadata,
  scrollTop,
  onScrollTopChange,
}: {
  data: PaimonInspectorData;
  ui: InspectorUiState;
  actions: PaimonInspectorActions;
  height?: ViewportHeight;
  scrollTop?: number;
  onScrollTopChange?(scrollTop: number): void;
}) {
  const { formats, t } = useI18n();
  const page = data.manifests;
  const items = page?.items ?? [];
  const roleLabel: Record<PaimonManifestRole, MessageKey> = {
    base: "paimon.role.base",
    delta: "paimon.role.delta",
    changelog: "paimon.role.changelog",
    index: "paimon.role.index",
  };
  const columns: VirtualColumn<PaimonManifest>[] = [
    { key: "name", label: t("paimon.manifestFile"), width: "300px", minWidth: 180, maxWidth: 560, grow: 1, sortValue: (row) => row.fileName, accessibilityLabel: t("paimon.manifestFile"), render: (row) => (
      <DrillLink
        aria-label={t("paimon.openManifest", { manifest: row.fileName })}
        onClick={() => void actions.selectManifest(row.reference)}
      >
        <code>{row.fileName}</code>
      </DrillLink>
    ) },
    { key: "role", label: t("paimon.manifestRole"), width: "112px", minWidth: 88, maxWidth: 160, sortValue: (row) => row.role, accessibilityLabel: t("paimon.manifestRole"), render: (row) => <Tag tone={row.role === "index" ? "neutral" : "accent"}>{t(roleLabel[row.role])}</Tag> },
    { key: "entries", label: t("paimon.manifestEntries"), width: "108px", minWidth: 88, maxWidth: 160, align: "end", sortValue: (row) => row.entryCount, accessibilityLabel: t("paimon.manifestEntries"), render: (row) => row.entries.status === "decoded" ? formats.number(row.entryCount) : <Tag tone="warning">{t("paimon.undecoded")}</Tag> },
    { key: "added", label: t("paimon.manifestAdded"), width: "104px", minWidth: 84, maxWidth: 150, align: "end", sortValue: (row) => row.numAddedFiles ?? -1, accessibilityLabel: t("paimon.manifestAdded"), render: (row) => row.numAddedFiles === undefined ? "—" : formats.number(row.numAddedFiles) },
    { key: "deleted", label: t("paimon.manifestDeleted"), width: "104px", minWidth: 84, maxWidth: 150, align: "end", sortValue: (row) => row.numDeletedFiles ?? -1, accessibilityLabel: t("paimon.manifestDeleted"), render: (row) => row.numDeletedFiles === undefined ? "—" : formats.number(row.numDeletedFiles) },
    { key: "size", label: t("paimon.manifestSize"), width: "116px", minWidth: 92, maxWidth: 170, align: "end", sortValue: (row) => row.observedFileSize, accessibilityLabel: t("paimon.manifestSize"), render: (row) => formats.bytes(row.observedFileSize) },
    { key: "buckets", label: t("paimon.manifestBuckets"), width: "128px", minWidth: 96, maxWidth: 200, sortValue: (row) => row.minBucket ?? -1, accessibilityLabel: t("paimon.manifestBuckets"), render: (row) => range(row.minBucket, row.maxBucket) },
    { key: "levels", label: t("paimon.manifestLevels"), width: "120px", minWidth: 96, maxWidth: 200, sortValue: (row) => row.minLevel ?? -1, accessibilityLabel: t("paimon.manifestLevels"), render: (row) => range(row.minLevel, row.maxLevel) },
  ];

  return (
    <Panel
      title={t("paimon.manifestsTitle")}
      subtitle={t("paimon.manifestsSubtitle")}
      flush
      surface="metadata"
      className={height === "fill" ? "adaptive-data-panel" : ""}
      actions={page && (
        <Pager
          offset={page.offset}
          limit={page.limit}
          total={page.total}
          itemCount={items.length}
          disabled={ui.busy === "manifests"}
          previousLabel={t("paimon.previousPage")}
          nextLabel={t("paimon.nextPage")}
          onPageChange={(offset) => void actions.loadManifestPage(offset)}
        />
      )}
    >
      <VirtualTable
        ariaLabel={t("paimon.manifestsAriaLabel")}
        columns={columns}
        rows={items}
        rowKey={(row) => row.reference}
        onSelect={(row) => void actions.selectManifest(row.reference)}
        emptyLabel={t("paimon.noManifests")}
        height={height}
        scrollTop={scrollTop}
        onScrollTopChange={onScrollTopChange}
      />
    </Panel>
  );
}

export function PaimonManifestEntryTable({
  data,
  ui,
  actions,
  manifest,
  height = TABLE_HEIGHT.parquetMetadata,
  scrollTop,
  onScrollTopChange,
}: {
  data: PaimonInspectorData;
  ui: InspectorUiState;
  actions: PaimonInspectorActions;
  manifest: string;
  height?: ViewportHeight;
  scrollTop?: number;
  onScrollTopChange?(scrollTop: number): void;
}) {
  const { formats, t } = useI18n();
  const page = data.manifestEntries[manifest];

  if (page?.entries.status === "unavailable") {
    return (
      <Panel title={t("paimon.entriesTitle")} surface="metadata">
        <div className="unavailable-panel">
          <span>∅</span>
          <p>{page.entries.reason}</p>
        </div>
      </Panel>
    );
  }

  const items = page?.items ?? [];
  const columns: VirtualColumn<PaimonManifestEntry>[] = [
    { key: "kind", label: t("paimon.entryKind"), width: "96px", minWidth: 76, maxWidth: 140, sortValue: (row) => row.kind, accessibilityLabel: t("paimon.entryKind"), render: (row) => <Tag tone={row.kind === "delete" ? "warning" : "positive"}>{row.kind === "delete" ? t("paimon.entryDelete") : t("paimon.entryAdd")}</Tag> },
    { key: "file", label: t("paimon.entryFile"), width: "320px", minWidth: 200, maxWidth: 640, grow: 1, sortValue: (row) => row.fileName, accessibilityLabel: t("paimon.entryFile"), render: (row) => (
      <DrillLink
        aria-label={t("paimon.openDataFile", { file: row.fileName })}
        onClick={() => void actions.selectDataFile(manifest, row)}
      >
        <code>{row.fileName}</code>
      </DrillLink>
    ) },
    { key: "format", label: t("paimon.entryFormat"), width: "100px", minWidth: 80, maxWidth: 140, sortValue: (row) => row.fileFormat, accessibilityLabel: t("paimon.entryFormat"), render: (row) => <code>{row.fileFormat}</code> },
    { key: "bucket", label: t("paimon.entryBucket"), width: "96px", minWidth: 76, maxWidth: 140, align: "end", sortValue: (row) => row.bucket, accessibilityLabel: t("paimon.entryBucket"), render: (row) => formats.number(row.bucket) },
    { key: "level", label: t("paimon.entryLevel"), width: "88px", minWidth: 72, maxWidth: 130, align: "end", sortValue: (row) => row.level, accessibilityLabel: t("paimon.entryLevel"), render: (row) => formats.number(row.level) },
    { key: "rows", label: t("paimon.entryRows"), width: "112px", minWidth: 88, maxWidth: 170, align: "end", sortValue: (row) => row.rowCount, accessibilityLabel: t("paimon.entryRows"), render: (row) => formats.number(row.rowCount) },
    { key: "deletes", label: t("paimon.entryDeletes"), width: "112px", minWidth: 88, maxWidth: 170, align: "end", sortValue: (row) => row.deleteRowCount ?? -1, accessibilityLabel: t("paimon.entryDeletes"), render: (row) => row.deleteRowCount === undefined ? "—" : formats.number(row.deleteRowCount) },
    { key: "sequence", label: t("paimon.entrySequence"), width: "148px", minWidth: 112, maxWidth: 220, sortValue: (row) => row.minSequenceNumber, accessibilityLabel: t("paimon.entrySequence"), render: (row) => `${formats.number(row.minSequenceNumber)} – ${formats.number(row.maxSequenceNumber)}` },
    { key: "size", label: t("paimon.entrySize"), width: "112px", minWidth: 88, maxWidth: 170, align: "end", sortValue: (row) => row.fileSize, accessibilityLabel: t("paimon.entrySize"), render: (row) => formats.bytes(row.fileSize) },
  ];

  return (
    <Panel
      title={t("paimon.entriesTitle")}
      subtitle={page
        ? t("paimon.entriesSubtitle", { manifest: page.manifestFileName })
        : undefined}
      flush
      surface="metadata"
      className={height === "fill" ? "adaptive-data-panel" : ""}
      actions={page && (
        <Pager
          offset={page.offset}
          limit={page.limit}
          total={page.total}
          itemCount={items.length}
          disabled={ui.busy === "manifests"}
          previousLabel={t("paimon.previousPage")}
          nextLabel={t("paimon.nextPage")}
          onPageChange={(offset) =>
            void actions.loadManifestEntryPage(manifest, offset)}
        />
      )}
    >
      <VirtualTable
        ariaLabel={t("paimon.entriesAriaLabel")}
        columns={columns}
        rows={items}
        rowKey={(row) => row.ordinal}
        onSelect={(row) => void actions.selectDataFile(manifest, row)}
        emptyLabel={t("paimon.noEntries")}
        height={height}
        scrollTop={scrollTop}
        onScrollTopChange={onScrollTopChange}
      />
    </Panel>
  );
}

/**
 * Everything one manifest entry declares about its data file, plus whether the
 * file's own internal structure can be opened.
 */
export function PaimonDataFilePanel({
  entry,
  actions,
}: {
  entry: PaimonManifestEntry;
  actions: PaimonInspectorActions;
}) {
  const { formats, t } = useI18n();
  return (
    // A vertical stack, not `overview-details`: that class is a three-column
    // card grid, and it squeezed the ledger into a third of the width until
    // every term truncated.
    <div className="overview-panel">
      <StructureLedger
        label={t("paimon.dataFileLedgerLabel", { file: entry.fileName })}
        groups={dataFileEvidenceGroups(entry, t, formats)}
      />

      <section>
        <SectionTitle
          title={t("paimon.dataFileStructure")}
          subtitle={t("paimon.dataFileStructureSubtitle")}
        />
        <DrillInState entry={entry} actions={actions} />
      </section>
    </div>
  );
}

/**
 * One manifest entry's own declarations.
 *
 * Only two relationships here are real shares: deleted rows against the file's
 * rows, and the embedded index against the file's bytes. A bucket ordinal, an
 * LSM level, and a key-bound width are numbers that belong to nothing, so they
 * stay unmarked. The two rows that *are* the wholes carry `of` themselves, which
 * is how the ledger knows to draw them as the scale rather than as readings.
 */
function dataFileEvidenceGroups(
  entry: PaimonManifestEntry,
  t: ReturnType<typeof useI18n>["t"],
  formats: ReturnType<typeof useI18n>["formats"],
): EvidenceGroup[] {
  const absent = { kind: "missing", label: t("inspector.notReported") } as const;

  return [
    {
      id: "paimon-data-file",
      icon: "dataFile",
      tone: "data",
      title: t("paimon.dataFileTitle"),
      subtitle: t("paimon.dataFileSubtitle"),
      rows: [
        {
          term: t("paimon.entryFile"),
          rank: "lead",
          value: { kind: "code", value: entry.fileName },
        },
        { term: t("paimon.entryFormat"), value: { kind: "chips", values: [entry.fileFormat] } },
        {
          term: t("paimon.entrySize"),
          value: { kind: "bytes", value: entry.fileSize, of: entry.fileSize },
        },
        {
          term: t("paimon.entryRows"),
          value: { kind: "count", value: entry.rowCount, of: entry.rowCount },
        },
        {
          term: t("paimon.entryDeletes"),
          value: entry.deleteRowCount === undefined
            ? absent
            : { kind: "count", value: entry.deleteRowCount, of: entry.rowCount },
        },
        {
          term: t("paimon.entrySequence"),
          value: {
            kind: "text",
            value: `${formats.number(entry.minSequenceNumber)} – ${formats.number(entry.maxSequenceNumber)}`,
          },
        },
        { term: t("paimon.entryLevel"), rank: "trace", value: { kind: "count", value: entry.level } },
        {
          term: t("paimon.entryBucket"),
          rank: "trace",
          value: {
            kind: "text",
            value: `${formats.number(entry.bucket)} / ${formats.number(entry.totalBuckets)}`,
          },
        },
        {
          term: t("paimon.entrySchemaId"),
          rank: "trace",
          value: { kind: "count", value: entry.schemaId },
        },
        {
          term: t("paimon.entryCreated"),
          rank: "trace",
          value: entry.creationTime ? { kind: "text", value: entry.creationTime } : absent,
        },
      ],
    },
    {
      id: "paimon-data-file-keys",
      icon: "schema",
      tone: "schema",
      title: t("paimon.dataFileKeys"),
      subtitle: t("paimon.dataFileKeysSubtitle"),
      rows: [
        {
          term: t("paimon.partitionBinaryRow"),
          rank: "lead",
          value: entry.partitionBytes === 0
            ? { kind: "missing", label: t("paimon.unpartitioned") }
            : { kind: "code", value: entry.partitionBinaryRow },
        },
        {
          term: t("paimon.minKeyBytes"),
          value: entry.minKeyBytes === undefined
            ? absent
            : { kind: "count", value: entry.minKeyBytes },
        },
        {
          term: t("paimon.maxKeyBytes"),
          value: entry.maxKeyBytes === undefined
            ? absent
            : { kind: "count", value: entry.maxKeyBytes },
        },
        {
          term: t("paimon.embeddedIndex"),
          value: entry.embeddedIndexBytes === undefined
            ? { kind: "missing", label: t("paimon.notPresent") }
            : { kind: "bytes", value: entry.embeddedIndexBytes, of: entry.fileSize },
        },
        {
          term: t("paimon.externalPath"),
          rank: "trace",
          value: entry.externalPath
            ? { kind: "code", value: entry.externalPath }
            : { kind: "missing", label: t("paimon.notPresent") },
        },
      ],
    },
  ];
}

function DrillInState({
  entry,
  actions,
}: {
  entry: PaimonManifestEntry;
  actions: PaimonInspectorActions;
}) {
  const { t } = useI18n();
  if (entry.drillIn.status === "available") {
    return (
      <div className="drill-in-state">
        <Tag tone="positive">{t("paimon.drillInAvailable")}</Tag>
        <p>{t("paimon.drillInAvailableDetail")}</p>
        <button
          type="button"
          className="ghost-button"
          onClick={() => void actions.openDataFileAsTarget(entry)}
        >
          {t("paimon.openAsStandalone")}
        </button>
        <p className="muted">{t("paimon.openAsStandaloneDetail")}</p>
      </div>
    );
  }
  return (
    <div className="drill-in-state">
      <Tag tone="warning">
        {entry.drillIn.status === "rejected"
          ? t("paimon.drillInRejected")
          : entry.drillIn.status === "unavailable"
            ? t("paimon.drillInUnavailable")
          : t("paimon.drillInNotImplemented")}
      </Tag>
      <p>{entry.drillIn.reason}</p>
    </div>
  );
}

function range(min: number | undefined, max: number | undefined) {
  if (min === undefined && max === undefined) return "—";
  if (min === max) return `${min}`;
  return `${min ?? "?"} – ${max ?? "?"}`;
}
