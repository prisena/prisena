import {
  ALL_FORMAT_FUNCTION_IDS,
  createFormatCapabilitiesFromDirectory,
  type FormatCapabilities,
} from "../src/formats/frontend";
import type { FormatOperationTransport } from "../src/api/formatOperation";
import { directoryWire, implementationWire } from "./formatCapabilityFixtures";

/**
 * A scripted stand-in for the single default host, speaking the Worker Job
 * protocol back to the native data layer: sources are accepted, Jobs run to
 * the outcome a test scripted, results are fetched and acknowledged, retained
 * projections answer synchronously. Every command and its arguments are kept
 * in order so a test can assert the exact wire the frontend produced.
 */

export type FakeHostCall = { command: string; args: Record<string, unknown> | undefined };

export interface FakeJobOutcome {
  /** The Worker's private result; JSON-encoded by the fake host. */
  privatePayload?: unknown;
  workerJobId?: string;
  publishesSession?: boolean;
  queryRun?: Record<string, unknown>;
  generationResult?: Record<string, unknown>;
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

/** Every catalog Function implemented by the one test Worker, keys `<functionId>.v1`. */
export function completeNativeCapabilities(): FormatCapabilities {
  return createFormatCapabilitiesFromDirectory(directoryWire({
    implementations: ALL_FORMAT_FUNCTION_IDS.map((functionId) => implementationWire({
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
  let sequence = 0;
  let sources = 0;
  let handles = 0;

  function request(args: Record<string, unknown> | undefined): Record<string, unknown> {
    const value = args?.request;
    if (value === null || typeof value !== "object") throw new Error("command request is missing");
    return value as Record<string, unknown>;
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
      case "resolve_new_parquet_operation": {
        const choice = script.defaultPlugin?.() ?? { pluginId: "parquet", workerGroupId: "prisena.plugin.parquet.v1" };
        const functionId = `parquet.${String(args?.kind)}`;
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
        const job = jobs.get(String(request(args).jobId));
        if (!job || job.outcome.failureCode !== undefined || job.canceled) return null;
        job.fetched = true;
        return {
          workerJobId: job.outcome.workerJobId ?? job.jobId,
          privatePayloadJson: JSON.stringify(job.outcome.privatePayload ?? {}),
          publishesSession: job.outcome.publishesSession ?? job.kind === "opening",
          ...(job.outcome.queryRun ? { queryRun: job.outcome.queryRun } : {}),
          ...(job.outcome.generationResult ? { generationResult: job.outcome.generationResult } : {}),
        };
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
          return {
            disposition: "claimed",
            attachment: {
              sessionHandle,
              worker: script.workerBindings?.[group] ?? { workerGroupId: "prisena.plugin.parquet.v1", entryReference: "worker-entry-test", epochReference: "worker-entry-test:1" },
              sourceReference: opening?.sourceReference ?? "source-unknown",
            },
          };
        }
        if (job.kind === "generation") {
          const envelope = job.outcome.generationResult ?? {};
          const outputs = (envelope.outputs as Array<Record<string, unknown>> | undefined) ?? [];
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
      case "read_session_presentation":
        return { state: "live" };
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
export function parquetOpenResult(overrides: Record<string, unknown> = {}) {
  return {
    schemaVersion: "prisena-parquet-open-result-v1",
    overview: {
      sessionId: "session-job-private",
      sourceName: "orders.parquet",
      sourcePath: "/workspace/orders.parquet",
      sourceRevision: "mtime·1",
      fileSize: 4096,
      parquetVersion: "2.6",
      createdBy: "prisena-test",
      rowCount: 12,
      rowGroupCount: 1,
      leafColumnCount: 2,
      compressedBytes: 2048,
      uncompressedBytes: 4096,
      footerBytes: 256,
      modifiedAt: "2026-09-19T00:00:00Z",
      codecSummary: ["SNAPPY"],
      hasColumnIndex: true,
      hasOffsetIndex: true,
      hasBloomFilter: false,
      schema: [],
      warnings: [],
      ...overrides,
    },
    structureCoverage: { rowGroups: 1, columnChunks: 2, pages: 2, complete: true },
    appliedOpenBudget: {},
    retainedAccount: {},
  };
}

/** Open-only plugin returns identity and Revision, without structural Preview evidence. */
export function parquetBasicOpenResult() {
  return {
    schemaVersion: "prisena-parquet-basic-open-result-v1",
    overview: {
      sessionId: "session-job-private",
      sourceName: "orders.parquet",
      sourcePath: "/workspace/orders.parquet",
      sourceRevision: "mtime·1",
      fileSize: 4096,
      modifiedAt: "2026-09-19T00:00:00Z",
      warnings: [],
    },
  };
}

/**
 * A table-format Open result shaped the way the Worker publishes it, from a
 * Browser Mock Overview wire: Delta and Hudi nest their arena under `format`,
 * Iceberg and Paimon publish the arena fields beside the identity.
 */
export function tableOpenResult(
  format: "delta" | "hudi" | "iceberg" | "paimon",
  wire: Record<string, unknown>,
): Record<string, unknown> {
  const {
    targetKind: _targetKind,
    sessionId: _sessionId,
    sourceAccess: _sourceAccess,
    remoteReadSummary: _remoteReadSummary,
    worker: _worker,
    warnings,
    sourceName,
    sourcePath,
    sourceRevision,
    fileSize,
    modifiedAt,
    ...arena
  } = wire;
  const identity = { sourceName, sourcePath, sourceRevision, fileSize, modifiedAt };
  return {
    schemaVersion: `prisena-${format}-open-result-v1`,
    overview: format === "delta" || format === "hudi"
      ? { ...identity, format: arena }
      : { ...identity, warnings: warnings ?? [], ...arena },
    appliedOpenBudget: {},
    retainedAccount: {},
  };
}

export interface OpenedNativeSession {
  native: ReturnType<typeof import("../src/api/nativeInspectorApi").createNativeInspectorApi>;
  host: ReturnType<typeof createFakeHost>;
  sessionId: string;
  overview: import("../src/types").FileOverview;
  /** Every command issued after the Open completed. */
  since(): FakeHostCall[];
}

/** One picked source opened through the fake host, ready for Session reads. */
export async function openNativeSession(options: {
  format: "parquet" | "orc" | "avro" | "csv" | "paimon" | "iceberg" | "delta" | "hudi";
  openResult: unknown;
  projection?: FakeHostScript["projection"];
  job?: FakeHostScript["job"];
  command?: FakeHostScript["command"];
}): Promise<OpenedNativeSession> {
  const { createNativeInspectorApi } = await import("../src/api/nativeInspectorApi");
  const host = createFakeHost({
    job: (request) => (
      request.target?.kind === "opening"
        ? { privatePayload: options.openResult }
        : options.job?.(request) ?? { failureCode: "unscripted" }
    ),
    projection: options.projection,
    command: (command, args) => {
      if (command === "pick_local_open_source") {
        return {
          kind: "accepted",
          sourceReference: "source-picked",
          formatId: options.format,
          selection: "standaloneFile",
          displayName: "picked",
          displayPath: "/picked",
        };
      }
      if (options.command) return options.command(command, args);
      throw new Error(`unexpected command ${command}`);
    },
  });
  const native = createNativeInspectorApi({
    capabilities: () => completeNativeCapabilities(),
    transport: host.transport,
    wait: async () => {},
    now: () => 0,
  });
  const kind = options.format === "paimon" || options.format === "delta" || options.format === "hudi" ? "directory" : "file";
  const picked = await native.pickSource("open-test", kind, [options.format]);
  if (picked.canceled || picked.file === null) throw new Error("the fake host did not open the source");
  const opened = host.calls.length;
  return {
    native,
    host,
    sessionId: picked.file.sessionId,
    overview: picked.file,
    since: () => host.calls.slice(opened),
  };
}
