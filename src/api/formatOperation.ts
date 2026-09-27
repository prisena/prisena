import { invoke } from "@tauri-apps/api/core";
import {
  observePluginPerformance,
  pluginPerformanceNow,
  safePluginPerformanceCode,
  type PluginPerformanceContext,
} from "./pluginPerformance";
import { beginNativePluginFramePerformance } from "./pluginFramePerformance";

/**
 * The Worker Job protocol of the single default host (ADR-0140..0146).
 *
 * Every format-owned read travels one of three ways: a synchronous retained
 * projection, or a Job that is dispatched, polled, fetched and acknowledged.
 * Nothing here knows a format: private payloads are opaque JSON that the
 * caller encodes and decodes, except tabular results (Query Runs and Preview
 * windows), whose binary frame is fetched as raw bytes and decoded by
 * `./tabularPayload`. The host-minted identities (job ids, Session Handles,
 * source references) are strings the frontend never constructs.
 */

/** The host bound on one private payload in either direction. */
export const MAX_PRIVATE_PAYLOAD_BYTES = 64 * 1024 * 1024;
export const FORMAT_JOB_POLL_INTERVAL_MS = 150;
const WIRE_ID = /^[a-z][a-z0-9._-]{0,95}$/;
const OPERATION_KEY = /^[a-z][a-z0-9._-]{0,127}$/;

export type FormatJobTarget =
  | { kind: "opening"; openRequestId: string }
  | { kind: "session"; sessionHandle: string }
  | { kind: "generation"; generationId: string };

export type FormatDispatchDisposition =
  | "accepted"
  | "duplicate"
  | "fenced"
  | "unspecified"
  | "uncertain";

export interface FormatDispatchResponse {
  submissionSequence: number;
  disposition: FormatDispatchDisposition;
  jobId?: string;
}

export type FormatJobState =
  | "unseen"
  | "queued"
  | "awaitingCredentials"
  | "running"
  | "canceling"
  | "succeeded"
  | "failed"
  | "canceled";

export type FormatJobResultDisposition =
  | "unavailable"
  | "available"
  | "claimed"
  | "discarded"
  | "expired";

export type FormatGenerationOutputDisposition =
  | "unavailable"
  | "notPublished"
  | "published"
  | "unknown";

/** One coalesced host reading of a Job; progress counters are exact decimals. */
export interface FormatJobSnapshot {
  jobId?: string;
  state: FormatJobState;
  resultDisposition: FormatJobResultDisposition;
  phase?: string;
  completed?: string;
  total?: string;
  currentTable?: string;
  currentFormat?: string;
  acknowledgedRows?: number;
  completedOutputs?: number;
  totalOutputs?: number;
  generationOutputDisposition: FormatGenerationOutputDisposition;
  failureCode?: string;
  resultAvailable: boolean;
}

export interface FormatJobResult {
  /** Host-verified worker-local identity; private evidence retains this original ID. */
  workerJobId: string;
  /** The Worker's private result, already parsed from its JSON text. */
  privatePayload: unknown;
  /** Exact UTF-8 bytes observed before JSON parsing; not a heap measurement. */
  encodedPayloadBytes: number;
  publishesSession: boolean;
  queryRun?: Record<string, unknown>;
  generationResult?: Record<string, unknown>;
}

/** One binary private result (a tabular frame) and its host envelope. */
export interface FormatJobBinaryResult {
  /** Host-verified worker-local identity; private evidence retains this original ID. */
  workerJobId: string;
  /** The exact private result bytes, received without JSON encoding. */
  payload: Uint8Array;
  /** Exact encoded size stated by the host envelope and matched by `payload`. */
  encodedPayloadBytes: number;
  publishesSession: boolean;
  queryRun?: Record<string, unknown>;
  generationResult?: Record<string, unknown>;
}

export type FormatAckDisposition =
  | "unspecified"
  | "accepted"
  | "installed"
  | "alreadyApplied"
  | "notFound"
  | "fenced"
  | "released"
  | "retired"
  | "claimed"
  | "discarded"
  | "unavailable";

export interface WorkerPresentationBindingWire {
  workerGroupId: string;
  entryReference: string;
  epochReference: string;
}

/** The opaque Host Session Handle an Open attached, with its presentation binding. */
export interface FormatSessionAttachment {
  sessionHandle: string;
  worker: WorkerPresentationBindingWire;
  sourceReference: string;
}

export interface PublishedGeneratedOutput {
  outputReference: string;
  table: string;
  format: string;
  targetKind: string;
  rowCount: number;
  byteCount: number;
  relativeDisplayPath: string;
}

export interface PublishedGenerationBinding {
  generationId: string;
  jobId: string;
  directoryName: string;
  worker: WorkerPresentationBindingWire;
  totalRows: number;
  totalBytes: number;
  outputs: PublishedGeneratedOutput[];
}

export interface FormatJobReceipt {
  disposition: FormatAckDisposition;
  attachment?: FormatSessionAttachment;
  publishedGeneration?: PublishedGenerationBinding;
}

export type FormatGenerationDestination =
  | { kind: "workspace"; rootId: string }
  | { kind: "selected"; directoryId: string };

export interface FormatGenerationDispatch {
  workerGroupId?: string;
  operationKey: string;
  generationId: string;
  destination: FormatGenerationDestination;
  directoryName: string;
  privatePayload: unknown;
}

export type FormatOperationTransport = <T>(
  command: string,
  args?: Record<string, unknown>,
) => Promise<T>;

export const TERMINAL_FORMAT_JOB_STATES: ReadonlySet<FormatJobState> = new Set([
  "succeeded",
  "failed",
  "canceled",
]);

/** A Job that ended without a claimable result, named by the host's fixed code. */
export class FormatJobFailure extends Error {
  readonly jobId: string;
  readonly state: FormatJobState;
  readonly code: string | null;
  constructor(jobId: string, state: FormatJobState, code: string | null) {
    super(
      state === "canceled"
        ? "The Worker Job was canceled"
        : code === null
          ? "The Worker Job failed"
          : `The Worker Job failed: ${code}`,
    );
    this.name = "FormatJobFailure";
    this.jobId = jobId;
    this.state = state;
    this.code = code;
  }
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
  if (text.startsWith("{")) {
    try {
      const parsed = JSON.parse(text) as Record<string, unknown>;
      if (typeof parsed.code === "string") {
        return typeof parsed.subject === "string"
          ? `${parsed.code} (${parsed.subject})`
          : parsed.code;
      }
    } catch {
      // Not a host envelope; fall through with the raw text.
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

function encodePrivatePayload(privatePayload: unknown): string {
  const privatePayloadJson = JSON.stringify(privatePayload);
  if (
    privatePayloadJson === undefined
    || new TextEncoder().encode(privatePayloadJson).byteLength > MAX_PRIVATE_PAYLOAD_BYTES
  ) {
    throw new Error("Format operation private payload exceeds its fixed bound");
  }
  return privatePayloadJson;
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

export async function dispatchFormatOperation(
  operationKey: string,
  target: FormatJobTarget,
  privatePayload: unknown,
  transport: FormatOperationTransport = invoke,
): Promise<FormatDispatchResponse> {
  operationKeyValue(operationKey);
  validateTarget(target);
  const privatePayloadJson = encodePrivatePayload(privatePayload);
  return dispatchResponse(await hostCommand(transport, "dispatch_format_operation", {
    request: { operationKey, target, privatePayloadJson },
  }));
}

export async function dispatchFormatQuery(
  functionId: string,
  sessionHandle: string,
  privatePayload: unknown,
  transport: FormatOperationTransport = invoke,
): Promise<FormatDispatchResponse> {
  wireId(functionId, "functionId");
  id(sessionHandle, "sessionHandle");
  const privatePayloadJson = encodePrivatePayload(privatePayload);
  return dispatchResponse(await hostCommand(transport, "dispatch_format_query", {
    request: { functionId, sessionHandle, privatePayloadJson },
  }));
}

export async function dispatchFormatGeneration(
  dispatch: FormatGenerationDispatch,
  transport: FormatOperationTransport = invoke,
): Promise<FormatDispatchResponse> {
  operationKeyValue(dispatch.operationKey);
  wireId(dispatch.generationId, "generationId");
  if (!/^[A-Za-z0-9][A-Za-z0-9._-]{0,79}$/.test(dispatch.directoryName)) {
    throw new Error("Generation directory name is invalid");
  }
  const privatePayloadJson = encodePrivatePayload(dispatch.privatePayload);
  return dispatchResponse(await hostCommand(transport, "dispatch_format_generation", {
    request: {
      operationKey: dispatch.operationKey,
      ...(dispatch.workerGroupId === undefined ? {} : { workerGroupId: reference(dispatch.workerGroupId, "workerGroupId") }),
      generationId: dispatch.generationId,
      destination: dispatch.destination,
      directoryName: dispatch.directoryName,
      privatePayloadJson,
    },
  }));
}

export async function lookupFormatSubmission(
  submissionSequence: number,
  transport: FormatOperationTransport = invoke,
): Promise<FormatJobSnapshot> {
  sequence(submissionSequence);
  return jobSnapshot(await hostCommand(transport, "lookup_format_submission", {
    request: { submissionSequence },
  }));
}

export async function cancelFormatSubmission(
  submissionSequence: number,
  transport: FormatOperationTransport = invoke,
): Promise<FormatAckDisposition> {
  sequence(submissionSequence);
  return receipt(await hostCommand(transport, "cancel_format_submission", {
    request: { submissionSequence },
  })).disposition;
}

export async function pollFormatJob(
  jobId: string,
  transport: FormatOperationTransport = invoke,
): Promise<FormatJobSnapshot | null> {
  id(jobId, "jobId");
  const raw = await hostCommand<unknown>(transport, "poll_format_job", { request: { jobId } });
  return raw === null || raw === undefined ? null : jobSnapshot(raw);
}

export async function cancelFormatJob(
  jobId: string,
  transport: FormatOperationTransport = invoke,
  performanceContext?: PluginPerformanceContext,
): Promise<FormatAckDisposition> {
  id(jobId, "jobId");
  const startedAt = pluginPerformanceNow(performanceContext);
  try {
    const disposition = receipt(await hostCommand(transport, "cancel_format_job", { request: { jobId } })).disposition;
    observePluginPerformance(performanceContext, "cancel", startedAt, { jobId, calls: 1 });
    return disposition;
  } catch (error) {
    observePluginPerformance(performanceContext, "cancel", startedAt, { jobId, calls: 1, outcome: "failed" });
    throw error;
  }
}

export async function fetchFormatJobResult(
  jobId: string,
  transport: FormatOperationTransport = invoke,
  performanceContext?: PluginPerformanceContext,
): Promise<FormatJobResult | null> {
  id(jobId, "jobId");
  const bridgeStartedAt = pluginPerformanceNow(performanceContext);
  let raw: unknown;
  try {
    raw = await hostCommand<unknown>(transport, "fetch_format_job_result", {
      request: { jobId },
    });
  } catch (error) {
    observePluginPerformance(performanceContext, "resultBridge", bridgeStartedAt,
      { jobId, calls: 1, outcome: "failed" });
    throw error;
  }
  observePluginPerformance(performanceContext, "resultBridge", bridgeStartedAt, { jobId, calls: 1 });
  if (raw === null || raw === undefined) return null;
  const envelope = exactRecord(raw, "Job result", [
    "workerJobId",
    "privatePayloadJson",
    "publishesSession",
    "queryRun",
    "generationResult",
  ], ["queryRun", "generationResult"]);
  const privatePayloadJson = envelope.privatePayloadJson;
  if (typeof privatePayloadJson !== "string") throw new Error("Job result private payload is invalid");
  const encodedBytes = new TextEncoder().encode(privatePayloadJson).byteLength;
  if (encodedBytes > MAX_PRIVATE_PAYLOAD_BYTES) {
    throw new Error("Job result private payload exceeds its fixed bound");
  }
  if (typeof envelope.publishesSession !== "boolean") {
    throw new Error("Job result session publication flag is invalid");
  }
  let privatePayload: unknown;
  const decodeStartedAt = pluginPerformanceNow(performanceContext);
  try {
    privatePayload = JSON.parse(privatePayloadJson);
  } catch {
    observePluginPerformance(performanceContext, "jsonDecode", decodeStartedAt,
      { jobId, bytes: encodedBytes, outcome: "failed" });
    throw new Error("Job result private payload is not JSON");
  }
  observePluginPerformance(performanceContext, "jsonDecode", decodeStartedAt,
    { jobId, bytes: encodedBytes });
  return Object.freeze({
    workerJobId: id(envelope.workerJobId, "workerJobId"),
    privatePayload,
    encodedPayloadBytes: encodedBytes,
    publishesSession: envelope.publishesSession,
    ...(envelope.queryRun === undefined ? {} : { queryRun: plainRecord(envelope.queryRun, "Query Run envelope") }),
    ...(envelope.generationResult === undefined
      ? {}
      : { generationResult: plainRecord(envelope.generationResult, "Generation result envelope") }),
  });
}

function binaryBytes(value: unknown): Uint8Array {
  if (value instanceof Uint8Array) return value;
  if (ArrayBuffer.isView(value)) {
    const view = value as ArrayBufferView;
    return new Uint8Array(view.buffer, view.byteOffset, view.byteLength);
  }
  if (Object.prototype.toString.call(value) === "[object ArrayBuffer]") {
    return new Uint8Array(value as ArrayBuffer);
  }
  throw new Error("Job result payload is not binary");
}

/**
 * Fetch one binary private result: its host envelope (which states the exact
 * byte length instead of JSON text), then its raw bytes through
 * `fetch_format_job_result_payload`, received as an `ArrayBuffer`.
 */
export async function fetchFormatJobBinaryResult(
  jobId: string,
  transport: FormatOperationTransport = invoke,
  performanceContext?: PluginPerformanceContext,
): Promise<FormatJobBinaryResult | null> {
  id(jobId, "jobId");
  const bridgeStartedAt = pluginPerformanceNow(performanceContext);
  let raw: unknown;
  let payload: unknown;
  try {
    raw = await hostCommand<unknown>(transport, "fetch_format_job_result", {
      request: { jobId, binaryPayload: true },
    });
    if (raw !== null && raw !== undefined) {
      payload = await hostCommand<unknown>(transport, "fetch_format_job_result_payload", {
        request: { jobId },
      });
    }
  } catch (error) {
    observePluginPerformance(performanceContext, "resultBridge", bridgeStartedAt,
      { jobId, calls: 2, outcome: "failed" });
    throw error;
  }
  observePluginPerformance(performanceContext, "resultBridge", bridgeStartedAt,
    { jobId, calls: raw === null || raw === undefined ? 1 : 2 });
  if (raw === null || raw === undefined) return null;
  const envelope = exactRecord(raw, "Job result", [
    "workerJobId",
    "privatePayloadBytes",
    "publishesSession",
    "queryRun",
    "generationResult",
  ], ["queryRun", "generationResult"]);
  const encodedPayloadBytes = count(envelope.privatePayloadBytes, "privatePayloadBytes");
  if (encodedPayloadBytes > MAX_PRIVATE_PAYLOAD_BYTES) {
    throw new Error("Job result private payload exceeds its fixed bound");
  }
  if (typeof envelope.publishesSession !== "boolean") {
    throw new Error("Job result session publication flag is invalid");
  }
  const bytes = binaryBytes(payload);
  if (bytes.byteLength !== encodedPayloadBytes) {
    throw new Error("Job result payload length disagrees with its envelope");
  }
  return Object.freeze({
    workerJobId: id(envelope.workerJobId, "workerJobId"),
    payload: bytes,
    encodedPayloadBytes,
    publishesSession: envelope.publishesSession,
    ...(envelope.queryRun === undefined ? {} : { queryRun: plainRecord(envelope.queryRun, "Query Run envelope") }),
    ...(envelope.generationResult === undefined
      ? {}
      : { generationResult: plainRecord(envelope.generationResult, "Generation result envelope") }),
  });
}

export async function acknowledgeFormatJobResult(
  jobId: string,
  transport: FormatOperationTransport = invoke,
): Promise<FormatJobReceipt> {
  id(jobId, "jobId");
  return receipt(await hostCommand(transport, "acknowledge_format_job_result", {
    request: { jobId },
  }));
}

export async function discardFormatJobResult(
  jobId: string,
  transport: FormatOperationTransport = invoke,
): Promise<FormatAckDisposition> {
  id(jobId, "jobId");
  return receipt(await hostCommand(transport, "discard_format_job_result", {
    request: { jobId },
  })).disposition;
}

/** One synchronous zero-I/O reading of a live Session's retained evidence. */
export async function projectRetainedFormatEvidence(
  operationKey: string,
  sessionHandle: string,
  privatePayload: unknown,
  transport: FormatOperationTransport = invoke,
): Promise<unknown> {
  operationKeyValue(operationKey);
  id(sessionHandle, "sessionHandle");
  const privatePayloadJson = encodePrivatePayload(privatePayload);
  const raw = await hostCommand<unknown>(transport, "project_retained_format_evidence", {
    request: { operationKey, sessionHandle, privatePayloadJson },
  });
  const envelope = exactRecord(raw, "retained projection", ["privatePayloadJson"]);
  if (typeof envelope.privatePayloadJson !== "string") {
    throw new Error("Retained projection private payload is invalid");
  }
  if (new TextEncoder().encode(envelope.privatePayloadJson).byteLength > MAX_PRIVATE_PAYLOAD_BYTES) {
    throw new Error("Retained projection private payload exceeds its fixed bound");
  }
  try {
    return JSON.parse(envelope.privatePayloadJson);
  } catch {
    throw new Error("Retained projection private payload is not JSON");
  }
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

export interface FormatJobRunPorts {
  transport?: FormatOperationTransport;
  wait?(milliseconds: number): Promise<void>;
  /** Every host reading, including the terminal one. */
  onSnapshot?(snapshot: FormatJobSnapshot): void;
  /** The Job identity, as soon as the host names it. */
  onJob?(jobId: string, submissionSequence: number): void;
  /** Opt-in local timings; never part of the public Job state. */
  performance?: PluginPerformanceContext;
}

export interface FormatJobOutcome {
  jobId: string;
  snapshot: FormatJobSnapshot;
}

export function waitForFormatJobPoll(milliseconds: number): Promise<void> {
  return new Promise((resolve) => globalThis.setTimeout(resolve, milliseconds));
}

/**
 * Dispatch one Job and follow it to its terminal state. An `uncertain`
 * dispatch is resolved through its submission sequence before any poll; a Job
 * the host no longer knows is a failure, never a silent success.
 */
export async function runFormatJob(
  dispatch: () => Promise<FormatDispatchResponse>,
  ports: FormatJobRunPorts = {},
): Promise<FormatJobOutcome> {
  const frameSample = beginNativePluginFramePerformance(ports.performance);
  if (!frameSample) return followFormatJob(dispatch, ports);
  try {
    return await followFormatJob(dispatch, ports);
  } finally {
    frameSample.finish();
  }
}

async function followFormatJob(
  dispatch: () => Promise<FormatDispatchResponse>,
  ports: FormatJobRunPorts,
): Promise<FormatJobOutcome> {
  const transport = ports.transport ?? invoke;
  const wait = ports.wait ?? waitForFormatJobPoll;
  const startedAt = pluginPerformanceNow(ports.performance);
  let dispatched: FormatDispatchResponse;
  try {
    dispatched = await dispatch();
    observePluginPerformance(ports.performance, "dispatch", startedAt, { calls: 1 });
  } catch (error) {
    observePluginPerformance(ports.performance, "dispatch", startedAt,
      { calls: 1, outcome: "failed" });
    throw error;
  }
  let jobId = dispatched.jobId ?? null;
  let latest: FormatJobSnapshot | null = null;
  let sawFirstReading = false;
  if (jobId === null) {
    if (dispatched.disposition !== "uncertain") {
      throw new Error(`The host ${dispatched.disposition === "fenced" ? "fenced" : "refused"} the Job dispatch`);
    }
    // Only the prepared sequence survives a control timeout; ask what became of it.
    const lookupStartedAt = pluginPerformanceNow(ports.performance);
    try {
      latest = await lookupFormatSubmission(dispatched.submissionSequence, transport);
    } catch (error) {
      observePluginPerformance(ports.performance, "jobRead", lookupStartedAt,
        { calls: 1, outcome: "failed" });
      throw error;
    }
    observePluginPerformance(ports.performance, "jobRead", lookupStartedAt, { calls: 1 });
    sawFirstReading = true;
    observePluginPerformance(ports.performance, "firstJobReading", startedAt, { calls: 1 });
    ports.onSnapshot?.(latest);
    if (latest.jobId === undefined) {
      throw new FormatJobFailure("", latest.state, latest.failureCode ?? null);
    }
    jobId = latest.jobId;
  }
  ports.onJob?.(jobId, dispatched.submissionSequence);
  while (latest === null || !TERMINAL_FORMAT_JOB_STATES.has(latest.state)) {
    if (latest !== null) await wait(FORMAT_JOB_POLL_INTERVAL_MS);
    const pollStartedAt = pluginPerformanceNow(ports.performance);
    let snapshot: FormatJobSnapshot | null;
    try {
      snapshot = await pollFormatJob(jobId, transport);
    } catch (error) {
      observePluginPerformance(ports.performance, "jobRead", pollStartedAt,
        { jobId, calls: 1, outcome: "failed" });
      throw error;
    }
    observePluginPerformance(ports.performance, "jobRead", pollStartedAt, { jobId, calls: 1 });
    if (snapshot === null) throw new Error("The host no longer tracks this Worker Job");
    latest = snapshot;
    if (!sawFirstReading) {
      sawFirstReading = true;
      observePluginPerformance(ports.performance, "firstJobReading", startedAt, { jobId, calls: 1 });
    }
    ports.onSnapshot?.(snapshot);
  }
  const safeCode = safePluginPerformanceCode(latest.failureCode);
  observePluginPerformance(ports.performance, "terminalObserved", startedAt, {
    jobId, outcome: latest.state === "canceled" ? "canceled"
      : latest.state === "failed" ? "failed" : "observed",
    ...(safeCode === undefined ? {} : { safeCode }),
  });
  if (latest.state !== "succeeded") {
    throw new FormatJobFailure(jobId, latest.state, latest.failureCode ?? null);
  }
  return { jobId, snapshot: latest };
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
  result: R | null,
  decode: (result: R) => T,
  transport: FormatOperationTransport,
  performanceContext?: PluginPerformanceContext,
): Promise<ClaimedFormatJobResult<T>> {
  if (result === null) throw new Error("The Worker Job result is no longer available");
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
  try {
    acknowledgement = await acknowledgeFormatJobResult(jobId, transport);
  } catch (error) {
    observePluginPerformance(performanceContext, "ack", ackStartedAt,
      { jobId, calls: 1, outcome: "failed" });
    throw error;
  }
  observePluginPerformance(performanceContext, "ack", ackStartedAt, { jobId, calls: 1 });
  return { value, receipt: acknowledgement };
}

// ---------------------------------------------------------------------------
// Wire validation
// ---------------------------------------------------------------------------

const DISPATCH_DISPOSITIONS = new Set<string>(["accepted", "duplicate", "fenced", "unspecified", "uncertain"]);
const JOB_STATES = new Set<string>([
  "unseen", "queued", "awaitingCredentials", "running", "canceling", "succeeded", "failed", "canceled",
]);
const RESULT_DISPOSITIONS = new Set<string>(["unavailable", "available", "claimed", "discarded", "expired"]);
const OUTPUT_DISPOSITIONS = new Set<string>(["unavailable", "notPublished", "published", "unknown"]);
const ACK_DISPOSITIONS = new Set<string>([
  "unspecified", "accepted", "installed", "alreadyApplied", "notFound", "fenced", "released",
  "retired", "claimed", "discarded", "unavailable",
]);

function dispatchResponse(raw: unknown): FormatDispatchResponse {
  const envelope = exactRecord(raw, "Job dispatch", ["submissionSequence", "disposition", "jobId"], ["jobId"]);
  const submissionSequence = envelope.submissionSequence;
  if (!Number.isSafeInteger(submissionSequence) || (submissionSequence as number) < 0) {
    throw new Error("Job dispatch submission sequence is invalid");
  }
  if (typeof envelope.disposition !== "string" || !DISPATCH_DISPOSITIONS.has(envelope.disposition)) {
    throw new Error("Job dispatch disposition is invalid");
  }
  const jobId = envelope.jobId === undefined ? undefined : id(envelope.jobId, "jobId");
  if (envelope.disposition === "uncertain" && jobId !== undefined) {
    throw new Error("An uncertain Job dispatch cannot name a Job");
  }
  return Object.freeze({
    submissionSequence: submissionSequence as number,
    disposition: envelope.disposition as FormatDispatchDisposition,
    ...(jobId === undefined ? {} : { jobId }),
  });
}

function jobSnapshot(raw: unknown): FormatJobSnapshot {
  const envelope = exactRecord(raw, "Job snapshot", [
    "jobId", "state", "resultDisposition", "phase", "completed", "total", "currentTable",
    "currentFormat", "acknowledgedRows", "completedOutputs", "totalOutputs",
    "generationOutputDisposition", "failureCode", "resultAvailable",
  ], [
    "jobId", "phase", "completed", "total", "currentTable", "currentFormat", "acknowledgedRows",
    "completedOutputs", "totalOutputs", "failureCode",
  ]);
  if (typeof envelope.state !== "string" || !JOB_STATES.has(envelope.state)) {
    throw new Error("Job snapshot state is invalid");
  }
  if (typeof envelope.resultDisposition !== "string" || !RESULT_DISPOSITIONS.has(envelope.resultDisposition)) {
    throw new Error("Job snapshot result disposition is invalid");
  }
  if (
    typeof envelope.generationOutputDisposition !== "string"
    || !OUTPUT_DISPOSITIONS.has(envelope.generationOutputDisposition)
  ) {
    throw new Error("Job snapshot generation disposition is invalid");
  }
  if (typeof envelope.resultAvailable !== "boolean") {
    throw new Error("Job snapshot result availability is invalid");
  }
  const completed = optionalDecimal(envelope.completed, "completed");
  const total = optionalDecimal(envelope.total, "total");
  if (completed !== undefined && total !== undefined && BigInt(completed) > BigInt(total)) {
    throw new Error("Job snapshot progress exceeds its total");
  }
  const snapshot: FormatJobSnapshot = {
    state: envelope.state as FormatJobState,
    resultDisposition: envelope.resultDisposition as FormatJobResultDisposition,
    generationOutputDisposition: envelope.generationOutputDisposition as FormatGenerationOutputDisposition,
    resultAvailable: envelope.resultAvailable,
  };
  if (envelope.jobId !== undefined) snapshot.jobId = id(envelope.jobId, "jobId");
  if (envelope.phase !== undefined) snapshot.phase = boundedText(envelope.phase, "phase");
  if (completed !== undefined) snapshot.completed = completed;
  if (total !== undefined) snapshot.total = total;
  if (envelope.currentTable !== undefined) snapshot.currentTable = boundedText(envelope.currentTable, "currentTable");
  if (envelope.currentFormat !== undefined) snapshot.currentFormat = boundedText(envelope.currentFormat, "currentFormat");
  if (envelope.acknowledgedRows !== undefined) snapshot.acknowledgedRows = count(envelope.acknowledgedRows, "acknowledgedRows");
  if (envelope.completedOutputs !== undefined) snapshot.completedOutputs = count(envelope.completedOutputs, "completedOutputs");
  if (envelope.totalOutputs !== undefined) snapshot.totalOutputs = count(envelope.totalOutputs, "totalOutputs");
  if (envelope.failureCode !== undefined) snapshot.failureCode = boundedText(envelope.failureCode, "failureCode");
  return Object.freeze(snapshot);
}

function receipt(raw: unknown): FormatJobReceipt {
  const envelope = exactRecord(raw, "Job receipt", ["disposition", "attachment", "publishedGeneration"], [
    "attachment",
    "publishedGeneration",
  ]);
  if (typeof envelope.disposition !== "string" || !ACK_DISPOSITIONS.has(envelope.disposition)) {
    throw new Error("Job receipt disposition is invalid");
  }
  const value: FormatJobReceipt = { disposition: envelope.disposition as FormatAckDisposition };
  if (envelope.attachment !== undefined) value.attachment = attachment(envelope.attachment);
  if (envelope.publishedGeneration !== undefined) {
    value.publishedGeneration = publishedGeneration(envelope.publishedGeneration);
  }
  return Object.freeze(value);
}

function attachment(raw: unknown): FormatSessionAttachment {
  const envelope = exactRecord(raw, "Session attachment", ["sessionHandle", "worker", "sourceReference"]);
  return Object.freeze({
    sessionHandle: id(envelope.sessionHandle, "sessionHandle"),
    worker: workerBinding(envelope.worker),
    sourceReference: id(envelope.sourceReference, "sourceReference"),
  });
}

function workerBinding(raw: unknown): WorkerPresentationBindingWire {
  const envelope = exactRecord(raw, "Worker binding", ["workerGroupId", "entryReference", "epochReference"]);
  return Object.freeze({
    workerGroupId: reference(envelope.workerGroupId, "workerGroupId"),
    entryReference: reference(envelope.entryReference, "entryReference"),
    epochReference: reference(envelope.epochReference, "epochReference"),
  });
}

function publishedGeneration(raw: unknown): PublishedGenerationBinding {
  const envelope = exactRecord(raw, "published generation", [
    "generationId", "jobId", "directoryName", "worker", "totalRows", "totalBytes", "outputs",
  ]);
  if (!Array.isArray(envelope.outputs) || envelope.outputs.length === 0 || envelope.outputs.length > 64) {
    throw new Error("Published generation outputs are outside their fixed bound");
  }
  return Object.freeze({
    generationId: wireId(envelope.generationId, "generationId"),
    jobId: id(envelope.jobId, "jobId"),
    directoryName: boundedText(envelope.directoryName, "directoryName"),
    worker: workerBinding(envelope.worker),
    totalRows: count(envelope.totalRows, "totalRows"),
    totalBytes: count(envelope.totalBytes, "totalBytes"),
    outputs: Object.freeze(envelope.outputs.map((output) => {
      const item = exactRecord(output, "published output", [
        "outputReference", "table", "format", "targetKind", "rowCount", "byteCount", "relativeDisplayPath",
      ]);
      return Object.freeze({
        outputReference: id(item.outputReference, "outputReference"),
        table: boundedText(item.table, "table"),
        format: boundedText(item.format, "format"),
        targetKind: boundedText(item.targetKind, "targetKind"),
        rowCount: count(item.rowCount, "rowCount"),
        byteCount: count(item.byteCount, "byteCount"),
        relativeDisplayPath: boundedText(item.relativeDisplayPath, "relativeDisplayPath", 1024),
      });
    })) as PublishedGeneratedOutput[],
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

function plainRecord(value: unknown, subject: string): Record<string, unknown> {
  if (value === null || typeof value !== "object" || Array.isArray(value)) {
    throw new Error(`${subject} is not an object`);
  }
  return value as Record<string, unknown>;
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

function sequence(value: number): void {
  if (!Number.isSafeInteger(value) || value < 0) {
    throw new Error("Format submission sequence is invalid");
  }
}

function optionalDecimal(value: unknown, subject: string): string | undefined {
  if (value === undefined || value === null) return undefined;
  if (typeof value !== "string" || !/^(0|[1-9][0-9]*)$/.test(value) || value.length > 20) {
    throw new Error(`Job snapshot ${subject} is not an exact decimal`);
  }
  return value;
}

function count(value: unknown, subject: string): number {
  if (!Number.isSafeInteger(value) || (value as number) < 0) {
    throw new Error(`Format operation ${subject} is not a count`);
  }
  return value as number;
}

function boundedText(value: unknown, subject: string, maximum = 256): string {
  if (typeof value !== "string" || value.length === 0 || value.length > maximum || value.includes("\0")) {
    throw new Error(`Format operation ${subject} is invalid`);
  }
  return value;
}
