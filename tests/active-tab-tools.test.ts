import { describe, expect, test } from "bun:test";
import {
  createCompleteFormatFrontendsForTest,
  createReducedFormatFrontendsForTest,
} from "../src/formats/frontend";
import type { DocumentPreviewSlot, InspectionRoute } from "../src/types";
import { PARQUET_PAGES, mockOverview, parquetDocument, recordedPage, recordedRows } from "./documentFixtures";
import { sessionBinding } from "./sessionFixtures";
import { sourceOnlyPlugin } from "./sourceOnlyPlugin";
import { projectActiveTabTools } from "./workspaceFixtures";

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
      properties: null,
      preview: null,
      physicalEntries: null,
      runResult: null,
    });
  });

  test("a File Tab offers the Properties Tool and the fixed Preview Tool, the Properties Tool stating the landing page's file blocks", () => {
    const tools = projectActiveTabTools(sessionBinding());
    expect(tools.activeTabKind).toBe("file");
    expect(tools.availableViews).toEqual(["workspaceExplorer", "activeTabOutline", "properties", "preview"]);
    if (tools.activeTabKind !== "file") throw new Error("Expected File Tools");
    // The landing page's `file` blocks are the Properties Tool's (ADR-0156, ADR-0158).
    const landing = mockOverview.document.pages[0]!;
    const fileBlocks = landing.blocks.flatMap((block, index) => block.tool === "file" ? [index] : []);
    expect(fileBlocks.length).toBeGreaterThan(0);
    expect(tools.properties.blocks.map(({ index }) => index)).toEqual(fileBlocks);
    // The landing page's file-scope rows are the Preview Tool's to read.
    expect(tools.preview?.blocks.map(({ block }) => block.type)).toEqual(["rows"]);
    expect(tools.preview?.slot).toBeNull();
    expect(tools.physicalEntries).toBeNull();
  });

  test("the Properties Tool states the file's facts on every route of the Tab", () => {
    const onSchema = projectActiveTabTools(sessionBinding({ route: route("schema") }));
    const onQuery = projectActiveTabTools(sessionBinding({ route: { root: "query" } }));
    const onLanding = projectActiveTabTools(sessionBinding());
    if (onSchema.activeTabKind !== "file" || onQuery.activeTabKind !== "file" || onLanding.activeTabKind !== "file") {
      throw new Error("Expected File Tools");
    }
    expect(onSchema.properties.blocks).toEqual(onLanding.properties.blocks);
    expect(onQuery.properties.blocks).toEqual(onLanding.properties.blocks);
    expect(onQuery.availableViews).toContain("properties");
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
});
