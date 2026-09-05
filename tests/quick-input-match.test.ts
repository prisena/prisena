import { describe, expect, test } from "bun:test";
import { matchRange } from "../src/components/workbench/quickInputMatch";

describe("Quick Access match range", () => {
  test("draws nothing when there is no query to answer for", () => {
    expect(matchRange("Open Parquet File…", "")).toBeNull();
    expect(matchRange("Open Parquet File…", "   ")).toBeNull();
  });

  test("reports no range when the query is absent from the text", () => {
    expect(matchRange("Open Parquet File…", "orc")).toBeNull();
  });

  test("folds case on both sides and keeps the first occurrence", () => {
    expect(matchRange("Open Parquet File…", "PARQUET")).toEqual([5, 12]);
    expect(matchRange("Row Group 3 · row group", "  Row Group ")).toEqual([0, 9]);
  });

  test("indexes the original string, not a lower-cased copy", () => {
    const text = "Schema · PRISENA-demo.parquet";
    const range = matchRange(text, "prisena");
    expect(range).not.toBeNull();
    expect(text.slice(range![0], range![1])).toBe("PRISENA");
  });

  test("counts multi-byte text in code units the caller can slice with", () => {
    const text = "列 Column Chunk 列表";
    const range = matchRange(text, "列表");
    expect(range).not.toBeNull();
    expect(text.slice(range![0], range![1])).toBe("列表");
    const emoji = "Run 🚀 results";
    const emojiRange = matchRange(emoji, "🚀");
    expect(emojiRange).not.toBeNull();
    expect(emoji.slice(emojiRange![0], emojiRange![1])).toBe("🚀");
  });

  test("declines a highlight rather than a range that would split a character", () => {
    // Lower-casing this changes the string's length, so no index into the
    // original text is trustworthy.
    expect(matchRange("İstanbul", "stan")).toBeNull();
  });
});
