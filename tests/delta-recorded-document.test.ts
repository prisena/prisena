import { expect, test } from "bun:test";
import { readFileSync, statSync } from "node:fs";
import { decodeDocumentPage } from "../src/formats/frontend/documentModel";
import type { DocumentOperationRef, DocumentPage, DocumentPageDescriptor, DocumentValue } from "../src/types";
import { recordedDocument, recordedOverview } from "./documentFixtures";

const recording = recordedDocument("delta");
const overview = recordedOverview(recording, "deltaTable");
const root = new URL("../test-data/delta-json-v1/", import.meta.url);

function page(operation: DocumentOperationRef, id: string): DocumentPage {
  return decodeDocumentPage(recording.projection(operation), id, overview.document);
}
function listed(id: string): DocumentPage {
  const entry = overview.document.pages.find((entry) => entry.id === id);
  if (!entry?.load) throw new Error(`The real Delta Document defers ${id}`);
  return page(entry.load, id);
}
function target(value: DocumentValue | undefined): DocumentPageDescriptor {
  if (value?.kind !== "link" || value.target.kind !== "deferredPage") {
    throw new Error("The recorded Delta value links to a retained page");
  }
  return value.target.page;
}
function rawText(first: DocumentPageDescriptor): string {
  let current = first;
  let text = "";
  const visited = new Set<string>();
  while (true) {
    expect(visited.has(current.id)).toBe(false);
    visited.add(current.id);
    const projection = page(current.load, current.id);
    const code = projection.blocks.find((block) => block.type === "code");
    if (!code || code.type !== "code") throw new Error("A raw Delta page contains source text");
    expect(new TextEncoder().encode(code.text).length).toBeLessThanOrEqual(16_384);
    text += code.text;
    const next = projection.actions?.filter((value) => value.kind === "link")
      .map(target).find((entry) => !visited.has(entry.id));
    if (!next) break;
    current = next;
  }
  return text;
}

test("real Delta metadata records only retained functions and omits unknown file facts", () => {
  expect(recording.index.source).toBe("test-data/delta-json-v1");
  expect(recording.index.classes).toEqual({
    "delta.files": "retainedProjection", "delta.history": "retainedProjection",
    "delta.metadata": "retainedProjection", "delta.raw": "retainedProjection",
    "delta.schema": "retainedProjection",
  });
  expect(recording.index.rows).toEqual([]);
  expect(recording.index.query).toBeNull();
  expect(overview.fileSize).toBeUndefined();
  expect(overview.modifiedAt).toBeUndefined();
  expect(overview.queryTables ?? []).toEqual([]);
  expect(overview.sourceRevision).toMatch(/^rev·delta-json-v1·[a-f0-9]{64}$/);
  expect(overview.document.outline.map((entry) => entry.id))
    .toEqual(["overview", "schema", "history", "files", "metadata"]);
  for (const id of ["schema", "history", "files", "metadata"]) expect(listed(id).id).toBe(id);
});

test("real Delta replay retains the evolved schema and only the surviving Add reference", () => {
  const schema = listed("schema").blocks.find((block) => block.type === "treeTable");
  if (!schema || schema.type !== "treeTable") throw new Error("The schema is a retained tree table");
  expect(schema.rows.map((row) => row.cells[0]))
    .toEqual(["root", "id", "label", "region", "score"].map((value) => ({ kind: "text", value })));
  const files = listed("files").blocks.find((block) => block.type === "table");
  if (!files || files.type !== "table") throw new Error("Active files are a retained table");
  expect(files.total).toBe(1);
  expect(files.rows[0]?.[1]).toMatchObject({ kind: "text", value: "region=west/part-00001.parquet" });
  expect(files.rows[0]?.[3]).toMatchObject({ kind: "bytes", value: statSync(new URL("region=west/part-00001.parquet", root)).size });
  expect(files.rows[0]?.[4]).toMatchObject({ kind: "text", value: "3" });
  const file = target(files.rows[0]?.[0]);
  expect(page(file.load, file.id).id).toBe("file-0");
});

test("real Delta history leaves absent timestamps absent and raw windows reconstruct exact source logs", () => {
  const history = listed("history").blocks.find((block) => block.type === "table");
  if (!history || history.type !== "table") throw new Error("History is a retained table");
  expect(history.total).toBe(2);
  expect(history.rows[0]?.[2]).toMatchObject({ kind: "timestamp", value: "2025-01-01T00:00:00.000Z" });
  expect(history.rows[1]?.[2]).toMatchObject({ kind: "absent", reason: "not declared" });
  for (const [version, row] of history.rows.entries()) {
    const original = readFileSync(new URL(`_delta_log/${String(version).padStart(20, "0")}.json`, root), "utf8");
    expect(rawText(target(row[0]))).toBe(original);
  }
});
