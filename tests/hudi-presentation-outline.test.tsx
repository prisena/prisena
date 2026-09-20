import { describe, expect, test } from "bun:test";
import { createCompleteFormatFrontendsForTest } from "../src/formats/frontend";

const completeFormatFrontends = createCompleteFormatFrontendsForTest();
/** Test-local default: production call sites read the live realm directory. */
const projectInspectionOutline = (
  a0: Parameters<typeof projectInspectionOutlineWith>[0], a1: Parameters<typeof projectInspectionOutlineWith>[1], a2: Parameters<typeof projectInspectionOutlineWith>[2],
  capabilities: Parameters<typeof projectInspectionOutlineWith>[3] = completeFormatFrontends,
) => projectInspectionOutlineWith(a0, a1, a2, capabilities);

import { renderToStaticMarkup } from "react-dom/server";
import { mockHudiFileRef, mockHudiOverview, mockHudiPage } from "../src/api/hudiBrowserFixtures";
import { HudiOverviewPage, HudiRoutePage } from "../src/components/hudi/HudiStructureViews";
import { I18nProvider } from "../src/i18n";
import { inspectionOutlineAncestorIds, projectInspectionOutline as projectInspectionOutlineWith } from "../src/components/workbench/inspectionOutlineModel";
import { loadInspectionOutlineRow } from "../src/components/workbench/InspectionSessionOutline";
import type { HudiInspectorActions, HudiInspectorData, HudiPageRequest, InspectionSessionBinding } from "../src/types";
import type { InspectionNavigationLabels } from "../src/components/workbench/inspectionNavigationModel";
import { hudiRoute } from "../src/workbench/inspectionRoute";
import { evidenceWindowRows } from "../src/evidenceWindow";

function inspectorData(): HudiInspectorData {
  return {
    quickLook: {},
    targetKind: "hudiTable",
    overview: mockHudiOverview(),
    revisionRoot: null,
    revisionRootPending: false,
    revisionRootError: null,
    currentPage: null,
    currentPageRequest: null,
    currentPagePending: null,
    currentPageError: null,
    outlinePages: {},
    retainedRaw: null,
    retainedRawPending: false,
    retainedRawError: null,
    nested: null,
    preview: null,
    pageDetail: null,
    query: null,
  };
}

function labels(): InspectionNavigationLabels {
  return {
    fileOverview: "Hudi Overview",
    revision: "Revision",
    query: "Query",
    formatSchema: "Schema",
    rowGroups: "Row Groups",
    rowGroup: (ordinal) => `Row Group #${ordinal}`,
    columnChunk: (ordinal) => `Column Chunk #${ordinal}`,
    page: (ordinal) => `Page #${ordinal}`,
    storedPayload: "Stored payload",
    loading: "Loading",
    hudi: {
      boundInstant: "Bound Instant",
      contract: "Table / Key Contract",
      timeline: "Active / LSM Timeline",
      instantMetadata: "Instant Metadata",
      partitions: "Partitions",
      fileGroups: "File Groups",
      fileSlices: "File Slices",
      artifacts: "Base / Log Artifacts",
      logBlocks: "Native Log Blocks",
      activeBaseFiles: "Active Base Files",
      operations: "Operations",
      capabilities: "Capabilities",
      providerInventory: "Provider Inventory",
      resourceAccount: "Resource Account",
      rawValues: "Raw Retained Values",
    },
  } as InspectionNavigationLabels;
}

function session(route: InspectionSessionBinding["route"], data = inspectorData()): InspectionSessionBinding {
  const overview = data.overview ?? mockHudiOverview();
  return {
    tab: {
      tabId: overview.sessionId,
      kind: "file",
      route: route.root === "run" ? { root: "query" } : route,
      sessionId: overview.sessionId,
      targetKind: "hudiTable",
      sourceName: overview.sourceName,
      sourcePath: overview.sourcePath,
      sourceRevision: overview.sourceRevision,
      fileSize: overview.fileSize,
      modifiedAt: overview.modifiedAt,
      openedAt: overview.modifiedAt,
      duplicateOrdinal: 1,
      presentation: { state: "live" as const },
      resourceReport: "notReported" as const,
      hasError: false,
      closing: false,
    },
    route,
    data,
    latestRun: null,
    ui: {
      quickLookExpanded: [],
      quickLookHover: null,
      quickLookRowFilter: {},
      activeSection: "overview",
      selectedRowGroup: null,
      selectedColumn: null,
      busy: null,
      error: null,
      errorCategory: null,
      queryDraft: "SELECT * FROM data",
    },
    actions: { targetKind: "hudiTable" } as InspectionSessionBinding["actions"],
  };
}

describe("Hudi Account Grid and Outline", () => {
  test("renders exact Instant, table contract and numeric account", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <HudiOverviewPage data={inspectorData()} onNavigate={() => {}} />
      </I18nProvider>,
    );
    // The target's own identity band, as every other format's Overview opens.
    expect(markup).toContain("source-heading is-hudiTable");
    expect(markup).toContain(mockHudiOverview().sourceName);
    expect(markup).toContain("Bound Instant");
    expect(markup).toContain("20260830010101");
    expect(markup).toContain("Table / Key Contract");
    // Provider eligibility and the independent remeasurement close the page as
    // its boundary rather than sitting in the identity band.
    expect(markup).toContain("Hudi table provider eligibility");
    expect(markup).toContain("Table Query provider");
    expect(markup).toContain("Eligible");
    expect(markup).not.toContain("Public Query omitted from this build");
    // The retained resource vector's camelCase field names are an internal
    // identifier, not a landing-page reading; they moved to their own page.
    expect(markup).not.toContain("retainedStringBytes");
    expect(markup).not.toContain("collectionAllocationBytes");
  });

  test("gives the Overview a drillable claims band and two landing cards", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <HudiOverviewPage data={inspectorData()} onNavigate={() => {}} />
      </I18nProvider>,
    );
    expect(markup).toContain("Metadata lineage");
    expect(markup).toContain("Current state");
    for (const section of ["File Slices", "Active Base Files", "Active / LSM Timeline"]) {
      expect(markup).toContain(`aria-label="Open ${section}"`);
    }
  });

  test("names every measure of the retained resource vector in words", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <HudiRoutePage
          data={inspectorData()}
          actions={{ targetKind: "hudiTable" } as HudiInspectorActions}
          route={{ page: "resource-account" }}
          onNavigate={() => {}}
        />
      </I18nProvider>,
    );
    expect(markup).toContain("Retained string bytes");
    expect(markup).toContain("Collection allocation bytes");
    expect(markup).not.toContain("retainedStringBytes");
  });

  test("offers row drills only when a Hudi detail route exists", () => {
    const listing = (
      kind: HudiPageRequest["kind"],
      route: "timeline" | "instant-metadata" | "partitions" | "file-groups"
        | "file-slices" | "log-blocks" | "active-base-files" | "artifacts" | "raw-values",
    ) => {
      const request: HudiPageRequest = { kind, parentRef: null, offset: 0, limit: 100 };
      return renderToStaticMarkup(
        <I18nProvider locale="en">
          <HudiRoutePage
            data={{ ...inspectorData(), currentPage: mockHudiPage(request), currentPageRequest: request }}
            actions={{ targetKind: "hudiTable" } as HudiInspectorActions}
            route={{ page: route, request }}
            onNavigate={() => {}}
          />
        </I18nProvider>,
      );
    };

    for (const [kind, route, evidence] of [
      ["timelineOccurrences", "timeline", ".hoodie/20260830010101.commit"],
      ["instantMetadata", "instant-metadata", "UPSERT"],
      ["partitions", "partitions", "region=west"],
      ["fileGroups", "file-groups", "file-1"],
      ["fileSlices", "file-slices", "file-1 · 20260830010101"],
      ["logBlocks", "log-blocks", "Ordinal 0 · avroData"],
    ] as const) {
      const markup = listing(kind, route);
      expect(markup).toContain(evidence);
      expect(markup).not.toContain(`aria-label="Open ${evidence}"`);
    }
    for (const [kind, route, evidence] of [
      ["activeBaseFiles", "active-base-files", "region=west/base.parquet"],
      ["artifacts", "artifacts", "region=west/base.parquet"],
      ["rawValues", "raw-values", "commit metadata"],
    ] as const) {
      expect(listing(kind, route)).toContain(`aria-label="Open ${evidence}"`);
    }
  });

  test("keeps the complete tree default-collapsed and uses Outline paging", async () => {
    const loads: HudiPageRequest[] = [];
    const active = session({ root: "file", file: hudiRoute({ page: "overview" }) });
    active.actions = {
      targetKind: "hudiTable",
      loadRevisionPage: async (request) => {
        loads.push(request);
      },
    } as InspectionSessionBinding["actions"];
    expect(
      projectInspectionOutline(active, labels(), new Set()).map((row) => row.label),
    // The Outline root names the table the Session is bound to, not its Route.
    ).toEqual([mockHudiOverview().sourceName, "Revision", "Query"]);
    const rows = projectInspectionOutline(active, labels(), new Set(["file"]));
    expect(rows.map((row) => row.label)).toContain("Native Log Blocks");
    const timeline = rows.find((row) => row.id === "hudi-timeline");
    if (!timeline) throw new Error("timeline row");
    await loadInspectionOutlineRow(active, timeline, () => {});
    // One window length for every listing (ADR-0078), not a per-site constant.
    expect(loads).toEqual([{ kind: "timelineOccurrences", parentRef: null, offset: 0, limit: evidenceWindowRows() }]);
  });

  test("reveals an active base file through Page and Stored payload", () => {
    const request = {
      kind: "activeBaseFiles" as const,
      parentRef: null,
      offset: 0,
      limit: 100,
    };
    const page = mockHudiPage(request);
    const route = {
      root: "file" as const,
      file: hudiRoute({
        page: "active-base-file",
        fileRef: mockHudiFileRef,
        within: {
          page: "page-stored-payload",
          rowGroup: 2,
          column: 3,
          parquetPage: 5,
        },
        request,
      }),
    };
    const active = session(route, {
      ...inspectorData(),
      currentPage: page,
      currentPageRequest: request,
    });
    const ancestors = inspectionOutlineAncestorIds(active);
    const rows = projectInspectionOutline(active, labels(), new Set(ancestors));
    expect(rows.map((row) => row.label)).toContain("Stored payload");
    expect(rows.map((row) => row.label)).toContain("Page #5");
  });
});
