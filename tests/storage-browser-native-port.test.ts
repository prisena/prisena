import { expect, test } from "bun:test";
import { Channel } from "@tauri-apps/api/core";
import { nativeStorageBrowserPort } from "../src/api/nativeInspectorApi";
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
