/**
 * The frontend's shared types.
 *
 * Every type that crosses the WebView boundary is defined once in Rust and
 * generated into `src/generated/wire/types.ts` (`bun run wire:write`); this
 * module re-exports those under the names the Workbench uses and defines
 * only frontend state: Sessions, Tabs, routes, Runs and the views composed
 * from wire values.
 */
import type { Table } from "apache-arrow";
import type {
  FormatId,
  PluginManifest,
  TargetKind,
} from "./formats/frontend/manifests.generated";
import type {
  FormatJobWorkerTiming,
  PluginPerformanceOperation,
  PluginPerformanceOutcome,
  DocumentBreadcrumb,
  DocumentByteView,
  DocumentBytesWindowV1,
  DocumentRowsUnavailable,
  DocumentOperationRef,
  DocumentOutlineNode,
  DocumentOverviewV1,
  DocumentPage,
  DocumentPageDescriptor,
  DocumentLinkTarget,
  InspectionDocument,
  RemoteReadSummary,
  ResultColumn,
  ArrowBatchSummary,
  QueryRunCoverage,
  QuerySettingsSnapshotV1,
  QueryResourceSnapshotV1,
  QueryCaptureOutcomeV1,
  QueryCaptureProfileV1,
  QueryPlanPhaseBudgetV1,
  RuntimeMetricsCapture,
  RunEvidenceRecordV1,
  RunPlanArtifactV1,
  RunPlanEvidenceLimitsV1,
  RunPlanPhaseV1,
  RunPlanProducerV1,
  ObservedEngineOption,
  DocumentRowsAnnotation,
  WorkerPresentationBinding,
  WorkspaceEntry,
  WorkspaceRootSummary,
  RemoteRootFacts,
  SelectedGenerationDestination,
  GenerationDirectorySelection,
  BrowserOpenSelection,
  BrowserSourceCopy,
  FormatJobEvent,
  HostSessionSourceAccess,
  SourceAcceptance,
} from "./generated/wire/types";
import type { GeneratorController } from "./generator/useGenerator";
import type { NativeWorkspaceTabDrag } from "./workbench/nativeWorkspaceTabDrag";

export type {
  ArrowBatchSummary,
  DataTypeFamily,
  DocumentBadgeTone,
  DocumentBlock,
  DocumentBlockTool,
  DocumentBreadcrumb,
  DocumentDetailPart,
  DocumentKeyValueRow,
  DocumentLinkTarget,
  DocumentNullPlacement,
  DocumentOperationRef,
  DocumentOutlineNode,
  DocumentPage,
  DocumentPageDescriptor,
  DocumentRowsAnnotation,
  DocumentSortDirection,
  DocumentSortKey,
  DocumentStatusTone,
  DocumentTableColumn,
  DocumentTypeLayer,
  DocumentBlockTone,
  DocumentBlockProvenance,
  DocumentColumnTone,
  DocumentRowRank,
  DocumentListJoint,
  DocumentByteFact,
  DocumentByteField,
  DocumentByteSegment,
  DocumentByteTone,
  DocumentByteView,
  DocumentBytesWindowV1 as DocumentBytesWindow,
  DocumentKeyValuesLayout,
  DocumentRowsAnnotationTarget,
  DocumentRowsUnavailable,
  DocumentTreeNode,
  DocumentTreeTableExpansion,
  DocumentTreeTableRow,
  DocumentValue,
  DocumentValueKind,
  InspectionDocument,
  MetricCategoryV1 as MetricCategory,
  MetricLabelV1 as MetricLabel,
  MetricTypeV1 as MetricType,
  ObservedEngineOption,
  ObservedValueV1 as ObservedValue,
  PlanCompleteness,
  PlanPhaseFamily,
  QueryCaptureIncompleteReasonV1,
  QueryCaptureNotKeptReasonV1,
  QueryCaptureOutcomeV1,
  QueryCaptureProfileV1,
  QueryEvidenceBudgetV1,
  QueryRunCoverage,
  RatioMergeStrategyV1 as RatioMergeStrategy,
  RawPlanEvidence,
  RemoteReadLimitingAxis,
  RemoteReadSummary,
  ResultColumn,
  // A Run's plan phases as its Run Evidence segment delivers them (ADR-0181
  // decision 3), under the Workbench's names: operator graph v2, whose nodes
  // carry no metrics and, on the Executed phase, name their operator instance.
  RunPlanArtifactV1 as PlanArtifact,
  RunPlanEvidenceLimitsV1 as PlanEvidenceLimits,
  RunPlanNodeAttributeV1 as PlanNodeAttribute,
  RunPlanNodeShortfallKindV1 as PlanNodeShortfallKind,
  RunPlanNodeShortfallV1 as PlanNodeShortfall,
  RunPlanPhaseV1 as PlanPhase,
  RunPlanProducerV1 as PlanProducer,
  RunPlanProjectionEdgeV1 as PlanProjectionEdge,
  RunPlanProjectionNodeV1 as PlanProjectionNode,
  RunPlanProjectionV1 as PlanProjection,
  RuntimeMetricsCapture,
  SummaryRuleV1 as SummaryRule,
  SummaryValueV1 as SummaryValue,
  WorkerPresentationBinding,
  WorkspaceEntry,
  WorkspaceEntryPage,
  WorkspaceEntryRecognition,
  WorkspaceEntryRecognitionBatch,
  WorkspaceRootKind,
  WorkspaceStructuralKind,
  RemoteRootFacts as WorkspaceRootRemoteFacts,
  WorkspaceRootSummary as WorkspaceRoot,
  SelectedGenerationDestination as GenerationDestination,
  GenerationDirectorySelection as GenerationDirectory,
} from "./generated/wire/types";

export type InspectorErrorCategory =
  | "workspaceDiscovery"
  | "sourceOpen"
  | "metadata"
  | "preview"
  | "query"
  | "sessionLifecycle";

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
  | Extract<HostSessionSourceAccess, { kind: "capturedCopy" }>
  | {
      kind: "remote";
      connectionId: string;
      connectionName: string;
      connectionRevision: string;
      transport: import("./generated/wire/types").RemoteRootTransport;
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

/**
 * Whether a Worker resource report is from the live matching epoch, the final
 * retained observation after loss, or was never delivered. Missing data never
 * becomes zero.
 */
export type SessionResourceReportState = "current" | "lastReported" | "notReported";

export type RunEvidenceHead = Extract<RunEvidenceRecordV1, { record: "head" }>;
/** One Operator Instance of a Run's executed graph (ADR-0181 decision 6). */
export type RunEvidenceOperator = Extract<RunEvidenceRecordV1, { record: "operator" }>;
/** One Metric Observation, exactly as the engine exposed it (ADR-0181 decision 7). */
export type RunEvidenceObservation = Extract<RunEvidenceRecordV1, { record: "observation" }>;
/** One Metric Summary, merged by the Worker with the engine's own rule (ADR-0181 decision 8). */
export type RunEvidenceSummary = Extract<RunEvidenceRecordV1, { record: "summary" }>;
export type RunEvidenceEnd = Extract<RunEvidenceRecordV1, { record: "end" }>;

/**
 * One whole Run Evidence segment as its decoder admitted it: generated
 * records only, never a second wire schema. A Run Tab holds the
 * {@link RunEvidence} made from it.
 */
export interface RunEvidenceSegment {
  readonly head: RunEvidenceHead;
  readonly planPhases: readonly RunPlanArtifactV1[];
  readonly operators: readonly RunEvidenceOperator[];
  readonly observations: readonly RunEvidenceObservation[];
  readonly summaries: readonly RunEvidenceSummary[];
  readonly end: RunEvidenceEnd;
}

/**
 * Why the Workbench stopped a Run Evidence segment's delivery before it all
 * arrived (ADR-0181 decision 5; #654 Q5): its capture then reads `notKept`
 * (`deliveryInterrupted`), whatever the Worker stated.
 */
export type RunEvidenceInterruption =
  /** The Worker stopped before every chunk arrived. */
  | "workerStopped"
  /** A chunk could not be fetched: refused, expired or no longer held. */
  | "chunkUnavailable"
  /** A chunk, or a record it completed, failed validation. */
  | "chunkInvalid";

/**
 * A Run's evidence as the Workbench holds it (ADR-0181 decision 1): what its
 * Run Evidence segment delivered — the plan phases that arrived complete
 * and, when the capture kept them and every one arrived, its Operator
 * Instances, Metric Observations and Metric Summaries — with what became of
 * its metrics capture. A succeeded Run's lies beside its Results, a failed
 * or canceled Run's alone. Immutable: the Run Tab holds it, Editor Windows
 * project the owner's copy and closing the Tab releases it.
 */
export interface RunEvidence {
  readonly origin: "native" | "browserMock";
  /**
   * The Run's Capture Outcome (ADR-0180 decision 10): its envelope's, or
   * `notKept` stated by the Workbench — `deliveryInterrupted` when delivery
   * stopped short, `canceledWhileKeeping` when the reader canceled it. It
   * never changes the Run's state.
   */
  readonly capture: QueryCaptureOutcomeV1;
  /**
   * Why the segment's delivery stopped short, whenever it was interrupted
   * (not by the reader's cancel): the capture then reads `notKept`
   * (`deliveryInterrupted`), unless it had kept nothing to lose — metrics
   * off, or a capture the Worker already did not keep — when it stands and
   * this alone says why phases are missing. `null` for a whole delivery.
   */
  readonly interruption: RunEvidenceInterruption | null;
  readonly plan: PlanEvidence;
  /**
   * The Run's metrics, exactly when its capture kept them (complete,
   * incomplete or partial) and they all arrived: every observation whole,
   * never a subset.
   */
  readonly metrics: RunMetricsEvidence | null;
}

/** A Run's metrics, as its segment delivered them; no other figure is derived. */
export interface RunMetricsEvidence {
  /** In the deterministic pre-order of the executed graph; `operators[n].instance === n`. */
  readonly operators: readonly RunEvidenceOperator[];
  /** By instance, then by position in that instance's MetricsSet; repeats are kept. */
  readonly observations: readonly RunEvidenceObservation[];
  readonly summaries: readonly RunEvidenceSummary[];
}

/**
 * Whether a Session is live, or lost once the capability directory proved its
 * Worker epoch ended. Distinct from the generated wire enum
 * `SessionPresentationState`, which only names the two states.
 */
export type SessionLiveness =
  | { state: "live" }
  | {
      state: "lost";
      entryReference: string;
      epochReference: string;
      /** The directory revision that proved the epoch ended. */
      directoryRevision: string;
    };

/**
 * What every Inspection Target can say about itself, whatever its kind: the
 * identity its Open published (`DocumentOverviewV1`), with the Session
 * Handle, and the facts the Workbench adds.
 */
export interface InspectionTargetIdentity extends DocumentOverviewV1 {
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

/** A completed Open or the Host's typed instruction to focus an existing Session. */
export type SourceOpenResult =
  | { readonly kind: "opened"; readonly overview: DocumentOverview }
  | Extract<SourceAcceptance, { kind: "focusSession" }>;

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
  /** Last Host copy bytes and current Job stage; never metadata units. */
  sourceCopyProgress?: Pick<Extract<FormatJobEvent, { kind: "progress" }>, "state" | "completed" | "total">;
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
  | { kind: "browserSelection"; selection: BrowserOpenSelection; options: StorageBrowserOpenOptions }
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
  /**
   * Whether the count was a local Open's metadata capture, whose unit the
   * producing plugin may name (`open.progress`, Row Groups for Parquet).
   */
  metadataCapture: boolean;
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
  /** Explicit Open Copy gesture's Root display host:port; not Session provenance. */
  copyServer?: string;
  replay: OpeningReplay | null;
}

/** Explorer display hints and placement; only `copy` crosses to native. */
export interface StorageBrowserOpenOptions {
  copy?: BrowserSourceCopy;
  sourceName?: string;
  copyServer?: string;
  targetKind?: TargetKind;
  targetPaneId?: PaneId;
  openToSide?: boolean;
}

/**
 * A plan phase its Worker could not keep in the Run's segment, as the Run's
 * envelope names it (`planPhasesNotKept`): the phase, and the bound it did
 * not fit — the plan phases' own (`planPhases`, 16 MiB together) or the
 * Worker's staged evidence (`stagedEvidence`) — in MiB. The Run's Results
 * and its other phases stand.
 */
export interface PlanPhaseNotKept {
  readonly phase: RunPlanPhaseV1;
  readonly budget: QueryPlanPhaseBudgetV1;
  readonly budgetMib: number;
}

/**
 * The plan phases a Run delivered (ADR-0181 decision 3), as its segment's
 * head and `planPhase` records state them: each phase arrived whole and
 * passed its decoder, or it is not here. A phase its Worker could not keep
 * is in `notKept`, with why; one the segment holds that did not arrive is
 * unavailable, never guessed: `artifacts` and `notKept` together are then
 * fewer than `expectedPhases`.
 */
export interface PlanEvidence {
  readonly origin: "native" | "browserMock";
  /** The engine that drew the phases; `null` when the segment's head never arrived. */
  readonly producer: RunPlanProducerV1 | null;
  readonly limits: RunPlanEvidenceLimitsV1 | null;
  /** The head's evidence-scope warnings. */
  readonly warnings: readonly string[];
  /** The phases that arrived complete, in the executor's order. */
  readonly artifacts: readonly RunPlanArtifactV1[];
  /** The phases the Worker could not keep, in the executor's order. */
  readonly notKept: readonly PlanPhaseNotKept[];
  /** The phases every Run has: the executor's four. */
  readonly expectedPhases: number;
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

/** Frontend-only failure state; diagnostic is the generated, bounded native evidence. */
export interface QueryFailure {
  readonly message: string;
  readonly code: string | null;
  readonly subject: string | null;
  readonly diagnostic?: import("./generated/wire/types").OperationDiagnosticV1;
  readonly detailOmitted: boolean;
}

/**
 * One succeeded Query Run's delivered Results, the same for every plugin
 * (ADR-0155): the Workbench's envelope facts, what the Results header
 * restated, the retained rows as an Arrow table, and the Run Evidence its
 * segment delivered beside them (ADR-0181). A Run is renderable after its
 * Worker or Session is gone and holds no live lease.
 */
export interface QueryRun {
  readonly runId: string;
  /** Ephemeral Workspace presentation, assigned at admission; never Run identity. */
  readonly displayOrdinal?: number;
  readonly status: "completed";
  readonly durationMs: number;
  readonly sql: string;
  readonly targetBinding: RunTargetBinding | null;
  /** The Session tables the statement read: `data`, the tables beside it, or none. */
  readonly tables: readonly string[];
  /** The producing plugin; null for a producer-less Browser Mock or test Session. */
  readonly providerId: string | null;
  readonly engineVersion: string;
  /** Its Run Evidence; the Run Tab holds the same object. */
  readonly evidence: RunEvidence;
  readonly columns: readonly ResultColumn[];
  readonly batches: readonly ArrowBatchSummary[];
  readonly totalRows: number;
  readonly totalBatches: number;
  readonly coverage: QueryRunCoverage;
  readonly observedEngineOptions: readonly ObservedEngineOption[];
  /** The native Run's frozen settings; absent where no snapshot was recorded. */
  readonly settings?: QuerySettingsSnapshotV1;
  readonly resources?: QueryResourceSnapshotV1;
  /** The retained rows; `table.numRows === coverage.retainedRows`. */
  readonly table: Table;
  /** Exact encoded result size; unknown for unmeasured fixtures. */
  readonly encodedPayloadBytes?: number;
  readonly remoteReadSummary?: RemoteReadSummary;
}

/**
 * What a Run was asked to do, frozen when it was accepted (ADR-0180 decision
 * 5): its statement and its Capture Profile, taken from the Session's draft
 * and metrics choice. It is the Query request the Worker received.
 */
export interface RunInput {
  readonly sql: string;
  readonly captureProfile: QueryCaptureProfileV1;
}

/** An accepted Run's lifecycle; it never changes once the Run has ended. */
export type RunState = "queued" | "running" | "succeeded" | "failed" | "canceled";

/**
 * One accepted Execution Run, as its Run Tab holds it from acceptance
 * (ADR-0180 decisions 1–2): its identity and frozen input, its lifecycle and,
 * once it ended, its duration and failure. A succeeded Run's evidence is the
 * Tab's `QueryRun`; this record says what became of the Run itself.
 */
export interface QueryRunExecution {
  /** The Host's Job id, named by the Job's `submitted`. */
  readonly runId: string;
  /** Workspace-wide Run number, assigned at acceptance and never reused. */
  readonly displayOrdinal: number;
  readonly input: RunInput;
  readonly state: RunState;
  /** The local attempt that submitted it; fences late callbacks. */
  readonly attemptId: string;
  /** `performance.now()` at acceptance; a Window-local clock, not engine time. */
  readonly acceptedAtMillis: number | null;
  /** The latest native reading while it waits or runs. */
  readonly reading?: QueryExecutionReading;
  readonly cancelRequested?: boolean;
  /** How long it took, once it ended. */
  readonly durationMs: number | null;
  /** Why it failed; a lost Worker is `workerLost`. */
  readonly failure: QueryFailure | null;
}

/**
 * What a Session's Runs menu keeps of one accepted Run (ADR-0180 decision
 * 6): never its evidence. A record outlives its Run Tab, until the Session
 * ends or the 100 most recently closed Runs push it out.
 */
export interface RunRecord {
  readonly runId: string;
  readonly displayOrdinal: number;
  readonly input: RunInput;
  readonly state: RunState;
  readonly durationMs: number | null;
  /** The Run's open Tab; `null` once that Tab closed, and it is not reopened. */
  readonly tabId: string | null;
  /** When its Tab closed, in this Session's close order; `null` while open. */
  readonly closedSequence: number | null;
}

/** What a Session's editor page shows of its Query (ADR-0180). */
export interface SessionQueryState {
  /** The metrics checkbox, kept per Session and frozen into each Run Input. */
  readonly runtimeMetrics: RuntimeMetricsCapture;
  /** A submission is waiting to be accepted or refused. */
  readonly submitting: boolean;
  /** The Current Run's cancel was asked for and is waiting for its answer. */
  readonly cancelRequested: boolean;
  /** Why the last submission was refused, until the next one is made. */
  readonly refusal: QueryFailure | null;
  /** The most recently accepted Run, retained even after its menu record expires. */
  readonly currentRun: RunRecord | null;
  /** This Session's bounded Runs menu, in acceptance order. */
  readonly runs: readonly RunRecord[];
  /**
   * This Session's open Run Tabs across its Panes and Editor Windows, in
   * acceptance order, as the batch-close rules of `runTabActions.ts` read
   * them. The Runs menu's batch closes count, choose and describe from these.
   */
  readonly openRunTabs: readonly RunTabCloseCandidate[];
}

/**
 * What the batch-close rules read of one open Run Tab (#657). A Pane strip's
 * Run Tab bindings are candidates as they stand; a Session's Runs menu gets
 * one for each of its open Run Tabs (`SessionQueryState.openRunTabs`), so a
 * Run Tab's menu and the Runs menu apply the same rules to the same facts.
 */
export interface RunTabCloseCandidate {
  readonly kind: "run";
  readonly tabId: string;
  readonly sessionId: string;
  readonly displayOrdinal: number;
  readonly pinned: boolean;
  /** Its Session is closing, so the Tab is on its way out already. */
  readonly closing: boolean;
  /** The Session's last Tab while its Query settles; no Close takes it yet. */
  readonly closeHeld: boolean;
  readonly execution: Pick<QueryRunExecution, "state">;
}

// ---------------------------------------------------------------------------
// Inspection Document (ADR-0155 decision 5)
//
// The format-neutral account a plugin publishes of one Session: an outline
// tree and pages of typed blocks, rendered by the one Document renderer. The
// types are generated from `prisena-model` (`document.rs`) and re-exported
// above; `src/formats/frontend/documentModel.ts` validates every payload
// with the generated validators plus the rules a schema cannot state. Values
// are evidence: text, paths and revisions are shown verbatim.
// ---------------------------------------------------------------------------

/** Lazily listed outline children (`prisena-document-outline-v1`). */
export interface DocumentOutlineListing {
  readonly nodes: readonly DocumentOutlineNode[];
  readonly more: DocumentOperationRef | null;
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
  /** What the rows are rows of, outermost first; empty for the whole source. */
  readonly scope: readonly DocumentBreadcrumb[];
  /** Present when the scope cannot be read as rows at all, and why. */
  readonly unavailable?: DocumentRowsUnavailable;
  readonly notes: readonly string[];
  readonly warnings: readonly string[];
}

/**
 * A page as its Session projected it so far. A reload keeps the page it
 * replaces visible, so a table's next window never blanks the page it pages.
 */
/**
 * Why the Workbench did not start a live read it was asked for, without
 * asking the Worker: `queryRunning`, the Session's own Query holds its Worker
 * lane. A refusal is stated where the read was asked for, and is not a
 * failure of the source.
 */
export type DocumentReadRefusal = "queryRunning";

export type DocumentPageState =
  | {
      readonly status: "loading";
      readonly requestId: string;
      readonly page: DocumentPage | null;
      /** The read is the page's detail read (ADR-0160); `page` is the projection it completes. */
      readonly detail?: true;
    }
  | { readonly status: "loaded"; readonly page: DocumentPage }
  | {
      readonly status: "failed";
      readonly requestId: string;
      readonly error: string;
      readonly page: DocumentPage | null;
      /** The read was refused before it reached the Worker, and why. */
      readonly refusal?: DocumentReadRefusal;
      /** The read that failed was the page's detail read; `page` stays as projected. */
      readonly detail?: true;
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
  /** The last read was refused before it reached the Worker, and why. */
  readonly refusal?: DocumentReadRefusal;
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
  /** Start a Run from the editor page; only the File Tab's editor can. */
  runQuery(sql: string): Promise<void>;
  /** Cancel this Session's queued or running Current Run; one on a Run page cancels only its own Run. */
  cancelQuery?(): Promise<void>;
  /** The metrics checkbox beside Run, kept for this Session. */
  setRuntimeMetrics?(choice: RuntimeMetricsCapture): void;
  /**
   * Go to the editor page of the Session that ran this Tab's Run, or of the
   * Session that replaced it after Reopen, opening its File Tab if it closed.
   */
  editSql?(): void;
  /**
   * Replace the editor's draft with one Run's SQL as one undoable edit and go
   * to the editor page; with `collectMetrics`, also tick the metrics box.
   * Nothing runs.
   */
  useRunSql?(runId: string, options?: { readonly collectMetrics?: boolean }): void;
  /** Show one of this Session's open Run Tabs. */
  goToRun?(runId: string): void;
  /**
   * Project one page again (its Retry, or the explicit read of a page whose
   * load is a live read), or, with a table's block index, the page its
   * `more` or `previous` operation returns.
   */
  loadDocumentPage(
    pageId: string,
    paging?: { readonly blockIndex: number; readonly direction: "more" | "previous" },
  ): Promise<void>;
  /** Run the detail read a projected page names (ADR-0160): its Read, or its Retry. */
  readPageDetail(pageId: string): Promise<void>;
  /** Follow one link from a page: open a page, or read a rows link into the Preview Tool. */
  openDocumentLink(fromPageId: string, target: DocumentLinkTarget, label: string): void;
  /** Read one window of an inline `rows` block into this File Tab. */
  loadDocumentRows(pageId: string, blockIndex: number, offset: number): Promise<void>;
  /** Read one window of a page's `preview` rows or `rows` link into the Preview Tool. */
  readPreview(pageId: string, source: DocumentPreviewSource, offset: number): Promise<void>;
  /**
   * The read the Preview Tool makes on its own while the reader sees it
   * (ADR-0179): the shown page's rows, when this Tab holds no window of them
   * and the Session reads a local source.
   */
  ensurePreview(): Promise<void>;
  /** List (more of) an outline node's children. */
  loadOutlineChildren(nodeId: string): Promise<void>;
  /** A custom block renderer's retained projection of one of the producer's Functions. */
  projectDocument(operation: DocumentOperationRef): Promise<unknown>;
  /** A custom block renderer's Arrow window of one of the producer's live reads. */
  readDocumentRows(operation: DocumentOperationRef, offset: number, limit: number): Promise<DocumentRowsWindow>;
  /**
   * One window of a `bytes` block's view (ADR-0178), read through the view's
   * own live read; the block keeps the windows it holds as its own state.
   */
  readDocumentBytes(view: DocumentByteView, window: number): Promise<DocumentBytesWindowV1>;
}

export type PaneId = string;

/** Window-owned test-data generation. IDs authorize native operations; paths are display-only. */
export type GenerationScaleFactor = "0.001" | "0.01" | "0.1" | "1";
export type GenerationTable = "region" | "nation" | "supplier" | "customer" | "part" | "partsupp" | "orders" | "lineitem";
/** The formats whose plugin manifests declare a Generator contribution. */
export type GenerationFormat = Extract<
  PluginManifest,
  { readonly generator: { readonly entry: string } }
>["formatId"];
export type GenerationPhase = "preparing" | "generating" | "finalizing" | "completed" | "canceling" | "canceled" | "failed";
/** One format's writer options: the scalar fields its Generator contribution declares. */
export type GenerationOptionValues = Record<string, string | number | boolean>;
/**
 * Writer options by Generate format. Each entry belongs to that format's
 * selected Generator contribution, which alone knows its precise shape.
 */
export type GenerationFormatOptions = Partial<Record<GenerationFormat, GenerationOptionValues>>;
export interface GenerationRequest {
  destination: SelectedGenerationDestination;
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

/** A recognized Workspace entry names the format a selected plugin recognized it as. */
export type WorkspaceCandidateKind = FormatId;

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

export interface WorkspaceRootBinding extends WorkspaceRootSummary {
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

/**
 * A view of one document page at its own address under the page, drawing one
 * of the page's blocks whole: the page's bytes (ADR-0178).
 */
export type FileRouteView = "bytes";

/** A target's File Route: one page of its Session's Inspection Document, or a view of it. */
export type FileRoute = {
  kind: TargetKind;
  page: DocumentLandingRoute | DocumentPageRoute;
  /** A view of the page under it; absent for the page itself. */
  view?: FileRouteView;
};

/**
 * One of a Run page's three views, shown one at a time (ADR-0182 decision 2):
 * its Results, one retained plan phase, or its Profile.
 */
export type RunView = "results" | "plan" | "profile";

/** What the Results view reads: the retained rows, or the retained batch summaries. */
export type RunResultsPart = "rows" | "batches";

/** What the Profile view reads: the operators, or every observation. */
export type RunProfilePart = "operators" | "observations";

/**
 * How one Run Tab's Profile reads (#655 D1): each of its two long lists has
 * exactly two states, the folded overview or everything after one toggle —
 * the inspector one line per metric of the selected operator or all its
 * observations, the Observations table one row per metric or every
 * observation. Presentation only: it follows the Tab across Panes and Editor
 * Windows, ends when the Tab closes and is never persisted.
 */
export interface RunProfileDisclosure {
  readonly inspector: "metrics" | "observations";
  readonly table: "metrics" | "observations";
}

/**
 * A Run page's address (ADR-0182 decision 2): its Results (Rows or Batches),
 * one plan phase by the engine's own phase id, or its Profile (Operators or
 * Observations). Plan's Map or Raw is a presentation choice, never an
 * address. A plan address names `null` only for a Run that retained no plan
 * phase, or for a Run Tab whose Run has not delivered one yet: its page then
 * shows the Run's preferred phase once it can.
 */
export type RunRoute =
  | { readonly root: "run"; readonly view: "results"; readonly part: RunResultsPart }
  | { readonly root: "run"; readonly view: "plan"; readonly phase: string | null }
  | { readonly root: "run"; readonly view: "profile"; readonly part: RunProfilePart };

/** Independently visible Run readings; follows the Tab and is never persisted. */
export interface RunEvidenceViews {
  readonly results: RunResultsPart;
  readonly editor: Exclude<RunRoute, { view: "results" }> | null;
}

/**
 * What one Run's page can show (ADR-0182 decision 5): the addresses its own
 * evidence has. A Run without delivered evidence — queued, running, failed
 * or canceled — has none, and its page states its outcome instead.
 */
export interface RunAddresses {
  /** The Run delivered Results or Run Evidence its page reads. */
  readonly delivered: boolean;
  /** It delivered Results: Results has its Rows. A failed or canceled Run's say why it has none. */
  readonly results: boolean;
  /** It retained batch summaries: Results has its Batches. */
  readonly batches: boolean;
  /** The plan phases its Run Evidence delivered, in the engine's order: each phase's id and its engine name. */
  readonly phases: readonly { readonly id: string; readonly name: string }[];
  /** Its capture kept metrics: Profile has its Operators and Observations. */
  readonly profile: boolean;
}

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
  | RunRoute;

export interface InspectionSessionReference {
  sessionId: string;
  targetKind: TargetKind;
  sourceName: string;
  sourcePath: string;
  sourceRevision: string;
  fileSize: DocumentOverview["fileSize"];
  modifiedAt: DocumentOverview["modifiedAt"];
  openedAt: string;
  duplicateOrdinal: number;
  /** Live, or lost once the directory proved this Session's Worker epoch ended. */
  presentation: SessionLiveness;
  resourceReport: SessionResourceReportState;
}

export type FileTabRoute = Exclude<InspectionRoute, { root: "run" }>;
export type RunTabRoute = Extract<InspectionRoute, { root: "run" }>;

/** A visited presentation identity, with no resource ownership or source authority. */
export type NavigationLocation =
  | { readonly kind: "file"; readonly tabId: string; readonly sessionId: string; readonly route: FileTabRoute }
  | { readonly kind: "run"; readonly tabId: string; readonly sessionId: string; readonly runId: string; readonly route: RunTabRoute }
  | { readonly kind: "opening"; readonly tabId: string }
  | { readonly kind: "generation"; readonly tabId: string; readonly jobId: string };

export interface NavigationHistory {
  readonly entries: readonly NavigationLocation[];
  /** Current or last valid anchor; -1 when the Workspace retains no positions. */
  readonly cursor: number;
}

/** Programmatic focus reports identify the replay which requested them. */
export type NavigationOrigin = "automatic" | { readonly replayIntent: number };

export interface NavigationReplay {
  readonly intent: number;
  readonly targetIndex: number;
  readonly target: NavigationLocation;
}

/** In-memory state owned once by a Workspace, including its Editor Windows. */
export interface WorkspaceNavigationState {
  readonly history: NavigationHistory;
  readonly intentVersion: number;
  readonly pendingReplay: NavigationReplay | null;
  readonly openIntents: Readonly<Record<string, number>>;
  readonly queryIntents: Readonly<Record<string, {
    readonly intent: number;
    readonly attemptId: string | undefined;
    readonly presented: boolean;
  }>>;
}


/** Exact native state of one Query Job, without a synthetic percentage or ETA. */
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
      /**
       * Closing waits: this is the Session's last Tab while its Query is
       * still settling, and the native close has to wait for it.
       */
      closeHeld: boolean;
    }
  | {
      tabId: string;
      kind: "run";
      route: RunTabRoute;
      runId: string;
      displayOrdinal: number;
      /** Tab-local Pin state, retained when the Tab moves and dropped when it closes. */
      pinned: boolean;
      /** How its Profile's two lists read; absent, both folded (#655 D1). */
      profileDisclosure?: RunProfileDisclosure;
      /** Last Results part and central Plan/Profile reading, retained across Tab moves. */
      evidenceViews?: RunEvidenceViews;
      /** The accepted Run this Tab holds, from acceptance to its end. */
      execution: QueryRunExecution;
      /** Exact producer retained by this immutable Run Tab. */
      producer: WorkerPresentationBinding | null;
      closeHeld: boolean;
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
  /** A succeeded Run's delivered Results, owned by its Run Tab. */
  runSnapshot?: QueryRun | null;
  /**
   * The Run Evidence its Run delivered, owned by its Run Tab (ADR-0181):
   * a succeeded Run's (its Results' own), or a failed or canceled Run's.
   */
  runEvidence?: RunEvidence | null;
  /** The accepted Run a Run Tab holds, whatever its state. */
  runExecution?: QueryRunExecution | null;
  /** The addresses this Run's own evidence offers its page (ADR-0182). */
  runAddresses?: RunAddresses | null;
  /** The frozen producer. */
  producer?: WorkerPresentationBinding | null;
  /** The Session's metrics choice, refusal and Run Records (ADR-0180). */
  query: SessionQueryState;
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
  activateBrowserSelection?(selection: BrowserOpenSelection, options?: StorageBrowserOpenOptions): Promise<void>;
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
  /**
   * Close one Tab. A queued or running Run's Tab is never closed here, and an
   * Editor Window's close leaves it to return to the main window (ADR-0180
   * decision 8); `closeRunningRunTab` closes it once the reader confirmed.
   */
  closeTab(tabId: string): Promise<void>;
  /**
   * Cancel a queued or running Run and close its Tab, after the reader
   * confirmed (ADR-0180 decision 6). A late cancel still closes it.
   */
  closeRunningRunTab(tabId: string): Promise<void>;
  /** Pin a Run Tab in place; every batch close skips pinned Run Tabs. */
  setRunTabPinned(tabId: string, pinned: boolean): void;
  /** How a Run Tab's Profile lists read (#655 D1): Tab state, gone with the Tab. */
  setRunProfileDisclosure(tabId: string, disclosure: RunProfileDisclosure): void;
  /** Close a menu's snapshot of Run Tabs, rechecking batch-close eligibility before each close. */
  closeRunTabs(tabIds: readonly string[]): Promise<void>;
  /** Use one open Run Tab's SQL through its Session's editor and successor rules. */
  useRunSql(tabId: string): void;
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
  /**
   * Show one of a Run Tab's three views (ADR-0182 decision 2), at the address
   * last chosen in it: the page's evidence Tabs and the Outline's view rows
   * take this one action, as ⌘1–⌘3 and the Query menu are to (#658). It adds
   * a Navigation History entry as any navigation does. Returns whether the
   * Tab shows that view afterwards, also when it already did; `false` for a
   * Tab that is no Run's and for a Run with no evidence yet.
   */
  selectRunView(tabId: string, view: RunView): boolean;
  setSplitRatio(splitId: string, ratio: number): void;
}

/** Owner adapters shared by all presentation realms; no native/wire payload. */
export interface WorkbenchScrollMemory {
  read(key: string): number;
  write(key: string, value: number): void;
  intentVersion?(): number;
}

export interface WorkbenchNavigation {
  backLabel: string | null;
  forwardLabel: string | null;
  navigate(direction: "back" | "forward", source: "keyboard" | "pointer"): void;
  currentIntent(): number;
  focus: { readonly tabId: string; readonly intent: number } | null;
}

export interface WorkbenchProps {
  /** Omitted only by standalone/static presentation consumers. */
  navigation?: WorkbenchNavigation;
  scrollMemory?: WorkbenchScrollMemory;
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

/** A context-issued ordering token, local to one WebView realm. */
export interface DevelopmentPerformanceAttempt {
  readonly key: string;
  readonly sequence: number;
}

/**
 * What one attempt's existing stages measured, each on its own realm's clock
 * and with the V1 meaning of its stage. An absent field was not measured.
 */
export interface DevAttemptReading {
  readonly operation: PluginPerformanceOperation;
  /** Original Job context's order across operations in this realm. */
  readonly sequence: number;
  /** How the Job ended, as the WebView observed it. */
  readonly outcome?: PluginPerformanceOutcome;
  /** `terminalObserved`: WebView dispatch to the terminal Job reading. */
  readonly terminalMs?: number;
  /** `resultBridge`: the result fetch round trip. */
  readonly bridgeMs?: number;
  /** `jsonDecode`: parsing a JSON result payload. */
  readonly parseMs?: number;
  /** `pluginDecode`: the producing plugin's decoder, validation included. */
  readonly decodeMs?: number;
  /** `statePublish`: the reducer's synchronous admission. */
  readonly publishMs?: number;
  /** `renderCommit`: to the real content's React commit (from Query start, or from publication). */
  readonly commitMs?: number;
  /** `firstFrameOpportunity`: to the second visible animation frame after that commit. */
  readonly frameMs?: number;
  /** The private result's size: the Worker's count, else the parsed payload's. */
  readonly resultBytes?: number;
  /** The Worker's own timing, forwarded on the terminal Job event. */
  readonly worker?: FormatJobWorkerTiming;
}

export interface DevStatusSnapshot {
  /** Each operation's latest measured attempt, the newest context first. */
  readonly latest: readonly DevAttemptReading[];
}

/** The latest one-second window of animation-frame callbacks. */
export interface FrameSecond {
  /** The cap was exceeded; all statistics below are unavailable. */
  readonly sampleLimitExceeded?: true;
  /** Callbacks whose timestamp is in the window. */
  readonly callbacks: number;
  /** Nearest-rank 95th percentile of the second's intervals, retaining timestamp precision. */
  readonly p95Ms: number | null;
  /** The longest interval, retaining timestamp precision; null without one. */
  readonly maxMs: number | null;
  /** Recent positive callback intervals' median; an observed reference, not a display period. */
  readonly referenceMs: number | null;
  /** Intervals above 1.5 times the reference; null until the reference has enough samples. */
  readonly overReference: number | null;
  readonly over16Ms: number;
  readonly over33Ms: number;
  readonly over50Ms: number;
}

export interface TimedPluginPerformanceEntry { readonly record: import("./generated/wire/types").PluginPerformanceRecord; readonly recordedAtMs: number; }

/** Non-secret HDFS form state. Native code validates and owns credential import. */
type HdfsCreateConnectionMutation = Extract<import("./generated/wire/types").ConnectionMutationRequest, { kind: "createHdfsConnection" }>;
type HdfsReplaceConnectionMutation = Extract<import("./generated/wire/types").ConnectionMutationRequest, { kind: "replaceHdfsConnectionAccess" }>;
export type HdfsConnectionFormBasis = Omit<HdfsCreateConnectionMutation, "config" | "displayName">
  | Omit<HdfsReplaceConnectionMutation, "config">;
export interface HdfsConnectionFormDraft {
  protocol: "hdfs";
  mutation: HdfsCreateConnectionMutation | HdfsReplaceConnectionMutation;
}
export type HdfsMountFormBasis = Pick<HdfsReplaceConnectionMutation,
  "expectedDocumentRevision" | "connectionId" | "expectedConnectionRevision">
  & { readonly mountId?: import("./generated/wire/types").MountedRootProjection["mountId"] };
export interface HdfsMountFormDraft {
  protocol: "hdfs";
  mutation: Extract<import("./generated/wire/types").ConnectionMutationRequest,
    { kind: "createHdfsMountedRoot" | "updateHdfsMountedRoot" }>;
}
/** Non-secret SFTP form state (WP10b). Native sheets collect and admit the secret. */
type SftpCreateConnectionMutation = Extract<import("./generated/wire/types").ConnectionMutationRequest, { kind: "createSftpConnection" }>;
type SftpReplaceConnectionMutation = Extract<import("./generated/wire/types").ConnectionMutationRequest, { kind: "replaceSftpConnectionAccess" }>;
export type SftpConnectionFormBasis = Omit<SftpCreateConnectionMutation, "config" | "displayName">
  | Omit<SftpReplaceConnectionMutation, "config">;
export interface SftpConnectionFormDraft {
  protocol: "sftp";
  mutation: SftpCreateConnectionMutation | SftpReplaceConnectionMutation;
}
export type SftpMountFormBasis = HdfsMountFormBasis;
export interface SftpMountFormDraft {
  protocol: "sftp";
  mutation: Extract<import("./generated/wire/types").ConnectionMutationRequest,
    { kind: "createSftpMountedRoot" | "updateSftpMountedRoot" }>;
}
/** Non-secret FTPS form state (WP11b). The native sheet collects and admits the password. */
type FtpsCreateConnectionMutation = Extract<import("./generated/wire/types").ConnectionMutationRequest, { kind: "createFtpsConnection" }>;
type FtpsReplaceConnectionMutation = Extract<import("./generated/wire/types").ConnectionMutationRequest, { kind: "replaceFtpsConnectionAccess" }>;
export type FtpsConnectionFormBasis = Omit<FtpsCreateConnectionMutation, "config" | "displayName">
  | Omit<FtpsReplaceConnectionMutation, "config">;
export interface FtpsConnectionFormDraft {
  protocol: "ftps";
  mutation: FtpsCreateConnectionMutation | FtpsReplaceConnectionMutation;
}
export type FtpsMountFormBasis = HdfsMountFormBasis;
export interface FtpsMountFormDraft {
  protocol: "ftps";
  mutation: Extract<import("./generated/wire/types").ConnectionMutationRequest,
    { kind: "createFtpsMountedRoot" | "updateFtpsMountedRoot" }>;
}
export interface HdfsEndpointFormRow {
  id: number;
  value: import("./generated/wire/types").HdfsConnectionSettingsV1["kdcEndpoints"][number];
}
export interface HdfsDataNodeFormRow {
  id: number;
  value: import("./generated/wire/types").HdfsConnectionSettingsV1["dataNodeMappings"][number];
}
