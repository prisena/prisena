import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { browserPaimonAccountPage } from "../src/api/paimonBrowserFixtures";
import { normalizePaimonReference } from "../src/api/paimonDecode";
import { normalizeQuickLookAccount, quickLookKey } from "../src/api/quickLookDecode";
import { browserPaimonQuickLookAccount } from "../src/api/quickLookBrowserFixtures";
import { PaimonAccountPageView } from "../src/components/paimon/PaimonCurrentRevisionViews";
import { usePaimonQuickLookPicture } from "../src/components/paimon/PaimonQuickLookPicture";
import { PaimonOverviewPanel } from "../src/components/paimon/PaimonStructureViews";
import { projectQuickLookOutlineRing } from "../src/components/workbench/InspectionSessionOutline";
import {
  paimonIdentityLabel,
  paimonQuickLookDestination,
  paimonQuickLookMetadataLinks,
  paimonQuickLookOutlineId,
  paimonQuickLookOutlineIds,
  paimonQuickLookSubject,
} from "../src/components/paimon/quickLookPaimon";
import {
  paimonLsmFileIdentity,
  paimonLsmFileNodeKey,
} from "../src/components/paimon/paimonLsmModel";
import {
  cellKey,
  quickLookMountRequest,
  ribbonMemberNodeKey,
  ribbonNodeKey,
  rowNodeKey,
  sumLoads,
  type QuickLookTranslate,
} from "../src/components/quicklook/quickLookModel";
import { createFormatters } from "../src/format";
import { I18nProvider } from "../src/i18n";
import { en } from "../src/i18n/en";
import { mockPaimonOverview } from "../src/mockData";
import type {
  InspectionRoute,
  InspectionSessionBinding,
  InspectorUiState,
  PaimonAccountPage,
  PaimonBucketCoordinateItem,
  PaimonInspectorActions,
  PaimonInspectorData,
  PaimonPartitionItem,
  PaimonTableRoute,
  QuickLookAccount,
  QuickLookRequest,
  QuickLookState,
} from "../src/types";
import {
  paimonAccountPageLimit,
} from "../src/workbench/paimonCurrentRevisionState";
import {
  paimonRoute,
  routeForPaimonBucketCoordinate,
  routeForPaimonIndexEntry,
  routeForPaimonManifestOccurrence,
  routeForPaimonPartition,
} from "../src/workbench/inspectionRoute";
import {
  FormatFrontendProvider,
  createReducedFormatFrontendsForTest,
  type FormatCapabilities,
  createCompleteFormatFrontendsForTest,
  createFixedFormatCapabilityStore,
} from "../src/formats/frontend";

const completeFormatFrontends = createCompleteFormatFrontendsForTest();

/**
 * Paimon's half of the Quick Look wiring (ADR-0087).
 *
 * The card knows no format, so everything Paimon-specific about a picture is in
 * one adapter and one page composition: which node of the retained Revision a
 * Route draws for, where an identity goes, which Outline node it rings, and the
 * fact that the picture is the first account on the page rather than a
 * decoration below the ledgers.
 *
 * The accounts come from the Browser Mock rather than from hand-written
 * literals, so the keys the pages look up are exactly the keys a request mints —
 * the one mistake that makes a picture look permanently pending is a fixture
 * that agrees with the test and not with the product.
 */

const t: QuickLookTranslate = (key, params) => {
  const template: string = en[key];
  if (params === undefined) return template;
  let text = template;
  for (const [name, value] of Object.entries(params)) {
    text = text.replaceAll(`{${name}}`, String(value));
  }
  return text;
};
const formats = createFormatters("en");

function accountPage(request: Parameters<typeof browserPaimonAccountPage>[1]): PaimonAccountPage {
  return browserPaimonAccountPage(mockPaimonOverview, request);
}

const partitionsPage = accountPage({
  kind: "partitions",
  parent: null,
  offset: 0,
  limit: paimonAccountPageLimit(),
});
if (partitionsPage.kind !== "partitions") throw new Error("partition fixture");
const partitions: PaimonPartitionItem[] = partitionsPage.items;

const bucketsPage = accountPage({
  kind: "bucketCoordinates",
  parent: null,
  offset: 0,
  limit: paimonAccountPageLimit(),
});
if (bucketsPage.kind !== "bucketCoordinates") throw new Error("bucket fixture");
const buckets: PaimonBucketCoordinateItem[] = bucketsPage.items;

/** The partition the mock writes files into, and the bucket that holds them. */
const partition = partitions[0];
const bucket = buckets.find(
  (item) => item.partitionReference === partition.partitionReference,
);
if (!bucket) throw new Error("the mock partition has no bucket coordinate");
const partitionLabel = "region=east / optional_region=NULL";

function account(request: QuickLookRequest): QuickLookAccount {
  return browserPaimonQuickLookAccount(mockPaimonOverview, request);
}

const targetRequest: QuickLookRequest = { subject: { kind: "target" }, detail: "folded" };
const partitionRequest: QuickLookRequest = {
  subject: { kind: "paimonPartition", partitionReference: partition.partitionReference },
  detail: "folded",
};
const bucketRequest: QuickLookRequest = {
  subject: {
    kind: "paimonBucket",
    bucketCoordinateReference: bucket.bucketCoordinateReference,
  },
  detail: "folded",
};

const target = account(targetRequest);
const occurrencesPage = accountPage({
  kind: "manifestOccurrences", parent: null, offset: 0, limit: paimonAccountPageLimit(),
});
if (occurrencesPage.kind !== "manifestOccurrences") throw new Error("occurrence fixture");
const indexPage = accountPage({
  kind: "indexEntries", parent: null, offset: 0, limit: paimonAccountPageLimit(),
});
if (indexPage.kind !== "indexEntries") throw new Error("index fixture");
const partitionAccount = account(partitionRequest);
const bucketAccount = account(bucketRequest);
const bucketFilesPage = accountPage({
  kind: "dataFileIdentities",
  parent: {
    kind: "bucketCoordinate",
    bucketCoordinateReference: bucket.bucketCoordinateReference,
  },
  offset: 0,
  limit: paimonAccountPageLimit(),
});
if (bucketFilesPage.kind !== "dataFileIdentities") throw new Error("bucket file fixture");

/** The Layout Routes the two layer pages are addressed by. */
const partitionPage: PaimonTableRoute = {
  page: "layout",
  partitionReference: partition.partitionReference,
  partitionLabel,
};
const bucketPage: PaimonTableRoute = {
  page: "layout",
  partitionReference: partition.partitionReference,
  partitionLabel,
  bucketReference: bucket.bucketCoordinateReference,
  bucketMode: bucket.mode,
  bucketId: bucket.bucketId,
};
const partitionRoute: InspectionRoute = { root: "file", file: paimonRoute(partitionPage) };
const bucketRoute: InspectionRoute = { root: "file", file: paimonRoute(bucketPage) };

describe("the Paimon Quick Look adapter", () => {
  test("draws the target's picture for every page that reads the whole table", () => {
    for (const page of ["overview", "current-revision", "data-files"] as const) {
      expect(paimonQuickLookSubject({ page })).toEqual({ subject: { kind: "target" } });
    }
  });

  test("draws the addressed Layout node's picture, and the Layout root's none", () => {
    expect(paimonQuickLookSubject(partitionPage)).toEqual({
      subject: {
        kind: "paimonPartition",
        partitionReference: partition.partitionReference,
      },
    });
    expect(paimonQuickLookSubject(bucketPage)).toEqual({
      subject: {
        kind: "paimonBucket",
        bucketCoordinateReference: bucket.bucketCoordinateReference,
      },
    });
    // The Layout root lists the partitions the target's own picture already
    // crossed, so it draws none of its own.
    expect(paimonQuickLookSubject({ page: "layout" })).toBeNull();
  });

  test("draws no picture for a page that reads nothing crossable", () => {
    for (
      const page of [
        "snapshot",
        "schema",
        "capabilities",
        "manifests",
        "changelog",
      ] as const
    ) {
      expect(paimonQuickLookSubject({ page })).toBeNull();
    }
    expect(paimonQuickLookSubject({ page: "index" })).toBeNull();
    expect(paimonQuickLookSubject({
      page: "manifest",
      manifest: "manifest-browser-base-0",
    })).toBeNull();
  });

  test("delegates a nested member to Parquet, carrying the File Reference", () => {
    const member = (
      within: Extract<PaimonTableRoute, { page: "data-file" }>["within"],
      fileReference: string | null,
    ): PaimonTableRoute => ({
      page: "data-file",
      dataFileIdentityReference: "paimon-data-file-identity-x" as never,
      fileReference,
      within,
    });

    expect(paimonQuickLookSubject(member({ page: "overview" }, "file-7"))).toEqual({
      subject: { kind: "target" },
      fileReference: "file-7",
    });
    expect(paimonQuickLookSubject(member({ page: "row-group", rowGroup: 3 }, "file-7")))
      .toEqual({
        subject: { kind: "parquetRowGroup", rowGroup: 3 },
        fileReference: "file-7",
      });
    // A leaf of the member has nothing to cross.
    expect(paimonQuickLookSubject(member(
      { page: "page", rowGroup: 3, column: 1, parquetPage: 0 },
      "file-7",
    ))).toBeNull();
    // The data file's own page is Paimon's reading of the file, not a crossing.
    expect(paimonQuickLookSubject(member(null, "file-7"))).toBeNull();
    // A file the validated walk refused has no retained structure to project,
    // and no key that would not silently address the table itself.
    expect(paimonQuickLookSubject(member({ page: "overview" }, null))).toBeNull();
  });

  test("opens a partition and a bucket at the addresses their builders mint", () => {
    expect(paimonQuickLookDestination(
      { kind: "paimonPartition", partitionReference: partition.partitionReference, label: partitionLabel },
      partitionRoute,
    )).toEqual({ kind: "route", route: routeForPaimonPartition(partition, partitionLabel) });

    expect(paimonQuickLookDestination(
      {
        kind: "paimonBucket",
        partitionReference: bucket.partitionReference,
        bucketCoordinateReference: bucket.bucketCoordinateReference,
        mode: bucket.mode,
        bucketId: bucket.bucketId,
      },
      // The Route the reader is on carries the typed partition label; a bucket
      // collection holds none, so without it the destination would print the
      // partition's raw binary row where the Outline prints its values.
      partitionRoute,
    )).toEqual({ kind: "route", route: routeForPaimonBucketCoordinate(bucket, partitionLabel) });
  });

  test("opens a data file through the reveal the reader's own path names", () => {
    const destination = paimonQuickLookDestination(
      {
        kind: "paimonDataFile",
        dataFileIdentityReference: "paimon-data-file-identity-session_paimon_01-0" as never,
        fileName: "region=east/bucket-0/data-browser-east-0.parquet",
      },
      bucketRoute,
    );

    // A reveal rather than a Route: only the Session's bounded pages hold the
    // File Reference that authorizes reading the file, and a picture carries
    // identities and never authority.
    expect(destination).toEqual({
      kind: "reveal",
      dataFileIdentityReference: "paimon-data-file-identity-session_paimon_01-0" as never,
      revealPath: {
        kind: "bucketCoordinate",
        partitionReference: partition.partitionReference,
        partitionLabel,
        bucketCoordinateReference: bucket.bucketCoordinateReference,
        bucketMode: bucket.mode,
        bucketId: bucket.bucketId,
      },
    });
  });

  test("opens nothing for an identity another format's adapter owns", () => {
    expect(paimonQuickLookDestination({ kind: "parquetRowGroup", rowGroup: 3 }, partitionRoute))
      .toBeNull();
    expect(paimonQuickLookOutlineId({ kind: "avroBlock", block: 1 }, partitionRoute)).toBeNull();
  });

  test("names the Outline node each identity rings", () => {
    expect(paimonQuickLookOutlineId(
      { kind: "paimonPartition", partitionReference: partition.partitionReference, label: partitionLabel },
      partitionRoute,
    )).toBe(`account-partition:${partition.partitionReference}`);

    expect(paimonQuickLookOutlineId(
      {
        kind: "paimonBucket",
        partitionReference: bucket.partitionReference,
        bucketCoordinateReference: bucket.bucketCoordinateReference,
        mode: bucket.mode,
        bucketId: bucket.bucketId,
      },
      partitionRoute,
    )).toBe(`account-bucket:${bucket.bucketCoordinateReference}`);

    // A data file hangs under whichever path the reader walked, so its id is a
    // property of the Route and not of the identity alone.
    const file = {
      kind: "paimonDataFile" as const,
      dataFileIdentityReference: "paimon-data-file-identity-session_paimon_01-0" as never,
      fileName: "region=east/bucket-0/data-browser-east-0.parquet",
    };
    expect(paimonQuickLookOutlineId(file, bucketRoute)).toBe(
      `account-bucket-file:${bucket.bucketCoordinateReference}:paimon-data-file-identity-session_paimon_01-0`,
    );
    expect(paimonQuickLookOutlineId(file, partitionRoute)).toBe(
      "account-data-file:paimon-data-file-identity-session_paimon_01-0",
    );
  });

  test("names a destination in the reader's words, with the numbers formatted", () => {
    expect(paimonIdentityLabel(
      { kind: "paimonPartition", partitionReference: partition.partitionReference, label: partitionLabel },
      t,
      formats,
    )).toBe(`Partition ${partitionLabel}`);
    expect(paimonIdentityLabel(
      {
        kind: "paimonBucket",
        partitionReference: bucket.partitionReference,
        bucketCoordinateReference: bucket.bucketCoordinateReference,
        mode: "fixed",
        bucketId: 1200,
      },
      t,
      formats,
    )).toBe("Bucket 1,200 · fixed");
    expect(paimonIdentityLabel(
      {
        kind: "paimonDataFile",
        dataFileIdentityReference: "paimon-data-file-identity-session_paimon_01-0" as never,
        fileName: "data-browser-east-0.parquet",
      },
      t,
      formats,
    )).toBe("Data file data-browser-east-0.parquet");
  });

  test("maps a picture node back to its Outline node by walking the account", () => {
    // A head key is minted by the projection, so the map is built from what the
    // account carries rather than from the shape of its text.
    const targetNodes = paimonQuickLookOutlineIds(target, {
      root: "file",
      file: paimonRoute({ page: "overview" }),
    });
    expect(targetNodes.get(rowNodeKey(target.rows[0])))
      .toBe(`account-partition:${partition.partitionReference}`);
    expect(targetNodes.get(cellKey(target.rows[0], target.columns[0])))
      .toBe(`account-bucket:${bucket.bucketCoordinateReference}`);
    // A bucket id crossed with every partition is not one node, so it rings none.
    expect(targetNodes.has(`column:${target.columns[0].key}`)).toBe(false);

    const partitionNodes = paimonQuickLookOutlineIds(partitionAccount, partitionRoute);
    expect(partitionNodes.get(rowNodeKey(partitionAccount.rows[0])))
      .toBe(`account-bucket:${bucket.bucketCoordinateReference}`);

    // On the Bucket page the cells are its own files, under the bucket that
    // holds them.
    const bucketNodes = paimonQuickLookOutlineIds(bucketAccount, bucketRoute, bucketFilesPage);
    const files = [...bucketNodes.values()].filter(
      (id) => id.startsWith(`account-bucket-file:${bucket.bucketCoordinateReference}:`),
    );
    expect(files.length).toBeGreaterThan(0);
    for (const file of bucketFilesPage.items) {
      const identity = paimonLsmFileIdentity(file);
      expect(bucketNodes.get(paimonLsmFileNodeKey(identity))).toBe(
        `account-bucket-file:${bucket.bucketCoordinateReference}:${file.dataFileIdentityReference}`,
      );
    }
  });
});

describe("Paimon's retained metadata links", () => {
  test("opens Snapshot and Schema by kind, without guessing from bounded labels", () => {
    const picture = structuredClone(target);
    for (const head of picture.ribbon ?? []) {
      head.label = "same truncated display…";
      if (head.kind === "snapshot" || head.kind === "schema") head.key = `opaque/${head.kind}:17`;
    }
    const links = paimonQuickLookMetadataLinks(picture);
    for (const head of picture.ribbon ?? []) {
      if (head.kind !== "snapshot" && head.kind !== "schema") continue;
      expect(links.get(ribbonNodeKey(head))).toEqual({
        outlineId: head.kind,
        route: { root: "file", file: paimonRoute({ page: head.kind }) },
      });
    }
  });

  test("joins exact occurrence and index references to the existing native route builders", () => {
    const picture = structuredClone(target);
    // Neither a truncated label nor the human-readable lead supplies identity.
    for (const head of picture.ribbon ?? []) {
      head.label = "same truncated display…";
      head.lead = "same truncated display…";
      for (const member of head.members) member.label = "same truncated display…";
    }
    const links = paimonQuickLookMetadataLinks(picture, [occurrencesPage, indexPage]);
    for (const head of picture.ribbon ?? []) {
      if (head.kind === "manifestList") {
        for (const member of head.members) {
          const item = occurrencesPage.items.find((item) => item.manifestOccurrenceReference === member.key);
          if (!item) throw new Error("unmatched occurrence fixture");
          expect(links.get(ribbonNodeKey(head))).toEqual({
            outlineId: `manifest-list:${item.role}:${item.declaringManifestList}`,
            route: { root: "file", file: paimonRoute({ page: "manifests" }) },
            collection: "manifestOccurrences",
          });
          expect(links.get(ribbonMemberNodeKey(head, member))).toEqual({
            outlineId: `account-manifest:${item.manifestOccurrenceReference}`,
            route: routeForPaimonManifestOccurrence(item),
          });
        }
      } else if (head.kind === "indexManifest") {
        // The head browses the Index collection; each member has its own detail.
        expect(links.get(ribbonNodeKey(head))).toEqual({
          outlineId: null,
          route: { root: "file", file: paimonRoute({ page: "index" }) },
          collection: "indexEntries",
        });
        for (const member of head.members) {
          const item = indexPage.items.find((item) => item.indexEntryReference === member.key);
          if (!item) throw new Error("unmatched index fixture");
          expect(links.get(ribbonMemberNodeKey(head, member))).toEqual({
            outlineId: `account-index:${item.indexEntryReference}`,
            route: routeForPaimonIndexEntry(item),
          });
        }
      }
    }
  });

  test("an unloaded exact member requests resolution while a folded group stays informational", () => {
    const picture = structuredClone(target);
    const head = picture.ribbon!.find((head) => head.kind === "manifestList")!;
    const member = head.members[0];
    let links = paimonQuickLookMetadataLinks(picture, [indexPage, bucketFilesPage]);
    expect(links.get(ribbonMemberNodeKey(head, member))).toEqual({
      outlineId: `account-manifest:${member.key}`, route: null,
      reveal: { kind: "manifestOccurrence", reference: normalizePaimonReference(member.key, "manifest-occurrence"), headKey: head.key },
    });
    const indexHead = picture.ribbon!.find((head) => head.kind === "indexManifest")!;
    const unloadedIndex = paimonQuickLookMetadataLinks(picture)
      .get(ribbonMemberNodeKey(indexHead, indexHead.members[0]));
    expect(unloadedIndex?.reveal).toEqual({
      kind: "indexEntry", reference: normalizePaimonReference(indexHead.members[0].key, "index-entry"), headKey: indexHead.key,
    });
    expect(links.get(ribbonNodeKey(head))?.collection).toBe("manifestOccurrences");
    member.folded = 3;
    links = paimonQuickLookMetadataLinks(picture, [occurrencesPage]);
    expect(links.has(ribbonMemberNodeKey(head, member))).toBe(false);
  });

  test("preserves opaque references and refuses a join to a different declaring head", () => {
    const picture = structuredClone(target);
    const pages = structuredClone(occurrencesPage);
    const head = picture.ribbon!.find((head) => head.kind === "manifestList")!;
    const member = head.members[0];
    const item = pages.items.find((item) => item.manifestOccurrenceReference === member.key)!;
    item.manifestOccurrenceReference = "opaque:/occurrence:%2F/9" as typeof item.manifestOccurrenceReference;
    member.key = item.manifestOccurrenceReference;
    expect(paimonQuickLookMetadataLinks(picture, [pages]).get(ribbonMemberNodeKey(head, member))?.route)
      .toEqual(routeForPaimonManifestOccurrence(item));
    // Even an exact reference match cannot move the member under another list.
    head.key = "manifestList:another-list";
    expect(paimonQuickLookMetadataLinks(picture, [pages]).get(ribbonMemberNodeKey(head, member))?.route)
      .toBeNull();
  });
});

describe("the Browser Mock's Paimon layout accounts", () => {
  test("decode through the strict decoder the native payload will use", () => {
    for (const value of [target, partitionAccount, bucketAccount]) {
      const decoded = normalizeQuickLookAccount(JSON.parse(JSON.stringify(value)));
      expect(decoded.provenance).toBe("accountDerived");
      expect(decoded.subject).toEqual(value.subject);
      expect(decoded.cells.length).toBe(value.cells.length);
    }
  });

  test("crosses buckets with levels, and says the levels are a classification", () => {
    expect(partitionAccount.rowKind).toBe("bucket");
    expect(partitionAccount.columnKind).toBe("level");
    expect(partitionAccount.rowsNative).toBe(true);
    // An LSM level is read off each data file rather than written as a layer of
    // the Layout, so the column axis is a classification and the card says so.
    expect(partitionAccount.columnsNative).toBe(false);
    expect(partitionAccount.leafKind).toBe("dataFile");
    expect(partitionAccount.recordWord).toBe("physicalRecords");
    // A layer beneath the target inherits no lineage.
    expect(partitionAccount.ribbon).toBeNull();
    expect(bucketAccount.ribbon).toBeNull();
  });

  test("reconciles every margin with the cells it crosses", () => {
    for (const value of [target, partitionAccount, bucketAccount]) {
      value.rows.forEach((head, row) => {
        expect(head.load).toEqual(
          sumLoads(value.cells.filter((cell) => cell.row === row).map((cell) => cell.load)),
        );
      });
      value.columns.forEach((head, column) => {
        expect(head.load).toEqual(
          sumLoads(value.cells.filter((cell) => cell.column === column).map((cell) => cell.load)),
        );
      });
    }
  });

  test("carries a bucket identity per cell on the target, and a file on a layer", () => {
    // The target's cells are Bucket Coordinates: each one is a node with an
    // address, which is what makes the Overview picture a way in.
    expect(target.cells.every((cell) => cell.identity?.kind === "paimonBucket")).toBe(true);
    // A head label is verbatim evidence — the partition's own typed values —
    // and never a translated word.
    expect(target.rows[0].label).toBe(partitionLabel);
    expect(target.rows[0].identity?.kind).toBe("paimonPartition");
    // A bucket id crossed with every partition is not one node, so it opens
    // nothing; the Bucket Coordinate under a cell is the node with an address.
    expect(target.columns.every((column) => column.identity === null)).toBe(true);
    expect(target.ribbon?.map((head) => head.kind)).toEqual([
      "snapshot",
      "schema",
      "manifestList",
      "manifestList",
      "indexManifest",
    ]);

    // A cell that holds exactly one data file is that file.
    const one = partitionAccount.cells.find((cell) => cell.load.leaves === 1);
    expect(one?.identity?.kind).toBe("paimonDataFile");
  });

  test("flags the bucket the deletion-vector ledger names", () => {
    const flagged = target.cells.filter((cell) => cell.flags.includes("deletionVector"));
    expect(flagged).toHaveLength(1);
    expect(flagged[0]?.identity).toEqual({
      kind: "paimonBucket",
      partitionReference: bucket.partitionReference,
      bucketCoordinateReference: bucket.bucketCoordinateReference,
      mode: bucket.mode,
      bucketId: bucket.bucketId,
    });
    expect(partitionAccount.cells.some((cell) => cell.flags.includes("deletionVector")))
      .toBe(true);
  });

  test("rejects a subject this Session's Revision never declared", () => {
    expect(() => account({
      subject: { kind: "paimonPartition", partitionReference: "paimon-partition-nope" as never },
      detail: "folded",
    })).toThrow();
    expect(() => account({
      subject: {
        kind: "paimonBucket",
        bucketCoordinateReference: "paimon-bucket-coordinate-nope" as never,
      },
      detail: "all",
    })).toThrow();
  });

  test("elides nothing on a layer shorter than the fold, in either state", () => {
    // Every axis here is well inside 24 × 48, so the two states are the same
    // picture and no strip is drawn at all.
    for (const request of [targetRequest, partitionRequest, bucketRequest]) {
      const folded = account(request);
      const whole = account({ ...request, detail: "all" });

      expect(folded.rows.every((row) => row.folded === null)).toBe(true);
      expect(folded.columns.every((column) => column.folded === null)).toBe(true);
      expect(folded.detail).toBe("folded");
      expect(whole.detail).toBe("all");
      expect({ ...folded, detail: "all" }).toEqual(whole);
    }
  });
});

// ---------------------------------------------------------------------------
// The pages
// ---------------------------------------------------------------------------

function settled(data: QuickLookAccount, request: QuickLookRequest): QuickLookState {
  return { requestId: "quick-look-fixture", request, data, loading: false, error: null };
}

const quickLook: Record<string, QuickLookState> = {
  [quickLookKey(targetRequest)]: settled(target, targetRequest),
  [quickLookKey(partitionRequest)]: settled(partitionAccount, partitionRequest),
  [quickLookKey(bucketRequest)]: settled(bucketAccount, bucketRequest),
};

const actions = new Proxy({}, {
  get: () => () => undefined,
}) as PaimonInspectorActions;

const tabState = (quickLookHover: string | null) => ({
  quickLookExpanded: [],
  quickLookHover,
  quickLookRowFilter: {},
} as unknown as InspectorUiState);

/**
 * The picture as the Route host builds it, which is the only place the subject,
 * the two keys and the Tab.s choice meet.
 *
 * A hook rather than a component, so the node a page receives is the card
 * itself: the Account Grid sorts on the body kind the element declares, and a
 * card behind a wrapper declares nothing.
 */
function useQuickLookPicture(page: PaimonTableRoute, hover: string | null = null) {
  const route: InspectionRoute = { root: "file", file: paimonRoute(page) };
  return usePaimonQuickLookPicture({
    route,
    data: { quickLook, sessionProjection: { currentRevisionPage: null, currentRevisionPagePending: null, currentRevisionPageError: null } } as unknown as PaimonInspectorData,
    actions,
    ui: tabState(hover),
    onNavigate: () => undefined,
  });
}

function renderPicture(
  page: PaimonTableRoute,
  hover: string | null = null,
  admittedFormatFunctions: FormatCapabilities = completeFormatFrontends,
): string {
  function Picture() {
    return <>{useQuickLookPicture(page, hover)}</>;
  }
  return renderToStaticMarkup(
    <I18nProvider locale="en">
      <FormatFrontendProvider store={createFixedFormatCapabilityStore(admittedFormatFunctions)}>
        <Picture />
      </FormatFrontendProvider>
    </I18nProvider>,
  );
}

/** Every account card's title, in the order the page states them. */
function cardTitles(markup: string): string[] {
  return [...markup.matchAll(/<article class="account-card [^"]*" aria-label="([^"]*)"/g)]
    .map(([, title]) => title);
}

describe("Paimon pages under the Quick Look picture", () => {
  test("offers every exact lineage member on first Open and names list-head destinations honestly", () => {
    const html = renderPicture({ page: "overview" });
    expect(html).toContain('aria-label="Browse Manifest occurrences"');
    expect(html).toContain('aria-label="Browse Table indexes"');
    for (const head of target.ribbon ?? []) {
      for (const member of head.members) {
        if (member.folded !== null) continue;
        expect(html).toContain(`data-node="${ribbonMemberNodeKey(head, member)}" aria-label="Open ${member.label}"`);
      }
    }
  });

  test("projects Quick Look and each identity destination from the reduced build", () => {
    const openOnly = createReducedFormatFrontendsForTest({
      declared: ["paimon.recognize", "paimon.open"],
    });
    expect(renderPicture({ page: "overview" }, null, openOnly)).toBe("");

    const quickLookOnly = createReducedFormatFrontendsForTest({
      declared: ["paimon.recognize", "paimon.open", "paimon.quick-look"],
    });
    const unavailable = renderPicture({ page: "overview" }, null, quickLookOnly);
    expect(unavailable).toContain('aria-label="Revision structure"');
    expect(unavailable).not.toContain('aria-label="Browse Manifest occurrences"');
    expect(unavailable).not.toContain('aria-label="Browse Table indexes"');
    const partitionHead = target.rows.find((head) => (
      head.identity?.kind === "paimonPartition"
    ));
    if (!partitionHead) throw new Error("partition Quick Look head");
    const node = rowNodeKey(partitionHead).replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    const unavailableHead = unavailable.match(
      new RegExp(`<div class="quick-look-rowhead[^"]*"[^>]*data-node="${node}"[^>]*>`),
    )?.[0];
    expect(unavailableHead).toBeString();
    expect(unavailableHead).not.toContain('aria-label="Open ');

    const withLayout = createReducedFormatFrontendsForTest({
      declared: [
        "paimon.recognize",
        "paimon.open",
        "paimon.quick-look",
        "paimon.layout",
      ],
    });
    const available = renderPicture({ page: "overview" }, null, withLayout);
    const availableHead = available.match(
      new RegExp(`<div class="quick-look-rowhead[^"]*"[^>]*data-node="${node}"[^>]*>`),
    )?.[0];
    expect(availableHead).toBeString();
    expect(availableHead).toContain('aria-label="Open ');

    const withManifests = createReducedFormatFrontendsForTest({
      declared: [
        "paimon.recognize",
        "paimon.open",
        "paimon.quick-look",
        "paimon.manifests",
      ],
    });
    const manifestLinks = renderPicture({ page: "overview" }, null, withManifests);
    expect(manifestLinks).toContain('aria-label="Browse Manifest occurrences"');
    expect(manifestLinks).not.toContain('aria-label="Browse Table indexes"');
  });

  test("keeps a retained bucket file informational until membership is included", () => {
    const files = accountPage({
      kind: "dataFileIdentities",
      parent: {
        kind: "bucketCoordinate",
        bucketCoordinateReference: bucket.bucketCoordinateReference,
      },
      offset: 0,
      limit: paimonAccountPageLimit(),
    });
    if (files.kind !== "dataFileIdentities" || files.items.length === 0) {
      throw new Error("bucket file page");
    }
    const renderBucket = (admitted: FormatCapabilities) => {
      function Picture() {
        return <>{usePaimonQuickLookPicture({
          route: bucketRoute,
          data: {
            quickLook,
            sessionProjection: {
              currentRevisionPage: files,
              currentRevisionPagePending: null,
              currentRevisionPageError: null,
              outlineAccountPages: {},
            },
          } as unknown as PaimonInspectorData,
          actions,
          ui: tabState(null),
          onNavigate: () => undefined,
        })}</>;
      }
      return renderToStaticMarkup(
        <I18nProvider locale="en">
          <FormatFrontendProvider store={createFixedFormatCapabilityStore(admitted)}>
            <Picture />
          </FormatFrontendProvider>
        </I18nProvider>,
      );
    };
    const base = [
      "paimon.recognize",
      "paimon.open",
      "paimon.quick-look",
      "paimon.layout",
    ] as const;
    const fileName = files.items[0]!.fileName;
    const withoutMembership = renderBucket(
      createReducedFormatFrontendsForTest({ declared: base }),
    );
    expect(withoutMembership).toContain(fileName.split("/").at(-1)!);
    expect(withoutMembership).not.toContain(`aria-label="Inspect ${fileName}"`);

    const withMembership = renderBucket(createReducedFormatFrontendsForTest({
      declared: [...base, "paimon.membership"],
    }));
    expect(withMembership).toContain(`aria-label="Inspect ${fileName}"`);
  });
  test("builds a picture for the target and for each addressed Layout node", () => {
    for (const page of [{ page: "overview" } as const, partitionPage, bucketPage]) {
      expect(cardTitles(renderPicture(page))).toEqual([page.page === "overview" ? "Revision structure" : page.bucketReference ? "LSM structure" : "Quick look"]);
    }
  });

  test("shows a route-page failure only in the bucket picture that owns it", () => {
    const otherBucket = buckets.find(
      (item) => item.bucketCoordinateReference !== bucket.bucketCoordinateReference,
    );
    if (!otherBucket) throw new Error("the mock needs two bucket coordinates");
    const bucketFiles = accountPage({
      kind: "dataFileIdentities",
      parent: {
        kind: "bucketCoordinate",
        bucketCoordinateReference: bucket.bucketCoordinateReference,
      },
      offset: 0,
      limit: paimonAccountPageLimit(),
    });
    const renderFailure = (
      failure: NonNullable<
        PaimonInspectorData["sessionProjection"]["currentRevisionPageError"]
      >,
    ) => {
      function Picture() {
        return <>{usePaimonQuickLookPicture({
          route: bucketRoute,
          data: {
            quickLook,
            sessionProjection: {
              currentRevisionPage: bucketFiles,
              currentRevisionPagePending: null,
              currentRevisionPageError: failure,
            },
          } as unknown as PaimonInspectorData,
          actions,
          ui: tabState(null),
          onNavigate: () => undefined,
        })}</>;
      }
      return renderToStaticMarkup(
        <I18nProvider locale="en">
          <FormatFrontendProvider store={createFixedFormatCapabilityStore(completeFormatFrontends)}>
            <Picture />
          </FormatFrontendProvider>
        </I18nProvider>,
      );
    };

    // Bucket A's committed file window survives while the shared route slot
    // records Bucket X's failure. Returning to A must not attach X's error to A.
    const otherFailure = renderFailure({
      request: {
        kind: "dataFileIdentities",
        parent: {
          kind: "bucketCoordinate",
          bucketCoordinateReference: otherBucket.bucketCoordinateReference,
        },
        offset: 0,
        limit: paimonAccountPageLimit(),
      },
      message: "bucket X failed",
    });
    expect(otherFailure).not.toContain("bucket X failed");

    // A later page of A is still A's file collection and its failure belongs
    // beside A's retained first window.
    const sameFailure = renderFailure({
      request: {
        kind: "dataFileIdentities",
        parent: {
          kind: "bucketCoordinate",
          bucketCoordinateReference: bucket.bucketCoordinateReference,
        },
        offset: paimonAccountPageLimit(),
        limit: paimonAccountPageLimit(),
      },
      message: "bucket A failed",
    });
    expect(sameFailure).toContain("bucket A failed");
  });

  test("builds none for a page that reads nothing crossable", () => {
    for (
      const page of [
        { page: "snapshot" } as const,
        { page: "manifests" } as const,
        { page: "index" } as const,
        // The Layout root lists what the target's picture already crossed.
        { page: "layout" } as const,
      ]
    ) {
      expect(renderPicture(page)).toBe("");
    }
  });

  test("draws the account's own axes rather than a shape the page assumed", () => {
    const markup = renderPicture(partitionPage);

    // The corners are the partition account's own axis words, which is the
    // whole subject → key → account chain resolved end to end: a host that
    // looked the target's account up would draw partitions and buckets here.
    expect(markup).toContain("Buckets ↓");
    expect(markup).toContain("Levels →");
  });

  test("opens the Overview with the picture, before every ledger", () => {
    // The picture is handed to the page as the card itself rather than wrapped,
    // because the grid sorts by the body kind the element declares: a picture
    // inside a wrapper is a node of unknown depth, which sorts to the top of
    // nothing and quietly lands below the ledgers it is a reading of.
    function OverviewPage() {
      return (
        <PaimonOverviewPanel
          overview={mockPaimonOverview}
          picture={useQuickLookPicture({ page: "overview" })}
        />
      );
    }
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <FormatFrontendProvider store={createFixedFormatCapabilityStore(completeFormatFrontends)}>
          <OverviewPage />
        </FormatFrontendProvider>
      </I18nProvider>,
    );
    const titles = cardTitles(markup);

    expect(titles[0]).toBe("Revision structure");
    expect(titles.filter((title) => title === "Revision structure")).toHaveLength(1);
    // The picture stands above the table's own readings, not among them.
    expect(titles).toContain("Bound Revision");
  });

  test("opens the Layout partition and bucket pages with theirs", () => {
    for (const [page, request] of [[partitionPage, partitionRequest], [bucketPage, bucketRequest]] as const) {
      const collection = accountPage(
        page.bucketReference
          ? {
              kind: "dataFileIdentities",
              parent: {
                kind: "bucketCoordinate",
                bucketCoordinateReference: page.bucketReference,
              },
              offset: 0,
              limit: paimonAccountPageLimit(),
            }
          : {
              kind: "bucketCoordinates",
              parent: { kind: "partition", partitionReference: partition.partitionReference },
              offset: 0,
              limit: paimonAccountPageLimit(),
            },
      );
      function LayoutPage() {
        return (
          <PaimonAccountPageView
            data={{
              targetKind: "paimonTable",
              overview: mockPaimonOverview,
              quickLook,
              sessionProjection: {
                currentRevision: null,
                currentRevisionRootPending: false,
                currentRevisionRootError: null,
                currentRevisionPage: collection,
                currentRevisionPagePending: null,
                currentRevisionPageError: null,
                currentRevisionRawValue: null,
                retainedText: {
                  snapshotJson: { committed: null, pending: false, error: null },
                  schemaJson: { committed: null, pending: false, error: null },
                },
              },
            } as unknown as PaimonInspectorData}
            actions={actions}
            drills={new Proxy({}, { get: () => () => undefined }) as never}
            picture={useQuickLookPicture(page)}
          />
        );
      }
      const markup = renderToStaticMarkup(
        <I18nProvider locale="en">
          <FormatFrontendProvider store={createFixedFormatCapabilityStore(completeFormatFrontends)}>
            <LayoutPage />
          </FormatFrontendProvider>
        </I18nProvider>,
      );
      const titles = cardTitles(markup);

      expect(titles[0], `${quickLookKey(request)} is not first`).toBe(request.subject.kind === "paimonBucket" ? "LSM structure" : "Quick look");
      expect(titles.filter((title) => title === (request.subject.kind === "paimonBucket" ? "LSM structure" : "Quick look"))).toHaveLength(1);
    }
  });

  test("rings the head the Tab is pointing at", () => {
    // One Tab, one hovered id. The Outline sets the same key from its own row
    // through `projectQuickLookOutlineRing`, so both light the same node.
    const hovered = rowNodeKey(partitionAccount.rows[0]);

    expect(renderPicture(partitionPage, hovered)).toMatch(
      new RegExp(`class="quick-look-rowhead[^"]*is-hover"[^>]*data-node="${hovered}"`),
    );
    expect(renderPicture(partitionPage)).toContain(`data-node="${hovered}" `);
    expect(renderPicture(partitionPage)).not.toContain("is-hover");
  });
});

describe("the picture a page still owes on mount", () => {
  test("asks for nothing the Session already holds, whatever state it is in", () => {
    const subject = targetRequest.subject;
    expect(quickLookMountRequest(subject, "folded", settled(target, targetRequest)))
      .toBeNull();
    expect(quickLookMountRequest(subject, "folded", {
      requestId: "quick-look-9",
      request: targetRequest,
      data: null,
      loading: true,
      error: null,
    })).toBeNull();
    // A failure is the reader's to retry, not a mount's.
    expect(quickLookMountRequest(subject, "folded", {
      requestId: "quick-look-9",
      request: targetRequest,
      data: null,
      loading: false,
      error: "the projection was refused",
    })).toBeNull();
  });

  test("asks for either state of detail the Route pass never saw", () => {
    expect(quickLookMountRequest(targetRequest.subject, "folded", undefined))
      .toEqual(targetRequest);
    // The Route never asks for the un-elided account at all, so a page returned
    // to with the Tab's choice still remembered has to ask for it itself.
    expect(quickLookMountRequest(partitionRequest.subject, "all", undefined))
      .toEqual({ ...partitionRequest, detail: "all" });
    expect(quickLookMountRequest(null, "folded", undefined)).toBeNull();
  });

  test("asks for the un-elided account of a subject the Tab remembers", () => {
    // The Tab's choice outlives the page, so a picture whose subject key is
    // expanded and whose `all` entry is absent asks for it on mount.
    const asked: QuickLookRequest[] = [];
    const hostActions = {
      ...(actions as unknown as Record<string, unknown>),
      loadQuickLook: (request: QuickLookRequest) => {
        asked.push(request);
        return Promise.resolve();
      },
      expandQuickLook: () => undefined,
      setQuickLookHover: () => undefined,
      setQuickLookRowFilter: () => undefined,
      revealDataFileIdentity: () => Promise.resolve(),
    } as unknown as PaimonInspectorActions;

    function Picture() {
      return <>{usePaimonQuickLookPicture({
        route: { root: "file", file: paimonRoute({ page: "overview" }) },
        data: { quickLook, sessionProjection: { currentRevisionPage: null, currentRevisionPagePending: null, currentRevisionPageError: null } } as unknown as PaimonInspectorData,
        actions: hostActions,
        ui: {
          quickLookExpanded: [quickLookKey(targetRequest)],
          quickLookHover: null,
          quickLookRowFilter: {},
        } as unknown as InspectorUiState,
        onNavigate: () => undefined,
      })}</>;
    }
    renderToStaticMarkup(
      <I18nProvider locale="en">
        <FormatFrontendProvider store={createFixedFormatCapabilityStore(completeFormatFrontends)}>
          <Picture />
        </FormatFrontendProvider>
      </I18nProvider>,
    );

    // `renderToStaticMarkup` runs no effect, so the ask is asserted through the
    // request the host computes rather than through the effect that fires it.
    expect(quickLookMountRequest(
      targetRequest.subject,
      "all",
      quickLook[quickLookKey({ ...targetRequest, detail: "all" })],
    )).toEqual({ ...targetRequest, detail: "all" });
    // ...and nothing is owed once it has landed.
    expect(quickLookMountRequest(
      targetRequest.subject,
      "all",
      settled(target, { ...targetRequest, detail: "all" }),
    )).toBeNull();
  });
});

describe("the Outline's end of the Tab's hover", () => {
  /** Enough of a Tab for the ring projection: a Route and the Session's accounts. */
  function outlineSession(
    page: PaimonTableRoute,
    filePage: PaimonAccountPage | null = null,
    retainedPages: Record<string, PaimonAccountPage> = {},
  ): InspectionSessionBinding {
    return {
      route: { root: "file", file: paimonRoute(page) },
      data: {
        targetKind: "paimonTable",
        quickLook,
        sessionProjection: { currentRevisionPage: filePage, outlineAccountPages: retainedPages },
      },
      ui: { quickLookExpanded: [], quickLookHover: null, quickLookRowFilter: {} },
    } as unknown as InspectionSessionBinding;
  }

  test("resolves the same pair of nodes in both directions", () => {
    // The pointer crosses both ways, and only the reverse map is reachable from
    // a row: an Outline row knows its own id and has to find the picture node it
    // stands for. A static render cannot fire a pointer, so the projection the
    // handler reads is asserted here instead.
    const ring = projectQuickLookOutlineRing(outlineSession(partitionPage));
    const node = rowNodeKey(partitionAccount.rows[0]);
    const id = `account-bucket:${bucket.bucketCoordinateReference}`;

    expect(ring.outlineIdByNode.get(node)).toBe(id);
    expect(ring.nodeByOutlineId.get(id)).toBe(node);
  });

  test("prefers each visible file card in the reverse ring, including a multi-file Level", () => {
    const multi = structuredClone(bucketFilesPage);
    const original = multi.items[0];
    const second = {
      ...structuredClone(original),
      dataFileIdentityReference: `${original.dataFileIdentityReference}-same-level` as never,
      fileName: `${original.fileName}.same-level`,
    };
    multi.items.push(second);
    multi.total = multi.items.length;

    const ring = projectQuickLookOutlineRing(outlineSession(bucketPage, multi));
    for (const file of [original, second]) {
      const identity = paimonLsmFileIdentity(file);
      const node = paimonLsmFileNodeKey(identity);
      const id = `account-bucket-file:${bucket.bucketCoordinateReference}:${file.dataFileIdentityReference}`;
      expect(ring.outlineIdByNode.get(node)).toBe(id);
      expect(ring.nodeByOutlineId.get(id)).toBe(node);
    }
  });

  test("rings the partition rows the table's own picture addresses", () => {
    const ring = projectQuickLookOutlineRing(outlineSession({ page: "overview" }));
    const node = rowNodeKey(target.rows[0]);

    expect(ring.outlineIdByNode.get(node))
      .toBe(`account-partition:${partition.partitionReference}`);
  });

  test("links metadata in both directions using the retained Outline page windows", () => {
    const ring = projectQuickLookOutlineRing(outlineSession({ page: "overview" }, null, {
      occurrences: occurrencesPage, indexes: indexPage,
    }));
    const links = paimonQuickLookMetadataLinks(target, [occurrencesPage, indexPage]);
    for (const [node, link] of links) {
      if (link.outlineId === null) continue;
      expect(ring.outlineIdByNode.get(node)).toBe(link.outlineId);
      expect(ring.nodeByOutlineId.get(link.outlineId)).toBe(node);
    }
  });

  test("rings nothing from a Route with no picture, or from a member's", () => {
    expect(projectQuickLookOutlineRing(outlineSession({ page: "layout" }))
      .nodeByOutlineId.size).toBe(0);
    // A member file's Outline qualifies its ids with the identity that owns
    // them, so a picture drawn for a member matches nothing here.
    expect(projectQuickLookOutlineRing(outlineSession({
      page: "data-file",
      dataFileIdentityReference: "paimon-data-file-identity-x" as never,
      fileReference: "file-7",
      within: { page: "row-group", rowGroup: 3 },
    })).nodeByOutlineId.size).toBe(0);
  });

  test("rings the narrowed picture's own rows when the Tab holds a filter", () => {
    // A narrowed picture is a picture of a different SUBJECT (Phase 13, V4),
    // and the ring maps the nodes of the account the page is actually drawing:
    // an Outline that read the whole target's account while the reader is
    // looking at one partition of it would ring rows that are not on screen.
    const narrowedRequest: QuickLookRequest = {
      subject: { kind: "target", rowFilter: "west" },
      detail: "folded",
    };
    const narrowed = structuredClone(target) as QuickLookAccount;
    narrowed.subject = narrowedRequest.subject;
    narrowed.rows = narrowed.rows.slice(1, 2);
    narrowed.cells = [];
    narrowed.rowFilter = { text: "west", matched: 1, of: target.rows.length };
    narrowed.scale = { load: target.rows[0].load, crossings: target.cells.length };
    const session = {
      route: { root: "file", file: paimonRoute({ page: "overview" }) },
      data: {
        targetKind: "paimonTable",
        quickLook: {
          ...quickLook,
          [quickLookKey(narrowedRequest)]: settled(narrowed, narrowedRequest),
        },
        sessionProjection: { currentRevisionPage: null, outlineAccountPages: {} },
      },
      ui: {
        quickLookExpanded: [],
        quickLookHover: null,
        quickLookRowFilter: { [quickLookKey(targetRequest)]: " west " },
      },
    } as unknown as InspectionSessionBinding;

    const ring = projectQuickLookOutlineRing(session);
    // The narrowed account's own row rings its Outline row …
    expect(ring.outlineIdByNode.get(rowNodeKey(narrowed.rows[0]))).toBeDefined();
    // … and the row the filter dropped rings nothing, because it is not drawn.
    expect(ring.outlineIdByNode.get(rowNodeKey(target.rows[0]))).toBeUndefined();
    // With no filter on the Tab, the whole target's rows ring as they always did.
    expect(projectQuickLookOutlineRing(outlineSession({ page: "overview" }))
      .outlineIdByNode.get(rowNodeKey(target.rows[0]))).toBeDefined();
  });

  test("rings the un-elided picture's own nodes once the Tab asked for it", () => {
    // A folded head and the members it stands for do not share a key, so an
    // Outline that read the folded account while the un-elided one is on screen
    // would ring nothing at all.
    const wholeRequest: QuickLookRequest = { ...partitionRequest, detail: "all" };
    const whole = account(wholeRequest);
    const session = {
      route: { root: "file", file: paimonRoute(partitionPage) },
      data: {
        targetKind: "paimonTable",
        quickLook: {
          ...quickLook,
          [quickLookKey(wholeRequest)]: settled(whole, wholeRequest),
        },
        sessionProjection: {
          currentRevisionPage: null,
          outlineAccountPages: {},
        },
      },
      ui: {
        quickLookExpanded: [quickLookKey(partitionRequest)],
        quickLookHover: null,
        quickLookRowFilter: {},
      },
    } as unknown as InspectionSessionBinding;

    const ring = projectQuickLookOutlineRing(session);
    const node = rowNodeKey(whole.rows[0]);
    expect(ring.outlineIdByNode.get(node))
      .toBe(`account-bucket:${bucket.bucketCoordinateReference}`);
  });
});
