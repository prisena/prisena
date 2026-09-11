import { afterEach, expect, test } from "bun:test";
import {
  createEditorWindowHost,
  type EditorWindowHost,
  type WorkspaceWindowGeometry,
  type WorkspaceWindowPlatform,
} from "../src/editorWindows";
import type { WorkbenchProps } from "../src/types";

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
}

async function settle() {
  for (let turn = 0; turn < 20; turn++) await Promise.resolve();
}

const disposers: Array<() => void> = [];
afterEach(() => {
  for (const dispose of disposers.splice(0)) dispose();
});

/** A native slot remains occupied until native close or presentation succeeds. */
function fixture() {
  const sources = new Map([["A", "main-pane"], ["B", "main-pane"], ["C", "main-pane"]]);
  const snapshots = new Map<string, WorkbenchProps>();
  const events: string[] = [];
  const children: Array<{
    id: string;
    label: string;
    window: Window;
    received: Array<WorkbenchProps | null>;
    receive?: (snapshot: WorkbenchProps | null) => void;
  }> = [];
  let nativeSlot: string | null = null;
  let nextTimer = 0;
  let read: (() => Promise<WorkspaceWindowGeometry>) | undefined;
  let close: (() => Promise<unknown>) | undefined;
  let present: (() => Promise<boolean>) | undefined;
  const geometry: WorkspaceWindowGeometry = {
    ownerNativeLabel: "main",
    pointer: { screenX: 1900, screenY: 300, primaryButtonDown: false },
    windows: [],
  };
  const owner = {
    __prisenaEditorWindows: undefined as EditorWindowHost | undefined,
    location: { href: "http://localhost:1420/" },
    screenX: 0, screenY: 0,
    open(url: string) {
      if (nativeSlot !== null) { events.push("native-slot-occupied"); return null; }
      const id = new URL(url).hash.slice("#editor-window=".length).split("&")[0];
      const label = `native-${id}`;
      nativeSlot = label;
      const child = {
        closed: false,
        close() { this.closed = true; if (nativeSlot === label) nativeSlot = null; },
        focus() {}, addEventListener() {}, removeEventListener() {},
      };
      children.push({ id, label, window: child as unknown as Window, received: [] });
      events.push(`open:${id}`);
      return child;
    },
    setTimeout() { return ++nextTimer; }, clearTimeout() {},
    setInterval() { return 0; }, clearInterval() {},
    addEventListener() {}, removeEventListener() {}, focus() {},
  };
  const nativeWindows: WorkspaceWindowPlatform = {
    ownerLabel: "main",
    read() { events.push("read"); return read?.() ?? Promise.resolve(geometry); },
    async focus() {},
    async present(label) {
      events.push(`present:${label}`);
      const shown = present ? await present() : true;
      if (shown && nativeSlot === label) nativeSlot = null;
      return shown;
    },
    async close(label) {
      events.push(`close:${label}`);
      await close?.();
      if (nativeSlot === label) nativeSlot = null;
      const child = children.find((entry) => entry.label === label);
      if (child) Object.assign(child.window, { closed: true });
    },
    async listen() { return () => {}; },
  };
  const host = createEditorWindowHost({
    source: (tab) => sources.get(tab) ?? null,
    detach(tab, id) { sources.set(tab, `${id}-pane`); events.push(`detach:${tab}:${id}`); return true; },
    restore(id) {
      for (const [tab, pane] of sources) if (pane === `${id}-pane`) sources.set(tab, "main-pane");
    },
    moveTab(tab, id) { sources.set(tab, id === null ? "main-pane" : `${id}-pane`); },
    focus() {}, reportError() { events.push("error"); }, nativeWindows,
  }, owner as unknown as Window);
  const stop = host.start();
  disposers.push(stop);
  const bridge = owner.__prisenaEditorWindows!;
  const connect = (index: number) => {
    const child = children[index];
    bridge.connect(child.id, child.window, (snapshot) => {
      child.received.push(snapshot);
      child.receive?.(snapshot);
    }, { nativeLabel: child.label });
  };
  const snapshot = (tabIds: string[], revision: number) => ({
    panes: [{ tabs: tabIds.map((tabId) => ({ tabId })) }], revision,
  }) as unknown as WorkbenchProps;
  const publish = () => host.publish((id) => snapshots.get(id) ?? null);
  const shown = async (tab: string, tabIds = [tab]) => {
    await host.open(tab);
    const index = children.length - 1;
    connect(index);
    const child = children[index];
    for (const id of tabIds) sources.set(id, `${child.id}-pane`);
    const value = snapshot(tabIds, 0);
    snapshots.set(child.id, value);
    publish();
    bridge.didRender(child.id, child.window, value);
    await settle();
    return child;
  };
  return {
    host, bridge, children, sources, snapshots, events, geometry, connect, snapshot, publish, shown,
    readWith: (replacement: () => Promise<WorkspaceWindowGeometry>) => { read = replacement; },
    closeWith: (replacement: () => Promise<unknown>) => { close = replacement; },
    presentWith: (replacement: () => Promise<boolean>) => { present = replacement; },
  };
}

test("a source withdrawal that publishes again cannot roll the target back to an older snapshot", async () => {
  const f = fixture();
  const source = await f.shown("A", ["A", "B"]);
  const target = await f.shown("C");
  f.host.move("A", target.id);
  const withdrawn = f.snapshot(["B"], 1);
  const older = f.snapshot(["A", "C"], 1);
  const newer = f.snapshot(["A", "C"], 2);
  let reentered = false;
  source.receive = (value) => {
    if (value !== withdrawn || reentered) return;
    reentered = true;
    f.snapshots.set(target.id, newer);
    f.publish();
  };
  f.snapshots.set(source.id, withdrawn);
  f.snapshots.set(target.id, older);
  f.publish();
  expect(reentered).toBe(true);
  expect(target.received.at(-1)).toBe(newer);
  expect(target.received).not.toContain(older);
});

test("closing a former window does not cancel a moved Tab awaiting its own native drop position", async () => {
  const f = fixture();
  const former = await f.shown("A", ["A", "B"]);
  f.host.move("A", null);
  f.snapshots.set(former.id, f.snapshot(["B"], 1));
  f.publish();
  const reply = deferred<WorkspaceWindowGeometry>();
  f.readWith(() => reply.promise);
  const moving = f.host.moveAtPointer("A");
  await settle();
  expect(f.events.filter((event) => event === "read")).toHaveLength(1);
  f.host.returnWindow(former.id);
  await settle();
  reply.resolve(f.geometry);
  await moving;
  expect(f.children).toHaveLength(2);
  f.connect(1);
  expect(f.sources.get("A")).toBe(`${f.children[1].id}-pane`);
  expect(f.sources.get("B")).toBe("main-pane");
});

test("a failed native close retains cleanup authority and a later tear-off retries it without another hidden window", async () => {
  const f = fixture();
  await f.host.open("A");
  f.connect(0);
  const first = f.children[0];
  let attempts = 0;
  f.closeWith(async () => {
    if (++attempts === 1) throw new Error("native destroy failed");
  });
  f.host.returnWindow(first.id);
  await settle();
  expect(attempts).toBe(1);
  expect(first.window.closed).toBe(false);
  expect(f.sources.get("A")).toBe("main-pane");
  await f.host.open("B");
  expect(attempts).toBe(2);
  expect(first.window.closed).toBe(true);
  expect(f.children).toHaveLength(2);
  expect(f.events).not.toContain("native-slot-occupied");
  f.connect(1);
  expect(f.sources.get("B")).toBe(`${f.children[1].id}-pane`);
});

test("a tear-off already waiting on staging can be retried after that stage fails to close", async () => {
  const f = fixture();
  // A reveal the shell has not answered yet still holds the one hidden slot.
  f.presentWith(() => new Promise<boolean>(() => {}));
  await f.host.open("A");
  f.connect(0);
  const failedClose = deferred<unknown>();
  f.closeWith(() => failedClose.promise);
  let finished = false;
  const waiting = f.host.open("B").then(() => { finished = true; });
  await settle();
  expect(finished).toBe(false);
  f.host.returnWindow(f.children[0].id);
  failedClose.reject(new Error("native destroy failed"));
  await settle();
  expect(finished).toBe(true);
  await waiting;
  expect(f.sources.get("B")).toBe("main-pane");
  f.closeWith(async () => {});
  await f.host.open("B");
  expect(f.children).toHaveLength(2);
  expect(f.events).not.toContain("native-slot-occupied");
  f.connect(1);
  expect(f.sources.get("B")).toBe(`${f.children[1].id}-pane`);
});
