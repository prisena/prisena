import { describe, expect, test } from "bun:test";
import {
  mockIcebergManifestRef,
  mockIcebergOverview,
  mockIcebergPage,
} from "../src/api/icebergBrowserFixtures";
import {
  addressedFileReference,
  addressedParquetPage,
  icebergPageRequestForRoute,
  icebergRoute,
  icebergRouteMatchesPage,
  inspectionRouteKey,
  normalizeInspectionRoute,
  routeForLatestRevision,
  routeToParquetLevel,
  routeForIcebergManifestArtifact,
} from "../src/workbench/inspectionRoute";
import type { InspectionRoute } from "../src/types";
import { evidenceWindowRows } from "../src/evidenceWindow";

describe("Iceberg format-native routes", () => {
  test("keys native evidence identities without using paths", () => {
    const occurrence: InspectionRoute = {
      root: "file",
      file: icebergRoute({
        page: "manifest-occurrence",
        occurrenceRef: "iceberg-0123456789abcdef01234567:manifest-occurrence:0",
        manifestRef: mockIcebergManifestRef,
      }),
    };
    const artifact: InspectionRoute = {
      root: "file",
      file: icebergRoute({ page: "manifest", manifestRef: mockIcebergManifestRef }),
    };
    expect(inspectionRouteKey(occurrence)).toContain("manifest-occurrence:0");
    expect(inspectionRouteKey(artifact)).toContain(mockIcebergManifestRef);
    expect(inspectionRouteKey(occurrence)).not.toBe(inspectionRouteKey(artifact));
  });

  test("restores each route from its exact bounded request", () => {
    const route: InspectionRoute = {
      root: "file",
      file: icebergRoute({ page: "manifest", manifestRef: mockIcebergManifestRef }),
    };
    const request = icebergPageRequestForRoute(route);
    expect(request).toEqual({
      kind: "manifestEntries",
      parentRef: mockIcebergManifestRef,
      offset: 0,
      limit: evidenceWindowRows(),
    });
    expect(request && icebergRouteMatchesPage(route, mockIcebergPage(request))).toBe(true);
    expect(icebergRouteMatchesPage(route, mockIcebergPage({
      kind: "manifestArtifacts",
      parentRef: null,
      offset: 0,
      limit: 100,
    }))).toBe(false);
  });

  test("switches from the artifact window to that artifact's entry account", () => {
    const artifacts = mockIcebergPage({ kind: "manifestArtifacts", parentRef: null, offset: 0, limit: 100 });
    const artifact = artifacts.items.find((item) => item.kind === "manifestArtifact");
    if (!artifact || artifact.kind !== "manifestArtifact") throw new Error("artifact fixture");
    const route = routeForIcebergManifestArtifact(artifact, {
      kind: "manifestArtifacts",
      parentRef: null,
      offset: 0,
      limit: 100,
    });
    expect(icebergPageRequestForRoute(route)).toEqual({
      kind: "manifestEntries",
      parentRef: artifact.manifestRef,
      offset: 0,
      limit: evidenceWindowRows(),
    });
  });

  test("nests Parquet levels without dropping the Iceberg member reference", () => {
    const route: InspectionRoute = {
      root: "file",
      file: icebergRoute({
        page: "file-identity",
        identityRef: "iceberg-0123456789abcdef01234567:identity:0",
        fileRef: "iceberg-0123456789abcdef01234567:identity:0:file",
        fileFormat: "parquet",
        content: "data",
        within: null,
        physical: null,
      }),
    };
    const nested = routeToParquetLevel(route, { page: "row-group", rowGroup: 2 });
    expect(addressedFileReference(nested)).toBe(
      "iceberg-0123456789abcdef01234567:identity:0:file",
    );
    expect(addressedParquetPage(nested)).toEqual({ page: "row-group", rowGroup: 2 });
    expect(nested.root === "file" && nested.file.kind).toBe("icebergTable");
  });

  test("fails routes from another format closed and drops stale member refs on Open Latest", () => {
    const overview = mockIcebergOverview();
    expect(normalizeInspectionRoute({
      root: "file",
      file: { kind: "parquetFile", page: { page: "overview" } },
    }, overview, null)).toEqual({ root: "file", file: icebergRoute({ page: "overview" }) });
    const stale: InspectionRoute = {
      root: "file",
      file: icebergRoute({
        page: "file-identity",
        identityRef: "iceberg-0123456789abcdef01234567:identity:0",
        fileRef: "iceberg-0123456789abcdef01234567:identity:0:file",
        within: { page: "row-groups" },
        physical: null,
      }),
    };
    expect(routeForLatestRevision(stale, overview)).toEqual({
      root: "file",
      file: icebergRoute({ page: "file-identities" }),
    });
  });
});
