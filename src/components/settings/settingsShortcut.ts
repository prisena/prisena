/**
 * The settings shortcut, kept separate so its exact modifier contract can be
 * asserted without rendering the Workbench. `⌘,` matches the macOS convention
 * the shell already follows.
 */
export function isSettingsShortcut(
  event: Pick<
    globalThis.KeyboardEvent,
    "altKey" | "ctrlKey" | "key" | "metaKey" | "shiftKey"
  >,
): boolean {
  return event.metaKey
    && !event.ctrlKey
    && !event.shiftKey
    && !event.altKey
    && event.key === ",";
}
