import type { ReactNode } from "react";
import { useI18n } from "../../i18n";
import { BUILD_QUERY } from "../../buildSelection";
import { AccountAction } from "../primitives/AccountAction";
import { AccountCard, useAccountCardOwnsPage } from "../primitives/AccountCard";
import {
  AccountBoundary,
  AccountGridPage,
  AccountSubjectBar,
} from "../primitives/AccountGridPage";
import type {
  AccountClaim,
  AccountCoverage,
} from "../primitives/accountEvidence";
import { Spinner } from "../primitives/Spinner";
import { AccountFacts } from "../primitives/StructureLedger";
import { TargetHeader } from "../primitives/TargetHeader";
import type {
  EvidenceRow,
  EvidenceValue,
} from "../primitives/structureEvidence";
import { Tag } from "../primitives/Tag";
import { StorageTypeTag } from "../primitives/StorageSemantics";
import { VirtualTable, type VirtualColumn } from "../table/VirtualTable";
import { evidenceColumns } from "../table/columns";
import {
  AccountCollection,
  GRID_CELL_ROWS,
  accountRowHeight,
} from "../table/AccountCollection";
import type {
  ContainmentReport,
  PaimonCurrentRevisionRoot,
  PaimonField,
  PaimonOption,
  PaimonTableOverview,
} from "../../types";
import { ReadonlyJsonCodeViewer } from "../code/ReadonlyJsonCodeViewer";
import { projectPaimonRevisionDirectory } from "./PaimonCurrentRevisionViews";

/**
 * The Paimon table's own pages under the Account Grid (ADR-0075).
 *
 * Paimon is the format with the most ways for evidence to be incomplete, which
 * is exactly why the card header carries the state rather than a paragraph
 * beside it: a refused containment walk, a bound the walk stopped at, a
 * snapshot the table has never written, and a retained text window still
 * opening are four different readings that a single "unavailable" would
 * collapse into one.
 *
 * The Overview keeps ADR-0073's landing clause: its two directory cards route
 * rather than report, so they carry coverage — how many accounts there are to
 * reach — and no provenance chip, which stays on the evidence pages those
 * destinations open.
 */

export type PaimonOverviewRevisionDestination =
  | "currentRevision"
  | "snapshot"
  | "schema"
  | "manifests"
  | "dataFiles"
  | "layout"
  | "changelog"
  | "indexes";

type Translate = ReturnType<typeof useI18n>["t"];
type Formats = ReturnType<typeof useI18n>["formats"];

/**
 * What the bound Table declares, as the wholes its listings are parts of.
 *
 * See `parquetFileClaims` for why a listing states these at all. `activeFiles`
 * and `manifests` are parameters rather than reads of `overview` because the
 * Overview page prefers the Current Revision's own totals when that walk has
 * landed; a listing has no such walk and passes the Table's declared counts,
 * which is the same fallback the Overview already applies.
 */
/**
 * A Revision section's own total when its walk landed, and the Table's declared
 * count until then.
 *
 * The two disagree legitimately: the Table header states what the writer
 * declared, the Revision states what the walk found, and a walk that has not
 * run yet has nothing to state. Preferring the walk is what makes a listing's
 * denominator match the rows under it.
 */
export function revisionTotal(
  root: PaimonCurrentRevisionRoot | null | undefined,
  section: "activeFiles" | "manifestLedger",
  declared: number,
): number {
  const found = root?.sections[section];
  return found?.status === "available" ? found.total : declared;
}

export function paimonTableClaims({
  overview,
  activeFiles,
  manifests,
  formats,
  t,
  destination = () => undefined,
}: {
  overview: PaimonTableOverview;
  activeFiles: number;
  manifests: number;
  formats: Formats;
  t: Translate;
  destination?(value: PaimonOverviewRevisionDestination): (() => void) | undefined;
}): AccountClaim[] {
  return [
    {
      id: "records",
      icon: "results",
      tone: "data",
      label: t("paimon.physicalRecords"),
      value: overview.totalRecordCount === undefined
        ? t("inspector.notReported")
        : formats.compact(overview.totalRecordCount),
      of: overview.totalRecordCount === undefined
        ? t("paimon.recordsUndeclared")
        : t("paimon.recordsDetail", {
            count: formats.number(overview.totalRecordCount),
          }),
    },
    {
      id: "snapshot",
      icon: "snapshot",
      tone: "snapshot",
      label: t("paimon.snapshot"),
      value: overview.snapshotId === undefined
        ? t("paimon.noSnapshot")
        : `#${formats.number(overview.snapshotId)}`,
      of: t("paimon.snapshotClaimDetail", {
        branch: overview.branch,
        schema: formats.number(overview.schemaId),
      }),
      action: overview.snapshotId === undefined
        ? undefined
        : destination("snapshot") && {
            label: t("paimon.openSnapshot", {
              id: formats.number(overview.snapshotId),
            }),
            onActivate: destination("snapshot")!,
          },
    },
    {
      id: "data-files",
      icon: "dataFile",
      tone: "data-file",
      label: t("paimon.activeFiles"),
      value: formats.compact(activeFiles),
      of: t("paimon.activeFilesDetail", { count: formats.number(activeFiles) }),
      action: destination("dataFiles") && {
        label: t("paimon.openAccountSection", {
          section: t("paimon.dataFileMembershipTitle"),
        }),
        onActivate: destination("dataFiles")!,
      },
    },
    {
      id: "manifests",
      icon: "manifest",
      tone: "manifest",
      label: t("paimon.manifestOccurrencesTitle"),
      value: formats.compact(manifests),
      of: t("paimon.manifestsDetail", { count: formats.number(manifests) }),
      action: destination("manifests") && {
        label: t("paimon.openAccountSection", {
          section: t("paimon.manifestOccurrencesTitle"),
        }),
        onActivate: destination("manifests")!,
      },
    },
  ];
}

/**
 * Which snapshot this Session is bound to, and whether the table can be read at
 * all. Containment status closes the page as the Open Attempt's boundary
 * account rather than sitting between the cards, because it is a property of
 * the walk that produced every reading above it — not a section of its own.
 */
export function PaimonOverviewPanel({
  overview,
  currentRevision,
  picture,
  rootPending = false,
  rootError = null,
  onOpenRevisionDestination,
  canOpenRevisionDestination,
}: {
  overview: PaimonTableOverview;
  currentRevision?: PaimonCurrentRevisionRoot | null;
  /**
   * The table's own picture, stated first because the rest of the page reads
   * against it (ADR-0087). Composed by the Route host, which owns the Session's
   * accounts and the Tab's hover; this page only places it.
   */
  picture?: ReactNode;
  /** The Bound Revision root read is in flight. */
  rootPending?: boolean;
  /** The Bound Revision root read failed, with the reason it gave. */
  rootError?: string | null;
  /** One seam for the parent and its exact canonical direct children. */
  onOpenRevisionDestination?(destination: PaimonOverviewRevisionDestination): void;
  /** Fine-grained builds can retain a reading without offering its Route. */
  canOpenRevisionDestination?(destination: PaimonOverviewRevisionDestination): boolean;
}) {
  const { formats, t } = useI18n();
  const root = currentRevision ?? null;
  const activeFiles = revisionTotal(root, "activeFiles", overview.dataFileCount);
  const manifests = revisionTotal(root, "manifestLedger", overview.manifestCount);
  const destination = (value: PaimonOverviewRevisionDestination) => (
    onOpenRevisionDestination && (canOpenRevisionDestination?.(value) ?? true)
      ? () => onOpenRevisionDestination(value)
      : undefined
  );
  // The directory rows are the same typed destinations the Bound Revision page
  // states, projected once so the two pages cannot drift into naming the same
  // account two ways.
  const directory = root
    ? projectPaimonRevisionDirectory(
        root,
        {
          revisionRoots: undefined,
          manifestLedger: destination("manifests"),
          activeFiles: destination("dataFiles"),
          layout: destination("layout"),
          changelog: destination("changelog"),
          indexes: destination("indexes"),
          deletionVectors: undefined,
          providerInventory: undefined,
        },
        { onOpenSnapshot: destination("snapshot"), onOpenSchema: destination("schema") },
        t,
        formats,
      )
    : null;

  const claims = paimonTableClaims({ overview, activeFiles, manifests, formats, t, destination });

  const binding = boundRevisionRows(overview, t);
  const shape = tableShapeRows(overview, t);
  const openRevision = destination("currentRevision");

  return (
    <AccountGridPage
      className="paimon-overview-page"
      identity={(
        <TargetHeader
          overview={overview}
          // A walk that refused an artifact did not finish reading the table,
          // so this header must not claim its metadata is ready. The rejected
          // paths themselves stay in the boundary account below.
          status={overview.containment.status === "clean"
            ? undefined
            : { tone: "warning", label: t("paimon.metadataIncomplete") }}
        />
      )}
      claims={claims}
      boundary={(
        <AccountBoundary
          scope={t("account.scopeOpenAttempt")}
          reads={walkReads(overview.containment, t)}
          warnings={[
            ...containmentWarnings(overview.containment, t, formats),
            ...overview.warnings,
          ]}
          // A refused or bounded walk is why the page's accounts are partial,
          // so it opens with the page rather than waiting to be asked.
          warningsOpen={overview.containment.status !== "clean"}
        />
      )}
    >
      {picture}

      <AccountCard
        id="paimon-bound-revision"
        icon="snapshot"
        tone="snapshot"
        title={t("paimon.boundRevisionTitle")}
        bodyKind="facts"
        question={t("paimon.boundRevisionSubtitle")}
        coverage={{ kind: "complete", retained: binding.length }}
        provenance="decoderNative"
        drill={openRevision && {
          label: t("paimon.openCurrentRevision"),
          onActivate: openRevision,
        }}
      >
        <AccountFacts label={t("paimon.boundRevisionTitle")} rows={binding} />
      </AccountCard>

      {/* Landing cards. ADR-0073 keeps section provenance on the evidence page
        * each destination opens, so these two state how many accounts there are
        * to reach and claim nothing about who established them. */}
      <AccountCard
        id="paimon-metadata-lineage"
        icon="snapshot"
        tone="snapshot"
        title={t("paimon.metadataLineageTitle")}
        bodyKind="facts"
        question={t("paimon.metadataLineageSubtitle")}
        coverage={directoryCoverage(directory?.metadataLineage.length, rootPending, rootError, t)}
      >
        {directory
          ? (
              <AccountFacts
                label={t("paimon.metadataLineageTitle")}
                rows={directory.metadataLineage}
              />
            )
          : undefined}
      </AccountCard>

      <AccountCard
        id="paimon-current-state"
        icon="dataFile"
        tone="data"
        title={t("paimon.currentStateTitle")}
        bodyKind="facts"
        question={t("paimon.currentStateSubtitle")}
        coverage={directoryCoverage(directory?.currentState.length, rootPending, rootError, t)}
      >
        {directory
          ? (
              <AccountFacts
                label={t("paimon.currentStateTitle")}
                rows={directory.currentState}
              />
            )
          : undefined}
      </AccountCard>

      <AccountCard
        id="paimon-table-shape"
        icon="schema"
        tone="schema"
        title={t("paimon.tableShape")}
        bodyKind="facts"
        question={t("paimon.tableShapeSubtitle")}
        coverage={{ kind: "complete", retained: shape.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("paimon.tableShape")} rows={shape} />
      </AccountCard>

      {/* Options are reproduced exactly as the bound schema wrote them, which
        * is a source reading rather than a decoded one.
        *
        * Their arity is the schema's too, and that is what makes this the
        * page's deepest account rather than a fifth peer. The four accounts
        * above state a fixed set of terms this build chose to derive; this one
        * states however many pairs the table happened to set, under keys
        * Prisena has never heard of. ADR-0076 calls that a listing behind the
        * conclusions rather than another conclusion, and gives a listing the
        * whole row structurally — so the row comes from the declared kind and
        * not from a per-call-site `wide`, which would claim this account IS
        * the page when it has four peers.
        *
        * A table that set none has no such account to give; calling that
        * unavailable would report a silent source. */}
      <AccountCard
        id="paimon-table-options"
        icon="paimon"
        tone="file"
        title={t("paimon.options")}
        bodyKind="collection"
        question={t("paimon.optionsSubtitle")}
        coverage={overview.options.length > 0
          ? { kind: "complete", retained: overview.options.length }
          : { kind: "notApplicable", reason: t("paimon.optionsNotDeclared") }}
        provenance="sourceArtifact"
      >
        {overview.options.length > 0
          ? <PaimonTableOptionTable options={overview.options} />
          : undefined}
      </AccountCard>
    </AccountGridPage>
  );
}

/**
 * Every option key and value the bound schema wrote.
 *
 * A declared table rather than the ledger this used to be, because the row this
 * account now takes is wider than a ledger can spend. `.structure-ledger` is
 * `table-layout: fixed` with no column widths of its own, so across a full row
 * it splits fifty-fifty and leaves each key most of a screen from its value —
 * the horizontal form of the drift the grid already refuses to let a facts card
 * grow into. Declared columns put the value beside its key at any pane width.
 *
 * What that costs is stated rather than hidden: a ledger value wraps, and a
 * table cell clips to one line and offers the rest on hover. Prisena's own rule
 * is that an identifier wraps rather than truncates, and this is the one place
 * that rule is spent — for the width the account needs, and against values the
 * decoder has already bounded at 512 characters. `maxWidth` is set past the
 * 640px cap a column takes by default, so the value column grows with the card
 * instead of stranding a dead edge on a wide pane, and it is the last thing
 * that gives up room.
 *
 * `AccountCollection` rather than a bare `VirtualTable` so the deepest-account
 * height comes from the one place that owns it (ADR-0079). The decoder hands
 * over every option at once, so the window IS the sequence: no offset action,
 * and so no Pager — a stepper whose only destination is where the reader
 * already stands.
 */
function PaimonTableOptionTable({ options }: { options: readonly PaimonOption[] }) {
  const { t } = useI18n();
  const columns: VirtualColumn<PaimonOption>[] = [
    {
      key: "key",
      label: t("paimon.optionKey"),
      width: 320,
      minWidth: 160,
      maxWidth: 560,
      sortValue: (option) => option.key,
      render: (option) => <span title={option.key}>{option.key}</span>,
    },
    {
      key: "value",
      label: t("paimon.optionValue"),
      width: 360,
      minWidth: 180,
      maxWidth: 2400,
      grow: 1,
      sortValue: (option) => option.value,
      render: (option) => <code title={option.value}>{option.value}</code>,
    },
  ];
  return (
    <AccountCollection
      ariaLabel={t("paimon.optionsAriaLabel")}
      page={{
        offset: 0,
        limit: options.length,
        total: options.length,
        items: [...options],
      }}
      columns={columns}
      rowKey={(option) => option.key}
      emptyLabel={t("paimon.noOptions")}
    />
  );
}

/**
 * How much of the Bound Revision directory there is to reach.
 *
 * An absent directory is not one state. `pending` is admissible only while the
 * root read is genuinely in flight — the destinations exist and the page is
 * still resolving how many items sit behind each one. A read that failed is
 * `unavailable` and says why, because a card that reads "reading…" forever
 * tells a reader to keep waiting for something that already stopped.
 */
function directoryCoverage(
  count: number | undefined,
  pending: boolean,
  error: string | null,
  t: Translate,
): AccountCoverage {
  if (count !== undefined) return { kind: "complete", retained: count };
  if (error) return { kind: "unavailable", reason: error };
  if (pending) return { kind: "pending" };
  // Nothing in flight and nothing failed: this Route never asked for the root.
  return { kind: "notRetained", reason: t("paimon.revisionDirectoryNotRead") };
}

/**
 * What the validated walk actually read. This is the Open Attempt's own
 * account, so it closes the page rather than sitting in the grid — and its
 * numbers declare no whole, because validated bytes count the metadata the walk
 * decoded while the table's declared size is a different total.
 */
function walkReads(containment: ContainmentReport, t: Translate): EvidenceRow[] {
  return [
    {
      term: t("paimon.validatedEntries"),
      rank: "lead",
      value: { kind: "count", value: containment.validatedEntries },
    },
    {
      term: t("paimon.validatedBytes"),
      value: { kind: "bytes", value: containment.validatedBytes },
    },
  ];
}

/**
 * What the validated walk refused to follow, with each path exactly as the
 * table wrote it. Paraphrasing a rejected path would hide the evidence the
 * reader came for, so the path leads its own line.
 */
function containmentWarnings(
  containment: ContainmentReport,
  t: Translate,
  formats: Formats,
): string[] {
  if (containment.status === "clean") return [];
  return [
    containment.status === "rejected"
      ? t("paimon.containmentRejectedSubtitle")
      : t("paimon.containmentBoundedSubtitle", {
          entries: formats.number(containment.validatedEntries),
        }),
    ...containment.rejections.map((rejection) => t("paimon.containmentRejectionLine", {
      path: rejection.rejectedPath,
      detail: t("paimon.containmentRejectionDetail", {
        scope: rejection.scope,
        origin: rejection.origin,
        reason: rejection.reason,
      }),
    })),
    ...(containment.truncatedRejections ? [t("paimon.containmentTruncated")] : []),
  ];
}

function boundRevisionRows(
  overview: PaimonTableOverview,
  t: Translate,
): EvidenceRow[] {
  return [
    {
      term: t("paimon.revision"),
      rank: "lead",
      value: { kind: "code", value: overview.sourceRevision },
    },
    { term: t("paimon.branch"), value: { kind: "code", value: overview.branch } },
    {
      term: t("paimon.snapshotId"),
      value: overview.snapshotId === undefined
        ? { kind: "missing", label: t("paimon.noSnapshot") }
        : { kind: "count", value: overview.snapshotId },
    },
    { term: t("paimon.schemaId"), value: { kind: "count", value: overview.schemaId } },
    {
      term: t("paimon.declaredBytes"),
      value: { kind: "bytes", value: overview.fileSize },
    },
    {
      // Native table-provider eligibility is decided at Open. The public
      // Query feature is a separate application build choice.
      term: t("paimon.queryState"),
      rank: "trace",
      value: {
        kind: "status",
        label: overview.query.status === "enabled"
          ? t("paimon.queryEnabled")
          : t("paimon.queryDisabled"),
        tone: overview.query.status === "enabled" ? "positive" : "warning",
      },
    },
    ...(!BUILD_QUERY ? [{
      term: t("query.publicBuildState"),
      rank: "trace" as const,
      value: {
        kind: "status" as const,
        label: t("query.publicBuildOmitted"),
        tone: "warning" as const,
      },
    }] : []),
  ];
}

function tableShapeRows(
  overview: PaimonTableOverview,
  t: Translate,
): EvidenceRow[] {
  return [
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
  ];
}

/**
 * The snapshot the Session is bound to, as the snapshot file itself records it.
 *
 * The three facts cards are decoder readings of that file; the raw card holds
 * the file's own text, which is why it is the only one on the page that claims
 * `sourceArtifact` provenance.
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
      <AccountGridPage
        className="paimon-snapshot-page"
        identity={(
          <AccountSubjectBar
            icon="snapshot"
            tone="snapshot"
            kind={t("paimon.snapshot")}
            name={t("paimon.noSnapshot")}
            address={t("paimon.branchDetail", { branch: overview.branch })}
          />
        )}
      >
        {/* A table that has never committed is not a read that failed: there is
          * no snapshot for the account to be about. */}
        <AccountCard
          id="paimon-snapshot-absent"
          wide
          icon="snapshot"
          tone="snapshot"
          title={t("paimon.snapshotTitle")}
          bodyKind="none"
          coverage={{ kind: "notApplicable", reason: t("paimon.noSnapshotDetail") }}
          provenance="decoderNative"
        />
      </AccountGridPage>
    );
  }

  const identity = snapshotIdentityRows(overview, t);
  const commit = snapshotCommitRows(overview, t);
  const records = snapshotRecordRows(overview, t);

  return (
    <AccountGridPage
      className="paimon-snapshot-page"
      identity={(
        <AccountSubjectBar
          icon="snapshot"
          tone="snapshot"
          kind={t("paimon.snapshot")}
          name={t("paimon.snapshotName", { id: formats.number(overview.snapshotId) })}
          address={t("paimon.branchDetail", { branch: overview.branch })}
        />
      )}
    >
      <AccountCard
        id="paimon-snapshot-identity"
        icon="snapshot"
        tone="snapshot"
        title={t("paimon.snapshotIdentity")}
        bodyKind="facts"
        question={t("paimon.snapshotIdentitySubtitle")}
        coverage={{ kind: "complete", retained: identity.length }}
        provenance="decoderNative"
      >
        <AccountFacts
          label={t("paimon.snapshotDeclaresLabel", {
            id: formats.number(overview.snapshotId),
          })}
          rows={identity}
        />
      </AccountCard>

      <AccountCard
        id="paimon-snapshot-commit"
        icon="evidence"
        tone="file"
        title={t("paimon.snapshotCommit")}
        bodyKind="facts"
        question={t("paimon.snapshotCommitSubtitle")}
        coverage={{ kind: "complete", retained: commit.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("paimon.snapshotCommit")} rows={commit} />
      </AccountCard>

      <AccountCard
        id="paimon-snapshot-records"
        icon="results"
        tone="data"
        title={t("paimon.snapshotRecords")}
        bodyKind="facts"
        question={t("paimon.snapshotRecordsSubtitle")}
        coverage={{ kind: "complete", retained: records.length }}
        provenance="decoderNative"
      >
        <AccountFacts label={t("paimon.snapshotRecords")} rows={records} />
      </AccountCard>

      <PaimonRetainedJsonCard
        id="paimon-snapshot-file"
        title={t("paimon.snapshotFile")}
        question={t("paimon.snapshotFileSubtitle")}
        ariaLabel={t("paimon.snapshotJsonLabel")}
        json={retainedJson ? retainedJson.text ?? undefined : overview.snapshotJson}
        retained={retainedJson}
        unavailable={t("paimon.snapshotJsonUnavailable")}
      />
    </AccountGridPage>
  );
}

function snapshotIdentityRows(
  overview: PaimonTableOverview,
  t: Translate,
): EvidenceRow[] {
  const absent: EvidenceValue = { kind: "missing", label: t("inspector.notReported") };
  return [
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
  ];
}

function snapshotCommitRows(
  overview: PaimonTableOverview,
  t: Translate,
): EvidenceRow[] {
  const absent: EvidenceValue = { kind: "missing", label: t("inspector.notReported") };
  return [
    {
      term: t("paimon.commitKind"),
      rank: "lead",
      value: overview.commitKind ? { kind: "chips", values: [overview.commitKind] } : absent,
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
  ];
}

/**
 * Delta and changelog are shares of the total, and declaring `of` is what lets
 * the ledger mark them against it. The total names itself as its own whole so
 * it reads as the scale rather than as a share of something unstated.
 */
function snapshotRecordRows(
  overview: PaimonTableOverview,
  t: Translate,
): EvidenceRow[] {
  const absent: EvidenceValue = { kind: "missing", label: t("inspector.notReported") };
  const total = overview.totalRecordCount;
  const record = (term: string, value: number | undefined, rank?: "lead"): EvidenceRow => ({
    term,
    rank,
    value: value === undefined ? absent : { kind: "count", value, of: total },
  });
  return [
    record(t("paimon.totalRecords"), overview.totalRecordCount, "lead"),
    record(t("paimon.deltaRecords"), overview.deltaRecordCount),
    record(t("paimon.changelogRecords"), overview.changelogRecordCount),
  ];
}

/**
 * One bounded retained window of a metadata file's own text.
 *
 * The read states the old panel spelled as a spinner, an error paragraph and a
 * bounded-window tag are all coverage: a preview already in hand is a byte
 * sample of a larger file, a full text with no declared total is complete, a
 * window still opening is `pending`, and a refused projection is `unavailable`
 * carrying the reason the projection gave. The retry stays a control, so it
 * sits in the card's actions rather than inside the evidence.
 */
function PaimonRetainedJsonCard({
  id,
  title,
  question,
  ariaLabel,
  json,
  unavailable,
  retained,
}: {
  id: string;
  title: string;
  question: string;
  ariaLabel: string;
  json: string | undefined;
  unavailable: string;
  retained?: RetainedJsonPresentation;
}) {
  const { t } = useI18n();
  const preview = json ? null : retained?.preview ?? null;
  const coverage = retainedJsonCoverage(json, preview, retained, unavailable);
  const body = json ?? preview;
  const retry = !retained?.pending && retained?.onRetry
    ? (
        <AccountAction
          kind="retry"
          label={t("paimon.retryRetainedProjection")}
          onInvoke={retained.onRetry}
        />
      )
    : null;
  // The coverage chip already carries the reason in words; the live region only
  // keeps the state announced for a reader who is not looking at the header
  // when it changes.
  const state = retained?.pending
    ? (
        <span className="loading-label" role="status" aria-busy="true">
          <Spinner /> {t("paimon.retainedJsonLoading")}
        </span>
      )
    : retained?.error
      ? <span className="visually-hidden" role="alert">{retained.error}</span>
      : null;

  return (
    <AccountCard
      id={id}
      className="is-wide"
      icon="evidence"
      tone="file"
      title={title}
      bodyKind="raw"
      question={question}
      coverage={coverage}
      provenance="sourceArtifact"
      actions={state || retry
        ? <>{state}{retry}</>
        : undefined}
    >
      {body
        ? (
            <ReadonlyJsonCodeViewer
              value={body}
              ariaLabel={ariaLabel}
              compact={body === preview}
            />
          )
        : undefined}
    </AccountCard>
  );
}

function retainedJsonCoverage(
  json: string | undefined,
  preview: string | null,
  retained: RetainedJsonPresentation | undefined,
  unavailable: string,
): AccountCoverage {
  if (json) {
    return retained && retained.totalBytes > 0
      ? {
          kind: "sample",
          sampledBytes: retained.loadedBytes,
          totalBytes: retained.totalBytes,
          truncated: retained.loadedBytes < retained.totalBytes,
        }
      : { kind: "complete", retained: 1 };
  }
  // A preview is evidence the account already holds, so the card reports the
  // sample it has rather than the read still running behind it.
  if (preview) {
    return {
      kind: "sample",
      sampledBytes: utf8Bytes(preview),
      totalBytes: Math.max(retained?.totalBytes ?? 0, utf8Bytes(preview)),
      truncated: true,
    };
  }
  if (retained?.pending) return { kind: "pending" };
  return { kind: "unavailable", reason: retained?.error ?? unavailable };
}

function utf8Bytes(value: string): number {
  return new TextEncoder().encode(value).byteLength;
}

/**
 * The bound schema's columns, in the same table the Parquet and ORC schema
 * pages use, plus the schema file's own text beneath it.
 */
export function PaimonSchemaTable({
  overview,
  retainedJson,
}: {
  overview: PaimonTableOverview;
  retainedJson?: RetainedJsonPresentation;
}) {
  const { formats, t } = useI18n();
  return (
    <AccountGridPage
      className="paimon-schema-page"
      identity={(
        <AccountSubjectBar
          icon="schema"
          tone="schema"
          kind={t("paimon.schemaTitle")}
          name={t("paimon.schemaName", { id: formats.number(overview.schemaId) })}
          address={t("paimon.fieldCount", {
            count: formats.number(overview.fields.length),
          })}
          tags={overview.primaryKeys.length > 0 && (
            <Tag tone="accent">
              {t("paimon.primaryKeyCount", {
                count: formats.number(overview.primaryKeys.length),
              })}
            </Tag>
          )}
        />
      )}
      claims={paimonTableClaims({
        overview,
        activeFiles: overview.dataFileCount,
        manifests: overview.manifestCount,
        formats,
        t,
      })}
    >
      {/* The Schema route exists to show exactly this account, so the card is
        * the page rather than one cell of it. */}
      <AccountCard
        id="paimon-schema-fields"
        wide
        icon="schema"
        tone="schema"
        title={t("paimon.schemaTitle")}
        bodyKind="collection"
        question={t("paimon.schemaSubtitle", { id: formats.number(overview.schemaId) })}
        coverage={overview.fields.length > 0
          ? { kind: "complete", retained: overview.fields.length }
          : { kind: "notApplicable", reason: t("paimon.noFields") }}
        provenance="decoderNative"
      >
        {overview.fields.length > 0
          ? <PaimonFieldTable overview={overview} />
          : undefined}
      </AccountCard>

      <PaimonRetainedJsonCard
        id="paimon-schema-file"
        title={t("paimon.schemaFile")}
        question={t("paimon.schemaFileSubtitle")}
        ariaLabel={t("paimon.schemaJsonLabel")}
        json={retainedJson ? retainedJson.text ?? undefined : overview.schemaJson}
        retained={retainedJson}
        unavailable={t("paimon.schemaJsonUnavailable")}
      />
    </AccountGridPage>
  );
}

/**
 * Field id, name, type, role and nullability are facts that mean the same thing
 * at the same column, so they stay a table. The schema is retained whole — the
 * account holds every column the schema declares — so this is a fields body
 * rather than a bounded collection, and it has no window to page.
 */
function PaimonFieldTable({ overview }: { overview: PaimonTableOverview }) {
  const { formats, t } = useI18n();
  const focused = useAccountCardOwnsPage();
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
      render: (field) => <StorageTypeTag value={field.dataType} family={field.typeFamily} layer="logical" />,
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
    <VirtualTable
      ariaLabel={t("paimon.schemaAriaLabel")}
      columns={columns}
      rows={overview.fields}
      rowKey={(field) => field.id}
      emptyLabel={t("paimon.noFields")}
      height={focused ? "fill" : GRID_CELL_ROWS * accountRowHeight()}
    />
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
