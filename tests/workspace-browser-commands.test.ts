import { describe, expect, test } from "bun:test";
import {
  commandChannel,
  MAX_QUEUED_COMMANDS,
  MAX_QUEUED_CONTROL_COMMANDS,
  type QueuedCommand,
  type StorageBrowserPort,
} from "../src/workbench/storageBrowserCommands";
import {
  createStorageBrowserController,
  STORAGE_BROWSER_ROOT,
  type StorageBrowserController,
} from "../src/workbench/useStorageBrowser";
import { complete, entry, event, segmented, status, statusEvent, withNavigation } from "./workspace-browser-fixtures";
import { gatedPort, scriptedPort, settle } from "./workspace-browser-port";

function controllerOn(port: StorageBrowserPort, rootId: string): StorageBrowserController {
  const controller = createStorageBrowserController({ port, rootId, windowRows: 50 });
  controller.start();
  return controller;
}

async function drain() {
  for (let round = 0; round < 4; round += 1) await settle();
}

describe("the Storage Browser command channel under backpressure (P1-1)", () => {
  test("a full queue refuses without settling; a refused update or reset waits for room instead of re-entering", async () => {
    const native = scriptedPort();
    const transport = gatedPort(native.port);
    const first = controllerOn(transport.port, "root-a");
    await settle();
    native.emit(event("lease-1", 1, 1, complete([entry("f1", "a.parquet"), entry("f2", "b.parquet")])));
    await drain();
    // A stuck bridge, and more observations than the data class holds.
    transport.close();
    const others = Array.from({ length: MAX_QUEUED_COMMANDS + 20 }, (_, index) => controllerOn(transport.port, `root-${index}`));
    const channel = commandChannel(transport.port);
    expect(channel.queued()).toBe(MAX_QUEUED_COMMANDS);
    // Formerly each refusal settled at once, re-entered reconcile and queued again
    // until the stack overflowed. Now the update waits; a gap's reset queues in
    // the reserved control room.
    expect(() => {
      first.focusEntry({ directoryKey: STORAGE_BROWSER_ROOT, displayId: "f2" });
      first.select(STORAGE_BROWSER_ROOT, "f2", "replace");
      native.emit(event("lease-1", 1, 5, statusEvent({ epoch: 1, sequence: 1 })));
    }).not.toThrow();
    await settle();
    expect(channel.queued()).toBeLessThanOrEqual(MAX_QUEUED_COMMANDS + MAX_QUEUED_CONTROL_COMMANDS);
    transport.open();
    await drain();
    // Every observation left once room appeared, and so did the update and the reset.
    const roots = native.of("observe").filter((call) => call.request.directory.kind === "root");
    expect(roots).toHaveLength(others.length + 1);
    expect(new Set(roots.map((call) => call.request.root)).size).toBe(others.length + 1);
    const update = native.of("observe").find((call) => call.request.existing?.lease === "lease-1");
    expect(update?.request.pins.focus).toBe("f2");
    expect(update?.request.pins.selected).toEqual(["f2"]);
    expect(native.of("reset").map((call) => call.request.view.lease)).toEqual(["lease-1"]);
    for (const controller of [first, ...others]) controller.dispose();
  });

  test("commands their owners no longer need are dropped to make room, releasing their bookkeeping", async () => {
    const native = scriptedPort();
    const transport = gatedPort(native.port);
    transport.close();
    const many = Array.from({ length: MAX_QUEUED_COMMANDS + 1 }, (_, index) => controllerOn(transport.port, `root-${index}`));
    for (const controller of many) controller.dispose();
    // The disposed controllers' queued observations are stale: a newcomer is
    // queued in their place rather than refused.
    const late = controllerOn(transport.port, "root-late");
    expect(commandChannel(transport.port).queued()).toBe(1);
    transport.open();
    await drain();
    // Only the one already in flight and the newcomer reached native; the
    // unwanted lease the in-flight one created is released at once.
    expect(native.of("observe").map((call) => call.request.root)).toEqual(["root-0", "root-late"]);
    expect(native.of("release").map((call) => call.request.view.lease)).toEqual(["lease-1"]);
    native.emit(event("lease-2", 1, 1, complete([entry("f1", "a.parquet")])));
    await drain();
    expect(late.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)?.projection?.view?.order).toEqual(["f1"]);
    late.dispose();
  });
});

describe("owner failures never stall the stream", () => {
  function reporting() {
    const native = scriptedPort();
    const errors: string[] = [];
    const port: StorageBrowserPort = {
      ...native.port,
      reportError: (error) => { errors.push(error instanceof Error ? error.message : String(error)); },
    };
    return { native, port, errors, channel: commandChannel(port) };
  }

  function release(build: QueuedCommand["build"], log: string[]): QueuedCommand {
    return {
      kind: "release",
      control: true,
      build,
      settle: (result) => { log.push(`settled:${result.kind}`); },
      stale: () => false,
      discard: () => { log.push("discarded"); },
    };
  }

  test("a waiter that throws does not leave the others blocked (P2-1)", async () => {
    const { channel, errors } = reporting();
    const woken: string[] = [];
    channel.whenRoom(false, () => { throw new Error("first waiter failed"); });
    channel.whenRoom(false, () => { woken.push("second"); });
    await settle();
    expect(woken).toEqual(["second"]);
    expect(errors).toEqual(["first waiter failed"]);
  });

  test("a build that throws spends no sequence, is discarded and the stream goes on (P2-2)", async () => {
    const { native, channel, errors } = reporting();
    const log: string[] = [];
    channel.enqueue(release(() => { throw new Error("build failed"); }, log));
    channel.enqueue(release((requestSequence) => ({
      kind: "release",
      request: { requestSequence, view: { lease: "lease-1", epoch: 1 } },
    }), log));
    await drain();
    expect(native.of("release").map((call) => call.request.requestSequence)).toEqual([1]);
    expect(log).toEqual(["discarded", "settled:receipt"]);
    expect(errors).toEqual(["build failed"]);
    expect(channel.nextSequence()).toBe(2);
  });
});

describe("a Show more the channel has no room for (P2-4)", () => {
  test("stays visibly busy and leaves once there is room", async () => {
    const native = scriptedPort();
    const transport = gatedPort(native.port);
    const browser = controllerOn(transport.port, "root-a");
    await settle();
    native.emit(event("lease-1", 1, 1, complete([entry("f1")], withNavigation(status(), { next: "cursor-1" }))));
    await drain();
    transport.close();
    const others = Array.from({ length: MAX_QUEUED_COMMANDS + 5 }, (_, index) => controllerOn(transport.port, `root-${index}`));
    browser.showMore(STORAGE_BROWSER_ROOT);
    await settle();
    expect(browser.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)?.advancing).toBe(true);
    transport.open();
    await drain();
    expect(native.of("advance").map((call) => call.request.intent)).toEqual([{ kind: "next", cursor: "cursor-1" }]);
    for (const controller of [browser, ...others]) controller.dispose();
  });
});

describe("advances whose request never leaves (P2-9)", () => {
  test("an advance whose cursor vanished before its turn clears its busy state at once", async () => {
    const native = scriptedPort();
    const transport = gatedPort(native.port);
    const browser = controllerOn(transport.port, "root-a");
    const other = controllerOn(transport.port, "root-b");
    await settle();
    native.emit(event("lease-1", 1, 1, complete([entry("f1")], withNavigation(status(), { next: "cursor-1" }))));
    await drain();
    // A release that settles without reconciling holds the stream.
    transport.close();
    other.dispose();
    browser.showMore(STORAGE_BROWSER_ROOT);
    // During a segmented snapshot the old view loses its cursor; neither event
    // is an acknowledgeable boundary, so nothing else is queued after the advance.
    const [begin] = segmented("lease-1", 1, 2, "s", [[entry("f2")]]);
    native.emit(begin, event("lease-1", 1, 3, statusEvent({ epoch: 1, sequence: 1 })));
    await settle();
    expect(browser.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)?.advancing).toBe(true);
    transport.open();
    await drain();
    expect(native.of("advance")).toEqual([]);
    expect(browser.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)?.advancing).toBe(false);
    browser.dispose();
  });
});

describe("an observation whose receipt was lost twice (P2-3)", () => {
  test("a retry asks native's replay window with the identical request, adopting the lease it created", async () => {
    const native = scriptedPort();
    native.script("observe", () => { throw new Error("lost"); });
    native.script("observe", () => { throw new Error("lost again"); });
    const browser = controllerOn(native.port, "root-a");
    await drain();
    const root = () => browser.getSnapshot().directories.get(STORAGE_BROWSER_ROOT);
    expect(root()?.failure).toEqual({ kind: "transport" });
    // Native had in fact created lease-7 under sequence 1.
    native.script("observe", (call) => native.sequenced(call.request.requestSequence,
      { kind: "observed", view: { lease: "lease-7", epoch: 1 } }));
    browser.retry(STORAGE_BROWSER_ROOT);
    await drain();
    const observes = native.of("observe").map((call) => call.request);
    expect(observes).toHaveLength(3);
    expect(observes[2]).toEqual(observes[0]);
    expect(observes[2].requestSequence).toBe(1);
    expect(root()?.phase).toBe("observed");
    native.emit(event("lease-7", 1, 1, complete([entry("f1")])));
    await drain();
    expect(root()?.projection?.lease).toBe("lease-7");
    browser.dispose();
  });

  test("a replay answered PayloadConflict observes anew instead of failing for good", async () => {
    const native = scriptedPort();
    native.script("observe", () => { throw new Error("lost"); });
    native.script("observe", () => { throw new Error("lost again"); });
    const browser = controllerOn(native.port, "root-a");
    await drain();
    // The lost request never arrived; its number now holds another request.
    native.script("observe", (call) => native.sequenced(call.request.requestSequence,
      { kind: "refused", refusal: { kind: "payloadConflict" } }));
    browser.retry(STORAGE_BROWSER_ROOT);
    await drain();
    const observes = native.of("observe").map((call) => call.request);
    expect(observes.map((request) => request.requestSequence)).toEqual([1, 1, 1, 2]);
    expect(observes[3].activation).toBe("activateForBrowsing");
    expect(browser.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)?.phase).toBe("observed");
    browser.dispose();
  });

  test("any other answer settles the replay: the request is never re-sent, the next retry observes anew", async () => {
    const native = scriptedPort();
    native.script("observe", () => { throw new Error("lost"); });
    native.script("observe", () => { throw new Error("lost again"); });
    const browser = controllerOn(native.port, "root-a");
    await drain();
    native.script("observe", (call) => native.sequenced(call.request.requestSequence,
      { kind: "refused", refusal: { kind: "invalidRequest" } }));
    browser.retry(STORAGE_BROWSER_ROOT);
    await drain();
    const root = () => browser.getSnapshot().directories.get(STORAGE_BROWSER_ROOT);
    expect(root()?.failure).toEqual({ kind: "refused", refusal: { kind: "invalidRequest" } });
    browser.retry(STORAGE_BROWSER_ROOT);
    await drain();
    const observes = native.of("observe").map((call) => call.request);
    expect(observes.map((request) => request.requestSequence)).toEqual([1, 1, 1, 2]);
    expect(root()?.phase).toBe("observed");
    browser.dispose();
  });

  test("when the window no longer holds that receipt, the retry observes anew under a new sequence", async () => {
    const native = scriptedPort();
    native.script("observe", () => { throw new Error("lost"); });
    native.script("observe", () => { throw new Error("lost again"); });
    const browser = controllerOn(native.port, "root-a");
    await drain();
    native.script("observe", (call) => native.sequenced(call.request.requestSequence,
      { kind: "refused", refusal: { kind: "retryWindowExpired" } }));
    browser.retry(STORAGE_BROWSER_ROOT);
    await drain();
    const observes = native.of("observe").map((call) => call.request);
    expect(observes.map((request) => request.requestSequence)).toEqual([1, 1, 1, 2]);
    expect(observes[3].activation).toBe("activateForBrowsing");
    expect(browser.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)?.phase).toBe("observed");
    browser.dispose();
  });
});

test("native preparation confirmation follows controller receipt installation", async () => {
  const native = scriptedPort();
  let controller: StorageBrowserController;
  const confirmed: string[] = [];
  const port: StorageBrowserPort = { ...native.port, async received(view) {
    expect(controller.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)?.projection?.lease).toBe(view.lease);
    confirmed.push(view.lease);
    native.emit(event(view.lease, view.epoch, 1, complete([entry("file", "a.parquet")])));
  } };
  controller = controllerOn(port, "root-a");
  await drain();
  expect(confirmed).toEqual(["lease-1"]);
  expect(controller.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)?.projection?.view?.order).toEqual(["file"]);
  controller.dispose();
});
