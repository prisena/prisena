import { expect, test } from "bun:test";
import { installContextMenuEventGuards } from "../src/components/overlays/contextMenuEvents";

function harness() {
  const owner = new EventTarget();
  const view = new EventTarget();
  Object.defineProperty(owner, "defaultView", { value: view });
  const dispose = installContextMenuEventGuards(owner as unknown as Document);
  const send = (type: string, button = 0, ctrlKey = false) => {
    const event = new Event(type, { cancelable: true });
    Object.assign(event, { button, ctrlKey });
    owner.dispatchEvent(event);
    return event;
  };
  return { send, dispose, view };
}

test("WebKit secondary press cannot select a word before contextmenu arrives", () => {
  const { send, dispose } = harness();
  try {
    expect(send("mousedown", 2).defaultPrevented).toBe(true);
    // WKWebView starts selection even after mousedown's default was stopped.
    expect(send("selectstart").defaultPrevented).toBe(true);
    expect(send("contextmenu", 2).defaultPrevented).toBe(true);
    send("mouseup", 2);
    expect(send("selectstart").defaultPrevented).toBe(false);
  } finally { dispose(); }
});

test("Control-click has the same selection guard, ordinary clicks and drags retain selection", () => {
  const { send, dispose, view } = harness();
  try {
    expect(send("mousedown", 0, true).defaultPrevented).toBe(true);
    expect(send("selectstart").defaultPrevented).toBe(true);
    view.dispatchEvent(new Event("blur"));
    expect(send("selectstart").defaultPrevented).toBe(false);
    expect(send("mousedown").defaultPrevented).toBe(false);
    expect(send("selectstart").defaultPrevented).toBe(false);
    send("mousedown", 2);
  } finally { dispose(); }
  expect(send("selectstart").defaultPrevented).toBe(false);
  expect(send("contextmenu", 2).defaultPrevented).toBe(false);
});
