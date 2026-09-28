import { afterEach, expect, test } from "bun:test";
import { startChromeWindowDrag } from "../src/components/workbench/AppChrome";

/**
 * ADR-0127. The fused row moved the wrong window: an Editor Window's `invoke`
 * arrives as its opener, because WebKit keeps the inherited `ipc`
 * URL-scheme handler, so `plugin:window|start_dragging` from the drag region
 * resolved to the Workspace owner. The row now handles the press itself and
 * names the window it is drawn in.
 */

interface Invocation { command: string; args: Record<string, unknown> }

const previousWindow = Object.getOwnPropertyDescriptor(globalThis, "window");

/** A document with a shell whose label is `label`, or with no shell at all. */
function shell(label: string | null, denied = false) {
  const invocations: Invocation[] = [];
  const document = label === null ? {} : {
    __TAURI_INTERNALS__: {
      metadata: { currentWindow: { label } },
      invoke(command: string, args: Record<string, unknown> = {}) {
        invocations.push({ command, args });
        return denied
          ? Promise.reject(new Error("window.start_dragging not allowed"))
          : Promise.resolve(undefined);
      },
    },
  };
  Object.defineProperty(globalThis, "window", {
    value: document, configurable: true, writable: true,
  });
  return invocations;
}

/**
 * The press the handler reads. `target === currentTarget` is the row itself:
 * the leading column is `pointer-events: none`, so a press over the identity
 * still targets the row, and the centre and actions columns are their own
 * subtrees, so a press in either targets something else.
 */
function press(overrides: {
  button?: number;
  detail?: number;
  inside?: "centre" | "actions";
} = {}) {
  const row = { column: "row" };
  const prevented: string[] = [];
  return {
    prevented,
    event: {
      button: overrides.button ?? 0,
      detail: overrides.detail ?? 1,
      target: overrides.inside ? { column: overrides.inside } : row,
      currentTarget: row,
      preventDefault: () => { prevented.push("prevented"); },
    },
  };
}

afterEach(() => {
  if (previousWindow) Object.defineProperty(globalThis, "window", previousWindow);
  else Reflect.deleteProperty(globalThis, "window");
});

for (const [title, label] of [
  ["a press on the row drags the window the row is drawn in, by name", "prisena-editor-3"],
  ["the Workspace owner names itself the same way", "main"],
] as const) {
  test(title, () => {
    const invocations = shell(label);
    const { event, prevented } = press();

    startChromeWindowDrag(event);

    expect(invocations).toEqual([
      { command: "plugin:window|start_dragging", args: { label } },
    ]);
    expect(prevented).toEqual(["prevented"]);
  });
}

for (const [title, first, second] of [
  ["a press inside the centre or the actions column moves nothing", { inside: "centre" }, { inside: "actions" }],
  // Double-click-to-zoom is not reimplemented: `internal_toggle_maximize` is
  // granted by no Prisena capability, so it has never been permitted.
  ["a secondary button and a double click move nothing", { button: 2 }, { detail: 2 }],
] as const) {
  test(title, () => {
    const invocations = shell("prisena-editor-3");
    const presses = [press(first), press(second)];

    for (const { event } of presses) startChromeWindowDrag(event);

    expect(invocations).toEqual([]);
    for (const { prevented } of presses) expect(prevented).toEqual([]);
  });
}

test("where there is no shell the press is left entirely alone", () => {
  const invocations = shell(null);
  const { event, prevented } = press();

  startChromeWindowDrag(event);

  expect(invocations).toEqual([]);
  expect(prevented).toEqual([]);
});

test("a denied drag settles in the handler rather than throwing into React", async () => {
  const invocations = shell("prisena-editor-3", true);

  expect(startChromeWindowDrag(press().event)).toBeUndefined();
  for (let turn = 0; turn < 4; turn++) await Promise.resolve();

  expect(invocations).toHaveLength(1);
});
