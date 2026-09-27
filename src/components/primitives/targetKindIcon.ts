import { WORKBENCH_ICON_BINDINGS } from "../../generated/semanticMarks";
import {
  selectedManifestForFormat,
  selectedManifestForTargetKind,
} from "../../formats/frontend/catalog";
import type { WorkbenchIconName } from "./WorkbenchIcon";

function isWorkbenchIconName(value: string): value is WorkbenchIconName {
  return Object.hasOwn(WORKBENCH_ICON_BINDINGS, value);
}

function iconName(value: string | undefined): WorkbenchIconName {
  return value !== undefined && isWorkbenchIconName(value) ? value : "dataFile";
}

/**
 * Which glyph stands for a target kind: its plugin manifest's `open.icon`,
 * decided once for every surface — the header, breadcrumb, Tab strip and
 * Outline. A target no selected plugin names, or an icon the Semantic Mark
 * Registry does not bind, draws the neutral data-file mark rather than
 * another format's emblem.
 */
export function targetKindIcon(targetKind: string): WorkbenchIconName {
  return iconName(selectedManifestForTargetKind(targetKind)?.open.icon);
}

/** The same glyph, for surfaces that know a format rather than a target kind. */
export function formatIcon(formatId: string): WorkbenchIconName {
  return iconName(selectedManifestForFormat(formatId)?.open.icon);
}
