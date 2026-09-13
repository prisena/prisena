/**
 * Paimon's Quick Look adapter (ADR-0087).
 *
 * The card knows no format: it carries typed identities and node keys, and it
 * asks a host to turn them into addresses. This module is that host for Paimon,
 * and it is the only place in the frontend that knows a `paimonBucket` identity
 * is a Layout Route, an Outline node called `account-bucket:{reference}`, and
 * the words "Bucket 0 · fixed".
 *
 * It is deliberately pure and React-free, for the same reason Parquet's is: the
 * Session I/O module reaches for `paimonQuickLookSubject` when a Route change
 * asks for an account, and the pages reach for the same function when they look
 * one up. A second copy of that mapping would be a page reading a key nobody
 * requested, which looks exactly like a picture that never loads.
 *
 * Two things it does not do. It mints no reveal path of its own — the Route a
 * data file opens depends on the structural path the reader arrived by, and
 * `paimonInformationArchitecture` already owns that — and it resolves no
 * identity to a File Reference, because only the Session's bounded pages carry
 * one. A data file therefore answers with a *reveal*, which is the seam the
 * Outline and the account pages already open data files through.
 */
import type { Formatters } from "../../format";
import { normalizePaimonReference } from "../../api/paimonDecode";
import {
  cellKey,
  columnNodeKey,
  ribbonMemberNodeKey,
  ribbonNodeKey,
  rowNodeKey,
  type QuickLookTranslate,
} from "../quicklook/quickLookModel";
import type {
  FileTabRoute,
  InspectionRoute,
  PaimonAccountPage,
  PaimonDataFileIdentityReference,
  PaimonDataFileRevealPath,
  PaimonIndexEntryItem,
  PaimonManifestOccurrenceItem,
  PaimonMetadataNavigationTarget,
  PaimonTableRoute,
  QuickLookAccount,
  QuickLookIdentity,
  QuickLookSubject,
} from "../../types";
import {
  paimonPartitionLabelForRoute,
  paimonRoute,
  routeForPaimonBucketReference,
  routeForPaimonIndexEntry,
  routeForPaimonManifestOccurrence,
  routeForPaimonPartitionReference,
} from "../../workbench/inspectionRoute";
import {
  paimonIndexManifestHeadKey,
  paimonManifestListHeadKey,
} from "../../workbench/paimonCurrentRevisionState";
import {
  paimonDataFileRevealItemId,
  paimonDataFileRevealPathForRoute,
} from "./paimonInformationArchitecture";
import { parquetQuickLookSubject } from "../parquet/quickLookParquet";
import {
  paimonBucketFileWindow,
  paimonLsmFileIdentity,
  paimonLsmFileNodeKey,
  paimonLsmLevels,
} from "./paimonLsmModel";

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
export interface PaimonQuickLookSubject {
  subject: QuickLookSubject;
  /** Undefined for the table's own pages; a member's reference beneath one. */
  fileReference?: string;
}

/**
 * Which node of the retained Paimon arena this Route draws a picture for, or
 * `null` when the Route reads nothing crossable.
 *
 * The table's own readings — its overview, its Bound Revision and its data-file
 * membership — all draw the target's picture, because they are all readings of
 * the same whole. A Layout Route addressing a partition or a bucket draws that
 * node's own. Everything else draws none: a manifest, an index entry and a
 * deletion vector are metadata about the revision rather than partitions of its
 * stored weight, and a picture of them would cross two axes that never met.
 *
 * A data file that has been drilled into is not a Paimon subject at all. The
 * member is a Parquet file, so the Parquet adapter names the subject and this
 * one only supplies the reference the member is read through.
 */
export function paimonQuickLookSubject(
  route: PaimonTableRoute,
): PaimonQuickLookSubject | null {
  switch (route.page) {
    case "overview":
    case "current-revision":
    case "data-files":
      return { subject: { kind: "target" } };
    case "layout":
      if (route.bucketReference) {
        return {
          subject: {
            kind: "paimonBucket",
            bucketCoordinateReference: route.bucketReference,
          },
        };
      }
      if (route.partitionReference) {
        return {
          subject: {
            kind: "paimonPartition",
            partitionReference: route.partitionReference,
          },
        };
      }
      // The Layout root lists partitions rather than crossing them, and the
      // partitions themselves are the target picture's row axis — which the
      // Overview already drew.
      return null;
    case "data-file": {
      // A member with no File Reference is a file the validated walk refused,
      // so there is no retained structure to project and no key to mint that
      // would not silently address the table itself.
      if (!route.within || route.fileReference === null) return null;
      const subject = parquetQuickLookSubject(route.within);
      return subject === null
        ? null
        : { subject, fileReference: route.fileReference };
    }
    case "snapshot":
    case "schema":
    case "capabilities":
    case "manifests":
    case "manifest":
    case "manifest-entry":
    case "changelog":
    case "index":
    case "deletion-vector":
      return null;
  }
}

/**
 * Where one identity goes.
 *
 * Two shapes rather than one Route, because Paimon's data files are not
 * addressable from a reference alone: a Route to one carries the File Reference
 * that authorizes reading it and the structural path the reader arrived by, and
 * only the Session's bounded pages hold the first. `reveal` is the seam the
 * Outline and every account page already open a data file through, so a picture
 * lands a reader on exactly the page they would have reached by walking.
 */
export type PaimonQuickLookDestination =
  | { kind: "route"; route: FileTabRoute }
  | {
      kind: "reveal";
      dataFileIdentityReference: PaimonDataFileIdentityReference;
      revealPath: PaimonDataFileRevealPath;
    };

/**
 * The Route or reveal one identity opens, composed with the Route the reader is
 * already on.
 *
 * The partition label travels because a Bucket Route holds no typed partition
 * values of its own; without it a bucket opened from the picture would print
 * the partition's raw binary row where the Outline prints its values.
 */
export function paimonQuickLookDestination(
  identity: QuickLookIdentity,
  route: InspectionRoute,
  partitionLabel?: string,
): PaimonQuickLookDestination | null {
  switch (identity.kind) {
    case "paimonPartition":
      return {
        kind: "route",
        route: routeForPaimonPartitionReference(
          identity.partitionReference,
          identity.label,
        ),
      };
    case "paimonBucket":
      return {
        kind: "route",
        route: routeForPaimonBucketReference(
          identity,
          partitionLabel ?? paimonPartitionLabelForRoute(route, identity.partitionReference),
        ),
      };
    case "paimonDataFile":
      return {
        kind: "reveal",
        dataFileIdentityReference: identity.dataFileIdentityReference,
        revealPath: paimonDataFileRevealPathForRoute(route),
      };
    default:
      return null;
  }
}

/**
 * The Outline node one identity names, in the id grammar
 * `inspectionNavigationModel` mints for a Paimon Session's Layout.
 *
 * A data file's id is the one that depends on the Route: the same file hangs
 * under a bucket, under a manifest entry, under a deletion vector and under the
 * data-file membership, and which of those the Outline is drawing is a property
 * of where the reader is — which is exactly what a reveal path is.
 */
export function paimonQuickLookOutlineId(
  identity: QuickLookIdentity,
  route: InspectionRoute,
): string | null {
  switch (identity.kind) {
    case "paimonPartition":
      return `account-partition:${identity.partitionReference}`;
    case "paimonBucket":
      return `account-bucket:${identity.bucketCoordinateReference}`;
    case "paimonDataFile":
      return paimonDataFileRevealItemId(
        paimonDataFileRevealPathForRoute(route),
        identity.dataFileIdentityReference,
      );
    default:
      return null;
  }
}

/** How a drill names where it goes. Never evidence: the head already prints that. */
export function paimonIdentityLabel(
  identity: QuickLookIdentity,
  t: QuickLookTranslate,
  formats: Formatters,
): string {
  switch (identity.kind) {
    case "paimonPartition":
      return t("quickLook.identity.paimonPartition", { label: identity.label });
    case "paimonBucket":
      return t("quickLook.identity.paimonBucket", {
        bucket: formats.number(identity.bucketId),
        mode: identity.mode,
      });
    case "paimonDataFile":
      return t("quickLook.identity.paimonDataFile", { fileName: identity.fileName });
    default:
      return t("quickLook.open");
  }
}

export interface PaimonQuickLookMetadataLink {
  /** An exact Outline identity, never an approximate collection ancestor. */
  outlineId: string | null;
  /** Only a retained typed item may supply an occurrence's complete address. */
  route: FileTabRoute | null;
  /** Explicit-click resolution for an exact member not in a cached page yet. */
  reveal?: PaimonMetadataNavigationTarget;
  /** Head navigation is labelled as browsing a collection, not a file detail. */
  collection?: "manifestOccurrences" | "indexEntries";
}

/**
 * Metadata nodes read the same retained addresses as the Outline and ledgers.
 *
 * The ribbon's format-native head kind declares a member key's namespace; its
 * text is opaque and is never split or parsed. Occurrence routes additionally
 * need the artifact and ancestry retained in a typed Account page, so a member
 * may ring an Outline identity before that page supplies its Open destination.
 * Labels are bounded display evidence and never participate in this join.
 *
 * A list head browses its existing collection, labelled as such. An exact
 * member can be resolved through bounded retained-account pages on click;
 * hover never starts that resolution.
 */
export function paimonQuickLookMetadataLinks(
  account: QuickLookAccount,
  retainedPages: readonly PaimonAccountPage[] = [],
): ReadonlyMap<string, PaimonQuickLookMetadataLink> {
  const links = new Map<string, PaimonQuickLookMetadataLink>();
  if (account.subject.kind !== "target") return links;
  const occurrences = new Map<string, PaimonManifestOccurrenceItem>();
  const indexes = new Map<string, PaimonIndexEntryItem>();
  for (const page of retainedPages) {
    if (page.kind === "manifestOccurrences") {
      for (const item of page.items) occurrences.set(item.manifestOccurrenceReference, item);
    } else if (page.kind === "indexEntries") {
      for (const item of page.items) indexes.set(item.indexEntryReference, item);
    }
  }
  for (const head of account.ribbon ?? []) {
    const key = ribbonNodeKey(head);
    if (head.kind === "snapshot" || head.kind === "schema") {
      links.set(key, {
        outlineId: head.kind,
        route: { root: "file", file: paimonRoute({ page: head.kind }) },
      });
    } else if (head.kind === "manifestList") {
      const groups = new Set([...occurrences.values()]
        .filter((item) => head.key === paimonManifestListHeadKey(item.declaringManifestList))
        .map((item) => `manifest-list:${item.role}:${item.declaringManifestList}`));
      links.set(key, {
        outlineId: groups.size === 1 ? [...groups][0] : null,
        route: { root: "file", file: paimonRoute({ page: "manifests" }) },
        collection: "manifestOccurrences",
      });
      for (const member of head.members) {
        if (member.folded !== null) continue;
        const item = occurrences.get(member.key);
        const route = item && head.key === paimonManifestListHeadKey(item.declaringManifestList)
          ? routeForPaimonManifestOccurrence(item)
          : null;
        links.set(ribbonMemberNodeKey(head, member), {
          outlineId: `account-manifest:${member.key}`,
          route,
          ...(route === null && item === undefined ? {
            reveal: {
              kind: "manifestOccurrence" as const,
              reference: normalizePaimonReference(member.key, "manifest-occurrence"),
              headKey: head.key,
            },
          } : {}),
        });
      }
    } else if (head.kind === "indexManifest") {
      links.set(key, {
        outlineId: null,
        route: { root: "file", file: paimonRoute({ page: "index" }) },
        collection: "indexEntries",
      });
      for (const member of head.members) {
        if (member.folded !== null) continue;
        const item = indexes.get(member.key);
        const route = item && head.key === paimonIndexManifestHeadKey(item.indexManifestFileName)
          ? routeForPaimonIndexEntry(item)
          : null;
        links.set(ribbonMemberNodeKey(head, member), {
          outlineId: `account-index:${member.key}`,
          route,
          ...(route === null && item === undefined ? {
            reveal: {
              kind: "indexEntry" as const,
              reference: normalizePaimonReference(member.key, "index-entry"),
              headKey: head.key,
            },
          } : {}),
        });
      }
    }
  }
  return links;
}

/**
 * Every node key this account mints, paired with the Outline id it rings.
 *
 * Built by walking the account rather than by parsing a key, because a head key
 * is minted by the projection and this module does not own its grammar:
 * `partition:{ref}` on a target's picture and `bucket:{id}` on a partition's are
 * both `row:` nodes, and telling them apart by their text is how a hover ends up
 * ringing the wrong address.
 */
export function paimonQuickLookOutlineIds(
  account: QuickLookAccount,
  route: InspectionRoute,
  filePage: PaimonAccountPage | null = null,
  retainedPages: readonly PaimonAccountPage[] = [],
): ReadonlyMap<string, string> {
  const nodes = new Map<string, string>();
  const add = (key: string, identity: QuickLookIdentity | null) => {
    if (identity === null) return;
    const id = paimonQuickLookOutlineId(identity, route);
    if (id !== null) nodes.set(key, id);
  };
  const metadataPages = filePage === null ? retainedPages : [filePage, ...retainedPages];
  for (const [key, link] of paimonQuickLookMetadataLinks(account, metadataPages)) {
    if (link.outlineId !== null) nodes.set(key, link.outlineId);
  }
  // File cards are independent picture nodes even when several share a Level.
  // Add them first so Outline's reverse projection prefers the visible card to
  // the account cell identity that exists only for a one-file Level.
  if (paimonBucketFileWindow(account, filePage) !== null) {
    for (const file of paimonLsmLevels(account, filePage).flatMap((level) => level.files)) {
      const identity = paimonLsmFileIdentity(file);
      add(paimonLsmFileNodeKey(identity), identity);
    }
  }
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
