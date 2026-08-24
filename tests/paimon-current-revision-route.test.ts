import { describe, expect, test } from "bun:test";
import type { InspectionRoute } from "../src/types";
import {
  addressedFileReference,
  addressedParquetPage,
  inspectionRouteKey,
  paimonAccountRequestForRoute,
  paimonRoute,
  routeToParquetLevel,
  routeForPaimonDataFileIdentity,
} from "../src/workbench/inspectionRoute";

const identity = "paimon-data-file-identity-arena7-0" as const;

describe("Paimon Current Revision routes", () => {
  test("gives every account destination and opaque subject a distinct key", () => {
    const routes: InspectionRoute[] = [
      { root: "file", file: paimonRoute({ page: "current-revision" }) },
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
    expect(keys[3]).toContain("paimon-partition-arena7-0");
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

  test("enters an available ORC identity through its native Stripes route", () => {
    const item = {
      dataFileIdentityReference: identity,
      manifestEntryReferences: [],
      membership: "active" as const,
      fileName: "part-0.orc",
      fileFormat: "orc" as const,
      fileReference: "paimon-file-orc-0",
      partitionReference: null,
      bucketCoordinateReference: null,
      level: 0,
      fileBytes: "345",
      physicalRecords: "2",
      declaredDeleteRecords: null,
      minSequenceNumber: null,
      maxSequenceNumber: null,
      writeSchemaId: "0",
      statistics: {
        status: "unavailable" as const,
        rawRetainedValueReference: "paimon-retained-value-arena7-0" as never,
        reason: "writeSchemaNotRetained" as const,
      },
      providerReadability: "readable" as const,
      structureAvailability: { status: "available" as const },
      provenance: {
        class: "accountDerived" as const,
        producer: "prisena-paimon" as const,
        authoritative: false,
      },
    };
    expect(routeForPaimonDataFileIdentity(item)).toEqual({
      root: "file",
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: identity,
        fileReference: "paimon-file-orc-0",
        within: null,
        physical: { kind: "orcFile", page: { page: "stripes" } },
      }),
    });
    expect(routeForPaimonDataFileIdentity({
      ...item,
      structureAvailability: { status: "unavailable", reason: "decode failed" },
    })).toMatchObject({
      root: "file",
      file: { page: { physical: null } },
    });
  });
});
