/**
 * Hudi's Quick Look adapter (ADR-0087).
 *
 * The card knows no format: it carries typed identities and node keys, and it
 * asks a host to turn them into addresses. This module is that host for Hudi,
 * and it is deliberately pure and React-free for the reason the ORC and Paimon
 * adapters are: the Session I/O module reaches for `hudiQuickLookSubject` when a
 * Route change asks for an account, and the Overview reaches for the same
 * function when it looks one up. A second copy of that mapping would be a page
 * reading a key nobody requested, which looks exactly like a picture that never
 * loads.
 *
 * `QuickLookIdentity` carries no Hudi variant, because Hudi partitions have a
 * listing page and not a page each (ADR-0087, "explicitly out of scope"), so
 * every head and every cell of a Hudi picture arrives with a null identity:
 * nothing here turns an identity into a Route, and nothing rings an Outline
 * row — not even the `hudi-partition:` ids the Outline already mints, because
 * the contract carries no identity to map onto them. The one identity a Hudi
 * Session ever sees belongs to a *member* file's Parquet picture, and the
 * Parquet adapter owns that.
 */
import { parquetQuickLookSubject } from "../parquet/quickLookParquet";
import type { HudiTableRoute, QuickLookSubject } from "../../types";

/**
 * Which node the page addressing this Route draws a picture for, and the member
 * file it is read through.
 *
 * The File Reference travels with the subject rather than being re-derived by
 * each caller, because it is half of the account's key: a base file inside a
 * table and a standalone file at the same coordinates are different pictures,
 * and a caller that minted the key with the other half would look up an entry
 * nobody ever requested.
 */
export interface HudiQuickLookSubject {
  subject: QuickLookSubject;
  /** Undefined for the table's own pages; a member's reference beneath one. */
  fileReference?: string;
}

/**
 * Which node of the retained Hudi arena this Route draws a picture for, or
 * `null` when the Route reads nothing crossable.
 *
 * Every reading of the whole Instant — the overview, the bound Instant, the
 * table contract, the operations and capabilities, the two audit accounts and
 * the arena's listings — draws the target's picture, because they are all
 * readings of the same Instant. One artifact and one raw value draw none: they
 * are nodes beneath a listing rather than partitions of the table's stored
 * weight.
 *
 * An active base file that has been drilled into is not a Hudi subject at all.
 * The member is a Parquet file, so the Parquet adapter names the subject and
 * this one only supplies the reference it is read through.
 */
export function hudiQuickLookSubject(
  route: HudiTableRoute,
): HudiQuickLookSubject | null {
  switch (route.page) {
    case "overview":
    case "bound-instant":
    case "table-contract":
    case "operations":
    case "capabilities":
    case "provider-inventory":
    case "resource-account":
    case "timeline":
    case "instant-metadata":
    case "partitions":
    case "file-groups":
    case "file-slices":
    case "artifacts":
    case "log-blocks":
    case "active-base-files":
    case "raw-values":
      return { subject: { kind: "target" } };
    case "active-base-file": {
      if (!route.within) return null;
      const subject = parquetQuickLookSubject(route.within);
      return subject === null ? null : { subject, fileReference: route.fileRef };
    }
    case "artifact":
    case "raw-value":
      return null;
  }
}

/**
 * The Outline nodes a Hudi picture rings: none.
 *
 * A constant rather than a walk of the account, because the answer cannot
 * depend on the account: no Hudi head or cell carries an identity, so there is
 * no node to name and no Outline row to light. It is stated here rather than
 * left to a fall-through so the Outline's dispatch reads as a decision — the
 * alternative answered with Parquet's ids, which a member's Outline qualifies
 * and never mints unprefixed.
 */
export const HUDI_QUICK_LOOK_OUTLINE_IDS: ReadonlyMap<string, string> = new Map();
