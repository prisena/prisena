import { useI18n } from "../../i18n";
import { auditorText } from "../../i18n/plugins/parquet-auditor";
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

function AuditorResultTable({ result, scrollTop = 0, onScrollTopChange }: {
  result: AuditorRunResult; scrollTop?: number; onScrollTopChange?: (scrollTop: number) => void;
}) {
  const { locale } = useI18n();
  const columns: VirtualColumn<readonly Cell[]>[] = result.fields.map((field, index) => ({
    key: `${index}-${field.label}`, label: <span>{field.label}<small>{field.type}</small></span>,
    accessibilityLabel: field.label, width: "180px", minWidth: 96,
    render: row => String(row[index] ?? ""),
  }));
  return <VirtualTable ariaLabel={auditorText("resultRows", undefined, locale)} columns={columns}
    rows={result.cells} rowKey={(_, index) => index} height="fill"
    scrollTop={scrollTop} onScrollTopChange={onScrollTopChange} />;
}

function AuditorRunPage({ page, run, onNavigate }: TypedRunPresentation<AuditorRunResult>) {
  const { locale, formats } = useI18n();
  const result = auditorResult(run);
  if (!run.offeredRunPageKeys.includes(page.key)) throw new Error("Auditor did not offer this Run page");
  if (page.key === "rows") return (
    <section className="parquet-auditor-run" aria-label={auditorText("rowsLabel", undefined, locale)}>
      <h1>{auditorText("rowsTitle", undefined, locale)}</h1>
      <AuditorResultTable result={result} />
    </section>
  );
  if (page.key !== "summary") throw new Error("Auditor has no such Run page");
  return (
    <section className="parquet-auditor-run" aria-label={auditorText("summaryLabel", undefined, locale)}>
      <h1>{auditorText("summaryTitle", undefined, locale)}</h1>
      <p>{run.sql}</p>
      <p>{auditorText("resultCounts", { total: formats.number(result.total), captured: formats.number(result.cells.length) }, locale)}</p>
      <p className="parquet-auditor-run__absent">{auditorText("absentEvidence", undefined, locale)}</p>
      <button type="button" onClick={() => onNavigate({
        root: "run", page: "plugin", providerId: run.providerId, key: "rows"
      })}>{auditorText("rows", undefined, locale)}</button>
    </section>
  );
}

function AuditorResultRail({ run, sourceName }: Pick<TypedResultPresentation<AuditorRunResult>, "run" | "sourceName">) {
  const { locale, formats } = useI18n();
  const result = auditorResult(run);
  return <aside className="data-tool-view__context" aria-label={auditorText("resultContext", undefined, locale)}>
    <h2>{sourceName}</h2>
    <p>{run.runId}</p>
    <p>{run.sql}</p>
    <p>{run.targetBinding?.sourceRevision}</p>
    <p>{formats.duration(run.durationMs)}</p>
    <p>{auditorText("capturedRows", { captured: formats.number(result.cells.length), total: formats.number(result.total) }, locale)}</p>
  </aside>;
}

function renderResult({ run, sourceName, scrollTop, onScrollTopChange }: TypedResultPresentation<AuditorRunResult>) {
  return {
    rail: <AuditorResultRail run={run} sourceName={sourceName} />,
    content: <AuditorResultTable result={auditorResult(run)} scrollTop={scrollTop} onScrollTopChange={onScrollTopChange} />,
  };
}

function AuditorOpenLoading({ message }: { message: string }) {
  const { locale } = useI18n();
  return <p role="status" className="parquet-auditor-loading">{auditorText("opening", { message }, locale)}</p>;
}

function AuditorQueryLoading() {
  const { locale } = useI18n();
  return <p role="status" className="parquet-auditor-loading">{auditorText("querying", undefined, locale)}</p>;
}

function AuditorGenerationLoading() {
  const { locale } = useI18n();
  return <p role="status" className="parquet-auditor-loading">{auditorText("generating", undefined, locale)}</p>;
}

function AuditorPreviewLoading() {
  const { locale } = useI18n();
  return <p role="status">{auditorText("previewLoading", undefined, locale)}</p>;
}

function AuditorPreview({ state, height }: Parameters<NonNullable<ParquetPluginCapabilities["dataPreview"]>["render"]>[0]) {
  const { locale } = useI18n();
  if (state.loading) return <AuditorPreviewLoading />;
  if (state.error) return <p role="alert">{state.error}</p>;
  const data = state.data;
  if (!data || data.kind !== "rows") return <p>{auditorText("previewUnavailable", undefined, locale)}</p>;
  const columns: VirtualColumn<(typeof data.rows)[number]>[] = data.columns.map((column, index) => ({
    key: String(index), label: column.name, accessibilityLabel: column.name, width: "180px", minWidth: 96,
    render: row => String(row[index] ?? ""),
  }));
  return <VirtualTable ariaLabel={auditorText("previewRows", undefined, locale)} columns={columns} rows={data.rows}
    rowKey={(_, index) => index} height={height ?? "fill"} />;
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
    renderLoading: AuditorPreviewLoading,
    render: AuditorPreview,
  },
  query: /* @__PURE__ */ definePluginQuery({
    read: readAuditorResult,
    pages: [
      {
        key: "summary", label: (labels) => labels.runSummary,
        labelInQuickAccess: () => auditorText("summaryRoute")
      },
      {
        key: "rows", label: () => auditorText("rows"), labelInQuickAccess: () => auditorText("rowsRoute"),
        heightMode: "fill" as const
      },
    ],
    offeredPages: () => ["summary", "rows"],
    decode: decodeQuery,
    render: input => <AuditorRunPage {...input} />,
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
