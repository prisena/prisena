import { bindCompleteFrontend, bindCompiledPlugin } from "./completePluginAdapter";
import { COMPLETE_FRONTEND_VERSION, type CompletePluginFrontend } from "./completePlugin";
import type { ComponentType, ReactNode } from "react";
import type { FileOverview } from "../../types";
import type { validateGenerationRequest } from "../../api/generatorDecode";
import type { GenerationTabPageProps } from "../../components/generator/GenerationTabPage";
import type { DataInlinePreview } from "../../components/parquet/ParquetPageViews";
import type { DocumentPage, GenerationSnapshot, InspectionPreviewScope } from "../../types";
import type { AnyFormatGeneratorContribution } from "../generator/types";
import type { FormatFilePresentationInput } from "./types";
import type { FormatFrontendModule } from "./types";
import type {
  FormatFunctionId,
  FormatId,
  PluginManifest,
  TargetKind,
  TargetShape,
} from "./manifests.generated";
import type { parquetMetadataDecoders } from "./parquetCapabilityDecoders";

import { PLUGIN_CAPABILITY_NAMES, type PluginCapabilityName } from "./catalog";

export { PLUGIN_CAPABILITY_NAMES, type PluginCapabilityName } from "./catalog";

export interface PluginOpenLoadingPresentation {
  phase: string;
  message: string;
  state: "queued" | "running" | "canceling" | "failed";
}

/**
 * The decoder of one Open result: the published overview (with the
 * Workbench's own identity facts added) and the whole private result, from
 * which an Inspection Document plugin also reads its document.
 */
export type OpenResultDecoder = (
  overview: unknown,
  result?: Readonly<Record<string, unknown>>,
) => FileOverview | null;

/** The metadata decoders of an Inspection Document plugin: its deferred pages. */
export interface DocumentMetadataDecoders {
  readonly page: (value: unknown, expectedPageId: string) => DocumentPage;
}

export type MetadataDecoders = typeof parquetMetadataDecoders | DocumentMetadataDecoders;

/** Whether a plugin's metadata decoders are the Parquet page structure's. */
export function isParquetMetadataDecoders(
  decoders: MetadataDecoders,
): decoders is typeof parquetMetadataDecoders {
  return "rowGroups" in decoders;
}

/**
 * One compiled plugin's typed contributions. Metadata and data Preview are
 * either the Parquet page structure its bespoke plugins present or the
 * generic Inspection Document path's deferred pages and `rows` windows
 * (ADR-0155, P5).
 *
 * Query has no contribution: the Worker runtime executes every plugin's
 * Query from its table provider, results arrive as one binary tabular frame,
 * and the Workbench presents every Run the same way (ADR-0155 decision 4).
 * A plugin that declares Query supplies only its SQL defaults and completion
 * in its frontend definition. Data Preview rows likewise decode through the
 * shared tabular decoder; the plugin supplies its window presentation.
 */
export interface PluginCapabilities {
  open: {
    decode: OpenResultDecoder;
    readonly resultSchemaVersion: string;
    render(input: FormatFilePresentationInput): ReactNode;
    renderLoading: ComponentType<PluginOpenLoadingPresentation>;
  };
  metadataPreview?: {
    decode: MetadataDecoders;
    render(input: FormatFilePresentationInput): ReactNode;
  };
  dataPreview?: {
    render: typeof DataInlinePreview;
    renderLoading: ComponentType<{ scope: InspectionPreviewScope }>;
  };
  generate?: {
    decode: typeof validateGenerationRequest;
    /** May be a deferred wrapper; its declaration stays synchronous. */
    render: ComponentType<GenerationTabPageProps>;
    renderLoading: ComponentType<{ snapshot: GenerationSnapshot }>;
    /** The Generator options of this plugin's own format. */
    options: AnyFormatGeneratorContribution;
  };
}

/** The contribution a capability name implements; Query has none. */
export type ContributedCapabilityName = Exclude<PluginCapabilityName, "query">;

/** The compiled identity of one plugin, bound from its generated manifest. */
export interface PluginDeclaration {
  readonly pluginId: string;
  readonly providerId: string;
  readonly formatId: FormatId;
  readonly targetKind: TargetKind;
  readonly targetShape: TargetShape;
  readonly functionIds: readonly FormatFunctionId[];
  readonly capabilities: readonly PluginCapabilityName[];
}

export interface CompiledPlugin {
  readonly declaration: PluginDeclaration;
  readonly frontend: FormatFrontendModule;
  readonly contributions: PluginCapabilities;
}

/**
 * The declaration generated registration binds for one selected manifest. A
 * build without public Query or Generate compiles neither the Function nor the
 * capability, so both leave the declaration together.
 */
export function pluginDeclaration(
  manifest: PluginManifest,
  query: boolean,
  generate: boolean,
): PluginDeclaration {
  const omitted = new Set<string>([
    ...(query ? [] : [`${manifest.formatId}.query`]),
    ...(generate ? [] : [`${manifest.formatId}.generate`]),
  ]);
  const functions: readonly FormatFunctionId[] = manifest.functions;
  const capabilities: readonly PluginCapabilityName[] = manifest.capabilities;
  return Object.freeze({
    pluginId: manifest.id,
    providerId: manifest.providerId,
    formatId: manifest.formatId,
    targetKind: manifest.targetKind,
    targetShape: manifest.targetShape,
    functionIds: Object.freeze(functions.filter((functionId) => !omitted.has(functionId))),
    capabilities: Object.freeze(capabilities.filter((name) => (
      (query || name !== "query") && (generate || name !== "generate")
    ))),
  });
}

/** The generator binds one complete typed definition to its manifest declaration. */
export function definePlugin<S, F>(
  declaration: PluginDeclaration,
  definition: CompletePluginFrontend<S, F>,
  contributions: PluginCapabilities,
): CompiledPlugin {
  if (definition.definitionVersion !== COMPLETE_FRONTEND_VERSION
    || (contributions.metadataPreview && !definition.metadata)
    || (contributions.dataPreview && !definition.preview)
    || (declaration.capabilities.includes("query") && !definition.query)) {
    throw new Error("Complete frontend capabilities disagree with their contributions");
  }
  return bindCompiledPlugin(declaration, bindCompleteFrontend(definition, declaration), contributions);
}

/** Declaration checks do not invoke a decoder, renderer, source read or Job. */
export function validatePluginCapabilities(
  declared: readonly PluginCapabilityName[],
  implementation: PluginCapabilities,
  formatId: string,
): void {
  const names = new Set(declared);
  if (names.size !== declared.length || !names.has("open")
    || declared.some(name => !PLUGIN_CAPABILITY_NAMES.includes(name))) {
    throw new Error("Plugin capabilities must be unique and include Open");
  }
  if ("query" in implementation) {
    throw new Error("Plugin Query has no contribution; the Workbench presents every Run");
  }
  for (const name of PLUGIN_CAPABILITY_NAMES) {
    if (name === "query") continue;
    const contribution = implementation[name];
    if (names.has(name) !== (contribution !== undefined)) {
      throw new Error(`Plugin ${name} declaration has no matching implementation`);
    }
    if (contribution === undefined) continue;
    if (contribution === null || typeof contribution !== "object") throw new Error(`Plugin ${name} implementation is invalid`);
    if (typeof contribution.render !== "function") {
      throw new Error(`Plugin ${name} renderer is missing`);
    }
    if (name === "open" && typeof implementation.open.renderLoading !== "function") {
      throw new Error("Plugin Open loading renderer is missing");
    }
    if (name === "open" && !/^prisena-[a-z0-9-]+-open-result-v[1-9][0-9]*$/.test(
      implementation.open.resultSchemaVersion,
    ) && implementation.open.resultSchemaVersion !== "prisena-open-document-v1") {
      throw new Error("Plugin Open result schema version is invalid");
    }
    if (name === "dataPreview" && typeof implementation.dataPreview?.renderLoading !== "function") {
      throw new Error("Plugin data Preview loading renderer is missing");
    }
    if (name === "generate" && typeof implementation.generate?.renderLoading !== "function") {
      throw new Error("Plugin Generate loading renderer is missing");
    }
    if (name === "metadataPreview") {
      const decoders = implementation.metadataPreview?.decode;
      const keys = decoders && !isParquetMetadataDecoders(decoders)
        ? ["page"] as const
        : ["overview", "rowGroups", "columnChunks", "pages", "pageDetail", "quickLook"] as const;
      for (const key of keys) {
        if (typeof (decoders as Readonly<Record<string, unknown>> | undefined)?.[key] !== "function") {
          throw new Error(`Plugin metadata decoder ${key} is missing`);
        }
      }
    } else if (name !== "dataPreview" && typeof (contribution as { decode?: unknown }).decode !== "function") {
      throw new Error(`Plugin ${name} decoder is missing`);
    }
  }
  if (!names.has("generate")) return;
  const options = implementation.generate?.options;
  if (typeof options?.createDefaultOptions !== "function" || typeof options.validate !== "function") {
    throw new Error("Plugin Generate options are missing");
  }
  if (options.format !== formatId) {
    throw new Error(`Plugin Generate options belong to ${options.format}, not ${formatId}`);
  }
}
