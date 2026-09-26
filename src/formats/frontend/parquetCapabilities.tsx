import { definePluginQuery, type TypedPluginRun, type TypedRunPresentation, type TypedResultPresentation } from "./completePlugin";
import { renderCompleteFile } from "./completePlugin";
import { BUILD_GENERATE_PARQUET, BUILD_QUERY } from "../../buildSelection";
import { normalizeOverview, normalizeParquetPreview } from "../../api/decode";
import { validateGenerationRequest } from "../../api/generatorDecode";
import { DeferredGenerationTabPage } from "../../components/generator/DeferredGenerationTabPage";
import { DataInlinePreview } from "../../components/parquet/ParquetPageViews";
import { ParquetQueryLoadingStatus } from "../../components/parquet/ParquetQueryLoadingStatus";
import { ParquetOpenLoadingStatus } from "../../components/parquet/ParquetOpenLoadingStatus";
import { ParquetPreviewLoadingStatus } from "../../components/parquet/ParquetPreviewLoadingStatus";
import { ParquetGenerationLoadingStatus } from "../../components/parquet/ParquetGenerationLoadingStatus";
import { ResultGrid } from "../../components/query/QueryViews";
import { DeferredPlanPane } from "../../components/plan/DeferredPlanPane";
import { ArrowAccountPage, QueryScanAccountPage, RunSummaryPage } from "../../components/run/RunAccountPages";
import { RunResultContextRail } from "../../components/run/RunResultContextRail";
import { PlanNodeInspector } from "../../components/plan/PlanNodeInspector";
import { resolvePlanInspectorEvidence } from "../../components/plan/PlanInspectorProjectionContext";
import { parquetGeneratorContribution } from "../generator/parquet";
import { parquetFrontendModule } from "./parquet";
import { parquetMetadataDecoders } from "./parquetCapabilityDecoders";
import { decodeParquetQueryResult } from "./parquetQueryResult";
import type { ParquetPluginCapabilities, PluginRunPresentation, PluginRunResultPresentation } from "./pluginCapabilities";
import type { FormatFilePresentationInput, Translate } from "./types";
import type { QueryResult } from "../../types";

const PARQUET_RUN_PAGES = Object.freeze([
  {
    key: "summary", label: (labels: { runSummary: string }) => labels.runSummary,
    labelInQuickAccess: (t: Translate) => t("workspace.outlineRunSummary")
  },
  {
    key: "plans", label: (labels: { plans: string }) => labels.plans,
    labelInQuickAccess: (t: Translate) => t("nav.plans"), heightMode: "fill" as const
  },
  {
    key: "query-scan-account", label: (labels: { queryScanAccount: string }) => labels.queryScanAccount,
    labelInQuickAccess: (t: Translate) => t("nav.queryScanAccount")
  },
  {
    key: "arrow", label: (labels: { arrow: string }) => labels.arrow,
    labelInQuickAccess: (t: Translate) => t("nav.arrow")
  },
]);

/** The decoder supplies this private shape; the Workbench sees only `unknown`. */
export function readParquetPrivateResult(result: unknown): QueryResult {
  if (typeof result !== "object" || result === null || Array.isArray(result)) {
    throw new Error("Parquet Run result is not an object");
  }
  const value = result as Partial<QueryResult>;
  if (typeof value.runId !== "string" || !Array.isArray(value.rows)
    || !Array.isArray(value.batches) || !Array.isArray(value.columns)
    || typeof value.totalRows !== "number" || !value.planEvidence) {
    throw new Error("Parquet Run result lost its decoded evidence");
  }
  return value as QueryResult;
}

function offeredParquetRunPages(result: unknown): readonly string[] {
  const decoded = readParquetPrivateResult(result);
  return Object.freeze([
    "summary",
    ...(decoded.planEvidence.artifacts.length > 0 ? ["plans"] : []),
    ...(decoded.queryScanAccountAvailability.status === "available" ? ["query-scan-account"] : []),
    ...(decoded.batches.length > 0 ? ["arrow"] : []),
  ]);
}

function renderFile(input: FormatFilePresentationInput) {
  return renderCompleteFile(parquetFrontendModule, input);
}

function resultForRun(run: TypedRunPresentation<QueryResult>["run"]): QueryResult {
  const query = run.privateResult;
  if (query.runId !== run.runId || query.sql !== run.sql || query.status !== run.status
    || query.durationMs !== run.durationMs) {
    throw new Error("Parquet Run result disagrees with its immutable envelope");
  }
  return query;
}

function renderRun({ page, run, tabId, onNavigate }: TypedRunPresentation<QueryResult>) {
  const query = resultForRun(run);
  const key = page.key;
  const offeredPageKeys = run.offeredRunPageKeys;
  if (!PARQUET_RUN_PAGES.some(item => item.key === key)
    || !offeredPageKeys.includes(key)) {
    throw new Error("The Parquet plugin did not admit this Run page");
  }
  const navigate = (route: Parameters<typeof onNavigate>[0]) => {
    if (route.root === "run" && route.page !== "plugin") {
      if (offeredPageKeys.includes(route.page)) {
        onNavigate({ root: "run", page: "plugin", providerId: page.providerId, key: route.page });
      }
      return;
    }
    onNavigate(route);
  };
  switch (key) {
    case "summary": return <RunSummaryPage query={query} onNavigate={navigate}
      canNavigate={(target) => offeredPageKeys.includes(target)} />;
    case "plans": return <DeferredPlanPane query={query} height="fill" tabId={tabId} />;
    case "query-scan-account": return <QueryScanAccountPage query={query} />;
    case "arrow": return <ArrowAccountPage query={query} />;
    default: throw new Error("The Parquet plugin cannot render this Run page");
  }
}

function renderRunResult({ run, sourceName, tabId, scrollTop,
  onScrollTopChange }: TypedResultPresentation<QueryResult>) {
  const query = resultForRun(run);
  return {
    rail: <RunResultContextRail sourceName={sourceName} query={query} />,
    content: <ResultGrid key={`${tabId}:${run.runId}`} query={query} height="fill"
      scrollTop={scrollTop} onScrollTopChange={onScrollTopChange} />,
  };
}

function evidenceRows(run: TypedRunPresentation<QueryResult>["run"], t: Translate) {
  const query = resultForRun(run);
  return [
    { term: t("evidence.outputRows"), value: { kind: "count" as const, value: query.totalRows } },
    { term: t("evidence.outputBatches"), value: { kind: "count" as const, value: query.totalBatches } },
  ];
}

function renderOutlineDetail(run: TypedRunPresentation<QueryResult>["run"],
  page: TypedRunPresentation<QueryResult>["page"],
  selection: Parameters<typeof resolvePlanInspectorEvidence>[1]) {
  if (page.key !== "plans") return null;
  const plan = resolvePlanInspectorEvidence(resultForRun(run), selection);
  return plan ? <PlanNodeInspector artifact={plan.artifact} node={plan.node} tabIndex={0} /> : null;
}

export const parquetPluginCapabilities = Object.freeze({
  open: {
    decode: normalizeOverview, resultSchemaVersion: "prisena-parquet-open-result-v1",
    render: renderFile, renderLoading: ParquetOpenLoadingStatus
  },
  metadataPreview: { decode: parquetMetadataDecoders, render: renderFile },
  dataPreview: {
    decode: normalizeParquetPreview, render: DataInlinePreview,
    renderLoading: ParquetPreviewLoadingStatus
  },
  ...(BUILD_QUERY ? {
    query: /* @__PURE__ */ definePluginQuery({
      read: readParquetPrivateResult, pages: PARQUET_RUN_PAGES, offeredPages: offeredParquetRunPages,
      decode: decodeParquetQueryResult,
      render: renderRun,
      renderResult: renderRunResult, evidenceRows, renderOutlineDetail,
      renderLoading: ParquetQueryLoadingStatus
    })
  } : {}),
  ...(BUILD_GENERATE_PARQUET ? {
    generate: {
      decode: validateGenerationRequest, render: DeferredGenerationTabPage,
      renderLoading: ParquetGenerationLoadingStatus, options: parquetGeneratorContribution,
    }
  } : {}),
} satisfies ParquetPluginCapabilities);
