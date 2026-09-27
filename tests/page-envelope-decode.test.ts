import { describe, expect, test } from "bun:test";
import { decodePageEnvelope } from "../src/api/decode";

const requested = { offset: 20, limit: 10 };
const identity = (value: unknown) => value as { id: number };

describe("paged window envelope", () => {
  test("reads the window the source reported, not the one that was asked for", () => {
    const page = decodePageEnvelope(
      { status: "available", offset: 40, limit: 25, total: 900, items: [{ id: 1 }] },
      "Row Group page",
      requested,
      identity,
    );

    expect(page).toEqual({
      status: "available",
      offset: 40,
      limit: 25,
      total: 900,
      items: [{ id: 1 }],
    });
  });

  test("falls back to the request only for a window bound the source omitted", () => {
    const page = decodePageEnvelope(
      { status: "available", total: 3, items: [] },
      "Row Group page",
      requested,
      identity,
    );

    expect(page.offset).toBe(20);
    expect(page.limit).toBe(10);
    // A missing total is zero, not the requested limit: nothing was reported,
    // so nothing is claimed.
    expect(decodePageEnvelope({ status: "available" }, "x", requested, identity).total).toBe(0);
  });

  test("refuses a window the source did not retain, and names which one", () => {
    expect(() => decodePageEnvelope(
      { status: "unavailable", reason: "footer truncated" },
      "Column Chunk page",
      requested,
      identity,
    )).toThrow("Column Chunk page did not return available retained structure");

    // Absent status is not the same as available; it must not decode to an
    // empty page, which would read as "this file has no column chunks".
    expect(() => decodePageEnvelope({}, "Row Group page", requested, identity))
      .toThrow("Row Group page did not return available retained structure");
  });

  test("passes each item and its index to the caller's decoder", () => {
    const seen: Array<[unknown, number]> = [];
    decodePageEnvelope(
      { status: "available", total: 2, items: ["a", "b"] },
      "Row Group page",
      requested,
      (value, index) => {
        seen.push([value, index]);
        return value;
      },
    );

    expect(seen).toEqual([["a", 0], ["b", 1]]);
  });

  test("treats a non-array items field as an empty window rather than throwing", () => {
    const page = decodePageEnvelope(
      { status: "available", total: 0, items: null },
      "Row Group page",
      requested,
      identity,
    );

    expect(page.items).toEqual([]);
  });
});
