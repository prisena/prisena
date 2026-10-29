import { describe, expect, test } from "bun:test";
import { defaultQueryForColumns, defaultQueryForOverview } from "../src/queryDraft";
import { documentColumnHints } from "../src/formats/frontend/documentModel";
import { DOCUMENT_DEFAULT_QUERY, topLevelQueryColumns } from "../src/formats/frontend/documentPlugin";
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

  test("a producer without Query defaults of its own drafts from the columns its Open states", () => {
    const csv = recordedOverview(csvDocument, "csvFile");
    expect(csv.queryColumns).toEqual(["id", "name", "note"]);
    expect(defaultQueryForOverview(csv)).toBe(defaultQueryForColumns(["id", "name", "note"]));
    // An Open that states none keeps the wildcard draft.
    expect(defaultQueryForOverview({ ...csv, queryColumns: [] })).toBe(DOCUMENT_DEFAULT_QUERY);
  });

  test("the generic draft lists top-level columns, not the struct members Open lists after them", () => {
    expect(topLevelQueryColumns([
      "id", "address", "address.city", "address.geo", "address.geo.lat", "note", "a.b", "address2",
    ])).toEqual(["id", "address", "note", "a.b", "address2"]);
    expect(topLevelQueryColumns([])).toEqual([]);
  });
});
