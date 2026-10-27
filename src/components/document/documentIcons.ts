import { SELECTED_PLUGIN_MANIFESTS } from "../../buildSelection";
import { SEMANTIC_MARK_BY_ID, WORKBENCH_ICON_BINDINGS, type SemanticMark } from "../../generated/semanticMarks";
import type { DocumentByteTone } from "../../types";
import { isLevelTone, levelTone, type LevelTone } from "../primitives/levelTone";
import type { OverviewDetailTone } from "../primitives/OverviewDetailCard";
import type { OverviewMetricTone } from "../primitives/OverviewMetrics";
import type { WorkbenchIconName } from "../primitives/WorkbenchIcon";

/**
 * How an Inspection Document's drawn slots become the Workbench's marks.
 *
 * A document names Workbench icons (`bindings/workbench.json` names) on its
 * pages, blocks, rows, tree and outline nodes and links, and Semantic Mark
 * IDs on text values and links (ADR-0098: the Adapter classified the fact,
 * the Workbench only draws it). Both are presentation. The decoder holds them
 * to their patterns; this module decides whether this build binds one, and a
 * name or id it does not bind resolves to the kind's default — a card's usual
 * icon, a page's `page`, or no glyph at all — and never throws.
 *
 * Tone follows the icon: an icon that names a level lends that level's tone
 * to the card, tile, crumb or Outline row that draws it. The Workbench's own
 * levels are what every target has — the file (a selected plugin's target
 * icon), its data, a data file, its schema and a document page. A plugin's
 * structural levels are its declaration's (`levels` in its `plugin.json`,
 * such as Parquet's Row Group, Column Chunk and Page): the first takes the
 * first palette slot, `level-1`, and so on. An icon naming no level leaves the
 * surface its own default tone.
 */

/** A Workbench icon name this build binds, else null. */
export function boundIcon(name: string | null | undefined): WorkbenchIconName | null {
  return typeof name === "string" && Object.hasOwn(WORKBENCH_ICON_BINDINGS, name)
    ? name as WorkbenchIconName
    : null;
}

/** A Semantic Mark this build's registry holds, else null. */
export function boundMark(id: string | null | undefined): SemanticMark | null {
  return typeof id === "string" && Object.hasOwn(SEMANTIC_MARK_BY_ID, id) ? SEMANTIC_MARK_BY_ID[id]! : null;
}

/**
 * The mark that names each part of a byte view (ADR-0178), drawn in the
 * part's byte tone wherever the part is named — a page's preview of its
 * bytes, its Bytes page and the Selected bytes Tool: a header read field by
 * field; how values nest and which are present, by the field cardinalities
 * those levels record; the values; a dictionary's entries; and bytes no
 * decoder tells apart, which are drawn as bytes.
 */
export const BYTE_PART_ICONS: Readonly<Record<DocumentByteTone, WorkbenchIconName>> = {
  header: "byteHeader",
  structure: "fieldRepeated",
  presence: "fieldOptional",
  values: "byteValues",
  dictionary: "byteDictionary",
  opaque: "bytes",
};

/** The Workbench's own levels: what every target has. */
type WorkbenchLevel = "file" | "data" | "dataFile" | "schema" | "page";

/** The level an icon names: one of the Workbench's own, or a plugin-declared level's slot. */
export type DocumentLevel = WorkbenchLevel | LevelTone;

const WORKBENCH_LEVEL_BY_ICON: Partial<Readonly<Record<WorkbenchIconName, WorkbenchLevel>>> = {
  evidence: "file",
  dataFile: "dataFile",
  results: "data",
  preview: "data",
  query: "data",
  arrow: "data",
  schema: "schema",
  fieldRequired: "schema",
  fieldOptional: "schema",
  fieldRepeated: "schema",
  page: "page",
};

type LevelManifest = Pick<(typeof SELECTED_PLUGIN_MANIFESTS)[number], "open" | "levels">;

/**
 * The levels the selected plugins' declarations name: a target-specific icon
 * is the file; reusing a Workbench icon as a target preserves its own level.
 * Each icon of a declared level takes that level's slot over the Workbench's
 * own reading of it (Parquet's Page level claims `page`).
 * The generator holds an icon to one slot across plugins.
 */
export function declaredIconLevels(
  manifests: readonly LevelManifest[] = SELECTED_PLUGIN_MANIFESTS,
): ReadonlyMap<string, DocumentLevel> {
  const levels = new Map<string, DocumentLevel>(Object.entries(WORKBENCH_LEVEL_BY_ICON));
  for (const manifest of manifests) {
    if (!Object.hasOwn(WORKBENCH_LEVEL_BY_ICON, manifest.open.icon)) {
      levels.set(manifest.open.icon, "file");
    }
    manifest.levels.forEach((level, position) => {
      const tone = levelTone(position);
      if (tone !== null) for (const icon of level.icons) levels.set(icon, tone);
    });
  }
  return levels;
}

/**
 * The slot tone of every level id the selected plugins declare, which a table
 * column names; the generator holds an id to one slot across plugins.
 */
export function declaredLevelTones(
  manifests: readonly LevelManifest[] = SELECTED_PLUGIN_MANIFESTS,
): ReadonlyMap<string, LevelTone> {
  const tones = new Map<string, LevelTone>();
  for (const manifest of manifests) {
    manifest.levels.forEach((level, position) => {
      const tone = levelTone(position);
      if (tone !== null) tones.set(level.id, tone);
    });
  }
  return tones;
}

const LEVEL_BY_ICON = declaredIconLevels();
const LEVEL_TONE_BY_ID = declaredLevelTones();

/** The level an icon names, or null for a Shell icon that names none. */
export function iconLevel(icon: WorkbenchIconName | null): DocumentLevel | null {
  return icon === null ? null : LEVEL_BY_ICON.get(icon) ?? null;
}

/** The slot tone of a level a document's table column names, or none for a level no selected plugin declares. */
export function columnLevelTone(level: string | undefined): LevelTone | undefined {
  return level === undefined ? undefined : LEVEL_TONE_BY_ID.get(level);
}

/** A surface's tone for one level: its own for the Workbench's levels, the slot's for a declared one. */
function surfaceTone<Tone extends string>(
  level: DocumentLevel,
  tones: Readonly<Record<WorkbenchLevel, Tone>>,
): Tone | LevelTone {
  return isLevelTone(level) ? level : tones[level];
}

const CARD_TONE: Readonly<Record<WorkbenchLevel, OverviewDetailTone>> = {
  file: "file",
  data: "data",
  dataFile: "data",
  schema: "schema",
  page: "page",
};

const METRIC_TONE: Readonly<Record<WorkbenchLevel, OverviewMetricTone>> = {
  file: "file",
  data: "data",
  dataFile: "data-file",
  schema: "schema",
  page: "page",
};

/** An Outline row's tone: the kinds `panes.css` colours. */
export type DocumentOutlineTone = "file" | "results" | "schema" | "page" | LevelTone;

const OUTLINE_TONE: Readonly<Record<WorkbenchLevel, DocumentOutlineTone>> = {
  file: "file",
  data: "results",
  dataFile: "file",
  schema: "schema",
  page: "page",
};

/** A Structural Breadcrumb's tone for a document page. */
export type DocumentCrumbTone = "file" | "data" | "data-file" | "schema" | "page" | LevelTone;

const CRUMB_TONE: Readonly<Record<WorkbenchLevel, DocumentCrumbTone>> = {
  file: "file",
  data: "data",
  dataFile: "data-file",
  schema: "schema",
  page: "page",
};

/** One drawn surface's icon and tone. */
export interface DocumentVisual<Tone extends string> {
  readonly icon: WorkbenchIconName;
  readonly tone: Tone;
}

function visual<Tone extends string>(
  name: string | null | undefined,
  fallback: DocumentVisual<Tone>,
  tones: Readonly<Record<WorkbenchLevel, Tone>>,
): DocumentVisual<Tone | LevelTone> {
  const icon = boundIcon(name);
  if (icon === null) return fallback;
  const level = iconLevel(icon);
  return { icon, tone: level === null ? fallback.tone : surfaceTone(level, tones) };
}

/** A card's icon and tone: the one the document names, else the kind's default. */
export function cardVisual(
  name: string | null | undefined,
  fallback: DocumentVisual<OverviewDetailTone>,
): DocumentVisual<OverviewDetailTone> {
  return visual(name, fallback, CARD_TONE);
}

/** A metric tile's icon and tone, falling back to its block's. */
export function metricVisual(
  name: string | null | undefined,
  fallback: DocumentVisual<OverviewMetricTone>,
): DocumentVisual<OverviewMetricTone> {
  return visual(name, fallback, METRIC_TONE);
}

/** The tone a metric strip's own icon lends the tiles that name no level. */
export function metricFallback(blockIcon: string | null | undefined): DocumentVisual<OverviewMetricTone> {
  return visual(blockIcon, { icon: "evidence", tone: "file" }, METRIC_TONE);
}

/** An Outline row's icon and tone, or null when the document names none this build binds. */
export function outlineVisual(name: string | null | undefined): DocumentVisual<DocumentOutlineTone> | null {
  const icon = boundIcon(name);
  if (icon === null) return null;
  const level = iconLevel(icon);
  return { icon, tone: level === null ? "page" : surfaceTone(level, OUTLINE_TONE) };
}

/** A document crumb's icon and tone, `page` when its page names none. */
export function crumbVisual(name: string | null | undefined): DocumentVisual<DocumentCrumbTone> {
  return visual(name, { icon: "page", tone: "page" }, CRUMB_TONE);
}
