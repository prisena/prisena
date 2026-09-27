import { describe, expect, test } from "bun:test";
import {
  CAPABILITY_ROOT_STATUSES,
  FORMAT_CAPABILITY_DIRECTORY_SCHEMA_VERSION,
  FORMAT_OPERATION_CONTRACT_VERSION,
  FORMAT_PLUGIN_DIAGNOSTIC_CODES,
  FormatCapabilityDirectoryDecodeError,
  MAX_DIRECTORY_IMPLEMENTATIONS,
  MAX_DIRECTORY_WORKERS,
  OPERATION_CLASSES,
  WORKER_AVAILABILITY_STATUSES,
  WORKER_RECOVERY_STATES,
  admitFormatCapabilityDirectory,
  compareRevisions,
  decodeFormatCapabilityDirectory,
  decodeFormatCapabilityInvalidation,
  type DirectoryAdmissionPlugin,
  type FormatCapabilityDirectoryDecodeErrorCode,
} from "../src/formats/frontend";
import {
  ENTRY,
  EPOCH,
  PARQUET_FUNCTION_IDS,
  PARQUET_PROVIDER,
  directoryWire,
  failedWorkerWire,
  implementationWire,
  pluginWorkerWire,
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

function admit(wire: WireRecord, plugins?: readonly DirectoryAdmissionPlugin[]) {
  return admitFormatCapabilityDirectory(decodeFormatCapabilityDirectory(wire), plugins);
}

describe("format capability directory vocabulary", () => {
  test("mirrors the Host's v2 schema and closed enums exactly", () => {
    expect(FORMAT_CAPABILITY_DIRECTORY_SCHEMA_VERSION).toBe("prisena-format-capability-directory-v2");
    expect(FORMAT_OPERATION_CONTRACT_VERSION).toBe("prisena-format-operation-contract-v2");
    expect([...WORKER_AVAILABILITY_STATUSES]).toEqual(["notStarted", "starting", "ready", "failed", "stopping"]);
    expect([...WORKER_RECOVERY_STATES]).toEqual(["none", "cleanupPending", "retryable", "repairRequired"]);
    expect([...CAPABILITY_ROOT_STATUSES]).toEqual(["ready", "failed", "stopping"]);
    expect([...OPERATION_CLASSES]).toEqual([
      "open", "retainedProjection", "liveRead", "engineExecution", "generation", "control",
    ]);
    expect([...FORMAT_PLUGIN_DIAGNOSTIC_CODES]).toEqual([
      "invalidIdentifier", "descriptionBoundsExceeded", "missingWorkerArtifact", "platformMismatch",
      "functionOwnerMismatch", "functionNotProvided", "incompleteFunctionClosure", "invalidRecognitionRule",
      "recognitionBoundsExceeded", "missingRecognitionRule", "workerLaunchFailed", "workerHelloTimeout",
      "workerProtocolFailure", "workerIdentityMismatch", "workerShutdownFailure",
    ]);
  });
});

describe("format capability directory decoder", () => {
  test("decodes one exact snapshot into frozen values and keeps Host order", () => {
    const second = pluginWorkerWire("parquet-second", "prisena.plugin.parquet-second.v1", [], {
      entryReference: "worker-entry-second",
      status: "notStarted",
    });
    delete second.epochReference;
    delete second.verifiedWorkerGroupId;
    second.verifiedFormatIds = [];
    const directory = decodeFormatCapabilityDirectory(directoryWire(
      { implementations: [implementationWire()] },
      [workerWire(), second],
    ));
    expect(directory.streamId).toBe("availability-test");
    expect(directory.revision).toBe("1");
    expect(directory.root).toEqual({ status: "ready", diagnostics: [] });
    expect(directory.workers.map((worker) => worker.entryReference)).toEqual([ENTRY, "worker-entry-second"]);
    expect(directory.workers.map((worker) => worker.pluginId)).toEqual(["parquet", "parquet-second"]);
    expect(directory.workers[0]?.epochReference).toBe(EPOCH);
    // Absent on the wire, absent in the decoded entry.
    expect(directory.workers[1]?.epochReference).toBeUndefined();
    expect(directory.workers[1]?.verifiedWorkerGroupId).toBeUndefined();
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
    const withoutPlugin = workerWire();
    delete withoutPlugin.pluginId;
    expect(decodeError(directoryWire({}, [withoutPlugin]))).toBe("invalidEnvelope");
    expect(decodeError(directoryWire({ schemaVersion: "prisena-format-capability-directory-v1" }))).toBe("schemaMismatch");
  });

  test("rejects every field the v2 directory retired", () => {
    const root = directoryWire().root as WireRecord;
    expect(decodeError(directoryWire({ root: { ...root, functionCatalogSha256: "a".repeat(64) } }))).toBe("unknownField");
    expect(decodeError(directoryWire({ root: { ...root, startupContract: {
      startupContractVersion: "prisena-format-plugin-startup-contract-v1",
      startupContractDigestSha256: "a".repeat(64),
    } } }))).toBe("unknownField");
    expect(decodeError(directoryWire({}, [workerWire({ launchPolicy: "lazy" })]))).toBe("unknownField");
    expect(decodeError(directoryWire({}, [workerWire({ verifiedPackageId: "prisena.default-worker" })]))).toBe("unknownField");
    expect(decodeError(directoryWire({ implementations: [implementationWire({ requestSchemaSha256: "d".repeat(64) })] }))).toBe("unknownField");
    expect(decodeError(directoryWire({ implementations: [implementationWire({ responseSchemaSha256: "e".repeat(64) })] }))).toBe("unknownField");
  });

  test("rejects unsafe references, identifiers, digests, revisions and display names", () => {
    expect(decodeError(directoryWire({ streamId: "../availability" }))).toBe("invalidReference");
    expect(decodeError(directoryWire({ revision: "01" }))).toBe("invalidRevision");
    expect(decodeError(directoryWire({ revision: "18446744073709551616" }))).toBe("invalidRevision");
    expect(decodeError(directoryWire({}, [workerWire({ stateRevision: "-1" })]))).toBe("invalidRevision");
    expect(decodeError(directoryWire({}, [workerWire({ entryReference: "worker entry" })]))).toBe("invalidReference");
    expect(decodeError(directoryWire({}, [workerWire({ entryId: "bad/id" })]))).toBe("invalidIdentifier");
    expect(decodeError(directoryWire({}, [workerWire({ pluginId: "Parquet" })]))).toBe("invalidIdentifier");
    expect(decodeError(directoryWire({}, [workerWire({ pluginId: "parquet--second" })]))).toBe("invalidIdentifier");
    expect(decodeError(directoryWire({}, [workerWire({ displayName: "Worker\u0007" })]))).toBe("invalidIdentifier");
    expect(decodeError(directoryWire({}, [workerWire({ displayName: "x".repeat(97) })]))).toBe("invalidIdentifier");
    expect(decodeError(directoryWire({ implementations: [implementationWire({ operationKey: "Parquet.Query" })] }))).toBe("invalidIdentifier");
    expect(decodeError(directoryWire({
      implementations: [implementationWire({
        operationContract: { ...(implementationWire().operationContract as WireRecord), protobufDescriptorSha256: "short" },
      })],
    }))).toBe("invalidIdentity");
    // 96 characters, but 192 UTF-8 bytes.
    expect(decodeError(directoryWire({
      implementations: [implementationWire({
        operationContract: { ...(implementationWire().operationContract as WireRecord), operationContractVersion: "é".repeat(96) },
      })],
    }))).toBe("invalidIdentity");
    expect(decodeError(directoryWire({}, [workerWire({ displayName: "é".repeat(49) })]))).toBe("invalidIdentifier");
  });

  test("accepts camelCase format prefixes in Function identifiers and operation keys", () => {
    const probe = pluginWorkerWire("csv-probe", "prisena.plugin.csv-probe.v1", ["csvProbe.open", "csvProbe.recognize"], {
      entryReference: "worker-entry-probe",
      verifiedFormatIds: ["csvProbe"],
    });
    const directory = decodeFormatCapabilityDirectory(directoryWire({
      implementations: [implementationWire({
        entryReference: "worker-entry-probe", workerGroupId: "prisena.plugin.csv-probe.v1",
        functionId: "csvProbe.open", operationKey: "csvProbe.open.v1", class: "open",
      })],
    }, [workerWire(), probe]));
    expect(directory.workers[1]?.expectedFunctionIds).toEqual(["csvProbe.open", "csvProbe.recognize"]);
    expect(directory.implementations[0]?.operationKey).toBe("csvProbe.open.v1");
  });

  test("accepts only the Host's enum spellings and consistent status shapes", () => {
    expect(decodeError(directoryWire({}, [workerWire({ status: "Ready" })]))).toBe("invalidStatus");
    expect(decodeError(directoryWire({}, [workerWire({ status: "checking" })]))).toBe("invalidStatus");
    expect(decodeError(directoryWire({}, [workerWire({ recovery: "retrying" })]))).toBe("invalidStatus");
    expect(decodeError(directoryWire({ root: { ...(directoryWire().root as WireRecord), status: "blocked" } }))).toBe("invalidStatus");
    expect(decodeError(directoryWire({ implementations: [implementationWire({ class: "query" })] }))).toBe("invalidStatus");
    const readyWithoutEpoch = workerWire();
    delete readyWithoutEpoch.epochReference;
    expect(decodeError(directoryWire({}, [readyWithoutEpoch]))).toBe("invalidStatus");
    expect(decodeError(directoryWire({}, [workerWire({ status: "failed", recovery: "retryable" })]))).toBe("invalidStatus");
    expect(decodeError(directoryWire({}, [workerWire({ recovery: "retryable" })]))).toBe("invalidStatus");
  });

  test("accepts exactly the fifteen Host diagnostic codes", () => {
    for (const code of FORMAT_PLUGIN_DIAGNOSTIC_CODES) {
      expect(decodeError(directoryWire({}, [workerWire({ diagnostics: [{ code, subject: "parquet" }] })]))).toBeNull();
    }
    for (const retired of [
      "inventoryUnavailable", "invalidManifest", "artifactIdentityMismatch",
      "startupContractMismatch", "functionCatalogMismatch", "packageVerificationTimeout", "diskOnFire",
    ]) {
      expect(decodeError(directoryWire({}, [workerWire({ diagnostics: [{ code: retired, subject: "x" }] })])))
        .toBe("invalidDiagnostic");
    }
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
  test("admits a compiled plugin's Worker and maps its implementations by Function", () => {
    const admitted = admit(directoryWire({ implementations: [implementationWire()] }));
    expect(admitted.workers).toHaveLength(1);
    const worker = admitted.workers[0]!;
    expect(worker.rejection).toBeNull();
    expect(worker.providerId).toBe(PARQUET_PROVIDER);
    expect<readonly string[]>(worker.functionIds).toEqual(PARQUET_FUNCTION_IDS);
    expect(worker.formatIds).toEqual(["parquet"]);
    expect(worker.implementations.get("parquet.query")?.[0]?.operationKey).toBe("parquet.query.v1");
    expect(admitted.ownerByFunction.get("parquet.open")).toBe(ENTRY);
    expect(admitted.ownerByFunction.size).toBe(PARQUET_FUNCTION_IDS.length);
  });

  test("rejects a Worker whose plugin this build does not compile, at its own scope", () => {
    const unknown = pluginWorkerWire("xlsx", "prisena.plugin.xlsx.v1", ["parquet.recognize", "parquet.open"], {
      entryReference: "worker-entry-xlsx",
    });
    const admitted = admit(directoryWire({}, [workerWire(), unknown]));
    expect(admitted.workers.map(({ rejection }) => rejection?.code ?? null)).toEqual([null, "unknownPlugin"]);
    expect(admitted.workers[1]?.providerId).toBeNull();
    expect(admitted.ownerByFunction.get("parquet.open")).toBe(ENTRY);
  });

  test("admits a Worker against the compiled plugins it is given", () => {
    const second: DirectoryAdmissionPlugin = {
      pluginId: "parquet-second", providerId: "prisena.plugin.parquet-second.v1",
      formatId: "parquet", functionIds: ["parquet.open", "parquet.recognize"],
    };
    const worker = pluginWorkerWire(second.pluginId, second.providerId, second.functionIds);
    expect(admit(directoryWire({}, [worker])).workers[0]?.rejection).toEqual({ code: "unknownPlugin" });
    const admitted = admit(directoryWire({}, [worker]), [second]);
    expect(admitted.workers[0]?.rejection).toBeNull();
    expect(admitted.workers[0]?.providerId).toBe(second.providerId);
  });

  test("fails one Worker scope for unknown, undeclared, misowned, unexpected or unclosed declarations", () => {
    const unknown = admit(directoryWire({}, [workerWire({ expectedFunctionIds: [...PARQUET_FUNCTION_IDS, "parquet.telepathy"] })]));
    expect(unknown.workers[0]?.rejection).toEqual({ code: "unknownFunction" });
    expect(unknown.ownerByFunction.size).toBe(0);

    const second: DirectoryAdmissionPlugin = {
      pluginId: "parquet-second", providerId: "prisena.plugin.parquet-second.v1",
      formatId: "parquet", functionIds: ["parquet.open", "parquet.recognize"],
    };
    const undeclared = admit(directoryWire({}, [
      pluginWorkerWire(second.pluginId, second.providerId, PARQUET_FUNCTION_IDS),
    ]), [second]);
    expect(undeclared.workers[0]?.rejection).toEqual({ code: "undeclaredFunction" });

    const misowned = admit(directoryWire({}, [workerWire({ verifiedFormatIds: [] })]));
    expect(misowned.workers[0]?.rejection).toEqual({ code: "functionOwnerMismatch" });

    const unexpected = admit(directoryWire({}, [workerWire({
      expectedFunctionIds: ["parquet.recognize", "parquet.open"],
    })]));
    expect(unexpected.workers[0]?.rejection).toEqual({ code: "verifiedFunctionNotExpected" });

    const unclosed = admit(directoryWire({}, [workerWire({
      expectedFunctionIds: ["parquet.open"],
      verifiedFunctionIds: ["parquet.open"],
    })]));
    expect(unclosed.workers[0]?.rejection).toEqual({ code: "incompleteFunctionClosure" });

    const unknownFormat = admit(directoryWire({}, [workerWire({ verifiedFormatIds: ["parquet", "xlsx"] })]));
    expect(unknownFormat.workers[0]?.rejection).toEqual({ code: "unknownFormat" });

    const otherGroup = admit(directoryWire({}, [workerWire({ verifiedWorkerGroupId: "prisena.plugin.other.v1" })]));
    expect(otherGroup.workers[0]?.rejection).toEqual({ code: "workerGroupMismatch" });
  });

  test("keeps separate providers of one Function and leaves bare ownership ambiguous", () => {
    const second: DirectoryAdmissionPlugin = {
      pluginId: "parquet-second", providerId: "prisena.plugin.parquet-second.v1",
      formatId: "parquet", functionIds: ["parquet.open", "parquet.recognize"],
    };
    const other = pluginWorkerWire(second.pluginId, second.providerId, second.functionIds, {
      entryReference: "worker-entry-other",
      epochReference: "worker-entry-other:1",
    });
    const plugins: readonly DirectoryAdmissionPlugin[] = [{
      pluginId: "parquet", providerId: PARQUET_PROVIDER, formatId: "parquet", functionIds: PARQUET_FUNCTION_IDS,
    }, second];
    const admitted = admit(directoryWire({}, [workerWire(), other]), plugins);
    expect(admitted.workers.map((worker) => worker.rejection?.code ?? null)).toEqual([null, null]);
    expect(admitted.ownersByFunction.get("parquet.open")).toEqual([ENTRY, "worker-entry-other"]);
    expect(admitted.ownerByFunction.get("parquet.open")).toBeUndefined();
    expect(admitted.ownerByFunction.get("parquet.query")).toBe(ENTRY);
  });

  test("cross-checks implementations against declarations, provider, contract and build group", () => {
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
    const misclassedGenerate = admit(directoryWire({
      implementations: [implementationWire({ functionId: "parquet.generate", operationKey: "parquet.generate.v1", class: "engineExecution" })],
    }));
    expect(misclassedGenerate.workers[0]?.rejection).toEqual({ code: "operationClassMismatch" });
  });

  test("keeps a not-started or failed Worker's compiled expectations without verified values", () => {
    const lazy = workerWire({ status: "notStarted", verifiedFormatIds: [], verifiedFunctionIds: [] });
    delete lazy.epochReference;
    delete lazy.verifiedWorkerGroupId;
    const admitted = admit(directoryWire({}, [lazy]));
    expect(admitted.workers[0]?.rejection).toBeNull();
    expect(admitted.workers[0]?.functionIds).toHaveLength(PARQUET_FUNCTION_IDS.length);
    expect(admitted.ownerByFunction.get("parquet.open")).toBe(ENTRY);

    const failed = admit(directoryWire({}, [failedWorkerWire("repairRequired")]));
    expect(failed.workers[0]?.entry.status).toBe("failed");
    expect(failed.workers[0]?.entry.recovery).toBe("repairRequired");
    expect(failed.workers[0]?.functionIds.length).toBe(PARQUET_FUNCTION_IDS.length);
  });
});
