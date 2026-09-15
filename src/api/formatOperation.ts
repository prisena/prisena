import { invoke } from "@tauri-apps/api/core";

const MAX_PRIVATE_PAYLOAD_BYTES = 8 * 1024 * 1024;
const MAX_PROGRESS_UPDATES = 128;
const OPERATION_KEY = /^[a-z][a-z0-9._-]{0,127}$/;

export type FormatOperationTarget =
  | { kind: "process" }
  | { kind: "opening"; openRequestId: string }
  | { kind: "session"; sessionId: string }
  | { kind: "generation"; generationId: string };

export type FormatOperationDisposition =
  | "complete"
  | "prepared"
  | "runPublished";

export interface FormatOperationProgress {
  phase: string;
  completed: string;
  total?: string;
}

export interface FormatOperationAccounting {
  sourceRequestedBytes: string;
  sourceCompletedBytes: string;
  workingReservedBytes: string;
  retainedReservedBytes: string;
  outputCompletedBytes: string;
  hostRequests: number;
  openReservations: number;
}

export interface FormatOperationResult<T> {
  disposition: FormatOperationDisposition;
  payload?: T;
  progress: readonly FormatOperationProgress[];
  accounting: FormatOperationAccounting;
  runId?: string;
}

export interface PublishedFormatSession<T> {
  sessionId: string;
  payload: T;
  accounting: FormatOperationAccounting;
}

export type FormatOperationTransport = <T>(
  command: string,
  args: Record<string, unknown>,
) => Promise<T>;

export async function dispatchFormatOperation<T>(
  operationKey: string,
  target: FormatOperationTarget,
  privatePayload: unknown,
  decode: (value: unknown) => T,
  transport: FormatOperationTransport = invoke,
): Promise<FormatOperationResult<T>> {
  if (!OPERATION_KEY.test(operationKey)) {
    throw new Error("Format operation key is invalid");
  }
  validateTarget(target);
  const privatePayloadJson = JSON.stringify(privatePayload);
  if (
    privatePayloadJson === undefined
    || new TextEncoder().encode(privatePayloadJson).byteLength
      > MAX_PRIVATE_PAYLOAD_BYTES
  ) {
    throw new Error("Format operation private payload exceeds its fixed bound");
  }
  const raw = await transport<unknown>("dispatch_format_operation", {
    request: { operationKey, target, privatePayloadJson },
  });
  const envelope = exactRecord(raw, "format operation response", [
    "disposition",
    "privatePayloadJson",
    "progress",
    "accounting",
    "runId",
  ], ["privatePayloadJson", "runId"]);
  const disposition = dispositionValue(envelope.disposition);
  const progress = progressValue(envelope.progress);
  const accounting = accountingValue(envelope.accounting);
  const runId = optionalId(envelope.runId, "runId");
  if ((disposition === "runPublished") !== (runId !== undefined)) {
    throw new Error("Format operation Run identity does not match its disposition");
  }
  const privateJson = optionalString(
    envelope.privatePayloadJson,
    "privatePayloadJson",
  );
  if ((disposition === "prepared") !== (privateJson === undefined)) {
    throw new Error("Prepared format operation exposed a private result prematurely");
  }
  let payload: T | undefined;
  try {
    payload = privateJson === undefined
      ? undefined
      : decode(JSON.parse(privateJson));
  } catch (error) {
    if (runId !== undefined) {
      try {
        if (!await discardFormatRun(runId, transport)) {
          throw new Error("Native Run was not retained for cleanup");
        }
      } catch (cleanupError) {
        throw new AggregateError(
          [error, cleanupError],
          "Format operation decoder failed and Run cleanup did not complete",
        );
      }
    }
    throw error;
  }
  return Object.freeze({ disposition, payload, progress, accounting, runId });
}

export async function commitFormatOpen<T>(
  openRequestId: string,
  decode: (value: unknown) => T,
  transport: FormatOperationTransport = invoke,
): Promise<PublishedFormatSession<T>> {
  id(openRequestId, "openRequestId");
  let payload: T;
  try {
    const raw = await transport<unknown>("read_prepared_format_open", {
      openRequestId,
    });
    const prepared = exactRecord(raw, "prepared format Open", [
      "privatePayloadJson",
    ]);
    const privatePayloadJson = optionalString(
      prepared.privatePayloadJson,
      "privatePayloadJson",
    );
    if (privatePayloadJson === undefined) {
      throw new Error("Prepared format Open has no private payload");
    }
    payload = decode(JSON.parse(privatePayloadJson));
  } catch (error) {
    try {
      if (!await abortFormatOpen(openRequestId, transport)) {
        throw new Error("Native Open candidate was not retained for cleanup");
      }
    } catch (cleanupError) {
      throw new AggregateError(
        [error, cleanupError],
        "Format Open decoder failed and candidate cleanup did not complete",
      );
    }
    throw error;
  }
  const raw = await transport<unknown>("commit_format_open", { openRequestId });
  const envelope = exactRecord(raw, "format Open publication", [
    "sessionId",
    "accounting",
  ]);
  return Object.freeze({
    sessionId: id(envelope.sessionId, "sessionId"),
    payload,
    accounting: accountingValue(envelope.accounting),
  });
}

export async function abortFormatOpen(
  openRequestId: string,
  transport: FormatOperationTransport = invoke,
): Promise<boolean> {
  id(openRequestId, "openRequestId");
  return booleanResult(
    await transport<unknown>("abort_format_open", { openRequestId }),
    "Open abort",
  );
}

export async function closeFormatSession(
  sessionId: string,
  transport: FormatOperationTransport = invoke,
): Promise<boolean> {
  id(sessionId, "sessionId");
  return booleanResult(
    await transport<unknown>("close_format_session", { sessionId }),
    "Session close",
  );
}

export async function discardFormatRun(
  runId: string,
  transport: FormatOperationTransport = invoke,
): Promise<boolean> {
  id(runId, "runId");
  return booleanResult(
    await transport<unknown>("discard_format_run", { runId }),
    "Run discard",
  );
}

export async function closeFormatGeneration(
  generationId: string,
  transport: FormatOperationTransport = invoke,
): Promise<boolean> {
  id(generationId, "generationId");
  return booleanResult(
    await transport<unknown>("close_format_generation", { generationId }),
    "Generation close",
  );
}

function validateTarget(target: FormatOperationTarget): void {
  const value = target as unknown as Record<string, unknown>;
  if (
    target.kind !== "process"
    && target.kind !== "opening"
    && target.kind !== "session"
    && target.kind !== "generation"
  ) {
    throw new Error("Format operation target kind is invalid");
  }
  const fields = target.kind === "process"
    ? ["kind"]
    : target.kind === "opening"
      ? ["kind", "openRequestId"]
      : target.kind === "session"
        ? ["kind", "sessionId"]
        : ["kind", "generationId"];
  if (Object.keys(value).sort().join("\0") !== [...fields].sort().join("\0")) {
    throw new Error("Format operation target has unknown fields");
  }
  if (target.kind === "opening") id(target.openRequestId, "openRequestId");
  if (target.kind === "session") id(target.sessionId, "sessionId");
  if (target.kind === "generation") id(target.generationId, "generationId");
}

function dispositionValue(value: unknown): FormatOperationDisposition {
  if (value === "complete" || value === "prepared" || value === "runPublished") {
    return value;
  }
  throw new Error("Format operation disposition is invalid");
}

function progressValue(value: unknown): readonly FormatOperationProgress[] {
  if (!Array.isArray(value) || value.length > MAX_PROGRESS_UPDATES) {
    throw new Error("Format operation progress exceeds its fixed bound");
  }
  return Object.freeze(value.map((item) => {
    const progress = exactRecord(item, "format operation progress", [
      "phase",
      "completed",
      "total",
    ], ["total"]);
    const completed = decimal(progress.completed, "completed");
    const total = progress.total === undefined || progress.total === null
      ? undefined
      : decimal(progress.total, "total");
    if (total !== undefined && BigInt(completed) > BigInt(total)) {
      throw new Error("Format operation progress exceeds its total");
    }
    return Object.freeze({
      phase: id(progress.phase, "phase"),
      completed,
      ...(total === undefined ? {} : { total }),
    });
  }));
}

function accountingValue(value: unknown): FormatOperationAccounting {
  const accounting = exactRecord(value, "format operation accounting", [
    "sourceRequestedBytes",
    "sourceCompletedBytes",
    "workingReservedBytes",
    "retainedReservedBytes",
    "outputCompletedBytes",
    "hostRequests",
    "openReservations",
  ]);
  const sourceRequestedBytes = decimal(
    accounting.sourceRequestedBytes,
    "sourceRequestedBytes",
  );
  const sourceCompletedBytes = decimal(
    accounting.sourceCompletedBytes,
    "sourceCompletedBytes",
  );
  if (BigInt(sourceCompletedBytes) > BigInt(sourceRequestedBytes)) {
    throw new Error("Format operation completed more source bytes than requested");
  }
  return Object.freeze({
    sourceRequestedBytes,
    sourceCompletedBytes,
    workingReservedBytes: decimal(
      accounting.workingReservedBytes,
      "workingReservedBytes",
    ),
    retainedReservedBytes: decimal(
      accounting.retainedReservedBytes,
      "retainedReservedBytes",
    ),
    outputCompletedBytes: decimal(
      accounting.outputCompletedBytes,
      "outputCompletedBytes",
    ),
    hostRequests: boundedInteger(accounting.hostRequests, "hostRequests", 128),
    openReservations: boundedInteger(
      accounting.openReservations,
      "openReservations",
      128,
    ),
  });
}

function exactRecord(
  value: unknown,
  subject: string,
  fields: readonly string[],
  optional: readonly string[] = [],
): Record<string, unknown> {
  if (value === null || typeof value !== "object" || Array.isArray(value)) {
    throw new Error(`${subject} is not an object`);
  }
  const record = value as Record<string, unknown>;
  const allowed = new Set(fields);
  if (Object.keys(record).some((field) => !allowed.has(field))) {
    throw new Error(`${subject} has unknown fields`);
  }
  const optionalSet = new Set(optional);
  if (fields.some((field) => !optionalSet.has(field) && !(field in record))) {
    throw new Error(`${subject} is incomplete`);
  }
  return record;
}

function id(value: unknown, subject: string): string {
  if (
    typeof value !== "string"
    || value.length === 0
    || value.length > 96
    || !/^[A-Za-z0-9._+-]+$/.test(value)
    || value.includes("..")
  ) {
    throw new Error(`Format operation ${subject} is invalid`);
  }
  return value;
}

function optionalId(value: unknown, subject: string): string | undefined {
  return value === undefined ? undefined : id(value, subject);
}

function optionalString(value: unknown, subject: string): string | undefined {
  if (value === undefined) return undefined;
  if (typeof value !== "string") {
    throw new Error(`Format operation ${subject} is invalid`);
  }
  if (new TextEncoder().encode(value).byteLength > MAX_PRIVATE_PAYLOAD_BYTES) {
    throw new Error(`Format operation ${subject} exceeds its fixed bound`);
  }
  return value;
}

function decimal(value: unknown, subject: string): string {
  if (
    typeof value !== "string"
    || !/^(0|[1-9][0-9]*)$/.test(value)
    || value.length > 20
  ) {
    throw new Error(`Format operation ${subject} is not an exact decimal`);
  }
  return value;
}

function boundedInteger(value: unknown, subject: string, maximum: number): number {
  if (!Number.isSafeInteger(value) || (value as number) < 0 || (value as number) > maximum) {
    throw new Error(`Format operation ${subject} is outside its fixed bound`);
  }
  return value as number;
}

function booleanResult(value: unknown, subject: string): boolean {
  if (typeof value !== "boolean") {
    throw new Error(`Format operation ${subject} result is invalid`);
  }
  return value;
}
