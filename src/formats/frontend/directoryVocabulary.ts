/**
 * The native capability-directory vocabulary this frontend decodes
 * (ADR-0155). Hand-written mirrors of the Host's closed Rust enums: a change
 * on either side changes both in the same commit. Nothing here names a format.
 */

export const FORMAT_CAPABILITY_DIRECTORY_SCHEMA_VERSION =
  "prisena-format-capability-directory-v2" as const;

export const FORMAT_OPERATION_CONTRACT_VERSION =
  "prisena-format-operation-contract-v2" as const;

/** Exact camelCase spellings of the Host's plugin diagnostics, in wire order. */
export const FORMAT_PLUGIN_DIAGNOSTIC_CODES = Object.freeze([
  "invalidIdentifier",
  "descriptionBoundsExceeded",
  "missingWorkerArtifact",
  "platformMismatch",
  "functionOwnerMismatch",
  "functionNotProvided",
  "incompleteFunctionClosure",
  "invalidRecognitionRule",
  "recognitionBoundsExceeded",
  "missingRecognitionRule",
  "workerLaunchFailed",
  "workerHelloTimeout",
  "workerProtocolFailure",
  "workerIdentityMismatch",
  "workerShutdownFailure",
] as const);

export const WORKER_AVAILABILITY_STATUSES = Object.freeze([
  "notStarted",
  "starting",
  "ready",
  "failed",
  "stopping",
] as const);

export const WORKER_RECOVERY_STATES = Object.freeze([
  "none",
  "cleanupPending",
  "retryable",
  "repairRequired",
] as const);

export const CAPABILITY_ROOT_STATUSES = Object.freeze([
  "ready",
  "failed",
  "stopping",
] as const);

export const OPERATION_CLASSES = Object.freeze([
  "open",
  "retainedProjection",
  "liveRead",
  "engineExecution",
  "generation",
  "control",
] as const);

export type FormatPluginDiagnosticCode = (typeof FORMAT_PLUGIN_DIAGNOSTIC_CODES)[number];
export type WorkerAvailabilityStatus = (typeof WORKER_AVAILABILITY_STATUSES)[number];
export type WorkerRecoveryState = (typeof WORKER_RECOVERY_STATES)[number];
export type CapabilityDirectoryRootStatus = (typeof CAPABILITY_ROOT_STATUSES)[number];
export type OperationClass = (typeof OPERATION_CLASSES)[number];
