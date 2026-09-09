import { keepsNativeContextMenu } from "./contextMenuModel";

/** Window-owned DOM listeners; kept separate from the menu's React lifetime. */
export function installContextMenuEventGuards(owner: Document): () => void {
  let secondarySelection = false;
  const suppress = (event: MouseEvent) => {
    if (!keepsNativeContextMenu(event.target)) event.preventDefault();
  };
  const onMouseDown = (event: MouseEvent) => {
    secondarySelection = (event.button === 2 || (event.button === 0 && event.ctrlKey))
      && !keepsNativeContextMenu(event.target);
    if (secondarySelection) event.preventDefault();
  };
  // WKWebView starts word selection between mousedown and contextmenu even
  // when both mouse events are cancelled. Stop that specific selection start,
  // preserving an existing selection and ordinary left-button text gestures.
  const onSelectStart = (event: Event) => {
    if (secondarySelection) event.preventDefault();
  };
  const release = () => { secondarySelection = false; };
  owner.addEventListener("mousedown", onMouseDown, true);
  owner.addEventListener("selectstart", onSelectStart, true);
  owner.addEventListener("mouseup", release, true);
  owner.defaultView?.addEventListener("blur", release);
  owner.addEventListener("contextmenu", suppress);
  return () => {
    owner.removeEventListener("mousedown", onMouseDown, true);
    owner.removeEventListener("selectstart", onSelectStart, true);
    owner.removeEventListener("mouseup", release, true);
    owner.defaultView?.removeEventListener("blur", release);
    owner.removeEventListener("contextmenu", suppress);
  };
}
