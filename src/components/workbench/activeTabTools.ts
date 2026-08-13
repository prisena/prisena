import type {
  InspectionPageDetailState,
  InspectionPreviewState,
  InspectionSessionBinding,
  ParquetPage,
} from "../../types";
import {
  addressedPhysicalPage,
  addressedParquetSubjectKey,
} from "../../workbench/inspectionRoute";
import { parquetPageCollectionKey } from "../../workbench/previewScope";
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

export interface ActivePageDetailContext {
  readonly kind: "pageDetail";
  readonly sessionId: string;
  readonly tabId: string;
  readonly sourceName: string;
  readonly sourceRevision: string;
  readonly subjectKey: string;
  readonly page: ParquetPage;
  readonly detailState: InspectionPageDetailState;
}

export type ActiveTabToolsProjection =
  | {
      readonly activeTabKind: "none";
      readonly availableViews: readonly WorkbenchViewId[];
      readonly preview: null;
      readonly physicalEntries: null;
      readonly runResult: null;
    }
  | {
      readonly activeTabKind: "file";
      readonly availableViews: readonly WorkbenchViewId[];
      readonly preview: ActivePreviewContext | null;
      readonly physicalEntries: ActivePageDetailContext | null;
      readonly runResult: null;
    }
  | {
      readonly activeTabKind: "run";
      readonly availableViews: readonly WorkbenchViewId[];
      readonly preview: null;
      readonly physicalEntries: null;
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
 * slot. Explicit Page introspection additionally admits the separately owned
 * Physical entries Tool. Run Tabs expose only the immutable result bound to
 * that Run Tab.
 */
export function projectActiveTabTools(
  session: InspectionSessionBinding | null,
): ActiveTabToolsProjection {
  if (!session) {
    return {
      activeTabKind: "none",
      availableViews: SHELL_VIEWS,
      preview: null,
      physicalEntries: null,
      runResult: null,
    };
  }
  if (session.tab.kind === "file") {
    const physicalEntries = projectActivePageDetailContext(session);
    return {
      activeTabKind: "file",
      availableViews: physicalEntries
        ? [...FILE_VIEWS, "physicalEntries"]
        : FILE_VIEWS,
      preview: projectActivePreviewContext(session),
      physicalEntries,
      runResult: null,
    };
  }
  return {
    activeTabKind: "run",
    availableViews: RUN_VIEWS,
    preview: null,
    physicalEntries: null,
    runResult: projectActiveRunContext(session),
  };
}

/**
 * Projects only retained/loading/error Page Detail for the exact active Page.
 * Mere Page navigation is deliberately insufficient to admit the Tool View.
 */
export function projectActivePageDetailContext(
  session: InspectionSessionBinding | null,
): ActivePageDetailContext | null {
  if (session?.tab.kind !== "file") return null;
  const routePage = addressedPhysicalPage(session.route);
  const subjectKey = addressedParquetSubjectKey(session.route);
  if (!routePage || !subjectKey) return null;
  const levels = session.data.targetKind === "parquetFile"
    ? session.data
    : session.data.nested;
  const page = levels?.pages[
    parquetPageCollectionKey(routePage.rowGroup, routePage.column)
  ]?.items.find((candidate) => candidate.ordinal === routePage.parquetPage);
  const detailState = session.data.pageDetail;
  if (
    !page
    || !detailState
    || detailState.subjectKey !== subjectKey
    || detailState.rowGroup !== routePage.rowGroup
    || detailState.column !== routePage.column
    || detailState.page !== routePage.parquetPage
  ) return null;
  return {
    kind: "pageDetail",
    sessionId: session.tab.sessionId,
    tabId: session.tab.tabId,
    sourceName: session.tab.sourceName,
    sourceRevision: session.tab.sourceRevision,
    subjectKey,
    page,
    detailState,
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
