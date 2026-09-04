/**
 * Avro's Quick Look adapter (ADR-0087).
 *
 * The card knows no format: it carries typed identities and node keys, and it
 * asks a host to turn them into addresses. This module is that host for Avro,
 * and it is the only place in the frontend that knows an `avroBlock` identity
 * is a Data Block page, an Outline node called `avro-block:5`, and the words
 * "Block 5".
 *
 * It is deliberately pure and React-free, for the same reason Parquet's and
 * Paimon's are: the Session I/O module reaches for `avroQuickLookSubject` when
 * a Route change asks for an account, and the pages reach for the same function
 * when they look one up. A second copy of that mapping would be a page reading
 * a key nobody requested, which looks exactly like a picture that never loads.
 *
 * Avro has one subject and no others. The contract carries no Avro node kind
 * beyond `target`, because an OCF is one flat run of Data Blocks: a Block is
 * already the leaf the file's own picture counts, so there is no second layer
 * for a Block's page to cross.
 */
import type { Formatters } from "../../format";
import {
  cellKey,
  columnNodeKey,
  rowNodeKey,
  type QuickLookTranslate,
} from "../quicklook/quickLookModel";
import type {
  AvroFileRoute,
  QuickLookAccount,
  QuickLookIdentity,
  QuickLookSubject,
} from "../../types";

/**
 * Which node of the retained Avro arena the page addressing this Route draws a
 * picture for, or `null` when the Route addresses a leaf.
 *
 * The file's own pages — its overview, its OCF header, its writer schema and
 * its Data Block listing — all draw the target's picture, because they are all
 * readings of the same whole. A Block and its stored payload draw none: a Block
 * is where the container stops dividing, so it has no members to cross.
 */
export function avroQuickLookSubject(
  route: AvroFileRoute,
): QuickLookSubject | null {
  switch (route.page) {
    case "overview":
    case "header":
    case "schema":
    case "blocks":
      return { kind: "target" };
    case "block":
    case "block-stored-payload":
      return null;
  }
}

/**
 * The Avro level one identity opens, as the page a Route builder takes.
 *
 * A level rather than a whole Route, so the caller composes it with the Route
 * it is already on: the same Block identity opens `avroRoute` in a standalone
 * Session and a member's `physical` page inside an Iceberg table, and only the
 * caller knows which of those it is.
 */
export function avroQuickLookRoute(
  identity: QuickLookIdentity,
): AvroFileRoute | null {
  return identity.kind === "avroBlock"
    ? { page: "block", block: identity.block }
    : null;
}

/**
 * The Outline node one identity names, in the id grammar
 * `inspectionNavigationModel` mints for a standalone Avro Session.
 *
 * A member file's Outline prefixes and qualifies the same coordinates, so an id
 * built here rings a row only in a Session whose target is the Avro file
 * itself. That is the scope this phase claims; a member's Outline keeps its
 * addresses and simply does not light up.
 */
export function avroQuickLookOutlineId(
  identity: QuickLookIdentity,
): string | null {
  return identity.kind === "avroBlock" ? `avro-block:${identity.block}` : null;
}

/** How a drill names where it goes. Never evidence: the head already prints that. */
export function avroIdentityLabel(
  identity: QuickLookIdentity,
  t: QuickLookTranslate,
  formats: Formatters,
): string {
  return identity.kind === "avroBlock"
    ? t("quickLook.identity.avroBlock", { block: formats.number(identity.block) })
    : t("quickLook.open");
}

/**
 * Every node key this account mints, paired with the Outline id it rings.
 *
 * Built by walking the account rather than by parsing a key, because a head key
 * is minted by the projection and this module does not own its grammar: a row
 * that stands for one Block and a row that stands for a folded range of them
 * are both `row:` nodes, and only the identity the account carried tells them
 * apart.
 */
export function avroQuickLookOutlineIds(
  account: QuickLookAccount,
): ReadonlyMap<string, string> {
  const nodes = new Map<string, string>();
  const add = (key: string, identity: QuickLookIdentity | null) => {
    if (identity === null) return;
    const id = avroQuickLookOutlineId(identity);
    if (id !== null) nodes.set(key, id);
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
