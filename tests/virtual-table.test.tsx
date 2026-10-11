import { describe, expect, test } from "bun:test";
import type { ReactNode } from "react";
import { VirtualTable, type VirtualColumn } from "../src/components/table/VirtualTable";
import { NEAR_FIT_TOLERANCE, nextVirtualRowIndex, resolveColumnWidths } from "../src/components/table/virtualTableModel";
import { englishMarkup } from "./markupQueries";
import { stylesheet } from "./stylesheet";

interface Row {
  id: number;
  name: string;
}

const rows: Row[] = [
  { id: 2, name: "beta" },
  { id: 1, name: "alpha" },
];

describe("VirtualTable column interface", () => {
  test("exposes opt-in source-data sorting and keyboard-accessible resize handles", () => {
    const columns: VirtualColumn<Row>[] = [
      {
        key: "name",
        label: <span>Name</span>,
        accessibilityLabel: "Name",
        width: 180,
        minWidth: 120,
        maxWidth: 360,
        grow: 1,
        sortValue: (row) => row.name,
        render: (row) => row.name,
      },
      {
        key: "id",
        label: "ID",
        width: "72px",
        minWidth: 56,
        maxWidth: 112,
        render: (row) => row.id,
      },
    ];

    const markup = renderTable(columns);

    expect(markup).toContain('aria-colcount="2"');
    expect(markup).toContain('aria-rowcount="3"');
    expect(markup).toContain('role="columnheader" aria-sort="none"');
    expect(markup).toContain('aria-label="Sort current window by Name"');
    expect(markup).not.toContain('aria-label="Sort current window by ID"');
    expect(markup).toContain('role="separator" aria-orientation="vertical" aria-label="Resize Name column" aria-valuemin="120" aria-valuenow="180" tabindex="0"');
    expect(markup).toContain('aria-label="Resize ID column" aria-valuemin="56" aria-valuenow="72" tabindex="0"');
    expect(markup).not.toContain("aria-valuemax");
  });

  test("names a column by its visible label, and only falls back to the key when the label is not text", () => {
    const columns: VirtualColumn<Row>[] = [
      // A plain label is already the accessible name.
      { key: "name", label: "Full name", width: 180, sortValue: (row) => row.name, render: (row) => row.name },
      // A label carrying markup has no text of its own, so the key stands in
      // until a caller supplies a real name.
      { key: "id", label: <span>ID</span>, width: 72, sortValue: (row) => row.id, render: (row) => row.id },
    ];

    const markup = renderTable(columns);

    expect(markup).toContain('aria-label="Sort current window by Full name"');
    expect(markup).toContain('aria-label="Resize Full name column"');
    expect(markup).not.toContain('aria-label="Sort current window by name"');
    expect(markup).toContain('aria-label="Sort current window by id"');
  });

  test("keeps the final column fixed instead of assigning it implicit spare width", () => {
    const columns: VirtualColumn<Row>[] = [
      {
        key: "name",
        label: "Name",
        width: 180,
        grow: 1,
        render: (row) => row.name,
      },
      {
        key: "id",
        label: "ID",
        width: 72,
        render: (row) => row.id,
      },
    ];

    const markup = renderTable(columns);

    expect(markup).toContain('style="min-width:252px;width:252px"');
    expect(markup).toContain('grid-template-columns:180px 72px');
    expect(markup).not.toContain("1fr");
  });

  test("projects structural tones onto headers and cells without replacing labels", () => {
    const columns: VirtualColumn<Row>[] = [
      {
        key: "page",
        label: "Physical Page",
        accessibilityLabel: "Physical Page",
        tone: "level-3",
        width: 120,
        sortValue: (row) => row.id,
        render: (row) => `#${row.id}`,
      },
      {
        key: "name",
        label: "Value",
        width: 180,
        render: (row) => row.name,
      },
    ];

    const markup = renderTable(columns);

    expect(markup).toContain('data-column-tone="level-3" role="columnheader"');
    expect(markup.match(/data-column-tone="level-3"/g)).toHaveLength(3);
    expect(markup).toContain('aria-label="Sort current window by Physical Page"');
    expect(markup).toContain("Physical Page");
    expect(markup).not.toContain('data-column-tone="data"');
  });

  test("makes selectable rows one focus-then-commit composite grid", () => {
    const columns: VirtualColumn<Row>[] = [{
      key: "name",
      label: "Name",
      width: 180,
      render: (row) => <button type="button">{row.name}</button>,
    }];

    const markup = renderTable(columns, {
      ariaLabel: "Selectable rows",
      selectedKey: 1,
      onSelect: () => {},
    });

    expect(markup).toContain('role="grid" aria-label="Selectable rows"');
    expect(markup).toContain('aria-activedescendant=');
    expect(markup).toContain('tabindex="0"');
    expect(markup.match(/role="row" aria-rowindex="[23]" aria-selected="false"/g)).toHaveLength(1);
    expect(markup.match(/role="row" aria-rowindex="[23]" aria-selected="true"/g)).toHaveLength(1);
    expect(markup).not.toMatch(/role="row"[^>]*tabindex=/);
    expect(markup.match(/role="gridcell"/g)).toHaveLength(2);
    expect(markup.match(/<button type="button">/g)).toHaveLength(2);
  });
});

describe("VirtualTable as a tree", () => {
  const columns: VirtualColumn<Row>[] = [
    { key: "name", label: "Name", width: 180, render: (row) => row.name },
    { key: "id", label: "ID", width: 72, render: (row) => row.id },
  ];

  test("states each row's level and a group's disclosure on a treegrid", () => {
    const markup = renderTable(columns, {
      ariaLabel: "Fields",
      onSelect: () => {},
      treeRow: (row) => (row.id === 2 ? { level: 1, expanded: true } : { level: 2 }),
    });
    expect(markup).toContain('role="treegrid" aria-label="Fields"');
    expect(markup).toContain('role="row" aria-rowindex="2" aria-level="1" aria-expanded="true"');
    expect(markup).toMatch(/role="row" aria-rowindex="3" aria-level="2" style=/);
    // A plain grid states neither.
    expect(renderTable(columns, { onSelect: () => {} })).not.toContain("aria-level");
  });

  test("freezes its leading columns only when asked, header and cells alike", () => {
    const frozen = renderTable(columns, { frozenColumns: 1 });
    expect(frozen).toContain('class="virtual-table has-frozen-columns"');
    expect(frozen.match(/class="virtual-table__cell[^"]*is-frozen"/g)).toHaveLength(3);
    expect(frozen.match(/virtual-table__cell--header is-frozen/g)).toHaveLength(1);
    expect(renderTable(columns)).not.toContain("is-frozen");
  });

  test("pins frozen columns by native sticky insets at their tracks' resolved offsets", () => {
    // Each frozen header and cell sticks at the sum of the frozen widths
    // before it, so the browser pins it while scrolling with no script.
    const frozen = renderTable(columns, { frozenColumns: 2 });
    const insets = [...frozen.matchAll(/is-frozen"[^>]*style="left:([0-9.]+)(?:px)?"/g)].map((match) => Number(match[1]));
    expect(insets).toEqual([0, 180, 0, 180, 0, 180]);
    expect(renderTable(columns, { frozenColumns: 1 })).not.toMatch(/style="left:180/);
    expect(stylesheet).toMatch(/\.virtual-table__cell\.is-frozen \{\s*position: sticky;/);
    // Nothing moves them per scroll: no translated cells and no custom
    // property written on every pixel of movement.
    expect(stylesheet).not.toContain("--virtual-table-scroll-left");
  });
});

describe("VirtualTable's scroll", () => {
  const columns: VirtualColumn<Row>[] = [
    { key: "name", label: "Name", width: 180, render: (row) => row.name },
    { key: "id", label: "ID", width: 72, align: "end", sortValue: (row) => row.id, render: (row) => row.id },
  ];

  test("keeps the header and every row in one scroller, the header sticky and first", () => {
    const markup = renderTable(columns);
    const viewport = markup.indexOf('class="virtual-table__viewport"');
    const header = markup.indexOf('class="virtual-table__header"');
    const spacer = markup.indexOf('class="virtual-table__spacer"');
    expect(viewport).toBeGreaterThan(-1);
    expect(header).toBeGreaterThan(viewport);
    expect(spacer).toBeGreaterThan(header);
    expect(markup.slice(viewport).match(/role="row"/g)).toHaveLength(rows.length + 1);
    // The header row is counted like the rows it heads.
    expect(markup).toContain('class="virtual-table__header" role="row" aria-rowindex="1"');
    expect(markup).not.toContain("virtual-table__horizontal");
    expect(markup).not.toContain("virtual-table__header-clip");
    expect(stylesheet).toMatch(/\.virtual-table__header \{ position: sticky; top: 0; z-index: 3;/);
  });

  test("ends a number column's head where its numbers end, every sort mark beside its words", () => {
    expect(stylesheet).toContain(".virtual-table__cell--header.is-number .virtual-table__sort-indicator { order: -1; }");
    expect(stylesheet).toContain(".virtual-table__cell--header.is-number .virtual-table__sort-button { justify-content: flex-end; padding-inline: var(--virtual-table-cell-inset); }");
    expect(stylesheet).toContain(".virtual-table__cell--header.is-number .result-header { align-items: flex-end; }");
    expect(stylesheet).toContain(".virtual-table__cell--header.is-number > .virtual-table__header-label { width: 100%; text-align: right; }");
    expect(stylesheet).not.toMatch(/\.virtual-table__sort-indicator \{[^}]*margin-left: auto/);
    // A name wider than its column ends in an ellipsis rather than losing its start.
    expect(stylesheet).toContain(".result-header > span:first-child { max-width: 100%; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }");
  });

  test("rules every column off from the next, on a page and in a Tool as anywhere else", () => {
    // ADR-0175: a hairline between columns, head and body; no listing takes it away.
    expect(stylesheet).toMatch(/\.virtual-table__cell \{[^}]*padding: 0 var\(--virtual-table-cell-inset\); border-right: 1px solid var\(--border-cell\);/);
    expect(stylesheet).toContain(".virtual-table__cell:last-child { border-right: 0; }");
    expect(stylesheet).not.toMatch(/\.data-tool-view\) \.virtual-table__cell \{ border-right: 0; \}/);
    // A literal straight inside a cell carries its own ellipsis.
    expect(stylesheet).toContain(".virtual-table__cell > code { min-width: 0; overflow: hidden; text-overflow: ellipsis; }");
    // A listing's frozen leading column (its toned way in) keeps its row's
    // band: the toned column's `background: none` must not clear it.
    expect(stylesheet).toMatch(/\.data-tool-view\) \.virtual-table__cell\.is-frozen \{[^}]*background-image: linear-gradient\(var\(--virtual-table-row-tint, transparent\)/);
    // ...and hover and keyboard focus still outrank that band there.
    const band = stylesheet.indexOf(".data-tool-view) .virtual-table.has-frozen-columns .virtual-table__row.is-alternate {");
    const hover = stylesheet.indexOf(".data-tool-view) .virtual-table.has-frozen-columns .virtual-table__row:hover { --virtual-table-row-tint: var(--surface-row-hover); }");
    const focus = stylesheet.indexOf(".data-tool-view) .virtual-table.has-frozen-columns:focus-visible .virtual-table__row.is-focused:not(.is-selected) { --virtual-table-row-tint: var(--surface-row-hover); }");
    expect(band).toBeGreaterThan(0);
    expect(hover).toBeGreaterThan(band);
    expect(focus).toBeGreaterThan(band);
    // A path in a cell keeps its middle cut over the cell value's own display.
    expect(stylesheet).toContain(".path-text.document-cell { display: flex; }");
  });
});

describe("VirtualTable column widths", () => {
  const column = (key: string, initial: number, extra: Partial<Parameters<typeof resolveColumnWidths>[0][number]> = {}) => (
    { key, initial, min: 96, max: 640, grow: 0, ...extra }
  );

  test("grows in whole pixels and never past the body", () => {
    const resolved = resolveColumnWidths([column("a", 160, { grow: 1 }), column("b", 190, { grow: 2 })], 1001);
    for (const item of resolved.items) expect(Number.isInteger(item.width)).toBe(true);
    expect(resolved.total).toBeLessThanOrEqual(1001);
  });

  test("gives a near fit's few pixels back instead of drawing a scrollbar for them", () => {
    const columns = [column("borough", 160, { grow: 1 }), ...Array.from({ length: 6 }, (_, index) => column(`c${index}`, 190))];
    expect(resolveColumnWidths(columns, 1299).total).toBe(1299);
    expect(resolveColumnWidths(columns, 1300 - NEAR_FIT_TOLERANCE).total).toBe(1300 - NEAR_FIT_TOLERANCE);
    // Past a scrollbar's width the columns keep their size and the body scrolls.
    expect(resolveColumnWidths(columns, 1250).total).toBe(1300);
  });

  test("never takes the pixels from a column the reader sized, or below a minimum", () => {
    const resolved = resolveColumnWidths([column("a", 100, { manual: 300 }), column("b", 97)], 395);
    expect(resolved.byKey.a).toBe(300);
    expect(resolved.byKey.b).toBe(96);
    expect(resolved.total).toBe(396);
  });
});

describe("VirtualTable's bands", () => {
  test("follow each row's place in the table, not its place among the rows drawn", () => {
    const many: Row[] = Array.from({ length: 40 }, (_, index) => ({ id: index, name: `row ${index}` }));
    const columns: VirtualColumn<Row>[] = [{ key: "name", label: "Name", width: 120, render: (row) => row.name }];
    const markup = englishMarkup(
      <VirtualTable ariaLabel="Many rows" columns={columns} rows={many} rowKey={(row) => row.id} height={96} />,
    );
    const rowClass = (index: number) => markup.match(new RegExp(`id="[^"]*-row-${index}" class="([^"]*)"`))?.[1];
    expect(rowClass(0)).not.toContain("is-alternate");
    expect(rowClass(1)).toContain("is-alternate");
    expect(rowClass(2)).not.toContain("is-alternate");
    // A `:nth-child` stripe swapped every band whenever the drawn slice
    // started on an odd row; the class names the row, so it cannot.
    expect(stylesheet).toContain(".virtual-table__row.is-alternate {");
    expect(stylesheet).not.toMatch(/\.virtual-table__row:nth-child/);
  });
});

describe("VirtualTable's foot states only how to move the window", () => {
  const columns: VirtualColumn<Row>[] = [
    { key: "name", label: "Name", width: 180, sortValue: (row) => row.name, render: (row) => row.name },
  ];
  const render = (windowControls?: ReactNode) => renderTable(columns, {
    ariaLabel: "Rows",
    height: 200,
    emptyLabel: "No rows",
    windowControls,
  });

  test("draws no rail for a table with nowhere to move its window", () => {
    const markup = render();

    expect(markup).not.toContain("virtual-table__status");
  });

  test("draws the rail when there is a control to carry", () => {
    const markup = render(<button type="button">Next</button>);

    expect(markup).toContain("virtual-table__status");
    expect(markup).toContain("virtual-table__window-controls");
  });

  test("keeps the sort region mounted before there is a sort to announce", () => {
    // A live region created in the same commit as its first text is not
    // announced, which is why the first sort of a session used to be silent.
    const markup = render();

    expect(markup).toContain('role="status"');
    expect(markup).toMatch(/role="status"[^>]*><\/span>/);
  });
});

describe("VirtualTable row navigation", () => {
  test("moves focus without wrapping and pages by the visible row count", () => {
    expect(nextVirtualRowIndex(4, "ArrowUp", 20, 5)).toBe(3);
    expect(nextVirtualRowIndex(4, "ArrowDown", 20, 5)).toBe(5);
    expect(nextVirtualRowIndex(4, "PageUp", 20, 5)).toBe(0);
    expect(nextVirtualRowIndex(4, "PageDown", 20, 5)).toBe(9);
    expect(nextVirtualRowIndex(4, "Home", 20, 5)).toBe(0);
    expect(nextVirtualRowIndex(4, "End", 20, 5)).toBe(19);
    expect(nextVirtualRowIndex(0, "ArrowUp", 20, 5)).toBe(0);
    expect(nextVirtualRowIndex(19, "ArrowDown", 20, 5)).toBe(19);
    expect(nextVirtualRowIndex(4, "Enter", 20, 5)).toBeNull();
    expect(nextVirtualRowIndex(0, "ArrowDown", 0, 5)).toBeNull();
  });
});

function renderTable(
  columns: VirtualColumn<Row>[],
  props: Partial<Parameters<typeof VirtualTable<Row>>[0]> = {},
) {
  return englishMarkup(
    <VirtualTable
      ariaLabel="Example rows"
      columns={columns}
      rows={rows}
      rowKey={(row) => row.id}
      height={96}
      {...props}
    />,
  );
}
