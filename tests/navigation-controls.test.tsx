import { expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  NavigationControls,
  installNavigationControlsInput,
} from "../src/components/workbench/NavigationControls";
import type { NavigationDirection, NavigationInputSource } from "../src/workbench/navigationInput";
import { I18nProvider } from "../src/i18n";

function harness() {
  const view = new EventTarget();
  const calls: Array<[NavigationDirection, NavigationInputSource]> = [];
  let overlay = false;
  let hiddenOverlay = false;
  let backAvailable = true;
  const owner = {
    defaultView: view,
    querySelectorAll: () => overlay ? [{
      closest: () => hiddenOverlay ? {} : null,
      getClientRects: () => [1],
    }] : [],
  } as unknown as Document;
  const dispose = installNavigationControlsInput(
    owner, () => ({ backAvailable, forwardAvailable: true }),
    (...args) => { calls.push(args); },
  );
  const send = (type: string, fields: object = {}, prevented = false) => {
    const event = new Event(type, { cancelable: true });
    Object.assign(event, fields);
    if (prevented) event.preventDefault();
    view.dispatchEvent(event);
    return event;
  };
  const key = (fields: object = {}, prevented = false) => send("keydown", {
    key: "-", code: "Minus", ctrlKey: true, shiftKey: false, altKey: false,
    metaKey: false, isComposing: false, keyCode: 189, ...fields,
  }, prevented);
  return {
    calls, dispose, send, key,
    overlay(value: boolean, hidden = false) { overlay = value; hiddenOverlay = hidden; },
    available(value: boolean) { backAvailable = value; },
  };
}

test("controls name their targets and shortcuts, disabling only unavailable directions", () => {
  const markup = renderToStaticMarkup(
    <I18nProvider><NavigationControls backLabel="rides.parquet · Schema" forwardLabel={null} onNavigate={() => undefined} /></I18nProvider>,
  );
  expect(markup).toContain('aria-label="Back to rides.parquet · Schema (Control+-)"');
  expect(markup).toContain('aria-keyshortcuts="Control+-"');
  expect(markup).toContain('aria-keyshortcuts="Control+Shift+-"');
  expect(markup).toContain('codicon-arrow-left');
  expect(markup).toContain('codicon-arrow-right');
  expect(markup.match(/disabled=""/g)).toHaveLength(1);
});

test("Window listeners read current targets and uninstall completely", () => {
  const h = harness();
  expect(h.key().defaultPrevented).toBe(true);
  expect(h.calls).toEqual([["back", "keyboard"]]);
  h.available(false);
  expect(h.key().defaultPrevented).toBe(true);
  expect(h.calls).toHaveLength(1);
  h.dispose();
  expect(h.key().defaultPrevented).toBe(false);
  expect(h.send("mousedown", { button: 3 }).defaultPrevented).toBe(false);
  expect(h.calls).toHaveLength(1);
});

test("composition, visible overlays and handled keys win; ordinary native-menu keys remain untouched", () => {
  const h = harness();
  try {
    h.send("compositionstart");
    expect(h.key().defaultPrevented).toBe(false);
    h.send("compositionend");
    h.overlay(true);
    expect(h.key().defaultPrevented).toBe(false);
    h.overlay(true, true);
    expect(h.key().defaultPrevented).toBe(true);
    h.overlay(false);
    h.key({}, true);
    expect(h.calls).toEqual([["back", "keyboard"]]);
    expect(h.key({ key: "o", code: "KeyO", metaKey: true, ctrlKey: false }).defaultPrevented).toBe(false);
    h.send("compositionstart");
    h.send("blur");
    h.key({ shiftKey: true, key: "_" });
    expect(h.calls.at(-1)).toEqual(["forward", "keyboard"]);
  } finally { h.dispose(); }
});

test("the side-button lifecycle dispatches once and cannot escape into browser history", () => {
  const h = harness();
  try {
    for (const type of ["mousedown", "mouseup", "auxclick"]) {
      expect(h.send(type, { button: 4 }).defaultPrevented).toBe(true);
    }
    expect(h.calls).toEqual([["forward", "pointer"]]);
    h.overlay(true);
    for (const type of ["mousedown", "mouseup", "auxclick"]) {
      expect(h.send(type, { button: 3 }).defaultPrevented).toBe(true);
    }
    expect(h.calls).toHaveLength(1);
    expect(h.send("mousedown", { button: 0 }).defaultPrevented).toBe(false);
  } finally { h.dispose(); }
});

test("a side press that dismisses a popover cannot navigate behind it", () => {
  const h = harness();
  try {
    h.overlay(true);
    h.send("pointerdown", { button: 3 });
    h.overlay(false);
    expect(h.send("mousedown", { button: 3 }).defaultPrevented).toBe(true);
    expect(h.send("mouseup", { button: 3 }).defaultPrevented).toBe(true);
    expect(h.calls).toHaveLength(0);
    h.send("pointerdown", { button: 3 });
    h.send("mousedown", { button: 3 });
    expect(h.calls).toEqual([["back", "pointer"]]);
  } finally { h.dispose(); }
});
