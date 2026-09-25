import { normalizeOverview } from "../../api/decode";
import type { ParquetMinimumOverview } from "../../types";
import { parquetBasicFrontendModule } from "./parquetBasic";
import { ParquetBasicOpenLoadingStatus } from "../../components/parquet-basic/ParquetBasicOpenLoadingStatus";
import type { ParquetPluginCapabilities } from "./pluginCapabilities";

export const PARQUET_BASIC_OPEN_RESULT_SCHEMA = "prisena-parquet-basic-open-result-v1";

/** Only source identity and Revision are needed to publish an Open-only Session. */
export function decodeParquetBasicOpenSummary(value: unknown): ParquetMinimumOverview {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error("Open-only Parquet result has no summary");
  }
  const raw = value as Record<string, unknown>;
  const allowed = new Set([
    "targetKind", "sessionId", "sourceName", "sourcePath", "sourceRevision",
    "fileSize", "modifiedAt", "warnings", "sourceAccess", "remoteReadSummary", "worker",
  ]);
  if (Object.keys(raw).some((key) => !allowed.has(key)) || raw.targetKind !== "parquetFile") {
    throw new Error("Open-only Parquet result contains unsupported fields");
  }
  for (const key of ["sessionId", "sourceName", "sourcePath", "sourceRevision", "modifiedAt"] as const) {
    const field = raw[key];
    if (typeof field !== "string" || field.length === 0 || field.length > 4_096) {
      throw new Error(`Open-only Parquet result has invalid ${key}`);
    }
  }
  if (typeof raw.fileSize !== "number" || !Number.isSafeInteger(raw.fileSize) || raw.fileSize < 0) {
    throw new Error("Open-only Parquet result has invalid fileSize");
  }
  if (raw.warnings !== undefined && (
    !Array.isArray(raw.warnings) || raw.warnings.length > 64
    || raw.warnings.some((warning) => typeof warning !== "string" || warning.length > 1_024)
  )) throw new Error("Open-only Parquet result has invalid warnings");
  const normalized = normalizeOverview(raw);
  if (normalized?.targetKind !== "parquetFile") {
    throw new Error("Open-only Parquet result did not identify a Parquet Session");
  }
  return {
    targetKind: "parquetFile",
    openEvidence: "minimum",
    sessionId: normalized.sessionId,
    sourceName: normalized.sourceName,
    sourcePath: normalized.sourcePath,
    sourceRevision: normalized.sourceRevision,
    fileSize: normalized.fileSize,
    modifiedAt: normalized.modifiedAt,
    warnings: normalized.warnings,
    ...(normalized.sourceAccess ? { sourceAccess: normalized.sourceAccess } : {}),
    ...(normalized.remoteReadSummary ? { remoteReadSummary: normalized.remoteReadSummary } : {}),
  };
}

export const parquetBasicCapabilities = Object.freeze({
  open: {
    decode: decodeParquetBasicOpenSummary,
    resultSchemaVersion: PARQUET_BASIC_OPEN_RESULT_SCHEMA,
    renderLoading: ParquetBasicOpenLoadingStatus,
    render(input) {
      const render = parquetBasicFrontendModule.renderFile;
      if (!render) throw new Error("Parquet File renderer is missing");
      return render(input);
    },
  },
} satisfies ParquetPluginCapabilities);
