import { expect, test } from "bun:test";
import { createEditorWindowHost, type EditorWindowHost, type WorkspaceWindowPlatform } from "../src/editorWindows";

/** A window that records the listeners it is given, so a test can raise them. */
function listeners() {
  const registered = new Map<string, Set<() => void>>();
  return {
    registered,
    raise(type: string) {
      for (const listener of [...registered.get(type) ?? []]) listener();
    },
    addEventListener(type: string, listener: () => void) {
      (registered.get(type) ?? registered.set(type, new Set()).get(type)!).add(listener);
    },
    removeEventListener(type: string, listener: () => void) {
      registered.get(type)?.delete(listener);
    },
  };
}

function fixture(
  blocked = false,
  nativeGeometry?: Pick<WorkspaceWindowPlatform, "ownerLabel" | "read">,
  workbenchLayout?: () => unknown,
  takePriorSqlDraft?: (documentId: string) => string | undefined,
) {
  const calls: string[] = [];
  const timers = new Map<number, () => void>();
  let nextTimer = 0;
  const child = {
    closed: false,
    close() { this.closed = true; calls.push("close"); },
    focus() { calls.push("focus:child"); },
    screenX: 2000, screenY: 100, outerWidth: 1080, outerHeight: 700,
    ...listeners(),
  };
  const owner = {
    __prisenaEditorWindows: undefined as EditorWindowHost | undefined,
    location: { href: "http://localhost:1420/" },
    screenX: 0, screenY: 0, outerWidth: 1440, outerHeight: 920,
    focus() { calls.push("focus:owner"); },
    open: (_url: string, _target: string, features: string) => {
      calls.push(`open:${features}`);
      return blocked ? null : child;
    },
    setTimeout(callback: () => void) { timers.set(++nextTimer, callback); return nextTimer; },
    clearTimeout(id: number) { timers.delete(id); },
    setInterval: () => 0, clearInterval() {},
    ...listeners(),
  };
  const host = createEditorWindowHost({
    detach(tab, id) { calls.push(`detach:${tab}:${id}`); return true; },
    restore(id) { calls.push(`restore:${id}`); },
    closeTabs(id) { calls.push(`closeTabs:${id}`); },
    moveTab(tab, id) { calls.push(`move:${tab}:${id ?? "main"}`); },
    focus(id) { calls.push(`focused:${id ?? "main"}`); },
    reportError() { calls.push("error"); },
    workbenchLayout,
    takePriorSqlDraft,
    nativeWindows: nativeGeometry && {
      ...nativeGeometry,
      focus: async (label) => { (label === nativeGeometry.ownerLabel ? owner : child).focus(); return true; },
      close: async () => { child.close(); },
      present: async () => true,
      listen: async () => () => {},
    },
  }, owner as unknown as Window);
  const stop = host.start();
  return {
    host, bridge: owner.__prisenaEditorWindows!, owner, child,
    childWindow: child as unknown as Window, calls, timers, stop,
  };
}

/** Everything but the placement, which each test states for itself. */
function opened(calls: readonly string[]): string[] {
  return calls.filter((call) => !call.startsWith("open:"));
}

test("SQL editor focus reaches only the retained child's current connection", async () => {
  const f = fixture();
  await f.host.open("tab");
  const calls: string[] = [];
  const disconnect = f.bridge.connect("editor-1", f.childWindow, () => {}, {
    focusSqlEditor(documentId) { calls.push(`old:${documentId}`); },
  });
  f.host.focusSqlEditor("editor-1", "session");
  f.bridge.connect("editor-1", f.childWindow, () => {}, {
    focusSqlEditor(documentId) { calls.push(`new:${documentId}`); },
  });
  disconnect();
  f.host.focusSqlEditor("editor-1", "session");
  f.bridge.windowClosing("editor-1", f.childWindow);
  f.host.focusSqlEditor("editor-1", "session");
  expect(calls).toEqual(["old:session", "new:session"]);
  f.stop();
});

test("a native Query menu command reaches only the frontmost child's current connection (#658 D3)", async () => {
  const f = fixture();
  await f.host.open("tab");
  const calls: string[] = [];
  expect(f.host.queryMenuCommand("prisena-editor-1", "run")).toBe(false);
  const disconnect = f.bridge.connect("editor-1", f.childWindow, () => {}, {
    nativeLabel: "prisena-editor-1",
    queryMenuCommand(command) { calls.push(`old:${command}`); },
  });
  expect(f.host.queryMenuCommand("prisena-editor-1", "cancelRun")).toBe(true);
  expect(f.host.queryMenuCommand("prisena-editor-9", "cancelRun")).toBe(false);
  f.bridge.connect("editor-1", f.childWindow, () => {}, {
    nativeLabel: "prisena-editor-1",
    queryMenuCommand(command) { calls.push(`new:${command}`); },
  });
  disconnect();
  f.host.queryMenuCommand("prisena-editor-1", "results");
  f.bridge.windowClosing("editor-1", f.childWindow);
  expect(f.host.queryMenuCommand("prisena-editor-1", "plan")).toBe(false);
  expect(calls).toEqual(["old:cancelRun", "new:results"]);
  f.stop();
});

test("only the child's retained File Tab can consume its owner's pending SQL undo baseline", async () => {
  const consumed: string[] = [];
  const f = fixture(false, undefined, undefined, (documentId) => {
    consumed.push(documentId);
    return "SELECT before";
  });
  await f.host.open("tab");
  const disconnect = f.bridge.connect("editor-1", f.childWindow, () => {});
  f.host.publish(() => ({ panes: [{ tabs: [{ tabId: "tab", kind: "file", sessionId: "session" }] }] }) as never);
  expect(f.bridge.takePriorSqlDraft?.("editor-1", {} as Window, "session")).toBeUndefined();
  expect(f.bridge.takePriorSqlDraft?.("editor-1", f.childWindow, "other-session")).toBeUndefined();
  expect(f.bridge.takePriorSqlDraft?.("editor-1", f.childWindow, "session")).toBe("SELECT before");
  disconnect();
  expect(f.bridge.takePriorSqlDraft?.("editor-1", f.childWindow, "session")).toBeUndefined();
  expect(consumed).toEqual(["session"]);
  f.stop();
});

test("hands its own child the layout the owner requests when the child asks, and nobody else (ADR-0173)", async () => {
  let requested: unknown = { panelPosition: "bottom" };
  const f = fixture(false, undefined, () => requested);
  await f.host.open("tab");
  expect(f.bridge.workbenchLayout?.("editor-1", f.childWindow)).toEqual({ panelPosition: "bottom" });
  // The owner moved its Panel after this window was prepared: the child asks
  // when its Workbench mounts, so it starts from the owner's layout then.
  requested = { panelPosition: "right" };
  expect(f.bridge.workbenchLayout?.("editor-1", f.childWindow)).toEqual({ panelPosition: "right" });
  expect(f.bridge.workbenchLayout?.("editor-1", {} as Window)).toBeNull();
  expect(f.bridge.workbenchLayout?.("editor-2", f.childWindow)).toBeNull();
  requested = undefined;
  expect(f.bridge.workbenchLayout?.("editor-1", f.childWindow)).toBeNull();
  f.stop();
  requested = { panelPosition: "left" };
  expect(f.bridge.workbenchLayout?.("editor-1", f.childWindow)).toBeNull();
});

test("blocked and unresponsive windows leave the source Tab in place", () => {
  const blocked = fixture(true);
  blocked.host.open("tab");
  expect(opened(blocked.calls)).toEqual(["error"]);
  blocked.stop();
  const timeout = fixture();
  timeout.host.open("tab");
  expect(opened(timeout.calls)).toEqual([]);
  for (const expire of [...timeout.timers.values()]) expire();
  expect(opened(timeout.calls)).toEqual(["close", "error"]);
  timeout.stop();
});

test("a delayed native geometry reply cannot reopen a closed Workspace or consume one Tab twice", async () => {
  let resolve!: (geometry: import("../src/editorWindows").WorkspaceWindowGeometry) => void;
  let reads = 0;
  let started!: () => void;
  const readStarted = new Promise<void>((done) => { started = done; });
  const f = fixture(false, {
    ownerLabel: "main",
    read() { reads++; started(); return new Promise((done) => { resolve = done; }); },
  });
  const pointer = { screenX: 3500, screenY: 700 };
  const first = f.host.open("tab", pointer);
  await f.host.open("tab", pointer);
  await readStarted;
  expect(reads).toBe(1);
  f.stop();
  // React Strict Mode can restart effects on the same host. The old request
  // still belongs to the ended lifetime and must not enter the restarted one.
  const stopAgain = f.host.start();
  resolve({ ownerNativeLabel: "main", pointer: { ...pointer, primaryButtonDown: false }, windows: [] });
  await first;
  expect(f.calls).toEqual([]);
  stopAgain();
});

test("closing the source child cancels its pending tear-off even though the Tab returns to main", async () => {
  let resolve!: (geometry: import("../src/editorWindows").WorkspaceWindowGeometry) => void;
  const f = fixture(false, { ownerLabel: "main", read: () => new Promise((done) => { resolve = done; }) });
  await f.host.open("tab");
  f.bridge.connect("editor-1", f.childWindow, () => {}, { nativeLabel: "prisena-editor-1" });
  const snapshot = { panes: [{ tabs: [{ tabId: "tab" }] }] } as never;
  f.host.publish(() => snapshot);
  f.bridge.didRender("editor-1", f.childWindow, snapshot);
  await Promise.resolve();
  f.calls.length = 0;
  const pointer = { screenX: 3500, screenY: 700 };
  const pending = f.host.open("tab", pointer);
  await Promise.resolve();
  f.host.returnWindow("editor-1");
  resolve({ ownerNativeLabel: "main", pointer: { ...pointer, primaryButtonDown: false }, windows: [] });
  await pending;
  expect(f.calls).toEqual(["restore:editor-1", "close", "focus:owner"]);
  f.stop();
});

test("only the exact opened child may accept a Tab, and reconnecting never moves it twice", () => {
  const f = fixture();
  f.host.open("tab");
  expect(() => f.bridge.connect("editor-1", {} as Window, () => {})).toThrow();
  expect(opened(f.calls)).toEqual([]);
  f.bridge.connect("editor-1", f.childWindow, () => {})();
  f.bridge.connect("editor-1", f.childWindow, () => {});
  expect(opened(f.calls)).toEqual(["detach:tab:editor-1", "focused:editor-1"]);
  // The reader closing the window closes its Tabs once (ADR-0172).
  f.bridge.windowClosing("editor-1", f.childWindow);
  f.bridge.windowClosing("editor-1", f.childWindow);
  expect(opened(f.calls)).toEqual([
    "detach:tab:editor-1", "focused:editor-1", "closeTabs:editor-1", "close",
  ]);
  f.stop();
});

test("disposing the owner returns retained Tabs and closes every connected child", () => {
  const f = fixture();
  f.host.open("tab");
  f.bridge.connect("editor-1", f.childWindow, () => {});
  f.stop();
  expect(f.child.closed).toBe(true);
  expect(f.calls.filter((call) => call === "restore:editor-1")).toHaveLength(1);
});

test("the focused window is the one a new Tab is meant for, and a closed child stops claiming it", () => {
  const f = fixture();
  f.host.open("tab");
  f.bridge.connect("editor-1", f.childWindow, () => {});
  f.calls.length = 0;
  f.owner.raise("focus");
  expect(f.calls).toEqual(["focused:main"]);
  f.child.raise("focus");
  expect(f.calls).toEqual(["focused:main", "focused:editor-1"]);
  f.bridge.windowClosing("editor-1", f.childWindow);
  f.child.raise("focus");
  expect(f.calls.filter((call) => call === "focused:editor-1")).toHaveLength(1);
  f.stop();
  f.owner.raise("focus");
  expect(f.calls.filter((call) => call === "focused:main")).toHaveLength(1);
});

test("a Tab dropped inside a window of this Workspace moves there instead of opening another", () => {
  const f = fixture();
  f.host.open("tab");
  f.bridge.connect("editor-1", f.childWindow, () => {});
  f.calls.length = 0;

  // Inside the owner's outer rect, including the part above its own viewport.
  f.host.open("tab", { screenX: 400, screenY: 10 });
  expect(f.calls).toEqual(["move:tab:main", "focus:owner"]);
  f.calls.length = 0;

  // Inside the child's own native title bar: its window, so no third one.
  f.host.open("tab", { screenX: 2400, screenY: 110 });
  expect(f.calls).toEqual(["move:tab:editor-1", "focus:child"]);
  f.calls.length = 0;

  // Beyond every window: a new one, placed relative to the pointer.
  f.host.open("tab", { screenX: 3400, screenY: 500 });
  expect(f.calls).toEqual(["open:popup,width=1080,height=700,left=3320,top=420"]);
  f.stop();
});

test("a window that has not connected yet owns no screen rectangle", () => {
  const f = fixture();
  f.host.open("tab");
  f.calls.length = 0;
  // The child's rect is real but its Tab has not moved, so a drop over it is
  // not a move into it; only the owner and connected children are hit tested.
  f.host.open("other", { screenX: 2400, screenY: 110 });
  expect(f.calls).toEqual(["open:popup,width=1080,height=700,left=2320,top=30"]);
  f.stop();
});

test("a child is re-rendered only for a snapshot that differs from the one it holds", () => {
  const f = fixture();
  const received: number[] = [];
  f.host.open("tab");
  f.bridge.connect("editor-1", f.childWindow, (props) => received.push(props?.panes.length ?? 0));
  const panes = [{ id: "pane-1", tabs: [{}], activeTabId: null, activeSession: null, activeGeneration: null }];
  const snapshot = { panes, layout: { kind: "pane", paneId: "pane-1" } };
  f.host.publish(() => ({ ...snapshot }) as never);
  f.host.publish(() => ({ ...snapshot }) as never);
  expect(received).toEqual([1]);
  f.host.publish(() => ({ ...snapshot, activePaneId: "pane-2" }) as never);
  expect(received).toEqual([1, 1]);
  f.stop();
});

test("retiring a moved Tab revokes the old child projection before native close completes", () => {
  const f = fixture();
  const received: Array<unknown> = [];
  // AppKit may finish closing later, so closed cannot stand in for revocation.
  f.child.close = () => { f.calls.push("close-requested"); };
  f.host.open("tab");
  f.bridge.connect("editor-1", f.childWindow, (props) => received.push(props));
  const snapshot = { panes: [{ tabs: [{ tabId: "tab" }] }] };
  f.host.publish(() => snapshot as never);
  f.host.publish(() => null);
  expect(received).toEqual([snapshot, null]);
  expect(f.child.closed).toBe(false);
  expect(() => f.bridge.connect("editor-1", f.childWindow, () => {})).toThrow();
  f.stop();
});

test("a Browser Mock child learns its popup is on screen as soon as it takes the Tab", () => {
  const f = fixture();
  const announced: string[] = [];
  f.host.open("tab");
  // There is no shell to ask: the popup has been visible since `open`, so the
  // assignment itself is the reveal (ADR-0125).
  f.bridge.connect("editor-1", f.childWindow, () => {}, { onPresented: () => announced.push("first") });
  expect(announced).toEqual(["first"]);
  expect(opened(f.calls)).toEqual(["detach:tab:editor-1", "focused:editor-1"]);
  f.bridge.connect("editor-1", f.childWindow, () => {}, { onPresented: () => announced.push("again") });
  expect(announced).toEqual(["first", "again"]);
  f.stop();
});

test("a child names its own native window, and that name goes away with the child", () => {
  const f = fixture();
  f.host.open("tab");
  // Nothing to present on until the child has said what it is called.
  expect(f.host.nativeLabel("editor-1")).toBeNull();
  f.bridge.connect("editor-1", f.childWindow, () => {}, { nativeLabel: "prisena-editor-3" });
  expect(f.host.nativeLabel("editor-1")).toBe("prisena-editor-3");
  expect(f.host.nativeLabel("editor-9")).toBeNull();
  // The Browser Mock has no shell, so its child connects without a label.
  f.bridge.connect("editor-1", f.childWindow, () => {});
  expect(f.host.nativeLabel("editor-1")).toBeNull();
  f.bridge.connect("editor-1", f.childWindow, () => {}, { nativeLabel: "prisena-editor-3" });
  f.bridge.windowClosing("editor-1", f.childWindow);
  expect(f.host.nativeLabel("editor-1")).toBeNull();
  f.stop();
});


test("navigation focus admits live Browser Mock windows without synthesizing Workspace focus", async () => {
  const f = fixture();
  await f.host.open("tab");
  f.bridge.connect("editor-1", f.childWindow, () => {});
  f.calls.length = 0;
  expect(await f.host.focusWindow("editor-1", () => true)).toBe(true);
  expect(await f.host.focusWindow(null, () => true)).toBe(true);
  expect(f.calls).toEqual(["focus:child", "focus:owner"]);
  f.stop();
});

test("navigation focus refuses unknown, disconnected, closed and obsolete Browser targets", async () => {
  const f = fixture();
  await f.host.open("tab");
  expect(await f.host.focusWindow("editor-1", () => true)).toBe(false);
  const disconnect = f.bridge.connect("editor-1", f.childWindow, () => {});
  f.calls.length = 0;
  expect(await f.host.focusWindow("editor-9", () => true)).toBe(false);
  expect(await f.host.focusWindow("editor-1", () => false)).toBe(false);
  disconnect();
  expect(await f.host.focusWindow("editor-1", () => true)).toBe(false);
  f.bridge.connect("editor-1", f.childWindow, () => {});
  f.child.closed = true;
  expect(await f.host.focusWindow("editor-1", () => true)).toBe(false);
  expect(f.calls).toEqual([]);
  f.stop();
  expect(await f.host.focusWindow(null, () => true)).toBe(false);
});

test("a refused Browser focus is left to the replay controller to report", async () => {
  const f = fixture();
  await f.host.open("tab");
  f.bridge.connect("editor-1", f.childWindow, () => {});
  f.child.focus = () => { throw new Error("Browser denied focus"); };
  f.calls.length = 0;
  expect(await f.host.focusWindow("editor-1", () => true)).toBe(false);
  expect(f.calls).toEqual([]);
  f.stop();
});


test("Browser navigation focus suppresses only its own synchronous DOM feedback", async () => {
  const f = fixture();
  await f.host.open("tab");
  f.bridge.connect("editor-1", f.childWindow, () => {});
  f.calls.length = 0;
  f.child.focus = () => f.child.raise("focus");
  f.owner.focus = () => f.owner.raise("focus");
  expect(await f.host.focusWindow("editor-1", () => true)).toBe(true);
  expect(await f.host.focusWindow(null, () => true)).toBe(true);
  expect(f.calls).toEqual([]);
  f.child.raise("focus");
  f.owner.raise("focus");
  expect(f.calls).toEqual(["focused:editor-1", "focused:main"]);
  f.stop();
});

test("native realms do not treat DOM focus as a second owner focus source", async () => {
  const f = fixture(false, { ownerLabel: "main", read: async () => ({
    ownerNativeLabel: "main", pointer: { screenX: 0, screenY: 0, primaryButtonDown: false }, windows: [],
  }) });
  await f.host.open("tab");
  f.bridge.connect("editor-1", f.childWindow, () => {}, { nativeLabel: "prisena-editor-1" });
  await Promise.resolve();
  f.calls.length = 0;
  f.child.raise("focus");
  f.owner.raise("focus");
  expect(f.calls).toEqual([]);
  f.stop();
});
