import type { WorkspaceEntryBinding, WorkspaceRootBinding } from "../../types";
import { entryFullPath } from "./explorerContextMenu";

/**
 * A listed Entry's identity across re-listings, which mint fresh Entry ids:
 * the chain of display paths that reached it, so a listing that repeats a
 * display path cannot make two rows share one disclosure state.
 */
export function explorerDisclosureKey(parentKey: string, entry: WorkspaceEntryBinding): string {
  return `${parentKey}\u0000${entry.relativeDisplayPath}`;
}

/** The tree row an Entry is drawn on. */
export function explorerEntryRowKey(disclosureKey: string): string {
  return `entry:${disclosureKey}`;
}

/** How far revealing one source in the tree has got. */
export type ExplorerRevealStep =
  /** The source is not under this Root, so the tree has nothing to show. */
  | { readonly kind: "outside" }
  /** A listing on the source's way is still to arrive; these directories open meanwhile. */
  | { readonly kind: "waiting"; readonly expand: readonly string[] }
  /** The source's row, under these opened directories. */
  | { readonly kind: "found"; readonly expand: readonly string[]; readonly rowKey: string }
  /**
   * The listings on its way are read without it: they failed, or the source
   * lies past a Load more, which revealing never follows.
   */
  | { readonly kind: "absent"; readonly expand: readonly string[] };

/**
 * Walks the Root's listings toward `sourcePath`, naming every directory on
 * the way, which the tree opens. A directory never listed is waited on: once
 * open the tree lists its first page, as the reader's own click would, so a
 * reveal reads at most one page per directory on the source's path and never
 * asks for a further page. Matching is by the same display path the open-Tab
 * marks compare (`entryFullPath`); Entry references stay opaque.
 */
export function planExplorerReveal(
  root: Pick<WorkspaceRootBinding, "displayPath" | "entries">,
  sourcePath: string,
): ExplorerRevealStep {
  if (!isBelow(root.displayPath, sourcePath)) return { kind: "outside" };
  const expand: string[] = [];
  let collection = root.entries;
  let parentKey = "";
  for (;;) {
    let directory: WorkspaceEntryBinding | null = null;
    for (const entry of collection.items) {
      const path = entryFullPath(root.displayPath, entry);
      if (path === sourcePath) {
        return { kind: "found", expand, rowKey: explorerEntryRowKey(explorerDisclosureKey(parentKey, entry)) };
      }
      if (entry.structuralKind === "directory" && isBelow(path, sourcePath)) {
        directory = entry;
        break;
      }
    }
    if (directory === null) {
      return collection.status === "idle" || collection.status === "loading"
        ? { kind: "waiting", expand }
        : { kind: "absent", expand };
    }
    parentKey = explorerDisclosureKey(parentKey, directory);
    expand.push(parentKey);
    if (directory.children === null) return { kind: "absent", expand };
    collection = directory.children;
  }
}

function isBelow(directoryPath: string, path: string): boolean {
  return path.startsWith(`${directoryPath.replace(/\/+$/, "")}/`);
}
