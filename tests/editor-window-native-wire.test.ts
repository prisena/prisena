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
async function tearOffThroughNativeWire(
  atPointer: boolean,
  grab?: { x: number; y: number; width: number; height: number },
) {
  const previousWindow = Object.getOwnPropertyDescriptor(globalThis, "window");
  const wire: Array<{ command: string; args: Record<string, unknown> }> = [];
  const operations: string[] = [];
  const received: Array<WorkbenchProps | null> = [];
  let placement = "main-pane";
  let popupUrl = "";
  // `Window.closed` is read-only, so the mock keeps its own mutable flag and
  // crosses to `Window` only where the host actually needs one.
  const child = {
    closed: false,
    close() { child.closed = true; },
    focus() { throw new Error("native windows must not use DOM focus"); },
    addEventListener() {}, removeEventListener() {},
  };
  const childWindow = child as unknown as Window;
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
            // Serde's own two phrasings for a denied field, so a wire shape the
            // shell would refuse fails here in the words it would use.
            const strict = (value: unknown, admitted: string[]) => {
              if (!value) return;
              const unknownField = Object.keys(value as Record<string, unknown>)
                .find((key) => !admitted.includes(key));
              if (!unknownField) return;
              const expected = admitted.length === 2
                ? `\`${admitted[0]}\` or \`${admitted[1]}\``
                : `one of ${admitted.map((field) => `\`${field}\``).join(", ")}`;
              throw new Error(`unknown field \`${unknownField}\`, expected ${expected}`);
            };
            strict(serialized.screenPoint, ["screenX", "screenY"]);
            strict(serialized.tabOffset, ["x", "y", "width", "height"]);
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
    open(url: string) { popupUrl = url; operations.push("open"); return childWindow; },
    addEventListener() {}, removeEventListener() {},
    setTimeout: () => 1, clearTimeout() {}, setInterval: () => 1, clearInterval() {},
  };
  Object.defineProperty(globalThis, "window", { configurable: true, value: owner });
  const host = createEditorWindowHost({
    nativeWindows: createNativeWorkspaceWindowPlatform("main"),
    source: () => placement,
    detach() { placement = "editor-pane"; operations.push("detach"); return true; },
    restore() { placement = "main-pane"; operations.push("restore"); },
    closeTabs() { operations.push("closeTabs"); },
    moveTab() { operations.push("move"); },
    focus() {},
    reportError() { operations.push("error"); },
  }, owner as unknown as Window);
  const stop = host.start();
  try {
    host.prepare();
    await settle();
    const bridge = owner.__prisenaEditorWindows!;
    bridge.connect("editor-1", childWindow, (snapshot) => received.push(snapshot), { nativeLabel: "prisena-editor-1" });
    if (atPointer) await host.moveAtPointer("retained-tab", grab);
    else await host.open("retained-tab");
    // The window is ordered front as soon as its Tab is detached, before the
    // owner publishes anything into it and before the child renders (ADR-0125).
    expect(wire.filter(({ command }) => command === "present_editor_window")).toHaveLength(1);
    const snapshot = { panes: [{ tabs: [{ tabId: "retained-tab" }] }] } as unknown as WorkbenchProps;
    host.publish(() => snapshot);
    bridge.didRender("editor-1", childWindow, snapshot);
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

test("a released Tab's grab offset and size reach presentation as one strict argument", async () => {
  // The lease carries more than the four numbers the shell admits; sending the
  // whole gesture would fail the same way the whole pointer once did.
  const wire = await tearOffThroughNativeWire(true, {
    x: 96.5, y: 13, width: 150, height: 35, tabId: "retained-tab",
  } as unknown as { x: number; y: number; width: number; height: number });
  expect(wire.filter(({ command }) => command === "present_editor_window")).toEqual([{
    command: "present_editor_window",
    args: {
      nativeLabel: "prisena-editor-1",
      screenPoint: { screenX: -1200.5, screenY: 300.25 },
      tabOffset: { x: 96.5, y: 13, width: 150, height: 35 },
    },
  }]);
});

test("the same native host keeps menu tear-off positionless and offsetless without reading drag geometry", async () => {
  const wire = await tearOffThroughNativeWire(false);
  expect(wire.filter(({ command }) => command === "get_workspace_window_geometry")).toHaveLength(0);
  // A menu has no released ghost, so neither argument is sent and the shell
  // keeps its cascade placement.
  expect(wire.filter(({ command }) => command === "present_editor_window")).toEqual([{
    command: "present_editor_window", args: { nativeLabel: "prisena-editor-1" },
  }]);
});


test("focus uses its generated nested request and preserves legacy close arguments", async () => {
  const previousWindow = Object.getOwnPropertyDescriptor(globalThis, "window");
  const calls: Array<{ command: string; args: Record<string, unknown> }> = [];
  Object.defineProperty(globalThis, "window", { configurable: true, value: {
    __TAURI_INTERNALS__: { async invoke(command: string, args: Record<string, unknown>) {
      calls.push({ command, args: JSON.parse(JSON.stringify(args)) as Record<string, unknown> });
      return true;
    } },
  } });
  try {
    const platform = createNativeWorkspaceWindowPlatform("main");
    expect(await platform.focus("child", "navfocus-test")).toBe(true);
    expect(await platform.focus("main")).toBe(true);
    await platform.close("child");
    expect(calls).toEqual([
      { command: "focus_workspace_window", args: { request: { nativeLabel: "child", focusRequestId: "navfocus-test" } } },
      { command: "focus_workspace_window", args: { request: { nativeLabel: "main", focusRequestId: null } } },
      { command: "close_editor_window", args: { nativeLabel: "child" } },
    ]);
  } finally {
    if (previousWindow) Object.defineProperty(globalThis, "window", previousWindow);
    else Reflect.deleteProperty(globalThis, "window");
  }
});
