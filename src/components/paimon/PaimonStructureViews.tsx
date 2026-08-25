import { useI18n } from "../../i18n";
import { Panel } from "../primitives/Panel";
import { DrillLink } from "../primitives/DrillLink";
import { WarningGlyph } from "../primitives/Glyphs";
import { OverviewMetricStrip } from "../primitives/OverviewMetrics";
import { OverviewDetailCard } from "../primitives/OverviewDetailCard";
import { Spinner } from "../primitives/Spinner";
import { StructureLedger } from "../primitives/StructureLedger";
import { TargetHeader } from "../primitives/TargetHeader";
import type {
  EvidenceGroup,
  EvidenceRow,
} from "../primitives/structureEvidence";
import { Tag } from "../primitives/Tag";
import { StorageTypeTag } from "../primitives/StorageSemantics";
import { VirtualTable, type VirtualColumn } from "../table/VirtualTable";
import { evidenceColumns } from "../table/columns";
import { TABLE_HEIGHT } from "../table/tableGeometry";
import type {
  ContainmentReport,
  PaimonCurrentRevisionRoot,
  PaimonCurrentRevisionSectionKey,
  PaimonField,
  PaimonTableOverview,
} from "../../types";
import { ReadonlyJsonCodeViewer } from "../code/ReadonlyJsonCodeViewer";
import {
  formatPaimonLayoutPopulationSummary,
} from "./PaimonCurrentRevisionViews";
import {
  WorkbenchIcon,
  type WorkbenchIconName,
} from "../primitives/WorkbenchIcon";

export type PaimonOverviewRevisionDestination =
  | "currentRevision"
  | "snapshot"
  | "schema"
  | "manifests"
  | "dataFiles"
  | "layout"
  | "changelog"
  | "indexes";

/**
 * Which snapshot this Session is bound to, and whether the table can be read at
 * all. Containment status belongs here rather than beside a query error,
 * because it is a property of the table decided when it was opened.
 */
export function PaimonOverviewPanel({
  overview,
  currentRevision,
  onOpenRevisionDestination,
}: {
  overview: PaimonTableOverview;
  currentRevision?: PaimonCurrentRevisionRoot | null;
  /** One seam for the parent and its exact canonical direct children. */
  onOpenRevisionDestination?(destination: PaimonOverviewRevisionDestination): void;
}) {
  const { formats, t } = useI18n();
  const activeFiles = currentRevision?.sections.activeFiles.status === "available"
    ? currentRevision.sections.activeFiles.total
    : overview.dataFileCount;
  const destination = (value: PaimonOverviewRevisionDestination) => (
    onOpenRevisionDestination
      ? () => onOpenRevisionDestination(value)
      : undefined
  );
  return (
    <div className="overview-panel paimon-overview-panel">
      <TargetHeader
        overview={overview}
        // A walk that refused an artifact did not finish reading the table, so
        // this header must not claim its metadata is ready. The rejected paths
        // themselves stay in ContainmentNotice below.
        status={overview.containment.status === "clean"
          ? undefined
          : { tone: "warning", label: t("paimon.metadataIncomplete") }}
      />
      <OverviewDetailCard
        icon="snapshot"
        tone="snapshot"
        title={t("paimon.boundRevisionTitle")}
        subtitle={overview.sourceRevision}
        className="paimon-current-revision-gateway"
        action={overview.snapshotId === undefined || !onOpenRevisionDestination
          ? undefined
          : {
              label: t("paimon.openCurrentRevision"),
              onActivate: destination("currentRevision")!,
            }}
      >
        <div className="overview-detail-card__stack">
          <OverviewMetricStrip
            metrics={[
              {
                id: "records",
                icon: "results",
                tone: "data",
                label: t("paimon.physicalRecords"),
                value: overview.totalRecordCount === undefined
                  ? t("inspector.notReported")
                  : formats.compact(overview.totalRecordCount),
                detail: overview.totalRecordCount === undefined
                  ? t("paimon.recordsUndeclared")
                  : t("paimon.recordsDetail", {
                      count: formats.number(overview.totalRecordCount),
                    }),
              },
              {
                id: "active-files",
                icon: "dataFile",
                tone: "data-file",
                label: t("paimon.activeFiles"),
                value: formats.compact(activeFiles),
                detail: t("paimon.activeFilesDetail", {
                  count: formats.number(activeFiles),
                }),
              },
              {
                id: "layout",
                icon: "columns",
                tone: "file",
                label: t("paimon.physicalLayoutTitle"),
                value: currentRevision?.layoutPopulations.partitionIdentities === null
                  || currentRevision?.layoutPopulations.partitionIdentities === undefined
                  || currentRevision.layoutPopulations.bucketCoordinates === null
                  ? t("inspector.notReported")
                  : `${formats.compact(currentRevision.layoutPopulations.partitionIdentities)} · ${formats.compact(currentRevision.layoutPopulations.bucketCoordinates)}`,
                detail: currentRevision
                  ? formatPaimonLayoutPopulationSummary(currentRevision, t, formats)
                  : t("paimon.layoutPopulationsUnavailable"),
              },
              {
                id: "declared-bytes",
                icon: "paimon",
                tone: "file",
                label: t("paimon.declaredBytes"),
                value: formats.bytes(overview.fileSize),
                detail: t("paimon.declaredBytesDetail", {
                  bytes: formats.number(overview.fileSize),
                }),
              },
            ]}
          />

          {currentRevision
            ? <PaimonOverviewDirectory
                root={currentRevision}
                onOpenRevisionDestination={onOpenRevisionDestination}
              />
            : (
                <p className="muted">{t("paimon.currentRevisionDirectoryUnavailable")}</p>
              )}
        </div>
      </OverviewDetailCard>
      <ContainmentNotice containment={overview.containment} />
      <StructureLedger
        label={t("paimon.tableDefinitionOverviewLabel", { table: overview.sourceName })}
        groups={overviewEvidenceGroups(overview, t)}
      />
    </div>
  );
}

function PaimonOverviewDirectory({
  root,
  onOpenRevisionDestination,
}: {
  root: PaimonCurrentRevisionRoot;
  onOpenRevisionDestination?(destination: PaimonOverviewRevisionDestination): void;
}) {
  const { formats, t } = useI18n();
  const total = (key: PaimonCurrentRevisionSectionKey) => (
    root.sections[key].status === "available"
      ? formats.number(root.sections[key].total)
      : t("paimon.sectionNotRetained")
  );
  const item = (
    destination: PaimonOverviewRevisionDestination,
    icon: WorkbenchIconName,
    label: string,
    detail: string,
  ) => ({ destination, icon, label, detail });
  const groups = [{
    id: "current-state",
    title: t("paimon.currentStateTitle"),
    subtitle: t("paimon.currentStateSubtitle"),
    items: [
      item("dataFiles", "dataFile", t("paimon.dataFileMembershipTitle"), total("activeFiles")),
      item("layout", "columns", t("paimon.physicalLayoutTitle"), formatPaimonLayoutPopulationSummary(root, t, formats)),
      item("changelog", "manifest", t("paimon.changelogArtifactsTitle"), total("changelog")),
      item("indexes", "evidence", t("paimon.tableIndexesTitle"), total("indexes")),
    ],
  }, {
    id: "metadata-lineage",
    title: t("paimon.metadataLineageTitle"),
    subtitle: t("paimon.metadataLineageSubtitle"),
    items: [
      item("snapshot", "snapshot", t("paimon.snapshotMetadataTitle"), root.targetRevision.snapshotId === null ? t("paimon.noSnapshot") : `#${root.targetRevision.snapshotId}`),
      item("schema", "schema", t("paimon.boundSchemaTitle"), `#${root.targetRevision.schemaId}`),
      item("manifests", "manifest", t("paimon.manifestOccurrencesTitle"), total("manifestLedger")),
    ],
  }] as const;
  return (
    <div className="overview-destination-directory">
      {groups.map((group) => (
        <section key={group.id} className={`overview-destination-directory__group is-${group.id}`}>
          <header>
            <strong>{group.title}</strong>
            <small>{group.subtitle}</small>
          </header>
          <div>
            {group.items.map((entry) => (
              <button
                key={entry.destination}
                type="button"
                aria-label={t("paimon.openAccountSection", { section: entry.label })}
                onClick={() => onOpenRevisionDestination?.(entry.destination)}
                disabled={!onOpenRevisionDestination}
              >
                <span aria-hidden="true"><WorkbenchIcon name={entry.icon} /></span>
                <span>
                  <strong>{entry.label}</strong>
                  <small>{entry.detail}</small>
                </span>
                <WorkbenchIcon name="chevron" />
              </button>
            ))}
          </div>
        </section>
      ))}
    </div>
  );
}

/**
 * What this Session is bound to, what shape the table has, and what the
 * open-time walk actually decoded. Revision roots and Accounts are projected
 * separately above; these table-shape, walk, and option facts stay in one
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
    <>
      <div className="notice-row">
        <WarningGlyph />
        <div>
          <strong>
            {containment.status === "rejected"
              ? t("paimon.containmentRejected")
              : t("paimon.containmentBounded")}
          </strong>
          <span>
            {containment.status === "rejected"
              ? t("paimon.containmentRejectedSubtitle")
              : t("paimon.containmentBoundedSubtitle", {
                entries: formats.number(containment.validatedEntries),
              })}
          </span>
        </div>
      </div>
      {/*
        The rejection list is open by default: the rejected paths are the
        evidence that the table was not fully read, and the header above only
        says that it wasn't. Behind a closed disclosure a reader learns the
        walk refused something but never which artifact — the one fact that
        makes the warning actionable. It stays collapsible for a reader who has
        read it.
      */}
      {containment.rejections.length > 0 && (
        <details className="evidence-warnings is-standalone" open>
          <summary>
            {t("paimon.containmentRejectionCount", {
              count: formats.number(containment.rejections.length),
            })}
          </summary>
          <ul>
            {containment.rejections.map((rejection, index) => (
              <li key={`${rejection.origin}-${index}`}>
                <code>{rejection.rejectedPath}</code>
                {" "}
                {t("paimon.containmentRejectionDetail", {
                  scope: rejection.scope,
                  origin: rejection.origin,
                  reason: rejection.reason,
                })}
              </li>
            ))}
          </ul>
        </details>
      )}
      {containment.truncatedRejections && (
        <p className="muted">{t("paimon.containmentTruncated")}</p>
      )}
    </>
  );
}

/**
 * The snapshot file's own JSON text. This is the authoritative raw evidence for
 * the binding, unlike the manifest numbers elsewhere, which are decoder output.
 */
export function PaimonSnapshotPanel({
  overview,
  retainedJson,
}: {
  overview: PaimonTableOverview;
  retainedJson?: RetainedJsonPresentation;
}) {
  const { formats, t } = useI18n();
  if (overview.snapshotId === undefined) {
    return (
      <Panel title={t("paimon.snapshotTitle")}>
        <div className="unavailable-panel">
          <span aria-hidden="true">∅</span>
          <p>{t("paimon.noSnapshotDetail")}</p>
        </div>
      </Panel>
    );
  }
  return (
    <div className="native-detail-page paimon-snapshot-page">
      <StructureLedger
        label={t("paimon.snapshotDeclaresLabel", {
          id: formats.number(overview.snapshotId),
        })}
        groups={snapshotEvidenceGroups(overview, t)}
      />

      <RawJsonPanel
        title={t("paimon.snapshotFile")}
        subtitle={t("paimon.snapshotFileSubtitle")}
        ariaLabel={t("paimon.snapshotJsonLabel")}
        json={retainedJson ? retainedJson.text ?? undefined : overview.snapshotJson}
        retained={retainedJson}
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
 * One bounded retained window from a file's own text, shown with line numbers.
 */
function RawJsonPanel({
  title,
  subtitle,
  ariaLabel,
  json,
  unavailable,
  retained,
}: {
  title: string;
  subtitle: string;
  ariaLabel: string;
  json: string | undefined;
  unavailable: string;
  retained?: RetainedJsonPresentation;
}) {
  const { formats, t } = useI18n();
  if (!json) {
    return (
      <Panel title={title} subtitle={subtitle} surface="metadata">
        {retained?.preview && (
          <ReadonlyJsonCodeViewer
            value={retained.preview}
            ariaLabel={ariaLabel}
            compact
          />
        )}
        <div
          className="retained-json-status"
          role={retained?.error ? "alert" : "status"}
          aria-busy={retained?.pending}
        >
          {retained?.pending
            ? (
              <span className="loading-label">
                <Spinner /> {t("paimon.retainedJsonLoading")}
              </span>
            )
            : <p className="muted">{retained?.error ?? unavailable}</p>}
          {!retained?.pending && retained?.onRetry && (
            <button
              type="button"
              className="ghost-button"
              onClick={retained.onRetry}
            >
              {t("paimon.retryRetainedProjection")}
            </button>
          )}
        </div>
      </Panel>
    );
  }
  return (
    <Panel
      title={title}
      subtitle={subtitle}
      surface="metadata"
      flush
      actions={(
        <span className="tag-row">
          <Tag tone="accent">{t("paimon.authoritativeRaw")}</Tag>
          {retained && retained.loadedBytes < retained.totalBytes && (
            <Tag tone="warning">{t("paimon.boundedRawWindow", {
              loaded: formats.number(retained.loadedBytes),
              total: formats.number(retained.totalBytes),
            })}</Tag>
          )}
        </span>
      )}
    >
      <ReadonlyJsonCodeViewer value={json} ariaLabel={ariaLabel} />
    </Panel>
  );
}

/**
 * The bound schema's columns, in the same table the Parquet and ORC schema
 * pages use. Field id, name, type, role and nullability are term/value facts,
 * so they align down columns rather than repeating a label per card.
 */
export function PaimonSchemaTable({
  overview,
  retainedJson,
}: {
  overview: PaimonTableOverview;
  retainedJson?: RetainedJsonPresentation;
}) {
  const { formats, t } = useI18n();
  const column = evidenceColumns(formats);
  const columns: VirtualColumn<PaimonField>[] = [
    column.number({
      key: "id",
      label: t("paimon.fieldId"),
      width: "80px",
      minWidth: 64,
      maxWidth: 120,
      value: (field) => field.id,
    }),
    {
      key: "name",
      label: t("paimon.fieldName"),
      width: "260px",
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
      label: t("paimon.fieldType"),
      width: "220px",
      minWidth: 150,
      maxWidth: 400,
      sortValue: (field) => field.dataType,
      render: (field) => <StorageTypeTag value={field.dataType} layer="logical" />,
    },
    {
      key: "role",
      label: t("paimon.fieldRole"),
      width: "128px",
      minWidth: 96,
      maxWidth: 200,
      sortValue: (field) => field.primaryKey ? 0 : field.partitionKey ? 1 : 2,
      // The key ordinal says which position a primary key holds, which the
      // role name alone cannot: two columns both reading "Primary key" leave
      // the composite key's order unstated.
      render: (field) => field.primaryKey
        ? (
          <Tag tone="accent">
            {t("paimon.keyOrdinal", {
              ordinal: formats.number(overview.primaryKeys.indexOf(field.name) + 1),
            })}
          </Tag>
        )
        : field.partitionKey
          ? <Tag tone="neutral">{t("paimon.partitionKey")}</Tag>
          : <span className="muted">{t("paimon.fieldRoleData")}</span>,
    },
    {
      key: "nullability",
      label: t("paimon.fieldNullability"),
      width: "110px",
      minWidth: 88,
      maxWidth: 160,
      sortValue: (field) => field.nullable ? 1 : 0,
      render: (field) => field.nullable
        ? t("paimon.nullable")
        : t("paimon.notNullable"),
    },
    {
      key: "description",
      label: t("paimon.fieldDescription"),
      width: "220px",
      minWidth: 140,
      maxWidth: 480,
      grow: 1,
      sortValue: (field) => field.description ?? "",
      render: (field) => field.description
        ? <span title={field.description}>{field.description}</span>
        : <span className="muted">{t("inspector.notReported")}</span>,
    },
  ];
  return (
    <div className="native-detail-page paimon-schema-page">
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
        <VirtualTable
          ariaLabel={t("paimon.schemaAriaLabel")}
          columns={columns}
          rows={overview.fields}
          rowKey={(field) => field.id}
          emptyLabel={t("paimon.noFields")}
          height={TABLE_HEIGHT.schema}
        />
      </Panel>

      <RawJsonPanel
        title={t("paimon.schemaFile")}
        subtitle={t("paimon.schemaFileSubtitle")}
        ariaLabel={t("paimon.schemaJsonLabel")}
        json={retainedJson ? retainedJson.text ?? undefined : overview.schemaJson}
        retained={retainedJson}
        unavailable={t("paimon.schemaJsonUnavailable")}
      />
    </div>
  );
}

export interface RetainedJsonPresentation {
  text: string | null;
  preview: string | null;
  pending: boolean;
  error: string | null;
  totalBytes: number;
  loadedBytes: number;
  onRetry?(): void;
}
