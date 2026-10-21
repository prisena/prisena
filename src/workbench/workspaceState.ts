import type {
  DocumentOverview,
  DocumentPreviewSlot,
  DocumentRowsState,
  FileTabRoute,
  GenerationSnapshot,
  InspectionRoute,
  InspectorErrorCategory,
  OpeningPhaseUnits,
  OpeningTarget,
  PaneId,
  QueryRun,
  RunEvidence,
  RunEvidenceViews,
  QueryFailure,
  QueryExecutionReading,
  QueryRunExecution,
  RunInput,
  RunRecord,
  RunProfileDisclosure,
  RunTabRoute,
  RuntimeMetricsCapture,
  SessionLiveness,
  SessionResourceReportState,
  WorkerPresentationBinding,
  WorkspaceEntry,
  WorkspaceEntryLoadStatus,
  WorkspaceRoot,
  WorkspaceOpenAttempt,
  WorkspaceSplitNode,
  WorkspaceNavigationState,
} from "../types";
import type { DocumentSessionState } from "./documentState";
import type { RunPageChoice } from "./runPages";

const ROOT_COLLECTION_KEY = "@root";

export interface ScrollPosition {
  top: number;
  left: number;
}

export interface InspectionSessionState {
  id: string;
  overview: DocumentOverview;
  /**
   * What the Session projected of its Inspection Document: pages, the
   * deferred pages it opened and its lazily listed outline children.
   */
  document: DocumentSessionState;
  queryDraft: string;
  /** The metrics checkbox beside Run, frozen into each Run Input (ADR-0180 decision 9). */
  runtimeMetrics: RuntimeMetricsCapture;
  /** The Session's one unfinished Query: a submission, then its accepted Run until it ends. */
  inFlight: SessionQueryInFlight | null;
  /** Why the last submission was refused; it never became a Run. */
  refusal: QueryFailure | null;
  /** The latest accepted Run, independent of the bounded Runs menu (ADR-0180 decision 3). */
  currentRun: RunRecord | null;
  /** Run Records in acceptance order (ADR-0180 decision 6). */
  runs: readonly RunRecord[];
  /**
   * The Session a Reopen created in this one's place, so this Session's Run
   * pages send Edit SQL and Use this SQL to the editor that replaced it.
   */
  successorSessionId: string | null;
  /** Retains the final Tab until the matching native close succeeds. */
  closeRequest: { requestId: string; tabId: string } | null;
  error: string | null;
  errorCategory: InspectorErrorCategory | null;
  openedAt: string;
  duplicateOrdinal: number;
  scrollByRoute: Record<string, ScrollPosition>;
  /** Safe Worker/epoch correlation from publication; null only for a producer-less Browser Mock or test seed. */
  worker: WorkerPresentationBinding | null;
  presentation: SessionLiveness;
  resourceReport: SessionResourceReportState;
}

/**
 * A Session's one unfinished Query (ADR-0142). Until the Job's `submitted` it
 * is a submission, which no Tab or Run number belongs to; then it is the
 * Current Run, whose Run Tab may already have closed while it settles.
 */
export interface SessionQueryInFlight {
  readonly attemptId: string;
  readonly input: RunInput;
  /** `performance.now()` at submission. */
  readonly submittedAtMillis: number | null;
  /** The File Tab that submitted it: its Pane is where the Run Tab opens. */
  readonly fileTabId: string;
  /** The accepted Run's id; `null` while it is a submission. */
  readonly runId: string | null;
  /** `performance.now()` at acceptance. */
  readonly acceptedAtMillis: number | null;
  /** The submission's own latest reading, before it was accepted. */
  readonly reading?: QueryExecutionReading;
  /** The accepted Run's cancel was asked for and not refused. */
  readonly cancelRequested?: boolean;
  /**
   * The Run ended and the Workbench is claiming what it left: its Results
   * were decoded, or a failed or canceled Run's evidence is being fetched
   * (ADR-0181 decision 5). From here its claim settles the Run, so Worker
   * loss no longer fails it as `workerLost`; the Session still starts no
   * other Run (#654 D1).
   */
  readonly delivering?: boolean;
}

/** A Session accepts new Worker I/O only while live and not closing. */
export function sessionIsLive(
  session: Pick<InspectionSessionState, "closeRequest" | "presentation">,
): boolean {
  return session.closeRequest === null && session.presentation.state === "live";
}

interface InspectionTabIdentity {
  id: string;
  sessionId: string;
}

/** The two Tab kinds that reference an Inspection Session. */
export type InspectionSessionTabState =
  | (InspectionTabIdentity & {
      kind: "file";
      route: FileTabRoute;
      /** This Tab's inline `rows` windows, by `<pageId>/<blockIndex>`. */
      rows: Readonly<Record<string, DocumentRowsState>>;
      /** The one replaceable, page-local Preview Tool window. */
      preview: DocumentPreviewSlot | null;
    })
  | (InspectionTabIdentity & {
      kind: "run";
      route: RunTabRoute;
      /** Presentation state that follows this Tab across Panes and Editor Windows. */
      pinned: boolean;
      /** How its Profile's two lists read (#655 D1); absent, both folded. Presentation only. */
      profileDisclosure?: RunProfileDisclosure;
      /** Independent Results and Editor readings; follows this Tab across Panes and Windows. */
      evidenceViews?: RunEvidenceViews;
      /** The accepted Run, from acceptance; immutable once it ended (ADR-0180). */
      execution: QueryRunExecution;
      /** A succeeded Run's delivered Results; `null` before and for any other end. */
      run: QueryRun | null;
      /**
       * The Run Evidence the Run delivered (ADR-0181 decision 1): beside a
       * succeeded Run's Results (`run.evidence`, the same object), or alone
       * for a failed or canceled Run that left some; `null` before the Run
       * ended and when it left none (a planning failure, Worker loss, a
       * cancel before it started).
       */
      evidence: RunEvidence | null;
      /** Exact producer captured with this Run, independent of later Session state. */
      producer: WorkerPresentationBinding | null;
    });

/**
 * A Tab showing one Window-owned generation (ADR-0092).
 *
 * No `sessionId`: the Tab owns nothing native. `snapshot` is the Tab's own
 * copy, updated only while the generation is still running — once it ends the
 * copy is the Tab's record of that batch, and a later batch cannot touch it.
 */
export interface GenerationTabState {
  id: string;
  kind: "generation";
  jobId: string;
  snapshot: GenerationSnapshot;
}

/**
 * Whether a phase's unit count says anything.
 *
 * Native checkpoints `1 / 1` for every phase that has exactly one thing to do —
 * validation, admission, publishing — so a page that renders each checkpoint as
 * it arrives spends a third of its metric band on "1 / 1" for the last three
 * phases of every Open, and a local Parquet reader watches `60 / 60` become
 * `1 / 1` and reads it as a counter going backwards.
 */
export function phaseUnitsAreMeaningful(
  completedUnits: number,
  totalUnits: number | undefined,
): boolean {
  return totalUnits === undefined ? completedUnits > 0 : totalUnits > 1;
}

/**
 * A Tab holding one source Open before a Session exists (ADR-0116).
 *
 * No `sessionId`: publication is what mints one, and this Tab is what stands
 * in that slot until it does. `deadlineSeconds` is the native-dispatched Open budget in force
 * when the attempt began — the setting is `nextOpen`, so the binding value is
 * the one committed at start rather than whatever is committed while the page
 * renders.
 */
export interface OpeningTabState {
  id: string;
  kind: "opening";
  openRequestId: string;
  target: OpeningTarget;
  deadlineSeconds: number | null;
  heldPhaseUnits: OpeningPhaseUnits | null;
  failure: string | null;
}

/**
 * What an Open knows about its target when nothing asked it to know more —
 * the native pickers, whose dialog has not answered yet. Shared so the reducer's
 * fallback and the action seam's default cannot drift into two shapes.
 */
export const EMPTY_OPENING_TARGET: OpeningTarget = {
  sourceName: null,
  sourcePath: null,
  targetKind: null,
  remote: false,
  replay: null,
};

export type InspectionTabState = InspectionSessionTabState | GenerationTabState | OpeningTabState;

/** The Session a Tab references, or null for a Tab that references none. */
export function tabSessionId(tab: InspectionTabState | null | undefined): string | null {
  return tab && isSessionTab(tab) ? tab.sessionId : null;
}

/** Narrows to the Session-bound Tab kinds, which every Session lookup needs. */
export function isSessionTab(tab: InspectionTabState): tab is InspectionSessionTabState {
  return tab.kind === "file" || tab.kind === "run";
}

export interface InspectorPaneState {
  id: PaneId;
  tabIds: string[];
  activeTabId: string | null;
}

export interface WorkspaceEntryCollectionState {
  status: WorkspaceEntryLoadStatus;
  items: WorkspaceEntry[];
  nextCursor: string | null;
  truncated: boolean;
  error: string | null;
  requestId: string | null;
  requestedCursor: string | null;
  generation: number | null;
}

export interface WorkspaceRootState {
  root: WorkspaceRoot;
  removalRequestId: string | null;
  generation: number | null;
  collections: Record<string, WorkspaceEntryCollectionState>;
}

export interface InspectorWorkspaceState {
  /** Bounded presentation history; never another Session reference. */
  navigation: WorkspaceNavigationState;
  /** One Root at a time: opening a folder replaces whichever one is open. */
  workspaceRoot: WorkspaceRootState | null;
  sessions: Record<string, InspectionSessionState>;
  tabs: Record<string, InspectionTabState>;
  panes: Record<PaneId, InspectorPaneState>;
  layout: WorkspaceSplitNode;
  activePaneId: PaneId;
  mainActivePaneId: PaneId;
  editorWindows: Record<string, { layout: WorkspaceSplitNode; activePaneId: PaneId }>;
  /**
   * A Workspace Root is being chosen or mounted — discovery, not a source Open.
   *
   * It was called `opening` and meant "a source Open is running", which is how
   * its meaning changed under ADR-0117 without anyone noticing: source Opens
   * moved to `openAttempts`, keyed by request, and the flag was left behind
   * holding the one domain that has no Tab and no request of its own. Root
   * picking creates no Tab, so it needs a slot here; a source Open never
   * touches this one, and nothing here is admission authority for one.
   */
  rootSelectionInFlight: boolean;
  openAttempts: Record<string, WorkspaceOpenAttempt>;
  runningSessionIds: readonly string[];
  error: string | null;
  errorCategory: InspectorErrorCategory | null;
  /** Monotonic identifiers keep reducer-created layout deterministic. */
  nextPaneOrdinal: number;
  nextSplitOrdinal: number;
  nextTabOrdinal: number;
  /** Workspace-wide display sequence; survives Tab/Session/Root closure. */
  nextRunOrdinal: number;
  /**
   * The Run page view the reader last chose, and their address in each view
   * (ADR-0182 decision 2): the next Run Tab opens on it. Presentation only,
   * never persisted.
   */
  runPage: RunPageChoice;
}

export interface InspectionSessionSeed {
  overview: DocumentOverview;
  openedAt: string;
  route?: InspectionRoute;
  queryDraft?: string;
  runtimeMetrics?: RuntimeMetricsCapture;
}

export type SessionOpenPlacement =
  | "current"
  | "other-column"
  | { kind: "pane"; paneId: PaneId }
  | { kind: "other-column"; originPaneId: PaneId };

export function workspaceCollectionKey(
  parentEntryId: string | undefined,
): string {
  return parentEntryId === undefined
    ? ROOT_COLLECTION_KEY
    : `@entry:${parentEntryId}`;
}

export function createEmptyWorkspaceEntryCollection(): WorkspaceEntryCollectionState {
  return {
    status: "idle",
    items: [],
    nextCursor: null,
    truncated: false,
    error: null,
    requestId: null,
    requestedCursor: null,
    generation: null,
  };
}

export function getSessionState(
  state: InspectorWorkspaceState,
  sessionId: string,
): InspectionSessionState | null {
  return state.sessions[sessionId] ?? null;
}

export function getTabState(
  state: InspectorWorkspaceState,
  tabId: string,
): InspectionTabState | null {
  return state.tabs[tabId] ?? null;
}
