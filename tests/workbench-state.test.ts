import { describe, expect, test } from "bun:test";
import type { WorkbenchLayoutState } from "../src/generated/wire/types";
import { createWorkbenchLayout } from "../src/workbenchLayout";
import {
  PRESENTATION_CHOICE_WRITE_DELAY_MS,
  WORKBENCH_LAYOUT_WRITE_DELAY_MS,
  WORKBENCH_PRESENTATION,
  createBrowserMockWorkbenchStateBridge,
  flushWorkbenchState,
  loadWorkbenchState,
  rememberWorkbenchLayout,
  rememberedWorkbenchLayout,
  resetWorkbenchStateForTests,
  workbenchPresentationMemory,
  type WorkbenchStateBridge,
} from "../src/workbenchState";
import { applyLayout, movePanel, toggleRegion } from "./workbenchLayoutFixtures";

/**
 * The window's side of the Workbench State Document (ADR-0173): read once,
 * a layout handed back after the reader pauses, choices applied at once and
 * heard from other windows.
 */

function fakeBridge(read: () => Promise<unknown>) {
  const layouts: WorkbenchLayoutState[] = [];
  const choices: [string, string | null][] = [];
  const reads = { count: 0 };
  let receive: ((payload: unknown) => void) | null = null;
  const acknowledgements: (() => void)[] = [];
  let holdAcknowledgements = false;
  const bridge: WorkbenchStateBridge = {
    read: () => {
      reads.count += 1;
      return read();
    },
    rememberLayout: async (layout) => {
      layouts.push(layout);
    },
    rememberChoice: (key, choice) => {
      choices.push([key, choice]);
      if (!holdAcknowledgements) return Promise.resolve();
      return new Promise<void>((resolve) => acknowledgements.push(resolve));
    },
    listen: async (next) => {
      receive = next;
      return () => {
        receive = null;
      };
    },
  };
  return {
    bridge,
    layouts,
    choices,
    reads,
    emit: (payload: unknown) => receive?.(payload),
    listening: () => receive !== null,
    hold: () => {
      holdAcknowledgements = true;
    },
    acknowledge: async () => {
      for (const resolve of acknowledgements.splice(0)) resolve();
      for (let turn = 0; turn < 4; turn += 1) await Promise.resolve();
    },
  };
}

const settle = async () => {
  for (let turn = 0; turn < 8; turn += 1) await Promise.resolve();
};

const remembered = applyLayout(createWorkbenchLayout(), movePanel("right"), toggleRegion("primarySidebar"));

describe("Workbench state", () => {
  test("reads the remembered layout and choices once per window", async () => {
    const fake = fakeBridge(async () => ({
      layout: remembered,
      presentation: { "workbench.plan-map.zoom": "110", "parquet.quick-look.metric": "records" },
    }));
    resetWorkbenchStateForTests(fake.bridge);
    const loading = loadWorkbenchState();
    expect(loadWorkbenchState()).toBe(loading);
    await loading;
    expect(fake.reads.count).toBe(1);
    expect(rememberedWorkbenchLayout()).toEqual(remembered);
    expect(WORKBENCH_PRESENTATION.read("plan-map.zoom")).toBe("110");
    expect(workbenchPresentationMemory.read("parquet.quick-look.metric")).toBe("records");
    await settle();
    expect(fake.listening()).toBe(true);
  });

  test("starts from the defaults when the document is malformed, refused or slow", async () => {
    for (const read of [
      async () => ({ layout: "everything", presentation: {} }),
      async () => ({ layout: null }),
      () => Promise.reject(new Error("workbenchStateUnavailable")),
    ]) {
      const fake = fakeBridge(read);
      resetWorkbenchStateForTests(fake.bridge);
      await loadWorkbenchState();
      expect(rememberedWorkbenchLayout()).toBeNull();
      expect(WORKBENCH_PRESENTATION.read("plan-map.zoom")).toBeNull();
    }

    const slow = fakeBridge(() => new Promise(() => {}));
    resetWorkbenchStateForTests(slow.bridge);
    const started = performance.now();
    await loadWorkbenchState({ timeoutMs: 20 });
    expect(performance.now() - started).toBeLessThan(1_000);
    expect(rememberedWorkbenchLayout()).toBeNull();
  });

  test("reads schema 5's eight Views, and refuses a layout naming the retired Run Result View", async () => {
    // The Host reads a schema 1 to 4 document as schema 5 before any window
    // sees it (crates/prisena-core); a view still naming `runResult` is no
    // schema 5 layout, so the window starts from the defaults.
    const retired = {
      ...remembered,
      regions: { ...remembered.regions, bottomPanel: { ...remembered.regions.bottomPanel,
        views: [...remembered.regions.bottomPanel.views, "runResult"], activeViewId: "runResult" } },
      viewSizes: { ...remembered.viewSizes, runResult: 240 },
    };
    for (const layout of [retired, { ...remembered, viewSizes: { runResult: 240 } }]) {
      const fake = fakeBridge(async () => ({ layout, presentation: { "workbench.plan-map.zoom": "110" } }));
      resetWorkbenchStateForTests(fake.bridge);
      await loadWorkbenchState();
      expect(rememberedWorkbenchLayout()).toBeNull();
      expect(WORKBENCH_PRESENTATION.read("plan-map.zoom")).toBeNull();
    }
    const current = fakeBridge(async () => ({ layout: remembered, presentation: {} }));
    resetWorkbenchStateForTests(current.bridge);
    await loadWorkbenchState();
    const views = Object.values(rememberedWorkbenchLayout()!.regions).flatMap((region) => region.views);
    expect(views).toHaveLength(8);
    expect(views).toContain("runResults");
    expect(views).toContain("planOperator");
    expect(views).not.toContain("runResult");
  });

  test("hands a layout back once the reader pauses, and never repeats one", async () => {
    const fake = fakeBridge(async () => ({ layout: remembered, presentation: {} }));
    resetWorkbenchStateForTests(fake.bridge);
    await loadWorkbenchState();

    // The layout it started from is already what is remembered.
    rememberWorkbenchLayout(remembered);
    flushWorkbenchState();
    expect(fake.layouts).toEqual([]);

    const dragged = applyLayout(remembered, { type: "region.resize", region: "secondarySidebar", requestedSize: 300 });
    const settled = applyLayout(dragged, { type: "region.resize", region: "secondarySidebar", requestedSize: 320 });
    rememberWorkbenchLayout(dragged);
    rememberWorkbenchLayout(settled);
    expect(fake.layouts).toEqual([]);
    await Bun.sleep(WORKBENCH_LAYOUT_WRITE_DELAY_MS + 50);
    expect(fake.layouts).toEqual([settled]);
    // A window that starts later in this realm starts from it.
    expect(rememberedWorkbenchLayout()).toEqual(settled);

    rememberWorkbenchLayout(settled);
    flushWorkbenchState();
    expect(fake.layouts).toHaveLength(1);
  });

  test("applies a choice at once and sends the last of a run of them", async () => {
    const fake = fakeBridge(async () => ({ layout: null, presentation: {} }));
    resetWorkbenchStateForTests(fake.bridge);
    await loadWorkbenchState();
    let heard = 0;
    const stop = workbenchPresentationMemory.subscribe(() => {
      heard += 1;
    });
    try {
      WORKBENCH_PRESENTATION.remember("plan-map.fit-width", "on");
      WORKBENCH_PRESENTATION.remember("plan-map.fit-width", "on");
      WORKBENCH_PRESENTATION.remember("plan-map.zoom", "90");
      WORKBENCH_PRESENTATION.remember("plan-map.zoom", "120");
      expect(heard).toBe(3);
      expect(WORKBENCH_PRESENTATION.read("plan-map.zoom")).toBe("120");
      expect(fake.choices).toEqual([]);
      flushWorkbenchState();
      expect(fake.choices).toEqual([
        ["workbench.plan-map.fit-width", "on"],
        ["workbench.plan-map.zoom", "120"],
      ]);
      WORKBENCH_PRESENTATION.remember("plan-map.zoom", null);
      flushWorkbenchState();
      expect(fake.choices.at(-1)).toEqual(["workbench.plan-map.zoom", null]);
      expect(WORKBENCH_PRESENTATION.read("plan-map.zoom")).toBeNull();
    } finally {
      stop();
    }
  });

  test("a run of one choice never holds back another", async () => {
    const fake = fakeBridge(async () => ({ layout: null, presentation: {} }));
    resetWorkbenchStateForTests(fake.bridge);
    await loadWorkbenchState();
    workbenchPresentationMemory.remember("parquet.quick-look.metric", "records");
    // A rail drag remembers its width on every pointer move.
    for (let step = 0; step < 6; step += 1) {
      WORKBENCH_PRESENTATION.remember("data-tool.metadata-width", String(240 + step * 10));
      await Bun.sleep(PRESENTATION_CHOICE_WRITE_DELAY_MS / 2);
    }
    expect(fake.choices).toEqual([["parquet.quick-look.metric", "records"]]);
    await Bun.sleep(PRESENTATION_CHOICE_WRITE_DELAY_MS + 50);
    expect(fake.choices).toEqual([
      ["parquet.quick-look.metric", "records"],
      ["workbench.data-tool.metadata-width", "290"],
    ]);
  });

  test("an Editor Window starts from the layout its owner requests now, as its own copy", async () => {
    const fake = fakeBridge(async () => ({ layout: remembered, presentation: {} }));
    resetWorkbenchStateForTests(fake.bridge);
    await loadWorkbenchState();
    const owned = applyLayout(remembered, movePanel("bottom"));
    let offered: unknown = owned;
    const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
    Object.defineProperty(globalThis, "window", {
      configurable: true,
      value: {
        location: { hash: "#editor-window=editor-1&warm" },
        opener: {
          __prisenaEditorWindows: {
            workbenchLayout: (id: string) => (id === "editor-1" ? offered : null),
          },
        },
      },
    });
    try {
      // Not what this realm read when the warm window was prepared.
      expect(rememberedWorkbenchLayout()).toEqual(owned);
      expect(rememberedWorkbenchLayout()).not.toBe(owned);
      offered = null;
      expect(rememberedWorkbenchLayout()).toBeNull();
      // A layout that is not one is never handed on; this realm's read stands in.
      offered = { regions: "everything" };
      expect(rememberedWorkbenchLayout()).toEqual(remembered);
      // So does it where no owner can be asked at all, such as a window
      // without a location while the Shell renders on the server.
      Object.defineProperty(globalThis, "window", { configurable: true, value: { matchMedia: () => null } });
      expect(rememberedWorkbenchLayout()).toEqual(remembered);
    } finally {
      if (previous) Object.defineProperty(globalThis, "window", previous);
      else Reflect.deleteProperty(globalThis, "window");
    }
  });

  test("hears another window's choice, but never over one of its own still on the way", async () => {
    const fake = fakeBridge(async () => ({ layout: null, presentation: {} }));
    resetWorkbenchStateForTests(fake.bridge);
    await loadWorkbenchState();
    await settle();
    let heard = 0;
    const stop = workbenchPresentationMemory.subscribe(() => {
      heard += 1;
    });
    try {
      const key = "parquet.quick-look.metric";
      fake.emit({ key, choice: "records" });
      expect(workbenchPresentationMemory.read(key)).toBe("records");
      expect(heard).toBe(1);
      // Malformed payloads are not choices.
      fake.emit({ key: "Not A Key", choice: "records" });
      fake.emit({ key, choice: "records", extra: true });
      expect(heard).toBe(1);

      // Unsent: the echo of an older choice cannot overwrite it.
      workbenchPresentationMemory.remember(key, "leaves");
      fake.emit({ key, choice: "bytes" });
      expect(workbenchPresentationMemory.read(key)).toBe("leaves");

      // Sent but unacknowledged: still this window's.
      fake.hold();
      flushWorkbenchState();
      fake.emit({ key, choice: "bytes" });
      expect(workbenchPresentationMemory.read(key)).toBe("leaves");

      // Acknowledged: the next window's choice applies.
      await fake.acknowledge();
      fake.emit({ key, choice: "bytes" });
      expect(workbenchPresentationMemory.read(key)).toBe("bytes");
      fake.emit({ key, choice: null });
      expect(workbenchPresentationMemory.read(key)).toBeNull();
    } finally {
      stop();
    }
  });

  test("keeps the Browser Mock's document for the page only", async () => {
    const bridge = createBrowserMockWorkbenchStateBridge();
    expect(await bridge.read()).toEqual({ layout: null, presentation: {} });
    await bridge.rememberLayout(remembered);
    await bridge.rememberChoice("workbench.metric-profile.sort", "valueDescending");
    await bridge.rememberChoice("workbench.plan-map.zoom", "90");
    await bridge.rememberChoice("workbench.plan-map.zoom", null);
    expect(await bridge.read()).toEqual({
      layout: remembered,
      presentation: { "workbench.metric-profile.sort": "valueDescending" },
    });
    // A fresh realm starts empty: nothing persists across a reload.
    expect(await createBrowserMockWorkbenchStateBridge().read()).toEqual({ layout: null, presentation: {} });
  });
});
