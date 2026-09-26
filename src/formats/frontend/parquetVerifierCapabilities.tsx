import { definePluginQuery, type TypedPluginRun, type TypedRunPresentation, type TypedResultPresentation } from "./completePlugin";
import { renderCompleteFile } from "./completePlugin";
import { normalizeOverview } from "../../api/decode";
import { BUILD_GENERATE_PARQUET } from "../../buildSelection";
import { validateGenerationRequest } from "../../api/generatorDecode";
import { DeferredGenerationTabPage } from "../../components/generator/DeferredGenerationTabPage";
import { VirtualTable, type VirtualColumn } from "../../components/table/VirtualTable";
import type { ParquetMinimumOverview, PluginRunSnapshot } from "../../types";
import { parquetGeneratorContribution } from "../generator/parquet";
import { parquetVerifierFrontendModule, PARQUET_VERIFIER_PROVIDER_ID } from "./parquetVerifier";
import type {
  ParquetPluginCapabilities, PluginQueryDecodeContext,
  PluginRunPresentation, PluginRunResultPresentation
} from "./pluginCapabilities";

export const PARQUET_VERIFIER_OPEN_SCHEMA = "prisena-parquet-verifier-open-result-v1";
export const PARQUET_VERIFIER_QUERY_SCHEMA = "prisena-parquet-verifier-query-result-v1";

type Cell = string | number | boolean | null;
interface VerifierRunResult {
  readonly model: "parquet-verifier-run-v1";
  readonly fields: readonly { readonly label: string; readonly type: string }[];
  readonly cells: readonly (readonly Cell[])[];
  readonly total: number;
}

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

function readVerifierResult(value: unknown): VerifierRunResult {
  const raw = record(value, "Verifier Run");
  if (raw.model !== "parquet-verifier-run-v1"
    || !Array.isArray(raw.fields) || raw.fields.length > 128
    || !Array.isArray(raw.cells) || raw.cells.length > 5_000
    || typeof raw.total !== "number" || !Number.isSafeInteger(raw.total)
    || raw.total < raw.cells.length) {
    throw new Error("Verifier Run has invalid bounded evidence");
  }
  const fields = raw.fields.map((value) => {
    const field = record(value, "Verifier field");
    if (typeof field.label !== "string" || !field.label || field.label.length > 256
      || typeof field.type !== "string" || !field.type || field.type.length > 256) {
      throw new Error("Verifier Run has invalid field");
    }
    return Object.freeze({ label: field.label, type: field.type });
  });
  const cells = raw.cells.map((value) => {
    if (!Array.isArray(value) || value.length !== fields.length
      || value.some((cell) => cell !== null && (typeof cell !== "string"
        && typeof cell !== "number" && typeof cell !== "boolean")
        || typeof cell === "number" && !Number.isFinite(cell)
        || typeof cell === "string" && cell.length > 16_384)) {
      throw new Error("Verifier Run has invalid row cells");
    }
    return Object.freeze([...value] as Cell[]);
  });
  return Object.freeze({
    model: "parquet-verifier-run-v1", fields: Object.freeze(fields),
    cells: Object.freeze(cells), total: raw.total
  });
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

function decodeQuery(value: unknown, context: PluginQueryDecodeContext): VerifierRunResult {
  const raw = record(value, "Verifier Query");
  onlyKeys(raw, ["schemaVersion", "runId", "sql", "targetRevision", "result"],
    "Verifier Query");
  if (raw.schemaVersion !== PARQUET_VERIFIER_QUERY_SCHEMA
    || raw.runId !== context.workerJobId || raw.sql !== context.sql
    || raw.targetRevision !== context.targetBinding.sourceRevision) {
    throw new Error("Verifier Query disagrees with its accepted Run binding");
  }
  const result = record(raw.result, "Verifier result");
  onlyKeys(result, ["fields", "cells", "total"], "Verifier result");
  return readVerifierResult({
    model: "parquet-verifier-run-v1",
    fields: result.fields, cells: result.cells, total: result.total
  });
}

function verifierResult(run: TypedPluginRun<VerifierRunResult>): VerifierRunResult {
  if (run.providerId !== PARQUET_VERIFIER_PROVIDER_ID) {
    throw new Error("Verifier Run has a foreign producer");
  }
  return run.privateResult;
}

function resultTable(result: VerifierRunResult, scrollTop = 0,
  onScrollTopChange?: (scrollTop: number) => void) {
  const columns: VirtualColumn<readonly Cell[]>[] = result.fields.map((field, index) => ({
    key: `${index}-${field.label}`, label: <span>{field.label}<small>{field.type}</small></span>,
    accessibilityLabel: field.label, width: "180px", minWidth: 96,
    render: (row) => String(row[index] ?? ""),
  }));
  return <VirtualTable ariaLabel="Verifier result rows" columns={columns}
    rows={result.cells} rowKey={(_, index) => index} height="fill"
    scrollTop={scrollTop} onScrollTopChange={onScrollTopChange} />;
}

function renderRun({ page, run, onNavigate }: TypedRunPresentation<VerifierRunResult>) {
  const result = verifierResult(run);
  if (!run.offeredRunPageKeys.includes(page.key)) {
    throw new Error("Verifier did not offer this Run page");
  }
  if (page.key === "rows") return (
    <section className="parquet-verifier-run" aria-label="Verifier Rows">
      <h1>Captured rows</h1>
      {resultTable(result)}
    </section>
  );
  if (page.key !== "summary") throw new Error("Verifier has no such Run page");
  return (
    <section className="parquet-verifier-run" aria-label="Verifier Summary">
      <h1>Verified query</h1>
      <p>{run.sql}</p>
      <p>{result.total} output rows · {result.cells.length} captured</p>
      <p className="parquet-verifier-run__absent">
        This verifier retains no Plan or Arrow evidence, so its Run offers only Summary and Rows.
      </p>
      <button type="button" onClick={() => onNavigate({
        root: "run", page: "plugin",
        providerId: run.providerId, key: "rows"
      })}>Rows</button>
    </section>
  );
}

function renderResult({ run, sourceName, scrollTop,
  onScrollTopChange }: TypedResultPresentation<VerifierRunResult>) {
  const result = verifierResult(run);
  return {
    rail: <aside className="data-tool-view__context" aria-label="Verifier result context">
      <h2>{sourceName}</h2>
      <p>{run.runId}</p>
      <p>{run.sql}</p>
      <p>{run.targetBinding?.sourceRevision}</p>
      <p>{run.durationMs} ms</p>
      <p>{result.cells.length} of {result.total} rows captured</p>
    </aside>,
    content: resultTable(result, scrollTop, onScrollTopChange),
  };
}

function VerifierOpenLoading({ message }: { message: string }) {
  return <p role="status" className="parquet-verifier-loading">Verifying source · {message}</p>;
}

function VerifierQueryLoading() {
  return <p role="status" className="parquet-verifier-loading">Running verifier query…</p>;
}

function VerifierGenerationLoading() {
  return <p role="status" className="parquet-verifier-loading">Generating verifier Parquet…</p>;
}

export const parquetVerifierCapabilities = Object.freeze({
  open: {
    decode: decodeOpen,
    resultSchemaVersion: PARQUET_VERIFIER_OPEN_SCHEMA,
    render: (input) => renderCompleteFile(parquetVerifierFrontendModule, input),
    renderLoading: VerifierOpenLoading,
  },
  query: /* @__PURE__ */ definePluginQuery({
    read: readVerifierResult,
    pages: [
      {
        key: "summary", label: (labels) => labels.runSummary,
        labelInQuickAccess: () => "Verifier summary"
      },
      {
        key: "rows", label: () => "Rows", labelInQuickAccess: () => "Verifier rows",
        heightMode: "fill" as const
      },
    ],
    offeredPages: () => ["summary", "rows"],
    decode: decodeQuery,
    render: renderRun,
    renderResult,
    evidenceRows: (run, t) => [{
      term: t("evidence.outputRows"),
      value: { kind: "count", value: verifierResult(run).total }
    }],
    renderLoading: VerifierQueryLoading,
  }),
  ...(BUILD_GENERATE_PARQUET ? {
    generate: {
      decode: validateGenerationRequest,
      render: DeferredGenerationTabPage,
      renderLoading: VerifierGenerationLoading,
      options: parquetGeneratorContribution,
    }
  } : {}),
} satisfies ParquetPluginCapabilities);
