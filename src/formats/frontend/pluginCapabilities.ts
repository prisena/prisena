import type { ReactNode } from "react";
import type { normalizeOverview, normalizeParquetPreview, normalizeQuery } from "../../api/decode";
import type { validateGenerationRequest } from "../../api/generatorDecode";
import type { GenerationTabPage } from "../../components/generator/GenerationTabPage";
import type { DataInlinePreview } from "../../components/parquet/ParquetPageViews";
import type { InspectionRoute, QueryResult, RunRoutePage } from "../../types";
import type { FormatGeneratorContribution } from "../generator/types";
import type { FormatFilePresentationInput } from "./types";
import type { FormatFrontendModule, FormatFunctionId } from "./types";
import type { parquetMetadataDecoders } from "./parquetCapabilityDecoders";

export const PLUGIN_CAPABILITY_NAMES = Object.freeze([
  "open", "metadataPreview", "dataPreview", "query", "generate",
] as const);
export type PluginCapabilityName = typeof PLUGIN_CAPABILITY_NAMES[number];

export interface PluginRunPresentation {
  page: RunRoutePage;
  query: QueryResult | null;
  tabId: string;
  onNavigate(route: InspectionRoute): void;
}

/** Typed Parquet contributions; the other formats keep their existing adapter. */
export interface ParquetPluginCapabilities {
  open: {
    decode: typeof normalizeOverview;
    render(input: FormatFilePresentationInput): ReactNode;
  };
  metadataPreview?: {
    decode: typeof parquetMetadataDecoders;
    render(input: FormatFilePresentationInput): ReactNode;
  };
  dataPreview?: {
    decode: typeof normalizeParquetPreview;
    render: typeof DataInlinePreview;
  };
  query?: {
    decode: typeof normalizeQuery;
    render(input: PluginRunPresentation): ReactNode;
  };
  generate?: {
    decode: typeof validateGenerationRequest;
    render: typeof GenerationTabPage;
    options: FormatGeneratorContribution<"parquet">;
  };
}

export interface ParquetPluginDeclaration {
  readonly pluginId: string;
  readonly providerId: string;
  readonly formatId: "parquet";
  readonly targetKind: "parquetFile";
  readonly functionIds: readonly FormatFunctionId[];
  readonly capabilities: readonly PluginCapabilityName[];
  readonly frontendProfile: { readonly profileId: string; readonly sha256: string };
  readonly legacyDefault: boolean;
}

export interface CompiledParquetPlugin {
  readonly declaration: ParquetPluginDeclaration;
  readonly frontend: FormatFrontendModule;
  readonly contributions: ParquetPluginCapabilities;
}

/** The generator binds source facts to typed code; it never creates capabilities. */
export function defineParquetPlugin(
  declaration: ParquetPluginDeclaration,
  frontend: FormatFrontendModule,
  contributions: ParquetPluginCapabilities,
): CompiledParquetPlugin {
  return Object.freeze({ declaration: Object.freeze(declaration), contributions,
    frontend: Object.freeze({ ...frontend, pluginContributions: contributions, descriptor: Object.freeze({
      ...frontend.descriptor,
      pluginId: declaration.pluginId,
      providerId: declaration.providerId,
      functionIds: declaration.functionIds,
      capabilities: declaration.capabilities,
      legacyDefault: declaration.legacyDefault,
      queryFunctionId: declaration.capabilities.includes("query") ? "parquet.query" : undefined,
    }) }),
  });
}

/** Declaration checks do not invoke a decoder, renderer, source read or Job. */
export function validatePluginCapabilities(
  declared: readonly PluginCapabilityName[],
  implementation: ParquetPluginCapabilities,
): void {
  const names = new Set(declared);
  if (names.size !== declared.length || !names.has("open")
    || declared.some(name => !PLUGIN_CAPABILITY_NAMES.includes(name))) {
    throw new Error("Plugin capabilities must be unique and include Open");
  }
  for (const name of PLUGIN_CAPABILITY_NAMES) {
    const contribution = implementation[name];
    if (names.has(name) !== (contribution !== undefined)) {
      throw new Error(`Plugin ${name} declaration has no matching implementation`);
    }
    if (contribution === undefined) continue;
    if (contribution === null || typeof contribution !== "object") throw new Error(`Plugin ${name} implementation is invalid`);
    if (typeof contribution.render !== "function") {
      throw new Error(`Plugin ${name} renderer is missing`);
    }
    if (name === "metadataPreview") {
      const decoders = implementation.metadataPreview?.decode;
      for (const key of ["overview", "rowGroups", "columnChunks", "pages", "pageDetail", "quickLook"] as const) {
        if (typeof decoders?.[key] !== "function") throw new Error(`Plugin metadata decoder ${key} is missing`);
      }
    } else if (typeof contribution.decode !== "function") {
      throw new Error(`Plugin ${name} decoder is missing`);
    }
  }
  const options = implementation.generate?.options;
  if (names.has("generate") && (options?.format !== "parquet"
    || typeof options.createDefaultOptions !== "function" || typeof options.validate !== "function")) {
    throw new Error("Plugin Generate options are missing");
  }
}
