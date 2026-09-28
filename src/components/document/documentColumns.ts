import type { Formatters } from "../../format";
import type { useI18n } from "../../i18n";
import type { DocumentColumnTone, DocumentValue } from "../../types";
import type { VirtualColumnTone } from "../table/VirtualTable";
import { clamp } from "../../shared/math";
import { boundMark } from "./documentIcons";
import { documentValueText } from "./documentValues";

/**
 * Starting widths for a document table's columns, measured from what they
 * hold: a column is as wide as its label and the words of its first cells,
 * within a floor and a cap, so a byte count does not take a path's width and
 * a wide table shows more of itself before it scrolls. The reader can still
 * resize any column; this only chooses where it starts.
 */

/** Cells a column's width is estimated from. */
export const WIDTH_SAMPLE_CELLS = 400;
/** The narrowest column a table starts with. */
const MINIMUM_WIDTH = 72;

/** An approximate character count of one value as drawn: its words, and a glyph's room. */
function drawnCharacters(value: DocumentValue, t: ReturnType<typeof useI18n>["t"], formats: Formatters): number {
  let characters = [...documentValueText(value, t, formats)].length;
  if (value.kind === "text" && boundMark(value.mark) !== null) characters += 4;
  if (value.kind === "link" && (value.icon !== undefined || value.mark !== undefined)) characters += 3;
  // A way into another page ends in its drill chevron, which the cell must hold
  // too, or "Row Group #10" is cut to "Row Group #10…" beside a column of "#9".
  if (value.kind === "link" && value.target.kind !== "rows") characters += 2;
  if (value.kind === "list") characters += value.items.length * 4;
  // A band's mark and pill, and each sort key's direction and null-placement pills.
  if (value.kind === "compressionRatio") characters += 3;
  if (value.kind === "sortOrder") characters += value.keys.length * 4;
  // A coverage's bar, a tag's padding, a type's mark, a flow's arrows.
  if (value.kind === "coverage") characters += 10;
  if (value.kind === "status" && value.tone !== "neutral") characters += 3;
  if (value.kind === "type") characters += 4;
  if (value.kind === "list" && value.joint !== undefined) characters += (value.items.length - 1) * 2;
  return characters;
}

const COLUMN_TONE: Readonly<Record<DocumentColumnTone, VirtualColumnTone>> = {
  rowGroup: "row-group",
  columnChunk: "column-chunk",
  page: "page",
  metadata: "metadata",
  encoded: "encoded",
  derived: "derived",
};

/** The tint a table column states for itself, as the virtual table names it. */
export function documentColumnTone(tone: DocumentColumnTone | undefined): VirtualColumnTone | undefined {
  return tone === undefined ? undefined : COLUMN_TONE[tone];
}

/** Pixels per drawn character, and a header's room for its sort button and resize handle. */
const CHARACTER_WIDTH = 7;
const HEADER_ROOM = 52;
const CELL_ROOM = 24;

/**
 * A starting width in pixels for one column: room for its label beside the
 * header's sort indicator, and for the first `WIDTH_SAMPLE_CELLS` of its
 * cells, each with `extra(position)` characters more (a tree's
 * indentation), capped at `maximum`.
 */
export function documentColumnWidth(
  label: string,
  cells: readonly (DocumentValue | undefined)[],
  t: ReturnType<typeof useI18n>["t"],
  formats: Formatters,
  maximum: number,
  extra: (position: number) => number = () => 0,
): number {
  let characters = 0;
  cells.slice(0, WIDTH_SAMPLE_CELLS).forEach((cell, position) => {
    if (cell !== undefined) characters = Math.max(characters, drawnCharacters(cell, t, formats) + extra(position));
  });
  const header = [...label].length * CHARACTER_WIDTH + HEADER_ROOM;
  return clamp(Math.round(Math.max(header, characters * CHARACTER_WIDTH + CELL_ROOM)), MINIMUM_WIDTH, maximum);
}
