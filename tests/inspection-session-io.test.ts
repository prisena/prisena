import { operationFailureFromError } from "../src/api/operationFailure";
import { afterEach, beforeEach, describe, expect, spyOn, test } from "bun:test";
import { inspectorApi } from "../src/api";
import { DOCUMENT_PAGE_SCHEMA, landingPageId } from "../src/formats/frontend/documentModel";
import type {
  DocumentBlock,
  DocumentByteView,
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
 * source waits for its link or its own Read, Preview reads on request or for
 * the Tool the reader sees on a local source, and a reply lands only while
 * its lease holds.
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
  const ref: { current: InspectorWorkspaceState } = { current: createInspectorWorkspaceState(seed, undefined, [], "2026-10-22T00:00:00.000Z") };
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

/** The Functions read so far, in order. */
const readIds = () => calls.map(([, functionId]) => functionId);

/** The first Column Chunk's page, as its Row Group's link projects it. */
const firstChunk = recordedPage(parquetDocument, PARQUET_PAGES.columnChunk00, "column-chunk:0:0");

/** Follow the first Column Chunk's link to Page #1, as a reader does. */
function openPage(h: ReturnType<typeof harness>): void {
  const { target, label } = deferredLink(firstChunk, "Page #1");
  h.io.openDocumentLink(h.sessionId, h.tabId, "column-chunk:0:0", target, label);
}

/**
 * A page whose projection is itself a live read, as a link or the Outline
 * could name one. Parquet has none since its Page detail completes the
 * Page's own page (ADR-0160), so this one replays Page #1's recorded detail
 * under its own id and request.
 */
const LIVE_READ = Object.freeze({ functionId: "parquet.page-introspect", request: Object.freeze({ live: 1 }) });
const LIVE_PAGE = Object.freeze({
  id: "live:0:0:1", title: "A live page", breadcrumbs: [{ label: "A live page" }], load: LIVE_READ,
});
const livePage = (read: DocumentOperationRef): unknown => {
  if (!sameOperation(read, LIVE_READ)) return undefined;
  const recorded = parquetDocument.projection(PARQUET_PAGES.page001Detail) as { schemaVersion: string; page: DocumentPage };
  return { ...recorded, page: { ...recorded.page, id: LIVE_PAGE.id } };
};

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

describe("frontend document walk: Open → Row Groups → Row Group → Column Chunk → Page, completed by its detail → rows", () => {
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
    // The Page projects from retained evidence, then completes itself with
    // its detail read, a live read, since this source is local (ADR-0160).
    expect(calls.slice(-2)).toEqual([
      ["page", "parquet.pages", { column: 0, page: 1, rowGroup: 0 }, "page"],
      ["page", "parquet.page-introspect", { column: 0, page: 1, rowGroup: 0 }, "page"],
    ]);
    const physicalPage = h.page("page:0:0:1");
    expect(physicalPage.detail).toBeUndefined();
    expect(physicalPage.blocks.some((block) => block.tool === "physical")).toBe(true);
    expect(calls.every(([kind]) => kind === "page")).toBe(true);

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
    // The rows block's own title says what its rows are, so the plugin adds
    // no note restating it (ADR-0175); the Workbench never relabels them.
    expect(preview?.title).toBe("Logical rows of this Row Group");
    expect(preview?.rows.data?.notes ?? []).not.toContain("Rows are logical rows of this scope, in file order.");
  });

  test("navigation never runs a live page read; its own Read does", async () => {
    respond = livePage;
    const h = harness();
    // Record the descriptor as the Outline or history would, then route to it.
    h.dispatch({ type: "document/descriptor-recorded", sessionId: h.sessionId, descriptor: LIVE_PAGE });
    h.io.navigate(h.tabId, h.route(LIVE_PAGE.id));
    await settle();
    expect(calls).toEqual([]);
    expect(h.session().document.pages[LIVE_PAGE.id]).toBeUndefined();
    // The page's own Read is explicit.
    await h.io.loadDocumentPage(h.sessionId, LIVE_PAGE.id);
    expect(readIds()).toEqual(["parquet.page-introspect"]);
    expect(h.session().document.pages[LIVE_PAGE.id]?.status).toBe("loaded");
  });

  test("a read its producer cannot serve is never asked for: a Page stays as projected, a live page opens unread", async () => {
    // A Worker that declares everything but the live Page detail read.
    const served = PARQUET_FUNCTION_IDS.filter((functionId) => functionId !== "parquet.page-introspect");
    const partial = createFormatCapabilitiesFromDirectory(directoryWire({
      implementations: served.map((functionId) => implementationWire({
        functionId, operationKey: `${functionId}.v1`, class: functionClass(functionId),
      })),
    }, [workerWire({ expectedFunctionIds: served, verifiedFunctionIds: served })]));
    const h = harness(overview, partial);
    openPage(h);
    await settle();
    expect(readIds()).toEqual(["parquet.pages"]);
    expect(h.page("page:0:0:1").detail).toEqual(PARQUET_PAGES.page001Detail);
    // Its explicit Read is refused before any call.
    await h.io.readPageDetail(h.sessionId, "page:0:0:1");
    expect(readIds()).toEqual(["parquet.pages"]);
    // A link to a live page it cannot serve opens the page, so the page can
    // say why it holds nothing; nothing is read, nor on its Read.
    h.io.openDocumentLink(h.sessionId, h.tabId, "page:0:0:1", { kind: "deferredPage", page: LIVE_PAGE }, LIVE_PAGE.title);
    await settle();
    expect(h.tab().route).toEqual(h.route(LIVE_PAGE.id));
    expect(h.session().document.descriptors[LIVE_PAGE.id]).toBeDefined();
    expect(h.session().document.pages[LIVE_PAGE.id]).toBeUndefined();
    await h.io.loadDocumentPage(h.sessionId, LIVE_PAGE.id);
    expect(readIds()).toEqual(["parquet.pages"]);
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
    respond = livePage;
    const h = harness();
    expect(h.dispatch({ type: "run/submitted", sessionId: h.sessionId, tabId: h.tabId, attemptId: "attempt-io", input: { sql: "SELECT 1", captureProfile: { runtimeMetrics: "collect" } }, submittedAtMillis: null })).toBe(true);

    // The Page still projects from retained evidence; its detail read is
    // refused, and the page keeps its projection and says why.
    openPage(h);
    await settle();
    expect(readIds()).toEqual(["parquet.pages"]);
    const held = h.session().document.pages["page:0:0:1"];
    expect(held).toMatchObject({ status: "failed", detail: true, refusal: "queryRunning" });
    const physical = held?.page;
    if (!physical) throw new Error("The Page keeps its projection");
    // A live page's link opens it stating the refusal instead of reading.
    h.io.openDocumentLink(h.sessionId, h.tabId, "page:0:0:1", { kind: "deferredPage", page: LIVE_PAGE }, LIVE_PAGE.title);
    await settle();
    expect(h.tab().route).toEqual(h.route(LIVE_PAGE.id));
    expect(h.session().document.pages[LIVE_PAGE.id]).toMatchObject({ status: "failed", refusal: "queryRunning" });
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
    expect(readIds()).toEqual(["parquet.pages"]);

    // A retained projection is not held back by the Query.
    await h.io.loadDocumentPage(h.sessionId, "row-groups");
    expect(calls.at(-1)?.[1]).toBe("parquet.row-groups");

    // Once the Query ends the same reads run, and replace the refusal.
    expect(h.dispatch({ type: "run/failed", sessionId: h.sessionId, attemptId: "attempt-io", error: operationFailureFromError("canceled in this test"), endedAtMillis: null })).toBe(true);
    await h.io.readPreview(h.sessionId, h.tabId, "page:0:0:1", { kind: "block", blockIndex: rowsIndex }, 0);
    expect(calls.at(-1)?.[0]).toBe("rows");
    expect(h.tab().preview?.rows.refusal).toBeUndefined();
    expect(h.tab().preview?.rows.data?.table.numRows).toBeGreaterThan(0);
    await h.io.readPageDetail(h.sessionId, "page:0:0:1");
    expect(calls.at(-1)?.[1]).toBe("parquet.page-introspect");
    expect(h.page("page:0:0:1").detail).toBeUndefined();
    await h.io.loadDocumentPage(h.sessionId, LIVE_PAGE.id);
    expect(h.session().document.pages[LIVE_PAGE.id]?.status).toBe("loaded");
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

  test("retained byte windows remain readable during a Query but stop with their producing epoch", async () => {
    const bytes = spyOn(inspectorApi, "readDocumentBytes")
      .mockImplementation(async (_sessionId: string, _read: DocumentOperationRef, window: number, length: number) =>
        ({ schemaVersion: "prisena-document-bytes-v1", window, length, hex: "0a" }));
    restore.push(() => bytes.mockRestore());
    const retainedBytes = createFormatCapabilitiesFromDirectory(directoryWire({
      implementations: PARQUET_FUNCTION_IDS.map((functionId) => implementationWire({
        functionId,
        operationKey: functionId + ".v1",
        class: functionId === "parquet.page-bytes" ? "retainedProjection" : functionClass(functionId),
      })),
    }));
    const h = harness(overview, retainedBytes);
    const view: DocumentByteView = {
      label: "Captured", offsetLabel: "Member offset", length: 16_385,
      read: { functionId: "parquet.page-bytes", request: { member: 2 } },
    };
    expect(h.dispatch({ type: "run/submitted", sessionId: h.sessionId, tabId: h.tabId, attemptId: "attempt-retained-bytes", input: { sql: "SELECT 1", captureProfile: { runtimeMetrics: "collect" } }, submittedAtMillis: null })).toBe(true);
    expect((await h.io.readDocumentBytes(h.sessionId, h.tabId, view, 1)).hex).toBe("0a");
    expect(bytes).toHaveBeenCalledTimes(1);
    h.dispatch({
      type: "workers/directory-applied", directoryRevision: "2",
      workers: [{ entryReference: ENTRY, epochReference: ENTRY + ":2", status: "ready" }],
    });
    await expect(h.io.readDocumentBytes(h.sessionId, h.tabId, view, 1)).rejects.toThrow("cannot read");
    expect(bytes).toHaveBeenCalledTimes(1);
  });

  test("a byte view reads a window of its own grid through its read, waiting for the Session's Query", async () => {
    const asked: Array<[DocumentOperationRef, number, number]> = [];
    const bytes = spyOn(inspectorApi, "readDocumentBytes")
      .mockImplementation(async (_sessionId: string, read: DocumentOperationRef, window: number, length: number) => {
        asked.push([read, window, length]);
        return { schemaVersion: "prisena-document-bytes-v1", window, length, hex: "0a" };
      });
    restore.push(() => bytes.mockRestore());
    const h = harness();
    const read = { functionId: "parquet.page-bytes", request: { rowGroup: 0, column: 0, page: 1, view: "stored" } };
    const view: DocumentByteView = { label: "On disk", offsetLabel: "Page offset", length: 16_385, fileOffset: 4, read };
    expect((await h.io.readDocumentBytes(h.sessionId, h.tabId, view, 1)).hex).toBe("0a");
    expect(asked).toEqual([[read, 1, 16_385]]);
    // Only the view's own windows, and only of a view that reads.
    for (const window of [2, -1, 0.5]) {
      await expect(h.io.readDocumentBytes(h.sessionId, h.tabId, view, window)).rejects.toThrow("one of its view's own windows");
    }
    await expect(h.io.readDocumentBytes(h.sessionId, h.tabId, { ...view, read: undefined }, 0)).rejects.toThrow("cannot read");
    // While the Session's Query runs, the read is refused, never sent.
    expect(h.dispatch({ type: "run/submitted", sessionId: h.sessionId, tabId: h.tabId, attemptId: "attempt-io", input: { sql: "SELECT 1", captureProfile: { runtimeMetrics: "collect" } }, submittedAtMillis: null })).toBe(true);
    const refused = await h.io.readDocumentBytes(h.sessionId, h.tabId, view, 0).then(() => null, (error: unknown) => error);
    expect(refused).toBeInstanceOf(DocumentReadRefusedError);
    expect(asked).toHaveLength(1);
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

describe("the read the Preview Tool makes while the reader sees it (ADR-0179)", () => {
  /** Walk to the first Column Chunk's page through its links, as a reader does. */
  async function openChunk(h: ReturnType<typeof harness>): Promise<DocumentPage> {
    h.io.navigate(h.tabId, h.route("row-groups"));
    await settle();
    const toRowGroup = deferredLink(h.page("row-groups"));
    h.io.openDocumentLink(h.sessionId, h.tabId, "row-groups", toRowGroup.target, toRowGroup.label);
    await settle();
    const toChunk = deferredLink(h.page("row-group:0"));
    h.io.openDocumentLink(h.sessionId, h.tabId, "row-group:0", toChunk.target, toChunk.label);
    await settle();
    expect(h.tab().route).toEqual(h.route("column-chunk:0:0"));
    calls = [];
    return h.page("column-chunk:0:0");
  }

  /** The first `rows` link a page's tables carry: a read of another subject's rows. */
  function rowsLink(page: DocumentPage): { operation: DocumentOperationRef; label: string } {
    for (const block of page.blocks) {
      if (block.type !== "table") continue;
      for (const value of block.rows.flat()) {
        if (value.kind === "link" && value.target.kind === "rows") return { operation: value.target.operation, label: value.label };
      }
    }
    throw new Error(`${page.id} links no rows`);
  }

  test("reads the shown page's rows from their start on a local source, once", async () => {
    const h = harness();
    await h.io.ensurePreview(h.sessionId, h.tabId);
    expect(calls).toEqual([["rows", "parquet.preview", { scope: { kind: "file" } }, 0]]);
    expect(h.tab().preview).toMatchObject({ pageId: "overview", title: "Logical rows of the file" });
    // A delivered window stays, at whatever offset the reader paged it to.
    await h.io.readPreview(h.sessionId, h.tabId, "overview",
      { kind: "block", blockIndex: previewBlockIndex(overview.document.pages[0]!) }, 50);
    await h.io.ensurePreview(h.sessionId, h.tabId);
    expect(calls.map(([, , , offset]) => offset)).toEqual([0, 50]);
    // Another page is read for that page; one with no rows reads nothing.
    h.io.navigate(h.tabId, h.route("row-groups"));
    await settle();
    await h.io.ensurePreview(h.sessionId, h.tabId);
    expect(readIds()).toEqual(["parquet.preview", "parquet.preview", "parquet.row-groups"]);
    expect(h.tab().preview).toBeNull();
  });

  test("on a remote source reads nothing until the Tool's Read, as navigation there reads nothing", async () => {
    const h = harness({ ...mockRemoteOverview, sessionId: "session-io-remote", worker: producer });
    await h.io.ensurePreview(h.sessionId, h.tabId);
    expect(calls).toEqual([]);
    expect(h.tab().preview).toBeNull();
    await h.io.readPreview(h.sessionId, h.tabId, "overview",
      { kind: "block", blockIndex: previewBlockIndex(mockRemoteOverview.document.pages[0]!) }, 0);
    expect(calls).toEqual([["rows", "parquet.preview", { scope: { kind: "file" } }, 0]]);
  });

  test("asks nothing while the Session's Query runs, recording no refusal, and reads once it ends", async () => {
    const h = harness();
    expect(h.dispatch({ type: "run/submitted", sessionId: h.sessionId, tabId: h.tabId, attemptId: "attempt-io", input: { sql: "SELECT 1", captureProfile: { runtimeMetrics: "collect" } }, submittedAtMillis: null })).toBe(true);
    await h.io.ensurePreview(h.sessionId, h.tabId);
    expect(calls).toEqual([]);
    expect(h.tab().preview).toBeNull();
    // Once the Query ends the Tab stays where it was, and the Tool reads.
    expect(h.dispatch({ type: "run/failed", sessionId: h.sessionId, attemptId: "attempt-io", error: operationFailureFromError("done"), endedAtMillis: null })).toBe(true);
    await h.io.ensurePreview(h.sessionId, h.tabId);
    expect(readIds()).toEqual(["parquet.preview"]);
  });

  test("reads a window the Query refused again once it ends, through the read the reader chose", async () => {
    const h = harness();
    const chunk = await openChunk(h);
    const link = rowsLink(chunk);
    // A link's read the Query refused, left on the page when the Query ended
    // in its Run Tab rather than on this Tab's Query route.
    const request = { sessionId: h.sessionId, tabId: h.tabId, requestId: "preview-refused" };
    expect(h.dispatch({
      type: "document/preview-started", ...request, pageId: chunk.id, title: link.label,
      operation: link.operation, offset: 0, limit: 50,
    })).toBe(true);
    expect(h.dispatch({
      type: "document/preview-failed", ...request, error: operationFailureFromError("This read waits for the running Query on this Session"),
      refusal: "queryRunning",
    })).toBe(true);
    await h.io.ensurePreview(h.sessionId, h.tabId);
    // The link's rows, not the Column Chunk's own.
    expect(calls).toEqual([["rows", "parquet.preview", link.operation.request, 0]]);
    expect(h.tab().preview).toMatchObject({ pageId: chunk.id, title: link.label });
    expect(h.tab().preview?.rows.refusal).toBeUndefined();
  });

  test("leaves a failed window to its Retry", async () => {
    const h = harness();
    const request = { sessionId: h.sessionId, tabId: h.tabId, requestId: "preview-failed" };
    expect(h.dispatch({
      type: "document/preview-started", ...request, pageId: "overview", title: "Logical rows of the file",
      operation: PARQUET_PAGES.filePreview, offset: 0, limit: 50,
    })).toBe(true);
    expect(h.dispatch({ type: "document/preview-failed", ...request, error: operationFailureFromError("The source changed") })).toBe(true);
    await h.io.ensurePreview(h.sessionId, h.tabId);
    expect(calls).toEqual([]);
  });
});

describe("a page's detail read (ADR-0160)", () => {
  // Page #1 as its retained projection states it, naming its live detail
  // read, and as that read returns it, completed.
  const DETAIL = PARQUET_PAGES.page001Detail;
  const retained = parquetDocument.projection(PARQUET_PAGES.page001) as { schemaVersion: string; page: DocumentPage };
  const completed = parquetDocument.projection(DETAIL) as { schemaVersion: string; page: DocumentPage };

  /** Leave the page and come back to it by its route. */
  function revisit(h: ReturnType<typeof harness>): void {
    h.io.navigate(h.tabId, h.route("overview"));
    h.io.navigate(h.tabId, h.route("page:0:0:1"));
  }

  test("the recorded Page names its detail read, which returns the same page completed", () => {
    expect(retained.page.detail).toEqual(DETAIL);
    expect(completed.page.id).toBe(retained.page.id);
    expect(completed.page.detail).toBeUndefined();
  });

  test("a shown page completes itself on a local source, and then reads nothing more", async () => {
    const h = harness();
    openPage(h);
    await settle();
    expect(calls).toEqual([
      ["page", "parquet.pages", PARQUET_PAGES.page001.request, "page"],
      ["page", "parquet.page-introspect", DETAIL.request, "page"],
    ]);
    const page = h.page("page:0:0:1");
    expect(page.detail).toBeUndefined();
    expect(page.blocks).toHaveLength(completed.page.blocks.length);
    revisit(h);
    await settle();
    expect(calls).toHaveLength(2);
  });

  test("on a remote source it waits for the page's Read, as navigation there reads nothing", async () => {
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
    failNext = "parquet.page-introspect";
    const h = harness();
    openPage(h);
    await settle();
    const failed = h.session().document.pages["page:0:0:1"];
    expect(failed).toMatchObject({ status: "failed", detail: true, error: { message: "parquet.page-introspect failed in this test" } });
    expect(failed?.page?.detail).toEqual(DETAIL);
    // Shown again, it does not retry by itself.
    revisit(h);
    await settle();
    expect(readIds()).toEqual(["parquet.pages", "parquet.page-introspect"]);
    await h.io.readPageDetail(h.sessionId, "page:0:0:1");
    expect(h.page("page:0:0:1").detail).toBeUndefined();
  });

  test("the Session's running Query refuses it before any call; it runs when the page is next shown", async () => {
    const h = harness();
    expect(h.dispatch({ type: "run/submitted", sessionId: h.sessionId, tabId: h.tabId, attemptId: "attempt-io", input: { sql: "SELECT 1", captureProfile: { runtimeMetrics: "collect" } }, submittedAtMillis: null })).toBe(true);
    openPage(h);
    await settle();
    // The retained projection still runs; the live detail read waits.
    expect(readIds()).toEqual(["parquet.pages"]);
    expect(h.session().document.pages["page:0:0:1"])
      .toMatchObject({ status: "failed", detail: true, refusal: "queryRunning" });
    expect(h.dispatch({ type: "run/failed", sessionId: h.sessionId, attemptId: "attempt-io", error: operationFailureFromError("done"), endedAtMillis: null })).toBe(true);
    revisit(h);
    await settle();
    expect(readIds()).toEqual(["parquet.pages", "parquet.page-introspect"]);
    expect(h.page("page:0:0:1").detail).toBeUndefined();
  });

  test("a page the reader left while it was projected reads no detail until it is shown again", async () => {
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
      : undefined);
    const h = harness();
    openPage(h);
    await settle();
    const failed = h.session().document.pages["page:0:0:1"];
    expect(failed).toMatchObject({ status: "failed", detail: true });
    expect(failed?.status === "failed" ? failed.error.message : "").toContain("names another");
    expect(failed?.page?.blocks).toHaveLength(retained.page.blocks.length);
    expect(readIds()).toEqual(["parquet.pages", "parquet.page-introspect"]);
  });
});
