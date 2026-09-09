import { expect, test } from "bun:test";
import { createEditorWindowHost, type EditorWindowHost } from "../src/editorWindows";

function fixture(blocked = false) {
  const calls: string[] = [];
  const timers = new Map<number, () => void>();
  let nextTimer = 0;
  const child = {
    closed: false,
    close() { this.closed = true; calls.push("close"); },
    focus() {},
  };
  const owner = {
    __prisenaEditorWindows: undefined as EditorWindowHost | undefined,
    location: { href: "http://localhost:1420/" }, screenX: 0, screenY: 0,
    open: () => blocked ? null : child,
    setTimeout(callback: () => void) { timers.set(++nextTimer, callback); return nextTimer; },
    clearTimeout(id: number) { timers.delete(id); },
    setInterval: () => 0, clearInterval() {},
    addEventListener() {}, removeEventListener() {},
  };
  const host = createEditorWindowHost({
    detach(tab, id) { calls.push(`detach:${tab}:${id}`); return true; },
    restore(id) { calls.push(`restore:${id}`); },
    reportError() { calls.push("error"); },
  }, owner as unknown as Window);
  const stop = host.start();
  return { host, bridge: owner.__prisenaEditorWindows!, child: child as unknown as Window, calls, timers, stop };
}

test("blocked and unresponsive windows leave the source Tab in place", () => {
  const blocked = fixture(true);
  blocked.host.open("tab");
  expect(blocked.calls).toEqual(["error"]);
  blocked.stop();
  const timeout = fixture();
  timeout.host.open("tab");
  expect(timeout.calls).toEqual([]);
  for (const expire of [...timeout.timers.values()]) expire();
  expect(timeout.calls).toEqual(["close", "error"]);
  timeout.stop();
});

test("only the exact opened child may accept a Tab, and reconnecting never moves it twice", () => {
  const f = fixture();
  f.host.open("tab");
  expect(() => f.bridge.connect("editor-1", {} as Window, () => {})).toThrow();
  expect(f.calls).toEqual([]);
  f.bridge.connect("editor-1", f.child, () => {})();
  f.bridge.connect("editor-1", f.child, () => {});
  expect(f.calls).toEqual(["detach:tab:editor-1"]);
  f.bridge.returnToMain("editor-1", f.child);
  f.bridge.returnToMain("editor-1", f.child);
  expect(f.calls).toEqual(["detach:tab:editor-1", "restore:editor-1", "close"]);
  f.stop();
});

test("disposing the owner returns retained Tabs and closes every connected child", () => {
  const f = fixture();
  f.host.open("tab");
  f.bridge.connect("editor-1", f.child, () => {});
  f.stop();
  expect(f.child.closed).toBe(true);
  expect(f.calls.filter((call) => call === "restore:editor-1")).toHaveLength(1);
});
