import {
  Fragment,
  useEffect,
  useRef,
  type RefObject,
} from "react";
import { useI18n, type MessageKey } from "../../i18n";
import { pageWindow } from "../../shared/paging";
import type {
  ColumnChunk,
  ParquetInspectorActions,
  PaimonInspectorActions,
  InspectorUiState,
  ParquetFileOverview,
  ParquetInspectorData,
  RowGroup,
} from "../../types";
import { Panel } from "../primitives/Panel";
import { Pager } from "../table/Pager";
import { compressionRatio } from "./parquetModel";
import { DrillLink } from "../primitives/DrillLink";
import { WarningGlyph } from "../primitives/Glyphs";
import { Spinner } from "../primitives/Spinner";
import { StructureLedger } from "../primitives/StructureLedger";
import { TargetHeader } from "../primitives/TargetHeader";
import type { EvidenceRow } from "../primitives/structureEvidence";
import { OverviewMetricStrip } from "../primitives/OverviewMetrics";
import { evidenceColumns } from "../table/columns";
import { TABLE_HEIGHT } from "../table/tableGeometry";
import { cx } from "../../shared/classNames";
import {
  CompressionRatioIndicator,
  SortingDirectionLabel,
} from "../primitives/StorageEvidenceSemantics";
import {
  StorageCodecEncodingSummary,
  StorageCodecTag,
  StorageTypePair,
} from "../primitives/StorageSemantics";
import {
  VirtualTable,
  type ViewportHeight,
  type VirtualColumn,
} from "../table/VirtualTable";
function presenceRow(
  term: string,
  present: boolean,
  t: ReturnType<typeof useI18n>["t"],
): EvidenceRow {
  return {
    term,
    value: {
      kind: "text",
      value: present ? t("overview.present") : t("overview.notPresent"),
    },
  };
}


export function parquetFormatRows(
  overview: ParquetFileOverview,
  t: ReturnType<typeof useI18n>["t"],
): EvidenceRow[] {
  return [
    {
      term: t("overview.parquetVersion"),
      rank: "lead",
      value: { kind: "text", value: overview.parquetVersion },
    },
    { term: t("overview.createdBy"), value: { kind: "code", value: overview.createdBy } },
    {
      term: t("overview.footer"),
      value: overview.footerBytes
        ? { kind: "bytes", value: overview.footerBytes }
        : { kind: "text", value: t("overview.available") },
    },
    {
      term: t("overview.observed"),
      rank: "trace",
      value: { kind: "text", value: overview.modifiedAt },
    },
  ];
}

export function parquetIndexRows(
  overview: ParquetFileOverview,
  t: ReturnType<typeof useI18n>["t"],
): EvidenceRow[] {
  return [
    {
      term: t("overview.codec"),
      rank: "lead",
      value: overview.codecSummary.length
        ? {
            kind: "rendered",
            label: overview.codecSummary.join(", "),
            content: <StorageCodecEncodingSummary values={overview.codecSummary} />,
          }
        : { kind: "text", value: t("overview.fromChunks") },
    },
    // Presence of an index is not good or bad news, so it stays plain
    // text rather than borrowing success or warning semantics.
    presenceRow(t("overview.columnIndex"), overview.hasColumnIndex, t),
    presenceRow(t("overview.offsetIndex"), overview.hasOffsetIndex, t),
    presenceRow(t("overview.bloomFilter"), overview.hasBloomFilter, t),
  ];
}

export function parquetStoredBytesRows(
  overview: ParquetFileOverview,
  t: ReturnType<typeof useI18n>["t"],
  formats: ReturnType<typeof useI18n>["formats"],
): EvidenceRow[] {
  const ratioValue = formats.ratio(overview.uncompressedBytes, overview.compressedBytes);
  return [
    {
      term: t("overview.compressed"),
      rank: "lead",
      value: {
        kind: "bytes",
        value: overview.compressedBytes,
        of: overview.uncompressedBytes,
      },
    },
    {
      term: t("overview.uncompressed"),
      value: {
        kind: "bytes",
        value: overview.uncompressedBytes,
        of: overview.uncompressedBytes,
      },
    },
    {
      term: t("overview.compressionRatio"),
      value: {
        kind: "rendered",
        label: ratioValue,
        content: (
          <CompressionRatioIndicator
            ratio={compressionRatio(overview.uncompressedBytes, overview.compressedBytes)}
            value={ratioValue}
          />
        ),
      },
    },
  ];
}

export function parquetRevisionBindingRow(
  t: ReturnType<typeof useI18n>["t"],
): EvidenceRow {
  return {
    term: t("overview.revisionBinding"),
    rank: "trace",
    value: { kind: "text", value: t("overview.verified") },
  };
}

/**
 * Where the bytes were read from, and what the guarded reader observed.
 *
 * Each transport reading is its own row rather than a composed "a / b" string:
 * a separator baked into the value escapes translation, and a typed count or
 * byte reading is what lets the ledger format and align it. Neither pair
 * carries `of`, because neither reading contains the other — a cache hit is a
 * logical request with no HTTP attempt and admitted bytes with no wire bytes,
 * so the part can legitimately exceed the supposed whole.
 */
export function parquetSourceAccessRows(
  overview: ParquetFileOverview,
  t: ReturnType<typeof useI18n>["t"],
): EvidenceRow[] {
  const remoteAccess = overview.sourceAccess?.kind === "remote"
    ? overview.sourceAccess
    : null;
  const remoteSummary = overview.remoteReadSummary;
  return [
    {
      term: t("overview.sourceAccess"),
      value: {
        kind: "text",
        value: remoteAccess?.connectionName ?? t("overview.localSource"),
      },
    },
    ...(remoteAccess
      ? [
          {
            term: t("overview.connectionRevision"),
            value: { kind: "code" as const, value: remoteAccess.connectionRevision },
          },
          {
            term: t("overview.guardStrength"),
            value: {
              kind: "text" as const,
              value: t(
                remoteAccess.guardStrength === "versionQualified"
                  ? "overview.versionQualified"
                  : "overview.etagConditioned",
              ),
            },
          },
          {
            term: t("overview.revisionFingerprint"),
            rank: "trace" as const,
            value: { kind: "code" as const, value: remoteAccess.revisionFingerprint },
          },
        ]
      : []),
    ...(remoteSummary
      ? [
          {
            term: t("overview.remoteLogicalRequests"),
            value: { kind: "count" as const, value: remoteSummary.logicalRequests },
          },
          {
            term: t("overview.remoteHttpAttempts"),
            value: { kind: "count" as const, value: remoteSummary.httpAttempts },
          },
          {
            term: t("overview.remoteAdmittedBytes"),
            value: { kind: "bytes" as const, value: remoteSummary.admittedSourceBytes },
          },
          {
            term: t("overview.remoteWireBytes"),
            value: { kind: "bytes" as const, value: remoteSummary.wireBodyBytes },
          },
        ]
      : []),
  ];
}

export function CoverageBar({ value }: { value: number }) {
  return <div className="coverage"><div><i style={{ width: `${Math.round(value * 100)}%` }} /></div><span>{Math.round(value * 100)}%</span></div>;
}

function Availability({ value }: { value: ColumnChunk["columnIndex"] }) {
  const { t } = useI18n();
  const key: Record<ColumnChunk["columnIndex"], MessageKey> = {
    Loaded: "availability.loaded",
    NotLoaded: "availability.notLoaded",
    NotPresent: "availability.notPresent",
  };
  return <span className={`availability availability--${value.toLowerCase()}`}><i />{t(key[value])}</span>;
}
