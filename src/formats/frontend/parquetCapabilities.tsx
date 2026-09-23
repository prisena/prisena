import { BUILD_GENERATE_PARQUET, BUILD_QUERY } from "../../buildSelection";
import { normalizeOverview, normalizeParquetPreview } from "../../api/decode";
import { validateGenerationRequest } from "../../api/generatorDecode";
import { GenerationTabPage } from "../../components/generator/GenerationTabPage";
import { DataInlinePreview } from "../../components/parquet/ParquetPageViews";
import { ResultGrid } from "../../components/query/QueryViews";
import { PlanPane } from "../../components/plan/PlanPane";
import { ArrowAccountPage, QueryScanAccountPage, RunResultsPage, RunSummaryPage } from "../../components/run/RunAccountPages";
import { parquetGeneratorContribution } from "../generator/parquet";
import { parquetFrontendModule } from "./parquet";
import { parquetMetadataDecoders } from "./parquetCapabilityDecoders";
import { decodeParquetQueryResult } from "./parquetQueryResult";
import type { ParquetPluginCapabilities, PluginRunPresentation } from "./pluginCapabilities";
import type { FormatFilePresentationInput } from "./types";

function renderFile(input: FormatFilePresentationInput) {
  if (!parquetFrontendModule.renderFile) throw new Error("Parquet File contribution is missing");
  return parquetFrontendModule.renderFile(input);
}

function renderRun({ page, query, tabId, onNavigate }: PluginRunPresentation) {
  switch (page) {
    case "summary": return <RunSummaryPage query={query} onNavigate={onNavigate} />;
    case "plans": return <PlanPane query={query} height="fill" tabId={tabId} />;
    case "query-scan-account": return <QueryScanAccountPage query={query} />;
    case "results": return <RunResultsPage query={query} />;
    case "arrow": return <ArrowAccountPage query={query} />;
  }
}

export const parquetPluginCapabilities = Object.freeze({
  open: { decode: normalizeOverview, render: renderFile },
  metadataPreview: { decode: parquetMetadataDecoders, render: renderFile },
  dataPreview: { decode: normalizeParquetPreview, render: DataInlinePreview },
  ...(BUILD_QUERY ? { query: { decode: decodeParquetQueryResult, render: renderRun, renderResult: ResultGrid } } : {}),
  ...(BUILD_GENERATE_PARQUET ? { generate: {
    decode: validateGenerationRequest, render: GenerationTabPage, options: parquetGeneratorContribution,
  } } : {}),
} satisfies ParquetPluginCapabilities);
