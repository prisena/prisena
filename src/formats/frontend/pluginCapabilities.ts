import type { ComponentType, ReactNode } from "react";
import type { normalizeOverview, normalizeParquetPreview } from "../../api/decode";
import type { validateGenerationRequest } from "../../api/generatorDecode";
import type { GenerationTabPageProps } from "../../components/generator/GenerationTabPage";
import type { DataInlinePreview } from "../../components/parquet/ParquetPageViews";
import type { EvidenceRow } from "../../components/primitives/structureEvidence";
import type { PlanInspectorProjection } from "../../components/plan/PlanInspectorProjectionContext";
import type { GenerationSnapshot, InspectionPreviewScope, InspectionRoute, PluginRunRoute, PluginRunSnapshot, QueryExecutionProgress, RunTargetBinding } from "../../types";
import type { InspectionNavigationLabels } from "../../components/workbench/inspectionNavigationModel";
import type { FormatGeneratorContribution } from "../generator/types";
import type { FormatFilePresentationInput, Translate } from "./types";
import type { FormatFrontendModule, FormatFunctionId } from "./types";
import type { parquetMetadataDecoders } from "./parquetCapabilityDecoders";

export const PLUGIN_CAPABILITY_NAMES = Object.freeze([
  "open", "metadataPreview", "dataPreview", "query", "generate",
] as const);
export type PluginCapabilityName = typeof PLUGIN_CAPABILITY_NAMES[number];

export interface PluginRunPresentation {
  page: PluginRunRoute;
  run: PluginRunSnapshot;
  tabId: string;
  onNavigate(route: InspectionRoute): void;
}

export interface PluginRunResultPresentation {
  run: PluginRunSnapshot;
  sourceName: string;
  tabId: string;
  scrollTop: number;
  onScrollTopChange(scrollTop: number): void;
}

export interface PluginRunResultView {
  rail: ReactNode;
  content: ReactNode;
}

export interface PluginRunPageDeclaration {
  /** Stable private key; the first page is the initial Run route. */
  readonly key: string;
  readonly label: (labels: InspectionNavigationLabels) => string;
  readonly labelInQuickAccess: (t: Translate) => string;
  readonly heightMode?: "flow" | "fill";
}

export interface PluginQueryDecodeContext {
  readonly runId: string;
  readonly workerJobId: string;
  readonly durationMs: number;
  readonly sql: string;
  readonly targetBinding: RunTargetBinding;
}

export interface PluginOpenLoadingPresentation {
  phase: string;
  message: string;
  state: "queued" | "running" | "canceling" | "failed";
}

/** Typed Parquet contributions; the other formats keep their existing adapter. */
export interface ParquetPluginCapabilities {
  open: {
    decode: typeof normalizeOverview;
    readonly resultSchemaVersion: string;
    render(input: FormatFilePresentationInput): ReactNode;
    renderLoading: ComponentType<PluginOpenLoadingPresentation>;
  };
  metadataPreview?: {
    decode: typeof parquetMetadataDecoders;
    render(input: FormatFilePresentationInput): ReactNode;
  };
  dataPreview?: {
    decode: typeof normalizeParquetPreview;
    render: typeof DataInlinePreview;
    renderLoading: ComponentType<{ scope: InspectionPreviewScope }>;
  };
  query?: {
    readonly pages: readonly PluginRunPageDeclaration[];
    /** Exact subset this immutable result actually offers, in presentation order. */
    offeredPages(result: unknown): readonly string[];
    decode(payload: unknown, context: PluginQueryDecodeContext): unknown;
    render(input: PluginRunPresentation): ReactNode;
    renderResult(input: PluginRunResultPresentation): PluginRunResultView;
    evidenceRows(run: PluginRunSnapshot, t: Translate): readonly EvidenceRow[];
    renderOutlineDetail?(run: PluginRunSnapshot, page: PluginRunRoute,
      selection: PlanInspectorProjection | null): ReactNode;
    renderLoading: ComponentType<{ progress: QueryExecutionProgress }>;
  };
  generate?: {
    decode: typeof validateGenerationRequest;
    /** May be a deferred wrapper; its declaration stays synchronous. */
    render: ComponentType<GenerationTabPageProps>;
    renderLoading: ComponentType<{ snapshot: GenerationSnapshot }>;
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

const admittedRunPages = new WeakMap<object, {
  readonly contribution: NonNullable<ParquetPluginCapabilities["query"]>;
  readonly keys: readonly string[];
}>();

/** Decode-time admission and one immutable page decision per delivered result. */
export function admitOfferedRunPages(
  contribution: NonNullable<ParquetPluginCapabilities["query"]>,
  result: unknown,
): readonly string[] {
  const key = typeof result === "object" && result !== null ? result : null;
  const cached = key ? admittedRunPages.get(key) : undefined;
  if (cached) {
    if (cached.contribution !== contribution) throw new Error("Run pages changed producer");
    return cached.keys;
  }
  const offered = contribution.offeredPages(result);
  const declared = new Set(contribution.pages.map(page => page.key));
  if (!Array.isArray(offered) || offered.length === 0 || offered.length > 16
    || new Set(offered).size !== offered.length
    || offered.some(key => typeof key !== "string" || !declared.has(key))) {
    throw new Error("Plugin Query offered an invalid Run page list");
  }
  const keys = Object.freeze([...offered]);
  if (key) admittedRunPages.set(key, { contribution, keys });
  return keys;
}

/** The generator binds source facts to typed code; it never creates capabilities. */
export function defineParquetPlugin(
  declaration: ParquetPluginDeclaration,
  frontend: FormatFrontendModule,
  contributions: ParquetPluginCapabilities,
): CompiledParquetPlugin {
  const renderFile = (input: FormatFilePresentationInput): ReactNode => {
    if (input.route.kind !== "parquetFile") {
      throw new Error("A Parquet plugin cannot render another format's File Route");
    }
    if (input.route.page.page === "plugin") {
      if (input.route.page.providerId !== declaration.providerId
        || !frontend.acceptPrivateFileRoute?.(input.route.page.key)
        || !frontend.renderFile) {
        throw new Error("The Parquet plugin did not admit this private File Route");
      }
      return frontend.renderFile(input);
    }
    const render = input.route.page.page === "overview"
      ? contributions.open.render
      : contributions.metadataPreview?.render;
    if (!render) throw new Error("The Parquet plugin has no renderer for this File Route");
    return render(input);
  };
  return Object.freeze({ declaration: Object.freeze(declaration), contributions,
    frontend: Object.freeze({ ...frontend, renderFile, pluginContributions: contributions, descriptor: Object.freeze({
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
    if (name === "open" && typeof implementation.open.renderLoading !== "function") {
      throw new Error("Plugin Open loading renderer is missing");
    }
    if (name === "open" && !/^prisena-[a-z0-9-]+-open-result-v[1-9][0-9]*$/.test(
      implementation.open.resultSchemaVersion,
    )) {
      throw new Error("Plugin Open result schema version is invalid");
    }
    if (name === "dataPreview" && typeof implementation.dataPreview?.renderLoading !== "function") {
      throw new Error("Plugin data Preview loading renderer is missing");
    }
    if (name === "generate" && typeof implementation.generate?.renderLoading !== "function") {
      throw new Error("Plugin Generate loading renderer is missing");
    }
    if (name === "query" && (typeof implementation.query?.offeredPages !== "function"
      || typeof implementation.query?.renderResult !== "function"
      || typeof implementation.query?.evidenceRows !== "function"
      || typeof implementation.query?.renderLoading !== "function")) {
      throw new Error("Plugin Query pages, Tool or loading renderer is missing");
    }
    if (name === "query") {
      const pages = implementation.query?.pages;
      if (!Array.isArray(pages) || pages.length === 0 || pages.length > 16
        || new Set(pages.map(page => page?.key)).size !== pages.length
        || pages.some(page => !/^[a-z][a-z0-9-]{0,63}$/.test(page?.key)
          || typeof page.label !== "function"
          || typeof page.labelInQuickAccess !== "function")) {
        throw new Error("Plugin Query Run pages are invalid");
      }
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
