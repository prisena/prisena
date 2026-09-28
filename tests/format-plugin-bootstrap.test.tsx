import { expect, test } from "bun:test";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { bootstrapPrisena, createRealmFormatCapabilityStore } from "../src/bootstrap";
import {
  FormatFrontendError,
  FormatFrontendProvider,
  createCompleteFormatFrontendsForTest,
  createFixedFormatCapabilityStore,
  createFormatCapabilityStore,
  useFormatCapabilities,
  type FormatCapabilityStore,
} from "../src/formats/frontend";
import { directoryWire } from "./formatCapabilityFixtures";
import { elementWith, textOf } from "./markupQueries";

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

test("mounts the ordinary application immediately with a syncing directory and starts the subscription", async () => {
  const gate = deferred<unknown>();
  const events: string[] = [];
  const store: FormatCapabilityStore = createFormatCapabilityStore({
    listen: async () => {
      events.push("listen");
      return () => {};
    },
    read: () => {
      events.push("read");
      return gate.promise;
    },
    retry: async () => directoryWire(),
  });
  const mounted: unknown[] = [];
  const pending = bootstrapPrisena({
    createStore: () => store,
    mount: (content) => {
      mounted.push(content);
      events.push(`mount:${store.getSnapshot().phase}`);
    },
    currentEditorWindowId: () => null,
  });
  await Promise.resolve();
  expect(mounted).toHaveLength(1);
  expect(events[0]).toBe("mount:syncing");
  expect(events).toContain("listen");
  gate.resolve(directoryWire());
  await pending;
  expect(store.getSnapshot().phase).toBe("synced");
});

test("a corrupt compiled registry keeps its dedicated build-defect surface; native failure never does", async () => {
  let content: ReactNode = null;
  let stores = 0;
  await bootstrapPrisena({
    validateRegistry: () => {
      throw new FormatFrontendError("incompleteModuleOwnership", "No frontend module presents parquetFile");
    },
    createStore: () => {
      stores += 1;
      return createFixedFormatCapabilityStore(createCompleteFormatFrontendsForTest());
    },
    mount: (value) => {
      content = value;
    },
  });
  const markup = renderToStaticMarkup(content);
  expect(markup).toContain("Format registry is inconsistent");
  expect(markup).toContain("incompleteModuleOwnership");
  expect(markup).toContain("No frontend module presents parquetFile");
  // The registry-failure alert is all that mounted.
  expect(textOf(elementWith(markup, "role", "alert"))).toBe(textOf(markup));
  expect(stores).toBe(0);

  const failing = createFormatCapabilityStore({
    listen: async () => () => {},
    read: async () => {
      throw new Error("formatPluginStartupBlocked");
    },
    retry: async () => directoryWire(),
  });
  let mountedContent: ReactNode = null;
  await bootstrapPrisena({
    createStore: () => failing,
    mount: (value) => {
      mountedContent = value;
    },
    currentEditorWindowId: () => null,
  });
  expect(mountedContent).not.toBeNull();
  expect(failing.getSnapshot().phase).toBe("faulted");
  expect(failing.getSnapshot().fault).toEqual({ code: "readFailed", detail: "formatPluginStartupBlocked" });
});

test("format presentation without a capability realm fails closed", () => {
  function Probe() {
    useFormatCapabilities();
    return null;
  }
  expect(() => renderToStaticMarkup(<Probe />)).toThrow(FormatFrontendError);
  expect(() => renderToStaticMarkup(
    <FormatFrontendProvider store={createFixedFormatCapabilityStore(createCompleteFormatFrontendsForTest())}>
      <Probe />
    </FormatFrontendProvider>,
  )).not.toThrow();
});

test("the Browser Mock realm reads the shared mock directory through the same store", async () => {
  const store = createRealmFormatCapabilityStore();
  await store.start();
  expect(store.getSnapshot().phase).toBe("synced");
  expect(store.getSnapshot().capabilities.capability("parquet.open").callability).toMatchObject({
    state: "requestable",
    workerStatus: "ready",
    entryReference: "worker-entry-browser-mock",
  });
  store.stop();
});
