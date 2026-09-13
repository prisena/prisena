import type {
  InspectionOrcStreamDetailState,
  InspectionPageDetailState,
  InspectionPreviewState,
  InspectionSessionBinding,
  OrcStream,
  ParquetPage,
  PaimonDataFileFormat,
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
import {
  bundledFormatFrontends,
  projectPaimonPreview,
  projectParquetPreview,
  type AdmittedFormatFunctions,
  type FormatNativeActionProjection,
} from "../../formats/frontend";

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
  admittedFormatFunctions: AdmittedFormatFunctions = bundledFormatFrontends,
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
    const previewAvailable = projectFormatPreviewAvailability(
      session,
      admittedFormatFunctions,
    );
    const physicalEntries = projectActivePhysicalEntriesContext(
      session,
      admittedFormatFunctions,
    );
    return {
      activeTabKind: "file",
      availableViews: previewAvailable
        ? physicalEntries
          ? [...FILE_VIEWS, "physicalEntries"]
          : FILE_VIEWS
        : physicalEntries
          ? [...SHELL_VIEWS, "evidence", "physicalEntries"]
          : [...SHELL_VIEWS, "evidence"],
      preview: previewAvailable
        ? projectActivePreviewContext(session, admittedFormatFunctions)
        : null,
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
  admittedFormatFunctions: AdmittedFormatFunctions = bundledFormatFrontends,
): ActivePhysicalEntriesContext | null {
  return projectActivePageDetailContext(session, admittedFormatFunctions)
    ?? projectActiveOrcStreamDetailContext(session, admittedFormatFunctions);
}

/**
 * Projects only retained/loading/error Page Detail for the exact active Page.
 * Mere Page navigation is deliberately insufficient to admit the Tool View.
 */
export function projectActivePageDetailContext(
  session: InspectionSessionBinding | null,
  admittedFormatFunctions: AdmittedFormatFunctions = bundledFormatFrontends,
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
  if (
    session.data.targetKind === "parquetFile"
    && admittedFormatFunctions.decision("parquet.page-introspect").decision
      !== "available"
  ) return null;
  if (
    session.data.targetKind === "paimonTable"
    && admittedFormatFunctions.decision("paimon.child.parquet.page-introspect").decision
      !== "available"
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
  admittedFormatFunctions: AdmittedFormatFunctions = bundledFormatFrontends,
): ActiveOrcStreamDetailContext | null {
  if (session?.tab.kind !== "file") return null;
  const addressed = addressedOrcStream(session.route);
  const subjectKey = addressedOrcSubjectKey(session.route);
  if (!addressed || !subjectKey) return null;
  if (
    session.data.targetKind === "paimonTable"
    && admittedFormatFunctions.decision("paimon.child.orc.stream-introspect").decision
      !== "available"
  ) return null;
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
  admittedFormatFunctions: AdmittedFormatFunctions = bundledFormatFrontends,
): ActivePreviewContext | null {
  if (session?.tab.kind !== "file" || session.data.preview === null) return null;
  if (!projectFormatPreviewAvailability(session, admittedFormatFunctions)) return null;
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

function actionIsAvailableOrLegacy(
  action: FormatNativeActionProjection,
): boolean {
  return action.kind !== "function" || action.decision === "available";
}

/**
 * The top-level Paimon data-file route does not state its child format. Resolve
 * it only from the retained Current Revision identity; an unresolved identity
 * keeps the existing presentation until the native snapshot can decide.
 */
function resolvedPaimonChildFormat(
  session: InspectionSessionBinding,
): PaimonDataFileFormat | null {
  if (
    session.data.targetKind !== "paimonTable"
    || session.route.root !== "file"
    || session.route.file.kind !== "paimonTable"
    || session.route.file.page.page !== "data-file"
  ) return null;
  const route = session.route.file.page;
  const routedFormat: PaimonDataFileFormat | null = route.within !== null
    ? "parquet"
    : route.physical?.kind === "orcFile"
      ? "orc"
      : route.physical?.kind === "avroFile"
        ? "avro"
        : null;
  const identityReference = route.dataFileIdentityReference;
  const pages = [
    session.data.sessionProjection.currentRevisionPage,
    ...Object.values(session.data.sessionProjection.outlineAccountPages),
  ];
  for (const page of pages) {
    if (page?.kind !== "dataFileIdentities") continue;
    const identity = page.items.find((item) => (
      identityReference !== undefined
        ? item.dataFileIdentityReference === identityReference
        : route.fileReference !== null && item.fileReference === route.fileReference
    ));
    if (identity) return identity.fileFormat;
  }
  const retained = session.data.sessionProjection.outlineStructure?.files.find((item) => (
    identityReference !== undefined
      ? item.dataFile.dataFileIdentityReference === identityReference
      : route.fileReference !== null
        && item.dataFile.fileReference === route.fileReference
  ));
  if (retained?.structure.kind === "orcFile") return "orc";
  if (retained?.structure.kind === "avroFile") return "avro";
  if (retained?.structure.kind === "parquetFile") return "parquet";
  return routedFormat;
}

function projectFormatPreviewAvailability(
  session: InspectionSessionBinding,
  admittedFormatFunctions: AdmittedFormatFunctions,
): boolean {
  if (session.data.targetKind === "parquetFile") {
    const route = session.route.root === "file"
      && session.route.file.kind === "parquetFile"
      ? session.route.file.page
      : { page: "overview" as const };
    return actionIsAvailableOrLegacy(projectParquetPreview(
      admittedFormatFunctions,
      route,
    ));
  }
  if (
    session.data.targetKind !== "paimonTable"
    || session.route.root !== "file"
    || session.route.file.kind !== "paimonTable"
  ) return true;
  return actionIsAvailableOrLegacy(projectPaimonPreview(
    admittedFormatFunctions,
    session.route.file.page,
    resolvedPaimonChildFormat(session),
  ));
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
