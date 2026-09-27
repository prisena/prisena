import type { ComponentType } from "react";
import type { validateGenerationRequest } from "../../api/generatorDecode";
import type { GenerationTabPageProps } from "../../components/generator/GenerationTabPage";
import type { AnyFormatGeneratorContribution } from "../generator/types";
import type { FormatFrontendModule } from "./types";
import type {
  FormatFunctionId,
  FormatId,
  PluginManifest,
  TargetKind,
  TargetShape,
} from "./manifests.generated";

import { PLUGIN_CAPABILITY_NAMES, type PluginCapabilityName } from "./catalog";

export { PLUGIN_CAPABILITY_NAMES, type PluginCapabilityName } from "./catalog";

/**
 * What one compiled plugin contributes beyond its Inspection Document. Open,
 * metadata pages, data rows and Query are all presented from the document
 * and the shared Run pages (ADR-0155 decisions 4 and 5); only Generate needs
 * a contribution, because its options are the plugin's own.
 */
export interface PluginCapabilities {
  generate?: {
    decode: typeof validateGenerationRequest;
    /** May be a deferred wrapper; its declaration stays synchronous. */
    render: ComponentType<GenerationTabPageProps>;
    /** The Generator options of this plugin's own format. */
    options: AnyFormatGeneratorContribution;
  };
}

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

/** Declaration checks do not invoke a renderer, source read or Job. */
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
  const generate = implementation.generate;
  if (names.has("generate") !== (generate !== undefined)) {
    throw new Error("Plugin generate declaration has no matching implementation");
  }
  if (generate === undefined) return;
  if (typeof generate.decode !== "function" || typeof generate.render !== "function") {
    throw new Error("Plugin Generate contribution is incomplete");
  }
  const options = generate.options;
  if (typeof options?.createDefaultOptions !== "function" || typeof options.validate !== "function") {
    throw new Error("Plugin Generate options are missing");
  }
  if (options.format !== formatId) {
    throw new Error(`Plugin Generate options belong to ${options.format}, not ${formatId}`);
  }
}
