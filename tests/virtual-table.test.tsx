import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { VirtualTable, type VirtualColumn } from "../src/components/VirtualTable";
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
        accessibilityLabel: "ID",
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
    expect(markup).toContain('role="separator" aria-orientation="vertical" aria-label="Resize Name column" aria-valuemin="120" aria-valuemax="360" aria-valuenow="180" tabindex="0"');
    expect(markup).toContain('aria-label="Resize ID column" aria-valuemin="56" aria-valuemax="112" aria-valuenow="72" tabindex="0"');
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

  test("makes selectable rows a roving keyboard target", () => {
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

    expect(markup.match(/role="row" aria-rowindex="[23]" aria-selected="false" tabindex="-1"/g)).toHaveLength(1);
    expect(markup.match(/role="row" aria-rowindex="[23]" aria-selected="true" tabindex="0"/g)).toHaveLength(1);
    expect(markup.match(/<button type="button">/g)).toHaveLength(2);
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
