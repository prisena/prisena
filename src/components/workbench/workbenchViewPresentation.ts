import type { MessageKey } from "../../i18n";
import type { WorkbenchViewId } from "../../workbenchLayout";
import type { WorkbenchIconName } from "../primitives/WorkbenchIcon";

/** Fixed Tool titles and marks shared by their headers and layout controls. */
export const WORKBENCH_VIEW_PRESENTATION: Record<WorkbenchViewId, {
  title: MessageKey;
  hint: MessageKey;
  icon: WorkbenchIconName;
}> = {
  workspaceExplorer: {
    title: "shell.workspaceExplorerView",
    hint: "shell.workspaceExplorerHint",
    icon: "explorer",
  },
  activeTabOutline: {
    title: "shell.activeTabOutlineView",
    hint: "shell.activeTabOutlineHint",
    icon: "outline",
  },
  properties: {
    title: "shell.propertiesView",
    hint: "shell.propertiesHint",
    icon: "properties",
  },
  preview: {
    title: "shell.previewView",
    hint: "shell.previewHint",
    icon: "results",
  },
  physicalEntries: {
    title: "shell.physicalEntriesView",
    hint: "shell.physicalEntriesHint",
    icon: "introspect",
  },
  selectedBytes: {
    title: "shell.selectedBytesView",
    hint: "shell.selectedBytesHint",
    icon: "bytes",
  },
  runResults: {
    title: "shell.runResultsView",
    hint: "shell.runResultsHint",
    icon: "results",
  },
  planOperator: {
    title: "shell.planOperatorView",
    hint: "shell.planOperatorHint",
    icon: "plan",
  },
};
