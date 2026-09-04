/**
 * Iceberg's Quick Look adapter (ADR-0087).
 *
 * The card knows no format: it carries typed identities and node keys, and it
 * asks a host to turn them into addresses. This module is that host for
 * Iceberg, and it is deliberately pure and React-free for the reason the ORC
 * and Paimon adapters are: the Session I/O module reaches for
 * `icebergQuickLookSubject` when a Route change asks for an account, and the
 * Overview reaches for the same function when it looks one up. A second copy of
 * that mapping would be a page reading a key nobody requested, which looks
 * exactly like a picture that never loads.
 *
 * Two things it does not do, and both are the contract's decision rather than
 * this phase's. `QuickLookIdentity` carries no Iceberg variant, because Iceberg
 * partitions have a listing page and not a page each (ADR-0087, "explicitly out
 * of scope"), so every head and every cell of an Iceberg picture arrives with a
 * null identity: nothing here turns an identity into a Route, and nothing rings
 * an Outline row. The one identity an Iceberg Session ever sees belongs to a
 * *member* file's Parquet picture, and the Parquet adapter owns that.
 */
import { parquetQuickLookSubject } from "../parquet/quickLookParquet";
import type { IcebergTableRoute, QuickLookSubject } from "../../types";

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
export interface IcebergQuickLookSubject {
  subject: QuickLookSubject;
  /** Undefined for the table's own pages; a member's reference beneath one. */
  fileReference?: string;
}

/**
 * Which node of the retained Iceberg arena this Route draws a picture for, or
 * `null` when the Route reads nothing crossable.
 *
 * Every reading of the whole table — the overview, the bound Snapshot, the
 * schema, the specs and orders, and the three membership listings — draws the
 * target's picture, because they are all readings of the same Snapshot. One
 * manifest, one entry, one identity and one retained value draw none: they are
 * nodes of the Snapshot's lineage rather than partitions of its stored weight,
 * and a picture of them would cross two axes that never met.
 *
 * A file identity that has been drilled into is not an Iceberg subject at all.
 * The member is a Parquet file, so the Parquet adapter names the subject and
 * this one only supplies the reference the member is read through; an ORC or
 * Avro member is addressed through `physical` and its picture is that format's
 * own, keyed by the same reference.
 */
export function icebergQuickLookSubject(
  route: IcebergTableRoute,
): IcebergQuickLookSubject | null {
  switch (route.page) {
    case "overview":
    case "bound-snapshot":
    case "schema":
    case "partition-specs":
    case "sort-orders":
    case "manifest-occurrences":
    case "manifest-artifacts":
    case "file-identities":
      return { subject: { kind: "target" } };
    case "file-identity": {
      // A member with no File Reference is a file the validated walk refused,
      // so there is no retained structure to project and no key to mint that
      // would not silently address the table itself.
      if (!route.within || route.fileRef === null) return null;
      const subject = parquetQuickLookSubject(route.within);
      return subject === null ? null : { subject, fileReference: route.fileRef };
    }
    case "manifest-occurrence":
    case "manifest":
    case "manifest-entry":
    case "retained-value":
      return null;
  }
}

/**
 * The Outline nodes an Iceberg picture rings: none.
 *
 * A constant rather than a walk of the account, because the answer cannot
 * depend on the account: no Iceberg head or cell carries an identity, so there
 * is no node to name and no Outline row to light. It is stated here rather than
 * left to a fall-through so the Outline's dispatch reads as a decision — the
 * alternative answered with Parquet's ids, which a member's Outline qualifies
 * and never mints unprefixed.
 */
export const ICEBERG_QUICK_LOOK_OUTLINE_IDS: ReadonlyMap<string, string> = new Map();
