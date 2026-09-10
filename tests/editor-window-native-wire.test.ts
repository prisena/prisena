import { expect, test } from "bun:test";
import { createEditorWindowHost, type EditorWindowHost } from "../src/editorWindows";
import { createNativeWorkspaceWindowPlatform } from "../src/api/workspaceWindowPlatform";
import type { WorkbenchProps } from "../src/types";

/** Settle real adapter/host IPC promises without a real window or UI timer. */
async function settle() {
  for (let turn = 0; turn < 12; turn++) await Promise.resolve();
}

/**
 * Exercise the actual host -> native adapter -> Tauri API stack. The only
 * mocked seam is the final JSON IPC boundary, where Rust denies extra point
 * fields. In particular this fixture must not strip primaryButtonDown in a
 * fake platform.present: doing so hid the production drag-only failure.
 */
async function tearOffThroughNativeWire(atPointer: boolean) {
  const previousWindow = Object.getOwnPropertyDescriptor(globalThis, "window");
  const wire: Array<{ command: string; args: Record<string, unknown> }> = [];
  const operations: string[] = [];
  const received: Array<WorkbenchProps | null> = [];
  let placement = "main-pane";
  let popupUrl = "";
  const child = {
    closed: false,
    close() { this.closed = true; },
    focus() { throw new Error("native windows must not use DOM focus"); },
    addEventListener() {}, removeEventListener() {},
  } as unknown as Window;
  const owner = {
    __prisenaEditorWindows: undefined as EditorWindowHost | undefined,
    __TAURI_INTERNALS__: {
      transformCallback: () => 7,
      async invoke(command: string, args: Record<string, unknown> = {}) {
        // Match the real transport's serialization without adapting its shape.
        const serialized = JSON.parse(JSON.stringify(args)) as Record<string, unknown>;
        wire.push({ command, args: serialized });
        switch (command) {
          case "plugin:event|listen": return 1;
          case "plugin:event|unlisten": return;
          case "get_workspace_window_geometry": return {
            ownerNativeLabel: "main",
            pointer: { screenX: -1200.5, screenY: 300.25, primaryButtonDown: false },
            windows: [],
          };
          case "present_editor_window": {
            const point = serialized.screenPoint as Record<string, unknown> | undefined;
            if (point) {
              const unknownField = Object.keys(point).find((key) => key !== "screenX" && key !== "screenY");
              if (unknownField) throw new Error(`unknown field \`${unknownField}\`, expected \`screenX\` or \`screenY\``);
            }
            return true;
          }
          case "close_editor_window": child.closed = true; return true;
          case "focus_workspace_window": return true;
          default: throw new Error(`Unexpected native command: ${command}`);
        }
      },
    },
    __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
    location: { href: "http://localhost:1420/" }, screenX: 0, screenY: 0,
    open(url: string) { popupUrl = url; operations.push("open"); return child; },
    addEventListener() {}, removeEventListener() {},
    setTimeout: () => 1, clearTimeout() {}, setInterval: () => 1, clearInterval() {},
  };
  Object.defineProperty(globalThis, "window", { configurable: true, value: owner });
  const host = createEditorWindowHost({
    nativeWindows: createNativeWorkspaceWindowPlatform("main"),
    source: () => placement,
    detach() { placement = "editor-pane"; operations.push("detach"); return true; },
    restore() { placement = "main-pane"; operations.push("restore"); },
    moveTab() { operations.push("move"); },
    focus() {},
    reportError() { operations.push("error"); },
  }, owner as unknown as Window);
  const stop = host.start();
  try {
    host.prepare();
    await settle();
    const bridge = owner.__prisenaEditorWindows!;
    bridge.connect("editor-1", child, (snapshot) => received.push(snapshot), { nativeLabel: "prisena-editor-1" });
    if (atPointer) await host.moveAtPointer("retained-tab");
    else await host.open("retained-tab");
    const snapshot = { panes: [{ tabs: [{ tabId: "retained-tab" }] }] } as unknown as WorkbenchProps;
    host.publish(() => snapshot);
    expect(wire.filter(({ command }) => command === "present_editor_window")).toHaveLength(0);
    bridge.didRender("editor-1", child, snapshot);
    await settle();

    // An argument decoder failure makes the real host catch and restore, so
    // these assertions catch the user-visible failed tear-off as well as JSON.
    expect(operations).toEqual(["open", "detach"]);
    expect(placement).toBe("editor-pane");
    expect(received.at(-1)).toBe(snapshot);
    expect(child.closed).toBe(false);
    expect(new URL(popupUrl).hash).toBe("#editor-window=editor-1&warm");
    return wire;
  } finally {
    stop();
    await settle();
    if (previousWindow) Object.defineProperty(globalThis, "window", previousWindow);
    else Reflect.deleteProperty(globalThis, "window");
  }
}

test("native drag geometry reaches presentation as strict position JSON without button state or rollback", async () => {
  const wire = await tearOffThroughNativeWire(true);
  expect(wire.filter(({ command }) => command === "get_workspace_window_geometry")).toHaveLength(1);
  expect(wire.filter(({ command }) => command === "present_editor_window")).toEqual([{
    command: "present_editor_window",
    args: { nativeLabel: "prisena-editor-1", screenPoint: { screenX: -1200.5, screenY: 300.25 } },
  }]);
});

test("the same native host keeps menu tear-off positionless without reading drag geometry", async () => {
  const wire = await tearOffThroughNativeWire(false);
  expect(wire.filter(({ command }) => command === "get_workspace_window_geometry")).toHaveLength(0);
  expect(wire.filter(({ command }) => command === "present_editor_window")).toEqual([{
    command: "present_editor_window", args: { nativeLabel: "prisena-editor-1" },
  }]);
});
