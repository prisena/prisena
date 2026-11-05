import type { MessageKey } from "../../i18n";
import type { WorkspaceRootBinding } from "../../types";
import { joinContextMenuGroups, type ContextMenuEntry } from "../overlays/contextMenuModel";
import type { StorageBrowserFileAction } from "./storageBrowserRows";

type Translate = (key: MessageKey, params?: Record<string, string | number>) => string;

/** Copy and direct Browser Open share one guarded intention in every entry point. */
export function storageBrowserEntryContextMenuEntries({ action, unavailable, description, onOpen, t }: {
  action: StorageBrowserFileAction | null;
  unavailable: boolean;
  description: string;
  onOpen(): void;
  t: Translate;
}): ContextMenuEntry[] {
  if (!action) return [];
  return [{ kind: "action", id: "storageBrowser.open", label: t(action.kind === "copy" ? "storageBrowser.copy.open" : "contextMenu.open"),
    enabled: !unavailable && !action.disabled, description,
    run: () => { if (!unavailable && !action.disabled) onOpen(); },
  }];
}

/** The Root header, empty listing space and no-folder welcome share a menu. */
export function explorerRootContextMenuEntries({
  root, rootSelectionInFlight, canCollapse, onAddRoot, onOpenConnection,
  onRefresh, onCollapseAll, onRemoveRoot, copyText, t,
}: {
  root: WorkspaceRootBinding | null;
  rootSelectionInFlight: boolean;
  canCollapse: boolean;
  onAddRoot(): void;
  onOpenConnection?: () => void;
  onRefresh(): void;
  onCollapseAll(): void;
  onRemoveRoot(): void;
  copyText(text: string): void;
  t: Translate;
}): ContextMenuEntry[] {
  const open: ContextMenuEntry[] = [
    { kind: "action", id: "explorer.openFolder", label: t("explorer.openFolder"),
      enabled: !rootSelectionInFlight, run: onAddRoot },
    ...(onOpenConnection ? [{ kind: "action" as const, id: "explorer.openConnection",
      label: t("explorer.openFromConnection"), enabled: !rootSelectionInFlight, run: onOpenConnection }] : []),
  ];
  if (!root) return open;
  return joinContextMenuGroups(open, [
    { kind: "action", id: "explorer.refreshRoot", label: t("contextMenu.refresh"),
      enabled: !root.removing, run: onRefresh },
    { kind: "action", id: "explorer.collapseAll", label: t("contextMenu.collapseAll"),
      enabled: !root.removing && canCollapse, run: onCollapseAll },
  ], [
    { kind: "action", id: "explorer.copyPath", label: t("contextMenu.copyPath"), run: () => copyText(root.displayPath) },
    { kind: "action", id: "explorer.copyName", label: t("contextMenu.copyName"), run: () => copyText(root.displayName) },
  ], [
    { kind: "action", id: "explorer.closeFolder", label: t("contextMenu.closeFolder"),
      enabled: !root.removing, run: onRemoveRoot },
  ]);
}
