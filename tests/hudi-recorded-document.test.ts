import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { decodeQueryRunPayload } from "../src/api/tabularPayload";
import { hexBytes } from "../src/formats/frontend/documentModel";
import type { DocumentPage, DocumentValue } from "../src/types";
import { recordedDocument, recordedOverview, recordedRows } from "./documentFixtures";

const recording = recordedDocument("hudi");
const overview = recordedOverview(recording, "hudiTable");
const metadata = new URL("../test-data/hudi-v6-cow/.hoodie/", import.meta.url);
const properties = readFileSync(new URL("hoodie.properties", metadata));
const commits = ["20240418173550988.commit", "20240418173551906.commit"] as const;
const preview = { functionId: "hudi.preview", request: {} } as const;

function page(id: string): DocumentPage {
  const found = overview.document.pages.find((entry) => entry.id === id);
  if (!found) throw new Error(`The real Hudi recording contains ${id}`);
  return found;
}

function text(value: DocumentValue | undefined): string {
  if (value?.kind !== "text") throw new Error("The fixture states a decoded string");
  return value.value;
}

/** A page's one picture (ADR-0177): its bars or series. */
function picture(entry: DocumentPage) {
  const pictures = entry.blocks.filter((block) => block.type === "keyValues"
    && (block.layout === "bars" || block.layout === "series"));
  expect(pictures).toHaveLength(1);
  const [drawn] = pictures;
  if (drawn?.type !== "keyValues") throw new Error(`The real Hudi page ${entry.id} draws its picture`);
  return drawn;
}

function previewActions(entry: DocumentPage) {
  return (entry.actions ?? []).filter((value) => value.kind === "link" && value.target.kind === "rows");
}

test("real Hudi COW Open keeps its metadata inline and reads its snapshot rows from the landing page", () => {
  expect(recording.index.source).toBe("test-data/hudi-v6-cow");
  expect(recording.index.projections).toEqual([]);
  expect(recording.index.rows.map((read) => [read.functionId, read.request])).toEqual([["hudi.preview", {}]]);
  expect(recording.index.query?.sql).toContain("FROM data ORDER BY id");
  expect(overview.queryTables ?? []).toEqual([]);
  expect(overview.warnings.join(" ")).toContain("Frozen v6 COW base-member recipe");
  for (const entry of overview.document.pages) {
    expect(entry.load).toBeUndefined();
    expect(entry.detail).toBeUndefined();
  }
  const landing = page("overview");
  const rows = landing.blocks.filter((block) => block.type === "rows");
  expect(rows).toHaveLength(1);
  const [snapshot] = rows;
  if (snapshot?.type !== "rows") throw new Error("The landing page holds the snapshot's rows");
  expect(snapshot.title).toBe("Snapshot rows");
  expect(snapshot.tool ?? "preview").toBe("preview");
  expect(snapshot.operation).toEqual(preview);
  // The landing page states the table in the page grammar: its kind, four
  // captioned figures (three of them ways in), and no navigation lists.
  expect(landing.kind).toBe("Hudi table");
  expect(landing.breadcrumbs).toEqual([]);
  const figures = landing.blocks.find((block) => block.type === "keyValues" && block.layout === "metrics");
  if (figures?.type !== "keyValues") throw new Error("The landing page opens with its figures");
  expect(figures.rows.map((row) => [row.label, row.value.kind === "link" ? row.value.label : row.value])).toEqual([
    ["Table version", { kind: "number", value: 6 }],
    ["Completed instants", "2"],
    ["Base files", "1"],
    ["Base-file bytes", {
      kind: "bytes",
      value: readFileSync(new URL("../crates/prisena-parquet-admission/checks/hudi_v6/testdata/v6_nonpartitioned-1-0.parquet", import.meta.url)).length,
    }],
  ]);
  for (const row of figures.rows) expect(row.detail?.trim().length ?? 0).toBeGreaterThan(0);
  expect(figures.rows[0]?.detail).toBe("COPY_ON_WRITE · layout 1");
  // The picture follows the figures: the frozen recipe's one base file,
  // labelled by its file group and opening the recipe.
  const groups = picture(landing);
  expect(landing.blocks.indexOf(groups)).toBe(landing.blocks.indexOf(figures) + 1);
  expect(groups.layout).toBe("bars");
  expect(groups.rows.map((row) => [row.label, row.value])).toEqual([["Group #0", {
    kind: "bytes",
    value: readFileSync(new URL("../crates/prisena-parquet-admission/checks/hudi_v6/testdata/v6_nonpartitioned-1-0.parquet", import.meta.url)).length,
  }]]);
  expect(groups.rows[0]?.link).toEqual({ kind: "page", pageId: "cow-recipe" });
  expect(landing.blocks.filter((block) => block.type === "keyValues" && block.tool !== "properties")
    .map((block) => block.type === "keyValues" ? block.title : "")).toEqual(["Table", "Base-file bytes per file group"]);
  // The landing page and the recipe both name the read on their subject bar;
  // no other page reads rows.
  expect(overview.document.pages.filter((entry) => previewActions(entry).length > 0).map((entry) => entry.id))
    .toEqual(["overview", "cow-recipe"]);
  for (const entry of ["overview", "cow-recipe"]) {
    const [action] = previewActions(page(entry));
    if (action?.kind !== "link" || action.target.kind !== "rows") throw new Error("A rows link");
    expect(action.label).toBe("Preview data");
    expect(action.target.operation).toEqual(preview);
  }
  expect(page("cow-recipe").blocks.some((block) => block.type === "rows")).toBe(false);
});

test("recorded properties and active instants reconstruct the tracked timeline metadata", () => {
  const raw = page("raw-0");
  const code = raw.blocks.find((block) => block.type === "code");
  if (code?.type !== "code") throw new Error("Hudi records original properties hex");
  expect(code.text).toBe(properties.toString("hex"));
  const bytes = raw.blocks.find((block) => block.type === "bytes");
  if (bytes?.type !== "bytes") throw new Error("Hudi records the captured properties window");
  expect(Array.from(hexBytes(bytes.views[0]?.firstWindow ?? ""))).toEqual(Array.from(properties));
  // The first timeline page opens with its instants per action: both
  // tracked commits, completed.
  const actions = picture(page("timeline-0"));
  expect(actions.rows.map((row) => [row.label, row.value])).toEqual([["commit", { kind: "number", value: commits.length }]]);
  const namespace = page("timeline-0").blocks.find((block) => block.type === "table");
  if (namespace?.type !== "table") throw new Error("Hudi lists its active namespace");
  expect(namespace.rows.map((row) => [text(row[0]), row[5]])).toEqual([
    [commits[0], { kind: "text", value: "File" }],
    [commits[1], { kind: "text", value: "File" }],
    ["archived", { kind: "text", value: "Directory" }],
    ["hoodie.properties", { kind: "text", value: "File" }],
  ]);
  commits.forEach((name, ordinal) => {
    const member = page(`timeline-raw-${ordinal}-0`).blocks.find((block) => block.type === "bytes");
    if (member?.type !== "bytes") throw new Error(`Hudi captures ${name} whole`);
    expect(Array.from(hexBytes(member.views[0]?.firstWindow ?? "")))
      .toEqual(Array.from(readFileSync(new URL(name, metadata))));
  });
});

test("the declared schema page names its kind and holds the latest commit's schema as a tree", () => {
  const schema = page("declared-schema");
  expect(schema.kind).toBe("Declared schema");
  const tree = schema.blocks.find((block) => block.type === "treeTable");
  if (tree?.type !== "treeTable") throw new Error("Hudi declares a logical schema tree");
  const fields = tree.rows.filter((row) => row.depth === 2).map((row) => text(row.cells[0]));
  expect(fields.slice(0, 5)).toEqual(["id", "name", "isActive", "byteField", "shortField"]);
  expect(fields).toContain("structField");
});

test("real Hudi Preview and shared Query read the frozen snapshot's four rows", () => {
  const window = recordedRows(recording, preview);
  expect(window.table.numRows).toBe(4);
  expect(window.table.schema.fields.slice(0, 5).map((field) => field.name)).toEqual([
    "_hoodie_commit_time", "_hoodie_commit_seqno", "_hoodie_record_key", "_hoodie_partition_path", "_hoodie_file_name",
  ]);
  for (const metrics of ["collect", "off"] as const) {
    const run = decodeQueryRunPayload(recording.queryFrame(metrics), null);
    expect(run.header.coverage.totalRows).toBe(4);
    const table = run.table;
    if (!table) throw new Error("The Query retained its rows");
    const rows = Array.from({ length: table.numRows }, (_, row) => table.get(row)?.toJSON());
    expect(rows.map((row) => [row?.id, row?.name])).toEqual([[1, "Alice"], [2, "Bob"], [3, "Carol"], [4, "Diana"]]);
  }
});

test("the recorded Hudi Outline nests its sections and walks partitions to file slices", () => {
  const outline = overview.document.outline;
  expect(outline.map((node) => node.label)).toEqual([
    "Overview", "Properties", "Captured properties", "Active timeline", "Frozen COW base members",
    "Declared logical schema", "Partitions", "Captured COW evidence",
  ]);
  // The timeline lists its instant members; the catalogs sit under one row.
  const timeline = outline.find((node) => node.id === "timeline");
  expect(timeline?.pageId).toBe("timeline-0");
  expect(timeline?.children?.map((node) => node.label)).toEqual(["Active member #0", "Active member #1"]);
  const evidence = outline.find((node) => node.id === "cow-evidence");
  expect(evidence?.pageId).toBeUndefined();
  expect(evidence?.children?.map((node) => node.pageId)).toEqual([
    "cow-partitions-0", "cow-groups-0", "cow-slices-0", "cow-inventory-0", "cow-transitions-0",
  ]);
  // Partitions → partition → file group → slice, each opening its own page.
  const tree = outline.find((node) => node.id === "cow-tree");
  expect(tree?.pageId).toBeUndefined();
  const [partition] = tree?.children ?? [];
  const [group] = partition?.children ?? [];
  const [slice] = group?.children ?? [];
  expect([partition?.label, slice?.label]).toEqual(["Non-partitioned", "20240418173551906"]);
  expect([partition, group, slice].map((node) => node && page(node.pageId!).kind))
    .toEqual(["Partition", "File group", "File slice"]);
  const slicePage = page(slice!.pageId!);
  expect(slicePage.breadcrumbs.map((crumb) => crumb.label)).toEqual([
    "Partitions", "Non-partitioned", group!.label, "20240418173551906",
  ]);
  const figures = slicePage.blocks.find((block) => block.type === "keyValues" && block.layout === "metrics");
  if (figures?.type !== "keyValues") throw new Error("A slice page opens with its figures");
  expect(figures.rows[0]?.value).toEqual({
    kind: "bytes",
    value: readFileSync(new URL("../crates/prisena-parquet-admission/checks/hudi_v6/testdata/v6_nonpartitioned-1-0.parquet", import.meta.url)).length,
  });
});
