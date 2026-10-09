import { describe, expect, test } from "bun:test";
import { act } from "react";
import {
  createPresentationMemory,
  decodePresentationInteger,
  scopePresentationMemory,
  usePresentationChoice,
  usePresentationInteger,
  usePresentationSwitch,
  type PresentationMemory,
} from "../src/shared/presentationMemory";
import { buttonNamed, mountReactDom } from "./reactDomFixture";

/**
 * Remembered presentation choices (ADR-0173): a closed choice, a switch and a
 * bounded number, each reading a token it does not know as its default.
 */

function Controls({ memory }: { memory: PresentationMemory }) {
  const [order, setOrder] = usePresentationChoice(memory, "order", ["plan", "value"] as const, "plan");
  const [numbers, setNumbers] = usePresentationSwitch(memory, "numbers", false);
  const [zoom, setZoom] = usePresentationInteger(memory, "zoom", { minimum: 80, maximum: 120 }, 100);
  return (
    <div>
      <output data-state="">{`${order} ${numbers ? "on" : "off"} ${zoom}`}</output>
      <button type="button" onClick={() => setOrder(order === "plan" ? "value" : "plan")}>Order</button>
      <button type="button" onClick={() => setNumbers(!numbers)}>Numbers</button>
      <button type="button" onClick={() => setZoom(zoom + 10)}>Zoom in</button>
      <button type="button" onClick={() => setZoom(500)}>Too far</button>
    </div>
  );
}

const shown = (container: ParentNode) => container.querySelector("output")?.textContent;

describe("Presentation memory", () => {
  test("a control starts from the remembered token and remembers what the reader picks", async () => {
    const memory = createPresentationMemory({ order: "value", numbers: "on", zoom: "90" });
    const dom = await mountReactDom(<Controls memory={memory} />);
    try {
      expect(shown(dom.container)).toBe("value on 90");
      await dom.click(buttonNamed(dom.container, "Order"));
      await dom.click(buttonNamed(dom.container, "Numbers"));
      await dom.click(buttonNamed(dom.container, "Zoom in"));
      expect(shown(dom.container)).toBe("plan off 100");
      expect([memory.read("order"), memory.read("numbers"), memory.read("zoom")]).toEqual(["plan", "off", "100"]);
      // Out of bounds is not remembered.
      await dom.click(buttonNamed(dom.container, "Too far"));
      expect(memory.read("zoom")).toBe("100");
      // Another control, or another window, changing the memory redraws this one.
      await act(async () => {
        memory.remember("order", "value");
      });
      expect(shown(dom.container)).toBe("value off 100");
    } finally {
      await dom.dispose();
    }
  });

  test("a token outside the control's choices reads as its default", async () => {
    const memory = createPresentationMemory({ order: "random", numbers: "yes", zoom: "130" });
    const dom = await mountReactDom(<Controls memory={memory} />);
    try {
      expect(shown(dom.container)).toBe("plan off 100");
    } finally {
      await dom.dispose();
    }
  });

  test("decodes only a canonical whole number within its bounds", () => {
    const bounds = { minimum: 80, maximum: 120 };
    expect(decodePresentationInteger("80", bounds)).toBe(80);
    expect(decodePresentationInteger("120", bounds)).toBe(120);
    for (const token of [null, "", "079", "79", "121", "1e2", "100.0", "-90", " 90", "0x5A"]) {
      expect(decodePresentationInteger(token, bounds)).toBeNull();
    }
  });

  test("a scope reads and writes only its own names, as one stable object", () => {
    const root = createPresentationMemory({ "parquet.quick-look.metric": "records", "csv.probe.metric": "rows" });
    const parquet = scopePresentationMemory(root, "parquet.quick-look");
    expect(scopePresentationMemory(root, "parquet.quick-look")).toBe(parquet);
    expect(scopePresentationMemory(createPresentationMemory(), "parquet.quick-look")).not.toBe(parquet);
    expect(parquet.read("metric")).toBe("records");
    parquet.remember("metric", "leaves");
    expect(root.read("parquet.quick-look.metric")).toBe("leaves");
    expect(root.read("csv.probe.metric")).toBe("rows");
    let heard = 0;
    const stop = parquet.subscribe(() => {
      heard += 1;
    });
    root.remember("csv.probe.metric", "rows");
    expect(heard).toBe(0);
    root.remember("csv.probe.metric", "bytes");
    expect(heard).toBe(1);
    stop();
  });
});
