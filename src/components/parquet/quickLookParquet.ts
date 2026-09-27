/**
 * Parquet's Quick Look adapter (ADR-0087).
 *
 * The card knows no format: it carries typed identities and node keys, and it
 * asks a host to turn them into addresses. This module is that host for
 * Parquet, and it is the only place in the frontend that knows a
 * `parquetRowGroup` identity is a Row Group page, an Outline node called
 * `row-group:5`, and the words "Row Group 5".
 *
 * It is deliberately pure and React-free. The Session I/O module reaches for
 * `parquetQuickLookSubject` when a Route change asks for an account, and the
 * pages reach for the same function when they look one up; a second copy of
 * that mapping would be a page reading a key nobody requested, which looks
 * exactly like a picture that never loads.
 */
import type { Formatters } from "../../format";
import {
  cellKey,
  columnNodeKey,
  rowNodeKey,
  type QuickLookTranslate,
} from "../quicklook/quickLookModel";
import type {
  ParquetFileRoute,
  QuickLookAccount,
  QuickLookIdentity,
  QuickLookSubject,
} from "../../types";

/**
 * Which node of the retained Parquet arena the page addressing this Route
 * draws a picture for, or `null` when the Route addresses a leaf.
 *
 * The file's own pages — its overview, its schema and its Row Group listing —
 * all draw the target's picture, because they are all readings of the same
 * whole. A physical Page and its stored payload draw none: a Page has no
 * members to cross, and a picture of nothing is worse than no picture.
 */
export function parquetQuickLookSubject(
  route: ParquetFileRoute,
): QuickLookSubject | null {
  switch (route.page) {
    case "overview":
    case "schema":
    case "schema-field":
    case "row-groups":
      return { kind: "target" };
    case "row-group":
      return { kind: "parquetRowGroup", rowGroup: route.rowGroup };
    case "column-chunk":
      return {
        kind: "parquetColumnChunk",
        rowGroup: route.rowGroup,
        column: route.column,
      };
    case "page":
    case "page-stored-payload":
      return null;
  }
}

/**
 * The Parquet level one identity opens, as the page a Route builder takes.
 *
 * A level rather than a whole Route, so the caller composes it into the File
 * Route of the Session it is already on.
 */
export function parquetQuickLookRoute(
  identity: QuickLookIdentity,
): ParquetFileRoute {
  switch (identity.kind) {
    case "parquetRowGroup":
      return { page: "row-group", rowGroup: identity.rowGroup };
    case "parquetColumnChunk":
      return {
        page: "column-chunk",
        rowGroup: identity.rowGroup,
        column: identity.column,
      };
    case "parquetPage":
      return {
        page: "page",
        rowGroup: identity.rowGroup,
        column: identity.column,
        parquetPage: identity.page,
      };
    // A column is not an arena node — one column across every Row Group is not
    // one Column Chunk — but it has a page of its own, and it is the Schema
    // field's: the field id IS the leaf's dotted path, which is why the head's
    // ordinal plays no part in the address it opens.
    case "parquetColumn":
      return { page: "schema-field", fieldId: identity.fieldId };
  }
}

/** The Outline node one identity names, in the id grammar the Outline mints. */
export function parquetQuickLookOutlineId(
  identity: QuickLookIdentity,
): string {
  switch (identity.kind) {
    case "parquetRowGroup":
      return `row-group:${identity.rowGroup}`;
    case "parquetColumnChunk":
      return `column:${identity.rowGroup}:${identity.column}`;
    case "parquetPage":
      return `page:${identity.rowGroup}:${identity.column}:${identity.page}`;
    // The Outline's Schema section mints its field rows from the same id
    // (`inspectionNavigationModel`), so a hovered column head rings the field
    // whose page the head opens — the one row that is the column.
    case "parquetColumn":
      return `schema-field:${identity.fieldId}`;
  }
}

/** How a drill names where it goes. Never evidence: the head already prints that. */
export function parquetIdentityLabel(
  identity: QuickLookIdentity,
  t: QuickLookTranslate,
  formats: Formatters,
): string {
  switch (identity.kind) {
    case "parquetRowGroup":
      return t("quickLook.identity.parquetRowGroup", {
        rowGroup: formats.number(identity.rowGroup),
      });
    case "parquetColumnChunk":
      return t("quickLook.identity.parquetColumnChunk", {
        rowGroup: formats.number(identity.rowGroup),
        column: formats.number(identity.column),
      });
    case "parquetPage":
      return t("quickLook.identity.parquetPage", {
        rowGroup: formats.number(identity.rowGroup),
        column: formats.number(identity.column),
        page: formats.number(identity.page),
      });
    // The path and not the ordinal: the destination is the column's own page,
    // and "column 6" names a position on this picture rather than the field a
    // reader would recognise in the Schema.
    case "parquetColumn":
      return t("quickLook.identity.parquetColumn", { fieldId: identity.fieldId });
  }
}

/**
 * Every node key this account mints, paired with the Outline id it rings.
 *
 * Built by walking the account rather than by parsing a key, because a head
 * key is minted by the projection and this module does not own its grammar:
 * `rowGroup:5` on a target's picture and `column:5` on a Row Group's picture
 * are both `row:` nodes, and telling them apart by their text is how a hover
 * ends up ringing the wrong address.
 */
export function parquetQuickLookOutlineIds(
  account: QuickLookAccount,
): ReadonlyMap<string, string> {
  const nodes = new Map<string, string>();
  const add = (key: string, identity: QuickLookIdentity | null) => {
    if (identity !== null) nodes.set(key, parquetQuickLookOutlineId(identity));
  };
  for (const row of account.rows) add(rowNodeKey(row), row.identity);
  for (const column of account.columns) add(columnNodeKey(column), column.identity);
  for (const cell of account.cells) {
    const row = account.rows[cell.row];
    const column = account.columns[cell.column];
    if (row === undefined || column === undefined) continue;
    add(cellKey(row, column), cell.identity);
  }
  return nodes;
}
