import { expect, test } from "bun:test";
import { decodeQueryRunPayload } from "../src/api/tabularPayload";
import { decodeDocumentPage, decodeOutlineListing } from "../src/formats/frontend/documentModel";
import type { DocumentPage } from "../src/types";
import { recordedDocument, recordedOverview, recordedRows } from "./documentFixtures";

const recording = recordedDocument("paimon");
const overview = recordedOverview(recording, "paimonTable");
const preview = { functionId: "paimon.preview", request: {} } as const;

function listed(id: string): DocumentPage {
  const entry = overview.document.pages.find((entry) => entry.id === id);
  if (!entry?.load) throw new Error(`The real Paimon Document defers ${id}`);
  return decodeDocumentPage(recording.projection(entry.load), id, overview.document);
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
  expect(recording.index.classes).toEqual({ "paimon.page": "retainedProjection", "paimon.preview": "liveRead" });
  expect(recording.index.rows.map((read) => [read.functionId, read.request])).toEqual([["paimon.preview", {}]]);
  expect(overview.queryColumns).toEqual(["id", "value"]);
  expect(overview.queryTables ?? []).toEqual([]);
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
  expect(landing.blocks.some((block) => block.type === "warnings")).toBe(false);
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
  expect(schema.breadcrumbs.map((crumb) => crumb.label)).toEqual(["Schemas", "Schemas · member #2"]);
  const fields = schema.blocks.find((block) => block.type === "table" && block.title === "Field declarations");
  if (fields?.type !== "table") throw new Error("A schema lists its field declarations");
  expect(fields.columns.map((column) => column.kind)).toEqual(["link", "number", "text", "type"]);
  expect(fields.rows.map((row) => row[3])).toEqual([
    { kind: "type", value: "INT NOT NULL", family: "number", layer: "logical" },
    { kind: "type", value: "STRING", family: "text", layer: "logical" },
  ]);
});
