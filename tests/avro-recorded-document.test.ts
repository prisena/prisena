import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { inflateRawSync } from "node:zlib";
import { Type, type Table } from "apache-arrow";
import { decodeQueryRunPayload } from "../src/api/tabularPayload";
import { arrowColumnReaders } from "../src/components/table/arrowCells";
import { decodeDocumentBytesWindow, decodeDocumentPage, hexBytes } from "../src/formats/frontend/documentModel";
import type { DocumentOperationRef, DocumentPageDescriptor, DocumentValue } from "../src/types";
import { recordedDocument, recordedOverview, recordedRows } from "./documentFixtures";

const recording = recordedDocument("avro");
const overview = recordedOverview(recording, "avroFile");
const fixture = new Uint8Array(readFileSync(new URL("../test-data/avro-demo-v1.avro", import.meta.url)));
const english = { wholeNumber: (value: number | bigint) => new Intl.NumberFormat("en").format(value) };

function page(operation: DocumentOperationRef, id: string) {
  return decodeDocumentPage(recording.projection(operation), id, overview.document);
}

function listedPage(id: string) {
  const listed = overview.document.pages.find((value) => value.id === id);
  if (!listed?.load) throw new Error(`The real Avro document defers its ${id} page`);
  return page(listed.load, id);
}

function descriptor(value: DocumentValue | undefined): DocumentPageDescriptor {
  if (value?.kind !== "link" || value.target.kind !== "deferredPage") {
    throw new Error("A recorded Block directory value opens its deferred page");
  }
  return value.target.page;
}

test("the real Avro document navigates Header, Writer Schema and both Data Blocks through generic pages", () => {
  expect(recording.index.classes).toMatchObject({
    "avro.schema": "retainedProjection", "avro.blocks": "retainedProjection",
    "avro.block-bytes": "liveRead", "avro.preview": "liveRead",
  });
  expect(overview.document.outline.map((node) => node.id))
    .toEqual(["overview", "header", "schema", "blocks", "sample"]);
  expect(listedPage("header").title).toBe("Header");
  const schema = listedPage("schema");
  const original = schema.blocks.find((block) => block.type === "code");
  if (!original || original.type !== "code") throw new Error("The writer schema retains its original JSON");
  expect(JSON.parse(original.text)).toMatchObject({ name: "RichDemo", fields: expect.any(Array) });
  const blocks = listedPage("blocks").blocks.find((block) => block.type === "table");
  if (!blocks || blocks.type !== "table") throw new Error("The real Avro file has a Block directory");
  expect(blocks.total).toBe(2);
  const ids = blocks.rows.map((row) => {
    const target = descriptor(row[0]);
    return page(target.load, target.id).id;
  });
  expect(ids).toEqual(["block-0", "block-1"]);
});

test("recorded stored Block bytes match the file while decompressed bytes keep separate coordinates", () => {
  const directory = listedPage("blocks").blocks.find((block) => block.type === "table");
  if (!directory || directory.type !== "table") throw new Error("The Block directory is recorded");
  for (const row of directory.rows) {
    const target = descriptor(row[0]);
    const retained = page(target.load, target.id);
    if (!retained.detail) throw new Error("Retained Block metadata requests its live byte detail");
    const completed = page(retained.detail, retained.id);
    expect(completed.detail).toBeUndefined();
    const bytes = completed.blocks.find((block) => block.type === "bytes");
    if (!bytes || bytes.type !== "bytes") throw new Error("The completed Block exposes real byte views");
    const stored = bytes.views.find((view) => view.label === "On disk");
    const decoded = bytes.views.find((view) => view.label === "Decompressed");
    if (!stored || !decoded || stored.fileOffset === undefined || !stored.read) {
      throw new Error("This compressed fixture has stored and decompressed Block evidence");
    }
    const expectedStored = fixture.subarray(stored.fileOffset, stored.fileOffset + stored.length);
    expect(hexBytes(stored.firstWindow!)).toEqual(expectedStored);
    const live = decodeDocumentBytesWindow(recording.projection({
      functionId: stored.read.functionId, request: { request: stored.read.request, window: 0 },
    }), { window: 0, length: stored.length });
    expect(hexBytes(live.hex)).toEqual(expectedStored);
    expect(() => decodeDocumentBytesWindow(live, { window: 1, length: stored.length })).toThrow();
    expect(() => decodeDocumentBytesWindow(live, { window: 0, length: stored.length + 1 })).toThrow();
    const payload = stored.ranges?.find((range) => range.label === "Stored record payload");
    if (!payload) throw new Error("Stored bytes distinguish framing, record payload and sync");
    const expectedDecoded = new Uint8Array(inflateRawSync(expectedStored.subarray(payload.offset, payload.offset + payload.length)));
    expect(decoded.fileOffset).toBeUndefined();
    expect(decoded.length).toBe(expectedDecoded.length);
    expect(hexBytes(decoded.firstWindow!)).toEqual(expectedDecoded);
    const decodedLive = decodeDocumentBytesWindow(recording.projection({
      functionId: stored.read.functionId,
      request: { request: { ...stored.read.request, view: "decoded" }, window: 0 },
    }), { window: 0, length: decoded.length });
    expect(hexBytes(decodedLive.hex)).toEqual(expectedDecoded);
  }
});

function assertRichRows(table: Table): void {
  const readers = arrowColumnReaders(table, english);
  const column = (name: string) => {
    const found = readers.find((reader) => reader.name === name);
    if (!found) throw new Error(`The real rich Avro frame has its ${name} column`);
    return found;
  };
  expect(table.numRows).toBe(3);
  expect(column("choice").type.typeId).toBe(Type.Union);
  const rows = Array.from({ length: table.numRows }, (_, row) => ({
    id: column("id").text(row, 4096).text,
    choice: column("choice").text(row, 4096).text,
    empty: column("empty").text(row, 4096).text,
    active: column("active").isNull(row) ? null : column("active").text(row, 4096).text,
    maybeEmpty: column("maybe_empty").isNull(row) ? null : column("maybe_empty").text(row, 4096).text,
  })).sort((left, right) => left.id.localeCompare(right.id));
  expect(rows).toEqual([
    { id: "1", choice: '"choice-1"', empty: "{}", active: "false", maybeEmpty: "{}" },
    { id: "2", choice: "20", empty: "{}", active: "true", maybeEmpty: null },
    { id: "3", choice: '"choice-3"', empty: "{}", active: null, maybeEmpty: "{}" },
  ]);
}

test("real Avro Preview and shared Query frames preserve dense unions, nulls and empty records in the grid", () => {
  assertRichRows(recordedRows(recording, { functionId: "avro.preview", request: {} }).table);
  for (const metrics of ["collect", "off"] as const) {
    const run = decodeQueryRunPayload(recording.queryFrame(metrics), null);
    expect(run.header.coverage.totalRows).toBe(3);
    assertRichRows(run.table);
  }
});
