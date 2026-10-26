import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { hexBytes } from "../src/formats/frontend/documentModel";
import type { DocumentPage, DocumentValue } from "../src/types";
import { recordedDocument, recordedOverview } from "./documentFixtures";

const recording = recordedDocument("hudi");
const overview = recordedOverview(recording, "hudiTable");
const source = readFileSync(new URL("../test-data/hudi-properties-only/.hoodie/hoodie.properties", import.meta.url));

function page(id: string): DocumentPage {
  const found = overview.document.pages.find((entry) => entry.id === id);
  if (!found) throw new Error(`The real Hudi recording contains ${id}`);
  return found;
}

function text(value: DocumentValue | undefined): string {
  if (value?.kind !== "text") throw new Error("The fixture states a decoded string");
  return value.value;
}

test("real Hudi Open carries bounded inline active metadata with no row or deferred authority", () => {
  expect(recording.index.source).toBe("test-data/hudi-properties-only");
  expect(recording.index.classes).toEqual({});
  expect(recording.index.projections).toEqual([]);
  expect(recording.index.rows).toEqual([]);
  expect(recording.index.query).toBeNull();
  expect(overview.fileSize).toBeUndefined();
  expect(overview.modifiedAt).toBeUndefined();
  expect(overview.queryTables ?? []).toEqual([]);
  expect(overview.queryColumns ?? []).toEqual([]);
  expect(overview.warnings.join(" ")).toContain("Active metadata only");
  expect(overview.warnings.join(" ")).toContain("Preview and Query are not admitted");
  expect(overview.document.pages.map((entry) => entry.id)).toEqual(["overview", "properties-0", "raw-0", "timeline-0"]);
  for (const entry of overview.document.pages) {
    expect(entry.load).toBeUndefined();
    expect(entry.detail).toBeUndefined();
    expect(entry.blocks.some((block) => block.type === "keyValues"
      && block.tool === "properties" && block.rows.length > 0)).toBe(true);
  }
  const metrics = page("overview").blocks.find((block) => block.type === "keyValues" && block.layout === "metrics");
  if (!metrics || metrics.type !== "keyValues") throw new Error("Hudi states its real capture metrics");
  expect(metrics.tool).not.toBe("properties");
  for (const row of metrics.rows) expect(row.detail?.trim().length ?? 0).toBeGreaterThan(0);
});

test("recorded property occurrences preserve decoded duplicates and exact source spans", () => {
  const properties = page("properties-0").blocks.find((block) => block.type === "table");
  if (!properties || properties.type !== "table") throw new Error("Hudi records its actual occurrences");
  expect(properties.rows.length).toBe(12);
  expect(properties.provenance).toBe("decoderNative");
  const duplicates = properties.rows.filter((row) => text(row[0]) === "prisena.fixture.duplicate");
  expect(duplicates.map((row) => text(row[1]))).toEqual(["first", "last"]);
  expect(duplicates.map((row) => text(row[4]))).toEqual(["Overwritten", "Last occurrence"]);
  for (const row of duplicates) {
    const start = row[2];
    const end = row[3];
    if (start?.kind !== "number" || end?.kind !== "number") throw new Error("Source spans are measured bytes");
    expect(source.subarray(start.value, end.value).toString("latin1"))
      .toBe(`prisena.fixture.duplicate=${text(row[1])}`);
  }
  expect(text(properties.rows.find((row) => text(row[0]) === "prisena.fixture.continued")?.[1])).toBe("onetwo");
  expect(text(properties.rows.find((row) => text(row[0]) === "prisena.fixture.unicode")?.[1])).toBe("数据");
});

test("recorded original hex and captured Bytes reconstruct the actual properties source", () => {
  const raw = page("raw-0");
  const code = raw.blocks.find((block) => block.type === "code");
  if (!code || code.type !== "code") throw new Error("Hudi records original hex");
  expect(code.provenance).toBe("sourceArtifact");
  expect(code.text).toBe(source.toString("hex"));
  const bytes = raw.blocks.find((block) => block.type === "bytes");
  if (!bytes || bytes.type !== "bytes") throw new Error("Hudi records captured byte windows");
  expect(bytes.provenance).toBe("sourceArtifact");
  expect(bytes.views.length).toBe(1);
  const view = bytes.views[0]!;
  expect(view.length).toBe(source.length);
  expect(view.read).toBeUndefined();
  expect(Array.from(hexBytes(view.firstWindow ?? ""))).toEqual(Array.from(source));
});


test("recorded active namespace preserves actual filename evidence without an invented instant", () => {
  const active = page("timeline-0");
  const catalog = active.blocks.find((block) => block.type === "table");
  if (!catalog || catalog.type !== "table") throw new Error("Hudi records the complete bounded active namespace");
  expect(catalog.offset).toBe(0);
  expect(catalog.total).toBe(1);
  expect(catalog.rows).toHaveLength(1);
  expect(catalog.columns[6]?.kind).toBe("bytes");
  expect(catalog.columns[7]?.kind).toBe("link");
  const row = catalog.rows[0]!;
  expect(text(row[0])).toBe("hoodie.properties");
  expect(text(row[5])).toBe("File");
  expect(row[6]).toEqual({ kind: "bytes", value: source.length });
  for (const index of [1, 2, 3, 4, 7]) expect(row[index]?.kind).toBe("absent");
  const name = active.blocks.find((block) => block.type === "code");
  if (!name || name.type !== "code") throw new Error("Native filenames retain exact UTF-8 hex evidence");
  expect(name.provenance).toBe("decoderNative");
  expect(name.text).toBe(Buffer.from("hoodie.properties").toString("hex"));
  const facts = active.blocks.find((block) => block.type === "keyValues");
  if (!facts || facts.type !== "keyValues") throw new Error("The catalog states its own bounded coverage");
  expect(facts.rows.find((entry) => entry.label === "Snapshot")?.value.kind).toBe("absent");
  expect(facts.rows.find((entry) => entry.label === "Captured canonical payloads")?.value).toEqual({ kind: "number", value: 0 });
  expect(active.blocks.some((block) => block.type === "rows" || block.type === "custom")).toBe(false);
});
