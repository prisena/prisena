import { describe, expect, test } from "bun:test";
import { createNativeInspectorApi } from "../src/api/nativeInspectorApi";
import { QueryCanceledError, QueryFailedWithEvidence, QueryReleasedError } from "../src/api/queryOperation";
import { queryFailureFromError } from "../src/workbench/queryFailure";
import type { FormatJobResultEnvelope, RunEvidenceRecordV1 } from "../src/generated/wire/types";
import type { WorkspaceEntry } from "../src/types";
import { parquetDocument } from "./documentFixtures";
import { completeNativeCapabilities, createFakeHost, parquetOpenResult, type FakeHostScript, type FakeJobOutcome } from "./nativeHostFake";
import { runInput } from "./runFixtures";

/**
 * A Query Run's claim through the native data layer (ADR-0181 decisions 2–5,
 * #656 scenarios 26, 28, 32 and 33): the recorded parquet Run's Results
 * frame, envelope and Run Evidence segment served by a scripted Host, read
 * by the production decoders.
 */

const capabilities = completeNativeCapabilities();
const root = { kind: "localDirectory", rootId: "root-1", displayName: "workspace", displayPath: "/workspace" } as const;
const entries: WorkspaceEntry[] = [
  { entryId: "entry-1", structuralKind: "file", recognition: { status: "candidate", targetKind: "parquet" }, name: "orders.parquet", relativeDisplayPath: "orders.parquet" },
];

function workspaceCommands(command: string): unknown {
  if (command === "get_window_workspace_root") return root;
  if (command === "list_workspace_entries") return { rootId: "root-1", generation: 1, items: entries, truncated: false };
  throw new Error(`unexpected command ${command}`);
}

/** One recorded Run: its frame, envelope and segment, and the statement and Revision its head restates. */
function recorded(runtimeMetrics: "collect" | "off" = "collect") {
  const segment = parquetDocument.queryEvidence(runtimeMetrics);
  const head = JSON.parse(new TextDecoder().decode(segment.subarray(0, segment.indexOf(10)))) as
    Extract<RunEvidenceRecordV1, { record: "head" }>;
  const framed = parquetDocument.queryEnvelope(runtimeMetrics) as FormatJobResultEnvelope;
  return { head, segment, frame: parquetDocument.queryFrame(runtimeMetrics), framed, envelope: framed.queryRun! };
}

type Recorded = ReturnType<typeof recorded>;

/** The recorded Run as its Worker answers the Query. */
function succeeded(run: Recorded, overrides: Partial<FakeJobOutcome> = {}): FakeJobOutcome {
  return { privatePayloadBytes: run.frame, workerJobId: run.framed.workerJobId, queryRun: run.envelope, evidence: run.segment, ...overrides };
}

/** A Run that ended without Results and left the recorded segment, its capture partial. */
function leftEvidence(run: Recorded, overrides: Partial<FakeJobOutcome> = {}): FakeJobOutcome {
  const { resultCoverage: _results, ...envelope } = run.envelope;
  return {
    workerJobId: run.framed.workerJobId, queryRun: { ...envelope, capture: { outcome: "partial" } },
    evidence: run.segment, leavesEvidence: true, ...overrides,
  };
}

async function session(query: () => FakeJobOutcome, run: Recorded = recorded(), extra: Partial<FakeHostScript> = {}) {
  const host = createFakeHost({
    job: ({ command }) => command === "dispatch_format_operation"
      ? { privatePayload: parquetOpenResult({ sourceRevision: run.head.targetRevision }) }
      : query(),
    command: workspaceCommands,
    ...extra,
  });
  const native = createNativeInspectorApi({ capabilities: () => capabilities, transport: host.transport, channel: host.channel, now: () => 1_000 });
  await native.getWindowWorkspaceRoot();
  await native.listWorkspaceEntries("root-1", undefined, undefined, 100);
  const opened = await native.activateWorkspaceEntry("root-1", "entry-1", "fresh", "open-1");
  if (opened.kind !== "opened") throw new Error("expected a Session");
  return { host, native, sessionId: opened.overview.sessionId, run };
}

/** The Query Job's result commands, in order: the result, each chunk by ordinal, then its settlement. */
function claimCommands(host: ReturnType<typeof createFakeHost>): string[] {
  const query = host.lastJob().jobId;
  return host.calls.flatMap(({ command, args }) => {
    const request = args?.request as Record<string, unknown> | undefined;
    if (request?.jobId !== query) return [];
    if (command === "fetch_format_job_result") {
      return [typeof request.evidenceChunk === "number" ? `chunk ${request.evidenceChunk}` : "results"];
    }
    if (command === "acknowledge_format_job_result") return ["acknowledge"];
    if (command === "discard_format_job_result") return ["discard"];
    if (command === "cancel_format_job") return ["cancel"];
    return [];
  });
}

describe("a succeeded Run's two-part result", () => {
  test("is its Results, then every chunk of its segment once in order, settled by one acknowledgement", async () => {
    const { host, native, sessionId, run } = await session(() => succeeded(recorded()));
    const events: string[] = [];
    const query = await native.runQuery(sessionId, runInput(run.head.sql), {
      attemptId: "attempt-claim",
      onProgress() {}, onDelivering() { events.push(`delivering after ${claimCommands(host).join(", ")}`); },
    });
    expect(claimCommands(host)).toEqual(["results", "chunk 0", "acknowledge"]);
    // The point of no return is the decoded Results, before any chunk.
    expect(events).toEqual(["delivering after results"]);
    const segment = run.envelope.evidenceSegment;
    expect(query.evidence).toMatchObject({ origin: "native", capture: { outcome: "complete" }, interruption: null });
    expect(query.evidence.plan.artifacts.map((artifact) => artifact.phase.nativeId)).toEqual([
      "logical.unoptimized", "logical.optimized", "physical.planned", "physical.executed",
    ]);
    expect(query.evidence.metrics?.operators).toHaveLength(segment.operatorInstances);
    expect(query.evidence.metrics?.observations).toHaveLength(segment.observations);
    expect(query.evidence.metrics?.summaries).toHaveLength(segment.summaries);
    expect(Object.isFrozen(query.evidence)).toBe(true);
  });

  test("with metrics off keeps its four phases and no metrics", async () => {
    const off = recorded("off");
    const { native, sessionId } = await session(() => succeeded(off), off);
    const query = await native.runQuery(sessionId, runInput(off.head.sql, "off"));
    expect(query.evidence.capture).toEqual({ outcome: "notCollected" });
    expect(query.evidence.metrics).toBeNull();
    expect(query.evidence.plan.artifacts).toHaveLength(4);
  });

  test("whose segment belongs to another statement is refused as a whole, never mixed in", async () => {
    const { native, sessionId, run, host } = await session(() => succeeded(recorded()));
    // A Results frame for another statement fails the Run and discards it.
    await expect(native.runQuery(sessionId, runInput("SELECT 1"))).rejects.toThrow();
    expect(claimCommands(host)).toEqual(["results", "discard"]);
    expect(run.head.sql).not.toBe("SELECT 1");
  });

  test("installs once the Results decoded, though the Host refuses a chunk: its capture was not kept (scenario 28)", async () => {
    for (const [refusal, interruption] of [
      ['{"code":"workerEpochFailed","subject":"worker-epoch"}', "workerStopped"],
      ["formatPluginResultUnavailable", "chunkUnavailable"],
    ] as const) {
      const { host, native, sessionId, run } = await session(() => succeeded(recorded(), {
        refuseEvidenceChunk: { ordinal: 0, refusal },
      }));
      const query = await native.runQuery(sessionId, runInput(run.head.sql));
      expect(claimCommands(host)).toEqual(["results", "chunk 0", "acknowledge"]);
      expect(query.table.numRows).toBeGreaterThan(0);
      expect(query.evidence).toMatchObject({
        capture: { outcome: "notKept", reason: "deliveryInterrupted" }, interruption, metrics: null,
      });
      // No phase arrived whole, so none is drawn; none is guessed.
      expect(query.evidence.plan.artifacts).toEqual([]);
      expect(query.evidence.plan.expectedPhases).toBe(4);
    }
  });

  test("installs whole though its Worker was lost before the acknowledgement confirmed (#654 Q5)", async () => {
    const lost = '{"code":"workerEpochFailed","subject":"worker-epoch"}';
    const { host, native, sessionId, run } = await session(() => succeeded(recorded(), { refuseAcknowledgement: lost }));
    const query = await native.runQuery(sessionId, runInput(run.head.sql));
    expect(claimCommands(host).filter((command) => command === "acknowledge").length).toBeGreaterThan(0);
    expect(query.evidence.capture).toEqual({ outcome: "complete" });
    // A Host that forgot the Job once its Worker was gone answers `unavailable`.
    const forgotten = await session(() => succeeded(recorded(), {
      refuseEvidenceChunk: { ordinal: 0, refusal: lost }, acknowledgementDisposition: "unavailable",
    }));
    const kept = await forgotten.native.runQuery(forgotten.sessionId, runInput(forgotten.run.head.sql));
    expect(kept.evidence).toMatchObject({ capture: { outcome: "notKept", reason: "deliveryInterrupted" }, interruption: "workerStopped" });
  });

  test("is not installed when its source was revoked: the refused acknowledgement fails the Run (ADR-0163)", async () => {
    // A remote Query whose Connection Revision was revoked after its Results
    // were fetched: the Host refuses the next chunk and the acknowledgement.
    const revoked = '{"code":"permissionDenied","subject":"connection-revoked"}';
    const { host, native, sessionId, run } = await session(() => succeeded(recorded(), {
      refuseEvidenceChunk: { ordinal: 0, refusal: revoked }, refuseAcknowledgement: revoked,
    }));
    const error = await native.runQuery(sessionId, runInput(run.head.sql)).then(() => null, (reason: unknown) => reason);
    expect(error).toBeInstanceOf(Error);
    expect(queryFailureFromError(error)).toMatchObject({ message: "permissionDenied (connection-revoked)", code: null });
    expect(claimCommands(host)).toEqual(["results", "chunk 0", "acknowledge"]);
    // A disposition that does not confirm fails it too.
    const unconfirmed = await session(() => succeeded(recorded(), { acknowledgementDisposition: "notFound" }));
    await expect(unconfirmed.native.runQuery(unconfirmed.sessionId, runInput(unconfirmed.run.head.sql)))
      .rejects.toThrow("not claimed (notFound)");
  });

  test("a Worker lost before its Results decoded fails the Run as workerLost, whoever reports it first (#656 scenario 28)", async () => {
    const { host, native, sessionId, run } = await session(() => succeeded(recorded(), {
      refuseResult: '{"code":"workerEpochFailed","subject":"worker-epoch"}',
    }));
    const delivering: string[] = [];
    const error = await native.runQuery(sessionId, runInput(run.head.sql), {
      attemptId: "attempt-lost", onProgress() {}, onDelivering() { delivering.push("delivering"); },
    }).then(() => null, (reason: unknown) => reason);
    expect(queryFailureFromError(error)).toMatchObject({ code: "workerLost", subject: "worker-epoch" });
    // It never reached the point of no return.
    expect(delivering).toEqual([]);
    expect(claimCommands(host)).toEqual(["results"]);
  });
});

/**
 * `run` with its Optimized phase not kept for the plan phases' bound: its
 * segment without that phase, its envelope naming it.
 */
function withoutOptimized(run: Recorded): Recorded {
  const records = new TextDecoder().decode(run.segment).split("\n").filter((line) => line.length > 0)
    .map((line) => JSON.parse(line) as RunEvidenceRecordV1)
    .filter((record) => record.record !== "planPhase" || record.artifact.phase.nativeId !== "logical.optimized")
    .map((record) => record.record === "end" ? { ...record, planPhases: 3 } : record);
  const segment = new TextEncoder().encode(records.map((record) => JSON.stringify(record)).join("\n") + "\n");
  const envelope = { ...run.envelope, evidenceSegment: { ...run.envelope.evidenceSegment,
    bytes: segment.byteLength, chunks: Math.ceil(segment.byteLength / (1024 * 1024)), planPhases: 3,
    planPhasesNotKept: [{ phase: 1, budget: "planPhases", budgetMib: 16 } as const] } };
  return { ...run, segment, envelope, framed: { ...run.framed, queryRun: envelope } };
}

describe("a succeeded Run its Worker could not keep whole (acceptance findings 1 and 2)", () => {
  test("keeps its Results and its other phases, and names the phase not kept", async () => {
    const run = withoutOptimized(recorded());
    const { host, native, sessionId } = await session(() => succeeded(run), run);
    const query = await native.runQuery(sessionId, runInput(run.head.sql));
    expect(claimCommands(host)).toEqual(["results", "chunk 0", "acknowledge"]);
    expect(query.coverage.retainedRows).toBeGreaterThan(0);
    expect(query.evidence.plan.artifacts.map((artifact) => artifact.phase.nativeId)).toEqual([
      "logical.unoptimized", "physical.planned", "physical.executed",
    ]);
    expect(query.evidence.plan.notKept).toEqual([{
      phase: { nativeId: "logical.optimized", nativeName: "Optimized Logical Plan", order: 1, family: "logical" },
      budget: "planPhases", budgetMib: 16,
    }]);
    expect(query.evidence.capture).toEqual({ outcome: "complete" });
    expect(query.evidence.metrics?.observations).toHaveLength(run.envelope.evidenceSegment.observations);
  });

  test("whose segment its staged evidence admitted none of keeps its Results and fetches no chunk", async () => {
    const run = recorded();
    const queryRun = { ...run.envelope,
      capture: { outcome: "notKept", reason: "exceedsBudget", budget: "stagedEvidence", budgetMib: 256,
        atLeastObservations: run.envelope.evidenceSegment.observations } as const,
      evidenceSegment: { ...run.envelope.evidenceSegment, bytes: 0, chunks: 0, planPhases: 0,
        operatorInstances: 0, observations: 0, summaries: 0,
        planPhasesNotKept: [0, 1, 2, 3].map((phase) => ({ phase, budget: "stagedEvidence", budgetMib: 256 } as const)) },
      evidence: run.envelope.evidence.map((outcome) => outcome.kind === "metrics" || outcome.kind === "profile"
        ? { ...outcome, availability: "notRetained", reason: "notKept" } as const
        : { ...outcome, availability: "notRetained", reason: "planPhasesNotKept" } as const),
    };
    const { host, native, sessionId } = await session(() => succeeded(run, { queryRun, evidence: new Uint8Array() }), run);
    const query = await native.runQuery(sessionId, runInput(run.head.sql));
    // The Results, and the one acknowledgement that settles them.
    expect(claimCommands(host)).toEqual(["results", "acknowledge"]);
    expect(query.coverage.retainedRows).toBeGreaterThan(0);
    expect(query.evidence).toMatchObject({ capture: { outcome: "notKept", budget: "stagedEvidence" }, interruption: null, metrics: null });
    expect(query.evidence.plan.artifacts).toEqual([]);
    expect(query.evidence.plan.notKept.map(({ phase, budget }) => [phase.nativeId, budget])).toEqual([
      ["logical.unoptimized", "stagedEvidence"], ["logical.optimized", "stagedEvidence"],
      ["physical.planned", "stagedEvidence"], ["physical.executed", "stagedEvidence"],
    ]);
  });
});

describe("a failed or canceled Run that left evidence (ADR-0181 decision 3)", () => {
  test("is read like a succeeded one, without Results", async () => {
    const { host, native, sessionId, run } = await session(() => leftEvidence(recorded(), { failureCode: "queryExecutionFailed" }));
    const delivering: string[] = [];
    const failure = await native.runQuery(sessionId, runInput(run.head.sql), {
      attemptId: "attempt-failed",
      onProgress() {}, onDelivering() { delivering.push(claimCommands(host).join(", ")); },
    }).then(() => null, (error: unknown) => error);
    expect(failure).toBeInstanceOf(QueryFailedWithEvidence);
    if (!(failure instanceof QueryFailedWithEvidence)) return;
    expect(failure.failure.code).toBe("queryExecutionFailed");
    expect(claimCommands(host)).toEqual(["results", "chunk 0", "acknowledge"]);
    // Its state was already the Worker's: delivery begins before anything is fetched.
    expect(delivering).toEqual([""]);
    expect(failure.evidence.capture).toEqual({ outcome: "partial" });
    expect(failure.evidence.plan.artifacts).toHaveLength(4);
    expect(failure.evidence.metrics?.observations.length).toBe(run.envelope.evidenceSegment.observations);
  });

  test("a canceled Run keeps what it left, and a Tab closed before its claim releases it unread", async () => {
    const canceled = await session(() => leftEvidence(recorded(), { hold: true, progress: [{ state: "running" }] }));
    const held = canceled.host.held();
    const running = canceled.native.runQuery(canceled.sessionId, runInput(canceled.run.head.sql), {
      attemptId: "attempt-cancel", onProgress() {},
    });
    await held;
    expect(await canceled.native.cancelQuery(canceled.sessionId, "attempt-cancel")).toBe("accepted");
    const error = await running.then(() => null, (reason: unknown) => reason);
    expect(error).toBeInstanceOf(QueryCanceledError);
    expect((error as QueryCanceledError).evidence?.plan.artifacts).toHaveLength(4);
    expect(claimCommands(canceled.host)).toEqual(["cancel", "results", "chunk 0", "acknowledge"]);

    const released = await session(() => leftEvidence(recorded(), { hold: true, progress: [{ state: "running" }] }));
    const releasedHeld = released.host.held();
    const closing = released.native.runQuery(released.sessionId, runInput(released.run.head.sql), {
      attemptId: "attempt-close", onProgress() {},
    });
    await releasedHeld;
    // Closing a running Run's Tab cancels it, then releases what it would leave.
    expect(await released.native.cancelQuery(released.sessionId, "attempt-close")).toBe("accepted");
    released.native.releaseQuery(released.sessionId, "attempt-close");
    const closed = await closing.then(() => null, (reason: unknown) => reason);
    expect(closed).toBeInstanceOf(QueryCanceledError);
    expect((closed as QueryCanceledError).evidence).toBeNull();
    expect(claimCommands(released.host)).toEqual(["cancel", "discard"]);
  });
});

describe("the delivery phase (#656 scenarios 26, 32 and 33)", () => {
  test("a cancel while the segment is delivered keeps the Results and phases, not the metrics, without reaching the Host", async () => {
    let mid!: () => Promise<void>;
    const { host, native, sessionId, run } = await session(() => succeeded(recorded()), recorded(), {
      beforeEvidenceChunk: () => mid(),
    });
    const outcomes: string[] = [];
    mid = async () => {
      outcomes.push(await native.cancelQuery(sessionId, "attempt-deliver"));
      // The Session still refuses a second Run while the first delivers.
      await native.runQuery(sessionId, runInput("SELECT 2")).catch((error: Error) => outcomes.push(error.message));
    };
    const query = await native.runQuery(sessionId, runInput(run.head.sql), { attemptId: "attempt-deliver", onProgress() {} });
    expect(outcomes).toEqual(["accepted", "A Query is already running for this Session"]);
    // The Run ended Succeeded with its Results; the cancel reached no Host
    // command, and one acknowledgement keeps what arrived.
    expect(claimCommands(host)).toEqual(["results", "chunk 0", "acknowledge"]);
    expect(query.runId).toBe(host.lastJob().jobId);
    expect(query.table.numRows).toBeGreaterThan(0);
    expect(query.evidence).toMatchObject({
      capture: { outcome: "notKept", reason: "canceledWhileKeeping" }, interruption: null, metrics: null,
    });
    expect(query.evidence.plan.artifacts).toHaveLength(4);
    // A phase kept without its metrics names no instance it cannot show.
    const executed = query.evidence.plan.artifacts.find((artifact) => artifact.phase.nativeId === "physical.executed");
    expect(executed?.projections[0].nodes.every((node) => node.operatorInstanceId === undefined)).toBe(true);
  });

  test("closing the Run Tab during delivery releases the Job and publishes nothing of it (#656 scenario 32)", async () => {
    let mid!: () => void;
    const { host, native, sessionId, run } = await session(() => succeeded(recorded()), recorded(), {
      beforeEvidenceChunk: () => mid(),
    });
    mid = () => native.releaseQuery(sessionId, "attempt-close");
    const error = await native.runQuery(sessionId, runInput(run.head.sql), { attemptId: "attempt-close", onProgress() {} })
      .then(() => null, (reason: unknown) => reason);
    // No Results and no evidence: the Run ends Succeeded, a record only.
    expect(error).toBeInstanceOf(QueryReleasedError);
    expect(error).toMatchObject({ runId: host.lastJob().jobId });
    expect(claimCommands(host)).toEqual(["results", "chunk 0", "discard"]);
    expect(host.lastJob().acknowledged).toBe(false);
  });

  test("a release once the Results decoded fetches no chunk, and is never read as the reader's cancel", async () => {
    const { host, native, sessionId, run } = await session(() => succeeded(recorded()));
    const error = await native.runQuery(sessionId, runInput(run.head.sql), {
      attemptId: "attempt-x", onProgress() {}, onDelivering() { native.releaseQuery(sessionId, "attempt-x"); },
    }).then(() => null, (reason: unknown) => reason);
    expect(error).toBeInstanceOf(QueryReleasedError);
    expect(error).not.toBeInstanceOf(QueryCanceledError);
    expect(claimCommands(host)).toEqual(["results", "discard"]);
  });
});
