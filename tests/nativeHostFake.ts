import {
  createFormatCapabilitiesFromDirectory,
  type FormatCapabilities,
} from "../src/formats/frontend";
import type { FormatOperationTransport } from "../src/api/formatOperation";
import type {
  FormatJobProgressState,
  HostOpeningSourceAccess,
  HostSessionAttachment,
  HostSessionSourceAccess,
  SourceAcceptance,
  GenerationResultEnvelopeV1,
  LocalOpenSourceResponse,
  QueryRunEnvelopeV1,
  SessionPresentationResponse,
  WorkerPresentationBinding,
} from "../src/generated/wire/types";
import { PARQUET_FUNCTION_IDS, directoryWire, implementationWire } from "./formatCapabilityFixtures";
import { parquetDocument } from "./documentFixtures";

/**
 * A scripted stand-in for the single default host, speaking the Worker Job
 * protocol back to the native data layer: sources are accepted, each
 * dispatched Job pushes `submitted`, its scripted `progress` readings and one
 * terminal event on the dispatch's Channel (`submitted` before the dispatch
 * replies, the rest on later turns), results are fetched as framed raw
 * responses and acknowledged, retained projections answer synchronously with
 * the same framing. A Query's Run Evidence segment is served after its result
 * by ordinal, 1 MiB a chunk, each once and in order (ADR-0181); a failed or
 * canceled Query that left evidence says so on its terminal event and serves
 * an empty Results object beside it. Every command and its arguments are kept
 * in order so a test can assert the exact wire the frontend produced.
 */

export type FakeHostCall = { command: string; args: Record<string, unknown> | undefined };

const JOB_POLICY: QueryRunEnvelopeV1["jobPolicy"] = {
  cancelDrainSeconds: 5,
  credentialWaitSeconds: 30,
  generateExecutionSeconds: null,
  queryExecutionSeconds: null,
  openRead: {
    evidenceWindowRows: 100,
    openDeadlineSeconds: 30,
    processRetainedMib: 512,
    processSessions: 32,
    sessionRetainedMib: 64,
  },
  resultBatchSummaries: 4096,
  resultCellCharacters: 65536,
  resultPayloadMib: 64,
  resultRows: 100000,
  runMetricsMib: 64,
  unclaimedResultSeconds: 60,
};

/** A complete Query Run envelope, as the Host returns it beside a Query's private result. */
export function queryRunEnvelope(runId: string): QueryRunEnvelopeV1 {
  const profile = (profileId: string, digit: string) => ({ profileId, sha256: digit.repeat(64) });
  return {
    schemaVersion: "prisena-query-run-envelope-v3",
    runId,
    functionId: "parquet.query",
    worker: { workerGroupId: "worker-default", processEpoch: "epoch-1", operationKey: "parquet.query.v1" },
    target: { targetKind: "parquetFile", privateBindingSchema: profile("target.parquet.v1", "4"), revision: "revision-1" },
    engine: {
      engineId: "datafusion",
      version: { availability: "available", version: "54.1.0" },
      executionLocus: "workerProcess",
    },
    jobPolicyRevision: "worker-job-policy-v1-1",
    jobPolicy: JOB_POLICY,
    admissionPolicyRevision: "worker-job-policy-v1-1",
    resources: { cohortId: "query-cohort-0", policyRevision: "settings-0", queryMemoryMib: null, queryExecutionUnits: null, executionWeight: 1 },
    settings: { schema: profile("settings.datafusion.v1", "5"), values: [] },
    resultCoverage: {
      totalRows: 2,
      retainedRows: 2,
      totalBatches: 1,
      retainedBatchSummaries: 1,
      totalCells: 2,
      retainedCells: 2,
      totalPlanArtifacts: 4,
      retainedPlanArtifacts: 4,
      cellCharacterLimit: 65536,
      resultPayloadBytes: 1024,
      resultPayloadLimitBytes: 64 * 1024 * 1024,
      completeExecution: true,
    },
    capture: { outcome: "notCollected" },
    evidenceSegment: {
      bytes: 4096,
      chunkBytes: 1024 * 1024,
      chunks: 1,
      planPhases: 4,
      operatorInstances: 0,
      observations: 0,
      summaries: 0,
    },
    evidence: [],
  };
}

/** The facts of one generated output a test states. */
export interface FakeGeneratedOutput {
  table: string;
  format: string;
  targetKind: string;
  rowCount: number;
  byteCount: number;
  relativeOpenPath: string;
}

/** A complete generation result envelope, as the Host returns it beside a Generate's private result. */
export function generationResultEnvelope(facts: {
  directoryName: string;
  totalRows: number;
  totalBytes: number;
  outputs: readonly FakeGeneratedOutput[];
}): GenerationResultEnvelopeV1 {
  return {
    schemaVersion: "prisena-generation-result-envelope-v1",
    functionId: "parquet.generate",
    generationId: "generation-test",
    outputAuthorityId: "output-authority-test",
    worker: { workerGroupId: "prisena.plugin.parquet.v1", processEpoch: "epoch-1", operationKey: "parquet.generate.v1" },
    jobPolicyRevision: "worker-job-policy-v1-1",
    jobPolicy: JOB_POLICY,
    admissionPolicyRevision: "worker-job-policy-v1-1",
    directoryName: facts.directoryName,
    totalRows: facts.totalRows,
    totalBytes: facts.totalBytes,
    outputDisposition: "published",
    outputs: facts.outputs.map((output, index) => ({
      ...output,
      outputKey: `output-${index + 1}`,
      relativeOutputPath: output.relativeOpenPath,
      targetShape: "file",
    })),
  };
}

/** A complete `pick_local_open_source` acceptance of one local file, as the Host sends it. */
export function acceptedLocalSource(formatId: string, displayName: string): LocalOpenSourceResponse {
  return {
    kind: "accepted",
    sourceReference: `source-${displayName}`,
    formatId,
    selection: "standaloneFile",
    displayName,
    displayPath: `/workspace/${displayName}`,
  };
}

export interface FakeJobOutcome {
  sourceAccess?: HostSessionSourceAccess;
  /** The Worker's private result; UTF-8 JSON in the framed response. */
  privatePayload?: unknown;
  /** A binary private result (a tabular frame), framed as raw bytes. */
  privatePayloadBytes?: Uint8Array;
  workerJobId?: string;
  publishesSession?: boolean;
  queryRun?: QueryRunEnvelopeV1;
  generationResult?: GenerationResultEnvelopeV1;
  /** A failure code makes the Job end `failed` without a result. */
  failureCode?: string;
  /** Readings pushed as `progress` events before the terminal one, in order. */
  progress?: Array<Partial<FakeReading>>;
  /** Keep the Job running after its progress until `release` or a cancel. */
  hold?: boolean;
  /** A Query's Run Evidence segment, fetched by ordinal after its result. */
  evidence?: Uint8Array;
  /**
   * A failed or canceled Query left its evidence to claim: its terminal
   * event states `resultAvailable`, and its result is an empty Results
   * object beside the Run's envelope.
   */
  leavesEvidence?: boolean;
  /** Refuse chunk `ordinal` with this Host refusal, as an expired result or a lost Worker would. */
  refuseEvidenceChunk?: { ordinal: number; refusal: string };
  /** Refuse every acknowledgement with this Host refusal. */
  refuseAcknowledgement?: string;
  /** Answer the acknowledgement with this disposition instead of `claimed`. */
  acknowledgementDisposition?: "unavailable" | "discarded" | "notFound";
  /** Refuse fetching the result with this Host refusal, as a Host that lost the Worker's epoch does. */
  refuseResult?: string;
}

/** The Host's fixed evidence chunk size (ADR-0181). */
const EVIDENCE_CHUNK_BYTES = 1024 * 1024;

/** One nonterminal reading a `progress` event states. */
export interface FakeReading {
  state: FormatJobProgressState;
  phase?: string;
  completed?: string;
  total?: string;
  currentTable?: string;
  currentFormat?: string;
  acknowledgedRows?: number;
  completedOutputs?: number;
  totalOutputs?: number;
}

/** The part of a Job Channel the fake pushes events through. */
interface FakeChannel {
  onmessage(message: unknown): void;
}

/** `[u32 BE envelope length][UTF-8 JSON envelope][payload]`, as Tauri delivers a raw response. */
export function framedResponse(envelope: unknown, payload: Uint8Array): ArrayBuffer {
  const json = new TextEncoder().encode(JSON.stringify(envelope));
  const frame = new Uint8Array(4 + json.byteLength + payload.byteLength);
  new DataView(frame.buffer).setUint32(0, json.byteLength, false);
  frame.set(json, 4);
  frame.set(payload, 4 + json.byteLength);
  return frame.buffer;
}

/** A retained projection's framed answer. */
export function framedProjection(value: unknown): ArrayBuffer {
  const payload = new TextEncoder().encode(JSON.stringify(value));
  return framedResponse({ payloadKind: "json", payloadBytes: payload.byteLength }, payload);
}

export interface FakeHostScript {
  sourceAcceptance?(command: "accept_browser_entry_source" | "reopen_session_source", request: Record<string, unknown>): SourceAcceptance | undefined;
  openingSourceAccess?: HostOpeningSourceAccess;
  /** Delay or lose a reply after the native source was installed. */
  afterSourceAccepted?(command: "accept_workspace_entry_source" | "reopen_session_source" | "accept_published_generation_output", openRequestId: string): Promise<void>;
  defaultPlugin?(): { pluginId: string; workerGroupId: string };
  workerBindings?: Record<string, { workerGroupId: string; entryReference: string; epochReference: string }>;
  /** The outcome of one dispatched Job, by the request the frontend sent. */
  job(request: {
    command: "dispatch_format_operation" | "dispatch_format_query" | "dispatch_format_generation";
    operationKey?: string;
    functionId?: string;
    target?: Record<string, unknown>;
    sessionHandle?: string;
    payload: unknown;
  }): FakeJobOutcome;
  /** The answer of one retained projection. */
  projection?(operationKey: string, sessionHandle: string, payload: unknown): unknown;
  /** Any other command; throw to reject it. */
  command?(command: string, args: Record<string, unknown> | undefined): unknown;
  /** Awaited before chunk `ordinal` of a Job's segment is served, so a test can act mid-delivery. */
  beforeEvidenceChunk?(jobId: string, ordinal: number): Promise<void> | void;
}

interface FakeJob {
  jobId: string;
  kind: "opening" | "session" | "generation" | "query";
  openRequestId: string | null;
  generationId: string | null;
  outcome: FakeJobOutcome;
  channel: FakeChannel;
  /** Events pushed so far, in order. */
  events: unknown[];
  canceled: boolean;
  terminal: boolean;
  fetched: boolean;
  acknowledged: boolean;
  discarded: boolean;
  /** The ordinals of the segment's chunks served so far, in order. */
  chunks: number[];
  release(): void;
}

export function functionClass(functionId: string): string {
  if (functionId.endsWith(".open")) return "open";
  if (functionId.endsWith(".query")) return "engineExecution";
  if (functionId.endsWith(".generate")) return "generation";
  if (functionId.endsWith(".recognize")) return "control";
  if (/\.(preview|logical-preview|page-introspect|page-bytes|stream-introspect|block-detail)$/.test(functionId)) {
    return "liveRead";
  }
  return "retainedProjection";
}

/** Every default Parquet plugin Function implemented by its test Worker, keys `<functionId>.v1`. */
export function completeNativeCapabilities(): FormatCapabilities {
  return createFormatCapabilitiesFromDirectory(directoryWire({
    implementations: PARQUET_FUNCTION_IDS.map((functionId) => implementationWire({
      functionId,
      operationKey: `${functionId}.v1`,
      class: functionClass(functionId),
    })),
  }));
}

export function createFakeHost(script: FakeHostScript) {
  const calls: FakeHostCall[] = [];
  const jobs = new Map<string, FakeJob>();
  const openings = new Map<string, { sourceReference: string; operationKey: string; workerGroupId: string }>();
  const sourceFences = new Set<string>();
  const sessionProviders = new Map<string, string>();
  const sessionAttachments = new Map<string, HostSessionAttachment>();
  let sequence = 0;
  let sources = 0;
  let handles = 0;
  const holdWaiters: Array<(jobId: string) => void> = [];

  function request(args: Record<string, unknown> | undefined): Record<string, unknown> {
    const value = args?.request;
    if (value === null || typeof value !== "object") throw new Error("command request is missing");
    return value as Record<string, unknown>;
  }

  function workerBinding(group: string): WorkerPresentationBinding {
    return script.workerBindings?.[group]
      ?? { workerGroupId: "prisena.plugin.parquet.v1", entryReference: "worker-entry-test", epochReference: "worker-entry-test:1" };
  }

  function acceptSource(openRequestId: string, operationKey: string, workerGroupId = "prisena.plugin.parquet.v1"): string {
    if (sourceFences.has(openRequestId)) throw '{"code":"canceled","subject":"source-authority"}';
    if (openings.has(openRequestId)) throw '{"code":"requestConflict","subject":"source-authority"}';
    sources += 1;
    const sourceReference = `source-${String(sources).padStart(4, "0")}`;
    openings.set(openRequestId, { sourceReference, operationKey, workerGroupId });
    return sourceReference;
  }

  function eventChannel(args: Record<string, unknown> | undefined): FakeChannel {
    const channel = args?.onEvent as FakeChannel | undefined;
    if (typeof channel?.onmessage !== "function") throw new Error("a dispatch carries no event Channel");
    return channel;
  }

  function push(job: FakeJob, event: Record<string, unknown>): void {
    if (job.terminal) return;
    job.events.push(event);
    if (["completed", "failed", "canceled"].includes(String(event.kind))) job.terminal = true;
    job.channel.onmessage(event);
  }

  const nextTurn = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

  /** The Host's watch: progress readings on later turns, then one terminal event. */
  async function drive(job: FakeJob, released: Promise<void>): Promise<void> {
    const progress = job.outcome.progress ?? [{ state: "running", phase: "capture", completed: "0" }];
    for (const reading of progress) {
      await nextTurn();
      if (job.canceled) break;
      push(job, { kind: "progress", jobId: job.jobId, ...reading, state: reading.state ?? "running" });
    }
    if (job.outcome.hold && !job.canceled) {
      for (const waiter of holdWaiters.splice(0)) waiter(job.jobId);
      await released;
    }
    await nextTurn();
    const left = job.outcome.leavesEvidence ? { resultAvailable: true } : {};
    if (job.canceled) push(job, { kind: "canceled", jobId: job.jobId, ...left });
    else if (job.outcome.failureCode !== undefined) {
      push(job, { kind: "failed", jobId: job.jobId, code: job.outcome.failureCode, subject: "source", ...left });
    } else push(job, { kind: "completed", jobId: job.jobId });
  }

  function startJob(
    kind: FakeJob["kind"],
    outcome: FakeJobOutcome,
    channel: FakeChannel,
    ids: Partial<Pick<FakeJob, "openRequestId" | "generationId">>,
  ) {
    sequence += 1;
    const jobId = `job-${sequence}`;
    let release!: () => void;
    const released = new Promise<void>((resolve) => { release = resolve; });
    const job: FakeJob = {
      jobId, kind, outcome, channel, events: [],
      canceled: false, terminal: false, fetched: false, acknowledged: false, discarded: false, chunks: [], release,
      openRequestId: ids.openRequestId ?? null,
      generationId: ids.generationId ?? null,
    };
    jobs.set(jobId, job);
    // The Host announces a known Job before its dispatch replies; like a Tauri
    // Channel message, it arrives on a later turn than the call that sent it.
    queueMicrotask(() => push(job, { kind: "submitted", jobId }));
    void drive(job, released);
    return { jobId };
  }

  const transport: FormatOperationTransport = async <T,>(command: string, args?: Record<string, unknown>): Promise<T> => {
    calls.push({ command, args });
    const chunk = command === "fetch_format_job_result" ? request(args).evidenceChunk : undefined;
    if (typeof chunk === "number") await script.beforeEvidenceChunk?.(String(request(args).jobId), chunk);
    const value = await handle(command, args);
    if (command === "accept_workspace_entry_source" || command === "reopen_session_source" || command === "accept_published_generation_output") {
      await script.afterSourceAccepted?.(command, String(request(args).openRequestId));
    }
    return value as T;
  };

  /** One chunk of a fetched result's segment, as the Host frames it. */
  function evidenceChunk(job: FakeJob | undefined, ordinal: number): ArrayBuffer {
    if (!job || !job.fetched || job.acknowledged || job.discarded) throw "formatPluginResultUnavailable";
    if (ordinal !== job.chunks.length) throw '{"code":"requestConflict","subject":"evidence-chunk-order"}';
    const refusal = job.outcome.refuseEvidenceChunk;
    if (refusal?.ordinal === ordinal) throw refusal.refusal;
    const segment = job.outcome.evidence ?? new Uint8Array();
    const offset = ordinal * EVIDENCE_CHUNK_BYTES;
    if (offset >= segment.byteLength) throw "formatPluginResultUnavailable";
    const bytes = segment.subarray(offset, offset + EVIDENCE_CHUNK_BYTES);
    job.chunks.push(ordinal);
    return framedResponse({
      workerJobId: job.outcome.workerJobId ?? job.jobId,
      payloadKind: "binary",
      payloadBytes: bytes.byteLength,
      ordinal,
      offset,
      finalChunk: offset + bytes.byteLength === segment.byteLength,
    }, bytes);
  }

  function handle(command: string, args: Record<string, unknown> | undefined): unknown {
    switch (command) {
      case "resolve_new_plugin_operation": {
        const choice = script.defaultPlugin?.() ?? { pluginId: "parquet", workerGroupId: "prisena.plugin.parquet.v1" };
        const functionId = `${String(args?.formatId)}.${String(args?.kind)}`;
        return { ...choice, functionId, operationKey: `${functionId}.v1` };
      }
      case "accept_browser_entry_source": {
        const r = request(args);
        const selected = script.sourceAcceptance?.(command, r);
        if (selected) return selected;
        const sourceReference = acceptSource(String(r.openRequestId), String(r.operationKey), typeof r.workerGroupId === "string" ? r.workerGroupId : undefined);
        return { kind: "opening", sourceReference, openRequestId: String(r.openRequestId), sourceAccess: script.openingSourceAccess ?? { kind: "direct" } };
      }
      case "accept_workspace_entry_source": {
        const r = request(args);
        return acceptSource(String(r.openRequestId), String(r.operationKey), typeof r.workerGroupId === "string" ? r.workerGroupId : undefined);
      }
      case "reopen_session_source": {
        const r = request(args);
        const selected = script.sourceAcceptance?.(command, r);
        if (selected) return selected;
        const sourceReference = acceptSource(String(r.openRequestId), String(r.operationKey ?? "session-open"), typeof r.workerGroupId === "string" ? r.workerGroupId : sessionProviders.get(String(r.sessionHandle)));
        return { kind: "opening", sourceReference, openRequestId: String(r.openRequestId), sourceAccess: script.openingSourceAccess ?? { kind: "direct" } };
      }
      case "accept_published_generation_output": {
        const r = request(args);
        return acceptSource(String(r.openRequestId), String(r.operationKey), typeof r.workerGroupId === "string" ? r.workerGroupId : undefined);
      }
      case "dispatch_format_operation": {
        const r = request(args);
        const target = r.target as Record<string, unknown>;
        const channel = eventChannel(args);
        if (target.kind === "opening") {
          const opening = openings.get(String(target.openRequestId));
          if (!opening) throw '{"code":"invalidAuthority","subject":"open-source"}';
        }
        const outcome = script.job({ command, operationKey: String(r.operationKey), target, payload: r.privatePayload });
        return startJob(target.kind === "opening" ? "opening" : "session", outcome, channel, {
          openRequestId: target.kind === "opening" ? String(target.openRequestId) : null,
        });
      }
      case "dispatch_format_query": {
        const r = request(args);
        const channel = eventChannel(args);
        const outcome = script.job({ command, functionId: String(r.functionId), sessionHandle: String(r.sessionHandle), payload: r.privatePayload });
        return startJob("query", outcome, channel, {});
      }
      case "dispatch_format_generation": {
        const r = request(args);
        const channel = eventChannel(args);
        const outcome = script.job({ command, operationKey: String(r.operationKey), target: { kind: "generation", generationId: r.generationId }, payload: r.privatePayload });
        return startJob("generation", outcome, channel, { generationId: String(r.generationId) });
      }
      case "cancel_format_job": {
        const job = jobs.get(String(request(args).jobId));
        if (!job) throw '{"code":"ownerMismatch","subject":"job"}';
        job.canceled = true;
        job.release();
        return { disposition: "accepted" };
      }
      case "fetch_format_job_result": {
        const r = request(args);
        const job = jobs.get(String(r.jobId));
        if (typeof r.evidenceChunk === "number") return evidenceChunk(job, r.evidenceChunk);
        const ended = job !== undefined && (job.outcome.failureCode !== undefined || job.canceled);
        if (!job || !job.terminal || job.discarded || (ended && !job.outcome.leavesEvidence)) {
          throw "formatPluginResultUnavailable";
        }
        if (job.outcome.refuseResult !== undefined) throw job.outcome.refuseResult;
        job.fetched = true;
        // Like the Host, the bytes are the Worker's: JSON text or a tabular
        // frame, and nothing beside the evidence a failed Query left.
        const payload = ended ? new Uint8Array()
          : job.outcome.privatePayloadBytes
          ?? new TextEncoder().encode(JSON.stringify(job.outcome.privatePayload ?? {}));
        return framedResponse({
          workerJobId: job.outcome.workerJobId ?? job.jobId,
          payloadKind: r.payloadKind,
          payloadBytes: payload.byteLength,
          publishesSession: job.outcome.publishesSession ?? job.kind === "opening",
          ...(job.outcome.queryRun ? { queryRun: job.outcome.queryRun } : {}),
          ...(job.outcome.generationResult ? { generationResult: job.outcome.generationResult } : {}),
        }, payload);
      }
      case "acknowledge_format_job_result": {
        const job = jobs.get(String(request(args).jobId));
        if (!job || !job.fetched) throw '{"code":"ownerMismatch","subject":"result-not-fetched"}';
        if (job.outcome.refuseAcknowledgement !== undefined) throw job.outcome.refuseAcknowledgement;
        if (job.outcome.acknowledgementDisposition !== undefined) return { disposition: job.outcome.acknowledgementDisposition };
        job.acknowledged = true;
        if (job.kind === "opening") {
          handles += 1;
          const opening = openings.get(job.openRequestId ?? "");
          const sessionHandle = `session-handle-${String(handles).padStart(4, "0")}`;
          const group = opening?.workerGroupId ?? "prisena.plugin.parquet.v1";
          sessionProviders.set(sessionHandle, group);
          const attachment = {
            sessionHandle,
            worker: workerBinding(group),
            sourceReference: opening?.sourceReference ?? "source-unknown",
            sourceAccess: job.outcome.sourceAccess ?? { kind: "direct" as const },
          };
          sessionAttachments.set(sessionHandle, attachment);
          return { disposition: "claimed", attachment };
        }
        if (job.kind === "generation") {
          const envelope = job.outcome.generationResult;
          if (!envelope) throw new Error("no generation result scripted");
          const outputs = envelope.outputs;
          return {
            disposition: "claimed",
            publishedGeneration: {
              generationId: job.generationId,
              jobId: job.jobId,
              directoryName: envelope.directoryName,
              worker: { workerGroupId: "prisena.plugin.parquet.v1", entryReference: "worker-entry-test", epochReference: "worker-entry-test:1" },
              totalRows: envelope.totalRows,
              totalBytes: envelope.totalBytes,
              outputs: outputs.map((output, index) => ({
                outputReference: `generated-output-${index + 1}`,
                table: output.table,
                format: output.format,
                targetKind: output.targetKind,
                rowCount: output.rowCount,
                byteCount: output.byteCount,
                relativeDisplayPath: output.relativeOpenPath,
              })),
            },
          };
        }
        return { disposition: "claimed" };
      }
      case "discard_format_job_result": {
        const job = jobs.get(String(request(args).jobId));
        if (!job) throw '{"code":"ownerMismatch","subject":"job"}';
        job.discarded = true;
        return { disposition: "discarded" };
      }
      case "project_retained_format_evidence": {
        const r = request(args);
        if (!script.projection) throw new Error("no projection scripted");
        return framedProjection(script.projection(String(r.operationKey), String(r.sessionHandle), r.privatePayload));
      }
      case "cancel_local_open_source": {
        const id = String(request(args).openRequestId);
        // Prepared/dispatched Jobs own their source and use Job cancel/drain.
        if ([...jobs.values()].some((job) => job.openRequestId === id)) return false;
        const removed = openings.delete(id);
        const alreadyFenced = sourceFences.has(id);
        sourceFences.add(id);
        return removed || !alreadyFenced;
      }
      case "close_format_session":
        return true;
      case "read_session_presentation": {
        const attachment = sessionAttachments.get(String(args?.sessionHandle));
        if (!attachment) throw '{"code":"ownerMismatch","subject":"session"}';
        return {
          state: "live",
          sourceReference: attachment.sourceReference,
          sourceAccess: attachment.sourceAccess,
          worker: attachment.worker,
          fileReferences: 1,
          runReferences: 0,
        } satisfies SessionPresentationResponse;
      }
      case "pick_local_open_source": {
        if (!script.command) throw new Error("no picker scripted");
        return Promise.resolve(script.command(command, args)).then((value) => {
          const answer = value as Record<string, unknown>;
          if (answer.kind === "accepted") {
            const r = request(args);
            if (sourceFences.has(String(r.openRequestId))) return { kind: "canceled" };
            const keys = r.operationKeys as Record<string, string>;
            acceptSource(String(r.openRequestId), keys[String(answer.formatId)] ?? "unknown", (r.workerGroupIds as Record<string, string> | undefined)?.[String(answer.formatId)]);
          }
          return answer;
        });
      }
      default:
        if (script.command) return script.command(command, args);
        throw new Error(`unexpected command ${command}`);
    }
  }

  return {
    transport,
    /** The dispatch Channels, plain objects the fake pushes through. */
    channel: (): FakeChannel => ({ onmessage() {} }),
    calls,
    jobs,
    attachment: (sessionId: string) => sessionAttachments.get(sessionId),
    hasPendingSource: (openRequestId: string) => openings.has(openRequestId),
    commands: () => calls.map((call) => call.command),
    lastJob: () => [...jobs.values()].at(-1)!,
    /** The Job id of the next Job that reaches its scripted hold. */
    held: () => new Promise<string>((resolve) => { holdWaiters.push(resolve); }),
    /** Let a held Job end with its scripted outcome. */
    release: (jobId: string) => jobs.get(jobId)?.release(),
  };
}

/** A Parquet Open result the production Overview decoder admits. */
/**
 * The Parquet Worker's Open result: the recorded Inspection Document of
 * `prisena-demo.parquet`, with a private Session id and any identity field a
 * test overrides.
 */
export function parquetOpenResult(overrides: Record<string, unknown> = {}) {
  const open = parquetDocument.open as { overview: Record<string, unknown> };
  return {
    ...open,
    overview: {
      ...open.overview,
      sessionId: "session-job-private",
      sourceName: "orders.parquet",
      sourcePath: "/workspace/orders.parquet",
      sourceRevision: "mtime·1",
      ...overrides,
    },
  };
}
