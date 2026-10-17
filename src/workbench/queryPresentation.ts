import type { InspectorWorkspaceState } from "./workspaceState";
import { workspaceNavigationLocation, workspaceNavigationTarget } from "./workspaceNavigation";

/** Present an explicitly chosen Run or editor in the Window that owns it. */
export async function presentQueryTab(
  tabId: string,
  editorDocumentId: string | undefined,
  ports: {
    read(): InspectorWorkspaceState;
    focusWindow(windowId: string | null, isCurrent: () => boolean): Promise<boolean>;
    focusSqlEditor(windowId: string | null, documentId: string): void;
    failed(): void;
  },
): Promise<void> {
  const state = ports.read();
  const location = workspaceNavigationLocation(state, tabId);
  if (!location) return;
  const target = workspaceNavigationTarget(state, location);
  if (target.status !== "ready") return;
  const intent = state.navigation.intentVersion;
  const isCurrent = () => {
    const current = ports.read();
    const resolved = workspaceNavigationTarget(current, location);
    return current.navigation.intentVersion === intent
      && current.panes[current.activePaneId]?.activeTabId === tabId
      && resolved.status === "ready" && resolved.windowId === target.windowId;
  };
  try {
    const focused = await ports.focusWindow(target.windowId, isCurrent);
    if (!isCurrent()) return;
    if (!focused) { ports.failed(); return; }
    if (editorDocumentId !== undefined) ports.focusSqlEditor(target.windowId, editorDocumentId);
  } catch {
    if (isCurrent()) ports.failed();
  }
}
