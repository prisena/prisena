import {
  QUICK_LOOK_LIMITS,
  decodeQuickLookAccount,
} from "../plugins/formats/parquet/frontend/quicklook/quickLookDecode";
import type { QuickLookTranslate } from "../plugins/formats/parquet/frontend/quicklook/quickLookModel";
import type {
  QuickLookAccount,
  QuickLookCell,
  QuickLookHead,
  QuickLookLoad,
  QuickLookRequest,
  QuickLookSubject,
} from "../plugins/formats/parquet/frontend/quicklook/quickLookTypes";
import { createFormatters } from "../src/format";
import { interpolate } from "../src/i18n";
import { messages as en } from "../src/i18n";
import { operation, parquetDocument } from "./documentFixtures";

/**
 * Quick Look accounts for picture tests.
 *
 * `recordedQuickLook` replays the accounts the real Parquet Worker returned
 * for `prisena-demo.parquet` (12 Row Groups × 15 leaf Columns), decoded as the
 * renderer decodes them. The demo file is too small to fold, so the fold and
 * filter tests scale its recorded target inventory to more Row Groups and
 * apply the Worker's two states of detail (`withDetail`, the same fold and
 * filter rules as `prisena-model`'s `Projection::finish`): synthetic sizes,
 * recorded shapes.
 * Hand-built accounts (`pictureAccount`) carry numbers chosen rather than read.
 */

export function recordedQuickLook(request: QuickLookRequest): QuickLookAccount {
  return decodeQuickLookAccount(parquetDocument.projection(
    operation("parquet.quick-look", { subject: request.subject, detail: request.detail }),
  ));
}

/** The catalog and the formatters as the card's `useI18n` holds them, for the readings that print words. */
export const t: QuickLookTranslate = (key, params) => interpolate(en[key], params);
export const formats = createFormatters("en");

export function load(
  bytes: number,
  records: number | null,
  leaves: number,
  deleteRecords: number | null = null,
): QuickLookLoad {
  return { bytes, records, deleteRecords, leaves };
}

export function head(
  key: string,
  label: string,
  value: QuickLookLoad,
  folded: number | null = null,
): QuickLookHead {
  return { key, label, short: label, load: value, identity: null, folded };
}

export function cell(row: number, column: number, value: QuickLookLoad): QuickLookCell {
  return { row, column, load: value, identity: null, flags: [] };
}

/** A target account in the Parquet words that draws nothing until a test hands it axes. */
export function pictureAccount(overrides: Partial<QuickLookAccount> = {}): QuickLookAccount {
  return {
    subject: { kind: "target" },
    detail: "folded",
    rowKind: "rowGroup",
    columnKind: "column",
    rowsNative: true,
    columnsNative: true,
    leafKind: "page",
    recordWord: "values",
    rows: [],
    columns: [],
    cells: [],
    layout: null,
    coverage: { kind: "notApplicable", reason: "a page has no members to cross" },
    provenance: "accountDerived",
    notes: [],
    ...overrides,
  };
}

const EMPTY_LOAD: QuickLookLoad = { bytes: 0, records: 0, deleteRecords: 0, leaves: 0 };

function sumLoads(loads: readonly QuickLookLoad[]): QuickLookLoad {
  return loads.reduce<QuickLookLoad>((total, load) => ({
    bytes: total.bytes + load.bytes,
    records: total.records === null || load.records === null ? null : total.records + load.records,
    deleteRecords: total.deleteRecords === null || load.deleteRecords === null
      ? null : total.deleteRecords + load.deleteRecords,
    leaves: total.leaves + load.leaves,
  }), EMPTY_LOAD);
}

function leafTotal(cells: readonly QuickLookCell[]): number {
  return cells.reduce((total, cell) => total + cell.load.leaves, 0);
}

/**
 * The recorded target inventory (`all`) with `rowGroups` Row Groups: Row
 * Group `n` repeats recorded Row Group `n % 12`, under its own identity.
 */
export function syntheticTargetInventory(rowGroups: number): QuickLookAccount {
  const recorded = recordedQuickLook({ subject: { kind: "target" }, detail: "all" });
  const source = recorded.rows.length;
  const rows: QuickLookHead[] = Array.from({ length: rowGroups }, (_, rowGroup) => {
    const like = recorded.rows[rowGroup % source]!;
    return {
      ...like,
      key: `rowGroup:${rowGroup}`,
      label: String(rowGroup),
      short: `rg${rowGroup}`,
      identity: { kind: "parquetRowGroup", rowGroup },
    };
  });
  const cells: QuickLookCell[] = Array.from({ length: rowGroups }, (_, rowGroup) => (
    recorded.cells.filter((cell) => cell.row === rowGroup % source).map((cell) => ({
      ...cell,
      row: rowGroup,
      identity: cell.identity?.kind === "parquetColumnChunk"
        ? { ...cell.identity, rowGroup }
        : cell.identity,
    }))
  )).flat();
  const columns = recorded.columns.map((column, at) => ({
    ...column,
    load: sumLoads(cells.filter((cell) => cell.column === at).map((cell) => cell.load)),
  }));
  return {
    ...recorded,
    detail: "all",
    rows,
    columns,
    cells,
    coverage: { kind: "complete", leaves: leafTotal(cells) },
  };
}

function foldAxis(total: number, limit: number): number[][] {
  if (total <= limit) return Array.from({ length: total }, (_, index) => [index]);
  return Array.from({ length: limit }, (_, index) => {
    const from = Math.floor((index * total) / limit);
    const to = Math.floor(((index + 1) * total) / limit);
    return Array.from({ length: to - from }, (_, step) => from + step);
  });
}

function foldedHead(
  heads: readonly QuickLookHead[],
  members: readonly number[],
  axis: "rows" | "columns",
): QuickLookHead {
  const covered = members.map((at) => heads[at]!);
  const first = covered[0]!;
  const last = covered[covered.length - 1]!;
  if (covered.length === 1) return first;
  const label = axis === "rows" ? `${first.label}–${last.label}` : `${first.label} … ${last.label}`;
  return {
    key: `${axis}:${members[0]}-${members[members.length - 1]}`,
    label,
    short: label,
    load: sumLoads(covered.map((head) => head.load)),
    identity: null,
    folded: covered.length,
  };
}

function withRowFilter(inventory: QuickLookAccount, subject: QuickLookSubject): QuickLookAccount {
  const asked = subject.kind === "target" ? subject.rowFilter?.trim() ?? "" : "";
  if (asked === "") return { ...inventory, subject };
  const needle = asked.toLocaleLowerCase();
  const moved = new Map<number, number>();
  const kept = inventory.rows.filter((row, at) => {
    if (!row.label.toLocaleLowerCase().includes(needle)) return false;
    moved.set(at, moved.size);
    return true;
  });
  const cells = inventory.cells.flatMap((cell) => {
    const row = moved.get(cell.row);
    return row === undefined ? [] : [{ ...cell, row }];
  });
  const measured = (heads: readonly QuickLookHead[], axis: (cell: QuickLookCell) => number) => (
    heads.map((head, at) => ({
      ...head,
      load: sumLoads(cells.filter((cell) => axis(cell) === at).map((cell) => cell.load)),
    }))
  );
  const occupied = new Set(inventory.cells.map((cell) => `${cell.row}|${cell.column}`));
  return {
    ...inventory,
    subject,
    rows: measured(kept, (cell) => cell.row),
    columns: measured(inventory.columns, (cell) => cell.column),
    cells,
    rowFilter: { text: asked, matched: kept.length, of: inventory.rows.length },
    scale: { load: sumLoads(inventory.cells.map((cell) => cell.load)), crossings: occupied.size },
    coverage: { kind: "complete", leaves: leafTotal(cells) },
  };
}

/**
 * One inventory in the state of detail a request asks for, by the Worker's
 * fold and filter rules. No test asks for a whole layer past its bounds, so
 * the refusal is not mirrored here.
 */
export function withDetail(whole: QuickLookAccount, request: QuickLookRequest): QuickLookAccount {
  const inventory = withRowFilter(whole, request.subject);
  if (request.detail === "all") return { ...inventory, detail: "all" };
  const rowFolds = foldAxis(inventory.rows.length, QUICK_LOOK_LIMITS.foldedRows);
  const columnFolds = foldAxis(inventory.columns.length, QUICK_LOOK_LIMITS.foldedColumns);
  const source = new Map<string, QuickLookCell>();
  for (const cell of inventory.cells) source.set(`${cell.row}|${cell.column}`, cell);
  const cells: QuickLookCell[] = [];
  for (const [row, rowMembers] of rowFolds.entries()) {
    for (const [column, columnMembers] of columnFolds.entries()) {
      const covered = rowMembers.flatMap((from) => columnMembers.flatMap((to) => {
        const cell = source.get(`${from}|${to}`);
        return cell === undefined ? [] : [cell];
      }));
      if (covered.length === 0) continue;
      const one = covered.length === 1 && rowMembers.length === 1 && columnMembers.length === 1
        ? covered[0] : null;
      cells.push({
        row,
        column,
        load: sumLoads(covered.map((cell) => cell.load)),
        identity: one?.identity ?? null,
        flags: [...new Set(covered.flatMap((cell) => cell.flags))],
      });
    }
  }
  const rows = rowFolds.map((members) => foldedHead(inventory.rows, members, "rows"));
  const columns = columnFolds.map((members) => foldedHead(inventory.columns, members, "columns"));
  const note = (total: number, drawn: number, word: string) => (
    total > drawn ? [`${total} ${word} folded into ${drawn} ranges`] : []
  );
  return {
    ...inventory,
    detail: "folded",
    rows,
    columns,
    cells,
    coverage: { kind: "complete", leaves: leafTotal(cells) },
    notes: [
      ...note(inventory.rows.length, rows.length, "Row Groups"),
      ...note(inventory.columns.length, columns.length, "columns"),
      ...inventory.notes,
    ],
  };
}

/** A target of `rowGroups` Row Groups in one state of detail. */
export function syntheticTargetAccount(rowGroups: number, request: QuickLookRequest): QuickLookAccount {
  return withDetail(syntheticTargetInventory(rowGroups), request);
}
