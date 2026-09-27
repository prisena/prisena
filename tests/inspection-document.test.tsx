import { afterAll, beforeAll, describe, expect, spyOn, test } from "bun:test";
import { readFileSync } from "node:fs";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { inspectorApi } from "../src/api";
import {
  BROWSER_MOCK_DOCUMENTS_SCHEMA,
  decodeRecordedDocumentIndex,
  recordedOperation,
  replayDocumentRows,
} from "../src/api/browserMockDocuments";
import { decodeDocumentRowsPayload } from "../src/api/tabularPayload";
import { DocumentRenderer, type DocumentPageActions } from "../src/components/document/DocumentRenderer";
import {
  documentBlockRenderer,
  registerDocumentBlockRenderer,
} from "../src/components/document/documentBlockRegistry";
import { preloadDeferredPresentations } from "../src/components/workbench/deferredPresentations";
import { InspectorWorkbench } from "../src/components/workbench/InspectorWorkbench";
import { inspectionNavigationLabels } from "../src/components/workbench/inspectionNavigationLabels";
import type { BreadcrumbItem } from "../src/components/workbench/PaneNavigation";
import {
  BUNDLED_FORMAT_FRONTEND_MODULES,
  FormatFrontendError,
  FormatFrontendProvider,
  createCompleteFormatFrontendsForTest,
  createFormatCapabilityStore,
  type FormatCapabilities,
  type FormatCapabilityStore,
  type FormatFrontendModule,
  type ScopedSessionIORuntime,
} from "../src/formats/frontend";
import {
  documentRowsKey,
  isDocumentEvidenceAction,
  type DocumentEvidenceAction,
  type DocumentPageAction,
  type DocumentRowsAction,
} from "../src/formats/frontend/documentEvidenceContract";
import {
  DOCUMENT_BOUNDS,
  DOCUMENT_PAGE_SCHEMA,
  INSPECTION_DOCUMENT_SCHEMA,
  OPEN_DOCUMENT_SCHEMA,
  decodeDocumentBlock,
  decodeDocumentPage,
  decodeDocumentPageValue,
  decodeInspectionDocument,
  decodeOpenDocument,
  resolvedDocumentPage,
  utf8Length,
  validDocumentFunctionId,
} from "../src/formats/frontend/documentModel";
import {
  DOCUMENT_ROWS_PAGE_SIZE,
  createDocumentSessionIO,
  transitionDocumentPages,
  transitionDocumentRows,
} from "../src/formats/frontend/documentPlugin";
import { BUNDLED_PLUGINS } from "../src/formats/frontend/plugins.generated";
import { I18nProvider, interpolate, type MessageKey } from "../src/i18n";
import { en } from "../src/i18n/en";
import { mockOverview } from "../src/mockData";
import { ThemeProvider } from "../src/theme";
import type {
  DocumentOverview,
  DocumentPage,
  DocumentPageState,
  DocumentRowsState,
  DocumentRowsWindow,
  DocumentSessionView,
  InspectionRoute,
  InspectionSessionBinding,
  InspectorActions,
  InspectorWorkspaceActions,
  WorkerPresentationBinding,
} from "../src/types";
import { createDocumentEvidencePublisher } from "../src/workbench/documentEvidencePublisher";
import {
  documentFileRoute,
  inspectionRouteKey,
  normalizeInspectionRoute,
  overviewFileRoute,
} from "../src/workbench/inspectionRoute";
import { createMetadataRequestCoordinator } from "../src/workbench/metadataRequestCoordinator";
import { createInspectionSessionIO } from "../src/workbench/useInspectionSessionIO";
import { createWorkspacePaneBindingsProjector } from "../src/workbench/workspaceBindings";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
  type InspectorWorkspaceAction,
} from "../src/workbench/workspaceReducer";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";
import { directoryWire, implementationWire, pluginWorkerWire } from "./formatCapabilityFixtures";
import { idleGeneratorController } from "./generationFixtures";
import { functionClass } from "./nativeHostFake";

/*
 * The generic Inspection Document path (ADR-0155 P5). Every document here is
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

function fixtureBytes(name: string): Uint8Array {
  return new Uint8Array(readFileSync(new URL(name, FIXTURES)));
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

const recordedOpen = object(fixtureJson("open.json"));
const recordedSchemaPage = object(fixtureJson("page-schema.json"));

function recordedRowsWindow(): DocumentRowsWindow {
  return decodeDocumentRowsPayload(
    fixtureBytes("rows-sample-0.bin"), { offset: 0, limit: DOCUMENT_ROWS_PAGE_SIZE }, "browserMock",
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

/** A synthetic document published by the same plugin, for navigation rules. */
function syntheticOverview(document: JsonObject): DocumentOverview {
  return decodeOpenDocument({ ...clone(recordedOpen), document }, {
    targetKind: "csvFile", sourceAccess: { kind: "local" }, worker: producer,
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
      outlineNodes: constant("MAX_OUTLINE_NODES"),
      outlineDepth: constant("MAX_OUTLINE_DEPTH"),
      treeNodes: constant("MAX_TREE_NODES"),
      treeDepth: constant("MAX_TREE_DEPTH"),
      badges: constant("MAX_BADGES"),
      warnings: constant("MAX_WARNINGS"),
      breadcrumbs: constant("MAX_BREADCRUMBS"),
      columnsHint: constant("MAX_COLUMNS_HINT"),
      idBytes: constant("MAX_ID_BYTES"),
      labelBytes: constant("MAX_LABEL_BYTES"),
      textBytes: constant("MAX_TEXT_BYTES"),
      codeBytes: constant("MAX_CODE_BYTES"),
      requestBytes: constant("MAX_REQUEST_BYTES"),
      customPayloadBytes: constant("MAX_CUSTOM_PAYLOAD_BYTES"),
      rowsWindow: constant("MAX_ROWS_WINDOW"),
      rowsColumns: constant("MAX_ROWS_COLUMNS"),
      exactInteger: constant("MAX_EXACT_INTEGER"),
    });
    expect(INSPECTION_DOCUMENT_SCHEMA).toBe(schema("INSPECTION_DOCUMENT_SCHEMA_V1"));
    expect(OPEN_DOCUMENT_SCHEMA).toBe(schema("OPEN_DOCUMENT_SCHEMA_V1"));
    expect(DOCUMENT_PAGE_SCHEMA).toBe(schema("DOCUMENT_PAGE_SCHEMA_V1"));
  });

  test("decodes the recorded Worker Open into a Document overview", () => {
    const decoded = decodeOpenDocument(recordedOpen, { targetKind: "csvFile", sourceAccess: { kind: "local" } });
    expect(decoded.openEvidence).toBe("document");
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
    const table = page.blocks[0];
    if (table?.type !== "table") throw new Error("Expected the schema table");
    expect(table.columns.map((column) => column.kind)).toEqual(["text", "text", "boolean", "number", "text"]);
    expect(table.rows.map((row) => row[0])).toEqual([
      { kind: "text", value: "id" }, { kind: "text", value: "name" }, { kind: "text", value: "note" },
    ]);
    expect(() => decodeDocumentPage(recordedSchemaPage, "sample")).toThrow("is not the requested sample");
    expect(() => decodeDocumentPage({
      schemaVersion: DOCUMENT_PAGE_SCHEMA,
      page: pageJson("schema", [], { load: { functionId: "csv.schema", request: {} } }),
    }, "schema")).toThrow("still deferred");
    expect(() => decodeDocumentPage({ ...clone(recordedSchemaPage), schemaVersion: "prisena-document-page-v2" }, "schema"))
      .toThrow("unsupported schema version");
  });

  test("refuses an undeclared field at every level", () => {
    expect(() => decodeOpen(openWith((_document, open) => { open.extra = true; })))
      .toThrow("Open result has the undeclared field extra");
    expect(() => decodeOpen(openWith((_document, open) => { object(open.overview).rowCount = 2; })))
      .toThrow("Open overview has the undeclared field rowCount");
    expect(() => decodeOpen(openWith((document) => { document.theme = "dark"; })))
      .toThrow("document has the undeclared field theme");
    expect(() => decodeOpen(openWith((document) => { object(array(document.pages)[0]).icon = "x"; })))
      .toThrow("page has the undeclared field icon");
    expect(() => decodeOpen(openWith((document) => {
      object(array(object(array(document.pages)[0]).blocks)[0]).collapsed = true;
    }))).toThrow("badges block has the undeclared field collapsed");
    expect(() => decodeOpen(openWith((document) => { object(array(document.outline)[1]).icon = "schema"; })))
      .toThrow("outline node has the undeclared field icon");
    expect(() => decodeDocumentBlock({
      type: "keyValues",
      rows: [{ label: "Size", value: { kind: "bytes", value: 1, unit: "KiB" } }],
    })).toThrow("key-value value has the undeclared field unit");
    expect(() => decodeDocumentBlock({
      type: "rows", operation: { functionId: "csv.preview", request: {}, cache: true },
    })).toThrow("rows operation has the undeclared field cache");
  });

  test("refuses unknown block types, value kinds and tones", () => {
    expect(() => decodeDocumentBlock({ type: "chart", series: [] })).toThrow("unknown type chart");
    expect(() => decodeDocumentBlock({ type: "keyValues", rows: [{ label: "Price", value: { kind: "currency", value: 2 } }] }))
      .toThrow("unknown value kind");
    expect(() => decodeDocumentBlock({ type: "badges", items: [{ label: "hot", tone: "loud" }] }))
      .toThrow("unknown tone");
    expect(() => decodeDocumentBlock({
      type: "table", columns: [{ id: "price", label: "Price", kind: "currency" }], rows: [],
    })).toThrow("unknown value kind");
    expect(() => decodeDocumentBlock({ type: "code", language: "Rust!", text: "fn main() {}" }))
      .toThrow("invalid language");
    expect(() => decodeDocumentBlock({ type: "custom", kind: "Gauge Chart", payload: {} }))
      .toThrow("invalid kind");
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
      .toThrow("page title is not a bounded label");
    expect(() => decodeDocumentPageValue({ ...pageJson("p"), title: "" })).toThrow("page title is not a bounded label");
    expect(() => decodeDocumentPageValue({ ...pageJson("p"), title: "Sche\u0007ma" }))
      .toThrow("page title is not a bounded label");
    // Text keeps line breaks; labels never do.
    expect(decodeDocumentBlock({ type: "code", language: "text", text: "a\nb\tc" })).toMatchObject({ text: "a\nb\tc" });
    expect(() => decodeDocumentPageValue({ ...pageJson("p"), title: "two\nlines" }))
      .toThrow("page title is not a bounded label");
    expect(decodeDocumentBlock({ type: "code", language: "text", text: "x".repeat(DOCUMENT_BOUNDS.codeBytes) }))
      .toMatchObject({ type: "code" });
    expect(() => decodeDocumentBlock({ type: "code", language: "text", text: "x".repeat(DOCUMENT_BOUNDS.codeBytes + 1) }))
      .toThrow("code text is not bounded text");
  });

  test("refuses every collection over its bound", () => {
    const pages = Array.from({ length: DOCUMENT_BOUNDS.pages + 1 }, (_, index) => pageJson(`p${index}`));
    expect(() => decodeInspectionDocument(documentJson(pages))).toThrow("pages exceeds its bound of 256");
    const warnings = { type: "warnings", items: ["one"] };
    expect(() => decodeDocumentPageValue(pageJson("p", Array.from({ length: DOCUMENT_BOUNDS.pageBlocks + 1 }, () => warnings))))
      .toThrow("page blocks exceeds its bound of 64");
    expect(() => decodeDocumentBlock({ type: "warnings", items: Array.from({ length: DOCUMENT_BOUNDS.warnings + 1 }, () => "w") }))
      .toThrow("warnings exceeds its bound of 64");
    expect(() => decodeDocumentBlock({ type: "warnings", items: [""] })).toThrow("warning is empty");
    expect(() => decodeDocumentBlock({
      type: "badges", items: Array.from({ length: DOCUMENT_BOUNDS.badges + 1 }, () => ({ label: "b", tone: "info" })),
    })).toThrow("badges exceeds its bound of 32");
    expect(() => decodeDocumentBlock({
      type: "keyValues",
      rows: Array.from({ length: DOCUMENT_BOUNDS.keyValueRows + 1 }, () => ({ label: "k", value: { kind: "text", value: "v" } })),
    })).toThrow("key-value rows exceeds its bound of 256");
    expect(() => decodeDocumentBlock({
      type: "table",
      columns: [{ id: "n", label: "n", kind: "number" }],
      rows: Array.from({ length: DOCUMENT_BOUNDS.tableRows + 1 }, (_, index) => [{ kind: "number", value: index }]),
    })).toThrow("table rows exceeds its bound of 4096");
    expect(() => decodeDocumentPageValue({ ...pageJson("p"), breadcrumbs: Array.from({ length: 9 }, (_, index) => `c${index}`) }))
      .toThrow("breadcrumbs exceeds its bound of 8");
    expect(() => decodeDocumentBlock({
      type: "rows", operation: { functionId: "csv.preview", request: { filter: "x".repeat(DOCUMENT_BOUNDS.requestBytes) } },
    })).toThrow("rows operation request exceeds its bound");
    expect(() => decodeDocumentBlock({ type: "custom", kind: "csv.gauge", payload: { blob: "x".repeat(DOCUMENT_BOUNDS.customPayloadBytes) } }))
      .toThrow("custom payload exceeds its bound");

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
    expect(() => decodeInspectionDocument(documentJson([]))).toThrow("has no pages");
    expect(() => decodeInspectionDocument({ ...documentJson([pageJson("p")]), schemaVersion: "prisena-inspection-document-v2" }))
      .toThrow("unsupported schema version");
    expect(() => decodeDocumentPageValue(pageJson("p", [{ type: "warnings", items: ["w"] }], {
      load: { functionId: "csv.schema", request: {} },
    }))).toThrow("deferred page p carries blocks");
    expect(() => decodeDocumentPageValue(pageJson("bad id"))).toThrow("page id is not a document identifier");
    expect(() => decodeDocumentPageValue(pageJson("p", [], { load: { functionId: "CSV.Schema", request: {} } })))
      .toThrow("page load names an invalid Function");
    const columns = [{ id: "name", label: "Name", kind: "text" }, { id: "rows", label: "Rows", kind: "number" }];
    expect(() => decodeDocumentBlock({ type: "table", columns, rows: [[{ kind: "text", value: "a" }]] }))
      .toThrow("table row 0 does not match its columns");
    expect(() => decodeDocumentBlock({
      type: "table", columns, rows: [[{ kind: "text", value: "a" }, { kind: "text", value: "2" }]],
    })).toThrow("table cell kind text does not match its column");
    expect(() => decodeDocumentBlock({ type: "table", columns: [], rows: [] })).toThrow("table declares no columns");
    expect(() => decodeDocumentBlock({ type: "table", columns: [columns[0]!, columns[0]!], rows: [] }))
      .toThrow("repeats the column name");
    expect(() => decodeDocumentBlock({
      type: "table", columns, total: 0, rows: [[{ kind: "text", value: "a" }, { kind: "number", value: 1 }]],
    })).toThrow("table total is smaller than its rows");
    // A value the producer could not state is absent, with its reason, in any column.
    expect(decodeDocumentBlock({
      type: "table", columns, total: 7,
      rows: [[{ kind: "text", value: "a" }, { kind: "absent", reason: "not counted" }]],
    })).toMatchObject({ total: 7 });
    expect(() => decodeDocumentBlock({ type: "keyValues", rows: [{ label: "Size", value: { kind: "bytes", value: -1 } }] }))
      .toThrow("is not an exact count");
    expect(() => decodeDocumentBlock({ type: "keyValues", rows: [{ label: "Size", value: { kind: "bytes", value: 1.5 } }] }))
      .toThrow("is not an exact count");
    expect(() => decodeOpen(openWith((_document, open) => { object(open.overview).fileSize = -4; })))
      .toThrow("Open fileSize is not an exact count");
    expect(() => decodeOpen(openWith((_document, open) => { open.schemaVersion = "prisena-open-document-v0"; })))
      .toThrow("unsupported schema version");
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
    expect(window.limit).toBe(DOCUMENT_ROWS_PAGE_SIZE);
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
    expect(() => decodeDocumentRowsPayload(fixtureBytes("rows-sample-0.bin"), { offset: 0, limit: 25 }))
      .toThrow("does not match its rows window");
  });
});

describe("Browser Mock document replay", () => {
  test("decodes the recorder's index and refuses unsafe names", () => {
    const index = decodeRecordedDocumentIndex(fixtureJson("index.json"));
    expect(index.pluginId).toBe("csv");
    expect(index.open).toBe("open.json");
    expect(index.projections.map((entry) => [entry.functionId, entry.file])).toEqual([["csv.schema", "page-schema.json"]]);
    expect(index.rows.map((entry) => [entry.functionId, entry.offset, entry.limit])).toEqual([["csv.preview", 0, 50]]);
    expect(index.query).toEqual({ sql: "SELECT * FROM data LIMIT 100", file: "query-run.bin" });
    const raw = object(fixtureJson("index.json"));
    expect(decodeRecordedDocumentIndex({ ...raw, query: undefined }).query).toBeNull();
    expect(() => decodeRecordedDocumentIndex({ ...raw, query: { sql: "", file: "query-run.bin" } }))
      .toThrow("names no statement");
    expect(() => decodeRecordedDocumentIndex({ ...raw, query: { sql: "SELECT 1", file: "../x.bin" } }))
      .toThrow("names an unsafe file");
    expect(() => decodeRecordedDocumentIndex({ ...raw, open: "../open.json" })).toThrow("names an unsafe file");
    expect(() => decodeRecordedDocumentIndex({ ...raw, schemaVersion: "prisena-browser-mock-documents-v0" }))
      .toThrow("unsupported schema");
    expect(raw.schemaVersion).toBe(BROWSER_MOCK_DOCUMENTS_SCHEMA);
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
    const second = replayDocumentRows(window, 1, DOCUMENT_ROWS_PAGE_SIZE);
    expect(second.offset).toBe(1);
    expect(second.table.numRows).toBe(1);
    expect(second.table.getChild("id")?.get(0)).toBe(2n);
    // The recording holds every row of this source, so nothing is missing.
    expect(second.warnings).toEqual([]);
    const past = replayDocumentRows(window, 10, DOCUMENT_ROWS_PAGE_SIZE);
    expect(past.table.numRows).toBe(0);
    expect(past.offset).toBe(2);
    // A window reaching rows the recording lacks says so.
    const larger = replayDocumentRows({ ...window, total: 120 }, 50, DOCUMENT_ROWS_PAGE_SIZE);
    expect(larger.table.numRows).toBe(0);
    expect(larger.warnings.at(-1))
      .toBe("Browser Mock replays only the 2 rows the real Worker returned for its recorded window.");
  });
});

function view(overrides: Partial<DocumentSessionView> = {}): DocumentSessionView {
  return { overview: csvOverview, pages: {}, rows: {}, ...overrides };
}

function renderPage({
  pageId,
  documentView = view(),
  actions = {},
}: {
  pageId: string;
  documentView?: DocumentSessionView;
  actions?: DocumentPageActions;
}): string {
  const resolved = resolvedDocumentPage(documentView, pageId);
  if (!resolved) throw new Error(`The document declares no ${pageId} page`);
  return markup(
    <DocumentRenderer
      view={documentView}
      declared={resolved.declared}
      page={resolved.page}
      state={resolved.state}
      landing={pageId === documentView.overview.document.pages[0]?.id}
      actions={actions}
    />,
  );
}

const readActions = (): DocumentPageActions & { pages: (number | undefined)[]; rows: [number, number][] } => {
  const pages: (number | undefined)[] = [];
  const rows: [number, number][] = [];
  return {
    pages,
    rows,
    loadPage: (blockIndex) => { pages.push(blockIndex); },
    loadRows: (blockIndex, offset) => { rows.push([blockIndex, offset]); },
  };
};

function rowsState(state: Partial<DocumentRowsState>): Record<string, DocumentRowsState> {
  return {
    [documentRowsKey("sample", 0)]: {
      requestId: "rows-1", offset: 0, limit: DOCUMENT_ROWS_PAGE_SIZE,
      loading: false, data: null, error: null, ...state,
    },
  };
}

describe("the Document renderer", () => {
  test("opens the landing page with the target's identity and its blocks as accounts", () => {
    const html = renderPage({ pageId: "overview" });
    expect(html).toContain('class="source-heading is-csvFile"');
    expect(html).toContain("csv-standard-v1.csv");
    expect(html).not.toContain(en["document.pageKind"]);
    // Badges, then three facts accounts, in the plugin's order.
    expect(html).toContain('class="document-badge is-info"');
    expect(html).toContain("comma-delimited");
    expect(html.indexOf(">Source<")).toBeLessThan(html.indexOf(">Read contract<"));
    expect(html.indexOf(">Read contract<")).toBeLessThan(html.indexOf(">Shape<"));
    // Byte counts go through the formatter; paths and revisions stay evidence.
    expect(html).toContain("47.0 B");
    expect(html).toContain("rev·49bcd00914e7d613");
    expect(html).toContain("/private/tmp/prisena-browser-mock/csv-standard-v1.csv");
    expect(html).toContain("comma (detected)");
  });

  test("says whether a deferred page is being projected or failed, and offers a retry only to a live Session", () => {
    const pending = renderPage({ pageId: "schema" });
    expect(pending).toContain(en["document.pageKind"]);
    expect(pending).toContain('aria-busy="true"');
    expect(pending).toContain(escaped(en["document.pageLoading"]));
    const loading = renderPage({
      pageId: "schema",
      documentView: view({ pages: { schema: { status: "loading", requestId: "page-1" } } }),
    });
    expect(loading).toContain(escaped(en["document.pageLoading"]));

    const failedView = view({
      pages: { schema: { status: "failed", requestId: "page-1", error: "The Worker refused the projection" } },
    });
    const live = readActions();
    const failed = renderPage({ pageId: "schema", documentView: failedView, actions: live });
    expect(failed).toContain('role="alert"');
    expect(failed).toContain("The Worker refused the projection");
    expect(failed).toContain(`>${en["document.retry"]}</button>`);
    const lost = renderPage({ pageId: "schema", documentView: failedView });
    expect(lost).toContain("The Worker refused the projection");
    expect(lost).not.toContain(`>${en["document.retry"]}</button>`);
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
    expect(onDemand).toContain(`>${en["document.rowsRead"]}</button>`);
    expect(renderPage({ pageId: "sample" })).not.toContain(`>${en["document.rowsRead"]}</button>`);

    const loading = renderPage({ pageId: "sample", documentView: view({ rows: rowsState({ loading: true }) }) });
    expect(loading).toContain(en["document.rowsLoading"]);

    const loaded = renderPage({
      pageId: "sample", actions: live, documentView: view({ rows: rowsState({ data: recordedRowsWindow() }) }),
    });
    expect(loaded).toContain(`aria-label="First rows"`);
    expect(loaded).toContain("Ada");
    expect(loaded).toContain(en["document.rowsBrowserMock"]);
    expect(loaded).not.toContain(`>${en["document.rowsRead"]}</button>`);

    const failed = renderPage({
      pageId: "sample", actions: live, documentView: view({ rows: rowsState({ error: "The source changed" }) }),
    });
    expect(failed).toContain('role="alert"');
    expect(failed).toContain("The source changed");
    expect(failed).toContain(`>${en["document.retry"]}</button>`);

    const keptWindow = renderPage({
      pageId: "sample",
      documentView: view({ rows: rowsState({ data: recordedRowsWindow(), error: "The next window failed" }) }),
    });
    expect(keptWindow).toContain("Ada");
    expect(keptWindow).toContain("The next window failed");
    expect(live.rows).toEqual([]);
  });

  test("draws every block kind, and a custom block only through a registered renderer", () => {
    const blocks: Json[] = [
      { type: "keyValues", title: "Facts", rows: [
        { label: "Rows", value: { kind: "number", value: 1234 } },
        { label: "Checksum", value: { kind: "absent", reason: "not recorded by the writer" } },
        { label: "Compressed", value: { kind: "boolean", value: true } },
      ] },
      { type: "table", title: "Members", total: 9, more: { functionId: "csv.schema", request: { after: 1 } },
        columns: [{ id: "member", label: "Member", kind: "text" }, { id: "size", label: "Size", kind: "bytes" }],
        rows: [[{ kind: "text", value: "first" }, { kind: "bytes", value: 2048 }]] },
      { type: "tree", title: "Nesting", root: { label: "root", children: [{ label: "child", value: { kind: "text", value: "leaf value" } }] } },
      { type: "code", title: "Header", language: "json", text: "{\"a\": 1}" },
      { type: "badges", items: [{ label: "compressed", tone: "warning" }] },
      { type: "warnings", items: ["Trailing bytes were ignored."] },
      { type: "custom", kind: "test.unknown", payload: { any: "thing" } },
      { type: "custom", kind: "test.gauge", payload: { value: 7 } },
    ];
    const overview = syntheticOverview(documentJson([pageJson("home"), pageJson("all", blocks)]));
    const remove = registerDocumentBlockRenderer("test.gauge", ({ payload, blockKey }) => (
      <output data-block={blockKey}>{`gauge ${String((payload as { value?: unknown }).value)}`}</output>
    ));
    try {
      const live = readActions();
      const html = renderPage({ pageId: "all", documentView: view({ overview }), actions: live });
      expect(html).toContain("1,234");
      expect(html).toContain("not recorded by the writer");
      expect(html).toContain(`>${en["document.valueTrue"]}<`);
      expect(html).toContain("2.00 KiB");
      expect(html).toContain(`>${en["document.tableMore"]}</button>`);
      expect(html).toContain('role="tree"');
      expect(html).toContain('aria-level="2"');
      expect(html).toContain("leaf value");
      expect(html).toContain('data-language="json"');
      expect(html).toContain("{&quot;a&quot;: 1}");
      expect(html).toContain('class="document-badge is-warning"');
      expect(html).toContain("Trailing bytes were ignored.");
      expect(html).toContain(t("document.customUnknown", { kind: "test.unknown" }));
      expect(html).not.toContain("thing");
      expect(html).toContain('<output data-block="all/7">gauge 7</output>');
      // A lost Session keeps its evidence and offers no continuation.
      expect(renderPage({ pageId: "all", documentView: view({ overview }) })).not.toContain(en["document.tableMore"]);
    } finally {
      remove();
    }
  });

  test("says a page declares no blocks rather than drawing nothing", () => {
    const overview = syntheticOverview(documentJson([pageJson("home"), pageJson("empty")]));
    expect(renderPage({ pageId: "empty", documentView: view({ overview }) })).toContain(en["document.pageEmpty"]);
  });
});

describe("the custom Document block registry", () => {
  test("registers a namespaced kind once and removes it again", () => {
    expect(documentBlockRenderer("test.meter")).toBeNull();
    const renderer = () => null;
    const remove = registerDocumentBlockRenderer("test.meter", renderer);
    try {
      expect(documentBlockRenderer("test.meter")).toBe(renderer);
      expect(() => registerDocumentBlockRenderer("test.meter", () => null)).toThrow("already has a renderer");
      expect(() => registerDocumentBlockRenderer("meter", () => null)).toThrow("must be namespaced");
      expect(() => registerDocumentBlockRenderer("Test.meter", () => null)).toThrow("must be namespaced");
    } finally {
      remove();
    }
    expect(documentBlockRenderer("test.meter")).toBeNull();
  });
});

const EMPTY_SESSION = { model: "prisena-document-session-v1" as const, pages: {} };
const EMPTY_FILE = { model: "prisena-document-file-v1" as const, rows: {} };

describe("Inspection Document evidence transitions", () => {
  const page = decodeDocumentPage(recordedSchemaPage, "schema");
  const pageAction = <Type extends DocumentPageAction["type"]>(
    type: Type, requestId: string, extra: object = {},
  ) => ({ type, sessionId: SESSION_ID, pageId: "schema", requestId, ...extra }) as Extract<DocumentPageAction, { type: Type }>;

  test("fence a projected page by its request", () => {
    const started = transitionDocumentPages(EMPTY_SESSION, pageAction("metadata/document-page-started", "p1"), false);
    expect(started.pages.schema).toEqual({ status: "loading", requestId: "p1" });
    expect(transitionDocumentPages(started, pageAction("metadata/document-page-started", "p2"), false)).toBe(started);
    expect(transitionDocumentPages(started, pageAction("metadata/document-page-loaded", "p0", { page }), false)).toBe(started);
    const loaded = transitionDocumentPages(started, pageAction("metadata/document-page-loaded", "p1", { page }), false);
    expect(loaded.pages.schema).toEqual({ status: "loaded", page });
    expect(transitionDocumentPages(loaded, pageAction("metadata/document-page-failed", "p1", { error: "late" }), false))
      .toBe(loaded);
    const failed = transitionDocumentPages(started, pageAction("metadata/document-page-failed", "p1", { error: "refused" }), false);
    expect(failed.pages.schema).toEqual({ status: "failed", requestId: "p1", error: "refused" });
    expect(transitionDocumentPages(EMPTY_SESSION, pageAction("metadata/document-page-started", "p1"), true)).toBe(EMPTY_SESSION);
  });

  test("keep a File Tab's last window while the next one is read", () => {
    const window = recordedRowsWindow();
    const key = documentRowsKey("sample", 0);
    const rowsAction = <Type extends DocumentRowsAction["type"]>(
      type: Type, requestId: string, offset: number, extra: object = {},
    ) => ({ type, sessionId: SESSION_ID, tabId: SESSION_ID, key, requestId, offset, limit: DOCUMENT_ROWS_PAGE_SIZE, ...extra }) as
      Extract<DocumentRowsAction, { type: Type }>;
    const first = transitionDocumentRows(EMPTY_FILE, rowsAction("file-evidence/document-rows-started", "r1", 0), false);
    const loaded = transitionDocumentRows(first, rowsAction("file-evidence/document-rows-loaded", "r1", 0, { data: window }), false);
    expect(loaded.rows[key]).toMatchObject({ loading: false, data: window, error: null });
    const next = transitionDocumentRows(loaded, rowsAction("file-evidence/document-rows-started", "r2", 50), false);
    expect(next.rows[key]).toMatchObject({ requestId: "r2", offset: 50, loading: true, data: window });
    expect(transitionDocumentRows(next, rowsAction("file-evidence/document-rows-loaded", "r1", 0, { data: window }), false))
      .toBe(next);
    const failed = transitionDocumentRows(next, rowsAction("file-evidence/document-rows-failed", "r2", 50, { error: "gone" }), false);
    expect(failed.rows[key]).toMatchObject({ loading: false, data: window, error: "gone" });
    expect(transitionDocumentRows(EMPTY_FILE, rowsAction("file-evidence/document-rows-started", "r1", 0), true)).toBe(EMPTY_FILE);
  });

  test("drop only in-flight readings when a Session is lost", () => {
    const sessionState = documentModule.sessionState;
    const fileState = documentModule.fileState;
    if (!sessionState?.discardPending || !fileState?.discardPending) throw new Error("Expected document slots");
    const pages = { ...EMPTY_SESSION, pages: {
      schema: { status: "loaded" as const, page },
      other: { status: "loading" as const, requestId: "p9" },
    } };
    expect(sessionState.discardPending(pages)).toEqual({ ...EMPTY_SESSION, pages: { schema: { status: "loaded", page } } });
    const window = recordedRowsWindow();
    const rows = { ...EMPTY_FILE, rows: {
      "sample/0": { requestId: "r1", offset: 0, limit: 50, loading: true, data: window, error: null },
      "sample/1": { requestId: "r2", offset: 0, limit: 50, loading: true, data: null, error: null },
    } };
    expect(fileState.discardPending(rows)).toEqual({ ...EMPTY_FILE, rows: {
      "sample/0": { requestId: "r1", offset: 0, limit: 50, loading: false, data: window, error: null },
    } });
  });

  test("recognize only their own event grammar", () => {
    expect(isDocumentEvidenceAction({ type: "metadata/document-page-started" })).toBe(true);
    expect(isDocumentEvidenceAction({ type: "file-evidence/document-rows-loaded" })).toBe(true);
    expect(isDocumentEvidenceAction({ type: "metadata/row-groups-started" })).toBe(false);
    expect(documentRowsKey("sample", 3)).toBe("sample/3");
  });
});

const documentActions: InspectorActions = {
  targetKind: "csvFile",
  async pickFile() {},
  selectSection() {},
  async loadRowGroupPage() {},
  async selectRowGroup() {},
  async loadColumnChunkPage() {},
  selectColumn() {},
  async loadParquetPagePage() {},
  selectParquetPage() {},
  async loadParquetPageDetail() {},
  dismissPageDetail() {},
  async loadPreview() {},
  dismissPreview() {},
  updateQueryDraft() {},
  async runQuery() {},
  async loadQuickLook() {},
  expandQuickLook() {},
  setQuickLookHover() {},
  setQuickLookRowFilter() {},
  async loadDocumentPage() {},
  async loadDocumentRows() {},
};

function openedState(overview: DocumentOverview = csvOverview, route?: InspectionRoute): InspectorWorkspaceState {
  return inspectorWorkspaceReducer(createInspectorWorkspaceState(), {
    type: "session/opened",
    placement: "current",
    session: { overview, openedAt: "2026-09-27T08:00:00Z", ...(route ? { route } : {}) },
  });
}

function binding(state: InspectorWorkspaceState): InspectionSessionBinding {
  const active = createWorkspacePaneBindingsProjector(() => documentActions, capabilities)(state)[0]?.activeSession;
  if (!active) throw new Error("Expected the Document Session's File Tab");
  return active;
}

function navigate(state: InspectorWorkspaceState, route: InspectionRoute): InspectorWorkspaceState {
  return inspectorWorkspaceReducer(state, { type: "tab/navigate", sourceTabId: SESSION_ID, route });
}

describe("the Document plugin's Workbench projections", () => {
  test("seeds its Query draft and completes the document's column names", () => {
    const state = openedState();
    expect(state.sessions[SESSION_ID]?.queryDraft).toBe("SELECT * FROM data LIMIT 100");
    expect(documentModule.defaultQuery?.(csvOverview)).toBe("SELECT * FROM data LIMIT 100");
    const session = binding(state);
    expect(documentModule.queryCompletionFields?.(session.data)).toEqual(["id", "name", "note"]);
    const window = recordedRowsWindow();
    const document = session.data.document;
    if (!document) throw new Error("Expected the Session's document view");
    const extended: DocumentRowsWindow = { ...window, columns: [...window.columns, { ...window.columns[1]!, name: "comment" }] };
    expect(documentModule.queryCompletionFields?.({
      ...session.data, document: { ...document, rows: rowsState({ data: extended }) },
    })).toEqual(["id", "name", "note", "comment"]);
  });

  test("projects the document's outline with stated counts and the current page", () => {
    const session = binding(openedState(csvOverview, schemaRoute));
    const labels = inspectionNavigationLabels(session, t);
    const rows = documentModule.projectOutline?.(session, labels, new Set()) ?? [];
    expect(rows.map((row) => [row.id, row.label, row.depth, row.current])).toEqual([
      ["document:overview", "Overview", 0, false],
      ["document:schema", "Schema · 3", 0, true],
      ["document:sample", "Sample rows · 2", 0, false],
      ["revision", en["workspace.rootRevision"], 0, false],
      ["query", en["workspace.rootQuery"], 0, false],
    ]);
    expect(rows[0]!.route && inspectionRouteKey(rows[0]!.route)).toBe(inspectionRouteKey(overviewRoute));
    expect(rows[2]!.route && inspectionRouteKey(rows[2]!.route)).toBe("file/document/sample");
    // Quick navigation leaves the landing page to the Session's own root node.
    const navigation = documentModule.projectNavigation?.(session, labels);
    expect(navigation?.label).toBe("csv-standard-v1.csv");
    expect(navigation?.children.map((child) => child.id)).toEqual(["document:schema", "document:sample"]);
  });

  test("discloses a nested outline and names the ancestors of the current page", () => {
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
    expect(documentModule.outlineAncestorIds?.(session)).toEqual(["document:structure"]);
    const collapsed = documentModule.projectOutline?.(session, labels, new Set()) ?? [];
    expect(collapsed.map((row) => [row.id, row.route === null, row.expandable, row.expanded])).toEqual([
      ["document:home", false, false, false],
      ["document:structure", true, true, false],
      ["revision", false, false, false],
      ["query", false, false, false],
    ]);
    const expanded = documentModule.projectOutline?.(session, labels, new Set(["document:structure"])) ?? [];
    expect(expanded.map((row) => [row.id, row.label, row.depth, row.current])).toEqual([
      ["document:home", "Home", 0, false],
      ["document:structure", "Structure", 0, false],
      ["document:fields", "Fields · 4", 1, true],
      ["revision", en["workspace.rootRevision"], 0, false],
      ["query", en["workspace.rootQuery"], 0, false],
    ]);
    // The Query route is marked current in the Outline like any other.
    const onQuery = binding(navigate(openedState(overview, fieldsRoute), { root: "query" }));
    expect((documentModule.projectOutline?.(onQuery, labels, new Set()) ?? [])
      .filter((row) => row.current).map((row) => row.id)).toEqual(["query"]);
    const navigation = documentModule.projectNavigation?.(session, labels);
    expect(navigation?.children.map((child) => [child.id, child.children.map((grandchild) => grandchild.id)]))
      .toEqual([["document:structure", ["document:fields"]]]);
  });

  test("extends the breadcrumbs with the page's own crumbs, the last one addressing it", () => {
    const source: BreadcrumbItem[] = [{ key: "source", label: "csv-standard-v1.csv", tone: "file" }];
    const onSchema = documentModule.projectBreadcrumbs?.(binding(openedState(csvOverview, schemaRoute)), source, t) ?? [];
    expect(onSchema.map((item) => item.label)).toEqual(["csv-standard-v1.csv", "Schema"]);
    expect(onSchema[1]!.route && inspectionRouteKey(onSchema[1]!.route)).toBe("file/document/schema");
    const onLanding = documentModule.projectBreadcrumbs?.(binding(openedState()), source, t) ?? [];
    expect(onLanding).toEqual(source);
  });

  test("admits only its own document pages and leaves the Preview Tool without a scope", () => {
    expect(documentModule.routeLabel?.(documentFileRoute("csvFile", "sample", "overview"), t)).toBe("Sample");
    expect(documentModule.routeLabel?.(overviewFileRoute("csvFile"), t)).toBe(en["nav.overview"]);
    const projection = documentModule.projectRoute(documentFileRoute("csvFile", "schema", "overview"), capabilities);
    expect(projection.targetKind).toBe("csvFile");
    expect(() => documentModule.projectRoute({ kind: "csvFile", page: { page: "schema" } }, capabilities))
      .toThrow(FormatFrontendError);
    expect(() => documentModule.projectRoute(overviewFileRoute("parquetFile"), capabilities)).toThrow(FormatFrontendError);
    expect(documentModule.projectPreview?.(documentFileRoute("csvFile", "sample", "overview"), capabilities))
      .toEqual({ kind: "notApplicable", targetKind: "csvFile", action: "preview" });
  });

  test("projects one stable document view per unchanged Session and refuses another producer's overview", () => {
    const state = openedState(csvOverview, schemaRoute);
    const first = binding(state).data.document;
    const second = binding(state).data.document;
    expect(first).toBeDefined();
    expect(second).toBe(first);
    expect(first?.overview).toBe(state.sessions[SESSION_ID]?.overview as DocumentOverview);
    expect(() => documentModule.projectData?.({
      overview: { ...mockOverview, targetKind: "csvFile" } as never,
      parquet: undefined as never,
      quickLook: {},
      preview: null,
      pageDetail: null,
      query: null,
    })).toThrow("projects only its own document");
  });

  test("decodes an Open through its compiled contributions with the Host's Session handle", () => {
    const open = documentPlugin.contributions.open;
    expect(open.resultSchemaVersion).toBe(OPEN_DOCUMENT_SCHEMA);
    const decoded = open.decode({ sessionId: "session-handle-7", sourceAccess: { kind: "local" }, worker: producer }, recordedOpen);
    if (!decoded) throw new Error("Expected a decoded Document overview");
    expect(decoded.sessionId).toBe("session-handle-7");
    expect(decoded.openEvidence).toBe("document");
    expect(decoded.worker).toEqual(producer);
    expect(() => open.decode({ sessionId: "session-handle-7" }, undefined)).toThrow("needs its whole result");
    expect(documentPlugin.contributions.metadataPreview?.decode).toEqual({ page: decodeDocumentPage });
  });

  test("normalizes a route to an undeclared page back to the landing page", () => {
    expect(normalizeInspectionRoute(schemaRoute, csvOverview, null)).toBe(schemaRoute);
    const unknown: InspectionRoute = { root: "file", file: { kind: "csvFile", page: { page: "document", pageId: "missing" } } };
    expect(normalizeInspectionRoute(unknown, csvOverview, null)).toEqual(overviewRoute);
    const landing: InspectionRoute = { root: "file", file: { kind: "csvFile", page: { page: "document", pageId: "overview" } } };
    expect(normalizeInspectionRoute(landing, csvOverview, null)).toEqual(overviewRoute);
    const parquetPage: InspectionRoute = { root: "file", file: { kind: "csvFile", page: { page: "row-groups" } } };
    expect(normalizeInspectionRoute(parquetPage, csvOverview, null)).toEqual(overviewRoute);
  });
});

interface FakeRuntime {
  readonly runtime: ScopedSessionIORuntime;
  readonly published: DocumentEvidenceAction[];
  readonly projected: string[];
  readonly reads: [string, number, number][];
  session: unknown;
  file: unknown;
  leaseCurrent: boolean;
  projection: (operation: { functionId: string }) => Promise<unknown>;
}

function fakeRuntime(overview: DocumentOverview | null = csvOverview): FakeRuntime {
  const unused = (name: string) => () => {
    throw new Error(`The Document path does not use ${name}`);
  };
  const lease = (fake: FakeRuntime) => ({
    signal: new AbortController().signal,
    current: () => fake.leaseCurrent,
    release() {},
  });
  let sequence = 0;
  const fake: FakeRuntime = {
    published: [],
    projected: [],
    reads: [],
    session: null,
    file: EMPTY_FILE,
    leaseCurrent: true,
    projection: async () => recordedSchemaPage,
    runtime: undefined as never,
  };
  const runtime: ScopedSessionIORuntime = {
    readSession: unused("readSession"),
    readFileTab: unused("readFileTab"),
    publishParquet: unused("publishParquet"),
    readParquetRowGroups: unused("readParquetRowGroups"),
    readParquetColumnChunks: unused("readParquetColumnChunks"),
    readParquetPages: unused("readParquetPages"),
    readParquetPageDetail: unused("readParquetPageDetail"),
    formatFunctions: capabilities,
    metadataRequests: createMetadataRequestCoordinator(),
    nextMetadataRequestId: unused("nextMetadataRequestId"),
    nextDetailRequestId: unused("nextDetailRequestId"),
    acquireParquetSessionLease: (sessionId) => (sessionId === SESSION_ID ? lease(fake) : null),
    acquireParquetTabLease: (sessionId, tabId) => (sessionId === SESSION_ID && tabId === SESSION_ID ? lease(fake) : null),
    routeIsOpen: unused("routeIsOpen"),
    ensureQuickLook: unused("ensureQuickLook"),
    readOverview: (sessionId) => (sessionId === SESSION_ID ? overview : null),
    readPluginSession: () => fake.session,
    readPluginFile: (_sessionId, tabId) => (tabId === SESSION_ID ? fake.file : null),
    projectDocumentPage: async (_sessionId, operation) => {
      fake.projected.push(operation.functionId);
      return fake.projection(operation);
    },
    readDocumentRows: async (_sessionId, tabId, operation, offset, limit) => {
      fake.reads.push([`${tabId}:${operation.functionId}`, offset, limit]);
      return recordedRowsWindow();
    },
    publishDocument: (action) => {
      fake.published.push(action);
      if (action.type.startsWith("metadata/")) {
        fake.session = transitionDocumentPages(
          (fake.session ?? EMPTY_SESSION) as typeof EMPTY_SESSION, action as DocumentPageAction, false,
        );
      }
      return true;
    },
    nextDocumentRequestId: () => `document-${++sequence}`,
  };
  return Object.assign(fake, { runtime });
}

describe("the Document Session I/O", () => {
  test("projects a deferred page when its route opens, once, with zero reads of the source", async () => {
    const fake = fakeRuntime();
    const io = createDocumentSessionIO(fake.runtime);
    await io.ensureRouteData(SESSION_ID, sampleRoute);
    await io.ensureRouteData(SESSION_ID, overviewRoute);
    expect(fake.projected).toEqual([]);
    await io.ensureRouteData(SESSION_ID, schemaRoute);
    await io.ensureRouteData(SESSION_ID, schemaRoute);
    expect(fake.projected).toEqual(["csv.schema"]);
    expect(fake.reads).toEqual([]);
    expect(fake.published.map((action) => action.type)).toEqual([
      "metadata/document-page-started", "metadata/document-page-loaded",
    ]);
    const loaded = fake.published[1];
    if (loaded?.type !== "metadata/document-page-loaded") throw new Error("Expected the loaded page");
    expect(loaded.page.blocks[0]?.type).toBe("table");
  });

  test("records a failed projection, retries only on request, and publishes nothing once the Session is gone", async () => {
    const fake = fakeRuntime();
    fake.projection = async () => { throw new Error("The retained evidence was released"); };
    const io = createDocumentSessionIO(fake.runtime);
    await io.ensureRouteData(SESSION_ID, schemaRoute);
    expect(fake.published.at(-1)).toMatchObject({
      type: "metadata/document-page-failed", error: "The retained evidence was released",
    });
    await io.ensureRouteData(SESSION_ID, schemaRoute);
    expect(fake.projected).toEqual(["csv.schema"]);
    fake.projection = async () => recordedSchemaPage;
    await io.loadDocumentPage?.(SESSION_ID, "schema");
    expect(fake.projected).toEqual(["csv.schema", "csv.schema"]);
    expect(fake.published.at(-1)?.type).toBe("metadata/document-page-loaded");

    const gone = fakeRuntime();
    gone.leaseCurrent = false;
    await createDocumentSessionIO(gone.runtime).ensureRouteData(SESSION_ID, schemaRoute);
    expect(gone.published.map((action) => action.type)).toEqual(["metadata/document-page-started"]);
  });

  test("refuses a projection that answers another page", async () => {
    const fake = fakeRuntime();
    fake.projection = async () => ({ ...clone(recordedSchemaPage), page: { ...object(recordedSchemaPage.page), id: "sample" } });
    await createDocumentSessionIO(fake.runtime).ensureRouteData(SESSION_ID, schemaRoute);
    expect(fake.published.at(-1)).toMatchObject({ type: "metadata/document-page-failed" });
    const failed = fake.published.at(-1);
    if (failed?.type !== "metadata/document-page-failed") throw new Error("Expected a failed page");
    expect(failed.error).toContain("is not the requested schema");
  });

  test("reads a rows window only for a rows block of its own File Tab", async () => {
    const fake = fakeRuntime();
    const io = createDocumentSessionIO(fake.runtime);
    await io.loadDocumentRows?.(SESSION_ID, SESSION_ID, "sample", 0, 0);
    expect(fake.reads).toEqual([[`${SESSION_ID}:csv.preview`, 0, DOCUMENT_ROWS_PAGE_SIZE]]);
    expect(fake.published.map((action) => action.type)).toEqual([
      "file-evidence/document-rows-started", "file-evidence/document-rows-loaded",
    ]);
    expect(fake.published[0]).toMatchObject({ key: "sample/0", tabId: SESSION_ID, offset: 0, limit: DOCUMENT_ROWS_PAGE_SIZE });
    // Not a rows block, not a page, another Tab, a negative offset: no read.
    await io.loadDocumentRows?.(SESSION_ID, SESSION_ID, "overview", 0, 0);
    await io.loadDocumentRows?.(SESSION_ID, SESSION_ID, "missing", 0, 0);
    await io.loadDocumentRows?.(SESSION_ID, "another-tab", "sample", 0, 0);
    await io.loadDocumentRows?.(SESSION_ID, SESSION_ID, "sample", 0, -1);
    expect(fake.reads).toHaveLength(1);
  });

  test("continues a table through its own more operation", async () => {
    const more = { functionId: "csv.schema", request: { after: 3 } };
    const overview = syntheticOverview(documentJson([pageJson("home", [{
      type: "table", columns: [{ id: "n", label: "N", kind: "number" }], rows: [], total: 9, more,
    }])]));
    const fake = fakeRuntime(overview);
    fake.projection = async () => ({ schemaVersion: DOCUMENT_PAGE_SCHEMA, page: pageJson("home") });
    await createDocumentSessionIO(fake.runtime).loadDocumentPage?.(SESSION_ID, "home", 0);
    expect(fake.projected).toEqual(["csv.schema"]);
    expect(fake.published.map((action) => action.type)).toEqual([
      "metadata/document-page-started", "metadata/document-page-loaded",
    ]);
  });
});

describe("the Document evidence publisher", () => {
  test("admits only its own live producer Session and that Session's File Tabs", () => {
    let state = openedState();
    const dispatched: InspectorWorkspaceAction[] = [];
    const dispatch = (action: InspectorWorkspaceAction) => {
      const next = inspectorWorkspaceReducer(state, action);
      dispatched.push(action);
      if (next === state) return false;
      state = next;
      return true;
    };
    const publish = createDocumentEvidencePublisher({ sessionId: SESSION_ID, producer, readWorkspace: () => state, dispatch });
    const started: DocumentEvidenceAction = {
      type: "metadata/document-page-started", sessionId: SESSION_ID, pageId: "schema", requestId: "p1",
    };
    expect(publish({ ...started, sessionId: "another-session" })).toBe(false);
    expect(publish({ ...started, type: "metadata/row-groups-started" } as never)).toBe(false);
    expect(publish({
      type: "file-evidence/document-rows-started", sessionId: SESSION_ID, tabId: "another-tab",
      key: "sample/0", requestId: "r1", offset: 0, limit: DOCUMENT_ROWS_PAGE_SIZE,
    })).toBe(false);
    expect(dispatched).toEqual([]);
    const otherEpoch = createDocumentEvidencePublisher({
      sessionId: SESSION_ID, producer: { ...producer, epochReference: "entry-csv:2" }, readWorkspace: () => state, dispatch,
    });
    expect(otherEpoch(started)).toBe(false);
    expect(publish(started)).toBe(true);
    expect(dispatched).toEqual([started]);
  });
});

const workspaceActions: InspectorWorkspaceActions = {
  async openFormat() {},
  async openFile() {},
  async openGeneratedTarget() {},
  openGenerationTab() {},
  async pickWorkspaceRoot() {},
  async loadWorkspaceEntries() {},
  async activateWorkspaceEntry() {},
  async removeWorkspaceRoot() { return true; },
  async openMountedRoot() {},
  async cancelOpenAttempt() {},
  async retryFailedOpen() {},
  async reopenLostSession() {},
  activatePane() {},
  activateTab() {},
  async closeTab() {},
  moveTab() {},
  splitTab() {},
  movePaneGroup() {},
  splitPaneGroup() {},
  async openLatestRevision() {},
  dismissError() {},
  navigate() {},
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
  const live: FormatCapabilities = store.getSnapshot().capabilities;
  const panes = createWorkspacePaneBindingsProjector(() => documentActions, live)(state);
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

  test("opens on the landing page and navigates its pages through the generic path", async () => {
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
    expect(landing).toContain('class="source-heading is-csvFile"');
    expect(landing).toContain("comma (detected)");
    const outline = outlineOf(landing);
    expect(outline).toContain("Schema · 3");
    expect(outline).toContain("Sample rows · 2");
    // The fixed Preview Tool holds no scope on a document page: its rows
    // blocks are the document's preview, read on their own explicit action.
    const previewTool = section(landing, /data-workbench-tool-view="preview"[\s\S]*?<\/article>/);
    expect(previewTool).toContain(en["preview.toolEmptyTitle"]);
    expect(previewTool).not.toContain('data-data-action="preview"');

    const project = spyOn(inspectorApi, "projectDocumentPage").mockImplementation(async (sessionId, operation) => {
      expect(sessionId).toBe(SESSION_ID);
      expect(operation).toEqual({ functionId: "csv.schema", request: {} });
      return recordedSchemaPage;
    });
    const read = spyOn(inspectorApi, "readDocumentRows").mockImplementation(async (sessionId, operation, offset, limit) => {
      expect([sessionId, operation.functionId, offset, limit]).toEqual([SESSION_ID, "csv.preview", 0, DOCUMENT_ROWS_PAGE_SIZE]);
      return recordedRowsWindow();
    });
    try {
      state = navigate(state, schemaRoute);
      await io.ensureRouteData(SESSION_ID, schemaRoute);
      expect(project).toHaveBeenCalledTimes(1);
      expect(read).not.toHaveBeenCalled();
      const schema = renderWorkbench(state, store);
      expect(schema).toContain("Inferred type");
      expect(schema).toContain("Int64");
      expect(breadcrumbsOf(schema)).toContain("Schema");

      state = navigate(state, sampleRoute);
      await io.ensureRouteData(SESSION_ID, sampleRoute);
      expect(read).not.toHaveBeenCalled();
      const before = renderWorkbench(state, store);
      expect(before).toContain(en["document.rowsRead"]);
      expect(before).not.toContain(">Ada<");

      await io.loadDocumentRows(SESSION_ID, SESSION_ID, "sample", 0, 0);
      expect(read).toHaveBeenCalledTimes(1);
      const tab = state.tabs[SESSION_ID];
      if (tab?.kind !== "file") throw new Error("Expected the Document File Tab");
      expect(tab.pluginFileState?.providerId).toBe(producer.workerGroupId);
      const after = renderWorkbench(state, store);
      expect(after).toContain("Ada");
      expect(after).toContain("first line");

      // Returning to the projected page reads nothing again.
      state = navigate(state, schemaRoute);
      await io.ensureRouteData(SESSION_ID, schemaRoute);
      expect(project).toHaveBeenCalledTimes(1);
      expect(renderWorkbench(state, store)).toContain("Inferred type");
    } finally {
      project.mockRestore();
      read.mockRestore();
    }
  });
});
