import { expect, test } from "bun:test";
import { createEditorWindowHost, type EditorWindowHost } from "../src/editorWindows";
import { createNativeWorkspaceWindowPlatform } from "../src/api/workspaceWindowPlatform";
import { listenApplicationRealmEvent } from "../src/api/applicationRealmEvents";

test("application listeners register warm Editor callbacks in the authenticated owner before projection connects", async () => {
  const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
  type Callback = (event: { payload: unknown }) => void;
  const callbacks = new Map<number, { realm: string; receive: Callback }>();
  const listeners = new Map<number, { realm: string; handler: number; name: string; target: { kind: string; label?: string } }>();
  let next = 0, childCallbacks = 0;
  const child = { closed: false, location: { hash: "#editor-window=editor-1&warm" }, opener: undefined as unknown,
    __TAURI_INTERNALS__: { transformCallback() { childCallbacks++; throw Error("inherited IPC cannot install a callback from this realm"); } },
    addEventListener() {}, removeEventListener() {}, close() { this.closed = true; } };
  const owner = (label: string) => ({ __prisenaEditorWindows: undefined as EditorWindowHost | undefined,
    location: { href: "http://localhost:1420/", hash: "" }, screenX: 0, screenY: 0,
    open() { return child; }, addEventListener() {}, removeEventListener() {},
    setTimeout: () => 1, clearTimeout() {}, setInterval: () => 1, clearInterval() {},
    __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener(_name: string, id: number) { listeners.delete(id); } },
    __TAURI_INTERNALS__: { metadata: { currentWindow: { label } },
      transformCallback(receive: Callback) { const id = ++next; callbacks.set(id, { realm: label, receive }); return id; },
      async invoke(command: string, args: Record<string, unknown>) {
        if (command === "plugin:event|listen") { const id = ++next; listeners.set(id, { realm: label, handler: args.handler as number, name: args.event as string, target: args.target as { kind: string; label?: string } }); return id; }
        if (command === "plugin:event|unlisten") { const id = args.eventId as number; const listener = listeners.get(id); if (listener) callbacks.delete(listener.handler); listeners.delete(id); return; }
        if (command === "close_editor_window") return true;
        throw Error(`unexpected ${command}`);
      },
    },
  });
  const a = owner("a"), b = owner("b"); child.opener = a;
  const use = (value: unknown) => Object.defineProperty(globalThis, "window", { configurable: true, value });
  const seen = { a: [] as unknown[], b: [] as unknown[], editor: [] as unknown[] };
  const deliver = (label: string, name: string, payload: unknown) => {
    for (const listener of listeners.values()) if (listener.name === name && (listener.realm === label)) {
      const callback = callbacks.get(listener.handler)!;
      expect(callback.realm).toBe(listener.realm); callback.receive({ payload });
    }
  };
  let stop: (() => void) | undefined;
  try {
    use(a); const offA = await listenApplicationRealmEvent("prisena://application-settings/changed", payload => seen.a.push(payload), a as unknown as Window);
    const nativeWindows = createNativeWorkspaceWindowPlatform("a");
    const host = createEditorWindowHost({ nativeWindows, detach: () => true, restore() {}, closeTabs() {}, moveTab() {}, focus() {}, reportError() {} }, a as unknown as Window);
    stop = host.start(); host.prepare(); for (let i=0;i<20;i++) await Promise.resolve();
    const bridge = a.__prisenaEditorWindows!;
    // Bootstrap listeners are needed before EditorWindowApp connects its projection.
    const offEditor = await listenApplicationRealmEvent("prisena://application-settings/changed", payload => seen.editor.push(payload), child as unknown as Window);
    const flush: unknown[] = [];
    await listenApplicationRealmEvent("format-capability-directory-changed", payload => flush.push(payload), child as unknown as Window);
    await expect(bridge.listenApplicationEvent("editor-1", {} as Window, "prisena://application-settings/changed", () => {})).rejects.toThrow();
    const extra = await Promise.all(Array.from({ length: 4 }, () => bridge.listenApplicationEvent("editor-1", child as unknown as Window, "prisena://application-settings/changed", () => {})));
    await expect(bridge.listenApplicationEvent("editor-1", child as unknown as Window, "prisena://application-settings/changed", () => {})).rejects.toThrow("applicationEventUnavailable");
    for (const off of extra) { off(); off(); }
    for (let turn = 0; turn < 12; turn++) await Promise.resolve();
    use(b); const offB = await listenApplicationRealmEvent("prisena://application-settings/changed", payload => seen.b.push(payload), b as unknown as Window);
    for (const listener of listeners.values()) if (listener.name !== "prisena:workspace-window-event") expect(listener.target.kind).toBe("Any");
    deliver("a", "prisena://application-settings/changed", { stateSequence: 7, captureToken: "owner-a-only" });
    deliver("b", "prisena://application-settings/changed", { stateSequence: 7 });
    expect(seen.a).toHaveLength(1); expect(seen.b).toEqual([{ stateSequence: 7 }]); expect(seen.editor).toEqual(seen.a);
    deliver("a", "format-capability-directory-changed", { captureGeneration: 1, snapshotSequence: 3 });
    expect(flush).toEqual([{ captureGeneration: 1, snapshotSequence: 3 }]); expect(childCallbacks).toBe(0);
    use(a);
    const originalListen = nativeWindows.listenApplicationEvent!;
    let completeInstall!: () => void;
    const installed = new Promise<void>(resolve => { completeInstall = resolve; });
    let lateUnlistens = 0;
    nativeWindows.listenApplicationEvent = async (name, receive) => {
      const dispose = await originalListen(name, receive);
      await installed;
      return () => { lateUnlistens++; dispose(); };
    };
    const late = bridge.listenApplicationEvent("editor-1", child as unknown as Window, "prisena://application-settings/changed", () => { throw Error("closed child received an event"); });
    for (let turn = 0; turn < 12; turn++) await Promise.resolve();
    bridge.windowClosing("editor-1", child as unknown as Window);
    completeInstall(); await late;
    for (let turn = 0; turn < 12; turn++) await Promise.resolve();
    expect(lateUnlistens).toBe(1);
    deliver("a", "prisena://application-settings/changed", { stateSequence: 8 });
    deliver("a", "format-capability-directory-changed", { captureGeneration: 1 });
    expect(seen.editor).toHaveLength(1); expect(flush).toHaveLength(1);
    for (let turn = 0; turn < 12; turn++) await Promise.resolve();
    expect([...listeners.values()].filter(v => v.realm === "a" && v.name !== "prisena:workspace-window-event")).toHaveLength(1);
    offEditor(); offA(); use(b); offB(); use(a);
  } finally {
    use(a); stop?.();
    if (previous) Object.defineProperty(globalThis, "window", previous); else Reflect.deleteProperty(globalThis, "window");
  }
});
