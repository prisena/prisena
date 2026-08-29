import { describe, expect, test } from "bun:test";
import { browserPaimonAccountPage } from "../src/api/paimonBrowserFixtures";
import { paimonDataFileRevealPathForRoute } from "../src/components/paimon/paimonInformationArchitecture";
import { mockPaimonOverview } from "../src/mockData";
import type { InspectionRoute, PaimonAccountPage } from "../src/types";
import {
  addressedFileReference,
  addressedParquetPage,
  inspectionRouteKey,
  paimonAccountRequestForRoute,
  paimonRouteMatchesAccountPage,
  paimonRoute,
  routeForPaimonDeletionVector,
  routeForPaimonManifestOccurrence,
  routeToParquetLevel,
} from "../src/workbench/inspectionRoute";
import { fixtureReference } from "./paimonFixtureReferences";
import { evidenceWindowRows } from "../src/evidenceWindow";

const identity = fixtureReference<"data-file-identity">(
  "paimon-data-file-identity-arena7-0",
);

describe("Paimon Current Revision routes", () => {
  test("gives every account destination and opaque subject a distinct key", () => {
    const routes: InspectionRoute[] = [
      { root: "file", file: paimonRoute({ page: "current-revision" }) },
      { root: "file", file: paimonRoute({ page: "capabilities" } as never) },
      { root: "file", file: paimonRoute({ page: "data-files" }) },
      { root: "file", file: paimonRoute({ page: "layout" }) },
      { root: "file", file: paimonRoute({
        page: "layout",
        partitionReference: fixtureReference("paimon-partition-arena7-0"),
      }) },
      { root: "file", file: paimonRoute({ page: "changelog" }) },
      { root: "file", file: paimonRoute({ page: "index" }) },
      { root: "file", file: paimonRoute({
        page: "deletion-vector",
        declarationReference: fixtureReference("paimon-deletion-vector-arena7-0"),
        indexEntryReference: fixtureReference("paimon-index-entry-arena7-0"),
      }) },
    ];
    const keys = routes.map(inspectionRouteKey);
    expect(new Set(keys).size).toBe(keys.length);
    expect(keys[4]).toContain("paimon-partition-arena7-0");
  });

  test("keeps build capabilities outside every revision Account request", () => {
    const route = {
      root: "file" as const,
      file: paimonRoute({ page: "capabilities" } as never),
    };
    expect(inspectionRouteKey(route)).toBe("file/capabilities");
    expect(paimonAccountRequestForRoute(route)).toBeNull();
  });

  test("keeps a Partition label out of Route identity", () => {
    const route = (partitionLabel: string): InspectionRoute => ({
      root: "file",
      file: paimonRoute({
        page: "layout",
        partitionReference: fixtureReference("paimon-partition-arena7-0"),
        partitionLabel,
      }),
    });
    expect(inspectionRouteKey(route("region=east")))
      .toBe(inspectionRouteKey(route("renamed presentation")));
  });

  test("keeps the second-page request hint and sole File Reference while nesting Parquet", () => {
    const accountRequest = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 100,
      limit: evidenceWindowRows(),
    };
    const route: InspectionRoute = {
      root: "file",
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: identity,
        fileReference: "paimon-file-arena7-0",
        within: null,
        accountRequest,
      }),
    };
    const nested = routeToParquetLevel(route, { page: "row-group", rowGroup: 2 });
    expect(addressedFileReference(nested)).toBe("paimon-file-arena7-0");
    expect(addressedParquetPage(nested)).toEqual({ page: "row-group", rowGroup: 2 });
    expect(inspectionRouteKey(nested)).toContain(identity);
    expect(paimonAccountRequestForRoute(nested)).toEqual(accountRequest);
  });

  test("distinguishes Reveal Paths while keeping one physical data-file subject", () => {
    const dataFile = (revealPath: unknown): InspectionRoute => ({
      root: "file",
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: identity,
        fileReference: "paimon-file-arena7-0",
        within: null,
        revealPath,
      } as never),
    });
    const membership = dataFile({ kind: "dataFileMembership" });
    const bucket = dataFile({
      kind: "bucketCoordinate",
      partitionReference: "paimon-partition-arena7-0",
      partitionLabel: "region=east",
      bucketCoordinateReference: "paimon-bucket-coordinate-arena7-0",
      bucketMode: "fixed",
      bucketId: 0,
    });

    expect(inspectionRouteKey(membership)).not.toBe(inspectionRouteKey(bucket));
    expect(addressedFileReference(membership)).toBe("paimon-file-arena7-0");
    expect(addressedFileReference(bucket)).toBe("paimon-file-arena7-0");
    const nestedBucket = routeToParquetLevel(bucket, { page: "row-group", rowGroup: 2 });
    expect(nestedBucket).toMatchObject({
      file: {
        page: {
          revealPath: { kind: "bucketCoordinate" },
          within: { page: "row-group", rowGroup: 2 },
        },
      },
    });
    expect(addressedFileReference(nestedBucket)).toBe("paimon-file-arena7-0");
  });

  test("freezes Manifest and Deletion Vector context before resolving one identity", () => {
    const occurrences = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "manifestOccurrences",
      parent: null,
      offset: 0,
      limit: evidenceWindowRows(),
    });
    if (occurrences.kind !== "manifestOccurrences") throw new Error("occurrence page");
    const occurrence = occurrences.items[0]!;
    const entries = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "manifestEntries",
      parent: {
        kind: "manifestArtifact",
        manifestArtifactReference: occurrence.manifestArtifactReference,
      },
      offset: 0,
      limit: evidenceWindowRows(),
    });
    if (entries.kind !== "manifestEntries") throw new Error("entry page");
    const entry = entries.items[0]!;
    expect(paimonDataFileRevealPathForRoute(
      routeForPaimonManifestOccurrence(occurrence),
      { kind: "manifestEntry", item: entry },
    )).toMatchObject({
      kind: "manifestEntry",
      manifestOccurrenceReference: occurrence.manifestOccurrenceReference,
      manifestEntryReference: entry.manifestEntryReference,
    });

    const indexes = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "indexEntries",
      parent: null,
      offset: 0,
      limit: evidenceWindowRows(),
    });
    if (indexes.kind !== "indexEntries") throw new Error("index page");
    const index = indexes.items[0]!;
    const declarations = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "deletionVectors",
      parent: { kind: "indexEntry", indexEntryReference: index.indexEntryReference },
      offset: 0,
      limit: evidenceWindowRows(),
    });
    if (declarations.kind !== "deletionVectors") throw new Error("declaration page");
    const declaration = declarations.items[0]!;
    expect(paimonDataFileRevealPathForRoute(
      routeForPaimonDeletionVector(declaration, undefined, index.indexType),
      { kind: "deletionVector", item: declaration },
    )).toEqual({
      kind: "deletionVector",
      indexEntryReference: index.indexEntryReference,
      indexLabel: index.indexType,
      declarationReference: declaration.declarationReference,
      declaredFileName: declaration.declaredFileName,
    });
  });

  test("rejects a request hint from another account namespace", () => {
    const route: InspectionRoute = {
      root: "file",
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: identity,
        fileReference: null,
        within: null,
        accountRequest: {
          kind: "partitions",
          parent: null,
          offset: 100,
          limit: evidenceWindowRows(),
        },
      }),
    };
    expect(paimonAccountRequestForRoute(route)).toEqual({
      kind: "dataFileIdentities",
      parent: null,
      offset: 0,
      limit: evidenceWindowRows(),
    });
  });

  test("advances a Bucket scope to its identity projection even with a stale parent hint", () => {
    const partitionReference = fixtureReference<"partition">(
      "paimon-partition-arena7-0",
    );
    const bucketCoordinateReference = fixtureReference<"bucket-coordinate">(
      "paimon-bucket-coordinate-arena7-0",
    );
    const route: InspectionRoute = {
      root: "file",
      file: paimonRoute({
        page: "layout",
        partitionReference,
        bucketReference: bucketCoordinateReference,
        accountRequest: {
          kind: "bucketCoordinates",
          parent: { kind: "partition", partitionReference },
          offset: 0,
          limit: evidenceWindowRows(),
        },
      }),
    };
    expect(paimonAccountRequestForRoute(route)).toEqual({
      kind: "dataFileIdentities",
      parent: { kind: "bucketCoordinate", bucketCoordinateReference },
      offset: 0,
      limit: evidenceWindowRows(),
    });

    const oldParentPage = {
      kind: "bucketCoordinates",
      parent: { kind: "partition", partitionReference },
      items: [{ bucketCoordinateReference }],
    } as unknown as PaimonAccountPage;
    const childPage = {
      kind: "dataFileIdentities",
      parent: { kind: "bucketCoordinate", bucketCoordinateReference },
      items: [],
    } as unknown as PaimonAccountPage;
    expect(paimonRouteMatchesAccountPage(route, oldParentPage)).toBe(false);
    expect(paimonRouteMatchesAccountPage(route, childPage)).toBe(true);
  });

  test("does not admit a same-kind page that omits the deep Route reference", () => {
    const route: InspectionRoute = {
      root: "file",
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: identity,
        fileReference: null,
        within: null,
      }),
    };
    const page = {
      kind: "dataFileIdentities",
      parent: null,
      offset: 100,
      limit: evidenceWindowRows(),
      total: 150,
      status: "available",
      coverage: { status: "complete", examined: 150, retained: 150, omitted: 0, limit: 20_000 },
      items: [{ dataFileIdentityReference: "paimon-data-file-identity-arena7-1" }],
      origin: "native",
    } as unknown as PaimonAccountPage;
    expect(paimonRouteMatchesAccountPage(route, page)).toBe(false);
    (page.items[0] as { dataFileIdentityReference: string }).dataFileIdentityReference = identity;
    expect(paimonRouteMatchesAccountPage(route, page)).toBe(true);
  });
});
