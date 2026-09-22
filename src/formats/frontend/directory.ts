import {
  FORMAT_PLUGIN_CAPABILITY_DIRECTORY_SCHEMA_VERSION,
  FORMAT_PLUGIN_CAPABILITY_ROOT_STATUSES,
  FORMAT_PLUGIN_FUNCTION_CATALOG_SHA256,
  FORMAT_PLUGIN_OPERATION_CLASSES,
  FORMAT_PLUGIN_OPERATION_CONTRACT_VERSION,
  FORMAT_PLUGIN_STARTUP_DIAGNOSTIC_CODES,
  FORMAT_PLUGIN_STARTUP_IDENTITIES_BY_PLATFORM,
  FORMAT_PLUGIN_WORKER_AVAILABILITY_STATUSES,
  FORMAT_PLUGIN_WORKER_LAUNCH_POLICIES,
  FORMAT_PLUGIN_WORKER_RECOVERY_STATES,
} from "../../../src-tauri/resources/format-plugins/formatPluginStartup.generated";
import {
  FORMAT_FUNCTION_CATALOG,
  FORMAT_FUNCTION_REQUIRES,
  isKnownFormatFunctionId,
  isManagedFormatId,
  type FormatFunctionId,
  type ManagedFormatId,
} from "./catalog";

/** Exact camelCase wire spellings generated from Rust's closed enum schemas. */
export {
  FORMAT_PLUGIN_STARTUP_DIAGNOSTIC_CODES,
  FORMAT_PLUGIN_WORKER_AVAILABILITY_STATUSES,
} from "../../../src-tauri/resources/format-plugins/formatPluginStartup.generated";

export type StartupAdmissionDiagnosticCode =
  (typeof FORMAT_PLUGIN_STARTUP_DIAGNOSTIC_CODES)[number];
export type WorkerAvailabilityStatus =
  (typeof FORMAT_PLUGIN_WORKER_AVAILABILITY_STATUSES)[number];
export type WorkerRecoveryState =
  (typeof FORMAT_PLUGIN_WORKER_RECOVERY_STATES)[number];
export type CapabilityDirectoryRootStatus =
  (typeof FORMAT_PLUGIN_CAPABILITY_ROOT_STATUSES)[number];
export type WorkerLaunchPolicy =
  (typeof FORMAT_PLUGIN_WORKER_LAUNCH_POLICIES)[number];
export type OperationClass = (typeof FORMAT_PLUGIN_OPERATION_CLASSES)[number];

/** Fixed protocol safety rules (ADR-0145), never Settings. */
export const MAX_DIRECTORY_WORKERS = 32;
export const MAX_DIRECTORY_IMPLEMENTATIONS = 512;
export const MAX_DIRECTORY_DIAGNOSTICS = 64;
export const MAX_DIRECTORY_BYTES = 1024 * 1024;
const MAX_REFERENCE_BYTES = 96;
const MAX_DISPLAY_NAME_BYTES = 96;
const MAX_CONTRACT_VERSION_BYTES = 96;
const MAX_DECLARED_FUNCTIONS = 512;
const MAX_DECLARED_FORMATS = 32;
const MAX_U64 = (1n << 64n) - 1n;
const OPERATION_KEY = /^[a-z][a-z0-9._-]{0,127}$/;
const SAFE_REFERENCE = /^[A-Za-z0-9][A-Za-z0-9._:+-]{0,95}$/;
const SAFE_SUBJECT = /^[A-Za-z0-9][A-Za-z0-9._+-]{0,95}$/;
const CONTROL_CHARACTER = /[\u0000-\u001f\u007f-\u009f]/;
const DECIMAL = /^(0|[1-9][0-9]{0,19})$/;

const KNOWN_DIAGNOSTIC_CODES = new Set<string>(FORMAT_PLUGIN_STARTUP_DIAGNOSTIC_CODES);
const KNOWN_STATUSES = new Set<string>(FORMAT_PLUGIN_WORKER_AVAILABILITY_STATUSES);
const KNOWN_RECOVERIES = new Set<string>(FORMAT_PLUGIN_WORKER_RECOVERY_STATES);
const KNOWN_ROOT_STATUSES = new Set<string>(FORMAT_PLUGIN_CAPABILITY_ROOT_STATUSES);
const KNOWN_LAUNCH_POLICIES = new Set<string>(FORMAT_PLUGIN_WORKER_LAUNCH_POLICIES);
const KNOWN_OPERATION_CLASSES = new Set<string>(FORMAT_PLUGIN_OPERATION_CLASSES);

export interface ExpectedStartupIdentity {
  readonly startupContractVersion: string;
  readonly startupContractDigestSha256: string;
  readonly functionCatalogSha256: string;
}

/** The identities this exact frontend build was generated against. */
export const FORMAT_PLUGIN_EXPECTED_STARTUP_IDENTITIES: readonly ExpectedStartupIdentity[] =
  Object.freeze(
    Object.values(FORMAT_PLUGIN_STARTUP_IDENTITIES_BY_PLATFORM).map((identity) => (
      Object.freeze({ ...identity })
    )),
  );

export interface StartupAdmissionDiagnostic {
  readonly code: StartupAdmissionDiagnosticCode;
  readonly subject: string;
}

export interface StartupContractIdentity {
  readonly startupContractVersion: string;
  readonly startupContractDigestSha256: string;
}

export interface FormatCapabilityRoot {
  readonly status: CapabilityDirectoryRootStatus;
  readonly startupContract: StartupContractIdentity;
  readonly functionCatalogSha256: string;
  readonly diagnostics: readonly StartupAdmissionDiagnostic[];
}

export interface WorkerCapabilityEntry {
  readonly entryReference: string;
  readonly entryId: string;
  readonly displayName: string;
  /** Decimal monotonic value scoped to this fixed entry. */
  readonly stateRevision: string;
  readonly launchPolicy: WorkerLaunchPolicy;
  readonly status: WorkerAvailabilityStatus;
  readonly recovery: WorkerRecoveryState;
  readonly epochReference: string | null;
  /** Trusted inventory expectations; present even when package bytes are rejected. */
  readonly expectedFunctionIds: readonly string[];
  readonly verifiedPackageId: string | null;
  readonly verifiedWorkerGroupId: string | null;
  readonly verifiedFormatIds: readonly string[];
  readonly verifiedFunctionIds: readonly string[];
  readonly diagnostics: readonly StartupAdmissionDiagnostic[];
}

export interface OperationContractIdentity {
  readonly operationContractVersion: string;
  readonly operationContractDigestSha256: string;
  readonly protobufDescriptorSha256: string;
  readonly semanticRevisionsSha256: string;
}

export interface QualifiedFunctionImplementation {
  readonly entryReference: string;
  readonly workerGroupId: string;
  readonly operationKey: string;
  readonly functionId: string;
  readonly class: OperationClass;
  readonly operationContract: OperationContractIdentity;
  readonly requestSchemaSha256: string;
  readonly responseSchemaSha256: string;
}

export interface FormatCapabilityDirectory {
  readonly schemaVersion: string;
  readonly streamId: string;
  /** Decimal monotonic process-lifetime value. */
  readonly revision: string;
  readonly root: FormatCapabilityRoot;
  readonly workers: readonly WorkerCapabilityEntry[];
  readonly implementations: readonly QualifiedFunctionImplementation[];
}

/** The only content of the application-wide revision event. */
export interface FormatCapabilityInvalidation {
  readonly streamId: string;
  readonly revision: string;
}

export type FormatCapabilityDirectoryDecodeErrorCode =
  | "invalidEnvelope"
  | "unknownField"
  | "boundsExceeded"
  | "schemaMismatch"
  | "invalidReference"
  | "invalidRevision"
  | "invalidStatus"
  | "invalidIdentity"
  | "invalidDiagnostic"
  | "invalidIdentifier"
  | "duplicateEntry"
  | "unknownEntryReference"
  | "duplicateImplementation";

export class FormatCapabilityDirectoryDecodeError extends Error {
  readonly code: FormatCapabilityDirectoryDecodeErrorCode;

  constructor(code: FormatCapabilityDirectoryDecodeErrorCode, message: string) {
    super(message);
    this.name = "FormatCapabilityDirectoryDecodeError";
    this.code = code;
    Object.freeze(this);
  }
}

function fail(code: FormatCapabilityDirectoryDecodeErrorCode, message: string): never {
  throw new FormatCapabilityDirectoryDecodeError(code, message);
}

function plainRecord(value: unknown, label: string): Readonly<Record<string, unknown>> {
  if (
    typeof value !== "object"
    || value === null
    || Array.isArray(value)
    || (Object.getPrototypeOf(value) !== Object.prototype
      && Object.getPrototypeOf(value) !== null)
  ) {
    fail("invalidEnvelope", `${label} must be a plain object`);
  }
  return value as Readonly<Record<string, unknown>>;
}

function exactRecord(
  value: unknown,
  label: string,
  required: readonly string[],
  optional: readonly string[] = [],
): Readonly<Record<string, unknown>> {
  const record = plainRecord(value, label);
  const allowed = new Set([...required, ...optional]);
  for (const key of Object.keys(record)) {
    if (!allowed.has(key)) fail("unknownField", `${label} contains an unknown field`);
  }
  if (required.some((field) => !Object.hasOwn(record, field))) {
    fail("invalidEnvelope", `${label} omits a required field`);
  }
  return record;
}

function byteLength(value: string): number {
  return new TextEncoder().encode(value).length;
}

function boundedText(
  value: unknown,
  maxBytes: number,
  label: string,
  code: FormatCapabilityDirectoryDecodeErrorCode,
): string {
  if (typeof value !== "string" || value.length === 0 || byteLength(value) > maxBytes) {
    fail(code, `${label} violates its fixed bound`);
  }
  return value;
}

function reference(value: unknown, label: string): string {
  const text = boundedText(value, MAX_REFERENCE_BYTES, label, "invalidReference");
  if (!SAFE_REFERENCE.test(text) || text.includes("..")) {
    fail("invalidReference", `${label} is not a safe opaque reference`);
  }
  return text;
}

function identifier(value: unknown, label: string): string {
  const text = boundedText(value, MAX_REFERENCE_BYTES, label, "invalidIdentifier");
  if (!SAFE_SUBJECT.test(text) || text.includes("..")) {
    fail("invalidIdentifier", `${label} is not a safe stable identifier`);
  }
  return text;
}

function displayName(value: unknown): string {
  const text = boundedText(value, MAX_DISPLAY_NAME_BYTES, "worker display name", "invalidIdentifier");
  if (CONTROL_CHARACTER.test(text)) {
    fail("invalidIdentifier", "worker display name contains control characters");
  }
  return text;
}

function decimal(value: unknown, label: string): string {
  if (typeof value !== "string" || !DECIMAL.test(value) || BigInt(value) > MAX_U64) {
    fail("invalidRevision", `${label} is not a canonical decimal revision`);
  }
  return value;
}

function digest(value: unknown, label: string): string {
  if (typeof value !== "string" || !/^[0-9a-f]{64}$/.test(value)) {
    fail("invalidIdentity", `${label} is not a lowercase SHA-256 value`);
  }
  return value;
}

function enumValue<T extends string>(value: unknown, known: ReadonlySet<string>, label: string): T {
  if (typeof value !== "string" || !known.has(value)) {
    fail("invalidStatus", `${label} is not a known value`);
  }
  return value as T;
}

function optionalString(
  record: Readonly<Record<string, unknown>>,
  key: string,
  decode: (value: unknown) => string,
): string | null {
  if (!Object.hasOwn(record, key)) return null;
  return decode(record[key]);
}

function diagnostics(value: unknown, label: string): readonly StartupAdmissionDiagnostic[] {
  if (!Array.isArray(value)) fail("invalidEnvelope", `${label} diagnostics must be an array`);
  if (value.length > MAX_DIRECTORY_DIAGNOSTICS) {
    fail("boundsExceeded", `${label} diagnostics exceed the fixed bound`);
  }
  return Object.freeze(value.map((raw) => {
    const diagnostic = exactRecord(raw, `${label} diagnostic`, ["code", "subject"]);
    if (typeof diagnostic.code !== "string" || !KNOWN_DIAGNOSTIC_CODES.has(diagnostic.code)) {
      fail("invalidDiagnostic", `${label} names an unknown diagnostic code`);
    }
    const subject = boundedText(
      diagnostic.subject,
      MAX_REFERENCE_BYTES,
      `${label} diagnostic subject`,
      "invalidDiagnostic",
    );
    if (!SAFE_SUBJECT.test(subject) || subject.includes("..")) {
      fail("invalidDiagnostic", `${label} diagnostic subject is not a safe stable identifier`);
    }
    return Object.freeze({
      code: diagnostic.code as StartupAdmissionDiagnosticCode,
      subject,
    });
  }));
}

function identifierList(value: unknown, label: string, maxItems: number): readonly string[] {
  if (!Array.isArray(value)) fail("invalidEnvelope", `${label} must be an array`);
  if (value.length > maxItems) fail("boundsExceeded", `${label} exceeds the fixed bound`);
  const seen = new Set<string>();
  return Object.freeze(value.map((raw) => {
    const id = identifier(raw, label);
    if (seen.has(id)) fail("duplicateEntry", `${label} repeats ${id}`);
    seen.add(id);
    return id;
  }));
}

function decodeRoot(value: unknown): FormatCapabilityRoot {
  const root = exactRecord(value, "directory root", [
    "status",
    "startupContract",
    "functionCatalogSha256",
    "diagnostics",
  ]);
  const contract = exactRecord(root.startupContract, "startup contract", [
    "startupContractVersion",
    "startupContractDigestSha256",
  ]);
  return Object.freeze({
    status: enumValue<CapabilityDirectoryRootStatus>(root.status, KNOWN_ROOT_STATUSES, "root status"),
    startupContract: Object.freeze({
      startupContractVersion: boundedText(
        contract.startupContractVersion,
        MAX_CONTRACT_VERSION_BYTES,
        "startup contract version",
        "invalidIdentity",
      ),
      startupContractDigestSha256: digest(
        contract.startupContractDigestSha256,
        "startup contract digest",
      ),
    }),
    functionCatalogSha256: digest(root.functionCatalogSha256, "function catalog digest"),
    diagnostics: diagnostics(root.diagnostics, "root"),
  });
}

function decodeWorker(value: unknown): WorkerCapabilityEntry {
  const worker = exactRecord(value, "worker entry", [
    "entryReference",
    "entryId",
    "displayName",
    "stateRevision",
    "launchPolicy",
    "status",
    "recovery",
    "expectedFunctionIds",
    "verifiedFormatIds",
    "verifiedFunctionIds",
    "diagnostics",
  ], ["epochReference", "verifiedPackageId", "verifiedWorkerGroupId"]);
  const status = enumValue<WorkerAvailabilityStatus>(worker.status, KNOWN_STATUSES, "worker status");
  const epochReference = optionalString(
    worker,
    "epochReference",
    (raw) => reference(raw, "epoch reference"),
  );
  if (status === "ready" && epochReference === null) {
    fail("invalidStatus", "a ready worker must carry its current epoch reference");
  }
  if (status === "failed" && epochReference !== null) {
    fail("invalidStatus", "a failed worker cannot keep an epoch reference");
  }
  const recovery = enumValue<WorkerRecoveryState>(worker.recovery, KNOWN_RECOVERIES, "worker recovery");
  if (recovery !== "none" && status !== "failed") {
    fail("invalidStatus", "only a failed worker carries a recovery state");
  }
  return Object.freeze({
    entryReference: reference(worker.entryReference, "entry reference"),
    entryId: identifier(worker.entryId, "entry id"),
    displayName: displayName(worker.displayName),
    stateRevision: decimal(worker.stateRevision, "entry state revision"),
    launchPolicy: enumValue<WorkerLaunchPolicy>(worker.launchPolicy, KNOWN_LAUNCH_POLICIES, "launch policy"),
    status,
    recovery,
    epochReference,
    expectedFunctionIds: identifierList(
      worker.expectedFunctionIds,
      "expected function ids",
      MAX_DECLARED_FUNCTIONS,
    ),
    verifiedPackageId: optionalString(
      worker,
      "verifiedPackageId",
      (raw) => identifier(raw, "verified package id"),
    ),
    verifiedWorkerGroupId: optionalString(
      worker,
      "verifiedWorkerGroupId",
      (raw) => identifier(raw, "verified worker group id"),
    ),
    verifiedFormatIds: identifierList(worker.verifiedFormatIds, "verified format ids", MAX_DECLARED_FORMATS),
    verifiedFunctionIds: identifierList(
      worker.verifiedFunctionIds,
      "verified function ids",
      MAX_DECLARED_FUNCTIONS,
    ),
    diagnostics: diagnostics(worker.diagnostics, "worker"),
  });
}

function decodeImplementation(value: unknown): QualifiedFunctionImplementation {
  const implementation = exactRecord(value, "function implementation", [
    "entryReference",
    "workerGroupId",
    "operationKey",
    "functionId",
    "class",
    "operationContract",
    "requestSchemaSha256",
    "responseSchemaSha256",
  ]);
  const contract = exactRecord(implementation.operationContract, "operation contract", [
    "operationContractVersion",
    "operationContractDigestSha256",
    "protobufDescriptorSha256",
    "semanticRevisionsSha256",
  ]);
  const operationKey = boundedText(implementation.operationKey, 128, "operation key", "invalidIdentifier");
  if (!OPERATION_KEY.test(operationKey)) fail("invalidIdentifier", "operation key is invalid");
  return Object.freeze({
    entryReference: reference(implementation.entryReference, "implementation entry reference"),
    workerGroupId: identifier(implementation.workerGroupId, "implementation worker group id"),
    operationKey,
    functionId: identifier(implementation.functionId, "implementation function id"),
    class: enumValue<OperationClass>(implementation.class, KNOWN_OPERATION_CLASSES, "operation class"),
    operationContract: Object.freeze({
      operationContractVersion: boundedText(
        contract.operationContractVersion,
        MAX_CONTRACT_VERSION_BYTES,
        "operation contract version",
        "invalidIdentity",
      ),
      operationContractDigestSha256: digest(
        contract.operationContractDigestSha256,
        "operation contract digest",
      ),
      protobufDescriptorSha256: digest(contract.protobufDescriptorSha256, "protobuf descriptor digest"),
      semanticRevisionsSha256: digest(contract.semanticRevisionsSha256, "semantic revisions digest"),
    }),
    requestSchemaSha256: digest(implementation.requestSchemaSha256, "request schema digest"),
    responseSchemaSha256: digest(implementation.responseSchemaSha256, "response schema digest"),
  });
}

/**
 * Strictly decode one complete native directory snapshot. Wire integrity
 * failures throw; they trigger a bounded resync rather than partial state.
 * Catalog semantics (unknown Functions, misowned declarations, incomplete
 * closures) are admitted per Worker by `admitFormatCapabilityDirectory` so a
 * bad entry fails at its own scope without erasing the trusted inventory.
 */
export function decodeFormatCapabilityDirectory(value: unknown): FormatCapabilityDirectory {
  const encoded = JSON.stringify(value);
  if (encoded === undefined || byteLength(encoded) > MAX_DIRECTORY_BYTES) {
    fail("boundsExceeded", "capability directory exceeds its fixed byte bound");
  }
  const envelope = exactRecord(value, "capability directory", [
    "schemaVersion",
    "streamId",
    "revision",
    "root",
    "workers",
    "implementations",
  ]);
  if (envelope.schemaVersion !== FORMAT_PLUGIN_CAPABILITY_DIRECTORY_SCHEMA_VERSION) {
    fail("schemaMismatch", "capability directory schema is not supported by this frontend");
  }
  const streamId = reference(envelope.streamId, "availability stream id");
  const revision = decimal(envelope.revision, "availability revision");
  const root = decodeRoot(envelope.root);
  if (!Array.isArray(envelope.workers)) fail("invalidEnvelope", "workers must be an array");
  if (envelope.workers.length > MAX_DIRECTORY_WORKERS) {
    fail("boundsExceeded", "workers exceed the fixed bound");
  }
  const entryReferences = new Set<string>();
  const entryIds = new Set<string>();
  const workers = Object.freeze(envelope.workers.map((raw) => {
    const worker = decodeWorker(raw);
    if (entryReferences.has(worker.entryReference) || entryIds.has(worker.entryId)) {
      fail("duplicateEntry", "workers repeat an entry");
    }
    entryReferences.add(worker.entryReference);
    entryIds.add(worker.entryId);
    return worker;
  }));
  if (!Array.isArray(envelope.implementations)) {
    fail("invalidEnvelope", "implementations must be an array");
  }
  if (envelope.implementations.length > MAX_DIRECTORY_IMPLEMENTATIONS) {
    fail("boundsExceeded", "implementations exceed the fixed bound");
  }
  const operationKeys = new Set<string>();
  const implementations = Object.freeze(envelope.implementations.map((raw) => {
    const implementation = decodeImplementation(raw);
    if (!entryReferences.has(implementation.entryReference)) {
      fail("unknownEntryReference", "an implementation names an unknown worker entry");
    }
    const key = `${implementation.entryReference} ${implementation.operationKey}`;
    if (operationKeys.has(key)) {
      fail("duplicateImplementation", "a worker repeats an operation key");
    }
    operationKeys.add(key);
    return implementation;
  }));
  return Object.freeze({
    schemaVersion: FORMAT_PLUGIN_CAPABILITY_DIRECTORY_SCHEMA_VERSION,
    streamId,
    revision,
    root,
    workers,
    implementations,
  });
}

/** Decode the revision event; anything else is a malformed hint. */
export function decodeFormatCapabilityInvalidation(value: unknown): FormatCapabilityInvalidation {
  const envelope = exactRecord(value, "capability invalidation", ["streamId", "revision"]);
  return Object.freeze({
    streamId: reference(envelope.streamId, "availability stream id"),
    revision: decimal(envelope.revision, "availability revision"),
  });
}

export function compareRevisions(left: string, right: string): -1 | 0 | 1 {
  const a = BigInt(left);
  const b = BigInt(right);
  return a < b ? -1 : a > b ? 1 : 0;
}

/**
 * Why one trusted Worker entry or the root cannot contribute capabilities even
 * though its wire shape was valid. These are frontend cross-check outcomes and
 * live beside the native diagnostic codes in the explanation surface.
 */
export type CapabilityAdmissionRejectionCode =
  | "startupContractMismatch"
  | "functionCatalogMismatch"
  | "unknownFunction"
  | "unknownFormat"
  | "functionOwnerMismatch"
  | "duplicateFunctionOwner"
  | "incompleteFunctionClosure"
  | "verifiedFunctionNotExpected"
  | "undeclaredImplementation"
  | "workerGroupMismatch"
  | "operationContractMismatch"
  | "operationClassMismatch";

export interface CapabilityAdmissionRejection {
  readonly code: CapabilityAdmissionRejectionCode;
}

export interface AdmittedWorkerEntry {
  readonly entry: WorkerCapabilityEntry;
  readonly rejection: CapabilityAdmissionRejection | null;
  /** Every known Function this entry declares (trusted expectation or verified). */
  readonly functionIds: readonly FormatFunctionId[];
  readonly formatIds: readonly ManagedFormatId[];
  readonly implementations: ReadonlyMap<FormatFunctionId, readonly QualifiedFunctionImplementation[]>;
}

export interface AdmittedCapabilityDirectory {
  readonly directory: FormatCapabilityDirectory;
  readonly rootRejection: CapabilityAdmissionRejection | null;
  /** Trusted inventory order, never re-sorted. */
  readonly workers: readonly AdmittedWorkerEntry[];
  /** Every admitted producer; a Function name alone may be ambiguous. */
  readonly ownersByFunction: ReadonlyMap<FormatFunctionId, readonly string[]>;
  /** Compatibility projection containing only unambiguous Functions. */
  readonly ownerByFunction: ReadonlyMap<FormatFunctionId, string>;
}

const INSPECT_CLASSES = new Set<OperationClass>(["open", "retainedProjection", "liveRead", "control"]);

function classMatchesBuildGroup(operationClass: OperationClass, functionId: FormatFunctionId): boolean {
  const buildGroup = FORMAT_FUNCTION_CATALOG.get(functionId)?.buildGroup;
  switch (buildGroup) {
    case "query": return operationClass === "engineExecution";
    case "generate": return operationClass === "generation";
    case "inspect": return INSPECT_CLASSES.has(operationClass);
    default: return false;
  }
}

function rejectWorker(
  entry: WorkerCapabilityEntry,
  code: CapabilityAdmissionRejectionCode,
): AdmittedWorkerEntry {
  return Object.freeze({
    entry,
    rejection: Object.freeze({ code }),
    functionIds: Object.freeze([]),
    formatIds: Object.freeze([]),
    implementations: new Map(),
  });
}

function admitWorker(
  entry: WorkerCapabilityEntry,
  implementations: readonly QualifiedFunctionImplementation[],
): AdmittedWorkerEntry {
  const declared: FormatFunctionId[] = [];
  const declaredSet = new Set<FormatFunctionId>();
  for (const id of [...entry.expectedFunctionIds, ...entry.verifiedFunctionIds]) {
    if (!isKnownFormatFunctionId(id)) return rejectWorker(entry, "unknownFunction");
    if (!declaredSet.has(id)) {
      declaredSet.add(id);
      declared.push(id);
    }
  }
  const expected = new Set(entry.expectedFunctionIds);
  if (entry.verifiedFunctionIds.some((id) => !expected.has(id))) {
    return rejectWorker(entry, "verifiedFunctionNotExpected");
  }
  const formatIds: ManagedFormatId[] = [];
  for (const formatId of entry.verifiedFormatIds) {
    if (!isManagedFormatId(formatId)) return rejectWorker(entry, "unknownFormat");
    formatIds.push(formatId);
  }
  const verifiedFormats = new Set<string>(formatIds);
  for (const id of entry.verifiedFunctionIds as readonly FormatFunctionId[]) {
    const owner = FORMAT_FUNCTION_CATALOG.get(id)?.ownerFormatId;
    if (owner === undefined || !verifiedFormats.has(owner)) {
      return rejectWorker(entry, "functionOwnerMismatch");
    }
  }
  for (const id of declared) {
    for (const required of FORMAT_FUNCTION_REQUIRES[id]) {
      if (!declaredSet.has(required)) return rejectWorker(entry, "incompleteFunctionClosure");
    }
  }
  const verified = new Set<string>(entry.verifiedFunctionIds);
  const byFunction = new Map<FormatFunctionId, QualifiedFunctionImplementation[]>();
  for (const implementation of implementations) {
    if (
      !isKnownFormatFunctionId(implementation.functionId)
      || !verified.has(implementation.functionId)
    ) {
      return rejectWorker(entry, "undeclaredImplementation");
    }
    if (implementation.workerGroupId !== entry.verifiedWorkerGroupId) {
      return rejectWorker(entry, "workerGroupMismatch");
    }
    if (
      implementation.operationContract.operationContractVersion
        !== FORMAT_PLUGIN_OPERATION_CONTRACT_VERSION
    ) {
      return rejectWorker(entry, "operationContractMismatch");
    }
    if (!classMatchesBuildGroup(implementation.class, implementation.functionId)) {
      return rejectWorker(entry, "operationClassMismatch");
    }
    const list = byFunction.get(implementation.functionId) ?? [];
    list.push(implementation);
    byFunction.set(implementation.functionId, list);
  }
  return Object.freeze({
    entry,
    rejection: null,
    functionIds: Object.freeze(declared),
    formatIds: Object.freeze(formatIds),
    implementations: new Map(
      [...byFunction].map(([id, list]) => [id, Object.freeze(list)] as const),
    ),
  });
}

/**
 * Cross-check a decoded directory against the generated catalog. The root's
 * identity must be one this frontend was generated for; each Worker's
 * declarations must be known, owned, closed and matched by its verified
 * implementations. A failure marks only its own scope.
 */
export function admitFormatCapabilityDirectory(
  directory: FormatCapabilityDirectory,
  expected: readonly ExpectedStartupIdentity[] = FORMAT_PLUGIN_EXPECTED_STARTUP_IDENTITIES,
): AdmittedCapabilityDirectory {
  const root = directory.root;
  let rootRejection: CapabilityAdmissionRejection | null = null;
  if (root.functionCatalogSha256 !== FORMAT_PLUGIN_FUNCTION_CATALOG_SHA256) {
    rootRejection = Object.freeze({ code: "functionCatalogMismatch" as const });
  } else if (!expected.some((identity) => (
    identity.startupContractVersion === root.startupContract.startupContractVersion
    && identity.startupContractDigestSha256 === root.startupContract.startupContractDigestSha256
    && identity.functionCatalogSha256 === root.functionCatalogSha256
  ))) {
    rootRejection = Object.freeze({ code: "startupContractMismatch" as const });
  }

  const implementationsByEntry = new Map<string, QualifiedFunctionImplementation[]>();
  for (const implementation of directory.implementations) {
    const list = implementationsByEntry.get(implementation.entryReference) ?? [];
    list.push(implementation);
    implementationsByEntry.set(implementation.entryReference, list);
  }
  let workers = directory.workers.map((entry) => (
    admitWorker(entry, implementationsByEntry.get(entry.entryReference) ?? [])
  ));

  // ADR-0151's first provider-identity slice admits competing Parquet
  // implementations only; other development formats keep their existing gate.
  const claims = new Map<FormatFunctionId, string[]>();
  for (const worker of workers) for (const id of worker.functionIds) {
    claims.set(id, [...(claims.get(id) ?? []), worker.entry.entryReference]);
  }
  const duplicated = new Set([...claims].flatMap(([id, owners]) => (
    !id.startsWith("parquet.") && owners.length > 1 ? owners : []
  )));
  workers = workers.map((worker) => duplicated.has(worker.entry.entryReference)
    ? rejectWorker(worker.entry, "duplicateFunctionOwner") : worker);

  const ownersByFunction = new Map<FormatFunctionId, readonly string[]>();
  for (const worker of workers) {
    if (worker.rejection !== null) continue;
    for (const id of worker.functionIds) {
      ownersByFunction.set(id, Object.freeze([
        ...(ownersByFunction.get(id) ?? []), worker.entry.entryReference,
      ]));
    }
  }
  const ownerByFunction = new Map<FormatFunctionId, string>();
  for (const [id, owners] of ownersByFunction) {
    if (owners.length === 1) ownerByFunction.set(id, owners[0]!);
  }
  return Object.freeze({
    directory,
    rootRejection,
    workers: Object.freeze(workers),
    ownerByFunction,
    ownersByFunction,
  });
}
