import type { Table } from "apache-arrow";
import type {
  FormatId,
  PluginManifest,
  TargetKind,
} from "./formats/frontend/manifests.generated";
import type { GeneratorController } from "./generator/useGenerator";
import type { NativeWorkspaceTabDrag } from "./workbench/nativeWorkspaceTabDrag";

export type InspectorErrorCategory =
  | "workspaceDiscovery"
  | "sourceOpen"
  | "metadata"
  | "preview"
  | "query"
  | "sessionLifecycle";

/**
 * The Data Type family a Format Adapter reports beside a rendered type label.
 *
 * These seven are the source identities the Semantic Mark Registry binds under
 * `storage.data-type` (`design/icon-system/bindings/storage.json`), and they
 * arrive from the Adapter as a typed fact: the Parquet crate classifies its own
 * type enum, and every preview classifies its Arrow type. Nothing on this side reads a label to decide; a family the payload does
 * not state decodes as `other`, which is a real mark rather than a guess.
 */
export type DataTypeFamily =
  | "number"
  | "text"
  | "temporal"
  | "boolean"
  | "nested"
  | "binary"
  | "other";

/**
 * Which kind of Inspection Target a Session resolved: a plugin manifest's
 * `targetKind` (`plugins/formats/<id>/plugin.json`). Every payload that can
 * describe more than one kind carries it. Never infer a target's kind from
 * which fields happen to be present, and never enumerate the kinds here.
 */
export type { TargetKind };

export type RemoteGuardStrength = "versionQualified" | "etagConditioned";

export type SourceAccess =
  | { kind: "local" }
  | {
      kind: "remote";
      connectionId: string;
      connectionName: string;
      connectionRevision: string;
      transport: "httpsSystemTrust" | "httpCleartext";
      guardStrength: RemoteGuardStrength;
      revisionFingerprint: string;
      httpWarning: boolean;
      targetRevisionId: string;
    };

export type RemoteReadOperation =
  | "parquetOpen"
  | "fileOpen"
  | "liveRead"
  | "query"
  | "mountedRootCheck"
  | "bucketDiscovery"
  | "bucketRegionResolution";

export type RemoteReadLimitingAxis =
  | "operationDeadline"
  | "logicalRequests"
  | "httpAttempts"
  | "admittedSourceBytes"
  | "wireBodyBytes"
  | "uniqueObjects"
  | "listPages"
  | "listItems"
  | "concurrency"
  | "rangeBytes";

/** Bounded operation evidence, never a request log or raw provider payload. */
export interface RemoteReadSummary {
  policyVersion: number;
  operation: RemoteReadOperation;
  outcome: "succeeded" | "failed";
  logicalRequests: number;
  httpAttempts: number;
  retries: number;
  throttlingRetries: number;
  admittedSourceBytes: number;
  wireBodyBytes: number;
  coalescingOverreadBytes: number;
  discardedLateBodyBytes: number;
  listPages: number;
  listItems: number;
  uniqueObjects: number;
  cacheHitRequests: number;
  cacheHitBytes: number;
  cacheMissRequests: number;
  cacheJoins: number;
  cacheInsertions: number;
  cacheEvictions: number;
  cacheBypasses: number;
  limitingAxis?: RemoteReadLimitingAxis;
  byteLimited: boolean;
  warnings: string[];
  omittedWarningCount: number;
}

export type RemoteSessionOperation =
  | "open"
  | "preview"
  | "pageDetail"
  | "query";

export type RemoteAvailabilityEffect =
  | "none"
  | "queryUnavailable"
  | "sessionLiveReadsUnavailable";

export type RemoteNextAction =
  | "retrySameRevision"
  | "openLatestRevision"
  | "reopenFromCurrentRoot"
  | "none";

export type RemoteOperationErrorCode =
  | "invalidScope"
  | "credentialUnavailable"
  | "credentialExpired"
  | "revoked"
  | "permissionDenied"
  | "endpointUnavailable"
  | "timeout"
  | "throttled"
  | "remoteRequestBudgetExceeded"
  | "remoteByteBudgetExceeded"
  | "remoteObjectBudgetExceeded"
  | "revisionGuardUnavailable"
  | "revisionGuardUnsupported"
  | "objectChanged"
  | "objectMissing"
  | "objectVersionUnavailable"
  | "snapshotExpired"
  | "queryInputUnavailable"
  | "notInValidatedClosure"
  | "rangeUnsupported"
  | "readOnlyViolation"
  | "transportPolicyRejected"
  | "protocolViolation"
  | "canceled"
  | "formatFailure"
  | "admissionFailed"
  | "queryFailed";

export interface RemoteOperationErrorEnvelope {
  code: RemoteOperationErrorCode;
  operation: RemoteSessionOperation;
  scope: string;
  availabilityEffect: RemoteAvailabilityEffect;
  nextAction: RemoteNextAction;
  remoteReadSummary?: RemoteReadSummary;
  safeMessage: string;
}

/**
 * Safe correlation from a Session Presentation Record to its Worker entry and
 * exact epoch (ADR-0145). It is not the Host Session Handle, selects no
 * dispatch target and only lets the frontend mark the Session lost when that
 * epoch ends.
 */
export interface WorkerPresentationBinding {
  workerGroupId: string;
  entryReference: string;
  epochReference: string;
}

/**
 * Whether a Worker resource report is from the live matching epoch, the final
 * retained observation after loss, or was never delivered. Missing data never
 * becomes zero.
 */
export type SessionResourceReportState = "current" | "lastReported" | "notReported";

export type SessionPresentationState =
  | { state: "live" }
  | {
      state: "lost";
      entryReference: string;
      epochReference: string;
      /** The directory revision that proved the epoch ended. */
      directoryRevision: string;
    };

/** What every Inspection Target can say about itself, whatever its kind. */
export interface InspectionTargetIdentity {
  sessionId: string;
  sourceName: string;
  sourcePath: string;
  sourceRevision: string;
  fileSize: number;
  modifiedAt: string;
  warnings: string[];
  /** Older browser fixtures may omit this; normalized native payloads never do. */
  sourceAccess?: SourceAccess;
  remoteReadSummary?: RemoteReadSummary;
  /** Every native publication carries it; only producer-less Browser Mock and test seeds omit it. */
  worker?: WorkerPresentationBinding;
}


/**
 * A bounded window over a sequence: where it starts, how wide it is, how long
 * the sequence is, and the items actually in hand. Nothing about it is any one
 * format's, so the name says what the shape is rather than which reader
 * happened to introduce it.
 */
export interface BoundedPage<T> {
  offset: number;
  limit: number;
  total: number;
  items: T[];
}

/**
 * What one Open published: the common identity plus the Inspection Document
 * (ADR-0155 decision 5) the one Workbench renderer presents. Every plugin
 * publishes one; the document is the Session's whole File presentation.
 */
export interface DocumentOverview extends InspectionTargetIdentity {
  targetKind: TargetKind;
  document: InspectionDocument;
}

export type OpenAttemptPhase =
  | "bindingRevision"
  | "capturingMetadata"
  | "capturingChildren"
  | "finalValidation"
  | "admission"
  | "publishing"
  | "canceling";

export interface OpenAttemptProgress {
  phase: OpenAttemptPhase;
  completedUnits: number;
  totalUnits?: number;
  cancelRequested: boolean;
  deadlineExceeded: boolean;
  sealed: boolean;
  elapsedMillis: number;
  retainedBytes: number;
  reservedRetainedBytes: number;
  workingBytes: number;
  accountedHighWaterBytes: number;
  /** Source bytes the capture read for metadata; `null` while the Worker reports no ledger. */
  metadataSourceReadBytes: number | null;
  witnessedSubjects: number;
  providerPaths: number;
  opaqueHandles: number;
  inFlightBlockingTasks: number;
  openSubjects: number;
  outstandingReservations: number;
}

export interface RemoteReadProgressCounter {
  completed: number;
  limit?: number;
}

/** Current bounded remote ledger state; never an event or per-object history. */
export interface RemoteReadProgress {
  policyVersion: number;
  operation: RemoteReadOperation;
  logicalRequests: RemoteReadProgressCounter;
  httpAttempts: RemoteReadProgressCounter;
  admittedSourceBytes: RemoteReadProgressCounter;
  wireBodyBytes: RemoteReadProgressCounter;
  objectsObserved: RemoteReadProgressCounter;
  listPages: RemoteReadProgressCounter;
  listItems: RemoteReadProgressCounter;
  retries: number;
  cacheHitRequests: number;
  cacheHitBytes: number;
  elapsedMillis: number;
  deadlineMillis: number;
}

export interface OpenAttemptSnapshot {
  openRequestId: string;
  /** Selected compiled producer; absent while the picker/recognition is pending. */
  plugin?: { pluginId: string; workerGroupId: string };
  status: "selecting" | "queued" | "running" | "canceling" | "succeeded" | "failed" | "canceled";
  progress: OpenAttemptProgress | null;
  queuePosition?: number;
  waitingMillis?: number;
  waitReason?: "readers" | "query";
  deadlineMillis?: number;
  sourceName?: string;
  remoteReadProgress?: RemoteReadProgress;
  failure?: string;
}

export type OpenAttemptCancelRequest =
  | "idle"
  | "requesting"
  | "accepted"
  | "rejected";

/** Renderer-owned projection of one correlation-bound native Open Attempt. */
export interface WorkspaceOpenAttempt {
  openRequestId: string;
  snapshot: OpenAttemptSnapshot | null;
  cancelRequest: OpenAttemptCancelRequest;
  closeRequested?: boolean;
}

/**
 * How to ask for the same source again after a failed Open.
 *
 * Display hints cannot carry this: a name and a kind say *what* was being
 * opened, never *who* can open it. Each variant is exactly the arguments its
 * own command already takes, so a Retry re-enters the seam that failed rather
 * than a second one that would have to re-derive the same authority. A native
 * picker has nothing to replay — the dialog *is* the request — so its Open
 * carries `null` and its failed Tab offers no Retry rather than a Retry that
 * would silently reopen the picker on a different file.
 */
export type OpeningReplay =
  | {
      kind: "workspaceEntry";
      rootId: string;
      entryId: string;
      mode: WorkspaceEntryActivationOptions["mode"];
      openToSide: boolean;
      query?: "selectAll";
    }
  | { kind: "latestRevision"; sourceTabId: string; placement: "current" | "other-column" }
  | { kind: "generatedTarget"; jobId: string; outputId: string };

/**
 * The last phase count that said something, held against the request itself.
 *
 * ADR-0116 refuses to spend the metric band on a count that is trivially
 * satisfied. That rule needs a memory — the count to keep showing once the
 * meaningless ones start arriving — and the memory belongs to the request, not
 * to the page: the Opening page renders only while its Tab is its Pane's active
 * Tab, and the same ADR made Tab and Pane moves legal during an Open. A memory
 * whose lifetime is a component mount is dropped by exactly the gesture the ADR
 * set out to allow, and comes back as the `1 / 1` the rule bans.
 */
export interface OpeningPhaseUnits {
  completedUnits: number;
  totalUnits: number | null;
}

/** Display hints only; neither a source authority nor a bound Revision. */
export interface OpeningTarget {
  sourceName: string | null;
  /**
   * Where the source sits, when the surface that asked already knew. Two
   * `part-00000.parquet` under different prefixes are one page without it, and
   * a failed Open states a native reason with nothing to attach it to.
   */
  sourcePath: string | null;
  targetKind: TargetKind | null;
  /**
   * Whether this Open reads a remote source.
   *
   * Declared by the caller rather than derived from the first snapshot's
   * `remoteReadProgress`: that field arrives late, so a page keyed on it draws
   * the local reading set first and then swaps both the metric band's shape and
   * the leading claim's quantity part-way through the same read.
   */
  remote: boolean;
  replay: OpeningReplay | null;
}

export interface ResultColumn {
  name: string;
  type: string;
  typeFamily: DataTypeFamily;
}

export interface ArrowBatchSummary {
  id: string;
  partition: number;
  sequence: number;
  rows: number;
  columns: number;
  logicalBytes: number;
  allocationBytes: number;
  nullCount: number;
  schemaFingerprint: string;
  layoutSignature: string;
}

export type PlanPhaseFamily = "logical" | "physical" | "runtime";
export type PlanCompleteness = "complete" | "truncated";

export interface PlanProducer {
  namespace: string;
  engineVersion: string;
}

export interface PlanEvidenceLimits {
  maxArtifacts: number;
  maxRawBytes: number;
  maxNodes: number;
  maxEdges: number;
  maxNodeKindBytes: number;
  maxNodeLabelBytes: number;
  maxAttributesPerNode: number;
  maxAttributeNameBytes: number;
  maxAttributeValueBytes: number;
  maxMetricsPerNode: number;
  maxMetricNameBytes: number;
  maxMetricValueBytes: number;
  maxMetricLabels: number;
  maxMetricLabelNameBytes: number;
  maxMetricLabelValueBytes: number;
  maxWarningsPerScope: number;
}

export interface PlanPhase {
  nativeId: string;
  nativeName: string;
  order: number;
  family: PlanPhaseFamily;
}

export interface RawPlanEvidence {
  mediaType: "text/plain";
  text: string;
  authoritative: true;
  completeness: PlanCompleteness;
  originalBytes: number;
  capturedBytes: number;
}

export interface PlanNodeAttribute {
  name: string;
  value: string;
}

export interface PlanMetricLabel {
  name: string;
  value: string;
}

export type PlanMetricUnit =
  | "rows"
  | "bytes"
  | "nanoseconds"
  | "count"
  | "timestamp"
  | "ratio"
  | "native";

export interface RunMetric {
  name: string;
  value: string;
  unit: PlanMetricUnit;
  mode: "actual";
  scope: "operator" | "operatorPartition";
  aggregation: "engineDefined";
  partition?: number;
  labels: PlanMetricLabel[];
}

export interface PlanProjectionNode {
  id: string;
  nativeKind: string;
  nativeLabel: string;
  attributes: PlanNodeAttribute[];
  metrics: RunMetric[];
}

export interface PlanProjectionEdge {
  source: string;
  target: string;
  kind: "input";
}

export interface PlanProjection {
  schema: {
    name: "prisena.operator-graph";
    version: 1;
  };
  derivedFrom: string;
  completeness: PlanCompleteness;
  roots: string[];
  nodes: PlanProjectionNode[];
  edges: PlanProjectionEdge[];
  warnings: string[];
}

export interface PlanArtifact {
  artifactId: string;
  phase: PlanPhase;
  executionBinding: "planOnly" | "sameExecutionInstance";
  availability: "available";
  raw: RawPlanEvidence;
  projections: PlanProjection[];
  warnings: string[];
}

export type PlanEvidenceDiagnostic =
  | { code: "invalidStructuredEnvelope" }
  | { code: "invalidPlanLimits" }
  | { code: "lossyStructuredEnvelope" }
  | { code: "droppedArtifact"; artifactIndex: number }
  | { code: "lossyArtifact"; artifactIndex: number }
  | {
      code: "droppedProjection";
      artifactIndex: number;
      projectionIndex: number;
    }
  | {
      code: "lossyProjection";
      artifactIndex: number;
      projectionIndex: number;
    }
  | { code: "noReadablePlanEvidence" };

/**
 * Normalized frontend plan contract. `origin` and `contract` are assigned by
 * src/api.ts (or an explicit browser fixture); all other fields mirror the
 * versioned native payload.
 */
export interface PlanEvidence {
  schemaVersion: 1;
  origin: "native" | "browserMock";
  contract: "structured" | "legacyText" | "unavailable";
  producer: PlanProducer;
  limits: PlanEvidenceLimits | null;
  artifacts: PlanArtifact[];
  warnings: string[];
  /** Frontend validation outcomes; never backend capture evidence. */
  normalizationDiagnostics?: PlanEvidenceDiagnostic[];
}

/**
 * What a Run read. A Run Tab is decoupled from the Session that produced it, so
 * the Run names its own Target Revision rather than borrowing one (ADR-0027).
 */
export interface RunTargetBinding {
  targetKind: TargetKind;
  sourceName: string;
  sourceRevision: string;
  sourceAccess?: SourceAccess;
}

/** What bounded the retained rows of one Query Run, as its Worker reported. */
export interface QueryRunCoverage {
  totalRows: number;
  retainedRows: number;
  totalBatches: number;
  retainedBatchSummaries: number;
  rowLimit: number;
  cellCharacterLimit: number;
  truncatedCells: number;
  payloadLimitBytes: number;
  /** More rows were produced than the row bound retains. */
  rowLimited: boolean;
  /** Rows were dropped at the encoded payload bound. */
  byteLimited: boolean;
}

/** One engine configuration entry the executing Worker observed. */
export interface ObservedEngineOption {
  key: string;
  value: string | null;
  description: string;
}

/**
 * One immutable Query Run, the same for every plugin (ADR-0155): the
 * Workbench's envelope facts, the engine evidence the Worker restated in the
 * result header, and the retained rows as an Arrow table. A Run is renderable
 * after its Worker or Session is gone and holds no live lease.
 */
export interface QueryRun {
  readonly runId: string;
  readonly status: "completed";
  readonly durationMs: number;
  readonly sql: string;
  readonly targetBinding: RunTargetBinding | null;
  /** The producing plugin; null for a producer-less Browser Mock or test Session. */
  readonly providerId: string | null;
  readonly engineVersion: string;
  readonly planEvidence: PlanEvidence;
  readonly columns: readonly ResultColumn[];
  readonly batches: readonly ArrowBatchSummary[];
  readonly totalRows: number;
  readonly totalBatches: number;
  readonly coverage: QueryRunCoverage;
  readonly observedEngineOptions: readonly ObservedEngineOption[];
  /** The retained rows; `table.numRows === coverage.retainedRows`. */
  readonly table: Table;
  /** Exact encoded result size; unknown for unmeasured fixtures. */
  readonly encodedPayloadBytes?: number;
  readonly remoteReadSummary?: RemoteReadSummary;
}

// ---------------------------------------------------------------------------
// Inspection Document (ADR-0155 decision 5)
//
// The format-neutral account a plugin publishes of one Session: an outline
// tree and pages of typed blocks, rendered by the one Document renderer. The
// Rust definition in `prisena-model` (`document.rs`) is authoritative; these
// types mirror it and `src/formats/frontend/documentModel.ts` decodes every
// payload against the same bounds. Values are evidence: text, paths and
// revisions are shown verbatim.
// ---------------------------------------------------------------------------

/** A plugin Function the Workbench may call with the Session's handle. */
export interface DocumentOperationRef {
  readonly functionId: string;
  readonly request: Readonly<Record<string, unknown>>;
}

/**
 * A page the document does not list: its route id, what to call it before it
 * is projected, and the operation returning it whole. A retained projection
 * reads no source; a live read runs only when the reader opens the page.
 */
export interface DocumentPageDescriptor {
  readonly id: string;
  readonly title: string;
  readonly breadcrumbs: readonly string[];
  readonly load: DocumentOperationRef;
}

/** Where a link value leads. */
export type DocumentLinkTarget =
  /** A page the document lists. */
  | { readonly kind: "page"; readonly pageId: string }
  /** A page the document does not list. */
  | { readonly kind: "deferredPage"; readonly page: DocumentPageDescriptor }
  /** One window of a live read, read into the File Tab's Preview Tool. */
  | { readonly kind: "rows"; readonly operation: DocumentOperationRef };

export type DocumentValue =
  | { readonly kind: "text"; readonly value: string }
  | { readonly kind: "number"; readonly value: number }
  | { readonly kind: "bytes"; readonly value: number }
  /** Milliseconds. */
  | { readonly kind: "duration"; readonly value: number }
  /** RFC 3339 as the source reported it. */
  | { readonly kind: "timestamp"; readonly value: string }
  | { readonly kind: "boolean"; readonly value: boolean }
  | { readonly kind: "path"; readonly value: string }
  | { readonly kind: "revision"; readonly value: string }
  | { readonly kind: "link"; readonly label: string; readonly target: DocumentLinkTarget }
  | { readonly kind: "absent"; readonly reason: string };

export type DocumentValueKind = Exclude<DocumentValue["kind"], "absent">;

export interface DocumentTableColumn {
  readonly id: string;
  readonly label: string;
  readonly kind: DocumentValueKind;
}

export interface DocumentTreeNode {
  readonly label: string;
  readonly value?: DocumentValue;
  readonly children: readonly DocumentTreeNode[];
}

export type DocumentBadgeTone = "neutral" | "info" | "success" | "warning" | "danger";

/**
 * The Workbench Tool that presents a block: the Evidence Tool's compact
 * ledger (besides the page), the Preview Tool's one rows window or the
 * Physical entries Tool (instead of the page), or the page alone.
 */
export type DocumentBlockTool = "evidence" | "preview" | "physical" | "none";

export type DocumentBlock = (
  | {
      readonly type: "keyValues";
      readonly title?: string;
      readonly rows: readonly { readonly label: string; readonly value: DocumentValue }[];
    }
  | {
      readonly type: "table";
      readonly title?: string;
      readonly columns: readonly DocumentTableColumn[];
      readonly rows: readonly (readonly DocumentValue[])[];
      /** The population position of the first row; 0 when absent. */
      readonly offset?: number;
      /** The whole population when the rows are a window of it. */
      readonly total?: number;
      /** The operation returning this page again with the next window. */
      readonly more?: DocumentOperationRef;
      /** The operation returning this page again with the previous window. */
      readonly previous?: DocumentOperationRef;
    }
  | { readonly type: "tree"; readonly title?: string; readonly root: DocumentTreeNode }
  | { readonly type: "code"; readonly title?: string; readonly language: string; readonly text: string }
  | {
      readonly type: "badges";
      readonly items: readonly { readonly label: string; readonly tone: DocumentBadgeTone }[];
    }
  | { readonly type: "warnings"; readonly items: readonly string[] }
  | {
      readonly type: "rows";
      readonly title?: string;
      /** A live read returning one `prisena-document-rows-v1` frame per window. */
      readonly operation: DocumentOperationRef;
      readonly columnsHint?: readonly DocumentTableColumn[];
    }
  /** Rendered only by a renderer the producer's frontend declares for `kind`. */
  | { readonly type: "custom"; readonly kind: string; readonly payload: unknown }
) & {
  /** The declared Tool; `documentBlockTool` resolves the default. */
  readonly tool?: DocumentBlockTool;
};

export interface DocumentPage {
  readonly id: string;
  readonly title: string;
  /** The trail from the target to this page, ending with its own crumb. */
  readonly breadcrumbs: readonly string[];
  readonly blocks: readonly DocumentBlock[];
  /** A deferred page's retained projection; its blocks arrive through it. */
  readonly load?: DocumentOperationRef;
}

export interface DocumentOutlineNode {
  readonly id: string;
  readonly label: string;
  /** The listed page this node opens. */
  readonly pageId?: string;
  /** A page the document does not list, opened as a deferred page. */
  readonly deferredPage?: DocumentPageDescriptor;
  readonly count?: number;
  readonly children: readonly DocumentOutlineNode[];
  /** Children listed lazily, only when the reader asks the Outline for them. */
  readonly more?: DocumentOperationRef;
}

export interface InspectionDocument {
  readonly schemaVersion: "prisena-inspection-document-v1";
  readonly title: string;
  readonly outline: readonly DocumentOutlineNode[];
  /** The first page is the Session's landing page. */
  readonly pages: readonly DocumentPage[];
}

/** Lazily listed outline children (`prisena-document-outline-v1`). */
export interface DocumentOutlineListing {
  readonly nodes: readonly DocumentOutlineNode[];
  readonly more: DocumentOperationRef | null;
}

/** One per-row fact beside a rows window, absent where unproven. */
export interface DocumentRowsAnnotation {
  readonly id: string;
  readonly label: string;
  readonly values: readonly (number | null)[];
}

/** One window of a `rows` block, decoded from its tabular frame. */
export interface DocumentRowsWindow {
  readonly evidenceOrigin: "native" | "browserMock";
  readonly offset: number;
  readonly limit: number;
  /** The whole row population, when the plugin knows it exactly. */
  readonly total: number | null;
  readonly columns: readonly ResultColumn[];
  readonly table: Table;
  readonly capturedColumns: number;
  readonly totalColumns: number;
  readonly byteLimited: boolean;
  readonly cellCharacterLimit: number;
  readonly truncatedCells: number;
  /** Metadata columns beside the rows, one value per retained row. */
  readonly annotations: readonly DocumentRowsAnnotation[];
  readonly notes: readonly string[];
  readonly warnings: readonly string[];
}

/**
 * A page as its Session projected it so far. A reload keeps the page it
 * replaces visible, so a table's next window never blanks the page it pages.
 */
export type DocumentPageState =
  | { readonly status: "loading"; readonly requestId: string; readonly page: DocumentPage | null }
  | { readonly status: "loaded"; readonly page: DocumentPage }
  | {
      readonly status: "failed";
      readonly requestId: string;
      readonly error: string;
      readonly page: DocumentPage | null;
    };

/** The lazily listed children of one outline node, as far as the reader asked. */
export interface DocumentOutlineChildren {
  readonly status: "loading" | "loaded" | "failed";
  readonly requestId: string | null;
  readonly nodes: readonly DocumentOutlineNode[];
  /** The next listing, when more children remain unlisted. */
  readonly more: DocumentOperationRef | null;
  /** The Session's listing bound stopped this node's listing. */
  readonly truncated: boolean;
  readonly error: string | null;
}

/** One File Tab's window of one `rows` block, or of its Preview Tool. */
export interface DocumentRowsState {
  readonly requestId: string;
  readonly offset: number;
  readonly limit: number;
  readonly loading: boolean;
  readonly data: DocumentRowsWindow | null;
  readonly error: string | null;
}

/**
 * The File Tab's one replaceable Preview Tool window: the rows of one page's
 * `preview` block or of one `rows` link on it. Route-local: navigating to
 * another page clears it.
 */
export interface DocumentPreviewSlot {
  readonly pageId: string;
  readonly title: string;
  readonly operation: DocumentOperationRef;
  readonly rows: DocumentRowsState;
}

/** What the Document renderer, Tools and projections read for one Tab. */
export interface DocumentSessionView {
  readonly overview: DocumentOverview;
  /** Pages projected so far, by page id; Session evidence. */
  readonly pages: Readonly<Record<string, DocumentPageState>>;
  /** Deferred pages the Session opened through links, by page id. */
  readonly descriptors: Readonly<Record<string, DocumentPageDescriptor>>;
  /** Lazily listed outline children, by outline node id. */
  readonly outline: Readonly<Record<string, DocumentOutlineChildren>>;
  /** This File Tab's inline `rows` windows, by `<pageId>/<blockIndex>`. */
  readonly rows: Readonly<Record<string, DocumentRowsState>>;
  /** This File Tab's Preview Tool window. */
  readonly preview: DocumentPreviewSlot | null;
}

/** Where a Preview Tool window reads from on its page. */
export type DocumentPreviewSource =
  | { readonly kind: "block"; readonly blockIndex: number }
  | { readonly kind: "link"; readonly operation: DocumentOperationRef; readonly title: string };

/** A Session's one in-flight native activity a Tab is waiting on. */
export type SessionBusy =
  | "opening"
  | "page"
  | "outline"
  | "rows"
  | "preview"
  | "query"
  | null;

export interface SessionUiState {
  queryDraft: string;
  busy: SessionBusy;
  error: string | null;
  errorCategory: InspectorErrorCategory | null;
}

/** What a File or Run Tab can do with its Session, whatever its format. */
export interface SessionActions {
  updateQueryDraft(sql: string): void;
  runQuery(sql: string): Promise<void>;
  /** Cancel only the unfinished Query owned by this File Tab. */
  cancelQuery?(): Promise<void>;
  /**
   * Project one page again (its Retry, or the explicit read of a page whose
   * load is a live read), or, with a table's block index, the page its
   * `more` or `previous` operation returns.
   */
  loadDocumentPage(
    pageId: string,
    paging?: { readonly blockIndex: number; readonly direction: "more" | "previous" },
  ): Promise<void>;
  /** Follow one link from a page: open a page, or read a rows link into the Preview Tool. */
  openDocumentLink(fromPageId: string, target: DocumentLinkTarget, label: string): void;
  /** Read one window of an inline `rows` block into this File Tab. */
  loadDocumentRows(pageId: string, blockIndex: number, offset: number): Promise<void>;
  /** Read one window of a page's `preview` rows or `rows` link into the Preview Tool. */
  readPreview(pageId: string, source: DocumentPreviewSource, offset: number): Promise<void>;
  dismissPreview(): void;
  /** List (more of) an outline node's children. */
  loadOutlineChildren(nodeId: string): Promise<void>;
  /** A custom block renderer's retained projection of one of the producer's Functions. */
  projectDocument(operation: DocumentOperationRef): Promise<unknown>;
  /** A custom block renderer's Arrow window of one of the producer's live reads. */
  readDocumentRows(operation: DocumentOperationRef, offset: number, limit: number): Promise<DocumentRowsWindow>;
}

export type PaneId = string;

export type WorkspaceRootKind = "localDirectory" | "objectStore";

/** The Connection an object-store Root was mounted under; never a credential. */
export interface WorkspaceRootRemoteFacts {
  mountId: string;
  connectionId: string;
  connectionName: string;
  connectionRevision: string;
  transport: "httpsSystemTrust" | "httpCleartext";
}

/** Window-owned test-data generation. IDs authorize native operations; paths are display-only. */
export type GenerationScaleFactor = "0.001" | "0.01" | "0.1" | "1";
export type GenerationTable = "region" | "nation" | "supplier" | "customer" | "part" | "partsupp" | "orders" | "lineitem";
/** The formats whose plugin manifests declare a Generator contribution. */
export type GenerationFormat = Extract<
  PluginManifest,
  { readonly generator: { readonly entry: string } }
>["formatId"];
export type GenerationPhase = "preparing" | "generating" | "finalizing" | "completed" | "canceling" | "canceled" | "failed";
export type GenerationDestination =
  | { kind: "workspace"; rootId: string }
  | { kind: "selected"; directoryId: string };
export interface GenerationDirectory { directoryId: string; displayPath: string }
/** One format's writer options: the scalar fields its Generator contribution declares. */
export type GenerationOptionValues = Record<string, string | number | boolean>;
/**
 * Writer options by Generate format. Each entry belongs to that format's
 * selected Generator contribution, which alone knows its precise shape.
 */
export type GenerationFormatOptions = Partial<Record<GenerationFormat, GenerationOptionValues>>;
export interface GenerationRequest {
  destination: GenerationDestination;
  directoryName: string;
  scaleFactor: GenerationScaleFactor;
  tables: GenerationTable[];
  formats: GenerationFormat[];
  formatOptions: GenerationFormatOptions;
}
export type GenerationErrorCode = "invalidRequest" | "busy" | "directoryUnavailable" | "destinationChanged" | "nameConflict" | "runtimeUnavailable" | "writeFailed" | "canceled" | "cleanupFailed" | "notFound";
export interface GenerationFailure { code: GenerationErrorCode; message: string }
export interface GeneratedOutput {
  outputId: string;
  table: GenerationTable;
  format: GenerationFormat;
  rowCount: number;
  bytes: number;
  displayPath: string;
  targetKind: TargetKind;
}
export interface GenerationSnapshot {
  jobId: string;
  /** Frozen compiled frontend producer for an accepted plugin generation. */
  plugin?: { pluginId: string; workerGroupId: string };
  phase: GenerationPhase;
  scaleFactor: GenerationScaleFactor;
  tables: GenerationTable[];
  formats: GenerationFormat[];
  formatOptions: GenerationFormatOptions;
  directoryName: string;
  destinationDisplayPath: string;
  currentTable: GenerationTable | null;
  currentFormat: GenerationFormat | null;
  rowsWritten: number;
  completedOutputs: number;
  totalOutputs: number;
  outputs: GeneratedOutput[];
  error: GenerationFailure | null;
}

/** A discovery boundary. It never owns an Inspection Session or evidence. */
export interface WorkspaceRoot {
  kind: WorkspaceRootKind;
  rootId: string;
  displayName: string;
  displayPath: string;
  /** Present only for an object-store Root. */
  remote?: WorkspaceRootRemoteFacts;
}

export type WorkspaceStructuralKind = "directory" | "file";
/** A recognized Workspace entry names the format a selected plugin recognized it as. */
export type WorkspaceCandidateKind = FormatId;
export type WorkspaceEntryRecognition =
  | { status: "checking" }
  | { status: "candidate"; targetKind: WorkspaceCandidateKind }
  | { status: "notTarget" }
  | { status: "unavailable"; code: string; retryable: boolean };

/** Opaque, read-only discovery reference returned by a Workspace Root. */
export interface WorkspaceEntry {
  entryId: string;
  parentEntryId?: string;
  structuralKind: WorkspaceStructuralKind;
  recognition: WorkspaceEntryRecognition;
  name: string;
  relativeDisplayPath: string;
}

export interface WorkspaceEntryPage {
  rootId: string;
  parentEntryId?: string;
  generation: number;
  items: WorkspaceEntry[];
  nextCursor?: string;
  truncated: boolean;
}

export interface WorkspaceEntryRecognitionBatch {
  rootId: string;
  generation: number;
  items: WorkspaceEntry[];
  remaining: number;
}

export type WorkspaceActivation =
  | {
      kind: "existing";
      sessionIds: string[];
      sourceRevision: string;
    }
  | { kind: "opened"; overview: DocumentOverview };

export type WorkspaceEntryLoadStatus =
  | "idle"
  | "loading"
  | "loaded"
  | "error";

export interface WorkspaceEntryCollectionBinding {
  status: WorkspaceEntryLoadStatus;
  items: WorkspaceEntryBinding[];
  nextCursor?: string;
  truncated: boolean;
  error: string | null;
}

export interface WorkspaceEntryBinding extends WorkspaceEntry {
  /** Direct children for any directory. */
  children: WorkspaceEntryCollectionBinding | null;
}

export interface WorkspaceRootBinding extends WorkspaceRoot {
  removing: boolean;
  entries: WorkspaceEntryCollectionBinding;
}

export interface WorkspaceEntryActivationOptions {
  mode: "focusOrOpen" | "fresh";
  /** Captured when the action starts so an async completion cannot drift panes. */
  targetPaneId: PaneId;
  /** Opening to the other column always performs a fresh native read. */
  openToSide?: boolean;
  /** Execute one SELECT * Run after this exact source has opened or been resolved. */
  query?: "selectAll";
}

/** The document's landing page, whatever its id. */
export interface DocumentLandingRoute {
  page: "overview";
}

/**
 * One other page of a Session's Inspection Document, listed or deferred, by
 * its document id.
 */
export interface DocumentPageRoute {
  page: "document";
  pageId: string;
}

/** A target's File Route: one page of its Session's Inspection Document. */
export type FileRoute = { kind: TargetKind; page: DocumentLandingRoute | DocumentPageRoute };

export type RunRoutePage =
  | "summary"
  | "plans"
  | "results"
  | "arrow";

export type InspectionRoute =
  | { root: "file"; file: FileRoute }
  /**
   * What the Session is bound to, and how that binding was computed (ADR-0109).
   *
   * A root rather than a page under `file` because it is not a reading of the
   * target's structure: the same page answers for every target kind, and
   * its subject is the Revision string itself — a Session-scoped fact the
   * identity bar already prints and nothing else explains.
   */
  | { root: "revision" }
  | { root: "query" }
  | { root: "run"; page: RunRoutePage };

export interface InspectionSessionReference {
  sessionId: string;
  targetKind: TargetKind;
  sourceName: string;
  sourcePath: string;
  sourceRevision: string;
  fileSize: number;
  modifiedAt: string;
  openedAt: string;
  duplicateOrdinal: number;
  /** Live, or lost once the directory proved this Session's Worker epoch ended. */
  presentation: SessionPresentationState;
  resourceReport: SessionResourceReportState;
}

export type FileTabRoute = Exclude<InspectionRoute, { root: "run" }>;
export type RunTabRoute = Extract<InspectionRoute, { root: "run" }>;

/** Accepted query input and a Window-local monotonic clock, not engine progress. */
export interface QueryExecutionProgress {
  /** The submitted statement, independent of later edits to the SQL draft. */
  sql: string | null;
  /** performance.now() at acceptance; null if only lifecycle status is known. */
  startedAtMillis: number | null;
  /** One local attempt identity fences late status and result callbacks. */
  attemptId?: string;
  /** Exact native state, without a synthetic percentage or ETA. */
  reading?: QueryExecutionReading;
  /** Intent is visible before the host has acknowledged cancellation. */
  cancelRequested?: boolean;
}

export interface QueryExecutionReading {
  state: "unseen" | "queued" | "running" | "awaitingCredentials" | "canceling";
  phase: string | null;
  completed: string | null;
  total: string | null;
}

export type InspectionTabBinding = InspectionSessionReference & {
  hasError: boolean;
  closing: boolean;
} & (
  | {
      tabId: string;
      kind: "file";
      route: FileTabRoute;
      /** The Session's producer; only that plugin labels and presents this Tab. */
      producer: WorkerPresentationBinding | null;
      /** Present only while this File Tab owns an executing query. */
      queryProgress?: QueryExecutionProgress;
    }
  | {
      tabId: string;
      kind: "run";
      route: RunTabRoute;
      runId: string;
      /** Exact producer retained by this immutable Run Tab. */
      producer: WorkerPresentationBinding | null;
    }
);

/**
 * A Window-owned test-data generation shown as its own Tab (ADR-0092).
 *
 * It references no Inspection Session: the Tab holds its own copy of the
 * bounded generation snapshot, the way a Run Tab holds one immutable
 * `QueryRun`. The copy keeps following the live generation until it ends
 * and is frozen from then on, so a later batch never rewrites an older Tab.
 */
export interface GenerationTabBinding {
  tabId: string;
  kind: "generation";
  jobId: string;
  snapshot: GenerationSnapshot;
  /** A failed generation is this Tab's error; nothing else can set one. */
  hasError: boolean;
  /** A generation Tab releases no native Session, so it never waits to close. */
  closing: false;
}

/** A source Open is not a Session until native publication succeeds. */
export interface OpeningTabBinding {
  tabId: string;
  kind: "opening";
  openRequestId: string;
  target: OpeningTarget;
  attempt: WorkspaceOpenAttempt | null;
  /**
   * The Open deadline native froze for this attempt at dispatch, in seconds.
   *
   * Reported by the snapshot rather than read from settings while rendering:
   * the setting is `nextOpen`, and a request can wait in the queue across an
   * edit, so the renderer inferring it from the current document would state a
   * bound native is not running under (ADR-0117). `null` until the first
   * snapshot that carries one — a queued request has no frozen policy yet —
   * which keeps elapsed a bare reading rather than one over a guessed whole.
   */
  deadlineSeconds: number | null;
  /** The held phase reading, or `null` before any count has meant something. */
  heldPhaseUnits: OpeningPhaseUnits | null;
  /**
   * Whether this Open can still be asked to stop.
   *
   * Derived once here so the page's own action and the Tab's ✕ cannot disagree
   * with the reducer about it — three separate expressions keyed on
   * `snapshot.status` are how both controls came to be dead for the whole
   * pre-first-poll window while the ✕ still announced itself as "Cancel".
   */
  cancellable: boolean;
  failure: string | null;
  hasError: boolean;
  closing: boolean;
}

export type WorkspaceTabBinding = InspectionTabBinding | GenerationTabBinding | OpeningTabBinding;

export interface InspectionSessionBinding {
  tab: InspectionTabBinding;
  route: InspectionRoute;
  /** The Session's document, its projected pages and this Tab's windows. */
  document: DocumentSessionView;
  /** Run Tab-owned immutable content, separate from Session evidence. */
  runSnapshot?: QueryRun | null;
  /** The Run pages this Run's own evidence offers. */
  runPages?: readonly RunRoutePage[] | null;
  /** The frozen producer. */
  producer?: WorkerPresentationBinding | null;
  /** Session-owned latest successful Run; distinct from a Run Tab's snapshot. */
  latestRun: QueryRun | null;
  ui: SessionUiState;
  actions: SessionActions;
}

export interface WorkspacePaneBinding {
  id: PaneId;
  tabs: WorkspaceTabBinding[];
  activeTabId: string | null;
  /** The active Tab's Session, when the active Tab is a File or Run Tab. */
  activeSession: InspectionSessionBinding | null;
  /** The active Tab itself, when it is a generation Tab. Never both. */
  activeGeneration: GenerationTabBinding | null;
}

export type WorkspaceSplitDirection = "up" | "down" | "left" | "right";

export type WorkspaceSplitNode =
  | { kind: "pane"; paneId: PaneId }
  | {
      kind: "split";
      id: string;
      orientation: "horizontal" | "vertical";
      ratio: number;
      first: WorkspaceSplitNode;
      second: WorkspaceSplitNode;
    };

/**
 * What an Open command needs to know about the window it was invoked from.
 * The Workspace owner runs every action, so an Editor Window's Command Center
 * states its own native window label and the native picker presents its sheet
 * there instead of on the owner (ADR-0121). Omitted, and in the Browser Mock,
 * the shell falls back to the calling window.
 */
export interface SourceOpenPresentation {
  presentingWindow?: string;
}

export interface InspectorWorkspaceActions {
  /** One drag transaction owner shared by this Workspace's presentation windows. */
  nativeTabDrag?: NativeWorkspaceTabDrag;
  openFormat(formatId: FormatId, options?: SourceOpenPresentation): Promise<void>;
  /** The picker entry point; the Explorer's is `activateWorkspaceEntry`. */
  openFile(options?: SourceOpenPresentation): Promise<void>;
  openGeneratedTarget(jobId: string, outputId: string): Promise<void>;
  /**
   * Show one generation as a Tab in the active Pane. A Tab already showing
   * that job is activated rather than duplicated.
   */
  openGenerationTab(snapshot: GenerationSnapshot): void;
  pickWorkspaceRoot(): Promise<void>;
  loadWorkspaceEntries(
    rootId: string,
    parentEntryId?: string,
    cursor?: string,
  ): Promise<void>;
  activateWorkspaceEntry(
    rootId: string,
    entryId: string,
    options: WorkspaceEntryActivationOptions,
  ): Promise<void>;
  removeWorkspaceRoot(rootId: string): Promise<boolean>;
  openMountedRoot(
    mountId: string,
    disposition: "focusOrOpen" | "newWindow",
  ): Promise<void>;
  cancelOpenAttempt(openRequestId: string): Promise<void>;
  /**
   * Ask for a failed Open's source again from its own Tab. A no-op for an Open
   * with no replayable origin — a native picker's request is its dialog.
   */
  retryFailedOpen(tabId: string): Promise<void>;
  activatePane(paneId: PaneId): void;
  activateTab(paneId: PaneId, tabId: string): void;
  closeTab(tabId: string): Promise<void>;
  moveTab(tabId: string, targetPaneId: PaneId, targetIndex?: number): void;
  /**
   * Tear one Tab off this window. The pointer is where the reader let go, in
   * screen coordinates; the Editor Window host decides from it whether that is
   * an existing window of this Workspace or a new one.
   */
  moveTabToNewWindow?(tabId: string, pointer?: { screenX: number; screenY: number }): void;
  /**
   * Resolve an unconsumed native drag using the OS cursor and window bounds.
   * The grab offset is where the reader held the Tab and how big it measured,
   * in CSS pixels from its top-left corner, so a new window's first Tab lands
   * under the ghost and the window grows out of it.
   */
  moveTabAtNativePointer?(
    tabId: string, grab?: { x: number; y: number; width: number; height: number },
  ): void;
  /** Offered only inside an Editor Window: one Tab back to the owner. */
  moveTabToMainWindow?(tabId: string): void;
  /** Offered only inside an Editor Window: every Tab back, and close it. */
  returnToMainWindow?(): void;
  splitTab(
    tabId: string,
    targetPaneId: PaneId,
    direction: WorkspaceSplitDirection,
  ): void;
  movePaneGroup(sourcePaneId: PaneId, targetPaneId: PaneId): void;
  splitPaneGroup(
    sourcePaneId: PaneId,
    targetPaneId: PaneId,
    direction: WorkspaceSplitDirection,
  ): void;
  openLatestRevision(
    tabId: string,
    target: "current" | "other-column",
  ): Promise<void>;
  /**
   * Replace a lost File Tab in its exact slot with a fresh Session of the same
   * source, keeping SQL and validated route intent only. Requestable only once
   * the Worker can take a request again; Worker retry alone reopens nothing.
   */
  reopenLostSession(tabId: string): Promise<void>;
  dismissError(sessionId?: string): void;
  navigate(tabId: string, route: InspectionRoute): void;
  setSplitRatio(splitId: string, ratio: number): void;
}

export interface WorkbenchProps {
  auxiliaryWindow?: boolean;
  /** The Workspace owner's one generation controller; children follow it. */
  generatorController: GeneratorController;
  browserPreview?: boolean;
  workspaceRoot: WorkspaceRootBinding | null;
  panes: WorkspacePaneBinding[];
  layout: WorkspaceSplitNode;
  activePaneId: PaneId;
  /** Root discovery is in flight; see `InspectorWorkspaceState`. */
  rootSelectionInFlight: boolean;
  runningSessionIds: readonly string[];
  error: string | null;
  errorCategory: InspectorErrorCategory | null;
  workspaceActions: InspectorWorkspaceActions;
}
