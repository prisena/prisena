/**
 * Upstream's clipboard service, reduced to the one write the Shell makes.
 *
 * The WebView exposes the asynchronous Clipboard API inside a user gesture,
 * which is the only place a menu item runs from. A WebView without it — the
 * static renderer, an old engine — copies nothing rather than throwing out of
 * the menu that asked.
 */
export function copyTextToClipboard(text: string): void {
  if (typeof navigator === "undefined" || !navigator.clipboard) return;
  void navigator.clipboard.writeText(text).catch(() => undefined);
}
