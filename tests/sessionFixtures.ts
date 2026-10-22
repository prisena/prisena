import type {
  DocumentOverview,
  DocumentSessionView,
  InspectionRoute,
  InspectionSessionBinding,
  InspectionTabBinding,
  InspectorWorkspaceActions,
  QueryRun,
  RunEvidence,
  QueryRunExecution,
  RunRecord,
  RunTabCloseCandidate,
  SessionActions,
  SessionQueryState,
  SessionUiState,
} from "../src/types";
import { documentFileRoute, overviewFileRoute } from "../src/workbench/inspectionRoute";
import { offeredRunAddresses } from "../src/workbench/runPages";
import { mockOverview } from "./documentFixtures";

/**
 * Hand-built Workbench bindings for presentation tests: the shape the
 * reducer's projection hands a Tab, over a recorded document.
 */

/** Session actions that read nothing; a test overrides the ones it observes. */
export function noopSessionActions(overrides: Partial<SessionActions> = {}): SessionActions {
  return {
    updateQueryDraft() {},
    runQuery: async () => {},
    cancelQuery: async () => {},
    setRuntimeMetrics() {},
    editSql() {},
    useRunSql() {},
    goToRun() {},
    loadDocumentPage: async () => {},
    readPageDetail: async () => {},
    openDocumentLink() {},
    loadDocumentRows: async () => {},
    readPreview: async () => {},
    ensurePreview: async () => {},
    loadOutlineChildren: async () => {},
    projectDocument: async () => { throw new Error("no projection in this test"); },
    readDocumentRows: async () => { throw new Error("no rows in this test"); },
    readDocumentBytes: async () => { throw new Error("no bytes in this test"); },
    ...overrides,
  };
}

/** A Session's document view with nothing projected yet. */
export function documentView(
  overview: DocumentOverview = mockOverview,
  overrides: Partial<Omit<DocumentSessionView, "overview">> = {},
): DocumentSessionView {
  return {
    overview,
    pages: {},
    descriptors: {},
    outline: {},
    rows: {},
    preview: null,
    ...overrides,
  };
}

/** A live File Tab of the overview's Session. */
export function fileTabBinding(
  overview: DocumentOverview = mockOverview,
  overrides: Partial<Extract<InspectionTabBinding, { kind: "file" }>> = {},
): Extract<InspectionTabBinding, { kind: "file" }> {
  return {
    sessionId: overview.sessionId,
    targetKind: overview.targetKind,
    sourceName: overview.sourceName,
    sourcePath: overview.sourcePath,
    sourceRevision: overview.sourceRevision,
    fileSize: overview.fileSize,
    modifiedAt: overview.modifiedAt,
    openedAt: "2026-10-22T00:00:00.000Z",
    duplicateOrdinal: 1,
    presentation: { state: "live" },
    resourceReport: "notReported",
    hasError: false,
    closing: false,
    tabId: "tab-1",
    kind: "file",
    route: { root: "file", file: overviewFileRoute(overview.targetKind) },
    producer: overview.worker ?? null,
    closeHeld: false,
    ...overrides,
  };
}

/** A Session's Query with no Run yet: metrics collected, nothing refused. */
export function sessionQuery(overrides: Partial<SessionQueryState> = {}): SessionQueryState {
  return {
    runtimeMetrics: "collect", submitting: false, cancelRequested: false, refusal: null,
    currentRun: overrides.runs?.at(-1) ?? null, runs: [], ...overrides,
    openRunTabs: overrides.openRunTabs ?? [],
  };
}

/** An open Run Tab as a Session's Runs menu reads it: unpinned and closable unless a test says otherwise. */
export function openRunTab(
  record: RunRecord,
  sessionId: string,
  overrides: Partial<RunTabCloseCandidate> = {},
): RunTabCloseCandidate {
  return {
    kind: "run", tabId: record.tabId ?? `tab-${record.runId}`, sessionId, displayOrdinal: record.displayOrdinal,
    pinned: false, closing: false, closeHeld: false, execution: { state: record.state }, ...overrides,
  };
}

/** An accepted Run as its Run Tab holds it; succeeded unless a test says otherwise. */
export function runExecution(overrides: Partial<QueryRunExecution> = {}): QueryRunExecution {
  return {
    runId: "run-1",
    displayOrdinal: 1,
    input: { sql: "SELECT * FROM data", captureProfile: { runtimeMetrics: "collect" } },
    state: "succeeded",
    attemptId: "attempt-1",
    acceptedAtMillis: null,
    durationMs: 1840,
    failure: null,
    ...overrides,
  };
}

/** The File Route of one page of the recorded Parquet document; `overview` lands. */
export function parquetPageRoute(pageId = "overview"): Extract<InspectionRoute, { root: "file" }> {
  return {
    root: "file",
    file: pageId === "overview"
      ? overviewFileRoute("parquetFile")
      : documentFileRoute("parquetFile", pageId, "overview"),
  };
}

export function sessionUi(overrides: Partial<SessionUiState> = {}): SessionUiState {
  return { queryDraft: "SELECT * FROM data", busy: null, error: null, errorCategory: null, ...overrides };
}

/** One File or Run Tab's binding over a recorded document. */
export function sessionBinding({
  overview = mockOverview,
  tab,
  route,
  document,
  query,
  runSnapshot = null,
  runEvidence = runSnapshot?.evidence ?? null,
  ui,
  actions,
}: {
  overview?: DocumentOverview;
  tab?: InspectionTabBinding;
  route?: InspectionRoute;
  document?: Partial<Omit<DocumentSessionView, "overview">>;
  query?: Partial<SessionQueryState>;
  runSnapshot?: QueryRun | null;
  /** The Tab's Run Evidence; a succeeded Run's own by default, as the reducer keeps it. */
  runEvidence?: RunEvidence | null;
  ui?: Partial<SessionUiState>;
  actions?: Partial<SessionActions>;
} = {}): InspectionSessionBinding {
  const boundTab = tab ?? fileTabBinding(overview, route && route.root !== "run" ? { route } : {});
  return {
    tab: boundTab,
    route: route ?? boundTab.route,
    document: documentView(overview, document),
    runSnapshot: boundTab.kind === "run" ? runSnapshot : null,
    runEvidence: boundTab.kind === "run" ? runEvidence : null,
    runExecution: boundTab.kind === "run" ? boundTab.execution : null,
    runAddresses: boundTab.kind === "run" ? offeredRunAddresses(runSnapshot, runEvidence) : null,
    producer: boundTab.producer,
    query: sessionQuery(query),
    ui: sessionUi(ui),
    actions: noopSessionActions(actions),
  };
}

/** Workspace actions that do nothing; a test overrides the ones it observes. */
export function noopWorkspaceActions(
  overrides: Partial<InspectorWorkspaceActions> = {},
): InspectorWorkspaceActions {
  return {
    async openFormat() {},
    async openFile() {},
    async openGeneratedTarget() {},
    openGenerationTab() {},
    async pickWorkspaceRoot() {},
    async loadWorkspaceEntries() {},
    async activateWorkspaceEntry() {},
    async removeWorkspaceRoot() { return true; },
    async openMountedRoot() {},
    async cancelOpenAttempt() {},
    async retryFailedOpen() {},
    async reopenLostSession() {},
    activatePane() {},
    activateTab() {},
    async closeTab() {},
    async closeRunningRunTab() {},
    async closeRunTabs() {},
    setRunTabPinned() {},
    setRunProfileDisclosure() {},
    useRunSql() {},
    moveTab() {},
    splitTab() {},
    movePaneGroup() {},
    splitPaneGroup() {},
    async openLatestRevision() {},
    dismissError() {},
    navigate() {},
    selectRunView() { return false; },
    setSplitRatio() {},
    ...overrides,
  };
}
