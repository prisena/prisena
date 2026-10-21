import { describe, expect, test } from "bun:test";
import {
  createCompleteFormatFrontendsForTest,
  createReducedFormatFrontendsForTest,
} from "../src/formats/frontend";
import type { DocumentPreviewSlot, InspectionRoute } from "../src/types";
import { PARQUET_PAGES, mockOverview, parquetDocument, recordedPage, recordedRows } from "./documentFixtures";
import { runExecution, sessionBinding } from "./sessionFixtures";
import { sourceOnlyPlugin } from "./sourceOnlyPlugin";
import { projectActiveTabTools, runTabBinding } from "./workspaceFixtures";
import { mockQueryRun } from "./tabularFixtures";

function route(pageId: string): Extract<InspectionRoute, { root: "file" }> {
  return pageId === "overview"
    ? { root: "file", file: { kind: "parquetFile", page: { page: "overview" } } }
    : { root: "file", file: { kind: "parquetFile", page: { page: "document", pageId } } };
}

// Page #1 as projected, and as its detail read (ADR-0160) completes it.
const projected = recordedPage(parquetDocument, PARQUET_PAGES.page001, "page:0:0:1");
const completed = recordedPage(parquetDocument, PARQUET_PAGES.page001Detail, "page:0:0:1");
const pageDescriptor = {
  id: "page:0:0:1", title: projected.title, breadcrumbs: projected.breadcrumbs, load: PARQUET_PAGES.page001,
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

/** The active File Tab's Tools, failing the test for any other Tab. */
function fileTools(binding: ReturnType<typeof sessionBinding>) {
  const tools = projectActiveTabTools(binding);
  if (tools.activeTabKind !== "file") throw new Error("Expected File Tools");
  return tools;
}

describe("active Tab Tool availability", () => {
  test("admits only shell Tools when no Tab is active", () => {
    expect(projectActiveTabTools(null)).toEqual({
      activeTabKind: "none",
      availableViews: ["workspaceExplorer", "activeTabOutline"],
      properties: null,
      preview: null,
      physicalEntries: null,
      selectedBytes: null,
    });
  });

  test("a File Tab offers the Properties Tool and the fixed Preview Tool, the Properties Tool stating the landing page's file blocks", () => {
    const tools = projectActiveTabTools(sessionBinding());
    expect(tools.activeTabKind).toBe("file");
    expect(tools.availableViews).toEqual(["workspaceExplorer", "activeTabOutline", "properties", "preview"]);
    if (tools.activeTabKind !== "file") throw new Error("Expected File Tools");
    // The landing page's `file` blocks are the Properties Tool's (ADR-0156, ADR-0158).
    const landing = mockOverview.document.pages[0]!;
    const fileBlocks = landing.blocks.flatMap((block, index) => block.tool === "properties" ? [index] : []);
    expect(fileBlocks.length).toBeGreaterThan(0);
    expect(tools.properties.blocks.map(({ index }) => index)).toEqual(fileBlocks);
    // The landing page's file-scope rows are the Preview Tool's to read.
    expect(tools.preview?.blocks.map(({ block }) => block.type)).toEqual(["rows"]);
    expect(tools.preview?.slot).toBeNull();
    expect(tools.physicalEntries).toBeNull();
  });

  test("Run Tools read only the active Run Tab's own terminal evidence", () => {
    const tab = runTabBinding(mockQueryRun.runId);
    const delivered = projectActiveTabTools(sessionBinding({ tab, runSnapshot: mockQueryRun }));
    expect(delivered.availableViews).toEqual([
      "workspaceExplorer", "activeTabOutline", "properties", "runResults", "planOperator",
    ]);
    const file = projectActiveTabTools(sessionBinding({ runSnapshot: mockQueryRun }));
    expect(file.availableViews).not.toContain("runResults");
    expect(file.availableViews).not.toContain("planOperator");
    const waiting = projectActiveTabTools(sessionBinding({ tab: runTabBinding(mockQueryRun.runId, {
      execution: runExecution({ runId: mockQueryRun.runId, state: "running" }),
    }), runSnapshot: mockQueryRun }));
    expect(waiting.availableViews).not.toContain("runResults");
    const mismatched = projectActiveTabTools(sessionBinding({ tab: runTabBinding("another-run"), runSnapshot: mockQueryRun }));
    expect(mismatched.availableViews).not.toContain("runResults");
    expect(mismatched.availableViews).not.toContain("planOperator");
    const failed = projectActiveTabTools(sessionBinding({ tab: runTabBinding(mockQueryRun.runId, {
      execution: runExecution({ runId: mockQueryRun.runId, state: "failed" }),
    }), runEvidence: mockQueryRun.evidence }));
    expect(failed.availableViews).toContain("runResults");
    expect(failed.availableViews).toContain("planOperator");
  });

  test("the Properties Tool states the file on its landing page and stands it in where a route states none of its own", () => {
    const onLanding = fileTools(sessionBinding());
    expect(onLanding.properties).toMatchObject({ isFile: true, pending: false, pageId: "overview" });
    // The Query root is the file's; it has no subject of its own.
    const onQuery = fileTools(sessionBinding({ route: { root: "query" } }));
    expect(onQuery.availableViews).toContain("properties");
    expect(onQuery.properties).toMatchObject({ isFile: true, pending: false, pageId: "overview" });
    expect(onQuery.properties.blocks).toEqual(onLanding.properties.blocks);
    // Nor has the Schema page, which lists the file's fields.
    const schema = recordedPage(parquetDocument, PARQUET_PAGES.schema, "schema");
    const onSchema = fileTools(sessionBinding({
      route: route("schema"),
      document: { pages: { schema: { status: "loaded", page: schema } } },
    }));
    expect(onSchema.properties).toMatchObject({ isFile: true, pending: false, pageId: "overview" });
    expect(onSchema.properties.blocks).toEqual(onLanding.properties.blocks);
  });

  test("the Properties Tool states a page's own subject, and nothing yet while the page is read", () => {
    // ADR-0158: a Row Group page leaves its own facts to the Tool.
    const rowGroup = recordedPage(parquetDocument, PARQUET_PAGES.rowGroup0, "row-group:0");
    const descriptor = { id: "row-group:0", title: rowGroup.title, breadcrumbs: rowGroup.breadcrumbs, load: PARQUET_PAGES.rowGroup0 };
    const read = fileTools(sessionBinding({
      route: route("row-group:0"),
      document: {
        descriptors: { "row-group:0": descriptor },
        pages: { "row-group:0": { status: "loaded", page: rowGroup } },
      },
    }));
    expect(read.properties).toMatchObject({
      isFile: false, pending: false,
      pageId: "row-group:0", title: "Row Group #0", icon: "rowGroup", pageKind: "Row group",
    });
    expect(read.properties.blocks.map(({ block }) => block.type === "keyValues" ? block.title : block.type))
      .toEqual(["Structure", "Physical layout", "Auxiliary structures"]);
    // Before its read the page states nothing yet, rather than the file's.
    const unread = fileTools(sessionBinding({
      route: route("row-group:0"),
      document: { descriptors: { "row-group:0": descriptor } },
    }));
    expect(unread.properties).toMatchObject({ isFile: false, pending: true, blocks: [] });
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

  test("a Tool names the page's subject as its subject bar does: the file on the landing page, else the page", () => {
    const landing = projectActiveTabTools(sessionBinding());
    if (landing.activeTabKind !== "file" || !landing.preview) throw new Error("Expected the landing page's Preview");
    expect(landing.preview.subjectName).toBe(sessionBinding().tab.sourceName);
    expect(landing.preview.subjectName).not.toBe(landing.preview.pageTitle);
    const page = projectActiveTabTools(sessionBinding({
      route: route("page:0:0:1"),
      document: {
        descriptors: { "page:0:0:1": pageDescriptor },
        pages: { "page:0:0:1": { status: "loaded", page: completed } },
      },
    }));
    if (page.activeTabKind !== "file" || !page.physicalEntries) throw new Error("Expected Physical entries");
    expect(page.physicalEntries.subjectName).toBe(page.physicalEntries.pageTitle);
    expect(page.physicalEntries.subjectName).toBe("Page #1");
  });

  test("a page with physical blocks admits the Physical entries Tool; its projection before its detail read does not", () => {
    const current = sessionBinding({
      route: route("page:0:0:1"),
      document: {
        descriptors: { "page:0:0:1": pageDescriptor },
        pages: { "page:0:0:1": { status: "loaded", page: completed } },
      },
    });
    const tools = projectActiveTabTools(current);
    expect(tools.availableViews).toContain("physicalEntries");
    if (tools.activeTabKind !== "file") throw new Error("Expected File Tools");
    expect(tools.physicalEntries?.pageId).toBe("page:0:0:1");
    expect(tools.physicalEntries?.blocks.every(({ block }) => block.tool === "physical")).toBe(true);
    // The page as projected, its detail read still running, admits nothing,
    // and neither does the route before any read.
    const reading = projectActiveTabTools(sessionBinding({
      route: route("page:0:0:1"),
      document: {
        descriptors: { "page:0:0:1": pageDescriptor },
        pages: { "page:0:0:1": { status: "loading", requestId: "detail-1", page: projected, detail: true } },
      },
    }));
    expect(reading.availableViews).not.toContain("physicalEntries");
    const unread = projectActiveTabTools(sessionBinding({
      route: route("page:0:0:1"),
      document: { descriptors: { "page:0:0:1": pageDescriptor } },
    }));
    expect(unread.availableViews).not.toContain("physicalEntries");
  });

  test("a page's Bytes page keeps the page's Tools and adds its Selected bytes Tool (ADR-0178)", () => {
    const onPage = route("page:0:0:1");
    const onBytes: InspectionRoute = { root: "file", file: { ...onPage.file, view: "bytes" } };
    const document = {
      descriptors: { "page:0:0:1": pageDescriptor },
      pages: { "page:0:0:1": { status: "loaded" as const, page: completed } },
      preview: previewSlot("page:0:0:1"),
    };
    const page = fileTools(sessionBinding({ route: onPage, document }));
    const bytes = fileTools(sessionBinding({ route: onBytes, document }));
    // Properties, Physical entries and Preview follow the page; the Selected
    // byte Tool is the Bytes page's own, after Physical entries.
    expect(page.availableViews).not.toContain("selectedBytes");
    expect(page.selectedBytes).toBeNull();
    expect(bytes.availableViews).toEqual([...page.availableViews, "selectedBytes"]);
    expect(bytes.physicalEntries?.pageId).toBe("page:0:0:1");
    expect(bytes.preview?.slot?.pageId).toBe("page:0:0:1");
    expect(bytes.properties).toEqual(page.properties);
    expect(bytes.selectedBytes).toMatchObject({
      kind: "selectedBytes",
      pageId: "page:0:0:1",
      tabId: page.properties.tabId,
      subjectName: page.physicalEntries?.subjectName,
    });
    expect(bytes.selectedBytes?.block.type).toBe("bytes");
    expect(bytes.selectedBytes?.block.views.map((view) => view.label)).toEqual(["On disk", "Decompressed"]);
    // A Bytes page whose page has not brought its bytes has no byte to state.
    const unread = fileTools(sessionBinding({
      route: onBytes,
      document: { descriptors: { "page:0:0:1": pageDescriptor } },
    }));
    expect(unread.availableViews).not.toContain("selectedBytes");
    expect(unread.selectedBytes).toBeNull();
  });

  test("the Preview Tool follows the producer's declaration, not a Worker's callability", () => {
    const reduced = createReducedFormatFrontendsForTest({ declared: ["parquet.recognize", "parquet.open"] });
    expect(projectActiveTabTools(sessionBinding(), reduced).availableViews).toContain("preview");
    // A producer that declares no data Preview has no Preview Tool at all.
    const openOnly = createCompleteFormatFrontendsForTest([sourceOnlyPlugin("parquet-source").frontend]);
    expect(projectActiveTabTools(sessionBinding(), openOnly).availableViews).not.toContain("preview");
  });
});
