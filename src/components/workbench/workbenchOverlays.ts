import type { ShortcutOverlay } from "../../workbench/navigationInput";

/**
 * A Window's open dialogs, menus and popovers, as the Workbench's keyboard
 * shortcuts read them: Back/Forward and the Query keys yield to one (#658 Q5).
 *
 * The existing Radix Popover seam emits role=dialog, Dropdown/Context Menu
 * emits role=menu, and a confirmation is a modal `<dialog>`. Settings
 * explicitly declares aria-modal=false and is not a modal block. Closed and
 * hidden surfaces do not count.
 *
 * The SQL editor's open completion list is an overlay of its own kind:
 * CodeMirror draws it as a listbox in its `.cm-tooltip-autocomplete` while it
 * is open, removes it when it closes, and answers Escape for it at the
 * editor's content. The Query keys meet it as they meet a popover, and ⌘↩
 * closes it too; Back/Forward do not yield to it, since #658 left them
 * unchanged. It counts only where the reader can see it: with the caret
 * scrolled out of view, CodeMirror keeps the list open but parks it at
 * top -10000px. A listbox that is part of a page (a Profile strip, the
 * Command Center's results inside its dialog) is not an overlay.
 */
const SURFACE_SELECTOR = [
  '[role="dialog"]:not([aria-modal="false"])',
  '[role="alertdialog"]',
  '[role="menu"]',
  "dialog[open]",
].join(", ");
const COMPLETION_TOOLTIP = ".cm-tooltip-autocomplete";
const COMPLETION_LIST = `${COMPLETION_TOOLTIP} [role="listbox"]`;

function shown(surface: Element): boolean {
  return !surface.closest('[hidden], [aria-hidden="true"], [data-state="closed"]')
    // A closed `<dialog>` keeps its role; only an open one is in the way.
    && !(surface.tagName === "DIALOG" && !(surface as HTMLDialogElement).open)
    && surface.getClientRects().length > 0;
}

/** Some of the list's tooltip lies inside the window's viewport. */
function onScreen(list: Element): boolean {
  const tooltip = list.closest(COMPLETION_TOOLTIP) ?? list;
  const view = list.ownerDocument.defaultView;
  const box = tooltip.getBoundingClientRect();
  return box.width > 0 && box.height > 0
    && box.bottom > 0 && box.right > 0
    && box.top < (view?.innerHeight ?? 0) && box.left < (view?.innerWidth ?? 0);
}

function openSurfaces(owner: Document): Element[] {
  return [...owner.querySelectorAll(SURFACE_SELECTOR)].filter(shown);
}

function openCompletionLists(owner: Document): Element[] {
  return [...owner.querySelectorAll(COMPLETION_LIST)].filter((list) => shown(list) && onScreen(list));
}

/**
 * The overlay a Workbench key meets first, or `null` with none open: a
 * dialog, menu or popover before the SQL editor's completion list.
 */
export function workbenchOverlay(owner: Document): ShortcutOverlay | null {
  if (openSurfaces(owner).length > 0) return "surface";
  return openCompletionLists(owner).length > 0 ? "completionList" : null;
}

export function workbenchOverlayOpen(owner: Document): boolean {
  return workbenchOverlay(owner) !== null;
}

/**
 * Close the topmost open dialog, menu or popover as Escape would, for ⌘.,
 * which is Escape in a macOS dialog (#658 Q2), or the SQL editor's open
 * completion list, for ⌘. and ⌘↩. A modal `<dialog>` is above everything
 * else and takes its cancel, as a real Escape gives it: the browser closes
 * one only for a trusted key, so the cancel is dispatched and, unless the
 * dialog keeps itself open, followed by its close. Any other surface
 * receives an Escape keydown at the focused element, which the Radix layers
 * and the quick inputs already answer as they answer the key. The list's
 * Escape goes to its own editor's content, focused or not, which CodeMirror
 * answers by closing it.
 */
export function dismissWorkbenchOverlay(owner: Document): boolean {
  const surfaces = openSurfaces(owner);
  const list = surfaces.length === 0 ? openCompletionLists(owner).at(-1) ?? null : null;
  if (surfaces.length === 0 && list === null) return false;
  const view = owner.defaultView;
  const modal = [...surfaces].reverse().find((surface) => surface.tagName === "DIALOG");
  if (modal) {
    const dialog = modal as HTMLDialogElement;
    const cancel = new (view?.Event ?? Event)("cancel", { cancelable: true });
    if (dialog.dispatchEvent(cancel)) dialog.close();
    return true;
  }
  const content = list?.closest(".cm-editor")?.querySelector(".cm-content") ?? null;
  const target = content ?? owner.activeElement ?? owner.body;
  target?.dispatchEvent(new (view?.KeyboardEvent ?? KeyboardEvent)("keydown", {
    key: "Escape", code: "Escape", bubbles: true, cancelable: true,
  }));
  return true;
}
