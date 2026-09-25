import {
  DEFAULT_INSPECTION_PREVIEW_LIMIT, MAX_INSPECTION_PREVIEW_LIMIT,
  MAX_INSPECTION_PREVIEW_COLUMNS, MAX_INSPECTION_PREVIEW_CELL_CHARS,
} from "../shared/previewPolicy";
import { BUILD_FORMAT_DELTA, BUILD_FORMAT_HUDI, BUILD_FORMAT_ICEBERG } from "../buildSelection";
/**
 * Turns unknown values from the native boundary into typed evidence.
 *
 * Nothing here performs I/O: every function takes a value that has already
 * crossed the boundary and either proves its shape or fails loudly. That is
 * what lets this whole layer be tested without a Tauri host, and what keeps a
 * malformed response from reaching a view as a half-typed object.
 */
import type {
  ArrowBatchSummary,
  AvroBlock,
  AvroBlockDetail,
  AvroFileEvidence,
  AvroFileOverview,
  AvroHeaderEvidence,
  AvroSchemaNode,
  BoundedPage,
  ColumnChunk,
  ContainmentReport,
  CsvFileOverview,
  DataTypeFamily,
  DeltaTableOverview,
  FileOverview,
  HudiTableOverview,
  IcebergTableOverview,
  OpenAttemptPhase,
  OpenAttemptSnapshot,
  OrcColumn,
  OrcFileEvidence,
  OrcFileOverview,
  OrcSchemaNode,
  OrcStream,
  OrcStreamDetail,
  OrcStripe,
  PaimonDrillIn,
  PaimonEntryAvailability,
  PaimonManifest,
  PaimonManifestEntry,
  PaimonResourceVector,
  PaimonTableOverview,
  InspectionDataPreview,
  ParquetFileOverview,
  ParquetPage,
  ParquetPageDecodedEntries,
  ParquetPageDetail,
  ParquetPageKind,
  ParquetPageLayoutKind,
  ParquetPagePage,
  ParquetPageRowRangeSource,
  ParquetPreviewScope,
  InspectionPreviewSemantics,
  PlanArtifact,
  PlanCompleteness,
  PlanEvidence,
  PlanEvidenceDiagnostic,
  PlanEvidenceLimits,
  PlanMetricUnit,
  PlanProjection,
  PlanProjectionNode,
  QueryAvailability,
  QueryResult,
  QueryScanAccountAvailability,
  RemoteAvailabilityEffect,
  RemoteNextAction,
  RemoteOperationErrorCode,
  RemoteOperationErrorEnvelope,
  RemoteReadLimitingAxis,
  RemoteReadOperation,
  RemoteReadProgress,
  RemoteReadSummary,
  RemoteSessionOperation,
  ResultColumn,
  RowGroup,
  RunMetric,
  RunTargetBinding,
  SchemaField,
  SourceAccess,
  WorkspaceActivation,
  WorkspaceCandidateKind,
  WorkspaceEntry,
  WorkspaceEntryPage,
  WorkspaceEntryRecognition,
  WorkspaceEntryRecognitionBatch,
  WorkspaceRoot,
  WorkspaceStructuralKind,
  WorkerPresentationBinding,
} from "../types";
import type {
  AwsBucketRegionResolutionRequest,
  AwsBucketRegionResolutionResponse,
  BucketCandidate,
  BucketDiscoveryRequest,
  BucketDiscoveryResponse,
  ConnectionAvailability,
  ConnectionEndpoint,
  ConnectionMutationOutcome,
  ConnectionMutationTarget,
  ConnectionProjection,
  ConnectionRegistryRuntime,
  ConnectionRegistrySnapshot,
  CredentialSource,
  CredentialVaultProjection,
  CredentialVaultOutcome,
  MountedRootCheckRequest,
  MountedRootCheckResponse,
  MountedRootProjection,
  MountedRootRegionBinding,
  Page,
  PortableSettingsExportResult,
  RegistryReplacementResult,
} from "./types";
import { normalizeIcebergOverviewFields } from "./icebergDecode";
import { normalizeDeltaOverviewFields } from "./deltaDecode";
import { normalizeHudiArenaRoot } from "./hudiDecode";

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
export const number = (value: unknown, fallback = 0) =>
  typeof value === "number" && Number.isFinite(value) ? value : fallback;

export const text = (value: unknown, fallback = "") =>
  typeof value === "string" ? value : fallback;

export const record = (value: unknown): Record<string, unknown> =>
  value && typeof value === "object" ? (value as Record<string, unknown>) : {};

export const array = (value: unknown): unknown[] => (Array.isArray(value) ? value : []);

function normalizeSourceAccess(value: unknown): SourceAccess {
  const raw = record(value);
  if (raw.kind === "local") {
    if (Object.keys(raw).length !== 1) throw new Error("Local source access contains an unknown field");
    return { kind: "local" };
  }
  if (raw.kind !== "remote") {
    throw new Error("Inspection source returned an unsupported access kind");
  }
  const fields = new Set(["kind", "connectionId", "connectionName", "connectionRevision", "transport", "guardStrength", "revisionFingerprint", "httpWarning", "targetRevisionId"]);
  if (Object.keys(raw).length !== fields.size || Object.keys(raw).some((field) => !fields.has(field))) throw new Error("Remote source access contains an unknown or missing field");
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
  if (typeof raw.httpWarning !== "boolean" || raw.httpWarning !== (transport === "httpCleartext")) throw new Error("Remote source returned an inconsistent HTTP warning");
  return {
    kind: "remote",
    connectionId: requiredText(raw.connectionId, "connectionId"),
    connectionName: requiredText(raw.connectionName, "connectionName"),
    connectionRevision: requiredText(raw.connectionRevision, "connectionRevision"),
    transport,
    guardStrength,
    revisionFingerprint,
    httpWarning: raw.httpWarning,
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
    && operation !== "fileOpen"
    && operation !== "paimonOpen"
    && operation !== "icebergOpen"
    && operation !== "deltaOpen"
    && operation !== "hudiOpen"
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

export function normalizeRemoteOperationError(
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

function normalizeSchemaField(value: unknown, prefix = "field"): SchemaField {
  const raw = record(value);
  const name = text(raw.name, prefix);
  const repetition = text(raw.repetition).toUpperCase();
  return {
    id: text(raw.id, `${prefix}.${name}`),
    name,
    logicalType: text(raw.dataType ?? raw.logicalType, "Unknown"),
    logicalTypeFamily: dataTypeFamily(raw.logicalTypeFamily),
    physicalType: text(raw.physicalType, "DERIVED"),
    physicalTypeFamily: dataTypeFamily(raw.physicalTypeFamily),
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

export function normalizeOverview(value: unknown): FileOverview | null {
  const envelope = record(value);
  if (envelope.canceled === true) return null;
  const raw = record(envelope.file ?? envelope.overview ?? value);
  if (Object.keys(raw).length === 0) return null;
  const overview = normalizeOverviewByKind(raw);
  const worker = normalizeWorkerPresentationBinding(raw.worker);
  return worker === null ? overview : { ...overview, worker };
}

function normalizeOverviewByKind(raw: Record<string, unknown>): FileOverview {
  // Route on the discriminator the native layer sends. An absent kind is the
  // browser mock, which only ever describes a Parquet file.
  if (raw.targetKind === "paimonTable") return normalizePaimonOverview(raw);
  if (raw.targetKind === "orcFile") return normalizeOrcOverview(raw);
  if (raw.targetKind === "avroFile") return normalizeAvroOverview(raw);
  if (raw.targetKind === "csvFile") return normalizeCsvOverview(raw);
  if (BUILD_FORMAT_ICEBERG && raw.targetKind === "icebergTable") return normalizeIcebergOverview(raw);
  if (BUILD_FORMAT_DELTA && raw.targetKind === "deltaTable") return normalizeDeltaOverview(raw);
  if (BUILD_FORMAT_HUDI && raw.targetKind === "hudiTable") return normalizeHudiOverview(raw);
  if (raw.targetKind !== undefined && raw.targetKind !== "parquetFile") {
    throw new Error("Inspection session returned an unsupported target kind");
  }
  return normalizeParquetOverview(raw);
}

const SAFE_WORKER_REFERENCE = /^[A-Za-z0-9][A-Za-z0-9._:+-]{0,95}$/;

/**
 * The safe Worker/epoch correlation a Worker-owned Session publishes with.
 * Every native Open attaches one; it is never a handle or dispatch authority.
 */
export function normalizeWorkerPresentationBinding(
  value: unknown,
): WorkerPresentationBinding | null {
  if (value === undefined || value === null) return null;
  const raw = record(value);
  const admitted = new Set(["workerGroupId", "entryReference", "epochReference"]);
  const unknown = Object.keys(raw).find((key) => !admitted.has(key));
  if (unknown) throw new Error(`Worker presentation binding contains unknown field ${unknown}`);
  const field = (key: "workerGroupId" | "entryReference" | "epochReference"): string => {
    const text = requiredText(raw[key], key);
    if (!SAFE_WORKER_REFERENCE.test(text) || text.includes("..")) {
      throw new Error(`Worker presentation binding ${key} is not a safe reference`);
    }
    return text;
  };
  return {
    workerGroupId: field("workerGroupId"),
    entryReference: field("entryReference"),
    epochReference: field("epochReference"),
  };
}
function requireExactRemoteOpenEnvelope(
  raw: Record<string, unknown>,
  format: "Delta" | "Hudi" | "Iceberg",
  expectedOperation: "deltaOpen" | "hudiOpen" | "icebergOpen",
): void {
  const access = record(raw.sourceAccess);
  if (access.kind !== "remote") {
    if (raw.remoteReadSummary !== undefined && raw.remoteReadSummary !== null) {
      throw new Error(`Local ${format} Overview must omit remoteReadSummary`);
    }
    return;
  }

  const accessFields = new Set([
    "kind",
    "connectionId",
    "connectionName",
    "connectionRevision",
    "transport",
    "guardStrength",
    "revisionFingerprint",
    "httpWarning",
    "targetRevisionId",
  ]);
  if (
    Object.keys(access).length !== accessFields.size
    || Object.keys(access).some((field) => !accessFields.has(field))
  ) {
    throw new Error(`Remote ${format} sourceAccess has unknown or missing field`);
  }
  if (
    typeof access.httpWarning !== "boolean"
    || access.httpWarning !== (access.transport === "httpCleartext")
  ) {
    throw new Error(`Remote ${format} sourceAccess has inconsistent httpWarning`);
  }

  // A Worker-owned Session keeps its read ledger in the Worker; the Open
  // publishes a summary only when the capture ran in-process.
  if (raw.remoteReadSummary === undefined || raw.remoteReadSummary === null) return;
  const summary = record(raw.remoteReadSummary);
  const requiredSummaryFields = [
    "policyVersion",
    "operation",
    "outcome",
    "logicalRequests",
    "httpAttempts",
    "retries",
    "throttlingRetries",
    "admittedSourceBytes",
    "wireBodyBytes",
    "coalescingOverreadBytes",
    "discardedLateBodyBytes",
    "listPages",
    "listItems",
    "uniqueObjects",
    "cacheHitRequests",
    "cacheHitBytes",
    "cacheMissRequests",
    "cacheJoins",
    "cacheInsertions",
    "cacheEvictions",
    "cacheBypasses",
    "byteLimited",
    "warnings",
    "omittedWarningCount",
  ];
  const admittedSummaryFields = new Set([
    ...requiredSummaryFields,
    "limitingAxis",
  ]);
  if (
    requiredSummaryFields.some((field) => !(field in summary))
    || Object.keys(summary).some((field) => !admittedSummaryFields.has(field))
  ) {
    throw new Error(
      `Remote ${format} remoteReadSummary has unknown or missing field`,
    );
  }
  if (summary.operation !== expectedOperation) {
    const article = expectedOperation === "icebergOpen" ? "an" : "a";
    throw new Error(
      `Remote ${format} Overview requires ${article} ${expectedOperation} read summary`,
    );
  }
  const numericSummaryFields = requiredSummaryFields.filter((field) =>
    field !== "operation"
    && field !== "outcome"
    && field !== "byteLimited"
    && field !== "warnings"
  );
  if (
    numericSummaryFields.some((field) =>
      typeof summary[field] !== "number"
      || !Number.isSafeInteger(summary[field])
      || (summary[field] as number) < 0)
    || summary.outcome !== "succeeded"
    || typeof summary.byteLimited !== "boolean"
    || !Array.isArray(summary.warnings)
    || summary.warnings.some((warning) => typeof warning !== "string")
  ) {
    throw new Error(`Remote ${format} remoteReadSummary has malformed evidence`);
  }
}

function normalizeHudiOverview(raw: Record<string, unknown>): HudiTableOverview {
  const formatFields = [
    "arenaId",
    "boundInstant",
    "fingerprints",
    "tableContract",
    "operations",
    "capabilities",
    "providerInventory",
    "resourceAccount",
    "metadataSourceReadBytes",
    "sections",
    "query",
  ] as const;
  rejectUnknownOverviewFields(raw, formatFields, "Hudi");
  requireExactRemoteOpenEnvelope(raw, "Hudi", "hudiOpen");
  const format = normalizeHudiArenaRoot(
    Object.fromEntries(formatFields.map((field) => [field, raw[field]])),
  );
  return {
    targetKind: "hudiTable",
    sessionId: requiredText(raw.sessionId, "sessionId"),
    sourceName: requiredText(raw.sourceName, "sourceName"),
    sourcePath: requiredText(raw.sourcePath, "sourcePath"),
    sourceRevision: requiredText(raw.sourceRevision, "sourceRevision"),
    fileSize: requiredNonNegativeInteger(raw.fileSize, "fileSize"),
    modifiedAt: requiredText(raw.modifiedAt, "modifiedAt"),
    warnings: array(raw.warnings).map((item) => text(item)).filter(Boolean),
    sourceAccess: normalizeSourceAccess(raw.sourceAccess),
    remoteReadSummary: normalizeRemoteReadSummary(raw.remoteReadSummary),
    ...format,
  };
}

function normalizeDeltaOverview(raw: Record<string, unknown>): DeltaTableOverview {
  rejectUnknownOverviewFields(raw, ["boundVersion", "protocol", "metadata", "capabilities", "actionCoverage", "sections", "audit"], "Delta");
  requireExactRemoteOpenEnvelope(raw, "Delta", "deltaOpen");
  const fields = normalizeDeltaOverviewFields({
    boundVersion: raw.boundVersion,
    protocol: raw.protocol,
    metadata: raw.metadata,
    capabilities: raw.capabilities,
    actionCoverage: raw.actionCoverage,
    sections: raw.sections,
    audit: raw.audit,
  });
  return {
    targetKind: "deltaTable",
    sessionId: requiredText(raw.sessionId, "sessionId"),
    sourceName: requiredText(raw.sourceName, "sourceName"),
    sourcePath: requiredText(raw.sourcePath, "sourcePath"),
    sourceRevision: requiredText(raw.sourceRevision, "sourceRevision"),
    fileSize: requiredNonNegativeInteger(raw.fileSize, "fileSize"),
    modifiedAt: requiredText(raw.modifiedAt, "modifiedAt"),
    warnings: array(raw.warnings).map((item) => text(item)).filter(Boolean),
    sourceAccess: normalizeSourceAccess(raw.sourceAccess),
    remoteReadSummary: normalizeRemoteReadSummary(raw.remoteReadSummary),
    ...fields,
  };
}

function normalizeIcebergOverview(raw: Record<string, unknown>): IcebergTableOverview {
  rejectUnknownOverviewFields(raw, ["formatVersion", "metadataLocation", "tableLocation", "boundSnapshot", "manifestOccurrences", "manifestArtifacts", "manifestEntries", "fileIdentities", "activeDataFiles", "activeDeleteFiles", "query"], "Iceberg");
  requireExactRemoteOpenEnvelope(raw, "Iceberg", "icebergOpen");
  const sourcePath = requiredText(raw.sourcePath, "sourcePath");
  const fields = normalizeIcebergOverviewFields(raw);
  if (fields.metadataLocation !== sourcePath) {
    throw new Error("Iceberg Overview metadataLocation does not match its source path");
  }
  return {
    targetKind: "icebergTable",
    sessionId: requiredText(raw.sessionId, "sessionId"),
    sourceName: requiredText(raw.sourceName, "sourceName"),
    sourcePath,
    sourceRevision: requiredText(raw.sourceRevision, "sourceRevision"),
    fileSize: requiredNonNegativeInteger(raw.fileSize, "fileSize"),
    modifiedAt: requiredText(raw.modifiedAt, "modifiedAt"),
    warnings: array(raw.warnings).map((item) => text(item)).filter(Boolean),
    sourceAccess: normalizeSourceAccess(raw.sourceAccess),
    remoteReadSummary: normalizeRemoteReadSummary(raw.remoteReadSummary),
    ...fields,
  };
}

function rejectUnknownOverviewFields(raw: Record<string, unknown>, formatFields: readonly string[], format: string): void {
  const admitted = new Set(["targetKind", "sessionId", "sourceName", "sourcePath", "sourceRevision", "fileSize", "modifiedAt", "warnings", "sourceAccess", "remoteReadSummary", "worker", ...formatFields]);
  const unknown = Object.keys(raw).find((key) => !admitted.has(key));
  if (unknown) throw new Error(`${format} Overview contains unknown field ${unknown}`);
}

function normalizeCsvOverview(raw: Record<string, unknown>): CsvFileOverview {
  const contract = record(raw.contract);
  const contractId = requiredText(contract.contractId, "contractId");
  if (contractId !== "csv-standard-v1") throw new Error("CSV returned an unsupported contract");
  const path = text(raw.sourcePath, "Local CSV");
  return {
    targetKind: "csvFile",
    sessionId: requiredText(raw.sessionId, "sessionId"),
    sourceName: text(raw.sourceName, path.split("/").pop() ?? "CSV source"),
    sourcePath: path,
    sourceRevision: requiredText(raw.sourceRevision, "sourceRevision"),
    fileSize: number(raw.sourceBytes),
    modifiedAt: text(raw.modifiedAt),
    warnings: [],
    sourceAccess: normalizeSourceAccess(raw.sourceAccess),
    remoteReadSummary: normalizeRemoteReadSummary(raw.remoteReadSummary),
    rowCount: number(raw.rowCount),
    columnCount: number(raw.columnCount),
    bom: raw.bom === "present" ? "present" : "absent",
    recordEnding: raw.recordEnding === "CRLF" || raw.recordEnding === "LF" ? raw.recordEnding : "none",
    contract: {
      contractId,
      encoding: text(contract.encoding),
      delimiter: text(contract.delimiter),
      quote: text(contract.quote),
      escape: text(contract.escape),
      header: text(contract.header),
      comments: text(contract.comments),
      emptyField: text(contract.emptyField),
      schema: text(contract.schema),
    },
    fields: array(raw.fields).map((field) => text(field)),
  };
}

function normalizeAvroOverview(raw: Record<string, unknown>): AvroFileOverview {
  const path = text(raw.sourcePath, "Local Avro OCF");
  return {
    targetKind: "avroFile",
    sessionId: requiredText(raw.sessionId, "sessionId"),
    sourceName: text(raw.sourceName, path.split("/").pop() ?? "Avro source"),
    sourcePath: path,
    sourceRevision: requiredText(raw.sourceRevision, "sourceRevision"),
    fileSize: number(raw.sourceBytes),
    modifiedAt: text(raw.modifiedAt),
    warnings: array(raw.warnings).map((item) => text(item)).filter(Boolean),
    sourceAccess: normalizeSourceAccess(raw.sourceAccess),
    remoteReadSummary: normalizeRemoteReadSummary(raw.remoteReadSummary),
    ...normalizeAvroFileEvidenceFields(raw),
  };
}

/** The Avro half of `normalizeOrcFileEvidenceFields`, shared for the same reason. */
function normalizeAvroFileEvidenceFields(raw: Record<string, unknown>): AvroFileEvidence {
  return {
    headerBytes: number(raw.headerBytes),
    codec: text(raw.codec, "null"),
    metadataEntryCount: number(raw.metadataEntryCount),
    schemaNodeCount: number(raw.schemaNodeCount),
    blockCount: number(raw.blockCount),
    objectCount: number(raw.objectCount),
    ownedStringBytes: number(raw.ownedStringBytes),
  };
}

export function normalizeAvroFileEvidence(value: unknown): AvroFileEvidence {
  return normalizeAvroFileEvidenceFields(record(value));
}

export function normalizeAvroHeader(value: unknown): AvroHeaderEvidence {
  return { writerSchemaJson: text(record(value).writerSchemaJson) };
}

export function normalizeAvroSchemaNode(value: unknown): AvroSchemaNode {
  const raw = record(value);
  return {
    pointer: text(raw.pointer),
    kind: text(raw.kind, "unknown"),
    typeFamily: dataTypeFamily(raw.typeFamily),
    name: optionalText(raw.name),
  };
}

export function normalizeAvroBlock(value: unknown): AvroBlock {
  const raw = record(value);
  return {
    blockReference: requiredText(raw.blockReference, "blockReference"),
    ordinal: number(raw.ordinal),
    framingOffset: number(raw.framingOffset),
    payloadOffset: number(raw.payloadOffset),
    storedBytes: number(raw.storedBytes),
    objectCount: number(raw.objectCount),
    syncOffset: number(raw.syncOffset),
  };
}

export function normalizeAvroBlockDetail(value: unknown): AvroBlockDetail {
  const raw = record(value);
  return {
    block: normalizeAvroBlock(raw.block),
    storedSampleBase64: requiredText(raw.storedSampleBase64, "Avro Block sample"),
    sampledBytes: requiredNonNegativeInteger(raw.sampledBytes, "Avro Block sampledBytes"),
    sampleTruncated: raw.sampleTruncated === true,
    remoteReadSummary: normalizeRemoteReadSummary(raw.remoteReadSummary),
  };
}

function normalizeOrcOverview(raw: Record<string, unknown>): OrcFileOverview {
  const path = text(raw.sourcePath, "Local ORC");
  return {
    targetKind: "orcFile",
    sessionId: requiredText(raw.sessionId, "sessionId"),
    sourceName: text(raw.sourceName, path.split("/").pop() ?? "ORC source"),
    sourcePath: path,
    sourceRevision: requiredText(raw.sourceRevision, "sourceRevision"),
    fileSize: number(raw.sourceBytes),
    modifiedAt: text(raw.modifiedAt),
    warnings: array(raw.warnings).map((item) => text(item)).filter(Boolean),
    sourceAccess: normalizeSourceAccess(raw.sourceAccess),
    remoteReadSummary: normalizeRemoteReadSummary(raw.remoteReadSummary),
    ...normalizeOrcFileEvidenceFields(raw),
  };
}

/**
 * The decoder's own readings, without the Target identity around them.
 *
 * Shared with `normalizeOrcOverview` rather than written twice: the nested and
 * the standalone reading come off the same `OrcOverview` in the core, and two
 * copies of this mapping is how the two would come to disagree about a field
 * the backend renamed.
 */
function normalizeOrcFileEvidenceFields(raw: Record<string, unknown>): OrcFileEvidence {
  return {
    rowCount: number(raw.rows),
    compression: text(raw.compression, "UNKNOWN"),
    compressionBlockSize: number(raw.compressionBlockSize),
    typeCount: number(raw.typeCount),
    stripeCount: number(raw.stripeCount),
    streamCount: number(raw.streamCount),
    rowIndexStreams: number(raw.rowIndexStreams),
    bloomStreams: number(raw.bloomStreams),
    statisticRecords: number(raw.statisticRecords),
    rowIndexCoverageRecords: number(raw.rowIndexCoverageRecords),
    bloomCoverageRecords: number(raw.bloomCoverageRecords),
    normalizedRecords: number(raw.normalizedRecords),
    userMetadataEntries: number(raw.userMetadataEntries),
    ownedStringBytes: number(raw.ownedStringBytes),
    formatVersion: array(raw.formatVersion).map((item) => number(item)),
  };
}

export function normalizeOrcFileEvidence(value: unknown): OrcFileEvidence {
  return normalizeOrcFileEvidenceFields(record(value));
}

export function normalizeOrcSchemaNode(value: unknown): OrcSchemaNode {
  const raw = record(value);
  return {
    columnId: number(raw.columnId),
    fieldName: optionalText(raw.fieldName),
    kind: text(raw.kind, "UNKNOWN"),
    typeFamily: dataTypeFamily(raw.typeFamily),
    children: array(raw.children).map((item) => number(item)),
    maximumLength: optionalNumber(raw.maximumLength),
    precision: optionalNumber(raw.precision),
    scale: optionalNumber(raw.scale),
  };
}

export function normalizeOrcStripe(value: unknown): OrcStripe {
  const raw = record(value);
  return {
    stripeReference: requiredText(raw.stripeReference, "stripeReference"),
    ordinal: number(raw.ordinal),
    offset: number(raw.offset),
    indexBytes: number(raw.indexBytes),
    dataBytes: number(raw.dataBytes),
    footerBytes: number(raw.footerBytes),
    rows: number(raw.rows),
    columnCount: number(raw.columnCount),
    streamCount: number(raw.streamCount),
  };
}

export function normalizeOrcColumn(value: unknown): OrcColumn {
  const raw = record(value);
  return {
    columnReference: requiredText(raw.columnReference, "columnReference"),
    stripeOrdinal: number(raw.stripeOrdinal),
    columnId: number(raw.columnId),
    encoding: text(raw.encoding, "UNKNOWN"),
    dictionarySize: optionalNumber(raw.dictionarySize),
    bloomEncoding: optionalNumber(raw.bloomEncoding),
  };
}

export function normalizeOrcStream(value: unknown): OrcStream {
  const raw = record(value);
  return {
    streamReference: requiredText(raw.streamReference, "streamReference"),
    stripeOrdinal: number(raw.stripeOrdinal),
    streamOrdinal: number(raw.streamOrdinal),
    columnId: number(raw.columnId),
    kind: text(raw.kind, "UNKNOWN"),
    offset: number(raw.offset),
    length: number(raw.length),
    section: raw.section === "index" ? "index" : "data",
    retainedEntryCount: optionalNumber(raw.retainedEntryCount),
  };
}

export function normalizeOrcStreamDetail(value: unknown): OrcStreamDetail {
  const raw = record(value);
  const stream = normalizeOrcStream(raw.stream);
  const storedSampleBase64 = text(raw.storedSampleBase64);
  const sampledBytes = number(raw.sampledBytes);
  if (
    !isNonNegativeInteger(sampledBytes)
    || sampledBytes > stream.length
    || decodedBase64Length(storedSampleBase64) !== sampledBytes
  ) {
    throw new Error("ORC Stream detail returned an invalid stored sample");
  }
  const storageEntries = normalizeBoundedPage(
    raw.storageEntries,
    (item) => normalizeOrcStorageEntry(item, stream),
  );
  validateOrcPageWindow(storageEntries, "storageEntries");
  return {
    stream,
    storedSampleBase64,
    sampledBytes,
    sampleTruncated: raw.sampleTruncated === true,
    storageEntries,
    rowIndexEntries: normalizeBoundedPage(raw.rowIndexEntries, (item) => {
      const entry = record(item);
      return {
        ordinal: number(entry.ordinal),
        positions: array(entry.positions).map((position) => number(position)),
        valueCount: optionalNumber(entry.valueCount),
        hasNull: typeof entry.hasNull === "boolean" ? entry.hasNull : undefined,
        bytesOnDisk: optionalNumber(entry.bytesOnDisk),
      };
    }),
    bloomEntries: normalizeBoundedPage(raw.bloomEntries, (item) => {
      const entry = record(item);
      return {
        ordinal: number(entry.ordinal),
        hashFunctions: optionalNumber(entry.hashFunctions),
        bitsetWords: number(entry.bitsetWords),
        utf8BitsetBytes: number(entry.utf8BitsetBytes),
      };
    }),
    warnings: array(raw.warnings).map((warning) => text(warning)).filter(Boolean),
    remoteReadSummary: normalizeRemoteReadSummary(raw.remoteReadSummary),
  };
}

function normalizeOrcStorageEntry(
  value: unknown,
  stream: OrcStream,
): OrcStreamDetail["storageEntries"]["items"][number] {
  const raw = record(value);
  const kind = raw.kind;
  if (
    kind !== "uncompressedExtent"
    && kind !== "originalChunk"
    && kind !== "compressedChunk"
  ) throw new Error("ORC Stream detail returned an unsupported storage entry kind");
  const entry: OrcStreamDetail["storageEntries"]["items"][number] = {
    ordinal: requiredOrcNonNegativeInteger(raw.ordinal, "ordinal"),
    kind,
    streamRelativeOffset: requiredOrcNonNegativeInteger(
      raw.streamRelativeOffset,
      "streamRelativeOffset",
    ),
    fileOffset: requiredOrcNonNegativeInteger(raw.fileOffset, "fileOffset"),
    headerBytes: requiredOrcNonNegativeInteger(raw.headerBytes, "headerBytes"),
    payloadBytes: requiredOrcNonNegativeInteger(raw.payloadBytes, "payloadBytes"),
    storedBytes: requiredOrcNonNegativeInteger(raw.storedBytes, "storedBytes"),
    decodedBytes: raw.decodedBytes === null || raw.decodedBytes === undefined
      ? undefined
      : requiredOrcNonNegativeInteger(raw.decodedBytes, "decodedBytes"),
  };
  const expectedStored = entry.headerBytes + entry.payloadBytes;
  const expectedFileOffset = stream.offset + entry.streamRelativeOffset;
  const streamEnd = entry.streamRelativeOffset + entry.storedBytes;
  if (
    !Number.isSafeInteger(expectedStored)
    || entry.storedBytes !== expectedStored
    || !Number.isSafeInteger(expectedFileOffset)
    || entry.fileOffset !== expectedFileOffset
    || !Number.isSafeInteger(streamEnd)
    || streamEnd > stream.length
    || (kind === "uncompressedExtent" && (
      entry.ordinal !== 0
      || entry.streamRelativeOffset !== 0
      || entry.headerBytes !== 0
      || entry.storedBytes !== stream.length
    ))
    || (kind !== "uncompressedExtent" && entry.headerBytes !== 3)
    || (kind === "compressedChunk" && entry.decodedBytes !== undefined)
    || (kind !== "compressedChunk" && entry.decodedBytes !== entry.payloadBytes)
  ) {
    throw new Error("ORC Stream detail returned inconsistent storage framing");
  }
  return entry;
}

function validateOrcPageWindow<T>(page: BoundedPage<T>, label: string) {
  if (
    !isNonNegativeInteger(page.offset)
    || !isNonNegativeInteger(page.limit)
    || !isNonNegativeInteger(page.total)
    || page.offset > page.total
    || page.items.length > page.limit
    || page.offset + page.items.length > page.total
  ) throw new Error(`ORC Stream detail returned an invalid ${label} page`);
}

function requiredOrcNonNegativeInteger(value: unknown, label: string): number {
  if (!isNonNegativeInteger(value)) {
    throw new Error(`ORC Stream detail returned an invalid ${label}`);
  }
  return value;
}

function decodedBase64Length(value: string): number {
  try {
    return atob(value).length;
  } catch {
    throw new Error("ORC Stream detail returned invalid base64");
  }
}

export function normalizeBoundedPage<T>(
  value: unknown,
  normalizeItem: (item: unknown) => T,
): BoundedPage<T> {
  const raw = record(value);
  return {
    offset: number(raw.offset),
    limit: number(raw.limit),
    total: number(raw.total),
    items: array(raw.items).map(normalizeItem),
  };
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
    primaryKeys: stringList(raw.primaryKeys),
    partitionKeys: stringList(raw.partitionKeys),
    fields: array(raw.fields).map((item) => {
      const field = record(item);
      return {
        id: number(field.id),
        name: text(field.name),
        dataType: text(field.dataType, "Unknown"),
        typeFamily: dataTypeFamily(field.typeFamily),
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

export function normalizeEntryAvailability(value: unknown): PaimonEntryAvailability {
  const raw = record(value);
  if (raw.status === "decoded") return { status: "decoded" };
  if (raw.status === "unavailable") {
    return { status: "unavailable", reason: requiredText(raw.reason, "reason") };
  }
  throw new Error("Paimon manifest returned an unsupported entry availability");
}

export function normalizeManifest(value: unknown): PaimonManifest {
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

export function normalizeManifestEntry(value: unknown): PaimonManifestEntry {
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

export function requiredText(value: unknown, field: string): string {
  if (typeof value !== "string" || value.length === 0) {
    throw new Error(`Workspace response is missing ${field}`);
  }
  return value;
}

function requiredCanonicalDecimalString(value: unknown, field: string): string {
  if (typeof value !== "string" || !/^(0|[1-9][0-9]*)$/.test(value)) {
    throw new Error(`Workspace response has invalid ${field}`);
  }
  return value;
}

const DATA_TYPE_FAMILIES: readonly DataTypeFamily[] = [
  "number",
  "text",
  "temporal",
  "boolean",
  "nested",
  "binary",
  "other",
];

/**
 * The Data Type family the Format Adapter reported beside a type label.
 *
 * A payload that states none, or states something outside the registry's
 * seven identities, decodes as `other`: the namespace's own fallback mark, which
 * says "not placed" rather than guessing from the label. The label itself is
 * decoded separately and never consulted here.
 */
function dataTypeFamily(value: unknown): DataTypeFamily {
  return typeof value === "string" && (DATA_TYPE_FAMILIES as readonly string[]).includes(value)
    ? (value as DataTypeFamily)
    : "other";
}

function optionalText(value: unknown): string | undefined {
  return typeof value === "string" && value.length > 0 ? value : undefined;
}

export function normalizeWorkspaceRoot(value: unknown): WorkspaceRoot {
  const raw = record(value);
  if (raw.kind !== "localDirectory" && raw.kind !== "objectStore") {
    throw new Error("Workspace root returned an unsupported kind");
  }
  const root: WorkspaceRoot = {
    kind: raw.kind,
    rootId: requiredText(raw.rootId, "rootId"),
    displayName: requiredText(raw.displayName, "displayName"),
    displayPath: requiredText(raw.displayPath, "displayPath"),
  };
  if (raw.kind === "objectStore") {
    const remote = record(raw.remote);
    const transport = remote.transport;
    if (transport !== "httpsSystemTrust" && transport !== "httpCleartext") {
      throw new Error("Workspace root returned an unsupported transport policy");
    }
    root.remote = {
      mountId: requiredText(remote.mountId, "mountId"),
      connectionId: requiredText(remote.connectionId, "connectionId"),
      connectionName: requiredText(remote.connectionName, "connectionName"),
      connectionRevision: requiredText(remote.connectionRevision, "connectionRevision"),
      transport,
    };
  } else if (raw.remote !== undefined) {
    throw new Error("A local Workspace root carries no Connection facts");
  }
  return root;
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
  if (
    value !== "parquet"
    && value !== "orc"
    && value !== "avro"
    && value !== "csv"
    && value !== "paimon"
    && value !== "iceberg"
    && value !== "delta"
    && value !== "hudi"
  ) {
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

export function normalizeWorkspaceEntryPage(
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

export function normalizeWorkspaceEntryRecognitionBatch(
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

export function normalizeWorkspaceActivation(value: unknown): WorkspaceActivation {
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
  "selecting",
  "queued",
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
    && operation !== "fileOpen"
    && operation !== "paimonOpen"
    && operation !== "icebergOpen"
    && operation !== "deltaOpen"
    && operation !== "hudiOpen"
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

const PAIMON_RESOURCE_VECTOR_FIELDS = [
  "currentRevisionRetainedBytes",
  "dataFileIdentityReferences",
  "partitionIdentities",
  "bucketCoordinates",
  "indexEntryOccurrences",
  "deletionVectorDeclarations",
  "artifactReferences",
  "historyRetainedBytes",
  "historyRawRootBytes",
  "historyBranches",
  "historySnapshots",
  "historySchemas",
  "historyTags",
  "historyGapIntervals",
  "historySelectorReferences",
  "remoteClosureRetainedBytes",
  "positiveObjectRevisions",
  "negativeObservations",
  "closureMembers",
  "physicalStructureRetainedBytes",
  "orcNormalizedRecords",
  "avroBlocks",
] as const satisfies readonly (keyof PaimonResourceVector)[];

function normalizePaimonResourceVector(
  value: unknown,
  field: string,
): PaimonResourceVector {
  const raw = record(value);
  const receivedFields = Object.keys(raw);
  const expectedFields = new Set<string>(PAIMON_RESOURCE_VECTOR_FIELDS);
  if (
    receivedFields.length !== PAIMON_RESOURCE_VECTOR_FIELDS.length
    || receivedFields.some((candidate) => !expectedFields.has(candidate))
  ) {
    throw new Error(`Open attempt returned an invalid ${field} axis set`);
  }
  const axis = (name: keyof PaimonResourceVector) => requiredNonNegativeInteger(
    raw[name],
    `${field}.${name}`,
  );
  return {
    currentRevisionRetainedBytes: axis("currentRevisionRetainedBytes"),
    dataFileIdentityReferences: axis("dataFileIdentityReferences"),
    partitionIdentities: axis("partitionIdentities"),
    bucketCoordinates: axis("bucketCoordinates"),
    indexEntryOccurrences: axis("indexEntryOccurrences"),
    deletionVectorDeclarations: axis("deletionVectorDeclarations"),
    artifactReferences: axis("artifactReferences"),
    historyRetainedBytes: axis("historyRetainedBytes"),
    historyRawRootBytes: axis("historyRawRootBytes"),
    historyBranches: axis("historyBranches"),
    historySnapshots: axis("historySnapshots"),
    historySchemas: axis("historySchemas"),
    historyTags: axis("historyTags"),
    historyGapIntervals: axis("historyGapIntervals"),
    historySelectorReferences: axis("historySelectorReferences"),
    remoteClosureRetainedBytes: axis("remoteClosureRetainedBytes"),
    positiveObjectRevisions: axis("positiveObjectRevisions"),
    negativeObservations: axis("negativeObservations"),
    closureMembers: axis("closureMembers"),
    physicalStructureRetainedBytes: axis("physicalStructureRetainedBytes"),
    orcNormalizedRecords: axis("orcNormalizedRecords"),
    avroBlocks: axis("avroBlocks"),
  };
}

export function normalizeOpenAttempt(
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
  const status = raw.status as OpenAttemptSnapshot["status"];
  const queuePosition = optionalNonNegativeInteger(raw.queuePosition, "queuePosition");
  if (queuePosition === 0 || (queuePosition !== undefined && status !== "queued")) throw new Error("Invalid queue position");
  if (raw.waitReason !== undefined && raw.waitReason !== "readers" && raw.waitReason !== "query") throw new Error("Invalid Open wait reason");
  const common = {
    openRequestId, status, queuePosition,
    ...(raw.plugin === undefined ? {} : {
      plugin: {
        pluginId: requiredText(record(raw.plugin).pluginId, "pluginId"),
        workerGroupId: requiredText(record(raw.plugin).workerGroupId, "workerGroupId"),
      },
    }),
    waitingMillis: optionalNonNegativeInteger(raw.waitingMillis, "waitingMillis"),
    waitReason: raw.waitReason as "readers" | "query" | undefined,
    deadlineMillis: optionalNonNegativeInteger(raw.deadlineMillis, "deadlineMillis"),
    sourceName: optionalText(raw.sourceName), failure: optionalText(raw.failure),
  };
  if (status === "queued" || status === "selecting") {
    if (raw.progress != null || raw.remoteReadProgress !== undefined) throw new Error("Waiting Open cannot report capture readings");
    return { ...common, progress: null };
  }
  if (raw.progress === null) return { ...common, progress: null };
  const progress = record(raw.progress);
  if (
    typeof progress.phase !== "string"
    || !OPEN_ATTEMPT_PHASES.includes(progress.phase as OpenAttemptPhase)
  ) {
    throw new Error("Open attempt returned an invalid phase");
  }
  return {
    ...common,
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
      paimonRetained: normalizePaimonResourceVector(
        progress.paimonRetained,
        "paimonRetained",
      ),
      paimonReserved: normalizePaimonResourceVector(
        progress.paimonReserved,
        "paimonReserved",
      ),
      paimonPhysicalWorkingBytes: requiredNonNegativeInteger(
        progress.paimonPhysicalWorkingBytes,
        "paimonPhysicalWorkingBytes",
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

/**
 * The paged-window envelope every structural listing shares.
 *
 * Written out per command, the check and the four field reads were copied five
 * times, and a copy that reads `raw.offset` with the wrong fallback, or drops
 * the availability check, looks exactly like the others. `label` names the
 * window in the failure, so one shared decoder still says which command failed.
 *
 * Availability is refused rather than defaulted: a window that did not come
 * back `available` describes structure the source did not retain, and turning
 * that into an empty page would report "no row groups" for "could not read".
 */
export function decodePageEnvelope<T>(
  raw: Record<string, unknown>,
  label: string,
  requested: { offset: number; limit: number },
  normalizeItem: (value: unknown, index: number) => T,
): Page<T> {
  if (raw.status !== "available") {
    throw new Error(`${label} did not return available retained structure`);
  }
  return {
    status: "available",
    offset: number(raw.offset, requested.offset),
    limit: number(raw.limit, requested.limit),
    total: number(raw.total),
    items: array(raw.items).map(normalizeItem),
  };
}

export function normalizeRowGroup(value: unknown): RowGroup {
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

export function availability(offset: unknown, length: unknown) {
  return number(offset, -1) >= 0 || number(length) > 0 ? "NotLoaded" : "NotPresent";
}

function normalizeAvailability(value: unknown, offset: unknown, length: unknown) {
  if (value === "Loaded" || value === "NotLoaded" || value === "NotPresent") {
    return value;
  }
  return availability(offset, length);
}

export function normalizeColumnChunk(value: unknown, rowGroup: number): ColumnChunk {
  const raw = record(value);
  const stats = record(raw.statistics);
  return {
    rowGroup,
    ordinal: number(raw.index ?? raw.ordinal),
    path: text(raw.path, `column_${number(raw.index ?? raw.ordinal)}`),
    physicalType: text(raw.physicalType, "UNKNOWN"),
    physicalTypeFamily: dataTypeFamily(raw.physicalTypeFamily),
    logicalType: text(raw.logicalType, "—"),
    logicalTypeFamily: dataTypeFamily(raw.logicalTypeFamily),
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

const PARQUET_PREVIEW_SEMANTICS = [
  "logicalRows",
  "physicalFileRows",
  "columnValues",
  "pageRows",
] as const satisfies readonly InspectionPreviewSemantics[];

/** The window a Parquet reader assumes when a request names none. */
export const DEFAULT_PARQUET_PAGE_LIMIT = 100;
export const MAX_PARQUET_PAGE_LIMIT = 500;
const MAX_PARQUET_WARNINGS = 16;
const MAX_PARQUET_PAGE_DETAIL_LAYOUT_SECTIONS = 3;
const MAX_PARQUET_PAGE_DETAIL_DECODED_ENTRIES = 100;
const MAX_PARQUET_PAGE_DETAIL_DECODED_TOTAL = 100_000;
const MAX_PARQUET_PAGE_DETAIL_DISPLAY_CHARS = 512;
const MAX_PARQUET_PAGE_DETAIL_PREFIX_BYTES = 64;
const MAX_PARQUET_PAGE_DETAIL_PAYLOAD_BYTES = 8 * 1024 * 1024;

export function requiredNonNegativeInteger(value: unknown, field: string): number {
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

export function effectiveRequestLimit(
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

export function normalizeParquetPagePage(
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

export function normalizeParquetPageDetail(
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
    physicalTypeFamily: dataTypeFamily(raw.physicalTypeFamily),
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

/** Validate only shared row values, column metadata and the requested window. */
function normalizePreviewRowsWindow(
  raw: Record<string, unknown>,
  total: number,
  expectedOffset: number,
  requestedLimit: number,
  label: string,
) {
  const rawColumns = requiredArray(raw.columns, `${label} columns`);
  if (rawColumns.length > MAX_INSPECTION_PREVIEW_COLUMNS) {
    throw new Error(`${label} exceeds its column limit`);
  }
  const columns = rawColumns.map((candidate) => {
    const column = record(candidate);
    return {
      name: requiredText(column.name, `${label} column name`),
      type: requiredText(column.type ?? column.dataType, `${label} column type`),
      typeFamily: dataTypeFamily(column.typeFamily),
    };
  });
  const offset = requiredNonNegativeInteger(raw.offset, `${label} offset`);
  const limit = requiredNonNegativeInteger(raw.limit, `${label} limit`);
  const expectedLimit = effectiveRequestLimit(
    requestedLimit,
    DEFAULT_INSPECTION_PREVIEW_LIMIT,
    MAX_INSPECTION_PREVIEW_LIMIT,
    `requested ${label} limit`,
  );
  const rawRows = requiredArray(raw.rows, `${label} rows`);
  if (
    offset !== Math.min(
      requiredNonNegativeInteger(expectedOffset, `requested ${label} offset`),
      total,
    )
    || limit !== expectedLimit
    || rawRows.length > limit
    || offset + rawRows.length > total
  ) {
    throw new Error(`${label} does not match its pagination bounds`);
  }
  const rows = rawRows.map((candidate) => {
    const row = requiredArray(candidate, `${label} row`);
    if (row.length !== columns.length) {
      throw new Error(`${label} row width does not match its columns`);
    }
    return row.map((cell) => {
      if (
        (typeof cell === "string" && [...cell].length <= MAX_INSPECTION_PREVIEW_CELL_CHARS)
        || (typeof cell === "number" && Number.isFinite(cell))
        || typeof cell === "boolean"
        || cell === null
      ) return cell;
      throw new Error(`${label} returned an invalid cell`);
    });
  });
  return { offset, limit, total, columns, rows };
}

export function normalizeParquetPreview(
  value: unknown,
  expectedOffset: number,
  requestedLimit: number,
  expectedScope: ParquetPreviewScope,
  throughFileReference = false,
): InspectionDataPreview {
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
  const window = normalizePreviewRowsWindow(
    raw,
    requiredNonNegativeInteger(raw.total, "preview total"),
    expectedOffset,
    requestedLimit,
    "Native Parquet preview",
  );
  const { offset, rows } = window;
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
  const capturedColumns = requiredNonNegativeInteger(
    raw.capturedLeafColumns,
    "preview capturedLeafColumns",
  );
  const totalColumns = requiredNonNegativeInteger(
    raw.totalLeafColumns,
    "preview totalLeafColumns",
  );
  if (
    capturedColumns > totalColumns
    || capturedColumns > MAX_INSPECTION_PREVIEW_COLUMNS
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
    ...window,
    positions: {
      kind: "parquet",
      rowGroupOrdinals,
      pageOrdinals,
      pageRowOffsets,
      rowRangeSource,
    },
    capturedColumns,
    totalColumns,
    byteLimited: raw.byteLimited === true,
    warnings,
    remoteReadSummary: normalizeRemoteReadSummary(raw.remoteReadSummary),
  };
}

/** Normalize one format-native whole-file Preview into the shared Tool shape. */
export function normalizeFormatPreview(
  value: unknown,
  expectedOffset: number,
  requestedLimit: number,
): InspectionDataPreview {
  const raw = record(value);
  const window = normalizePreviewRowsWindow(
    raw,
    requiredNonNegativeInteger(raw.totalRows, "format preview totalRows"),
    expectedOffset,
    requestedLimit,
    "Native format preview",
  );
  const rawWarnings = requiredArray(raw.warnings, "format preview warnings");
  if (rawWarnings.length > MAX_PARQUET_WARNINGS) {
    throw new Error("Native format preview exceeds its warning limit");
  }
  return {
    kind: "rows",
    evidenceOrigin: "native",
    semantics: "logicalRows",
    ...window,
    positions: { kind: "none" },
    capturedColumns: window.columns.length,
    totalColumns: window.columns.length,
    byteLimited: false,
    warnings: rawWarnings.map((warning) => requiredText(warning, "format preview warning")),
    remoteReadSummary: normalizeRemoteReadSummary(raw.remoteReadSummary),
  };
}

/** Paimon logical Preview has no physical Row Group or Page ownership. */
export function normalizePaimonRowsPreview(
  value: unknown, expectedOffset: number, requestedLimit: number,
): InspectionDataPreview {
  const raw = record(value);
  if (raw.evidenceOrigin !== "native") throw new Error("Invalid Paimon Preview origin");
  const total = requiredNonNegativeInteger(raw.total, "Paimon Preview total");
  const totalIsExact = requiredBoolean(raw.totalIsExact, "Paimon Preview totalIsExact");
  const totalColumns = requiredNonNegativeInteger(raw.totalColumns, "Paimon Preview totalColumns");
  const byteLimited = requiredBoolean(raw.byteLimited, "Paimon Preview byteLimited");
  const window = normalizePreviewRowsWindow(
    raw, total, expectedOffset, requestedLimit, "Native Paimon preview",
  );
  if (window.columns.length !== Math.min(totalColumns, MAX_INSPECTION_PREVIEW_COLUMNS)
    || (!totalIsExact && total !== window.offset + window.rows.length + 1)
    || (byteLimited && totalIsExact)
  ) throw new Error("Invalid Paimon Preview bounds");
  return {
    kind: "rows",
    evidenceOrigin: "native",
    semantics: "paimonLogicalRows",
    ...window,
    positions: { kind: "none" },
    totalIsExact,
    capturedColumns: window.columns.length,
    totalColumns,
    byteLimited,
    warnings: [],
    remoteReadSummary: normalizeRemoteReadSummary(raw.remoteReadSummary),
  };
}

function parquetPreviewSemanticsForScope(
  scope: ParquetPreviewScope,
  throughFileReference: boolean,
): Exclude<InspectionPreviewSemantics, "paimonLogicalRows"> {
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
  if (raw.targetKind === "icebergTable") {
    const metadataSha256 = requiredText(raw.metadataSha256, "Iceberg Run metadata digest");
    if (!/^[0-9a-f]{64}$/.test(metadataSha256)) {
      throw new Error("Iceberg Run metadata digest is not a SHA-256 value");
    }
    if (raw.reference !== "main") {
      throw new Error("Iceberg Run reference is not the exact main binding");
    }
    return {
      targetKind: "icebergTable",
      sourceName,
      sourceRevision,
      metadataSha256,
      reference: "main",
      snapshotId: requiredCanonicalDecimalString(raw.snapshotId, "Iceberg Run snapshot ID"),
      sequenceNumber: requiredCanonicalDecimalString(
        raw.sequenceNumber,
        "Iceberg Run sequence number",
      ),
      schemaId: requiredNonNegativeInteger(raw.schemaId, "Iceberg Run schema ID"),
      sourceAccess: normalizeSourceAccess(raw.sourceAccess),
    };
  }
  if (raw.targetKind === "deltaTable") {
    const logFingerprint = requiredText(raw.logFingerprint, "Delta Run log fingerprint");
    if (!/^sha256:[0-9a-f]{64}$/.test(logFingerprint)) throw new Error("Delta Run log fingerprint is invalid");
    return { targetKind: "deltaTable", sourceName, sourceRevision, version: requiredCanonicalDecimalString(raw.version, "Delta Run Version"), logFingerprint, tableId: requiredText(raw.tableId, "Delta Run table ID"), sourceAccess: normalizeSourceAccess(raw.sourceAccess) };
  }
  if(raw.targetKind==="hudiTable"){const closure=requiredText(raw.closureSha256,"Hudi closure");if(!/^[0-9a-f]{64}$/.test(closure))throw Error("Hudi Run closure invalid");return{targetKind:"hudiTable",sourceName,sourceRevision,requestedTime:requiredText(raw.requestedTime,"requestedTime"),completionTime:raw.completionTime===null?null:requiredText(raw.completionTime,"completionTime"),action:requiredText(raw.action,"action"),tableType:requiredText(raw.tableType,"tableType"),tableVersion:requiredText(raw.tableVersion,"tableVersion"),timelineLayoutVersion:requiredText(raw.timelineLayoutVersion,"layout"),closureSha256:closure,providerRevision:requiredText(raw.providerRevision,"providerRevision"),sourceAccess:normalizeSourceAccess(raw.sourceAccess)}}
  if (raw.targetKind === "orcFile") {
    return {
      targetKind: "orcFile",
      sourceName,
      sourceRevision,
      sourceAccess: normalizeSourceAccess(raw.sourceAccess),
    };
  }
  if (raw.targetKind === "avroFile") {
    return {
      targetKind: "avroFile",
      sourceName,
      sourceRevision,
      sourceAccess: normalizeSourceAccess(raw.sourceAccess),
    };
  }
  if (raw.targetKind === "csvFile") {
    return {
      targetKind: "csvFile",
      sourceName,
      sourceRevision,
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
    typeFamily: dataTypeFamily(raw.typeFamily),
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

export function validateParquetPreviewScope(scope: ParquetPreviewScope): void {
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


function firstActualString(...values: unknown[]): string | undefined {
  return values.find((value): value is string => typeof value === "string");
}

function normalizeQueryScanAccountAvailability(
  value: unknown,
): QueryScanAccountAvailability {
  const raw = record(value);
  if (raw.status === "noPaimonScan") {
    requireExactQueryScanFields(raw, ["status"]);
    return { status: "noPaimonScan" };
  }
  if (raw.status === "notImplemented") {
    requireExactQueryScanFields(raw, [
      "status",
      "reason",
      "dependencyRevision",
    ]);
    if (raw.reason !== "samePassObserverUnavailable") {
      throw new Error("Query returned an invalid Query Scan Account capability reason");
    }
    const dependencyRevision = requiredText(
      raw.dependencyRevision,
      "Query Scan Account dependencyRevision",
    );
    if (!/^[0-9a-f]{40}$/.test(dependencyRevision)) {
      throw new Error("Query returned an invalid Query Scan Account dependency revision");
    }
    return {
      status: "notImplemented",
      reason: raw.reason,
      dependencyRevision,
    };
  }
  if (raw.status === "available") {
    requireExactQueryScanFields(raw, [
      "status",
      "accountSchemaVersion",
      "policyVersion",
      "paimonRunEvidenceLeaseReference",
      "claimDeadlineMillis",
    ]);
    if (raw.claimDeadlineMillis !== 30_000) {
      throw new Error("Query returned an invalid Query Scan Account claim deadline");
    }
    if (
      !Number.isSafeInteger(raw.accountSchemaVersion)
      || (raw.accountSchemaVersion as number) <= 0
      || (raw.accountSchemaVersion as number) > 0xffff_ffff
    ) {
      throw new Error("Query returned an invalid Query Scan Account schema version");
    }
    return {
      status: "available",
      accountSchemaVersion: raw.accountSchemaVersion as number,
      policyVersion: requiredText(
        raw.policyVersion,
        "Query Scan Account policyVersion",
      ),
      paimonRunEvidenceLeaseReference: normalizePaimonRunEvidenceLeaseReference(
        raw.paimonRunEvidenceLeaseReference,
      ),
      claimDeadlineMillis: 30_000,
    };
  }
  if (raw.status === "notRetained") {
    requireExactQueryScanFields(raw, [
      "status",
      "policyVersion",
      "phase",
      "axis",
      "attempted",
      "limit",
      "unit",
    ]);
    const policyVersion = requiredText(
      raw.policyVersion,
      "Query Scan Account policyVersion",
    );
    const attempted = requiredQueryScanCapacityInteger(
      raw.attempted,
      "attempted",
    );
    const limit = requiredQueryScanCapacityInteger(raw.limit, "limit");
    if (attempted <= limit) {
      throw new Error("Query Scan Account capacity attempt must exceed its limit");
    }
    const common = { status: "notRetained" as const, policyVersion, attempted, limit };
    if (raw.phase === "queryScanAccount") {
      if (raw.axis === "requiredCoreBytes" || raw.axis === "accountBytes") {
        if (raw.unit !== "bytes") throw invalidQueryScanCapacityCombination();
        return { ...common, phase: raw.phase, axis: raw.axis, unit: raw.unit };
      }
      if (raw.axis === "scanInstances" || raw.axis === "optionalDecisionItems") {
        if (raw.unit !== "items") throw invalidQueryScanCapacityCombination();
        return { ...common, phase: raw.phase, axis: raw.axis, unit: raw.unit };
      }
      throw invalidQueryScanCapacityCombination();
    }
    if (raw.phase === "processAdmission") {
      if (raw.axis === "processAccountBytes") {
        if (raw.unit !== "bytes") throw invalidQueryScanCapacityCombination();
        return { ...common, phase: raw.phase, axis: raw.axis, unit: raw.unit };
      }
      if (raw.axis === "processAccounts") {
        if (raw.unit !== "items") throw invalidQueryScanCapacityCombination();
        return { ...common, phase: raw.phase, axis: raw.axis, unit: raw.unit };
      }
    }
    throw invalidQueryScanCapacityCombination();
  }
  throw new Error("Query returned an invalid Query Scan Account availability");
}

function requiredQueryScanCapacityInteger(value: unknown, field: string): number {
  if (!Number.isSafeInteger(value) || (value as number) < 0) {
    throw new Error(`Query returned an invalid Query Scan Account ${field}`);
  }
  return value as number;
}

function invalidQueryScanCapacityCombination(): Error {
  return new Error("Query returned an invalid Query Scan Account capacity combination");
}

function normalizePaimonRunEvidenceLeaseReference(value: unknown): string {
  const reference = requiredText(value, "Query Scan Account lease reference");
  if (
    !/^paimon-run-evidence-lease-[A-Za-z0-9][A-Za-z0-9._-]*-[0-9a-f]+$/.test(
      reference,
    )
  ) {
    throw new Error("Query returned a malformed Paimon Run Evidence Lease Reference");
  }
  return reference;
}

function requireExactQueryScanFields(
  raw: Record<string, unknown>,
  expected: readonly string[],
): void {
  const expectedFields = new Set(expected);
  if (
    Object.keys(raw).length !== expectedFields.size
    || Object.keys(raw).some((field) => !expectedFields.has(field))
  ) {
    throw new Error("Query returned an impossible Query Scan Account field combination");
  }
}

export function normalizeQuery(value: unknown, sql: string): QueryResult {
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
    queryScanAccountAvailability: normalizeQueryScanAccountAvailability(
      raw.queryScanAccountAvailability,
    ),
    remoteReadSummary: normalizeRemoteReadSummary(raw.remoteReadSummary),
  };
}

export function normalizeBucketDiscoveryResponse(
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

export function validateBucketDiscoveryRequest(request: BucketDiscoveryRequest): void {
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

export function normalizeAwsBucketRegionResolutionResponse(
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

export function validateAwsBucketRegionResolutionRequest(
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

export function normalizeMountedRootCheckResponse(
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
  if ((raw.kind === "vaultStatic" || raw.kind === "anonymous")
    && Object.keys(raw).length === 1) return { kind: raw.kind };
  throw new Error("Native Credential Source is invalid");
}

export function normalizeCredentialVault(value: unknown): CredentialVaultProjection {
  const raw = record(value);
  if (Object.keys(raw).length !== 3 || !("state" in raw) || !("mode" in raw)
    || typeof raw.cleanupRequired !== "boolean") {
    throw new Error("Native credential vault projection is invalid");
  }
  switch (raw.state) {
    case "uninitialized":
      if (raw.mode === null) return { state: raw.state, mode: null, cleanupRequired: raw.cleanupRequired };
      break;
    case "locked":
      if (raw.mode === "masterPassword") return { state: raw.state, mode: raw.mode, cleanupRequired: raw.cleanupRequired };
      break;
    case "unlocked":
      if (raw.mode === "masterPassword" || raw.mode === "defaultKey") {
        return { state: raw.state, mode: raw.mode, cleanupRequired: raw.cleanupRequired };
      }
      break;
    case "unavailable":
      if (raw.mode === null || raw.mode === "masterPassword" || raw.mode === "defaultKey") {
        return { state: raw.state, mode: raw.mode, cleanupRequired: raw.cleanupRequired };
      }
  }
  throw new Error("Native credential vault projection is invalid");
}

export function normalizeCredentialVaultOutcome(value: unknown): CredentialVaultOutcome {
  const raw = record(value);
  if (Object.keys(raw).length !== 2 || typeof raw.canceled !== "boolean") {
    throw new Error("Native credential vault outcome is invalid");
  }
  return { canceled: raw.canceled, vault: normalizeCredentialVault(raw.vault) };
}

function normalizeRegionBinding(value: unknown): MountedRootRegionBinding {
  const raw = record(value);
  if (raw.kind === "connectionDefault") return { kind: "connectionDefault" };
  if (raw.kind === "fixed") {
    return { kind: "fixed", region: requiredText(raw.region, "region") };
  }
  throw new Error("Native Mounted Root region binding is invalid");
}

export function normalizeConnectionAvailability(value: unknown): ConnectionAvailability {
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

export function requiredUnsignedInteger(value: unknown, label: string): number {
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

export function normalizeConnectionRegistryRuntime(value: unknown): ConnectionRegistryRuntime {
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

export function normalizePortableSettingsExportResult(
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

export function normalizeRegistryReplacementResult(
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

export function normalizeConnectionMutationOutcome(value: unknown): ConnectionMutationOutcome {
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
