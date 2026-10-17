import { describe, expect, test } from "bun:test";
import { RUN_EVIDENCE_CHUNK_BYTES, RunEvidenceReader, type RunEvidenceExpectation } from "../src/api/runEvidence";
import { WireValidationError } from "../src/api/wire";
import type { FormatJobResultEnvelope, QueryRunEnvelopeV1, RunEvidenceRecordV1 } from "../src/generated/wire/types";
import type { RunEvidence } from "../src/types";
import { metricQuantity, metricRecorded, runMetricsIndex } from "../src/workbench/runMetrics";
import { parquetDocument } from "./documentFixtures";

/**
 * A Run's segment as its claim reads it (ADR-0181 decisions 2, 5 and 7, #656
 * scenarios 19, 20, 25 and 28), over the real recorded parquet Runs: whole,
 * in any split, or stopped part way. A test that needs a value the recording
 * lacks rewrites its own copy; the recording itself is never edited.
 */

const encoder = new TextEncoder();
const NEWLINE = 10;

function recorded(runtimeMetrics: "collect" | "off" = "collect") {
  const segment = parquetDocument.queryEvidence(runtimeMetrics);
  const records = new TextDecoder().decode(segment).split("\n").filter((line) => line.length > 0)
    .map((line) => JSON.parse(line) as RunEvidenceRecordV1);
  const head = records[0] as Extract<RunEvidenceRecordV1, { record: "head" }>;
  const envelope = (parquetDocument.queryEnvelope(runtimeMetrics) as FormatJobResultEnvelope).queryRun!;
  return { segment, records, head, envelope };
}

type Recorded = ReturnType<typeof recorded>;

function reader(run: Recorded, envelope: Pick<QueryRunEnvelopeV1, "capture" | "evidenceSegment"> = run.envelope) {
  const expectation: RunEvidenceExpectation = {
    origin: "native", runId: run.head.runId, sql: run.head.sql, targetRevision: run.head.targetRevision,
    captureProfile: run.head.captureProfile, engineVersion: run.head.engineVersion, envelope,
  };
  return new RunEvidenceReader(expectation);
}

/** Feed `bytes` in slices of `size`. */
function feed(target: RunEvidenceReader, bytes: Uint8Array, size = RUN_EVIDENCE_CHUNK_BYTES) {
  for (let offset = 0; offset < bytes.byteLength; offset += size) target.chunk(bytes.subarray(offset, offset + size));
}

/** The byte just past the `count`th line break. */
function afterLines(bytes: Uint8Array, count: number): number {
  let offset = -1;
  for (let line = 0; line < count; line += 1) offset = bytes.indexOf(NEWLINE, offset + 1);
  return offset + 1;
}

/** A copy of `run` with its records rewritten, and its envelope restating the new length. */
function rewritten(run: Recorded, rewrite: (records: RunEvidenceRecordV1[]) => RunEvidenceRecordV1[]) {
  const segment = encoder.encode(rewrite(structuredClone(run.records)).map((record) => JSON.stringify(record)).join("\n") + "\n");
  const evidenceSegment = { ...run.envelope.evidenceSegment, bytes: segment.byteLength,
    chunks: Math.ceil(segment.byteLength / RUN_EVIDENCE_CHUNK_BYTES) };
  return { ...run, segment, envelope: { ...run.envelope, evidenceSegment } };
}

describe("a delivered segment", () => {
  test("decodes in its 1 MiB chunks, and in any split, to the same Run Evidence", () => {
    const run = recorded();
    const whole = reader(run);
    expect(whole.readable).toBe(true);
    expect([whole.bytes, whole.chunks]).toEqual([run.segment.byteLength, run.envelope.evidenceSegment.chunks]);
    feed(whole, run.segment);
    const evidence = whole.complete();
    const split = reader(run);
    feed(split, run.segment, 4_093);
    expect(split.complete()).toEqual(evidence);

    const stated = run.envelope.evidenceSegment;
    expect(evidence).toMatchObject({ origin: "native", capture: { outcome: "complete" }, interruption: null });
    expect(evidence.plan).toMatchObject({ origin: "native", expectedPhases: 4, producer: run.head.plan.producer });
    expect(evidence.plan.artifacts).toHaveLength(stated.planPhases);
    expect(evidence.metrics?.operators).toHaveLength(stated.operatorInstances);
    expect(evidence.metrics?.observations).toHaveLength(stated.observations);
    expect(evidence.metrics?.summaries).toHaveLength(stated.summaries);
    // Read once: a later chunk is no longer admitted.
    expect(() => whole.chunk(new Uint8Array(1))).toThrow(WireValidationError);
  });

  test("repeats of a name, partition and labels stay separate, and a time never recorded keeps its exact 0", () => {
    const run = recorded();
    const target = reader(run);
    feed(target, run.segment);
    const metrics = target.complete().metrics!;
    const scan = runMetricsIndex(metrics).observations(7);
    const repeated = scan.filter((observation) => observation.name === "output_rows" && observation.partition === 0);
    expect(repeated).toHaveLength(2);
    expect(repeated[0]!.position).not.toBe(repeated[1]!.position);
    const unrecorded = metrics.observations.filter((observation) => !metricRecorded(observation.value));
    expect(unrecorded.length).toBeGreaterThan(0);
    for (const observation of unrecorded) {
      expect(observation.value).toMatchObject({ nanos: "0" });
      expect(metricQuantity(observation.value)).toBe(0n);
    }
  });

  test("a value beyond 2^53 stays exact", () => {
    const max = "18446744073709551615";
    const run = rewritten(recorded(), (records) => {
      const rows = records.find((record) => record.record === "observation" && record.value.variant === "outputRows");
      if (rows?.record !== "observation" || rows.value.variant !== "outputRows") throw new Error("the recording has output rows");
      (rows.value as { count: string }).count = max;
      return records;
    });
    const target = reader(run);
    feed(target, run.segment);
    const observation = target.complete().metrics!.observations.find((candidate) => candidate.value.variant === "outputRows")!;
    expect(observation.value).toEqual({ variant: "outputRows", count: max });
    expect(metricQuantity(observation.value)).toBe(18446744073709551615n);
  });

  test("must agree with the counts and outcome its envelope stated before a byte arrived", () => {
    const run = recorded();
    const stated = run.envelope.evidenceSegment;
    for (const [envelope, refusal] of [
      [{ ...run.envelope, evidenceSegment: { ...stated, observations: stated.observations + 1 } }, "end counts differ"],
      [{ ...run.envelope, capture: { outcome: "notCollected" } }, "Capture Outcome disagrees"],
    ] as const) {
      const target = reader(run, envelope);
      feed(target, run.segment);
      expect(() => target.complete()).toThrow(refusal);
    }
    // A geometry no claim can follow is not read at all.
    for (const evidenceSegment of [
      { ...stated, chunks: stated.chunks + 1 }, { ...stated, chunkBytes: 4_096 }, { ...stated, planPhases: 3 },
    ]) {
      expect(reader(run, { ...run.envelope, evidenceSegment }).readable).toBe(false);
    }
  });
});

describe("a delivery that stopped (ADR-0181 decision 5)", () => {
  function stoppedAt(run: Recorded, bytes: number, stop: Parameters<RunEvidenceReader["stopped"]>[0]): RunEvidence {
    const target = reader(run);
    feed(target, run.segment.subarray(0, bytes), 997);
    return target.stopped(stop);
  }

  test("keeps every whole phase, drops every observation, and was not kept", () => {
    const run = recorded();
    // The head and three phases, then part of the Executed one.
    const evidence = stoppedAt(run, afterLines(run.segment, 4) + 100, { kind: "interrupted", reason: "chunkUnavailable" });
    expect(evidence).toMatchObject({
      capture: { outcome: "notKept", reason: "deliveryInterrupted" }, interruption: "chunkUnavailable", metrics: null,
    });
    expect(evidence.plan.artifacts.map((artifact) => artifact.phase.nativeId)).toEqual([
      "logical.unoptimized", "logical.optimized", "physical.planned",
    ]);
    expect(evidence.plan.expectedPhases).toBe(4);
    expect(evidence.plan.producer).toEqual(run.head.plan.producer);
  });

  test("a cancel while keeping keeps all four phases, linked to no instance it cannot show", () => {
    const run = recorded();
    // Every phase and part of the operator records.
    const evidence = stoppedAt(run, afterLines(run.segment, 6) + 10, { kind: "canceled" });
    expect(evidence).toMatchObject({ capture: { outcome: "notKept", reason: "canceledWhileKeeping" }, interruption: null, metrics: null });
    expect(evidence.plan.artifacts).toHaveLength(4);
    const executed = evidence.plan.artifacts[3]!;
    expect(executed.phase.nativeId).toBe("physical.executed");
    expect(executed.projections[0].nodes.length).toBeGreaterThan(0);
    expect(executed.projections[0].nodes.every((node) => node.operatorInstanceId === undefined)).toBe(true);
  });

  test("before its head arrived leaves no phase and no producer, and says the Worker stopped", () => {
    const evidence = stoppedAt(recorded(), 0, { kind: "interrupted", reason: "workerStopped" });
    expect(evidence.plan).toMatchObject({ artifacts: [], expectedPhases: 4, producer: null });
    expect(evidence).toMatchObject({ capture: { outcome: "notKept", reason: "deliveryInterrupted" }, interruption: "workerStopped" });
  });

  test("a capture with nothing kept to lose stands", () => {
    const off = recorded("off");
    const evidence = stoppedAt(off, afterLines(off.segment, 2), { kind: "interrupted", reason: "chunkInvalid" });
    expect(evidence).toMatchObject({ capture: { outcome: "notCollected" }, interruption: "chunkInvalid", metrics: null });
    expect(evidence.plan.artifacts).toHaveLength(1);
  });
});
