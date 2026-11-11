import { Channel, invoke } from "@tauri-apps/api/core";
import { en } from "../i18n/en";
import type {
  OperationDiagnosticV1,
  FormatAckDisposition,
  FormatDispatchRequest,
  FormatDispatchResponse,
  HdfsReaderTestPhase,
  HdfsReaderTestEvidence,
  HdfsReaderTestWithheldAckCode,
  HdfsReaderTestWithheldAckRejection,
  FormatGenerationRequest,
  FormatJobEvent,
  FormatJobEvidenceChunkEnvelope,
  FormatJobIdRequest,
  FormatJobProgressState,
  FormatJobReceipt,
  FormatJobResultEnvelope,
  FormatJobResultRequest,
  FormatJobTarget,
  FormatJobWorkerTiming,
  FormatPayloadKind,
  FormatQueryRequest,
  GenerationResultEnvelopeV1,
  QueryRunEnvelopeV1,
  RetainedProjectionEnvelope,
  RetainedProjectionRequest,
  SelectedGenerationDestination,
} from "../generated/wire/types";
import {
  validateSelectedHostError,
  validateHdfsReaderTestWithheldAckRejection,
  validateFormatDispatchResponse,
  validateFormatJobEvent,
  validateFormatJobEvidenceChunkEnvelope,
  validateFormatJobReceipt,
  validateFormatJobResultEnvelope,
  validateRetainedProjectionEnvelope,
} from "../generated/wire/validators";
import { utf8ByteLength, validateWire, WireValidationError, type WireValidator } from "./wire";
import {
  measurePluginPerformance,
  observePluginPerformance,
  pluginPerformanceNow,
  recordPluginPerformanceDuration,
  safePluginPerformanceCode,
  type PluginPerformanceContext,
  type PluginPayloadPerformance,
} from "./pluginPerformance";
import { beginNativePluginFramePerformance } from "./pluginFramePerformance";

/**
 * The Worker Job protocol of the single default host (ADR-0142, ADR-0155
 * decision 7).
 *
 * Every format-owned read travels one of two ways: a synchronous retained
 * projection, or a Job. A Job is dispatched with a Tauri Channel on which
 * the Host pushes its events in order (`submitted`, `progress` when its
 * reading changes, then exactly one of `completed`, `failed` or `canceled`);
 * the Host follows the Job itself, so nothing here polls. A completed Job's
 * result is fetched once as one framed raw response,
 * `[u32 BE envelope length][JSON envelope][private payload]`, then
 * acknowledged or discarded; a retained projection answers with the same
 * framing. Cancellation stays a command.
 *
 * A Query Run's result has two parts (ADR-0181 decision 2): its Results
 * frame, then one Run Evidence segment fetched by ordinal in fixed 1 MiB
 * chunks, each exactly once and in order, after which one acknowledgement
 * settles both (`claimFormatJobSegmentedResult`). A result that states no
 * segment — its Worker's staged evidence admitted none of it — has only its
 * Results to fetch. A failed or canceled Query whose terminal event states
 * `resultAvailable` leaves an evidence-only result: an empty Results frame
 * and its segment. Nothing refetches a chunk; a chunk that cannot be
 * delivered ends the delivery.
 *
 * Nothing here knows a format: private requests are JSON objects the caller
 * builds, private JSON results are parsed from their UTF-8 bytes, and tabular
 * results (Query Runs and `rows` windows) stay binary frames for
 * `./tabularPayload`. The host-minted identities (Job ids, Session Handles,
 * source references) are strings the frontend never constructs. Every Host
 * reply, envelope and event is proven by the validator generated from its
 * Rust type (`prisena-core`'s `host_api`); what remains here are the payload
 * byte bounds and the cross-field rules a schema cannot state.
 */

/** The host bound on one private payload in either direction. */
export const MAX_PRIVATE_PAYLOAD_BYTES = 64 * 1024 * 1024;
/** The fixed length of every Run Evidence chunk but a segment's last (ADR-0181 decision 2). */
export const EVIDENCE_CHUNK_BYTES = 1024 * 1024;
/** The Host's bound on the JSON envelope of one framed response. */
export const MAX_FRAME_ENVELOPE_BYTES = 1024 * 1024;
const WIRE_ID = /^[a-z][a-z0-9._-]{0,95}$/;
const OPERATION_KEY = /^[a-z][a-z0-9._-]{0,127}$/;

export type {
  FormatAckDisposition,
  FormatDispatchResponse,
  FormatJobEvent,
  FormatJobProgressState,
  FormatJobReceipt,
  FormatJobTarget,
  FormatPayloadKind,
  HostSessionAttachment as FormatSessionAttachment,
  PublishedGeneratedOutput,
  PublishedGenerationBinding,
  WorkerPresentationBinding as WorkerPresentationBindingWire,
} from "../generated/wire/types";

/** A plugin-private request object, sent as a nested JSON object. */
export type FormatPrivatePayload = FormatDispatchRequest["privatePayload"];

/** A Job state as its events state it: a progress state or a terminal outcome. */
export type FormatJobState = FormatJobProgressState | "succeeded" | "failed" | "canceled";

/** The latest reading of one Job, folded from its events. */
export interface FormatJobReading {
  readonly state: FormatJobState;
  readonly phase?: string;
  readonly completed?: string;
  readonly total?: string;
  readonly currentTable?: string;
  readonly currentFormat?: string;
  readonly acknowledgedRows?: number;
  readonly completedOutputs?: number;
  readonly totalOutputs?: number;
  /** The Worker's or the Host's fixed code of a failed Job. */
  readonly failureCode?: string;
}

export interface FormatJobResult {
  /** Host-verified worker-local identity; private evidence retains this original ID. */
  workerJobId: string;
  /** The Worker's private result, parsed from its UTF-8 JSON bytes. */
  privatePayload: unknown;
  /** Exact UTF-8 bytes observed before JSON parsing; not a heap measurement. */
  encodedPayloadBytes: number;
  publishesSession: boolean;
  queryRun?: QueryRunEnvelopeV1;
  generationResult?: GenerationResultEnvelopeV1;
}

/** One binary private result (a tabular frame) and its host envelope. */
export interface FormatJobBinaryResult {
  /** Host-verified worker-local identity; private evidence retains this original ID. */
  workerJobId: string;
  /** The exact private result bytes, received without any re-encoding. */
  payload: Uint8Array;
  /** Exact encoded size stated by the host envelope and matched by `payload`. */
  encodedPayloadBytes: number;
  publishesSession: boolean;
  queryRun?: QueryRunEnvelopeV1;
  generationResult?: GenerationResultEnvelopeV1;
}

export interface FormatGenerationDispatch {
  workerGroupId?: string;
  operationKey: string;
  generationId: string;
  destination: SelectedGenerationDestination;
  directoryName: string;
  privatePayload: FormatPrivatePayload;
}

export type FormatOperationTransport = <T>(
  command: string,
  args?: Record<string, unknown>,
) => Promise<T>;

/**
 * The part of a Tauri `Channel` the Job client uses. A Tauri Channel delivers
 * the Host's messages in the order they were sent; a test supplies a plain
 * object and calls `onmessage` itself.
 */
export interface FormatJobChannel {
  onmessage: (message: unknown) => void;
}

/** Makes the Channel one dispatch receives its Job's events on. */
export type FormatJobChannelFactory = () => FormatJobChannel;

/** The native factory: one Tauri IPC Channel per dispatch. */
export const tauriJobChannel: FormatJobChannelFactory = () => new Channel<unknown>();

const RESOURCE_FAILURE_MESSAGES = new Map<string, string>([
  ["queryExecutionBudgetExceeded", en["operationFailure.queryExecutionBudgetExceeded"]],
  ["queryResourcePolicyDraining", en["operationFailure.queryResourcePolicyDraining"]],
  ["queryMemoryOvercommitted", en["operationFailure.queryMemoryOvercommitted"]],
  ["queryMemoryExhausted", en["operationFailure.queryMemoryExhausted"]],
]);

/** A Job that ended without a claimable result, named by the fixed code the Host pushed. */
export class FormatJobFailure extends Error {
  readonly summary: string;
  readonly jobId: string;
  readonly state: FormatJobState;
  readonly code: string | null;
  readonly subject: string | null;
  readonly diagnostic: OperationDiagnosticV1 | undefined;
  readonly detailOmitted: boolean;
  /** A failed or canceled Query left its partial Run Evidence to claim or discard (ADR-0181). */
  readonly resultAvailable: boolean;
  constructor(jobId: string, state: FormatJobState, code: string | null, subject: string | null = null,
    diagnostic?: OperationDiagnosticV1, detailOmitted = false, resultAvailable = false) {
    const summary = state === "canceled" ? "The Worker Job was canceled"
      : code === null ? "The Worker Job failed"
      : RESOURCE_FAILURE_MESSAGES.get(code) ?? `The Worker Job failed: ${code}${subject === null ? "" : ` (${subject})`}`;
    super(state === "canceled" || code === null ? summary : failureMessage(summary, diagnostic, detailOmitted));
    this.summary = summary;
    this.name = "FormatJobFailure";
    this.jobId = jobId;
    this.state = state;
    this.code = code;
    this.subject = subject;
    this.diagnostic = diagnostic;
    this.detailOmitted = detailOmitted;
    this.resultAvailable = resultAvailable;
  }
}

/** The failure a `failed` or `canceled` terminal event states, as `runFormatJob` rejects with it. */
export function formatJobFailureOf(event: Extract<FormatJobEvent, { kind: "failed" | "canceled" }>): FormatJobFailure {
  return event.kind === "failed"
    ? new FormatJobFailure(event.jobId, "failed", event.code, event.subject ?? null,
      event.diagnostic, event.detailOmitted, event.resultAvailable === true)
    : new FormatJobFailure(event.jobId, "canceled", null, null, undefined, false, event.resultAvailable === true);
}

const MAX_OPERATION_DIAGNOSTIC_BYTES = 2 * 1024;
function checkDiagnostic(diagnostic: OperationDiagnosticV1 | undefined, omitted: boolean | undefined): void {
  if (diagnostic && (omitted || utf8ByteLength(diagnostic.message) > MAX_OPERATION_DIAGNOSTIC_BYTES)) {
    throw new WireValidationError("Operation failure", "diagnostic disagrees with its byte bound or omission");
  }
}
function failureMessage(summary: string, diagnostic?: OperationDiagnosticV1, omitted = false): string {
  return diagnostic
    ? `${summary}\n${diagnostic.message}${diagnostic.truncated ? `\n${en["operationFailure.diagnosticTruncated"]}` : ""}`
    : omitted ? `${summary}\n${en["operationFailure.detailOmitted"]}` : summary;
}

/**
 * Turn a host rejection into a sentence. Host errors arrive as JSON
 * `{"code","subject"}` strings or bare fixed codes; anything else is kept as
 * it came, so a transport failure still names itself.
 */
export function formatHostErrorMessage(error: unknown): string {
  const text = typeof error === "string"
    ? error
    : error instanceof Error
      ? error.message
      : null;
  if (text === null) return "The native command failed";
  if (text.trimStart().startsWith("{")) {
    try {
      const parsed = validateWire(JSON.parse(text), validateSelectedHostError, "Host error", {
        check: (value) => { if (value.operationFailure) checkDiagnostic(value.operationFailure.diagnostic, value.operationFailure.detailOmitted); },
      });
      const failure = parsed.operationFailure;
      return failure
        ? failureMessage(RESOURCE_FAILURE_MESSAGES.get(failure.code) ?? `${failure.code} (${failure.subject})`, failure.diagnostic, failure.detailOmitted)
        : `${parsed.code} (${parsed.subject})`;
    } catch {
      // An invalid structured failure is not evidence; do not echo arbitrary
      // rejected JSON or bypass the generated diagnostic bounds here.
      return en["operationFailure.invalidNativeError"];
    }
  }
  return text;
}

async function hostCommand<T>(
  transport: FormatOperationTransport,
  command: string,
  args?: Record<string, unknown>,
): Promise<T> {
  try {
    return await transport<T>(command, args);
  } catch (error) {
    throw new Error(formatHostErrorMessage(error), { cause: error });
  }
}

/** A private request must be a JSON object whose encoding fits the host bound. */
function privateRequest(privatePayload: FormatPrivatePayload): FormatPrivatePayload {
  if (typeof privatePayload !== "object" || privatePayload === null || Array.isArray(privatePayload)) {
    throw new Error("Format operation private payload is not a JSON object");
  }
  const encoded = JSON.stringify(privatePayload);
  if (encoded === undefined || utf8ByteLength(encoded) > MAX_PRIVATE_PAYLOAD_BYTES) {
    throw new Error("Format operation private payload exceeds its fixed bound");
  }
  return privatePayload;
}

function validateTarget(target: FormatJobTarget): void {
  const value = target as unknown as Record<string, unknown>;
  const fields = target.kind === "opening"
    ? ["kind", "openRequestId"]
    : target.kind === "session"
      ? ["kind", "sessionHandle"]
      : target.kind === "generation"
        ? ["kind", "generationId"]
        : null;
  if (fields === null) throw new Error("Format operation target kind is invalid");
  if (Object.keys(value).sort().join("\0") !== [...fields].sort().join("\0")) {
    throw new Error("Format operation target has unknown fields");
  }
  if (target.kind === "opening") wireId(target.openRequestId, "openRequestId");
  if (target.kind === "session") id(target.sessionHandle, "sessionHandle");
  if (target.kind === "generation") wireId(target.generationId, "generationId");
}

/** Dispatch one Job; its events arrive on `channel`. */
export async function dispatchFormatOperation(
  operationKey: string,
  target: FormatJobTarget,
  privatePayload: FormatPrivatePayload,
  channel: FormatJobChannel,
  transport: FormatOperationTransport = invoke,
  readerTestPhase?: HdfsReaderTestPhase,
  withholdDispatchAck = false,
): Promise<FormatDispatchResponse> {
  operationKeyValue(operationKey);
  validateTarget(target);
  return dispatchResponse(await hostCommand(transport, "dispatch_format_operation", {
    request: {
      operationKey,
      target,
      privatePayload: privateRequest(privatePayload),
      ...(readerTestPhase === undefined ? {} : { readerTestBarrier: readerTestPhase }),
      ...(withholdDispatchAck ? { readerTestWithholdDispatchAck: true } : {}),
    } satisfies FormatDispatchRequest,
    onEvent: channel,
  }));
}

/** Dispatch one Query of a Session's own Function; its events arrive on `channel`. */
export async function dispatchFormatQuery(
  functionId: string,
  sessionHandle: string,
  privatePayload: FormatPrivatePayload,
  channel: FormatJobChannel,
  transport: FormatOperationTransport = invoke,
): Promise<FormatDispatchResponse> {
  wireId(functionId, "functionId");
  id(sessionHandle, "sessionHandle");
  return dispatchResponse(await hostCommand(transport, "dispatch_format_query", {
    request: {
      functionId,
      sessionHandle,
      privatePayload: privateRequest(privatePayload),
    } satisfies FormatQueryRequest,
    onEvent: channel,
  }));
}

/** Dispatch one generation; its events arrive on `channel`. */
export async function dispatchFormatGeneration(
  dispatch: FormatGenerationDispatch,
  channel: FormatJobChannel,
  transport: FormatOperationTransport = invoke,
): Promise<FormatDispatchResponse> {
  operationKeyValue(dispatch.operationKey);
  wireId(dispatch.generationId, "generationId");
  if (!/^[A-Za-z0-9][A-Za-z0-9._-]{0,79}$/.test(dispatch.directoryName)) {
    throw new Error("Generation directory name is invalid");
  }
  return dispatchResponse(await hostCommand(transport, "dispatch_format_generation", {
    request: {
      operationKey: dispatch.operationKey,
      ...(dispatch.workerGroupId === undefined ? {} : { workerGroupId: reference(dispatch.workerGroupId, "workerGroupId") }),
      generationId: dispatch.generationId,
      destination: dispatch.destination,
      directoryName: dispatch.directoryName,
      privatePayload: privateRequest(dispatch.privatePayload),
    } satisfies FormatGenerationRequest,
    onEvent: channel,
  }));
}

export async function cancelFormatJob(
  jobId: string,
  transport: FormatOperationTransport = invoke,
  performanceContext?: PluginPerformanceContext,
): Promise<FormatAckDisposition> {
  id(jobId, "jobId");
  const startedAt = pluginPerformanceNow(performanceContext);
  try {
    const disposition = receipt(await hostCommand(transport, "cancel_format_job", {
      request: { jobId } satisfies FormatJobIdRequest,
    })).disposition;
    observePluginPerformance(performanceContext, "cancel", startedAt, { jobId, calls: 1 });
    return disposition;
  } catch (error) {
    observePluginPerformance(performanceContext, "cancel", startedAt, { jobId, calls: 1, outcome: "failed" });
    throw error;
  }
}

// ---------------------------------------------------------------------------
// Framed responses
// ---------------------------------------------------------------------------

/** One framed Host response, split but not yet validated. */
export interface FramedResponse {
  /** The parsed JSON envelope. */
  readonly envelope: unknown;
  /** The payload bytes that followed the envelope, as a view of the response. */
  readonly payload: Uint8Array;
}

function binaryBytes(value: unknown, subject: string): Uint8Array {
  if (value instanceof Uint8Array) return value;
  if (ArrayBuffer.isView(value)) {
    const view = value as ArrayBufferView;
    return new Uint8Array(view.buffer, view.byteOffset, view.byteLength);
  }
  if (Object.prototype.toString.call(value) === "[object ArrayBuffer]") {
    return new Uint8Array(value as ArrayBuffer);
  }
  throw new WireValidationError(subject, "is not a raw response");
}

/**
 * Split one raw Host response, `[u32 big-endian envelope length][UTF-8 JSON
 * envelope][payload bytes]`, which Tauri delivers as an `ArrayBuffer`. The
 * payload is a view of the same bytes; nothing is copied or re-encoded.
 */
export function splitFramedResponse(
  value: unknown,
  subject: string,
  performance?: PluginPayloadPerformance,
): FramedResponse {
  const bytes = binaryBytes(value, subject);
  if (bytes.byteLength < 4) throw new WireValidationError(subject, "has no envelope length");
  const length = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength).getUint32(0, false);
  if (length < 2 || length > MAX_FRAME_ENVELOPE_BYTES || length > bytes.byteLength - 4) {
    throw new WireValidationError(subject, "envelope length is outside its bounds");
  }
  let envelope: unknown;
  try {
    envelope = measurePluginPerformance(performance, "envelopeParse",
      () => JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes.subarray(4, 4 + length))),
      { bytes: length });
  } catch {
    throw new WireValidationError(subject, "envelope is not UTF-8 JSON");
  }
  const payload = bytes.subarray(4 + length);
  if (payload.byteLength > MAX_PRIVATE_PAYLOAD_BYTES) {
    throw new WireValidationError(subject, "payload exceeds its fixed bound");
  }
  return { envelope, payload };
}

/** A framed response whose envelope states the payload it carries. */
function framed<Envelope extends { readonly payloadKind: FormatPayloadKind; readonly payloadBytes: number }>(
  value: unknown,
  validator: WireValidator<Envelope>,
  subject: string,
  kind: FormatPayloadKind,
  performance?: PluginPayloadPerformance,
): { envelope: Envelope; payload: Uint8Array } {
  const { envelope, payload } = splitFramedResponse(value, subject, performance);
  const checked = validateWire(envelope, validator, subject, {
    check: (candidate) => {
      if (candidate.payloadKind !== kind) {
        throw new WireValidationError(subject, `carries a ${candidate.payloadKind} payload, not ${kind}`);
      }
      if (candidate.payloadBytes !== payload.byteLength) {
        throw new WireValidationError(subject, "payload length disagrees with its envelope");
      }
    },
  }, performance && { ...performance, stage: "envelopeValidate" });
  return { envelope: checked, payload };
}

function jsonPayload(payload: Uint8Array, subject: string): unknown {
  try {
    return JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(payload));
  } catch {
    throw new Error(`${subject} private payload is not UTF-8 JSON`);
  }
}

async function fetchFramedResult(
  jobId: string,
  payloadKind: FormatPayloadKind,
  transport: FormatOperationTransport,
  performanceContext?: PluginPerformanceContext,
): Promise<{ envelope: FormatJobResultEnvelope; payload: Uint8Array }> {
  id(jobId, "jobId");
  const bridgeStartedAt = pluginPerformanceNow(performanceContext);
  let raw: unknown;
  try {
    raw = await hostCommand<unknown>(transport, "fetch_format_job_result", {
      request: { jobId, payloadKind } satisfies FormatJobResultRequest,
    });
  } catch (error) {
    observePluginPerformance(performanceContext, "resultBridge", bridgeStartedAt,
      { jobId, calls: 1, outcome: "failed" });
    throw error;
  }
  observePluginPerformance(performanceContext, "resultBridge", bridgeStartedAt, { jobId, calls: 1 });
  return framed(raw, validateFormatJobResultEnvelope, "Job result", payloadKind,
    performanceContext && { context: performanceContext, jobId });
}

function resultFields(envelope: FormatJobResultEnvelope) {
  return {
    workerJobId: envelope.workerJobId,
    publishesSession: envelope.publishesSession,
    ...(envelope.queryRun === undefined ? {} : { queryRun: envelope.queryRun }),
    ...(envelope.generationResult === undefined ? {} : { generationResult: envelope.generationResult }),
  };
}

/** Fetch one succeeded Job's JSON result: one framed response, parsed once. */
export async function fetchFormatJobResult(
  jobId: string,
  transport: FormatOperationTransport = invoke,
  performanceContext?: PluginPerformanceContext,
): Promise<FormatJobResult> {
  const { envelope, payload } = await fetchFramedResult(jobId, "json", transport, performanceContext);
  const decodeStartedAt = pluginPerformanceNow(performanceContext);
  let privatePayload: unknown;
  try {
    privatePayload = jsonPayload(payload, "Job result");
  } catch (error) {
    observePluginPerformance(performanceContext, "jsonDecode", decodeStartedAt,
      { jobId, bytes: payload.byteLength, outcome: "failed" });
    throw error;
  }
  observePluginPerformance(performanceContext, "jsonDecode", decodeStartedAt,
    { jobId, bytes: payload.byteLength });
  return Object.freeze({
    ...resultFields(envelope),
    privatePayload,
    encodedPayloadBytes: payload.byteLength,
  });
}

/** Fetch one succeeded Job's binary result (a tabular frame): one framed response. */
export async function fetchFormatJobBinaryResult(
  jobId: string,
  transport: FormatOperationTransport = invoke,
  performanceContext?: PluginPerformanceContext,
): Promise<FormatJobBinaryResult> {
  const { envelope, payload } = await fetchFramedResult(jobId, "binary", transport, performanceContext);
  return Object.freeze({
    ...resultFields(envelope),
    payload,
    encodedPayloadBytes: payload.byteLength,
  });
}

export async function acknowledgeFormatJobResult(
  jobId: string,
  transport: FormatOperationTransport = invoke,
): Promise<FormatJobReceipt> {
  return settleFormatJobResult(jobId, "acknowledge_format_job_result", transport);
}

export async function discardFormatJobResult(
  jobId: string,
  transport: FormatOperationTransport = invoke,
): Promise<FormatAckDisposition> {
  return (await settleFormatJobResult(jobId, "discard_format_job_result", transport)).disposition;
}

const RESULT_SETTLEMENT_ATTEMPTS = 3;
type ResultSettlementCommand = "acknowledge_format_job_result" | "discard_format_job_result";

/**
 * Reconcile a rejected IPC call while keeping its already-decoded value local.
 * Native command refusals arrive as strings. Retry only a transport Error or
 * the Host's exact control-timeout pair, whose settlement is still uncertain.
 * Never retry other native refusals, a refusal receipt or receipt validation.
 */
async function settleFormatJobResult(
  jobId: string,
  command: ResultSettlementCommand,
  transport: FormatOperationTransport,
  onAttempt?: () => void,
): Promise<FormatJobReceipt> {
  id(jobId, "jobId");
  for (let attempt = 1; ; attempt += 1) {
    onAttempt?.();
    let raw: unknown;
    try {
      raw = await transport<unknown>(command, { request: { jobId } satisfies FormatJobIdRequest });
    } catch (error) {
      // Inspect the original rejection before hostCommand could turn a native
      // rejection string into an Error. No retry creates a new Job or fetch.
      if (settlementIsUncertain(error) && attempt < RESULT_SETTLEMENT_ATTEMPTS) continue;
      throw new Error(formatHostErrorMessage(error), { cause: error });
    }
    return receipt(raw);
  }
}

function settlementIsUncertain(error: unknown): boolean {
  if (error instanceof WireValidationError) return false;
  const message = typeof error === "string" ? error : error instanceof Error ? error.message : null;
  if (message?.trimStart().startsWith("{")) {
    try {
      const raw: unknown = JSON.parse(message);
      if (typeof raw !== "object" || raw === null || Array.isArray(raw)) return false;
      const fields = raw as Record<string, unknown>;
      return Object.keys(fields).length === 2
        && fields.code === "operationInFlight" && fields.subject === "worker-deadline";
    } catch {
      return false;
    }
  }
  // Bare native fixed codes are also refusals, including those wrapped by a
  // transport. Other string/object rejections are ambiguous: leave them alone.
  return error instanceof Error && !/^[A-Za-z][A-Za-z0-9]*$/.test(error.message);
}

/** One synchronous zero-I/O reading of a live Session's retained evidence. */
export async function projectRetainedFormatEvidence(
  operationKey: string,
  sessionHandle: string,
  privatePayload: FormatPrivatePayload,
  transport: FormatOperationTransport = invoke,
): Promise<unknown> {
  operationKeyValue(operationKey);
  id(sessionHandle, "sessionHandle");
  const raw = await hostCommand<unknown>(transport, "project_retained_format_evidence", {
    request: {
      operationKey,
      sessionHandle,
      privatePayload: privateRequest(privatePayload),
    } satisfies RetainedProjectionRequest,
  });
  const { payload } = framed<RetainedProjectionEnvelope>(
    raw, validateRetainedProjectionEnvelope, "Retained projection", "json");
  return jsonPayload(payload, "Retained projection");
}

/** Release this Window's Session Handle; `true` once the record is dropped. */
export async function closeFormatSession(
  sessionHandle: string,
  transport: FormatOperationTransport = invoke,
): Promise<boolean> {
  id(sessionHandle, "sessionHandle");
  const raw = await hostCommand<unknown>(transport, "close_format_session", { sessionHandle });
  if (typeof raw !== "boolean") throw new Error("Session close result is invalid");
  return raw;
}

// ---------------------------------------------------------------------------
// Following a Job
// ---------------------------------------------------------------------------

export interface FormatJobRunPorts {
  /** Makes the dispatch's Channel; the Tauri Channel unless a test supplies one. */
  channel?: FormatJobChannelFactory;
  /** Every Job reading the Host pushes, including the terminal one. */
  onReading?(reading: FormatJobReading): void;
  /** The Job identity, as soon as the Host names it. */
  onJob?(jobId: string): void;
  /** Explicit acceptance observer on the SAME Channel, never another dispatch. */
  readerTest?: {
    readonly phase: HdfsReaderTestEvidence["phase"];
    readonly withheldAck?: { onRejected(code: HdfsReaderTestWithheldAckCode, observation: HdfsReaderTestWithheldAckRejection): void };
    onReached(event: Extract<FormatJobEvent, { kind: "readerTestReached" }>): void;
    onEvidence?(event: Extract<FormatJobEvent, { kind: "readerTestEvidence" }>): void;
  };
  /** Opt-in local timings; never part of the public Job state. */
  performance?: PluginPerformanceContext;
}

export interface FormatJobOutcome {
  jobId: string;
  /** The terminal reading of a succeeded Job. */
  reading: FormatJobReading;
}

/**
 * Dispatch one Job with a fresh Channel and resolve on its terminal event:
 * `completed` resolves, `failed` and `canceled` reject with a
 * `FormatJobFailure`. Events may arrive before the dispatch reply, which
 * names the same Job; a refused dispatch rejects without events.
 */
export async function runFormatJob(
  dispatch: (channel: FormatJobChannel) => Promise<FormatDispatchResponse>,
  ports: FormatJobRunPorts = {},
): Promise<FormatJobOutcome> {
  // Development diagnostics alone do not start the opt-in Job frame sampler.
  const frameSample = ports.performance?.sampleJobFrames === false
    ? undefined : beginNativePluginFramePerformance(ports.performance);
  if (!frameSample) return followFormatJob(dispatch, ports);
  try {
    return await followFormatJob(dispatch, ports);
  } finally {
    frameSample.finish();
  }
}

function progressReading(event: Extract<FormatJobEvent, { kind: "progress" }>): FormatJobReading {
  const { kind: _kind, jobId: _jobId, ...reading } = event;
  return Object.freeze(reading);
}

/** What one followed Job's events have established so far. */
interface JobFollow {
  jobId: string | null;
  /** The Job the dispatch reply named, once it arrived. */
  replyJobId: string | null;
  latest: FormatJobReading | null;
  settled: boolean;
  events: number;
  /** WebView time spent validating and fanning out the events before this one. */
  handlingMs: number;
  /** When the event being handled arrived. */
  eventStartedAt: number;
  sawReading: boolean;
  sawReaderReached: boolean;
  sawReaderEvidence: boolean;
  readerEvidence: HdfsReaderTestEvidence | null;
}

async function followFormatJob(
  dispatch: (channel: FormatJobChannel) => Promise<FormatDispatchResponse>,
  ports: FormatJobRunPorts,
): Promise<FormatJobOutcome> {
  const context = ports.performance;
  const startedAt = pluginPerformanceNow(context);
  const follow: JobFollow = {
    jobId: null, replyJobId: null, latest: null, settled: false,
    events: 0, handlingMs: 0, eventStartedAt: startedAt, sawReading: false, sawReaderReached: false, sawReaderEvidence: false, readerEvidence: null,
  };
  let resolveTerminal!: (outcome: FormatJobOutcome) => void;
  let rejectTerminal!: (error: unknown) => void;
  const terminal = new Promise<FormatJobOutcome>((resolve, reject) => {
    resolveTerminal = resolve;
    rejectTerminal = reject;
  });
  // A refused dispatch never awaits its terminal event.
  terminal.catch(() => undefined);

  const record = (reading: FormatJobReading) => {
    follow.latest = reading;
    if (!follow.sawReading) {
      follow.sawReading = true;
      observePluginPerformance(context, "firstJobReading", startedAt,
        { ...(follow.jobId === null ? {} : { jobId: follow.jobId }), calls: 1 });
    }
    ports.onReading?.(reading);
  };
  const finish = (reading: FormatJobReading | null, failure?: unknown) => {
    follow.settled = true;
    const job = follow.jobId === null ? {} : { jobId: follow.jobId };
    const safeCode = safePluginPerformanceCode(reading?.failureCode);
    const handlingMs = follow.handlingMs + pluginPerformanceNow(context) - follow.eventStartedAt;
    recordPluginPerformanceDuration(context, "jobEvents", handlingMs, { ...job, calls: follow.events });
    observePluginPerformance(context, "terminalObserved", startedAt, {
      ...job,
      outcome: reading?.state === "canceled" ? "canceled"
        : reading?.state === "succeeded" ? "observed" : "failed",
      ...(safeCode === undefined ? {} : { safeCode }),
    });
    if (failure === undefined && reading !== null && follow.jobId !== null) {
      resolveTerminal({ jobId: follow.jobId, reading });
    } else {
      rejectTerminal(failure);
    }
  };
  const requireJob = (named: string) => {
    if (named !== follow.jobId) {
      throw new WireValidationError("Job event", follow.jobId === null
        ? "names a Job the Host has not submitted"
        : "does not name the submitted Job");
    }
  };
  const apply = (event: FormatJobEvent) => {
    if ((event.kind === "completed" || event.kind === "failed" || event.kind === "canceled")
      && ports.readerTest?.onEvidence !== undefined && !follow.sawReaderEvidence) {
      throw new WireValidationError("Reader test event", "terminal preceded its final descriptive evidence");
    }
    switch (event.kind) {
      case "readerTestEvidence": {
        requireJob(event.jobId);
        const expected = ports.readerTest;
        const evidence = event.evidence;
        if (expected?.onEvidence === undefined || follow.sawReaderEvidence || evidence.phase !== expected.phase) {
          throw new WireValidationError("Reader test evidence", "does not match the single armed Job and phase");
        }
        const reported = evidence.availability === "reported";
        if (reported !== (evidence.attemptPlan !== null) || reported !== (evidence.outcome !== null) || reported !== (evidence.counters !== null)
          || reported !== evidence.hostReapObserved
          || (reported && (evidence.correlation === null || evidence.connectionRevision === null || evidence.bootstrapDigest === null))
          || (!reported && evidence.observation !== null)
          || ((evidence.outcome === "failed") !== (evidence.failureCode !== null))) {
          throw new WireValidationError("Reader test evidence", "has inconsistent report availability");
        }
        follow.sawReaderEvidence = true;
        follow.readerEvidence = evidence;
        expected.onEvidence(event);
        return;
      }
      case "readerTestReached": {
        requireJob(event.jobId);
        const expected = ports.readerTest;
        if (expected === undefined || follow.sawReaderReached || event.reached.phase !== expected.phase) {
          throw new WireValidationError("Reader test event", "does not match the single armed phase");
        }
        const echo = event.reached;
        const expectsZeroRange = echo.phase === "afterInitial" || echo.phase === "c2Isolation";
        if (echo.eventOrdinal.some((byte, index) => byte !== (index === 7 ? 1 : 0))
          || expectsZeroRange !== echo.rangeOrdinal.every((byte) => byte === 0)) {
          throw new WireValidationError("Reader test event", "has an invalid reached ordinal");
        }
        follow.sawReaderReached = true;
        expected.onReached(event);
        return;
      }
      case "submitted":
        if (follow.jobId !== null || (follow.replyJobId !== null && follow.replyJobId !== event.jobId)) {
          throw new WireValidationError("Job event", "names a second submission");
        }
        follow.jobId = event.jobId;
        ports.onJob?.(event.jobId);
        return;
      case "progress":
        requireJob(event.jobId);
        if (event.completed !== undefined && event.total !== undefined
          && BigInt(event.completed) > BigInt(event.total)) {
          throw new WireValidationError("Job event", "progress exceeds its total");
        }
        record(progressReading(event));
        return;
      case "completed": {
        requireJob(event.jobId);
        forwardWorkerTiming(context, event.workerTiming);
        // The last progress reading (never a failure) with its terminal state.
        const reading: FormatJobReading = Object.freeze({ ...follow.latest, state: "succeeded" });
        record(reading);
        finish(reading);
        return;
      }
      // A Job that stops part way still did that part: the last progress
      // reading stays with its terminal state, as it does for `completed`.
      // A reading that dropped it to nothing made a generation canceled at
      // 7 of 8 outputs read as a regression the Window refused (#532).
      case "failed": {
        requireJob(event.jobId);
        forwardWorkerTiming(context, event.workerTiming);
        const reading: FormatJobReading = Object.freeze({ ...follow.latest, state: "failed", failureCode: event.code });
        record(reading);
        finish(reading, formatJobFailureOf(event));
        return;
      }
      case "canceled": {
        requireJob(event.jobId);
        const reading: FormatJobReading = Object.freeze({ ...follow.latest, state: "canceled" });
        record(reading);
        finish(reading, formatJobFailureOf(event));
      }
    }
  };

  const channel = (ports.channel ?? tauriJobChannel)();
  channel.onmessage = (message) => {
    if (follow.settled) return;
    follow.eventStartedAt = pluginPerformanceNow(context);
    try {
      follow.events += 1;
      apply(jobEvent(message));
    } catch (error) {
      if (!follow.settled) finish(null, error);
    } finally {
      follow.handlingMs += pluginPerformanceNow(context) - follow.eventStartedAt;
    }
  };

  let dispatched: FormatDispatchResponse;
  try {
    dispatched = await dispatch(channel);
    observePluginPerformance(context, "dispatch", startedAt, { calls: 1 });
  } catch (error) {
    const expected: HdfsReaderTestWithheldAckCode = "hdfsReaderTestPostSubmittedWithheldAck";
    const sourceError = error instanceof Error ? (error.cause ?? error.message) : error;
    if (ports.readerTest?.withheldAck !== undefined && typeof sourceError === "object" && sourceError !== null
      && "code" in sourceError && sourceError.code === expected) {
      const observed = validateWire(sourceError, validateHdfsReaderTestWithheldAckRejection, "Reader cleanup rejection");
      const cut = follow.readerEvidence?.withheldAckCut;
      if (follow.jobId === null || observed.jobId !== follow.jobId || !follow.sawReaderEvidence || !follow.settled
        || follow.latest === null || !["succeeded", "failed", "canceled"].includes(follow.latest.state)
        || cut === null || cut === undefined || cut.mode !== expected || !cut.nativeSubmittedObserved || !cut.originalCancelRequested
        || !observed.releasedRequestOrdinal.some((byte) => byte !== 0)
        || !observed.originalLiveAtReleasedConfirmation.admissionClosed
        || !observed.originalLiveAtReleasedConfirmation.live[0].some((byte) => byte !== 0)
        || observed.hostRunnerJoined !== null || observed.lastNativeAliasRetired !== null
        || observed.sourcePhysicalRetired !== null || observed.wholeOriginalZero !== null) {
        throw new WireValidationError("Reader cleanup rejection", "does not match the original accepted Job and native cut");
      }
      // Same Promise and actual accepted Job: descriptive native Released and
      // named original sample. No result is claimed or Session attached.
      ports.readerTest.withheldAck.onRejected(observed.code, observed);
    }
    follow.settled = true;
    observePluginPerformance(context, "dispatch", startedAt, { calls: 1, outcome: "failed" });
    throw error;
  }
  if (follow.jobId !== null && follow.jobId !== dispatched.jobId) {
    follow.settled = true;
    throw new WireValidationError("Job dispatch", "names another Job than its events");
  }
  follow.replyJobId = dispatched.jobId;
  return terminal;
}

/** Development diagnostics only: a terminal event's Worker timing never affects its Job. */
function forwardWorkerTiming(
  context: PluginPerformanceContext | undefined,
  timing: FormatJobWorkerTiming | undefined,
): void {
  if (timing === undefined || context?.workerTiming === undefined) return;
  try { context.workerTiming(timing); } catch { /* diagnostics only */ }
}

export interface ClaimedFormatJobResult<T> {
  value: T;
  receipt: FormatJobReceipt;
}

/**
 * Fetch, decode and acknowledge one succeeded Job's result. A decoder that
 * refuses the private payload discards the result so the host releases what
 * it held (a Worker Session for an Open); the refusal then propagates.
 */
export async function claimFormatJobResult<T>(
  jobId: string,
  decode: (privatePayload: unknown, result: FormatJobResult) => T,
  transport: FormatOperationTransport = invoke,
  performanceContext?: PluginPerformanceContext,
): Promise<ClaimedFormatJobResult<T>> {
  const result = await fetchFormatJobResult(jobId, transport, performanceContext);
  return claimFetched(jobId, result, (value) => decode(value.privatePayload, value),
    transport, performanceContext);
}

/** The binary counterpart of `claimFormatJobResult` for tabular frames. */
export async function claimFormatJobBinaryResult<T>(
  jobId: string,
  decode: (payload: Uint8Array, result: FormatJobBinaryResult) => T,
  transport: FormatOperationTransport = invoke,
  performanceContext?: PluginPerformanceContext,
): Promise<ClaimedFormatJobResult<T>> {
  const result = await fetchFormatJobBinaryResult(jobId, transport, performanceContext);
  return claimFetched(jobId, result, (value) => decode(value.payload, value),
    transport, performanceContext);
}

async function claimFetched<R, T>(
  jobId: string,
  result: R,
  decode: (result: R) => T,
  transport: FormatOperationTransport,
  performanceContext?: PluginPerformanceContext,
): Promise<ClaimedFormatJobResult<T>> {
  let value: T;
  const decodeStartedAt = pluginPerformanceNow(performanceContext);
  try {
    value = decode(result);
    observePluginPerformance(performanceContext, "pluginDecode", decodeStartedAt, { jobId });
  } catch (error) {
    observePluginPerformance(performanceContext, "pluginDecode", decodeStartedAt,
      { jobId, outcome: "failed" });
    try {
      await discardFormatJobResult(jobId, transport);
    } catch (cleanupError) {
      throw new AggregateError(
        [error, cleanupError],
        "Format decoder failed and the Job result could not be discarded",
      );
    }
    throw error;
  }
  const ackStartedAt = pluginPerformanceNow(performanceContext);
  let acknowledgement: FormatJobReceipt;
  let ackCalls = 0;
  try {
    acknowledgement = await settleFormatJobResult(jobId, "acknowledge_format_job_result", transport, () => { ackCalls += 1; });
    if (acknowledgement.disposition !== "claimed" && acknowledgement.disposition !== "alreadyApplied") {
      throw new Error(`The Job result was not claimed (${acknowledgement.disposition})`);
    }
  } catch (error) {
    observePluginPerformance(performanceContext, "ack", ackStartedAt,
      { jobId, calls: ackCalls, outcome: "failed" });
    throw error;
  }
  observePluginPerformance(performanceContext, "ack", ackStartedAt, { jobId, calls: ackCalls });
  return { value, receipt: acknowledgement };
}

// ---------------------------------------------------------------------------
// Results and their Run Evidence segment (ADR-0181)
// ---------------------------------------------------------------------------

/**
 * Fetch chunk `ordinal` of a fetched result's evidence segment: one framed
 * raw response, never retried (ADR-0155 decision 7). Its envelope must echo
 * the ordinal and offset, name the result's Worker Job and carry exactly the
 * bytes the segment's geometry gives that chunk; the last chunk alone is
 * final. Its bytes follow no record or UTF-8 boundary.
 */
export async function fetchFormatJobEvidenceChunk(
  jobId: string,
  ordinal: number,
  expected: { readonly workerJobId: string; readonly bytes: number; readonly final: boolean },
  transport: FormatOperationTransport = invoke,
): Promise<Uint8Array> {
  id(jobId, "jobId");
  const raw = await hostCommand<unknown>(transport, "fetch_format_job_result", {
    request: { jobId, payloadKind: "binary", evidenceChunk: ordinal } satisfies FormatJobResultRequest,
  });
  const { envelope, payload } = framed<FormatJobEvidenceChunkEnvelope>(
    raw, validateFormatJobEvidenceChunkEnvelope, "Evidence chunk", "binary");
  if (envelope.ordinal !== ordinal || envelope.offset !== ordinal * EVIDENCE_CHUNK_BYTES
    || envelope.workerJobId !== expected.workerJobId || envelope.payloadBytes !== expected.bytes
    || envelope.finalChunk !== expected.final) {
    throw new WireValidationError("Evidence chunk", "disagrees with the segment its result states");
  }
  return payload;
}

/** Why a segment's delivery stopped before it ended. */
export type FormatEvidenceInterruption =
  /** The Host refused a chunk; `code` is its fixed code, when it named one. */
  | { readonly kind: "refused"; readonly code: string | null }
  /** A chunk, or the segment it completed, failed validation. */
  | { readonly kind: "invalid" }
  /** The caller stopped the delivery and keeps what arrived (a reader's cancel). */
  | { readonly kind: "stopped" };

/** Where a claim feeds one segment, and what it makes of it. */
export interface FormatEvidenceSink<E> {
  /**
   * The segment's byte length and chunk count, as the result states them:
   * both 0 when the result states no segment, which leaves nothing to
   * fetch.
   */
  readonly bytes: number;
  readonly chunks: number;
  /** The next chunk, in ordinal order; a throw refuses it. */
  chunk(bytes: Uint8Array, ordinal: number): void;
  /** The whole segment, once its last chunk arrived; a throw refuses it. */
  complete(): E;
  /** What arrived before delivery stopped; never throws. */
  interrupted(why: FormatEvidenceInterruption): E;
}

/**
 * How a caller stops a segment's delivery: keep what arrived and settle it,
 * or release the Job, fetching nothing more and installing nothing — not
 * even the Results.
 */
export type FormatEvidenceStop = "keep" | "release";

export interface FormatSegmentedClaim<T, E> {
  /**
   * Whether a Results frame precedes the segment: a succeeded Job's. A
   * failed or canceled Job's evidence-only result has an empty one.
   */
  readonly results: boolean;
  /** Prove and decode the fetched result; a refusal discards it and propagates. */
  decode(result: FormatJobBinaryResult): T;
  /** The decoded result's segment sink; never throws. */
  evidence(decoded: T, result: FormatJobBinaryResult): FormatEvidenceSink<E>;
  /** Asked before the claim starts and before every chunk. */
  stopped?(): FormatEvidenceStop | null;
  /**
   * The point of no return, once the result decoded: from here the claim
   * resolves unless the caller releases the Job or the result's
   * acknowledgement is refused for any reason but its Worker's loss.
   */
  onDelivering?(): void;
}

export interface ClaimedFormatSegmentedResult<T, E> {
  readonly value: T;
  readonly evidence: E;
  /** Every chunk arrived and the segment completed. */
  readonly delivered: boolean;
  /**
   * The acknowledgement's receipt; `null` only when the Worker was lost
   * before it confirmed (ADR-0181 decision 5, #654 Q5).
   */
  readonly receipt: FormatJobReceipt | null;
}

/**
 * Claim a terminal Job's two-part result (ADR-0181 decisions 2 and 5): fetch
 * its result once, decode it, then every chunk of its evidence segment once,
 * in ordinal order, then settle both with one acknowledgement — or with one
 * discard when the caller released the Job. A result whose decoding fails is
 * discarded and the refusal propagates, as every claim's does (ADR-0163).
 * Once it decoded, a chunk refused, expired or invalid, or a reader's stop,
 * ends the delivery and the sink keeps what arrived. The acknowledgement
 * still decides, as ADR-0163 requires: a refusal or a disposition that does
 * not confirm fails the claim (a revoked source fences late results), except
 * where the Worker was lost before it confirmed — refused as
 * `workerEpochFailed`, or answered `unavailable` after this delivery met that
 * refusal — when the claim resolves without a receipt (#654 Q5). Nothing here
 * retries a fetch, and nothing reads a Query field: the segment's geometry
 * comes from the sink.
 *
 * `null`: the caller released the Job, before the claim or during it; the
 * result was discarded and nothing it holds is returned.
 */
export async function claimFormatJobSegmentedResult<T, E>(
  jobId: string,
  claim: FormatSegmentedClaim<T, E>,
  transport: FormatOperationTransport = invoke,
  performanceContext?: PluginPerformanceContext,
): Promise<ClaimedFormatSegmentedResult<T, E> | null> {
  if (claim.stopped?.() === "release") {
    await settleQuietly(jobId, "discard_format_job_result", transport);
    return null;
  }
  const result = await fetchFormatJobBinaryResult(jobId, transport, performanceContext);
  const decodeStartedAt = pluginPerformanceNow(performanceContext);
  let value: T;
  try {
    if ((result.encodedPayloadBytes > 0) !== claim.results) {
      throw new WireValidationError("Job result", "Results frame disagrees with the Job's terminal state");
    }
    value = claim.decode(result);
    observePluginPerformance(performanceContext, "pluginDecode", decodeStartedAt, { jobId });
  } catch (error) {
    observePluginPerformance(performanceContext, "pluginDecode", decodeStartedAt, { jobId, outcome: "failed" });
    try {
      await discardFormatJobResult(jobId, transport);
    } catch (cleanupError) {
      throw new AggregateError(
        [error, cleanupError],
        "Format decoder failed and the Job result could not be discarded",
      );
    }
    throw error;
  }
  claim.onDelivering?.();
  const sink = claim.evidence(value, result);
  // No byte and no chunk: the result states no segment, and nothing is
  // fetched before the acknowledgement settles the Results alone.
  const geometry = sink.bytes > 0
    ? sink.chunks === Math.ceil(sink.bytes / EVIDENCE_CHUNK_BYTES)
    : sink.bytes === 0 && sink.chunks === 0;
  let why: FormatEvidenceInterruption | null = Number.isSafeInteger(sink.bytes) && geometry ? null : { kind: "invalid" };
  let released = false;
  for (let ordinal = 0; why === null && ordinal < sink.chunks; ordinal += 1) {
    const stop = claim.stopped?.() ?? null;
    if (stop !== null) {
      why = { kind: "stopped" };
      released = stop === "release";
      break;
    }
    const final = ordinal === sink.chunks - 1;
    let bytes: Uint8Array;
    try {
      bytes = await fetchFormatJobEvidenceChunk(jobId, ordinal, {
        workerJobId: result.workerJobId,
        bytes: final ? sink.bytes - ordinal * EVIDENCE_CHUNK_BYTES : EVIDENCE_CHUNK_BYTES,
        final,
      }, transport);
    } catch (error) {
      why = error instanceof WireValidationError ? { kind: "invalid" } : { kind: "refused", code: hostRefusalCode(error) };
      break;
    }
    try {
      sink.chunk(bytes, ordinal);
    } catch {
      why = { kind: "invalid" };
    }
  }
  // A stop that came while the last chunk was in flight still stops the
  // delivery: a cancel during delivery keeps no metrics (ADR-0181 decision 5).
  if (why === null) {
    const stop = claim.stopped?.() ?? null;
    if (stop !== null) {
      why = { kind: "stopped" };
      released = stop === "release";
    }
  }
  // A released Job is discarded, and nothing of it is returned (#654 D9).
  if (released || claim.stopped?.() === "release") {
    await settleQuietly(jobId, "discard_format_job_result", transport);
    return null;
  }
  let evidence: E | undefined;
  if (why === null) {
    try {
      evidence = sink.complete();
    } catch {
      why = { kind: "invalid" };
    }
  }
  if (why !== null) evidence = sink.interrupted(why);
  // One acknowledgement settles the Results and the segment, and it still
  // decides whether they install (ADR-0163). Only a Worker lost before it
  // confirmed lets the claim resolve without a receipt (ADR-0181 decision 5,
  // #654 Q5): its Host refuses the acknowledgement as `workerEpochFailed`,
  // or, having forgotten the Job, answers `unavailable` once this delivery
  // met that refusal.
  const ackStartedAt = pluginPerformanceNow(performanceContext);
  let ackCalls = 0;
  let acknowledged: FormatJobReceipt | null = null;
  let refusal: unknown = null;
  try {
    acknowledged = await settleFormatJobResult(jobId, "acknowledge_format_job_result", transport, () => { ackCalls += 1; });
  } catch (error) {
    refusal = error;
  }
  const confirmed = acknowledged?.disposition === "claimed" || acknowledged?.disposition === "alreadyApplied";
  const workerLost = refusal !== null
    ? hostRefusalCode(refusal) === "workerEpochFailed"
    : acknowledged?.disposition === "unavailable" && why?.kind === "refused" && why.code === "workerEpochFailed";
  observePluginPerformance(performanceContext, "ack", ackStartedAt,
    { jobId, calls: ackCalls, ...(confirmed ? {} : { outcome: "failed" as const }) });
  if (!confirmed && !workerLost) {
    throw refusal ?? new Error(`The Job result was not claimed (${acknowledged?.disposition ?? "unspecified"})`);
  }
  return { value, evidence: evidence!, delivered: why === null, receipt: confirmed ? acknowledged : null };
}

/** A settlement whose failure changes nothing: the Worker may already be gone. */
async function settleQuietly(jobId: string, command: ResultSettlementCommand, transport: FormatOperationTransport): Promise<void> {
  try {
    await settleFormatJobResult(jobId, command, transport);
  } catch {
    // The result expires on its own; its Worker or Host may have stopped.
  }
}

/**
 * A Host refusal's fixed code and subject: a bare code, or a
 * `{"code","subject"}` refusal, thrown as it is or as the cause of the Error
 * a command wrapped it in; `null` for anything else.
 */
export function hostRefusal(error: unknown): { readonly code: string; readonly subject: string | null } | null {
  const raw = error instanceof Error && error.cause !== undefined ? error.cause : error;
  const text = typeof raw === "string" ? raw : raw instanceof Error ? raw.message : null;
  if (text === null) return null;
  if (/^[A-Za-z][A-Za-z0-9]*$/.test(text)) return { code: text, subject: null };
  if (!text.trimStart().startsWith("{")) return null;
  try {
    const parsed = validateWire(JSON.parse(text), validateSelectedHostError, "Host error");
    return { code: parsed.code, subject: parsed.subject };
  } catch {
    return null;
  }
}

/** The fixed code of a Host refusal; `null` for anything else. */
export function hostRefusalCode(error: unknown): string | null {
  return hostRefusal(error)?.code ?? null;
}

// ---------------------------------------------------------------------------
// Wire validation: generated validators plus the cross-field rules
// ---------------------------------------------------------------------------

function dispatchResponse(raw: unknown): FormatDispatchResponse {
  return validateWire(raw, validateFormatDispatchResponse, "Job dispatch");
}

function jobEvent(raw: unknown): FormatJobEvent {
  return validateWire(raw, validateFormatJobEvent, "Job event", {
    check: (event) => { if (event.kind === "failed") checkDiagnostic(event.diagnostic, event.detailOmitted); },
  });
}

function receipt(raw: unknown): FormatJobReceipt {
  return validateWire(raw, validateFormatJobReceipt, "Job receipt");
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

function wireId(value: unknown, subject: string): string {
  if (typeof value !== "string" || !WIRE_ID.test(value) || value.includes("..")) {
    throw new Error(`Format operation ${subject} is not a valid wire id`);
  }
  return value;
}

function reference(value: unknown, subject: string): string {
  if (
    typeof value !== "string"
    || !/^[A-Za-z0-9][A-Za-z0-9._:+-]{0,95}$/.test(value)
    || value.includes("..")
  ) {
    throw new Error(`Format operation ${subject} is not a safe reference`);
  }
  return value;
}

function operationKeyValue(value: string): void {
  if (!OPERATION_KEY.test(value) || value.includes("..")) {
    throw new Error("Format operation key is invalid");
  }
}
