import {
  ALL_FORMAT_FUNCTION_IDS,
  admitFormatFrontends,
} from "./registry";
import { FORMAT_PLUGIN_STARTUP_DIAGNOSTIC_CODES } from "../../../src-tauri/resources/format-plugins/formatPluginStartup.generated";
import {
  FormatFrontendError,
  type AdmittedFormatFunctions,
  type FormatFunctionDecision,
  type FormatFunctionId,
  type ManagedFormatTargetKind,
} from "./types";

const MAX_STARTUP_FUNCTIONS = 512;
const MAX_STARTUP_DIAGNOSTICS = 64;
const MAX_DIAGNOSTIC_SUBJECT_BYTES = 96;
const MAX_CONTRACT_VERSION_BYTES = 96;
const MAX_EXPECTED_STARTUP_IDENTITIES = 8;

const KNOWN_FUNCTIONS = new Set<string>(ALL_FORMAT_FUNCTION_IDS);
const OWNER_FORMAT_ID = Object.freeze({
  parquetFile: "parquet",
  paimonTable: "paimon",
} as const satisfies Record<ManagedFormatTargetKind, string>);

/** Exact camelCase wire spellings generated from Rust's closed enum schema. */
export { FORMAT_PLUGIN_STARTUP_DIAGNOSTIC_CODES } from "../../../src-tauri/resources/format-plugins/formatPluginStartup.generated";

export type FormatPluginStartupDiagnosticCode =
  (typeof FORMAT_PLUGIN_STARTUP_DIAGNOSTIC_CODES)[number];

const KNOWN_DIAGNOSTIC_CODES = new Set<string>(
  FORMAT_PLUGIN_STARTUP_DIAGNOSTIC_CODES,
);

export interface ExpectedFormatPluginStartupIdentity {
  readonly startupContractVersion: string;
  readonly startupContractDigestSha256: string;
  readonly functionCatalogSha256: string;
}

export interface FormatPluginStartupContractIdentity {
  readonly startupContractVersion: string;
  readonly startupContractDigestSha256: string;
}

export interface FormatPluginStartupFunctionDecision {
  readonly functionId: FormatFunctionId;
  readonly ownerFormatId: "parquet" | "paimon";
  readonly decision: FormatFunctionDecision;
}

export interface FormatPluginStartupSnapshot {
  readonly startupContract: FormatPluginStartupContractIdentity;
  readonly functionCatalogSha256: string;
  readonly functions: readonly FormatPluginStartupFunctionDecision[];
}

export interface FormatPluginStartupDiagnostic {
  readonly code: FormatPluginStartupDiagnosticCode;
  readonly subject: string;
}

export interface ReadyFormatPluginStartup {
  readonly status: "ready";
  readonly snapshot: FormatPluginStartupSnapshot;
  readonly admittedFormatFunctions: AdmittedFormatFunctions;
}

export interface BlockedFormatPluginStartup {
  readonly status: "blocked";
  readonly diagnostics: readonly FormatPluginStartupDiagnostic[];
}

export type FormatPluginStartup =
  | ReadyFormatPluginStartup
  | BlockedFormatPluginStartup;

export type FormatPluginStartupDecodeErrorCode =
  | "invalidExpectedIdentity"
  | "invalidEnvelope"
  | "unknownField"
  | "invalidStatus"
  | "invalidIdentity"
  | "identityMismatch"
  | "boundsExceeded"
  | "unknownFunction"
  | "duplicateFunction"
  | "missingFunction"
  | "functionOwnerMismatch"
  | "invalidDecision"
  | "incompleteFunctionClosure"
  | "invalidDiagnostic";

export class FormatPluginStartupDecodeError extends Error {
  readonly code: FormatPluginStartupDecodeErrorCode;

  constructor(code: FormatPluginStartupDecodeErrorCode, message: string) {
    super(message);
    this.name = "FormatPluginStartupDecodeError";
    this.code = code;
    Object.freeze(this);
  }
}

/**
 * Decode the one process-owned startup result before a frontend realm renders.
 * A blocked inventory never becomes an all-notSelected registry: package
 * failure and deliberate selection are different states.
 */
export function decodeFormatPluginStartup(
  value: unknown,
  expected: ExpectedFormatPluginStartupIdentity | readonly ExpectedFormatPluginStartupIdentity[],
): FormatPluginStartup {
  const expectedIdentities = validateExpectedIdentities(expected);
  const envelope = plainRecord(value, "startup result");
  if (!Object.hasOwn(envelope, "status")) {
    throw new FormatPluginStartupDecodeError(
      "invalidEnvelope",
      "Format plugin startup result omits its status",
    );
  }
  if (envelope.status === "ready") return decodeReady(envelope, expectedIdentities);
  if (envelope.status === "blocked") return decodeBlocked(envelope);
  throw new FormatPluginStartupDecodeError(
    "invalidStatus",
    "Format plugin startup returned an unknown status",
  );
}

function decodeReady(
  envelope: Readonly<Record<string, unknown>>,
  expected: readonly ExpectedFormatPluginStartupIdentity[],
): ReadyFormatPluginStartup {
  requireExactFields(envelope, "ready startup result", ["status", "snapshot"]);
  const rawSnapshot = strictRecord(envelope.snapshot, "startup snapshot", [
    "startupContract",
    "functionCatalogSha256",
    "functions",
  ]);
  const rawStartupContract = strictRecord(
    rawSnapshot.startupContract,
    "startup contract",
    [
      "startupContractVersion",
      "startupContractDigestSha256",
    ],
  );
  const startupContractVersion = boundedText(
    rawStartupContract.startupContractVersion,
    MAX_CONTRACT_VERSION_BYTES,
    "startup contract version",
    "invalidIdentity",
  );
  const startupContractDigestSha256 = digest(
    rawStartupContract.startupContractDigestSha256,
    "startup contract digest",
  );
  const functionCatalogSha256 = digest(
    rawSnapshot.functionCatalogSha256,
    "startup function catalog digest",
  );
  if (!expected.some((identity) => (
    startupContractVersion === identity.startupContractVersion
    && startupContractDigestSha256 === identity.startupContractDigestSha256
    && functionCatalogSha256 === identity.functionCatalogSha256
  ))) {
    throw new FormatPluginStartupDecodeError(
      "identityMismatch",
      "Format plugin startup identity does not match this frontend",
    );
  }

  if (!Array.isArray(rawSnapshot.functions)) {
    throw new FormatPluginStartupDecodeError(
      "invalidEnvelope",
      "Format plugin startup functions must be an array",
    );
  }
  if (rawSnapshot.functions.length > MAX_STARTUP_FUNCTIONS) {
    throw new FormatPluginStartupDecodeError(
      "boundsExceeded",
      "Format plugin startup functions exceed the fixed bound",
    );
  }

  const seen = new Set<FormatFunctionId>();
  const functions = rawSnapshot.functions.map((rawFunction) => {
    const functionValue = strictRecord(rawFunction, "startup function", [
      "functionId",
      "ownerFormatId",
      "decision",
    ]);
    if (
      typeof functionValue.functionId !== "string"
      || !KNOWN_FUNCTIONS.has(functionValue.functionId)
    ) {
      throw new FormatPluginStartupDecodeError(
        "unknownFunction",
        "Format plugin startup names an unknown function",
      );
    }
    const functionId = functionValue.functionId as FormatFunctionId;
    if (seen.has(functionId)) {
      throw new FormatPluginStartupDecodeError(
        "duplicateFunction",
        "Format plugin startup repeats a function",
      );
    }
    seen.add(functionId);

    const owner = expectedOwnerFormatId(functionId);
    if (functionValue.ownerFormatId !== owner) {
      throw new FormatPluginStartupDecodeError(
        "functionOwnerMismatch",
        "Format plugin startup assigns a function to the wrong format",
      );
    }
    if (
      functionValue.decision !== "available"
      && functionValue.decision !== "notSelected"
    ) {
      throw new FormatPluginStartupDecodeError(
        "invalidDecision",
        "Format plugin startup returned an unknown function decision",
      );
    }
    return Object.freeze({
      functionId,
      ownerFormatId: owner,
      decision: functionValue.decision,
    });
  });

  if (
    functions.length !== ALL_FORMAT_FUNCTION_IDS.length
    || ALL_FORMAT_FUNCTION_IDS.some((functionId) => !seen.has(functionId))
  ) {
    throw new FormatPluginStartupDecodeError(
      "missingFunction",
      "Format plugin startup omitted a known function",
    );
  }

  let admittedFormatFunctions: AdmittedFormatFunctions;
  try {
    admittedFormatFunctions = admitFormatFrontends(functions.map((entry) => ({
      id: entry.functionId,
      decision: entry.decision,
    })));
  } catch (error) {
    if (
      error instanceof FormatFrontendError
      && error.code === "incompleteFunctionClosure"
    ) {
      throw new FormatPluginStartupDecodeError(
        "incompleteFunctionClosure",
        "Format plugin startup returned an incomplete function closure",
      );
    }
    throw error;
  }

  const snapshot = Object.freeze({
    startupContract: Object.freeze({
      startupContractVersion,
      startupContractDigestSha256,
    }),
    functionCatalogSha256,
    functions: Object.freeze(functions),
  });
  return Object.freeze({ status: "ready", snapshot, admittedFormatFunctions });
}

function decodeBlocked(
  envelope: Readonly<Record<string, unknown>>,
): BlockedFormatPluginStartup {
  requireExactFields(envelope, "blocked startup result", ["status", "diagnostics"]);
  if (!Array.isArray(envelope.diagnostics)) {
    throw new FormatPluginStartupDecodeError(
      "invalidEnvelope",
      "Blocked format plugin startup diagnostics must be an array",
    );
  }
  if (
    envelope.diagnostics.length === 0
    || envelope.diagnostics.length > MAX_STARTUP_DIAGNOSTICS
  ) {
    throw new FormatPluginStartupDecodeError(
      "boundsExceeded",
      "Blocked format plugin startup diagnostics violate the fixed bound",
    );
  }
  const diagnostics = envelope.diagnostics.map((rawDiagnostic) => {
    const diagnostic = strictRecord(rawDiagnostic, "startup diagnostic", [
      "code",
      "subject",
    ]);
    const code = diagnosticCode(diagnostic.code);
    const subject = diagnosticSubject(diagnostic.subject);
    return Object.freeze({ code, subject });
  });
  return Object.freeze({
    status: "blocked",
    diagnostics: Object.freeze(diagnostics),
  });
}

function validateExpectedIdentities(
  expected: ExpectedFormatPluginStartupIdentity | readonly ExpectedFormatPluginStartupIdentity[],
): readonly ExpectedFormatPluginStartupIdentity[] {
  const identities = Array.isArray(expected) ? expected : [expected];
  if (
    identities.length === 0
    || identities.length > MAX_EXPECTED_STARTUP_IDENTITIES
  ) {
    throw new FormatPluginStartupDecodeError(
      "invalidExpectedIdentity",
      "Expected format plugin startup identities violate the fixed bound",
    );
  }
  const seen = new Set<string>();
  for (const identity of identities) {
    try {
      if (
        typeof identity !== "object"
        || identity === null
        || Array.isArray(identity)
      ) {
        throw new FormatPluginStartupDecodeError(
          "invalidExpectedIdentity",
          "Expected format plugin startup identity is not an object",
        );
      }
      const version = boundedText(
        identity.startupContractVersion,
        MAX_CONTRACT_VERSION_BYTES,
        "expected contract version",
        "invalidExpectedIdentity",
      );
      const contract = digest(
        identity.startupContractDigestSha256,
        "expected startup contract digest",
      );
      const catalog = digest(
        identity.functionCatalogSha256,
        "expected function catalog digest",
      );
      const key = `${version}:${contract}:${catalog}`;
      if (seen.has(key)) {
        throw new FormatPluginStartupDecodeError(
          "invalidExpectedIdentity",
          "Expected format plugin startup identities contain a duplicate",
        );
      }
      seen.add(key);
    } catch (error) {
      if (
        error instanceof FormatPluginStartupDecodeError
        && error.code !== "invalidExpectedIdentity"
      ) {
        throw new FormatPluginStartupDecodeError(
          "invalidExpectedIdentity",
          "Expected format plugin startup identity is invalid",
        );
      }
      throw error;
    }
  }
  return identities;
}

function expectedOwnerFormatId(
  functionId: FormatFunctionId,
): "parquet" | "paimon" {
  const targetKind = functionId.startsWith("parquet.")
    ? "parquetFile"
    : "paimonTable";
  return OWNER_FORMAT_ID[targetKind];
}

function strictRecord(
  value: unknown,
  label: string,
  requiredFields: readonly string[],
): Readonly<Record<string, unknown>> {
  const record = plainRecord(value, label);
  requireExactFields(record, label, requiredFields);
  return record;
}

function plainRecord(
  value: unknown,
  label: string,
): Readonly<Record<string, unknown>> {
  if (
    typeof value !== "object"
    || value === null
    || Array.isArray(value)
    || (Object.getPrototypeOf(value) !== Object.prototype
      && Object.getPrototypeOf(value) !== null)
  ) {
    throw new FormatPluginStartupDecodeError(
      "invalidEnvelope",
      `${label} must be a plain object`,
    );
  }
  return value as Readonly<Record<string, unknown>>;
}

function requireExactFields(
  record: Readonly<Record<string, unknown>>,
  label: string,
  requiredFields: readonly string[],
): void {
  const expected = new Set(requiredFields);
  for (const key of Object.keys(record)) {
    if (!expected.has(key)) {
      throw new FormatPluginStartupDecodeError(
        "unknownField",
        `${label} contains an unknown field`,
      );
    }
  }
  if (requiredFields.some((field) => !Object.hasOwn(record, field))) {
    throw new FormatPluginStartupDecodeError(
      "invalidEnvelope",
      `${label} omits a required field`,
    );
  }
}

function digest(value: unknown, label: string): string {
  if (typeof value !== "string" || !/^[0-9a-f]{64}$/.test(value)) {
    throw new FormatPluginStartupDecodeError(
      "invalidIdentity",
      `${label} is not a lowercase SHA-256 value`,
    );
  }
  return value;
}

function diagnosticCode(value: unknown): FormatPluginStartupDiagnosticCode {
  if (typeof value !== "string" || !KNOWN_DIAGNOSTIC_CODES.has(value)) {
    throw new FormatPluginStartupDecodeError(
      "invalidDiagnostic",
      "Format plugin startup returned an unknown diagnostic code",
    );
  }
  return value as FormatPluginStartupDiagnosticCode;
}

function diagnosticSubject(value: unknown): string {
  const subject = boundedText(
    value,
    MAX_DIAGNOSTIC_SUBJECT_BYTES,
    "startup diagnostic subject",
    "invalidDiagnostic",
  );
  if (
    !/^[A-Za-z0-9][A-Za-z0-9._+-]{0,95}$/.test(subject)
    || subject.includes("..")
  ) {
    throw new FormatPluginStartupDecodeError(
      "invalidDiagnostic",
      "Startup diagnostic subject is not a safe stable identifier",
    );
  }
  return subject;
}

function boundedText(
  value: unknown,
  maxBytes: number,
  label: string,
  code: FormatPluginStartupDecodeErrorCode,
): string {
  if (
    typeof value !== "string"
    || value.length === 0
    || new TextEncoder().encode(value).length > maxBytes
  ) {
    throw new FormatPluginStartupDecodeError(code, `${label} violates its fixed bound`);
  }
  return value;
}
