import { describe, expect, test } from "bun:test";
import { inspectorApi, loadBrowserMockSeed, } from "../src/api";
import { bindNativeFormatCapabilities } from "../src/api/nativeInspectorApi";
import { storageBrowserOpensFiles } from "../src/components/explorer/storageBrowserRows";
import { mockOverview, PARQUET_PAGES } from "./documentFixtures";
import { sessionBinding } from "./sessionFixtures";
import { documentReadRunsUnasked } from "../src/components/document/DocumentFileView";
import { decodeWorkspaceRoot } from "../src/api/decode";
import { entry } from "./workspace-browser-fixtures";
import { createStorageBrowserMockPort } from "../src/workbench/storageBrowserMock";
import { createStorageBrowserController, STORAGE_BROWSER_ROOT } from "../src/workbench/useStorageBrowser";
import { projectionRows } from "../src/workbench/workspaceBrowserReducer";
import { settle } from "./workspace-browser-port";

import { completeNativeCapabilities, createFakeHost, parquetOpenResult } from "./nativeHostFake";

async function observedRoot(rootId: string) {
  const queue: (() => void)[] = [];
  const controller = createStorageBrowserController({ rootId, windowRows: 50,
    port: createStorageBrowserMockPort({ schedule: (run) => { queue.push(run); } }) });
  controller.start();
  await settle();
  while (queue.length > 0) { queue.shift()!(); await settle(); }
  return controller;
}

type Invocation = { command: string; args: Record<string, unknown> };

/**
 * Runs `body` with `internals` installed as `window.__TAURI_INTERNALS__`, then
 * restores the previous `window` whether or not the body passed.
 */
async function withTauriInternals(
  internals: Record<string, unknown>,
  body: () => Promise<void>,
): Promise<void> {
  const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: { __TAURI_INTERNALS__: internals },
  });
  try {
    await body();
  } finally {
    if (previous) Object.defineProperty(globalThis, "window", previous);
    else Reflect.deleteProperty(globalThis, "window");
  }
}

/** An IPC `invoke` that records every call and answers each through `reply`. */
function recordingInvoke(reply: (command: string) => unknown) {
  const invocations: Invocation[] = [];
  const invoke = async (command: string, args: Record<string, unknown>) => {
    invocations.push({ command, args });
    return reply(command);
  };
  return { invocations, invoke };
}

describe("Local Workspace discovery", () => {
  test("Browser mock Open retains recordings, focuses by view and keeps Sessions when its Root closes", async () => {
    const seed = await loadBrowserMockSeed();
    if (!seed) throw new Error("The Browser Mock records no document");
    const picked = await inspectorApi.pickWorkspaceRoot();
    if (picked.kind !== "boundCaller") throw new Error("Mock Workspace Root is required");
    const controller = await observedRoot(picked.root.rootId);
    try {
      const projection = controller.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)?.projection;
      const candidate = projection ? projectionRows(projection).find((item) => item.name.display === "prisena-demo.parquet") : undefined;
      if (!candidate) throw new Error("Mock Browser candidate is required");
      const intention = controller.openSelection(STORAGE_BROWSER_ROOT, candidate.displayId);
      if (!intention) throw new Error("Mock Browser selection is required");
      const opened = await inspectorApi.activateBrowserSelection(intention, "mock-browser-open");
      if (opened.kind !== "opened") throw new Error("Expected a new recorded Session");
      expect(opened.overview.document).toEqual(seed.overview.document);
      expect(opened.overview.sourceRevision).toBe(seed.overview.sourceRevision);
      expect((await inspectorApi.activateBrowserSelection(intention, "mock-browser-focus")).kind).toBe("focusSession");
      await expect(inspectorApi.activateBrowserSelection({ ...intention, view: { ...intention.view, epoch: intention.view.epoch + 1 } }, "stale-browser-view"))
        .rejects.toThrow("storageBrowserOpenUnavailable");
      expect(await inspectorApi.removeWorkspaceRoot(picked.root.rootId)).toBe(true);
      await expect(inspectorApi.activateBrowserSelection(intention, "removed-browser-root")).rejects.toThrow("storageBrowserOpenUnavailable");
      await inspectorApi.pickWorkspaceRoot();
      await expect(inspectorApi.activateBrowserSelection(intention, "retired-browser-view")).rejects.toThrow("storageBrowserOpenUnavailable");
      expect((await inspectorApi.openLatestRevision(opened.overview.sessionId, "retained-session-reopen")).kind).toBe("opened");
    } finally { controller.dispose(); }
  });
});
