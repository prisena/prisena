import { describe, expect, test } from "bun:test";
import {
  compressionRatio,
  formatCoverage,
  parquetPageKindMessageKey,
  parquetRowRangeSourceMessageKey,
} from "../src/components/parquet/parquetModel";

describe("Parquet presentation model", () => {
  test("keeps compression unavailable when compressed bytes are zero", () => {
    expect(compressionRatio(100, 0)).toBeNull();
    expect(compressionRatio(100, 25)).toBe(4);
  });

  test("formats observed coverage without React", () => {
    expect(formatCoverage(0.924)).toBe("92%");
  });

  test("maps native Page discriminants to typed catalog keys", () => {
    expect(parquetPageKindMessageKey("dataPageV2")).toBe("pages.kindDataV2");
    expect(parquetRowRangeSourceMessageKey("offsetIndex"))
      .toBe("pages.rowSourceOffsetIndex");
  });
});
