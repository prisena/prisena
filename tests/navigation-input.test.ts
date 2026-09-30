import { expect, test } from "bun:test";
import {
  decideNavigationInput,
  navigationKeyboardDirection,
  navigationPointerDirection,
  type NavigationInput,
  type NavigationInputState,
} from "../src/workbench/navigationInput";

type Key = Extract<NavigationInput, { source: "keyboard" }>["event"];
const key = (changes: Partial<Key> = {}): Key => ({
  key: "-", code: "Minus", ctrlKey: true, shiftKey: false, altKey: false,
  metaKey: false, isComposing: false, keyCode: 189, defaultPrevented: false, ...changes,
});
const state: NavigationInputState = {
  backAvailable: true, forwardAvailable: true, overlayOpen: false, composing: false,
};

test("macOS history shortcuts require Control and reject Command/Option combinations", () => {
  expect(navigationKeyboardDirection(key())).toBe("back");
  expect(navigationKeyboardDirection(key({ shiftKey: true, key: "_" }))).toBe("forward");
  expect(navigationKeyboardDirection(key({ code: "", key: "-" }))).toBe("back");
  expect(navigationKeyboardDirection(key({ ctrlKey: false }))).toBeNull();
  expect(navigationKeyboardDirection(key({ metaKey: true }))).toBeNull();
  expect(navigationKeyboardDirection(key({ altKey: true }))).toBeNull();
  expect(navigationKeyboardDirection(key({ key: "o", code: "KeyO", metaKey: true, ctrlKey: false }))).toBeNull();
  expect(navigationKeyboardDirection(key({ key: "ArrowLeft", code: "ArrowLeft" }))).toBeNull();
});

test("keyboard history yields to IME, overlays and previously handled events", () => {
  for (const event of [key({ isComposing: true }), key({ keyCode: 229 }), key({ defaultPrevented: true })]) {
    expect(decideNavigationInput({ source: "keyboard", event }, state))
      .toEqual({ preventDefault: false, navigate: null });
  }
  for (const guard of [{ composing: true }, { overlayOpen: true }]) {
    expect(decideNavigationInput({ source: "keyboard", event: key() }, { ...state, ...guard }))
      .toEqual({ preventDefault: false, navigate: null });
  }
});

test("unavailable history targets are consumed without dispatch", () => {
  const unavailable = { ...state, backAvailable: false, forwardAvailable: false };
  expect(decideNavigationInput({ source: "keyboard", event: key() }, unavailable))
    .toEqual({ preventDefault: true, navigate: null });
  expect(decideNavigationInput({ source: "keyboard", event: key({ shiftKey: true }) }, unavailable))
    .toEqual({ preventDefault: true, navigate: null });
});

test("only DOM side buttons map to history and each press dispatches once", () => {
  expect([0, 1, 2, 5].map(navigationPointerDirection)).toEqual([null, null, null, null]);
  expect(navigationPointerDirection(3)).toBe("back");
  expect(navigationPointerDirection(4)).toBe("forward");
  for (const phase of ["mousedown", "mouseup", "auxclick"] as const) {
    expect(decideNavigationInput({
      source: "pointer", event: { button: 3, defaultPrevented: false }, phase,
    }, state)).toEqual({ preventDefault: true, navigate: phase === "mousedown" ? "back" : null });
  }
});

test("side buttons never fall through to browser history when navigation is blocked", () => {
  for (const guard of [
    { backAvailable: false }, { forwardAvailable: false }, { overlayOpen: true }, { composing: true },
  ]) {
    const button = "forwardAvailable" in guard ? 4 : 3;
    expect(decideNavigationInput({
      source: "pointer", event: { button, defaultPrevented: false }, phase: "mousedown",
    }, { ...state, ...guard })).toEqual({ preventDefault: true, navigate: null });
  }
  expect(decideNavigationInput({
    source: "pointer", event: { button: 3, defaultPrevented: true }, phase: "mousedown",
  }, state)).toEqual({ preventDefault: true, navigate: null });
});
