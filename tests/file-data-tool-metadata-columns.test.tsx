import { describe, expect, test } from "bun:test";
import { DocumentRowsGrid } from "../src/components/document/DocumentRowsGrid";
import { PARQUET_PAGES, operation, parquetDocument, recordedRows } from "./documentFixtures";
import { englishMarkup as render } from "./markupQueries";

/**
 * A rows window's per-row facts are the plugin's own metadata columns: they
 * lead the data under the plugin's labels, can be hidden without hiding a
 * data column, and an unproven value stays absent rather than becoming a
 * number the Worker never stated.
 */

describe("File data Tool metadata columns", () => {
  test("a file-scope window leads with each row's Row Group, under the plugin's label", () => {
    const window = recordedRows(parquetDocument, PARQUET_PAGES.filePreview, 0, 3);
    expect(window.annotations.map((annotation) => annotation.label)).toEqual(["Row Group"]);
    const markup = render(<DocumentRowsGrid window={window} ariaLabel="Rows" height={200} />);
    expect(markup).toContain('aria-label="Sort current window by Row Group"');
    expect(markup.indexOf("Row Group")).toBeLessThan(markup.indexOf(window.columns[0]!.name));
  });

  test("a Column Chunk window states Page positions, and hides them without hiding its values", () => {
    const chunk = operation("parquet.preview", { scope: { column: 0, kind: "columnChunk", rowGroup: 0 } });
    const window = recordedRows(parquetDocument, chunk, 0, 3);
    expect(window.annotations.map((annotation) => annotation.label)).toEqual(["Page", "Column Chunk row", "Page row"]);
    const shown = render(<DocumentRowsGrid window={window} ariaLabel="Values" height={200} />);
    expect(shown).toContain('aria-label="Sort current window by Page row"');
    const hidden = render(<DocumentRowsGrid window={window} ariaLabel="Values" height={200} showAnnotations={false} />);
    expect(hidden).toContain(window.columns[0]!.name);
    expect(hidden).not.toContain("Page row");
  });

  test("an absent per-row fact stays absent", () => {
    const window = recordedRows(parquetDocument, PARQUET_PAGES.filePreview, 0, 2);
    const unproven = { ...window, annotations: [{ id: "pageRow", label: "Page row", values: [null, 4] }] };
    const markup = render(<DocumentRowsGrid window={unproven} ariaLabel="Rows" height={200} />);
    expect(markup).toContain('class="document-cell is-absent"');
    expect(markup).toContain(">4<");
  });
});
