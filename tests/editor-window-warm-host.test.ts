import { afterEach, expect, test } from "bun:test";
import {
  createEditorWindowHost,
  type EditorWindowHost,
  type EditorWindowPointer,
  type WorkspaceWindowEvent,
  type WorkspaceWindowGeometry,
  type WorkspaceWindowPlatform,
} from "../src/editorWindows";
import type { WorkbenchProps } from "../src/types";

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => { resolve = done; });
  return { promise, resolve };
}

/** Let the controlled IPC promises settle without advancing any UI timer. */
async function settle() {
  for (let turn = 0; turn < 12; turn++) await Promise.resolve();
}

const disposers: Array<() => void> = [];
afterEach(() => {
  for (const dispose of disposers.splice(0)) dispose();
});

function fixture() {
  const events: Array<{ kind: string; tab?: string; id?: string; pointer?: EditorWindowPointer }> = [];
  const sources = new Map<string, string>([["tab", "main-pane"], ["other", "main-pane"]]);
  const timeoutCallbacks = new Map<number, () => void>();
  let timer = 0;
  let receiveNative!: (event: WorkspaceWindowEvent) => void;
  let geometry: WorkspaceWindowGeometry = {
    ownerNativeLabel: "main",
    pointer: { screenX: 1900, screenY: 440, primaryButtonDown: false },
    windows: [{ nativeLabel: "main", screenX: 0, screenY: 0, outerWidth: 1200, outerHeight: 800 }],
  };
  let readResult: (() => Promise<WorkspaceWindowGeometry>) | undefined;
  let presentResult: (() => Promise<boolean>) | undefined;
  let closeResult: (() => Promise<unknown>) | undefined;
  const children: Array<{
    id: string;
    label: string;
    url: string;
    window: Window;
    received: Array<WorkbenchProps | null>;
  }> = [];
  const owner = {
    __prisenaEditorWindows: undefined as EditorWindowHost | undefined,
    location: { href: "http://localhost:1420/" },
    screenX: 0, screenY: 0, outerWidth: 1200, outerHeight: 800,
    focus() { events.push({ kind: "dom-focus-owner" }); },
    open(url: string) {
      const id = new URL(url).hash.slice("#editor-window=".length).split("&")[0];
      const child = {
        closed: false,
        screenX: 1800, screenY: 100, outerWidth: 1080, outerHeight: 700,
        close() { this.closed = true; events.push({ kind: "dom-close", id }); },
        focus() { events.push({ kind: "dom-focus", id }); },
        addEventListener() {}, removeEventListener() {},
      };
      children.push({ id, label: `native-${id}`, url, window: child as unknown as Window, received: [] });
      events.push({ kind: "open", id });
      return child;
    },
    setTimeout(callback: () => void) { timeoutCallbacks.set(++timer, callback); return timer; },
    clearTimeout(id: number) { timeoutCallbacks.delete(id); },
    setInterval() { return 0; }, clearInterval() {},
    addEventListener() {}, removeEventListener() {},
  };
  const nativeWindows: WorkspaceWindowPlatform = {
    ownerLabel: "main",
    read() { events.push({ kind: "read" }); return readResult?.() ?? Promise.resolve(geometry); },
    async focus(id) { events.push({ kind: "focus", id }); },
    present(id, pointer) {
      events.push({ kind: "present", id, pointer: pointer && { screenX: pointer.screenX, screenY: pointer.screenY } });
      return presentResult?.() ?? Promise.resolve(true);
    },
    close(id) {
      events.push({ kind: "close", id });
      const child = children.find((entry) => entry.label === id);
      if (child && !closeResult) Object.assign(child.window, { closed: true });
      return closeResult?.() ?? Promise.resolve();
    },
    async listen(receive) { receiveNative = receive; return () => {}; },
  };
  const host = createEditorWindowHost({
    source: (tab) => sources.get(tab) ?? null,
    detach(tab, id) {
      events.push({ kind: "detach", tab, id });
      if (!sources.has(tab)) return false;
      sources.set(tab, `${id}-pane`);
      return true;
    },
    restore(id) {
      events.push({ kind: "restore", id });
      for (const [tab, source] of sources) if (source === `${id}-pane`) sources.set(tab, "main-pane");
    },
    moveTab(tab, id) {
      events.push({ kind: "move", tab, id: id ?? "main" });
      sources.set(tab, id ? `${id}-pane` : "main-pane");
    },
    focus(id) { events.push({ kind: "active", id: id ?? "main" }); },
    reportError() { events.push({ kind: "error" }); },
    nativeWindows,
  }, owner as unknown as Window);
  const stop = host.start();
  disposers.push(stop);
  const bridge = owner.__prisenaEditorWindows!;
  const calls = (kind: string) => events.filter((event) => event.kind === kind);
  const connect = (index = 0, receive?: (value: WorkbenchProps | null) => void) => {
    const child = children[index];
    return bridge.connect(child.id, child.window, (snapshot) => {
      child.received.push(snapshot);
      receive?.(snapshot);
    }, { nativeLabel: child.label });
  };
  const snapshot = (tab = "tab", revision = 0) => ({
    panes: [{ id: "pane", tabs: [{ tabId: tab }], activeTabId: tab }],
    activePaneId: "pane",
    // Distinct published projections let stale-render acknowledgements be tested.
    revision,
  }) as unknown as WorkbenchProps;
  const publish = (value: WorkbenchProps, index = 0) => {
    const child = children[index];
    host.publish((id) => id === child.id ? value : null);
  };
  const rendered = (value: WorkbenchProps, index = 0) => {
    const child = children[index];
    bridge.didRender(child.id, child.window, value);
  };
  const warm = async () => {
    host.prepare();
    await settle();
    connect();
    await settle();
  };
  return {
    host, bridge, owner, children, sources, events, calls, connect, snapshot, publish, rendered, warm, stop,
    native: (event: WorkspaceWindowEvent) => receiveNative(event),
    geometry: (value: WorkspaceWindowGeometry) => { geometry = value; },
    delayRead: (value: Promise<WorkspaceWindowGeometry>) => { readResult = () => value; },
    delayPresent: (value: Promise<boolean>) => { presentResult = () => value; },
    delayClose: (value: Promise<unknown>) => { closeResult = () => value; },
    expire: () => { for (const callback of [...timeoutCallbacks.values()]) callback(); },
  };
}

test("preparing a native presentation is bounded and claims no Tab, pointer or focus", async () => {
  const f = fixture();
  f.host.prepare();
  f.host.prepare();
  f.host.prepare();
  await settle();
  expect(f.children).toHaveLength(1);
  expect(new URL(f.children[0].url).hash).toBe("#editor-window=editor-1&warm");
  expect(f.calls("read")).toHaveLength(0);
  expect(f.calls("detach")).toHaveLength(0);
  expect(f.calls("present")).toHaveLength(0);
  expect(f.calls("focus")).toHaveLength(0);
  expect(f.calls("active")).toHaveLength(0);
  expect([...f.sources.values()]).toEqual(["main-pane", "main-pane"]);
});

test("a connected spare stays hidden, unfocused and unowned across owner publication", async () => {
  const f = fixture();
  await f.warm();
  f.native({ kind: "focused", nativeLabel: f.children[0].label });
  f.host.publish(() => null);
  f.host.prepare();
  await settle();
  expect(f.children).toHaveLength(1);
  expect(f.calls("detach")).toHaveLength(0);
  expect(f.calls("restore")).toHaveLength(0);
  expect(f.calls("close")).toHaveLength(0);
  expect(f.calls("present")).toHaveLength(0);
  expect(f.calls("active")).toHaveLength(0);
  expect(f.children[0].received.filter((value) => value !== null)).toHaveLength(0);
});

test("a warm tear-off reuses the connected document and presents only its exact committed snapshot", async () => {
  const f = fixture();
  await f.warm();
  await f.host.moveAtPointer("tab");
  expect(f.children).toHaveLength(1);
  expect(f.calls("detach")).toEqual([{ kind: "detach", tab: "tab", id: "editor-1" }]);
  expect(f.calls("present")).toHaveLength(0);
  const value = f.snapshot();
  f.publish(value);
  expect(f.children[0].received.at(-1)).toBe(value);
  expect(f.calls("present")).toHaveLength(0);
  f.bridge.didRender("editor-1", {} as Window, value);
  f.rendered({ ...value });
  await settle();
  expect(f.calls("present")).toHaveLength(0);
  f.rendered(value);
  await settle();
  expect(f.calls("present")).toEqual([{
    kind: "present", id: "native-editor-1", pointer: { screenX: 1900, screenY: 440 },
  }]);
  f.rendered(value);
  await settle();
  expect(f.calls("present")).toHaveLength(1);
  expect(f.calls("read")).toHaveLength(1);
  expect(f.calls("restore")).toHaveLength(0);
});

test("a replaced snapshot invalidates an earlier child render acknowledgement", async () => {
  const f = fixture();
  await f.warm();
  await f.host.open("tab");
  const earlier = f.snapshot("tab", 1);
  const current = f.snapshot("tab", 2);
  f.publish(earlier);
  f.publish(current);
  f.rendered(earlier);
  await settle();
  expect(f.calls("present")).toHaveLength(0);
  f.rendered(current);
  await settle();
  expect(f.calls("present")).toEqual([{ kind: "present", id: "native-editor-1", pointer: undefined }]);
});

test("repeated tear-off requests cannot bind one Tab or present its staging window twice", async () => {
  const f = fixture();
  await f.warm();
  await Promise.all([f.host.moveAtPointer("tab"), f.host.moveAtPointer("tab")]);
  await f.host.moveAtPointer("tab");
  expect(f.children).toHaveLength(1);
  expect(f.calls("detach")).toHaveLength(1);
  const value = f.snapshot();
  f.publish(value);
  f.rendered(value);
  f.rendered(value);
  await settle();
  expect(f.calls("present")).toHaveLength(1);
});

test("a drop inside the owner leaves the prepared document available for a later tear-off", async () => {
  const f = fixture();
  await f.warm();
  f.geometry({
    ownerNativeLabel: "main", pointer: { screenX: 100, screenY: 100, primaryButtonDown: false },
    windows: [{ nativeLabel: "main", screenX: 0, screenY: 0, outerWidth: 1200, outerHeight: 800 }],
  });
  await f.host.moveAtPointer("tab");
  f.host.prepare();
  await settle();
  expect(f.calls("move")).toEqual([{ kind: "move", tab: "tab", id: "main" }]);
  expect(f.calls("detach")).toHaveLength(0);
  expect(f.calls("present")).toHaveLength(0);
  expect(f.children).toHaveLength(1);
});

test("an invalidated source cannot claim a warm document after a delayed geometry reply", async () => {
  const f = fixture();
  await f.warm();
  const reply = deferred<WorkspaceWindowGeometry>();
  f.delayRead(reply.promise);
  const moving = f.host.moveAtPointer("tab");
  await settle();
  f.sources.delete("tab");
  reply.resolve({
    ownerNativeLabel: "main", pointer: { screenX: 1900, screenY: 440, primaryButtonDown: false }, windows: [],
  });
  await moving;
  expect(f.calls("detach")).toHaveLength(0);
  expect(f.calls("present")).toHaveLength(0);
  expect(f.children).toHaveLength(1);
});

test("a cold tear-off retains the source until connection and refuses a source moved while loading", async () => {
  const f = fixture();
  const moving = f.host.open("tab");
  await settle();
  expect(f.children).toHaveLength(1);
  expect(new URL(f.children[0].url).hash).toBe("#editor-window=editor-1&warm");
  expect(f.calls("detach")).toHaveLength(0);
  expect(f.sources.get("tab")).toBe("main-pane");
  f.sources.set("tab", "different-pane");
  f.connect();
  await moving;
  await settle();
  expect(f.calls("detach")).toHaveLength(0);
  expect(f.calls("present")).toHaveLength(0);
  expect(f.sources.get("tab")).toBe("different-pane");
});

test("moving a staged Tab back revokes its old render acknowledgement before another publish", async () => {
  const f = fixture();
  await f.warm();
  await f.host.open("tab");
  const value = f.snapshot();
  f.publish(value);
  f.host.move("tab", null);
  f.rendered(value);
  await settle();
  expect(f.sources.get("tab")).toBe("main-pane");
  expect(f.calls("present")).toHaveLength(0);
  f.host.publish(() => null);
  await settle();
  expect(f.children[0].received.at(-1)).toBeNull();
});

test("only one hidden window may exist while native presentation is still in flight", async () => {
  const f = fixture();
  await f.warm();
  const presenting = deferred<boolean>();
  f.delayPresent(presenting.promise);
  await f.host.open("tab");
  const value = f.snapshot();
  f.publish(value);
  f.rendered(value);
  await settle();
  f.host.prepare();
  f.host.prepare();
  const next = f.host.open("other");
  await settle();
  expect(f.children).toHaveLength(1);
  expect(f.calls("detach")).toHaveLength(1);
  presenting.resolve(true);
  await settle();
  f.host.prepare();
  await settle();
  expect(f.children).toHaveLength(2);
  f.connect(1);
  await next;
  await settle();
  expect(f.calls("detach").filter((event) => event.tab === "other")).toHaveLength(1);
});

test("a refused native presentation returns the original Tab once and retires its document", async () => {
  const f = fixture();
  await f.warm();
  f.delayPresent(Promise.resolve(false));
  await f.host.open("tab");
  const value = f.snapshot();
  f.publish(value);
  f.rendered(value);
  await settle();
  expect(f.sources.get("tab")).toBe("main-pane");
  expect(f.calls("restore")).toEqual([{ kind: "restore", id: "editor-1" }]);
  expect(f.calls("close")).toEqual([{ kind: "close", id: "native-editor-1" }]);
  expect(f.children[0].received.at(-1)).toBeNull();
  f.rendered(value);
  await settle();
  expect(f.calls("present")).toHaveLength(1);
  expect(f.calls("detach")).toHaveLength(1);
});

test("a late present completion cannot reopen or reclaim a returned Tab", async () => {
  const f = fixture();
  await f.warm();
  const presenting = deferred<boolean>();
  f.delayPresent(presenting.promise);
  await f.host.open("tab");
  const value = f.snapshot();
  f.publish(value);
  f.rendered(value);
  await settle();
  f.host.returnWindow("editor-1");
  await settle();
  const afterReturn = f.events.slice();
  presenting.resolve(true);
  await settle();
  f.rendered(value);
  await settle();
  expect(f.events).toEqual(afterReturn);
  expect(f.sources.get("tab")).toBe("main-pane");
  expect(f.children[0].received.at(-1)).toBeNull();
});

test("a warm slot is not replenished until its native close completes", async () => {
  const f = fixture();
  await f.warm();
  const closing = deferred<void>();
  f.delayClose(closing.promise);
  f.bridge.returnToMain("editor-1", f.children[0].window);
  f.host.prepare();
  await settle();
  expect(f.children).toHaveLength(1);
  expect(f.calls("restore")).toHaveLength(0);
  closing.resolve();
  await settle();
  f.host.prepare();
  await settle();
  expect(f.children).toHaveLength(2);
});

test("stopping a Workspace releases an unclaimed warm window without touching Tab lifetimes", async () => {
  const f = fixture();
  await f.warm();
  f.stop();
  await settle();
  expect(f.calls("close")).toEqual([{ kind: "close", id: "native-editor-1" }]);
  expect(f.calls("detach")).toHaveLength(0);
  expect(f.calls("restore")).toHaveLength(0);
  f.host.prepare();
  await f.host.open("tab");
  expect(f.children).toHaveLength(1);
  expect(() => f.connect()).toThrow();
});

test("an expired prewarm does not repeatedly reopen itself or move a Tab", async () => {
  const f = fixture();
  f.host.prepare();
  await settle();
  f.expire();
  await settle();
  f.expire();
  await settle();
  expect(f.children).toHaveLength(1);
  expect(f.calls("dom-close")).toHaveLength(1);
  expect(f.calls("detach")).toHaveLength(0);
  expect(f.calls("restore")).toHaveLength(0);
});

test("a connected destination that never commits content expires and releases the slot for the next Tab", async () => {
  const f = fixture();
  await f.warm();
  await f.host.open("tab");
  const first = f.snapshot();
  f.publish(first);
  const next = f.host.open("other");
  await settle();
  expect(f.children).toHaveLength(1);
  expect(f.calls("present")).toHaveLength(0);
  f.expire();
  await settle();
  expect(f.calls("restore")).toEqual([{ kind: "restore", id: "editor-1" }]);
  expect(f.calls("close")).toEqual([{ kind: "close", id: "native-editor-1" }]);
  expect(f.sources.get("tab")).toBe("main-pane");
  expect(f.children[0].received.at(-1)).toBeNull();
  expect(f.children).toHaveLength(2);
  f.connect(1);
  await next;
  const second = f.snapshot("other");
  f.publish(second, 1);
  f.rendered(first);
  f.rendered(second, 1);
  await settle();
  expect(f.calls("present")).toEqual([{ kind: "present", id: "native-editor-2", pointer: undefined }]);
});

test("a tear-off waiting for the staging slot retains the native release point sampled before the wait", async () => {
  const f = fixture();
  await f.warm();
  const presenting = deferred<boolean>();
  f.delayPresent(presenting.promise);
  await f.host.open("tab");
  const first = f.snapshot();
  f.publish(first);
  f.rendered(first);
  await settle();
  const next = f.host.moveAtPointer("other");
  await settle();
  expect(f.calls("read")).toHaveLength(1);
  expect(f.children).toHaveLength(1);
  f.geometry({
    ownerNativeLabel: "main", pointer: { screenX: -3200, screenY: 50, primaryButtonDown: false }, windows: [],
  });
  presenting.resolve(true);
  await settle();
  expect(f.children).toHaveLength(2);
  f.connect(1);
  await next;
  const second = f.snapshot("other");
  f.host.publish((id) => id === "editor-1" ? first : second);
  f.rendered(second, 1);
  await settle();
  expect(f.calls("read")).toHaveLength(1);
  expect(f.calls("present").at(-1)).toEqual({
    kind: "present", id: "native-editor-2", pointer: { screenX: 1900, screenY: 440 },
  });
});

test("a nonempty source withdraws its moved Tab before an earlier-created target receives or acknowledges it", async () => {
  const f = fixture();
  const tabs = (...ids: string[]) => ({
    ...f.snapshot(ids[0]), panes: [{ id: "pane", tabs: ids.map((tabId) => ({ tabId })), activeTabId: ids[0] }],
  }) as unknown as WorkbenchProps;
  await f.warm();
  await f.host.open("other");
  const targetBefore = tabs("other");
  f.publish(targetBefore);
  f.rendered(targetBefore);
  await settle();
  f.host.prepare();
  await settle();
  f.connect(1);
  await f.host.open("tab");
  f.sources.set("retained", "editor-2-pane");
  const sourceBefore = tabs("tab", "retained");
  f.host.publish((id) => id === "editor-1" ? targetBefore : sourceBefore);
  f.rendered(sourceBefore, 1);
  await settle();
  const order: string[] = [];
  f.connect(0, (snapshot) => {
    if (!snapshot) return;
    order.push(`target:${snapshot.panes.flatMap((pane) => pane.tabs.map((tab) => tab.tabId)).join(",")}`);
    f.rendered(snapshot);
    order.push("target-ack");
  });
  f.connect(1, (snapshot) => {
    if (snapshot) order.push(`source:${snapshot.panes.flatMap((pane) => pane.tabs.map((tab) => tab.tabId)).join(",")}`);
  });
  order.length = 0;
  f.host.move("tab", "editor-1");
  f.host.publish((id) => id === "editor-1" ? tabs("other", "tab") : tabs("retained"));
  expect(order).toEqual(["source:retained", "target:other,tab", "target-ack"]);
  expect(f.calls("close")).toHaveLength(0);
  expect(f.sources.get("retained")).toBe("editor-2-pane");
  expect(f.sources.get("tab")).toBe("editor-1-pane");
});
