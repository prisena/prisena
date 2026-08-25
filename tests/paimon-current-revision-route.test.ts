import { describe, expect, test } from "bun:test";
import type { InspectionRoute, PaimonAccountPage } from "../src/types";
import {
  addressedFileReference,
  addressedParquetPage,
  inspectionRouteKey,
  paimonAccountRequestForRoute,
  paimonRouteMatchesAccountPage,
  paimonRoute,
  routeToParquetLevel,
} from "../src/workbench/inspectionRoute";

const identity = "paimon-data-file-identity-arena7-0" as const;

describe("Paimon Current Revision routes", () => {
  test("gives every account destination and opaque subject a distinct key", () => {
    const routes: InspectionRoute[] = [
      { root: "file", file: paimonRoute({ page: "current-revision" }) },
      { root: "file", file: paimonRoute({ page: "capabilities" } as never) },
      { root: "file", file: paimonRoute({ page: "data-files" }) },
      { root: "file", file: paimonRoute({ page: "layout" }) },
      { root: "file", file: paimonRoute({
        page: "layout",
        partitionReference: "paimon-partition-arena7-0",
      }) },
      { root: "file", file: paimonRoute({ page: "changelog" }) },
      { root: "file", file: paimonRoute({ page: "index" }) },
      { root: "file", file: paimonRoute({
        page: "deletion-vector",
        declarationReference: "paimon-deletion-vector-arena7-0",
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
        partitionReference: "paimon-partition-arena7-0",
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
      limit: 100,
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
          limit: 100,
        },
      }),
    };
    expect(paimonAccountRequestForRoute(route)).toEqual({
      kind: "dataFileIdentities",
      parent: null,
      offset: 0,
      limit: 100,
    });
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
      limit: 100,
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
