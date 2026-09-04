/**
 * Delta's Quick Look adapter (ADR-0087).
 *
 * The card knows no format: it carries typed identities and node keys, and it
 * asks a host to turn them into addresses. This module is that host for Delta,
 * and it is deliberately pure and React-free for the reason the ORC and Paimon
 * adapters are: the Session I/O module reaches for `deltaQuickLookSubject` when
 * a Route change asks for an account, and the Overview reaches for the same
 * function when it looks one up. A second copy of that mapping would be a page
 * reading a key nobody requested, which looks exactly like a picture that never
 * loads.
 *
 * `QuickLookIdentity` carries no Delta variant, because Delta partitions have a
 * listing page and not a page each (ADR-0087, "explicitly out of scope"), so
 * every head and every cell of a Delta picture arrives with a null identity:
 * nothing here turns an identity into a Route, and nothing rings an Outline
 * row. The one identity a Delta Session ever sees belongs to a *member* file's
 * Parquet picture, and the Parquet adapter owns that.
 */
import { parquetQuickLookSubject } from "../parquet/quickLookParquet";
import type { DeltaTableRoute, QuickLookSubject } from "../../types";

/**
 * Which node the page addressing this Route draws a picture for, and the member
 * file it is read through.
 *
 * The File Reference travels with the subject rather than being re-derived by
 * each caller, because it is half of the account's key: a data file inside a
 * table and a standalone file at the same coordinates are different pictures,
 * and a caller that minted the key with the other half would look up an entry
 * nobody ever requested.
 */
export interface DeltaQuickLookSubject {
  subject: QuickLookSubject;
  /** Undefined for the table's own pages; a member's reference beneath one. */
  fileReference?: string;
}

/**
 * Which node of the retained Delta arena this Route draws a picture for, or
 * `null` when the Route reads nothing crossable.
 *
 * Every reading of the whole Version — the overview, the bound Version, the
 * protocol and metadata, the capabilities, and the five arena listings — draws
 * the target's picture, because they are all readings of the same log. One
 * artifact, one action, one tombstone and one active file's own values, stats
 * or deletion vector draw none: they are nodes beneath a reading rather than
 * partitions of the table's stored weight.
 *
 * An active file or a change-data file that has been drilled into is not a
 * Delta subject at all. The member is a Parquet file, so the Parquet adapter
 * names the subject and this one only supplies the reference it is read
 * through.
 */
export function deltaQuickLookSubject(
  route: DeltaTableRoute,
): DeltaQuickLookSubject | null {
  switch (route.page) {
    case "overview":
    case "bound-version":
    case "protocol":
    case "metadata":
    case "capabilities":
    case "log-artifacts":
    case "action-occurrences":
    case "cdf":
    case "active-files":
    case "tombstones":
    case "provider-inventory":
      return { subject: { kind: "target" } };
    case "active-file":
    case "cdf-file": {
      if (!route.within) return null;
      const subject = parquetQuickLookSubject(route.within);
      return subject === null
        ? null
        : { subject, fileReference: route.fileReference };
    }
    case "log-artifact":
    case "retained-raw":
    case "action-occurrence":
    case "tombstone":
    case "partition-values":
    case "statistics":
    case "deletion-vector":
      return null;
  }
}

/**
 * The Outline nodes a Delta picture rings: none.
 *
 * A constant rather than a walk of the account, because the answer cannot
 * depend on the account: no Delta head or cell carries an identity, so there is
 * no node to name and no Outline row to light. It is stated here rather than
 * left to a fall-through so the Outline's dispatch reads as a decision — the
 * alternative answered with Parquet's ids, which a member's Outline qualifies
 * and never mints unprefixed.
 */
export const DELTA_QUICK_LOOK_OUTLINE_IDS: ReadonlyMap<string, string> = new Map();
