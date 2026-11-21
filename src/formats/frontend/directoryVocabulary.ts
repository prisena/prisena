/**
 * The native capability-directory vocabulary this frontend presents
 * (ADR-0155). The types are generated from the Host's Rust enums; the runtime
 * lists below enumerate each generated union once, and a value missing from
 * or foreign to a list fails the type check. Nothing here names a format.
 */
import type {
  CapabilityDirectoryRootStatusV1,
  FormatCapabilityDirectoryV1,
  OperationClassV1,
  StartupAdmissionDiagnosticCode,
  WorkerAvailabilityStatusV1,
  WorkerRecoveryStateV1,
} from "../../generated/wire/types";
import { everyMember } from "../../shared/everyMember";

export const FORMAT_CAPABILITY_DIRECTORY_SCHEMA_VERSION: FormatCapabilityDirectoryV1["schemaVersion"] =
  "prisena-format-capability-directory-v2";

export const FORMAT_OPERATION_CONTRACT_VERSION =
  "prisena-format-operation-contract-v2" as const;

/** Exact camelCase spellings of the Host's plugin diagnostics, in wire order. */
export const FORMAT_PLUGIN_DIAGNOSTIC_CODES = everyMember<StartupAdmissionDiagnosticCode>()([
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
  "workerExited",
  "workerMemoryLimit",
  "workerIdentityMismatch",
  "workerShutdownFailure",
]);

export const WORKER_AVAILABILITY_STATUSES = everyMember<WorkerAvailabilityStatusV1>()([
  "notStarted",
  "starting",
  "ready",
  "failed",
  "stopping",
]);

export const WORKER_RECOVERY_STATES = everyMember<WorkerRecoveryStateV1>()([
  "none",
  "cleanupPending",
  "retryable",
  "repairRequired",
]);

export const CAPABILITY_ROOT_STATUSES = everyMember<CapabilityDirectoryRootStatusV1>()([
  "ready",
  "failed",
  "stopping",
]);

export const OPERATION_CLASSES = everyMember<OperationClassV1>()([
  "open",
  "retainedProjection",
  "liveRead",
  "engineExecution",
  "generation",
  "control",
]);

export type FormatPluginDiagnosticCode = StartupAdmissionDiagnosticCode;
export type WorkerAvailabilityStatus = WorkerAvailabilityStatusV1;
export type WorkerRecoveryState = WorkerRecoveryStateV1;
export type CapabilityDirectoryRootStatus = CapabilityDirectoryRootStatusV1;
export type OperationClass = OperationClassV1;
