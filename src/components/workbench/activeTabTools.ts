import type {
  InspectionPreviewState,
  InspectionSessionBinding,
} from "../../types";
import type { WorkbenchViewId } from "../../workbenchLayout";
import {
  projectActiveRunContext,
  type ActiveRunContext,
} from "./activeRunContext";

export interface ActivePreviewContext {
  readonly kind: "filePreview";
  readonly sessionId: string;
  readonly tabId: string;
  readonly sourceName: string;
  readonly sourceRevision: string;
  readonly preview: InspectionPreviewState;
  readonly showRowGroupColumn: boolean;
}

export type ActiveTabToolsProjection =
  | {
      readonly activeTabKind: "none";
      readonly availableViews: readonly WorkbenchViewId[];
      readonly preview: null;
      readonly runResult: null;
    }
  | {
      readonly activeTabKind: "file";
      readonly availableViews: readonly WorkbenchViewId[];
      readonly preview: ActivePreviewContext | null;
      readonly runResult: null;
    }
  | {
      readonly activeTabKind: "run";
      readonly availableViews: readonly WorkbenchViewId[];
      readonly preview: null;
      readonly runResult: ActiveRunContext | null;
    };

const SHELL_VIEWS = [
  "workspaceExplorer",
  "activeTabOutline",
] as const satisfies readonly WorkbenchViewId[];

const FILE_VIEWS = [
  ...SHELL_VIEWS,
  "evidence",
  "preview",
] as const satisfies readonly WorkbenchViewId[];

const RUN_VIEWS = [
  ...SHELL_VIEWS,
  "runResult",
] as const satisfies readonly WorkbenchViewId[];

/**
 * Admits Tool Views from active-Tab identity without moving lifecycle state
 * into the Tool Dock. File Tabs expose Evidence plus their single Preview
 * slot. Run Tabs expose only the immutable result bound to that Run Tab.
 */
export function projectActiveTabTools(
  session: InspectionSessionBinding | null,
): ActiveTabToolsProjection {
  if (!session) {
    return {
      activeTabKind: "none",
      availableViews: SHELL_VIEWS,
      preview: null,
      runResult: null,
    };
  }
  if (session.tab.kind === "file") {
    return {
      activeTabKind: "file",
      availableViews: FILE_VIEWS,
      preview: projectActivePreviewContext(session),
      runResult: null,
    };
  }
  return {
    activeTabKind: "run",
    availableViews: RUN_VIEWS,
    preview: null,
    runResult: projectActiveRunContext(session),
  };
}

/**
 * Projects only the current File Tab's one replace-in-place Preview slot.
 * Latest successful Runs are intentionally outside this seam.
 */
export function projectActivePreviewContext(
  session: InspectionSessionBinding | null,
): ActivePreviewContext | null {
  if (session?.tab.kind !== "file" || session.data.preview === null) return null;
  const preview = session.data.preview;
  return {
    kind: "filePreview",
    sessionId: session.tab.sessionId,
    tabId: session.tab.tabId,
    sourceName: session.tab.sourceName,
    sourceRevision: session.tab.sourceRevision,
    preview,
    showRowGroupColumn: session.route.root === "file"
      && session.route.file.kind === "parquetFile"
      && session.route.file.page.page === "row-groups",
  };
}
