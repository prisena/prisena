import {
  QUICK_LOOK_LIMITS,
  normalizeQuickLookAccount,
} from "../src/components/quicklook/quickLookDecode";
import type {
  QuickLookAccount,
  QuickLookCell,
  QuickLookHead,
  QuickLookLoad,
  QuickLookRequest,
  QuickLookSubject,
} from "../src/components/quicklook/quickLookTypes";
import { operation, parquetDocument } from "./documentFixtures";

/**
 * Quick Look accounts for picture tests.
 *
 * `recordedQuickLook` replays the accounts the real Parquet Worker returned
 * for `prisena-demo.parquet` (12 Row Groups × 15 leaf Columns), decoded as the
 * renderer decodes them. The demo file is too small to fold, so the fold,
 * refusal and filter tests scale its recorded target inventory to more Row
 * Groups and apply the Worker's two states of detail (`withDetail`, the same
 * rules as `prisena-model`'s `Projection::finish`): synthetic sizes, recorded
 * shapes.
 */

export function recordedQuickLook(request: QuickLookRequest): QuickLookAccount {
  return normalizeQuickLookAccount(parquetDocument.projection(
    operation("parquet.quick-look", { subject: request.subject, detail: request.detail }),
  ));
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

/** One inventory in the state of detail a request asks for, by the Worker's rules. */
export function withDetail(whole: QuickLookAccount, request: QuickLookRequest): QuickLookAccount {
  const inventory = withRowFilter(whole, request.subject);
  if (request.detail === "all") {
    const refusal = (axis: string, attempted: number, limit: number): QuickLookAccount => ({
      ...inventory, detail: "all", rows: [], columns: [], cells: [],
      coverage: { kind: "notRetained", axis, attempted, limit },
    });
    if (inventory.rows.length > QUICK_LOOK_LIMITS.allRows) {
      return refusal("Row Groups", inventory.rows.length, QUICK_LOOK_LIMITS.allRows);
    }
    if (inventory.columns.length > QUICK_LOOK_LIMITS.allColumns) {
      return refusal("columns", inventory.columns.length, QUICK_LOOK_LIMITS.allColumns);
    }
    if (inventory.cells.length > QUICK_LOOK_LIMITS.allCells) {
      return refusal("cells", inventory.cells.length, QUICK_LOOK_LIMITS.allCells);
    }
    return { ...inventory, detail: "all" };
  }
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
        ...(one?.nestedCount ? { nestedCount: one.nestedCount } : {}),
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
