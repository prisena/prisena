import {
  ALL_FORMAT_FUNCTION_IDS,
  FORMAT_PLUGIN_EXPECTED_STARTUP_IDENTITIES,
  MANAGED_FORMAT_CATALOG,
  catalogFunctionIdsForFormat,
  type ManagedFormatId,
} from "../src/formats/frontend";

/** Mutable wire builders for directory tests; every field is a plain JSON value. */
export type WireRecord = Record<string, unknown>;

export const IDENTITY = FORMAT_PLUGIN_EXPECTED_STARTUP_IDENTITIES[0]!;
export const STREAM = "availability-test";
export const ENTRY = "worker-entry-test";
export const EPOCH = `${ENTRY}:1`;
export const ALL_FORMAT_IDS = MANAGED_FORMAT_CATALOG.map((format) => format.formatId);

export function workerWire(overrides: WireRecord = {}): WireRecord {
  return {
    entryReference: ENTRY,
    entryId: "default-format-worker",
    displayName: "Prisena Default Format Worker",
    stateRevision: "1",
    launchPolicy: "lazy",
    status: "ready",
    recovery: "none",
    epochReference: EPOCH,
    expectedFunctionIds: [...ALL_FORMAT_FUNCTION_IDS],
    verifiedPackageId: "prisena.default-worker.test",
    verifiedWorkerGroupId: "prisena.default-worker.v1",
    verifiedFormatIds: [...ALL_FORMAT_IDS],
    verifiedFunctionIds: [...ALL_FORMAT_FUNCTION_IDS],
    diagnostics: [],
    ...overrides,
  };
}

export function formatWorkerWire(formatId: ManagedFormatId, overrides: WireRecord = {}): WireRecord {
  const ids = [...catalogFunctionIdsForFormat(formatId)];
  return workerWire({
    expectedFunctionIds: ids,
    verifiedFormatIds: [formatId],
    verifiedFunctionIds: ids,
    ...overrides,
  });
}

export function implementationWire(overrides: WireRecord = {}): WireRecord {
  return {
    entryReference: ENTRY,
    workerGroupId: "prisena.default-worker.v1",
    operationKey: "parquet.query.v1",
    functionId: "parquet.query",
    class: "engineExecution",
    operationContract: {
      operationContractVersion: "prisena-format-operation-contract-v2",
      operationContractDigestSha256: "a".repeat(64),
      protobufDescriptorSha256: "b".repeat(64),
      semanticRevisionsSha256: "c".repeat(64),
    },
    requestSchemaSha256: "d".repeat(64),
    responseSchemaSha256: "e".repeat(64),
    ...overrides,
  };
}

export function directoryWire(overrides: WireRecord = {}, workers: WireRecord[] = [workerWire()]): WireRecord {
  return {
    schemaVersion: "prisena-format-capability-directory-v1",
    streamId: STREAM,
    revision: "1",
    root: {
      status: "ready",
      startupContract: {
        startupContractVersion: IDENTITY.startupContractVersion,
        startupContractDigestSha256: IDENTITY.startupContractDigestSha256,
      },
      functionCatalogSha256: IDENTITY.functionCatalogSha256,
      diagnostics: [],
    },
    workers,
    implementations: [],
    ...overrides,
  };
}

export function failedWorkerWire(recovery: "retryable" | "cleanupPending" | "repairRequired" = "retryable"): WireRecord {
  const entry = workerWire({
    status: "failed",
    recovery,
    stateRevision: "3",
    diagnostics: [{ code: "workerProtocolFailure", subject: "default-format-worker" }],
  });
  delete entry.epochReference;
  return entry;
}
