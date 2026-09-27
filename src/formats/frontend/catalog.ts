import { SELECTED_PLUGIN_MANIFESTS } from "../../buildSelection";
import type {
  FormatFunctionId,
  FormatId,
  PluginManifest,
  TargetKind,
} from "./manifests.generated";

export type {
  FormatFunctionId,
  FormatId,
  PluginId,
  PluginManifest,
  TargetShape,
} from "./manifests.generated";

/**
 * The Functions this build knows, derived from the selected plugins' generated
 * manifests (`plugins/formats/<id>/plugin.json`, ADR-0155). A Function is
 * `<formatId>.<name>`: its format owns it and its name alone decides which
 * build group compiles it. Nothing here enumerates a format, and nothing is
 * learned from native bytes at runtime.
 */
export type FormatBuildGroup = "inspect" | "query" | "generate";

/** Every selected plugin's Functions, once each, in `open.order` then manifest order. */
export const SELECTED_FORMAT_FUNCTION_IDS: readonly FormatFunctionId[] = Object.freeze([
  ...new Set(SELECTED_PLUGIN_MANIFESTS.flatMap(
    (manifest): readonly FormatFunctionId[] => manifest.functions,
  )),
]);

const KNOWN_FUNCTION_IDS: ReadonlySet<string> = new Set(SELECTED_FORMAT_FUNCTION_IDS);

export function isKnownFormatFunctionId(value: unknown): value is FormatFunctionId {
  return typeof value === "string" && KNOWN_FUNCTION_IDS.has(value);
}

/** The `<formatId>` of `<formatId>.<name>`; format identifiers contain no dot. */
export function formatIdOfFunction(functionId: string): string {
  const dot = functionId.indexOf(".");
  return dot < 0 ? "" : functionId.slice(0, dot);
}

/** The `<name>` of `<formatId>.<name>`. */
export function formatFunctionName(functionId: string): string {
  const dot = functionId.indexOf(".");
  return dot < 0 ? functionId : functionId.slice(dot + 1);
}

export const PLUGIN_CAPABILITY_NAMES = Object.freeze([
  "open", "metadataPreview", "dataPreview", "query", "generate",
] as const);
export type PluginCapabilityName = typeof PLUGIN_CAPABILITY_NAMES[number];

/**
 * The manifest capability that owns one Function: Open owns `open` and
 * `recognize`; Data Preview, Query and Generate own their namesakes; every
 * other Function is a metadata read owned by Metadata Preview.
 */
export function formatFunctionCapability(functionId: string): PluginCapabilityName {
  switch (formatFunctionName(functionId)) {
    case "open":
    case "recognize": return "open";
    case "preview": return "dataPreview";
    case "query": return "query";
    case "generate": return "generate";
    default: return "metadataPreview";
  }
}

/** `query` and `generate` compile with their build groups; every other name inspects. */
export function formatFunctionBuildGroup(functionId: string): FormatBuildGroup {
  const name = formatFunctionName(functionId);
  return name === "query" ? "query" : name === "generate" ? "generate" : "inspect";
}

/** `<formatId>.<name>` when a selected plugin declares it, otherwise null. */
export function formatFunctionId(formatId: string, name: string): FormatFunctionId | null {
  const functionId = `${formatId}.${name}`;
  return isKnownFormatFunctionId(functionId) ? functionId : null;
}

/** The first selected plugin, by `open.order`, of one format. */
export function selectedManifestForFormat(formatId: string): PluginManifest | undefined {
  return SELECTED_PLUGIN_MANIFESTS.find((manifest) => manifest.formatId === formatId);
}

/** The first selected plugin, by `open.order`, that presents one target kind. */
export function selectedManifestForTargetKind(targetKind: string): PluginManifest | undefined {
  return SELECTED_PLUGIN_MANIFESTS.find((manifest) => manifest.targetKind === targetKind);
}

export function selectedManifestForPlugin(pluginId: string): PluginManifest | undefined {
  return SELECTED_PLUGIN_MANIFESTS.find((manifest) => manifest.id === pluginId);
}

export function targetKindOfFormat(formatId: string): TargetKind | undefined {
  return selectedManifestForFormat(formatId)?.targetKind;
}

export function formatIdOfTargetKind(targetKind: string): FormatId | undefined {
  return selectedManifestForTargetKind(targetKind)?.formatId;
}

/** The target kind whose built format owns this Function. */
export function ownerTargetKindOfFunction(functionId: string): TargetKind | undefined {
  return targetKindOfFormat(formatIdOfFunction(functionId));
}

/**
 * The one prerequisite rule left after ADR-0155: a declared Open requires its
 * format's Recognize. Returns the missing Function, if any.
 */
export function missingFunctionPrerequisite(
  declared: readonly string[],
): string | null {
  const names = new Set(declared);
  for (const functionId of declared) {
    if (formatFunctionName(functionId) !== "open") continue;
    const recognize = `${formatIdOfFunction(functionId)}.recognize`;
    if (!names.has(recognize)) return recognize;
  }
  return null;
}
