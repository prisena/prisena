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

export interface SchemaField {
  id: string;
  name: string;
  logicalType: string;
  physicalType: string;
  repetition: "REQUIRED" | "OPTIONAL" | "REPEATED";
  fieldId?: number;
  children?: SchemaField[];
}

export interface FileOverview {
  sessionId: string;
  sourceName: string;
  sourcePath: string;
  sourceRevision: string;
  fileSize: number;
  parquetVersion: string;
  createdBy: string;
  rowCount: number;
  rowGroupCount: number;
  leafColumnCount: number;
  compressedBytes: number;
  uncompressedBytes: number;
  footerBytes: number;
  modifiedAt: string;
  codecSummary: string[];
  hasColumnIndex: boolean;
  hasOffsetIndex: boolean;
  hasBloomFilter: boolean;
  schema: SchemaField[];
  warnings: string[];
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
  logicalType: string;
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
  rowGroup: number;
  column: number;
  offset: number;
  limit: number;
  total: number;
  items: ParquetPage[];
  warnings: string[];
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

export type ParquetPreviewSemantics =
  | "logicalRows"
  | "columnValues"
  | "pageRows";

export interface ParquetRowsPreview {
  kind: "rows";
  evidenceOrigin: "native" | "browserMock";
  semantics: ParquetPreviewSemantics;
  offset: number;
  limit: number;
  total: number;
  columns: ResultColumn[];
  rows: Array<Array<string | number | boolean | null>>;
  /** Native Row Group ownership for each retained row; not a projected data column. */
  rowGroupOrdinals: number[];
  capturedLeafColumns: number;
  totalLeafColumns: number;
  byteLimited: boolean;
  rowRangeSource?: ParquetPageRowRangeSource;
  warnings: string[];
}

export interface ParquetUnavailablePreview {
  kind: "unavailable";
  evidenceOrigin: "native" | "browserMock";
  code: string;
  message: string;
  warnings: string[];
}

export type ParquetDataPreview =
  | ParquetRowsPreview
  | ParquetUnavailablePreview;

export interface InspectionPreviewState {
  requestId: string;
  scope: ParquetPreviewScope;
  scopeKey: string;
  offset: number;
  limit: number;
  data: ParquetDataPreview | null;
  loading: boolean;
  error: string | null;
}

export interface ResultColumn {
  name: string;
  type: string;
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

export interface QueryResult {
  runId: string;
  status: "completed" | "failed" | "cancelled";
  durationMs: number;
  sql: string;
  planEvidence: PlanEvidence;
  columns: ResultColumn[];
  rows: Array<Array<string | number | boolean | null>>;
  totalRows: number;
  totalBatches: number;
  batches: ArrowBatchSummary[];
}

export interface InspectorData {
  overview: FileOverview | null;
  rowGroups: RowGroup[];
  rowGroupOffset: number;
  rowGroupLimit: number;
  rowGroupTotal: number;
  columnChunks: Record<number, ColumnChunkPage>;
  /** Retains only the currently reachable bounded Page metadata window. */
  pages: Record<string, ParquetPagePage>;
  /** Retains only the current Route's bounded inline data window. */
  preview: InspectionPreviewState | null;
  query: QueryResult | null;
}

export interface InspectorActions {
  pickFile(): Promise<void>;
  selectSection(section: SectionKey): void;
  loadRowGroupPage(offset: number): Promise<void>;
  selectRowGroup(ordinal: number): Promise<void>;
  loadColumnChunkPage(rowGroup: number, offset: number): Promise<void>;
  selectColumn(column: ColumnChunk): void;
  loadParquetPagePage(
    rowGroup: number,
    column: number,
    offset: number,
  ): Promise<void>;
  selectParquetPage(page: ParquetPage): void;
  loadPreview(scope: ParquetPreviewScope, offset: number): Promise<void>;
  dismissPreview(): void;
  updateQueryDraft(sql: string): void;
  runQuery(sql: string): Promise<void>;
}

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
    | "preview"
    | "query"
    | null;
  error: string | null;
  errorCategory: InspectorErrorCategory | null;
}

export type PaneId = string;

export type WorkspaceRootKind = "localDirectory";

/** A discovery boundary. It never owns an Inspection Session or evidence. */
export interface WorkspaceRoot {
  kind: WorkspaceRootKind;
  rootId: string;
  displayName: string;
  displayPath: string;
}

export type WorkspaceEntryKind = "directory" | "parquetCandidate";

/** Opaque, read-only discovery reference returned by a Workspace Root. */
export interface WorkspaceEntry {
  entryId: string;
  parentEntryId?: string;
  kind: WorkspaceEntryKind;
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
  /** Direct children for directories; Parquet candidates have no children. */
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
}

export type FileRoute =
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
    };

export type RunRoutePage = "summary" | "plans" | "results" | "arrow";

export type InspectionRoute =
  | { root: "file"; file: FileRoute }
  | { root: "query" }
  | { root: "run"; page: RunRoutePage };

export interface InspectionSessionReference {
  sessionId: string;
  sourceName: string;
  sourcePath: string;
  sourceRevision: string;
  fileSize: number;
  modifiedAt: string;
  openedAt: string;
  duplicateOrdinal: number;
}

export type FileTabRoute = Exclude<InspectionRoute, { root: "run" }>;
export type RunTabRoute = Extract<InspectionRoute, { root: "run" }>;

export type InspectionTabBinding = InspectionSessionReference & {
  hasError: boolean;
  closing: boolean;
} & (
  | {
      tabId: string;
      kind: "file";
      route: FileTabRoute;
    }
  | {
      tabId: string;
      kind: "run";
      route: RunTabRoute;
      runId: string;
    }
);

export interface InspectionSessionBinding {
  tab: InspectionTabBinding;
  route: InspectionRoute;
  data: InspectorData;
  ui: InspectorUiState;
  actions: InspectorActions;
}

export interface WorkspacePaneBinding {
  id: PaneId;
  tabs: InspectionTabBinding[];
  activeTabId: string | null;
  activeSession: InspectionSessionBinding | null;
}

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

export interface InspectorWorkspaceActions {
  openFile(): Promise<void>;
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
  activatePane(paneId: PaneId): void;
  activateTab(paneId: PaneId, tabId: string): void;
  closeTab(tabId: string): Promise<void>;
  moveTab(tabId: string, targetPaneId: PaneId, targetIndex?: number): void;
  moveTabToNewColumn(tabId: string): void;
  openLatestRevision(
    tabId: string,
    target: "current" | "other-column",
  ): Promise<void>;
  dismissError(sessionId?: string): void;
  navigate(tabId: string, route: InspectionRoute): void;
  setSplitRatio(splitId: string, ratio: number): void;
}

export interface WorkbenchProps {
  browserPreview?: boolean;
  workspaceRoots: WorkspaceRootBinding[];
  panes: WorkspacePaneBinding[];
  layout: WorkspaceSplitNode;
  activePaneId: PaneId;
  opening: boolean;
  runningSessionId: string | null;
  error: string | null;
  errorCategory: InspectorErrorCategory | null;
  workspaceActions: InspectorWorkspaceActions;
}
