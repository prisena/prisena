import { SEMANTIC_MARK_BY_ID, WORKBENCH_ICON_BINDINGS, type SemanticMark } from "../../generated/semanticMarks";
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
 * Tone follows the icon: an icon that names a structural level (the file, its
 * data, schema, Row Group, Column Chunk, Page) lends that level's tone to the
 * card, tile, crumb or Outline row that draws it, exactly as the Parquet pages
 * paired them before the generic renderer. An icon naming no level leaves the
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

/** The structural level an icon names. */
export type DocumentLevel = "file" | "data" | "dataFile" | "schema" | "rowGroup" | "columnChunk" | "page";

const LEVEL_BY_ICON: Partial<Readonly<Record<WorkbenchIconName, DocumentLevel>>> = {
  parquet: "file",
  csvFile: "file",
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
  rowGroup: "rowGroup",
  columnChunk: "columnChunk",
  columns: "columnChunk",
  page: "page",
  pageData: "page",
  pageDataV1: "page",
  pageDataV2: "page",
  pageDictionary: "page",
  pageIndex: "page",
  pageUnknown: "page",
  introspect: "page",
};

/** The level an icon names, or null for a Shell icon that names none. */
export function iconLevel(icon: WorkbenchIconName | null): DocumentLevel | null {
  return icon === null ? null : LEVEL_BY_ICON[icon] ?? null;
}

const CARD_TONE: Readonly<Record<DocumentLevel, OverviewDetailTone>> = {
  file: "file",
  data: "data",
  dataFile: "data",
  schema: "schema",
  rowGroup: "row-group",
  columnChunk: "column",
  page: "page",
};

const METRIC_TONE: Readonly<Record<DocumentLevel, OverviewMetricTone>> = {
  file: "file",
  data: "data",
  dataFile: "data-file",
  schema: "schema",
  rowGroup: "row-group",
  columnChunk: "column",
  page: "page",
};

/** An Outline row's tone: the kinds `panes.css` colours. */
export type DocumentOutlineTone = "file" | "results" | "schema" | "row-group" | "column-chunk" | "page";

const OUTLINE_TONE: Readonly<Record<DocumentLevel, DocumentOutlineTone>> = {
  file: "file",
  data: "results",
  dataFile: "file",
  schema: "schema",
  rowGroup: "row-group",
  columnChunk: "column-chunk",
  page: "page",
};

/** A Structural Breadcrumb's tone for a document page. */
export type DocumentCrumbTone = "file" | "data" | "data-file" | "schema" | "row-group" | "column-chunk" | "page";

const CRUMB_TONE: Readonly<Record<DocumentLevel, DocumentCrumbTone>> = {
  file: "file",
  data: "data",
  dataFile: "data-file",
  schema: "schema",
  rowGroup: "row-group",
  columnChunk: "column-chunk",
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
  tones: Readonly<Record<DocumentLevel, Tone>>,
): DocumentVisual<Tone> {
  const icon = boundIcon(name);
  if (icon === null) return fallback;
  const level = iconLevel(icon);
  return { icon, tone: level === null ? fallback.tone : tones[level] };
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
  return { icon, tone: level === null ? "page" : OUTLINE_TONE[level] };
}

/** A document crumb's icon and tone, `page` when its page names none. */
export function crumbVisual(name: string | null | undefined): DocumentVisual<DocumentCrumbTone> {
  return visual(name, { icon: "page", tone: "page" }, CRUMB_TONE);
}
