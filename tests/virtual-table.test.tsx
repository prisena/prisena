import { describe, expect, test } from "bun:test";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { VirtualTable, type VirtualColumn } from "../src/components/table/VirtualTable";
import { nextVirtualRowIndex } from "../src/components/table/virtualTableModel";
import { I18nProvider } from "../src/i18n";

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
      // An explicit override still wins over both.
      {
        key: "rank",
        label: <span>#</span>,
        accessibilityLabel: "Rank",
        width: 72,
        sortValue: (row) => row.id,
        render: (row) => row.id,
      },
    ];

    const markup = renderTable(columns);

    expect(markup).toContain('aria-label="Sort current window by Full name"');
    expect(markup).toContain('aria-label="Resize Full name column"');
    expect(markup).not.toContain('aria-label="Sort current window by name"');
    expect(markup).toContain('aria-label="Sort current window by id"');
    expect(markup).toContain('aria-label="Sort current window by Rank"');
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
        tone: "page",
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

    expect(markup).toContain('class="virtual-table__cell virtual-table__cell--header is-tone-page" data-column-tone="page"');
    expect(markup.match(/data-column-tone="page"/g)).toHaveLength(3);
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

    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <VirtualTable
          ariaLabel="Selectable rows"
          columns={columns}
          rows={rows}
          rowKey={(row) => row.id}
          selectedKey={1}
          onSelect={() => {}}
          height={96}
        />
      </I18nProvider>,
    );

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

describe("VirtualTable's foot states only how to move the window", () => {
  const columns: VirtualColumn<Row>[] = [
    { key: "name", label: "Name", width: 180, sortValue: (row) => row.name, render: (row) => row.name },
  ];
  const render = (windowControls?: ReactNode) => renderToStaticMarkup(
    <I18nProvider locale="en">
      <VirtualTable
        ariaLabel="Rows"
        columns={columns}
        rows={rows}
        rowKey={(row) => row.id}
        height={200}
        emptyLabel="No rows"
        windowControls={windowControls}
      />
    </I18nProvider>,
  );

  test("draws no rail for a table with nowhere to move its window", () => {
    const markup = render();

    expect(markup).not.toContain("virtual-table__status");
    // The two readings it used to carry. The host declares the window — a
    // card's coverage chip, a panel's subtitle — so a second copy here was
    // only ever a way for the two to disagree.
    expect(markup).not.toContain("rows in this window");
    expect(markup).not.toContain("DOM ");
  });

  test("draws the rail when there is a control to carry", () => {
    const markup = render(<button type="button">Next</button>);

    expect(markup).toContain("virtual-table__status");
    expect(markup).toContain("virtual-table__window-controls");
    // Still no restated count beside it.
    expect(markup).not.toContain("rows in this window");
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

function renderTable(columns: VirtualColumn<Row>[]) {
  return renderToStaticMarkup(
    <I18nProvider locale="en">
      <VirtualTable
        ariaLabel="Example rows"
        columns={columns}
        rows={rows}
        rowKey={(row) => row.id}
        height={96}
      />
    </I18nProvider>,
  );
}
