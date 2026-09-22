import { describe, expect, test } from "bun:test";
import {
  mockAvroOverview,
  mockOrcOverview,
} from "../src/api/formatBrowserFixtures";
import { mockPaimonOverview } from "../src/mockData";
import { mockIcebergOverview } from "../src/api/icebergBrowserFixtures";
import {
  defaultQueryForOverview,
  defaultQueryForSchema,
} from "../src/queryDraft";
import type { SchemaField } from "../src/types";

describe("default Parquet query draft", () => {
  test("lists logical top-level metadata fields instead of using a wildcard", () => {
    const schema: SchemaField[] = [
      field("vendor_id"),
      field("pickup location", [field("borough")]),
      field('quoted"name'),
    ];

    expect(defaultQueryForSchema(schema)).toBe(
      'SELECT\n  "vendor_id",\n  "pickup location",\n  "quoted""name"\nFROM data',
    );
  });

  test("keeps a valid wildcard-free fallback when metadata reports no fields", () => {
    expect(defaultQueryForSchema([])).toBe(
      'SELECT\n  1 AS "no_columns_reported"\nFROM data\nLIMIT 0',
    );
  });

  test("asks the ORC module for its format-native initial draft", () => {
    expect(defaultQueryForOverview(mockOrcOverview)).toBe(
      "SELECT\n  *\nFROM data",
    );
  });

  test("asks the Avro module for its format-native initial draft", () => {
    expect(defaultQueryForOverview(mockAvroOverview)).toBe(
      "SELECT\n  *\nFROM data",
    );
  });

  test("asks the Paimon module for its logical table draft", () => {
    expect(defaultQueryForOverview(mockPaimonOverview)).toContain('"vendor_id"');
    expect(defaultQueryForOverview(mockPaimonOverview)).not.toContain("_FILE");
  });

  test("asks the Iceberg module for its exact-revision table draft", () => {
    expect(defaultQueryForOverview(mockIcebergOverview())).toBe(
      "SELECT\n  *\nFROM data",
    );
  });
});

function field(name: string, children?: SchemaField[]): SchemaField {
  return {
    id: name,
    name,
    logicalType: children ? "Struct" : "Utf8",
    logicalTypeFamily: children ? "nested" : "text",
    physicalType: children ? "GROUP" : "BYTE_ARRAY",
    physicalTypeFamily: children ? "nested" : "binary",
    repetition: "OPTIONAL",
    children,
  };
}
