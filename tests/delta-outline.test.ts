import { describe, expect, test } from "bun:test";
import { createCompleteFormatFrontendsForTest } from "../src/formats/frontend";

const completeFormatFrontends = createCompleteFormatFrontendsForTest();
/** Test-local default: production call sites read the live realm directory. */
const projectInspectionOutline = (
  a0: Parameters<typeof projectInspectionOutlineWith>[0], a1: Parameters<typeof projectInspectionOutlineWith>[1], a2: Parameters<typeof projectInspectionOutlineWith>[2],
  capabilities: Parameters<typeof projectInspectionOutlineWith>[3] = completeFormatFrontends,
) => projectInspectionOutlineWith(a0, a1, a2, capabilities);

import { deltaSections, mockDeltaCdfFileReference, mockDeltaFileReference, mockDeltaOverview, mockDeltaPage } from "../src/api/deltaBrowserFixtures";
import { deltaPageKey } from "../src/workbench/deltaRevisionState";
import { projectInspectionOutline as projectInspectionOutlineWith } from "../src/components/workbench/inspectionOutlineModel";
import { loadInspectionOutlineRow } from "../src/components/workbench/InspectionSessionOutline";
import type { InspectionNavigationLabels } from "../src/components/workbench/inspectionNavigationModel";
import type { DeltaPageRequest, InspectionSessionBinding } from "../src/types";
import { deltaRoute } from "../src/workbench/inspectionRoute";
import { evidenceWindowRows } from "../src/evidenceWindow";

const labels = {
  fileOverview: "Delta Overview",
  revision: "Revision",
  query: "Query",
  loading: "Loading",
  delta: {
    boundVersion: "Bound Version",
    protocol: "Protocol & Features",
    metadata: "Metadata & Schema",
    capabilities: "Capabilities",
    logArtifacts: "Log & Checkpoint Ledger",
    actionOccurrences: "Action Occurrences",
    cdf: "Change Data Feed",
    activeFiles: "Active Files",
    tombstones: "Tombstones",
    providerInventory: "Provider Inventory",
  },
} as InspectionNavigationLabels;
function session(loads: DeltaPageRequest[]): InspectionSessionBinding { const overview = mockDeltaOverview(); return { tab: { tabId: overview.sessionId, kind: "file", route: { root: "file", file: deltaRoute({ page: "overview" }) }, sessionId: overview.sessionId, targetKind: "deltaTable", sourceName: overview.sourceName, sourcePath: overview.sourcePath, sourceRevision: overview.sourceRevision, fileSize: overview.fileSize, modifiedAt: overview.modifiedAt, openedAt: overview.modifiedAt, duplicateOrdinal: 1, presentation: { state: "live" as const }, resourceReport: "notReported" as const, hasError: false, closing: false }, route: { root: "file", file: deltaRoute({ page: "overview" }) }, data: { quickLook: {}, targetKind: "deltaTable", overview, revisionRoot: null, revisionRootPending: false, revisionRootError: null, currentPage: null, currentPageRequest: null, currentPagePending: null, currentPageError: null, outlinePages: {}, nested: null, preview: null, pageDetail: null, query: null }, latestRun: null, ui: { quickLookExpanded: [], quickLookHover: null, quickLookRowFilter: {}, activeSection: "overview", selectedRowGroup: null, selectedColumn: null, busy: null, error: null, errorCategory: null, queryDraft: "SELECT * FROM data" }, actions: { targetKind: "deltaTable", loadRevisionPage: async (request) => { loads.push(request); } } as InspectionSessionBinding["actions"] }; }
describe("Delta independent Outline", () => {
  test("is complete, default-collapsed, and loads through the Outline lane", async () => {
    const loads: DeltaPageRequest[] = []; const active = session(loads); const collapsed = projectInspectionOutline(active, labels, new Set()); // The Outline root names the table the Session is bound to, not its Route.
    expect(collapsed.map((row) => row.label)).toEqual([mockDeltaOverview().sourceName, "Revision", "Query"]);
    const rows = projectInspectionOutline(active, labels, new Set(["file"])); expect(rows.map((row) => row.label)).toEqual([mockDeltaOverview().sourceName, "Bound Version", "Protocol & Features", "Metadata & Schema", "Log & Checkpoint Ledger", "Action Occurrences", "Change Data Feed", "Active Files", "Tombstones", "Capabilities", "Provider Inventory", "Revision", "Query"]);
    const log = rows.find((row) => row.id === "delta-log"); if (!log) throw new Error("Delta log row"); await loadInspectionOutlineRow(active, log, () => {}); // One window length for every listing (ADR-0078), not a per-site constant.
    expect(loads).toEqual([{ parentRef: deltaSections.logArtifacts, cursor: null, offset: 0, limit: evidenceWindowRows() }]);
  });
  test("deduplicates one active file retained by both route and Outline lanes", () => {
    const base = session([]); const request = { parentRef: deltaSections.activeFiles, cursor: null, limit: 100 }; const page = mockDeltaPage(request, "activeFiles");
    const active: InspectionSessionBinding = { ...base, route: { root: "file", file: deltaRoute({ page: "active-file", fileReference: mockDeltaFileReference, within: { page: "row-groups" }, request }) }, data: base.data.targetKind === "deltaTable" ? { ...base.data, currentPage: page, currentPageRequest: request, outlinePages: { [deltaPageKey(request)]: page } } : base.data };
    const rows = projectInspectionOutline(active, { ...labels, formatSchema: "Schema", rowGroups: "Row Groups" } as InspectionNavigationLabels, new Set(["file", "delta-active", `delta-file:${mockDeltaFileReference}`]));
    expect(rows.filter((row) => row.id === `delta-row-groups:${mockDeltaFileReference}`)).toHaveLength(1);
  });
  test("reveals a CDF physical member beneath the Change Data Feed account", () => {
    const base = session([]); const request = { parentRef: deltaSections.actionOccurrences, cursor: null, limit: 100 }; const page = mockDeltaPage(request, "actionOccurrences");
    const active: InspectionSessionBinding = { ...base, route: { root: "file", file: deltaRoute({ page: "cdf-file", actionRef: "delta-action-0123456789abcdef0123-1-1", fileReference: mockDeltaCdfFileReference, within: { page: "row-groups" }, request }) }, data: base.data.targetKind === "deltaTable" ? { ...base.data, currentPage: page, currentPageRequest: request, outlinePages: { [deltaPageKey(request)]: page } } : base.data };
    const expanded = new Set(["file", "delta-cdf", `delta-cdf-file:${mockDeltaCdfFileReference}`]);
    const rows = projectInspectionOutline(active, { ...labels, formatSchema: "Schema", rowGroups: "Row Groups" } as InspectionNavigationLabels, expanded);
    expect(rows.some((row) => row.id === `delta-cdf-file:${mockDeltaCdfFileReference}`)).toBe(true);
    expect(rows.some((row) => row.id === `delta-row-groups:${mockDeltaCdfFileReference}`)).toBe(true);
  });
});
