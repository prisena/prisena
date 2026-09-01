import { describe, expect, test } from "bun:test";
import { deltaSections, mockDeltaCdfFileReference, mockDeltaFileReference, mockDeltaOverview } from "../src/api/deltaBrowserFixtures";
import { addressedFileReference, addressedParquetPage, deltaPageRequestForRoute, deltaRoute, inspectionRouteKey, normalizeInspectionRoute, routeForLatestRevision, routeToParquetLevel } from "../src/workbench/inspectionRoute";
import type { InspectionRoute } from "../src/types";

describe("Delta format-native routes", () => {
  test("keys Action, file, DV and raw evidence without path authority", () => {
    const request = { parentRef: deltaSections.activeFiles, cursor: null, limit: 100 };
    const base: InspectionRoute = { root: "file", file: deltaRoute({ page: "active-file", fileReference: mockDeltaFileReference, within: null, request }) };
    const nested = routeToParquetLevel(base, { page: "row-group", rowGroup: 2 });
    expect(addressedFileReference(nested)).toBe(mockDeltaFileReference);
    expect(addressedParquetPage(nested)).toEqual({ page: "row-group", rowGroup: 2 });
    expect(inspectionRouteKey(nested)).not.toContain("part-000.parquet");
    expect(deltaPageRequestForRoute(base)).toEqual(request);
  });
  test("fails another format closed and drops Version-scoped references on Open Latest", () => {
    const overview = mockDeltaOverview();
    expect(normalizeInspectionRoute({ root: "file", file: { kind: "parquetFile", page: { page: "overview" } } }, overview, null)).toEqual({ root: "file", file: deltaRoute({ page: "overview" }) });
    const deep: InspectionRoute = { root: "file", file: deltaRoute({ page: "deletion-vector", fileReference: mockDeltaFileReference, request: { parentRef: deltaSections.activeFiles, cursor: null, limit: 100 } }) };
    expect(routeForLatestRevision(deep, overview)).toEqual({ root: "file", file: deltaRoute({ page: "active-files" }) });
    const cdf: InspectionRoute = { root: "file", file: deltaRoute({ page: "cdf-file", actionRef: "delta-action-0123456789abcdef0123-1-1", fileReference: mockDeltaCdfFileReference, within: null, request: { parentRef: deltaSections.actionOccurrences, cursor: null, limit: 100 } }) };
    const nested = routeToParquetLevel(cdf, { page: "row-groups" });
    expect(addressedFileReference(nested)).toBe(mockDeltaCdfFileReference);
    expect(addressedParquetPage(nested)).toEqual({ page: "row-groups" });
    expect(inspectionRouteKey(nested)).not.toContain("_change_data");
    expect(routeForLatestRevision(nested, overview)).toEqual({ root: "file", file: deltaRoute({ page: "cdf" }) });
  });
});
