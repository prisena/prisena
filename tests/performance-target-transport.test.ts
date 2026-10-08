import { expect, test } from "bun:test";
import { createEditorWindowHost, type EditorWindowHost } from "../src/editorWindows";
import { createNativeWorkspaceWindowPlatform } from "../src/api/workspaceWindowPlatform";
import { listenPerformanceCaptureEvent } from "../src/api/performanceCapture";

test("actual Tauri JS adapter targets each Workspace and registers Editor callbacks in its owner realm", async () => {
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
    for (const listener of listeners.values()) if (listener.name === name && (listener.target.kind === "Any" || listener.target.label === label)) {
      const callback = callbacks.get(listener.handler)!;
      expect(callback.realm).toBe(listener.realm); callback.receive({ payload });
    }
  };
  let stop: (() => void) | undefined;
  try {
    use(a); const offA = await listenPerformanceCaptureEvent("prisena://performance-capture/changed", payload => seen.a.push(payload), a as unknown as Window);
    const host = createEditorWindowHost({ nativeWindows: createNativeWorkspaceWindowPlatform("a"), detach: () => true, restore() {}, closeTabs() {}, moveTab() {}, focus() {}, reportError() {} }, a as unknown as Window);
    stop = host.start(); host.prepare(); for (let i=0;i<20;i++) await Promise.resolve();
    const bridge = a.__prisenaEditorWindows!;
    const disconnect = bridge.connect("editor-1", child as unknown as Window, () => {}, { nativeLabel: "prisena-editor-1" });
    const offEditor = await listenPerformanceCaptureEvent("prisena://performance-capture/changed", payload => seen.editor.push(payload), child as unknown as Window);
    const flush: unknown[] = [];
    await listenPerformanceCaptureEvent("prisena://performance-capture/flush", payload => flush.push(payload), child as unknown as Window);
    await expect(bridge.listenPerformance("editor-1", {} as Window, "prisena://performance-capture/changed", () => {})).rejects.toThrow();
    use(b); const offB = await listenPerformanceCaptureEvent("prisena://performance-capture/changed", payload => seen.b.push(payload), b as unknown as Window);
    for (const listener of listeners.values()) expect(listener.target.kind).toBe("WebviewWindow");
    deliver("a", "prisena://performance-capture/changed", { stateSequence: 7, captureToken: "owner-a-only" });
    deliver("b", "prisena://performance-capture/changed", { stateSequence: 7 });
    deliver("prisena-editor-1", "prisena://performance-capture/changed", { stateSequence: 7, captureToken: "owner-a-only" });
    expect(seen.a).toHaveLength(1); expect(seen.b).toEqual([{ stateSequence: 7 }]); expect(seen.editor).toEqual(seen.a);
    deliver("prisena-editor-1", "prisena://performance-capture/flush", { captureGeneration: 1, snapshotSequence: 3 });
    expect(flush).toEqual([{ captureGeneration: 1, snapshotSequence: 3 }]); expect(childCallbacks).toBe(0);
    use(a); disconnect();
    deliver("prisena-editor-1", "prisena://performance-capture/changed", { stateSequence: 8 });
    deliver("prisena-editor-1", "prisena://performance-capture/flush", { captureGeneration: 1 });
    expect(seen.editor).toHaveLength(1); expect(flush).toHaveLength(1);
    expect([...listeners.values()].some(v => v.target.label === "prisena-editor-1")).toBe(false);
    offEditor(); offA(); use(b); offB(); use(a);
  } finally {
    use(a); stop?.();
    if (previous) Object.defineProperty(globalThis, "window", previous); else Reflect.deleteProperty(globalThis, "window");
  }
});
