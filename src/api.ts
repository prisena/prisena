import { invoke } from "@tauri-apps/api/core";
import {
  makeMockColumnChunks,
  makeMockPaimonEntries,
  makeMockParquetPageDetail,
  makeMockParquetPages,
  makeMockParquetPreview,
  mockDelay,
  mockOverview,
  mockPaimonFileReferences,
  mockPaimonManifests,
  mockPaimonOverview,
  mockQueryResult,
  mockRowGroups,
  mockWorkspaceEntriesByParent,
  mockWorkspaceOverviewByEntry,
  mockWorkspaceRoot,
  mockWorkspaceRootEntries,
} from "./mockData";
import type {
  ArrowBatchSummary,
  ColumnChunk,
  ContainmentReport,
  FileOverview,
  OpenAttemptPhase,
  OpenAttemptSnapshot,
  PaimonDrillIn,
  PaimonEntryAvailability,
  PaimonManifest,
  PaimonManifestEntry,
  PaimonManifestEntryPage,
  PaimonManifestPage,
  PaimonRetainedValueWindow,
  PaimonTableOverview,
  ParquetFileOverview,
  QueryAvailability,
  PlanArtifact,
  PlanCompleteness,
  PlanEvidence,
  PlanEvidenceDiagnostic,
  PlanEvidenceLimits,
  PlanMetricUnit,
  PlanProjection,
  PlanProjectionNode,
  ParquetDataPreview,
  ParquetPage,
  ParquetPageDecodedEntries,
  ParquetPageDetail,
  ParquetPageKind,
  ParquetPageLayoutKind,
  ParquetPagePage,
  ParquetPageRowRangeSource,
  ParquetPreviewScope,
  ParquetPreviewSemantics,
  RunMetric,
  QueryResult,
  ResultColumn,
  RunTargetBinding,
  RowGroup,
  SchemaField,
  WorkspaceActivation,
  WorkspaceEntry,
  WorkspaceEntryPage,
  WorkspaceRoot,
} from "./types";

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

export interface Page<T> {
  status: "available";
  offset: number;
  limit: number;
  total: number;
  items: T[];
}

export interface PickResult {
  canceled: boolean;
  file: FileOverview | null;
}

export interface WorkspaceRootPickResult {
  canceled: boolean;
  root: WorkspaceRoot | null;
}

let browserSessionSequence = 0;
let browserRunSequence = 0;
let browserWorkspaceGeneration = 0;
let openRequestSequence = 0;

/** Correlation only; it grants no path, Session, or File Reference authority. */
export function createOpenRequestId(): string {
  openRequestSequence += 1;
  return `open-${Date.now().toString(36)}-${openRequestSequence.toString(36)}`;
}

interface BrowserSessionRecord {
  entryId: string | null;
  overview: FileOverview;
}

const primaryMockEntryId = mockWorkspaceRootEntries.find(
  (entry) => entry.kind === "parquetCandidate"
)?.entryId ?? null;
const browserSessions = new Map<string, BrowserSessionRecord>([
  [mockOverview.sessionId, { entryId: primaryMockEntryId, overview: mockOverview }],
]);
const browserWorkspaceRoots = new Set<string>();

function freshMockOverview<T extends FileOverview>(
  template: T,
  entryId: string | null = primaryMockEntryId,
): T {
  browserSessionSequence += 1;
  const overview = {
    ...template,
    sessionId: `${template.sessionId}-open-${browserSessionSequence}`,
  };
  browserSessions.set(overview.sessionId, { entryId, overview });
  return overview;
}

/**
 * The mock session's Parquet overview, whether it is a Parquet target or the
 * data file a Paimon target has drilled into. The mock's data files stand in
 * for the same shape, so the Parquet windows describe both.
 */
function browserParquetOverview(sessionId: string): ParquetFileOverview {
  const { overview } = browserSession(sessionId);
  return overview.targetKind === "parquetFile" ? overview : mockOverview;
}

function browserPaimonSession(sessionId: string): PaimonTableOverview {
  const { overview } = browserSession(sessionId);
  if (overview.targetKind !== "paimonTable") {
    throw new Error("Mock Inspection Session is not a Paimon table");
  }
  return overview;
}

function browserSession(sessionId: string): BrowserSessionRecord {
  const session = browserSessions.get(sessionId);
  if (!session) throw new Error("Mock Inspection Session is not open");
  return session;
}

export const isTauri = () => (
  typeof window !== "undefined" && Boolean(window.__TAURI_INTERNALS__)
);

const number = (value: unknown, fallback = 0) =>
  typeof value === "number" && Number.isFinite(value) ? value : fallback;

const text = (value: unknown, fallback = "") =>
  typeof value === "string" ? value : fallback;

const record = (value: unknown): Record<string, unknown> =>
  value && typeof value === "object" ? (value as Record<string, unknown>) : {};

const array = (value: unknown): unknown[] => (Array.isArray(value) ? value : []);

function normalizeSchemaField(value: unknown, prefix = "field"): SchemaField {
  const raw = record(value);
  const name = text(raw.name, prefix);
  const repetition = text(raw.repetition).toUpperCase();
  return {
    id: text(raw.id, `${prefix}.${name}`),
    name,
    logicalType: text(raw.dataType ?? raw.logicalType, "Unknown"),
    physicalType: text(raw.physicalType, "DERIVED"),
    repetition:
      repetition === "REQUIRED" || repetition === "REPEATED"
        ? repetition
        : raw.nullable === false
          ? "REQUIRED"
          : "OPTIONAL",
    fieldId: typeof raw.fieldId === "number" ? raw.fieldId : undefined,
    children: array(raw.children).map((child, index) =>
      normalizeSchemaField(child, `${prefix}.${index}`),
    ),
  };
}

function normalizeOverview(value: unknown): FileOverview | null {
  const envelope = record(value);
  if (envelope.canceled === true) return null;
  const raw = record(envelope.file ?? envelope.overview ?? value);
  if (Object.keys(raw).length === 0) return null;
  // Route on the discriminator the native layer sends. An absent kind is the
  // browser mock, which only ever describes a Parquet file.
  if (raw.targetKind === "paimonTable") return normalizePaimonOverview(raw);
  if (raw.targetKind !== undefined && raw.targetKind !== "parquetFile") {
    throw new Error("Inspection session returned an unsupported target kind");
  }
  return normalizeParquetOverview(raw);
}

function normalizeParquetOverview(
  raw: Record<string, unknown>,
): ParquetFileOverview {
  const path = text(raw.path ?? raw.sourcePath, "Local Parquet");
  const arrowSchema = array(raw.arrowSchema ?? raw.schema);
  return {
    targetKind: "parquetFile",
    sessionId: text(raw.sessionId, path),
    sourceName: text(raw.name ?? raw.sourceName, path.split("/").pop() ?? "Parquet source"),
    sourcePath: path,
    sourceRevision: text(raw.sourceRevision, "observed local revision"),
    fileSize: number(raw.sizeBytes ?? raw.fileSize),
    parquetVersion: text(raw.parquetVersion, "unknown"),
    createdBy: text(raw.createdBy, "unknown writer"),
    rowCount: number(raw.rowCount),
    rowGroupCount: number(raw.rowGroupCount),
    leafColumnCount: number(raw.leafColumnCount, arrowSchema.length),
    compressedBytes: number(raw.compressedBytes ?? raw.sizeBytes ?? raw.fileSize),
    uncompressedBytes: number(
      raw.uncompressedBytes,
      number(raw.sizeBytes ?? raw.fileSize),
    ),
    footerBytes: number(raw.footerBytes),
    modifiedAt: text(raw.modifiedAt, "observed now"),
    codecSummary: array(raw.codecSummary).map((item) => text(item)).filter(Boolean),
    hasColumnIndex: raw.hasColumnIndex !== false,
    hasOffsetIndex: raw.hasOffsetIndex !== false,
    hasBloomFilter: raw.hasBloomFilter === true,
    schema: arrowSchema.map((field, index) => normalizeSchemaField(field, `root.${index}`)),
    warnings: array(raw.warnings).map((item) => text(item)).filter(Boolean),
  };
}

function optionalNumber(value: unknown): number | undefined {
  return typeof value === "number" && Number.isFinite(value) ? value : undefined;
}

function stringList(value: unknown): string[] {
  return array(value).map((item) => text(item)).filter(Boolean);
}

function normalizeContainment(value: unknown): ContainmentReport {
  const raw = record(value);
  const status = raw.status;
  if (status !== "clean" && status !== "rejected" && status !== "boundExceeded") {
    throw new Error("Paimon table returned an unsupported containment status");
  }
  return {
    status,
    validatedEntries: number(raw.validatedEntries),
    validatedBytes: number(raw.validatedBytes),
    truncatedRejections: raw.truncatedRejections === true,
    rejections: array(raw.rejections).map((item) => {
      const rejection = record(item);
      return {
        scope: text(rejection.scope, "unknown"),
        origin: text(rejection.origin),
        rejectedPath: text(rejection.rejectedPath),
        reason: text(rejection.reason),
      };
    }),
  };
}

function normalizeQueryAvailability(value: unknown): QueryAvailability {
  const raw = record(value);
  if (raw.status === "enabled") return { status: "enabled" };
  if (raw.status === "disabled") {
    return { status: "disabled", reason: requiredText(raw.reason, "reason") };
  }
  throw new Error("Paimon table returned an unsupported query availability");
}

function normalizePaimonOverview(
  raw: Record<string, unknown>,
): PaimonTableOverview {
  const path = text(raw.sourcePath, "Local Paimon table");
  return {
    targetKind: "paimonTable",
    sessionId: requiredText(raw.sessionId, "sessionId"),
    sourceName: text(raw.sourceName, path.split("/").pop() ?? "Paimon table"),
    sourcePath: path,
    sourceRevision: requiredText(raw.sourceRevision, "sourceRevision"),
    fileSize: number(raw.fileSize),
    modifiedAt: text(raw.modifiedAt),
    branch: text(raw.branch, "main"),
    snapshotId: optionalNumber(raw.snapshotId),
    schemaId: number(raw.schemaId),
    snapshotVersion: optionalNumber(raw.snapshotVersion),
    commitKind: optionalText(raw.commitKind),
    commitUser: optionalText(raw.commitUser),
    commitIdentifier: optionalNumber(raw.commitIdentifier),
    totalRecordCount: optionalNumber(raw.totalRecordCount),
    deltaRecordCount: optionalNumber(raw.deltaRecordCount),
    changelogRecordCount: optionalNumber(raw.changelogRecordCount),
    manifestCount: number(raw.manifestCount),
    manifestEntryCount: number(raw.manifestEntryCount),
    dataFileCount: number(raw.dataFileCount),
    indexFileCount: number(raw.indexFileCount),
    primaryKeys: stringList(raw.primaryKeys),
    partitionKeys: stringList(raw.partitionKeys),
    fields: array(raw.fields).map((item) => {
      const field = record(item);
      return {
        id: number(field.id),
        name: text(field.name),
        dataType: text(field.dataType, "Unknown"),
        nullable: field.nullable !== false,
        description: optionalText(field.description),
        primaryKey: field.primaryKey === true,
        partitionKey: field.partitionKey === true,
      };
    }),
    options: array(raw.options).map((item) => {
      const option = record(item);
      return { key: text(option.key), value: text(option.value) };
    }),
    snapshotJson: optionalText(raw.snapshotJson),
    schemaJson: optionalText(raw.schemaJson),
    containment: normalizeContainment(raw.containment),
    query: normalizeQueryAvailability(raw.query),
    warnings: stringList(raw.warnings),
  };
}

function normalizeEntryAvailability(value: unknown): PaimonEntryAvailability {
  const raw = record(value);
  if (raw.status === "decoded") return { status: "decoded" };
  if (raw.status === "unavailable") {
    return { status: "unavailable", reason: requiredText(raw.reason, "reason") };
  }
  throw new Error("Paimon manifest returned an unsupported entry availability");
}

function normalizeManifest(value: unknown): PaimonManifest {
  const raw = record(value);
  const role = raw.role;
  if (
    role !== "base" && role !== "delta" && role !== "changelog" && role !== "index"
  ) {
    throw new Error("Paimon manifest returned an unsupported role");
  }
  return {
    reference: requiredText(raw.reference, "reference"),
    fileName: requiredText(raw.fileName, "fileName"),
    role,
    declaredFileSize: optionalNumber(raw.declaredFileSize),
    observedFileSize: number(raw.observedFileSize),
    numAddedFiles: optionalNumber(raw.numAddedFiles),
    numDeletedFiles: optionalNumber(raw.numDeletedFiles),
    schemaId: optionalNumber(raw.schemaId),
    version: optionalNumber(raw.version),
    minBucket: optionalNumber(raw.minBucket),
    maxBucket: optionalNumber(raw.maxBucket),
    minLevel: optionalNumber(raw.minLevel),
    maxLevel: optionalNumber(raw.maxLevel),
    entryCount: number(raw.entryCount),
    entries: normalizeEntryAvailability(raw.entries),
  };
}

/**
 * A File Reference is opaque and only the validated walk mints one, so the
 * frontend carries it verbatim and never constructs or edits it.
 */
function normalizeDrillIn(value: unknown): PaimonDrillIn {
  const raw = record(value);
  if (raw.status === "available") {
    return {
      status: "available",
      fileReference: requiredText(raw.fileReference, "fileReference"),
    };
  }
  if (raw.status === "unavailable") {
    return {
      status: "unavailable",
      fileReference: requiredText(raw.fileReference, "fileReference"),
      reason: requiredText(raw.reason, "reason"),
    };
  }
  if (raw.status === "notImplemented" || raw.status === "rejected") {
    return { status: raw.status, reason: requiredText(raw.reason, "reason") };
  }
  throw new Error("Paimon manifest entry returned an unsupported drill-in state");
}

function normalizeManifestEntry(value: unknown): PaimonManifestEntry {
  const raw = record(value);
  const fileFormat = raw.fileFormat;
  return {
    ordinal: number(raw.ordinal),
    kind: text(raw.kind, "unknown"),
    bucket: number(raw.bucket, -1),
    totalBuckets: number(raw.totalBuckets, -1),
    level: number(raw.level),
    fileName: text(raw.fileName),
    fileFormat:
      fileFormat === "parquet" || fileFormat === "orc" || fileFormat === "avro"
        ? fileFormat
        : "unknown",
    fileSize: number(raw.fileSize),
    rowCount: number(raw.rowCount),
    deleteRowCount: optionalNumber(raw.deleteRowCount),
    minSequenceNumber: number(raw.minSequenceNumber),
    maxSequenceNumber: number(raw.maxSequenceNumber),
    schemaId: number(raw.schemaId),
    creationTime: optionalText(raw.creationTime),
    embeddedIndexBytes: optionalNumber(raw.embeddedIndexBytes),
    externalPath: optionalText(raw.externalPath),
    extraFiles: stringList(raw.extraFiles),
    firstRowId: optionalNumber(raw.firstRowId),
    valueStatsCols: Array.isArray(raw.valueStatsCols)
      ? stringList(raw.valueStatsCols)
      : undefined,
    partitionBinaryRow: text(raw.partitionBinaryRow),
    partitionBytes: number(raw.partitionBytes),
    minKeyBytes: optionalNumber(raw.minKeyBytes),
    maxKeyBytes: optionalNumber(raw.maxKeyBytes),
    retainedValueReference: requiredText(
      raw.retainedValueReference,
      "retainedValueReference",
    ),
    nativeEntryBytes: number(raw.nativeEntryBytes),
    nativeEntryPreviewHex: text(raw.nativeEntryPreviewHex),
    nativeEntryPreviewTruncated: raw.nativeEntryPreviewTruncated === true,
    drillIn: normalizeDrillIn(raw.drillIn),
  };
}

function requiredText(value: unknown, field: string): string {
  if (typeof value !== "string" || value.length === 0) {
    throw new Error(`Workspace response is missing ${field}`);
  }
  return value;
}

function optionalText(value: unknown): string | undefined {
  return typeof value === "string" && value.length > 0 ? value : undefined;
}

function normalizeWorkspaceRoot(value: unknown): WorkspaceRoot {
  const raw = record(value);
  if (raw.kind !== "localDirectory") {
    throw new Error("Workspace root returned an unsupported kind");
  }
  return {
    kind: "localDirectory",
    rootId: requiredText(raw.rootId, "rootId"),
    displayName: requiredText(raw.displayName, "displayName"),
    displayPath: requiredText(raw.displayPath, "displayPath"),
  };
}

function normalizeWorkspaceEntry(value: unknown): WorkspaceEntry {
  const raw = record(value);
  const kind = raw.kind;
  if (
    kind !== "directory"
    && kind !== "paimonTableCandidate"
    && kind !== "parquetCandidate"
  ) {
    throw new Error("Workspace entry returned an unsupported kind");
  }
  return {
    entryId: requiredText(raw.entryId, "entryId"),
    parentEntryId: optionalText(raw.parentEntryId),
    kind,
    name: requiredText(raw.name, "name"),
    relativeDisplayPath: requiredText(
      raw.relativeDisplayPath,
      "relativeDisplayPath",
    ),
  };
}

function normalizeWorkspaceEntryPage(
  value: unknown,
  expectedRootId: string,
  expectedParentEntryId: string | undefined,
): WorkspaceEntryPage {
  const raw = record(value);
  const rootId = requiredText(raw.rootId, "rootId");
  const parentEntryId = optionalText(raw.parentEntryId);
  if (rootId !== expectedRootId || parentEntryId !== expectedParentEntryId) {
    throw new Error("Workspace entry page does not match the requested parent");
  }
  if (!Number.isSafeInteger(raw.generation) || number(raw.generation, -1) < 0) {
    throw new Error("Workspace entry page returned an invalid generation");
  }
  const items = array(raw.items).map(normalizeWorkspaceEntry);
  if (items.some((item) => item.parentEntryId !== expectedParentEntryId)) {
    throw new Error("Workspace entry page contains an entry under another parent");
  }
  return {
    rootId,
    parentEntryId,
    generation: raw.generation as number,
    items,
    nextCursor: optionalText(raw.nextCursor),
    truncated: raw.truncated === true,
  };
}

function normalizeWorkspaceActivation(value: unknown): WorkspaceActivation {
  const raw = record(value);
  if (raw.kind === "existing") {
    const sessionIds = array(raw.sessionIds).map((sessionId) =>
      requiredText(sessionId, "sessionIds[]")
    );
    return {
      kind: "existing",
      sessionIds: [...new Set(sessionIds)],
      sourceRevision: requiredText(raw.sourceRevision, "sourceRevision"),
    };
  }
  if (raw.kind === "opened") {
    const overview = normalizeOverview(raw.overview);
    if (!overview) {
      throw new Error("Workspace activation did not return a file overview");
    }
    return { kind: "opened", overview };
  }
  throw new Error("Workspace activation returned an invalid response");
}

const OPEN_ATTEMPT_PHASES: readonly OpenAttemptPhase[] = [
  "bindingRevision",
  "capturingMetadata",
  "capturingChildren",
  "finalValidation",
  "admission",
  "publishing",
  "canceling",
];

const OPEN_ATTEMPT_STATUSES = [
  "running",
  "canceling",
  "succeeded",
  "failed",
  "canceled",
] as const;

function requiredOpenAttemptBoolean(value: unknown, field: string): boolean {
  if (typeof value !== "boolean") {
    throw new Error(`Open attempt returned an invalid ${field}`);
  }
  return value;
}

function normalizeOpenAttempt(
  value: unknown,
  expectedOpenRequestId: string,
): OpenAttemptSnapshot {
  const raw = record(value);
  const openRequestId = requiredText(raw.openRequestId, "openRequestId");
  if (openRequestId !== expectedOpenRequestId) {
    throw new Error("Open attempt response does not match the requested correlation ID");
  }
  if (
    typeof raw.status !== "string"
    || !OPEN_ATTEMPT_STATUSES.includes(
      raw.status as typeof OPEN_ATTEMPT_STATUSES[number],
    )
  ) {
    throw new Error("Open attempt returned an invalid status");
  }
  const progress = record(raw.progress);
  if (
    typeof progress.phase !== "string"
    || !OPEN_ATTEMPT_PHASES.includes(progress.phase as OpenAttemptPhase)
  ) {
    throw new Error("Open attempt returned an invalid phase");
  }
  return {
    openRequestId,
    status: raw.status as OpenAttemptSnapshot["status"],
    progress: {
      phase: progress.phase as OpenAttemptPhase,
      completedUnits: requiredNonNegativeInteger(
        progress.completedUnits,
        "completedUnits",
      ),
      totalUnits: optionalNonNegativeInteger(progress.totalUnits, "totalUnits"),
      cancelRequested: requiredOpenAttemptBoolean(
        progress.cancelRequested,
        "cancelRequested",
      ),
      deadlineExceeded: requiredOpenAttemptBoolean(
        progress.deadlineExceeded,
        "deadlineExceeded",
      ),
      sealed: requiredOpenAttemptBoolean(progress.sealed, "sealed"),
      elapsedMillis: requiredNonNegativeInteger(
        progress.elapsedMillis,
        "elapsedMillis",
      ),
      retainedBytes: requiredNonNegativeInteger(
        progress.retainedBytes,
        "retainedBytes",
      ),
      reservedRetainedBytes: requiredNonNegativeInteger(
        progress.reservedRetainedBytes,
        "reservedRetainedBytes",
      ),
      workingBytes: requiredNonNegativeInteger(
        progress.workingBytes,
        "workingBytes",
      ),
      accountedHighWaterBytes: requiredNonNegativeInteger(
        progress.accountedHighWaterBytes,
        "accountedHighWaterBytes",
      ),
      metadataSourceReadBytes: requiredNonNegativeInteger(
        progress.metadataSourceReadBytes,
        "metadataSourceReadBytes",
      ),
      witnessedSubjects: requiredNonNegativeInteger(
        progress.witnessedSubjects,
        "witnessedSubjects",
      ),
      providerPaths: requiredNonNegativeInteger(
        progress.providerPaths,
        "providerPaths",
      ),
      opaqueHandles: requiredNonNegativeInteger(
        progress.opaqueHandles,
        "opaqueHandles",
      ),
      inFlightBlockingTasks: requiredNonNegativeInteger(
        progress.inFlightBlockingTasks,
        "inFlightBlockingTasks",
      ),
      openSubjects: requiredNonNegativeInteger(
        progress.openSubjects,
        "openSubjects",
      ),
      outstandingReservations: requiredNonNegativeInteger(
        progress.outstandingReservations,
        "outstandingReservations",
      ),
    },
    failure: optionalText(raw.failure),
  };
}

function normalizeRowGroup(value: unknown): RowGroup {
  const raw = record(value);
  const compressedBytes = number(raw.compressedSize ?? raw.compressedBytes);
  const totalByteSize = number(raw.totalByteSize, compressedBytes);
  return {
    ordinal: number(raw.index ?? raw.ordinal),
    rows: number(raw.numRows ?? raw.rows),
    columns: number(raw.columnCount ?? raw.columns),
    compressedBytes,
    uncompressedBytes: number(raw.uncompressedBytes, totalByteSize),
    offset: number(raw.fileOffset ?? raw.offset),
    totalByteSize,
    indexCoverage: number(raw.indexCoverage, 1),
    bloomCoverage: number(raw.bloomCoverage),
    sortKey: text(raw.sortKey) || undefined,
  };
}

function availability(offset: unknown, length: unknown) {
  return number(offset, -1) >= 0 || number(length) > 0 ? "NotLoaded" : "NotPresent";
}

function normalizeAvailability(value: unknown, offset: unknown, length: unknown) {
  if (value === "Loaded" || value === "NotLoaded" || value === "NotPresent") {
    return value;
  }
  return availability(offset, length);
}

function normalizeColumnChunk(value: unknown, rowGroup: number): ColumnChunk {
  const raw = record(value);
  const stats = record(raw.statistics);
  return {
    rowGroup,
    ordinal: number(raw.index ?? raw.ordinal),
    path: text(raw.path, `column_${number(raw.index ?? raw.ordinal)}`),
    physicalType: text(raw.physicalType, "UNKNOWN"),
    logicalType: text(raw.logicalType, "—"),
    codec: text(raw.compression ?? raw.codec, "UNCOMPRESSED"),
    encodings: array(raw.encodings).map((item) => text(item)).filter(Boolean),
    values: number(raw.numValues ?? raw.values),
    nullCount:
      typeof stats.nullCount === "number"
        ? stats.nullCount
        : typeof raw.nullCount === "number"
          ? raw.nullCount
          : null,
    compressedBytes: number(raw.compressedSize ?? raw.compressedBytes),
    uncompressedBytes: number(raw.uncompressedSize ?? raw.uncompressedBytes),
    dataOffset: number(raw.dataPageOffset ?? raw.dataOffset ?? raw.byteStart),
    min: text(stats.min ?? raw.min, "—"),
    max: text(stats.max ?? raw.max, "—"),
    columnIndex: normalizeAvailability(
      raw.columnIndex,
      raw.columnIndexOffset,
      raw.columnIndexLength,
    ),
    offsetIndex: normalizeAvailability(
      raw.offsetIndex,
      raw.offsetIndexOffset,
      raw.offsetIndexLength,
    ),
    bloomFilter: normalizeAvailability(
      raw.bloomFilter,
      raw.bloomFilterOffset,
      raw.bloomFilterLength,
    ),
  };
}

const PARQUET_PAGE_KINDS: readonly ParquetPageKind[] = [
  "dictionary",
  "dataPageV1",
  "dataPageV2",
  "index",
  "unknown",
];

const PARQUET_ROW_RANGE_SOURCES: readonly ParquetPageRowRangeSource[] = [
  "offsetIndex",
  "pageHeader",
  "flatValueCount",
  "unknown",
];

const PARQUET_PREVIEW_SEMANTICS: readonly ParquetPreviewSemantics[] = [
  "logicalRows",
  "physicalFileRows",
  "columnValues",
  "pageRows",
];

const DEFAULT_PARQUET_PAGE_LIMIT = 100;
const MAX_PARQUET_PAGE_LIMIT = 500;
const DEFAULT_PARQUET_PREVIEW_LIMIT = 50;
const MAX_PARQUET_PREVIEW_LIMIT = 100;
const MAX_PARQUET_PREVIEW_LEAF_COLUMNS = 64;
const MAX_PARQUET_PREVIEW_CELL_CHARS = 4_096;
const MAX_PARQUET_WARNINGS = 16;
const MAX_PARQUET_PAGE_DETAIL_LAYOUT_SECTIONS = 3;
const MAX_PARQUET_PAGE_DETAIL_DECODED_ENTRIES = 100;
const MAX_PARQUET_PAGE_DETAIL_DECODED_TOTAL = 100_000;
const MAX_PARQUET_PAGE_DETAIL_DISPLAY_CHARS = 512;
const MAX_PARQUET_PAGE_DETAIL_PREFIX_BYTES = 64;
const MAX_PARQUET_PAGE_DETAIL_PAYLOAD_BYTES = 8 * 1024 * 1024;

function requiredNonNegativeInteger(value: unknown, field: string): number {
  if (!Number.isSafeInteger(value) || (value as number) < 0) {
    throw new Error(`Parquet response returned an invalid ${field}`);
  }
  return value as number;
}

function optionalNonNegativeInteger(
  value: unknown,
  field: string,
): number | undefined {
  return value === null || value === undefined
    ? undefined
    : requiredNonNegativeInteger(value, field);
}

function requiredEnum<T extends string>(
  value: unknown,
  values: readonly T[],
  field: string,
): T {
  if (typeof value !== "string" || !values.includes(value as T)) {
    throw new Error(`Parquet response returned an invalid ${field}`);
  }
  return value as T;
}

function requiredArray(value: unknown, field: string): unknown[] {
  if (!Array.isArray(value)) {
    throw new Error(`Parquet response returned an invalid ${field}`);
  }
  return value;
}

function effectiveRequestLimit(
  value: number,
  fallback: number,
  maximum: number,
  field: string,
): number {
  const validated = requiredNonNegativeInteger(value, field);
  return validated === 0 ? fallback : Math.min(validated, maximum);
}

function normalizeParquetPage(
  value: unknown,
  expectedRowGroup: number,
  expectedColumn: number,
): ParquetPage {
  const raw = record(value);
  const rowGroup = requiredNonNegativeInteger(raw.rowGroup, "Page rowGroup");
  const column = requiredNonNegativeInteger(raw.column, "Page column");
  if (rowGroup !== expectedRowGroup || column !== expectedColumn) {
    throw new Error("Parquet Page does not belong to the requested Column Chunk");
  }
  const ordinal = requiredNonNegativeInteger(raw.ordinal, "Page ordinal");
  const dataPageOrdinal = optionalNonNegativeInteger(
    raw.dataPageOrdinal,
    "data Page ordinal",
  );
  const kind = requiredEnum(raw.kind, PARQUET_PAGE_KINDS, "Page kind");
  const rowRangeSource = requiredEnum(
    raw.rowRangeSource,
    PARQUET_ROW_RANGE_SOURCES,
    "Page rowRangeSource",
  );
  const firstRowIndex = optionalNonNegativeInteger(
    raw.firstRowIndex,
    "Page firstRowIndex",
  );
  const rowCount = optionalNonNegativeInteger(raw.rowCount, "Page rowCount");
  const previewUnavailableReason = optionalText(raw.previewUnavailableReason);
  if (typeof raw.previewAvailable !== "boolean") {
    throw new Error("Parquet response returned an invalid Page previewAvailable");
  }
  const previewAvailable = raw.previewAvailable === true;
  if (!previewAvailable && !previewUnavailableReason) {
    throw new Error("Unavailable Parquet Page preview is missing its reason");
  }
  const dataPage = kind === "dataPageV1" || kind === "dataPageV2";
  if (dataPage !== (dataPageOrdinal !== undefined)) {
    throw new Error("Parquet Page returned inconsistent physical and Data Page identity");
  }
  if (previewAvailable && (
    !dataPage
    || firstRowIndex === undefined
    || rowCount === undefined
    || rowRangeSource === "unknown"
    || previewUnavailableReason !== undefined
  )) {
    throw new Error("Parquet Page returned inconsistent preview row-range evidence");
  }
  return {
    rowGroup,
    column,
    ordinal,
    dataPageOrdinal,
    kind,
    encoding: optionalText(raw.encoding),
    offset: requiredNonNegativeInteger(raw.offset, "Page offset"),
    headerBytes: requiredNonNegativeInteger(raw.headerBytes, "Page headerBytes"),
    compressedBytes: requiredNonNegativeInteger(
      raw.compressedBytes,
      "Page compressedBytes",
    ),
    uncompressedBytes: requiredNonNegativeInteger(
      raw.uncompressedBytes,
      "Page uncompressedBytes",
    ),
    numValues: optionalNonNegativeInteger(raw.numValues, "Page numValues"),
    numRows: optionalNonNegativeInteger(raw.numRows, "Page numRows"),
    numNulls: optionalNonNegativeInteger(raw.numNulls, "Page numNulls"),
    firstRowIndex,
    rowCount,
    rowRangeSource,
    previewAvailable,
    previewUnavailableReason,
  };
}

function normalizeParquetPagePage(
  value: unknown,
  expectedRowGroup: number,
  expectedColumn: number,
  expectedOffset: number,
  requestedLimit: number,
): ParquetPagePage {
  const raw = record(value);
  if (raw.status !== "available") {
    throw new Error("Parquet Page window did not return available retained structure");
  }
  const rowGroup = requiredNonNegativeInteger(raw.rowGroup, "Page page rowGroup");
  const column = requiredNonNegativeInteger(raw.column, "Page page column");
  if (rowGroup !== expectedRowGroup || column !== expectedColumn) {
    throw new Error("Parquet Page window does not match the requested Column Chunk");
  }
  const offset = requiredNonNegativeInteger(raw.offset, "Page window offset");
  const limit = requiredNonNegativeInteger(raw.limit, "Page window limit");
  const total = requiredNonNegativeInteger(raw.total, "Page window total");
  const expectedLimit = effectiveRequestLimit(
    requestedLimit,
    DEFAULT_PARQUET_PAGE_LIMIT,
    MAX_PARQUET_PAGE_LIMIT,
    "requested Page window limit",
  );
  const expectedStart = Math.min(
    requiredNonNegativeInteger(expectedOffset, "requested Page window offset"),
    total,
  );
  if (offset !== expectedStart || limit !== expectedLimit) {
    throw new Error("Parquet Page window does not match the requested pagination");
  }
  const rawItems = requiredArray(raw.items, "Page window items");
  if (rawItems.length > limit || offset + rawItems.length > total) {
    throw new Error("Parquet Page window exceeds its declared pagination bounds");
  }
  const items = rawItems.map((item) => (
    normalizeParquetPage(item, rowGroup, column)
  ));
  if (items.some((item, index) => item.ordinal !== offset + index)) {
    throw new Error("Parquet Page window returned non-contiguous physical ordinals");
  }
  const rawWarnings = requiredArray(raw.warnings, "Page warnings");
  if (rawWarnings.length > MAX_PARQUET_WARNINGS) {
    throw new Error("Parquet Page window exceeds its warning limit");
  }
  return {
    status: "available",
    rowGroup,
    column,
    offset,
    limit,
    total,
    items,
    warnings: rawWarnings
      .map((warning) => requiredText(warning, "Page warning")),
  };
}

const PARQUET_PAGE_LAYOUT_KINDS: readonly ParquetPageLayoutKind[] = [
  "repetitionLevels",
  "definitionLevels",
  "encodedValues",
  "dictionaryValues",
];

function requiredBoolean(value: unknown, field: string): boolean {
  if (typeof value !== "boolean") {
    throw new Error(`Parquet response returned an invalid ${field}`);
  }
  return value;
}

function optionalBoolean(value: unknown, field: string): boolean | undefined {
  return value === null || value === undefined
    ? undefined
    : requiredBoolean(value, field);
}

function optionalParquetDetailText(
  value: unknown,
  field: string,
): string | undefined {
  if (value === null || value === undefined) return undefined;
  if (typeof value !== "string" || value.length === 0) {
    throw new Error(`Parquet response returned an invalid ${field}`);
  }
  return value;
}

function optionalFiniteNonNegativeNumber(
  value: unknown,
  field: string,
): number | undefined {
  if (value === null || value === undefined) return undefined;
  if (typeof value !== "number" || !Number.isFinite(value) || value < 0) {
    throw new Error(`Parquet response returned an invalid ${field}`);
  }
  return value;
}

function requiredHex(value: unknown, field: string, sampledBytes: number): string {
  if (
    typeof value !== "string"
    || !/^[0-9a-f]*$/i.test(value)
    || value.length !== sampledBytes * 2
  ) {
    throw new Error(`Parquet response returned an invalid ${field}`);
  }
  return value;
}

function normalizeParquetPageDetail(
  value: unknown,
  expectedRowGroup: number,
  expectedColumn: number,
  expectedPage: number,
): ParquetPageDetail {
  const raw = record(value);
  if (raw.evidenceOrigin !== "native") {
    throw new Error("Native Parquet Page Detail returned an invalid evidence origin");
  }
  const rowGroup = requiredNonNegativeInteger(raw.rowGroup, "Page Detail rowGroup");
  const column = requiredNonNegativeInteger(raw.column, "Page Detail column");
  const page = requiredNonNegativeInteger(raw.page, "Page Detail page");
  if (
    rowGroup !== expectedRowGroup
    || column !== expectedColumn
    || page !== expectedPage
  ) {
    throw new Error("Parquet Page Detail does not match the requested physical Page");
  }
  const maxDefinitionLevel = requiredNonNegativeInteger(
    raw.maxDefinitionLevel,
    "Page Detail maxDefinitionLevel",
  );
  const maxRepetitionLevel = requiredNonNegativeInteger(
    raw.maxRepetitionLevel,
    "Page Detail maxRepetitionLevel",
  );

  const rawHeader = record(raw.header);
  const header = {
    kind: requiredEnum(rawHeader.kind, PARQUET_PAGE_KINDS, "Page Detail kind"),
    fileOffset: requiredNonNegativeInteger(rawHeader.fileOffset, "Page Detail fileOffset"),
    headerBytes: requiredNonNegativeInteger(rawHeader.headerBytes, "Page Detail headerBytes"),
    compressedBytes: requiredNonNegativeInteger(
      rawHeader.compressedBytes,
      "Page Detail compressedBytes",
    ),
    uncompressedBytes: requiredNonNegativeInteger(
      rawHeader.uncompressedBytes,
      "Page Detail uncompressedBytes",
    ),
    crc: optionalNonNegativeInteger(rawHeader.crc, "Page Detail crc"),
    valueEncoding: optionalParquetDetailText(
      rawHeader.valueEncoding,
      "Page Detail valueEncoding",
    ),
    definitionLevelEncoding: optionalParquetDetailText(
      rawHeader.definitionLevelEncoding,
      "Page Detail definitionLevelEncoding",
    ),
    repetitionLevelEncoding: optionalParquetDetailText(
      rawHeader.repetitionLevelEncoding,
      "Page Detail repetitionLevelEncoding",
    ),
    numValues: optionalNonNegativeInteger(rawHeader.numValues, "Page Detail numValues"),
    numRows: optionalNonNegativeInteger(rawHeader.numRows, "Page Detail numRows"),
    numNulls: optionalNonNegativeInteger(rawHeader.numNulls, "Page Detail numNulls"),
    dictionarySorted: optionalBoolean(rawHeader.dictionarySorted, "Page Detail dictionarySorted"),
    v2ValuesCompressed: optionalBoolean(
      rawHeader.v2ValuesCompressed,
      "Page Detail v2ValuesCompressed",
    ),
  } satisfies ParquetPageDetail["header"];
  const rawStorage = record(raw.storage);
  const sampledBytes = requiredNonNegativeInteger(
    rawStorage.sampledBytes,
    "Page Detail stored sampledBytes",
  );
  if (
    sampledBytes > MAX_PARQUET_PAGE_DETAIL_PREFIX_BYTES
    || sampledBytes > header.compressedBytes
  ) {
    throw new Error("Parquet Page Detail stored-byte sample exceeds its bounds");
  }
  const sampleTruncated = requiredBoolean(
    rawStorage.sampleTruncated,
    "Page Detail stored sampleTruncated",
  );
  if (sampleTruncated !== (sampledBytes < header.compressedBytes)) {
    throw new Error("Parquet Page Detail returned inconsistent stored-byte truncation");
  }
  const storage = {
    codec: requiredText(rawStorage.codec, "Page Detail codec"),
    compressionApplied: requiredBoolean(
      rawStorage.compressionApplied,
      "Page Detail compressionApplied",
    ),
    compressionRatio: optionalFiniteNonNegativeNumber(
      rawStorage.compressionRatio,
      "Page Detail compressionRatio",
    ),
    onDiskPrefixHex: requiredHex(
      rawStorage.onDiskPrefixHex,
      "Page Detail onDiskPrefixHex",
      sampledBytes,
    ),
    sampledBytes,
    sampleTruncated,
  } satisfies ParquetPageDetail["storage"];

  const rawLayout = record(raw.layout);
  const rawSections = requiredArray(rawLayout.sections, "Page Detail layout sections");
  if (rawSections.length > MAX_PARQUET_PAGE_DETAIL_LAYOUT_SECTIONS) {
    throw new Error("Parquet Page Detail exceeds its layout-section bound");
  }
  if (
    rawSections.length > 0
    && (
      header.compressedBytes > MAX_PARQUET_PAGE_DETAIL_PAYLOAD_BYTES
      || header.uncompressedBytes > MAX_PARQUET_PAGE_DETAIL_PAYLOAD_BYTES
    )
  ) {
    throw new Error("Parquet Page Detail materialized an oversized payload");
  }
  const seenKinds = new Set<ParquetPageLayoutKind>();
  let previousEnd = 0;
  const sections = rawSections.map((candidate) => {
    const section = record(candidate);
    const kind = requiredEnum(
      section.kind,
      PARQUET_PAGE_LAYOUT_KINDS,
      "Page Detail layout kind",
    );
    if (seenKinds.has(kind)) {
      throw new Error("Parquet Page Detail returned duplicate layout sections");
    }
    seenKinds.add(kind);
    const decompressedOffset = requiredNonNegativeInteger(
      section.decompressedOffset,
      "Page Detail decompressedOffset",
    );
    const byteLength = requiredNonNegativeInteger(
      section.byteLength,
      "Page Detail layout byteLength",
    );
    const sectionEnd = decompressedOffset + byteLength;
    if (
      !Number.isSafeInteger(sectionEnd)
      || sectionEnd > header.uncompressedBytes
    ) {
      throw new Error("Parquet Page Detail returned an invalid decompressed layout");
    }
    if (decompressedOffset !== previousEnd) {
      throw new Error("Parquet Page Detail did not return a complete decompressed layout");
    }
    previousEnd = sectionEnd;
    const sectionSampledBytes = requiredNonNegativeInteger(
      section.sampledBytes,
      "Page Detail layout sampledBytes",
    );
    if (
      sectionSampledBytes > MAX_PARQUET_PAGE_DETAIL_PREFIX_BYTES
      || sectionSampledBytes > byteLength
    ) {
      throw new Error("Parquet Page Detail layout sample exceeds its bounds");
    }
    const sectionSampleTruncated = requiredBoolean(
      section.sampleTruncated,
      "Page Detail layout sampleTruncated",
    );
    if (sectionSampleTruncated !== (sectionSampledBytes < byteLength)) {
      throw new Error("Parquet Page Detail returned inconsistent layout truncation");
    }
    return {
      kind,
      encoding: optionalParquetDetailText(
        section.encoding,
        "Page Detail layout encoding",
      ),
      decompressedOffset,
      byteLength,
      encodedPrefixHex: requiredHex(
        section.encodedPrefixHex,
        "Page Detail encodedPrefixHex",
        sectionSampledBytes,
      ),
      sampledBytes: sectionSampledBytes,
      sampleTruncated: sectionSampleTruncated,
    };
  });
  if (sections.length > 0 && previousEnd !== header.uncompressedBytes) {
    throw new Error("Parquet Page Detail did not return a complete decompressed layout");
  }

  const isDataPage = header.kind === "dataPageV1" || header.kind === "dataPageV2";
  const sectionKinds = sections.map((section) => section.kind);
  if (header.kind === "dictionary") {
    if (
      sections.length > 0
      && (sections.length !== 1 || sectionKinds[0] !== "dictionaryValues")
    ) {
      throw new Error("Parquet Page Detail layout contradicts its physical Page kind");
    }
  } else if (!isDataPage) {
    if (sections.length > 0) {
      throw new Error("Parquet Page Detail layout contradicts its physical Page kind");
    }
  } else if (sections.length > 0) {
    if (sectionKinds.includes("dictionaryValues")) {
      throw new Error("Parquet Page Detail layout contradicts its physical Page kind");
    }
    const expectedKinds: ParquetPageLayoutKind[] = [];
    if (maxRepetitionLevel > 0 && (header.numValues ?? 0) > 0) {
      expectedKinds.push("repetitionLevels");
    }
    if (maxDefinitionLevel > 0 && (header.numValues ?? 0) > 0) {
      expectedKinds.push("definitionLevels");
    }
    expectedKinds.push("encodedValues");
    if (
      sectionKinds.length !== expectedKinds.length
      || sectionKinds.some((kind, index) => kind !== expectedKinds[index])
    ) {
      throw new Error("Parquet Page Detail layout contradicts the column schema levels");
    }
  }

  const rawDecoded = record(raw.decodedEntries);
  let decodedEntries: ParquetPageDecodedEntries;
  if (rawDecoded.status === "unavailable") {
    decodedEntries = {
      status: "unavailable",
      code: requiredText(rawDecoded.code, "Page Detail unavailable code"),
      message: requiredText(rawDecoded.message, "Page Detail unavailable message"),
    };
  } else if (rawDecoded.status === "available") {
    if (!isDataPage || sections.length === 0) {
      throw new Error("Parquet Page Detail decoded entries contradict its physical Page kind");
    }
    if (
      header.compressedBytes > MAX_PARQUET_PAGE_DETAIL_PAYLOAD_BYTES
      || header.uncompressedBytes > MAX_PARQUET_PAGE_DETAIL_PAYLOAD_BYTES
      || (header.numValues ?? 0) > MAX_PARQUET_PAGE_DETAIL_DECODED_TOTAL
    ) {
      throw new Error("Parquet Page Detail decoded an oversized payload");
    }
    const total = requiredNonNegativeInteger(rawDecoded.total, "Page Detail decoded total");
    if (header.numValues === undefined || total !== header.numValues) {
      throw new Error("Parquet Page Detail decoded total does not match its Page header");
    }
    const rawItems = requiredArray(rawDecoded.items, "Page Detail decoded items");
    if (
      total > MAX_PARQUET_PAGE_DETAIL_DECODED_TOTAL
      ||
      rawItems.length > MAX_PARQUET_PAGE_DETAIL_DECODED_ENTRIES
      || rawItems.length > total
    ) {
      throw new Error("Parquet Page Detail exceeds its decoded-entry bound");
    }
    let expectedPhysicalValueOrdinal = 0;
    const items = rawItems.map((candidate, index) => {
      const item = record(candidate);
      const position = requiredNonNegativeInteger(
        item.position,
        "Page Detail decoded position",
      );
      if (position >= total) {
        throw new Error("Parquet Page Detail decoded position is outside its declared total");
      }
      if (position !== index) {
        throw new Error("Parquet Page Detail decoded positions are not a retained prefix");
      }
      const repetitionLevel = optionalNonNegativeInteger(
        item.repetitionLevel,
        "Page Detail repetitionLevel",
      );
      const definitionLevel = optionalNonNegativeInteger(
        item.definitionLevel,
        "Page Detail definitionLevel",
      );
      if (
        (repetitionLevel !== undefined && repetitionLevel > maxRepetitionLevel)
        || (definitionLevel !== undefined && definitionLevel > maxDefinitionLevel)
      ) {
        throw new Error("Parquet Page Detail decoded level exceeds the column schema");
      }
      if (
        (repetitionLevel !== undefined) !== (maxRepetitionLevel > 0)
        || (definitionLevel !== undefined) !== (maxDefinitionLevel > 0)
      ) {
        throw new Error("Parquet Page Detail decoded level presence does not match the column schema levels");
      }
      const physicalValuePresent = requiredBoolean(
        item.physicalValuePresent,
        "Page Detail physicalValuePresent",
      );
      const expectedPhysicalValue = definitionLevel === undefined
        || definitionLevel === maxDefinitionLevel;
      if (physicalValuePresent !== expectedPhysicalValue) {
        throw new Error("Parquet Page Detail decoded physical-value presence contradicts its definition level");
      }
      const physicalValueOrdinal = optionalNonNegativeInteger(
        item.physicalValueOrdinal,
        "Page Detail physicalValueOrdinal",
      );
      if (
        (physicalValueOrdinal !== undefined) !== physicalValuePresent
        || (physicalValueOrdinal !== undefined
          && physicalValueOrdinal !== expectedPhysicalValueOrdinal)
      ) {
        throw new Error("Parquet Page Detail returned inconsistent physical-value ordinals");
      }
      if (physicalValueOrdinal !== undefined) {
        expectedPhysicalValueOrdinal += 1;
      }
      const decodedPhysicalValue = typeof item.decodedPhysicalValue === "string"
        ? item.decodedPhysicalValue
        : undefined;
      if (
        (physicalValuePresent && decodedPhysicalValue === undefined)
        || (!physicalValuePresent && decodedPhysicalValue !== undefined)
        || (decodedPhysicalValue !== undefined
          && [...decodedPhysicalValue].length > MAX_PARQUET_PAGE_DETAIL_DISPLAY_CHARS)
      ) {
        throw new Error("Parquet Page Detail returned inconsistent decoded-value evidence");
      }
      const displayTruncated = requiredBoolean(
        item.displayTruncated,
        "Page Detail displayTruncated",
      );
      if (!physicalValuePresent && displayTruncated) {
        throw new Error("Parquet Page Detail returned inconsistent decoded-value evidence");
      }
      return {
        position,
        repetitionLevel,
        definitionLevel,
        physicalValueOrdinal,
        physicalValuePresent,
        decodedPhysicalValue,
        displayTruncated,
      };
    });
    const truncated = requiredBoolean(rawDecoded.truncated, "Page Detail truncated");
    if (truncated !== (items.length < total)) {
      throw new Error("Parquet Page Detail returned inconsistent decoded truncation");
    }
    decodedEntries = {
      status: "available",
      total,
      items,
      truncated,
      byteLimited: requiredBoolean(rawDecoded.byteLimited, "Page Detail byteLimited"),
    };
  } else {
    throw new Error("Parquet Page Detail returned an unsupported decoded status");
  }

  const rawWarnings = requiredArray(raw.warnings, "Page Detail warnings");
  if (rawWarnings.length > MAX_PARQUET_WARNINGS) {
    throw new Error("Parquet Page Detail exceeds its warning limit");
  }
  return {
    evidenceOrigin: "native",
    rowGroup,
    column,
    page,
    columnPath: requiredText(raw.columnPath, "Page Detail columnPath"),
    physicalType: requiredText(raw.physicalType, "Page Detail physicalType"),
    maxDefinitionLevel,
    maxRepetitionLevel,
    header,
    storage,
    layout: { sections },
    decodedEntries,
    warnings: rawWarnings.map((warning) => requiredText(warning, "Page Detail warning")),
  };
}

function normalizeParquetPreview(
  value: unknown,
  expectedOffset: number,
  requestedLimit: number,
  expectedScope: ParquetPreviewScope,
  throughFileReference = false,
): ParquetDataPreview {
  const raw = record(value);
  if (raw.evidenceOrigin !== "native") {
    throw new Error("Native Parquet preview returned an invalid evidence origin");
  }
  const rawWarnings = requiredArray(raw.warnings, "preview warnings");
  if (rawWarnings.length > MAX_PARQUET_WARNINGS) {
    throw new Error("Native Parquet preview exceeds its warning limit");
  }
  const warnings = rawWarnings
    .map((warning) => requiredText(warning, "preview warning"));
  if (raw.kind === "unavailable") {
    return {
      kind: "unavailable",
      evidenceOrigin: "native",
      code: requiredText(raw.code, "preview code"),
      message: requiredText(raw.message, "preview message"),
      warnings,
    };
  }
  if (raw.kind !== "rows") {
    throw new Error("Native Parquet preview returned an unsupported kind");
  }
  const rawColumns = requiredArray(raw.columns, "preview columns");
  if (rawColumns.length > MAX_PARQUET_PREVIEW_LEAF_COLUMNS) {
    throw new Error("Native Parquet preview exceeds its column limit");
  }
  const columns = rawColumns.map((candidate) => {
    const column = record(candidate);
    return {
      name: requiredText(column.name, "preview column name"),
      type: requiredText(column.type ?? column.dataType, "preview column type"),
    };
  });
  const rows = requiredArray(raw.rows, "preview rows").map((candidate) => {
    const row = array(candidate).map((cell) => {
      if (
        (typeof cell === "string"
          && [...cell].length <= MAX_PARQUET_PREVIEW_CELL_CHARS)
        || typeof cell === "number"
        || typeof cell === "boolean"
        || cell === null
      ) return cell;
      throw new Error("Native Parquet preview returned an invalid cell");
    });
    if (row.length !== columns.length) {
      throw new Error("Native Parquet preview row width does not match its columns");
    }
    return row;
  });
  const rowGroupOrdinals = requiredArray(
    raw.rowGroupOrdinals,
    "preview Row Group ordinals",
  ).map((ordinal) => requiredNonNegativeInteger(
    ordinal,
    "preview Row Group ordinal",
  ));
  if (rowGroupOrdinals.length !== rows.length) {
    throw new Error("Native Parquet preview Row Group evidence does not match its rows");
  }
  const pageOrdinals = requiredArray(
    raw.pageOrdinals,
    "preview Page ordinals",
  ).map((ordinal) => ordinal === null
    ? null
    : requiredNonNegativeInteger(ordinal, "preview Page ordinal"));
  if (pageOrdinals.length !== rows.length) {
    throw new Error("Native Parquet preview Page evidence does not match its rows");
  }
  const pageRowOffsets = requiredArray(
    raw.pageRowOffsets,
    "preview Page row offsets",
  ).map((pageOffset, index) => {
    if (pageOffset === null) return null;
    if (pageOrdinals[index] === null) {
      throw new Error("Native Parquet preview returned a Page-local offset without Page ownership");
    }
    return requiredNonNegativeInteger(pageOffset, "preview Page row offset");
  });
  if (pageRowOffsets.length !== rows.length) {
    throw new Error("Native Parquet preview Page-local offsets do not match its rows");
  }
  const rowRangeSource = raw.rowRangeSource === null
    || raw.rowRangeSource === undefined
    ? undefined
    : requiredEnum(
        raw.rowRangeSource,
        PARQUET_ROW_RANGE_SOURCES,
        "preview rowRangeSource",
      );
  const offset = requiredNonNegativeInteger(raw.offset, "preview offset");
  const limit = requiredNonNegativeInteger(raw.limit, "preview limit");
  const total = requiredNonNegativeInteger(raw.total, "preview total");
  const expectedLimit = effectiveRequestLimit(
    requestedLimit,
    DEFAULT_PARQUET_PREVIEW_LIMIT,
    MAX_PARQUET_PREVIEW_LIMIT,
    "requested preview limit",
  );
  if (
    offset !== Math.min(
      requiredNonNegativeInteger(expectedOffset, "requested preview offset"),
      total,
    )
    || limit !== expectedLimit
    || rows.length > limit
    || offset + rows.length > total
  ) {
    throw new Error("Native Parquet preview does not match its pagination bounds");
  }
  const semantics = requiredEnum(
    raw.semantics,
    PARQUET_PREVIEW_SEMANTICS,
    "preview semantics",
  );
  const expectedSemantics = parquetPreviewSemanticsForScope(
    expectedScope,
    throughFileReference,
  );
  if (semantics !== expectedSemantics) {
    throw new Error("Native Parquet preview semantics do not match the requested preview scope");
  }
  if ((semantics === "pageRows") !== (rowRangeSource !== undefined)) {
    throw new Error("Native Parquet preview returned inconsistent Page row evidence");
  }
  for (let index = 0; index < rows.length; index += 1) {
    const pageOrdinal = pageOrdinals[index];
    const pageRowOffset = pageRowOffsets[index];
    if ((pageOrdinal === null) !== (pageRowOffset === null)) {
      throw new Error("Native Parquet preview returned inconsistent Page ownership");
    }
    if (expectedScope.kind === "columnChunk" && index > 0) {
      const previousPageOrdinal = pageOrdinals[index - 1];
      const previousPageRowOffset = pageRowOffsets[index - 1];
      if (
        pageOrdinal !== null
        && pageRowOffset !== null
        && previousPageOrdinal === pageOrdinal
        && previousPageRowOffset !== null
        && pageRowOffset !== previousPageRowOffset + 1
      ) {
        throw new Error(
          "Native Column Chunk Preview returned non-contiguous Page-local row offsets",
        );
      }
    }
    if (
      expectedScope.kind === "rowGroup"
      || expectedScope.kind === "columnChunk"
      || expectedScope.kind === "page"
    ) {
      if (rowGroupOrdinals[index] !== expectedScope.rowGroup) {
        throw new Error("Native Parquet preview row does not belong to the requested Row Group");
      }
    }
    if (expectedScope.kind === "page") {
      if (pageOrdinal !== expectedScope.page) {
        throw new Error("Native Parquet preview row does not belong to the requested physical Page");
      }
      if (pageRowOffset !== offset + index) {
        throw new Error("Native Page Preview returned an invalid Page-local row offset");
      }
    } else if (
      expectedScope.kind !== "columnChunk"
      && (pageOrdinal !== null || pageRowOffset !== null)
    ) {
      throw new Error("Native Parquet preview returned Page ownership outside a Page-addressable scope");
    }
  }
  const capturedLeafColumns = requiredNonNegativeInteger(
    raw.capturedLeafColumns,
    "preview capturedLeafColumns",
  );
  const totalLeafColumns = requiredNonNegativeInteger(
    raw.totalLeafColumns,
    "preview totalLeafColumns",
  );
  if (
    capturedLeafColumns > totalLeafColumns
    || capturedLeafColumns > MAX_PARQUET_PREVIEW_LEAF_COLUMNS
  ) {
    throw new Error("Native Parquet preview returned invalid leaf-column counts");
  }
  if (typeof raw.byteLimited !== "boolean") {
    throw new Error("Native Parquet preview returned an invalid byteLimited flag");
  }
  return {
    kind: "rows",
    evidenceOrigin: "native",
    semantics,
    offset,
    limit,
    total,
    columns,
    rows,
    rowGroupOrdinals,
    pageOrdinals,
    pageRowOffsets,
    capturedLeafColumns,
    totalLeafColumns,
    byteLimited: raw.byteLimited === true,
    rowRangeSource,
    warnings,
  };
}

function parquetPreviewSemanticsForScope(
  scope: ParquetPreviewScope,
  throughFileReference: boolean,
): ParquetPreviewSemantics {
  if (scope.kind === "columnChunk") return "columnValues";
  if (scope.kind === "page") return "pageRows";
  return throughFileReference ? "physicalFileRows" : "logicalRows";
}

/**
 * Null rather than a guessed shape when the Run carries no binding, so a reader
 * is told the Revision is unknown instead of shown a fabricated one.
 */
function normalizeRunTargetBinding(value: unknown): RunTargetBinding | null {
  if (value === null || value === undefined) return null;
  const raw = record(value);
  const sourceName = text(raw.sourceName);
  const sourceRevision = text(raw.sourceRevision);
  if (raw.targetKind === "paimonTable") {
    return {
      targetKind: "paimonTable",
      sourceName,
      sourceRevision,
      branch: text(raw.branch),
      snapshotId: number(raw.snapshotId),
      schemaId: number(raw.schemaId),
    };
  }
  if (raw.targetKind !== "parquetFile") return null;
  return { targetKind: "parquetFile", sourceName, sourceRevision };
}

function normalizeResultColumn(value: unknown): ResultColumn {
  const raw = record(value);
  return {
    name: text(raw.name, "column"),
    type: text(raw.dataType ?? raw.type, "Unknown"),
  };
}

function normalizeBatch(value: unknown): ArrowBatchSummary {
  const raw = record(value);
  const index = number(raw.index ?? raw.sequence);
  return {
    id: text(raw.id, `batch-${index}`),
    partition: number(raw.partition),
    sequence: index,
    rows: number(raw.rowCount ?? raw.rows),
    columns: number(raw.columnCount ?? raw.columns),
    logicalBytes: number(raw.logicalBytes ?? raw.memoryBytes),
    allocationBytes: number(raw.allocationBytes ?? raw.memoryBytes),
    nullCount: number(raw.nullCount),
    schemaFingerprint: text(raw.schemaFingerprint, "captured schema"),
    layoutSignature: text(raw.layoutSignature, `layout-${index}`),
  };
}

const PLAN_METRIC_UNITS: readonly PlanMetricUnit[] = [
  "rows",
  "bytes",
  "nanoseconds",
  "count",
  "timestamp",
  "ratio",
  "native",
];

function normalizePlanCompleteness(value: unknown): PlanCompleteness {
  return value === "complete" ? "complete" : "truncated";
}

const PLAN_LIMIT_KEYS = [
  "maxArtifacts",
  "maxRawBytes",
  "maxNodes",
  "maxEdges",
  "maxNodeKindBytes",
  "maxNodeLabelBytes",
  "maxAttributesPerNode",
  "maxAttributeNameBytes",
  "maxAttributeValueBytes",
  "maxMetricsPerNode",
  "maxMetricNameBytes",
  "maxMetricValueBytes",
  "maxMetricLabels",
  "maxMetricLabelNameBytes",
  "maxMetricLabelValueBytes",
  "maxWarningsPerScope",
] as const satisfies readonly (keyof PlanEvidenceLimits)[];

function normalizePlanLimits(value: unknown): PlanEvidenceLimits | null {
  const raw = record(value);
  if (!PLAN_LIMIT_KEYS.every((key) => isNonNegativeInteger(raw[key]))) return null;
  return Object.fromEntries(
    PLAN_LIMIT_KEYS.map((key) => [key, raw[key]]),
  ) as unknown as PlanEvidenceLimits;
}

interface Normalized<T> {
  value: T | null;
  lossy: boolean;
}

interface NormalizedList<T> {
  items: T[];
  lossy: boolean;
}

interface ProjectionNormalizationDiagnostic {
  code: "droppedProjection" | "lossyProjection";
  projectionIndex: number;
}

interface NormalizedArtifact {
  value: PlanArtifact | null;
  lossy: boolean;
  projectionDiagnostics: ProjectionNormalizationDiagnostic[];
}

type LegacyPlanTexts = {
  logical?: string;
  physical?: string;
  metrics?: string;
};

function normalizeArray(value: unknown, maximum?: number): NormalizedList<unknown> {
  if (!Array.isArray(value)) return { items: [], lossy: true };
  if (maximum === undefined || value.length <= maximum) {
    return { items: value, lossy: false };
  }
  return { items: value.slice(0, maximum), lossy: true };
}

function normalizeStringList(value: unknown, maximum?: number): NormalizedList<string> {
  const normalized = normalizeArray(value, maximum);
  const items: string[] = [];
  let lossy = normalized.lossy;
  for (const item of normalized.items) {
    if (typeof item === "string") {
      items.push(item);
    } else {
      lossy = true;
    }
  }
  return { items, lossy };
}

function normalizeNameValueList(
  value: unknown,
  maximum: number,
  maxNameBytes: number,
  maxValueBytes: number,
): NormalizedList<{ name: string; value: string }> {
  const normalized = normalizeArray(value, maximum);
  const items: Array<{ name: string; value: string }> = [];
  let lossy = normalized.lossy;
  for (const candidate of normalized.items) {
    const item = record(candidate);
    if (
      typeof item.name === "string" &&
      typeof item.value === "string" &&
      utf8ByteLength(item.name) <= maxNameBytes &&
      utf8ByteLength(item.value) <= maxValueBytes
    ) {
      items.push({ name: item.name, value: item.value });
    } else {
      lossy = true;
    }
  }
  return { items, lossy };
}

function normalizeRunMetric(
  value: unknown,
  limits: PlanEvidenceLimits,
): Normalized<RunMetric> {
  const raw = record(value);
  const rawUnit = text(raw.unit);
  const name = text(raw.name);
  const scope = raw.scope;
  const partition = raw.partition;
  if (
    !name ||
    typeof raw.value !== "string" ||
    !PLAN_METRIC_UNITS.includes(rawUnit as PlanMetricUnit) ||
    raw.mode !== "actual" ||
    (scope !== "operator" && scope !== "operatorPartition") ||
    raw.aggregation !== "engineDefined" ||
    utf8ByteLength(name) > limits.maxMetricNameBytes ||
    utf8ByteLength(raw.value) > limits.maxMetricValueBytes ||
    (partition !== undefined && !isNonNegativeInteger(partition)) ||
    (scope === "operatorPartition") !== (partition !== undefined)
  ) {
    return { value: null, lossy: true };
  }

  const labels = normalizeNameValueList(
    raw.labels,
    limits.maxMetricLabels,
    limits.maxMetricLabelNameBytes,
    limits.maxMetricLabelValueBytes,
  );
  return {
    value: {
      name,
      value: raw.value,
      unit: rawUnit as PlanMetricUnit,
      mode: "actual",
      scope,
      aggregation: "engineDefined",
      partition,
      labels: labels.items,
    },
    lossy: labels.lossy,
  };
}

function normalizePlanNode(
  value: unknown,
  artifactId: string,
  limits: PlanEvidenceLimits,
): Normalized<PlanProjectionNode> {
  const raw = record(value);
  const id = text(raw.id);
  const idPrefix = artifactId + "/node/";
  if (
    !id.startsWith(idPrefix) ||
    id.length === idPrefix.length ||
    typeof raw.nativeKind !== "string" ||
    typeof raw.nativeLabel !== "string" ||
    utf8ByteLength(raw.nativeKind) > limits.maxNodeKindBytes ||
    utf8ByteLength(raw.nativeLabel) > limits.maxNodeLabelBytes
  ) {
    return { value: null, lossy: true };
  }

  const attributes = normalizeNameValueList(
    raw.attributes,
    limits.maxAttributesPerNode,
    limits.maxAttributeNameBytes,
    limits.maxAttributeValueBytes,
  );
  const rawMetrics = normalizeArray(raw.metrics, limits.maxMetricsPerNode);
  const metrics: RunMetric[] = [];
  let lossy = attributes.lossy || rawMetrics.lossy;
  for (const candidate of rawMetrics.items) {
    const metric = normalizeRunMetric(candidate, limits);
    if (metric.value) metrics.push(metric.value);
    lossy ||= metric.lossy;
  }

  return {
    value: {
      id,
      nativeKind: raw.nativeKind,
      nativeLabel: raw.nativeLabel,
      attributes: attributes.items,
      metrics,
    },
    lossy,
  };
}

function normalizePlanProjection(
  value: unknown,
  artifactId: string,
  limits: PlanEvidenceLimits,
): Normalized<PlanProjection> {
  const raw = record(value);
  const schema = record(raw.schema);
  if (
    schema.name !== "prisena.operator-graph" ||
    schema.version !== 1 ||
    text(raw.derivedFrom) !== artifactId
  ) {
    return { value: null, lossy: true };
  }

  const rawNodes = normalizeArray(raw.nodes, limits.maxNodes);
  const seenNodeIds = new Set<string>();
  const nodes: PlanProjectionNode[] = [];
  let lossy =
    rawNodes.lossy ||
    (raw.completeness !== "complete" && raw.completeness !== "truncated");
  for (const candidate of rawNodes.items) {
    const node = normalizePlanNode(candidate, artifactId, limits);
    if (!node.value || seenNodeIds.has(node.value.id)) {
      lossy = true;
      continue;
    }
    nodes.push(node.value);
    seenNodeIds.add(node.value.id);
    lossy ||= node.lossy;
  }

  const nodeIds = new Set(nodes.map((node) => node.id));
  const rawRoots = normalizeArray(raw.roots, limits.maxNodes);
  const roots: string[] = [];
  const seenRoots = new Set<string>();
  lossy ||= rawRoots.lossy;
  for (const candidate of rawRoots.items) {
    if (
      typeof candidate === "string" &&
      nodeIds.has(candidate) &&
      !seenRoots.has(candidate)
    ) {
      roots.push(candidate);
      seenRoots.add(candidate);
    } else {
      lossy = true;
    }
  }

  const rawEdges = normalizeArray(raw.edges, limits.maxEdges);
  const edges: PlanProjection["edges"] = [];
  lossy ||= rawEdges.lossy;
  for (const candidate of rawEdges.items) {
    const item = record(candidate);
    const source = text(item.source);
    const target = text(item.target);
    if (item.kind === "input" && nodeIds.has(source) && nodeIds.has(target)) {
      edges.push({ source, target, kind: "input" });
    } else {
      lossy = true;
    }
  }

  const warnings = normalizeStringList(raw.warnings, limits.maxWarningsPerScope);
  lossy ||= warnings.lossy;

  return {
    value: {
      schema: { name: "prisena.operator-graph", version: 1 },
      derivedFrom: artifactId,
      completeness:
        normalizePlanCompleteness(raw.completeness) === "complete" && !lossy
          ? "complete"
          : "truncated",
      roots,
      nodes,
      edges,
      warnings: warnings.items,
    },
    lossy,
  };
}

function normalizePlanArtifact(
  value: unknown,
  limits: PlanEvidenceLimits,
): NormalizedArtifact {
  const raw = record(value);
  const phase = record(raw.phase);
  const nativeId = text(phase.nativeId);
  const artifactId = text(raw.artifactId);
  const family = phase.family;
  const rawEvidence = record(raw.raw);
  if (
    !artifactId ||
    !nativeId ||
    (family !== "logical" && family !== "physical" && family !== "runtime") ||
    typeof phase.nativeName !== "string" ||
    !isNonNegativeInteger(phase.order) ||
    (raw.executionBinding !== "planOnly" && raw.executionBinding !== "sameExecutionInstance") ||
    raw.availability !== "available" ||
    rawEvidence.mediaType !== "text/plain" ||
    rawEvidence.authoritative !== true ||
    typeof rawEvidence.text !== "string" ||
    (rawEvidence.completeness !== "complete" &&
      rawEvidence.completeness !== "truncated") ||
    !isNonNegativeInteger(rawEvidence.originalBytes) ||
    !isNonNegativeInteger(rawEvidence.capturedBytes)
  ) {
    return { value: null, lossy: true, projectionDiagnostics: [] };
  }

  const rawText = rawEvidence.text;
  const capturedTextBytes = utf8ByteLength(rawText);
  if (
    rawEvidence.capturedBytes !== capturedTextBytes ||
    rawEvidence.capturedBytes > rawEvidence.originalBytes ||
    rawEvidence.capturedBytes > limits.maxRawBytes ||
    (rawEvidence.completeness === "complete" &&
      rawEvidence.capturedBytes !== rawEvidence.originalBytes)
  ) {
    return { value: null, lossy: true, projectionDiagnostics: [] };
  }

  const rawProjections = normalizeArray(raw.projections);
  const projections: PlanProjection[] = [];
  const projectionDiagnostics: ProjectionNormalizationDiagnostic[] = [];
  for (const [projectionIndex, candidate] of rawProjections.items.entries()) {
    const projection = normalizePlanProjection(candidate, artifactId, limits);
    if (!projection.value) {
      projectionDiagnostics.push({ code: "droppedProjection", projectionIndex });
      continue;
    }
    projections.push(projection.value);
    if (projection.lossy) {
      projectionDiagnostics.push({ code: "lossyProjection", projectionIndex });
    }
  }
  const warnings = normalizeStringList(raw.warnings, limits.maxWarningsPerScope);

  return {
    value: {
      artifactId,
      phase: {
        nativeId,
        nativeName: phase.nativeName,
        order: phase.order,
        family,
      },
      executionBinding: raw.executionBinding,
      availability: "available",
      raw: {
        mediaType: "text/plain",
        text: rawText,
        authoritative: true,
        completeness: rawEvidence.completeness,
        originalBytes: rawEvidence.originalBytes,
        capturedBytes: rawEvidence.capturedBytes,
      },
      projections,
      warnings: warnings.items,
    },
    lossy: rawProjections.lossy || warnings.lossy,
    projectionDiagnostics,
  };
}

function normalizePlanEvidence(
  value: unknown,
  legacy: LegacyPlanTexts,
): PlanEvidence {
  const raw = record(value);
  const diagnostics: PlanEvidenceDiagnostic[] = [];
  if (raw.schemaVersion === 1) {
    const limits = normalizePlanLimits(raw.limits);
    if (!limits) {
      diagnostics.push({ code: "invalidPlanLimits" });
    } else if (!Array.isArray(raw.artifacts)) {
      diagnostics.push({ code: "invalidStructuredEnvelope" });
    } else {
      const boundedArtifacts = normalizeArray(raw.artifacts, limits.maxArtifacts);
      const artifacts: PlanArtifact[] = [];
      const seenArtifactIds = new Set<string>();
      let envelopeLossy = boundedArtifacts.lossy;

      for (
        let artifactIndex = boundedArtifacts.items.length;
        artifactIndex < raw.artifacts.length;
        artifactIndex += 1
      ) {
        diagnostics.push({ code: "droppedArtifact", artifactIndex });
      }

      for (const [artifactIndex, candidate] of boundedArtifacts.items.entries()) {
        const artifact = normalizePlanArtifact(candidate, limits);
        if (!artifact.value || seenArtifactIds.has(artifact.value.artifactId)) {
          diagnostics.push({ code: "droppedArtifact", artifactIndex });
          continue;
        }
        seenArtifactIds.add(artifact.value.artifactId);
        artifacts.push(artifact.value);
        if (artifact.lossy) {
          diagnostics.push({ code: "lossyArtifact", artifactIndex });
        }
        for (const projectionDiagnostic of artifact.projectionDiagnostics) {
          diagnostics.push({
            ...projectionDiagnostic,
            artifactIndex,
          });
        }
      }

      const producer = record(raw.producer);
      const producerNamespace =
        typeof producer.namespace === "string" ? producer.namespace : "unknown";
      const producerVersion =
        typeof producer.engineVersion === "string"
          ? producer.engineVersion
          : "unknown";
      const warnings = normalizeStringList(
        raw.warnings,
        limits.maxWarningsPerScope,
      );
      envelopeLossy ||=
        warnings.lossy ||
        typeof producer.namespace !== "string" ||
        typeof producer.engineVersion !== "string";
      if (envelopeLossy) {
        diagnostics.push({ code: "lossyStructuredEnvelope" });
      }

      artifacts.sort((left, right) => left.phase.order - right.phase.order);
      if (artifacts.length > 0) {
        return {
          schemaVersion: 1,
          origin: "native",
          contract: "structured",
          producer: {
            namespace: producerNamespace,
            engineVersion: producerVersion,
          },
          limits,
          artifacts,
          warnings: warnings.items,
          normalizationDiagnostics: diagnostics,
        };
      }
    }
  } else if (value !== null && value !== undefined) {
    diagnostics.push({ code: "invalidStructuredEnvelope" });
  }

  const legacyEvidence = legacyPlanEvidence(legacy, diagnostics);
  if (legacyEvidence) return legacyEvidence;
  return unavailablePlanEvidence([
    ...diagnostics,
    { code: "noReadablePlanEvidence" },
  ]);
}

function legacyPlanEvidence(
  legacy: LegacyPlanTexts,
  diagnostics: PlanEvidenceDiagnostic[],
): PlanEvidence | null {
  const artifacts: PlanArtifact[] = [];
  if (legacy.logical !== undefined) {
    artifacts.push(
      legacyPlanArtifact(
        "legacy.logical",
        "Logical",
        0,
        "logical",
        legacy.logical,
        "planOnly",
      ),
    );
  }
  if (legacy.physical !== undefined) {
    artifacts.push(
      legacyPlanArtifact(
        "legacy.physical",
        "Physical",
        1,
        "physical",
        legacy.physical,
        "planOnly",
      ),
    );
  }
  if (legacy.metrics !== undefined) {
    artifacts.push(
      legacyPlanArtifact(
        "legacy.metrics",
        "Terminal metrics",
        2,
        "runtime",
        legacy.metrics,
        "sameExecutionInstance",
      ),
    );
  }
  if (artifacts.length === 0) return null;

  return {
    schemaVersion: 1,
    origin: "native",
    contract: "legacyText",
    producer: { namespace: "datafusion", engineVersion: "unknown" },
    limits: null,
    artifacts,
    warnings: [],
    normalizationDiagnostics: diagnostics,
  };
}

function unavailablePlanEvidence(
  diagnostics: PlanEvidenceDiagnostic[],
): PlanEvidence {
  return {
    schemaVersion: 1,
    origin: "native",
    contract: "unavailable",
    producer: { namespace: "unknown", engineVersion: "unknown" },
    limits: null,
    artifacts: [],
    warnings: [],
    normalizationDiagnostics: diagnostics,
  };
}

function legacyPlanArtifact(
  nativeId: string,
  nativeName: string,
  order: number,
  family: "logical" | "physical" | "runtime",
  value: string,
  executionBinding: "planOnly" | "sameExecutionInstance",
): PlanArtifact {
  const capturedBytes = utf8ByteLength(value);
  return {
    artifactId: nativeId,
    phase: { nativeId, nativeName, order, family },
    executionBinding,
    availability: "available",
    raw: {
      mediaType: "text/plain",
      text: value,
      authoritative: true,
      completeness: "complete",
      originalBytes: capturedBytes,
      capturedBytes,
    },
    projections: [],
    warnings: [],
  };
}

function utf8ByteLength(value: string) {
  return new TextEncoder().encode(value).byteLength;
}

function isNonNegativeInteger(value: unknown): value is number {
  return Number.isSafeInteger(value) && (value as number) >= 0;
}

function validateParquetPreviewScope(scope: ParquetPreviewScope): void {
  switch (scope.kind) {
    case "file":
      return;
    case "schemaField":
      if (!scope.fieldPath.trim()) {
        throw new Error("Parquet schema field path is empty");
      }
      return;
    case "rowGroup":
      requiredNonNegativeInteger(scope.rowGroup, "requested preview rowGroup");
      return;
    case "columnChunk":
    case "page":
      requiredNonNegativeInteger(scope.rowGroup, "requested preview rowGroup");
      requiredNonNegativeInteger(scope.column, "requested preview column");
      if (scope.kind === "page") {
        requiredNonNegativeInteger(scope.page, "requested physical Page ordinal");
      }
  }
}

function mockSchemaContainsPath(fields: SchemaField[], path: string): boolean {
  return fields.some((field) => (
    field.id === path || mockSchemaContainsPath(field.children ?? [], path)
  ));
}

function validateMockPreviewScope(
  overview: ParquetFileOverview,
  scope: ParquetPreviewScope,
): void {
  if (scope.kind === "schemaField") {
    if (!mockSchemaContainsPath(overview.schema, scope.fieldPath.trim())) {
      throw new Error(`Mock schema field path \`${scope.fieldPath}\` does not exist`);
    }
    return;
  }
  if (scope.kind === "file") return;
  if (scope.rowGroup >= overview.rowGroupCount) {
    throw new Error(`Mock row group ${scope.rowGroup} does not exist`);
  }
  if (scope.kind === "rowGroup") return;
  if (scope.column >= overview.leafColumnCount) {
    throw new Error(`Mock Column Chunk ${scope.column} does not exist`);
  }
  if (scope.kind === "page") {
    const pageExists = makeMockParquetPages(scope.rowGroup, scope.column)
      .some((page) => page.ordinal === scope.page);
    if (!pageExists) {
      throw new Error(`Mock physical Page ${scope.page} does not exist`);
    }
  }
}

function firstActualString(...values: unknown[]): string | undefined {
  return values.find((value): value is string => typeof value === "string");
}

function normalizeQuery(value: unknown, sql: string): QueryResult {
  const raw = record(value);
  const preview = record(raw.preview);
  const batches = array(raw.batches).map(normalizeBatch);
  const rows = array(preview.rows ?? raw.rows).map((row) =>
    array(row).map((cell) =>
      typeof cell === "string" ||
      typeof cell === "number" ||
      typeof cell === "boolean" ||
      cell === null
        ? cell
        : JSON.stringify(cell),
    ),
  );
  return {
    runId: text(raw.runId, `run · ${new Date().toLocaleTimeString()}`),
    status: raw.status === "failed" || raw.status === "cancelled" ? raw.status : "completed",
    durationMs: number(raw.elapsedMs ?? raw.durationMs),
    sql: text(raw.sql, sql),
    targetBinding: normalizeRunTargetBinding(raw.targetBinding),
    planEvidence: normalizePlanEvidence(raw.planEvidence, {
      logical: firstActualString(raw.optimizedLogicalPlan, raw.logicalPlan),
      physical: firstActualString(raw.physicalPlan),
      metrics: firstActualString(raw.physicalPlanWithMetrics, raw.metricsPlan),
    }),
    columns: array(preview.columns ?? raw.columns).map(normalizeResultColumn),
    rows,
    totalRows: number(raw.totalRows, rows.length),
    totalBatches: number(raw.totalBatches, batches.length),
    batches,
  };
}

export const inspectorApi = {
  async pickWorkspaceRoot(): Promise<WorkspaceRootPickResult> {
    if (!isTauri()) {
      browserWorkspaceRoots.add(mockWorkspaceRoot.rootId);
      return mockDelay({ canceled: false, root: { ...mockWorkspaceRoot } }, 220);
    }
    const raw = await invoke<unknown>("pick_local_workspace_root");
    const envelope = record(raw);
    if (envelope.canceled !== true && envelope.root == null) {
      throw new Error("Native Workspace Root picker returned an invalid response");
    }
    return {
      canceled: envelope.canceled === true,
      root: envelope.canceled === true || envelope.root == null
        ? null
        : normalizeWorkspaceRoot(envelope.root),
    };
  },

  async listWorkspaceEntries(
    rootId: string,
    parentEntryId?: string,
    cursor?: string,
  ): Promise<WorkspaceEntryPage> {
    if (!isTauri()) {
      if (
        rootId !== mockWorkspaceRoot.rootId
        || !browserWorkspaceRoots.has(rootId)
      ) {
        throw new Error("Mock Workspace Root is not open");
      }
      if (cursor !== undefined) {
        throw new Error("Mock Workspace entry cursor is no longer valid");
      }
      if (parentEntryId === undefined) browserWorkspaceGeneration += 1;
      const generation = Math.max(1, browserWorkspaceGeneration);
      const sourceItems = parentEntryId === undefined
        ? mockWorkspaceRootEntries
        : mockWorkspaceEntriesByParent[parentEntryId] ?? [];
      return mockDelay({
        rootId,
        parentEntryId,
        generation,
        items: sourceItems.map((entry) => ({ ...entry })),
        truncated: false,
      }, 180);
    }
    return normalizeWorkspaceEntryPage(
      await invoke<unknown>("list_workspace_entries", {
        rootId,
        parentEntryId: parentEntryId ?? null,
        cursor: cursor ?? null,
        limit: 100,
      }),
      rootId,
      parentEntryId,
    );
  },

  async activateWorkspaceEntry(
    rootId: string,
    entryId: string,
    mode: "focusOrOpen" | "fresh",
    openRequestId: string,
  ): Promise<WorkspaceActivation> {
    if (!isTauri()) {
      if (
        rootId !== mockWorkspaceRoot.rootId
        || !browserWorkspaceRoots.has(rootId)
      ) {
        throw new Error("Mock Workspace Root is not open");
      }
      const template = mockWorkspaceOverviewByEntry[entryId];
      if (!template) throw new Error("Mock Workspace entry is not openable");
      if (mode === "focusOrOpen") {
        const sessionIds = [...browserSessions.entries()]
          .filter(([, session]) => (
            session.entryId === entryId
            && session.overview.sourceRevision === template.sourceRevision
          ))
          .map(([sessionId]) => sessionId);
        if (sessionIds.length > 0) {
          return mockDelay({
            kind: "existing",
            sessionIds,
            sourceRevision: template.sourceRevision,
          }, 90);
        }
      }
      return mockDelay({
        kind: "opened",
        overview: freshMockOverview(template, entryId),
      }, 260);
    }
    return normalizeWorkspaceActivation(
      await invoke<unknown>("activate_workspace_entry", {
        rootId,
        entryId,
        mode,
        openRequestId,
      }),
    );
  },

  async removeWorkspaceRoot(rootId: string): Promise<boolean> {
    if (!isTauri()) {
      const removed = browserWorkspaceRoots.delete(rootId);
      return mockDelay(removed, 80);
    }
    const raw = await invoke<unknown>("remove_workspace_root", { rootId });
    if (typeof raw !== "boolean") {
      throw new Error("Native Workspace Root removal returned an invalid response");
    }
    return raw;
  },

  async pickParquet(openRequestId: string): Promise<PickResult> {
    if (!isTauri()) {
      return mockDelay(
        { canceled: false, file: freshMockOverview(mockOverview) },
        340,
      );
    }
    const raw = await invoke<unknown>("pick_parquet", { openRequestId });
    const envelope = record(raw);
    return {
      canceled: envelope.canceled === true,
      file: normalizeOverview(raw),
    };
  },

  /**
   * Explicit picker entry for a Paimon table directory. The browser preview
   * opens an illustrative table instead, labelled the same way every other
   * browser-mock payload is.
   */
  async pickPaimonTable(openRequestId: string): Promise<PickResult> {
    if (!isTauri()) {
      return mockDelay(
        { canceled: false, file: freshMockOverview(mockPaimonOverview, null) },
        340,
      );
    }
    const raw = await invoke<unknown>("pick_paimon_table", { openRequestId });
    const envelope = record(raw);
    return {
      canceled: envelope.canceled === true,
      file: normalizeOverview(raw),
    };
  },

  async getPaimonManifests(
    sessionId: string,
    offset = 0,
    limit = 100,
  ): Promise<PaimonManifestPage> {
    requiredNonNegativeInteger(offset, "requested manifest window offset");
    if (!isTauri()) {
      browserPaimonSession(sessionId);
      const start = Math.min(offset, mockPaimonManifests.length);
      return mockDelay({
        status: "available" as const,
        offset: start,
        limit,
        total: mockPaimonManifests.length,
        items: mockPaimonManifests.slice(start, start + limit),
      }, 200);
    }
    const raw = record(
      await invoke<unknown>("get_paimon_manifests", { sessionId, offset, limit }),
    );
    if (raw.status !== "available") {
      throw new Error("Manifest page did not return available retained structure");
    }
    return {
      status: "available",
      offset: number(raw.offset, offset),
      limit: number(raw.limit, limit),
      total: number(raw.total),
      items: array(raw.items).map(normalizeManifest),
    };
  },

  async getPaimonManifestEntries(
    sessionId: string,
    manifest: string,
    offset = 0,
    limit = 100,
  ): Promise<PaimonManifestEntryPage> {
    requiredNonNegativeInteger(offset, "requested manifest entry window offset");
    if (!isTauri()) {
      browserPaimonSession(sessionId);
      const summary = mockPaimonManifests.find(
        (item) => item.reference === manifest,
      );
      if (!summary) throw new Error("Mock manifest is not part of the bound snapshot");
      const items = makeMockPaimonEntries(manifest);
      const start = Math.min(offset, items.length);
      return mockDelay({
        status: "available" as const,
        manifest,
        manifestFileName: summary.fileName,
        offset: start,
        limit,
        total: items.length,
        items: items.slice(start, start + limit),
        entries: summary.entries,
      }, 200);
    }
    const raw = record(
      await invoke<unknown>("get_paimon_manifest_entries", {
        sessionId,
        manifest,
        offset,
        limit,
      }),
    );
    const returned = requiredText(raw.manifest, "manifest");
    if (returned !== manifest) {
      throw new Error("Manifest entry page does not match the requested manifest");
    }
    if (raw.status !== "available") {
      throw new Error("Manifest entry page did not return available retained structure");
    }
    return {
      status: "available",
      manifest: returned,
      manifestFileName: text(raw.manifestFileName),
      offset: number(raw.offset, offset),
      limit: number(raw.limit, limit),
      total: number(raw.total),
      items: array(raw.items).map(normalizeManifestEntry),
      entries: normalizeEntryAvailability(raw.entries),
    };
  },

  async getPaimonRetainedValue(
    sessionId: string,
    retainedValueReference: string,
    offset = 0,
    limit = 0,
  ): Promise<PaimonRetainedValueWindow> {
    requiredNonNegativeInteger(offset, "requested retained-value offset");
    requiredNonNegativeInteger(limit, "requested retained-value limit");
    if (!isTauri()) {
      browserPaimonSession(sessionId);
      const known = mockPaimonManifests
        .flatMap((manifest) => makeMockPaimonEntries(manifest.reference))
        .some((entry) => entry.retainedValueReference === retainedValueReference);
      if (!known) {
        throw new Error(
          "That Retained Value Reference was not produced by this Paimon Session",
        );
      }
      return mockDelay({
        reference: retainedValueReference,
        kind: "manifestEntryJson",
        offset: Math.min(offset, 13),
        limit: limit === 0 ? 64 * 1024 : Math.min(limit, 64 * 1024),
        total: 13,
        bytesBase64: offset === 0 ? "eyJtb2NrIjp0cnVlfQ==" : "",
      }, 120);
    }
    const raw = record(
      await invoke<unknown>("get_paimon_retained_value", {
        sessionId,
        retainedValueReference,
        offset,
        // Zero asks the native Session to apply the Open Budget frozen for it.
        limit,
      }),
    );
    const reference = requiredText(raw.reference, "reference");
    if (reference !== retainedValueReference) {
      throw new Error("Retained value window does not match the requested reference");
    }
    return {
      reference,
      kind: requiredText(raw.kind, "kind"),
      offset: number(raw.offset, offset),
      limit: number(raw.limit, limit),
      total: number(raw.total),
      bytesBase64: text(raw.bytesBase64),
    };
  },

  /** Physical File Rows for one data file the validated walk authorized. */
  async previewPaimonFileRows(
    sessionId: string,
    fileReference: string,
    offset = 0,
    limit = 50,
  ): Promise<ParquetDataPreview> {
    requiredNonNegativeInteger(offset, "requested preview offset");
    const limitToSend = effectiveRequestLimit(
      limit,
      DEFAULT_PARQUET_PREVIEW_LIMIT,
      MAX_PARQUET_PREVIEW_LIMIT,
      "requested preview limit",
    );
    if (!isTauri()) {
      browserPaimonSession(sessionId);
      // Only a reference the mock walk minted resolves, so a forged one fails
      // here exactly as it does natively.
      if (!mockPaimonFileReferences.has(fileReference)) {
        throw new Error(
          "That file reference was not produced by this session's validated walk",
        );
      }
      const preview = makeMockParquetPreview(
        { kind: "file" },
        offset,
        limitToSend,
        mockOverview,
      );
      if (preview.kind === "rows") preview.semantics = "physicalFileRows";
      return mockDelay(preview, 360);
    }
    return normalizeParquetPreview(
      await invoke<unknown>("preview_paimon_file_rows", {
        sessionId,
        fileReference,
        offset,
        limit: limitToSend,
      }),
      offset,
      limitToSend,
      { kind: "file" },
      true,
    );
  },

  /**
   * Open one of a table's data files as its own standalone Parquet Target. The
   * two Targets are independent; nothing is asserted about their relationship.
   */
  async openPaimonDataFileAsTarget(
    sessionId: string,
    fileReference: string,
    openRequestId: string,
  ): Promise<FileOverview> {
    if (!isTauri()) {
      browserPaimonSession(sessionId);
      if (!mockPaimonFileReferences.has(fileReference)) {
        throw new Error(
          "That file reference was not produced by this session's validated walk",
        );
      }
      return mockDelay(freshMockOverview(mockOverview, null), 340);
    }
    const overview = normalizeOverview(
      await invoke<unknown>("open_paimon_data_file_as_target", {
        sessionId,
        fileReference,
        openRequestId,
      }),
    );
    if (!overview) {
      throw new Error("Native session did not return a file overview");
    }
    return overview;
  },

  async openLatestRevision(
    sessionId: string,
    openRequestId: string,
  ): Promise<FileOverview> {
    if (!isTauri()) {
      const source = browserSessions.get(sessionId);
      return mockDelay(freshMockOverview(
        source?.overview ?? mockOverview,
        source?.entryId ?? null,
      ), 340);
    }
    const overview = normalizeOverview(
      await invoke<unknown>("open_latest_revision", {
        sessionId,
        openRequestId,
      }),
    );
    if (!overview) throw new Error("Native session did not return a file overview");
    return overview;
  },

  async getOpenAttempt(openRequestId: string): Promise<OpenAttemptSnapshot> {
    if (!isTauri()) {
      throw new Error("Mock Open attempt is no longer current");
    }
    return normalizeOpenAttempt(
      await invoke<unknown>("get_open_attempt", { openRequestId }),
      openRequestId,
    );
  },

  async cancelOpenAttempt(openRequestId: string): Promise<boolean> {
    if (!isTauri()) return false;
    const raw = await invoke<unknown>("cancel_open_attempt", { openRequestId });
    if (typeof raw !== "boolean") {
      throw new Error("Native Open cancellation returned an invalid response");
    }
    return raw;
  },

  async closeInspectionSession(sessionId: string): Promise<boolean> {
    if (!isTauri()) return mockDelay(browserSessions.delete(sessionId), 80);
    const raw = await invoke<unknown>("close_inspection_session", { sessionId });
    if (typeof raw !== "boolean") {
      throw new Error("Native session close returned an invalid response");
    }
    return raw;
  },

  async getRowGroups(
    sessionId: string,
    offset = 0,
    limit = 100,
    fileReference?: string,
  ): Promise<Page<RowGroup>> {
    if (!isTauri()) {
      const total = Math.min(
        browserParquetOverview(sessionId).rowGroupCount,
        mockRowGroups.length,
      );
      return mockDelay({
        status: "available" as const,
        offset,
        limit,
        total,
        items: mockRowGroups.slice(offset, Math.min(total, offset + limit)),
      });
    }
    const raw = record(
      await invoke<unknown>("get_row_groups", {
        sessionId,
        fileReference,
        offset,
        limit,
      }),
    );
    if (raw.status !== "available") {
      throw new Error("Row Group page did not return available retained structure");
    }
    return {
      status: "available",
      offset: number(raw.offset, offset),
      limit: number(raw.limit, limit),
      total: number(raw.total),
      items: array(raw.items).map(normalizeRowGroup),
    };
  },

  async getColumnChunks(
    sessionId: string,
    rowGroup: number,
    offset = 0,
    limit = 256,
    fileReference?: string,
  ): Promise<Page<ColumnChunk>> {
    if (!isTauri()) {
      const leafColumnCount = browserParquetOverview(sessionId).leafColumnCount;
      const allItems = makeMockColumnChunks(rowGroup);
      const items = leafColumnCount === undefined
        ? allItems
        : allItems.slice(0, leafColumnCount);
      return mockDelay({
        status: "available" as const,
        offset,
        limit,
        total: items.length,
        items: items.slice(offset, offset + limit),
      });
    }
    const raw = record(
      await invoke<unknown>("get_column_chunks", {
        sessionId,
        fileReference,
        rowGroup,
        offset,
        limit,
      }),
    );
    if (raw.status !== "available") {
      throw new Error("Column Chunk page did not return available retained structure");
    }
    return {
      status: "available",
      offset: number(raw.offset, offset),
      limit: number(raw.limit, limit),
      total: number(raw.total),
      items: array(raw.items).map((item) => normalizeColumnChunk(item, rowGroup)),
    };
  },

  async getParquetPages(
    sessionId: string,
    rowGroup: number,
    column: number,
    offset = 0,
    limit = 100,
    fileReference?: string,
  ): Promise<ParquetPagePage> {
    requiredNonNegativeInteger(rowGroup, "requested Page rowGroup");
    requiredNonNegativeInteger(column, "requested Page column");
    requiredNonNegativeInteger(offset, "requested Page window offset");
    const effectiveLimit = effectiveRequestLimit(
      limit,
      DEFAULT_PARQUET_PAGE_LIMIT,
      MAX_PARQUET_PAGE_LIMIT,
      "requested Page window limit",
    );
    if (!isTauri()) {
      const overview = browserParquetOverview(sessionId);
      if (rowGroup >= overview.rowGroupCount) {
        throw new Error(`Mock row group ${rowGroup} does not exist`);
      }
      if (column >= overview.leafColumnCount) {
        throw new Error(`Mock Column Chunk ${column} does not exist`);
      }
      const pages = makeMockParquetPages(rowGroup, column);
      const start = Math.min(offset, pages.length);
      return mockDelay({
        status: "available" as const,
        rowGroup,
        column,
        offset: start,
        limit: effectiveLimit,
        total: pages.length,
        items: pages.slice(start, start + effectiveLimit),
        warnings: ["Browser preview uses illustrative Page headers."],
      });
    }
    return normalizeParquetPagePage(
      await invoke<unknown>("get_parquet_pages", {
        sessionId,
        fileReference,
        rowGroup,
        column,
        offset,
        limit,
      }),
      rowGroup,
      column,
      offset,
      limit,
    );
  },

  async getParquetPageDetail(
    sessionId: string,
    rowGroup: number,
    column: number,
    page: number,
    fileReference?: string,
  ): Promise<ParquetPageDetail> {
    requiredNonNegativeInteger(rowGroup, "requested Page Detail rowGroup");
    requiredNonNegativeInteger(column, "requested Page Detail column");
    requiredNonNegativeInteger(page, "requested Page Detail page");
    if (!isTauri()) {
      const target = browserSession(sessionId).overview;
      if (
        target.targetKind === "paimonTable"
          ? fileReference === undefined
            || !mockPaimonFileReferences.has(fileReference)
          : fileReference !== undefined
      ) {
        throw new Error("Mock Page Detail received an invalid file reference");
      }
      const overview = browserParquetOverview(sessionId);
      if (rowGroup >= overview.rowGroupCount) {
        throw new Error(`Mock row group ${rowGroup} does not exist`);
      }
      if (column >= overview.leafColumnCount) {
        throw new Error(`Mock Column Chunk ${column} does not exist`);
      }
      const pages = makeMockParquetPages(rowGroup, column);
      if (!pages.some((candidate) => candidate.ordinal === page)) {
        throw new Error(`Mock physical Page ${page} does not exist`);
      }
      return mockDelay(
        makeMockParquetPageDetail(rowGroup, column, page),
        280,
      );
    }
    return normalizeParquetPageDetail(
      await invoke<unknown>("get_parquet_page_detail", {
        sessionId,
        fileReference,
        rowGroup,
        column,
        page,
      }),
      rowGroup,
      column,
      page,
    );
  },

  async previewParquetData(
    sessionId: string,
    scope: ParquetPreviewScope,
    offset = 0,
    limit = 50,
    fileReference?: string,
  ): Promise<ParquetDataPreview> {
    validateParquetPreviewScope(scope);
    requiredNonNegativeInteger(offset, "requested preview offset");
    const effectiveLimit = effectiveRequestLimit(
      limit,
      DEFAULT_PARQUET_PREVIEW_LIMIT,
      MAX_PARQUET_PREVIEW_LIMIT,
      "requested preview limit",
    );
    if (!isTauri()) {
      const overview = browserParquetOverview(sessionId);
      validateMockPreviewScope(overview, scope);
      const normalizedScope = scope.kind === "schemaField"
        ? { ...scope, fieldPath: scope.fieldPath.trim() }
        : scope;
      const preview = makeMockParquetPreview(
        normalizedScope,
        offset,
        effectiveLimit,
        overview,
      );
      // A read through a File Reference is a read of one Paimon data file,
      // whatever sub-scope produced it.
      if (fileReference && preview.kind === "rows" && preview.semantics === "logicalRows") {
        preview.semantics = "physicalFileRows";
      }
      return mockDelay(preview, 360);
    }
    return normalizeParquetPreview(
      await invoke<unknown>("preview_parquet_data", {
        sessionId,
        fileReference,
        scope,
        offset,
        limit,
      }),
      offset,
      limit,
      scope,
      fileReference !== undefined,
    );
  },

  async runQuery(sessionId: string, sql: string): Promise<QueryResult> {
    if (!isTauri()) {
      browserRunSequence += 1;
      return mockDelay({
        ...mockQueryResult,
        runId: `mock-run-${browserRunSequence} · ${sessionId}`,
        sql,
      }, 880);
    }
    const raw = await invoke<unknown>("run_query", {
      sessionId,
      sql,
      previewRows: 500,
    });
    return normalizeQuery(raw, sql);
  },
};
