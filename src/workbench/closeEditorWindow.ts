import { editorWindowTabIds } from "./editorWindowState";
import type { InspectorWorkspaceState } from "./workspaceState";

/**
 * The reader closed an Editor Window, so its Tabs close with it (ADR-0172).
 *
 * Each Tab closes as its own Close button would: one that shares its Session
 * with another Tab at once, a Session's last Tab once the Worker has released
 * it. What cannot close now stays: a running Query, an Open that cannot be
 * cancelled, a close that failed. Those go back to the main window together
 * once every close has settled, as Code-OSS closes an auxiliary window's
 * editors and merges back only the ones that must confirm
 * (`auxiliaryEditorPart.ts` `doClose`). The Tabs close one after another, so
 * each sees the Session references the previous one left.
 */
export async function closeEditorWindowTabs(windowId: string, {
  read, closeTab, returnRemaining,
}: {
  read(): InspectorWorkspaceState;
  closeTab(tabId: string): Promise<void>;
  returnRemaining(windowId: string): void;
}): Promise<void> {
  for (const tabId of editorWindowTabIds(read(), windowId)) {
    try {
      await closeTab(tabId);
    } catch {
      // A Tab that could not close returns with the rest below.
    }
  }
  returnRemaining(windowId);
}
