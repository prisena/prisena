import { expect, test } from "bun:test";
import { decodeQueryRunPayload } from "../src/api/tabularPayload";
import { validateWire } from "../src/api/wire";
import { decodeDocumentPage, decodeOutlineListing } from "../src/formats/frontend/documentModel";
import { documentQueryTableLabels } from "../src/queryCatalog";
import { validateDocumentPageResultV1 } from "../src/generated/wire/validators";
import type { DocumentOperationRef, DocumentPage, DocumentPageDescriptor, DocumentValue } from "../src/types";
import { recordedDocument, recordedOverview, recordedRows } from "./documentFixtures";

const recording = recordedDocument("paimon");
const overview = recordedOverview(recording, "paimonTable");
const preview = { functionId: "paimon.preview", request: {} } as const;

function listed(id: string): DocumentPage {
  const entry = overview.document.pages.find((entry) => entry.id === id);
  if (!entry?.load) throw new Error(`The real Paimon Document defers ${id}`);
  return decodeDocumentPage(recording.projection(entry.load), id, overview.document);
}

function projected(operation: DocumentOperationRef): DocumentPage {
  const raw = recording.projection(operation);
  const result = validateWire(raw, validateDocumentPageResultV1, "Recorded Paimon page");
  return decodeDocumentPage(raw, result.page.id, overview.document);
}

function target(value: DocumentValue | undefined): DocumentPageDescriptor {
  if (value?.kind !== "link" || value.target.kind !== "deferredPage") {
    throw new Error("The recorded Paimon value links to a deferred page");
  }
  return value.target.page;
}

function table(page: DocumentPage) {
  const block = page.blocks.find((block) => block.type === "table");
  if (block?.type !== "table") throw new Error(`The real Paimon page ${page.id} has its table`);
  return block;
}

function fact(page: DocumentPage, label: string): DocumentValue {
  for (const block of page.blocks) {
    if (block.type !== "keyValues") continue;
    const row = block.rows.find((row) => row.label === label);
    if (row) return row.value;
  }
  throw new Error(`The real Paimon page states ${label}`);
}

/** A page's one picture (ADR-0177): its bars or series. */
function picture(page: DocumentPage) {
  const pictures = page.blocks.filter((block) => block.type === "keyValues"
    && (block.layout === "bars" || block.layout === "series"));
  expect(pictures).toHaveLength(1);
  const [drawn] = pictures;
  if (drawn?.type !== "keyValues") throw new Error(`The real Paimon page ${page.id} draws its picture`);
  return drawn;
}

test("real Paimon append Open defers every section to one retained projection", () => {
  expect(recording.index.source).toBe("test-data/paimon-standard-v1/append");
  expect(recording.index.classes).toEqual({
    "paimon.page": "retainedProjection", "paimon.physical": "liveRead", "paimon.preview": "liveRead",
  });
  expect(recording.index.rows.map((read) => [read.functionId, read.request])).toEqual([
    ["paimon.preview", {}], ["paimon.preview", { entry: 1 }], ["paimon.preview", { entry: 0 }],
  ]);
  expect(overview.queryColumns).toEqual(["id", "value"]);
  // A row-admitted Query also registers the retained recipe as SQL tables
  // (ADR-0234), and completion offers them beside `data`.
  expect(documentQueryTableLabels(overview)).toEqual(["data", "snapshots", "schemas", "manifests", "files"]);
  expect(overview.queryTables?.find((table) => table.name === "files")?.columns).toEqual([
    "entry", "kind", "file_name", "bucket", "level", "schema_id", "declared_records", "declared_bytes",
    "min_sequence", "max_sequence", "creation_time", "declared_delete_records",
  ]);
  expect(overview.document.outline.map((node) => node.pageId ?? node.deferredPage?.id)).toEqual([
    "overview", "paimon-schema", "paimon-snapshot", "paimon-manifests", "paimon-files", "paimon-index", "paimon-raw",
  ]);
  for (const node of overview.document.outline.slice(1)) {
    const id = node.deferredPage?.id;
    if (!id) throw new Error("Every Paimon section is a deferred page");
    expect(listed(id).id).toBe(id);
    if (node.more) expect(decodeOutlineListing(recording.projection(node.more)).nodes.length).toBeGreaterThan(0);
  }
  const rows = overview.document.pages[0]!.blocks.filter((block) => block.type === "rows");
  expect(rows).toHaveLength(1);
  expect(rows[0]?.type === "rows" ? rows[0].operation : undefined).toEqual(preview);
});

test("real Paimon Preview and shared Query read the append table's four rows", () => {
  const window = recordedRows(recording, preview);
  expect(window.table.numRows).toBe(4);
  expect(window.table.schema.fields.map((field) => field.name)).toEqual(["id", "value"]);
  for (const metrics of ["collect", "off"] as const) {
    const run = decodeQueryRunPayload(recording.queryFrame(metrics), null);
    expect(run.header.coverage.totalRows).toBe(4);
    const table = run.table;
    if (!table) throw new Error("The Query retained its rows");
    const values = Array.from({ length: table.numRows }, (_, row) => table.get(row)?.toJSON())
      .map((row) => [row?.id, row?.value]);
    expect(values).toEqual([[1, "a"], [2, "b"], [2, "b"], [3, "c"]]);
  }
});

test("an append table's rows name their data files, and each file's page reads its own", () => {
  // Every row of the whole table names its data file, whose page the
  // annotation's targets open (S6e).
  const whole = recordedRows(recording, preview);
  expect(whole.scope).toEqual([]);
  const [named] = whole.annotations;
  expect([named?.id, named?.label]).toEqual(["dataFile", "Data file"]);
  expect(named?.values).toHaveLength(4);
  const json = (value: unknown) => JSON.stringify(value, (_, inner: unknown) => (typeof inner === "bigint" ? inner.toString() : inner));
  const rows = Array.from({ length: whole.table.numRows }, (_, row) => json(whole.table.get(row)?.toJSON()));
  const targets = named?.targets ?? [];
  expect(targets.map((entry) => entry.value).sort()).toEqual([0, 1]);
  for (const entry of targets) {
    // The file's page holds its own rows and offers them from its subject bar.
    const page = projected(entry.page.load);
    expect(page.kind).toBe("Data file");
    const read = { functionId: "paimon.preview", request: { entry: entry.value } };
    const block = page.blocks.find((candidate) => candidate.type === "rows");
    if (block?.type !== "rows") throw new Error("A data file's page holds its own rows");
    expect(block.title).toBe("Rows of this data file");
    expect(block.operation).toEqual(read);
    // Its rows are the whole table's rows that name it, in their order; the
    // scope is the file, and every row names it.
    const own = recordedRows(recording, read);
    const expected = rows.filter((_, row) => named?.values[row] === entry.value);
    expect(Array.from({ length: own.table.numRows }, (_, row) => json(own.table.get(row)?.toJSON())))
      .toEqual(expected);
    expect(own.scope.map((crumb) => [crumb.label.endsWith(".parquet"), crumb.icon])).toEqual([[true, "tableDataFile"]]);
    expect(own.annotations[0]?.values).toEqual(expected.map(() => entry.value));
  }
});

test("the Paimon landing page states the table in the page grammar", () => {
  const landing = overview.document.pages[0]!;
  expect(landing.kind).toBe("Paimon table");
  expect(landing.breadcrumbs).toEqual([]);
  expect((landing.actions ?? []).map((action) => action.kind === "link" ? [action.label, action.target.kind] : []))
    .toEqual([["Preview data", "rows"]]);
  const figures = landing.blocks.find((block) => block.type === "keyValues" && block.layout === "metrics");
  if (figures?.type !== "keyValues") throw new Error("The landing page opens with its figures");
  expect(figures.rows.map((row) => row.label)).toEqual(["Snapshot", "Data files", "Declared data bytes", "Schema fields"]);
  for (const row of figures.rows) expect(row.detail?.trim().length ?? 0).toBeGreaterThan(0);
  expect(figures.rows.filter((row) => row.value.kind === "link").map((row) => row.label))
    .toEqual(["Snapshot", "Data files", "Schema fields"]);
  expect(figures.rows[2]?.value.kind).toBe("bytes");
  // The Open's caveats are one block in the Properties Tool, the Open
  // Attempt's, as Parquet states its own (D19); the source names the
  // Document (D20).
  expect(landing.blocks.filter((block) => block.type === "warnings")).toEqual([
    { type: "warnings", items: overview.warnings, scope: "Open Attempt", tool: "properties" },
  ]);
  expect(overview.warnings).toEqual(["Frozen at Snapshot 2; later commits need a new Open."]);
  expect(overview.document.title).toBe(overview.sourceName);
  expect(overview.sourceName).toBe("paimon-standard-v1-append");
  // The picture follows the figures: the active data files at each LSM level.
  const levels = picture(landing);
  expect(landing.blocks.indexOf(levels)).toBe(landing.blocks.indexOf(figures) + 1);
  expect(levels.layout).toBe("bars");
  const files = figures.rows[1]?.value;
  if (files?.kind !== "link") throw new Error("Data files is a linked figure");
  expect(levels.rows.reduce((sum, row) => sum + (row.value.kind === "number" ? row.value.value : 0), 0))
    .toBe(Number(files.label));
  for (const row of levels.rows) expect(row.label).toMatch(/^Level -?\d+$/);
});

test("the recorded Paimon Manifests page draws each manifest's declared records", () => {
  const manifests = listed("paimon-manifests");
  const drawn = picture(manifests);
  expect(drawn.layout).toBe("bars");
  const declarations = manifests.blocks.find((block) => block.type === "table");
  if (declarations?.type !== "table") throw new Error("Manifests lists its declarations");
  expect(drawn.rows).toHaveLength(declarations.total ?? declarations.rows.length);
  declarations.rows.forEach((row, ordinal) => {
    const adds = row[5], deletes = row[6];
    if (adds?.kind !== "number" || deletes?.kind !== "number") throw new Error("Declared counts are numbers");
    expect(drawn.rows[ordinal]?.label).toBe(`Manifest #${ordinal}`);
    expect(drawn.rows[ordinal]?.value).toEqual({ kind: "number", value: adds.value + deletes.value });
    expect(drawn.rows[ordinal]?.link?.kind).toBe("deferredPage");
  });
});

test("a recorded Paimon schema types its fields and trails its pages", () => {
  const member = { functionId: "paimon.page", request: { section: "schema", offset: 0, member: 2, rawOffset: 0, outline: false } };
  const schema = decodeDocumentPage(recording.projection(member), "paimon-schema-member-2", overview.document);
  expect(schema.kind).toBe("Schema");
  // A schema is titled by its id, in its trail too (D22).
  expect(schema.title).toBe("Schema 0");
  expect(schema.breadcrumbs.map((crumb) => crumb.label)).toEqual(["Schemas", "Schema 0"]);
  const fields = schema.blocks.find((block) => block.type === "table" && block.title === "Field declarations");
  if (fields?.type !== "table") throw new Error("A schema lists its field declarations");
  expect(fields.columns.map((column) => column.kind)).toEqual(["link", "number", "text", "type"]);
  expect(fields.rows.map((row) => row[3])).toEqual([
    { kind: "type", value: "INT NOT NULL", family: "number", layer: "logical" },
    { kind: "type", value: "STRING", family: "text", layer: "logical" },
  ]);
});

test("a held Paimon data file reads like a Parquet footer, down to one Column Chunk", () => {
  // An active data file's declaration page links its Parquet footer
  // (ADR-0233): figures, the bytes per column, then its declarations.
  const files = table(listed("paimon-files"));
  const declaration = projected(target(files.rows[0]?.[0]).load);
  expect(declaration.kind).toBe("Data file");
  expect((declaration.actions ?? []).map((action) => action.kind === "link" ? action.label : ""))
    .toEqual(["Preview data", "Captured original manifest OCF", "Parquet footer"]);
  const footer = target((declaration.actions ?? []).find((action) => action.kind === "link"
    && action.label === "Parquet footer"));
  const file = projected(footer.load);
  expect(file.kind).toBe("Data file");
  expect(files.rows[0]?.[2]).toEqual({ kind: "text", value: file.title });
  expect(file.breadcrumbs.map((crumb) => crumb.label)).toEqual([file.title]);
  const figures = file.blocks[0];
  if (figures?.type !== "keyValues" || figures.layout !== "metrics") throw new Error("Figures lead the data file");
  expect(figures.rows.map((row) => row.label)).toEqual(["Rows", "Row Groups", "Leaf columns", "Compressed"]);
  // The footer's rows are the physical records the manifest declares.
  expect(fact(file, "Rows")).toEqual(fact(declaration, "Raw physical-record declaration"));
  expect(picture(file).title).toBe("Compressed per column");
  expect(fact(file, "Data bytes read")).toEqual({ kind: "bytes", value: 0 });

  // Row Groups → Row Group → Column Chunk, each with the trail above it.
  const groups = projected(target(fact(file, "Row Groups")).load);
  expect(groups.kind).toBe("Row groups");
  const listing = table(groups);
  expect(listing.columns[0]?.level).toBe("rowGroup");
  const group = projected(target(listing.rows[0]?.[0]).load);
  expect(group.breadcrumbs.map((crumb) => crumb.label)).toEqual([file.title, "Row Groups", "Row Group #0"]);
  const chunks = table(group);
  expect(chunks.columns[0]?.level).toBe("columnChunk");
  const chunk = projected(target(chunks.rows[0]?.[0]).load);
  expect(chunk.kind).toBe("Column chunk");
  expect(chunk.breadcrumbs.map((crumb) => crumb.label)).toEqual([
    file.title, "Row Groups", "Row Group #0", chunk.title,
  ]);
  expect(fact(chunk, "Statistics")).toEqual({ kind: "absent", reason: "Statistics are not captured" });
});

test("a held file opens its footer from the Data files listing, and the footer leads back to its rows and entry", () => {
  const files = projected({ functionId: "paimon.page", request: { section: "files", offset: 0, rawOffset: 0, outline: false } });
  const listing = table(files);
  expect(listing.columns[listing.columns.length - 1]?.label).toBe("Footer");
  for (const row of listing.rows) {
    const entry = target(row[0]);
    const footer = target(row[row.length - 1]);
    const own = projected(entry.load);
    // The listing's footer is the very read the file's page offers.
    expect((own.actions ?? []).some((action) => action.kind === "link" && action.target.kind === "deferredPage"
      && action.target.page.id === footer.id)).toBe(true);
    // The footer's data file page offers the file's rows, then its entry.
    const data = projected(footer.load);
    expect((data.actions ?? []).map((action) => action.kind === "link" ? action.label : "")).toEqual(["Preview data", "Manifest entry"]);
    const [rows, back] = data.actions ?? [];
    expect(rows?.kind === "link" && rows.target.kind === "rows" ? rows.target.operation : null)
      .toEqual({ functionId: "paimon.preview", request: { entry: entry.load.request.item } });
    expect(target(back).id).toBe(own.id);
  }
});

test("recorded Paimon pages are titled by their subject, and cards draw their level", () => {
  // A data file's page is titled by its file's name, as the listing's link,
  // its trail and the Preview's row annotation name it (D22).
  const files = projected({ functionId: "paimon.page", request: { section: "files", offset: 0, rawOffset: 0, outline: false } });
  for (const row of table(files).rows) {
    const descriptor = target(row[0]);
    const page = projected(descriptor.load);
    expect(page.title).toMatch(/^data-.*\.parquet$/);
    expect(descriptor.title).toBe(page.title);
    expect(page.breadcrumbs.map((crumb) => crumb.label)).toEqual(["Data files", page.title]);
    // No projected card keeps the placeholder mark.
    for (const block of page.blocks) {
      if (block.type === "keyValues" || block.type === "table") expect(block.icon).not.toBe("folder");
    }
  }
});
