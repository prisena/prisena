import { describe, expect, test } from "bun:test";
import { pageWindow } from "../src/shared/paging";

describe("pageWindow", () => {
  test("derives bounded navigation and display positions", () => {
    expect(pageWindow({
      offset: 100,
      limit: 100,
      total: 245,
      itemCount: 100,
    })).toEqual({
      first: 101,
      last: 200,
      page: 2,
      pageCount: 3,
      previousOffset: 0,
      nextOffset: 200,
      hasPrevious: true,
      hasNext: true,
    });
  });

  test("supports byte-limited pages whose next offset follows captured rows", () => {
    expect(pageWindow({
      offset: 50,
      limit: 50,
      total: 500,
      itemCount: 17,
      nextOffset: 67,
    })).toMatchObject({
      first: 51,
      last: 67,
      nextOffset: 67,
      hasNext: true,
    });
  });

  test("represents an empty collection without a zero-page denominator", () => {
    expect(pageWindow({ offset: 0, limit: 0, total: 0, itemCount: 0 }))
      .toMatchObject({ first: 0, last: 0, page: 1, pageCount: 1 });
  });
});
