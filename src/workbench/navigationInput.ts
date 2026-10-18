/** Browser-input rules, independent of DOM, React and Workspace ownership. */
export type NavigationDirection = "back" | "forward";
export type NavigationInputSource = "keyboard" | "pointer";

type NavigationKey = Pick<KeyboardEvent,
  "key" | "code" | "ctrlKey" | "shiftKey" | "altKey" | "metaKey"
  | "isComposing" | "keyCode" | "defaultPrevented"
>;

export type NavigationInput =
  | { source: "keyboard"; event: NavigationKey }
  | {
    source: "pointer";
    event: Pick<MouseEvent, "button" | "defaultPrevented">;
    phase: "mousedown" | "mouseup" | "auxclick";
  };

export interface NavigationInputState {
  backAvailable: boolean;
  forwardAvailable: boolean;
  overlayOpen: boolean;
  composing: boolean;
}

export interface NavigationInputDecision {
  preventDefault: boolean;
  navigate: NavigationDirection | null;
}

/** macOS Control-minus, including the shifted underscore key value. */
export function navigationKeyboardDirection(event: NavigationKey): NavigationDirection | null {
  if (!event.ctrlKey || event.altKey || event.metaKey) return null;
  if (event.code !== "Minus" && event.key !== "-" && !(event.shiftKey && event.key === "_")) return null;
  return event.shiftKey ? "forward" : "back";
}

export function navigationPointerDirection(button: number): NavigationDirection | null {
  return button === 3 ? "back" : button === 4 ? "forward" : null;
}

/**
 * Why a Workbench keyboard shortcut gives a key away, or `null` when it may
 * take it. The IME's composition comes first, then a component that already
 * handled the key, then an open dialog, menu or popover. Back/Forward and the
 * Query keys (#658 Q5) share this one rule.
 */
export type KeyboardShortcutYield = "composing" | "handled" | "overlay";

/**
 * What an open overlay is (#658 Q5): a dialog, menu or popover (`surface`),
 * or the SQL editor's open completion list. Back/Forward yield to a surface
 * only, as #658 kept them unchanged; the Query keys yield to both.
 */
export type ShortcutOverlay = "surface" | "completionList";

export function keyboardShortcutYield(
  event: Pick<KeyboardEvent, "isComposing" | "keyCode" | "defaultPrevented">,
  state: Pick<NavigationInputState, "overlayOpen" | "composing">,
): KeyboardShortcutYield | null {
  if (state.composing || event.isComposing || event.keyCode === 229) return "composing";
  if (event.defaultPrevented) return "handled";
  if (state.overlayOpen) return "overlay";
  return null;
}

/**
 * A side button must never invoke the WebView's browser history, including at
 * either end of Workspace history. Dispatch only on press, but suppress every
 * phase browsers use for their default. Keyboard input yields to the IME,
 * overlays, and a component that has already handled it.
 */
export function decideNavigationInput(
  input: NavigationInput,
  state: NavigationInputState,
): NavigationInputDecision {
  const direction = input.source === "keyboard"
    ? navigationKeyboardDirection(input.event)
    : navigationPointerDirection(input.event.button);
  if (direction === null) return { preventDefault: false, navigate: null };

  const blocked = input.source === "keyboard"
    ? keyboardShortcutYield(input.event, state) !== null
    : input.event.defaultPrevented || state.overlayOpen || state.composing;
  const available = direction === "back" ? state.backAvailable : state.forwardAvailable;
  if (input.source === "pointer") {
    return {
      preventDefault: true,
      navigate: input.phase === "mousedown" && !blocked && available ? direction : null,
    };
  }
  return {
    preventDefault: !blocked,
    navigate: !blocked && available ? direction : null,
  };
}
