import type { MessageKey } from "../../i18n";
import { QUERY_COMMAND_KEYS, type KeyedQueryCommand } from "../../workbench/queryCommands";
import type { ControlShortcut } from "../primitives/controlShortcut";

type Translate = (key: MessageKey, params?: Record<string, string | number>) => string;

const KEY_GLYPHS: Record<KeyedQueryCommand, MessageKey> = {
  run: "shortcut.run",
  cancelRun: "shortcut.cancelRun",
  results: "shortcut.results",
  plan: "shortcut.plan",
  profile: "shortcut.profile",
};

/**
 * The key a Query control carries (#658 Q5): Run and Cancel on the editor
 * page and the Run page, and the Run page's evidence-view controls (⌘1–⌘3).
 */
export function queryControlShortcut(command: KeyedQueryCommand, t: Translate): ControlShortcut {
  return { ariaKeyShortcuts: QUERY_COMMAND_KEYS[command], key: t(KEY_GLYPHS[command]) };
}
