import { useI18n } from "../../i18n";
import { auditorText } from "../../i18n/plugins/parquet-auditor";
import { renderCompleteFile } from "./completePlugin";
import { parquetAuditorMetadataDecoders } from "./parquetAuditorDecoders";
import { normalizeOverview } from "../../api/decode";
import { hasFullParquetEvidence } from "../../shared/openEvidence";
import { BUILD_GENERATE } from "../../buildSelection";
import { validateGenerationRequest } from "../../api/generatorDecode";
import { DeferredGenerationTabPage } from "../../components/generator/DeferredGenerationTabPage";
import { ArrowGrid } from "../../components/table/ArrowGrid";
import type { ParquetFileOverview } from "../../types";
import { parquetGeneratorContribution } from "../generator/parquet";
import { parquetAuditorFrontendModule } from "./parquetAuditor";
import type { PluginCapabilities } from "./pluginCapabilities";

export const PARQUET_AUDITOR_OPEN_SCHEMA = "prisena-parquet-auditor-open-result-v1";

function record(value: unknown, label: string): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error(`${label} is not an object`);
  }
  return value as Record<string, unknown>;
}

function decodeOpen(value: unknown): ParquetFileOverview {
  const raw = record(value, "Auditor Open");
  if (raw.auditorModel !== "parquet-auditor-open-v1") throw new Error("Auditor Open has a foreign model");
  const overview = normalizeOverview(raw);
  if (!overview || !hasFullParquetEvidence(overview)) {
    throw new Error("Auditor Open lacks metadata");
  }
  return overview;
}

function AuditorOpenLoading({ message }: { message: string }) {
  const { locale } = useI18n();
  return <p role="status" className="parquet-auditor-loading">{auditorText("opening", { message }, locale)}</p>;
}

function AuditorGenerationLoading() {
  const { locale } = useI18n();
  return <p role="status" className="parquet-auditor-loading">{auditorText("generating", undefined, locale)}</p>;
}

function AuditorPreviewLoading() {
  const { locale } = useI18n();
  return <p role="status">{auditorText("previewLoading", undefined, locale)}</p>;
}

/** The auditor's own Preview frame around the one shared Arrow grid. */
function AuditorPreview({ state, height }: Parameters<NonNullable<PluginCapabilities["dataPreview"]>["render"]>[0]) {
  const { locale } = useI18n();
  if (state.loading) return <AuditorPreviewLoading />;
  if (state.error) return <p role="alert">{state.error}</p>;
  const data = state.data;
  if (!data || data.kind !== "rows") return <p>{auditorText("previewUnavailable", undefined, locale)}</p>;
  return <ArrowGrid ariaLabel={auditorText("previewRows", undefined, locale)} table={data.table}
    columns={data.columns} cellCharacterLimit={data.cellCharacterLimit}
    rowKey={(row) => data.offset + row} height={height ?? "fill"} />;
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
    renderLoading: AuditorPreviewLoading,
    render: AuditorPreview,
  },
  ...(BUILD_GENERATE ? {
    generate: {
      decode: validateGenerationRequest,
      render: DeferredGenerationTabPage,
      renderLoading: AuditorGenerationLoading,
      options: parquetGeneratorContribution,
    }
  } : {}),
} satisfies PluginCapabilities);
