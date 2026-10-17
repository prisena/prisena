import { runTabCanBulkClose } from "./workspaceSelectors";
import type { InspectorWorkspaceState } from "./workspaceState";

/**
 * Close the Run Tabs a batch menu chose when it opened (#657 D1).
 *
 * A batch close is the ordinary Close, once per Tab, in the order given: each
 * Tab releases its own evidence and leaves its Run Record, as its own Close
 * button would. Before each one the live Workspace is asked again, so a Tab
 * pinned, closing or otherwise protected since the menu opened stays, and a
 * Tab named twice closes once. The Tabs close one after another, so each
 * check sees what the previous close left.
 */
export async function closeRunTabsInTurn(tabIds: readonly string[], { read, closeTab }: {
  read(): InspectorWorkspaceState;
  closeTab(tabId: string): Promise<void>;
}): Promise<void> {
  for (const tabId of new Set(tabIds)) {
    if (runTabCanBulkClose(read(), tabId)) await closeTab(tabId);
  }
}
