import { afterEach, expect, test } from "bun:test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  AppChrome,
  startChromeWindowDrag,
} from "../src/components/workbench/AppChrome";
import { I18nProvider } from "../src/i18n";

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

test("a press on the row drags the window the row is drawn in, by name", () => {
  const invocations = shell("prisena-editor-3");
  const { event, prevented } = press();

  startChromeWindowDrag(event);

  expect(invocations).toEqual([
    { command: "plugin:window|start_dragging", args: { label: "prisena-editor-3" } },
  ]);
  expect(prevented).toEqual(["prevented"]);
});

test("the Workspace owner names itself the same way", () => {
  const invocations = shell("main");
  startChromeWindowDrag(press().event);
  expect(invocations).toEqual([
    { command: "plugin:window|start_dragging", args: { label: "main" } },
  ]);
});

test("a press inside the centre or the actions column moves nothing", () => {
  const invocations = shell("prisena-editor-3");
  const centre = press({ inside: "centre" });
  const actions = press({ inside: "actions" });

  startChromeWindowDrag(centre.event);
  startChromeWindowDrag(actions.event);

  expect(invocations).toEqual([]);
  expect(centre.prevented).toEqual([]);
  expect(actions.prevented).toEqual([]);
});

test("a secondary button and a double click move nothing", () => {
  const invocations = shell("prisena-editor-3");
  // Double-click-to-zoom is not reimplemented: `internal_toggle_maximize` is
  // granted by no Prisena capability, so it has never been permitted.
  const secondary = press({ button: 2 });
  const second = press({ detail: 2 });

  startChromeWindowDrag(secondary.event);
  startChromeWindowDrag(second.event);

  expect(invocations).toEqual([]);
  expect(secondary.prevented).toEqual([]);
  expect(second.prevented).toEqual([]);
});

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

test("the row renders no drag region for the injected script to find", () => {
  const markup = renderToStaticMarkup(createElement(
    I18nProvider,
    null,
    createElement(AppChrome, {
      center: createElement("div", { className: "command-center" }),
      actions: createElement("button", { type: "button" }, "Layout"),
    }),
  ));

  expect(markup).not.toContain("data-tauri-drag-region");
  expect(markup).toContain("app-chrome__native-controls");
});
