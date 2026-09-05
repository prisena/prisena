// PROTOTYPE / THROWAWAY. The two Parquet middle pages this spike re-lays-out,
// composed from the real production primitives so the baseline variant is a
// true control rather than a redrawing. Browser Mock only: no native bridge,
// decoder, source, or remote request.

import type { ReactNode } from "react";
import { useI18n } from "../../src/i18n";
import { AccountFacts } from "../../src/components/primitives/StructureLedger";
import {
  AccountCollection,
  accountRowHeight,
  pageCoverage,
  pageHasRows,
} from "../../src/components/table/AccountCollection";
import { AccountSubjectBar } from "../../src/components/primitives/AccountGridPage";
import { TargetHeader } from "../../src/components/primitives/TargetHeader";
import { DrillLink } from "../../src/components/primitives/DrillLink";
import {
  StorageCodecTag,
  StorageTypePair,
} from "../../src/components/primitives/StorageSemantics";
import { CompressionRatioIndicator } from "../../src/components/primitives/StorageEvidenceSemantics";
import { compressionRatio } from "../../src/components/parquet/parquetModel";
import { evidenceColumns } from "../../src/components/table/columns";
import type { VirtualColumn } from "../../src/components/table/VirtualTable";
import {
  parquetFormatRows,
  parquetIndexRows,
  parquetRevisionBindingRow,
  parquetSourceAccessRows,
  parquetStoredBytesRows,
} from "../../src/components/parquet/ParquetStructureViews";
import {
  rowGroupIndexCoverageRows,
  rowGroupLayoutRows,
  rowGroupStructureRows,
} from "../../src/components/parquet/ParquetDetailInspector";
import {
  makeMockColumnChunks,
  mockOverview,
  mockRowGroups,
} from "../../src/mockData";
import {
  accountBodyDepth,
  type AccountBodyKind,
  type AccountClaim,
  type AccountCoverage,
  type AccountProvenance,
} from "../../src/components/primitives/accountEvidence";
import type { EvidenceRank, EvidenceRow } from "../../src/components/primitives/structureEvidence";
import type { OverviewDetailTone } from "../../src/components/primitives/OverviewDetailCard";
import type { WorkbenchIconName } from "../../src/components/primitives/WorkbenchIcon";
import type { BoundedPage, ColumnChunk } from "../../src/types";

/**
 * The detail ladder. When this spike was written the kind existed only as the
 * root class of whatever a caller passed as `children`, and the prototype had
 * to declare it per card to have anything to sort on.
 *
 * It graduated: `AccountBodyKind` and `accountBodyDepth` are production
 * vocabulary now, and this re-exports them rather than keeping a second copy.
 *
 * `none` sorts LAST, not first. By the escalator's own rule a bodyless card
 * carries the least detail and belongs at the top, which is plainly wrong for a
 * refusal — so the derivation needed one editorial exception, and that
 * exception is the strongest argument that survived against variant C.
 */
export type BodyKind = AccountBodyKind;

export function bodyKindDepth(kind: BodyKind): number {
  return accountBodyDepth(kind);
}

/**
 * What a body needs to know from the arrangement above it.
 *
 * `AccountCollection` derives its own height from `useAccountCardOwnsPage()`,
 * which is `wide && soleAccount` — so a card promoted to lead *beside peers*
 * still resolves to the six-row grid viewport. Passing the band down is the
 * prototype's stand-in for the three-state ('sole' | 'lead' | 'peer') context a
 * production lead-and-shelf would need.
 */
export interface GradientBodyContext {
  leadBand: boolean;
}

/**
 * One account card, as data rather than as JSX.
 *
 * The variants reorder and re-weight cards, and the shell's `:has()` height
 * machinery only matches cards that are DIRECT grid children — so a variant
 * cannot wrap them in band divs. Sorting a descriptor list before render is the
 * seam that keeps both the grid chain and DOM/traversal order intact.
 */
export interface GradientCard {
  id: string;
  icon: WorkbenchIconName;
  tone: OverviewDetailTone;
  title: string;
  question?: string;
  coverage: AccountCoverage;
  provenance?: AccountProvenance;
  bodyKind: BodyKind;
  body?(context: GradientBodyContext): ReactNode;
  /** What the page author says a reader reaches for first. */
  rank: EvidenceRank;
}

export interface GradientPage {
  identity: ReactNode;
  claims: AccountClaim[];
  cards: GradientCard[];
  boundaryScope?: string;
  boundaryWarnings?: string[];
}

/**
 * The band a promoted lead gets instead of the pane.
 *
 * Twice the six-row grid viewport, and deliberately a fixed number of whole
 * rows rather than `fill`: a lead that filled the pane would push its shelf of
 * peers off-screen, which is the failure the withdrawn focus toggle recorded.
 */
const LEAD_BAND_ROWS = 12;

const COLUMN_CHUNKS = makeMockColumnChunks(0);

const COLUMN_CHUNK_PAGE: BoundedPage<ColumnChunk> = {
  offset: 0,
  limit: 100,
  total: COLUMN_CHUNKS.length,
  items: COLUMN_CHUNKS,
};

const ROW_GROUP = mockRowGroups[0];

/**
 * The Parquet Overview page, card for card as production composes it
 * (ParquetAccountPages.tsx:318-473): four facts accounts, a four-claim band and
 * a boundary. The shape that already satisfies the stated hierarchy.
 */
export function useOverviewPage(): GradientPage {
  const { formats, t } = useI18n();
  const overview = mockOverview;

  const storage: EvidenceRow[] = [
    ...parquetStoredBytesRows(overview, t, formats),
    { term: t("overview.fileSize"), value: { kind: "bytes", value: overview.fileSize } },
    parquetRevisionBindingRow(t),
  ];
  const format = parquetFormatRows(overview, t);
  const indexes = parquetIndexRows(overview, t);
  const access = parquetSourceAccessRows(overview, t);

  const claims: AccountClaim[] = [
    {
      id: "rows",
      icon: "results",
      tone: "data",
      label: t("overview.rows"),
      value: formats.compact(overview.rowCount),
      of: t("overview.rowsDetail", { count: formats.number(overview.rowCount) }),
    },
    {
      id: "row-groups",
      icon: "rowGroup",
      tone: "row-group",
      label: t("overview.rowGroups"),
      value: formats.number(overview.rowGroupCount),
      of: t("overview.footerMetadata"),
    },
    {
      id: "leaf-columns",
      icon: "schema",
      tone: "schema",
      label: t("overview.leafColumns"),
      value: formats.number(overview.leafColumnCount),
      of: t("overview.physicalLeaves"),
    },
    {
      id: "compressed",
      icon: "parquet",
      tone: "file",
      label: t("overview.compressed"),
      value: formats.bytes(overview.compressedBytes),
      of: t("overview.compressedOf", {
        total: formats.bytes(overview.uncompressedBytes),
        ratio: formats.ratio(overview.uncompressedBytes, overview.compressedBytes),
      }),
      ofContent: (
        <span className="overview-metric__compression-detail">
          <span>{t("overview.compressionRatio")}</span>
          <CompressionRatioIndicator
            ratio={compressionRatio(overview.uncompressedBytes, overview.compressedBytes)}
            value={formats.ratio(overview.uncompressedBytes, overview.compressedBytes)}
          />
        </span>
      ),
    },
  ];

  const cards: GradientCard[] = [
    {
      id: "parquet-format",
      icon: "parquet",
      tone: "file",
      title: t("overview.format"),
      question: t("overview.observedFromFooter"),
      coverage: { kind: "complete", retained: format.length },
      provenance: "decoderNative",
      bodyKind: "facts",
      rank: "lead",
      body: () => <AccountFacts label={t("overview.format")} rows={format} />,
    },
    {
      id: "parquet-indexes",
      icon: "columnChunk",
      tone: "column",
      title: t("overview.encodingIndexes"),
      question: t("overview.availabilityNotLoadState"),
      coverage: { kind: "complete", retained: indexes.length },
      provenance: "decoderNative",
      bodyKind: "facts",
      rank: "support",
      body: () => <AccountFacts label={t("overview.encodingIndexes")} rows={indexes} />,
    },
    {
      id: "parquet-storage",
      icon: "dataFile",
      tone: "data",
      title: t("overview.storage"),
      question: t("overview.distinctByteSemantics"),
      coverage: { kind: "complete", retained: storage.length },
      provenance: "decoderNative",
      bodyKind: "facts",
      rank: "support",
      body: () => <AccountFacts label={t("overview.storage")} rows={storage} />,
    },
    {
      id: "parquet-source-access",
      icon: "evidence",
      tone: "file",
      title: t("overview.sourceAccess"),
      coverage: { kind: "complete", retained: access.length },
      provenance: overview.remoteReadSummary ? "observedRead" : "decoderNative",
      bodyKind: "facts",
      rank: "trace",
      body: () => <AccountFacts label={t("overview.sourceAccess")} rows={access} />,
    },
  ];

  return {
    identity: <TargetHeader overview={overview} />,
    claims,
    cards,
    boundaryScope: t("account.scopeOpenAttempt"),
    boundaryWarnings: overview.warnings,
  };
}

/**
 * The Parquet Row Group page (ParquetAccountPages.tsx:740-877).
 *
 * Production passes NO `claims` and NO `boundary` here, so its four headline
 * readings — rows, columns, compressed bytes, column-chunk count — are buried
 * inside card bodies and the card question line. `withClaims` lifts exactly
 * those four into a claims band so the missing metric tier can be judged
 * independently of the card-ordering variants.
 */
export function useRowGroupPage(withClaims: boolean): GradientPage {
  const { formats, t } = useI18n();
  const group = ROW_GROUP;
  const measured = evidenceColumns(formats);

  const structure = rowGroupStructureRows(group, t);
  const layout = rowGroupLayoutRows(group, t, formats);
  const coverageRows = rowGroupIndexCoverageRows(group, t);

  const columnsCoverage = pageCoverage(COLUMN_CHUNK_PAGE, {
    kind: "notRetained",
    reason: t("columns.windowNotRetained"),
  });

  const columns: VirtualColumn<ColumnChunk>[] = [
    {
      key: "ordinal",
      label: t("columns.ordinal"),
      width: 84,
      minWidth: 70,
      maxWidth: 120,
      align: "end",
      tone: "column-chunk",
      sortValue: (chunk) => chunk.ordinal,
      render: (chunk) => <code>#{chunk.ordinal}</code>,
    },
    {
      key: "path",
      label: t("columns.path"),
      width: 220,
      minWidth: 150,
      maxWidth: 460,
      grow: 2,
      sortValue: (chunk) => chunk.path,
      render: (chunk) => (
        <DrillLink
          aria-label={t("columns.open", { path: chunk.path })}
          onClick={() => undefined}
        >
          <span className="field-symbol">F</span>
          <span>{chunk.path}</span>
        </DrillLink>
      ),
    },
    {
      key: "type",
      label: t("columns.physicalLogical"),
      width: 220,
      minWidth: 150,
      maxWidth: 420,
      grow: 1,
      sortValue: (chunk) => chunk.physicalType,
      render: (chunk) => (
        <StorageTypePair physical={chunk.physicalType} physicalFamily={chunk.physicalTypeFamily} logical={chunk.logicalType} logicalFamily={chunk.logicalTypeFamily} scrollable />
      ),
    },
    measured.number({
      key: "values",
      label: t("columns.values"),
      width: 116,
      minWidth: 90,
      maxWidth: 180,
      value: (chunk) => chunk.values,
    }),
    {
      key: "codec",
      label: t("columns.codec"),
      width: 130,
      minWidth: 100,
      maxWidth: 200,
      sortValue: (chunk) => chunk.codec,
      render: (chunk) => <StorageCodecTag codec={chunk.codec} />,
    },
    measured.bytes({
      key: "compressed",
      label: t("columns.compressed"),
      width: 118,
      minWidth: 94,
      maxWidth: 180,
      value: (chunk) => chunk.compressedBytes,
    }),
    {
      key: "ratio",
      label: t("columns.ratio"),
      width: 84,
      minWidth: 68,
      maxWidth: 130,
      align: "end",
      sortValue: (chunk) => compressionRatio(chunk.uncompressedBytes, chunk.compressedBytes),
      render: (chunk) => (
        <CompressionRatioIndicator
          ratio={compressionRatio(chunk.uncompressedBytes, chunk.compressedBytes)}
          value={formats.ratio(chunk.uncompressedBytes, chunk.compressedBytes)}
        />
      ),
    },
  ];

  const claims: AccountClaim[] = withClaims
    ? [
        {
          id: "rg-rows",
          icon: "results",
          tone: "data",
          label: t("inspector.rows"),
          value: formats.compact(group.rows),
          of: t("overview.rowsDetail", { count: formats.number(group.rows) }),
        },
        {
          id: "rg-columns",
          icon: "schema",
          tone: "schema",
          label: t("inspector.columns"),
          value: formats.number(group.columns),
          of: t("overview.physicalLeaves"),
        },
        {
          id: "rg-compressed",
          icon: "parquet",
          tone: "file",
          label: t("overview.compressed"),
          value: formats.bytes(group.compressedBytes),
          of: t("overview.compressedOf", {
            total: formats.bytes(group.uncompressedBytes),
            ratio: formats.ratio(group.uncompressedBytes, group.compressedBytes),
          }),
          ofContent: (
            <span className="overview-metric__compression-detail">
              <span>{t("overview.compressionRatio")}</span>
              <CompressionRatioIndicator
                ratio={compressionRatio(group.uncompressedBytes, group.compressedBytes)}
                value={formats.ratio(group.uncompressedBytes, group.compressedBytes)}
              />
            </span>
          ),
        },
        {
          id: "rg-column-chunks",
          icon: "columnChunk",
          // `OverviewMetricTone` has no "column": the claims band and the card
          // grammar do not share a tone union. A real adoption would have to
          // reconcile them; the prototype takes the nearest physical tone.
          tone: "data-file",
          label: t("columns.title"),
          value: formats.number(COLUMN_CHUNK_PAGE.total),
          of: t("overview.physicalLeaves"),
        },
      ]
    : [];

  const cards: GradientCard[] = [
    {
      id: "parquet-row-group-structure",
      icon: "rowGroup",
      tone: "row-group",
      title: t("inspector.structure"),
      question: t("inspector.nativeRowGroup"),
      coverage: { kind: "complete", retained: structure.length },
      provenance: "decoderNative",
      bodyKind: "facts",
      rank: "lead",
      body: () => (
        <AccountFacts
          label={t("inspector.rowGroupLedgerLabel", { rowGroup: group.ordinal })}
          rows={structure}
        />
      ),
    },
    {
      id: "parquet-row-group-layout",
      icon: "dataFile",
      tone: "file",
      title: t("inspector.physicalLayout"),
      question: t("overview.distinctByteSemantics"),
      coverage: { kind: "complete", retained: layout.length },
      provenance: "decoderNative",
      bodyKind: "facts",
      rank: "support",
      body: () => <AccountFacts label={t("inspector.physicalLayout")} rows={layout} />,
    },
    {
      id: "parquet-row-group-indexes",
      icon: "schema",
      tone: "schema",
      title: t("inspector.auxiliaryStructures"),
      question: t("inspector.rowGroupCoverage"),
      coverage: { kind: "complete", retained: coverageRows.length },
      provenance: "decoderNative",
      bodyKind: "facts",
      rank: "trace",
      body: () => <AccountFacts label={t("inspector.auxiliaryStructures")} rows={coverageRows} />,
    },
    {
      id: "parquet-row-group-columns",
      icon: "columnChunk",
      tone: "column",
      title: t("columns.title"),
      question: t("columns.subtitle", {
        rowGroup: group.ordinal,
        count: formats.number(COLUMN_CHUNK_PAGE.total),
      }),
      coverage: columnsCoverage,
      provenance: "decoderNative",
      bodyKind: "collection",
      rank: "lead",
      body: ({ leadBand }) =>
        pageHasRows(COLUMN_CHUNK_PAGE) ? (
          <AccountCollection
            ariaLabel={t("columns.ariaLabel", { rowGroup: group.ordinal })}
            page={COLUMN_CHUNK_PAGE}
            columns={columns}
            rowKey={(chunk) => `${chunk.rowGroup}-${chunk.ordinal}`}
            emptyLabel={t("columns.empty")}
            onPageChange={() => undefined}
            // The escape hatch AccountCollection documents as "rarely right".
            // It is right here for exactly the reason the doc gives: the derived
            // answer asks whether this account IS the page, and a lead beside
            // peers is a third state the production context cannot express.
            height={leadBand ? LEAD_BAND_ROWS * accountRowHeight() : undefined}
          />
        ) : undefined,
    },
    // The account that exists only to hold a reason. Production's Row Group
    // page has no such card; CSV's `csv-physical-structure` does, and it is the
    // clearest case of a reason sitting at full evidence weight. Carried here
    // so the auto-trace variant has something real to demote.
    {
      id: "parquet-row-group-bloom",
      icon: "evidence",
      tone: "schema",
      title: t("inspector.bloomCoverage"),
      coverage: { kind: "notRetained", reason: t("columns.windowNotRetained") },
      provenance: "decoderNative",
      bodyKind: "none",
      rank: "trace",
    },
  ];

  return {
    identity: (
      <AccountSubjectBar
        icon="rowGroup"
        tone="row-group"
        kind={t("rowGroups.kind")}
        name={t("inspector.rowGroup", { rowGroup: group.ordinal })}
        address={t("rowGroups.address", {
          ordinal: formats.number(group.ordinal),
          offset: formats.bytes(group.offset),
        })}
      />
    ),
    claims,
    cards,
  };
}
