import { expect, test } from "bun:test";
import { Channel } from "@tauri-apps/api/core";
import { nativeStorageBrowserPort, nativeStorageBrowserEnabled, nativeStorageBrowserOptInEnabled } from "../src/api/nativeInspectorApi";
import type { BrowserObserveRequest } from "../src/generated/wire/types";
import { complete, entry, event } from "./workspace-browser-fixtures";

test("one native port keeps independent Tauri stream indices and resolves native refusals", async () => {
  const original = Object.getOwnPropertyDescriptor(globalThis, "window");
  const callbacks = new Map<number, (message: unknown) => void>();
  const calls: { command: string; args: Record<string, unknown> }[] = [];
  let callbackId = 0;
  let failTransport = false;
  const refusal = { kind: "sequenced", requestSequence: 4, outcome: { kind: "refused", refusal: { kind: "ownerEpochGone" } } };
  Object.defineProperty(globalThis, "window", { configurable: true, value: {
    __TAURI_INTERNALS__: {
      transformCallback(callback: (message: unknown) => void) { callbacks.set(++callbackId, callback); return callbackId; },
      unregisterCallback(id: number) { callbacks.delete(id); },
      async invoke(command: string, args: Record<string, unknown>) {
        if (failTransport) throw new Error("bridge failed");
        calls.push({ command, args });
        return command === "storage_browser_receipt_received" ? true : refusal;
      },
    },
  } });
  const port = nativeStorageBrowserPort();
  const received: unknown[] = [];
  const unsubscribe = port.subscribe((payload) => received.push(payload));
  try {
    expect(nativeStorageBrowserPort()).toBe(port);
    const request: BrowserObserveRequest = {
      requestSequence: 1, root: "root-a", directory: { kind: "root" },
      interest: "visibleDirectory", activation: "preserveActivation",
      query: { sort: "sourceOrder" }, freshness: "cachedAllowed", windowRows: 50,
      pins: { selected: [], expanded: [] },
    };
    await port.observe(request);
    await port.observe({ ...request, requestSequence: 2 });
    const first = calls[0].args.onEvent;
    const second = calls[1].args.onEvent;
    expect(first).toBeInstanceOf(Channel);
    expect(second).toBeInstanceOf(Channel);
    if (!(first instanceof Channel) || !(second instanceof Channel)) throw new Error("missing Channel");
    expect(first.id).not.toBe(second.id);
    callbacks.get(first.id)!({ index: 0, message: event("lease-a", 1, 1, complete([entry("a")])) });
    callbacks.get(second.id)!({ index: 0, message: event("lease-b", 1, 1, complete([entry("b")])) });
    await port.observe({ ...request, requestSequence: 3, existing: { lease: "lease-a", epoch: 1 }, directory: { kind: "existingObservation" }, activation: "activateForBrowsing" });
    expect(calls[2].command).toBe("storage_browser_gesture");
    expect(calls[2].args.onEvent).toBeNull();
    callbacks.get(first.id)!({ index: 1, message: event("lease-a", 1, 2, complete([entry("c")])) });
    expect(received).toHaveLength(3);
    expect(await port.release({ requestSequence: 4, view: { lease: "lease-a", epoch: 1 } })).toEqual(refusal);
    await port.received?.({ lease: "lease-a", epoch: 1 });
    expect(calls.at(-1)?.command).toBe("storage_browser_receipt_received");
    failTransport = true;
    await expect(port.release({ requestSequence: 5, view: { lease: "lease-a", epoch: 1 } })).rejects.toThrow("bridge failed");
  } finally {
    unsubscribe();
    if (original) Object.defineProperty(globalThis, "window", original);
    else Reflect.deleteProperty(globalThis, "window");
  }
});

test("a failed native mode read is retried by the next caller", async () => {
  const original = Object.getOwnPropertyDescriptor(globalThis, "window"); let calls = 0;
  Object.defineProperty(globalThis, "window", { configurable: true, value: { __TAURI_INTERNALS__: {
    async invoke(command: string) { expect(command).toBe("storage_browser_enabled"); if (++calls === 1) throw new Error("bridge unavailable"); return false; },
  } } });
  try {
    await expect(nativeStorageBrowserEnabled()).rejects.toThrow("bridge unavailable");
    expect(await nativeStorageBrowserEnabled()).toBe(false);
    expect(calls).toBe(2);
    expect(await nativeStorageBrowserEnabled()).toBe(false);
    expect(calls).toBe(2);
  } finally { if (original) Object.defineProperty(globalThis, "window", original); else Reflect.deleteProperty(globalThis, "window"); }
});

test("protocol opt-in is read separately, validated and retried after failure", async () => {
  const original = Object.getOwnPropertyDescriptor(globalThis, "window");
  let calls = 0;
  Object.defineProperty(globalThis, "window", { configurable: true, value: { __TAURI_INTERNALS__: {
    async invoke(command: string) {
      expect(command).toBe("storage_browser_opt_in_enabled");
      return ++calls === 1 ? "true" : false;
    },
  } } });
  try {
    await expect(nativeStorageBrowserOptInEnabled()).rejects.toThrow("Storage Browser protocol selection must be boolean");
    expect(await nativeStorageBrowserOptInEnabled()).toBe(false);
    expect(await nativeStorageBrowserOptInEnabled()).toBe(false);
    expect(calls).toBe(2);
  } finally {
    if (original) Object.defineProperty(globalThis, "window", original);
    else Reflect.deleteProperty(globalThis, "window");
  }
});

test("two lost confirmations expose Retry on that lease and preserve release", async () => {
  const { createStorageBrowserController, STORAGE_BROWSER_ROOT } = await import("../src/workbench/useStorageBrowser");
  const { flattenStorageBrowser } = await import("../src/components/explorer/storageBrowserRows");
  const { settle } = await import("./workspace-browser-port");
  const original = Object.getOwnPropertyDescriptor(globalThis, "window");
  const callbacks = new Map<number, (event: unknown) => void>(); const streams = new Map<string, Channel<unknown>>();
  let nextCallback = 0; let observed = 0; let confirmations = 0; const releases: string[] = [];
  Object.defineProperty(globalThis, "window", { configurable: true, value: { __TAURI_INTERNALS__: {
    transformCallback(callback: (event: unknown) => void) { callbacks.set(++nextCallback, callback); return nextCallback; },
    unregisterCallback(id: number) { callbacks.delete(id); },
    async invoke(command: string, args: Record<string, unknown>) {
      if (command === "storage_browser_receipt_received") {
        if (++confirmations <= 2) throw new Error("confirmation transport lost");
        const view = args.view as { lease: string; epoch: number };
        const channel = streams.get(view.lease)!;
        callbacks.get(channel.id)!({ index: 0, message: event(view.lease, view.epoch, 1, complete([entry("ready")])) });
        return true;
      }
      const request = args.request as BrowserObserveRequest & { view: { lease: string; epoch: number }; sequence: number };
      let outcome: unknown;
      if (command === "storage_browser_observe" || command === "storage_browser_gesture") {
        const view = { lease: `confirmation-${++observed}`, epoch: 1 };
        expect(args.onEvent).toBeInstanceOf(Channel); streams.set(view.lease, args.onEvent as Channel<unknown>);
        outcome = { kind: "observed", view };
      } else if (command === "storage_browser_release") {
        releases.push(request.view.lease); outcome = { kind: "released" };
      } else outcome = { kind: "acknowledged", view: request.view, sequence: request.sequence };
      return { kind: "sequenced", requestSequence: request.requestSequence, outcome };
    },
  } } });
  const port = nativeStorageBrowserPort(); const previousReporter = port.reportError; port.reportError = () => {};
  const controller = createStorageBrowserController({ port, rootId: "root-confirmation", windowRows: 50 });
  try {
    controller.start(); await settle(); await settle();
    expect(confirmations).toBe(2);
    expect(controller.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)?.failure).toEqual({ kind: "transport" });
    const rows = flattenStorageBrowser(controller.getSnapshot());
    expect(rows.some(row => row.kind === "action" && row.action === "retry" && row.failure?.message === "storageBrowser.failure.transport")).toBe(true);
    controller.retry(STORAGE_BROWSER_ROOT); await settle(); await settle();
    expect(releases).toContain("confirmation-1");
    expect(observed).toBe(2);
    expect(controller.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)?.projection?.view?.order).toEqual(["ready"]);
  } finally {
    controller.dispose(); await settle(); port.reportError = previousReporter;
    if (original) Object.defineProperty(globalThis, "window", original); else Reflect.deleteProperty(globalThis, "window");
  }
});
