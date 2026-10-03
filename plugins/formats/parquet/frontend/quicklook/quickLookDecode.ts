/**
 * The strict decoder for one Quick Look Account (ADR-0087).
 *
 * A picture is a projection of what the Session already retained, so the
 * decoder's job is not to be lenient. The account's Rust type generated its
 * validator (closed shapes, axis words, non-negative readings, the `all`
 * bounds); this module holds it to what that schema cannot state: the bounds
 * of the account's own state of detail, UTF-8 byte bounds of verbatim
 * evidence, cells that name a row the account does not carry, folded heads on
 * an account that elides nothing, a file layout beneath the target or one
 * that does not account for the file byte by byte, and a row
 * filter whose readings disagree with the rows drawn. Every one of them
 * throws — a half-decoded account would draw a picture that looks complete
 * and is not, which is the one failure the Account Grid's coverage vocabulary
 * cannot state.
 */
import { validateWire } from "../../../../../src/api/wire";
import {
  validateQuickLookAccount,
  validateQuickLookSeedV1,
} from "../../../../../src/generated/wire/validators";
import type {
  QuickLookAccount,
  QuickLookCell,
  QuickLookDetail,
  QuickLookHead,
  QuickLookIdentity,
  QuickLookLoad,
  QuickLookRequest,
  QuickLookSubject,
} from "./quickLookTypes";

/**
 * The bounds one zero-I/O projection may publish (`prisena-model`'s
 * `QUICK_LOOK_*` constants), mirrored in `docs/ARCHITECTURE.md` "Capacity and
 * performance limits". The schema states the `all` bounds; the folded ones
 * depend on the account's own detail, and the byte bounds are UTF-8.
 */
export const QUICK_LOOK_LIMITS = {
  foldedRows: 24,
  foldedColumns: 48,
  foldedCells: 1_152,
  allRows: 2_048,
  allColumns: 256,
  allCells: 32_768,
  /** Regions one file layout may publish (ADR-0156). */
  layoutRegions: 512,
  /** UTF-8 bytes, because the field carries verbatim evidence. */
  labelBytes: 128,
  leadBytes: 64,
  /**
   * UTF-8 bytes of one row filter, which is verbatim evidence travelling the
   * other way: the reader's own text, matched against labels bounded by
   * `labelBytes`. The same bound, because a needle longer than any haystack
   * could only ever match nothing.
   */
  rowFilterBytes: 128,
} as const;

/** The three bounds the account's own state of detail is held to. */
function boundsOf(detail: QuickLookDetail): {
  rows: number;
  columns: number;
  cells: number;
} {
  return detail === "folded"
    ? {
        rows: QUICK_LOOK_LIMITS.foldedRows,
        columns: QUICK_LOOK_LIMITS.foldedColumns,
        cells: QUICK_LOOK_LIMITS.foldedCells,
      }
    : {
        rows: QUICK_LOOK_LIMITS.allRows,
        columns: QUICK_LOOK_LIMITS.allColumns,
        cells: QUICK_LOOK_LIMITS.allCells,
      };
}

const utf8 = new TextEncoder();

function fail(message: string): never {
  throw new Error(`Quick Look ${message}`);
}

function bounded(values: readonly unknown[], limit: number, label: string): void {
  if (values.length > limit) fail(`${label} carries ${values.length} items beyond its ${limit} limit`);
}

/** Verbatim evidence, bounded in the unit the contract states. */
function evidenceText(text: string, limitBytes: number, label: string): void {
  if (utf8.encode(text).length > limitBytes) fail(`${label} exceeds ${limitBytes} UTF-8 bytes`);
}

/**
 * One row filter as a subject may carry it: inside the bound the native
 * contract publishes, and non-empty once trimmed.
 *
 * The trim decides identity — `east` and `east ` are one subject — so a filter
 * that is empty after it is not a narrower subject at all, and admitting one
 * would draw the whole target under a filtered subject's key.
 */
function checkRowFilterText(text: string): void {
  evidenceText(text, QUICK_LOOK_LIMITS.rowFilterBytes, "subject row filter");
  if (text.trim().length === 0) fail("subject row filter is empty, which is not a narrower subject");
}

function checkSubject(subject: QuickLookSubject): void {
  if (subject.kind === "target" && subject.rowFilter !== undefined) checkRowFilterText(subject.rowFilter);
}

function checkIdentity(identity: QuickLookIdentity | null): void {
  // A leaf column's Schema field id is verbatim evidence — the column's own
  // dotted path — so it is bounded in the unit a label is bounded in.
  if (identity?.kind === "parquetColumn") {
    evidenceText(identity.fieldId, QUICK_LOOK_LIMITS.labelBytes, "identity Schema field id");
  }
}

function checkHead(head: QuickLookHead, axis: string, detail: QuickLookDetail): void {
  // The owner's rule (ADR-0087, Phase 7): once the reader has asked for all,
  // nothing may be elided any more. A fold on an `all` account is exactly the
  // mixed state the rule forbids, and it would draw as a head the reader has
  // no way past.
  if (head.folded !== null && detail === "all") {
    fail(`${axis} axis folds a head on an account that elides nothing`);
  }
  // A range stands for several heads, so it cannot carry one head's identity.
  // Publishing the first member's would make a fold silently openable as if it
  // were the thing it summarises.
  if (head.folded !== null && head.identity !== null) {
    fail(`${axis} range carries a single head's identity`);
  }
  checkIdentity(head.identity);
  evidenceText(head.label, QUICK_LOOK_LIMITS.labelBytes, `${axis} head label`);
  evidenceText(head.short, QUICK_LOOK_LIMITS.labelBytes, `${axis} head short label`);
}

/**
 * The null-preserving margin of a set of cells, which is what every head of a
 * narrowed account has to weigh.
 *
 * One member that declares no count makes the total unknowable rather than
 * smaller, for records and for delete records alike — the native `LoadSum`
 * rule — and the empty margin is a declared zero, because "nothing crossed
 * here" is a reading and not an absence of one.
 */
function marginOf(cells: readonly QuickLookCell[]): QuickLookLoad {
  return cells.reduce<QuickLookLoad>((total, cell) => ({
    bytes: total.bytes + cell.load.bytes,
    records: total.records === null || cell.load.records === null
      ? null
      : total.records + cell.load.records,
    deleteRecords: total.deleteRecords === null || cell.load.deleteRecords === null
      ? null
      : total.deleteRecords + cell.load.deleteRecords,
    leaves: total.leaves + cell.load.leaves,
  }), { bytes: 0, records: 0, deleteRecords: 0, leaves: 0 });
}

function sameLoad(left: QuickLookLoad, right: QuickLookLoad): boolean {
  return left.bytes === right.bytes
    && left.leaves === right.leaves
    && left.records === right.records
    && left.deleteRecords === right.deleteRecords;
}

/**
 * What the filter kept and the scale the picture is coloured on, checked
 * against the subject that asked and the rows that arrived.
 *
 * Both fields are readings of a subject the reader narrowed, so an account that
 * carried either without a filtered subject is a projection that lost track of
 * what it was asked: it would colour an unfiltered picture against a scale
 * nothing on screen is a part of.
 */
function checkRowFilter(account: QuickLookAccount): void {
  const { subject, rows, columns, cells, coverage } = account;
  const asked = subject.kind === "target" ? subject.rowFilter : undefined;
  if ((account.rowFilter === undefined) !== (account.scale === undefined)) {
    fail("row filter and scale are one reading of a narrowed subject and travel together");
  }
  if (account.rowFilter === undefined || account.scale === undefined) return;
  if (asked === undefined) fail("row filter arrived on a subject that asked for no filter");
  const { text, matched, of } = account.rowFilter;
  checkRowFilterText(text);
  if (text !== asked.trim()) fail("row filter states text the subject did not ask for");
  if (matched > of) fail("row filter matched more members than the subject has");
  // The drawn rows ARE the members that matched, one range at a time, so the
  // two readings have to agree — a picture that drew fewer than it counted
  // would be a capped account, which is the state the two-state rule forbids.
  const drawn = rows.reduce((total, row) => total + (row.folded ?? 1), 0);
  if (coverage.kind === "complete" && drawn !== matched) {
    fail("row filter counts members the drawn rows do not stand for");
  }
  // The margins rule, enforced where a filter is where it is easiest to lose:
  // a head carries no reading of its own, so every margin is the null-
  // preserving sum of the cells the account DRAWS for it.
  rows.forEach((head, at) => {
    if (!sameLoad(head.load, marginOf(cells.filter((cell) => cell.row === at)))) {
      fail("row head does not weigh the cells this account draws for it");
    }
  });
  columns.forEach((head, at) => {
    if (!sameLoad(head.load, marginOf(cells.filter((cell) => cell.column === at)))) {
      fail("column head does not weigh the cells this account draws for it");
    }
  });
  // The whole subject holds the drawn one: fewer crossings or a smaller load
  // than the picture in front of the reader would make every ratio on screen
  // larger than the table it claims to be a share of.
  const { load, crossings } = account.scale;
  if (crossings < cells.length) fail("scale crosses fewer crossings than this account draws");
  const drawnLoad = marginOf(cells);
  const holds = (whole: number | null, part: number | null): boolean =>
    whole === null || part === null || whole >= part;
  if (
    load.bytes < drawnLoad.bytes
    || load.leaves < drawnLoad.leaves
    || !holds(load.records, drawnLoad.records)
    || !holds(load.deleteRecords, drawnLoad.deleteRecords)
  ) {
    fail("scale weighs less than the rows this account draws");
  }
}

function checkAccount(account: QuickLookAccount): void {
  checkSubject(account.subject);
  // The account's own state of detail decides which bounds hold it: the folded
  // form is 24 × 48 by construction, the un-elided one is the largest picture a
  // card will draw.
  const bounds = boundsOf(account.detail);
  bounded(account.rows, bounds.rows, "row axis");
  bounded(account.columns, bounds.columns, "column axis");
  bounded(account.cells, bounds.cells, "cells");
  for (const head of account.rows) checkHead(head, "row", account.detail);
  for (const head of account.columns) checkHead(head, "column", account.detail);
  for (const cell of account.cells) {
    if (cell.row >= account.rows.length || cell.column >= account.columns.length) {
      fail("cell addresses an axis position this account does not carry");
    }
    checkIdentity(cell.identity);
  }
  // The layout is the target file's own. A layer beneath it inherits nothing,
  // so a layout arriving on one is a projection that lost track of whose
  // footer it was reading.
  if (account.layout !== null) {
    if (account.subject.kind !== "target") fail("file layout belongs to a target, not to a layer beneath it");
    checkLayout(account.layout);
  }
  checkRowFilter(account);
}

/**
 * A layout accounts for the file byte by byte (ADR-0156): its regions are in
 * byte order, each starting where the last ended, a structure placed without
 * a length is a point that advances nothing, and the last ends at the file's
 * end. A layout with a hole or an overlap would draw bytes the footer never
 * declared as if it had, or two declarations over one byte as either.
 */
function checkLayout(layout: NonNullable<QuickLookAccount["layout"]>): void {
  bounded(layout.regions, QUICK_LOOK_LIMITS.layoutRegions, "file layout regions");
  let cursor = 0;
  for (const region of layout.regions) {
    if (region.start !== cursor) fail("file layout regions leave a gap or overlap");
    if (region.end !== null) {
      if (region.end < region.start) fail("file layout region ends before it starts");
      cursor = region.end;
    }
    if (region.rowGroups !== null && region.rowGroups.first > region.rowGroups.last) {
      fail("file layout region names its Row Groups out of order");
    }
  }
  if (cursor !== layout.fileBytes) fail("file layout does not end at the end of the file");
}

/** Decode one `parquet.quick-look` account. */
export function decodeQuickLookAccount(raw: unknown): QuickLookAccount {
  return validateWire(raw, validateQuickLookAccount, "Quick Look account", { check: checkAccount });
}

/** The subject a Quick Look block's seed asks for, or `null` for a seed this build cannot read. */
export function decodeQuickLookSeed(payload: unknown): QuickLookSubject | null {
  try {
    return validateWire(payload, validateQuickLookSeedV1, "Quick Look seed", {
      check: (seed) => checkSubject(seed.subject),
    }).subject;
  } catch {
    return null;
  }
}

/**
 * The stable key one account is held under, in the Session's `quickLook` map
 * and in the Tab's expanded set.
 *
 * Every variable-length part is length-prefixed rather than delimited, so two
 * different requests cannot collide by containing the separator: a row filter
 * is the reader's own text, and a key that can collide is a picture drawn for
 * the wrong subject.
 *
 * The detail is part of the key because the two states of one subject are two
 * accounts: the Route asks for `folded`, the strip asks for `all`, and both
 * live in the Session at once so the reader can be handed the elided picture
 * back without a second projection.
 */
export function quickLookKey(request: QuickLookRequest): string {
  return `${subjectKey(request.subject)}|${request.detail}`;
}

function sized(value: string): string {
  return `${value.length}:${value}`;
}

function subjectKey(subject: QuickLookSubject): string {
  switch (subject.kind) {
    case "target":
      // A filtered target is its own subject, so it is its own key: its folded
      // and `all` accounts, and the Tab's memory of which of the two the reader
      // asked for, are all held under it. Length-prefixed like every other
      // variable-length part, and trimmed because the trim decides identity.
      return subject.rowFilter === undefined
        ? "target"
        : `target:${sized(subject.rowFilter.trim())}`;
    case "parquetRowGroup":
      return `parquetRowGroup:${subject.rowGroup}`;
    case "parquetColumnChunk":
      return `parquetColumnChunk:${subject.rowGroup}:${subject.column}`;
  }
}
