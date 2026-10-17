/**
 * The context menu's vocabulary, independent of what draws it.
 *
 * Upstream describes a menu as a list of `IAction`s with `Separator` and
 * `SubmenuAction` among them (`src/vs/base/common/actions.ts`); this is that
 * triple reduced to what a menu has to know. A surface builds one of these
 * lists from its own state and the host renders it, so the Tab strip never
 * learns which widget draws the menu and the widget never learns what a Tab is.
 */
export interface ContextMenuAction {
  readonly kind: "action";
  readonly id: string;
  readonly label: string;
  /**
   * A surface's explanation of what the action leaves in place. The item
   * shows it as hover text and gives it as its accessible description, so a
   * screen reader reaches it on a disabled item as well.
   */
  readonly description?: string;
  /** Drawn but inert when false, as upstream's disabled action item. */
  readonly enabled?: boolean;
  /**
   * Present only on a toggle. Upstream announces such an item as a
   * `menuitemcheckbox` and draws the check mark while it is on.
   */
  readonly checked?: boolean;
  run(): void;
}

export interface ContextMenuSubmenu {
  readonly kind: "submenu";
  readonly id: string;
  readonly label: string;
  readonly enabled?: boolean;
  readonly entries: readonly ContextMenuEntry[];
}

export interface ContextMenuSeparator {
  readonly kind: "separator";
}

export type ContextMenuEntry =
  | ContextMenuAction
  | ContextMenuSubmenu
  | ContextMenuSeparator;

export const CONTEXT_MENU_SEPARATOR: ContextMenuSeparator = { kind: "separator" };

/** A viewport rectangle the menu opens below, left edges aligned. */
export interface ContextMenuAnchor {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
}

export interface ContextMenuRequest {
  readonly anchor: ContextMenuAnchor;
  readonly entries: readonly ContextMenuEntry[];
  /** Names the menu for assistive technology; the menu itself draws no title. */
  readonly label: string;
  /**
   * Where focus goes when the menu closes — upstream's `focusToReturn`. Asked
   * at close time, because the item that ran may have removed the element
   * that opened the menu and the surface knows what took its place.
   */
  readonly returnFocusTo?: () => Element | null | undefined;
  /** Highlight the first item on open, for a menu the keyboard asked for. */
  readonly selectFirst?: boolean;
}

/**
 * Upstream `Separator.join`: the groups in order with one separator between
 * each pair, empty groups skipped, so a group whose every item is absent in
 * this context leaves no doubled or dangling rule behind.
 */
export function joinContextMenuGroups(
  ...groups: ReadonlyArray<readonly ContextMenuEntry[]>
): ContextMenuEntry[] {
  let joined: ContextMenuEntry[] = [];
  for (const group of groups) {
    if (group.length === 0) continue;
    joined = joined.length === 0
      ? [...group]
      : [...joined, CONTEXT_MENU_SEPARATOR, ...group];
  }
  return joined;
}

/** Whether there is anything to run; upstream never renders an empty menu. */
export function contextMenuHasActions(entries: readonly ContextMenuEntry[]): boolean {
  return entries.some((entry) => entry.kind === "action"
    || (entry.kind === "submenu" && contextMenuHasActions(entry.entries)));
}

/**
 * The pointer as a 2px block rather than a point — upstream `contextview.ts`
 * does the same, so the menu opens beside the cursor instead of exactly under
 * it, where its first item would be armed the moment it appeared.
 */
export function pointerContextMenuAnchor(event: {
  readonly clientX: number;
  readonly clientY: number;
}): ContextMenuAnchor {
  return { x: event.clientX, y: event.clientY, width: 2, height: 2 };
}

/** The element's own box, for a menu the keyboard asked for on that element. */
export function elementContextMenuAnchor(element: Element): ContextMenuAnchor {
  const rect = element.getBoundingClientRect();
  return { x: rect.left, y: rect.top, width: rect.width, height: rect.height };
}

/** Upstream `listWidget.ts`: the Context Menu key, or Shift+F10. */
export function isContextMenuKey(event: {
  readonly key: string;
  readonly shiftKey: boolean;
}): boolean {
  return event.key === "ContextMenu" || (event.shiftKey && event.key === "F10");
}

/**
 * Whether a right-click keeps the WebView's own menu. Upstream stops every
 * `contextmenu` in the workbench and gives text inputs a menu of its own;
 * Prisena has no such menu yet, so an editable field keeps the WebView's,
 * with its Paste and spelling entries, rather than losing its menu entirely.
 */
export function keepsNativeContextMenu(target: EventTarget | null): boolean {
  if (typeof Element === "undefined" || !(target instanceof Element)) return false;
  return target.closest(NATIVE_CONTEXT_MENU_TARGETS) !== null;
}

const NATIVE_CONTEXT_MENU_TARGETS = [
  'input:not([type="checkbox"]):not([type="radio"]):not([type="range"])',
  "textarea",
  '[contenteditable]:not([contenteditable="false"])',
].join(", ");
