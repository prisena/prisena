import { SELECTED_PLUGIN_MANIFESTS } from "../../buildSelection";
import {
  CAPABILITY_ROOT_STATUSES,
  FORMAT_CAPABILITY_DIRECTORY_SCHEMA_VERSION,
  FORMAT_OPERATION_CONTRACT_VERSION,
  FORMAT_PLUGIN_DIAGNOSTIC_CODES,
  OPERATION_CLASSES,
  WORKER_AVAILABILITY_STATUSES,
  WORKER_RECOVERY_STATES,
  type CapabilityDirectoryRootStatus,
  type FormatPluginDiagnosticCode,
  type OperationClass,
  type WorkerAvailabilityStatus,
  type WorkerRecoveryState,
} from "./directoryVocabulary";
import {
  formatFunctionBuildGroup,
  formatIdOfFunction,
  isKnownFormatFunctionId,
  missingFunctionPrerequisite,
  type FormatFunctionId,
} from "./catalog";

export {
  CAPABILITY_ROOT_STATUSES,
  FORMAT_CAPABILITY_DIRECTORY_SCHEMA_VERSION,
  FORMAT_OPERATION_CONTRACT_VERSION,
  FORMAT_PLUGIN_DIAGNOSTIC_CODES,
  OPERATION_CLASSES,
  WORKER_AVAILABILITY_STATUSES,
  WORKER_RECOVERY_STATES,
} from "./directoryVocabulary";
export type {
  CapabilityDirectoryRootStatus,
  FormatPluginDiagnosticCode,
  OperationClass,
  WorkerAvailabilityStatus,
  WorkerRecoveryState,
} from "./directoryVocabulary";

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
const OPERATION_KEY = /^[a-z][A-Za-z0-9._-]{0,127}$/;
const PLUGIN_ID = /^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$/;
const SAFE_REFERENCE = /^[A-Za-z0-9][A-Za-z0-9._:+-]{0,95}$/;
const SAFE_SUBJECT = /^[A-Za-z0-9][A-Za-z0-9._+-]{0,95}$/;
const CONTROL_CHARACTER = /[\u0000-\u001f\u007f-\u009f]/;
const DECIMAL = /^(0|[1-9][0-9]{0,19})$/;

const KNOWN_DIAGNOSTIC_CODES = new Set<string>(FORMAT_PLUGIN_DIAGNOSTIC_CODES);
const KNOWN_STATUSES = new Set<string>(WORKER_AVAILABILITY_STATUSES);
const KNOWN_RECOVERIES = new Set<string>(WORKER_RECOVERY_STATES);
const KNOWN_ROOT_STATUSES = new Set<string>(CAPABILITY_ROOT_STATUSES);
const KNOWN_OPERATION_CLASSES = new Set<string>(OPERATION_CLASSES);

export interface FormatPluginDiagnostic {
  readonly code: FormatPluginDiagnosticCode;
  readonly subject: string;
}

export interface FormatCapabilityRoot {
  readonly status: CapabilityDirectoryRootStatus;
  readonly diagnostics: readonly FormatPluginDiagnostic[];
}

export interface WorkerCapabilityEntry {
  readonly entryReference: string;
  readonly entryId: string;
  /** The plugin identity this process runs; its provider id derives from it. */
  readonly pluginId: string;
  readonly displayName: string;
  /** Decimal monotonic value scoped to this fixed entry. */
  readonly stateRevision: string;
  readonly status: WorkerAvailabilityStatus;
  readonly recovery: WorkerRecoveryState;
  readonly epochReference: string | null;
  /** The Host's compiled expectations; present even when the Worker is refused. */
  readonly expectedFunctionIds: readonly string[];
  readonly verifiedWorkerGroupId: string | null;
  readonly verifiedFormatIds: readonly string[];
  readonly verifiedFunctionIds: readonly string[];
  readonly diagnostics: readonly FormatPluginDiagnostic[];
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

/** Stable identifiers, including a Function's camelCase format prefix (`csvProbe.open`). */
function identifier(value: unknown, label: string): string {
  const text = boundedText(value, MAX_REFERENCE_BYTES, label, "invalidIdentifier");
  if (!SAFE_SUBJECT.test(text) || text.includes("..")) {
    fail("invalidIdentifier", `${label} is not a safe stable identifier`);
  }
  return text;
}

function pluginIdentifier(value: unknown): string {
  const text = identifier(value, "plugin id");
  if (text.length > 64 || !PLUGIN_ID.test(text)) {
    fail("invalidIdentifier", "plugin id is not a plugin identity");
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

function diagnostics(value: unknown, label: string): readonly FormatPluginDiagnostic[] {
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
      code: diagnostic.code as FormatPluginDiagnosticCode,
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
  const root = exactRecord(value, "directory root", ["status", "diagnostics"]);
  return Object.freeze({
    status: enumValue<CapabilityDirectoryRootStatus>(root.status, KNOWN_ROOT_STATUSES, "root status"),
    diagnostics: diagnostics(root.diagnostics, "root"),
  });
}

function decodeWorker(value: unknown): WorkerCapabilityEntry {
  const worker = exactRecord(value, "worker entry", [
    "entryReference",
    "entryId",
    "pluginId",
    "displayName",
    "stateRevision",
    "status",
    "recovery",
    "expectedFunctionIds",
    "verifiedFormatIds",
    "verifiedFunctionIds",
    "diagnostics",
  ], ["epochReference", "verifiedWorkerGroupId"]);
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
    pluginId: pluginIdentifier(worker.pluginId),
    displayName: displayName(worker.displayName),
    stateRevision: decimal(worker.stateRevision, "entry state revision"),
    status,
    recovery,
    epochReference,
    expectedFunctionIds: identifierList(
      worker.expectedFunctionIds,
      "expected function ids",
      MAX_DECLARED_FUNCTIONS,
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
  });
}

/**
 * Strictly decode one complete native directory snapshot. Wire integrity
 * failures throw; they trigger a bounded resync rather than partial state.
 * Declaration semantics (unknown plugins, undeclared Functions, incomplete
 * Open closures) are admitted per Worker by `admitFormatCapabilityDirectory`,
 * so a bad entry fails at its own scope.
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
  if (envelope.schemaVersion !== FORMAT_CAPABILITY_DIRECTORY_SCHEMA_VERSION) {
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
    schemaVersion: FORMAT_CAPABILITY_DIRECTORY_SCHEMA_VERSION,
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
 * The declaration facts of one compiled plugin that directory admission
 * compares a Worker entry with. A selected manifest and a compiled module
 * descriptor both carry them.
 */
export interface DirectoryAdmissionPlugin {
  readonly pluginId: string;
  readonly providerId: string;
  readonly formatId: string;
  readonly functionIds: readonly string[];
}

/** The selected plugins of this build, straight from their generated manifests. */
export const SELECTED_ADMISSION_PLUGINS: readonly DirectoryAdmissionPlugin[] = Object.freeze(
  SELECTED_PLUGIN_MANIFESTS.map((manifest) => Object.freeze({
    pluginId: manifest.id,
    providerId: manifest.providerId,
    formatId: manifest.formatId,
    functionIds: manifest.functions,
  })),
);

/**
 * Why one Worker entry cannot contribute capabilities even though its wire
 * shape was valid. These are frontend cross-check outcomes and live beside the
 * native diagnostic codes in the explanation surface.
 */
export type CapabilityAdmissionRejectionCode =
  | "unknownPlugin"
  | "unknownFunction"
  | "undeclaredFunction"
  | "unknownFormat"
  | "functionOwnerMismatch"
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
  /** The compiled plugin's routing identity; null when no compiled plugin has this identity. */
  readonly providerId: string | null;
  /** Every Function this entry declares (compiled expectation or verified). */
  readonly functionIds: readonly FormatFunctionId[];
  readonly formatIds: readonly string[];
  readonly implementations: ReadonlyMap<FormatFunctionId, readonly QualifiedFunctionImplementation[]>;
}

export interface AdmittedCapabilityDirectory {
  readonly directory: FormatCapabilityDirectory;
  /** Host order, never re-sorted. */
  readonly workers: readonly AdmittedWorkerEntry[];
  /** Every admitted producer; a Function name alone may be ambiguous. */
  readonly ownersByFunction: ReadonlyMap<FormatFunctionId, readonly string[]>;
  /** Compatibility projection containing only unambiguous Functions. */
  readonly ownerByFunction: ReadonlyMap<FormatFunctionId, string>;
}

const INSPECT_CLASSES = new Set<OperationClass>(["open", "retainedProjection", "liveRead", "control"]);

function classMatchesBuildGroup(operationClass: OperationClass, functionId: string): boolean {
  switch (formatFunctionBuildGroup(functionId)) {
    case "query": return operationClass === "engineExecution";
    case "generate": return operationClass === "generation";
    case "inspect": return INSPECT_CLASSES.has(operationClass);
  }
}

function rejectWorker(
  entry: WorkerCapabilityEntry,
  providerId: string | null,
  code: CapabilityAdmissionRejectionCode,
): AdmittedWorkerEntry {
  return Object.freeze({
    entry,
    rejection: Object.freeze({ code }),
    providerId,
    functionIds: Object.freeze([]),
    formatIds: Object.freeze([]),
    implementations: new Map(),
  });
}

function admitWorker(
  entry: WorkerCapabilityEntry,
  implementations: readonly QualifiedFunctionImplementation[],
  plugins: ReadonlyMap<string, DirectoryAdmissionPlugin>,
): AdmittedWorkerEntry {
  const plugin = plugins.get(entry.pluginId);
  if (plugin === undefined) return rejectWorker(entry, null, "unknownPlugin");
  const providerId = plugin.providerId;
  const pluginFunctions = new Set(plugin.functionIds);
  const declared: FormatFunctionId[] = [];
  const declaredSet = new Set<FormatFunctionId>();
  for (const id of [...entry.expectedFunctionIds, ...entry.verifiedFunctionIds]) {
    if (!isKnownFormatFunctionId(id)) return rejectWorker(entry, providerId, "unknownFunction");
    if (!pluginFunctions.has(id)) return rejectWorker(entry, providerId, "undeclaredFunction");
    if (!declaredSet.has(id)) {
      declaredSet.add(id);
      declared.push(id);
    }
  }
  const expected = new Set(entry.expectedFunctionIds);
  if (entry.verifiedFunctionIds.some((id) => !expected.has(id))) {
    return rejectWorker(entry, providerId, "verifiedFunctionNotExpected");
  }
  if (entry.verifiedFormatIds.some((formatId) => formatId !== plugin.formatId)) {
    return rejectWorker(entry, providerId, "unknownFormat");
  }
  const verifiedFormats = new Set(entry.verifiedFormatIds);
  if (entry.verifiedFunctionIds.some((id) => !verifiedFormats.has(formatIdOfFunction(id)))) {
    return rejectWorker(entry, providerId, "functionOwnerMismatch");
  }
  if (missingFunctionPrerequisite(declared) !== null) {
    return rejectWorker(entry, providerId, "incompleteFunctionClosure");
  }
  if (entry.verifiedWorkerGroupId !== null && entry.verifiedWorkerGroupId !== providerId) {
    return rejectWorker(entry, providerId, "workerGroupMismatch");
  }
  const verified = new Set<string>(entry.verifiedFunctionIds);
  const byFunction = new Map<FormatFunctionId, QualifiedFunctionImplementation[]>();
  for (const implementation of implementations) {
    const functionId = implementation.functionId;
    if (!isKnownFormatFunctionId(functionId) || !verified.has(functionId)) {
      return rejectWorker(entry, providerId, "undeclaredImplementation");
    }
    if (implementation.workerGroupId !== providerId) {
      return rejectWorker(entry, providerId, "workerGroupMismatch");
    }
    if (implementation.operationContract.operationContractVersion !== FORMAT_OPERATION_CONTRACT_VERSION) {
      return rejectWorker(entry, providerId, "operationContractMismatch");
    }
    if (!classMatchesBuildGroup(implementation.class, functionId)) {
      return rejectWorker(entry, providerId, "operationClassMismatch");
    }
    const list = byFunction.get(functionId) ?? [];
    list.push(implementation);
    byFunction.set(functionId, list);
  }
  return Object.freeze({
    entry,
    rejection: null,
    providerId,
    functionIds: Object.freeze(declared),
    formatIds: Object.freeze([...entry.verifiedFormatIds]),
    implementations: new Map(
      [...byFunction].map(([id, list]) => [id, Object.freeze(list)] as const),
    ),
  });
}

/**
 * Cross-check a decoded directory against this build's compiled plugins. Each
 * Worker entry must name a compiled plugin, declare only that plugin's
 * Functions (Open with its Recognize) and be matched by implementations of
 * its own provider and build group. A failure marks only its own entry.
 */
export function admitFormatCapabilityDirectory(
  directory: FormatCapabilityDirectory,
  plugins: readonly DirectoryAdmissionPlugin[] = SELECTED_ADMISSION_PLUGINS,
): AdmittedCapabilityDirectory {
  const byPlugin = new Map(plugins.map((plugin) => [plugin.pluginId, plugin] as const));
  const implementationsByEntry = new Map<string, QualifiedFunctionImplementation[]>();
  for (const implementation of directory.implementations) {
    const list = implementationsByEntry.get(implementation.entryReference) ?? [];
    list.push(implementation);
    implementationsByEntry.set(implementation.entryReference, list);
  }
  // Competing plugin implementations of one Function are admitted side by side;
  // each Session and request names its producer.
  const workers = directory.workers.map((entry) => (
    admitWorker(entry, implementationsByEntry.get(entry.entryReference) ?? [], byPlugin)
  ));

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
    workers: Object.freeze(workers),
    ownerByFunction,
    ownersByFunction,
  });
}
