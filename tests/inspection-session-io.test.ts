import { afterEach, beforeEach, describe, expect, spyOn, test } from "bun:test";
import { inspectorApi } from "../src/api";
import { DOCUMENT_PAGE_SCHEMA, landingPageId } from "../src/formats/frontend/documentModel";
import type {
  DocumentBlock,
  DocumentLinkTarget,
  DocumentOperationRef,
  DocumentOverview,
  DocumentPage,
  InspectionRoute,
} from "../src/types";
import { documentFileRoute } from "../src/workbench/inspectionRoute";
import { DocumentReadRefusedError, createInspectionSessionIO } from "../src/workbench/useInspectionSessionIO";
import { reduceWorkspaceAction } from "../src/workbench/useWorkspaceReducer";
import { createInspectorWorkspaceState, type InspectorWorkspaceAction } from "../src/workbench/workspaceReducer";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";
import { createFormatCapabilitiesFromDirectory, type FormatCapabilities } from "../src/formats/frontend";
import {
  ENTRY,
  EPOCH,
  PARQUET_FUNCTION_IDS,
  PARQUET_PROVIDER,
  directoryWire,
  implementationWire,
  workerWire,
} from "./formatCapabilityFixtures";
import { completeNativeCapabilities, functionClass } from "./nativeHostFake";
import { sameOperation } from "../src/workbench/documentState";
import {
  PARQUET_PAGES,
  mockOverview,
  mockRemoteOverview,
  parquetDocument,
  recordedPage,
  recordedRows,
} from "./documentFixtures";

/**
 * The Workbench's one Session I/O over a recorded Parquet document
 * (ADR-0155 decision 5): every read is counted at the API seam, replayed
 * from the Worker's recordings, and checked against the rules the brief
 * sets — navigation projects retained pages only, a page that reads the
 * source waits for its link or its own Read, Preview reads only on request,
 * and a reply lands only while its lease holds.
 */

const producer = { workerGroupId: PARQUET_PROVIDER, entryReference: ENTRY, epochReference: EPOCH };
const overview: DocumentOverview = { ...mockOverview, sessionId: "session-io", worker: producer };

type Call = readonly [kind: "page" | "rows", functionId: string, request: unknown, admitsOrOffset: unknown];

let calls: Call[] = [];
let failNext: string | null = null;
/** A test's own reply to some operations, before the recordings answer. */
let respond: ((read: DocumentOperationRef) => unknown) | null = null;
let restore: (() => void)[] = [];

beforeEach(() => {
  calls = [];
  failNext = null;
  respond = null;
  const operation = spyOn(inspectorApi, "readDocumentOperation")
    .mockImplementation(async (_sessionId: string, read: DocumentOperationRef, admits: "retainedProjection" | "page") => {
      calls.push(["page", read.functionId, read.request, admits]);
      if (failNext === read.functionId) {
        failNext = null;
        throw new Error(`${read.functionId} failed in this test`);
      }
      return respond?.(read) ?? parquetDocument.projection(read);
    });
  const rows = spyOn(inspectorApi, "readDocumentRows")
    .mockImplementation(async (_sessionId: string, read: DocumentOperationRef, offset: number, limit: number) => {
      calls.push(["rows", read.functionId, read.request, offset]);
      return recordedRows(parquetDocument, read, offset, limit);
    });
  restore = [() => operation.mockRestore(), () => rows.mockRestore()];
});

afterEach(() => {
  for (const undo of restore) undo();
});

function harness(seed: DocumentOverview = overview, formatFunctions: FormatCapabilities = completeNativeCapabilities()) {
  const ref: { current: InspectorWorkspaceState } = { current: createInspectorWorkspaceState(seed) };
  const dispatch = (action: InspectorWorkspaceAction) => {
    const result = reduceWorkspaceAction(ref.current, action);
    if (!result.accepted) return false;
    ref.current = result.state;
    return true;
  };
  const io = createInspectionSessionIO({ workspaceRef: ref, dispatch, formatFunctions });
  const session = () => ref.current.sessions[seed.sessionId]!;
  const tab = () => {
    const current = ref.current.tabs[seed.sessionId];
    if (current?.kind !== "file") throw new Error("the seeded File Tab is gone");
    return current;
  };
  const page = (pageId: string): DocumentPage => {
    const state = session().document.pages[pageId];
    if (state?.status !== "loaded") throw new Error(`${pageId} is not loaded: ${state?.status}`);
    return state.page;
  };
  const route = (pageId: string): Extract<InspectionRoute, { root: "file" }> => ({
    root: "file", file: documentFileRoute(seed.targetKind, pageId, landingPageId(seed)),
  });
  return { ref, dispatch, io, session, tab, page, route, sessionId: seed.sessionId, tabId: seed.sessionId };
}

/** The first deferred-page link a page's blocks carry, optionally the one labelled `label`. */
function deferredLink(page: DocumentPage, label?: string): { target: DocumentLinkTarget; label: string } {
  if (label === "Introspect") return linkTo(page, "page-detail:");
  for (const block of page.blocks) {
    const values = block.type === "table" ? block.rows.flat()
      : block.type === "keyValues" ? block.rows.map((row) => row.value) : [];
    for (const value of values) {
      if (value.kind === "link" && value.target.kind === "deferredPage" && (label === undefined || value.label === label)) {
        return { target: value.target, label: value.label };
      }
    }
  }
  throw new Error(`${page.id} links no deferred page${label ? ` labelled ${label}` : ""}`);
}

/** The deferred-page link whose page id starts with `prefix`. */
function linkTo(page: DocumentPage, prefix: string): { target: DocumentLinkTarget; label: string } {
  for (const block of page.blocks) {
    const values = block.type === "keyValues" ? block.rows.map((row) => row.value)
      : block.type === "table" ? block.rows.flat() : [];
    for (const value of values) {
      if (value.kind === "link" && value.target.kind === "deferredPage" && value.target.page.id.startsWith(prefix)) {
        return { target: value.target, label: value.label };
      }
    }
  }
  throw new Error(`${page.id} links no page ${prefix}…`);
}

function previewBlockIndex(page: DocumentPage): number {
  const index = page.blocks.findIndex((block: DocumentBlock) => block.type === "rows");
  if (index < 0) throw new Error(`${page.id} names no rows`);
  return index;
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

/** The deferred page the row of a page's tree-table named `name` opens. */
function treeTableLink(page: DocumentPage, name: string): { target: Extract<DocumentLinkTarget, { kind: "deferredPage" }>; label: string } {
  for (const block of page.blocks) {
    if (block.type !== "treeTable") continue;
    const row = block.rows.find((candidate) => {
      const first = candidate.cells[0];
      return first?.kind === "text" && first.value === name;
    });
    if (row?.link?.kind === "deferredPage") return { target: row.link, label: name };
  }
  throw new Error(`${page.id} lists no row ${name} with a page`);
}

describe("frontend document walk: Open → Row Groups → Row Group → Column Chunk → Page → Page detail → rows", () => {
  test("every step reads exactly what it needs, and only the reader's actions read the source", async () => {
    const h = harness();
    // The Open's document lists the landing page whole: nothing to read.
    await h.io.ensureRouteData(h.sessionId, h.route("overview"));
    expect(calls).toEqual([]);

    // Row Groups is listed with a retained projection: navigation projects it.
    h.io.navigate(h.tabId, h.route("row-groups"));
    await settle();
    expect(calls).toEqual([["page", "parquet.row-groups", { limit: 100, offset: 0 }, "page"]]);
    const rowGroups = h.page("row-groups");

    // A Row Group link opens a deferred page, projected from retained evidence.
    const rowGroupLink = deferredLink(rowGroups);
    h.io.openDocumentLink(h.sessionId, h.tabId, "row-groups", rowGroupLink.target, rowGroupLink.label);
    await settle();
    expect(calls.at(-1)).toEqual(["page", "parquet.column-chunks", { limit: 100, offset: 0, rowGroup: 0 }, "page"]);
    expect(h.tab().route).toEqual(h.route("row-group:0"));
    const rowGroup = h.page("row-group:0");

    // Column Chunk, then Page: each one retained projection.
    const toChunk = deferredLink(rowGroup);
    h.io.openDocumentLink(h.sessionId, h.tabId, "row-group:0", toChunk.target, toChunk.label);
    await settle();
    expect(calls.at(-1)?.[1]).toBe("parquet.pages");
    const chunk = h.page("column-chunk:0:0");
    const toPage = deferredLink(chunk, "Page #1");
    h.io.openDocumentLink(h.sessionId, h.tabId, "column-chunk:0:0", toPage.target, toPage.label);
    await settle();
    expect(calls.at(-1)).toEqual(["page", "parquet.pages", { column: 0, page: 1, rowGroup: 0 }, "page"]);
    const physicalPage = h.page("page:0:0:1");
    expect(calls.every(([kind]) => kind === "page")).toBe(true);

    // Introspect is a live read: its link is the reader's explicit action.
    const introspect = deferredLink(physicalPage, "Introspect");
    h.io.openDocumentLink(h.sessionId, h.tabId, "page:0:0:1", introspect.target, introspect.label);
    await settle();
    expect(calls.at(-1)).toEqual(["page", "parquet.page-introspect", { column: 0, page: 1, rowGroup: 0 }, "page"]);
    const detail = h.page("page-detail:0:0:1");
    expect(detail.blocks.some((block) => block.tool === "physical")).toBe(true);

    // Rows at Row Group scope, read into the Preview Tool on request.
    const before = calls.length;
    h.io.navigate(h.tabId, h.route("row-group:0"));
    await settle();
    expect(calls.length).toBe(before);
    await h.io.readPreview(h.sessionId, h.tabId, "row-group:0",
      { kind: "block", blockIndex: previewBlockIndex(rowGroup) }, 0);
    expect(calls.at(-1)).toEqual(["rows", "parquet.preview", { scope: { kind: "rowGroup", rowGroup: 0 } }, 0]);
    const preview = h.tab().preview;
    expect(preview?.pageId).toBe("row-group:0");
    expect(preview?.rows.data?.table.numRows).toBeGreaterThan(0);
    // The plugin states what its rows are; the Workbench never relabels them.
    expect(preview?.rows.data?.notes).toContain("Rows are logical rows of this scope, in file order.");
  });

  test("navigation never runs a live page read; its own Read does", async () => {
    const h = harness();
    const page = h.io;
    // Reach the Page page, then leave and come back to Page detail's route
    // without its link: the route alone reads nothing from the source.
    h.io.navigate(h.tabId, h.route("row-groups"));
    await settle();
    const rowGroupLink = deferredLink(h.page("row-groups"));
    page.openDocumentLink(h.sessionId, h.tabId, "row-groups", rowGroupLink.target, rowGroupLink.label);
    await settle();
    const toChunk = deferredLink(h.page("row-group:0"));
    page.openDocumentLink(h.sessionId, h.tabId, "row-group:0", toChunk.target, toChunk.label);
    await settle();
    const toPage = deferredLink(h.page("column-chunk:0:0"), "Page #1");
    page.openDocumentLink(h.sessionId, h.tabId, "column-chunk:0:0", toPage.target, toPage.label);
    await settle();
    const introspect = deferredLink(h.page("page:0:0:1"), "Introspect");
    if (introspect.target.kind !== "deferredPage") throw new Error("Introspect opens a page");
    // Record the descriptor as the Outline or history would, then route to it.
    h.dispatch({ type: "document/descriptor-recorded", sessionId: h.sessionId, descriptor: introspect.target.page });
    const before = calls.length;
    h.io.navigate(h.tabId, h.route("page-detail:0:0:1"));
    await settle();
    expect(calls.length).toBe(before);
    expect(h.session().document.pages["page-detail:0:0:1"]).toBeUndefined();
    // The page's own Read is explicit.
    await h.io.loadDocumentPage(h.sessionId, "page-detail:0:0:1");
    expect(calls.at(-1)?.[1]).toBe("parquet.page-introspect");
    expect(h.session().document.pages["page-detail:0:0:1"]?.status).toBe("loaded");
  });

  test("a link to a page its producer cannot serve opens the page, which reads nothing", async () => {
    // A Worker that declares everything but the live Page detail read.
    const served = PARQUET_FUNCTION_IDS.filter((functionId) => functionId !== "parquet.page-introspect");
    const partial = createFormatCapabilitiesFromDirectory(directoryWire({
      implementations: served.map((functionId) => implementationWire({
        functionId, operationKey: `${functionId}.v1`, class: functionClass(functionId),
      })),
    }, [workerWire({ expectedFunctionIds: served, verifiedFunctionIds: served })]));
    const h = harness(overview, partial);
    h.io.navigate(h.tabId, h.route("row-groups"));
    await settle();
    const rowGroupLink = deferredLink(h.page("row-groups"));
    h.io.openDocumentLink(h.sessionId, h.tabId, "row-groups", rowGroupLink.target, rowGroupLink.label);
    await settle();
    const toChunk = deferredLink(h.page("row-group:0"));
    h.io.openDocumentLink(h.sessionId, h.tabId, "row-group:0", toChunk.target, toChunk.label);
    await settle();
    const toPage = deferredLink(h.page("column-chunk:0:0"), "Page #1");
    h.io.openDocumentLink(h.sessionId, h.tabId, "column-chunk:0:0", toPage.target, toPage.label);
    await settle();
    const introspect = deferredLink(h.page("page:0:0:1"), "Introspect");
    const before = calls.length;
    h.io.openDocumentLink(h.sessionId, h.tabId, "page:0:0:1", introspect.target, introspect.label);
    await settle();
    // The page opened, so it can say why it holds nothing; nothing was read.
    expect(h.tab().route).toEqual(h.route("page-detail:0:0:1"));
    expect(h.session().document.descriptors["page-detail:0:0:1"]).toBeDefined();
    expect(h.session().document.pages["page-detail:0:0:1"]).toBeUndefined();
    expect(calls.length).toBe(before);
    // Its explicit Read is refused before any call too.
    await h.io.loadDocumentPage(h.sessionId, "page-detail:0:0:1");
    expect(calls.length).toBe(before);
  });

  test("a failed projection keeps its reason until the explicit Retry", async () => {
    const h = harness();
    failNext = "parquet.row-groups";
    h.io.navigate(h.tabId, h.route("row-groups"));
    await settle();
    expect(h.session().document.pages["row-groups"]).toMatchObject({ status: "failed" });
    // Coming back to the route does not retry by itself.
    h.io.navigate(h.tabId, h.route("overview"));
    h.io.navigate(h.tabId, h.route("row-groups"));
    await settle();
    expect(calls.filter(([, id]) => id === "parquet.row-groups")).toHaveLength(1);
    await h.io.loadDocumentPage(h.sessionId, "row-groups");
    expect(h.session().document.pages["row-groups"]?.status).toBe("loaded");
  });
});

describe("frontend document walk: Schema → field → Column Chunk", () => {
  test("the column catalog, a field page and its chunk are retained projections, each opened by its link", async () => {
    const h = harness();
    // The listed Schema page projects its catalog from retained evidence.
    h.io.navigate(h.tabId, h.route("schema"));
    await settle();
    expect(calls).toEqual([["page", "parquet.schema", {}, "page"]]);
    const schema = h.page("schema");
    expect(schema.blocks.some((block) => block.type === "treeTable")).toBe(true);

    // A row opens its field page: a deferred page, projected by path.
    const field = treeTableLink(schema, "vendor_id");
    h.io.openDocumentLink(h.sessionId, h.tabId, "schema", field.target, field.label);
    await settle();
    expect(calls.at(-1)).toEqual(["page", "parquet.schema", { fieldPath: "vendor_id" }, "page"]);
    const fieldId = field.target.page.id;
    expect(h.tab().route).toEqual(h.route(fieldId));
    const leaf = h.page(fieldId);
    const storage = leaf.blocks.find((block) => block.type === "table" && block.title === "Storage across Row Groups");
    if (storage?.type !== "table") throw new Error("a leaf's field page lists its Column Chunks");
    expect(storage.rows).toHaveLength(12);

    // Its chunk in the first Row Group opens that Column Chunk page.
    const chunk = linkTo(leaf, "column-chunk:");
    h.io.openDocumentLink(h.sessionId, h.tabId, fieldId, chunk.target, chunk.label);
    await settle();
    expect(calls.at(-1)).toEqual(["page", "parquet.pages", { column: 0, limit: 100, offset: 0, rowGroup: 0 }, "page"]);
    expect(h.tab().route).toEqual(h.route("column-chunk:0:0"));
    expect(h.page("column-chunk:0:0").title).toBe("vendor_id");

    // A group's page lists its Members; none of the walk read the source.
    const group = treeTableLink(schema, "payment");
    h.io.openDocumentLink(h.sessionId, h.tabId, "schema", group.target, group.label);
    await settle();
    expect(calls.at(-1)).toEqual(["page", "parquet.schema", { fieldPath: "payment" }, "page"]);
    const members = h.page(group.target.page.id).blocks.find((block) => block.type === "treeTable");
    expect(members?.type === "treeTable" ? members.rows.length : 0).toBe(2);
    expect(calls.every(([kind, , , admits]) => kind === "page" && admits === "page")).toBe(true);
  });

  test("a tree-table's continuation projects its page again through the operation it names", async () => {
    const h = harness();
    h.io.navigate(h.tabId, h.route("schema"));
    await settle();
    const schema = h.page("schema");
    const index = schema.blocks.findIndex((block) => block.type === "treeTable");
    const block = schema.blocks[index];
    if (block?.type !== "treeTable") throw new Error("the Schema page holds the Columns table");
    // A producer that continues the tree names `more`; the demo's fits whole.
    expect(block.more).toBeUndefined();
    const more = { functionId: "parquet.schema", request: { fieldPath: "vendor_id" } };
    const continued = { ...schema, blocks: schema.blocks.map((entry, position) => (position === index ? { ...block, more } : entry)) };
    expect(h.dispatch({ type: "document/page-started", sessionId: h.sessionId, pageId: "schema", requestId: "continued" })).toBe(true);
    expect(h.dispatch({ type: "document/page-loaded", sessionId: h.sessionId, pageId: "schema", requestId: "continued", page: continued })).toBe(true);
    const before = calls.length;
    await h.io.loadDocumentPage(h.sessionId, "schema", { blockIndex: index, direction: "more" });
    expect(calls.slice(before)).toEqual([["page", "parquet.schema", { fieldPath: "vendor_id" }, "page"]]);
    // A tree-table has no previous window to step back to.
    await h.io.loadDocumentPage(h.sessionId, "schema", { blockIndex: index, direction: "previous" });
    expect(calls).toHaveLength(before + 1);
  });
});

describe("live reads while the Session's own Query runs", () => {
  test("are refused with a typed reason before any native call, while retained projections still run", async () => {
    const h = harness();
    h.io.navigate(h.tabId, h.route("row-groups"));
    await settle();
    const rowGroupLink = deferredLink(h.page("row-groups"));
    h.io.openDocumentLink(h.sessionId, h.tabId, "row-groups", rowGroupLink.target, rowGroupLink.label);
    await settle();
    const toChunk = deferredLink(h.page("row-group:0"));
    h.io.openDocumentLink(h.sessionId, h.tabId, "row-group:0", toChunk.target, toChunk.label);
    await settle();
    const toPage = deferredLink(h.page("column-chunk:0:0"), "Page #1");
    h.io.openDocumentLink(h.sessionId, h.tabId, "column-chunk:0:0", toPage.target, toPage.label);
    await settle();
    const physical = h.page("page:0:0:1");
    const introspect = deferredLink(physical, "Introspect");
    expect(h.dispatch({ type: "run/started", sessionId: h.sessionId, tabId: h.tabId })).toBe(true);
    const before = calls.length;

    // Introspect opens its page, which states the refusal instead of reading.
    h.io.openDocumentLink(h.sessionId, h.tabId, "page:0:0:1", introspect.target, introspect.label);
    await settle();
    expect(h.tab().route).toEqual(h.route("page-detail:0:0:1"));
    expect(h.session().document.pages["page-detail:0:0:1"]).toMatchObject({ status: "failed", refusal: "queryRunning" });
    // A rows block's window and the Preview Tool record it the same way.
    const rowsIndex = previewBlockIndex(physical);
    await h.io.loadDocumentRows(h.sessionId, h.tabId, "page:0:0:1", rowsIndex, 0);
    expect(h.tab().rows[`page:0:0:1/${rowsIndex}`]).toMatchObject({ loading: false, refusal: "queryRunning", data: null });
    h.io.navigate(h.tabId, h.route("page:0:0:1"));
    await h.io.readPreview(h.sessionId, h.tabId, "page:0:0:1", { kind: "block", blockIndex: rowsIndex }, 0);
    expect(h.tab().preview?.rows).toMatchObject({ loading: false, refusal: "queryRunning", data: null });
    // A custom block's read rejects with the typed refusal.
    const refused = await h.io.readDocumentRows(h.sessionId, h.tabId, PARQUET_PAGES.filePreview, 0, 10)
      .then(() => null, (error: unknown) => error);
    expect(refused).toBeInstanceOf(DocumentReadRefusedError);
    expect((refused as DocumentReadRefusedError).refusal).toBe("queryRunning");
    expect(calls.length).toBe(before);

    // A retained projection is not held back by the Query.
    await h.io.loadDocumentPage(h.sessionId, "row-groups");
    expect(calls.at(-1)?.[1]).toBe("parquet.row-groups");

    // Once the Query ends the same reads run, and replace the refusal.
    expect(h.dispatch({ type: "run/failed", sessionId: h.sessionId, tabId: h.tabId, error: "canceled in this test" })).toBe(true);
    h.io.navigate(h.tabId, h.route("page:0:0:1"));
    await h.io.readPreview(h.sessionId, h.tabId, "page:0:0:1", { kind: "block", blockIndex: rowsIndex }, 0);
    expect(calls.at(-1)?.[0]).toBe("rows");
    expect(h.tab().preview?.rows.refusal).toBeUndefined();
    expect(h.tab().preview?.rows.data?.table.numRows).toBeGreaterThan(0);
    await h.io.loadDocumentPage(h.sessionId, "page-detail:0:0:1");
    expect(calls.at(-1)?.[1]).toBe("parquet.page-introspect");
    expect(h.session().document.pages["page-detail:0:0:1"]?.status).toBe("loaded");
  });
});

describe("Outline listings and custom block reads", () => {
  test("an Outline node lists its children through its retained listing, once", async () => {
    const h = harness();
    await h.io.loadOutlineChildren(h.sessionId, "row-groups");
    expect(calls).toEqual([["page", "parquet.row-groups", { limit: 100, offset: 0, outline: true }, "retainedProjection"]]);
    const listing = h.session().document.outline["row-groups"];
    expect(listing?.status).toBe("loaded");
    expect(listing?.nodes.map((node) => node.id)).toContain("row-group:0");
    // A listed child lists its own children lazily, by its own operation.
    await h.io.loadOutlineChildren(h.sessionId, "row-group:0");
    expect(calls.at(-1)?.[2]).toEqual({ limit: 100, offset: 0, outline: true, rowGroup: 0 });
    // A listing with nothing more to list reads nothing again.
    await h.io.loadOutlineChildren(h.sessionId, "row-groups");
    expect(calls).toHaveLength(2);
  });

  test("a custom block projects only retained evidence, and only while its Session is live", async () => {
    const h = harness();
    const account = await h.io.projectDocument(h.sessionId,
      { functionId: "parquet.quick-look", request: { subject: { kind: "target" }, detail: "folded" } });
    expect(account).toMatchObject({ detail: "folded" });
    expect(calls.at(-1)?.[3]).toBe("retainedProjection");
    // A Function the producer does not declare is refused before any call.
    await expect(h.io.projectDocument(h.sessionId, { functionId: "csv.schema", request: {} }))
      .rejects.toThrow("cannot project");
    h.dispatch({
      type: "workers/directory-applied",
      directoryRevision: "2",
      workers: [{ entryReference: ENTRY, epochReference: `${ENTRY}:2`, status: "ready" }],
    });
    await expect(h.io.projectDocument(h.sessionId,
      { functionId: "parquet.quick-look", request: { subject: { kind: "target" }, detail: "folded" } }))
      .rejects.toThrow("cannot project");
  });
});

describe("leases and request fences", () => {
  test("a reply that outlives its Session's epoch publishes nothing", async () => {
    const h = harness();
    let release!: () => void;
    const gate = new Promise<void>((resolve) => { release = resolve; });
    restore[0]!();
    const held = spyOn(inspectorApi, "readDocumentOperation").mockImplementation(async (_s, read) => {
      await gate;
      return parquetDocument.projection(read);
    });
    restore[0] = () => held.mockRestore();
    h.io.navigate(h.tabId, h.route("row-groups"));
    expect(h.session().document.pages["row-groups"]?.status).toBe("loading");
    h.dispatch({
      type: "workers/directory-applied",
      directoryRevision: "2",
      workers: [{ entryReference: ENTRY, epochReference: `${ENTRY}:2`, status: "ready" }],
    });
    release();
    await settle();
    await settle();
    // The lost Session dropped the pending projection and took no late page.
    expect(h.session().presentation.state).toBe("lost");
    expect(h.session().document.pages["row-groups"]).toBeUndefined();
  });

  test("a Preview window is page-local and reads only a rows read its page names", async () => {
    const h = harness();
    h.io.navigate(h.tabId, h.route("row-groups"));
    await settle();
    const landing = overview.document.pages[0]!;
    // The landing page's file-scope rows.
    await h.io.readPreview(h.sessionId, h.tabId, "overview", { kind: "block", blockIndex: previewBlockIndex(landing) }, 0);
    expect(calls.at(-1)).toEqual(["rows", "parquet.preview", { scope: { kind: "file" } }, 0]);
    expect(h.tab().preview?.pageId).toBe("overview");
    // File-scope rows name each row's Row Group beside it, one value per row.
    const window = h.tab().preview?.rows.data;
    expect(window?.annotations.map((annotation) => annotation.label)).toEqual(["Row Group"]);
    expect(window?.annotations[0]?.values).toHaveLength(window?.table.numRows ?? -1);
    // A rows operation the page does not name is refused without a call.
    const before = calls.length;
    await h.io.readPreview(h.sessionId, h.tabId, "overview",
      { kind: "link", operation: PARQUET_PAGES.rowGroupPreview, title: "Row Group" }, 0);
    expect(calls.length).toBe(before);
    // Another page clears the window.
    h.io.navigate(h.tabId, h.route("row-groups"));
    expect(h.tab().preview).toBeNull();
  });

  test("a page's own actions name the rows reads they offer", async () => {
    const h = harness();
    const landing = overview.document.pages[0]!;
    const action = (landing.actions ?? []).find((value) => value.kind === "link" && value.target.kind === "rows");
    if (action?.kind !== "link") throw new Error("the landing page offers its rows from its subject bar");
    // The subject bar's Preview data reads the rows it names into the Tool.
    h.io.openDocumentLink(h.sessionId, h.tabId, "overview", action.target, action.label);
    await settle();
    expect(calls.at(-1)).toEqual(["rows", "parquet.preview", { scope: { kind: "file" } }, 0]);
    expect(h.tab().preview?.pageId).toBe("overview");
    expect(h.tab().preview?.title).toBe("Preview data");
  });
});

describe("a page's detail read (ADR-0160)", () => {
  // Page #1 as its retained projection states it, naming the live Page
  // detail read that completes it; that read returns the same page whole.
  const DETAIL = PARQUET_PAGES.pageDetail001;
  const retained = parquetDocument.projection(PARQUET_PAGES.page001) as { schemaVersion: string; page: DocumentPage };
  const detailBlocks = (parquetDocument.projection(DETAIL) as { page: DocumentPage }).page.blocks;
  const completed = { ...retained, page: { ...retained.page, blocks: [...retained.page.blocks, ...detailBlocks] } };
  const completing = (read: DocumentOperationRef): unknown => {
    if (sameOperation(read, PARQUET_PAGES.page001)) return { ...retained, page: { ...retained.page, detail: DETAIL } };
    return sameOperation(read, DETAIL) ? completed : undefined;
  };
  const chunk = recordedPage(parquetDocument, PARQUET_PAGES.columnChunk00, "column-chunk:0:0");
  const readIds = () => calls.map(([, functionId]) => functionId);

  /** Follow the Column Chunk's link to Page #1, as a reader does. */
  function openPage(h: ReturnType<typeof harness>): void {
    const { target, label } = deferredLink(chunk, "Page #1");
    h.io.openDocumentLink(h.sessionId, h.tabId, "column-chunk:0:0", target, label);
  }

  /** Leave the page and come back to it by its route. */
  function revisit(h: ReturnType<typeof harness>): void {
    h.io.navigate(h.tabId, h.route("overview"));
    h.io.navigate(h.tabId, h.route("page:0:0:1"));
  }

  test("a shown page completes itself on a local source, and then reads nothing more", async () => {
    respond = completing;
    const h = harness();
    openPage(h);
    await settle();
    expect(calls).toEqual([
      ["page", "parquet.pages", PARQUET_PAGES.page001.request, "page"],
      ["page", "parquet.page-introspect", DETAIL.request, "page"],
    ]);
    const page = h.page("page:0:0:1");
    expect(page.detail).toBeUndefined();
    expect(page.blocks).toHaveLength(retained.page.blocks.length + detailBlocks.length);
    revisit(h);
    await settle();
    expect(calls).toHaveLength(2);
  });

  test("on a remote source it waits for the page's Read, as navigation there reads nothing", async () => {
    respond = completing;
    const h = harness({ ...mockRemoteOverview, sessionId: "session-io-remote", worker: producer });
    openPage(h);
    await settle();
    expect(readIds()).toEqual(["parquet.pages"]);
    expect(h.page("page:0:0:1").detail).toEqual(DETAIL);
    revisit(h);
    await settle();
    expect(readIds()).toEqual(["parquet.pages"]);
    await h.io.readPageDetail(h.sessionId, "page:0:0:1");
    expect(calls.at(-1)).toEqual(["page", "parquet.page-introspect", DETAIL.request, "page"]);
    expect(h.page("page:0:0:1").detail).toBeUndefined();
  });

  test("a failed detail read keeps the projection drawn and waits for its Retry", async () => {
    respond = completing;
    failNext = "parquet.page-introspect";
    const h = harness();
    openPage(h);
    await settle();
    const failed = h.session().document.pages["page:0:0:1"];
    expect(failed).toMatchObject({ status: "failed", detail: true, error: "parquet.page-introspect failed in this test" });
    expect(failed?.page?.detail).toEqual(DETAIL);
    // Shown again, it does not retry by itself.
    revisit(h);
    await settle();
    expect(readIds()).toEqual(["parquet.pages", "parquet.page-introspect"]);
    await h.io.readPageDetail(h.sessionId, "page:0:0:1");
    expect(h.page("page:0:0:1").detail).toBeUndefined();
  });

  test("the Session's running Query refuses it before any call; it runs when the page is next shown", async () => {
    respond = completing;
    const h = harness();
    expect(h.dispatch({ type: "run/started", sessionId: h.sessionId, tabId: h.tabId })).toBe(true);
    openPage(h);
    await settle();
    // The retained projection still runs; the live detail read waits.
    expect(readIds()).toEqual(["parquet.pages"]);
    expect(h.session().document.pages["page:0:0:1"])
      .toMatchObject({ status: "failed", detail: true, refusal: "queryRunning" });
    expect(h.dispatch({ type: "run/failed", sessionId: h.sessionId, tabId: h.tabId, error: "done" })).toBe(true);
    revisit(h);
    await settle();
    expect(readIds()).toEqual(["parquet.pages", "parquet.page-introspect"]);
    expect(h.page("page:0:0:1").detail).toBeUndefined();
  });

  test("a page the reader left while it was projected reads no detail until it is shown again", async () => {
    respond = completing;
    const h = harness();
    openPage(h);
    h.io.navigate(h.tabId, h.route("overview"));
    await settle();
    expect(readIds()).toEqual(["parquet.pages"]);
    expect(h.page("page:0:0:1").detail).toEqual(DETAIL);
    h.io.navigate(h.tabId, h.route("page:0:0:1"));
    await settle();
    expect(readIds()).toEqual(["parquet.pages", "parquet.page-introspect"]);
  });

  test("a page its document lists whole completes itself too", async () => {
    const landing = overview.document.pages[0]!;
    const LANDING_DETAIL = { functionId: "parquet.page-introspect", request: { landing: true } };
    const seeded: DocumentOverview = {
      ...overview,
      document: { ...overview.document, pages: [{ ...landing, detail: LANDING_DETAIL }, ...overview.document.pages.slice(1)] },
    };
    respond = (read) => (sameOperation(read, LANDING_DETAIL) ? {
      schemaVersion: DOCUMENT_PAGE_SCHEMA,
      page: { ...landing, blocks: [...landing.blocks, { type: "warnings", items: ["Read from the source"] }] },
    } : undefined);
    const h = harness(seeded);
    await h.io.ensureRouteData(h.sessionId, h.route("overview"));
    expect(readIds()).toEqual(["parquet.page-introspect"]);
    expect(h.page(landing.id).blocks).toHaveLength(landing.blocks.length + 1);
    expect(h.page(landing.id).detail).toBeUndefined();
  });

  test("a detail read whose page names another is refused, once, and the projection stays", async () => {
    respond = (read) => (sameOperation(read, DETAIL)
      ? { ...completed, page: { ...completed.page, detail: DETAIL } }
      : completing(read));
    const h = harness();
    openPage(h);
    await settle();
    const failed = h.session().document.pages["page:0:0:1"];
    expect(failed).toMatchObject({ status: "failed", detail: true });
    expect(failed?.status === "failed" ? failed.error : "").toContain("names another");
    expect(failed?.page?.blocks).toHaveLength(retained.page.blocks.length);
    expect(readIds()).toEqual(["parquet.pages", "parquet.page-introspect"]);
  });
});
