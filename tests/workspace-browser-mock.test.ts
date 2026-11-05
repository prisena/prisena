import { describe, expect, test } from "bun:test";
import type { BrowserCommandReceipt } from "../src/generated/wire/types";
import { createStorageBrowserMockPort, storageBrowserPreviewPort, type StorageBrowserMockScenario } from "../src/workbench/storageBrowserMock";
import {
  childDirectoryKey,
  createStorageBrowserController,
  STORAGE_BROWSER_ROOT,
  type StorageBrowserController,
  type StorageBrowserPort,
} from "../src/workbench/useStorageBrowser";
import { decodeBrowserEvent } from "../src/workbench/storageBrowserWire";
import { projectionRows } from "../src/workbench/workspaceBrowserReducer";
import { settle } from "./workspace-browser-port";

/**
 * The Browser Mock driven through the real controller with its timers stepped
 * by hand. Presentation evidence only: it shows the mock speaks the generated
 * protocol and that the controller never earns a refusal from it.
 */
function harness(scenario: StorageBrowserMockScenario = "default") {
  const queue: (() => void)[] = [];
  const mock = createStorageBrowserMockPort({ scenario, schedule: (run) => { queue.push(run); }, now: () => 1_700_000_000_000 });
  const refusals: string[] = [];
  const events: unknown[] = [];
  const watch = (receipt: unknown) => {
    const value = receipt as BrowserCommandReceipt;
    if (value.kind === "sequenced" && value.outcome.kind === "refused") refusals.push(value.outcome.refusal.kind);
    return receipt;
  };
  const port: StorageBrowserPort = {
    observe: async (request) => watch(await mock.observe(request)),
    advance: async (request) => watch(await mock.advance(request)),
    release: async (request) => watch(await mock.release(request)),
    acknowledge: async (request) => watch(await mock.acknowledge(request)),
    reset: async (request) => watch(await mock.reset(request)),
    subscribe: (listener) => mock.subscribe((payload) => {
      events.push(payload);
      listener(payload);
    }),
  };
  const controller = createStorageBrowserController({ port, rootId: "mock-root-7dd4", windowRows: 50 });
  /** Deliver everything the mock has scheduled, bounded so a live directory cannot loop. */
  const run = async (steps = 200) => {
    await settle();
    for (let step = 0; step < steps && queue.length > 0; step += 1) {
      queue.shift()!();
      await settle();
    }
  };
  return { controller, refusals, events, run };
}

function names(controller: StorageBrowserController, key = STORAGE_BROWSER_ROOT) {
  const projection = controller.getSnapshot().directories.get(key)?.projection;
  return projection ? projectionRows(projection).map((row) => row.name.display) : [];
}

function idOf(controller: StorageBrowserController, name: string, key = STORAGE_BROWSER_ROOT) {
  const projection = controller.getSnapshot().directories.get(key)!.projection!;
  return projectionRows(projection).find((row) => row.name.display === name)!.displayId;
}

describe("the Browser Mock's Storage Browser", () => {
  test("is the default development presentation port", () => {
    expect(storageBrowserPreviewPort()).not.toBeNull();
  });

  test("lists the Root in source order with generated, valid events and earns no refusal", async () => {
    const { controller, refusals, events, run } = harness();
    controller.start();
    await run();
    expect(names(controller)).toEqual([
      "archive", "fhv_tripdata_2025-12.parquet", "large", "limited", "live", "locked", "notes.txt",
      "prisena-demo.parquet", "server", "unordered",
    ]);
    for (const payload of events) expect(() => decodeBrowserEvent(payload)).not.toThrow();
    expect(refusals).toEqual([]);
    controller.dispose();
  });

  test("pages a large folder in a bounded window, evicting and relocating", async () => {
    const { controller, refusals, run } = harness();
    controller.start();
    await run();
    controller.toggleDirectory(STORAGE_BROWSER_ROOT, idOf(controller, "large"));
    await run();
    const key = childDirectoryKey(STORAGE_BROWSER_ROOT, idOf(controller, "large"));
    expect(names(controller, key)).toHaveLength(50);
    for (let page = 0; page < 5; page += 1) {
      controller.showMore(key);
      await run();
    }
    const shown = names(controller, key);
    // The window never exceeds the mock's retained limit, however far it pages.
    expect(shown).toHaveLength(150);
    expect(shown[0]).toBe("part-00150.parquet");
    expect(controller.getSnapshot().directories.get(key)?.projection?.status?.navigation.anchor).toBeDefined();
    controller.showEarlier(key);
    await run();
    expect(names(controller, key)[0]).toBe("part-00100.parquet");
    expect(refusals).toEqual([]);
    controller.dispose();
  });

  test("shows an unordered folder after its segmented snapshot ends", async () => {
    const { controller, refusals, run } = harness();
    controller.start();
    await run();
    controller.toggleDirectory(STORAGE_BROWSER_ROOT, idOf(controller, "unordered"));
    await run();
    const key = childDirectoryKey(STORAGE_BROWSER_ROOT, idOf(controller, "unordered"));
    expect(names(controller, key)).toHaveLength(30);
    expect(controller.getSnapshot().directories.get(key)?.projection?.status?.navigation.comparator).toBe("noGlobalOrder");
    expect(refusals).toEqual([]);
    controller.dispose();
  });

  test("answers a ResetRequired once and keeps the listing through the new epoch", async () => {
    const { controller, refusals, run } = harness("reset");
    controller.start();
    await run();
    const projection = controller.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)!.projection!;
    expect(projection.epoch).toBe(2);
    expect(projection.reset).toBeNull();
    expect(names(controller)).toHaveLength(10);
    expect(refusals).toEqual([]);
    controller.dispose();
  });

  test("keeps an edited Root waiting for a browsing gesture, then reconnects", async () => {
    const { controller, run } = harness("rebinding");
    controller.start();
    await run();
    const root = () => controller.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)!.projection!.status!.root;
    expect(root()).toEqual({ kind: "rebinding", phase: "awaitingActivation" });
    // The old projection stays readable meanwhile.
    expect(names(controller)).toHaveLength(10);
    controller.reconnect();
    await run();
    expect(root()).toEqual({ kind: "active" });
    controller.dispose();
  });
});

describe("a lost observation replayed against the mock's request ledger", () => {
  test("recovers when a later command was aligned onto the lost request's number", async () => {
    const queue: (() => void)[] = [];
    const mock = createStorageBrowserMockPort({ schedule: (run) => { queue.push(run); }, now: () => 1_700_000_000_000 });
    // The bridge loses the first child observation on both attempts, before
    // it reaches native: native never sees that sequence.
    let drops = 2;
    const refusals: string[] = [];
    const port: StorageBrowserPort = {
      observe: async (request) => {
        if (request.directory.kind === "entry" && drops > 0) {
          drops -= 1;
          throw new Error("the bridge lost the request");
        }
        const receipt = await mock.observe(request) as BrowserCommandReceipt;
        if (receipt.kind === "sequenced" && receipt.outcome.kind === "refused") refusals.push(receipt.outcome.refusal.kind);
        return receipt;
      },
      advance: (request) => mock.advance(request),
      release: (request) => mock.release(request),
      acknowledge: (request) => mock.acknowledge(request),
      reset: (request) => mock.reset(request),
      subscribe: (listener) => mock.subscribe(listener),
    };
    const controller = createStorageBrowserController({ port, rootId: "mock-root-7dd4", windowRows: 50 });
    const run = async () => {
      await settle();
      for (let step = 0; step < 200 && queue.length > 0; step += 1) {
        queue.shift()!();
        await settle();
      }
    };
    controller.start();
    await run();
    const archive = idOf(controller, "archive");
    const key = childDirectoryKey(STORAGE_BROWSER_ROOT, archive);
    controller.toggleDirectory(STORAGE_BROWSER_ROOT, archive);
    await run();
    // The child failed; the Root's pin update was realigned onto its number.
    expect(controller.getSnapshot().directories.get(key)?.failure).toEqual({ kind: "transport" });
    expect(refusals).toEqual(["sequenceOutOfOrder"]);
    controller.retry(key);
    await run();
    // The replay meets that other request (PayloadConflict) and observes anew.
    expect(refusals).toEqual(["sequenceOutOfOrder", "payloadConflict"]);
    expect(controller.getSnapshot().directories.get(key)?.phase).toBe("observed");
    expect(names(controller, key)).toEqual(["2025", "README.txt"]);
    controller.dispose();
  });
});
