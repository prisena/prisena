import {
  createFormatCapabilitiesFromDirectory,
  type FormatCapabilities,
} from "../src/formats/frontend";
import type { FormatOperationTransport } from "../src/api/formatOperation";
import type {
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
 * protocol back to the native data layer: sources are accepted, Jobs run to
 * the outcome a test scripted, results are fetched and acknowledged, retained
 * projections answer synchronously. Every command and its arguments are kept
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
  unclaimedResultSeconds: 60,
};

/** A complete Query Run envelope, as the Host returns it beside a Query's private result. */
export function queryRunEnvelope(runId: string): QueryRunEnvelopeV1 {
  const profile = (profileId: string, digit: string) => ({ profileId, sha256: digit.repeat(64) });
  return {
    schemaVersion: "prisena-query-run-envelope-v1",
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
    settings: { schema: profile("settings.datafusion.v1", "5"), values: [] },
    resultCoverage: {
      totalRows: 2,
      retainedRows: 2,
      totalBatches: 1,
      retainedBatchSummaries: 1,
      totalCells: 2,
      retainedCells: 2,
      totalPlanArtifacts: 0,
      retainedPlanArtifacts: 0,
      cellCharacterLimit: 65536,
      resultPayloadBytes: 1024,
      resultPayloadLimitBytes: 64 * 1024 * 1024,
      completeExecution: true,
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
  /** The Worker's private result; JSON-encoded by the fake host. */
  privatePayload?: unknown;
  /** A binary private result (a tabular frame), served as raw bytes. */
  privatePayloadBytes?: Uint8Array;
  workerJobId?: string;
  publishesSession?: boolean;
  queryRun?: QueryRunEnvelopeV1;
  generationResult?: GenerationResultEnvelopeV1;
  /** A failure code makes the Job end `failed` without a result. */
  failureCode?: string;
  /** Extra readings before the terminal one, in order. */
  progress?: Array<Partial<FakeSnapshot>>;
}

export interface FakeSnapshot {
  state: string;
  phase?: string;
  completed?: string;
  total?: string;
  currentTable?: string;
  currentFormat?: string;
  acknowledgedRows?: number;
  completedOutputs?: number;
  totalOutputs?: number;
  generationOutputDisposition?: string;
}

export interface FakeHostScript {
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
}

interface FakeJob {
  jobId: string;
  kind: "opening" | "session" | "generation" | "query";
  openRequestId: string | null;
  generationId: string | null;
  outcome: FakeJobOutcome;
  polls: number;
  canceled: boolean;
  fetched: boolean;
  acknowledged: boolean;
}

export function functionClass(functionId: string): string {
  if (functionId.endsWith(".open")) return "open";
  if (functionId.endsWith(".query")) return "engineExecution";
  if (functionId.endsWith(".generate")) return "generation";
  if (functionId.endsWith(".recognize")) return "control";
  if (/\.(preview|logical-preview|page-introspect|stream-introspect|block-detail)$/.test(functionId)) {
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
  const sessionProviders = new Map<string, string>();
  const sessionAttachments = new Map<string, { worker: WorkerPresentationBinding; sourceReference: string }>();
  let sequence = 0;
  let sources = 0;
  let handles = 0;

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
    if (openings.has(openRequestId)) throw '{"code":"requestConflict","subject":"source-authority"}';
    sources += 1;
    const sourceReference = `source-${String(sources).padStart(4, "0")}`;
    openings.set(openRequestId, { sourceReference, operationKey, workerGroupId });
    return sourceReference;
  }

  function startJob(kind: FakeJob["kind"], outcome: FakeJobOutcome, ids: Partial<Pick<FakeJob, "openRequestId" | "generationId">>) {
    sequence += 1;
    const jobId = `job-${sequence}`;
    jobs.set(jobId, {
      jobId, kind, outcome, polls: 0, canceled: false, fetched: false, acknowledged: false,
      openRequestId: ids.openRequestId ?? null,
      generationId: ids.generationId ?? null,
    });
    return { submissionSequence: sequence, disposition: "accepted", jobId };
  }

  function snapshot(job: FakeJob): Record<string, unknown> {
    const base = {
      jobId: job.jobId,
      resultDisposition: "unavailable",
      generationOutputDisposition: "unavailable",
      resultAvailable: false,
    };
    if (job.canceled) return { ...base, state: "canceled" };
    const progress = job.outcome.progress ?? [{ state: "running", phase: "capture", completed: "0" }];
    if (job.polls < progress.length) {
      const reading = progress[job.polls]!;
      job.polls += 1;
      return { ...base, ...reading, state: reading.state ?? "running" };
    }
    job.polls += 1;
    if (job.outcome.failureCode !== undefined) {
      return { ...base, state: "failed", failureCode: job.outcome.failureCode };
    }
    return {
      ...base,
      state: "succeeded",
      resultDisposition: job.fetched ? "claimed" : "available",
      resultAvailable: !job.fetched,
      ...(job.kind === "generation" ? { generationOutputDisposition: "published" } : {}),
    };
  }

  const transport: FormatOperationTransport = async <T,>(command: string, args?: Record<string, unknown>): Promise<T> => {
    calls.push({ command, args });
    return handle(command, args) as T;
  };

  function handle(command: string, args: Record<string, unknown> | undefined): unknown {
    switch (command) {
      case "resolve_new_plugin_operation": {
        const choice = script.defaultPlugin?.() ?? { pluginId: "parquet", workerGroupId: "prisena.plugin.parquet.v1" };
        const functionId = `${String(args?.formatId)}.${String(args?.kind)}`;
        return { ...choice, functionId, operationKey: `${functionId}.v1` };
      }
      case "accept_workspace_entry_source": {
        const r = request(args);
        return acceptSource(String(r.openRequestId), String(r.operationKey), typeof r.workerGroupId === "string" ? r.workerGroupId : undefined);
      }
      case "reopen_session_source": {
        const r = request(args);
        return acceptSource(String(r.openRequestId), String(r.operationKey ?? "session-open"), typeof r.workerGroupId === "string" ? r.workerGroupId : sessionProviders.get(String(r.sessionHandle)));
      }
      case "accept_published_generation_output": {
        const r = request(args);
        return acceptSource(String(r.openRequestId), String(r.operationKey), typeof r.workerGroupId === "string" ? r.workerGroupId : undefined);
      }
      case "dispatch_format_operation": {
        const r = request(args);
        const target = r.target as Record<string, unknown>;
        const payload = JSON.parse(String(r.privatePayloadJson));
        if (target.kind === "opening") {
          const opening = openings.get(String(target.openRequestId));
          if (!opening) throw '{"code":"invalidAuthority","subject":"open-source"}';
        }
        const outcome = script.job({ command, operationKey: String(r.operationKey), target, payload });
        return startJob(target.kind === "opening" ? "opening" : "session", outcome, {
          openRequestId: target.kind === "opening" ? String(target.openRequestId) : null,
        });
      }
      case "dispatch_format_query": {
        const r = request(args);
        const payload = JSON.parse(String(r.privatePayloadJson));
        const outcome = script.job({ command, functionId: String(r.functionId), sessionHandle: String(r.sessionHandle), payload });
        return startJob("query", outcome, {});
      }
      case "dispatch_format_generation": {
        const r = request(args);
        const payload = JSON.parse(String(r.privatePayloadJson));
        const outcome = script.job({ command, operationKey: String(r.operationKey), target: { kind: "generation", generationId: r.generationId }, payload });
        return startJob("generation", outcome, { generationId: String(r.generationId) });
      }
      case "poll_format_job": {
        const job = jobs.get(String(request(args).jobId));
        return job ? snapshot(job) : null;
      }
      case "cancel_format_job": {
        const job = jobs.get(String(request(args).jobId));
        if (!job) throw '{"code":"ownerMismatch","subject":"job"}';
        job.canceled = true;
        return { disposition: "accepted" };
      }
      case "fetch_format_job_result": {
        const r = request(args);
        const job = jobs.get(String(r.jobId));
        if (!job || job.outcome.failureCode !== undefined || job.canceled) return null;
        job.fetched = true;
        const binary = job.outcome.privatePayloadBytes;
        if (r.binaryPayload === true && binary === undefined) {
          throw '{"code":"formatPluginPrivateResponseInvalid","subject":"binary"}';
        }
        return {
          workerJobId: job.outcome.workerJobId ?? job.jobId,
          ...(r.binaryPayload === true
            ? { privatePayloadBytes: binary!.byteLength }
            : { privatePayloadJson: JSON.stringify(job.outcome.privatePayload ?? {}) }),
          publishesSession: job.outcome.publishesSession ?? job.kind === "opening",
          ...(job.outcome.queryRun ? { queryRun: job.outcome.queryRun } : {}),
          ...(job.outcome.generationResult ? { generationResult: job.outcome.generationResult } : {}),
        };
      }
      case "fetch_format_job_result_payload": {
        const job = jobs.get(String(request(args).jobId));
        const binary = job?.outcome.privatePayloadBytes;
        if (!job || !job.fetched || binary === undefined) throw "formatPluginResultUnavailable";
        // Tauri delivers a raw `ipc::Response` to the WebView as an ArrayBuffer.
        return binary.slice().buffer;
      }
      case "acknowledge_format_job_result": {
        const job = jobs.get(String(request(args).jobId));
        if (!job || !job.fetched) throw '{"code":"ownerMismatch","subject":"result-not-fetched"}';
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
        return { disposition: "discarded" };
      }
      case "project_retained_format_evidence": {
        const r = request(args);
        if (!script.projection) throw new Error("no projection scripted");
        const value = script.projection(String(r.operationKey), String(r.sessionHandle), JSON.parse(String(r.privatePayloadJson)));
        return { privatePayloadJson: JSON.stringify(value) };
      }
      case "close_format_session":
        return true;
      case "read_session_presentation": {
        const attachment = sessionAttachments.get(String(args?.sessionHandle));
        if (!attachment) throw '{"code":"ownerMismatch","subject":"session"}';
        return {
          state: "live",
          sourceReference: attachment.sourceReference,
          worker: attachment.worker,
          sqlDraft: "",
          fileReferences: 1,
          runReferences: 0,
        } satisfies SessionPresentationResponse;
      }
      case "pick_local_open_source": {
        if (!script.command) throw new Error("no picker scripted");
        const answer = script.command(command, args) as Record<string, unknown>;
        if (answer.kind === "accepted") {
          const r = request(args);
          const keys = r.operationKeys as Record<string, string>;
          acceptSource(String(r.openRequestId), keys[String(answer.formatId)] ?? "unknown", (r.workerGroupIds as Record<string, string> | undefined)?.[String(answer.formatId)]);
        }
        return answer;
      }
      default:
        if (script.command) return script.command(command, args);
        throw new Error(`unexpected command ${command}`);
    }
  }

  return {
    transport,
    calls,
    jobs,
    commands: () => calls.map((call) => call.command),
    lastJob: () => [...jobs.values()].at(-1)!,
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
