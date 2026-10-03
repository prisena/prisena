import { describe, expect, test } from "bun:test";
import type { ReactNode } from "react";
import { DocumentRenderer, type DocumentPageActions } from "../src/components/document/DocumentRenderer";
import { documentColumnWidth } from "../src/components/document/documentColumns";
import {
  indexTreeTable,
  initialTreeTableState,
  reduceTreeTable,
  treeTableActivation,
  treeTableKeyIntent,
  treeTableMatches,
  visibleTreeTableRows,
  type TreeTableAction,
  type TreeTableState,
} from "../src/components/document/documentTreeTableModel";
import { orderVirtualRows } from "../src/components/table/virtualTableModel";
import { DOCUMENT_BOUNDS, DOCUMENT_PAGE_SCHEMA, decodeDocumentPage, resolveDocumentPage } from "../src/formats/frontend/documentModel";
import { parquetFrontend } from "../plugins/formats/parquet/frontend/parquet";
import { createFormatters } from "../src/format";
import { interpolate, type MessageKey } from "../src/i18n";
import { messages as en } from "../src/i18n";
import type { DocumentBlock, DocumentPage, DocumentTreeTableRow, DocumentValue } from "../src/types";
import { PARQUET_PAGES, mockOverview, parquetDocument, recordedPage } from "./documentFixtures";
import { attributeOf, elements, elementsWith, englishMarkup, labelled, openingTag } from "./markupQueries";
import { documentView } from "./sessionFixtures";

/*
 * The `treeTable` block (ADR-0155 decision 5): its disclosure, filter and
 * keyboard rules as pure functions, its decoder rules, and how the one
 * Document renderer draws it. The suites have no DOM, so interaction is
 * held to the model and markup to its first render; the Browser Mock smoke
 * clicks through the rest.
 */

type Json = null | boolean | number | string | Json[] | { [key: string]: Json };

const text = (value: string, mark?: string): Json => (mark ? { kind: "text", value, mark } : { kind: "text", value });
const bytes = (value: number): Json => ({ kind: "bytes", value });

/** One synthetic row: its name, parent and depth, and a byte count. */
function row(id: string, name: string, parent: string | null, depth: number, size: number, extra: Record<string, Json> = {}): Json {
  return {
    id,
    ...(parent === null ? {} : { parentId: parent }),
    depth,
    cells: [text(name), bytes(size), { kind: "list", items: [text("PLAIN", "storage.value-encoding.plain"), text("RLE", "storage.value-encoding.rle")] }],
    ...extra,
  };
}

/**
 * A schema-shaped tree: `payment { type, tip }`, `location { zone, borough }`,
 * `route { list { element } }` and a leaf `note`.
 */
const ROWS: Json[] = [
  row("f0", "payment", null, 1, 30, { icon: "fieldOptional", link: { kind: "page", pageId: "schema" } }),
  row("f1", "type", "f0", 2, 10),
  row("f2", "tip_amount", "f0", 2, 20),
  row("f3", "location", null, 1, 40),
  row("f4", "zone_id", "f3", 2, 25),
  row("f5", "borough", "f3", 2, 15),
  row("f6", "route", null, 1, 5),
  row("f7", "list", "f6", 2, 5),
  row("f8", "element", "f7", 3, 5),
  row("f9", "note", null, 1, 7),
];

function block(overrides: Record<string, Json> = {}): Json {
  return {
    type: "treeTable",
    title: "Columns",
    icon: "schema",
    columns: [
      { id: "field", label: "Field", kind: "text" },
      { id: "compressed", label: "Compressed", kind: "bytes" },
      { id: "encodings", label: "Encodings", kind: "list" },
    ],
    rows: ROWS,
    expanded: { kind: "all" },
    filterable: true,
    ...overrides,
  };
}

/** One page of `blocks`, decoded against the recorded Parquet document it links into. */
function decodePage(blocks: Json[]): DocumentPage {
  return decodeDocumentPage({
    schemaVersion: DOCUMENT_PAGE_SCHEMA,
    page: { id: "p", title: "Schema", icon: "schema", breadcrumbs: [{ label: "Schema", icon: "schema" }], blocks },
  }, "p", mockOverview.document);
}

function decodeTreeTable(overrides: Record<string, Json> = {}): Extract<DocumentBlock, { type: "treeTable" }> {
  const decoded = decodePage([block(overrides)]).blocks[0]!;
  if (decoded.type !== "treeTable") throw new Error("Expected a tree-table");
  return decoded;
}

const ids = (rows: readonly DocumentTreeTableRow[]) => rows.map((entry) => entry.id);

describe("the tree-table model", () => {
  const table = decodeTreeTable();
  const index = indexTreeTable(table.rows);
  const act = (state: TreeTableState, ...actions: TreeTableAction[]) => (
    actions.reduce((current, action) => reduceTreeTable(current, action, index), state)
  );

  test("starts from the block's expansion: every group, those above a depth, or none", () => {
    const all = initialTreeTableState(index, { kind: "all" });
    expect([...all.expanded].sort()).toEqual(["f0", "f3", "f6", "f7"]);
    expect(ids(visibleTreeTableRows(index, all))).toEqual(ids(table.rows));
    const top = initialTreeTableState(index, { kind: "depth", depth: 1 });
    expect([...top.expanded].sort()).toEqual(["f0", "f3", "f6"]);
    expect(ids(visibleTreeTableRows(index, top))).toEqual(["f0", "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f9"]);
    const none = initialTreeTableState(index, { kind: "none" });
    expect(ids(visibleTreeTableRows(index, none))).toEqual(["f0", "f3", "f6", "f9"]);
  });

  test("expands and collapses one group, or all of them, and keeps a collapsed subtree hidden", () => {
    const all = initialTreeTableState(index, { kind: "all" });
    const closed = act(all, { type: "toggle", id: "f6" });
    expect(ids(visibleTreeTableRows(index, closed))).toEqual(["f0", "f1", "f2", "f3", "f4", "f5", "f6", "f9"]);
    // Reopening the parent shows the child group as it was left: open.
    expect(ids(visibleTreeTableRows(index, act(closed, { type: "toggle", id: "f6" })))).toContain("f8");
    // A leaf has nothing to toggle.
    expect(act(all, { type: "toggle", id: "f9" })).toBe(all);
    expect(act(all, { type: "expand", id: "f0" })).toBe(all);
    const collapsed = act(all, { type: "collapseAll" });
    expect(ids(visibleTreeTableRows(index, collapsed))).toEqual(["f0", "f3", "f6", "f9"]);
    expect(ids(visibleTreeTableRows(index, act(collapsed, { type: "expandAll" })))).toEqual(ids(table.rows));
    expect(ids(visibleTreeTableRows(index, act(collapsed, { type: "expand", id: "f3" }))))
      .toEqual(["f0", "f3", "f4", "f5", "f6", "f9"]);
  });

  test("a filter keeps each match with its ancestors, opens them, and restores the expansion it began from", () => {
    const collapsed = act(initialTreeTableState(index, { kind: "all" }), { type: "collapseAll" });
    expect([...treeTableMatches(index, "ELEM")]).toEqual(["f8"]);
    const filtered = act(collapsed, { type: "filter", text: "ELEM" });
    // The match shows under every ancestor, which the filter opened.
    expect(ids(visibleTreeTableRows(index, filtered))).toEqual(["f6", "f7", "f8"]);
    // Several matches keep their own ancestors, and nothing else.
    const o = act(collapsed, { type: "filter", text: "o" });
    expect([...treeTableMatches(index, "o")].sort()).toEqual(["f2", "f3", "f4", "f5", "f6", "f9"]);
    // `tip_amount` brings `payment` with it; `route` matches without its list.
    expect(ids(visibleTreeTableRows(index, o))).toEqual(["f0", "f2", "f3", "f4", "f5", "f6", "f9"]);
    // Text cells and list items match; numbers never do.
    expect(treeTableMatches(index, "rle").size).toBe(ROWS.length);
    expect(treeTableMatches(index, "40").size).toBe(0);
    // Collapsing while filtering hides a match's subtree until reopened.
    expect(ids(visibleTreeTableRows(index, act(filtered, { type: "toggle", id: "f6" })))).toEqual(["f6"]);
    // Clearing the filter restores what the reader had before it.
    const cleared = act(filtered, { type: "filter", text: "el" }, { type: "filter", text: "  " });
    expect(cleared.saved).toBeNull();
    expect(ids(visibleTreeTableRows(index, cleared))).toEqual(["f0", "f3", "f6", "f9"]);
    expect(visibleTreeTableRows(index, act(collapsed, { type: "filter", text: "nothing" }))).toEqual([]);
  });

  test("a sort orders siblings and keeps every subtree under its parent", () => {
    const visible = visibleTreeTableRows(index, initialTreeTableState(index, { kind: "all" }));
    const size = (entry: DocumentTreeTableRow) => {
      const cell = entry.cells[1] as DocumentValue;
      return cell.kind === "bytes" ? cell.value : null;
    };
    for (const direction of ["ascending", "descending"] as const) {
      const ordered = orderVirtualRows({
        rows: visible,
        rowKey: (entry) => entry.id,
        sortValue: size,
        direction,
        hierarchy: { parentKey: (entry) => entry.parentId ?? null },
      }).map(({ row: entry }) => entry.id);
      expect(ordered).toEqual(direction === "ascending"
        ? ["f6", "f7", "f8", "f9", "f0", "f1", "f2", "f3", "f5", "f4"]
        : ["f3", "f4", "f5", "f0", "f2", "f1", "f9", "f6", "f7", "f8"]);
      // Every row still follows its parent's subtree start.
      for (const entry of visible) {
        if (entry.parentId === undefined) continue;
        expect(ordered.indexOf(entry.parentId)).toBeLessThan(ordered.indexOf(entry.id));
      }
    }
  });

  test("Right opens a group or moves into it; Left closes it or moves to the parent; Enter follows a link or toggles", () => {
    const all = initialTreeTableState(index, { kind: "all" });
    const visible = visibleTreeTableRows(index, all);
    const byId = (id: string) => table.rows.find((entry) => entry.id === id)!;
    const collapsed = act(all, { type: "collapse", id: "f3" });
    expect(treeTableKeyIntent(index, collapsed, visibleTreeTableRows(index, collapsed), byId("f3"), "ArrowRight"))
      .toEqual({ kind: "expand", id: "f3" });
    expect(treeTableKeyIntent(index, all, visible, byId("f3"), "ArrowRight")).toEqual({ kind: "focus", id: "f4" });
    expect(treeTableKeyIntent(index, all, visible, byId("f9"), "ArrowRight")).toBeNull();
    expect(treeTableKeyIntent(index, all, visible, byId("f3"), "ArrowLeft")).toEqual({ kind: "collapse", id: "f3" });
    expect(treeTableKeyIntent(index, all, visible, byId("f8"), "ArrowLeft")).toEqual({ kind: "focus", id: "f7" });
    expect(treeTableKeyIntent(index, all, visible, byId("f9"), "ArrowLeft")).toBeNull();
    expect(treeTableKeyIntent(index, all, visible, byId("f1"), "ArrowDown")).toBeNull();
    // A linked row opens its page; a group without one toggles; a plain leaf does nothing.
    expect(treeTableActivation(index, byId("f0"))).toBe("open");
    expect(treeTableActivation(index, byId("f3"))).toBe("toggle");
    expect(treeTableActivation(index, byId("f9"))).toBeNull();
  });
});

describe("starting column widths", () => {
  const t = (key: MessageKey, params?: Record<string, string | number>) => interpolate(en[key], params);
  const formats = createFormatters("en");
  test("follow what a column holds, within a floor and the column's cap", () => {
    const sizes: DocumentValue[] = [{ kind: "bytes", value: 212 }, { kind: "bytes", value: 3_072 }];
    const types: DocumentValue[] = [{ kind: "text", value: "Timestamp { is_adjusted_to_u_t_c: true, unit: MICROS }", mark: "storage.data-type.temporal" }];
    const bytes = documentColumnWidth("Compressed", sizes, t, formats, 280);
    const long = documentColumnWidth("Logical type", types, t, formats, 240);
    expect(bytes).toBeLessThan(160);
    expect(long).toBe(240);
    expect(documentColumnWidth("n", [{ kind: "number", value: 1 }], t, formats, 280)).toBe(72);
    // A tree's indentation takes room before its words.
    const names: DocumentValue[] = [{ kind: "text", value: "element" }];
    expect(documentColumnWidth("Field", names, t, formats, 360, () => 12)).toBeGreaterThan(documentColumnWidth("Field", names, t, formats, 360));
    // A way into a page ends in its drill chevron, and the column holds it: a
    // rows link, which opens no page, draws none.
    const intoPage: DocumentValue[] = [{ kind: "link", label: "Row Group #10", icon: "rowGroup", target: { kind: "page", pageId: "row-group:10" } }];
    const intoRows: DocumentValue[] = [{
      kind: "link", label: "Row Group #10", icon: "rowGroup",
      target: { kind: "rows", operation: { functionId: "parquet.preview", request: {} } },
    }];
    expect(documentColumnWidth("Row Group", intoPage, t, formats, 320))
      .toBeGreaterThan(documentColumnWidth("Row Group", intoRows, t, formats, 320));
  });
});

describe("decoding a tree-table", () => {
  test("holds the rows to their parent order, depth, identity and columns, and a list to scalar items", () => {
    const tree = decodeTreeTable();
    expect(tree.rows).toHaveLength(ROWS.length);
    const refused = (rows: Json[], message: string) => expect(() => decodeTreeTable({ rows })).toThrow(message);
    refused([row("a", "a", null, 1, 1), row("b", "b", "c", 2, 1)], "names a parent not listed before it");
    refused([row("b", "b", "a", 2, 1), row("a", "a", null, 1, 1)], "names a parent not listed before it");
    refused([row("a", "a", null, 1, 1), row("b", "b", "a", 3, 1)], "is not at its parent's depth plus one");
    refused([row("a", "a", null, 2, 1)], "is not at its parent's depth plus one");
    refused([row("a", "a", null, 1, 1), row("a", "b", null, 1, 1)], "repeats the row a");
    refused([{ id: "a", depth: 1, cells: [text("a"), text("1 B"), { kind: "list", items: [text("x")] }] }], "does not match its column");
    refused([{ id: "a", depth: 1, cells: [text("a")] }], "does not match its columns");
    refused([{ id: "a", depth: 1, cells: [text("a"), bytes(1), { kind: "list", items: [{ kind: "absent", reason: "x" }] }] }], "list holds a absent value");
    refused([{ id: "a", depth: 1, cells: [text("a"), bytes(1), { kind: "list", items: [{ kind: "list", items: [text("x")] }] }] }], "list holds a list value");
    refused([row("a", "a", null, 1, 1, { link: { kind: "page", pageId: "missing" } })], "unknown page");
    expect(() => decodeTreeTable({ rows: [row("has space", "a", null, 1, 1)] })).toThrow("does not match its pattern");
    expect(() => decodeTreeTable({ expanded: { kind: "depth", depth: 0 } })).toThrow();
    expect(() => decodeTreeTable({ expanded: { kind: "depth", depth: DOCUMENT_BOUNDS.treeDepth + 1 } })).toThrow();
    expect(() => decodeTreeTable({ expanded: { kind: "some" } })).toThrow();
    expect(() => decodeTreeTable({ total: 3 })).toThrow("tree-table total is smaller than its rows");
    expect(decodeTreeTable({ total: 5_000 }).total).toBe(5_000);
    expect(() => decodeTreeTable({ columns: [] })).toThrow();
  });

  test("is bounded by the table's rows and the tree's depth", () => {
    const roots = (count: number) => Array.from({ length: count }, (_, position) => row(`f${position}`, `c${position}`, null, 1, 1));
    expect(decodeTreeTable({ rows: roots(DOCUMENT_BOUNDS.tableRows) }).rows).toHaveLength(DOCUMENT_BOUNDS.tableRows);
    expect(() => decodeTreeTable({ rows: roots(DOCUMENT_BOUNDS.tableRows + 1) })).toThrow();
    const chain = (depth: number) => Array.from({ length: depth }, (_, level) => (
      row(`f${level}`, `g${level}`, level === 0 ? null : `f${level - 1}`, level + 1, 1)
    ));
    expect(decodeTreeTable({ rows: chain(DOCUMENT_BOUNDS.treeDepth) }).rows).toHaveLength(DOCUMENT_BOUNDS.treeDepth);
    expect(() => decodeTreeTable({ rows: chain(DOCUMENT_BOUNDS.treeDepth + 1) })).toThrow();
    const many = { kind: "list", items: Array.from({ length: DOCUMENT_BOUNDS.listItems + 1 }, () => text("x")) };
    expect(() => decodeTreeTable({ rows: [{ id: "a", depth: 1, cells: [text("a"), bytes(1), many] }] })).toThrow();
  });
});

function render(page: DocumentPage, actions: DocumentPageActions = {}): string {
  const view = documentView(mockOverview, { pages: { [page.id]: { status: "loaded", page } } });
  const resolved = resolveDocumentPage(view, page.id) ?? {
    id: page.id, title: page.title, breadcrumbs: page.breadcrumbs, kind: page.kind ?? null, icon: page.icon ?? null,
    load: null, page, state: null, deferred: true,
  };
  return englishMarkup(
    <DocumentRenderer view={view} page={resolved} landing={false} actions={actions}
      renderers={{}} sessionKey="session-tree-table" readCost="retainedProjection" />,
  ) as string;
}

const live: DocumentPageActions = { canRead: () => true, openLink: () => {}, pageTable: () => {} };

describe("the Document renderer draws a tree-table", () => {
  test("as a treegrid: levels, disclosures, the row icon and marks, a link on the first cell, and its controls", () => {
    const page = decodePage([block()]);
    const html = render(page, live);
    const grid = openingTag(html, "role", "treegrid");
    expect(attributeOf(grid, "aria-label")).toBe("Columns");
    expect(attributeOf(grid, "tabindex")).toBe("0");
    const rows = elementsWith(html, "role", "row").filter((entry) => entry.includes("aria-level"));
    expect(rows).toHaveLength(ROWS.length);
    expect(rows.map((entry) => attributeOf(entry.match(/^<[^>]*>/)![0], "aria-level"))).toEqual(["1", "2", "2", "1", "2", "2", "1", "2", "3", "1"]);
    // A group states whether it is open, on its row and on its disclosure.
    expect(rows[0]).toContain('aria-expanded="true"');
    expect(rows[1]!.match(/^<[^>]*>/)![0]).not.toContain("aria-expanded");
    expect(html).toContain(`aria-label="${en["document.treeTableCollapse"].replace("{label}", "payment")}"`);
    expect(elements(html, (tag) => tag.includes('class="document-tree-table__disclosure"'))).toHaveLength(4);
    // Indentation follows depth.
    expect(html).toContain('style="padding-inline-start:32px"');
    // The row's icon and the list's marks are decoration beside words.
    expect(rows[0]).toContain("codicon-circle-outline");
    expect(rows[0]).toContain('data-mark="storage.value-encoding.plain"');
    expect(rows[0]).toContain('data-mark="storage.value-encoding.rle"');
    // The first cell's words follow the row's link.
    expect(rows[0]).toContain('<button type="button" class="document-link is-page" aria-label="Open payment" title="Open payment">payment<span class="document-link__drill" aria-hidden="true">');
    // Filter and disclosure controls; every group starts open.
    expect(labelled(html, en["document.treeTableFilter"].replace("{title}", "Columns"))).toContain('type="search"');
    expect(html).toContain(`placeholder="${en["document.treeTableFilterPlaceholder"]}"`);
    const expandAll = html.match(/<button[^>]*><svg[^>]*>.*?<\/svg><span>Expand all<\/span><\/button>/)?.[0] ?? "";
    expect(expandAll).toContain('disabled=""');
    expect(html).toMatch(/<button type="button"><svg[^>]*>.*?<\/svg><span>Collapse all<\/span><\/button>/);
    // The header stays above the scrolling rows: it leads the one scroller,
    // sticky, ahead of the rows' spacer.
    expect(html.indexOf('class="virtual-table__viewport"')).toBeLessThan(html.indexOf('class="virtual-table__header"'));
    expect(html.indexOf('class="virtual-table__header"')).toBeLessThan(html.indexOf('class="virtual-table__spacer"'));
    // Every row it holds is on screen, so its coverage is complete and draws
    // no chip (ADR-0157).
    expect(html).not.toContain("account-chip--coverage");
  });

  test("opens only the groups its expansion names, states a bound total, and offers a continuation it can serve", () => {
    const html = render(decodePage([block({ expanded: { kind: "none" }, total: 12 })]), live);
    const rows = elementsWith(html, "role", "row").filter((entry) => entry.includes("aria-level"));
    expect(rows).toHaveLength(4);
    expect(rows[0]).toContain('aria-expanded="false"');
    expect(html).toContain("is-bounded");
    expect(html).not.toContain(en["document.treeTableMore"]);
    const more = { functionId: "parquet.schema", request: { offset: 10 } };
    expect(render(decodePage([block({ more })]), live)).toContain(`>${en["document.treeTableMore"]}</button>`);
    expect(render(decodePage([block({ more })]), { ...live, canRead: () => false })).not.toContain(en["document.treeTableMore"]);
    // Without a filter and groups there are no controls to draw.
    const flat = render(decodePage([block({ filterable: false, rows: [row("a", "a", null, 1, 1)] })]), live);
    expect(flat).not.toContain('type="search"');
    expect(flat).not.toContain("Expand all");
  });

  test("the recorded Parquet Schema catalog, and the completion it feeds", () => {
    const page = recordedPage(parquetDocument, PARQUET_PAGES.schema, "schema");
    const html = render(page, live);
    const tree = page.blocks.find((entry) => entry.type === "treeTable");
    if (tree?.type !== "treeTable") throw new Error("the Schema page holds the Columns table");
    expect(tree.columns.map((column) => column.label)).toEqual([
      "Field", "Logical type", "Physical type", "Repetition", "Field id", "Levels (def / rep)", "Column",
      "Codec", "Encodings", "Compressed", "Uncompressed", "Ratio", "Values", "Nulls", "Row Groups",
      "Column index", "Offset index", "Bloom filter",
    ]);
    for (const label of tree.columns.map((column) => column.label)) expect(html).toContain(label.replace("×", "×"));
    expect(html).toContain('aria-label="Open borough"');
    // Completion reads the Query table's columns the Open stated, before any
    // page is projected: struct members as SQL names them, and a list column
    // but not its Parquet element path.
    expect(mockOverview.queryColumns).toEqual([
      "vendor_id", "pickup_at", "dropoff_at", "passenger_count", "trip_distance", "fare_amount", "fare_decimal",
      "payment", "payment.type", "payment.tip_amount", "pickup_location", "pickup_location.zone_id",
      "pickup_location.borough", "route_segments", "trip_id", "is_airport", "note",
    ]);
    const completion = parquetFrontend.query?.queryCompletionFields(documentView(mockOverview)) ?? [];
    expect(completion).toContain("pickup_location.borough");
    expect(completion).toContain("route_segments");
    expect(completion).not.toContain("route_segments.list.element");
  });
});

export type { ReactNode };
