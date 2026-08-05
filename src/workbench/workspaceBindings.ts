import type {
  InspectionSessionBinding,
  InspectionTabBinding,
  InspectorActions,
  WorkspacePaneBinding,
} from "../types";
import { projectWorkspacePaneBindings } from "./workspaceSelectors";
import type { InspectorWorkspaceState } from "./workspaceState";

/**
 * Builds reducer-owned Pane bindings while preserving the identity of every
 * unchanged Pane projection. The action factory belongs to one projector
 * instance, so a reused binding also keeps valid action closures.
 */
export function createWorkspacePaneBindingsProjector(
  actionsForTab: (sessionId: string, tabId: string) => InspectorActions,
): (state: InspectorWorkspaceState) => WorkspacePaneBinding[] {
  let previous: WorkspacePaneBinding[] = [];

  return (state) => {
    const projected = projectWorkspacePaneBindings(state, actionsForTab);
    const previousById = new Map(previous.map((pane) => [pane.id, pane]));
    const next = projected.map((pane) => {
      const prior = previousById.get(pane.id);
      return prior && samePaneBinding(prior, pane) ? prior : pane;
    });
    const unchanged = next.length === previous.length
      && next.every((pane, index) => pane === previous[index]);
    previous = unchanged ? previous : next;
    return previous;
  };
}

function samePaneBinding(
  left: WorkspacePaneBinding,
  right: WorkspacePaneBinding,
): boolean {
  return left.id === right.id
    && left.activeTabId === right.activeTabId
    && sameTabList(left.tabs, right.tabs)
    && sameSessionBinding(left.activeSession, right.activeSession);
}

function sameTabList(
  left: readonly InspectionTabBinding[],
  right: readonly InspectionTabBinding[],
): boolean {
  return left.length === right.length
    && left.every((tab, index) => sameTabBinding(tab, right[index]));
}

function sameTabBinding(
  left: InspectionTabBinding,
  right: InspectionTabBinding,
): boolean {
  if (
    left.kind !== right.kind
    || left.tabId !== right.tabId
    || left.sessionId !== right.sessionId
    || left.sourceName !== right.sourceName
    || left.sourcePath !== right.sourcePath
    || left.sourceRevision !== right.sourceRevision
    || left.fileSize !== right.fileSize
    || left.modifiedAt !== right.modifiedAt
    || left.openedAt !== right.openedAt
    || left.duplicateOrdinal !== right.duplicateOrdinal
    || left.hasError !== right.hasError
    || left.route !== right.route
  ) return false;
  return left.kind === "file"
    || (right.kind === "run" && left.runId === right.runId);
}

function sameSessionBinding(
  left: InspectionSessionBinding | null,
  right: InspectionSessionBinding | null,
): boolean {
  if (!left || !right) return left === right;
  return sameTabBinding(left.tab, right.tab)
    && left.route === right.route
    && left.data.overview === right.data.overview
    && left.data.rowGroups === right.data.rowGroups
    && left.data.rowGroupOffset === right.data.rowGroupOffset
    && left.data.rowGroupLimit === right.data.rowGroupLimit
    && left.data.rowGroupTotal === right.data.rowGroupTotal
    && left.data.columnChunks === right.data.columnChunks
    && left.data.pages === right.data.pages
    && left.data.preview === right.data.preview
    && left.data.query === right.data.query
    && left.ui.activeSection === right.ui.activeSection
    && left.ui.selectedRowGroup === right.ui.selectedRowGroup
    && left.ui.selectedColumn === right.ui.selectedColumn
    && left.ui.queryDraft === right.ui.queryDraft
    && left.ui.busy === right.ui.busy
    && left.ui.error === right.ui.error
    && left.ui.errorCategory === right.ui.errorCategory;
}
