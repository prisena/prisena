import { expect, test } from "bun:test";
import { readFileSync, statSync } from "node:fs";
import { validateWire } from "../src/api/wire";
import { decodeDocumentBytesWindow, decodeDocumentPage, decodeOutlineListing, hexBytes } from "../src/formats/frontend/documentModel";
import { validateDocumentPageResultV1 } from "../src/generated/wire/validators";
import type { DocumentOperationRef, DocumentPage, DocumentPageDescriptor, DocumentValue } from "../src/types";
import { recordedDocument, recordedOverview } from "./documentFixtures";

const recording = recordedDocument("delta");
const overview = recordedOverview(recording, "deltaTable");
const root = new URL("../test-data/delta-checkpoint-v2/", import.meta.url);
const memberPaths = [
  "_delta_log/00000000000000000008.checkpoint.11111111-2222-4333-8444-555555555555.json",
  "_delta_log/_sidecars/state.parquet",
] as const;
const tailPath = "_delta_log/00000000000000000009.json";
const encoder = new TextEncoder();

function page(operation: DocumentOperationRef, id: string): DocumentPage {
  return decodeDocumentPage(recording.projection(operation), id, overview.document);
}
function projected(operation: DocumentOperationRef): DocumentPage {
  const raw = recording.projection(operation);
  const result = validateWire(raw, validateDocumentPageResultV1, "Recorded Delta page");
  return decodeDocumentPage(raw, result.page.id, overview.document);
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
function table(page: DocumentPage, title?: string) {
  const block = page.blocks.find((block) => block.type === "table" && (title === undefined || block.title === title));
  if (!block || block.type !== "table") throw new Error(`The real Delta page has its ${title ?? "retained"} table`);
  return block;
}
function fact(page: DocumentPage, label: string): DocumentValue {
  for (const block of page.blocks) {
    if (block.type !== "keyValues") continue;
    const row = block.rows.find((row) => row.label === label);
    if (row) return row.value;
  }
  throw new Error(`The real Delta page states ${label}`);
}
function selector(operation: DocumentOperationRef): string {
  // Source links and the other name/value part do not continue this text.
  return JSON.stringify([operation.functionId, Object.entries(operation.request)
    .filter(([key]) => key !== "offset").sort(([a], [b]) => a.localeCompare(b))]);
}
function textWindows(first: DocumentOperationRef): { text: string; windows: number } {
  let current = first;
  let text = "";
  let windows = 0;
  const visited = new Set<number>();
  while (true) {
    const offset = current.request.offset ?? 0;
    if (typeof offset !== "number") throw new Error("The producer names a numeric UTF-8 offset");
    expect(visited.has(offset)).toBe(false);
    expect(encoder.encode(text).length).toBe(offset);
    visited.add(offset);
    const projection = projected(current);
    const code = projection.blocks.find((block) => block.type === "code");
    if (!code || code.type !== "code") throw new Error("The retained window contains its stated text representation");
    const length = encoder.encode(code.text).length;
    expect(length).toBeLessThanOrEqual(16_384);
    expect(fact(projection, "Byte offset")).toEqual({ kind: "bytes", value: offset });
    expect(fact(projection, "Window bytes")).toEqual({ kind: "bytes", value: length });
    text += code.text;
    windows += 1;
    const next = (projection.actions ?? []).filter((value) => value.kind === "link").map(target)
      .filter((entry) => selector(entry.load) === selector(first)
        && typeof entry.load.request.offset === "number" && entry.load.request.offset > offset);
    expect(next.length).toBeLessThanOrEqual(1);
    if (next.length === 0) break;
    current = next[0]!.load;
  }
  return { text, windows };
}

test("real Delta checkpoint recording decodes every declared retained response without row or Query evidence", () => {
  expect(recording.index.source).toBe("test-data/delta-checkpoint-v2");
  expect(recording.index.classes).toEqual(Object.fromEntries([
    "actions", "bytes", "cdf", "checkpoint", "files", "history", "metadata", "raw", "schema", "state", "value",
  ].map((name) => [`delta.${name}`, "retainedProjection"])));
  expect(recording.index.rows).toEqual([]);
  expect(recording.index.query).toBeNull();
  expect(overview.fileSize).toBeUndefined();
  expect(overview.modifiedAt).toBeUndefined();
  expect(overview.queryTables ?? []).toEqual([]);
  expect(overview.sourceRevision).toMatch(/^rev·delta-replay-v1·[a-f0-9]{64}$/);
  expect(overview.document.outline.map((entry) => entry.id)).toEqual([
    "overview", "schema", "history", "files", "metadata", "checkpoint", "tombstones", "transactions", "domains",
    "actions", "cdf",
  ]);
  for (const id of overview.document.outline.map((entry) => entry.id).filter((id) => id !== "overview")) {
    expect(listed(id).id).toBe(id);
  }
  const seen = new Set<string>();
  for (const operation of recording.index.projections) {
    expect(recording.index.classes[operation.functionId]).toBe("retainedProjection");
    seen.add(operation.functionId);
    if (operation.functionId === "delta.bytes") {
      const own = operation.request.request;
      if (typeof own !== "object" || own === null || Array.isArray(own) || !("member" in own)) {
        throw new Error("The recorded byte request identifies its captured checkpoint member");
      }
      const member = own.member;
      const window = operation.request.window;
      if ((member !== 0 && member !== 1) || typeof window !== "number") throw new Error("The request names a fixture member/window");
      decodeDocumentBytesWindow(recording.projection(operation), { window, length: statSync(new URL(memberPaths[member], root)).size });
    } else if (operation.functionId === "delta.files" && operation.request.outline === true) {
      expect(decodeOutlineListing(recording.projection(operation)).nodes.map((node) => node.id)).toEqual(["file-0", "file-1"]);
    } else {
      projected(operation);
    }
  }
  expect([...seen].sort()).toEqual(Object.keys(recording.index.classes).sort());
  const landing = overview.document.pages[0]!;
  expect(fact(landing, "Selected version")).toEqual({ kind: "number", value: 9 });
  expect(fact(landing, "Checkpoint version")).toEqual({ kind: "number", value: 8 });
  expect(fact(landing, "Checkpoint action records")).toEqual({ kind: "number", value: 8 });
  expect(fact(landing, "Checkpoint members")).toEqual({ kind: "number", value: 2 });
  const memberBytes = memberPaths.reduce((total, path) => total + statSync(new URL(path, root)).size, 0);
  const tailBytes = statSync(new URL(tailPath, root)).size;
  expect(fact(landing, "Captured checkpoint bytes")).toEqual({ kind: "bytes", value: memberBytes });
  expect(fact(landing, "Captured log bytes")).toEqual({ kind: "bytes", value: tailBytes });
  expect(fact(landing, "Metadata source bytes read")).toEqual({ kind: "bytes", value: memberBytes + tailBytes });
});

test("real checkpoint files distinguish unknown base Add versions from the captured JSON tail Add", () => {
  const schema = listed("schema").blocks.find((block) => block.type === "treeTable");
  if (!schema || schema.type !== "treeTable") throw new Error("The schema is a retained tree table");
  expect(schema.rows.map((row) => row.cells[0]))
    .toEqual(["root", "id", "label", "region", "score"].map((value) => ({ kind: "text", value })));
  const files = listed("files").blocks.find((block) => block.type === "table");
  if (!files || files.type !== "table") throw new Error("Active files are a retained table");
  expect(files.total).toBe(2);
  for (const [index, path, records] of [
    [0, "region=east/part-base.parquet", "2"], [1, "region=west/part-tail.parquet", "3"],
  ] as const) {
    const row = files.rows[index]!;
    expect(row[1]).toEqual({ kind: "text", value: path });
    expect(row[2]).toEqual(index === 0 ? { kind: "absent", reason: "not established" } : { kind: "number", value: 9 });
    expect(row[3]).toEqual({ kind: "bytes", value: statSync(new URL(path, root)).size });
    expect(row[4]).toEqual({ kind: "text", value: records });
    const file = target(row[0]);
    const detail = page(file.load, file.id);
    expect(target(fact(detail, "Action origin")).load).toMatchObject(index === 0
      ? { functionId: "delta.checkpoint", request: { member: 1 } }
      : { functionId: "delta.raw", request: { section: "log", version: "9" } });
  }
});

test("only JSON9 supplies history and original JSON windows reconstruct the actual root and tail", () => {
  const history = listed("history").blocks.find((block) => block.type === "table");
  if (!history || history.type !== "table") throw new Error("History is a retained table");
  expect(history.total).toBe(1);
  expect(history.rows).toHaveLength(1);
  const row = history.rows[0]!;
  expect(row[1]).toEqual({ kind: "number", value: 9 });
  expect(row[2]).toEqual({ kind: "timestamp", value: "2025-01-01T00:00:09.000Z" });
  expect(row[3]).toEqual({ kind: "text", value: "WRITE" });
  expect(textWindows(target(row[0]).load)).toEqual({ text: readFileSync(new URL(tailPath, root), "utf8"), windows: 1 });
  const rootMember = target(table(listed("checkpoint")).rows[0]?.[0]);
  const detail = page(rootMember.load, rootMember.id);
  const original = (detail.actions ?? []).filter((value) => value.kind === "link").map(target)
    .find((entry) => entry.load.functionId === "delta.checkpoint" && entry.load.request.json === true);
  if (!original) throw new Error("The JSON checkpoint member links its actual source text");
  expect(textWindows(original.load)).toEqual({ text: readFileSync(new URL(memberPaths[0], root), "utf8"), windows: 2 });
});

test("both member byte windows exactly match the captured JSON and Parquet source representations", () => {
  const members = table(listed("checkpoint"));
  expect(members.total).toBe(2);
  for (const member of [0, 1] as const) {
    const source = new Uint8Array(readFileSync(new URL(memberPaths[member], root)));
    const descriptor = target(members.rows[member]?.[0]);
    const detail = page(descriptor.load, descriptor.id);
    const bytes = detail.blocks.find((block) => block.type === "bytes");
    if (!bytes || bytes.type !== "bytes") throw new Error("Every captured checkpoint member exposes original bytes");
    const view = bytes.views[0]!;
    expect(view.fileOffset).toBe(0);
    expect(view.length).toBe(source.length);
    expect(view.read).toEqual({ functionId: "delta.bytes", request: { subject: "checkpoint", member } });
    expect(hexBytes(view.firstWindow!)).toEqual(source.subarray(0, 16_384));
    const reconstructed = new Uint8Array(source.length);
    for (const window of [0, 1]) {
      const result = decodeDocumentBytesWindow(recording.projection({
        functionId: "delta.bytes", request: { request: { subject: "checkpoint", member }, window },
      }), { window, length: source.length });
      const held = hexBytes(result.hex);
      expect(held).toEqual(source.subarray(window * 16_384, Math.min((window + 1) * 16_384, source.length)));
      reconstructed.set(held, window * 16_384);
    }
    expect(reconstructed).toEqual(source);
    if (member === 1) {
      expect(fact(detail, "Rows")).toEqual({ kind: "number", value: 2 });
      expect(new TextDecoder().decode(source.subarray(0, 4))).toBe("PAR1");
    }
  }
});

test("snapshot state retains signed transactions and removed domain actions with actual origins", () => {
  const tombstones = table(listed("tombstones"));
  expect(tombstones.total).toBe(1);
  expect(tombstones.rows[0]?.[1]).toEqual({ kind: "text", value: "region=east/part-retired.parquet" });
  expect(target(tombstones.rows[0]?.[6]).load).toMatchObject({ functionId: "delta.checkpoint", request: { member: 1 } });
  const transactions = table(listed("transactions"));
  expect(transactions.total).toBe(1);
  expect(transactions.rows[0]?.[1]).toEqual({ kind: "text", value: "fixture-writer" });
  expect(transactions.rows[0]?.[2]).toEqual({ kind: "text", value: "-2" });
  expect(target(transactions.rows[0]?.[4]).load).toMatchObject({ functionId: "delta.raw", request: { version: "9" } });
  const domains = table(listed("domains"));
  expect(domains.total).toBe(1);
  expect(domains.rows[0]?.[1]).toEqual({ kind: "text", value: "fixture-domain" });
  expect(domains.rows[0]?.[2]).toEqual({ kind: "boolean", value: true });
  expect(textWindows(target(domains.rows[0]?.[3]).load)).toEqual({ text: '{"phase":"removed"}', windows: 1 });
  expect(target(domains.rows[0]?.[4]).load).toMatchObject({ functionId: "delta.raw", request: { version: "9" } });
});

test("decoded long tags continue only their own field and unread physical fields stay explicit", () => {
  const fields = projected({ functionId: "delta.state", request: { section: "fileFields", entry: 0 } });
  const tag = table(fields).rows.find((row) => row.some((value) => value.kind === "text" && value.value === "fixture.sidecarLongValue"));
  if (!tag) throw new Error("The fixture's actual Add retains its long Unicode tag");
  const valueLink = tag.map((value) => value.kind === "link" ? target(value) : null)
    .find((entry) => entry?.load.request.subject === "fileTag" && entry.load.request.part === "value");
  if (!valueLink) throw new Error("The tag's decoded value has its own bounded window route");
  const valuePage = projected(valueLink.load);
  expect(fact(valuePage, "Source value type")).toEqual({ kind: "text", value: "string" });
  expect(valuePage.blocks.find((block) => block.type === "code")?.provenance).toBe("decoderNative");
  const tagText = textWindows(valueLink.load);
  expect(tagText).toEqual({ text: "checkpoint·证据".repeat(1200), windows: 2 });
  expect(encoder.encode(tagText.text).length).toBe(21_600);
  const member = projected({ functionId: "delta.checkpoint", request: { member: 1 } });
  const unread = table(member, "Unprojected Parquet field paths");
  expect(unread.total).toBe(1);
  expect(unread.rows[0]?.[1]).toEqual({ kind: "text", value: "add.stats_parsed.numRecords" });
  expect(textWindows(target(unread.rows[0]?.[0]).load)).toEqual({ text: "add.stats_parsed.numRecords", windows: 1 });
});
