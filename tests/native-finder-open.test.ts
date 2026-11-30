import { describe, expect, spyOn, test } from "bun:test";
import { inspectorApi } from "../src/api";
import { createNativeInspectorApi } from "../src/api/nativeInspectorApi";
import { createFinderOpenReceiver } from "../src/nativeFinderOpen";
import { MAX_WINDOW_PENDING_OPENS } from "../src/shared/openPolicy";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer } from "../src/workbench/workspaceReducer";
import { workspaceHasOpenCapacity } from "../src/workbench/workspaceSelectors";
import { EMPTY_OPENING_TARGET } from "../src/workbench/workspaceState";
import { recordedDocument, recordedOverview } from "./documentFixtures";
import { acceptedLocalSource, createFakeHost } from "./nativeHostFake";
import { twoParquetPluginStore } from "./pluginRunFixtures";
import { driveWorkspaceSources } from "./workspaceFixtures";

const flush = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

function finderQueue(...pending: string[]) {
  const acknowledgements: (string | undefined)[] = [];
  let dropped = 0;
  return {
    push: (id: string) => pending.push(id),
    overflow: (count: number) => { dropped += count; },
    acknowledgements,
    async read(finished?: string) {
      acknowledgements.push(finished);
      if (finished !== undefined && finished === pending[0]) pending.shift();
      const state = { nextIntentId: pending[0] ?? null, dropped };
      dropped = 0;
      return state;
    },
  };
}

describe("Finder Open intake", () => {
  test("subscribes before reading, waits for startup, and continues after an individual failure", async () => {
    const queue = finderQueue("first", "second");
    const opened: string[] = [];
    const errors: unknown[] = [];
    const dropped: number[] = [];
    const failure = new Error("selection failed before native claim");
    let ready = false;
    let signalReady = () => {};
    let notify = () => {};
    const listener = Promise.withResolvers<() => void>();
    const receiver = createFinderOpenReceiver({
      owner: "workspace-2",
      isReady: () => ready,
      subscribeToReadiness(wake) { signalReady = wake; return () => {}; },
      listenPending(owner, wake) {
        expect(owner).toBe("workspace-2");
        notify = wake;
        return listener.promise;
      },
      read: queue.read,
      async open(id) {
        opened.push(id);
        if (id === "first") throw failure;
      },
      reportDropped: (count) => dropped.push(count),
      reportError: (error) => errors.push(error),
    });
    const disconnect = receiver.connect();
    try {
      notify();
      await flush();
      expect(queue.acknowledgements).toEqual([]);
      queue.overflow(2);
      listener.resolve(() => {});
      await flush();
      expect(queue.acknowledgements).toEqual([]);
      ready = true;
      signalReady();
      await flush();
      expect(opened).toEqual(["first", "second"]);
      expect(queue.acknowledgements).toEqual([undefined, "first", "second"]);
      expect(dropped).toEqual([2]);
      expect(errors).toEqual([failure]);

      queue.push("warm");
      notify();
      await flush();
      expect(opened).toEqual(["first", "second", "warm"]);
      expect(queue.acknowledgements.slice(3)).toEqual([undefined, "warm"]);
    } finally { disconnect(); }
  });

  test("finishes an in-flight attempt once when the effect reconnects", async () => {
    const queue = finderQueue("one", "two");
    const opened: string[] = [];
    const errors: unknown[] = [];
    const listeners: (() => void)[] = [];
    const unlistened: number[] = [];
    const first = Promise.withResolvers<void>();
    const receiver = createFinderOpenReceiver({
      owner: "main",
      isReady: () => true,
      subscribeToReadiness: () => () => {},
      async listenPending(_owner, wake) {
        const index = listeners.push(wake) - 1;
        return () => unlistened.push(index);
      },
      read: queue.read,
      async open(id) {
        opened.push(id);
        if (id === "one") await first.promise;
      },
      reportDropped: () => {},
      reportError: (error) => errors.push(error),
    });
    const disconnect = receiver.connect();
    await flush();
    expect(opened).toEqual(["one"]);

    disconnect();
    const reconnected = receiver.connect();
    try {
      listeners[0]!();
      listeners[1]!();
      await flush();
      expect(opened).toEqual(["one"]);
      expect(queue.acknowledgements).toEqual([undefined]);
      first.resolve();
      await flush();
      expect(opened).toEqual(["one", "two"]);
      expect(queue.acknowledgements).toEqual([undefined, "one", "two"]);
      expect(errors).toEqual([]);
    } finally { reconnected(); }
    expect(unlistened).toEqual([0, 1]);
  });

  test("keeps the head queued when the Workbench fills during the native read", async () => {
    const queue = finderQueue("one", "two");
    const opened: string[] = [];
    let workspace = createInspectorWorkspaceState();
    let firstRead = true;
    const receiver = createFinderOpenReceiver({
      owner: "main",
      isReady: () => workspaceHasOpenCapacity(workspace),
      subscribeToReadiness: () => () => {},
      async listenPending() { return () => {}; },
      async read(finished) {
        const state = await queue.read(finished);
        if (firstRead) {
          firstRead = false;
          for (let index = 0; index < MAX_WINDOW_PENDING_OPENS; index += 1) {
            workspace = inspectorWorkspaceReducer(workspace, {
              type: "workspace/open-started",
              openRequestId: `other-${index}`,
              target: EMPTY_OPENING_TARGET,
              placement: "current",
            });
          }
        }
        return state;
      },
      async open(id) { opened.push(id); },
      reportDropped: () => {},
      reportError: () => {},
    });
    const disconnect = receiver.connect();
    try {
      await flush();
      expect(workspaceHasOpenCapacity(workspace)).toBe(false);
      expect(opened).toEqual([]);
      expect(queue.acknowledgements).toEqual([undefined]);

      workspace = inspectorWorkspaceReducer(workspace, { type: "workspace/open-cancelled", openRequestId: "other-0" });
      receiver.resume();
      await flush();
      expect(opened).toEqual(["one", "two"]);
      expect(queue.acknowledgements).toEqual([undefined, undefined, "one", "two"]);
      receiver.resume();
      await flush();
      expect(queue.acknowledgements).toEqual([undefined, undefined, "one", "two"]);
    } finally { disconnect(); }
  });

  test("claims the intent through the native provider before renderer defaults resolve", async () => {
    const { store, bindings } = await twoParquetPluginStore();
    store.setDefaultPlugins({ parquet: null });
    expect(store.getSnapshot().capabilities.capability("parquet.open").callability).toMatchObject({
      state: "unavailable",
      code: "pluginDefaultsUnresolved",
    });
    const host = createFakeHost({
      workerBindings: bindings,
      command(command) {
        if (command !== "claim_finder_open") throw new Error(command);
        return acceptedLocalSource("parquet", "finder.parquet");
      },
      job: () => ({ privatePayload: recordedDocument("parquet").open }),
    });
    const api = createNativeInspectorApi({
      capabilities: () => store.getSnapshot().capabilities,
      transport: host.transport,
      channel: host.channel,
    });
    try {
      const result = await api.openFinderSource("open-request-1", "finder-intent-1");
      expect(host.calls.find((call) => call.command === "claim_finder_open")?.args).toEqual({
        request: {
          intentId: "finder-intent-1",
          source: {
            openRequestId: "open-request-1",
            kind: "file",
            operationKeys: { parquet: "parquet.open.v1" },
            workerGroupIds: { parquet: "prisena.plugin.parquet.v1" },
          },
        },
      });
      expect(host.commands()).not.toContain("pick_local_open_source");
      expect(host.calls.find((call) => call.command === "dispatch_format_operation")?.args?.request).toMatchObject({
        operationKey: "parquet.open.v1",
        target: { kind: "opening", openRequestId: "open-request-1" },
      });
      expect(result.file?.targetKind).toBe("parquetFile");
      await api.closeInspectionSession(result.file!.sessionId);
    } finally { store.stop(); }
  });

  test("reports the failed Opening and publishes the next file in the same Workspace", async () => {
    const overview = recordedOverview(recordedDocument("parquet"), "parquetFile", "finder-session");
    const native = spyOn(inspectorApi, "openFinderSource")
      .mockRejectedValueOnce(new Error("selected file disappeared"))
      .mockResolvedValueOnce({ canceled: false, file: overview });
    const picker = spyOn(inspectorApi, "pickLocalFileOpenSource");
    try {
      const { actions, state } = driveWorkspaceSources(createInspectorWorkspaceState());
      await actions.openFinderFile("failed-finder-intent");
      await actions.openFinderFile("valid-finder-intent");
      expect(native.mock.calls.map(([, intentId]) => intentId)).toEqual(["failed-finder-intent", "valid-finder-intent"]);
      expect(picker).not.toHaveBeenCalled();
      expect(Object.keys(state().openAttempts)).toEqual([]);
      const tabs = Object.values(state().tabs);
      expect(tabs.find((tab) => tab.kind === "opening")?.failure?.message).toBe("selected file disappeared");
      expect(tabs.some((tab) => tab.kind === "file" && tab.sessionId === overview.sessionId)).toBe(true);
    } finally {
      picker.mockRestore();
      native.mockRestore();
    }
  });
});
