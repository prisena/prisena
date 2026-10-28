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
