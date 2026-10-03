import type { Formatters } from "../../format";
import type { useI18n } from "../../i18n";
import type { DocumentColumnTone, DocumentValue } from "../../types";
import type { VirtualColumnTone } from "../table/VirtualTable";
import { clamp } from "../../shared/math";
import { boundMark, columnLevelTone } from "./documentIcons";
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

/**
 * The tint a table column states for itself, as the virtual table names it:
 * its evidential tone, or the palette slot of the declared level it names (a
 * level no selected plugin declares draws no tint).
 */
export function documentColumnTone(
  column: { readonly tone?: DocumentColumnTone; readonly level?: string },
): VirtualColumnTone | undefined {
  return column.tone ?? columnLevelTone(column.level);
}

/** A virtual column's `tone` property for a document column: present only when it draws one. */
export function documentColumnTint(
  column: { readonly tone?: DocumentColumnTone; readonly level?: string },
): { readonly tone?: VirtualColumnTone } {
  const tone = documentColumnTone(column);
  return tone === undefined ? {} : { tone };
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

/** The widest a compound cell starts: a long reading ends in an ellipsis there. */
export const COMPOUND_MAXIMUM_WIDTH = 280;

/**
 * A starting width for one compound cell (ADR-0156): room for its head, its
 * first line's value and its second line's values with the words around
 * them, as the widest of the first `WIDTH_SAMPLE_CELLS` rows draws them —
 * capped, so a long logical type or path yields to an ellipsis rather than
 * taking the row's width from its neighbours.
 */
export function documentCompoundWidth(
  label: string,
  parts: readonly { readonly column: number; readonly before?: string; readonly after?: string }[],
  rows: readonly (readonly DocumentValue[])[],
  t: ReturnType<typeof useI18n>["t"],
  formats: Formatters,
): number {
  const words = (value: DocumentValue, part: (typeof parts)[number]) => value.kind === "absent" ? 0
    : [...(part.before ?? "")].length + [...(part.after ?? "")].length + (part.before ? 1 : 0) + (part.after ? 1 : 0);
  let characters = 0;
  for (const cells of rows.slice(0, WIDTH_SAMPLE_CELLS)) {
    const [first, ...rest] = parts;
    const line = (items: typeof parts) => items.reduce((sum, part, index) => {
      const value = cells[part.column];
      return value === undefined ? sum : sum + drawnCharacters(value, t, formats) + words(value, part) + (index > 0 ? 2 : 0);
    }, 0);
    characters = Math.max(characters, first === undefined ? 0 : line([first]), line(rest));
  }
  const header = [...label].length * CHARACTER_WIDTH + HEADER_ROOM;
  return clamp(Math.round(Math.max(header, characters * CHARACTER_WIDTH + CELL_ROOM)), MINIMUM_WIDTH, COMPOUND_MAXIMUM_WIDTH);
}
