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
  mockRemoteWorkspaceEntries,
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
  RemoteReadOperation,
  RemoteReadLimitingAxis,
  RemoteReadProgress,
  RemoteReadSummary,
  RemoteAvailabilityEffect,
  RemoteNextAction,
  RemoteOperationErrorCode,
  RemoteOperationErrorEnvelope,
  RemoteSessionOperation,
  ResultColumn,
  RunTargetBinding,
  RowGroup,
  SchemaField,
  SourceAccess,
  WorkspaceActivation,
  WorkspaceCandidateKind,
  WorkspaceEntry,
  WorkspaceEntryPage,
  WorkspaceEntryRecognition,
  WorkspaceEntryRecognitionBatch,
  WorkspaceStructuralKind,
  WorkspaceRoot,
} from "./types";

export class RemoteSessionCommandError extends Error {
  readonly envelope: RemoteOperationErrorEnvelope;

  constructor(envelope: RemoteOperationErrorEnvelope) {
    super(envelope.safeMessage);
    this.name = "RemoteSessionCommandError";
    this.envelope = envelope;
  }
}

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

export type WorkspaceRootPickResult =
  | { kind: "canceled" }
  | { kind: "boundCaller"; root: WorkspaceRoot }
  | { kind: "focusedExisting"; windowId: string }
  | { kind: "openedWindow"; windowId: string };

export type OpenRootDisposition = "focusOrOpen" | "newWindow";
export type MountedRootOpenResult = Exclude<WorkspaceRootPickResult, { kind: "canceled" }>;

export interface BucketCandidate {
  name: string;
  region?: string;
}

export type BucketPagingSemantics = "serviceContinuation" | "boundedSnapshot";

export interface BucketDiscoveryRequest {
  connectionId: string;
  connectionRevision: string;
  requestId: string;
  taskId: string;
  namePrefix?: string;
  regionFilter?: string;
  pageSize: number;
  cursor?: string;
}

export interface BucketDiscoveryResponse {
  requestId: string;
  taskId: string;
  capability: "available";
  page: {
    connectionRevision: string;
    buckets: BucketCandidate[];
    paging: BucketPagingSemantics;
    hasMore: boolean;
  };
  remoteReadSummary: RemoteReadSummary;
  nextCursor?: string;
}

export interface AwsBucketRegionResolutionRequest {
  connectionId: string;
  connectionRevision: string;
  bucket: string;
  requestId: string;
  taskId: string;
}

export interface AwsBucketRegionResolutionResponse
  extends AwsBucketRegionResolutionRequest {
  status: "resolved";
  proof: "awsHeadBucketRegionHeader";
  region: string;
  remoteReadSummary: RemoteReadSummary;
}

export interface MountedRootCheckRequest {
  mountId: string;
  connectionRevision: string;
  requestId: string;
  taskId: string;
  rootGeneration?: number;
}

export interface MountedRootCheckResponse extends MountedRootCheckRequest {
  status: "available";
  proof: "headBucket";
  remoteReadSummary: RemoteReadSummary;
}

export type ConnectionEndpoint =
  | { kind: "awsRegional"; region: string }
  | {
      kind: "custom";
      baseUrl: string;
      signingRegion: string;
      defaultBucketRegion: string;
    };

export type ConnectionAddressing = "pathStyle" | "virtualHostedStyle";
export type ConnectionTransport = "httpsSystemTrust" | "httpCleartext";
export type ConnectionAvailability =
  | "unchecked"
  | "ready"
  | "missing"
  | "locked"
  | "expired"
  | "unavailable"
  | "misconfigured"
  | "revoked";
export type CredentialSource =
  | { kind: "keychainStatic" }
  | { kind: "environmentOnly" }
  | { kind: "sharedStaticProfile"; profileName: string }
  | { kind: "anonymous" };
export type MountedRootRegionBinding =
  | { kind: "fixed"; region: string }
  | { kind: "connectionDefault" };

export interface ConnectionProjection {
  connectionId: string;
  displayName: string;
  presentationOrder: number;
  connectionRevision: string;
  endpoint: ConnectionEndpoint;
  addressing: ConnectionAddressing;
  transport: ConnectionTransport;
  credentialBindingId: string;
  credentialSource: CredentialSource;
  availability: ConnectionAvailability;
}

export interface MountedRootProjection {
  mountId: string;
  connectionId: string;
  displayName: string;
  bucket: string;
  prefix: string;
  regionBinding: MountedRootRegionBinding;
}

export interface ConnectionRegistrySnapshot {
  documentRevision: number;
  connections: ConnectionProjection[];
  mountedRoots: MountedRootProjection[];
  connectionDeletionTombstoneCount: number;
  credentialCleanupTombstoneCount: number;
}

export type ConnectionRegistryRuntime =
  | { status: "ready"; registry: ConnectionRegistrySnapshot }
  | { status: "secondProcessLock" }
  | { status: "unsupportedVersion"; schemaVersion: number }
  | { status: "recoveryRequired"; documentRevision: number }
  | { status: "damaged" }
  | { status: "unavailable" };

export type PortableSettingsExportResult =
  | { kind: "canceled" }
  | { kind: "exported"; documentRevision: number };

export interface RegistryReplacementResult {
  changed: boolean;
  registry: ConnectionRegistrySnapshot;
}

export type CredentialChange =
  | { kind: "keepCurrent" }
  | { kind: "replace"; source: CredentialSource };

export type ConnectionMutation =
  | {
      kind: "createConnection";
      expectedDocumentRevision: number;
      displayName: string;
      presentationOrder: number;
      endpoint: ConnectionEndpoint;
      addressing: ConnectionAddressing;
      transport: ConnectionTransport;
      credentialSource: CredentialSource;
    }
  | {
      kind: "updateConnectionPresentation";
      expectedDocumentRevision: number;
      connectionId: string;
      displayName: string;
      presentationOrder: number;
    }
  | {
      kind: "replaceConnectionAccess";
      expectedDocumentRevision: number;
      connectionId: string;
      expectedConnectionRevision: string;
      endpoint: ConnectionEndpoint;
      addressing: ConnectionAddressing;
      transport: ConnectionTransport;
      credential: CredentialChange;
    }
  | {
      kind: "deleteConnection";
      expectedDocumentRevision: number;
      connectionId: string;
      expectedConnectionRevision: string;
    }
  | {
      kind: "createMountedRoot";
      expectedDocumentRevision: number;
      connectionId: string;
      displayName: string;
      bucket: string;
      prefix: string;
      regionBinding: MountedRootRegionBinding;
    }
  | {
      kind: "updateMountedRoot";
      expectedDocumentRevision: number;
      mountId: string;
      displayName: string;
      bucket: string;
      prefix: string;
      regionBinding: MountedRootRegionBinding;
    }
  | {
      kind: "forgetMountedRoot";
      expectedDocumentRevision: number;
      mountId: string;
    };

export type ConnectionMutationTarget =
  | {
      kind: "connection";
      connectionId: string;
      connectionRevision: string;
      credentialBindingId: string;
    }
  | { kind: "mountedRoot"; mountId: string; connectionId: string }
  | { kind: "deletedConnection"; connectionId: string }
  | { kind: "forgottenMountedRoot"; mountId: string };

export type ConnectionMutationOutcome =
  | {
      kind: "applied";
      documentRevision: number;
      changed: boolean;
      target: ConnectionMutationTarget;
    }
  | { kind: "nativeStaticCredentialHandoffRequired" }
  | { kind: "nativeStaticCredentialCanceled" };

export interface ConnectionCheckRequest {
  connectionId: string;
  connectionRevision: string;
  requestId: string;
}

export interface ConnectionCheckResponse {
  requestId: string;
  outcome: {
    availability: ConnectionAvailability;
    proof: "localConstructionOnly";
  };
}

export interface ConnectionRevocationRequest {
  connectionId: string;
  currentConnectionRevision: string;
  requestId: string;
}

export interface ConnectionRevocationResponse {
  requestId: string;
  outcome: {
    revokedRevisionCount: number;
    affectedActiveLeaseCount: number;
  };
}

let browserSessionSequence = 0;
let browserRunSequence = 0;
let browserWorkspaceGeneration = 0;
let browserWorkspaceCursorSequence = 0;
let openRequestSequence = 0;
let browserBucketCursorSequence = 0;
let browserConnectionSequence = 0;
let browserMountSequence = 0;
const browserBucketCursors = new Map<string, {
  request: Omit<BucketDiscoveryRequest, "requestId" | "cursor">;
  buckets: BucketCandidate[];
  offset: number;
}>();
const browserWorkspaceCursors = new Map<string, {
  rootId: string;
  parentEntryId?: string;
  generation: number;
  items: WorkspaceEntry[];
}>();
const browserWorkspacePublishedEntries = new Map<string, Set<string>>();

let browserConnectionRegistry: ConnectionRegistrySnapshot = {
  documentRevision: 1,
  connections: [
    {
      connectionId: "connection.mock",
      displayName: "Local S3-compatible",
      presentationOrder: 0,
      connectionRevision: "revision.mock.1",
      endpoint: {
        kind: "custom",
        baseUrl: "http://127.0.0.1:8333",
        signingRegion: "us-east-1",
        defaultBucketRegion: "us-east-1",
      },
      addressing: "pathStyle",
      transport: "httpCleartext",
      credentialBindingId: "binding.mock.1",
      credentialSource: { kind: "anonymous" },
      availability: "unchecked",
    },
  ],
  mountedRoots: [
    {
      mountId: "mount.mock.warehouse",
      connectionId: "connection.mock",
      displayName: "Warehouse",
      bucket: "warehouse",
      prefix: "tables/orders",
      regionBinding: { kind: "connectionDefault" },
    },
  ],
  connectionDeletionTombstoneCount: 0,
  credentialCleanupTombstoneCount: 0,
};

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
  (entry) => entry.recognition.status === "candidate"
    && entry.recognition.targetKind === "parquet"
)?.entryId ?? null;
const browserSessions = new Map<string, BrowserSessionRecord>([
  [mockOverview.sessionId, { entryId: primaryMockEntryId, overview: mockOverview }],
]);
const browserWorkspaceRoots = new Set<string>();
const browserMountedWorkspaceRoots = new Map<string, WorkspaceRoot>();

function asCheckingWorkspaceEntry(entry: WorkspaceEntry): WorkspaceEntry {
  return { ...entry, recognition: { status: "checking" } };
}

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

function normalizeSourceAccess(value: unknown): SourceAccess {
  const raw = record(value);
  if (raw.kind === undefined || raw.kind === "local") return { kind: "local" };
  if (raw.kind !== "remote") {
    throw new Error("Inspection source returned an unsupported access kind");
  }
  const transport = raw.transport;
  if (transport !== "httpsSystemTrust" && transport !== "httpCleartext") {
    throw new Error("Remote source returned an unsupported transport policy");
  }
  const guardStrength = raw.guardStrength;
  if (guardStrength !== "versionQualified" && guardStrength !== "etagConditioned") {
    throw new Error("Remote source returned an unsupported revision guard");
  }
  const revisionFingerprint = requiredText(
    raw.revisionFingerprint,
    "revisionFingerprint",
  );
  const expectedFingerprintPrefix = guardStrength === "versionQualified"
    ? "version·"
    : "etag·";
  if (
    !revisionFingerprint.startsWith(expectedFingerprintPrefix)
    || revisionFingerprint.length !== expectedFingerprintPrefix.length + 12
    || !/^[0-9a-f]{12}$/.test(revisionFingerprint.slice(expectedFingerprintPrefix.length))
  ) {
    throw new Error("Remote source returned an invalid revision fingerprint");
  }
  return {
    kind: "remote",
    connectionId: requiredText(raw.connectionId, "connectionId"),
    connectionName: requiredText(raw.connectionName, "connectionName"),
    connectionRevision: requiredText(raw.connectionRevision, "connectionRevision"),
    transport,
    guardStrength,
    revisionFingerprint,
    httpWarning: transport === "httpCleartext",
    targetRevisionId: requiredText(raw.targetRevisionId, "targetRevisionId"),
  };
}

function normalizeRemoteReadSummary(
  value: unknown,
  expectedOutcome: "succeeded" | "failed" = "succeeded",
): RemoteReadSummary | undefined {
  if (value === undefined || value === null) return undefined;
  const raw = record(value);
  const operation = raw.operation;
  if (
    operation !== "parquetOpen"
    && operation !== "paimonOpen"
    && operation !== "liveRead"
    && operation !== "query"
    && operation !== "mountedRootCheck"
    && operation !== "bucketDiscovery"
    && operation !== "bucketRegionResolution"
  ) {
    throw new Error("Remote read summary returned an unsupported operation");
  }
  if (raw.outcome !== expectedOutcome) {
    throw new Error("Remote read summary returned an inconsistent terminal outcome");
  }
  const limitingAxis = raw.limitingAxis;
  if (
    limitingAxis !== undefined
    && limitingAxis !== "operationDeadline"
    && limitingAxis !== "logicalRequests"
    && limitingAxis !== "httpAttempts"
    && limitingAxis !== "admittedSourceBytes"
    && limitingAxis !== "wireBodyBytes"
    && limitingAxis !== "uniqueObjects"
    && limitingAxis !== "listPages"
    && limitingAxis !== "listItems"
    && limitingAxis !== "concurrency"
    && limitingAxis !== "rangeBytes"
  ) {
    throw new Error("Remote read summary returned an unsupported limiting axis");
  }
  const counter = (candidate: unknown) => Math.max(0, Math.floor(number(candidate)));
  return {
    policyVersion: counter(raw.policyVersion),
    operation: operation as RemoteReadOperation,
    outcome: expectedOutcome,
    logicalRequests: counter(raw.logicalRequests),
    httpAttempts: counter(raw.httpAttempts),
    retries: counter(raw.retries),
    throttlingRetries: counter(raw.throttlingRetries),
    admittedSourceBytes: counter(raw.admittedSourceBytes),
    wireBodyBytes: counter(raw.wireBodyBytes),
    coalescingOverreadBytes: counter(raw.coalescingOverreadBytes),
    discardedLateBodyBytes: counter(raw.discardedLateBodyBytes),
    listPages: counter(raw.listPages),
    listItems: counter(raw.listItems),
    uniqueObjects: counter(raw.uniqueObjects),
    cacheHitRequests: counter(raw.cacheHitRequests),
    cacheHitBytes: counter(raw.cacheHitBytes),
    cacheMissRequests: counter(raw.cacheMissRequests),
    cacheJoins: counter(raw.cacheJoins),
    cacheInsertions: counter(raw.cacheInsertions),
    cacheEvictions: counter(raw.cacheEvictions),
    cacheBypasses: counter(raw.cacheBypasses),
    ...(limitingAxis === undefined
      ? {}
      : { limitingAxis: limitingAxis as RemoteReadLimitingAxis }),
    byteLimited: raw.byteLimited === true,
    warnings: array(raw.warnings).slice(0, 16).map((warning) => text(warning)).filter(Boolean),
    omittedWarningCount: counter(raw.omittedWarningCount),
  };
}

const REMOTE_SESSION_OPERATIONS = [
  "open",
  "preview",
  "pageDetail",
  "query",
  "separateTarget",
] as const satisfies readonly RemoteSessionOperation[];
const REMOTE_AVAILABILITY_EFFECTS = [
  "none",
  "fileReferenceUnavailable",
  "queryUnavailable",
  "sessionLiveReadsUnavailable",
] as const satisfies readonly RemoteAvailabilityEffect[];
const REMOTE_NEXT_ACTIONS = [
  "retrySameRevision",
  "openLatestRevision",
  "reopenFromCurrentRoot",
  "none",
] as const satisfies readonly RemoteNextAction[];
const REMOTE_OPERATION_ERROR_CODES = [
  "invalidScope",
  "credentialUnavailable",
  "credentialExpired",
  "revoked",
  "permissionDenied",
  "endpointUnavailable",
  "timeout",
  "throttled",
  "remoteRequestBudgetExceeded",
  "remoteByteBudgetExceeded",
  "remoteObjectBudgetExceeded",
  "revisionGuardUnavailable",
  "revisionGuardUnsupported",
  "objectChanged",
  "objectMissing",
  "objectVersionUnavailable",
  "snapshotExpired",
  "queryInputUnavailable",
  "notInValidatedClosure",
  "rangeUnsupported",
  "readOnlyViolation",
  "transportPolicyRejected",
  "protocolViolation",
  "canceled",
  "formatFailure",
  "admissionFailed",
  "queryFailed",
] as const satisfies readonly RemoteOperationErrorCode[];

function normalizeRemoteOperationError(
  value: unknown,
): RemoteOperationErrorEnvelope | null {
  const raw = record(value);
  if (!("code" in raw) || !("operation" in raw) || !("safeMessage" in raw)) {
    return null;
  }
  const safeMessage = requiredText(raw.safeMessage, "remote safeMessage");
  const scope = requiredText(raw.scope, "remote scope");
  if (
    [...safeMessage].length > 512
    || /[\r\n]/.test(safeMessage)
    || [...scope].length > 256
  ) {
    throw new Error("Native remote operation returned an invalid error envelope");
  }
  return {
    code: requiredEnum(raw.code, REMOTE_OPERATION_ERROR_CODES, "remote error code"),
    operation: requiredEnum(
      raw.operation,
      REMOTE_SESSION_OPERATIONS,
      "remote operation",
    ),
    scope,
    availabilityEffect: requiredEnum(
      raw.availabilityEffect,
      REMOTE_AVAILABILITY_EFFECTS,
      "remote availability effect",
    ),
    nextAction: requiredEnum(
      raw.nextAction,
      REMOTE_NEXT_ACTIONS,
      "remote next action",
    ),
    remoteReadSummary: normalizeRemoteReadSummary(raw.remoteReadSummary, "failed"),
    safeMessage,
  };
}

async function invokeRemoteSessionCommand<T>(
  command: string,
  args: Record<string, unknown>,
): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    const envelope = normalizeRemoteOperationError(error);
    if (envelope) throw new RemoteSessionCommandError(envelope);
    throw error;
  }
}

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
    sourceAccess: normalizeSourceAccess(raw.sourceAccess),
    remoteReadSummary: normalizeRemoteReadSummary(raw.remoteReadSummary),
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
    sourceAccess: normalizeSourceAccess(raw.sourceAccess),
    remoteReadSummary: normalizeRemoteReadSummary(raw.remoteReadSummary),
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
  if (raw.kind !== "localDirectory" && raw.kind !== "objectStore") {
    throw new Error("Workspace root returned an unsupported kind");
  }
  return {
    kind: raw.kind,
    rootId: requiredText(raw.rootId, "rootId"),
    displayName: requiredText(raw.displayName, "displayName"),
    displayPath: requiredText(raw.displayPath, "displayPath"),
  };
}

function normalizeWorkspaceEntry(value: unknown): WorkspaceEntry {
  const raw = record(value);
  const structuralKind = normalizeWorkspaceStructuralKind(raw.structuralKind);
  const recognition = normalizeWorkspaceEntryRecognition(raw.recognition);
  const relativeDisplayPath = raw.relativeDisplayPath === ""
    ? ""
    : requiredText(raw.relativeDisplayPath, "relativeDisplayPath");
  return {
    entryId: requiredText(raw.entryId, "entryId"),
    parentEntryId: optionalText(raw.parentEntryId),
    structuralKind,
    recognition,
    name: requiredText(raw.name, "name"),
    relativeDisplayPath,
  };
}

function normalizeWorkspaceStructuralKind(value: unknown): WorkspaceStructuralKind {
  if (value !== "directory" && value !== "file") {
    throw new Error("Workspace entry returned an unsupported structural kind");
  }
  return value;
}

function normalizeWorkspaceCandidateKind(value: unknown): WorkspaceCandidateKind {
  if (value !== "parquet" && value !== "paimon") {
    throw new Error("Workspace entry returned an unsupported target kind");
  }
  return value;
}

function normalizeWorkspaceEntryRecognition(value: unknown): WorkspaceEntryRecognition {
  const raw = record(value);
  if (raw.status === "checking" || raw.status === "notTarget") {
    return { status: raw.status };
  }
  if (raw.status === "candidate") {
    return {
      status: "candidate",
      targetKind: normalizeWorkspaceCandidateKind(raw.targetKind),
    };
  }
  if (raw.status === "unavailable") {
    return {
      status: "unavailable",
      code: requiredText(raw.code, "recognition.code"),
      retryable: raw.retryable === true,
    };
  }
  throw new Error("Workspace entry returned an unsupported recognition status");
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

function normalizeWorkspaceEntryRecognitionBatch(
  value: unknown,
  expectedRootId: string,
  expectedGeneration: number,
): WorkspaceEntryRecognitionBatch {
  const raw = record(value);
  const rootId = requiredText(raw.rootId, "rootId");
  if (rootId !== expectedRootId || raw.generation !== expectedGeneration) {
    throw new Error("Workspace recognition batch is stale or belongs to another Root");
  }
  if (!Number.isSafeInteger(raw.remaining) || number(raw.remaining, -1) < 0) {
    throw new Error("Workspace recognition batch returned an invalid remaining count");
  }
  return {
    rootId,
    generation: expectedGeneration,
    items: array(raw.items).map(normalizeWorkspaceEntry),
    remaining: raw.remaining as number,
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

function normalizeRemoteReadProgress(value: unknown): RemoteReadProgress | undefined {
  if (value === undefined || value === null) return undefined;
  const raw = record(value);
  const operation = raw.operation;
  if (
    operation !== "parquetOpen"
    && operation !== "paimonOpen"
    && operation !== "liveRead"
    && operation !== "query"
    && operation !== "mountedRootCheck"
    && operation !== "bucketDiscovery"
    && operation !== "bucketRegionResolution"
  ) {
    throw new Error("Open attempt returned an invalid remote operation");
  }
  const progressCounter = (candidate: unknown, field: string) => {
    const counter = record(candidate);
    return {
      completed: requiredNonNegativeInteger(counter.completed, `${field}.completed`),
      limit: optionalNonNegativeInteger(counter.limit, `${field}.limit`),
    };
  };
  return {
    policyVersion: requiredNonNegativeInteger(raw.policyVersion, "remote policyVersion"),
    operation,
    logicalRequests: progressCounter(raw.logicalRequests, "logicalRequests"),
    httpAttempts: progressCounter(raw.httpAttempts, "httpAttempts"),
    admittedSourceBytes: progressCounter(raw.admittedSourceBytes, "admittedSourceBytes"),
    wireBodyBytes: progressCounter(raw.wireBodyBytes, "wireBodyBytes"),
    objectsObserved: progressCounter(raw.objectsObserved, "objectsObserved"),
    listPages: progressCounter(raw.listPages, "listPages"),
    listItems: progressCounter(raw.listItems, "listItems"),
    retries: requiredNonNegativeInteger(raw.retries, "remote retries"),
    cacheHitRequests: requiredNonNegativeInteger(
      raw.cacheHitRequests,
      "remote cacheHitRequests",
    ),
    cacheHitBytes: requiredNonNegativeInteger(raw.cacheHitBytes, "remote cacheHitBytes"),
    elapsedMillis: requiredNonNegativeInteger(raw.elapsedMillis, "remote elapsedMillis"),
    deadlineMillis: requiredNonNegativeInteger(raw.deadlineMillis, "remote deadlineMillis"),
  };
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
    remoteReadProgress: normalizeRemoteReadProgress(raw.remoteReadProgress),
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
    remoteReadSummary: normalizeRemoteReadSummary(raw.remoteReadSummary),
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
      remoteReadSummary: normalizeRemoteReadSummary(raw.remoteReadSummary),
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
    remoteReadSummary: normalizeRemoteReadSummary(raw.remoteReadSummary),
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
      sourceAccess: normalizeSourceAccess(raw.sourceAccess),
    };
  }
  if (raw.targetKind !== "parquetFile") return null;
  return {
    targetKind: "parquetFile",
    sourceName,
    sourceRevision,
    sourceAccess: normalizeSourceAccess(raw.sourceAccess),
  };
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
    remoteReadSummary: normalizeRemoteReadSummary(raw.remoteReadSummary),
  };
}

function normalizeBucketDiscoveryResponse(
  value: unknown,
  expected: BucketDiscoveryRequest,
): BucketDiscoveryResponse {
  const raw = record(value);
  const page = record(raw.page);
  if (
    raw.requestId !== expected.requestId
    || raw.taskId !== expected.taskId
    || raw.capability !== "available"
    || page.connectionRevision !== expected.connectionRevision
    || (page.paging !== "serviceContinuation" && page.paging !== "boundedSnapshot")
    || typeof page.hasMore !== "boolean"
    || !Array.isArray(page.buckets)
  ) {
    throw new Error("Native Bucket Discovery returned an invalid response");
  }
  const buckets = page.buckets.map((value): BucketCandidate => {
    const bucket = record(value);
    if (
      typeof bucket.name !== "string"
      || bucket.name.length === 0
      || (bucket.region !== undefined && typeof bucket.region !== "string")
    ) {
      throw new Error("Native Bucket Discovery returned an invalid candidate");
    }
    return {
      name: bucket.name,
      ...(typeof bucket.region === "string" ? { region: bucket.region } : {}),
    };
  });
  const nextCursor = raw.nextCursor;
  if (nextCursor !== undefined && (typeof nextCursor !== "string" || nextCursor.length === 0)) {
    throw new Error("Native Bucket Discovery returned an invalid cursor");
  }
  if (page.hasMore !== (nextCursor !== undefined)) {
    throw new Error("Native Bucket Discovery returned inconsistent pagination");
  }
  const remoteReadSummary = normalizeRemoteReadSummary(raw.remoteReadSummary);
  if (remoteReadSummary?.operation !== "bucketDiscovery") {
    throw new Error("Native Bucket Discovery returned an invalid read summary");
  }
  return {
    requestId: expected.requestId,
    taskId: expected.taskId,
    capability: "available",
    page: {
      connectionRevision: expected.connectionRevision,
      buckets,
      paging: page.paging,
      hasMore: page.hasMore,
    },
    remoteReadSummary,
    ...(typeof nextCursor === "string" ? { nextCursor } : {}),
  };
}

function validateBucketDiscoveryRequest(request: BucketDiscoveryRequest): void {
  if (
    !Number.isInteger(request.pageSize)
    || request.pageSize < 1
    || request.pageSize > 500
    || request.connectionId.length === 0
    || request.connectionRevision.length === 0
    || request.requestId.length === 0
    || request.taskId.length === 0
  ) {
    throw new Error("Bucket Discovery request is invalid");
  }
}

function normalizeAwsBucketRegionResolutionResponse(
  value: unknown,
  expected: AwsBucketRegionResolutionRequest,
): AwsBucketRegionResolutionResponse {
  const raw = record(value);
  const region = raw.region;
  if (
    raw.requestId !== expected.requestId
    || raw.taskId !== expected.taskId
    || raw.connectionRevision !== expected.connectionRevision
    || raw.bucket !== expected.bucket
    || raw.status !== "resolved"
    || raw.proof !== "awsHeadBucketRegionHeader"
    || typeof region !== "string"
    || region.length === 0
    || region.length > 128
    || !/^[A-Za-z0-9._-]+$/.test(region)
  ) {
    throw new Error("Native AWS bucket-region resolution returned an invalid response");
  }
  const remoteReadSummary = normalizeRemoteReadSummary(raw.remoteReadSummary);
  if (
    remoteReadSummary?.operation !== "bucketRegionResolution"
    || remoteReadSummary.admittedSourceBytes !== 0
  ) {
    throw new Error("Native AWS bucket-region resolution returned an invalid read summary");
  }
  return {
    ...expected,
    status: "resolved",
    proof: "awsHeadBucketRegionHeader",
    region,
    remoteReadSummary,
  };
}

function validateAwsBucketRegionResolutionRequest(
  request: AwsBucketRegionResolutionRequest,
): void {
  if (
    request.connectionId.length === 0
    || request.connectionRevision.length === 0
    || request.bucket.length === 0
    || request.bucket.length > 255
    || request.bucket.trim() !== request.bucket
    || request.requestId.length === 0
    || request.taskId.length === 0
  ) {
    throw new Error("AWS bucket-region resolution request is invalid");
  }
}

function normalizeMountedRootCheckResponse(
  value: unknown,
  expected: MountedRootCheckRequest,
): MountedRootCheckResponse {
  const raw = record(value);
  if (
    raw.requestId !== expected.requestId
    || raw.taskId !== expected.taskId
    || raw.mountId !== expected.mountId
    || raw.connectionRevision !== expected.connectionRevision
    || raw.rootGeneration !== expected.rootGeneration
    || raw.status !== "available"
    || raw.proof !== "headBucket"
  ) {
    throw new Error("Native Mounted Root Check returned an invalid response");
  }
  const remoteReadSummary = normalizeRemoteReadSummary(raw.remoteReadSummary);
  if (remoteReadSummary?.operation !== "mountedRootCheck") {
    throw new Error("Native Mounted Root Check returned an invalid response");
  }
  return {
    ...expected,
    status: "available",
    proof: "headBucket",
    remoteReadSummary,
  };
}

function normalizeConnectionEndpoint(value: unknown): ConnectionEndpoint {
  const raw = record(value);
  if (raw.kind === "awsRegional") {
    return { kind: "awsRegional", region: requiredText(raw.region, "region") };
  }
  if (raw.kind === "custom") {
    return {
      kind: "custom",
      baseUrl: requiredText(raw.baseUrl, "baseUrl"),
      signingRegion: requiredText(raw.signingRegion, "signingRegion"),
      defaultBucketRegion: requiredText(
        raw.defaultBucketRegion,
        "defaultBucketRegion",
      ),
    };
  }
  throw new Error("Native Connection endpoint is invalid");
}

function normalizeCredentialSource(value: unknown): CredentialSource {
  const raw = record(value);
  switch (raw.kind) {
    case "keychainStatic":
    case "environmentOnly":
    case "anonymous":
      return { kind: raw.kind };
    case "sharedStaticProfile":
      return {
        kind: "sharedStaticProfile",
        profileName: requiredText(raw.profileName, "profileName"),
      };
    default:
      throw new Error("Native Credential Source is invalid");
  }
}

function normalizeRegionBinding(value: unknown): MountedRootRegionBinding {
  const raw = record(value);
  if (raw.kind === "connectionDefault") return { kind: "connectionDefault" };
  if (raw.kind === "fixed") {
    return { kind: "fixed", region: requiredText(raw.region, "region") };
  }
  throw new Error("Native Mounted Root region binding is invalid");
}

function normalizeConnectionAvailability(value: unknown): ConnectionAvailability {
  switch (value) {
    case "unchecked":
    case "ready":
    case "missing":
    case "locked":
    case "expired":
    case "unavailable":
    case "misconfigured":
    case "revoked":
      return value;
    default:
      throw new Error("Native Connection availability is invalid");
  }
}

function requiredUnsignedInteger(value: unknown, label: string): number {
  if (!Number.isSafeInteger(value) || (value as number) < 0) {
    throw new Error(`Native ${label} is invalid`);
  }
  return value as number;
}

function normalizeConnectionProjection(value: unknown): ConnectionProjection {
  const raw = record(value);
  const addressing = raw.addressing;
  const transport = raw.transport;
  if (addressing !== "pathStyle" && addressing !== "virtualHostedStyle") {
    throw new Error("Native Connection addressing is invalid");
  }
  if (transport !== "httpsSystemTrust" && transport !== "httpCleartext") {
    throw new Error("Native Connection transport is invalid");
  }
  return {
    connectionId: requiredText(raw.connectionId, "connectionId"),
    displayName: requiredText(raw.displayName, "displayName"),
    presentationOrder: requiredUnsignedInteger(
      raw.presentationOrder,
      "presentationOrder",
    ),
    connectionRevision: requiredText(
      raw.connectionRevision,
      "connectionRevision",
    ),
    endpoint: normalizeConnectionEndpoint(raw.endpoint),
    addressing,
    transport,
    credentialBindingId: requiredText(
      raw.credentialBindingId,
      "credentialBindingId",
    ),
    credentialSource: normalizeCredentialSource(raw.credentialSource),
    availability: normalizeConnectionAvailability(raw.availability),
  };
}

function normalizeMountedRootProjection(value: unknown): MountedRootProjection {
  const raw = record(value);
  if (typeof raw.prefix !== "string") {
    throw new Error("Native Mounted Root prefix is invalid");
  }
  return {
    mountId: requiredText(raw.mountId, "mountId"),
    connectionId: requiredText(raw.connectionId, "connectionId"),
    displayName: requiredText(raw.displayName, "displayName"),
    bucket: requiredText(raw.bucket, "bucket"),
    prefix: raw.prefix,
    regionBinding: normalizeRegionBinding(raw.regionBinding),
  };
}

function normalizeConnectionRegistry(value: unknown): ConnectionRegistrySnapshot {
  const raw = record(value);
  if (!Array.isArray(raw.connections) || !Array.isArray(raw.mountedRoots)) {
    throw new Error("Native Connection registry is invalid");
  }
  return {
    documentRevision: requiredUnsignedInteger(
      raw.documentRevision,
      "documentRevision",
    ),
    connections: raw.connections.map(normalizeConnectionProjection),
    mountedRoots: raw.mountedRoots.map(normalizeMountedRootProjection),
    connectionDeletionTombstoneCount: requiredUnsignedInteger(
      raw.connectionDeletionTombstoneCount,
      "connectionDeletionTombstoneCount",
    ),
    credentialCleanupTombstoneCount: requiredUnsignedInteger(
      raw.credentialCleanupTombstoneCount,
      "credentialCleanupTombstoneCount",
    ),
  };
}

function normalizeConnectionRegistryRuntime(value: unknown): ConnectionRegistryRuntime {
  const raw = record(value);
  switch (raw.status) {
    case "ready":
      return { status: "ready", registry: normalizeConnectionRegistry(raw.registry) };
    case "secondProcessLock":
    case "damaged":
    case "unavailable":
      return { status: raw.status };
    case "unsupportedVersion":
      return {
        status: "unsupportedVersion",
        schemaVersion: requiredUnsignedInteger(raw.schemaVersion, "schemaVersion"),
      };
    case "recoveryRequired":
      return {
        status: "recoveryRequired",
        documentRevision: requiredUnsignedInteger(
          raw.documentRevision,
          "documentRevision",
        ),
      };
    default:
      throw new Error("Native Connection registry status is invalid");
  }
}

function normalizePortableSettingsExportResult(
  value: unknown,
): PortableSettingsExportResult {
  const raw = record(value);
  if (raw.kind === "canceled") return { kind: "canceled" };
  if (raw.kind === "exported") {
    return {
      kind: "exported",
      documentRevision: requiredUnsignedInteger(
        raw.documentRevision,
        "documentRevision",
      ),
    };
  }
  throw new Error("Native portable settings export result is invalid");
}

function normalizeRegistryReplacementResult(
  value: unknown,
): RegistryReplacementResult {
  const raw = record(value);
  if (typeof raw.changed !== "boolean") {
    throw new Error("Native settings replacement result is invalid");
  }
  return {
    changed: raw.changed,
    registry: normalizeConnectionRegistry(raw.registry),
  };
}

function normalizeConnectionMutationTarget(value: unknown): ConnectionMutationTarget {
  const raw = record(value);
  switch (raw.kind) {
    case "connection":
      return {
        kind: "connection",
        connectionId: requiredText(raw.connectionId, "connectionId"),
        connectionRevision: requiredText(
          raw.connectionRevision,
          "connectionRevision",
        ),
        credentialBindingId: requiredText(
          raw.credentialBindingId,
          "credentialBindingId",
        ),
      };
    case "mountedRoot":
      return {
        kind: "mountedRoot",
        mountId: requiredText(raw.mountId, "mountId"),
        connectionId: requiredText(raw.connectionId, "connectionId"),
      };
    case "deletedConnection":
      return {
        kind: "deletedConnection",
        connectionId: requiredText(raw.connectionId, "connectionId"),
      };
    case "forgottenMountedRoot":
      return {
        kind: "forgottenMountedRoot",
        mountId: requiredText(raw.mountId, "mountId"),
      };
    default:
      throw new Error("Native Connection mutation target is invalid");
  }
}

function normalizeConnectionMutationOutcome(value: unknown): ConnectionMutationOutcome {
  const raw = record(value);
  if (raw.kind === "nativeStaticCredentialHandoffRequired") {
    return { kind: "nativeStaticCredentialHandoffRequired" };
  }
  if (raw.kind === "nativeStaticCredentialCanceled") {
    return { kind: "nativeStaticCredentialCanceled" };
  }
  if (raw.kind !== "applied" || typeof raw.changed !== "boolean") {
    throw new Error("Native Connection mutation outcome is invalid");
  }
  return {
    kind: "applied",
    documentRevision: requiredUnsignedInteger(
      raw.documentRevision,
      "documentRevision",
    ),
    changed: raw.changed,
    target: normalizeConnectionMutationTarget(raw.target),
  };
}

function cloneBrowserConnectionRegistry(): ConnectionRegistrySnapshot {
  return JSON.parse(JSON.stringify(browserConnectionRegistry)) as ConnectionRegistrySnapshot;
}

function browserConnectionMutation(
  mutation: ConnectionMutation,
): ConnectionMutationOutcome {
  if (mutation.expectedDocumentRevision !== browserConnectionRegistry.documentRevision) {
    throw new Error("Settings Document Revision is stale");
  }
  const staticHandoff = mutation.kind === "createConnection"
    ? mutation.credentialSource.kind === "keychainStatic"
    : mutation.kind === "replaceConnectionAccess"
      && mutation.credential.kind === "replace"
      && mutation.credential.source.kind === "keychainStatic";
  if (staticHandoff) return { kind: "nativeStaticCredentialHandoffRequired" };

  const next = cloneBrowserConnectionRegistry();
  let target: ConnectionMutationTarget;
  switch (mutation.kind) {
    case "createConnection": {
      browserConnectionSequence += 1;
      const connectionId = `connection.browser.${browserConnectionSequence}`;
      const connectionRevision = `revision.browser.${browserConnectionSequence}.1`;
      const credentialBindingId = `binding.browser.${browserConnectionSequence}.1`;
      next.connections.push({
        connectionId,
        displayName: mutation.displayName,
        presentationOrder: mutation.presentationOrder,
        connectionRevision,
        endpoint: mutation.endpoint,
        addressing: mutation.addressing,
        transport: mutation.transport,
        credentialBindingId,
        credentialSource: mutation.credentialSource,
        availability: "unchecked",
      });
      target = {
        kind: "connection",
        connectionId,
        connectionRevision,
        credentialBindingId,
      };
      break;
    }
    case "updateConnectionPresentation": {
      const connection = next.connections.find(
        (candidate) => candidate.connectionId === mutation.connectionId,
      );
      if (!connection) throw new Error("Connection is unknown");
      connection.displayName = mutation.displayName;
      connection.presentationOrder = mutation.presentationOrder;
      target = {
        kind: "connection",
        connectionId: connection.connectionId,
        connectionRevision: connection.connectionRevision,
        credentialBindingId: connection.credentialBindingId,
      };
      break;
    }
    case "replaceConnectionAccess": {
      const connection = next.connections.find(
        (candidate) => candidate.connectionId === mutation.connectionId,
      );
      if (!connection) throw new Error("Connection is unknown");
      if (connection.connectionRevision !== mutation.expectedConnectionRevision) {
        throw new Error("Connection Revision is stale");
      }
      browserConnectionSequence += 1;
      connection.connectionRevision = `revision.browser.access.${browserConnectionSequence}`;
      connection.endpoint = mutation.endpoint;
      connection.addressing = mutation.addressing;
      connection.transport = mutation.transport;
      connection.availability = "unchecked";
      if (mutation.credential.kind === "replace") {
        connection.credentialSource = mutation.credential.source;
        connection.credentialBindingId = `binding.browser.access.${browserConnectionSequence}`;
      }
      target = {
        kind: "connection",
        connectionId: connection.connectionId,
        connectionRevision: connection.connectionRevision,
        credentialBindingId: connection.credentialBindingId,
      };
      break;
    }
    case "deleteConnection": {
      const connection = next.connections.find(
        (candidate) => candidate.connectionId === mutation.connectionId,
      );
      if (!connection) throw new Error("Connection is unknown");
      if (connection.connectionRevision !== mutation.expectedConnectionRevision) {
        throw new Error("Connection Revision is stale");
      }
      next.connections = next.connections.filter(
        (candidate) => candidate.connectionId !== mutation.connectionId,
      );
      next.mountedRoots = next.mountedRoots.filter(
        (candidate) => candidate.connectionId !== mutation.connectionId,
      );
      next.connectionDeletionTombstoneCount += 1;
      target = { kind: "deletedConnection", connectionId: mutation.connectionId };
      break;
    }
    case "createMountedRoot": {
      if (!next.connections.some(
        (candidate) => candidate.connectionId === mutation.connectionId,
      )) {
        throw new Error("Mounted Root Connection is unknown");
      }
      browserMountSequence += 1;
      const mountId = `mount.browser.${browserMountSequence}`;
      next.mountedRoots.push({
        mountId,
        connectionId: mutation.connectionId,
        displayName: mutation.displayName,
        bucket: mutation.bucket,
        prefix: mutation.prefix,
        regionBinding: mutation.regionBinding,
      });
      target = { kind: "mountedRoot", mountId, connectionId: mutation.connectionId };
      break;
    }
    case "updateMountedRoot": {
      const mountedRoot = next.mountedRoots.find(
        (candidate) => candidate.mountId === mutation.mountId,
      );
      if (!mountedRoot) throw new Error("Mounted Root is unknown");
      mountedRoot.displayName = mutation.displayName;
      mountedRoot.bucket = mutation.bucket;
      mountedRoot.prefix = mutation.prefix;
      mountedRoot.regionBinding = mutation.regionBinding;
      target = {
        kind: "mountedRoot",
        mountId: mountedRoot.mountId,
        connectionId: mountedRoot.connectionId,
      };
      break;
    }
    case "forgetMountedRoot": {
      if (!next.mountedRoots.some(
        (candidate) => candidate.mountId === mutation.mountId,
      )) {
        throw new Error("Mounted Root is unknown");
      }
      next.mountedRoots = next.mountedRoots.filter(
        (candidate) => candidate.mountId !== mutation.mountId,
      );
      target = { kind: "forgottenMountedRoot", mountId: mutation.mountId };
      break;
    }
  }
  next.documentRevision += 1;
  browserConnectionRegistry = next;
  return {
    kind: "applied",
    documentRevision: next.documentRevision,
    changed: true,
    target,
  };
}

export const inspectorApi = {
  async pickWorkspaceRoot(): Promise<WorkspaceRootPickResult> {
    if (!isTauri()) {
      browserWorkspaceRoots.add(mockWorkspaceRoot.rootId);
      return mockDelay({ kind: "boundCaller", root: { ...mockWorkspaceRoot } }, 220);
    }
    const raw = await invoke<unknown>("pick_local_workspace_root");
    const envelope = record(raw);
    if (envelope.kind === "canceled") return { kind: "canceled" };
    if (envelope.kind === "boundCaller" && envelope.root != null) {
      return { kind: "boundCaller", root: normalizeWorkspaceRoot(envelope.root) };
    }
    if (envelope.kind === "focusedExisting") {
      return { kind: "focusedExisting", windowId: text(envelope.windowId) };
    }
    if (envelope.kind === "openedWindow") {
      return { kind: "openedWindow", windowId: text(envelope.windowId) };
    }
    throw new Error("Native Workspace Root picker returned an invalid response");
  },

  async getWindowWorkspaceRoot(): Promise<WorkspaceRoot | null> {
    if (!isTauri()) return null;
    const raw = await invoke<unknown>("get_window_workspace_root");
    return raw == null ? null : normalizeWorkspaceRoot(raw);
  },

  async getConnectionRegistry(): Promise<ConnectionRegistryRuntime> {
    if (!isTauri()) {
      return mockDelay({
        status: "ready",
        registry: cloneBrowserConnectionRegistry(),
      }, 120);
    }
    return normalizeConnectionRegistryRuntime(
      await invoke<unknown>("get_connection_registry"),
    );
  },

  async recoverConnectionRegistry(): Promise<ConnectionRegistryRuntime> {
    if (!isTauri()) {
      return mockDelay({
        status: "ready",
        registry: cloneBrowserConnectionRegistry(),
      }, 120);
    }
    return normalizeConnectionRegistryRuntime(
      await invoke<unknown>("recover_connection_registry"),
    );
  },

  async exportConnectionSettings(): Promise<PortableSettingsExportResult> {
    if (!isTauri()) {
      return mockDelay({
        kind: "exported",
        documentRevision: browserConnectionRegistry.documentRevision,
      }, 120);
    }
    return normalizePortableSettingsExportResult(
      await invoke<unknown>("export_connection_settings"),
    );
  },

  async importConnectionSettings(
    expectedDocumentRevision: number,
  ): Promise<RegistryReplacementResult | null> {
    if (!Number.isSafeInteger(expectedDocumentRevision) || expectedDocumentRevision < 0) {
      throw new Error("Settings Document Revision is invalid");
    }
    if (!isTauri()) return mockDelay(null, 120);
    const raw = await invoke<unknown>("import_connection_settings", {
      expectedDocumentRevision,
    });
    return raw === null ? null : normalizeRegistryReplacementResult(raw);
  },

  async resetApplicationSettings(
    expectedDocumentRevision: number,
  ): Promise<RegistryReplacementResult> {
    if (!Number.isSafeInteger(expectedDocumentRevision) || expectedDocumentRevision < 0) {
      throw new Error("Settings Document Revision is invalid");
    }
    if (!isTauri()) {
      const changed = browserConnectionRegistry.connections.length > 0
        || browserConnectionRegistry.mountedRoots.length > 0;
      if (changed) {
        const current = browserConnectionRegistry;
        browserConnectionRegistry = {
          documentRevision: current.documentRevision + 1,
          connections: [],
          mountedRoots: [],
          connectionDeletionTombstoneCount:
            current.connectionDeletionTombstoneCount + current.connections.length,
          credentialCleanupTombstoneCount:
            current.credentialCleanupTombstoneCount + current.connections.filter(
              (connection) => connection.credentialSource.kind === "keychainStatic",
            ).length,
        };
      }
      return mockDelay({
        changed,
        registry: cloneBrowserConnectionRegistry(),
      }, 180);
    }
    return normalizeRegistryReplacementResult(
      await invoke<unknown>("reset_application_settings", {
        expectedDocumentRevision,
      }),
    );
  },

  async applyConnectionMutation(
    mutation: ConnectionMutation,
  ): Promise<ConnectionMutationOutcome> {
    if (!Number.isSafeInteger(mutation.expectedDocumentRevision)
      || mutation.expectedDocumentRevision < 0) {
      throw new Error("Settings Document Revision is invalid");
    }
    if (!isTauri()) return mockDelay(browserConnectionMutation(mutation), 180);
    return normalizeConnectionMutationOutcome(
      await invoke<unknown>("apply_connection_mutation", { mutation }),
    );
  },

  async checkConnection(
    request: ConnectionCheckRequest,
  ): Promise<ConnectionCheckResponse> {
    if (!request.connectionId || !request.connectionRevision || !request.requestId) {
      throw new Error("Connection Check request is invalid");
    }
    if (!isTauri()) {
      const connection = browserConnectionRegistry.connections.find(
        (candidate) => candidate.connectionId === request.connectionId,
      );
      if (!connection || connection.connectionRevision !== request.connectionRevision) {
        throw new Error("Connection Revision is stale");
      }
      return mockDelay({
        requestId: request.requestId,
        outcome: {
          availability: "ready",
          proof: "localConstructionOnly",
        },
      }, 160);
    }
    const raw = record(await invoke<unknown>("check_connection", {
      connectionId: request.connectionId,
      connectionRevision: request.connectionRevision,
      requestId: request.requestId,
    }));
    const outcome = record(raw.outcome);
    if (raw.requestId !== request.requestId
      || outcome.proof !== "localConstructionOnly") {
      throw new Error("Native Connection Check returned an invalid response");
    }
    return {
      requestId: request.requestId,
      outcome: {
        availability: normalizeConnectionAvailability(outcome.availability),
        proof: "localConstructionOnly",
      },
    };
  },

  async revokePreviousConnectionRevisions(
    request: ConnectionRevocationRequest,
  ): Promise<ConnectionRevocationResponse> {
    if (!request.connectionId
      || !request.currentConnectionRevision
      || !request.requestId) {
      throw new Error("Connection Revocation request is invalid");
    }
    if (!isTauri()) {
      const connection = browserConnectionRegistry.connections.find(
        (candidate) => candidate.connectionId === request.connectionId,
      );
      if (!connection
        || connection.connectionRevision !== request.currentConnectionRevision) {
        throw new Error("Connection Revision is stale");
      }
      return mockDelay({
        requestId: request.requestId,
        outcome: {
          revokedRevisionCount: 0,
          affectedActiveLeaseCount: 0,
        },
      }, 120);
    }
    const raw = record(await invoke<unknown>(
      "revoke_previous_connection_revisions",
      {
        connectionId: request.connectionId,
        currentConnectionRevision: request.currentConnectionRevision,
        requestId: request.requestId,
      },
    ));
    const outcome = record(raw.outcome);
    if (raw.requestId !== request.requestId) {
      throw new Error("Native Connection Revocation returned an invalid response");
    }
    return {
      requestId: request.requestId,
      outcome: {
        revokedRevisionCount: requiredUnsignedInteger(
          outcome.revokedRevisionCount,
          "revokedRevisionCount",
        ),
        affectedActiveLeaseCount: requiredUnsignedInteger(
          outcome.affectedActiveLeaseCount,
          "affectedActiveLeaseCount",
        ),
      },
    };
  },

  async openMountedRoot(
    mountId: string,
    disposition: OpenRootDisposition = "focusOrOpen",
  ): Promise<MountedRootOpenResult> {
    if (mountId.length === 0) {
      throw new Error("Mounted Root identity is required");
    }
    if (!isTauri()) {
      const root: WorkspaceRoot = {
        kind: "objectStore",
        rootId: `mock-object-store-root-${mountId}`,
        displayName: mountId,
        displayPath: `s3://mock/${mountId}`,
      };
      browserWorkspaceRoots.add(root.rootId);
      browserMountedWorkspaceRoots.set(root.rootId, root);
      return mockDelay({ kind: "boundCaller", root }, 220);
    }
    const envelope = record(await invoke<unknown>("open_mounted_root", {
      mountId,
      disposition,
    }));
    if (envelope.kind === "boundCaller" && envelope.root != null) {
      return { kind: "boundCaller", root: normalizeWorkspaceRoot(envelope.root) };
    }
    if (envelope.kind === "focusedExisting") {
      return { kind: "focusedExisting", windowId: requiredText(envelope.windowId, "windowId") };
    }
    if (envelope.kind === "openedWindow") {
      return { kind: "openedWindow", windowId: requiredText(envelope.windowId, "windowId") };
    }
    throw new Error("Native Mounted Root open returned an invalid response");
  },

  async discoverBuckets(
    request: BucketDiscoveryRequest,
  ): Promise<BucketDiscoveryResponse> {
    validateBucketDiscoveryRequest(request);
    if (!isTauri()) {
      const signature = {
        connectionId: request.connectionId,
        connectionRevision: request.connectionRevision,
        taskId: request.taskId,
        namePrefix: request.namePrefix,
        regionFilter: request.regionFilter,
        pageSize: request.pageSize,
      };
      let buckets: BucketCandidate[];
      let offset: number;
      if (request.cursor) {
        const retained = browserBucketCursors.get(request.cursor);
        browserBucketCursors.delete(request.cursor);
        if (
          !retained
          || JSON.stringify(retained.request) !== JSON.stringify(signature)
        ) {
          throw new Error("Mock Bucket Discovery cursor is invalid or stale");
        }
        buckets = retained.buckets;
        offset = retained.offset;
      } else {
        buckets = [
          { name: "analytics-prod", region: "us-east-1" },
          { name: "archive-cold", region: "us-west-2" },
          { name: "events-raw", region: "us-east-1" },
          { name: "warehouse", region: "eu-west-1" },
        ].filter((bucket) => (
          request.namePrefix === undefined
          || bucket.name.startsWith(request.namePrefix)
        ));
        offset = 0;
      }
      const end = Math.min(offset + request.pageSize, buckets.length);
      const hasMore = end < buckets.length;
      let nextCursor: string | undefined;
      if (hasMore) {
        browserBucketCursorSequence += 1;
        nextCursor = `mock-bucket-cursor-${browserBucketCursorSequence}`;
        browserBucketCursors.set(nextCursor, {
          request: signature,
          buckets,
          offset: end,
        });
      }
      return mockDelay({
        requestId: request.requestId,
        taskId: request.taskId,
        capability: "available",
        page: {
          connectionRevision: request.connectionRevision,
          buckets: buckets.slice(offset, end),
          paging: "boundedSnapshot",
          hasMore,
        },
        remoteReadSummary: {
          policyVersion: 1,
          operation: "bucketDiscovery",
          outcome: "succeeded",
          logicalRequests: 1,
          httpAttempts: 1,
          retries: 0,
          throttlingRetries: 0,
          admittedSourceBytes: 0,
          wireBodyBytes: 0,
          coalescingOverreadBytes: 0,
          discardedLateBodyBytes: 0,
          listPages: 1,
          listItems: buckets.length,
          uniqueObjects: 0,
          cacheHitRequests: 0,
          cacheHitBytes: 0,
          cacheMissRequests: 0,
          cacheJoins: 0,
          cacheInsertions: 0,
          cacheEvictions: 0,
          cacheBypasses: 0,
          byteLimited: false,
          warnings: [],
          omittedWarningCount: 0,
        },
        ...(nextCursor ? { nextCursor } : {}),
      }, 220);
    }
    return normalizeBucketDiscoveryResponse(
      await invoke<unknown>("discover_buckets", {
        connectionId: request.connectionId,
        connectionRevision: request.connectionRevision,
        requestId: request.requestId,
        taskId: request.taskId,
        namePrefix: request.namePrefix ?? null,
        regionFilter: request.regionFilter ?? null,
        pageSize: request.pageSize,
        cursor: request.cursor ?? null,
      }),
      request,
    );
  },

  async resolveAwsBucketRegion(
    request: AwsBucketRegionResolutionRequest,
  ): Promise<AwsBucketRegionResolutionResponse> {
    validateAwsBucketRegionResolutionRequest(request);
    if (!isTauri()) {
      const connection = browserConnectionRegistry.connections.find(
        (candidate) => candidate.connectionId === request.connectionId,
      );
      if (
        !connection
        || connection.connectionRevision !== request.connectionRevision
      ) {
        throw new Error("Connection Revision is stale");
      }
      if (connection.endpoint.kind !== "awsRegional") {
        throw new Error(
          "AWS bucket-region resolution is available only for AWS Regional Connections",
        );
      }
      const knownRegions: Record<string, string> = {
        "analytics-prod": "us-east-1",
        "archive-cold": "us-west-2",
        "events-raw": "us-east-1",
        warehouse: "eu-west-1",
      };
      return mockDelay({
        ...request,
        status: "resolved",
        proof: "awsHeadBucketRegionHeader",
        region: knownRegions[request.bucket] ?? connection.endpoint.region,
        remoteReadSummary: {
          policyVersion: 1,
          operation: "bucketRegionResolution",
          outcome: "succeeded",
          logicalRequests: 1,
          httpAttempts: 1,
          retries: 0,
          throttlingRetries: 0,
          admittedSourceBytes: 0,
          wireBodyBytes: 0,
          coalescingOverreadBytes: 0,
          discardedLateBodyBytes: 0,
          listPages: 0,
          listItems: 0,
          uniqueObjects: 0,
          cacheHitRequests: 0,
          cacheHitBytes: 0,
          cacheMissRequests: 0,
          cacheJoins: 0,
          cacheInsertions: 0,
          cacheEvictions: 0,
          cacheBypasses: 0,
          byteLimited: false,
          warnings: [],
          omittedWarningCount: 0,
        },
      }, 220);
    }
    return normalizeAwsBucketRegionResolutionResponse(
      await invoke<unknown>("resolve_aws_bucket_region", {
        connectionId: request.connectionId,
        connectionRevision: request.connectionRevision,
        bucket: request.bucket,
        requestId: request.requestId,
        taskId: request.taskId,
      }),
      request,
    );
  },

  async checkMountedRoot(
    request: MountedRootCheckRequest,
  ): Promise<MountedRootCheckResponse> {
    if (
      request.mountId.length === 0
      || request.connectionRevision.length === 0
      || request.requestId.length === 0
      || request.taskId.length === 0
      || (request.rootGeneration !== undefined
        && (!Number.isInteger(request.rootGeneration) || request.rootGeneration < 0))
    ) {
      throw new Error("Mounted Root Check request is invalid");
    }
    if (!isTauri()) {
      return mockDelay({
        ...request,
        status: "available",
        proof: "headBucket",
        remoteReadSummary: {
          policyVersion: 1,
          operation: "mountedRootCheck",
          outcome: "succeeded",
          logicalRequests: 1,
          httpAttempts: 1,
          retries: 0,
          throttlingRetries: 0,
          admittedSourceBytes: 0,
          wireBodyBytes: 0,
          coalescingOverreadBytes: 0,
          discardedLateBodyBytes: 0,
          listPages: 0,
          listItems: 0,
          uniqueObjects: 0,
          cacheHitRequests: 0,
          cacheHitBytes: 0,
          cacheMissRequests: 0,
          cacheJoins: 0,
          cacheInsertions: 0,
          cacheEvictions: 0,
          cacheBypasses: 0,
          byteLimited: false,
          warnings: [],
          omittedWarningCount: 0,
        },
      }, 220);
    }
    return normalizeMountedRootCheckResponse(
      await invoke<unknown>("check_mounted_root", {
        mountId: request.mountId,
        connectionRevision: request.connectionRevision,
        requestId: request.requestId,
        taskId: request.taskId,
        rootGeneration: request.rootGeneration ?? null,
      }),
      request,
    );
  },

  async listWorkspaceEntries(
    rootId: string,
    parentEntryId?: string,
    cursor?: string,
  ): Promise<WorkspaceEntryPage> {
    if (!isTauri()) {
      if (!browserWorkspaceRoots.has(rootId)) {
        throw new Error("Mock Workspace Root is not open");
      }
      if (cursor !== undefined) {
        const continuation = browserWorkspaceCursors.get(cursor);
        if (
          !continuation
          || continuation.rootId !== rootId
          || continuation.parentEntryId !== parentEntryId
        ) {
          throw new Error("Mock Workspace entry cursor is no longer valid");
        }
        browserWorkspaceCursors.delete(cursor);
        const published = browserWorkspacePublishedEntries.get(rootId) ?? new Set<string>();
        continuation.items.forEach((entry) => published.add(entry.entryId));
        browserWorkspacePublishedEntries.set(rootId, published);
        return mockDelay({
          rootId,
          parentEntryId,
          generation: continuation.generation,
          items: continuation.items.map(asCheckingWorkspaceEntry),
          truncated: false,
        }, 180);
      }
      if (parentEntryId === undefined) {
        browserWorkspaceGeneration += 1;
        browserWorkspacePublishedEntries.set(rootId, new Set());
        for (const [key, continuation] of browserWorkspaceCursors) {
          if (continuation.rootId === rootId) browserWorkspaceCursors.delete(key);
        }
      }
      const generation = Math.max(1, browserWorkspaceGeneration);
      const sourceItems = browserMountedWorkspaceRoots.has(rootId)
        ? mockRemoteWorkspaceEntries
        : parentEntryId === undefined
          ? mockWorkspaceRootEntries
          : mockWorkspaceEntriesByParent[parentEntryId] ?? [];
      const pageItems = sourceItems.slice(0, 3);
      const remainingItems = sourceItems.slice(3);
      const published = browserWorkspacePublishedEntries.get(rootId) ?? new Set<string>();
      pageItems.forEach((entry) => published.add(entry.entryId));
      browserWorkspacePublishedEntries.set(rootId, published);
      let nextCursor: string | undefined;
      if (remainingItems.length > 0) {
        browserWorkspaceCursorSequence += 1;
        nextCursor = `mock-workspace-cursor-${browserWorkspaceCursorSequence}`;
        browserWorkspaceCursors.set(nextCursor, {
          rootId,
          parentEntryId,
          generation,
          items: remainingItems,
        });
      }
      return mockDelay({
        rootId,
        parentEntryId,
        generation,
        items: pageItems.map(asCheckingWorkspaceEntry),
        ...(nextCursor ? { nextCursor } : {}),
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

  async recognizeWorkspaceEntries(
    rootId: string,
    generation: number,
  ): Promise<WorkspaceEntryRecognitionBatch> {
    if (!Number.isSafeInteger(generation) || generation < 0) {
      throw new Error("Workspace recognition generation is invalid");
    }
    if (!isTauri()) {
      if (!browserWorkspaceRoots.has(rootId)) {
        throw new Error("Mock Workspace Root is not open");
      }
      const templates = [
        ...mockWorkspaceRootEntries,
        ...mockRemoteWorkspaceEntries,
        ...Object.values(mockWorkspaceEntriesByParent).flat(),
      ];
      const published = browserWorkspacePublishedEntries.get(rootId) ?? new Set<string>();
      const items = templates.filter((entry) => published.has(entry.entryId));
      return mockDelay({ rootId, generation, items, remaining: 0 }, 90);
    }
    return normalizeWorkspaceEntryRecognitionBatch(
      await invoke<unknown>("recognize_workspace_entries", {
        rootId,
        generation,
        limit: 16,
      }),
      rootId,
      generation,
    );
  },

  async activateWorkspaceEntry(
    rootId: string,
    entryId: string,
    mode: "focusOrOpen" | "fresh",
    openRequestId: string,
  ): Promise<WorkspaceActivation> {
    if (!isTauri()) {
      if (!browserWorkspaceRoots.has(rootId)) {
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
      await invokeRemoteSessionCommand<unknown>("activate_workspace_entry", {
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
      browserMountedWorkspaceRoots.delete(rootId);
      return mockDelay(removed, 80);
    }
    const raw = await invoke<unknown>("close_workspace_path");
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
      await invokeRemoteSessionCommand<unknown>("open_latest_revision", {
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
      await invokeRemoteSessionCommand<unknown>("get_parquet_page_detail", {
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
      await invokeRemoteSessionCommand<unknown>("preview_parquet_data", {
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
    const raw = await invokeRemoteSessionCommand<unknown>("run_query", {
      sessionId,
      sql,
      previewRows: 500,
    });
    return normalizeQuery(raw, sql);
  },
};
