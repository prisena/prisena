import type { MessageKey } from "../../i18n";
import type { WorkspaceEntryBinding, WorkspaceRootBinding } from "../../types";
import { joinContextMenuGroups, type ContextMenuEntry } from "../overlays/contextMenuModel";
import { BUILD_QUERY } from "../../buildSelection";
import { openableFormatManifests } from "../../formats/frontend/targetPresentation";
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

/** Display/copy text only. Open and discovery always use opaque references. */
export function entryFullPath(rootDisplayPath: string, entry: WorkspaceEntryBinding): string {
  if (!entry.relativeDisplayPath) return rootDisplayPath;
  return `${rootDisplayPath.replace(/\/$/, "")}/${entry.relativeDisplayPath}`;
}

/**
 * The same admission rule for a row's primary action and its context menu:
 * a recognized entry opens when a selected plugin presents its format and its
 * structural kind is the one that plugin's manifest picks.
 */
export function explorerEntryIsTarget(entry: WorkspaceEntryBinding): boolean {
  if (entry.recognition.status !== "candidate") return false;
  const format = entry.recognition.targetKind;
  return openableFormatManifests().some((manifest) => (
    manifest.formatId === format && manifest.targetShape === entry.structuralKind
  ));
}

export function explorerEntryContextMenuEntries({
  entry, rootDisplayPath, unavailable, queryBusy = false, expanded, onActivate, onToggle, onRefresh, copyText, t,
}: {
  entry: WorkspaceEntryBinding;
  rootDisplayPath: string;
  unavailable: boolean;
  queryBusy?: boolean;
  expanded: boolean;
  onActivate(entryId: string, mode: "focusOrOpen" | "fresh", openToSide?: boolean, query?: "selectAll"): void;
  onToggle(): void;
  onRefresh(): void;
  copyText(text: string): void;
  t: Translate;
}): ContextMenuEntry[] {
  const open: ContextMenuEntry[] = explorerEntryIsTarget(entry) ? [
    { kind: "action", id: "explorer.open", label: t("contextMenu.open"), enabled: !unavailable,
      run: () => onActivate(entry.entryId, "focusOrOpen") },
    { kind: "action", id: "explorer.openFresh", label: t("contextMenu.openFresh"), enabled: !unavailable,
      run: () => onActivate(entry.entryId, "fresh") },
    { kind: "action", id: "explorer.openToSide", label: t("contextMenu.openToSide"), enabled: !unavailable,
      run: () => onActivate(entry.entryId, "fresh", true) },
  ] : [];
  const query: ContextMenuEntry[] = BUILD_QUERY && explorerEntryIsTarget(entry) ? [
    { kind: "action", id: "explorer.queryAll", enabled: !unavailable && !queryBusy,
      label: t("contextMenu.queryCurrentFile"),
      run: () => onActivate(entry.entryId, "focusOrOpen", false, "selectAll") },
  ] : [];
  const directory: ContextMenuEntry[] = entry.structuralKind === "directory" ? [
    { kind: "action", id: "explorer.toggleDirectory", label: t(expanded ? "contextMenu.collapse" : "contextMenu.expand"),
      enabled: !unavailable, run: onToggle },
    { kind: "action", id: "explorer.refreshDirectory", label: t("contextMenu.refresh"),
      enabled: !unavailable && entry.children?.status !== "loading", run: onRefresh },
  ] : [];
  return joinContextMenuGroups(open, query, directory, [
    { kind: "action", id: "explorer.copyPath", label: t("contextMenu.copyPath"),
      run: () => copyText(entryFullPath(rootDisplayPath, entry)) },
    { kind: "action", id: "explorer.copyRelativePath", label: t("contextMenu.copyRelativePath"),
      run: () => copyText(entry.relativeDisplayPath) },
    { kind: "action", id: "explorer.copyName", label: t("contextMenu.copyName"),
      run: () => copyText(entry.name) },
  ]);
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
      enabled: !root.removing && root.entries.status !== "loading", run: onRefresh },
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
