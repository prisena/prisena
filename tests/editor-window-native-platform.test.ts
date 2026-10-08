import { expect, test } from "bun:test";
import { createEditorWindowHost, type EditorWindowHost, type EditorWindowPointer, type EditorWindowTabOffset, type WorkspaceWindowEvent, type WorkspaceWindowGeometry, type WorkspaceWindowPlatform } from "../src/editorWindows";
import { createNativeWorkspaceTabDrag, finishNativeWorkspaceTabDrag } from "../src/workbench/nativeWorkspaceTabDrag";
import type { WorkbenchProps } from "../src/types";

const geometry: WorkspaceWindowGeometry = {
  ownerNativeLabel: "main", pointer: { screenX: -1200, screenY: 300, primaryButtonDown: false },
  windows: [{ nativeLabel: "main", screenX: -1440, screenY: 0, outerWidth: 1440, outerHeight: 920 }],
};

function fixture(overrides: Partial<WorkspaceWindowPlatform> = {}) {
  const calls: string[] = [];
  const shown: Array<{ label: string; pointer: EditorWindowPointer | undefined; tabOffset?: EditorWindowTabOffset }> = [];
  let listener: (event: WorkspaceWindowEvent) => void = () => {};
  let placement: string | null = "pane-1";
  let openedUrl = "";
  const child = { closed: false, close: () => calls.push("dom-close"), focus: () => calls.push("dom-focus"), addEventListener() {}, removeEventListener() {} } as unknown as Window;
  const owner = {
    location: { href: "http://localhost:1420/" }, screenX: 0, screenY: 0,
    __prisenaEditorWindows: undefined as EditorWindowHost | undefined,
    open(url: string) { openedUrl = url; calls.push("open"); return child; },
    addEventListener() {}, removeEventListener() {}, setTimeout: () => 1, clearTimeout() {}, setInterval: () => 1, clearInterval() {},
    focus: () => calls.push("dom-owner-focus"),
  };
  const platform: WorkspaceWindowPlatform = {
    ownerLabel: "main", read: async () => geometry,
    focus: async (label) => { calls.push(`native-focus:${label}`); return true; },
    close: async (label) => { calls.push(`native-close:${label}`); },
    present: async (label, pointer, tabOffset) => {
      shown.push({
        label,
        pointer: pointer && { screenX: pointer.screenX, screenY: pointer.screenY },
        ...tabOffset
          ? {
            tabOffset: {
              x: tabOffset.x, y: tabOffset.y, width: tabOffset.width, height: tabOffset.height,
            },
          }
          : {},
      });
      return true;
    },
    listen: async (receive) => { listener = receive; return () => calls.push("unlisten"); },
    ...overrides,
  };
  const host = createEditorWindowHost({
    nativeWindows: platform,
    source: () => placement,
    detach(_tab, id) { calls.push(`detach:${id}`); placement = `pane-${id}`; return true; },
    restore: () => { calls.push("restore"); placement = "pane-1"; },
    closeTabs: () => { calls.push("closeTabs"); placement = null; },
    moveTab: (_tab, id) => calls.push(`move:${id ?? "main"}`),
    focus: (id) => calls.push(`active:${id ?? "main"}`),
    reportError: () => calls.push("error"),
  }, owner as unknown as Window);
  const stop = host.start();
  const bridge = owner.__prisenaEditorWindows!;
  const connectChild = (receive: (snapshot: WorkbenchProps | null) => void = () => {}) =>
    bridge.connect("editor-1", child, receive, { nativeLabel: "prisena-editor-1" });
  const show = async (receive: (snapshot: WorkbenchProps | null) => void = () => {}) => {
    connectChild(receive);
    const snapshot = { panes: [{ tabs: [{ tabId: "tab" }] }] } as unknown as WorkbenchProps;
    host.publish(() => snapshot);
    bridge.didRender("editor-1", child, snapshot);
    await Promise.resolve();
    await Promise.resolve();
  };
  return { host, stop, calls, shown, show, connectChild, child, bridge, fire: (event: WorkspaceWindowEvent) => listener(event), place: (value: string | null) => { placement = value; }, url: () => openedUrl };
}

test("native Window focus drives Workspace placement without a DOM focus event", async () => {
  const f = fixture();
  await f.host.open("tab");
  await f.show();
  f.calls.length = 0;
  f.fire({ kind: "focused", nativeLabel: "prisena-editor-1" });
  f.fire({ kind: "focused", nativeLabel: "main" });
  expect(f.calls).toEqual(["active:editor-1", "active:main"]);
  f.stop();
});

test("a child connecting after the owner regains focus does not take the next Open", async () => {
  const f = fixture();
  await f.host.open("tab");
  f.fire({ kind: "focused", nativeLabel: "prisena-editor-1" });
  f.fire({ kind: "focused", nativeLabel: "main" });
  f.calls.length = 0;
  f.bridge.connect("editor-1", f.child, () => {}, { nativeLabel: "prisena-editor-1" });
  expect(f.calls).toEqual(["detach:editor-1", "active:main"]);
  f.stop();
});

test("native focus and close target native labels without relying on DOM window control", async () => {
  const f = fixture();
  await f.host.open("tab");
  await f.show();
  f.calls.length = 0;
  await f.host.open("tab", { screenX: 9999, screenY: 9999 });
  expect(f.calls).toEqual(["move:main", "native-focus:main"]);
  f.calls.length = 0;
  f.host.returnWindow("editor-1");
  expect(f.calls).toEqual(["restore", "native-close:prisena-editor-1", "native-focus:main"]);
  f.stop();
});

test("the explicit move-to-main command restores and focuses the main native Window", async () => {
  const f = fixture();
  await f.host.open("tab");
  await f.show();
  f.calls.length = 0;
  f.host.move("tab", null);
  expect(f.calls).toEqual(["move:main", "native-focus:main"]);
  f.stop();
});

test("native destruction closes the window's Tabs once even without DOM unload or closed changing", async () => {
  const f = fixture();
  await f.host.open("tab");
  const received: unknown[] = [];
  await f.show((value) => received.push(value));
  f.calls.length = 0;
  received.length = 0;
  f.fire({ kind: "closed", nativeLabel: "prisena-editor-1" });
  f.fire({ kind: "closed", nativeLabel: "prisena-editor-1" });
  expect(f.calls).toEqual(["closeTabs"]);
  expect(received).toEqual([null]);
  f.stop();
});

test("a subscription that finishes after shutdown is disposed and cannot move Workspace focus", async () => {
  let resolve!: (stop: () => void) => void;
  let receive!: (event: WorkspaceWindowEvent) => void;
  const f = fixture({ listen: (listener) => { receive = listener; return new Promise((done) => { resolve = done; }); } });
  f.stop();
  receive({ kind: "focused", nativeLabel: "main" });
  resolve(() => f.calls.push("late-unlisten"));
  await Promise.resolve();
  expect(f.calls).toEqual(["late-unlisten"]);
});

test("late native control failures cannot report an error into a restarted host", async () => {
  let rejectFocus!: (error: Error) => void;
  let rejectClose!: (error: Error) => void;
  const f = fixture({
    focus: () => new Promise((_, reject) => { rejectFocus = reject; }),
    close: () => new Promise((_, reject) => { rejectClose = reject; }),
  });
  await f.host.open("tab");
  await f.show();
  f.host.returnWindow("editor-1");
  f.stop();
  const stopAgain = f.host.start();
  rejectClose(new Error("late close"));
  rejectFocus(new Error("late focus"));
  await Promise.resolve();
  expect(f.calls).not.toContain("error");
  stopAgain();
});

test("a native menu action fixes its exact Window placement and rejects unknown Windows", async () => {
  const f = fixture();
  await f.host.open("tab");
  await f.show();
  f.calls.length = 0;
  expect(f.host.activate("prisena-editor-1")).toBe(true);
  expect(f.host.activate("foreign")).toBe(false);
  expect(f.host.activate("main")).toBe(true);
  expect(f.calls).toEqual(["active:editor-1", "active:main"]);
  f.stop();
});

test("moving or closing the source during native geometry lookup cancels the old move", async () => {
  for (const next of ["another-pane", null]) {
    let resolve!: (value: WorkspaceWindowGeometry) => void;
    const f = fixture({ read: () => new Promise((done) => { resolve = done; }) });
    const pending = f.host.open("tab", { screenX: 9999, screenY: 9999 });
    await Promise.resolve(); await Promise.resolve();
    f.place(next);
    resolve({ ...geometry, windows: [] });
    await pending;
    expect(f.calls).toEqual([]);
    f.stop();
  }
});

test("the admitted native drop point is carried through to presentation as soon as the document takes the Tab", async () => {
  const f = fixture({ read: async () => ({ ...geometry, windows: [] }) });
  await f.host.open("tab", { screenX: 9999, screenY: 9999 });
  expect(new URL(f.url()).hash).toBe("#editor-window=editor-1&warm");
  // A document that has not connected owns no Tab, so there is nothing to show.
  expect(f.shown).toEqual([]);
  f.connectChild();
  expect(f.shown).toEqual([{ label: "prisena-editor-1", pointer: { screenX: -1200, screenY: 300 } }]);
  await f.show();
  expect(f.shown).toHaveLength(1);
  f.stop();
});

test("native drag-end with unusable DOM fields still creates a window at the OS release point", async () => {
  const f = fixture({ read: async () => ({ ...geometry, windows: [] }) });
  const controller = createNativeWorkspaceTabDrag();
  const token = controller.begin({ tabId: "tab", paneId: "pane-1", title: "Retained Tab" },
    { x: 96.5, y: 13, width: 150, height: 35 })!;
  let completion: Promise<void> | undefined;
  const release = (id: string, grab?: EditorWindowTabOffset) => { completion = f.host.moveAtPointer(id, grab); };
  const event = { clientX: 0, clientY: 0, screenX: 0, screenY: 0, buttons: 1, dropEffect: "move" };
  finishNativeWorkspaceTabDrag(controller, token, event, { innerWidth: 1000, innerHeight: 700 }, undefined, release);
  await completion;
  expect(f.calls).toEqual(["open"]);
  expect(new URL(f.url()).hash).toBe("#editor-window=editor-1&warm");
  await f.show();
  // The release point and the grab offset are retained together from the
  // release until the detach that reveals the window (ADR-0125).
  expect(f.shown).toEqual([{
    label: "prisena-editor-1",
    pointer: { screenX: -1200, screenY: 300 },
    tabOffset: { x: 96.5, y: 13, width: 150, height: 35 },
  }]);
  f.stop();
});

test("native mouse-button state refuses a held drag", async () => {
  const held = fixture({ read: async () => ({ ...geometry, pointer: { ...geometry.pointer, primaryButtonDown: true }, windows: [] }) });
  await held.host.moveAtPointer("tab");
  expect(held.calls).toEqual([]);
  held.stop();
});


test("navigation focus awaits native acknowledgement without changing Workspace selection", async () => {
  let resolve!: (value: boolean) => void;
  const focused: string[] = [];
  const f = fixture({ focus: (label) => {
    focused.push(label);
    return new Promise((done) => { resolve = done; });
  } });
  await f.host.open("tab");
  await f.show();
  f.calls.length = 0;
  const pending = f.host.focusWindow("editor-1", () => true);
  await Promise.resolve();
  expect(focused).toEqual(["prisena-editor-1"]);
  expect(f.calls).toEqual([]);
  resolve(true);
  expect(await pending).toBe(true);
  expect(f.calls).toEqual([]);
  f.stop();
});

test("navigation focus returns native false and rejection without its own error report", async () => {
  for (const focus of [async () => false, async () => { throw new Error("Native focus failed"); }]) {
    const f = fixture({ focus });
    f.calls.length = 0;
    expect(await f.host.focusWindow(null, () => true)).toBe(false);
    expect(f.calls).toEqual([]);
    f.stop();
  }
});

test("navigation cannot focus a connected hidden spare or a disconnected native child", async () => {
  let present!: (value: boolean) => void;
  const f = fixture({ present: () => new Promise((done) => { present = done; }) });
  await f.host.open("tab");
  const disconnect = f.connectChild();
  f.calls.length = 0;
  expect(await f.host.focusWindow("editor-1", () => true)).toBe(false);
  present(true);
  await Promise.resolve();
  f.calls.length = 0;
  disconnect();
  expect(await f.host.focusWindow("editor-1", () => true)).toBe(false);
  expect(f.calls).toEqual([]);
  f.stop();
});

test("obsolete intent and a later focus request cannot complete an earlier replay", async () => {
  const resolves: Array<(value: boolean) => void> = [];
  const f = fixture({ focus: () => new Promise((done) => { resolves.push(done); }) });
  let current = true;
  const abandoned = f.host.focusWindow(null, () => current);
  await Promise.resolve(); await Promise.resolve();
  current = false;
  resolves[0](true);
  expect(await abandoned).toBe(false);
  const older = f.host.focusWindow(null, () => true);
  await Promise.resolve();
  const newer = f.host.focusWindow(null, () => true);
  await Promise.resolve();
  resolves[1](true);
  expect(await older).toBe(false);
  resolves[2](true);
  expect(await newer).toBe(true);
  expect(f.calls).toEqual([]);
  f.stop();
});

test("disconnect, close and host restart revoke an in-flight native focus acknowledgement", async () => {
  for (const invalidation of ["disconnect", "close", "restart"] as const) {
    let resolve!: (value: boolean) => void;
    const f = fixture({ focus: () => new Promise((done) => { resolve = done; }) });
    await f.host.open("tab");
    await f.show();
    const disconnect = f.connectChild();
    const pending = f.host.focusWindow("editor-1", () => true);
    await Promise.resolve();
    let stopAgain: (() => void) | undefined;
    if (invalidation === "disconnect") disconnect();
    if (invalidation === "close") f.fire({ kind: "closed", nativeLabel: "prisena-editor-1" });
    if (invalidation === "restart") { f.stop(); stopAgain = f.host.start(); }
    f.calls.length = 0;
    resolve(true);
    expect(await pending).toBe(false);
    expect(f.calls).toEqual([]);
    (stopAgain ?? f.stop)();
  }
});

test("tagged native focus notifications never become owner visits, even after acknowledgement", async () => {
  let resolve!: (value: boolean) => void;
  let requestId: string | undefined;
  const f = fixture({ focus: (_label, id) => { requestId = id; return new Promise((done) => { resolve = done; }); } });
  await f.host.open("tab");
  await f.show();
  f.calls.length = 0;
  const pending = f.host.focusWindow("editor-1", () => true);
  await Promise.resolve();
  expect(requestId).toMatch(/^navfocus-[a-f0-9]{32}$/);
  f.fire({ kind: "focused", nativeLabel: "prisena-editor-1", focusRequestId: requestId });
  expect(f.calls).toEqual([]);
  resolve(true);
  expect(await pending).toBe(true);
  // No finite acknowledgement window: an arbitrarily late tagged event is
  // still programmatic; an untagged real user focus remains visible at once.
  f.fire({ kind: "focused", nativeLabel: "prisena-editor-1", focusRequestId: requestId });
  expect(f.calls).toEqual([]);
  f.fire({ kind: "focused", nativeLabel: "main" });
  f.fire({ kind: "focused", nativeLabel: "prisena-editor-1" });
  expect(f.calls).toEqual(["active:main", "active:editor-1"]);
  f.stop();
});

test("history focus ids are unique and legacy presentation focus remains untagged", async () => {
  const requests: Array<{ label: string; requestId?: string }> = [];
  const f = fixture({ focus: async (label, requestId) => { requests.push({ label, requestId }); return true; } });
  await f.host.focusWindow(null, () => true);
  await f.host.focusWindow(null, () => true);
  expect(requests).toHaveLength(2);
  expect(requests[0].requestId).not.toBe(requests[1].requestId);
  expect(requests.every(request => request.requestId !== undefined && request.requestId.length <= 64)).toBe(true);
  await f.host.open("tab");
  await f.show();
  f.host.move("tab", null);
  expect(requests.at(-1)).toEqual({ label: "main", requestId: undefined });
  f.stop();
});


test("an intent revoked while native listeners start issues no late focus command", async () => {
  let ready!: (stop: () => void) => void;
  const f = fixture({ listen: () => new Promise((done) => { ready = done; }) });
  let current = true;
  const pending = f.host.focusWindow(null, () => current);
  current = false;
  ready(() => {});
  expect(await pending).toBe(false);
  expect(f.calls).toEqual([]);
  f.stop();
});

test("reconnecting a child cannot validate an earlier document's focus acknowledgement", async () => {
  let resolve!: (value: boolean) => void;
  const f = fixture({ focus: () => new Promise((done) => { resolve = done; }) });
  await f.host.open("tab");
  await f.show();
  const pending = f.host.focusWindow("editor-1", () => true);
  await Promise.resolve();
  f.connectChild();
  resolve(true);
  expect(await pending).toBe(false);
  f.stop();
});
