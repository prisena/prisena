import { describe, expect, test } from "bun:test";
import { normalizeOpenAttempt } from "../src/api/decode";
import type { PaimonResourceVector } from "../src/types";

const paimonVector: PaimonResourceVector = {
  currentRevisionRetainedBytes: 1,
  dataFileIdentityReferences: 2,
  partitionIdentities: 3,
  bucketCoordinates: 4,
  indexEntryOccurrences: 5,
  deletionVectorDeclarations: 6,
  artifactReferences: 7,
  historyRetainedBytes: 8,
  historyRawRootBytes: 9,
  historyBranches: 10,
  historySnapshots: 11,
  historySchemas: 12,
  historyTags: 13,
  historyGapIntervals: 14,
  historySelectorReferences: 15,
  remoteClosureRetainedBytes: 16,
  positiveObjectRevisions: 17,
  negativeObservations: 18,
  closureMembers: 19,
  physicalStructureRetainedBytes: 20,
  orcNormalizedRecords: 21,
  avroBlocks: 22,
};

function nativeAttempt(progress: Record<string, unknown>) {
  return {
    openRequestId: "open-paimon-progress",
    status: "running",
    progress: {
      phase: "capturingChildren",
      completedUnits: 3,
      totalUnits: 8,
      cancelRequested: false,
      deadlineExceeded: false,
      sealed: false,
      elapsedMillis: 750,
      retainedBytes: 65_536,
      reservedRetainedBytes: 524_288,
      workingBytes: 32_768,
      accountedHighWaterBytes: 131_072,
      metadataSourceReadBytes: 49_152,
      witnessedSubjects: 2,
      providerPaths: 4,
      opaqueHandles: 3,
      inFlightBlockingTasks: 2,
      openSubjects: 1,
      outstandingReservations: 1,
      ...progress,
    },
  };
}

describe("Paimon Open Attempt progress contract", () => {
  test("admits every static table-format remote Open operation", () => {
    for (const operation of ["icebergOpen", "deltaOpen", "hudiOpen"] as const) {
      const attempt = nativeAttempt({
        paimonRetained: paimonVector,
        paimonReserved: paimonVector,
        paimonPhysicalWorkingBytes: 0,
      });
      const snapshot = normalizeOpenAttempt({
        ...attempt,
        remoteReadProgress: {
          policyVersion: 2,
          operation,
          logicalRequests: { completed: 1, limit: 8 },
          httpAttempts: { completed: 1, limit: 24 },
          admittedSourceBytes: { completed: 32, limit: 1024 },
          wireBodyBytes: { completed: 32, limit: 2048 },
          objectsObserved: { completed: 1, limit: 8 },
          listPages: { completed: 1, limit: 8 },
          listItems: { completed: 1, limit: 100 },
          retries: 0,
          cacheHitRequests: 0,
          cacheHitBytes: 0,
          elapsedMillis: 4,
          deadlineMillis: 30_000,
        },
      }, "open-paimon-progress");
      expect(snapshot.remoteReadProgress?.operation).toBe(operation);
    }
  });
  test("preserves both complete 22-axis vectors and physical working bytes", () => {
    const snapshot = normalizeOpenAttempt(nativeAttempt({
      paimonRetained: paimonVector,
      paimonReserved: Object.fromEntries(
        Object.entries(paimonVector).map(([axis, value]) => [axis, value + 100]),
      ),
      paimonPhysicalWorkingBytes: 32_768,
    }), "open-paimon-progress");

    expect(snapshot.progress!.paimonRetained).toEqual(paimonVector);
    // Built by axis rather than through `Object.fromEntries`, which widens to
    // an index signature and loses the closed vocabulary this asserts on.
    const reserved: PaimonResourceVector = { ...paimonVector };
    for (const axis of Object.keys(reserved) as (keyof PaimonResourceVector)[]) {
      reserved[axis] = reserved[axis] + 100;
    }
    expect(snapshot.progress!.paimonReserved).toEqual(reserved);
    expect(snapshot.progress!.paimonPhysicalWorkingBytes).toBe(32_768);
  });

  test("rejects missing, unknown, negative, or unsafe Paimon progress axes", () => {
    const without = (field: keyof typeof paimonVector) => Object.fromEntries(
      Object.entries(paimonVector).filter(([axis]) => axis !== field),
    );
    const invalid = [
      {
        paimonReserved: paimonVector,
        paimonPhysicalWorkingBytes: 0,
      },
      {
        paimonRetained: without("avroBlocks"),
        paimonReserved: paimonVector,
        paimonPhysicalWorkingBytes: 0,
      },
      {
        paimonRetained: { ...paimonVector, inventedAxis: 1 },
        paimonReserved: paimonVector,
        paimonPhysicalWorkingBytes: 0,
      },
      {
        paimonRetained: { ...paimonVector, historyTags: -1 },
        paimonReserved: paimonVector,
        paimonPhysicalWorkingBytes: 0,
      },
      {
        paimonRetained: paimonVector,
        paimonReserved: {
          ...paimonVector,
          closureMembers: Number.MAX_SAFE_INTEGER + 1,
        },
        paimonPhysicalWorkingBytes: 0,
      },
      {
        paimonRetained: paimonVector,
        paimonReserved: null,
        paimonPhysicalWorkingBytes: 0,
      },
      {
        paimonRetained: paimonVector,
        paimonReserved: paimonVector,
        paimonPhysicalWorkingBytes: -1,
      },
    ];

    for (const progress of invalid) {
      expect(() => normalizeOpenAttempt(
        nativeAttempt(progress),
        "open-paimon-progress",
      )).toThrow();
    }
  });
});
