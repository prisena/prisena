import { describe, expect, test } from "bun:test";
import { defaultQueryForColumns, defaultQueryForOverview } from "../src/queryDraft";
import { documentColumnHints } from "../src/formats/frontend/documentModel";
import { DOCUMENT_DEFAULT_QUERY } from "../src/formats/frontend/documentPlugin";
import { csvDocument, mockOverview, recordedOverview } from "./documentFixtures";

describe("default Query draft", () => {
  test("lists top-level columns instead of using a wildcard", () => {
    expect(defaultQueryForColumns(["vendor_id", "pickup location", 'quoted"name'])).toBe(
      'SELECT\n  "vendor_id",\n  "pickup location",\n  "quoted""name"\nFROM data',
    );
  });

  test("keeps a valid wildcard-free fallback when no column is reported", () => {
    expect(defaultQueryForColumns([])).toBe(
      'SELECT\n  1 AS "no_columns_reported"\nFROM data\nLIMIT 0',
    );
  });

  test("the Parquet producer drafts from the columns its recorded document names", () => {
    const columns = documentColumnHints(mockOverview.document).map((column) => column.label);
    expect(columns.length).toBeGreaterThan(0);
    expect(defaultQueryForOverview(mockOverview)).toBe(defaultQueryForColumns(columns));
    expect(defaultQueryForOverview(mockOverview)).not.toContain("*");
  });

  test("a producer without Query defaults of its own gets the generic draft", () => {
    const csv = recordedOverview(csvDocument, "csvFile");
    expect(defaultQueryForOverview(csv)).toBe(DOCUMENT_DEFAULT_QUERY);
  });
});
