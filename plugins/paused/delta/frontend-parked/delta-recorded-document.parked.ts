import { expect, test } from "bun:test";
import { readFileSync, statSync } from "node:fs";
import { decodeQueryRunPayload } from "../src/api/tabularPayload";
import { validateWire } from "../src/api/wire";
import { decodeDocumentPage, decodeOutlineListing } from "../src/formats/frontend/documentModel";
import { documentQueryTableLabels } from "../src/queryCatalog";
import { validateDocumentPageResultV1 } from "../src/generated/wire/validators";
import type { DocumentOperationRef, DocumentPage, DocumentPageDescriptor, DocumentValue } from "../src/types";
import { recordedDocument, recordedOverview, recordedRows } from "./documentFixtures";

const recording = recordedDocument("delta");
const overview = recordedOverview(recording, "deltaTable");
const root = new URL("../test-data/delta-ordinary-v1/", import.meta.url);
const logs = [0, 1, 2].map((version) => `_delta_log/${String(version).padStart(20, "0")}.json`);
// The active Adds in the order the replay lists them, by path.
const active = ["region=east/part-00002.parquet", "region=west/part-00001.parquet"] as const;
const encoder = new TextEncoder();

function projected(operation: DocumentOperationRef): DocumentPage {
  const raw = recording.projection(operation);
  const result = validateWire(raw, validateDocumentPageResultV1, "Recorded Delta page");
  return decodeDocumentPage(raw, result.page.id, overview.document);
}
function listed(id: string): DocumentPage {
  const entry = overview.document.pages.find((entry) => entry.id === id);
  if (!entry?.load) throw new Error(`The real Delta Document defers ${id}`);
  return projected(entry.load);
}
function target(value: DocumentValue | undefined): DocumentPageDescriptor {
  if (value?.kind !== "link" || value.target.kind !== "deferredPage") {
    throw new Error("The recorded Delta value links to a retained page");
  }
  return value.target.page;
}
function table(page: DocumentPage) {
  const block = page.blocks.find((block) => block.type === "table");
  if (block?.type !== "table") throw new Error(`The real Delta page ${page.id} has its table`);
  return block;
}
/** A page's one picture (ADR-0177): its bars or series. */
function picture(page: DocumentPage) {
  const pictures = page.blocks.filter((block) => block.type === "keyValues"
    && (block.layout === "bars" || block.layout === "series"));
  expect(pictures).toHaveLength(1);
  const [drawn] = pictures;
  if (drawn?.type !== "keyValues") throw new Error(`The real Delta page ${page.id} draws its picture`);
  return drawn;
}
function fact(page: DocumentPage, label: string): DocumentValue {
  for (const block of page.blocks) {
    if (block.type !== "keyValues") continue;
    const row = block.rows.find((row) => row.label === label);
    if (row) return row.value;
  }
  throw new Error(`The real Delta page states ${label}`);
}
/** Follows a raw window's next-window action to the end of its text. */
function rawText(first: DocumentOperationRef): string {
  let current = first;
  let text = "";
  for (;;) {
    const page = projected(current);
    const code = page.blocks.find((block) => block.type === "code");
    if (code?.type !== "code") throw new Error("The retained window draws its text");
    expect(fact(page, "Byte offset")).toEqual({ kind: "bytes", value: encoder.encode(text).length });
    text += code.text;
    const next = (page.actions ?? []).filter((value) => value.kind === "link").map(target)
      .find((entry) => Number(entry.load.request.offset ?? 0) > Number(current.request.offset ?? 0));
    if (!next) return text;
    current = next.load;
  }
}

test("real Delta Open records rows, Query and its retained and held-footer reads", () => {
  expect(recording.index.source).toBe("test-data/delta-ordinary-v1");
  expect(recording.index.classes["delta.physical"]).toBe("liveRead");
  expect(recording.index.classes["delta.preview"]).toBe("liveRead");
  expect(recording.index.rows.map((read) => [read.functionId, read.request])).toEqual([["delta.preview", {}]]);
  expect(recording.index.query?.sql).toContain("GROUP BY region");
  expect(overview.queryColumns).toEqual(["id", "label", "region"]);
  // A row-admitted Query also registers the retained log as SQL tables
  // (ADR-0234), and completion offers them beside `data`.
  expect(documentQueryTableLabels(overview)).toEqual(["data", "files", "tombstones", "history"]);
  expect(overview.queryTables?.find((table) => table.name === "history")?.columns).toEqual([
    "version", "commit_timestamp", "operation", "add_actions", "remove_actions",
    "metadata_actions", "protocol_actions", "cdc_actions",
  ]);
  expect(overview.document.outline.map((entry) => entry.id)).toEqual([
    "overview", "schema", "history", "files", "metadata", "tombstones", "transactions", "domains", "actions", "cdf",
  ]);
  for (const id of overview.document.outline.map((entry) => entry.id).filter((id) => id !== "overview")) {
    expect(listed(id).id).toBe(id);
  }
  const files = overview.document.outline.find((entry) => entry.id === "files");
  if (!files?.more) throw new Error("Files are listed lazily");
  expect(decodeOutlineListing(recording.projection(files.more)).nodes.map((node) => node.id)).toEqual(["file-0", "file-1"]);
});

test("the Delta landing page states the table in the page grammar", () => {
  const landing = overview.document.pages[0]!;
  expect(landing.kind).toBe("Delta Lake table");
  expect(landing.breadcrumbs).toEqual([]);
  expect((landing.actions ?? []).map((action) => action.kind === "link" ? action.label : ""))
    .toEqual(["Preview data", "Parquet footer"]);
  const figures = landing.blocks.find((block) => block.type === "keyValues" && block.layout === "metrics");
  if (figures?.type !== "keyValues") throw new Error("The landing page opens with its figures");
  expect(figures.rows.map((row) => [row.label, row.value.kind === "link" ? row.value.label : row.value])).toEqual([
    ["Version", "2"],
    ["Data files", "2"],
    ["Declared data bytes", {
      kind: "bytes",
      value: active.reduce((sum, path) => sum + statSync(new URL(path, root)).size, 0),
    }],
    ["Schema fields", "3"],
  ]);
  for (const row of figures.rows) expect(row.detail?.trim().length ?? 0).toBeGreaterThan(0);
  expect(figures.rows[1]?.detail).toBe("1 tombstoned");
  // The picture follows the figures: each active file's declared bytes,
  // opening its file (ADR-0177).
  const sizes = picture(landing);
  expect(landing.blocks.indexOf(sizes)).toBe(landing.blocks.indexOf(figures) + 1);
  expect(sizes.layout).toBe("bars");
  expect(sizes.rows.map((row) => [row.label, row.value])).toEqual(active.map((path, ordinal) => [
    `File #${ordinal}`, { kind: "bytes", value: statSync(new URL(path, root)).size },
  ]));
  for (const row of sizes.rows) expect(row.link?.kind).toBe("deferredPage");
  // The Open's caveats are one block in the Properties Tool, the Open
  // Attempt's, as Parquet states its own (D19); the source names the
  // Document (D20).
  expect(landing.blocks.filter((block) => block.type === "warnings")).toEqual([
    { type: "warnings", items: overview.warnings, scope: "Open Attempt", tool: "properties" },
  ]);
  expect(overview.warnings).toEqual(["Frozen at Version 2; later commits need a new Open."]);
  expect(overview.document.title).toBe(overview.sourceName);
  expect(overview.sourceName).toBe("delta-ordinary-v1");
  expect(landing.blocks.filter((block) => block.type === "rows")).toHaveLength(1);
});

test("a held data file reads like a Parquet footer, down to one Column Chunk", () => {
  // The landing page's footer action opens the first held Add's data file
  // page (ADR-0233): figures, the bytes per column, and its declarations.
  const landing = overview.document.pages[0]!;
  const footer = target((landing.actions ?? []).find((action) => action.kind === "link"
    && action.label === "Parquet footer"));
  const file = projected(footer.load);
  expect(file.kind).toBe("Data file");
  expect(file.title).toBe(active[0].slice(active[0].lastIndexOf("/") + 1));
  expect(file.breadcrumbs.map((crumb) => crumb.label)).toEqual([file.title]);
  const figures = file.blocks[0];
  if (figures?.type !== "keyValues" || figures.layout !== "metrics") throw new Error("Figures lead the data file");
  expect(figures.rows.map((row) => row.label)).toEqual(["Rows", "Row Groups", "Leaf columns", "Compressed"]);
  expect(picture(file).title).toBe("Compressed per column");
  expect(file.blocks.find((block) => block.type === "keyValues" && block.title === "Footer")?.tool)
    .toBe("properties");
  expect(fact(file, "Data bytes read")).toEqual({ kind: "bytes", value: 0 });

  // Row Groups → Row Group → Column Chunk, each with the trail above it.
  const groups = projected(target(fact(file, "Row Groups")).load);
  expect(groups.kind).toBe("Row groups");
  const listing = table(groups);
  expect(listing.columns[0]?.level).toBe("rowGroup");
  const group = projected(target(listing.rows[0]?.[0]).load);
  expect(group.breadcrumbs.map((crumb) => crumb.label)).toEqual([file.title, "Row Groups", "Row Group #0"]);
  expect(picture(group).title).toBe("Compressed per Column Chunk");
  const chunks = table(group);
  expect(chunks.columns[0]?.level).toBe("columnChunk");
  const chunk = projected(target(chunks.rows[0]?.[0]).load);
  expect(chunk.kind).toBe("Column chunk");
  expect(chunk.breadcrumbs.map((crumb) => crumb.label)).toEqual([
    file.title, "Row Groups", "Row Group #0", chunk.title,
  ]);
  expect(fact(chunk, "Statistics")).toEqual({ kind: "absent", reason: "Statistics are not captured" });
  // The codec and each encoding draw Parquet's storage marks.
  const codec = fact(chunk, "Codec");
  expect(codec.kind === "text" ? codec.mark : undefined).toMatch(/^storage\.compression-codec\./);
  const encodings = fact(chunk, "Encodings");
  if (encodings.kind !== "list") throw new Error("The Column Chunk lists its encodings");
  for (const item of encodings.items) {
    expect(item.kind === "text" ? item.mark : undefined).toMatch(/^storage\.value-encoding\./);
  }
});

test("recorded history and its raw windows reconstruct every tracked JSON commit", () => {
  const history = listed("history");
  // History opens with its picture: the actions each commit declares, one
  // per non-blank line of its JSON.
  const actions = picture(history);
  expect(actions.layout).toBe("series");
  expect(actions.rows.map((row) => [row.label, row.value])).toEqual(logs.map((log, version) => [
    `Version ${version}`,
    { kind: "number", value: readFileSync(new URL(log, root), "utf8").split("\n").filter((line) => line.trim()).length },
  ]));
  const commits = table(history);
  expect(commits.rows.map((row) => row[1])).toEqual([0, 1, 2].map((value) => ({ kind: "number", value })));
  commits.rows.forEach((row, version) => {
    const window = target(row[0]);
    expect(window.kind).toBe("Captured source");
    expect(window.breadcrumbs.map((crumb) => crumb.label)).toEqual(["History", window.title]);
    expect(rawText(window.load)).toBe(readFileSync(new URL(logs[version]!, root), "utf8"));
  });
});

test("recorded data files trail under Files, and the replaced file is a tombstone", () => {
  const files = table(listed("files"));
  expect(files.rows.map((row) => row[1])).toEqual(active.map((value) => ({ kind: "text", value })));
  expect(files.rows.map((row) => row[3])).toEqual(active.map((path) => ({
    kind: "bytes", value: statSync(new URL(path, root)).size,
  })));
  const file = projected(target(files.rows[0]?.[0]).load);
  expect(file.kind).toBe("Data file");
  // A data file is titled by its name, in its trail too (D22).
  const name = active[0].slice(active[0].lastIndexOf("/") + 1);
  expect(file.title).toBe(name);
  expect(file.breadcrumbs.map((crumb) => crumb.label)).toEqual(["Files", name]);
  const tombstones = table(listed("tombstones"));
  expect(tombstones.rows).toHaveLength(1);
});

test("the recorded Delta schema types each field with its Data Type family", () => {
  const schema = listed("schema");
  const tree = schema.blocks.find((block) => block.type === "treeTable");
  if (tree?.type !== "treeTable") throw new Error("Delta declares its schema as a tree");
  // The schema starts at its top-level fields: the leaf's synthetic root
  // struct is neither listed nor counted (D27).
  expect(tree.rows.map((row) => row.cells[2])).toEqual([
    { kind: "type", value: "long", family: "number", layer: "logical" },
    { kind: "type", value: "string", family: "text", layer: "logical" },
    { kind: "type", value: "string", family: "text", layer: "logical" },
  ]);
  expect(tree.rows.every((row) => row.depth === 1 && row.parentId === undefined)).toBe(true);
  expect(tree.total).toBe(3);
  // The Outline counts the same fields, and the Query columns are the
  // table's top-level fields.
  expect(overview.document.outline.find((node) => node.pageId === "schema")?.count).toBe(3);
  expect(overview.queryColumns).toEqual(["id", "label", "region"]);
});

test("real Delta Preview and shared Query read the two active files' forty rows", () => {
  const window = recordedRows(recording, { functionId: "delta.preview", request: {} });
  expect(window.table.numRows).toBe(40);
  expect(window.table.schema.fields.map((field) => field.name)).toEqual(["id", "label", "region"]);
  for (const metrics of ["collect", "off"] as const) {
    const run = decodeQueryRunPayload(recording.queryFrame(metrics), null);
    const result = run.table;
    if (!result) throw new Error("The Query retained its rows");
    expect(Array.from({ length: result.numRows }, (_, row) => {
      const values = result.get(row)?.toJSON();
      return [values?.region, Number(values?.rows), Number(values?.ids)];
    })).toEqual([["east", 20, 990], ["west", 20, 590]]);
  }
});

test("a held file opens its footer from the Files listing and its own page, and the footer leads back", () => {
  // Every held file's row links its footer, as its own page does first;
  // the footer's data file page leads back to that page (D21).
  const files = listed("files");
  const listing = table(files);
  expect(listing.columns[listing.columns.length - 1]?.label).toBe("Footer");
  for (const [ordinal, row] of listing.rows.slice(0, 2).entries()) {
    const footer = target(row[row.length - 1]);
    expect(footer.load).toEqual({ functionId: "delta.physical", request: expect.objectContaining({ activeFile: ordinal }) });
    const own = projected(target(row[0]).load);
    expect(own.id).toBe(`file-${ordinal}`);
    expect(target(own.actions?.[0]).load).toEqual(footer.load);
    const data = projected(footer.load);
    const back = (data.actions ?? [])[0];
    expect(back?.kind === "link" ? back.label : "").toBe("Declared Add");
    const declared = target(back);
    expect([declared.id, declared.load]).toEqual([own.id, { functionId: "delta.files", request: { file: ordinal } }]);
  }
});
