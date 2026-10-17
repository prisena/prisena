import type { MessageKey } from "../../i18n";

type Translate = (key: MessageKey, params?: Record<string, string | number>) => string;

/**
 * A control's keyboard shortcut: its `aria-keyshortcuts` value and the key as
 * its tooltip shows it. A control states it at every width, so a key stays
 * discoverable when the control has given way to its icon.
 */
export interface ControlShortcut {
  /** UI Events key values joined by `+`, e.g. `Meta+Enter`. */
  readonly ariaKeyShortcuts: string;
  /** The key as macOS draws it, e.g. `⌘↩`. */
  readonly key: string;
}

/** A tooltip that names the control's key after its label: `Cancel this Run (⌘.)`. */
export function titleWithShortcut(label: string, shortcut: ControlShortcut, t: Translate): string {
  return t("shortcut.withKey", { label, key: shortcut.key });
}
