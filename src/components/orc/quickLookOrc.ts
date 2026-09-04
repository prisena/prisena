/**
 * ORC's Quick Look adapter (ADR-0087).
 *
 * The card knows no format: it carries typed identities and node keys, and it
 * asks a host to turn them into addresses. This module is that host for ORC,
 * and it is the only place in the frontend that knows an `orcColumn` identity
 * is a Column page, an Outline node called `orc-column:2:5`, and the words
 * "Stripe 2 · column 5".
 *
 * It is deliberately pure and React-free, for the same reason Parquet's and
 * Paimon's are: the Session I/O module reaches for `orcQuickLookSubject` when a
 * Route change asks for an account, and the pages reach for the same function
 * when they look one up. A second copy of that mapping would be a page reading
 * a key nobody requested, which looks exactly like a picture that never loads.
 */
import type { Formatters } from "../../format";
import {
  cellKey,
  columnNodeKey,
  rowNodeKey,
  type QuickLookTranslate,
} from "../quicklook/quickLookModel";
import type {
  OrcFileRoute,
  QuickLookAccount,
  QuickLookIdentity,
  QuickLookSubject,
} from "../../types";

/**
 * Which node of the retained ORC arena the page addressing this Route draws a
 * picture for, or `null` when the Route addresses a leaf.
 *
 * The file's own pages — its overview, its schema tree and its Stripe listing —
 * all draw the target's picture, because they are all readings of the same
 * whole. A Stripe and its Stream listing draw the Stripe's, for the same
 * reason one level down. A Stream draws none: a Stream is where ORC stops
 * dividing, so it has no members to cross, and a picture of nothing is worse
 * than no picture.
 */
export function orcQuickLookSubject(
  route: OrcFileRoute,
): QuickLookSubject | null {
  switch (route.page) {
    case "overview":
    case "schema":
    case "stripes":
      return { kind: "target" };
    case "stripe":
    case "stripe-streams":
      return { kind: "orcStripe", stripe: route.stripe };
    case "column":
      return { kind: "orcColumn", stripe: route.stripe, column: route.column };
    case "stream":
    case "stream-entries":
    case "stream-stored-payload":
      return null;
  }
}

/**
 * The ORC level one identity opens, as the page a Route builder takes.
 *
 * A level rather than a whole Route, so the caller composes it with the Route
 * it is already on: the same Stripe identity opens `orcRoute` in a standalone
 * Session and a member's `physical` page inside a Paimon or Iceberg table, and
 * only the caller knows which of those it is.
 */
export function orcQuickLookRoute(
  identity: QuickLookIdentity,
): OrcFileRoute | null {
  switch (identity.kind) {
    case "orcStripe":
      return { page: "stripe", stripe: identity.stripe };
    case "orcColumn":
      return { page: "column", stripe: identity.stripe, column: identity.column };
    case "orcStream":
      return { page: "stream", stripe: identity.stripe, stream: identity.stream };
    default:
      return null;
  }
}

/**
 * The Outline node one identity names, in the id grammar
 * `inspectionNavigationModel` mints for a standalone ORC Session.
 *
 * A member file's Outline prefixes and qualifies the same coordinates, so an id
 * built here rings a row only in a Session whose target is the ORC file itself.
 * That is the scope this phase claims; a member's Outline keeps its addresses
 * and simply does not light up.
 */
export function orcQuickLookOutlineId(
  identity: QuickLookIdentity,
): string | null {
  switch (identity.kind) {
    case "orcStripe":
      return `orc-stripe:${identity.stripe}`;
    case "orcColumn":
      return `orc-column:${identity.stripe}:${identity.column}`;
    case "orcStream":
      return `orc-stream:${identity.stripe}:${identity.stream}`;
    default:
      return null;
  }
}

/** How a drill names where it goes. Never evidence: the head already prints that. */
export function orcIdentityLabel(
  identity: QuickLookIdentity,
  t: QuickLookTranslate,
  formats: Formatters,
): string {
  switch (identity.kind) {
    case "orcStripe":
      return t("quickLook.identity.orcStripe", {
        stripe: formats.number(identity.stripe),
      });
    case "orcColumn":
      return t("quickLook.identity.orcColumn", {
        stripe: formats.number(identity.stripe),
        column: formats.number(identity.column),
      });
    case "orcStream":
      return t("quickLook.identity.orcStream", {
        stripe: formats.number(identity.stripe),
        stream: formats.number(identity.stream),
      });
    default:
      return t("quickLook.open");
  }
}

/**
 * Every node key this account mints, paired with the Outline id it rings.
 *
 * Built by walking the account rather than by parsing a key, because a head key
 * is minted by the projection and this module does not own its grammar:
 * `stripe:2` on the file's picture and `column:2` on a Stripe's picture are
 * both `row:` nodes, and telling them apart by their text is how a hover ends
 * up ringing the wrong address.
 */
export function orcQuickLookOutlineIds(
  account: QuickLookAccount,
): ReadonlyMap<string, string> {
  const nodes = new Map<string, string>();
  const add = (key: string, identity: QuickLookIdentity | null) => {
    if (identity === null) return;
    const id = orcQuickLookOutlineId(identity);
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
