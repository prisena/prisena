import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { createFormatters } from "../src/format";
import { evidenceColumns } from "../src/components/table/columns";

interface Row {
  rows: number;
  bytes: number;
  optional?: number;
}

const formats = createFormatters("en");
const column = evidenceColumns(formats);
const row: Row = { rows: 12_345, bytes: 2048 };

describe("measured column grammar", () => {
  test("renders one accessor through the locale formatter and sorts by the same reading", () => {
    const counted = column.number<Row>({
      key: "rows",
      label: "Rows",
      width: 100,
      value: (item) => item.rows,
    });
    const sized = column.bytes<Row>({
      key: "bytes",
      label: "Size",
      width: 100,
      value: (item) => item.bytes,
    });

    expect(renderToStaticMarkup(<>{counted.render(row, 0)}</>)).toBe("12,345");
    expect(renderToStaticMarkup(<>{sized.render(row, 0)}</>)).toBe("2.00 KiB");
    // The sort reading is the raw measurement, never the formatted string —
    // "12,345" would otherwise collate as text.
    expect(counted.sortValue?.(row)).toBe(12_345);
    expect(sized.sortValue?.(row)).toBe(2048);
  });

  test("aligns every measured column to its last digit without asking the caller", () => {
    const counted = column.number<Row>({
      key: "rows",
      label: "Rows",
      width: 100,
      value: (item) => item.rows,
    });

    expect(counted.align).toBe("end");
  });

  test("marks a measurement the source never retained as absent, not as zero", () => {
    const counted = column.number<Row>({
      key: "optional",
      label: "Optional",
      width: 100,
      value: (item) => item.optional,
    });
    const custom = column.number<Row>({
      key: "optional",
      label: "Optional",
      width: 100,
      value: (item) => item.optional,
      absent: <span className="muted">not mapped</span>,
    });

    expect(renderToStaticMarkup(<>{counted.render(row, 0)}</>)).toBe("—");
    expect(renderToStaticMarkup(<>{custom.render(row, 0)}</>))
      .toBe('<span class="muted">not mapped</span>');
    // Missing stays missing for the sort too, so the table model can place it
    // last rather than treating a sentinel as a real reading.
    expect(counted.sortValue?.(row)).toBeUndefined();
  });

  test("carries presentation metadata through untouched", () => {
    const counted = column.number<Row>({
      key: "rows",
      label: <span>Rows</span>,
      accessibilityLabel: "Rows",
      width: "120px",
      minWidth: 90,
      maxWidth: 200,
      grow: 2,
      tone: "row-group",
      value: (item) => item.rows,
    });

    expect(counted).toMatchObject({
      key: "rows",
      accessibilityLabel: "Rows",
      width: "120px",
      minWidth: 90,
      maxWidth: 200,
      grow: 2,
      tone: "row-group",
    });
    // `value` and `absent` are the grammar's own inputs; they must not leak
    // into the column contract the table consumes.
    expect(counted).not.toHaveProperty("value");
    expect(counted).not.toHaveProperty("absent");
  });
});
