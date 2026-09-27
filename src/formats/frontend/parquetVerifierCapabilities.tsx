import { renderCompleteFile } from "./completePlugin";
import { normalizeOverview } from "../../api/decode";
import { BUILD_GENERATE } from "../../buildSelection";
import { validateGenerationRequest } from "../../api/generatorDecode";
import { DeferredGenerationTabPage } from "../../components/generator/DeferredGenerationTabPage";
import type { ParquetMinimumOverview } from "../../types";
import { parquetGeneratorContribution } from "../generator/parquet";
import { parquetVerifierFrontendModule } from "./parquetVerifier";
import type { PluginCapabilities } from "./pluginCapabilities";

export const PARQUET_VERIFIER_OPEN_SCHEMA = "prisena-parquet-verifier-open-result-v1";

function record(value: unknown, label: string): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error(`${label} is not an object`);
  }
  return value as Record<string, unknown>;
}

function onlyKeys(value: Record<string, unknown>, keys: readonly string[], label: string) {
  if (Object.keys(value).some((key) => !keys.includes(key))) {
    throw new Error(`${label} contains undeclared fields`);
  }
}

function decodeOpen(value: unknown): ParquetMinimumOverview {
  const raw = record(value, "Verifier Open");
  onlyKeys(raw, ["verifierModel", "targetKind", "sessionId", "sourceName",
    "sourcePath", "sourceRevision", "fileSize", "modifiedAt", "warnings",
    "sourceAccess", "remoteReadSummary", "worker"], "Verifier Open");
  if (raw.verifierModel !== "parquet-verifier-open-v1") {
    throw new Error("Verifier Open has a foreign model");
  }
  const normalized = normalizeOverview(raw);
  if (normalized?.targetKind !== "parquetFile") {
    throw new Error("Verifier Open did not bind a Parquet source");
  }
  return {
    targetKind: "parquetFile", openEvidence: "minimum",
    sessionId: normalized.sessionId, sourceName: normalized.sourceName,
    sourcePath: normalized.sourcePath, sourceRevision: normalized.sourceRevision,
    fileSize: normalized.fileSize, modifiedAt: normalized.modifiedAt,
    warnings: normalized.warnings,
    ...(normalized.sourceAccess ? { sourceAccess: normalized.sourceAccess } : {}),
    ...(normalized.remoteReadSummary ? { remoteReadSummary: normalized.remoteReadSummary } : {}),
  };
}

function VerifierOpenLoading({ message }: { message: string }) {
  return <p role="status" className="parquet-verifier-loading">Verifying source · {message}</p>;
}

function VerifierGenerationLoading() {
  return <p role="status" className="parquet-verifier-loading">Generating verifier Parquet…</p>;
}

/**
 * The non-shipping verifier's contributions: its own minimum Open and
 * Generate. It declares Query, which the Worker runtime executes from its
 * table provider and the Workbench presents like every other Run.
 */
export const parquetVerifierCapabilities = Object.freeze({
  open: {
    decode: decodeOpen,
    resultSchemaVersion: PARQUET_VERIFIER_OPEN_SCHEMA,
    render: (input) => renderCompleteFile(parquetVerifierFrontendModule, input),
    renderLoading: VerifierOpenLoading,
  },
  ...(BUILD_GENERATE ? {
    generate: {
      decode: validateGenerationRequest,
      render: DeferredGenerationTabPage,
      renderLoading: VerifierGenerationLoading,
      options: parquetGeneratorContribution,
    }
  } : {}),
} satisfies PluginCapabilities);
