import { SELECTED_PLUGIN_MANIFESTS } from "../../buildSelection";
import { describeWireIssue, freezeWire, type WireValidationIssue } from "../../api/wire";
import type {
  CapabilityDirectoryInvalidationV1,
  CapabilityDirectoryRootV1,
  FormatCapabilityDirectoryV1,
  OperationContractIdentity as WireOperationContractIdentity,
  QualifiedFunctionImplementationV1,
  StartupAdmissionDiagnostic,
  WorkerCapabilityEntryV1,
} from "../../generated/wire/types";
import {
  validateCapabilityDirectoryInvalidationV1,
  validateFormatCapabilityDirectoryV1,
} from "../../generated/wire/validators";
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
const MAX_DISPLAY_NAME_BYTES = 96;
const MAX_CONTRACT_VERSION_BYTES = 96;
const MAX_U64 = (1n << 64n) - 1n;

/** The generated wire types, under the names the directory surfaces use. */
export type FormatPluginDiagnostic = StartupAdmissionDiagnostic;
export type FormatCapabilityRoot = CapabilityDirectoryRootV1;
export type WorkerCapabilityEntry = WorkerCapabilityEntryV1;
export type OperationContractIdentity = WireOperationContractIdentity;
export type QualifiedFunctionImplementation = QualifiedFunctionImplementationV1;
export type FormatCapabilityDirectory = FormatCapabilityDirectoryV1;
/** The only content of the application-wide revision event. */
export type FormatCapabilityInvalidation = CapabilityDirectoryInvalidationV1;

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

const REFERENCE_FIELDS = new Set(["streamId", "entryReference", "epochReference"]);
const REVISION_FIELDS = new Set(["revision", "stateRevision"]);
const IDENTITY_FIELDS = new Set([
  "operationContractVersion",
  "operationContractDigestSha256",
  "protobufDescriptorSha256",
  "semanticRevisionsSha256",
]);

/** The decode code of one generated-validator refusal, by keyword and field. */
function issueCode(issue: WireValidationIssue | null): FormatCapabilityDirectoryDecodeErrorCode {
  if (issue === null) return "invalidEnvelope";
  const segments = issue.instancePath.split("/").filter((segment) => segment !== "" && !/^\d+$/.test(segment));
  const field = segments[segments.length - 1] ?? "";
  const diagnostic = segments.includes("diagnostics");
  switch (issue.keyword) {
    case "additionalProperties": return "unknownField";
    case "maxItems": return "boundsExceeded";
    case "const": return "schemaMismatch";
    case "enum": return diagnostic ? "invalidDiagnostic" : "invalidStatus";
    case "pattern":
    case "maxLength":
    case "minLength":
      if (diagnostic) return "invalidDiagnostic";
      if (REFERENCE_FIELDS.has(field)) return "invalidReference";
      if (REVISION_FIELDS.has(field)) return "invalidRevision";
      if (IDENTITY_FIELDS.has(field)) return "invalidIdentity";
      return "invalidIdentifier";
    default: return "invalidEnvelope";
  }
}

function byteLength(value: string): number {
  return new TextEncoder().encode(value).length;
}

function checkRevision(value: string, label: string): void {
  if (BigInt(value) > MAX_U64) fail("invalidRevision", `${label} is not a canonical decimal revision`);
}

function checkUnique(values: readonly string[], label: string): void {
  if (new Set(values).size !== values.length) fail("duplicateEntry", `${label} repeats an identifier`);
}

/** What a Worker entry must also be: coherent status, recovery and epoch. */
function checkWorker(worker: WorkerCapabilityEntryV1): void {
  if (byteLength(worker.displayName) > MAX_DISPLAY_NAME_BYTES) {
    fail("invalidIdentifier", "worker display name violates its fixed bound");
  }
  checkRevision(worker.stateRevision, "entry state revision");
  if (worker.status === "ready" && worker.epochReference === undefined) {
    fail("invalidStatus", "a ready worker must carry its current epoch reference");
  }
  if (worker.status === "failed" && worker.epochReference !== undefined) {
    fail("invalidStatus", "a failed worker cannot keep an epoch reference");
  }
  if (worker.recovery !== "none" && worker.status !== "failed") {
    fail("invalidStatus", "only a failed worker carries a recovery state");
  }
  const lastMemoryLimit = worker.lastMemoryLimit;
  if (lastMemoryLimit !== undefined && (
    !lastMemoryLimit.epochReference.startsWith(worker.entryReference + ":")
    || lastMemoryLimit.epochReference === worker.epochReference
  )) {
    fail("invalidStatus", "a Worker memory stop must identify a retired epoch of this entry");
  }
  checkUnique(worker.expectedFunctionIds, "expected function ids");
  checkUnique(worker.verifiedFormatIds, "verified format ids");
  checkUnique(worker.verifiedFunctionIds, "verified function ids");
}

/**
 * Strictly decode one complete native directory snapshot: the validator
 * generated from `FormatCapabilityDirectoryV1`, then the rules its schema
 * cannot state (the encoded byte bound, UTF-8 display names and contract
 * versions, u64 revisions,
 * status coherence, unique entries and implementations). Wire integrity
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
  if (!validateFormatCapabilityDirectoryV1(value)) {
    const issue = validateFormatCapabilityDirectoryV1.errors?.[0] ?? null;
    fail(issueCode(issue), `capability directory ${describeWireIssue(issue)}`);
  }
  const directory = value;
  checkRevision(directory.revision, "availability revision");
  const entryReferences = new Set<string>();
  const entryIds = new Set<string>();
  for (const worker of directory.workers) {
    checkWorker(worker);
    if (entryReferences.has(worker.entryReference) || entryIds.has(worker.entryId)) {
      fail("duplicateEntry", "workers repeat an entry");
    }
    entryReferences.add(worker.entryReference);
    entryIds.add(worker.entryId);
  }
  const operationKeys = new Set<string>();
  for (const implementation of directory.implementations) {
    if (byteLength(implementation.operationContract.operationContractVersion) > MAX_CONTRACT_VERSION_BYTES) {
      fail("invalidIdentity", "operation contract version violates its fixed bound");
    }
    if (!entryReferences.has(implementation.entryReference)) {
      fail("unknownEntryReference", "an implementation names an unknown worker entry");
    }
    const key = `${implementation.entryReference} ${implementation.operationKey}`;
    if (operationKeys.has(key)) fail("duplicateImplementation", "a worker repeats an operation key");
    operationKeys.add(key);
  }
  return freezeWire(directory);
}

/** Decode the revision event; anything else is a malformed hint. */
export function decodeFormatCapabilityInvalidation(value: unknown): FormatCapabilityInvalidation {
  if (!validateCapabilityDirectoryInvalidationV1(value)) {
    const issue = validateCapabilityDirectoryInvalidationV1.errors?.[0] ?? null;
    fail(issueCode(issue), `capability invalidation ${describeWireIssue(issue)}`);
  }
  checkRevision(value.revision, "availability revision");
  return freezeWire(value);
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
  if (entry.verifiedWorkerGroupId !== undefined && entry.verifiedWorkerGroupId !== providerId) {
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
