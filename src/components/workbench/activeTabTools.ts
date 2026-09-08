import type {
  InspectionOrcStreamDetailState,
  InspectionPageDetailState,
  InspectionPreviewState,
  InspectionSessionBinding,
  OrcStream,
  ParquetPage,
  PaimonPreviewScopeDisplay,
} from "../../types";
import {
  addressedOrcStream,
  addressedOrcSubjectKey,
  addressedParquetPage,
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
  readonly fileName: string | null;
  readonly scopeDisplay?: PaimonPreviewScopeDisplay;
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

export interface ActiveOrcStreamDetailContext {
  readonly kind: "orcStreamDetail";
  readonly sessionId: string;
  readonly tabId: string;
  readonly sourceName: string;
  readonly sourceRevision: string;
  readonly subjectKey: string;
  readonly stripe: number;
  readonly stream: number;
  readonly streamEvidence: OrcStream | null;
  readonly detailState: InspectionOrcStreamDetailState;
}

export type ActivePhysicalEntriesContext =
  | ActivePageDetailContext
  | ActiveOrcStreamDetailContext;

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
      readonly physicalEntries: ActivePhysicalEntriesContext | null;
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
    const physicalEntries = projectActivePhysicalEntriesContext(session);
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
 * Projects the exact format-native Detail that may feed Physical entries.
 * The discriminated result prevents ORC storage framing from acquiring a
 * universal Page-entry model.
 */
export function projectActivePhysicalEntriesContext(
  session: InspectionSessionBinding | null,
): ActivePhysicalEntriesContext | null {
  return projectActivePageDetailContext(session)
    ?? projectActiveOrcStreamDetailContext(session);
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
  if (
    session.data.targetKind === "orcFile"
    || session.data.targetKind === "avroFile"
    || session.data.targetKind === "csvFile"
  ) return null;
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
 * Admits ORC Physical entries only after explicit Introspect has started for
 * the exact active standalone or Paimon-owned Stream subject.
 */
export function projectActiveOrcStreamDetailContext(
  session: InspectionSessionBinding | null,
): ActiveOrcStreamDetailContext | null {
  if (session?.tab.kind !== "file") return null;
  const addressed = addressedOrcStream(session.route);
  const subjectKey = addressedOrcSubjectKey(session.route);
  if (!addressed || !subjectKey) return null;
  const data = session.data.targetKind === "orcFile"
    ? session.data
    : session.data.targetKind === "paimonTable"
      ? session.data.nestedOrc
      : session.data.targetKind === "icebergTable"
        ? session.data.nestedOrc
      : null;
  const detailState = data?.streamDetail;
  if (
    !data
    || !detailState
    || detailState.subjectKey !== subjectKey
    || detailState.stripe !== addressed.stripe
    || detailState.stream !== addressed.stream
  ) return null;
  const streamEvidence = detailState.data?.stream
    ?? Object.values(data.streams)
      .flatMap((page) => page.items)
      .find((stream) => (
        stream.stripeOrdinal === addressed.stripe
        && stream.streamOrdinal === addressed.stream
      ))
    ?? null;
  return {
    kind: "orcStreamDetail",
    sessionId: session.tab.sessionId,
    tabId: session.tab.tabId,
    sourceName: session.tab.sourceName,
    sourceRevision: session.tab.sourceRevision,
    subjectKey,
    stripe: addressed.stripe,
    stream: addressed.stream,
    streamEvidence,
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
    fileName: previewFileName(session),
    scopeDisplay: preview.scopeDisplay,
    preview,
    showRowGroupColumn: addressedParquetPage(session.route) !== null
      && (preview.scope.kind === "file" || preview.scope.kind === "schemaField"),
  };
}

/** The containing table's name is not the name of its addressed data file. */
function previewFileName(session: InspectionSessionBinding): string | null {
  if (session.route.root !== "file") return null;
  const file = session.route.file;
  switch (file.kind) {
    case "parquetFile":
    case "orcFile":
    case "avroFile":
    case "csvFile":
      return session.tab.sourceName;
    case "paimonTable":
      return file.page.page === "data-file" ? file.page.dataFileName ?? null : null;
    case "icebergTable":
      return file.page.page === "file-identity" ? file.page.fileName ?? null : null;
    case "deltaTable":
      return file.page.page === "active-file" || file.page.page === "cdf-file"
        ? file.page.fileName ?? null : null;
    case "hudiTable":
      return file.page.page === "active-base-file" ? file.page.fileName ?? null : null;
  }
}
