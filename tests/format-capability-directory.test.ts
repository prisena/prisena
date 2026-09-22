import { describe, expect, test } from "bun:test";
import {
  ALL_FORMAT_FUNCTION_IDS,
  FormatCapabilityDirectoryDecodeError,
  MAX_DIRECTORY_IMPLEMENTATIONS,
  MAX_DIRECTORY_WORKERS,
  admitFormatCapabilityDirectory,
  catalogFunctionIdsForFormat,
  compareRevisions,
  decodeFormatCapabilityDirectory,
  decodeFormatCapabilityInvalidation,
  type FormatCapabilityDirectoryDecodeErrorCode,
} from "../src/formats/frontend";
import {
  ALL_FORMAT_IDS,
  ENTRY,
  EPOCH,
  IDENTITY,
  directoryWire,
  failedWorkerWire,
  formatWorkerWire,
  implementationWire,
  workerWire,
  type WireRecord,
} from "./formatCapabilityFixtures";

function decodeError(value: unknown): FormatCapabilityDirectoryDecodeErrorCode | null {
  try {
    decodeFormatCapabilityDirectory(value);
    return null;
  } catch (error) {
    return error instanceof FormatCapabilityDirectoryDecodeError ? error.code : null;
  }
}

function admit(wire: WireRecord) {
  return admitFormatCapabilityDirectory(decodeFormatCapabilityDirectory(wire));
}

describe("format capability directory decoder", () => {
  test("decodes one exact snapshot into frozen values and keeps inventory order", () => {
    const second = workerWire({
      entryReference: "worker-entry-second",
      entryId: "second",
      displayName: "Second",
      expectedFunctionIds: [],
      verifiedFormatIds: [],
      verifiedFunctionIds: [],
      status: "notStarted",
    });
    delete second.epochReference;
    const directory = decodeFormatCapabilityDirectory(directoryWire(
      { implementations: [implementationWire()] },
      [workerWire(), second],
    ));
    expect(directory.streamId).toBe("availability-test");
    expect(directory.revision).toBe("1");
    expect(directory.workers.map((worker) => worker.entryReference)).toEqual([ENTRY, "worker-entry-second"]);
    expect(directory.workers[0]?.epochReference).toBe(EPOCH);
    expect(directory.workers[1]?.epochReference).toBeNull();
    expect(directory.implementations[0]?.operationKey).toBe("parquet.query.v1");
    expect(Object.isFrozen(directory)).toBe(true);
    expect(Object.isFrozen(directory.workers)).toBe(true);
    expect(Object.isFrozen(directory.workers[0])).toBe(true);
    expect(Object.isFrozen(directory.implementations[0]?.operationContract)).toBe(true);
  });

  test("rejects unknown fields, missing fields and non-plain values at every layer", () => {
    expect(decodeError(null)).toBe("invalidEnvelope");
    expect(decodeError([])).toBe("invalidEnvelope");
    expect(decodeError(directoryWire({ extra: 1 }))).toBe("unknownField");
    expect(decodeError(directoryWire({ root: { ...(directoryWire().root as WireRecord), path: "/x" } }))).toBe("unknownField");
    expect(decodeError(directoryWire({}, [workerWire({ executablePath: "/x" })]))).toBe("unknownField");
    expect(decodeError(directoryWire({ implementations: [implementationWire({ pid: 1 })] }))).toBe("unknownField");
    const missing = directoryWire();
    delete missing.workers;
    expect(decodeError(missing)).toBe("invalidEnvelope");
    expect(decodeError(directoryWire({ schemaVersion: "prisena-format-capability-directory-v0" }))).toBe("schemaMismatch");
  });

  test("rejects unsafe references, identifiers, digests, revisions and display names", () => {
    expect(decodeError(directoryWire({ streamId: "../availability" }))).toBe("invalidReference");
    expect(decodeError(directoryWire({ revision: "01" }))).toBe("invalidRevision");
    expect(decodeError(directoryWire({ revision: "18446744073709551616" }))).toBe("invalidRevision");
    expect(decodeError(directoryWire({}, [workerWire({ stateRevision: "-1" })]))).toBe("invalidRevision");
    expect(decodeError(directoryWire({}, [workerWire({ entryReference: "worker entry" })]))).toBe("invalidReference");
    expect(decodeError(directoryWire({}, [workerWire({ entryId: "bad/id" })]))).toBe("invalidIdentifier");
    expect(decodeError(directoryWire({}, [workerWire({ displayName: "Worker" })]))).toBe("invalidIdentifier");
    expect(decodeError(directoryWire({}, [workerWire({ displayName: "x".repeat(97) })]))).toBe("invalidIdentifier");
    const root = directoryWire().root as WireRecord;
    expect(decodeError(directoryWire({ root: { ...root, functionCatalogSha256: "A".repeat(64) } }))).toBe("invalidIdentity");
    expect(decodeError(directoryWire({ implementations: [implementationWire({ operationKey: "Parquet.Query" })] }))).toBe("invalidIdentifier");
    expect(decodeError(directoryWire({ implementations: [implementationWire({ requestSchemaSha256: "short" })] }))).toBe("invalidIdentity");
  });

  test("accepts only the generated enum spellings and consistent status shapes", () => {
    expect(decodeError(directoryWire({}, [workerWire({ status: "Ready" })]))).toBe("invalidStatus");
    expect(decodeError(directoryWire({}, [workerWire({ recovery: "retrying" })]))).toBe("invalidStatus");
    expect(decodeError(directoryWire({}, [workerWire({ launchPolicy: "onDemand" })]))).toBe("invalidStatus");
    expect(decodeError(directoryWire({ root: { ...(directoryWire().root as WireRecord), status: "blocked" } }))).toBe("invalidStatus");
    expect(decodeError(directoryWire({ implementations: [implementationWire({ class: "query" })] }))).toBe("invalidStatus");
    const readyWithoutEpoch = workerWire();
    delete readyWithoutEpoch.epochReference;
    expect(decodeError(directoryWire({}, [readyWithoutEpoch]))).toBe("invalidStatus");
    expect(decodeError(directoryWire({}, [workerWire({ status: "failed", recovery: "retryable" })]))).toBe("invalidStatus");
    expect(decodeError(directoryWire({}, [workerWire({ recovery: "retryable" })]))).toBe("invalidStatus");
    expect(decodeError(directoryWire({}, [workerWire({ diagnostics: [{ code: "diskOnFire", subject: "x" }] })]))).toBe("invalidDiagnostic");
    expect(decodeError(directoryWire({}, [workerWire({ diagnostics: [{ code: "workerLaunchFailed", subject: "../x" }] })]))).toBe("invalidDiagnostic");
  });

  test("enforces the fixed bounds before any presentation", () => {
    const many = Array.from({ length: MAX_DIRECTORY_WORKERS + 1 }, (_, index) => workerWire({
      entryReference: `worker-entry-${index}`,
      entryId: `worker-${index}`,
      expectedFunctionIds: [],
      verifiedFormatIds: [],
      verifiedFunctionIds: [],
    }));
    expect(decodeError(directoryWire({}, many))).toBe("boundsExceeded");
    const implementations = Array.from({ length: MAX_DIRECTORY_IMPLEMENTATIONS + 1 }, (_, index) => (
      implementationWire({ operationKey: `parquet.op.${index}` })
    ));
    expect(decodeError(directoryWire({ implementations }))).toBe("boundsExceeded");
    const diagnostics = Array.from({ length: 65 }, () => ({ code: "workerLaunchFailed", subject: "x" }));
    expect(decodeError(directoryWire({ root: { ...(directoryWire().root as WireRecord), diagnostics } }))).toBe("boundsExceeded");
    const huge = directoryWire({}, [workerWire({ displayName: "x".repeat(96) })]);
    huge.implementations = Array.from({ length: 400 }, (_, index) => implementationWire({
      operationKey: `parquet.${"k".repeat(120)}.${index}`,
    }));
    huge.root = { ...(huge.root as WireRecord), diagnostics: Array.from({ length: 64 }, () => ({ code: "workerLaunchFailed", subject: "s".repeat(96) })) };
    huge.workers = Array.from({ length: 32 }, (_, index) => workerWire({
      entryReference: `worker-entry-${index}`,
      entryId: `worker-${index}`,
      expectedFunctionIds: Array.from({ length: 512 }, (_, id) => `f${String(id).padStart(3, "0")}.${"x".repeat(88)}`),
      verifiedFunctionIds: [],
      diagnostics: Array.from({ length: 64 }, () => ({ code: "workerLaunchFailed", subject: "s".repeat(96) })),
    }));
    expect(new TextEncoder().encode(JSON.stringify(huge)).length).toBeGreaterThan(1024 * 1024);
    expect(decodeError(huge)).toBe("boundsExceeded");
  });

  test("rejects duplicate entries, duplicate operation keys and dangling implementations", () => {
    expect(decodeError(directoryWire({}, [workerWire(), workerWire({ entryId: "other" })]))).toBe("duplicateEntry");
    expect(decodeError(directoryWire({}, [workerWire(), workerWire({ entryReference: "worker-entry-other" })]))).toBe("duplicateEntry");
    expect(decodeError(directoryWire({}, [workerWire({ expectedFunctionIds: ["parquet.open", "parquet.open"] })]))).toBe("duplicateEntry");
    expect(decodeError(directoryWire({ implementations: [implementationWire(), implementationWire()] }))).toBe("duplicateImplementation");
    expect(decodeError(directoryWire({ implementations: [implementationWire({ entryReference: "worker-entry-ghost" })] }))).toBe("unknownEntryReference");
  });

  test("decodes only a stream/revision invalidation hint", () => {
    expect(decodeFormatCapabilityInvalidation({ streamId: "availability-a", revision: "7" }))
      .toEqual({ streamId: "availability-a", revision: "7" });
    for (const malformed of [null, {}, { streamId: "availability-a" }, { streamId: "availability-a", revision: 7 }, { streamId: "availability-a", revision: "7", workers: [] }]) {
      expect(() => decodeFormatCapabilityInvalidation(malformed)).toThrow(FormatCapabilityDirectoryDecodeError);
    }
    expect(compareRevisions("2", "10")).toBe(-1);
    expect(compareRevisions("10", "2")).toBe(1);
    expect(compareRevisions("18446744073709551615", "18446744073709551615")).toBe(0);
  });
});

describe("format capability directory admission", () => {
  test("admits a complete default Worker and maps its implementations by Function", () => {
    const admitted = admit(directoryWire({ implementations: [implementationWire()] }));
    expect(admitted.rootRejection).toBeNull();
    expect(admitted.workers).toHaveLength(1);
    const worker = admitted.workers[0]!;
    expect(worker.rejection).toBeNull();
    expect(worker.functionIds).toEqual([...ALL_FORMAT_FUNCTION_IDS]);
    expect(worker.formatIds).toEqual([...ALL_FORMAT_IDS]);
    expect(worker.implementations.get("parquet.query")?.[0]?.operationKey).toBe("parquet.query.v1");
    expect(admitted.ownerByFunction.get("hudi.open")).toBe(ENTRY);
    expect(admitted.ownerByFunction.size).toBe(ALL_FORMAT_FUNCTION_IDS.length);
  });

  test("fails the root scope on catalog or contract identity mismatch without touching workers", () => {
    const root = directoryWire().root as WireRecord;
    const catalog = admit(directoryWire({ root: { ...root, functionCatalogSha256: "f".repeat(64) } }));
    expect(catalog.rootRejection).toEqual({ code: "functionCatalogMismatch" });
    expect(catalog.workers[0]?.rejection).toBeNull();
    const contract = admit(directoryWire({
      root: {
        ...root,
        startupContract: {
          startupContractVersion: IDENTITY.startupContractVersion,
          startupContractDigestSha256: "f".repeat(64),
        },
      },
    }));
    expect(contract.rootRejection).toEqual({ code: "startupContractMismatch" });
  });

  test("fails one Worker scope for unknown, misowned, unexpected or unclosed declarations", () => {
    const unknown = admit(directoryWire({}, [workerWire({ expectedFunctionIds: [...ALL_FORMAT_FUNCTION_IDS, "parquet.telepathy"] })]));
    expect(unknown.workers[0]?.rejection).toEqual({ code: "unknownFunction" });
    expect(unknown.ownerByFunction.size).toBe(0);

    const parquetOnly = formatWorkerWire("parquet");
    const misowned = admit(directoryWire({}, [{ ...parquetOnly, verifiedFormatIds: ["orc"] }]));
    expect(misowned.workers[0]?.rejection).toEqual({ code: "functionOwnerMismatch" });

    const unexpected = admit(directoryWire({}, [{
      ...parquetOnly,
      expectedFunctionIds: ["parquet.recognize", "parquet.open"],
    }]));
    expect(unexpected.workers[0]?.rejection).toEqual({ code: "verifiedFunctionNotExpected" });

    const unclosed = admit(directoryWire({}, [{
      ...parquetOnly,
      expectedFunctionIds: ["parquet.open"],
      verifiedFunctionIds: ["parquet.open"],
    }]));
    expect(unclosed.workers[0]?.rejection).toEqual({ code: "incompleteFunctionClosure" });

    const unknownFormat = admit(directoryWire({}, [{ ...parquetOnly, verifiedFormatIds: ["parquet", "xlsx"] }]));
    expect(unknownFormat.workers[0]?.rejection).toEqual({ code: "unknownFormat" });
  });

  test("keeps separate providers of one Function and leaves bare ownership ambiguous", () => {
    const parquet = formatWorkerWire("parquet");
    const other = formatWorkerWire("parquet", {
      entryReference: "worker-entry-other",
      entryId: "other",
      epochReference: "worker-entry-other:1",
    });
    const orc = formatWorkerWire("orc", {
      entryReference: "worker-entry-orc",
      entryId: "orc",
      epochReference: "worker-entry-orc:1",
    });
    const admitted = admit(directoryWire({}, [parquet, other, orc]));
    expect(admitted.workers.map((worker) => worker.rejection?.code ?? null))
      .toEqual([null, null, null]);
    expect(admitted.ownersByFunction.get("parquet.open")).toEqual([ENTRY, "worker-entry-other"]);
    expect(admitted.ownerByFunction.get("parquet.open")).toBeUndefined();
    expect(admitted.ownerByFunction.get("orc.open")).toBe("worker-entry-orc");
  });

  test("cross-checks implementations against declarations, group, contract and class", () => {
    const undeclared = admit(directoryWire({ implementations: [implementationWire({ functionId: "parquet.telepathy" })] }));
    expect(undeclared.workers[0]?.rejection).toEqual({ code: "undeclaredImplementation" });
    const group = admit(directoryWire({ implementations: [implementationWire({ workerGroupId: "someone-else" })] }));
    expect(group.workers[0]?.rejection).toEqual({ code: "workerGroupMismatch" });
    const contract = admit(directoryWire({
      implementations: [implementationWire({
        operationContract: {
          ...(implementationWire().operationContract as WireRecord),
          operationContractVersion: "prisena-format-operation-contract-v1",
        },
      })],
    }));
    expect(contract.workers[0]?.rejection).toEqual({ code: "operationContractMismatch" });
    const klass = admit(directoryWire({ implementations: [implementationWire({ class: "open" })] }));
    expect(klass.workers[0]?.rejection).toEqual({ code: "operationClassMismatch" });
    const inspect = admit(directoryWire({
      implementations: [implementationWire({ functionId: "parquet.open", operationKey: "parquet.open.v1", class: "open" })],
    }));
    expect(inspect.workers[0]?.rejection).toBeNull();
    const generate = admit(directoryWire({
      implementations: [implementationWire({ functionId: "parquet.generate", operationKey: "parquet.generate.v1", class: "generation" })],
    }));
    expect(generate.workers[0]?.rejection).toBeNull();
  });

  test("keeps a checking or failed Worker's trusted expectations without verified values", () => {
    const checking = workerWire({ status: "checking", verifiedFormatIds: [], verifiedFunctionIds: [] });
    delete checking.epochReference;
    delete checking.verifiedPackageId;
    delete checking.verifiedWorkerGroupId;
    const admitted = admit(directoryWire({}, [checking]));
    expect(admitted.workers[0]?.rejection).toBeNull();
    expect(admitted.workers[0]?.functionIds).toHaveLength(ALL_FORMAT_FUNCTION_IDS.length);
    expect(admitted.ownerByFunction.get("csv.open")).toBe(ENTRY);

    const failed = admit(directoryWire({}, [failedWorkerWire("repairRequired")]));
    expect(failed.workers[0]?.entry.status).toBe("failed");
    expect(failed.workers[0]?.entry.recovery).toBe("repairRequired");
    expect(failed.workers[0]?.functionIds.length).toBe(catalogFunctionIdsForFormat("parquet").length * 0 + ALL_FORMAT_FUNCTION_IDS.length);
  });
});
