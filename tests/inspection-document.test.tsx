import { operationFailureFromError } from "../src/api/operationFailure";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, spyOn, test } from "bun:test";
import { readFileSync } from "node:fs";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { inspectorApi } from "../src/api";
import { replayDocumentRows } from "../src/api/browserMockDocuments";
import {
  decodeRecordedDocumentIndex,
  recordedOperation,
} from "../src/api/browserMockRecordings";
import { decodeDocumentRowsPayload } from "../src/api/tabularPayload";
import { nextFocus } from "../src/components/document/DocumentBars";
import { CustomBlockBoundary, DocumentRenderer, documentBlockBodyKind, kindRepeatsTitle, type DocumentPageActions } from "../src/components/document/DocumentRenderer";
import { validateBlockRenderers, type DocumentBlockRenderer } from "../src/components/document/documentBlockRenderer";
import { preloadDeferredPresentations } from "../src/components/workbench/deferredPresentations";
import { InspectorWorkbench } from "../src/components/workbench/InspectorWorkbench";
import { inspectionNavigationLabels } from "../src/components/workbench/inspectionNavigationLabels";
import { outlineRowId, projectInspectionOutline } from "../src/components/workbench/inspectionOutlineModel";
import {
  BUNDLED_FORMAT_FRONTEND_MODULES,
  FormatFrontendProvider,
  createCompleteFormatFrontendsForTest,
  createFormatCapabilityStore,
  type FormatCapabilityStore,
  type FormatFrontendModule,
} from "../src/formats/frontend";
import {
  DOCUMENT_BOUNDS,
  DOCUMENT_BYTES_SCHEMA,
  DOCUMENT_OUTLINE_SCHEMA,
  DOCUMENT_PAGE_SCHEMA,
  INSPECTION_DOCUMENT_SCHEMA,
  OPEN_DOCUMENT_SCHEMA,
  decodeDocumentPage,
  decodeOpenDocument,
  decodeOutlineListing,
  documentBlockTool,
  resolveDocumentPage,
  utf8Length,
  validDocumentFunctionId,
} from "../src/formats/frontend/documentModel";
import { BUNDLED_PLUGINS } from "../src/formats/frontend/plugins.generated";
import { I18nProvider, interpolate, type MessageKey } from "../src/i18n";
import { messages as en } from "../src/i18n";
import { ThemeProvider } from "../src/theme";
import type {
  DocumentBlock,
  DocumentOverview,
  DocumentPage,
  DocumentPageState,
  DocumentRowsState,
  DocumentRowsWindow,
  DocumentSessionView,
  InspectionDocument,
  InspectionRoute,
  InspectionSessionBinding,
  InspectorWorkspaceActions,
  WorkerPresentationBinding,
} from "../src/types";
import {
  MAX_SESSION_DEFERRED_PAGES,
  MAX_SESSION_OUTLINE_NODES,
  MAX_TAB_ROWS_WINDOWS,
  EMPTY_DOCUMENT_SESSION,
  discardPendingDocument,
  discardPendingRows,
  documentRowsKey,
  failPage,
  failRows,
  finishOutline,
  finishPage,
  finishRows,
  recordDescriptor,
  startOutline,
  startPage,
  startRows,
} from "../src/workbench/documentState";
import {
  documentBytesRoute,
  documentFileRoute,
  inspectionRouteKey,
  inspectionRoutePage,
  normalizeInspectionRoute,
  overviewFileRoute,
} from "../src/workbench/inspectionRoute";
import { DOCUMENT_ROWS_WINDOW, createInspectionSessionIO } from "../src/workbench/useInspectionSessionIO";
import { createWorkspacePaneBindingsProjector } from "../src/workbench/workspaceBindings";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
  type InspectorWorkspaceAction,
} from "../src/workbench/workspaceReducer";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";
import { mockRemoteSourceAccess } from "../src/mockData";
import { csvDocument } from "./documentFixtures";
import { directoryWire, implementationWire, pluginWorkerWire } from "./formatCapabilityFixtures";
import { idleGeneratorController } from "./generationFixtures";
import { functionClass } from "./nativeHostFake";
import { documentView, noopSessionActions } from "./sessionFixtures";

/*
 * The Inspection Document path (ADR-0155 decision 5). Every document here is
 * either the CSV plugin's recorded Worker output under
 * `test-data/mock/documents/csv/` or a synthetic document built for one rule;
 * nothing is presented as native evidence.
 */

type Json = null | boolean | number | string | Json[] | { [key: string]: Json };
type JsonObject = { [key: string]: Json };

const FIXTURES = new URL("../test-data/mock/documents/csv/", import.meta.url);

function fixtureJson(name: string): Json {
  return JSON.parse(readFileSync(new URL(name, FIXTURES), "utf8")) as Json;
}

function object(value: Json | undefined): JsonObject {
  if (typeof value !== "object" || value === null || Array.isArray(value)) throw new Error("Expected a JSON object");
  return value;
}

function array(value: Json | undefined): Json[] {
  if (!Array.isArray(value)) throw new Error("Expected a JSON array");
  return value;
}

const clone = (value: JsonObject): JsonObject => structuredClone(value);

const SCHEMA_OPERATION = { functionId: "csv.schema", request: {} };
const SAMPLE_OPERATION = { functionId: "csv.preview", request: {} };
const recordedOpen = object(csvDocument.open as Json);
const recordedSchemaPage = object(csvDocument.projection(SCHEMA_OPERATION) as Json);

function recordedRowsWindow(): DocumentRowsWindow {
  return decodeDocumentRowsPayload(
    csvDocument.rowsFrame(SAMPLE_OPERATION), { offset: 0, limit: DOCUMENT_ROWS_WINDOW }, "browserMock",
  );
}

const documentPlugin = (() => {
  const plugin = BUNDLED_PLUGINS.find((candidate) => candidate.declaration.pluginId === "csv");
  if (!plugin) throw new Error("The unit-test build selects the CSV document plugin");
  return plugin;
})();
const documentModule: FormatFrontendModule = documentPlugin.frontend;
const capabilities = createCompleteFormatFrontendsForTest();

const producer: WorkerPresentationBinding = {
  workerGroupId: documentPlugin.declaration.providerId,
  entryReference: "entry-csv",
  epochReference: "entry-csv:1",
};

const csvOverview: DocumentOverview = decodeOpenDocument(recordedOpen, {
  targetKind: "csvFile",
  sourceAccess: { kind: "local" },
  worker: producer,
});
const SESSION_ID = csvOverview.sessionId;
const overviewRoute: InspectionRoute = { root: "file", file: overviewFileRoute("csvFile") };
const schemaRoute: InspectionRoute = { root: "file", file: documentFileRoute("csvFile", "schema", "overview") };
const sampleRoute: InspectionRoute = { root: "file", file: documentFileRoute("csvFile", "sample", "overview") };

const t = (key: MessageKey, params?: Record<string, string | number>) => interpolate(en[key], params);

/** A page JSON value with the fields every page declares. */
function pageJson(id: string, blocks: Json[] = [], extra: JsonObject = {}): JsonObject {
  return { id, title: `Page ${id}`, breadcrumbs: [], blocks, ...extra };
}

function documentJson(pages: Json[], outline: Json[] = []): JsonObject {
  return { schemaVersion: INSPECTION_DOCUMENT_SCHEMA, title: "Synthetic document", outline, pages };
}

function openWith(edit: (document: JsonObject, open: JsonObject) => void): JsonObject {
  const open = clone(recordedOpen);
  edit(object(open.document), open);
  return open;
}

function decodeOpen(value: Json): DocumentOverview {
  return decodeOpenDocument(value, { targetKind: "csvFile" });
}

/** One synthetic document, decoded as the recorded Open would publish it. */
function decodeInspectionDocument(document: JsonObject): InspectionDocument {
  return decodeOpen({ ...clone(recordedOpen), document }).document;
}

/** One synthetic page, listed by an otherwise empty document. */
function decodeDocumentPageValue(page: JsonObject): DocumentPage {
  return decodeInspectionDocument(documentJson([page])).pages[0]!;
}

/** One synthetic block, on the page projection that carries it. */
function decodeDocumentBlock(block: Json): DocumentBlock {
  return decodeDocumentPage({ schemaVersion: DOCUMENT_PAGE_SCHEMA, page: pageJson("p", [block]) }, "p").blocks[0]!;
}

/** A synthetic document published by the same plugin, for navigation rules. */
function syntheticOverview(document: JsonObject): DocumentOverview {
  return decodeOpenDocument({ ...clone(recordedOpen), document }, {
    targetKind: "csvFile", sourceAccess: { kind: "local" },
  });
}

const markup = (node: ReactNode) => renderToStaticMarkup(<I18nProvider locale="en">{node}</I18nProvider>);
/** Copy as server-rendered markup spells it. */
const escaped = (text: string) => text.replaceAll("&", "&amp;").replaceAll("<", "&lt;")
  .replaceAll(">", "&gt;").replaceAll('"', "&quot;").replaceAll("'", "&#x27;");

describe("Inspection Document decoding", () => {
  test("mirrors every bound and schema identity of the Rust model", () => {
    const rust = readFileSync(new URL("../crates/prisena-model/src/document.rs", import.meta.url), "utf8");
    const constant = (name: string): number => {
      const match = rust.match(new RegExp(`pub const ${name}: (?:usize|u64) = ([^;]+);`));
      if (!match) throw new Error(`document.rs declares no ${name}`);
      const expression = match[1]!.replaceAll("_", "").trim();
      if (expression === "(1 << 53) - 1") return Number.MAX_SAFE_INTEGER;
      return expression.split("*").reduce((product, factor) => product * Number(factor.trim()), 1);
    };
    const schema = (name: string): string => {
      const match = rust.match(new RegExp(`pub const ${name}: &str = "([^"]+)";`));
      if (!match) throw new Error(`document.rs declares no ${name}`);
      return match[1]!;
    };
    const bounds: Readonly<Record<string, number>> = DOCUMENT_BOUNDS;
    expect(bounds).toEqual({
      pages: constant("MAX_DOCUMENT_PAGES"),
      pageBlocks: constant("MAX_PAGE_BLOCKS"),
      tableRows: constant("MAX_TABLE_ROWS"),
      tableColumns: constant("MAX_TABLE_COLUMNS"),
      keyValueRows: constant("MAX_KEY_VALUE_ROWS"),
      detailParts: constant("MAX_DETAIL_PARTS"),
      outlineNodes: constant("MAX_OUTLINE_NODES"),
      outlineDepth: constant("MAX_OUTLINE_DEPTH"),
      treeNodes: constant("MAX_TREE_NODES"),
      treeDepth: constant("MAX_TREE_DEPTH"),
      listItems: constant("MAX_LIST_ITEMS"),
      sortKeys: constant("MAX_SORT_KEYS"),
      pageTags: constant("MAX_PAGE_TAGS"),
      badges: constant("MAX_BADGES"),
      byteSampleBytes: constant("MAX_BYTE_SAMPLE_BYTES"),
      byteSegments: constant("MAX_BYTE_SEGMENTS"),
      byteViews: constant("MAX_BYTE_VIEWS"),
      byteFields: constant("MAX_BYTE_FIELDS"),
      byteFieldDepth: constant("MAX_BYTE_FIELD_DEPTH"),
      byteFacts: constant("MAX_BYTE_FACTS"),
      byteWindowBytes: constant("BYTE_WINDOW_BYTES"),
      flowStages: constant("MAX_FLOW_STAGES"),
      warnings: constant("MAX_WARNINGS"),
      breadcrumbs: constant("MAX_BREADCRUMBS"),
      columnsHint: constant("MAX_COLUMNS_HINT"),
      idBytes: constant("MAX_ID_BYTES"),
      iconNameBytes: constant("MAX_ICON_NAME_BYTES"),
      markIdBytes: constant("MAX_MARK_ID_BYTES"),
      labelBytes: constant("MAX_LABEL_BYTES"),
      textBytes: constant("MAX_TEXT_BYTES"),
      timestampBytes: constant("MAX_TIMESTAMP_BYTES"),
      codeBytes: constant("MAX_CODE_BYTES"),
      requestBytes: constant("MAX_REQUEST_BYTES"),
      customPayloadBytes: constant("MAX_CUSTOM_PAYLOAD_BYTES"),
      customFallbackBlocks: constant("MAX_CUSTOM_FALLBACK_BLOCKS"),
      rowsWindow: constant("MAX_ROWS_WINDOW"),
      rowsColumns: constant("MAX_ROWS_COLUMNS"),
      rowsAnnotations: constant("MAX_ROWS_ANNOTATIONS"),
      rowsNotes: constant("MAX_ROWS_NOTES"),
      exactInteger: constant("MAX_EXACT_INTEGER"),
    });
    expect(INSPECTION_DOCUMENT_SCHEMA).toBe(schema("INSPECTION_DOCUMENT_SCHEMA_V1"));
    expect(OPEN_DOCUMENT_SCHEMA).toBe(schema("OPEN_DOCUMENT_SCHEMA_V1"));
    expect(DOCUMENT_PAGE_SCHEMA).toBe(schema("DOCUMENT_PAGE_SCHEMA_V1"));
    expect(DOCUMENT_OUTLINE_SCHEMA).toBe(schema("DOCUMENT_OUTLINE_SCHEMA_V1"));
    expect(DOCUMENT_BYTES_SCHEMA).toBe(schema("DOCUMENT_BYTES_SCHEMA_V1"));
  });

  test("decodes the recorded Worker Open into a Document overview", () => {
    const decoded = decodeOpenDocument(recordedOpen, { targetKind: "csvFile", sourceAccess: { kind: "local" } });
    expect(decoded.targetKind).toBe("csvFile");
    expect(decoded.sourceName).toBe("csv-standard-v1.csv");
    expect(decoded.fileSize).toBe(47);
    expect(decoded.sourceAccess).toEqual({ kind: "local" });
    expect(decoded.worker).toBeUndefined();
    expect(decoded.document.pages.map((page) => page.id)).toEqual(["overview", "schema", "sample"]);
    expect(decoded.document.outline.map((node) => [node.id, node.pageId ?? null, node.count ?? null])).toEqual([
      ["overview", "overview", null],
      ["schema", "schema", 3],
      ["sample", "sample", 2],
    ]);
    const schema = decoded.document.pages[1]!;
    expect(schema.load).toEqual({ functionId: "csv.schema", request: {} });
    expect(schema.blocks).toEqual([]);
    const sample = decoded.document.pages[2]!.blocks[0];
    if (sample?.type !== "rows") throw new Error("Expected the sample rows block");
    expect(sample.operation).toEqual({ functionId: "csv.preview", request: {} });
    expect(sample.columnsHint?.map((column) => [column.id, column.kind])).toEqual([
      ["id", "number"], ["name", "text"], ["note", "text"],
    ]);
    expect(Object.isFrozen(decoded.document.pages)).toBe(true);
    expect(Object.isFrozen(decoded.document.pages[0]!.blocks)).toBe(true);
  });

  test("decodes the recorded deferred page only as the page that was asked for", () => {
    const page = decodeDocumentPage(recordedSchemaPage, "schema");
    expect(page.load).toBeUndefined();
    expect(page.blocks[0]).toMatchObject({ type: "keyValues", layout: "metrics" });
    const table = page.blocks[1];
    if (table?.type !== "treeTable") throw new Error("Expected the Columns tree-table");
    expect(table.columns.map((column) => column.kind)).toEqual(["text", "text", "boolean", "number", "text"]);
    expect(table.expanded).toEqual({ kind: "all" });
    expect(table.filterable).toBe(true);
    // CSV columns are flat rows: every one a root, drawn with its cardinality.
    expect(table.rows.map((row) => [row.cells[0], row.depth, row.parentId ?? null, row.icon])).toEqual([
      [{ kind: "text", value: "id" }, 1, null, "fieldRequired"],
      [{ kind: "text", value: "name" }, 1, null, "fieldOptional"],
      [{ kind: "text", value: "note" }, 1, null, "fieldRequired"],
    ]);
    expect(() => decodeDocumentPage(recordedSchemaPage, "sample")).toThrow("is not the requested sample");
    expect(() => decodeDocumentPage({
      schemaVersion: DOCUMENT_PAGE_SCHEMA,
      page: pageJson("schema", [], { load: { functionId: "csv.schema", request: {} } }),
    }, "schema")).toThrow("still deferred");
    expect(() => decodeDocumentPage({ ...clone(recordedSchemaPage), schemaVersion: "prisena-document-page-v2" }, "schema"))
      .toThrow('must be "prisena-document-page-v1" at /schemaVersion');
  });

  test("admits one detail read on a projected page, never on a deferred one or the page it returns", () => {
    const detail = { functionId: "csv.preview", request: { rows: 1 } };
    const naming = { ...clone(recordedSchemaPage), page: { ...object(recordedSchemaPage.page), detail } };
    expect(decodeDocumentPage(naming, "schema").detail).toEqual(detail);
    // The page a detail read returns is complete (ADR-0160).
    expect(() => decodeDocumentPage(naming, "schema", null, { detail: true })).toThrow("names another");
    expect(decodeDocumentPage(recordedSchemaPage, "schema", null, { detail: true }).detail).toBeUndefined();
    expect(() => decodeInspectionDocument(documentJson([
      pageJson("home"),
      pageJson("later", [], { load: { functionId: "csv.schema", request: {} }, detail }),
    ]))).toThrow("deferred page later names a detail read");
    expect(() => decodeDocumentPage({
      ...naming, page: { ...naming.page, detail: { functionId: "csv.preview", request: { text: "x".repeat(DOCUMENT_BOUNDS.requestBytes) } } },
    }, "schema")).toThrow("page detail read request exceeds its bound");
  });

  test("refuses an undeclared field at every level", () => {
    expect(() => decodeOpen(openWith((_document, open) => { open.extra = true; })))
      .toThrow("Open result has the undeclared field extra");
    expect(() => decodeOpen(openWith((_document, open) => { object(open.overview).rowCount = 2; })))
      .toThrow("has the undeclared field rowCount at /overview");
    expect(() => decodeOpen(openWith((document) => { document.theme = "dark"; })))
      .toThrow("has the undeclared field theme at /document");
    expect(() => decodeOpen(openWith((document) => { object(array(document.pages)[0]).emoji = "x"; })))
      .toThrow("has the undeclared field emoji at /document/pages/0");
    expect(() => decodeOpen(openWith((document) => {
      object(array(object(array(document.pages)[0]).blocks)[0]).collapsed = true;
    }))).toThrow("has the undeclared field collapsed at /document/pages/0/blocks/0");
    expect(() => decodeOpen(openWith((document) => { object(array(document.outline)[1]).tone = "schema"; })))
      .toThrow("has the undeclared field tone at /document/outline/1");
    expect(() => decodeDocumentBlock({
      type: "keyValues",
      rows: [{ label: "Size", value: { kind: "bytes", value: 1, unit: "KiB" } }],
    })).toThrow("has the undeclared field unit at /page/blocks/0/rows/0/value");
    expect(() => decodeDocumentBlock({
      type: "rows", operation: { functionId: "csv.preview", request: {}, cache: true },
    })).toThrow("has the undeclared field cache at /page/blocks/0/operation");
  });

  test("refuses unknown block types, value kinds and tones", () => {
    expect(() => decodeDocumentBlock({ type: "chart", series: [] }))
      .toThrow('names an unknown type "chart" at /page/blocks/0');
    expect(() => decodeDocumentBlock({ type: "keyValues", rows: [{ label: "Price", value: { kind: "currency", value: 2 } }] }))
      .toThrow('names an unknown kind "currency" at /page/blocks/0/rows/0/value');
    expect(() => decodeDocumentBlock({ type: "badges", items: [{ label: "hot", tone: "loud" }] }))
      .toThrow("is not one of its allowed values at /page/blocks/0/items/0/tone");
    expect(() => decodeDocumentBlock({
      type: "table", columns: [{ id: "price", label: "Price", kind: "currency" }], rows: [],
    })).toThrow("is not one of its allowed values at /page/blocks/0/columns/0/kind");
    expect(() => decodeDocumentBlock({ type: "code", language: "Rust!", text: "fn main() {}" }))
      .toThrow("does not match its pattern at /page/blocks/0/language");
    expect(() => decodeDocumentBlock({ type: "custom", kind: "Gauge Chart", payload: {} }))
      .toThrow("does not match its pattern at /page/blocks/0/kind");
  });

  test("counts label and text bounds in UTF-8 bytes, as the Worker does", () => {
    expect(utf8Length("abc")).toBe(3);
    expect(utf8Length("é")).toBe(2);
    expect(utf8Length("€")).toBe(3);
    expect(utf8Length("😀")).toBe(4);
    // 85 three-byte characters are 255 bytes; 86 are 258, over the 256-byte
    // bound although the UTF-16 length is only 86.
    expect(decodeDocumentPageValue({ ...pageJson("p"), title: "€".repeat(85) }).title).toHaveLength(85);
    expect(() => decodeDocumentPageValue({ ...pageJson("p"), title: "€".repeat(86) }))
      .toThrow("page title exceeds its bound of 256 bytes");
    expect(() => decodeDocumentPageValue({ ...pageJson("p"), title: "" }))
      .toThrow("does not match its pattern at /document/pages/0/title");
    expect(() => decodeDocumentPageValue({ ...pageJson("p"), title: "Sche\u0007ma" }))
      .toThrow("does not match its pattern at /document/pages/0/title");
    // Text keeps line breaks; labels never do.
    expect(decodeDocumentBlock({ type: "code", language: "text", text: "a\nb\tc" })).toMatchObject({ text: "a\nb\tc" });
    expect(() => decodeDocumentPageValue({ ...pageJson("p"), title: "two\nlines" }))
      .toThrow("does not match its pattern at /document/pages/0/title");
    expect(decodeDocumentBlock({ type: "code", language: "text", text: "x".repeat(DOCUMENT_BOUNDS.codeBytes) }))
      .toMatchObject({ type: "code" });
    expect(() => decodeDocumentBlock({ type: "code", language: "text", text: "x".repeat(DOCUMENT_BOUNDS.codeBytes + 1) }))
      .toThrow("must have at most 16384 characters at /page/blocks/0/text");
    // The same bound in bytes: 5462 three-byte characters are 16386 bytes.
    expect(() => decodeDocumentBlock({ type: "code", language: "text", text: "€".repeat(5_462) }))
      .toThrow("code text exceeds its bound of 16384 bytes");
  });

  test("refuses every collection over its bound", () => {
    const pages = Array.from({ length: DOCUMENT_BOUNDS.pages + 1 }, (_, index) => pageJson(`p${index}`));
    expect(() => decodeInspectionDocument(documentJson(pages))).toThrow("exceeds its bound of 256 items at /document/pages");
    const warnings = { type: "warnings", items: ["one"] };
    expect(() => decodeDocumentPageValue(pageJson("p", Array.from({ length: DOCUMENT_BOUNDS.pageBlocks + 1 }, () => warnings))))
      .toThrow("exceeds its bound of 64 items at /document/pages/0/blocks");
    expect(() => decodeDocumentBlock({ type: "warnings", items: Array.from({ length: DOCUMENT_BOUNDS.warnings + 1 }, () => "w") }))
      .toThrow("exceeds its bound of 64 items at /page/blocks/0/items");
    expect(() => decodeDocumentBlock({ type: "warnings", items: [""] }))
      .toThrow("does not match its pattern at /page/blocks/0/items/0");
    expect(() => decodeDocumentBlock({
      type: "badges", items: Array.from({ length: DOCUMENT_BOUNDS.badges + 1 }, () => ({ label: "b", tone: "info" })),
    })).toThrow("exceeds its bound of 32 items at /page/blocks/0/items");
    expect(() => decodeDocumentBlock({
      type: "keyValues",
      rows: Array.from({ length: DOCUMENT_BOUNDS.keyValueRows + 1 }, () => ({ label: "k", value: { kind: "text", value: "v" } })),
    })).toThrow("exceeds its bound of 256 items at /page/blocks/0/rows");
    expect(() => decodeDocumentBlock({
      type: "table",
      columns: [{ id: "n", label: "n", kind: "number" }],
      rows: Array.from({ length: DOCUMENT_BOUNDS.tableRows + 1 }, (_, index) => [{ kind: "number", value: index }]),
    })).toThrow("exceeds its bound of 4096 items at /page/blocks/0/rows");
    expect(() => decodeDocumentPageValue({ ...pageJson("p"), breadcrumbs: Array.from({ length: 9 }, (_, index) => ({ label: `c${index}` })) }))
      .toThrow("exceeds its bound of 8 items at /document/pages/0/breadcrumbs");
    expect(() => decodeDocumentBlock({
      type: "rows", operation: { functionId: "csv.preview", request: { filter: "x".repeat(DOCUMENT_BOUNDS.requestBytes) } },
    })).toThrow("rows operation request exceeds its bound");
    expect(() => decodeDocumentBlock({ type: "custom", kind: "csv.gauge", payload: { blob: "x".repeat(DOCUMENT_BOUNDS.customPayloadBytes) } }))
      .toThrow("custom payload exceeds its bound");
    // A custom block's fallback is static evidence drawn in its place.
    const facts = { type: "keyValues", rows: [{ label: "Rows", value: { kind: "number", value: 1 } }] };
    const withFallback = (fallback: Json[]) => decodeDocumentBlock({ type: "custom", kind: "csv.gauge", payload: {}, fallback });
    expect(withFallback([facts, { type: "warnings", items: ["Drawn in words."] }]).type).toBe("custom");
    expect(() => withFallback([{ type: "rows", operation: { functionId: "csv.preview", request: {} } }]))
      .toThrow("custom fallback may not hold a rows block");
    expect(() => withFallback([{ type: "custom", kind: "csv.gauge", payload: {} }]))
      .toThrow("custom fallback may not hold a custom block");
    expect(() => withFallback([{ ...facts, tool: "properties" }])).toThrow("custom fallback block names a Tool");
    expect(() => withFallback(Array.from({ length: DOCUMENT_BOUNDS.customFallbackBlocks + 1 }, () => facts)))
      .toThrow(`exceeds its bound of ${DOCUMENT_BOUNDS.customFallbackBlocks} items`);
    // The Query columns an Open states are labels, listed once.
    const open = clone(recordedOpen);
    expect(() => decodeOpenDocument({ ...open, overview: { ...open.overview as JsonObject, queryColumns: ["id", "id"] } },
      { targetKind: "csvFile" })).toThrow("repeats the query column id");
    // So are the columns of each table beside `data`, which has a name of its own.
    const withTables = (queryTables: Json[]) => decodeOpenDocument(
      { ...open, overview: { ...open.overview as JsonObject, queryTables } },
      { targetKind: "csvFile" },
    );
    expect(withTables([{ name: "row_groups", columns: ["row_group", "num_rows"] }]).queryTables?.[0]?.name)
      .toBe("row_groups");
    expect(() => withTables([{ name: "data", columns: ["id"] }])).toThrow("names the query table data twice");
    expect(() => withTables([{ name: "pages", columns: [] }, { name: "pages", columns: [] }]))
      .toThrow("names the query table pages twice");
    expect(() => withTables([{ name: "pages", columns: ["page", "page"] }]))
      .toThrow("repeats the column page of the query table pages");
    expect(() => withTables([{ name: "Row Groups", columns: [] }])).toThrow();

    const chain = (depth: number): JsonObject => depth === 1
      ? { id: `n${depth}`, label: `Node ${depth}`, pageId: "p" }
      : { id: `n${depth}`, label: `Node ${depth}`, children: [chain(depth - 1)] };
    expect(decodeInspectionDocument(documentJson([pageJson("p")], [chain(DOCUMENT_BOUNDS.outlineDepth)])).outline)
      .toHaveLength(1);
    expect(() => decodeInspectionDocument(documentJson([pageJson("p")], [chain(DOCUMENT_BOUNDS.outlineDepth + 1)])))
      .toThrow("outline exceeds its depth bound");
    const tree = (depth: number): JsonObject => depth === 1
      ? { label: "leaf" } : { label: `level ${depth}`, children: [tree(depth - 1)] };
    expect(decodeDocumentBlock({ type: "tree", root: tree(DOCUMENT_BOUNDS.treeDepth) })).toMatchObject({ type: "tree" });
    expect(() => decodeDocumentBlock({ type: "tree", root: tree(DOCUMENT_BOUNDS.treeDepth + 1) }))
      .toThrow("tree exceeds its depth bound");
  });

  test("refuses broken references, shapes and counts", () => {
    expect(() => decodeInspectionDocument(documentJson([pageJson("p")], [{ id: "o", label: "O", pageId: "missing" }])))
      .toThrow("outline names the unknown page missing");
    expect(() => decodeInspectionDocument(documentJson([pageJson("p"), pageJson("p")]))).toThrow("repeats the page p");
    expect(() => decodeInspectionDocument(documentJson([pageJson("p")], [
      { id: "o", label: "O" }, { id: "o", label: "Again" },
    ]))).toThrow("outline repeats o");
    expect(() => decodeInspectionDocument(documentJson([]))).toThrow("must have at least 1 items at /document/pages");
    expect(() => decodeInspectionDocument({ ...documentJson([pageJson("p")]), schemaVersion: "prisena-inspection-document-v2" }))
      .toThrow('must be "prisena-inspection-document-v1" at /document/schemaVersion');
    expect(() => decodeDocumentPageValue(pageJson("p", [{ type: "warnings", items: ["w"] }], {
      load: { functionId: "csv.schema", request: {} },
    }))).toThrow("deferred page p carries blocks");
    expect(() => decodeDocumentPageValue(pageJson("bad id"))).toThrow("does not match its pattern at /document/pages/0/id");
    expect(() => decodeDocumentPageValue(pageJson("p", [], { load: { functionId: "CSV.Schema", request: {} } })))
      .toThrow("does not match its pattern at /document/pages/0/load/functionId");
    const columns = [{ id: "name", label: "Name", kind: "text" }, { id: "rows", label: "Rows", kind: "number" }];
    expect(() => decodeDocumentBlock({ type: "table", columns, rows: [[{ kind: "text", value: "a" }]] }))
      .toThrow("table row 0 does not match its columns");
    expect(() => decodeDocumentBlock({
      type: "table", columns, rows: [[{ kind: "text", value: "a" }, { kind: "text", value: "2" }]],
    })).toThrow("table cell kind text does not match its column");
    expect(() => decodeDocumentBlock({ type: "table", columns: [], rows: [] }))
      .toThrow("must have at least 1 items at /page/blocks/0/columns");
    expect(() => decodeDocumentBlock({ type: "table", columns: [columns[0]!, columns[0]!], rows: [] }))
      .toThrow("repeats the column name");
    expect(() => decodeDocumentBlock({
      type: "table", columns, total: 0, rows: [[{ kind: "text", value: "a" }, { kind: "number", value: 1 }]],
    })).toThrow("table total is smaller than its window");
    // A value the producer could not state is absent, with its reason, in any column.
    expect(decodeDocumentBlock({
      type: "table", columns, total: 7,
      rows: [[{ kind: "text", value: "a" }, { kind: "absent", reason: "not counted" }]],
    })).toMatchObject({ total: 7 });
    expect(() => decodeDocumentBlock({ type: "keyValues", rows: [{ label: "Size", value: { kind: "bytes", value: -1 } }] }))
      .toThrow("must be at least 0 at /page/blocks/0/rows/0/value/value");
    expect(() => decodeDocumentBlock({ type: "keyValues", rows: [{ label: "Size", value: { kind: "bytes", value: 1.5 } }] }))
      .toThrow("must be integer at /page/blocks/0/rows/0/value/value");
    expect(() => decodeDocumentBlock({
      type: "keyValues", rows: [{ label: "Size", value: { kind: "bytes", value: DOCUMENT_BOUNDS.exactInteger + 1 } }],
    })).toThrow("must be at most 9007199254740991 at /page/blocks/0/rows/0/value/value");
    expect(() => decodeOpen(openWith((_document, open) => { object(open.overview).fileSize = -4; })))
      .toThrow("must be at least 0 at /overview/fileSize");
    expect(() => decodeOpen(openWith((_document, open) => { open.schemaVersion = "prisena-open-document-v0"; })))
      .toThrow('must be "prisena-open-document-v1" at /schemaVersion');
  });

  test("keeps absent target size and filesystem time absent without changing known zero", () => {
    const withoutFacts = decodeOpen(openWith((_document, open) => {
      delete object(open.overview).fileSize;
      delete object(open.overview).modifiedAt;
    }));
    expect(withoutFacts.fileSize).toBeUndefined();
    expect(withoutFacts.modifiedAt).toBeUndefined();
    const zero = decodeOpen(openWith((_document, open) => { object(open.overview).fileSize = 0; }));
    expect(zero.fileSize).toBe(0);
    for (const field of ["fileSize", "modifiedAt"]) {
      expect(() => decodeOpen(openWith((_document, open) => { object(open.overview)[field] = null; }))).toThrow();
    }
    expect(() => decodeOpen(openWith((_document, open) => { object(open.overview).modifiedAt = ""; }))).toThrow();
  });

  test("admits the Properties Tool for any page's facts, badges and caveats, and nothing else", () => {
    const facts = { type: "keyValues", title: "Source", tool: "properties", rows: [{ label: "Size", value: { kind: "bytes", value: 47 } }] };
    const onLanding = (block: Json) => decodeInspectionDocument(documentJson([pageJson("landing", [block])])).pages[0]!.blocks[0]!;
    // Key-value blocks are the page's unless they name a Tool (ADR-0156).
    expect(documentBlockTool(decodeDocumentBlock({ type: "keyValues", rows: [] }))).toBe("none");
    expect(documentBlockTool(onLanding(facts))).toBe("properties");
    expect(onLanding({ type: "warnings", items: ["w"], scope: "Open Attempt", tool: "properties" })).toMatchObject({ tool: "properties" });
    // A listing or a picture is never the Properties Tool's.
    expect(() => decodeDocumentBlock({ type: "table", tool: "properties", columns: [{ id: "n", label: "n", kind: "number" }], rows: [] }))
      .toThrow("table block may not name the properties Tool");
    // Every page states its own subject's properties (ADR-0158): a later page
    // and a projection as well as the landing page.
    expect(decodeInspectionDocument(documentJson([pageJson("landing"), pageJson("later", [facts])])).pages[1]!.blocks[0])
      .toMatchObject({ tool: "properties" });
    expect(decodeDocumentPage({ schemaVersion: "prisena-document-page-v1", page: pageJson("later", [facts]) }, "later").blocks[0])
      .toMatchObject({ tool: "properties" });
    // The retired `file` placement is refused by the schema.
    expect(() => decodeDocumentBlock({ ...facts, tool: "file" })).toThrow();
  });

  test("holds a page's picture to one count kind on one scale, its bars the only rows that link (ADR-0177)", () => {
    const bar = (label: string, value: Json, extra: JsonObject = {}): Json => ({ label, value, ...extra });
    const bars = (layout: string, rows: Json[], extra: JsonObject = {}): Json => ({
      type: "keyValues", title: "Compressed per Row Group", layout, rows, ...extra,
    });
    const linked = { link: { kind: "page", pageId: "p" } };
    for (const layout of ["bars", "series"]) {
      const block = decodeDocumentBlock(bars(layout, [
        bar("Row Group #0", { kind: "bytes", value: 16_978, of: 35_767 }, linked),
        bar("Row Group #1", { kind: "absent", reason: "not retained" }),
      ]));
      expect(block).toMatchObject({ layout, rows: [{ link: { kind: "page", pageId: "p" } }, {}] });
      expect(documentBlockBodyKind(block)).toBe("picture");
      expect(documentBlockTool(block)).toBe("none");
    }
    expect(() => decodeDocumentBlock(bars("bars", []))).toThrow("picture draws no bars");
    expect(() => decodeDocumentBlock(bars("bars", [bar("a", { kind: "text", value: "3" })])))
      .toThrow("picture bar is a text value");
    expect(() => decodeDocumentBlock(bars("series", [bar("a", { kind: "number", value: -1 })])))
      .toThrow("picture bar is negative");
    expect(() => decodeDocumentBlock(bars("bars", [
      bar("a", { kind: "number", value: 3 }), bar("b", { kind: "bytes", value: 3 }),
    ]))).toThrow("picture bars mix numbers and byte counts");
    // Only a bar is its row's way in; a fact links by value.
    expect(() => decodeDocumentBlock({ type: "keyValues", rows: [bar("Rows", { kind: "number", value: 5 }, linked)] }))
      .toThrow("key-value row names a link outside a picture");
    // A picture is drawn on its page, never by a Tool.
    for (const tool of ["properties", "physical"]) {
      expect(() => decodeDocumentBlock(bars("bars", [bar("a", { kind: "number", value: 3 })], { tool })))
        .toThrow(`keyValues block may not name the ${tool} Tool`);
    }
    // A bar that opens a listed page names one the document lists.
    expect(() => decodeInspectionDocument(documentJson([pageJson("p", [
      bars("bars", [bar("a", { kind: "number", value: 3 }, { link: { kind: "page", pageId: "missing" } })]),
    ])]))).toThrow("link names the unknown page missing");
  });

  test("holds a composed detail to its parts, its words' bound and never beside plain words", () => {
    const parts = [
      { kind: "text", value: "of " },
      { kind: "bytes", value: 3_210 },
      { kind: "text", value: " uncompressed · " },
      { kind: "number", value: 3.21 },
      { kind: "text", value: "×" },
    ];
    const tile = (row: JsonObject) => decodeDocumentBlock({
      type: "keyValues", layout: "metrics", rows: [{ label: "Compressed", value: { kind: "bytes", value: 1_000 }, ...row }],
    });
    expect(tile({ detailParts: parts })).toMatchObject({ rows: [{ detailParts: parts }] });
    expect(() => tile({ detail: "stored column data", detailParts: parts }))
      .toThrow("key-value row names both a detail and detail parts");
    expect(() => tile({ detailParts: Array.from({ length: DOCUMENT_BOUNDS.detailParts + 1 }, () => ({ kind: "bytes", value: 1 })) }))
      .toThrow("exceeds its bound of 8 items at /page/blocks/0/rows/0/detailParts");
    expect(() => tile({ detailParts: [{ kind: "text", value: "two\nlines" }] }))
      .toThrow("does not match its pattern at /page/blocks/0/rows/0/detailParts/0/value");
    expect(() => tile({ detailParts: [{ kind: "text", value: "" }] }))
      .toThrow("does not match its pattern at /page/blocks/0/rows/0/detailParts/0/value");
    // The words together are one label: 200 + 100 bytes are over 256.
    expect(() => tile({ detailParts: [{ kind: "text", value: "a".repeat(200) }, { kind: "text", value: "b".repeat(100) }] }))
      .toThrow("key-value detail words exceed their bound of 256 bytes");
    // A part is a reading the formatters know, never a link.
    expect(() => tile({ detailParts: [{ kind: "link", label: "x", target: { kind: "page", pageId: "p" } }] }))
      .toThrow();
    expect(() => tile({ detailParts: [{ kind: "bytes", value: -1 }] })).toThrow("must be at least 0");
  });

  test("names Functions only as <formatId>.<kebab-name>", () => {
    expect(validDocumentFunctionId("csv.schema")).toBe(true);
    expect(validDocumentFunctionId("csv.row-window")).toBe(true);
    expect(validDocumentFunctionId("parquet2.page-index")).toBe(true);
    expect(validDocumentFunctionId("csv")).toBe(false);
    expect(validDocumentFunctionId("Csv.schema")).toBe(false);
    expect(validDocumentFunctionId("csv.schema-")).toBe(false);
    expect(validDocumentFunctionId("csv.row--window")).toBe(false);
    expect(validDocumentFunctionId("csv.schema.more")).toBe(false);
  });
});

describe("Inspection Document rows windows", () => {
  test("decode the recorded Worker frame through the shared tabular decoder", () => {
    const window = recordedRowsWindow();
    expect(window.evidenceOrigin).toBe("browserMock");
    expect(window.offset).toBe(0);
    expect(window.limit).toBe(DOCUMENT_ROWS_WINDOW);
    expect(window.total).toBe(2);
    expect(window.columns.map((column) => column.name)).toEqual(["id", "name", "note"]);
    expect(window.table.numRows).toBe(2);
    expect(window.capturedColumns).toBe(3);
    expect(window.totalColumns).toBe(3);
    expect(window.byteLimited).toBe(false);
    // The empty field reads as a missing value, the doubled-quote field keeps its line break.
    expect(window.table.getChild("name")?.get(1)).toBeNull();
    expect(window.table.getChild("note")?.get(1)).toBe("two\nlines");
  });

  test("refuse a frame that answers another window", () => {
    expect(() => decodeDocumentRowsPayload(csvDocument.rowsFrame(SAMPLE_OPERATION), { offset: 0, limit: 25 }))
      .toThrow("does not match its rows window");
  });
});

describe("Browser Mock document replay", () => {
  test("decodes the recorder's index and refuses unsafe names", () => {
    const index = decodeRecordedDocumentIndex(fixtureJson("index.json"));
    expect(index.pluginId).toBe("csv");
    expect(index.open).toBe("open.json");
    expect(index.projections.map((entry) => [entry.functionId, entry.file])).toEqual([["csv.schema", "projection-000.json"]]);
    // Each recorded Function states the class its real Worker declared.
    expect(index.classes).toEqual({ "csv.schema": "retainedProjection", "csv.preview": "liveRead" });
    expect(() => decodeRecordedDocumentIndex({ ...object(fixtureJson("index.json")), classes: {} }))
      .toThrow("states no class for csv.schema");
    expect(index.rows.map((entry) => [entry.functionId, entry.offset, entry.limit])).toEqual([["csv.preview", 0, 50]]);
    // Both Runs of the recorded statement, each claimed whole (ADR-0181).
    expect(index.query).toEqual({
      sql: "SELECT * FROM data LIMIT 100",
      collect: { file: "query-run.bin", envelope: "query-envelope.json", evidence: "query-evidence.bin" },
      off: { file: "query-off-run.bin", envelope: "query-off-envelope.json", evidence: "query-off-evidence.bin" },
    });
    const raw = object(fixtureJson("index.json"));
    // A plugin without Query records `null`; the recorder always writes the field.
    expect(decodeRecordedDocumentIndex({ ...raw, query: null }).query).toBeNull();
    expect(() => decodeRecordedDocumentIndex({ ...raw, query: undefined })).toThrow("is missing query");
    const query = index.query!;
    expect(() => decodeRecordedDocumentIndex({ ...raw, query: { ...query, sql: "" } }))
      .toThrow("does not match its pattern at /query/sql");
    expect(() => decodeRecordedDocumentIndex({ ...raw, query: { ...query, collect: { ...query.collect, file: "../x.bin" } } }))
      .toThrow("does not match its pattern at /query/collect/file");
    expect(() => decodeRecordedDocumentIndex({ ...raw, query: { ...query, off: { ...query.off, evidence: "../x.bin" } } }))
      .toThrow("does not match its pattern at /query/off/evidence");
    expect(() => decodeRecordedDocumentIndex({ ...raw, open: "../open.json" }))
      .toThrow("does not match its pattern at /open");
    expect(() => decodeRecordedDocumentIndex({ ...raw, classes: { "csv.schema": "retainedProjection", "../x": "liveRead" } }))
      .toThrow("does not match its pattern at /classes");
    expect(() => decodeRecordedDocumentIndex({ ...raw, schemaVersion: "prisena-browser-mock-documents-v0" }))
      .toThrow('must be "prisena-browser-mock-documents-v1" at /schemaVersion');
    expect(() => decodeRecordedDocumentIndex({ ...raw, recordedAt: "yesterday" }))
      .toThrow("has the undeclared field recordedAt");
  });

  test("finds a recording by Function and request, whatever the key order", () => {
    const recorded = [{ functionId: "csv.preview", request: { b: 1, a: 2 }, file: "window.bin" }];
    expect(recordedOperation(recorded, { functionId: "csv.preview", request: { a: 2, b: 1 } }).file).toBe("window.bin");
    expect(() => recordedOperation(recorded, { functionId: "csv.preview", request: { a: 3, b: 1 } }))
      .toThrow("has no recording of csv.preview");
    expect(() => recordedOperation(recorded, { functionId: "csv.schema", request: {} }))
      .toThrow("has no recording of csv.schema");
  });

  test("replays only the rows the real Worker returned for the window", () => {
    const window = recordedRowsWindow();
    const second = replayDocumentRows(window, 1, DOCUMENT_ROWS_WINDOW);
    expect(second.offset).toBe(1);
    expect(second.table.numRows).toBe(1);
    expect(second.table.getChild("id")?.get(0)).toBe(2n);
    // The recording holds every row of this source, so nothing is missing.
    expect(second.warnings).toEqual([]);
    const past = replayDocumentRows(window, 10, DOCUMENT_ROWS_WINDOW);
    expect(past.table.numRows).toBe(0);
    expect(past.offset).toBe(2);
    // A window reaching rows the recording lacks says so.
    const larger = replayDocumentRows({ ...window, total: 120 }, 50, DOCUMENT_ROWS_WINDOW);
    expect(larger.table.numRows).toBe(0);
    expect(larger.warnings.at(-1))
      .toBe("Browser Mock replays only the 2 rows the real Worker returned for its recorded window.");
  });
});

function view(overrides: Partial<Omit<DocumentSessionView, "overview">> & { overview?: DocumentOverview } = {}): DocumentSessionView {
  const { overview = csvOverview, ...rest } = overrides;
  return documentView(overview, rest);
}

function renderPage({
  pageId,
  documentView: pageView = view(),
  actions = {},
  renderers = {},
  readCost = "retainedProjection",
}: {
  pageId: string;
  documentView?: DocumentSessionView;
  actions?: DocumentPageActions;
  renderers?: Readonly<Record<string, DocumentBlockRenderer>>;
  readCost?: "retainedProjection" | "liveRead" | null;
}): string {
  const resolved = resolveDocumentPage(pageView, pageId);
  if (!resolved) throw new Error(`The document declares no ${pageId} page`);
  return markup(
    <DocumentRenderer
      view={pageView}
      page={resolved}
      landing={pageId === pageView.overview.document.pages[0]?.id}
      actions={actions}
      renderers={renderers}
      sessionKey={SESSION_ID}
      readCost={readCost}
    />,
  );
}

const readActions = (): DocumentPageActions & {
  reads: { pages: number; tables: [number, string][]; windows: [number, number][]; previews: number[] };
} => {
  const reads = { pages: 0, tables: [] as [number, string][], windows: [] as [number, number][], previews: [] as number[] };
  return {
    reads,
    // A live Session whose producer serves every operation it names.
    canRead: () => true,
    readPage: () => { reads.pages += 1; },
    readPreview: (blockIndex: number) => { reads.previews.push(blockIndex); },
    pageTable: (blockIndex: number, direction: "more" | "previous") => { reads.tables.push([blockIndex, direction]); },
    loadRows: (blockIndex: number, offset: number) => { reads.windows.push([blockIndex, offset]); },
    openLink: () => {},
  };
};

function rowsState(state: Partial<DocumentRowsState>): Record<string, DocumentRowsState> {
  return {
    [documentRowsKey("sample", 0)]: {
      requestId: "rows-1", offset: 0, limit: DOCUMENT_ROWS_WINDOW,
      loading: false, data: null, error: null, ...state,
    },
  };
}

describe("the Document renderer", () => {
  test("opens the landing page with a bar naming the file, and leaves the file's facts to the File Tool", () => {
    const html = renderPage({ pageId: "overview" });
    // The bar names the file under the page's kind (ADR-0156); its address
    // — the path and the Revision — is the File Tool's.
    expect(html).toContain('class="account-subject is-file"');
    expect(html).toContain('<h1 title="csv-standard-v1.csv">csv-standard-v1.csv</h1>');
    expect(html).toContain('<span class="eyebrow">CSV file</span>');
    expect(html).not.toContain(en["document.pageKind"]);
    expect(html).not.toContain("/private/tmp/prisena-browser-mock/csv-standard-v1.csv");
    expect(html).not.toContain("rev·");
    // The file's shape is the page's figures, then its contract's badges.
    expect(html).toContain('class="account-page__claims"');
    expect(html.match(/class="kpi overview-metric/g)).toHaveLength(4);
    expect(html).toContain('class="document-badge is-info"');
    expect(html).toContain("workbench-icon--csvFile");
    // Source and Read contract are the Properties Tool's, not the page's.
    const landing = csvOverview.document.pages[0]!;
    expect(landing.blocks.flatMap((block) => block.tool === "properties" && block.type === "keyValues" ? [block.title] : []))
      .toEqual(["Source", "Read contract"]);
    expect(html).not.toContain(">Source<");
    expect(html).not.toContain(">Read contract<");
  });

  test("says whether a deferred page is being projected, failed or not read, and offers a read only to a live Session", () => {
    const notRead = renderPage({ pageId: "schema", actions: readActions() });
    // The subject bar names the page; the CSV Schema page is of the kind
    // "Schema", so an eyebrow would only repeat its title.
    expect(notRead).toContain('<h1 title="Schema">Schema</h1>');
    expect(notRead).not.toContain('class="eyebrow"');
    expect(notRead).toContain(`>${en["document.pageRead"]}</button>`);
    expect(notRead).toContain(escaped(en["document.pageReadRetained"]));
    // A page whose projection reads the source says so before it is asked.
    expect(renderPage({ pageId: "schema", actions: readActions(), readCost: "liveRead" }))
      .toContain(escaped(en["document.pageReadLive"]));
    expect(renderPage({ pageId: "schema" })).toContain(escaped(en["document.pageNotReadable"]));
    // A live Session whose producer cannot serve the page explains it instead.
    const { readPage: _readPage, ...unserved } = readActions();
    const refused = renderPage({ pageId: "schema", actions: { ...unserved, canRead: () => false } });
    expect(refused).toContain(escaped(en["document.readUnavailable"]));
    expect(refused).toContain(en["document.readUnavailableShort"]);
    expect(refused).not.toContain(`>${en["document.pageRead"]}</button>`);
    const loading = renderPage({
      pageId: "schema",
      documentView: view({ pages: { schema: { status: "loading", requestId: "page-1", page: null } } }),
    });
    expect(loading).toContain('aria-busy="true"');
    expect(loading).toContain(escaped(en["document.pageLoading"]));

    const failedView = view({
      pages: { schema: { status: "failed", requestId: "page-1", error: operationFailureFromError("The Worker refused the projection"), page: null } },
    });
    const live = readActions();
    const failed = renderPage({ pageId: "schema", documentView: failedView, actions: live });
    expect(failed).toContain('role="alert"');
    expect(failed).toContain("The Worker refused the projection");
    // Retrying a failed read is the card's primary action.
    expect(failed).toContain('data-account-action="retry"');
    const lost = renderPage({ pageId: "schema", documentView: failedView });
    expect(lost).toContain("The Worker refused the projection");
    expect(lost).not.toContain('data-account-action="retry"');
  });

  test("names a page's kind above its title only when the title does not say it, and leaves the trail to the crumbs", () => {
    const overview = syntheticOverview(documentJson([
      pageJson("home"),
      pageJson("row-group", [], {
        title: "Row Group #0",
        kind: "Row group",
        breadcrumbs: [{ label: "Row Groups" }, { label: "Row Group #0" }],
        tags: [{ kind: "text", value: "sorted" }],
      }),
      pageJson("row-groups", [], { title: "Row Groups", kind: "Row groups" }),
      pageJson("chunk", [], { title: "pickup_at", kind: "Column chunk" }),
    ]));
    const subject = (html: string) => html.slice(html.indexOf('class="account-subject'), html.indexOf('class="account-page__grid"'));
    const named = subject(renderPage({ pageId: "row-group", documentView: view({ overview }) }));
    // "Row Group #0" already says it is a Row group (ADR-0175).
    expect(named).not.toContain('class="eyebrow"');
    // The crumbs above the page are its address; the bar does not print them again.
    expect(named).not.toContain("account-subject__address");
    expect(named).not.toContain("Row Groups / Row Group #0");
    // A page's tags qualify its title, on the title's own line.
    expect(named).toMatch(/class="account-subject__name"><h1[^>]*>Row Group #0<\/h1><span class="account-subject__badges">/);
    // "Row groups" over "Row Groups" says one thing twice, whatever the case.
    const listing = subject(renderPage({ pageId: "row-groups", documentView: view({ overview }) }));
    expect(listing).not.toContain('class="eyebrow"');
    expect(listing).toContain(">Row Groups</h1>");
    // A title that does not say its kind keeps the eyebrow, and so does one
    // that merely begins with the kind's words.
    const chunk = subject(renderPage({ pageId: "chunk", documentView: view({ overview }) }));
    expect(chunk).toContain('<span class="eyebrow">Column chunk</span>');
    expect(kindRepeatsTitle("Parquet file", "Parquet file 2024.parquet")).toBe(false);
    expect(kindRepeatsTitle("Row group", "Row Group #10")).toBe(true);
    expect(kindRepeatsTitle("Row groups", "Row  Groups")).toBe(true);
  });

  test("draws each of a table's columns as its own one-line cell, the first frozen", () => {
    const table: Json = {
      type: "table",
      title: "Row Groups",
      columns: [
        { id: "ordinal", label: "Row Group", kind: "text" },
        { id: "rows", label: "Rows", kind: "number" },
        { id: "compressed", label: "Compressed", kind: "bytes" },
        { id: "uncompressed", label: "Uncompressed", kind: "bytes" },
      ],
      rows: [
        [{ kind: "text", value: "#0" }, { kind: "number", value: 500 }, { kind: "bytes", value: 2048 }, { kind: "bytes", value: 4096 }],
        [{ kind: "text", value: "#1" }, { kind: "number", value: 20 }, { kind: "bytes", value: 1024 }, { kind: "absent", reason: "not declared" }],
      ],
    };
    const sample: Json = {
      type: "bytes",
      title: "Payload",
      views: [{ label: "On disk", offsetLabel: "Offset", length: 2, firstWindow: "00ff" }],
    };
    const overview = syntheticOverview(documentJson([pageJson("home"), pageJson("layout", [table, sample])]));
    const html = renderPage({ pageId: "layout", documentView: view({ overview }) });
    // Every column heads and sorts its own readings (ADR-0175).
    for (const label of ["Row Group", "Rows", "Compressed", "Uncompressed"]) {
      expect(html).toContain(`aria-label="Sort current window by ${label}"`);
    }
    expect(html).not.toContain("document-compound");
    expect(html).toContain('<span class="document-cell is-bytes" title="4.00 KiB">4.00 KiB</span>');
    expect(html).toContain("not declared");
    // The row's way in stays in view while the table scrolls sideways.
    expect(html).toContain("virtual-table has-frozen-columns");
    // Two one-line rows make a 64px body.
    expect(html).toContain('class="virtual-table__viewport" style="height:64px');
  });

  test("refuses a table that still names ADR-0156's compound cells", () => {
    const columns = [{ id: "a", label: "A", kind: "number" }, { id: "b", label: "B", kind: "number" }];
    const row = [[{ kind: "number", value: 1 }, { kind: "number", value: 2 }]];
    expect(decodeDocumentBlock({ type: "table", columns, rows: row })).toMatchObject({ type: "table" });
    expect(() => decodeDocumentBlock({
      type: "table", columns, rows: row, groups: [{ label: "AB", parts: [{ column: "a" }, { column: "b" }] }],
    })).toThrow();
  });

  test("draws a listing that a deeper account follows at its own length, up to six rows", () => {
    const table = (rows: number): Json => ({
      type: "table",
      title: "Sections",
      columns: [{ id: "n", label: "n", kind: "number" }],
      rows: Array.from({ length: rows }, (_, index) => [{ kind: "number", value: index }]),
    });
    // The bytes are deeper, so they are the page's whole window, not the listing.
    const sample: Json = {
      type: "bytes",
      title: "Payload",
      views: [{ label: "On disk", offsetLabel: "Offset", length: 2, firstWindow: "00ff" }],
    };
    for (const [rows, height] of [[1, 32], [3, 96], [8, 192]] as const) {
      const overview = syntheticOverview(documentJson([pageJson("home"), pageJson("layout", [table(rows), sample])]));
      const html = renderPage({ pageId: "layout", documentView: view({ overview }) });
      expect(html, `${rows} rows`).toContain(`class="virtual-table__viewport" style="height:${height}px`);
    }
  });

  test("draws a projected page from its own blocks", () => {
    const html = renderPage({
      pageId: "schema",
      documentView: view({ pages: { schema: { status: "loaded", page: decodeDocumentPage(recordedSchemaPage, "schema") } } }),
    });
    expect(html).toContain("Inferred type");
    expect(html).toContain("Int64");
    expect(html).toContain("first line");
    expect(html).toContain(`>${en["document.valueTrue"]}<`);
    expect(html).toContain(`>${en["document.valueFalse"]}<`);
    expect(html).not.toContain(escaped(en["document.pageLoading"]));
  });

  test("reads a rows block only on an explicit action and states each window", () => {
    const live = readActions();
    const onDemand = renderPage({ pageId: "sample", actions: live });
    expect(onDemand).toContain(t("document.rowsHint", { count: "3" }));
    expect(onDemand).toContain(`aria-label="${en["document.rowsHintAria"]}"`);
    expect(onDemand).toContain(`>${en["document.rowsRead"]}</span></button>`);
    expect(renderPage({ pageId: "sample" })).not.toContain(`>${en["document.rowsRead"]}</span></button>`);
    const refused = renderPage({ pageId: "sample", actions: { ...live, canRead: () => false } });
    expect(refused).toContain(escaped(en["document.readUnavailable"]));
    expect(refused).not.toContain(`>${en["document.rowsRead"]}</span></button>`);

    const loading = renderPage({ pageId: "sample", documentView: view({ rows: rowsState({ loading: true }) }) });
    expect(loading).toContain(en["document.rowsLoading"]);

    const loaded = renderPage({
      pageId: "sample", actions: live, documentView: view({ rows: rowsState({ data: recordedRowsWindow() }) }),
    });
    expect(loaded).toContain(`aria-label="First rows"`);
    expect(loaded).toContain("Ada");
    expect(loaded).toContain(en["document.rowsBrowserMock"]);
    expect(loaded).not.toContain(`>${en["document.rowsRead"]}</span></button>`);

    const failed = renderPage({
      pageId: "sample", actions: live, documentView: view({ rows: rowsState({ error: operationFailureFromError("The source changed") }) }),
    });
    expect(failed).toContain('role="alert"');
    expect(failed).toContain("The source changed");
    // Retrying a failed read is the card's primary action.
    expect(failed).toContain('data-account-action="retry"');

    const keptWindow = renderPage({
      pageId: "sample",
      documentView: view({ rows: rowsState({ data: recordedRowsWindow(), error: operationFailureFromError("The next window failed") }) }),
    });
    expect(keptWindow).toContain("Ada");
    expect(keptWindow).toContain("The next window failed");
    expect(live.reads.windows).toEqual([]);
  });

  test("draws a live read the Session's running Query holds back disabled with its reason, and a refused read as refused", () => {
    const readsWait = (operation: { functionId: string }) => (operation.functionId === "csv.preview" ? "queryRunning" as const : null);
    const waiting: DocumentPageActions = { ...readActions(), waitFor: readsWait };
    const buttonNamed = (html: string, label: string) => html.match(new RegExp(`<button[^>]*>(?:<span[^>]*workbench-icon[^>]*></span>|<svg[^>]*workbench-icon[\\s\\S]*?</svg>)?(?:<span class="document-action__label">)?${label}(?:</span>)?(?:<span class="document-link__drill"[^>]*><span[^>]*></span></span>)?</button>`))?.[0] ?? "";
    const held = renderPage({ pageId: "sample", actions: waiting });
    expect(held).toContain(escaped(en["document.readWaits"]));
    expect(held).toContain(en["document.readWaitsShort"]);
    const read = buttonNamed(held, en["document.rowsRead"]);
    expect(read).toContain('disabled=""');
    expect(read).toContain(`title="${escaped(en["document.readWaits"])}"`);
    // Not waiting, the same control is offered.
    expect(buttonNamed(renderPage({ pageId: "sample", actions: readActions() }), en["document.rowsRead"]))
      .not.toContain("disabled");

    // A read refused while the Query ran says it was refused, never as a
    // failure of the source; once the Query ends it is simply not read.
    const refusedView = view({ rows: rowsState({ error: operationFailureFromError("This read waits for the running Query on this Session"), refusal: "queryRunning" }) });
    const refused = renderPage({ pageId: "sample", documentView: refusedView, actions: waiting });
    expect(refused).toContain(escaped(en["document.readRefused"]));
    expect(refused).not.toContain('role="alert"');
    expect(refused).not.toContain('data-account-action="retry"');
    const after = renderPage({ pageId: "sample", documentView: refusedView, actions: readActions() });
    expect(after).not.toContain(escaped(en["document.readRefused"]));
    expect(after).not.toContain("This read waits");
    expect(buttonNamed(after, en["document.rowsRead"])).not.toContain("disabled");

    // A page whose projection is a live read waits too.
    const page = renderPage({ pageId: "schema", actions: { ...readActions(), waitFor: () => "queryRunning" }, readCost: "liveRead" });
    expect(page).toContain(escaped(en["document.readWaits"]));
    expect(buttonNamed(page, en["document.pageRead"])).toContain('disabled=""');
    // A delivered page asked to read again meanwhile keeps its blocks and says it was not read.
    const rereadView = view({ pages: { schema: {
      status: "failed", requestId: "page-2", error: operationFailureFromError("This read waits for the running Query on this Session"),
      page: decodeDocumentPage(recordedSchemaPage, "schema"), refusal: "queryRunning",
    } } });
    const reread = renderPage({ pageId: "schema", documentView: rereadView, actions: { ...readActions(), waitFor: () => "queryRunning" } });
    expect(reread).toContain(escaped(en["document.windowRefused"]));
    expect(reread).toContain("Inferred type");
    expect(reread).not.toContain(escaped(en["document.windowFailed"]));
    expect(renderPage({ pageId: "schema", documentView: rereadView, actions: readActions() }))
      .not.toContain(escaped(en["document.windowRefused"]));

    // A link that would start a live read stays a focusable control that says why.
    const live = { id: "detail:1", title: "Detail", breadcrumbs: [{ label: "Detail" }], load: { functionId: "csv.preview", request: {} } };
    const retained = { id: "member:1", title: "Member", breadcrumbs: [{ label: "Member" }], load: { functionId: "csv.schema", request: {} } };
    const linked = syntheticOverview(documentJson([pageJson("home", [
      { type: "keyValues", title: "Ways on", rows: [
        { label: "Detail", value: { kind: "link", label: "Read the detail", target: { kind: "deferredPage", page: live } } },
        { label: "Member", value: { kind: "link", label: "Open the member", target: { kind: "deferredPage", page: retained } } },
        { label: "Rows", value: { kind: "link", label: "Preview rows", target: { kind: "rows", operation: { functionId: "csv.preview", request: { scope: 1 } } } } },
      ] },
    ])]));
    const links = renderPage({ pageId: "home", documentView: view({ overview: linked }), actions: waiting });
    const detail = buttonNamed(links, "Read the detail");
    expect(detail).toContain("is-waiting");
    expect(detail).toContain('aria-disabled="true"');
    expect(detail).toContain(`aria-description="${escaped(en["document.readWaits"])}"`);
    expect(buttonNamed(links, "Preview rows")).toContain("is-waiting");
    expect(buttonNamed(links, "Open the member")).not.toContain("is-waiting");
    // A deferred page the Session already delivered opens without a read.
    const delivered = renderPage({
      pageId: "home", actions: waiting,
      documentView: view({ overview: linked, pages: { "detail:1": { status: "loaded", page: decodeDocumentPageValue(pageJson("detail:1")) } } }),
    });
    expect(buttonNamed(delivered, "Read the detail")).not.toContain("is-waiting");
  });

  test("draws every block kind, links, table windows, and a custom block only through its producer's renderer", () => {
    const deferred = { id: "member:1", title: "First member", breadcrumbs: [{ label: "Members" }, { label: "First member" }],
      load: { functionId: "csv.schema", request: { member: 1 } } };
    const blocks: Json[] = [
      { type: "keyValues", title: "Facts", rows: [
        { label: "Rows", value: { kind: "number", value: 1234 } },
        { label: "Checksum", value: { kind: "absent", reason: "not recorded by the writer" } },
        { label: "Compressed", value: { kind: "boolean", value: true } },
        { label: "Member", value: { kind: "link", label: "First member", target: { kind: "deferredPage", page: deferred } } },
      ] },
      { type: "table", title: "Members", offset: 10, total: 90,
        more: { functionId: "csv.schema", request: { after: 11 } },
        previous: { functionId: "csv.schema", request: { before: 10 } },
        columns: [{ id: "member", label: "Member", kind: "link" }, { id: "size", label: "Size", kind: "bytes" }],
        rows: [[{ kind: "link", label: "second", target: { kind: "page", pageId: "home" } }, { kind: "bytes", value: 2048 }]] },
      { type: "tree", title: "Nesting", root: { label: "root", children: [{ label: "child", value: { kind: "text", value: "leaf value" } }] } },
      { type: "code", title: "Header", language: "json", text: "{\"a\": 1}" },
      { type: "badges", items: [{ label: "compressed", tone: "warning" }] },
      { type: "warnings", items: ["Trailing bytes were ignored."] },
      { type: "custom", kind: "csv.unknown", payload: { any: "thing" } },
      { type: "custom", kind: "csv.gauge", payload: { value: 7 } },
      { type: "rows", title: "Preview rows", operation: { functionId: "csv.preview", request: {} }, tool: "preview" },
      { type: "keyValues", title: "Physical facts", tool: "physical", rows: [
        { label: "Entries", value: { kind: "number", value: 3 } },
      ] },
    ];
    const overview = syntheticOverview(documentJson([pageJson("home"), pageJson("all", blocks)]));
    const gauge: DocumentBlockRenderer = ({ payload, blockKey }) => (
      <output data-block={blockKey}>{`gauge ${String((payload as { value?: unknown }).value)}`}</output>
    );
    const live = readActions();
    const html = renderPage({ pageId: "all", documentView: view({ overview }), actions: live,
      renderers: { "csv.gauge": gauge } });
    expect(html).toContain("1,234");
    expect(html).toContain("not recorded by the writer");
    expect(html).toContain(`>${en["document.valueTrue"]}<`);
    expect(html).toContain("2.00 KiB");
    // Links are buttons naming where they lead.
    expect(html).toContain(`aria-label="${t("document.linkPage", { label: "First member" })}"`);
    expect(html).toContain('class="document-link is-page"');
    // The window states its place and steps only where the plugin says it can.
    expect(html).toContain("window 10");
    expect(html).toContain('aria-label="Next window of Members"');
    expect(html).toContain('aria-label="Previous window of Members"');
    expect(html).toContain('role="tree"');
    expect(html).toContain('aria-level="2"');
    expect(html).toContain("leaf value");
    expect(html).toContain('data-language="json"');
    expect(html).toContain("{&quot;a&quot;: 1}");
    expect(html).toContain('class="document-badge is-warning"');
    expect(html).toContain("Trailing bytes were ignored.");
    expect(html).toContain(t("document.customUnknown", { kind: "csv.unknown" }));
    expect(html).not.toContain("thing");
    expect(html).toMatch(new RegExp(`<output data-block="${SESSION_ID}/all/7/[0-9]+">gauge 7</output>`));
    // Blocks a Tool owns leave no duplicate pointer or reading on the page.
    expect(html).not.toContain(en["document.inPreviewTool"]);
    expect(html).not.toContain(en["document.inPhysicalTool"]);
    expect(html).not.toContain(">Entries<");
    // A lost Session keeps its evidence and offers no continuation or link.
    const lost = renderPage({ pageId: "all", documentView: view({ overview }), renderers: { "csv.gauge": gauge } });
    expect(lost).not.toContain('aria-label="Next window of Members"');
    expect(lost).toContain('class="document-link is-inert"');
  });

  test("draws a page's picture as bars on one scale, each bar its part's way in (ADR-0177)", () => {
    const deferred = (id: string, title: string) => ({ id, title, breadcrumbs: [{ label: title }],
      load: { functionId: "csv.schema", request: { member: id } } });
    const ranked: Json = { type: "keyValues", title: "Compressed per member", layout: "bars", icon: "schema", rows: [
      { label: "wide", icon: "fieldOptional", value: { kind: "bytes", value: 2_048, of: 4_096 },
        detailParts: [{ kind: "number", value: 500 }, { kind: "text", value: " rows · " }, { kind: "compressionRatio", value: 2 }],
        link: { kind: "deferredPage", page: deferred("m:1", "Wide member") } },
      { label: "narrow", value: { kind: "bytes", value: 1_024 } },
      { label: "unknown", value: { kind: "absent", reason: "not retained" } },
    ] };
    const series: Json = { type: "keyValues", title: "Compressed per Row Group", layout: "series", icon: "rowGroup", rows: [
      { label: "Row Group #0", value: { kind: "bytes", value: 1_000, of: 4_000 }, link: { kind: "page", pageId: "home" } },
      { label: "Row Group #1", value: { kind: "bytes", value: 3_000, of: 4_000 } },
    ] };
    const overview = syntheticOverview(documentJson([pageJson("home"), pageJson("bars", [ranked]), pageJson("series", [series])]));
    const live = readActions();
    const bars = renderPage({ pageId: "bars", documentView: view({ overview }), actions: live });
    expect(bars).toContain('class="document-bars is-bars"');
    expect(bars).toContain(`aria-label="Compressed per member"`);
    // Every bar on the scale of the largest bar or whole: here 4.00 KiB.
    expect(bars).toContain("width:50%");
    expect(bars).toContain("width:25%");
    expect(bars).toContain("width:100%");
    // A bar names its readings, the whole it is drawn against and its caption,
    // and says where it leads.
    expect(bars).toContain(`aria-label="${escaped(t("document.barReadingOf", { label: "wide", value: "2.00 KiB", whole: "4.00 KiB" }))}, 500 rows · 2.00×"`);
    expect(bars).toContain(`aria-description="${t("document.linkPage", { label: "Wide member" })}"`);
    expect(bars).toContain('class="document-bars__part is-drill"');
    // A bar without a way in states its readings; an absent one its reason.
    expect(bars).toContain(`aria-label="${t("document.barReading", { label: "narrow", value: "1.00 KiB" })}"`);
    expect(bars).toContain(">not retained<");
    // The parts are one stop of the Tab order.
    expect(bars.match(/tabindex="0"/g)).toHaveLength(1);
    const plain = renderPage({ pageId: "series", documentView: view({ overview }), actions: live });
    expect(plain).toContain('class="document-bars is-series"');
    // A series names its first and last part and the scale its top stands for.
    expect(plain).toContain(">Row Group #0<");
    expect(plain).toContain(">Row Group #1<");
    expect(plain).toContain('class="document-bars__scale">3.91 KiB<');
    expect(plain).toContain("height:75%");
    // A lost Session keeps the picture and offers no way in.
    const lost = renderPage({ pageId: "bars", documentView: view({ overview }) });
    expect(lost).toContain('role="img"');
    expect(lost).not.toContain("is-drill");
    // The arrow keys walk the parts along the picture's own axis.
    expect(nextFocus("ArrowDown", 0, 3, false)).toBe(1);
    expect(nextFocus("ArrowRight", 0, 3, false)).toBeNull();
    expect(nextFocus("ArrowRight", 2, 3, true)).toBe(2);
    expect(nextFocus("ArrowLeft", 2, 3, true)).toBe(1);
    expect([nextFocus("Home", 2, 3, true), nextFocus("End", 0, 3, false)]).toEqual([0, 2]);
    expect(nextFocus("End", 0, 0, true)).toBeNull();
  });

  test("a custom block's fallback stands in where its picture is not drawn", () => {
    const fallback: Json[] = [{ type: "keyValues", title: "Structure in words", rows: [
      { label: "Row Groups", value: { kind: "link", label: "12", target: { kind: "page", pageId: "home" } } },
    ] }];
    const blocks: Json[] = [
      { type: "custom", kind: "csv.unknown", payload: {}, fallback },
      { type: "custom", kind: "csv.gauge", payload: { value: 7 }, fallback },
    ];
    const overview = syntheticOverview(documentJson([pageJson("home"), pageJson("all", blocks)]));
    const gauge: DocumentBlockRenderer = ({ payload }) => (
      <output>{`gauge ${String((payload as { value?: unknown }).value)}`}</output>
    );
    const html = renderPage({ pageId: "all", documentView: view({ overview }), actions: readActions(),
      renderers: { "csv.gauge": gauge } });
    // Without a renderer the fallback's facts and links stand in, not a
    // placeholder; a drawn picture leaves its fallback unused.
    expect(html).not.toContain(t("document.customUnknown", { kind: "csv.unknown" }));
    expect(html).toContain("Structure in words");
    expect(html).toContain("gauge 7");
    expect(html.split('class="document-link is-page"').length - 1).toBe(1);

    // A renderer that throws while drawing is replaced by its stand-in alone.
    expect(CustomBlockBoundary.getDerivedStateFromError()).toEqual({ failed: true });
    const boundary = new CustomBlockBoundary({ standIn: <em>stand-in</em>, children: <strong>picture</strong> });
    expect(markup(boundary.render())).toBe("<strong>picture</strong>");
    boundary.state = { failed: true };
    expect(markup(boundary.render())).toBe("<em>stand-in</em>");
  });

  test("orders a page's cards by the depth of what they state, omitting Tool blocks", () => {
    const blocks: Json[] = [
      { type: "code", title: "Raw header", language: "text", text: "PAR1" },
      { type: "rows", title: "Rows here", operation: { functionId: "csv.preview", request: {} } },
      { type: "table", title: "Members", columns: [{ id: "name", label: "Name", kind: "text" }],
        rows: [[{ kind: "text", value: "a" }]] },
      { type: "keyValues", title: "Facts", rows: [{ label: "Rows", value: { kind: "number", value: 1 } }] },
      { type: "tree", title: "Nesting", root: { label: "root", children: [] } },
    ];
    const overview = syntheticOverview(documentJson([pageJson("home"), pageJson("mixed", blocks)]));
    const html = renderPage({ pageId: "mixed", documentView: view({ overview }), actions: readActions() });
    const at = (title: string) => html.indexOf(`aria-label="${title}"`);
    // Conclusions, then fields, collections and raw text.
    expect(at("Facts")).toBeLessThan(at("Nesting"));
    expect(at("Nesting")).toBeLessThan(at("Members"));
    expect(at("Members")).toBeLessThan(at("Raw header"));
    expect(at("Rows here")).toBe(-1);
    // Several accounts: no wide table takes the pane as its page's only one.
    expect(html).not.toContain('class="virtual-table is-fill"');
  });

  test("puts a table's collection directly in its card's body, busy or not", () => {
    // The card's narrow-pane and status-strip rules find a collection as the
    // body's own child (ADR-0079). A wrapper between them made a narrow pane's
    // body a scroller, which hid a one-row table's only row under its header.
    const css = readFileSync(new URL("../src/styles/account-grid.css", import.meta.url), "utf8");
    expect(css).toMatch(/@container workspace-pane \(max-width: 680px\) \{[^@]*\.account-card__body:not\(:has\(> \.account-collection\)\) \{\s*overflow-x: auto;/);
    const blocks: Json[] = [{ type: "table", title: "Members", columns: [{ id: "name", label: "Name", kind: "text" }],
      rows: [[{ kind: "text", value: "a" }]] }];
    const overview = syntheticOverview(documentJson([pageJson("home"), pageJson("one", blocks)]));
    const body = '<div class="account-card__body"><div class="account-collection"';
    expect(renderPage({ pageId: "one", documentView: view({ overview }), actions: readActions() }))
      .toContain(`${body}>`);
    // A page read in flight marks the collection itself busy.
    const page = decodeDocumentPage({ schemaVersion: DOCUMENT_PAGE_SCHEMA, page: pageJson("one", blocks) }, "one");
    const reading = view({ overview, pages: { one: { status: "loading", requestId: "r1", page } } });
    expect(renderPage({ pageId: "one", documentView: reading, actions: readActions() }))
      .toContain(`${body} aria-busy="true">`);
  });

  test("draws what a page's detail read has not brought yet on its own card, over the projection it completes", () => {
    const projected: DocumentPage = { ...decodeDocumentPage(recordedSchemaPage, "schema"), detail: SAMPLE_OPERATION };
    const at = (state: DocumentPageState, overview = csvOverview) => view({ overview, pages: { schema: state } });
    const detailButton = (html: string) => html.match(
      new RegExp(`<button[^>]*class="document-action"[^>]*>(?:(?!</button>)[\\s\\S])*${en["document.detailRead"]}</button>`),
    )?.[0] ?? "";
    let reads = 0;
    const asking: DocumentPageActions = { ...readActions(), readDetail: () => { reads += 1; } };

    // Reading: the projection stays drawn, and nothing of it is busy.
    const reading = renderPage({
      pageId: "schema", actions: asking,
      documentView: at({ status: "loading", requestId: "d1", page: projected, detail: true }),
    });
    expect(reading).toContain(en["document.detailTitle"]);
    expect(reading).toContain(escaped(en["document.detailReading"]));
    expect(reading).toContain("Inferred type");
    expect(reading).not.toContain(escaped(en["document.pageLoading"]));
    expect(detailButton(reading)).toBe("");

    // Failed: its error and its own Retry, never a table window's failure.
    const failed = renderPage({
      pageId: "schema", actions: asking,
      documentView: at({ status: "failed", requestId: "d1", error: operationFailureFromError("The source changed"), page: projected, detail: true }),
    });
    expect(failed).toContain("The source changed");
    expect(failed).toContain(en["document.detailFailed"]);
    expect(failed).toContain('data-account-action="retry"');
    expect(failed).not.toContain(escaped(en["document.windowFailed"]));
    expect(failed).toContain("Inferred type");

    // Not read on a remote source: offered, and why it waits to be asked.
    const remote = renderPage({
      pageId: "schema", actions: asking,
      documentView: at({ status: "loaded", page: projected }, { ...csvOverview, sourceAccess: mockRemoteSourceAccess }),
    });
    expect(remote).toContain(escaped(en["document.detailRemote"]));
    expect(detailButton(remote)).not.toBe("");
    expect(detailButton(remote)).not.toContain("disabled");
    expect(renderPage({ pageId: "schema", actions: asking, documentView: at({ status: "loaded", page: projected }) }))
      .toContain(escaped(en["document.detailOnOpen"]));

    // Refused while the Query runs: says so, its Read disabled with the reason.
    const refusedState: DocumentPageState = {
      status: "failed", requestId: "d1", error: operationFailureFromError("This read waits for the running Query on this Session"),
      page: projected, refusal: "queryRunning", detail: true,
    };
    const waiting = renderPage({ pageId: "schema", actions: { ...asking, waitFor: () => "queryRunning" }, documentView: at(refusedState) });
    expect(waiting).toContain(escaped(en["document.readRefused"]));
    expect(detailButton(waiting)).toContain('disabled=""');
    expect(waiting).not.toContain(escaped(en["document.windowRefused"]));
    expect(waiting).not.toContain('role="alert"');

    // A Session that can no longer read offers nothing.
    const lost = renderPage({ pageId: "schema", documentView: at({ status: "loaded", page: projected }) });
    expect(lost).toContain(escaped(en["document.pageNotReadable"]));
    expect(detailButton(lost)).toBe("");

    // Completed, the page draws no card of it.
    const done = renderPage({
      pageId: "schema", actions: asking,
      documentView: at({ status: "loaded", page: decodeDocumentPage(recordedSchemaPage, "schema") }),
    });
    expect(done).not.toContain(en["document.detailTitle"]);
    expect(reads).toBe(0);
  });

  test("says a page declares no blocks rather than drawing nothing", () => {
    const overview = syntheticOverview(documentJson([pageJson("home"), pageJson("empty")]));
    expect(renderPage({ pageId: "empty", documentView: view({ overview }) })).toContain(en["document.pageEmpty"]);
  });
});

describe("custom block renderers", () => {
  test("are namespaced by their plugin's own format", () => {
    expect(() => validateBlockRenderers("csv", { "csv.meter": () => null })).not.toThrow();
    expect(() => validateBlockRenderers("csv", { "parquet.meter": () => null })).toThrow("must be namespaced as csv.<name>");
    expect(() => validateBlockRenderers("csv", { meter: () => null })).toThrow("must be namespaced");
    expect(() => validateBlockRenderers("csv", { "Csv.meter": () => null })).toThrow("must be namespaced");
    // The CSV plugin publishes no custom block, so it declares no renderer.
    expect(documentModule.blockRenderers).toEqual({});
  });
});

describe("the Workbench's Document state transitions", () => {
  const page = decodeDocumentPage(recordedSchemaPage, "schema");

  test("fence a projected page by its request, keeping the page a reload replaces", () => {
    const started = startPage(EMPTY_DOCUMENT_SESSION, "schema", "p1");
    expect(started.pages.schema).toEqual({ status: "loading", requestId: "p1", page: null });
    expect(startPage(started, "schema", "p2")).toBe(started);
    expect(finishPage(started, "schema", "p0", page)).toBe(started);
    const loaded = finishPage(started, "schema", "p1", page);
    expect(loaded.pages.schema).toEqual({ status: "loaded", page });
    expect(failPage(loaded, "schema", "p1", operationFailureFromError("late"))).toBe(loaded);
    // The next window keeps the page it pages on screen until it lands.
    const paging = startPage(loaded, "schema", "p2");
    expect(paging.pages.schema).toEqual({ status: "loading", requestId: "p2", page });
    const failed = failPage(paging, "schema", "p2", operationFailureFromError("refused"));
    expect(failed.pages.schema).toEqual({ status: "failed", requestId: "p2", error: operationFailureFromError("refused"), page });
  });

  test("run a detail read over the page drawn now, which stays drawn while it reads and if it fails", () => {
    // A page its document lists whole is drawn from the document.
    expect(startPage(EMPTY_DOCUMENT_SESSION, "schema", "d0", page).pages.schema)
      .toEqual({ status: "loading", requestId: "d0", page, detail: true });
    const loaded = finishPage(startPage(EMPTY_DOCUMENT_SESSION, "schema", "p1"), "schema", "p1", page);
    const reading = startPage(loaded, "schema", "d1", page);
    expect(reading.pages.schema).toEqual({ status: "loading", requestId: "d1", page, detail: true });
    const failed = failPage(reading, "schema", "d1", operationFailureFromError("The source changed"));
    expect(failed.pages.schema).toEqual({ status: "failed", requestId: "d1", error: operationFailureFromError("The source changed"), page, detail: true });
    // The page it returns replaces the projection whole.
    const completed = finishPage(startPage(failed, "schema", "d2", page), "schema", "d2", page);
    expect(completed.pages.schema).toEqual({ status: "loaded", page });
  });

  test("keep a File Tab's last window while the next one is read, within the Tab's bound", () => {
    const window = recordedRowsWindow();
    const key = documentRowsKey("sample", 0);
    const first = startRows({}, key, "r1", 0, DOCUMENT_ROWS_WINDOW);
    const loaded = finishRows(first, key, "r1", window);
    expect(loaded[key]).toMatchObject({ loading: false, data: window, error: null });
    const next = startRows(loaded, key, "r2", 50, DOCUMENT_ROWS_WINDOW);
    expect(next[key]).toMatchObject({ requestId: "r2", offset: 50, loading: true, data: window });
    expect(finishRows(next, key, "r1", window)).toBe(next);
    const failed = failRows(next, key, "r2", operationFailureFromError("gone"));
    expect(failed[key]).toMatchObject({ loading: false, data: window, error: { message: "gone" } });
    let many: Readonly<Record<string, DocumentRowsState>> = {};
    for (let index = 0; index < MAX_TAB_ROWS_WINDOWS + 3; index += 1) {
      many = finishRows(startRows(many, `page/${index}`, `r${index}`, 0, DOCUMENT_ROWS_WINDOW), `page/${index}`, `r${index}`, window);
    }
    expect(Object.keys(many)).toHaveLength(MAX_TAB_ROWS_WINDOWS);
    expect(many["page/0"]).toBeUndefined();
  });

  test("keep at most the Session's bound of deferred pages and outline nodes", () => {
    let state = EMPTY_DOCUMENT_SESSION;
    const descriptor = (index: number) => ({ id: `d${index}`, title: `D${index}`, breadcrumbs: [],
      load: { functionId: "csv.schema", request: { index } } });
    for (let index = 0; index < MAX_SESSION_DEFERRED_PAGES + 2; index += 1) {
      state = recordDescriptor(state, descriptor(index), new Set(["d0"]));
    }
    expect(Object.keys(state.descriptors)).toHaveLength(MAX_SESSION_DEFERRED_PAGES);
    // A page a Tab is showing is kept; the oldest other one goes.
    expect(state.descriptors.d0).toBeDefined();
    expect(state.descriptors.d1).toBeUndefined();
    // The same page under another name is still the same page.
    expect(recordDescriptor(state, { ...descriptor(5), title: "Renamed" }, new Set())).toBe(state);

    const node = (id: string) => ({ id, label: id, children: [] });
    const listing = { nodes: Array.from({ length: 1_000 }, (_, index) => node(`n${index}`)),
      more: { functionId: "csv.schema", request: { page: 2 } } };
    let outline = EMPTY_DOCUMENT_SESSION;
    for (let parent = 0; parent < 5; parent += 1) {
      outline = startOutline(outline, `p${parent}`, `o${parent}`);
      outline = finishOutline(outline, `p${parent}`, `o${parent}`, {
        ...listing, nodes: listing.nodes.map((entry) => ({ ...entry, id: `${parent}:${entry.id}` })),
      });
    }
    const listed = Object.values(outline.outline).reduce((sum, children) => sum + children.nodes.length, 0);
    expect(listed).toBe(MAX_SESSION_OUTLINE_NODES);
    expect(outline.outline.p4).toMatchObject({ truncated: true, more: null });
    expect(startOutline(outline, "p5", "o5")).toBe(outline);
  });

  test("drop only in-flight readings when a Session is lost", () => {
    const pages = finishPage(startPage(EMPTY_DOCUMENT_SESSION, "schema", "p1"), "schema", "p1", page);
    const pending = startPage(startPage(pages, "schema", "p2"), "other", "p3");
    expect(discardPendingDocument(pending).pages).toEqual({ schema: { status: "loaded", page } });
    const window = recordedRowsWindow();
    const rows = {
      "sample/0": { requestId: "r1", offset: 0, limit: 50, loading: true, data: window, error: null },
      "sample/1": { requestId: "r2", offset: 0, limit: 50, loading: true, data: null, error: null },
    };
    expect(discardPendingRows(rows)).toEqual({
      "sample/0": { requestId: "r1", offset: 0, limit: 50, loading: false, data: window, error: null },
    });
    expect(documentRowsKey("sample", 3)).toBe("sample/3");
  });

  test("decode an outline listing as bounded nodes with its continuation", () => {
    const listing = decodeOutlineListing({
      schemaVersion: DOCUMENT_OUTLINE_SCHEMA,
      nodes: [{ id: "a", label: "A", children: [] }],
      more: { functionId: "csv.schema", request: { offset: 1 } },
    });
    expect(listing.nodes.map((node) => node.id)).toEqual(["a"]);
    expect(listing.more).toEqual({ functionId: "csv.schema", request: { offset: 1 } });
    expect(() => decodeOutlineListing({ schemaVersion: DOCUMENT_PAGE_SCHEMA, nodes: [] }))
      .toThrow('must be "prisena-document-outline-v1" at /schemaVersion');
  });
});

/** The recorded CSV Session without a Worker binding: the test directory's own producer presents it. */
const unboundOverview: DocumentOverview = (() => {
  const { worker: _worker, ...rest } = csvOverview;
  return rest;
})();

function openedState(overview: DocumentOverview = unboundOverview, route?: InspectionRoute): InspectorWorkspaceState {
  return inspectorWorkspaceReducer(createInspectorWorkspaceState(), {
    type: "session/opened",
    placement: "current",
    session: { overview, openedAt: "2026-09-27T08:00:00Z", ...(route ? { route } : {}) },
  });
}

function binding(state: InspectorWorkspaceState): InspectionSessionBinding {
  const active = createWorkspacePaneBindingsProjector(() => noopSessionActions())(state)[0]?.activeSession;
  if (!active) throw new Error("Expected the Document Session's File Tab");
  return active;
}

function navigate(state: InspectorWorkspaceState, route: InspectionRoute): InspectorWorkspaceState {
  return inspectorWorkspaceReducer(state, { type: "tab/navigate", sourceTabId: SESSION_ID, route });
}

describe("a document plugin in the Workbench's generic projections", () => {
  test("seeds the generic Query draft and completes the document's column names", () => {
    const state = openedState();
    // The generic draft lists the top-level columns Open stated (D23).
    const draft = 'SELECT\n  "id",\n  "name",\n  "note"\nFROM data';
    expect(state.sessions[SESSION_ID]?.queryDraft).toBe(draft);
    const query = documentModule.query;
    if (!query) throw new Error("The CSV plugin declares Query");
    expect(query.defaultQuery(csvOverview)).toBe(draft);
    const session = binding(state);
    expect(query.queryCompletionFields(session.document)).toEqual(["id", "name", "note"]);
    const window = recordedRowsWindow();
    const extended: DocumentRowsWindow = { ...window, columns: [...window.columns, { ...window.columns[1]!, name: "comment" }] };
    expect(query.queryCompletionFields({ ...session.document, rows: rowsState({ data: extended }) }))
      .toEqual(["id", "name", "note", "comment"]);
  });

  test("projects the document's outline with stated counts and the current page", () => {
    const session = binding(openedState(unboundOverview, schemaRoute));
    const labels = inspectionNavigationLabels(session, t);
    const rows = projectInspectionOutline(session, labels, new Set(), capabilities);
    expect(rows.map((row) => [row.id, row.label, row.depth, row.current])).toEqual([
      [outlineRowId("overview"), "Overview", 0, false],
      [outlineRowId("schema"), t("workspace.outlineCounted", { label: "Schema", count: 3 }), 0, true],
      [outlineRowId("sample"), t("workspace.outlineCounted", { label: "Sample rows", count: 2 }), 0, false],
      ["revision", en["workspace.rootRevision"], 0, false],
      ["query", en["workspace.rootQuery"], 0, false],
    ]);
    expect(rows[0]!.route).toEqual(overviewRoute);
    expect(rows[2]!.route).toEqual(sampleRoute);
  });

  test("discloses a nested outline around a node that opens no page", () => {
    const overview = syntheticOverview(documentJson(
      [pageJson("home"), pageJson("fields")],
      [
        { id: "home", label: "Home", pageId: "home" },
        { id: "structure", label: "Structure", children: [{ id: "fields", label: "Fields", pageId: "fields", count: 4 }] },
      ],
    ));
    const fieldsRoute: InspectionRoute = { root: "file", file: documentFileRoute("csvFile", "fields", "home") };
    const session = binding(openedState(overview, fieldsRoute));
    const labels = inspectionNavigationLabels(session, t);
    const collapsed = projectInspectionOutline(session, labels, new Set(), capabilities);
    expect(collapsed.map((row) => [row.id, row.route === null, row.expandable, row.expanded])).toEqual([
      [outlineRowId("home"), false, false, false],
      [outlineRowId("structure"), true, true, false],
      ["revision", false, false, false],
      ["query", false, false, false],
    ]);
    const expanded = projectInspectionOutline(session, labels, new Set([outlineRowId("structure")]), capabilities);
    expect(expanded.map((row) => [row.id, row.depth, row.current])).toEqual([
      [outlineRowId("home"), 0, false],
      [outlineRowId("structure"), 0, false],
      [outlineRowId("fields"), 1, true],
      ["revision", 0, false],
      ["query", 0, false],
    ]);
    // The Query route is marked current in the Outline like any other.
    const onQuery = binding(navigate(openedState(overview, fieldsRoute), { root: "query" }));
    expect(projectInspectionOutline(onQuery, labels, new Set(), capabilities)
      .filter((row) => row.current).map((row) => row.id)).toEqual(["query"]);
  });

  test("projects one stable document view per unchanged Session", () => {
    const state = openedState(unboundOverview, schemaRoute);
    const first = binding(state).document;
    const second = binding(state).document;
    expect(second).toBe(first);
    expect(first.overview).toBe(state.sessions[SESSION_ID]!.overview);
  });

  test("normalizes a route to an unknown page back to the landing page", () => {
    expect(normalizeInspectionRoute(schemaRoute, csvOverview, null)).toBe(schemaRoute);
    const unknown: InspectionRoute = { root: "file", file: { kind: "csvFile", page: { page: "document", pageId: "missing" } } };
    expect(normalizeInspectionRoute(unknown, csvOverview, null)).toEqual(overviewRoute);
    const landing: InspectionRoute = { root: "file", file: { kind: "csvFile", page: { page: "document", pageId: "overview" } } };
    expect(normalizeInspectionRoute(landing, csvOverview, null)).toEqual(overviewRoute);
    // A deferred page is a route only once the Session opened it.
    const deferred: InspectionRoute = { root: "file", file: { kind: "csvFile", page: { page: "document", pageId: "member:1" } } };
    expect(normalizeInspectionRoute(deferred, csvOverview, null)).toEqual(overviewRoute);
    expect(normalizeInspectionRoute(deferred, csvOverview, null, { "member:1": {
      id: "member:1", title: "Member", breadcrumbs: [], load: SCHEMA_OPERATION,
    } })).toBe(deferred);
  });

  test("addresses a page's Bytes page as the page with one level more (ADR-0178)", () => {
    const schemaBytes: InspectionRoute = { root: "file", file: documentBytesRoute("csvFile", "schema", "overview") };
    const landingBytes: InspectionRoute = { root: "file", file: documentBytesRoute("csvFile", "overview", "overview") };
    expect(schemaBytes).toEqual({ root: "file", file: { kind: "csvFile", page: { page: "document", pageId: "schema" }, view: "bytes" } });
    expect(landingBytes).toEqual({ root: "file", file: { kind: "csvFile", page: { page: "overview" }, view: "bytes" } });
    // A place of its own for history, scroll and busy state …
    expect(inspectionRouteKey(schemaBytes)).toBe("file/document/schema/bytes");
    expect(inspectionRouteKey(landingBytes)).toBe("file/overview/bytes");
    // … that stands wherever its page does, and falls with it.
    expect(inspectionRoutePage(schemaBytes)).toEqual(schemaRoute);
    expect(inspectionRoutePage(schemaRoute)).toBe(schemaRoute);
    expect(normalizeInspectionRoute(schemaBytes, csvOverview, null)).toBe(schemaBytes);
    expect(normalizeInspectionRoute(landingBytes, csvOverview, null)).toBe(landingBytes);
    const unknownBytes: InspectionRoute = { root: "file", file: documentBytesRoute("csvFile", "missing", "overview") };
    expect(normalizeInspectionRoute(unknownBytes, csvOverview, null)).toEqual(overviewRoute);
  });
});

const workspaceActions: InspectorWorkspaceActions = {
  async openFormat() {},
  async openFile() {},
  async openGeneratedTarget() {},
  openGenerationTab() {},
  async pickWorkspaceRoot() {},
  async removeWorkspaceRoot() { return true; },
  async cancelOpenAttempt() {},
  async retryFailedOpen() {},
  async reopenLostSession() {},
  activatePane() {},
  activateTab() {},
  async closeTab() {},
  async closeRunningRunTab() {},
  setRunTabPinned() {},
  setRunProfileDisclosure() {},
  async closeRunTabs() {},
  useRunSql() {},
  moveTab() {},
  splitTab() {},
  movePaneGroup() {},
  splitPaneGroup() {},
  async openLatestRevision() {},
  dismissError() {},
  navigate() {},
  selectRunView() { return false; },
  setSplitRatio() {},
};

/** A live directory in which the document plugin's Worker declares every Function. */
async function documentCapabilityStore(): Promise<FormatCapabilityStore> {
  const { declaration } = documentPlugin;
  const wire = directoryWire({
    implementations: declaration.functionIds.map((functionId) => implementationWire({
      functionId, operationKey: `${functionId}.v1`, class: functionClass(functionId),
      workerGroupId: declaration.providerId, entryReference: producer.entryReference,
    })),
  }, [pluginWorkerWire(declaration.pluginId, declaration.providerId, declaration.functionIds, {
    entryReference: producer.entryReference,
    epochReference: producer.epochReference,
    verifiedFormatIds: [declaration.formatId],
  })]);
  const store = createFormatCapabilityStore({
    modules: BUNDLED_FORMAT_FRONTEND_MODULES,
    read: async () => wire, listen: async () => () => {}, retry: async () => ({}),
  });
  await store.start();
  return store;
}

function renderWorkbench(state: InspectorWorkspaceState, store: FormatCapabilityStore): string {
  const panes = createWorkspacePaneBindingsProjector(() => noopSessionActions())(state);
  return renderToStaticMarkup(
    <I18nProvider locale="en">
      <FormatFrontendProvider store={store}>
        <ThemeProvider>
          <InspectorWorkbench
            generatorController={idleGeneratorController()}
            workspaceRoot={null}
            panes={panes}
            layout={{ kind: "pane", paneId: panes[0]!.id }}
            activePaneId={panes[0]!.id}
            rootSelectionInFlight={false}
            runningSessionIds={[]}
            error={null}
            errorCategory={null}
            browserPreview={false}
            workspaceActions={workspaceActions}
          />
        </ThemeProvider>
      </FormatFrontendProvider>
    </I18nProvider>,
  );
}

function section(html: string, pattern: RegExp): string {
  const match = html.match(pattern);
  if (!match) throw new Error(`The Workbench markup has no ${pattern}`);
  return match[0];
}

const outlineOf = (html: string) => section(html,
  /<nav class="inspection-session-outline shared-tab-outline__tree"[\s\S]*?<\/nav>/);
const breadcrumbsOf = (html: string) => section(html, /<nav class="structural-breadcrumbs"[\s\S]*?<\/nav>/);

describe("a Document Session in the Workbench", () => {
  let previousWindow: PropertyDescriptor | undefined;
  beforeAll(async () => {
    previousWindow = Object.getOwnPropertyDescriptor(globalThis, "window");
    Object.defineProperty(globalThis, "window", {
      configurable: true,
      value: { matchMedia: () => ({ matches: true, addEventListener() {}, removeEventListener() {} }) },
    });
    await preloadDeferredPresentations();
  });
  afterAll(() => {
    if (previousWindow) Object.defineProperty(globalThis, "window", previousWindow);
    else Reflect.deleteProperty(globalThis, "window");
  });

  const spies: { mockRestore(): void }[] = [];
  beforeEach(() => { spies.length = 0; });
  afterEach(() => { for (const spy of spies) spy.mockRestore(); });

  test("opens on the landing page and navigates its pages through the one generic path", async () => {
    const store = await documentCapabilityStore();
    const live = store.getSnapshot().capabilities;
    let state = openedState();
    const workspaceRef = { get current() { return state; } };
    const dispatch = (action: InspectorWorkspaceAction) => {
      const next = inspectorWorkspaceReducer(state, action);
      if (next === state) return false;
      state = next;
      return true;
    };
    const io = createInspectionSessionIO({ workspaceRef, dispatch, formatFunctions: live });

    const landing = renderWorkbench(state, store);
    expect(landing).toContain('<h1 title="csv-standard-v1.csv">csv-standard-v1.csv</h1>');
    // The Read contract is the File Tool's, docked below the page.
    expect(landing).toContain("comma (detected)");
    const outline = outlineOf(landing);
    expect(outline).toContain(escaped(t("workspace.outlineCounted", { label: "Schema", count: 3 })));
    expect(outline).toContain(escaped(t("workspace.outlineCounted", { label: "Sample rows", count: 2 })));

    const project = spyOn(inspectorApi, "readDocumentOperation").mockImplementation(async (sessionId, operation, admits) => {
      expect(sessionId).toBe(SESSION_ID);
      expect(operation).toEqual(SCHEMA_OPERATION);
      expect(admits).toBe("page");
      return recordedSchemaPage;
    });
    const read = spyOn(inspectorApi, "readDocumentRows").mockImplementation(async (sessionId, operation, offset, limit) => {
      expect([sessionId, operation.functionId, offset, limit]).toEqual([SESSION_ID, "csv.preview", 0, DOCUMENT_ROWS_WINDOW]);
      return recordedRowsWindow();
    });
    spies.push(project, read);

    io.navigate(SESSION_ID, schemaRoute);
    await Promise.resolve();
    await Promise.resolve();
    expect(project).toHaveBeenCalledTimes(1);
    expect(read).not.toHaveBeenCalled();
    const schema = renderWorkbench(state, store);
    expect(schema).toContain("Inferred type");
    expect(schema).toContain("Int64");
    expect(breadcrumbsOf(schema)).toContain("Schema");

    io.navigate(SESSION_ID, sampleRoute);
    expect(read).not.toHaveBeenCalled();
    const before = renderWorkbench(state, store);
    expect(before).toContain(en["document.rowsRead"]);
    expect(before).not.toContain(">Ada<");

    await io.loadDocumentRows(SESSION_ID, SESSION_ID, "sample", 0, 0);
    expect(read).toHaveBeenCalledTimes(1);
    const after = renderWorkbench(state, store);
    expect(after).toContain("Ada");
    expect(after).toContain("first line");

    // Returning to the projected page reads nothing again.
    io.navigate(SESSION_ID, schemaRoute);
    expect(project).toHaveBeenCalledTimes(1);
    expect(renderWorkbench(state, store)).toContain("Inferred type");
  });
});
