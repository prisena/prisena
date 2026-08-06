import { useI18n, type MessageKey } from "../../i18n";
import { Panel } from "../Panel";
import { Pager } from "../Pager";
import { SectionTitle } from "../InspectorViews";
import { DefinitionRows } from "../primitives/DefinitionRows";
import { DrillLink } from "../primitives/DrillLink";
import { Tag } from "../primitives/Tag";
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
}: {
  overview: PaimonTableOverview;
}) {
  const { formats, t } = useI18n();
  return (
    <div className="overview-panel">
      <div className="kpi-strip">
        <Kpi
          label={t("paimon.snapshot")}
          value={overview.snapshotId === undefined
            ? t("paimon.noSnapshot")
            : `#${formats.number(overview.snapshotId)}`}
          detail={t("paimon.branchDetail", { branch: overview.branch })}
        />
        <Kpi
          label={t("paimon.records")}
          value={overview.totalRecordCount === undefined
            ? "—"
            : formats.compact(overview.totalRecordCount)}
          detail={t("paimon.recordsDetail")}
        />
        <Kpi
          label={t("paimon.dataFiles")}
          value={formats.number(overview.dataFileCount)}
          detail={t("paimon.dataFilesDetail", {
            manifests: formats.number(overview.manifestCount),
          })}
        />
        <Kpi
          label={t("paimon.declaredBytes")}
          value={formats.bytes(overview.fileSize)}
          detail={t("paimon.declaredBytesDetail")}
        />
      </div>

      <div className="overview-details">
        <section>
          <SectionTitle
            title={t("paimon.binding")}
            subtitle={t("paimon.bindingSubtitle")}
          />
          <DefinitionRows
            rows={[
              [t("paimon.revision"), <code>{overview.sourceRevision}</code>],
              [t("paimon.branch"), overview.branch],
              [t("paimon.schemaId"), formats.number(overview.schemaId)],
              [t("paimon.commitKind"), overview.commitKind ?? "—"],
              [t("paimon.commitUser"), overview.commitUser ?? "—"],
              [t("paimon.committedAt"), overview.modifiedAt || "—"],
            ]}
          />
        </section>

        <section>
          <SectionTitle
            title={t("paimon.tableShape")}
            subtitle={t("paimon.tableShapeSubtitle")}
          />
          <DefinitionRows
            rows={[
              [
                t("paimon.primaryKeys"),
                overview.primaryKeys.length
                  ? overview.primaryKeys.join(", ")
                  : t("paimon.appendOnly"),
              ],
              [
                t("paimon.partitionKeys"),
                overview.partitionKeys.length
                  ? overview.partitionKeys.join(", ")
                  : t("paimon.unpartitioned"),
              ],
              [t("paimon.fields"), formats.number(overview.fields.length)],
              [
                t("paimon.indexFiles"),
                formats.number(overview.indexFileCount),
              ],
            ]}
          />
        </section>

        <section>
          <SectionTitle
            title={t("paimon.walk")}
            subtitle={t("paimon.walkSubtitle")}
          />
          <DefinitionRows
            rows={[
              [
                t("paimon.validatedEntries"),
                formats.number(overview.containment.validatedEntries),
              ],
              [
                t("paimon.validatedBytes"),
                formats.bytes(overview.containment.validatedBytes),
              ],
              [t("paimon.queryState"), <QueryStateTag overview={overview} />],
            ]}
          />
        </section>
      </div>

      <ContainmentNotice containment={overview.containment} />

      {overview.options.length > 0 && (
        <Panel title={t("paimon.options")} subtitle={t("paimon.optionsSubtitle")}>
          <DefinitionRows
            rows={overview.options.map((option) => [
              option.key,
              <code>{option.value}</code>,
            ])}
          />
        </Panel>
      )}
    </div>
  );
}

function QueryStateTag({ overview }: { overview: PaimonTableOverview }) {
  const { t } = useI18n();
  if (overview.query.status === "enabled") {
    return <Tag tone="positive">{t("paimon.queryEnabled")}</Tag>;
  }
  return <Tag tone="warning">{t("paimon.queryDisabled")}</Tag>;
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
  const { t } = useI18n();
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
    <Panel
      title={t("paimon.snapshotTitle")}
      subtitle={t("paimon.snapshotSubtitle", { id: overview.snapshotId })}
      surface="metadata"
    >
      {overview.snapshotJson
        ? (
          <pre className="raw-evidence" aria-label={t("paimon.snapshotJsonLabel")}>
            {overview.snapshotJson}
          </pre>
        )
        : <p className="muted">{t("paimon.snapshotJsonUnavailable")}</p>}
    </Panel>
  );
}

export function PaimonSchemaTable({
  overview,
  height = TABLE_HEIGHT.schema,
  scrollTop,
  onScrollTopChange,
}: {
  overview: PaimonTableOverview;
  height?: ViewportHeight;
  scrollTop?: number;
  onScrollTopChange?(scrollTop: number): void;
}) {
  const { formats, t } = useI18n();
  const columns: VirtualColumn<PaimonTableOverview["fields"][number]>[] = [
    { key: "id", label: t("paimon.fieldId"), width: "80px", minWidth: 64, maxWidth: 120, align: "end", sortValue: (row) => row.id, accessibilityLabel: t("paimon.fieldId"), render: (row) => <code>{row.id}</code> },
    { key: "name", label: t("paimon.fieldName"), width: "220px", minWidth: 140, maxWidth: 420, grow: 1, sortValue: (row) => row.name, accessibilityLabel: t("paimon.fieldName"), render: (row) => row.name },
    { key: "type", label: t("paimon.fieldType"), width: "220px", minWidth: 140, maxWidth: 420, sortValue: (row) => row.dataType, accessibilityLabel: t("paimon.fieldType"), render: (row) => <code>{row.dataType}</code> },
    { key: "role", label: t("paimon.fieldRole"), width: "160px", minWidth: 120, maxWidth: 240, sortValue: (row) => `${row.primaryKey ? 0 : 1}${row.partitionKey ? 0 : 1}`, accessibilityLabel: t("paimon.fieldRole"), render: (row) => (
      <span className="tag-row">
        {row.primaryKey && <Tag tone="accent">{t("paimon.primaryKey")}</Tag>}
        {row.partitionKey && <Tag tone="neutral">{t("paimon.partitionKey")}</Tag>}
        {!row.primaryKey && !row.partitionKey && <span className="muted">—</span>}
      </span>
    ) },
  ];
  return (
    <Panel
      title={t("paimon.schemaTitle")}
      subtitle={t("paimon.schemaSubtitle", {
        id: formats.number(overview.schemaId),
      })}
      flush
      surface="metadata"
    >
      <VirtualTable
        ariaLabel={t("paimon.schemaAriaLabel")}
        columns={columns}
        rows={overview.fields}
        rowKey={(row) => row.id}
        height={height}
        scrollTop={scrollTop}
        onScrollTopChange={onScrollTopChange}
      />
    </Panel>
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
    <div className="overview-details">
      <section>
        <SectionTitle
          title={t("paimon.dataFileTitle")}
          subtitle={t("paimon.dataFileSubtitle")}
        />
        <DefinitionRows
          rows={[
            [t("paimon.entryFile"), <code>{entry.fileName}</code>],
            [t("paimon.entryFormat"), <code>{entry.fileFormat}</code>],
            [t("paimon.entrySize"), formats.bytes(entry.fileSize)],
            [t("paimon.entryRows"), formats.number(entry.rowCount)],
            [
              t("paimon.entryDeletes"),
              entry.deleteRowCount === undefined
                ? "—"
                : formats.number(entry.deleteRowCount),
            ],
            [
              t("paimon.entrySequence"),
              `${formats.number(entry.minSequenceNumber)} – ${formats.number(entry.maxSequenceNumber)}`,
            ],
            [t("paimon.entryLevel"), formats.number(entry.level)],
            [t("paimon.entryBucket"), `${formats.number(entry.bucket)} / ${formats.number(entry.totalBuckets)}`],
            [t("paimon.entrySchemaId"), formats.number(entry.schemaId)],
            [t("paimon.entryCreated"), entry.creationTime ?? "—"],
          ]}
        />
      </section>

      <section>
        <SectionTitle
          title={t("paimon.dataFileKeys")}
          subtitle={t("paimon.dataFileKeysSubtitle")}
        />
        <DefinitionRows
          rows={[
            [
              t("paimon.partitionBinaryRow"),
              entry.partitionBytes === 0
                ? t("paimon.unpartitioned")
                : <code>{entry.partitionBinaryRow}</code>,
            ],
            [
              t("paimon.minKeyBytes"),
              entry.minKeyBytes === undefined
                ? "—"
                : formats.number(entry.minKeyBytes),
            ],
            [
              t("paimon.maxKeyBytes"),
              entry.maxKeyBytes === undefined
                ? "—"
                : formats.number(entry.maxKeyBytes),
            ],
            [
              t("paimon.embeddedIndex"),
              entry.embeddedIndexBytes === undefined
                ? t("paimon.notPresent")
                : formats.bytes(entry.embeddedIndexBytes),
            ],
            [t("paimon.externalPath"), entry.externalPath ?? t("paimon.notPresent")],
          ]}
        />
      </section>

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
          : t("paimon.drillInNotImplemented")}
      </Tag>
      <p>{entry.drillIn.reason}</p>
    </div>
  );
}

function Kpi({
  label,
  value,
  detail,
}: {
  label: string;
  value: string;
  detail: string;
}) {
  return (
    <div className="kpi">
      <span>{label}</span>
      <strong>{value}</strong>
      <small title={detail}>{detail}</small>
    </div>
  );
}

function range(min: number | undefined, max: number | undefined) {
  if (min === undefined && max === undefined) return "—";
  if (min === max) return `${min}`;
  return `${min ?? "?"} – ${max ?? "?"}`;
}
