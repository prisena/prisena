import type {
  AvroFileEvidence,
  OrcFileEvidence,
  AvroBlock,
  AvroBlockDetail,
  AvroHeaderEvidence,
  InspectionAvroBlockDetailState,
  AvroSchemaNode,
  ColumnChunkPage,
  FileOverview,
  PaimonManifestEntryPage,
  PaimonManifestPage,
  FileTabRoute,
  GenerationSnapshot,
  InspectionRoute,
  InspectorErrorCategory,
  InspectorData,
  OpeningPhaseUnits,
  OpeningTarget,
  OrcColumn,
  BoundedPage,
  OrcSchemaNode,
  OrcStream,
  OrcStreamDetail,
  InspectionOrcStreamDetailState,
  OrcStripe,
  PaneId,
  ParquetPagePage,
  RetainedRun,
  QueryExecutionProgress,
  QuickLookState,
  RowGroup,
  RunTabRoute,
  SessionPresentationState,
  SessionResourceReportState,
  WorkerPresentationBinding,
  WorkspaceEntry,
  WorkspaceEntryLoadStatus,
  WorkspaceRoot,
  WorkspaceOpenAttempt,
  WorkspaceSplitNode,
} from "../types";
import type { PaimonCurrentRevisionState } from "./paimonCurrentRevisionState";
import type { PaimonOutlineStructureState } from "./paimonOutlineStructureState";
import type { IcebergRevisionState } from "./icebergRevisionState";
import type { DeltaRevisionState } from "./deltaRevisionState";
import type { HudiRevisionState } from "./hudiRevisionState";

const ROOT_COLLECTION_KEY = "@root";

export interface ScrollPosition {
  top: number;
  left: number;
}

export interface InspectionSessionMetadataState {
  /** Subject that owns the bounded Parquet windows below. */
  parquetSubjectKey: string | null;
  /** Subject that owns the bounded ORC/Avro windows below. */
  formatSubjectKey: string | null;
  rowGroups: RowGroup[];
  rowGroupOffset: number;
  rowGroupLimit: number;
  rowGroupTotal: number;
  /** Structural labels survive route-owned Column Chunk page replacement. */
  columnPaths: Record<number, string>;
  /** Retains only the currently reachable bounded Column Chunk page. */
  columnChunks: Record<number, ColumnChunkPage>;
  /** Retains only the currently reachable bounded physical Page window. */
  pages: Record<string, ParquetPagePage>;
  /** Small bounded cache populated only by explicit Outline disclosure. */
  outlinePages: Record<string, ParquetPagePage>;
  /**
   * Manifests of a Paimon Session's bound snapshot, and the entries of the
   * manifests it has opened. The Parquet windows above serve double duty as the
   * levels of whichever data file a Paimon Session has drilled into.
   */
  manifests: PaimonManifestPage | null;
  manifestEntries: Record<string, PaimonManifestEntryPage>;
  orcSchema: BoundedPage<OrcSchemaNode> | null;
  /**
   * The decoder's own file-level reading for the addressed subject.
   *
   * Held beside the listings rather than folded into an overview, because the
   * subject may be a Paimon data file — not a Target, so it has no Target
   * overview to fold into.
   */
  orcFileEvidence: OrcFileEvidence | null;
  orcStripes: BoundedPage<OrcStripe> | null;
  orcColumns: Record<number, BoundedPage<OrcColumn>>;
  orcStreams: Record<string, BoundedPage<OrcStream>>;
  orcStreamDetails: Record<string, OrcStreamDetail>;
  orcStreamDetail: InspectionOrcStreamDetailState | null;
  avroFileEvidence: AvroFileEvidence | null;
  avroHeader: AvroHeaderEvidence | null;
  avroSchema: BoundedPage<AvroSchemaNode> | null;
  avroBlocks: BoundedPage<AvroBlock> | null;
  avroBlockDetails: Record<number, AvroBlockDetail>;
  avroBlockDetail: InspectionAvroBlockDetailState | null;
}

/** One non-navigating physical Page inventory request owned by Outline. */
export interface InspectionOutlinePageRequest {
  requestId: string;
  subjectKey: string;
  rowGroup: number;
  column: number;
  offset: number;
  limit: number;
}

/** One non-navigating Column-path projection request owned by Outline. */
export interface InspectionOutlineColumnRequest {
  requestId: string;
  subjectKey: string;
  rowGroup: number;
  offset: number;
  limit: number;
}

export type InspectionSessionBusy =
  | "row-groups"
  | "columns"
  | "pages"
  | "manifests"
  | "outline-pages"
  | "preview"
  | "query"
  | null;

export type InspectionMetadataRequest =
  | {
      kind: "rowGroups";
      requestId: string;
      subjectKey: string;
      offset: number;
      limit: number;
    }
  | {
      kind: "columnChunks";
      requestId: string;
      subjectKey: string;
      rowGroup: number;
      offset: number;
      limit: number;
    }
  | {
      kind: "pages";
      requestId: string;
      route: InspectionRoute;
      rowGroup: number;
      column: number;
      offset: number;
      limit: number;
    }
  | {
      kind: "manifests";
      requestId: string;
      offset: number;
      limit: number;
    }
  | {
      kind: "manifestEntries";
      requestId: string;
      manifest: string;
      offset: number;
      limit: number;
    };

/**
 * What a Session with no picture asked for yet, and what a Tab with nothing
 * expanded has open (ADR-0087).
 *
 * Frozen and shared so a projection can hand the same object out every time
 * nothing has changed — a fresh `{}` per read would make every consumer see a
 * new account map on every render — and frozen because sharing a mutable
 * default is how one Session's fill silently becomes every Session's.
 */
export const EMPTY_QUICK_LOOK: Record<string, QuickLookState> = {};
export const EMPTY_QUICK_LOOK_EXPANDED: string[] = [];
/** What a Tab that has narrowed no picture is looking for (Phase 13). */
export const EMPTY_QUICK_LOOK_ROW_FILTER: Record<string, string> = {};
Object.freeze(EMPTY_QUICK_LOOK);
Object.freeze(EMPTY_QUICK_LOOK_EXPANDED);
Object.freeze(EMPTY_QUICK_LOOK_ROW_FILTER);

export interface InspectionSessionState {
  id: string;
  overview: FileOverview;
  /** Owner-held, producer-qualified private Session evidence. */
  pluginSessionState?: { readonly providerId: string; readonly value: unknown } | null;
  metadata: InspectionSessionMetadataState;
  queryDraft: string;
  latestRun: RetainedRun | null;
  /**
   * One bounded, zero-I/O Quick Look Account per requested subject, keyed by
   * `quickLookKey(request, fileReference)` (ADR-0087). Session state rather
   * than Tab state: the account is a projection of what this Session retained,
   * so it outlives every move inside it and dies with the Session's last Tab.
   */
  quickLook: Record<string, QuickLookState>;
  /** Immutable Session-owned Paimon account projection and bounded page windows. */
  paimonCurrentRevision: PaimonCurrentRevisionState;
  /** Route-independent, Session-owned child structure windows for Tab Outline. */
  paimonOutlineStructure: PaimonOutlineStructureState;
  /** Immutable Session-owned Iceberg revision account and bounded projections. */
  icebergRevision: IcebergRevisionState;
  deltaRevision: DeltaRevisionState;
  hudiRevision: HudiRevisionState;
  /** Admission and completion authority for route-owned metadata effects. */
  pendingMetadata: InspectionMetadataRequest | null;
  /** Independent from route-owned metadata so disclosure cannot swallow navigation. */
  pendingOutlineColumn: InspectionOutlineColumnRequest | null;
  /** Independent physical Page inventory request owned by Outline. */
  pendingOutlinePage: InspectionOutlinePageRequest | null;
  /** Retains the final Tab until the matching native close succeeds. */
  closeRequest: { requestId: string; tabId: string } | null;
  error: string | null;
  errorCategory: InspectorErrorCategory | null;
  openedAt: string;
  duplicateOrdinal: number;
  scrollByRoute: Record<string, ScrollPosition>;
  /** Safe Worker/epoch correlation from publication; null only for a producer-less Browser Mock or test seed. */
  worker: WorkerPresentationBinding | null;
  presentation: SessionPresentationState;
  resourceReport: SessionResourceReportState;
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
  /**
   * Quick Look subjects whose rows this Tab asked to see past the cap. Tab
   * state, not Session state: the cap is a reading posture rather than
   * evidence, so it survives every move within the Tab and dies with it.
   */
  quickLookExpanded: string[];
  /** The one node this Tab is pointing at, shared by the picture and Outline. */
  quickLookHover: string | null;
  /**
   * The text a target's picture is narrowed by, per unfiltered folded key
   * (Phase 13, V4).
   *
   * Tab state for the same reason the expansion is: which rows a reader is
   * looking for is a reading posture, so it survives every move within the Tab
   * and dies with it. The KEY is the route's own unfiltered subject, and the
   * VALUE is what the input holds — the filtered subject it names is what the
   * host then asks the Session for, so the account stays Session state and only
   * the ask is the Tab's. An entry is removed rather than emptied, because an
   * empty filter is not a narrower subject.
   */
  quickLookRowFilter: Record<string, string>;
}

/** The two Tab kinds that reference an Inspection Session. */
export type InspectionSessionTabState =
  | (InspectionTabIdentity & {
      kind: "file";
      route: FileTabRoute;
      /** Owner-held, producer-qualified private payload; only its plugin decodes it. */
      pluginFileState?: { readonly providerId: string; readonly value: unknown } | null;
      queryProgress?: QueryExecutionProgress;
      preview: InspectorData["preview"];
      /** One replaceable, route-local detail request for a physical Page. */
      pageDetail: InspectorData["pageDetail"];
    })
  | (InspectionTabIdentity & {
      kind: "run";
      route: RunTabRoute;
      /** Immutable frontend snapshot for this one successful execution. */
      run: RetainedRun;
      /** Exact producer captured with this Run, independent of later Session state. */
      producer: WorkerPresentationBinding | null;
      /** Plugin-owned offered page keys frozen for this exact successful Run. */
      offeredRunPageKeys: readonly string[] | null;
      preview: null;
      pageDetail: null;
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
}

export interface InspectionSessionSeed {
  overview: FileOverview;
  openedAt: string;
  metadata?: InspectionSessionMetadataState;
  route?: InspectionRoute;
  queryDraft?: string;
  latestRun?: RetainedRun | null;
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
