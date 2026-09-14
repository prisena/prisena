import { describe, expect, test } from "bun:test";
import {
  ALL_FORMAT_FUNCTION_IDS,
  FORMAT_PLUGIN_STARTUP_DIAGNOSTIC_CODES,
  FormatPluginStartupDecodeError,
  decodeFormatPluginStartup,
  type ExpectedFormatPluginStartupIdentity,
  type FormatFunctionId,
} from "../src/formats/frontend";

const expected = Object.freeze({
  startupContractVersion: "prisena-format-plugin-startup-contract-v1",
  startupContractDigestSha256: "a".repeat(64),
  functionCatalogSha256: "b".repeat(64),
} satisfies ExpectedFormatPluginStartupIdentity);

function owner(functionId: FormatFunctionId): "parquet" | "paimon" {
  return functionId.startsWith("parquet.") ? "parquet" : "paimon";
}

function functions(
  decision: (functionId: FormatFunctionId) => "available" | "notSelected" = () => "available",
) {
  return ALL_FORMAT_FUNCTION_IDS.map((functionId) => ({
    functionId,
    ownerFormatId: owner(functionId),
    decision: decision(functionId),
  }));
}

function ready(
  overrides: Record<string, unknown> = {},
): Record<string, unknown> {
  return {
    status: "ready",
    snapshot: {
      startupContract: {
        startupContractVersion: expected.startupContractVersion,
        startupContractDigestSha256: expected.startupContractDigestSha256,
      },
      functionCatalogSha256: expected.functionCatalogSha256,
      functions: functions(),
    },
    ...overrides,
  };
}

function decodeError(value: unknown): FormatPluginStartupDecodeError["code"] | null {
  try {
    decodeFormatPluginStartup(value, expected);
    return null;
  } catch (error) {
    return error instanceof FormatPluginStartupDecodeError ? error.code : null;
  }
}

describe("format plugin startup decoder", () => {
  test("admits one exact complete ready snapshot and freezes the copied wire values", () => {
    const wire = ready();
    const decoded = decodeFormatPluginStartup(wire, expected);
    expect(decoded.status).toBe("ready");
    if (decoded.status !== "ready") throw new Error("ready startup");
    expect(decoded.admittedFormatFunctions.snapshot.size)
      .toBe(ALL_FORMAT_FUNCTION_IDS.length);
    expect(decoded.admittedFormatFunctions.decision("paimon.query").decision)
      .toBe("available");
    expect(Object.isFrozen(decoded)).toBe(true);
    expect(Object.isFrozen(decoded.snapshot)).toBe(true);
    expect(Object.isFrozen(decoded.snapshot.startupContract)).toBe(true);
    expect(Object.isFrozen(decoded.snapshot.functions)).toBe(true);
    expect(Object.isFrozen(decoded.snapshot.functions[0])).toBe(true);

    const rawFunctions = (wire.snapshot as { functions: Array<{ decision: string }> }).functions;
    rawFunctions[0]!.decision = "notSelected";
    expect(decoded.snapshot.functions[0]!.decision).toBe("available");
  });

  test("admits an exact recognize-only selection without inventing omitted functions", () => {
    const wire = ready();
    const snapshot = wire.snapshot as { functions: ReturnType<typeof functions> };
    snapshot.functions = functions((functionId) => (
      functionId === "parquet.recognize" ? "available" : "notSelected"
    ));
    const decoded = decodeFormatPluginStartup(wire, expected);
    expect(decoded.status).toBe("ready");
    if (decoded.status !== "ready") throw new Error("ready startup");
    expect(decoded.admittedFormatFunctions.decision("parquet.recognize").decision)
      .toBe("available");
    expect(decoded.admittedFormatFunctions.decision("parquet.open").decision)
      .toBe("notSelected");
    expect(decoded.snapshot.functions).toHaveLength(ALL_FORMAT_FUNCTION_IDS.length);
  });

  test("keeps blocked diagnostics separate from an admitted function registry", () => {
    const decoded = decodeFormatPluginStartup({
      status: "blocked",
      diagnostics: [
        { code: "artifactIdentityMismatch", subject: "parquet-worker" },
      ],
    }, expected);
    expect(decoded).toEqual({
      status: "blocked",
      diagnostics: [
        { code: "artifactIdentityMismatch", subject: "parquet-worker" },
      ],
    });
    expect("admittedFormatFunctions" in decoded).toBe(false);
    if (decoded.status !== "blocked") throw new Error("blocked startup");
    expect(Object.isFrozen(decoded)).toBe(true);
    expect(Object.isFrozen(decoded.diagnostics)).toBe(true);
    expect(Object.isFrozen(decoded.diagnostics[0])).toBe(true);
  });

  test("accepts exactly the diagnostic code union shared with the native contract", () => {
    for (const code of FORMAT_PLUGIN_STARTUP_DIAGNOSTIC_CODES) {
      const decoded = decodeFormatPluginStartup({
        status: "blocked",
        diagnostics: [{ code, subject: "inventory.json" }],
      }, expected);
      expect(decoded.status).toBe("blocked");
    }
    expect(decodeError({
      status: "blocked",
      diagnostics: [{ code: "futureDiagnostic", subject: "inventory.json" }],
    })).toBe("invalidDiagnostic");
  });

  test("rejects unknown fields and statuses at every startup wire layer", () => {
    expect(decodeError({ ...ready(), fallback: true })).toBe("unknownField");
    expect(decodeError({ status: "recovering", diagnostics: [] })).toBe("invalidStatus");

    const snapshotField = ready();
    (snapshotField.snapshot as Record<string, unknown>).worker = "renderer-selected";
    expect(decodeError(snapshotField)).toBe("unknownField");

    const startupContractField = ready();
    const startupContract = (startupContractField.snapshot as {
      startupContract: Record<string, unknown>;
    }).startupContract;
    startupContract.compatible = true;
    expect(decodeError(startupContractField)).toBe("unknownField");

    const functionField = ready();
    const first = (functionField.snapshot as {
      functions: Array<Record<string, unknown>>;
    }).functions[0]!;
    first.command = "open_any_path";
    expect(decodeError(functionField)).toBe("unknownField");

    expect(decodeError({
      status: "blocked",
      diagnostics: [{ code: "invalidInventory", subject: "inventory", detail: "raw" }],
    })).toBe("unknownField");
  });

  test("rejects identity drift and every non-lowercase 64-hex digest", () => {
    for (const invalid of ["a".repeat(63), "A".repeat(64), "g".repeat(64)]) {
      const wire = ready();
      (wire.snapshot as {
        startupContract: { startupContractDigestSha256: string };
      }).startupContract.startupContractDigestSha256 = invalid;
      expect(decodeError(wire)).toBe("invalidIdentity");
    }

    const wrongContract = ready();
    (wrongContract.snapshot as {
      startupContract: { startupContractVersion: string };
    }).startupContract.startupContractVersion = "prisena-format-plugin-startup-contract-v2";
    expect(decodeError(wrongContract)).toBe("identityMismatch");

    const wrongCatalog = ready();
    (wrongCatalog.snapshot as { functionCatalogSha256: string })
      .functionCatalogSha256 = "c".repeat(64);
    expect(decodeError(wrongCatalog)).toBe("identityMismatch");
  });

  test("rejects unknown, duplicate, missing, misowned, and invalid function records", () => {
    const unknown = ready();
    (unknown.snapshot as { functions: Array<{ functionId: string }> })
      .functions[0]!.functionId = "parquet.telepathy";
    expect(decodeError(unknown)).toBe("unknownFunction");

    const duplicate = ready();
    const duplicateFunctions = (duplicate.snapshot as {
      functions: Array<{ functionId: string; ownerFormatId: string }>;
    }).functions;
    duplicateFunctions[1] = { ...duplicateFunctions[0]! };
    expect(decodeError(duplicate)).toBe("duplicateFunction");

    const missing = ready();
    (missing.snapshot as { functions: unknown[] }).functions.pop();
    expect(decodeError(missing)).toBe("missingFunction");

    const misowned = ready();
    (misowned.snapshot as { functions: Array<{ ownerFormatId: string }> })
      .functions[0]!.ownerFormatId = "paimon";
    expect(decodeError(misowned)).toBe("functionOwnerMismatch");

    const invalidDecision = ready();
    (invalidDecision.snapshot as { functions: Array<{ decision: string }> })
      .functions[0]!.decision = "notProvided";
    expect(decodeError(invalidDecision)).toBe("invalidDecision");
  });

  test("delegates available dependency closure validation to the frontend registry", () => {
    const wire = ready();
    const snapshot = wire.snapshot as { functions: ReturnType<typeof functions> };
    snapshot.functions = functions((functionId) => (
      functionId === "parquet.open" ? "available" : "notSelected"
    ));
    expect(decodeError(wire)).toBe("incompleteFunctionClosure");
  });

  test("enforces function, diagnostic, and safe-subject bounds before presentation", () => {
    const tooManyFunctions = ready();
    (tooManyFunctions.snapshot as { functions: unknown[] }).functions = Array(513).fill({
      functionId: "parquet.recognize",
      ownerFormatId: "parquet",
      decision: "available",
    });
    expect(decodeError(tooManyFunctions)).toBe("boundsExceeded");

    expect(decodeError({ status: "blocked", diagnostics: [] })).toBe("boundsExceeded");
    expect(decodeError({
      status: "blocked",
      diagnostics: Array(65).fill({ code: "invalidInventory", subject: "inventory" }),
    })).toBe("boundsExceeded");
    expect(decodeError({
      status: "blocked",
      diagnostics: [{ code: "futureDiagnostic", subject: "inventory" }],
    })).toBe("invalidDiagnostic");
    expect(decodeError({
      status: "blocked",
      diagnostics: [{ code: "invalidInventory", subject: "x".repeat(97) }],
    })).toBe("invalidDiagnostic");
    for (const subject of [
      "worker<script>",
      "workers/parquet",
      "..",
      "worker..old",
      "line\nbreak",
    ]) {
      expect(decodeError({
        status: "blocked",
        diagnostics: [{ code: "invalidInventory", subject }],
      })).toBe("invalidDiagnostic");
    }
  });
});
