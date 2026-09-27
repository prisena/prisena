import { describe, expect, test } from "bun:test";
import { projectActiveTabTools as projectActiveTabToolsWith } from "../src/components/workbench/activeTabTools";
import {
  createCompleteFormatFrontendsForTest,
  createReducedFormatFrontendsForTest,
} from "../src/formats/frontend";
import type { DocumentPreviewSlot, InspectionRoute } from "../src/types";
import { PARQUET_PAGES, mockOverview, parquetDocument, recordedPage, recordedRows } from "./documentFixtures";
import { fileTabBinding, sessionBinding } from "./sessionFixtures";
import { mockQueryRun } from "./tabularFixtures";
import { sourceOnlyPlugin } from "./sourceOnlyPlugin";

const completeFormatFrontends = createCompleteFormatFrontendsForTest();
/** Test-local default: production call sites read the live realm directory. */
const projectActiveTabTools = (
  a0: Parameters<typeof projectActiveTabToolsWith>[0],
  capabilities: Parameters<typeof projectActiveTabToolsWith>[1] = completeFormatFrontends,
) => projectActiveTabToolsWith(a0, capabilities);

function route(pageId: string): Extract<InspectionRoute, { root: "file" }> {
  return pageId === "overview"
    ? { root: "file", file: { kind: "parquetFile", page: { page: "overview" } } }
    : { root: "file", file: { kind: "parquetFile", page: { page: "document", pageId } } };
}

const detail = recordedPage(parquetDocument, PARQUET_PAGES.pageDetail001, "page-detail:0:0:1");
const detailDescriptor = {
  id: "page-detail:0:0:1", title: detail.title, breadcrumbs: detail.breadcrumbs, load: PARQUET_PAGES.pageDetail001,
};

function previewSlot(pageId: string): DocumentPreviewSlot {
  return {
    pageId,
    title: "Logical rows of the file",
    operation: PARQUET_PAGES.filePreview,
    rows: { requestId: "preview-1", offset: 0, limit: 50, loading: false, error: null,
      data: recordedRows(parquetDocument, PARQUET_PAGES.filePreview) },
  };
}

describe("active Tab Tool availability", () => {
  test("admits only shell Tools when no Tab is active", () => {
    expect(projectActiveTabTools(null)).toEqual({
      activeTabKind: "none",
      availableViews: ["workspaceExplorer", "activeTabOutline"],
      evidence: null,
      preview: null,
      physicalEntries: null,
      runResult: null,
    });
  });

  test("a File Tab offers Evidence and the fixed Preview Tool, stating the page's evidence blocks", () => {
    const tools = projectActiveTabTools(sessionBinding());
    expect(tools.activeTabKind).toBe("file");
    expect(tools.availableViews).toEqual(["workspaceExplorer", "activeTabOutline", "evidence", "preview"]);
    if (tools.activeTabKind !== "file") throw new Error("Expected File Tools");
    // Every key-value block of the landing page is stated beside it.
    const landing = mockOverview.document.pages[0]!;
    expect(tools.evidence?.blocks.map(({ index }) => index)).toEqual(
      landing.blocks.flatMap((block, index) => block.type === "keyValues" && block.tool === undefined ? [index] : []),
    );
    // The landing page's file-scope rows are the Preview Tool's to read.
    expect(tools.preview?.blocks.map(({ block }) => block.type)).toEqual(["rows"]);
    expect(tools.preview?.slot).toBeNull();
    expect(tools.physicalEntries).toBeNull();
  });

  test("the Preview slot belongs only to the page it was read from", () => {
    const onLanding = projectActiveTabTools(sessionBinding({ document: { preview: previewSlot("overview") } }));
    expect(onLanding.activeTabKind === "file" ? onLanding.preview?.slot?.pageId : null).toBe("overview");
    const elsewhere = projectActiveTabTools(sessionBinding({
      route: route("schema"),
      document: { preview: previewSlot("overview") },
    }));
    expect(elsewhere.activeTabKind === "file" ? elsewhere.preview?.slot : undefined).toBeNull();
  });

  test("a page with physical blocks admits the Physical entries Tool; mere navigation does not", () => {
    const current = sessionBinding({
      route: route("page-detail:0:0:1"),
      document: {
        descriptors: { "page-detail:0:0:1": detailDescriptor },
        pages: { "page-detail:0:0:1": { status: "loaded", page: detail } },
      },
    });
    const tools = projectActiveTabTools(current);
    expect(tools.availableViews).toContain("physicalEntries");
    if (tools.activeTabKind !== "file") throw new Error("Expected File Tools");
    expect(tools.physicalEntries?.pageId).toBe("page-detail:0:0:1");
    expect(tools.physicalEntries?.blocks.every(({ block }) => block.tool === "physical")).toBe(true);
    // The same route before its explicit read admits nothing.
    const unread = projectActiveTabTools(sessionBinding({
      route: route("page-detail:0:0:1"),
      document: { descriptors: { "page-detail:0:0:1": detailDescriptor } },
    }));
    expect(unread.availableViews).not.toContain("physicalEntries");
  });

  test("the Preview Tool follows the producer's declaration, not a Worker's callability", () => {
    const reduced = createReducedFormatFrontendsForTest({ declared: ["parquet.recognize", "parquet.open"] });
    expect(projectActiveTabTools(sessionBinding(), reduced).availableViews).toContain("preview");
    // A producer that declares no data Preview has no Preview Tool at all.
    const openOnly = createCompleteFormatFrontendsForTest([sourceOnlyPlugin("parquet-source").frontend]);
    expect(projectActiveTabTools(sessionBinding(), openOnly).availableViews).not.toContain("preview");
  });

  test("a Run Tab exposes only its immutable result", () => {
    const tab = {
      ...fileTabBinding(),
      kind: "run" as const,
      tabId: "run-tab",
      runId: mockQueryRun.runId,
      route: { root: "run" as const, page: "results" as const },
      producer: null,
    };
    const tools = projectActiveTabTools(sessionBinding({ tab, runSnapshot: mockQueryRun, latestRun: mockQueryRun }));
    expect(tools).toMatchObject({
      activeTabKind: "run",
      availableViews: ["workspaceExplorer", "activeTabOutline", "runResult"],
      preview: null,
      physicalEntries: null,
      runResult: { run: mockQueryRun },
    });
  });
});
