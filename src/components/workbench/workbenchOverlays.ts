/**
 * A Window's open dialogs, menus and popovers, as the Workbench's keyboard
 * shortcuts read them: Back/Forward and the Query keys yield to one (#658 Q5).
 *
 * The existing Radix Popover seam emits role=dialog, Dropdown/Context Menu
 * emits role=menu, and a confirmation is a modal `<dialog>`. The SQL
 * editor's completion list is a popover too: CodeMirror draws it as a
 * listbox in its `.cm-tooltip-autocomplete` while it is open and removes it
 * when it closes, and answers Escape for it at the editor's focused content.
 * A listbox that is part of a page (a Profile strip, the Command Center's
 * results inside its dialog) is not a popover of its own. Settings explicitly
 * declares aria-modal=false and is not a modal block. Closed and hidden
 * surfaces do not count.
 */
const OVERLAY_SELECTOR = [
  '[role="dialog"]:not([aria-modal="false"])',
  '[role="alertdialog"]',
  '[role="menu"]',
  "dialog[open]",
  '.cm-tooltip-autocomplete [role="listbox"]',
].join(", ");

function openOverlays(owner: Document): Element[] {
  return [...owner.querySelectorAll(OVERLAY_SELECTOR)].filter((surface) => (
    !surface.closest('[hidden], [aria-hidden="true"], [data-state="closed"]')
    // A closed `<dialog>` keeps its role; only an open one is in the way.
    && !(surface.tagName === "DIALOG" && !(surface as HTMLDialogElement).open)
    && surface.getClientRects().length > 0
  ));
}

export function workbenchOverlayOpen(owner: Document): boolean {
  return openOverlays(owner).length > 0;
}

/**
 * Close the topmost open dialog, menu or popover as Escape would, for ⌘.,
 * which is Escape in a macOS dialog (#658 Q2). A modal `<dialog>` is above
 * everything else and takes its cancel, as a real Escape gives it: the
 * browser closes one only for a trusted key, so the cancel is dispatched and,
 * unless the dialog keeps itself open, followed by its close. Any other
 * surface receives an Escape keydown at the focused element, which the Radix
 * layers and the quick inputs already answer as they answer the key.
 */
export function dismissWorkbenchOverlay(owner: Document): boolean {
  const overlays = openOverlays(owner);
  if (overlays.length === 0) return false;
  const view = owner.defaultView;
  const modal = [...overlays].reverse().find((surface) => surface.tagName === "DIALOG");
  if (modal) {
    const dialog = modal as HTMLDialogElement;
    const cancel = new (view?.Event ?? Event)("cancel", { cancelable: true });
    if (dialog.dispatchEvent(cancel)) dialog.close();
    return true;
  }
  const target = owner.activeElement ?? owner.body;
  target?.dispatchEvent(new (view?.KeyboardEvent ?? KeyboardEvent)("keydown", {
    key: "Escape", code: "Escape", bubbles: true, cancelable: true,
  }));
  return true;
}
