import type {
  DocumentOverview,
  FileOverview,
  ParquetFileOverview,
} from "../types";

/**
 * What one Open published, told apart by its `openEvidence` discriminant
 * rather than by `targetKind`: an Inspection Document may present any
 * manifest's target, so a target kind never implies an overview shape.
 */
export function isDocumentOverview(overview: FileOverview): overview is DocumentOverview {
  return overview.openEvidence === "document";
}

/** A Parquet overview carrying the full structural Open evidence. */
export function hasFullParquetEvidence(overview: FileOverview): overview is ParquetFileOverview {
  return overview.targetKind === "parquetFile"
    && overview.openEvidence !== "minimum"
    && overview.openEvidence !== "document";
}
