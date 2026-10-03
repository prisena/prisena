import { describe, expect, test } from "bun:test";
import { createNativeHoverClient } from "../src/api/nativeHover";
import { hoverPosition } from "../plugins/formats/parquet/frontend/quicklook/quickLookPointer";
import type { NativeHoverRequest, NativeHoverTip } from "../src/generated/wire/types";

const tip: NativeHoverTip = {
  kind: "Row Group × Column", label: "5 × is_airport", lines: [{ term: "Bytes", value: "205 B" }],
  appearance: "light", anchor: { x: 50, y: 50 },
};

describe("native hover lifetime", () => {
  test("coalesces motion and orders dismissal after an in-flight show", async () => {
    const calls: NativeHoverRequest[] = [];
    let complete = () => {};
    const client = createNativeHoverClient(async (request) => {
      calls.push(request);
      if (calls.length === 1) await new Promise<void>((resolve) => { complete = resolve; });
    });
    const owner = {};
    client.show(owner, tip);
    for (let index = 0; index < 100; index++) client.move(owner, index, index);
    client.hide(owner);
    expect(calls).toHaveLength(1);
    complete();
    await Bun.sleep(60);
    expect(calls.map((request) => request.kind)).toEqual(["show", "hide"]);
  });

  test("an old picture cannot dismiss the newer picture's reading", async () => {
    const calls: NativeHoverRequest[] = [];
    const client = createNativeHoverClient(async (request) => { calls.push(request); });
    const first = {};
    const second = {};
    client.show(first, tip);
    await Bun.sleep(1);
    client.show(second, { ...tip, label: "newer" });
    client.hide(first);
    await Bun.sleep(1);
    expect(calls.map((request) => request.kind)).toEqual(["show", "show"]);
    client.hide(second);
    await Bun.sleep(1);
    expect(calls.at(-1)?.kind).toBe("hide");
  });

  test("a refused native reading clears its panel and permits the DOM fallback", async () => {
    const calls: NativeHoverRequest[] = [];
    const client = createNativeHoverClient(async (request) => {
      calls.push(request);
      if (request.kind === "show") throw new Error("Unavailable presenter");
    });
    client.show({}, tip);
    await Bun.sleep(1);
    expect(client.getSnapshot()).toBe(false);
    expect(calls.map((request) => request.kind)).toEqual(["show", "hide"]);
  });
});

test("browser hover flips at every viewport edge", () => {
  expect(hoverPosition(100, 100, 300, 150, 1080, 700)).toEqual({ x: 114, y: 116 });
  expect(hoverPosition(1070, 690, 300, 150, 1080, 700)).toEqual({ x: 756, y: 524 });
  expect(hoverPosition(0, 0, 300, 150, 200, 100)).toEqual({ x: 8, y: 8 });
});
