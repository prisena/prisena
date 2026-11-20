import { BUILD_REMOTE_SOURCES, SELECTED_PLUGIN_MANIFESTS } from "../../buildSelection";
import { isMessageKey, type MessageKey } from "../../i18n";
import {
  selectedManifestForFormat,
  selectedManifestForTargetKind,
  type PluginManifest,
} from "./catalog";

/**
 * Per-target presentation read from the selected plugins' manifests
 * (`open.label`, `open.hint`, `open.icon`, `open.order`, `open.picker`).
 * Every selected plugin is presented: through its own frontend module, or,
 * without one, through the generic Inspection Document path (ADR-0155 P5).
 */
export function presentedPluginManifests(): readonly PluginManifest[] {
  return SELECTED_PLUGIN_MANIFESTS;
}

/** One Open entry per presented format: its first plugin by `open.order`. */
export function openableFormatManifests(): readonly PluginManifest[] {
  const formats = new Set<string>();
  return presentedPluginManifests().filter((manifest) => {
    if (formats.has(manifest.formatId)) return false;
    formats.add(manifest.formatId);
    return true;
  });
}

/** Presentation eligibility only; the Host still validates the selected source authority. */
export function opensLocalFile(manifest: {
  readonly open: { readonly picker: string };
  readonly sources: readonly string[];
} | undefined): boolean {
  return manifest?.open.picker === "file" && manifest.sources.includes("localFile");
}

export function opensRemoteRangeFile(manifest: {
  readonly open: { readonly picker: string };
  readonly sources: readonly string[];
} | undefined): boolean {
  return BUILD_REMOTE_SOURCES && manifest?.open.picker === "file" && manifest.sources.includes("remoteRange");
}

/** The selected declarations' name hints. Remote Open still verifies the file. */
export function remoteRangeFileFormats(name?: string): readonly PluginManifest[] {
  const normalized = name?.toLowerCase();
  const seen = new Set<string>();
  return presentedPluginManifests().filter((manifest) => {
    if (!opensRemoteRangeFile(manifest) || seen.has(manifest.formatId)
      || (normalized !== undefined && !manifest.fileExtensions.some((extension) => normalized.endsWith(extension)))) return false;
    seen.add(manifest.formatId);
    return true;
  });
}

function messageKey(value: string | undefined): MessageKey | null {
  return value !== undefined && isMessageKey(value) ? value : null;
}

/** The manifest's name for a target kind, e.g. "Parquet file"; null for an unselected target. */
export function targetKindLabelKey(targetKind: string): MessageKey | null {
  return messageKey(selectedManifestForTargetKind(targetKind)?.open.label);
}

/** The manifest's name for a format's targets. */
export function formatLabelKey(formatId: string): MessageKey | null {
  return messageKey(selectedManifestForFormat(formatId)?.open.label);
}

/** The manifest's hint for what a format's Open binds, e.g. its extensions. */
export function formatHintKey(formatId: string): MessageKey | null {
  return messageKey(selectedManifestForFormat(formatId)?.open.hint);
}
