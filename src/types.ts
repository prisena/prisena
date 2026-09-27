import type { Table } from "apache-arrow";
import type {
  FormatId,
  PluginManifest,
  TargetKind,
} from "./formats/frontend/manifests.generated";
import type { GeneratorController } from "./generator/useGenerator";
import type { NativeWorkspaceTabDrag } from "./workbench/nativeWorkspaceTabDrag";

export type SectionKey =
  | "overview"
  | "schema"
  | "row-groups"
  | "columns"
  | "query"
  | "plan"
  | "results"
  | "arrow";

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

export interface SchemaField {
  id: string;
  name: string;
  logicalType: string;
  logicalTypeFamily: DataTypeFamily;
  physicalType: string;
  physicalTypeFamily: DataTypeFamily;
  repetition: "REQUIRED" | "OPTIONAL" | "REPEATED";
  fieldId?: number;
  children?: SchemaField[];
}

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

export interface ParquetFileOverview extends InspectionTargetIdentity {
  targetKind: "parquetFile";
  openEvidence?: "full";
  parquetVersion: string;
  createdBy: string;
  rowCount: number;
  rowGroupCount: number;
  leafColumnCount: number;
  compressedBytes: number;
  uncompressedBytes: number;
  footerBytes: number;
  codecSummary: string[];
  hasColumnIndex: boolean;
  hasOffsetIndex: boolean;
  hasBloomFilter: boolean;
  schema: SchemaField[];
}

export interface ParquetMinimumOverview extends InspectionTargetIdentity {
  targetKind: "parquetFile";
  openEvidence: "minimum";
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
 * A Session whose producer publishes its structure and metadata as an
 * Inspection Document (ADR-0155 P5): the common identity plus the document
 * the generic Workbench renderer presents. `openEvidence` discriminates it
 * from the Parquet overviews, since its `targetKind` is any manifest's.
 */
export interface DocumentOverview extends InspectionTargetIdentity {
  targetKind: TargetKind;
  openEvidence: "document";
  document: InspectionDocument;
}

export type FileOverview =
  | ParquetFileOverview
  | ParquetMinimumOverview
  | DocumentOverview;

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
  /** Whether that count was of Parquet Row Groups, which the band names. */
  rowGroups: boolean;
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

export interface RowGroup {
  ordinal: number;
  rows: number;
  columns: number;
  compressedBytes: number;
  uncompressedBytes: number;
  offset: number;
  totalByteSize: number;
  indexCoverage: number;
  bloomCoverage: number;
  sortKey?: string;
}

export interface ColumnChunk {
  rowGroup: number;
  ordinal: number;
  path: string;
  physicalType: string;
  physicalTypeFamily: DataTypeFamily;
  logicalType: string;
  logicalTypeFamily: DataTypeFamily;
  codec: string;
  encodings: string[];
  values: number;
  nullCount: number | null;
  compressedBytes: number;
  uncompressedBytes: number;
  dataOffset: number;
  min: string;
  max: string;
  columnIndex: "Loaded" | "NotLoaded" | "NotPresent";
  offsetIndex: "Loaded" | "NotLoaded" | "NotPresent";
  bloomFilter: "Loaded" | "NotLoaded" | "NotPresent";
}

export interface ColumnChunkPage {
  status: "available";
  offset: number;
  limit: number;
  total: number;
  items: ColumnChunk[];
}

export type ParquetPageKind =
  | "dictionary"
  | "dataPageV1"
  | "dataPageV2"
  | "index"
  | "unknown";

export type ParquetPageRowRangeSource =
  | "offsetIndex"
  | "pageHeader"
  | "flatValueCount"
  | "unknown";

/** One physical Page inside one revision-bound Parquet Column Chunk. */
export interface ParquetPage {
  rowGroup: number;
  column: number;
  /** Physical order, including Dictionary and Index Pages. */
  ordinal: number;
  /** Data-Page-only order used by the Parquet Offset Index. */
  dataPageOrdinal?: number;
  kind: ParquetPageKind;
  encoding?: string;
  offset: number;
  headerBytes: number;
  compressedBytes: number;
  uncompressedBytes: number;
  numValues?: number;
  numRows?: number;
  numNulls?: number;
  firstRowIndex?: number;
  rowCount?: number;
  rowRangeSource: ParquetPageRowRangeSource;
  previewAvailable: boolean;
  previewUnavailableReason?: string;
}

export interface ParquetPagePage {
  status: "available";
  rowGroup: number;
  column: number;
  offset: number;
  limit: number;
  total: number;
  items: ParquetPage[];
  warnings: string[];
}

export type ParquetPageLayoutKind =
  | "repetitionLevels"
  | "definitionLevels"
  | "encodedValues"
  | "dictionaryValues";

export interface ParquetPageHeaderDetail {
  kind: ParquetPageKind;
  fileOffset: number;
  headerBytes: number;
  compressedBytes: number;
  uncompressedBytes: number;
  crc?: number;
  valueEncoding?: string;
  definitionLevelEncoding?: string;
  repetitionLevelEncoding?: string;
  numValues?: number;
  numRows?: number;
  numNulls?: number;
  dictionarySorted?: boolean;
  v2ValuesCompressed?: boolean;
}

export interface ParquetPageStorageDetail {
  codec: string;
  compressionApplied: boolean;
  compressionRatio?: number;
  /** Bounded hexadecimal prefix of the bytes stored after the Page header. */
  onDiskPrefixHex: string;
  sampledBytes: number;
  sampleTruncated: boolean;
}

export interface ParquetPageLayoutSection {
  kind: ParquetPageLayoutKind;
  encoding?: string;
  /** Offset within the decompressed Page payload, never a caller-supplied file offset. */
  decompressedOffset: number;
  byteLength: number;
  encodedPrefixHex: string;
  sampledBytes: number;
  sampleTruncated: boolean;
}

export interface ParquetPageDecodedEntry {
  position: number;
  repetitionLevel?: number;
  definitionLevel?: number;
  /** Physical value ordinal when the native decoder can prove one exists. */
  physicalValueOrdinal?: number;
  physicalValuePresent: boolean;
  decodedPhysicalValue?: string;
  displayTruncated: boolean;
}

export type ParquetPageDecodedEntries =
  | {
      status: "available";
      total: number;
      items: ParquetPageDecodedEntry[];
      truncated: boolean;
      byteLimited: boolean;
    }
  | {
      status: "unavailable";
      code: string;
      message: string;
    };

/** Bounded native evidence loaded only for the currently addressed physical Page. */
export interface ParquetPageDetail {
  evidenceOrigin: "native" | "browserMock";
  rowGroup: number;
  column: number;
  page: number;
  columnPath: string;
  physicalType: string;
  physicalTypeFamily: DataTypeFamily;
  maxDefinitionLevel: number;
  maxRepetitionLevel: number;
  header: ParquetPageHeaderDetail;
  storage: ParquetPageStorageDetail;
  layout: { sections: ParquetPageLayoutSection[] };
  decodedEntries: ParquetPageDecodedEntries;
  warnings: string[];
  /** Present only when this exact committed snapshot used the guarded remote reader. */
  remoteReadSummary?: RemoteReadSummary;
}

export interface InspectionPageDetailState {
  requestId: string;
  subjectKey: string;
  rowGroup: number;
  column: number;
  page: number;
  data: ParquetPageDetail | null;
  loading: boolean;
  error: string | null;
}

/** Format-native target for an inline inspection preview, never a SQL Run. */
export type ParquetPreviewScope =
  | { kind: "file" }
  | { kind: "schemaField"; fieldPath: string }
  | { kind: "rowGroup"; rowGroup: number }
  | { kind: "columnChunk"; rowGroup: number; column: number }
  | {
      kind: "page";
      rowGroup: number;
      column: number;
      page: number;
    };

export type InspectionPreviewScope = ParquetPreviewScope;

export type InspectionPreviewSemantics =
  | "logicalRows"
  | "columnValues"
  | "pageRows";

interface InspectionRowsPreviewEnvelope {
  /** False when total is only a lower bound established by one lookahead row. */
  totalIsExact?: boolean;
  kind: "rows";
  evidenceOrigin: "native" | "browserMock";
  offset: number;
  limit: number;
  total: number;
  /** Engine labels and families of the retained columns, in schema order. */
  columns: ResultColumn[];
  /** The retained window rows in scope order, exactly as the Worker encoded them. */
  table: Table;
  capturedColumns: number;
  totalColumns: number;
  /** Rows were dropped at the encoded response budget. */
  byteLimited: boolean;
  /** Top-level string and binary cells were truncated to this many characters. */
  cellCharacterLimit: number;
  truncatedCells: number;
  warnings: string[];
  /** Replaced together with this Preview slot; never accumulated as history. */
  remoteReadSummary?: RemoteReadSummary;
}

export interface ParquetPreviewPositions {
  kind: "parquet";
  /** Native Row Group ownership for each retained row; not a projected data column. */
  rowGroupOrdinals: number[];
  /**
   * Physical Page ownership for each retained row. `null` means this Preview
   * scope does not carry a trustworthy Page-to-row mapping; it is never guessed.
   */
  pageOrdinals: Array<number | null>;
  /** Offset within the owning physical Page; null when ownership is unproven. */
  pageRowOffsets: Array<number | null>;
  rowRangeSource?: ParquetPageRowRangeSource;
}

export type InspectionPreviewPositions = { kind: "none" } | ParquetPreviewPositions;

export type InspectionRowsPreview = InspectionRowsPreviewEnvelope & (
  | { semantics: "logicalRows"; positions: InspectionPreviewPositions }
  | { semantics: "columnValues" | "pageRows"; positions: ParquetPreviewPositions }
);

export interface InspectionUnavailablePreview {
  kind: "unavailable";
  evidenceOrigin: "native" | "browserMock";
  code: string;
  message: string;
  warnings: string[];
  remoteReadSummary?: RemoteReadSummary;
}

export type InspectionDataPreview =
  | InspectionRowsPreview
  | InspectionUnavailablePreview;

export interface InspectionPreviewState {
  requestId: string;
  scope: InspectionPreviewScope;
  scopeKey: string;
  offset: number;
  limit: number;
  /** Bounded successful offsets for navigation; no previous result windows. */
  navigationOffsets: readonly number[];
  data: InspectionDataPreview | null;
  loading: boolean;
  error: string | null;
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
// Inspection Document (ADR-0155 P5)
//
// The format-neutral account a plugin publishes of one Session: an outline
// tree and pages of typed blocks, rendered by the one Document renderer. The
// Rust definition in `prisena-model` (`document.rs`) is authoritative; these
// types mirror it and `src/formats/frontend/documentModel.ts` decodes every
// payload against the same bounds. Values are evidence: text, paths and
// revisions are shown verbatim.
// ---------------------------------------------------------------------------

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
  | { readonly kind: "absent"; readonly reason: string };

export type DocumentValueKind = Exclude<DocumentValue["kind"], "absent">;

/** A plugin Function the Workbench may call with the Session's handle. */
export interface DocumentOperationRef {
  readonly functionId: string;
  readonly request: Readonly<Record<string, unknown>>;
}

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

export type DocumentBlock =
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
      /** The whole population when the rows are a prefix of it. */
      readonly total?: number;
      /** A retained projection returning this page again with more rows. */
      readonly more?: DocumentOperationRef;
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
  /** Rendered only by a renderer a frontend module registered for `kind`. */
  | { readonly type: "custom"; readonly kind: string; readonly payload: unknown };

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
  readonly pageId?: string;
  readonly count?: number;
  readonly children: readonly DocumentOutlineNode[];
}

export interface InspectionDocument {
  readonly schemaVersion: "prisena-inspection-document-v1";
  readonly title: string;
  readonly outline: readonly DocumentOutlineNode[];
  /** The first page is the Session's landing page. */
  readonly pages: readonly DocumentPage[];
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
  readonly warnings: readonly string[];
}

/** A deferred page as its Session projected it so far. */
export type DocumentPageState =
  | { readonly status: "loading"; readonly requestId: string }
  | { readonly status: "loaded"; readonly page: DocumentPage }
  | { readonly status: "failed"; readonly requestId: string; readonly error: string };

/** One File Tab's window of one `rows` block. */
export interface DocumentRowsState {
  readonly requestId: string;
  readonly offset: number;
  readonly limit: number;
  readonly loading: boolean;
  readonly data: DocumentRowsWindow | null;
  readonly error: string | null;
}

/** What the Document renderer and projections read for one File Tab. */
export interface DocumentSessionView {
  readonly overview: DocumentOverview;
  /** Deferred pages projected so far, by page id; Session evidence. */
  readonly pages: Readonly<Record<string, DocumentPageState>>;
  /** This File Tab's `rows` windows, by `<pageId>/<blockIndex>`. */
  readonly rows: Readonly<Record<string, DocumentRowsState>>;
}

// ---------------------------------------------------------------------------
// Quick Look (ADR-0087)
//
// One bounded zero-I/O projection of a Session's already-retained structure as
// two axes and their crossed cells, for one subject. The card that draws it
// knows no format: every word it prints and every address it opens comes from
// the account, which is why the axis words below are keys the catalog renders
// rather than sentences the projection wrote.
// ---------------------------------------------------------------------------

/** Which node of the Session's retained structure the picture is drawn for. */
export type QuickLookSubject =
  /**
   * The whole target, or the rows of it whose label holds `rowFilter`.
   *
   * The filter is part of the SUBJECT and never a state of one (the owner's
   * decision of 2026-09-12): a filtered target has its own folded/all pair, its
   * own remembered ask and its own bounds, so a picture is never both elided
   * and partially filtered — and a table whose whole `all` is refused has an
   * exit, because the bounds are computed on the rows that matched. Absent
   * rather than empty when nothing is filtered, so the request a Route sends is
   * the one it has always sent.
   */
  | { kind: "target"; rowFilter?: string }
  | { kind: "parquetRowGroup"; rowGroup: number }
  | { kind: "parquetColumnChunk"; rowGroup: number; column: number };

/**
 * How much of one subject's layer a picture draws.
 *
 * Exactly two states and never a third (ADR-0087, Phase 7): `folded` is the
 * whole layer in an elided form — an axis longer than the folded bounds becomes
 * that many ranges — and `all` is the whole layer with nothing elided on either
 * axis. A picture is never both elided and not fully loaded, which is why the
 * cap and the opened range that used to sit between these two are gone.
 */
export type QuickLookDetail = "folded" | "all";

export interface QuickLookRequest {
  subject: QuickLookSubject;
  detail: QuickLookDetail;
}

/** The format's own words, as keys the catalog renders. */
export type QuickLookAxisKind = "rowGroup" | "column" | "page" | "pagePosition";

export type QuickLookLeafKind = "page";
export type QuickLookRecordWord = "rows" | "values";

export interface QuickLookLoad {
  bytes: number;
  /** Null when this layer declares no such reading. */
  records: number | null;
  deleteRecords: number | null;
  leaves: number;
}

/** Typed identity of a node the picture can open. Never a route. */
export type QuickLookIdentity =
  | { kind: "parquetRowGroup"; rowGroup: number }
  | { kind: "parquetColumnChunk"; rowGroup: number; column: number }
  | { kind: "parquetPage"; rowGroup: number; column: number; page: number }
  /**
   * One leaf column of a Parquet target, across every Row Group (ADR-0087,
   * Phase 10). Not an arena node like the three above it — a column is not one
   * Column Chunk — but a column does have its own page, the Schema field page,
   * and `fieldId` is what addresses it: the leaf's dotted path, which is the
   * string the native mints `SchemaField.id` from. The ordinal is the axis
   * position the head was drawn at, so a reading can be told from an address.
   */
  | { kind: "parquetColumn"; column: number; fieldId: string };

export interface QuickLookHead {
  key: string;
  /** Verbatim evidence (a partition value, a column path, "p3"); never translated. */
  label: string;
  short: string;
  load: QuickLookLoad;
  identity: QuickLookIdentity | null;
  /**
   * Present on a folded range: how many heads it stands for. Only a `folded`
   * account carries any, and a folded head opens nothing — it has no identity
   * and no gesture, because the one way past a fold is the whole layer.
   */
  folded: number | null;
}

export type QuickLookFlag = "dictionary";

export interface QuickLookCell {
  row: number;
  column: number;
  load: QuickLookLoad;
  identity: QuickLookIdentity | null;
  flags: QuickLookFlag[];
  /**
   * A non-additive population beneath an exact cell, counted in one of the
   * account's own axis words; absent on folded cells and on any cell that
   * stands for more than one node, because a distinct count is neither summed
   * nor inherited from one member of a range.
   */
  nestedCount?: { kind: QuickLookAxisKind; count: number };
}

export interface QuickLookRibbonMember {
  key: string;
  label: string;
  /** The member's own lead reading, verbatim. */
  lead: string;
  bytes: number;
  identity: QuickLookIdentity | null;
  folded: number | null;
}

export interface QuickLookRibbonHead {
  key: string;
  kind: "footer" | "columnIndex" | "offsetIndex" | "bloomFilters";
  label: string;
  lead: string | null;
  bytes: number;
  members: QuickLookRibbonMember[];
  /** Consecutive memberless heads with `chain: true` are drawn joined by an arrow. */
  chain: boolean;
}

/**
 * What a filter kept, counted in members and before anything folded.
 *
 * Members rather than drawn heads: a filtered account that folded 300 matching
 * partitions into 24 ranges still matched 300 of them, and "24 of 5,000" would
 * state the bound where the reader asked about the table.
 */
export interface QuickLookRowFilter {
  /** The text the rows were matched against, trimmed as the subject carries it. */
  text: string;
  matched: number;
  of: number;
}

/**
 * The scale a filtered picture is coloured on: the WHOLE subject's load and the
 * crossings it is spread over (the owner's decision of 2026-09-12).
 *
 * A filtered picture that recomputed its even share over the rows that survived
 * would recolour every cell as the list shortened, and a coordinate that reads
 * red beside three peers and yellow beside five hundred is a reading of the
 * filter rather than of the table. `crossings` counts the crossings the whole
 * subject's cells occupy, which is what `evenShare` divides by.
 */
export interface QuickLookScale {
  load: QuickLookLoad;
  crossings: number;
}

export type QuickLookCoverage =
  | { kind: "complete"; leaves: number }
  | { kind: "notApplicable"; reason: string }
  | { kind: "notRetained"; axis: string; attempted: number; limit: number }
  | { kind: "unavailable"; reason: string };

export interface QuickLookAccount {
  subject: QuickLookSubject;
  /** Which of the two states this account is; it decides which bounds hold it. */
  detail: QuickLookDetail;
  rowKind: QuickLookAxisKind;
  columnKind: QuickLookAxisKind;
  rowsNative: boolean;
  columnsNative: boolean;
  leafKind: QuickLookLeafKind;
  recordWord: QuickLookRecordWord;
  rows: QuickLookHead[];
  columns: QuickLookHead[];
  cells: QuickLookCell[];
  /** Only on a `target` subject; a layer beneath it inherits nothing. */
  ribbon: QuickLookRibbonHead[] | null;
  /**
   * What the subject's row filter kept, and only when it carries one, so an
   * unfiltered account is the one this contract published before filters
   * existed.
   */
  rowFilter?: QuickLookRowFilter;
  /** The whole subject's scale, published under the same condition. */
  scale?: QuickLookScale;
  coverage: QuickLookCoverage;
  provenance: "accountDerived";
  /** Labels the account had to fold or omit, as terms the caption states. */
  notes: string[];
}

export interface QuickLookState {
  requestId: string;
  request: QuickLookRequest;
  data: QuickLookAccount | null;
  loading: boolean;
  error: string | null;
}

/** The bounded Parquet level windows for one physical file. */
export interface ParquetLevels {
  rowGroups: RowGroup[];
  rowGroupOffset: number;
  rowGroupLimit: number;
  rowGroupTotal: number;
  /** Lightweight structural labels accumulated from bounded arena projections. */
  columnPaths: Record<number, string>;
  columnChunks: Record<number, ColumnChunkPage>;
  /** Retains only the currently reachable bounded Page metadata window. */
  pages: Record<string, ParquetPagePage>;
}

export interface ParquetInspectorData extends ParquetLevels {
  /** The Session's own target; the Parquet fields below are empty for any other. */
  targetKind: TargetKind;
  overview: ParquetFileOverview | null;
  /**
   * Present exactly for a Session presented by the generic Inspection
   * Document path: its document, projected pages and this Tab's windows.
   */
  document?: DocumentSessionView;
  /**
   * Quick Look accounts this Session has projected, keyed by
   * `quickLookKey(request)` (ADR-0087). One bounded zero-I/O
   * projection per subject; the map lives with the Session so a route change
   * inside the Tab never re-asks for a picture the Session already holds.
   */
  quickLook: Record<string, QuickLookState>;

  /** Retains only the current Route's bounded inline data window. */
  preview: InspectionPreviewState | null;
  /** One replaceable detail snapshot projected by the current physical Page Route. */
  pageDetail: InspectionPageDetailState | null;
  query: QueryRun | null;
}

export type InspectorData = ParquetInspectorData;

/** What every target's inspector can do, whatever its kind. */
export interface SharedInspectorActions {
  selectSection(section: SectionKey): void;
  loadPreview(scope: InspectionPreviewScope, offset: number): Promise<void>;
  dismissPreview(): void;
  updateQueryDraft(sql: string): void;
  runQuery(sql: string): Promise<void>;
  /** Cancel only the unfinished Query owned by this File Tab. */
  cancelQuery?(): Promise<void>;
  /**
   * Asks the Session for one Quick Look Account (ADR-0087).
   *
   * A page never calls this on mount — the Route asks, in
   * `useInspectionSessionIO` — so the one caller here is a reader opening a
   * folded range in place, which is a gesture and not a route.
   */
  loadQuickLook(request: QuickLookRequest): Promise<void>;
  /** Asks this subject's picture for the rows its cap hid. Tab state. */
  expandQuickLook(key: string): void;
  /** Points the Tab at one picture node or Outline node, or at none. */
  setQuickLookHover(key: string | null): void;
  /**
   * Narrows one target's picture to the rows whose label holds `text`
   * (ADR-0087, Phase 13).
   *
   * The key is the route's own unfiltered folded key, and the text is what the
   * reader typed: the Tab holds it at once so the input never lags a keystroke,
   * and the host asks the Session for the filtered subject it names. An empty
   * text is the whole target again.
   */
  setQuickLookRowFilter(key: string, text: string): void;
  /**
   * Project one deferred Inspection Document page again, or, with a block
   * index, the page its `table` block's `more` operation returns. Route
   * changes load deferred pages on their own; this is a reader's Retry.
   */
  loadDocumentPage?(pageId: string, blockIndex?: number): Promise<void>;
  /** Read one window of a Document `rows` block into this File Tab. */
  loadDocumentRows?(pageId: string, blockIndex: number, offset: number): Promise<void>;
}

/** Navigation inside one physical Parquet file's levels. */
export interface ParquetLevelActions {
  loadRowGroupPage(offset: number): Promise<void>;
  selectRowGroup(ordinal: number): Promise<void>;
  loadColumnChunkPage(
    rowGroup: number,
    offset: number,
    owner?: "route" | "outline",
  ): Promise<void>;
  selectColumn(column: ColumnChunk): void;
  loadParquetPagePage(
    rowGroup: number,
    column: number,
    offset: number,
    owner?: "route" | "outline",
  ): Promise<void>;
  selectParquetPage(page: ParquetPage): void;
  /** Explicitly loads the bounded physical evidence for the current Page. */
  loadParquetPageDetail(
    rowGroup: number,
    column: number,
    page: number,
  ): Promise<void>;
  /** Clears only the File Tab's retained Page Detail and derived Tool context. */
  dismissPageDetail(): void;
}

export interface ParquetInspectorActions
  extends SharedInspectorActions, ParquetLevelActions {
  /** The target these actions are bound to: the Session's own. */
  targetKind: TargetKind;
  pickFile(): Promise<void>;
}

export type InspectorActions = ParquetInspectorActions;

export interface InspectorUiState {
  activeSection: SectionKey;
  selectedRowGroup: number | null;
  selectedColumn: ColumnChunk | null;
  queryDraft: string;
  busy:
    | "opening"
    | "row-groups"
    | "columns"
    | "pages"
    | "outline-pages"
    | "preview"
    | "query"
    | null;
  error: string | null;
  errorCategory: InspectorErrorCategory | null;
  /**
   * The `folded` account keys whose subjects the reader asked to see in full
   * (ADR-0087). Tab state rather than Session state: which of the two states of
   * detail a subject is read at is a reading posture, so it survives every move
   * within the Tab and dies with it.
   */
  quickLookExpanded: string[];
  /**
   * The one node the Tab is pointing at — a Quick Look head or cell key, or an
   * Outline node id. One id, so the picture, the Outline and the page's
   * collection can only ever ring the same node.
   */
  quickLookHover: string | null;
  /**
   * What a target's picture is narrowed by, keyed by the route's own unfiltered
   * folded key (ADR-0087, Phase 13). Tab state like the two above: a filter is
   * which rows the reader is looking for, and the filtered subject it names is
   * what the host asks the Session for.
   */
  quickLookRowFilter: Record<string, string>;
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
  | { kind: "opened"; overview: FileOverview };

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

export type ParquetFileRoute =
  | { page: "overview" }
  | { page: "schema" }
  | { page: "schema-field"; fieldId: string }
  | { page: "row-groups" }
  | { page: "row-group"; rowGroup: number }
  | { page: "column-chunk"; rowGroup: number; column: number }
  | {
      page: "page";
      rowGroup: number;
      column: number;
      parquetPage: number;
    }
  | {
      /** Read-only viewer for the bounded payload sample already retained. */
      page: "page-stored-payload";
      rowGroup: number;
      column: number;
      parquetPage: number;
    };

/** Only standalone Parquet Sessions admit a compiled plugin's private File page. */
export interface PluginParquetFileRoute {
  page: "plugin";
  providerId: string;
  key: string;
}
export type StandaloneParquetFileRoute = ParquetFileRoute | PluginParquetFileRoute;

/**
 * One page of a Session's Inspection Document (ADR-0155 P5). The landing
 * page is addressed as `overview`; every other page by its document id.
 */
export interface DocumentPageRoute {
  page: "document";
  pageId: string;
}

/**
 * A target's File Route: the Parquet page structure its bespoke plugin
 * presents, a plugin's private page, or a page of an Inspection Document.
 */
export type FileRoute = { kind: TargetKind; page: StandaloneParquetFileRoute | DocumentPageRoute };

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
  data: InspectorData;
  /** Run Tab-owned immutable content, separate from Session data projection. */
  runSnapshot?: QueryRun | null;
  /** The Run pages this Run's own evidence offers. */
  runPages?: readonly RunRoutePage[] | null;
  /** Frozen producer, including minimum-Open plugins without a data overview. */
  producer?: WorkerPresentationBinding | null;
  /** Bounded Session evidence loaded lazily by the shared Outline. */
  outline?: {
    pages: Record<string, ParquetPagePage>;
    pendingColumn: {
      rowGroup: number;
      offset: number;
    } | null;
    pendingPage: {
      rowGroup: number;
      column: number;
      offset: number;
    } | null;
  };
  /** Session-owned latest successful Run; distinct from a Run Tab's snapshot. */
  latestRun: QueryRun | null;
  ui: InspectorUiState;
  actions: InspectorActions;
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
