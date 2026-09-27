import { PLUGIN_MANIFEST_PARQUET } from "../src/formats/frontend/manifests.generated";

/** Mutable wire builders for directory tests; every field is a plain JSON value. */
export type WireRecord = Record<string, unknown>;

export const STREAM = "availability-test";
export const ENTRY = "worker-entry-test";
export const EPOCH = `${ENTRY}:1`;
/** The default Parquet plugin's generated manifest facts. */
export const PARQUET_PROVIDER = PLUGIN_MANIFEST_PARQUET.providerId;
export const PARQUET_FUNCTION_IDS: readonly string[] = PLUGIN_MANIFEST_PARQUET.functions;

/** One ready Worker entry of the default Parquet plugin declaring all its Functions. */
export function workerWire(overrides: WireRecord = {}): WireRecord {
  return {
    entryReference: ENTRY,
    entryId: "plugin-parquet",
    pluginId: PLUGIN_MANIFEST_PARQUET.id,
    displayName: PLUGIN_MANIFEST_PARQUET.id,
    stateRevision: "1",
    status: "ready",
    recovery: "none",
    epochReference: EPOCH,
    expectedFunctionIds: [...PARQUET_FUNCTION_IDS],
    verifiedWorkerGroupId: PARQUET_PROVIDER,
    verifiedFormatIds: [PLUGIN_MANIFEST_PARQUET.formatId],
    verifiedFunctionIds: [...PARQUET_FUNCTION_IDS],
    diagnostics: [],
    ...overrides,
  };
}

/** One ready Worker entry of a named plugin declaring exactly `functionIds`. */
export function pluginWorkerWire(
  pluginId: string,
  providerId: string,
  functionIds: readonly string[],
  overrides: WireRecord = {},
): WireRecord {
  return workerWire({
    entryId: `plugin-${pluginId}`,
    pluginId,
    displayName: pluginId,
    expectedFunctionIds: [...functionIds],
    verifiedWorkerGroupId: providerId,
    verifiedFunctionIds: [...functionIds],
    ...overrides,
  });
}

export function implementationWire(overrides: WireRecord = {}): WireRecord {
  return {
    entryReference: ENTRY,
    workerGroupId: PARQUET_PROVIDER,
    operationKey: "parquet.query.v1",
    functionId: "parquet.query",
    class: "engineExecution",
    operationContract: {
      operationContractVersion: "prisena-format-operation-contract-v2",
      operationContractDigestSha256: "a".repeat(64),
      protobufDescriptorSha256: "b".repeat(64),
      semanticRevisionsSha256: "c".repeat(64),
    },
    ...overrides,
  };
}

export function directoryWire(overrides: WireRecord = {}, workers: WireRecord[] = [workerWire()]): WireRecord {
  return {
    schemaVersion: "prisena-format-capability-directory-v2",
    streamId: STREAM,
    revision: "1",
    root: {
      status: "ready",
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
    diagnostics: [{ code: "workerProtocolFailure", subject: "parquet" }],
  });
  delete entry.epochReference;
  return entry;
}
