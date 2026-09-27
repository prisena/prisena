import { renderCompleteFile } from "./completePlugin";
import { BUILD_GENERATE } from "../../buildSelection";
import { normalizeOverview } from "../../api/decode";
import { validateGenerationRequest } from "../../api/generatorDecode";
import { DeferredGenerationTabPage } from "../../components/generator/DeferredGenerationTabPage";
import { DataInlinePreview } from "../../components/parquet/ParquetPageViews";
import { ParquetOpenLoadingStatus } from "../../components/parquet/ParquetOpenLoadingStatus";
import { ParquetPreviewLoadingStatus } from "../../components/parquet/ParquetPreviewLoadingStatus";
import { ParquetGenerationLoadingStatus } from "../../components/parquet/ParquetGenerationLoadingStatus";
import { parquetGeneratorContribution } from "../generator/parquet";
import { parquetFrontendModule } from "./parquet";
import { parquetMetadataDecoders } from "./parquetCapabilityDecoders";
import type { PluginCapabilities } from "./pluginCapabilities";
import type { FormatFilePresentationInput } from "./types";

function renderFile(input: FormatFilePresentationInput) {
  return renderCompleteFile(parquetFrontendModule, input);
}

/**
 * The default Parquet plugin's contributions. Its Query Runs, like every
 * plugin's, are executed by the Worker runtime and presented by the shared
 * Run pages; its Preview rows decode through the shared tabular decoder.
 */
export const parquetPluginCapabilities = Object.freeze({
  open: {
    decode: normalizeOverview, resultSchemaVersion: "prisena-parquet-open-result-v1",
    render: renderFile, renderLoading: ParquetOpenLoadingStatus
  },
  metadataPreview: { decode: parquetMetadataDecoders, render: renderFile },
  dataPreview: {
    render: DataInlinePreview,
    renderLoading: ParquetPreviewLoadingStatus
  },
  ...(BUILD_GENERATE ? {
    generate: {
      decode: validateGenerationRequest, render: DeferredGenerationTabPage,
      renderLoading: ParquetGenerationLoadingStatus, options: parquetGeneratorContribution,
    }
  } : {}),
} satisfies PluginCapabilities);
