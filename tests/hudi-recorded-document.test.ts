import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { decodeQueryRunPayload } from "../src/api/tabularPayload";
import { validateWire } from "../src/api/wire";
import { decodeDocumentPage, hexBytes } from "../src/formats/frontend/documentModel";
import { documentQueryTableLabels } from "../src/queryCatalog";
import { validateDocumentPageResultV1 } from "../src/generated/wire/validators";
import type { DocumentOperationRef, DocumentPage, DocumentPageDescriptor, DocumentValue } from "../src/types";
import { recordedDocument, recordedOverview, recordedRows } from "./documentFixtures";

const recording = recordedDocument("hudi");
const overview = recordedOverview(recording, "hudiTable");
const metadata = new URL("../test-data/hudi-v6-cow/.hoodie/", import.meta.url);
const properties = readFileSync(new URL("hoodie.properties", metadata));
const commits = ["20240418173550988.commit", "20240418173551906.commit"] as const;
const preview = { functionId: "hudi.preview", request: {} } as const;
/** The composed table's one COW file slice's own rows (S6d2). */
const slicePreview = { functionId: "hudi.preview", request: { slice: 0 } } as const;

function page(id: string): DocumentPage {
  const found = overview.document.pages.find((entry) => entry.id === id);
  if (!found) throw new Error(`The real Hudi recording contains ${id}`);
  return found;
}

/** A held footer page, read on demand rather than carried inline. */
function projected(operation: DocumentOperationRef): DocumentPage {
  const raw = recording.projection(operation);
  const result = validateWire(raw, validateDocumentPageResultV1, "Recorded Hudi footer page");
  return decodeDocumentPage(raw, result.page.id, overview.document);
}

function target(value: DocumentValue | undefined): DocumentPageDescriptor {
  if (value?.kind !== "link" || value.target.kind !== "deferredPage") {
    throw new Error("The recorded Hudi value links to a deferred page");
  }
  return value.target.page;
}

function table(entry: DocumentPage) {
  const block = entry.blocks.find((candidate) => candidate.type === "table");
  if (block?.type !== "table") throw new Error(`The real Hudi page ${entry.id} has its table`);
  return block;
}

function fact(entry: DocumentPage, label: string): DocumentValue {
  for (const block of entry.blocks) {
    if (block.type !== "keyValues") continue;
    const row = block.rows.find((candidate) => candidate.label === label);
    if (row) return row.value;
  }
  throw new Error(`The real Hudi page states ${label}`);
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
  // Metadata stays inline: the only pages read on demand are the held base
  // file's footer pages.
  expect(recording.index.classes).toEqual({ "hudi.physical": "liveRead", "hudi.preview": "liveRead" });
  expect(new Set(recording.index.projections.map((read) => read.functionId))).toEqual(new Set(["hudi.physical"]));
  expect(recording.index.rows.map((read) => [read.functionId, read.request])).toEqual([
    ["hudi.preview", {}], ["hudi.preview", { slice: 0 }],
  ]);
  expect(recording.index.query?.sql).toContain("FROM data ORDER BY id");
  // A row-admitted Query also registers the retained capture as SQL tables
  // (ADR-0234), and completion offers them and `data`'s columns: the stored
  // meta columns, then the declared ones (D15).
  expect(documentQueryTableLabels(overview)).toEqual(["data", "timeline", "properties", "files"]);
  expect(overview.queryColumns?.slice(0, 6)).toEqual([
    "_hoodie_commit_time", "_hoodie_commit_seqno", "_hoodie_record_key", "_hoodie_partition_path",
    "_hoodie_file_name", "id",
  ]);
  // The Open's caveats: the captured instant, then what each read checks;
  // the landing page states them as the Open Attempt's (D19). The source
  // names the Document (D20).
  expect(overview.warnings).toEqual([
    "Frozen at the captured instant; later commits need a new Open.",
    "Preview and Query check the schema and data files when they read, and refuse what they do not support.",
  ]);
  expect(page("overview").blocks.filter((block) => block.type === "warnings")).toEqual([
    { type: "warnings", items: overview.warnings, scope: "Open Attempt", tool: "properties" },
  ]);
  expect(overview.document.title).toBe("hudi-v6-cow");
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
  // labelled by its file group and opening that group's page (D21).
  const groups = picture(landing);
  expect(landing.blocks.indexOf(groups)).toBe(landing.blocks.indexOf(figures) + 1);
  expect(groups.layout).toBe("bars");
  expect(groups.rows.map((row) => [row.label, row.value])).toEqual([["Group #0", {
    kind: "bytes",
    value: readFileSync(new URL("../crates/prisena-parquet-admission/checks/hudi_v6/testdata/v6_nonpartitioned-1-0.parquet", import.meta.url)).length,
  }]]);
  expect(groups.rows[0]?.link).toEqual({ kind: "page", pageId: "cow-group-0" });
  expect(landing.blocks.filter((block) => block.type === "keyValues" && block.tool !== "properties")
    .map((block) => block.type === "keyValues" ? block.title : "")).toEqual(["Table", "Base-file bytes per file group"]);
  // The landing page and the recipe both name the snapshot's read on their
  // subject bar, and the file slice's page its own; no other page reads rows.
  expect(overview.document.pages.filter((entry) => previewActions(entry).length > 0).map((entry) => entry.id))
    .toEqual(["overview", "cow-recipe", "cow-slice-0"]);
  for (const [entry, read] of [["overview", preview], ["cow-recipe", preview], ["cow-slice-0", slicePreview]] as const) {
    const [action] = previewActions(page(entry));
    if (action?.kind !== "link" || action.target.kind !== "rows") throw new Error("A rows link");
    expect(action.label).toBe("Preview data");
    expect(action.target.operation).toEqual(read);
  }
  expect(page("cow-recipe").blocks.some((block) => block.type === "rows")).toBe(false);
});

test("recorded properties and active instants reconstruct the tracked timeline metadata", () => {
  const raw = page("raw-0");
  // The window reads once as its bytes and once as its text (D25).
  const code = raw.blocks.filter((block) => block.type === "code");
  expect(code.map((block) => block.type === "code" ? [block.title, block.language, block.text] : null)).toEqual([
    ["Original properties text decoded as UTF-8", "text", properties.toString("utf8")],
  ]);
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
    const original = readFileSync(new URL(name, metadata));
    expect(Array.from(hexBytes(member.views[0]?.firstWindow ?? ""))).toEqual(Array.from(original));
    // A commit's JSON also reads as JSON, once.
    const json = page(`timeline-raw-${ordinal}-0`).blocks.filter((block) => block.type === "code");
    expect(json.map((block) => block.type === "code" ? [block.language, block.text] : null))
      .toEqual([["json", original.toString("utf8")]]);
  });
  // The latest commit's window marks the tokens the evidence pages read: the
  // selected file group's partition path, file ID and base file path, and
  // the schema the schema page reads (D25).
  const latest = page("timeline-raw-1-0").blocks.find((block) => block.type === "bytes");
  if (latest?.type !== "bytes") throw new Error("Hudi captures the latest commit whole");
  const latestBytes = readFileSync(new URL(commits[1], metadata));
  const marks = latest.views[0]?.ranges ?? [];
  expect(marks.map((mark) => mark.label)).toEqual([
    "Group #0 partition path", "Group #0 file ID", "Group #0 base file path", "Schema declaration",
  ]);
  const marked = (label: string) => {
    const mark = marks.find((candidate) => candidate.label === label);
    if (mark === undefined) throw new Error(label);
    return latestBytes.subarray(mark.offset, mark.offset + mark.length).toString("utf8");
  };
  expect(marked("Group #0 file ID")).toMatch(/^"[0-9a-f-]+-0"$/);
  expect(marked("Group #0 base file path")).toMatch(/\.parquet"$/);
  expect(marked("Schema declaration")).toMatch(/^"\{/);
  // Each name reads once, in the listing; none is repeated as its bytes.
  expect(page("timeline-0").blocks.some((block) => block.type === "code")).toBe(false);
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

test("a file slice's own rows state the slice and open its base file's footer", () => {
  // The slice page holds the read its subject bar offers.
  const slicePage = page("cow-slice-0");
  const block = slicePage.blocks.at(-1);
  if (block?.type !== "rows") throw new Error("The slice page holds its own rows");
  expect(block.title).toBe("Rows of this file slice");
  expect(block.operation).toEqual(slicePreview);
  // Its one base file's rows are the whole snapshot's here, in its order.
  const window = recordedRows(recording, slicePreview);
  const whole = recordedRows(recording, preview);
  expect(window.table.numRows).toBe(4);
  const rows = (rowsWindow: typeof window) => JSON.stringify(
    Array.from({ length: rowsWindow.table.numRows }, (_, row) => rowsWindow.table.get(row)?.toJSON()),
    (_, value: unknown) => (typeof value === "bigint" ? value.toString() : value),
  );
  expect(rows(window)).toBe(rows(whole));
  expect(whole.scope).toEqual([]);
  expect(whole.annotations).toEqual([]);
  // The scope is the slice page's title, and every row names the base file
  // whose footer page the slice page also opens.
  expect(window.scope).toEqual([{ label: slicePage.title, icon: "fileSlice" }]);
  const [annotation] = window.annotations;
  expect([annotation?.id, annotation?.label]).toEqual(["baseFile", "Base file"]);
  const footer = target((slicePage.actions ?? [])[1]);
  const file = (footer.load.request as { file: number }).file;
  expect(annotation?.values).toEqual([file, file, file, file]);
  expect((annotation?.targets ?? []).map((entry) => [entry.value, entry.page.id])).toEqual([[file, footer.id]]);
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

test("the held base file reads like a Parquet footer from its recipe row and its slice page", () => {
  // The recipe lists the held base file with a link to its footer
  // (ADR-0233), and the file's slice page offers the same read.
  const members = table(page("cow-recipe"));
  expect(members.columns.map((column) => column.label)).toEqual([
    "Captured relative path", "Observed bytes", "Completed requested instant", "Footer",
  ]);
  const [row] = members.rows;
  const footer = target(row?.[3]);
  expect((page("cow-slice-0").actions ?? []).map((action) => action.kind === "link"
    ? [action.label, action.target.kind === "deferredPage" ? action.target.page.id : action.target.kind]
    : [])).toEqual([["Preview data", "rows"], ["Parquet footer", footer.id]]);
  const file = projected(footer.load);
  const path = text(row?.[0]);
  expect(file.kind).toBe("Data file");
  expect(file.title).toBe(path.slice(path.lastIndexOf("/") + 1));
  const figures = file.blocks[0];
  if (figures?.type !== "keyValues" || figures.layout !== "metrics") throw new Error("Figures lead the data file");
  expect(figures.rows.map((figure) => figure.label)).toEqual(["Rows", "Row Groups", "Leaf columns", "Compressed"]);
  // The snapshot's four rows are its one base file's.
  expect(fact(file, "Rows")).toEqual({ kind: "number", value: 4 });
  expect(fact(file, "Data bytes read")).toEqual({ kind: "bytes", value: 0 });
  // The physical schema keeps Hudi's own record columns.
  expect(JSON.stringify(projected(target(fact(file, "Leaf columns")).load))).toContain("_hoodie_commit_time");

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

test("every slice offers its rows and footer from the Slices catalog, and the footer leads back to the slice", () => {
  const slices = table(page("cow-slices-0"));
  expect(slices.columns.slice(-2).map((column) => column.label)).toEqual(["Rows", "Footer"]);
  const slice = page("cow-slice-0");
  const [rows, footer] = slices.rows[0]!.slice(-2);
  expect([rows, footer]).toEqual([...(slice.actions ?? [])]);
  const data = projected(target(footer).load);
  expect(data.actions).toEqual([
    rows,
    { kind: "link", label: "File slice", target: { kind: "page", pageId: "cow-slice-0" }, icon: "fileSlice" },
  ]);
});

test("recorded Hudi pages trail the Outline rows that nest them", () => {
  const crumbs = (id: string) => page(id).breadcrumbs.map((crumb) => crumb.label);
  // An instant member's window sits under the timeline; a catalog window
  // under the evidence row; a slice under its partition and file group (D22).
  expect(crumbs("timeline-raw-0-0")).toEqual(["Active timeline", page("timeline-raw-0-0").title]);
  expect(crumbs("cow-partitions-0")).toEqual(["Captured COW evidence", page("cow-partitions-0").title]);
  expect(crumbs("cow-slice-0")[0]).toBe("Partitions");
  expect(crumbs("cow-slice-0").at(-1)).toBe(page("cow-slice-0").title);
});
