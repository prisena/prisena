import { definePluginQuery, type TypedPluginRun, type TypedRunPresentation, type TypedResultPresentation } from "./completePlugin";
import { renderCompleteFile } from "./completePlugin";
import { parquetAuditorMetadataDecoders } from "./parquetAuditorDecoders";
import { normalizeOverview, normalizeParquetPreview } from "../../api/decode";
import { BUILD_GENERATE_PARQUET } from "../../buildSelection";
import { validateGenerationRequest } from "../../api/generatorDecode";
import { DeferredGenerationTabPage } from "../../components/generator/DeferredGenerationTabPage";
import { VirtualTable, type VirtualColumn } from "../../components/table/VirtualTable";
import type { ParquetFileOverview, PluginRunSnapshot } from "../../types";
import { parquetGeneratorContribution } from "../generator/parquet";
import { parquetAuditorFrontendModule, PARQUET_AUDITOR_PROVIDER_ID } from "./parquetAuditor";
import type {
  ParquetPluginCapabilities, PluginQueryDecodeContext,
  PluginRunPresentation, PluginRunResultPresentation
} from "./pluginCapabilities";

export const PARQUET_AUDITOR_OPEN_SCHEMA = "prisena-parquet-auditor-open-result-v1";
export const PARQUET_AUDITOR_QUERY_SCHEMA = "prisena-parquet-auditor-query-result-v1";

type Cell = string | number | boolean | null;
interface AuditorRunResult {
  readonly model: "parquet-auditor-run-v1";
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

function readAuditorResult(value: unknown): AuditorRunResult {
  const raw = record(value, "Auditor Run");
  if (raw.model !== "parquet-auditor-run-v1"
    || !Array.isArray(raw.fields) || raw.fields.length > 128
    || !Array.isArray(raw.cells) || raw.cells.length > 5_000
    || typeof raw.total !== "number" || !Number.isSafeInteger(raw.total)
    || raw.total < raw.cells.length) {
    throw new Error("Auditor Run has invalid bounded evidence");
  }
  const fields = raw.fields.map((value) => {
    const field = record(value, "Auditor field");
    if (typeof field.label !== "string" || !field.label || field.label.length > 256
      || typeof field.type !== "string" || !field.type || field.type.length > 256) {
      throw new Error("Auditor Run has invalid field");
    }
    return Object.freeze({ label: field.label, type: field.type });
  });
  const cells = raw.cells.map((value) => {
    if (!Array.isArray(value) || value.length !== fields.length
      || value.some((cell) => cell !== null && (typeof cell !== "string"
        && typeof cell !== "number" && typeof cell !== "boolean")
        || typeof cell === "number" && !Number.isFinite(cell)
        || typeof cell === "string" && cell.length > 16_384)) {
      throw new Error("Auditor Run has invalid row cells");
    }
    return Object.freeze([...value] as Cell[]);
  });
  return Object.freeze({
    model: "parquet-auditor-run-v1", fields: Object.freeze(fields),
    cells: Object.freeze(cells), total: raw.total
  });
}

function decodeOpen(value: unknown): ParquetFileOverview {
  const raw = record(value, "Auditor Open");
  if (raw.auditorModel !== "parquet-auditor-open-v1") throw new Error("Auditor Open has a foreign model");
  const overview = normalizeOverview(raw);
  if (!overview || overview.targetKind !== "parquetFile" || overview.openEvidence === "minimum") {
    throw new Error("Auditor Open lacks metadata");
  }
  return overview;
}

function decodeQuery(value: unknown, context: PluginQueryDecodeContext): AuditorRunResult {
  const raw = record(value, "Auditor Query");
  onlyKeys(raw, ["schemaVersion", "runId", "sql", "targetRevision", "result"],
    "Auditor Query");
  if (raw.schemaVersion !== PARQUET_AUDITOR_QUERY_SCHEMA
    || raw.runId !== context.workerJobId || raw.sql !== context.sql
    || raw.targetRevision !== context.targetBinding.sourceRevision) {
    throw new Error("Auditor Query disagrees with its accepted Run binding");
  }
  const result = record(raw.result, "Auditor result");
  onlyKeys(result, ["fields", "cells", "total"], "Auditor result");
  return readAuditorResult({
    model: "parquet-auditor-run-v1",
    fields: result.fields, cells: result.cells, total: result.total
  });
}

function auditorResult(run: TypedPluginRun<AuditorRunResult>): AuditorRunResult {
  if (run.providerId !== PARQUET_AUDITOR_PROVIDER_ID) {
    throw new Error("Auditor Run has a foreign producer");
  }
  return run.privateResult;
}

function resultTable(result: AuditorRunResult, scrollTop = 0,
  onScrollTopChange?: (scrollTop: number) => void) {
  const columns: VirtualColumn<readonly Cell[]>[] = result.fields.map((field, index) => ({
    key: `${index}-${field.label}`, label: <span>{field.label}<small>{field.type}</small></span>,
    accessibilityLabel: field.label, width: "180px", minWidth: 96,
    render: (row) => String(row[index] ?? ""),
  }));
  return <VirtualTable ariaLabel="Auditor result rows" columns={columns}
    rows={result.cells} rowKey={(_, index) => index} height="fill"
    scrollTop={scrollTop} onScrollTopChange={onScrollTopChange} />;
}

function renderRun({ page, run, onNavigate }: TypedRunPresentation<AuditorRunResult>) {
  const result = auditorResult(run);
  if (!run.offeredRunPageKeys.includes(page.key)) {
    throw new Error("Auditor did not offer this Run page");
  }
  if (page.key === "rows") return (
    <section className="parquet-auditor-run" aria-label="Auditor Rows">
      <h1>Captured rows</h1>
      {resultTable(result)}
    </section>
  );
  if (page.key !== "summary") throw new Error("Auditor has no such Run page");
  return (
    <section className="parquet-auditor-run" aria-label="Auditor Summary">
      <h1>Verified query</h1>
      <p>{run.sql}</p>
      <p>{result.total} output rows · {result.cells.length} captured</p>
      <p className="parquet-auditor-run__absent">
        This auditor retains no Plan or Arrow evidence, so its Run offers only Summary and Rows.
      </p>
      <button type="button" onClick={() => onNavigate({
        root: "run", page: "plugin",
        providerId: run.providerId, key: "rows"
      })}>Rows</button>
    </section>
  );
}

function renderResult({ run, sourceName, scrollTop,
  onScrollTopChange }: TypedResultPresentation<AuditorRunResult>) {
  const result = auditorResult(run);
  return {
    rail: <aside className="data-tool-view__context" aria-label="Auditor result context">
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

function AuditorOpenLoading({ message }: { message: string }) {
  return <p role="status" className="parquet-auditor-loading">Verifying source · {message}</p>;
}

function AuditorQueryLoading() {
  return <p role="status" className="parquet-auditor-loading">Running auditor query…</p>;
}

function AuditorGenerationLoading() {
  return <p role="status" className="parquet-auditor-loading">Generating auditor Parquet…</p>;
}

export const parquetAuditorCapabilities = Object.freeze({
  open: {
    decode: decodeOpen,
    resultSchemaVersion: PARQUET_AUDITOR_OPEN_SCHEMA,
    render: (input) => renderCompleteFile(parquetAuditorFrontendModule, input),
    renderLoading: AuditorOpenLoading,
  },
  metadataPreview: {
    decode: parquetAuditorMetadataDecoders,
    render: (input) => renderCompleteFile(parquetAuditorFrontendModule, input),
  },
  dataPreview: {
    decode: normalizeParquetPreview,
    renderLoading: () => <p role="status">Reading auditor Preview…</p>,
    render: ({ state, height }) => {
      if (state.loading) return <p role="status">Reading auditor Preview…</p>;
      if (state.error) return <p role="alert">{state.error}</p>;
      const data = state.data;
      if (!data || data.kind !== "rows") return <p>Preview unavailable</p>;
      const columns: VirtualColumn<(typeof data.rows)[number]>[] = data.columns.map((column, index) => ({
        key: String(index), label: column.name, accessibilityLabel: column.name, width: "180px", minWidth: 96,
        render: row => String(row[index] ?? ""),
      }));
      return <VirtualTable ariaLabel="Auditor Preview rows" columns={columns} rows={data.rows}
        rowKey={(_, index) => index} height={height ?? "fill"} />;
    },
  },
  query: /* @__PURE__ */ definePluginQuery({
    read: readAuditorResult,
    pages: [
      {
        key: "summary", label: (labels) => labels.runSummary,
        labelInQuickAccess: () => "Auditor summary"
      },
      {
        key: "rows", label: () => "Rows", labelInQuickAccess: () => "Auditor rows",
        heightMode: "fill" as const
      },
    ],
    offeredPages: () => ["summary", "rows"],
    decode: decodeQuery,
    render: renderRun,
    renderResult,
    evidenceRows: (run, t) => [{
      term: t("evidence.outputRows"),
      value: { kind: "count", value: auditorResult(run).total }
    }],
    renderLoading: AuditorQueryLoading,
  }),
  ...(BUILD_GENERATE_PARQUET ? {
    generate: {
      decode: validateGenerationRequest,
      render: DeferredGenerationTabPage,
      renderLoading: AuditorGenerationLoading,
      options: parquetGeneratorContribution,
    }
  } : {}),
} satisfies ParquetPluginCapabilities);
